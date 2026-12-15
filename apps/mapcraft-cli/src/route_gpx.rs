//! GPX output for a successful route plan. The CLI accepts only via points.
use gpx::{Gpx, Point, Role, Route, RoutePoint};
use route::Plan;
use std::io::{self, Write};

pub fn write(
    out: &mut impl Write,
    plan: &Plan,
    source: Option<&engine::MapSourceInfo>,
) -> io::Result<()> {
    let stats = plan.stats();
    let mut route = Route::default();
    let activity = plan.profile().activity;
    route.line.kind = Some(activity.label().into());
    let elevation = if stats.flat_fallback_m >= stats.distance_m {
        "Elevation unavailable. Flat speed.".to_owned()
    } else {
        format!(
            "Ascent {:.0} m, descent {:.0} m.{}",
            stats.ascent_m,
            stats.descent_m,
            if stats.flat_fallback_m > 0. {
                " Partial elevation."
            } else {
                ""
            }
        )
    };
    let credit = if let Some(source) = source {
        format!(" {} {}", source.description, source.credit)
    } else if activity == route::Activity::Direct {
        String::new()
    } else {
        " © OpenStreetMap contributors (ODbL).".into()
    };
    route.line.desc = Some(format!(
        "{} · {:.1} m · estimated {:.0} s ({}) · {elevation}{credit}",
        activity.label(),
        stats.distance_m,
        stats.seconds,
        activity.model()
    ));
    let mut previous = None;
    for (i, stop) in plan.points().iter().enumerate() {
        let mut path = Vec::new();
        if let Some(leg) = plan.legs().get(i) {
            // Mirror Plan::geometry's shared boundary handling.
            for &at in &leg.geometry {
                if previous != Some(at) {
                    path.push(at);
                    previous = Some(at);
                }
            }
        }
        route.points.push(RoutePoint {
            point: Point::new(stop.position),
            role: Role::Via,
            path,
        });
    }
    let doc = Gpx {
        routes: vec![route],
        ..Default::default()
    };
    out.write_all(gpx::to_string(&doc).as_bytes())
}
