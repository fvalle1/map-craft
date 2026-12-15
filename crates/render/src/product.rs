//! Bridge between the desktop vector source and the shared product reader.
use super::{Coord, Data, Feature, Kind, Map, View};
use gmap::{FeatureKind, Font, Limits, MapSource, Theme, TileView};
use image::RgbaImage;
use std::{io, path::Path, sync::LazyLock};

static FONT: LazyLock<Option<Font>> =
    LazyLock::new(|| gmap::find_system_font().and_then(|path| Font::load(&path).ok()));

fn coordinate((lon, lat): (f64, f64)) -> io::Result<Coord> {
    Coord::new(lat, (lon + 180.).rem_euclid(360.) - 180.)
        .ok_or_else(|| io::Error::other("Invalid map coordinate"))
}

pub(super) fn open(path: &Path) -> io::Result<Map> {
    let source = MapSource::open(path).map_err(io::Error::other)?;
    let bounds = source
        .initial_bounds()
        .ok_or_else(|| io::Error::other("Missing map bounds"))?;
    let center = coordinate(bounds.center())?;
    let mut credit = source
        .credit()
        .unwrap_or("Local vector map · attribution unavailable")
        .to_owned();
    if !source.skipped().is_empty() {
        credit.push_str(" · Some map tiles could not be opened");
    }
    if FONT.is_none() {
        credit.push_str(" · No font for labels");
    }
    Ok(Map {
        data: Data::Product(Box::new(source)),
        center,
        credit,
    })
}

fn check(errors: &[String], truncated: bool) -> io::Result<()> {
    if let Some(reason) = errors.first() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, reason.clone()));
    }
    if truncated {
        return Err(io::Error::other("Too much detail, zoom in"));
    }
    Ok(())
}

pub(super) fn tile(map: &MapSource, view: View) -> io::Result<RgbaImage> {
    let rendered = TileView::new(view.z, view.x, view.y)
        .and_then(|tile| tile.render(map, &Theme::default(), FONT.as_ref()))
        .map_err(io::Error::other)?;
    let stats = &rendered.stats;
    check(&stats.errors, stats.truncated)?;
    if stats.no_level {
        return Err(io::Error::other("No map data at this scale"));
    }
    if !stats.in_coverage && !stats.drew_anything() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "No vector coverage here",
        ));
    }
    // The built-in theme has an opaque background, so premultiplied RGBA
    // can go straight to the tile worker.
    RgbaImage::from_raw(rendered.width(), rendered.height(), rendered.into_rgba())
        .ok_or_else(|| io::Error::other("Invalid vector tile size"))
}

// Keep Map::features available to callers using the desktop's simpler
// categories. Painting uses the original object types directly.
pub(super) fn features(map: &MapSource, view: View) -> io::Result<Vec<Feature>> {
    let limits = Limits {
        max_vertices: 500_000,
        ..Limits::default()
    };
    let batch = TileView::new(view.z, view.x, view.y)
        .and_then(|tile| tile.features(map, limits))
        .map_err(io::Error::other)?;
    check(&batch.errors, batch.truncated)?;
    batch
        .items
        .into_iter()
        .map(|f| {
            let kind = match (f.kind, f.typ) {
                (FeatureKind::Point, _) => Kind::Point,
                (FeatureKind::Area, 0x28 | 0x29 | 0x32 | 0x3b..=0x42 | 0x44..=0x49 | 0x4c) => {
                    Kind::Lake
                }
                (FeatureKind::Area, 0x14..=0x1f | 0x50) => Kind::Forest,
                (FeatureKind::Area, _) => Kind::Land,
                (FeatureKind::Line, 0x20..=0x25) => Kind::Contour,
                (FeatureKind::Line, 0x15 | 0x18 | 0x1f | 0x26) => Kind::Stream,
                (FeatureKind::Line, 0x0a | 0x16 | 0x0d | 0x0e) => Kind::Trail,
                (FeatureKind::Line, _) => Kind::Road,
            };
            Ok(Feature {
                kind,
                points: f.lon_lat().map(coordinate).collect::<io::Result<_>>()?,
                label: f.label.unwrap_or_default(),
            })
        })
        .collect()
}
