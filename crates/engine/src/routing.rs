//! Route edits are stored as before/after snapshots. Undo and redo never
//! re-open a graph or depend on the current terrain or planner settings.
use crate::{Command, Error, Outcome};
use geo::Coord;
use library::{Geometry, Item, ItemId, Library, RoutePoint};
use route::{Activity, ElevationSource, Graph, Mode, NoElevation, Plan, Profile, Status};
use serde::Deserialize;
use std::path::{Path, PathBuf};

mod map;
pub use map::MapSourceInfo;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    profile: Option<String>,
    graph: Option<PathBuf>,
    map: Option<PathBuf>,
    dem: Option<PathBuf>,
    via: Option<Vec<[f64; 2]>>,
    name: Option<String>,
    item: Option<ItemId>,
    point: Option<usize>,
    location: Option<[f64; 2]>,
    max_mtb: Option<u8>,
    unpaved_tolerance: Option<f64>,
    traffic: Option<f64>,
}

struct Edit {
    id: &'static str,
    args: Option<Args>,
    before: Option<Item>,
    after: Option<Item>,
    message: String,
}

fn error(reason: impl ToString) -> Error {
    Error::Task(reason.to_string())
}

pub(crate) fn build(id: &'static str, args: serde_json::Value) -> Result<Box<dyn Command>, Error> {
    let args = serde_json::from_value(args).map_err(|e| Error::BadArgs {
        id: id.into(),
        reason: e.to_string(),
    })?;
    Ok(Box::new(Edit {
        id,
        args: Some(args),
        before: None,
        after: None,
        message: String::new(),
    }))
}

fn coord([lat, lon]: [f64; 2]) -> Result<Coord, Error> {
    Coord::new(lat, lon).ok_or_else(|| error("Invalid latitude or longitude"))
}

// Keep every cached vertex. For a moved intermediate via, leave the original
// line at the nearest vertex and rejoin it there. Endpoints need only one join.
fn join(
    path: &mut Vec<Coord>,
    index: usize,
    count: usize,
    old: Coord,
    new: Coord,
) -> Result<(), Error> {
    if path.is_empty() {
        return Err(error("This route has no cached line to keep"));
    }
    if index == 0 {
        path.insert(0, new);
    } else if index + 1 == count {
        path.push(new);
    } else if let Some((i, &anchor)) = path
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| a.distance(old).total_cmp(&b.distance(old)))
    {
        path.splice(i + 1..i + 1, [new, anchor]);
    }
    Ok(())
}

/// The desktop calls this on its worker. An explicit graph takes precedence
/// over the base map. Direct and straight-only plans need no map I/O.
pub fn plan_route<T>(
    graph: &Graph,
    map: Option<&Path>,
    controls: &[(route::RoutePoint, Mode)],
    profile: &Profile,
    dem: &dyn ElevationSource,
    finish: impl FnOnce(&Plan<'_>, Option<&MapSourceInfo>) -> T,
) -> Result<T, Error> {
    if profile.activity != Activity::Direct
        && graph.edge_count() == 0
        && controls
            .iter()
            .skip(1)
            .any(|(_, mode)| *mode == Mode::Routed)
        && let Some(path) = map
    {
        return map::plan_on_map(path, controls, profile, dem, |plan, source| {
            finish(plan, Some(source))
        });
    }
    let mut plan = Plan::new(graph, profile, dem).map_err(error)?;
    for &(point, mode) in controls {
        plan.push(point, mode).map_err(error)?;
    }
    Ok(finish(&plan, None))
}

fn calculate(
    item: &mut Item,
    movement: Option<(usize, Coord)>,
    profile: Option<&Profile>,
    graph: &Graph,
    map: Option<&Path>,
    dem: &dyn ElevationSource,
) -> Result<String, Error> {
    if item.trashed_at.is_some() {
        return Err(error("Restore the route before editing it"));
    }
    let Geometry::Route { points, path } = &mut item.geometry else {
        return Err(error("Select one route"));
    };
    if let Some((index, at)) = movement {
        let count = points.len();
        let point = points
            .get_mut(index)
            .filter(|p| !p.shaping)
            .ok_or_else(|| error("Choose a via point"))?;
        if profile.is_none() && point.at != at {
            join(path, index, count, point.at, at)?;
        }
        point.at = at;
    }
    let Some(profile) = profile else {
        if movement.is_none() {
            return Err(error(
                "Move a via point to keep the line with straight joins",
            ));
        }
        return Ok("Kept the original line with straight joins".into());
    };
    let activity = profile.activity;
    if activity == Activity::Direct {
        points.retain(|p| !p.shaping);
    } else if graph.edge_count() == 0 && map.is_none() {
        return Err(error("Choose a routable .gmap, a local graph or Direct"));
    }
    if points.len() < 2 {
        return Err(error("Choose at least two route points"));
    }
    let controls = points
        .iter()
        .map(|point| {
            let control = if point.shaping {
                route::RoutePoint::shaping(point.at)
            } else {
                route::RoutePoint::via(point.at)
            };
            (control, Mode::Routed)
        })
        .collect::<Vec<_>>();
    let (stats, source) = plan_route(graph, map, &controls, profile, dem, |plan, source| {
        let note = source.map_or_else(String::new, |s| format!(" · {}", s.description));
        for leg in plan.legs() {
            if let Status::Failed(reason) = leg.status {
                return Err(error(format!("{}{note}", activity.failure(reason))));
            }
            if leg.stats.distance_m == 0. {
                return Err(error("Both points snap to the same place"));
            }
        }
        *path = plan.geometry().ok_or_else(|| error("Incomplete route"))?;
        Ok((plan.stats(), note))
    })??;
    if item.activity.as_deref().and_then(Activity::from_activity) != Some(activity) {
        item.activity = Some(activity.label().into());
    }
    Ok(format!(
        "{} · {:.2} km · estimated {:.0} min · {}{}{source}",
        activity.label(),
        stats.distance_m / 1000.,
        (stats.seconds / 60.).ceil(),
        activity.model(),
        if stats.flat_fallback_m >= stats.distance_m {
            " · no elevation"
        } else if stats.flat_fallback_m > 0. {
            " · partial elevation"
        } else {
            ""
        }
    ))
}

/// Compute on a desktop worker, then commit only if the original route is
/// unchanged. A missing profile explicitly requests preservation of the line.
pub fn recalculate_route(
    original: Item,
    movement: Option<(usize, Coord)>,
    profile: Option<&Profile>,
    graph: &Graph,
    map: Option<&Path>,
    dem: &dyn ElevationSource,
) -> Result<Box<dyn Command>, Error> {
    let mut item = original.clone();
    let message = calculate(&mut item, movement, profile, graph, map, dem)?;
    Ok(Box::new(Edit {
        id: "route.recalculate",
        args: None,
        before: Some(original),
        after: Some(item),
        message,
    }))
}

impl Args {
    fn prepare(self, edit: &mut Edit, lib: &Library, now: i64) -> Result<(), Error> {
        let mut item = if edit.id == "route.plan" {
            if self.item.is_some() || self.point.is_some() || self.location.is_some() {
                return Err(error("Use route.recalculate to edit a route"));
            }
            let points = self
                .via
                .ok_or_else(|| error("Supply via coordinates"))?
                .into_iter()
                .map(|p| {
                    Ok(RoutePoint {
                        at: coord(p)?,
                        shaping: false,
                    })
                })
                .collect::<Result<_, Error>>()?;
            Item::new(
                self.name.unwrap_or_else(|| "Route".into()),
                Geometry::Route {
                    points,
                    path: vec![],
                },
                now,
            )
        } else {
            if self.via.is_some() || self.name.is_some() {
                return Err(error("Use point and location to move a via"));
            }
            let original =
                lib.get_item(self.item.ok_or_else(|| error("Supply a route item id"))?)?;
            edit.before = Some(original.clone());
            original
        };
        let movement = match (self.point, self.location) {
            (Some(i), Some(p)) => Some((i, coord(p)?)),
            (None, None) => None,
            _ => return Err(error("Supply both point and location")),
        };
        let activity = match self.profile.as_deref() {
            Some("keep") if edit.before.is_some() => None,
            Some(id) => {
                Some(Activity::from_id(id).ok_or_else(|| error("Unsupported routing profile"))?)
            }
            None if edit.before.is_none() => return Err(error("Choose a profile")),
            None => {
                let current = item.activity.as_deref().and_then(Activity::from_activity);
                Some(current.ok_or_else(|| error(
                    "MapCraft cannot route this activity. Choose keep for straight joins, direct or a routing profile.",
                ))?)
            }
        };
        if (self.max_mtb.is_some() && activity != Some(Activity::Mtb))
            || (self.unpaved_tolerance.is_some() && activity != Some(Activity::Cycling))
            || (self.traffic.is_some() && matches!(activity, None | Some(Activity::Direct)))
        {
            return Err(error("These options do not apply to the selected profile"));
        }
        let mut profile = activity.map(Activity::profile);
        if let Some(p) = profile.as_mut() {
            if let Some(max) = self.max_mtb {
                p.max_mtb = max
            }
            if let Some(t) = self.unpaved_tolerance {
                p.unpaved_tolerance = t
            }
            if let Some(t) = self.traffic {
                p.avoid.traffic = t
            }
        }
        let graph = if activity.is_some_and(|a| a != Activity::Direct)
            && let Some(path) = self.graph
        {
            let graph = Graph::load(&std::fs::read(path).map_err(error)?).map_err(error)?;
            if graph.edge_count() == 0 {
                return Err(error("Empty routing graph"));
            }
            graph
        } else {
            Graph::default()
        };
        let terrain = self.dem.map(dem::Dem::open).transpose().map_err(error)?;
        let elevation: &dyn ElevationSource = match terrain.as_ref() {
            Some(d) => d,
            None => &NoElevation,
        };
        edit.message = calculate(
            &mut item,
            movement,
            profile.as_ref(),
            &graph,
            self.map.as_deref(),
            elevation,
        )?;
        if edit.before.is_none()
            && self.map.is_some()
            && graph.edge_count() == 0
            && activity != Some(Activity::Direct)
        {
            item.notes.clone_from(&edit.message);
        }
        edit.after = Some(item);
        Ok(())
    }
}

impl Command for Edit {
    fn id(&self) -> &'static str {
        self.id
    }
    fn changed(&self) -> bool {
        self.before != self.after
    }
    fn apply(&mut self, lib: &Library, now: i64) -> Result<Outcome, Error> {
        if let Some(args) = self.args.take() {
            args.prepare(self, lib, now)?;
        }
        let item = self
            .after
            .as_mut()
            .ok_or_else(|| error("No calculated route"))?;
        if let Some(original) = &self.before {
            if lib.get_item(original.id)? != *original {
                return Err(error("The route changed during calculation. Try again."));
            }
            if item == original {
                return Ok(Outcome {
                    message: "No changes".into(),
                    ..Outcome::default()
                });
            }
            if item.modified_at == original.modified_at {
                item.modified_at = now;
            }
        }
        lib.put_item(item)?;
        Ok(Outcome {
            message: self.message.clone(),
            created: if self.before.is_none() {
                vec![item.id.0.to_string()]
            } else {
                vec![]
            },
        })
    }
    fn undo(&mut self, lib: &Library) -> Result<(), Error> {
        if let Some(original) = &self.before {
            lib.put_item(original)?;
        } else if let Some(item) = &self.after {
            lib.delete_item(item.id)?;
        }
        Ok(())
    }
}
