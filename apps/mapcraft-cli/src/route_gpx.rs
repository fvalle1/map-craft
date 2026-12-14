//! GPX output for a successful route plan. The CLI accepts only via points.
use gpx::{Gpx, Point, Role, Route, RoutePoint};
use route::Plan;
use std::io::{self, Write};

pub fn write(out: &mut impl Write, plan: &Plan) -> io::Result<()> {
    let stats = plan.stats();
    let mut route = Route::default();
    route.line.desc = Some(format!(
        "Hiking, {:.1} m, estimated {:.0} s at flat speed (pace 1.0). Elevation unavailable. © OpenStreetMap contributors (ODbL).",
        stats.distance_m, stats.seconds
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
