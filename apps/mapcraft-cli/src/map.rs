//! `mapcraft-cli map`: list the vector maps found, render a view, clear the tile cache.

use gmap::{Font, MapSource, NOT_DONE_YET, Theme, TileCache, View};
use std::io::{self, Write};
use std::path::PathBuf;
use std::time::Instant;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub const USAGE: &str = "  mapcraft-cli map list [--dir <folder>]...
  mapcraft-cli map render --map <bundle.gmap|file.img> --center lat,lon --zoom z -o <out.png> [--size WxH] [--font <file>]
  mapcraft-cli map cache clear [--cache <folder>]";

pub fn main(args: &[String]) -> Result<()> {
    match args {
        [cmd, rest @ ..] if cmd == "list" => list(rest),
        [cmd, rest @ ..] if cmd == "render" => render(rest),
        [cache, clear, rest @ ..] if cache == "cache" && clear == "clear" => clear_cache(rest),
        _ => Err(format!("Usage\n{USAGE}").into()),
    }
}

fn list(args: &[String]) -> Result<()> {
    let mut dirs = gmap::default_map_dirs();
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--dir" => dirs.push(PathBuf::from(it.next().ok_or("--dir needs a folder")?)),
            other => return Err(format!("unknown option {other}\nUsage\n{USAGE}").into()),
        }
    }
    let mut out = io::stdout().lock();
    let bundles = gmap::discover(&dirs);
    if bundles.is_empty() {
        writeln!(out, "No .gmap bundles found in:")?;
        for d in &dirs {
            writeln!(out, "  {}", d.display())?;
        }
        return Ok(());
    }
    for path in bundles {
        let start = Instant::now();
        match MapSource::open(&path) {
            Ok(map) => {
                writeln!(out, "{}", map.name())?;
                writeln!(out, "  path:     {}", path.display())?;
                if let Some(id) = map.info().id {
                    writeln!(out, "  id:       {id}")?;
                }
                if let Some(c) = map.coverage() {
                    writeln!(
                        out,
                        "  coverage: {:.4}°N {:.4}°E to {:.4}°N {:.4}°E",
                        c.south, c.west, c.north, c.east
                    )?;
                }
                writeln!(
                    out,
                    "  tiles:    {}{}",
                    map.tile_count(),
                    if map.has_basemap() {
                        " + overview map"
                    } else {
                        ""
                    }
                )?;
                if !map.skipped().is_empty() {
                    writeln!(out, "  skipped:  {} unreadable tiles", map.skipped().len())?;
                }
                writeln!(
                    out,
                    "  opened in {:.0} ms",
                    start.elapsed().as_secs_f64() * 1e3
                )?;
            }
            Err(e) => writeln!(out, "{}\n  cannot open: {e}", path.display())?,
        }
    }
    Ok(())
}

fn render(args: &[String]) -> Result<()> {
    let (mut map, mut center, mut zoom, mut out, mut size, mut font) =
        (None, None, None, None, (1024u32, 768u32), None);
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let mut value = || it.next().ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "--map" => map = Some(PathBuf::from(value()?)),
            "--center" => {
                let v = value()?;
                let (lat, lon) = v.split_once(',').ok_or("--center expects lat,lon")?;
                center = Some((lat.trim().parse::<f64>()?, lon.trim().parse::<f64>()?));
            }
            "--zoom" => zoom = Some(value()?.parse::<u8>()?),
            "-o" => out = Some(PathBuf::from(value()?)),
            "--size" => {
                let v = value()?;
                let (w, h) = v.split_once('x').ok_or("--size expects WxH")?;
                size = (w.parse()?, h.parse()?);
            }
            "--font" => font = Some(PathBuf::from(value()?)),
            other => return Err(format!("unknown option {other}\nUsage\n{USAGE}").into()),
        }
    }
    let usage = || format!("Usage\n{USAGE}");
    let (map_path, (lat, lon), zoom, out_path) = (
        map.ok_or_else(usage)?,
        center.ok_or_else(usage)?,
        zoom.ok_or_else(usage)?,
        out.ok_or_else(usage)?,
    );
    let font_path = font.or_else(gmap::find_system_font);
    let font = font_path.as_deref().map(Font::load).transpose()?;
    let start = Instant::now();
    let map = MapSource::open(&map_path)?;
    let opened = start.elapsed();
    let view = View {
        lat,
        lon,
        zoom,
        width: size.0,
        height: size.1,
    };
    let rendered = gmap::render_view(&map, view, &Theme::default(), font.as_ref())?;
    let drawn = start.elapsed() - opened;
    std::fs::write(&out_path, rendered.encode_png()?)?;
    let s = &rendered.stats;
    let mut o = io::stdout().lock();
    writeln!(
        o,
        "Wrote {} ({}x{})",
        out_path.display(),
        view.width,
        view.height
    )?;
    writeln!(
        o,
        "Opened {} in {:.0} ms; drew in {:.0} ms at map resolution {} bits.",
        map.name(),
        opened.as_secs_f64() * 1e3,
        drawn.as_secs_f64() * 1e3,
        s.bits
    )?;
    writeln!(
        o,
        "Drew {} areas, {} lines, {} points, {} labels ({} vertices from {} tiles, {} subdivisions).",
        s.areas, s.lines, s.points, s.labels, s.vertices, s.tiles_read, s.subdivs_read
    )?;
    if !s.in_coverage {
        writeln!(o, "Nothing drawn: the view is outside the map's coverage.")?;
    } else if s.no_level {
        writeln!(
            o,
            "Nothing drawn: the map has no detail level for this zoom; zoom in."
        )?;
    } else if !s.drew_anything() {
        writeln!(o, "Nothing drawn: no map objects in this view.")?;
    }
    if s.truncated {
        writeln!(
            o,
            "Warning: the memory limit was reached; some objects were left out."
        )?;
    }
    if s.labels_skipped_no_font {
        writeln!(o, "Labels not drawn: no font found (pass --font <file>).")?;
    }
    for e in &s.errors {
        writeln!(o, "Warning: {e}")?;
    }
    writeln!(o, "Not done yet:")?;
    for item in NOT_DONE_YET {
        writeln!(o, "  - {item}")?;
    }
    Ok(())
}

fn clear_cache(args: &[String]) -> Result<()> {
    let dir = match args {
        [] => gmap::default_cache_dir().ok_or("no default cache folder; pass --cache <folder>")?,
        [flag, dir] if flag == "--cache" => PathBuf::from(dir),
        _ => return Err(format!("Usage\n{USAGE}").into()),
    };
    if !dir.exists() {
        writeln!(io::stdout().lock(), "No tile cache at {}", dir.display())?;
        return Ok(());
    }
    let n = TileCache::new(&dir, 0)?.clear()?;
    writeln!(
        io::stdout().lock(),
        "Removed {n} cached tiles from {}",
        dir.display()
    )?;
    Ok(())
}
