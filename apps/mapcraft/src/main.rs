#![forbid(unsafe_code)]
mod snapshot;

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
const USAGE: &str = "mapcraft [--center lat,lon] [--zoom z] [--tiles <XYZ directory>] [--snapshot <png>] [--dark] [--cache-mib <limit>]";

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
    let mut center = String::from("44.39,7.55");
    let mut zoom = 13.;
    let mut local = None;
    let mut output = None;
    let mut dark = false;
    let mut cap = 256_u64;
    while let Some(flag) = args.next() {
        match flag.to_str() {
            Some("--center") => {
                center = args.next().ok_or(USAGE)?.into_string().map_err(|_| USAGE)?
            }
            Some("--zoom") => zoom = args.next().ok_or(USAGE)?.to_str().ok_or(USAGE)?.parse()?,
            Some("--tiles") => local = Some(PathBuf::from(args.next().ok_or(USAGE)?)),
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
    let (lat, lon) = center.split_once(',').ok_or(USAGE)?;
    let center =
        Coord::new(lat.trim().parse()?, lon.trim().parse()?).ok_or("invalid WGS84 position")?;
    let camera = Camera::new(center, zoom).ok_or("zoom must be between 0 and 22")?;
    let home = env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    let config = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|p| p.join(".config")));
    let storage = env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| home.map(|p| p.join(".cache")));
    let (source, cache) = if let Some(root) = local {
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
        let source = if let Ok(template) = env::var("MAPCRAFT_TILE_URL") {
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
    let app = Desktop::new(camera, source, cache, settings)?;
    if let Some(output) = output {
        return snapshot::save(app, &output, dark);
    }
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
