#![forbid(unsafe_code)]
mod command;
mod import_legacy;
mod map;
use geo::Coord;
use route::{Graph, Mode, NoElevation, Plan, Profile, RoutePoint, Stats, Status};
use std::{
    env,
    fs::{self, File},
    io::{self, BufReader, BufWriter, Write},
    path::Path,
    process::ExitCode,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const USAGE:&str="Usage
  mapcraft-cli route build-graph <extract.osm.pbf> -o <graph>
  mapcraft-cli route plan --graph <graph> --profile hiking --via lat,lon --via lat,lon [--via ...] [--json]";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let _ = writeln!(io::stderr().lock(), "mapcraft-cli: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Usage for every subcommand.
fn help() -> String {
    format!(
        "{USAGE}\n{}\n{}\n{}",
        command::USAGE,
        import_legacy::USAGE,
        map::USAGE
    )
}

fn run() -> Result<()> {
    let args: Vec<_> = env::args_os()
        .skip(1)
        .map(|s| s.into_string().map_err(|_| "arguments must be UTF-8"))
        .collect::<std::result::Result<_, _>>()?;
    match args.as_slice() {
        [route, cmd, source, flag, out]
            if route == "route" && cmd == "build-graph" && flag == "-o" =>
        {
            build(source, out)
        }
        [route, cmd, rest @ ..] if route == "route" && cmd == "plan" => plan(rest),
        [cmd, rest @ ..] if cmd == "command" => command::main(rest),
        [cmd, rest @ ..] if cmd == "import-legacy" => import_legacy::main(rest),
        [cmd, rest @ ..] if cmd == "map" => map::main(rest),
        [flag] if flag == "--help" || flag == "-h" => {
            Ok(writeln!(io::stdout().lock(), "{}", help())?)
        }
        _ => Err(help().into()),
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
    let (mut file, mut hiking, mut points, mut json) = (None, false, Vec::new(), false);
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--graph" if file.is_none() => file = Some(args.next().ok_or(USAGE)?),
            "--profile" if !hiking => {
                if args.next().is_none_or(|p| p != "hiking") {
                    return Err("only --profile hiking is supported".into());
                }
                hiking = true;
            }
            "--via" => points.push(parse_point(args.next().ok_or(USAGE)?)?),
            "--json" => json = true,
            _ => return Err(USAGE.into()),
        }
    }
    if !hiking || points.len() < 2 {
        return Err(USAGE.into());
    }
    let graph = Graph::load(&fs::read(file.ok_or(USAGE)?)?)?;
    let profile = Profile::default();
    let mut plan = Plan::new(&graph, &profile, &NoElevation)?;
    for point in points {
        plan.push(RoutePoint::via(point), Mode::Routed)?;
    }
    let mut out = BufWriter::new(io::stdout().lock());
    if json {
        write_json(&mut out, &plan)?;
        out.flush()?
    }
    for (i, leg) in plan.legs().iter().enumerate() {
        if let Status::Failed(reason) = leg.status {
            return Err(format!("leg {} failed: {reason}", i + 1).into());
        }
    }
    if !json {
        let stats = plan.stats();
        writeln!(
            out,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<gpx version="1.1" creator="MapCraft" xmlns="http://www.topografix.com/GPX/1/1">
<rte><desc>Hiking, {:.1} m, estimated {:.0} s at flat speed (pace 1.0). Elevation unavailable. © OpenStreetMap contributors (ODbL).</desc>"#,
            stats.distance_m, stats.seconds
        )?;
        for p in plan.geometry().ok_or("incomplete route")? {
            writeln!(out, r#"<rtept lat="{}" lon="{}"/>"#, p.lat(), p.lon())?;
        }
        writeln!(out, "</rte></gpx>")?;
        out.flush()?;
    }
    Ok(())
}

fn metrics(out: &mut impl Write, s: Stats) -> io::Result<()> {
    write!(
        out,
        r#""distance_m":{},"ascent_m":null,"descent_m":null,"seconds":{}"#,
        s.distance_m, s.seconds
    )
}

fn write_json(out: &mut impl Write, plan: &Plan) -> io::Result<()> {
    write!(
        out,
        r#"{{"profile":"hiking","pace":1.0,"estimate":"flat speed","elevation_available":false,"attribution":"© OpenStreetMap contributors (ODbL)","legs":["#
    )?;
    let mut complete = true;
    for (i, leg) in plan.legs().iter().enumerate() {
        if i > 0 {
            write!(out, ",")?
        }
        // All strings are fixed labels. Only finite numeric data comes from the input.
        match leg.status {
            Status::Failed(reason) => {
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
    if complete {
        write!(out, ",")?;
        metrics(out, plan.stats())?
    }
    writeln!(out, "}}")
}
