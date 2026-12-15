//! Offline route planning and graph construction.
use super::{Result, route_gpx};
use geo::Coord;
use route::{Activity, Graph, Mode, NoElevation, Plan, RoutePoint, Stats, Status};
use std::{
    fs::{self, File},
    io::{self, BufReader, BufWriter, Write},
    path::Path,
};
pub const USAGE: &str = "Usage
  mapcraft-cli route build-graph <extract.osm.pbf> -o <graph>
  mapcraft-cli route plan --profile hiking|walking|alpine|cycling|mtb|direct --via lat,lon --via lat,lon [--via ...] [--json]
    --map <bundle.gmap> or --graph <graph> (except direct) [--dem <HGT directory>] [--traffic 0..1]
    [--unpaved-tolerance 0..1 (cycling)] [--max-mtb 0..6 (mtb)]";

pub fn main(args: &[String]) -> Result<()> {
    match args {
        [cmd, source, flag, out] if cmd == "build-graph" && flag == "-o" => build(source, out),
        [cmd, rest @ ..] if cmd == "plan" => plan(rest),
        _ => Err(USAGE.into()),
    }
}

fn build(source: &str, out: &str) -> Result<()> {
    if Path::new(out).exists() && fs::canonicalize(source)? == fs::canonicalize(out)? {
        return Err("graph output must differ from the input extract".into());
    }
    let graph = Graph::build(&osm::read_pbf(BufReader::new(File::open(source)?))?);
    if graph.edge_count() == 0 {
        return Err("no routable ways with resolved nodes in extract".into());
    }
    let tmp = format!("{out}.{}.tmp", std::process::id());
    let mut file = File::create_new(&tmp)?;
    let saved = graph.save(&mut file).and_then(|_| file.sync_all());
    drop(file);
    if let Err(e) = saved.and_then(|_| fs::rename(&tmp, out)) {
        let _ = fs::remove_file(tmp);
        return Err(e.into());
    }
    writeln!(
        io::stderr().lock(),
        "Saved {} edges. OpenStreetMap contributors (ODbL).",
        graph.edge_count()
    )?;
    Ok(())
}

fn parse_point(raw: &str) -> Result<Coord> {
    let (lat, lon) = raw.split_once(',').ok_or("expected latitude,longitude")?;
    Coord::new(lat.trim().parse()?, lon.trim().parse()?).ok_or("invalid WGS84 position".into())
}

fn plan(args: &[String]) -> Result<()> {
    let mut map = None;
    let (mut file, mut activity, mut points, mut json) = (None, None, Vec::new(), false);
    let (mut terrain, mut tolerance, mut scale, mut traffic) = (None, None, None, None);
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--graph" if file.is_none() => file = Some(args.next().ok_or(USAGE)?),
            "--map" if map.is_none() => map = Some(Path::new(args.next().ok_or(USAGE)?)),
            "--profile" if activity.is_none() => {
                let name = args.next().ok_or(USAGE)?;
                activity = Some(Activity::from_id(name).ok_or("Unsupported routing profile. Choose hiking, walking, alpine, cycling, mtb or direct.")?);
            }
            "--dem" => terrain = Some(args.next().ok_or(USAGE)?),
            "--traffic" => traffic = Some(args.next().ok_or(USAGE)?.parse()?),
            "--unpaved-tolerance" => tolerance = Some(args.next().ok_or(USAGE)?.parse()?),
            "--max-mtb" => scale = Some(args.next().ok_or(USAGE)?.parse()?),
            "--via" => points.push(parse_point(args.next().ok_or(USAGE)?)?),
            "--json" => json = true,
            _ => return Err(USAGE.into()),
        }
    }
    let activity = activity.ok_or(USAGE)?;
    if points.len() < 2
        || (scale.is_some() && activity != Activity::Mtb)
        || (tolerance.is_some() && activity != Activity::Cycling)
        || (traffic.is_some() && activity == Activity::Direct)
    {
        return Err(USAGE.into());
    }
    let graph = if activity == Activity::Direct {
        Graph::default()
    } else if let Some(path) = file {
        let loaded = Graph::load(&fs::read(path)?)?;
        if loaded.edge_count() == 0 {
            return Err("Empty routing graph".into());
        }
        loaded
    } else if map.is_some() {
        Graph::default()
    } else {
        return Err("Provide --graph, --map or choose --profile direct".into());
    };
    let mut profile = activity.profile();
    if let Some(t) = tolerance {
        profile.unpaved_tolerance = t;
    }
    if let Some(s) = scale {
        profile.max_mtb = s;
    }
    if let Some(t) = traffic {
        profile.avoid.traffic = t;
    }
    let dem = terrain.map(dem::Dem::open).transpose()?;
    let elevation: &dyn route::ElevationSource = match dem.as_ref() {
        Some(d) => d,
        None => &NoElevation,
    };
    let controls = points
        .into_iter()
        .map(|p| (RoutePoint::via(p), Mode::Routed))
        .collect::<Vec<_>>();
    engine::plan_route(
        &graph,
        map,
        &controls,
        &profile,
        elevation,
        |plan, source| output(plan, source, json),
    )?
}

fn output(plan: &Plan, source: Option<&engine::MapSourceInfo>, json: bool) -> Result<()> {
    let activity = plan.profile().activity;
    let mut out = BufWriter::new(io::stdout().lock());
    if json {
        write_json(&mut out, plan, source)?;
        out.flush()?
    }
    for (i, leg) in plan.legs().iter().enumerate() {
        if let Status::Failed(reason) = leg.status {
            let note = source.map_or_else(String::new, |s| format!(" · {}", s.description));
            return Err(format!("leg {} failed: {}{note}", i + 1, activity.failure(reason)).into());
        }
    }
    if !json {
        route_gpx::write(&mut out, plan, source)?;
        out.flush()?;
    }
    Ok(())
}

fn metrics(out: &mut impl Write, s: Stats) -> io::Result<()> {
    let available = s.flat_fallback_m < s.distance_m;
    let height = |n: f64| {
        if available {
            n.to_string()
        } else {
            "null".into()
        }
    };
    write!(
        out,
        r#""distance_m":{},"unpaved_m":{},"ascent_m":{},"descent_m":{},"flat_fallback_m":{},"seconds":{}"#,
        s.distance_m,
        s.unpaved_m,
        height(s.ascent_m),
        height(s.descent_m),
        s.flat_fallback_m,
        s.seconds
    )
}

fn write_json(
    out: &mut impl Write,
    plan: &Plan,
    source: Option<&engine::MapSourceInfo>,
) -> io::Result<()> {
    let credit = match source {
        Some(s) => s.credit.as_str(),
        None if plan.profile().activity == Activity::Direct => "",
        None => "© OpenStreetMap contributors (ODbL)",
    };
    write!(
        out,
        r#"{{"profile":"{}","pace":{},"model":"{}","estimate":"{}","elevation_available":{},"attribution":{},"legs":["#,
        plan.profile().activity.id(),
        plan.profile().pace,
        plan.profile().activity.model(),
        if plan.stats().flat_fallback_m == 0. {
            "terrain"
        } else if plan.stats().flat_fallback_m < plan.stats().distance_m {
            "partial terrain"
        } else {
            "flat speed"
        },
        plan.stats().flat_fallback_m < plan.stats().distance_m,
        serde_json::Value::from(credit)
    )?;
    let mut complete = true;
    for (i, leg) in plan.legs().iter().enumerate() {
        if i > 0 {
            write!(out, ",")?
        }
        match leg.status {
            Status::Failed(reason) => {
                let reason = plan.profile().activity.failure(reason);
                write!(
                    out,
                    r#"{{"status":"failed","reason":"{reason}","geometry":[]}}"#
                )?;
                complete = false;
                continue;
            }
            Status::Routed => write!(out, r#"{{"status":"routed","#)?,
            Status::Straight => write!(out, r#"{{"status":"straight","#)?,
        }
        metrics(out, leg.stats)?;
        write!(out, r#","geometry":["#)?;
        for (i, p) in leg.geometry.iter().enumerate() {
            if i > 0 {
                write!(out, ",")?
            }
            write!(out, "[{},{}]", p.lat(), p.lon())?;
        }
        write!(out, "]}}")?;
    }
    write!(out, r#"],"complete":{complete}"#)?;
    if let Some(s) = source {
        write!(
            out,
            r#","source":{}"#,
            serde_json::Value::from(s.description.as_str())
        )?;
    }
    if complete {
        write!(out, ",")?;
        metrics(out, plan.stats())?
    }
    writeln!(out, "}}")
}
