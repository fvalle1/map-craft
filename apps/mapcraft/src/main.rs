#![forbid(unsafe_code)]
mod snapshot;
mod storage;

use eframe::egui;
use geo::Coord;
use std::{
    env,
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
};
use tiles::{Cache, Source};
use ui::{Camera, Desktop, install_fonts};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const USAGE: &str = "mapcraft [--center lat,lon] [--zoom z] [--graph <path>] [--device-folder <dir>] [--dem <HGT directory>] [--library <path>] [--tiles <XYZ directory> | --cached-map osm|topo | --vector-map <folder.gmap|file.img|network.osm.pbf>] [--snapshot <png>] [--dark] [--cache-mib <limit>]";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let _ = writeln!(io::stderr().lock(), "MapCraft: {e}");
            ExitCode::FAILURE
        }
    }
}
fn run() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let mut center = None;
    let mut zoom = None;
    let mut graph = None;
    let mut dem = None;
    let mut device = None;
    let mut library = None;
    let mut local = None;
    let mut vector = None;
    let mut cached = None;
    let mut output = None;
    let mut dark = false;
    let mut cap = 256_u64;
    while let Some(flag) = args.next() {
        match flag.to_str() {
            Some("--center") => {
                center = Some(args.next().ok_or(USAGE)?.into_string().map_err(|_| USAGE)?)
            }
            Some("--zoom") => {
                zoom = Some(args.next().ok_or(USAGE)?.to_str().ok_or(USAGE)?.parse()?)
            }
            Some("--graph") => graph = Some(PathBuf::from(args.next().ok_or(USAGE)?)),
            Some("--device-folder") => device = Some(PathBuf::from(args.next().ok_or(USAGE)?)),
            Some("--dem") => dem = Some(PathBuf::from(args.next().ok_or(USAGE)?)),
            Some("--library") => library = Some(PathBuf::from(args.next().ok_or(USAGE)?)),
            Some("--vector-map" | "--gmap") => {
                vector = Some(PathBuf::from(args.next().ok_or(USAGE)?))
            }
            Some("--tiles") => local = Some(PathBuf::from(args.next().ok_or(USAGE)?)),
            Some("--cached-map") => {
                cached = Some(match args.next().as_deref().and_then(|s| s.to_str()) {
                    Some("osm") => Source::streets().cache_only(),
                    Some("topo") => Source::topo().cache_only(),
                    _ => return Err(USAGE.into()),
                })
            }
            Some("--snapshot") => output = Some(PathBuf::from(args.next().ok_or(USAGE)?)),
            Some("--dark") => dark = true,
            Some("--cache-mib") => {
                cap = args.next().ok_or(USAGE)?.to_str().ok_or(USAGE)?.parse()?
            }
            Some("--help" | "-h") => {
                writeln!(io::stdout().lock(), "{USAGE}")?;
                return Ok(());
            }
            _ => return Err(USAGE.into()),
        }
    }
    let center = if let Some(position) = center {
        let (lat, lon) = position.split_once(',').ok_or(USAGE)?;
        Some(Coord::new(lat.trim().parse()?, lon.trim().parse()?).ok_or("invalid WGS84 position")?)
    } else {
        None
    };
    if zoom.is_some_and(|z| !(0.0..=22.0).contains(&z)) {
        return Err("invalid zoom".into());
    }
    let home = env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    let config = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|p| p.join(".config")));
    let library_preference = config
        .as_ref()
        .map(|directory| directory.join("mapcraft/library-location"));
    if library.is_none() && output.is_none() {
        library = library_preference
            .as_ref()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .map_or_else(library::default_path, Ok)
            .map(Some)?;
    }
    let storage = env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| home.map(|p| p.join(".cache")));
    if cached.is_some() && (local.is_some() || output.is_none()) {
        return Err("--cached-map requires --snapshot and cannot be combined with --tiles".into());
    }
    let (source, cache) = if let Some(path) = vector {
        if local.is_some() || cached.is_some() {
            return Err("Choose only one base map".into());
        }
        (Source::vector(&path)?, None)
    } else if let Some(root) = local {
        if !root.is_dir() {
            return Err("expected an XYZ directory".into());
        }
        let mut source = Source::local(root);
        if let Ok(credit) = env::var("MAPCRAFT_TILE_ATTRIBUTION")
            && !credit.trim().is_empty()
        {
            source.attribution = credit
        }
        (source, None)
    } else {
        let source = if let Some(source) = cached {
            source
        } else if let Ok(template) = env::var("MAPCRAFT_TILE_URL") {
            let credit = env::var("MAPCRAFT_TILE_ATTRIBUTION")
                .map_err(|_| "custom tiles require MAPCRAFT_TILE_ATTRIBUTION")?;
            if !template.starts_with("https://")
                || !["{z}", "{x}", "{y}"].iter().all(|s| template.contains(s))
                || credit.trim().is_empty()
            {
                return Err("invalid XYZ template or attribution".into());
            }
            Source::web("Custom map", &credit, &template, 19)
        } else {
            Source::streets()
        };
        let root = storage.ok_or("no cache location")?.join("mapcraft/tiles");
        (
            source,
            Some(Cache::new(
                root,
                cap.checked_mul(1024 * 1024).ok_or("invalid cache size")?,
            )?),
        )
    };
    let settings = config
        .filter(|_| output.is_none())
        .map(|p| p.join("mapcraft/layout"));
    let (engine, notice) = storage::open(library.as_deref(), output.is_some())?;
    let saved = engine.view.camera;
    let center = center
        .or_else(|| {
            source
                .vector_center()
                .and_then(|(lat, lon)| Coord::new(lat, lon))
        })
        .or_else(|| Coord::new(saved.lat, saved.lon))
        .ok_or("invalid saved centre")?;
    let camera = Camera::new(
        center,
        zoom.unwrap_or(if source.vector_center().is_some() {
            13.
        } else {
            saved.zoom
        }),
    )
    .ok_or("invalid saved zoom")?;
    let mut app = Desktop::with_engine(engine, camera, source, cache, settings)?;
    if let Some(path) = device {
        app.set_device_folder(&path)?;
    }
    if let Some(path) = dem {
        app.load_dem(&path)
            .map_err(|error| format!("Could not open terrain directory. {error}"))?;
    }
    if let Some(path) = graph {
        app.load_graph(&path)
            .map_err(|error| format!("Could not load routing graph. {error}"))?;
    }
    if let Some(message) = notice {
        app.notify(message);
    }
    if let Some(output) = output {
        return snapshot::save(app, &output, dark);
    }
    app.set_library_location(library, library_preference);
    app.start_map_discovery();
    app.offer_migration();
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280., 800.])
            .with_min_inner_size([760., 480.]),
        ..Default::default()
    };
    eframe::run_native(
        "MapCraft",
        options,
        Box::new(move |cc| {
            install_fonts(&cc.egui_ctx)?;
            if dark {
                cc.egui_ctx.set_theme(egui::Theme::Dark)
            }
            Ok(Box::new(app))
        }),
    )?;
    Ok(())
}
