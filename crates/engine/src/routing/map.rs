//! Shared by the planner worker, engine commands and route CLI. The cache
//! contains derived graphs only and is optional, including on read-only systems.
use super::{Error, Graph, Mode, Plan, Profile, error};
use gmap::{MapSource, Rect};
use route::{ElevationSource, Failure, MapReport, RoutePoint, Status};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

/// Source information for a plan built from map roads.
pub struct MapSourceInfo {
    pub description: String,
    pub credit: String,
}

fn area(stops: &[(RoutePoint, Mode)], margin: f64) -> Result<Rect, Error> {
    let origin = stops
        .first()
        .ok_or_else(|| error("Supply route points"))?
        .0
        .position;
    let mut bounds = Rect {
        west: origin.lon(),
        east: origin.lon(),
        south: origin.lat(),
        north: origin.lat(),
    };
    for (pt, _) in stops {
        for bearing in [0., 90., 180., 270.] {
            let at = pt
                .position
                .at_distance(bearing, margin)
                .ok_or_else(|| error("Invalid route extent"))?;
            let lon = origin.lon() + origin.delta_lon(at);
            bounds = bounds.union(Rect {
                west: lon,
                east: lon,
                south: at.lat(),
                north: at.lat(),
            });
        }
    }
    // Round outwards to share the graph across small edits.
    let low = |n: f64| (n * 20.).floor() / 20.;
    let high = |n: f64| (n * 20.).ceil() / 20.;
    Ok(Rect {
        west: low(bounds.west),
        east: high(bounds.east),
        south: low(bounds.south),
        north: high(bounds.north),
    })
}

fn cache_path(map: &MapSource, area: Rect, root: &Path) -> Option<PathBuf> {
    let source = map.path().canonicalize().ok()?;
    // Check existing ancestors *before* creating any directories. Cache paths
    // can be redirected by the user, including through symbolic links.
    let ancestor = root.ancestors().find(|p| p.exists())?.canonicalize().ok()?;
    if ancestor.starts_with(&source)
        || ancestor.ancestors().any(|p| {
            p.extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("gmap"))
        })
        || root
            .components()
            .any(|c| c == std::path::Component::ParentDir)
    {
        return None;
    }
    let mut hash = Sha256::new();
    hash.update(b"MapCraft-map-graph-v1");
    hash.update(source.as_os_str().as_encoded_bytes());
    hash.update(map.name());
    for bound in [area.west, area.east, area.south, area.north] {
        hash.update(bound.to_le_bytes());
    }
    let manifest = source.join("Info.xml");
    for path in map
        .files()
        .into_iter()
        .chain(manifest.is_file().then_some(manifest))
    {
        let meta = fs::metadata(&path).ok()?;
        let modified = meta
            .modified()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?;
        hash.update(path.as_os_str().as_encoded_bytes());
        hash.update(meta.len().to_le_bytes());
        hash.update(modified.as_nanos().to_le_bytes());
    }
    Some(root.join(format!("{:x}.graph", hash.finalize())))
}

const MAX_BYTES: u64 = 128 * 1024 * 1024;

fn cached(path: &Path) -> Option<(Graph, MapReport)> {
    let mut input = fs::File::open(path).ok()?;
    let meta = input.metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return None;
    }
    let mut count = || {
        let mut bytes = [0; 4];
        input.read_exact(&mut bytes).ok()?;
        Some(u32::from_le_bytes(bytes) as usize)
    };
    let report = MapReport {
        unknown_types: count()?,
        unknown_grades: count()?,
        unmatched_border_ends: count()?,
    };
    let mut bytes = Vec::new();
    input.take(MAX_BYTES).read_to_end(&mut bytes).ok()?;
    Some((Graph::load(&bytes).ok()?, report))
}

fn save(path: &Path, graph: &Graph, report: MapReport) -> io::Result<()> {
    let root = path
        .parent()
        .ok_or_else(|| io::Error::other("Missing graph cache folder"))?;
    fs::create_dir_all(root)?;
    let mut tmp = tempfile::NamedTempFile::new_in(root)?;
    for count in [
        report.unknown_types,
        report.unknown_grades,
        report.unmatched_border_ends,
    ] {
        tmp.write_all(&(count as u32).to_le_bytes())?;
    }
    graph.save(&mut tmp)?;
    if tmp.as_file().metadata()?.len() <= MAX_BYTES {
        tmp.persist(path)?;
    }
    Ok(())
}

fn graph(map: &MapSource, bounds: Rect, cache: Option<&Path>) -> Result<(Graph, MapReport), Error> {
    let key = cache.and_then(|root| cache_path(map, bounds, root));
    if let Some(hit) = key.as_deref().and_then(cached) {
        return Ok(hit);
    }
    let (graph, report) = Graph::from_map(map, bounds).map_err(error)?;
    if let Some(path) = key {
        let _ = save(&path, &graph, report);
    }
    Ok((graph, report))
}

/// Calculate all controls using one area graph. Expand it once if the graph
/// cannot connect a leg. Only the final attempt is presented to the caller.
pub fn plan_on_map<T>(
    path: &Path,
    stops: &[(RoutePoint, Mode)],
    profile: &Profile,
    dem: &dyn ElevationSource,
    finish: impl FnOnce(&Plan<'_>, &MapSourceInfo) -> T,
) -> Result<T, Error> {
    let map = MapSource::open(path).map_err(error)?;
    let cache = gmap::default_cache_dir().map(|dir| dir.with_file_name("map-graphs"));
    let build = |margin| graph(&map, area(stops, margin)?, cache.as_deref());
    let mut expanded = false;
    loop {
        let (graph, report) = build(if expanded { 8_000. } else { 2_000. })?;
        let mut plan = Plan::new(&graph, profile, dem).map_err(error)?;
        for &(point, mode) in stops {
            plan.push(point, mode).map_err(error)?;
        }
        if !expanded
            && plan
                .legs()
                .iter()
                .any(|l| l.status == Status::Failed(Failure::NoPath))
        {
            expanded = true;
            continue;
        }
        let name = if map.name().is_empty() {
            "local map"
        } else {
            map.name()
        };
        let details = if graph.edge_count() == 0 {
            "no routable lines here. Choose another routable .gmap, a local OSM extract or Direct"
                .into()
        } else {
            format!(
                "trail grades from labels · one-way and access unknown · area has {} unknown grades (class defaults), {} unknown types and {} unmatched tile-border ends",
                report.unknown_grades, report.unknown_types, report.unmatched_border_ends
            )
        };
        return Ok(finish(
            &plan,
            &MapSourceInfo {
                description: format!("From {name} · {details}"),
                credit: map.credit().unwrap_or_default().into(),
            },
        ));
    }
}
