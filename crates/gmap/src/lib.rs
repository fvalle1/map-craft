#![forbid(unsafe_code)]
//! Reads the user's vector maps in place and draws them as raster tiles.
//!
//! A `.gmap` bundle is a folder with a product description (`Info.xml`) and one folder per
//! map tile, each holding the tile's subfiles (TRE, RGN, LBL, ...). A `.img` file packs the
//! same subfiles into one container. Both are read without copying: only the index (TRE
//! headers) is read when a map opens, and only the subdivisions that cover a view, at the
//! level matching its scale, are decoded when it is drawn.
//!
//! The layout is described in `docs/spec/formats/img-format.md`. The decoders in `img`, `tre`,
//! `rgn` and `lbl` are ported from QMapShack (GPL-3.0-or-later); see each file's header.

mod bundle;
mod bytes;
mod cache;
mod catalog;
mod error;
mod img;
mod lbl;
mod map;
mod part;
mod render;
mod rgn;
mod style;
mod text;
mod tre;

pub use bundle::{BundleInfo, SubProduct, default_map_dirs, discover};
pub use cache::{TileCache, default_cache_dir};
pub use catalog::{Catalog, InstalledMap};
pub use error::{Error, Result};
pub use map::{Feature, FeatureKind, Features, Limits, MapSource, Rect, TileSummary};
pub use render::{RenderStats, Rendered, TileView, View, render_tile, render_view, zoom_to_bits};
pub use style::Theme;
pub use text::{Font, find_system_font};

/// Things the reader and renderer don't do yet. Shown by the CLI so a partial feature is
/// never presented as complete.
pub const NOT_DONE_YET: &[&str] = &[
    "custom TYP styles (a built-in style is used instead)",
    "point symbols (points are drawn as plain markers)",
    "NT-format maps (GMP subfiles) and locked maps",
    "NET/NOD/DEM subfiles are listed but not decoded",
    "MDR search index and TDB product index are not read",
];
