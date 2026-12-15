//! Opening a map (a `.gmap` bundle or an `.img` file) and querying the objects in a view.
//!
//! Opening reads only the TRE header of each tile (bounds and levels). A tile's
//! subdivision table is read the first time the tile is drawn and kept in a small LRU, and
//! only subdivisions that intersect the view, at the level for the requested resolution,
//! are read from RGN. Memory is bounded by [`Limits`] and the LRU size, whatever the map.

use crate::bundle::{self, BundleInfo, list_dir, safe_child};
use crate::bytes::units_to_deg;
use crate::error::{Error, Result, format};
use crate::img::{TileParts, read_img};
use crate::lbl::{Labels, LblHeader, NetHeader, read_lbl_header, read_net_header};
use crate::part::Part;
use crate::rgn::{self, Kind, RawObject, Want};
use crate::tre::{self, Level, Subdiv, TreHeader};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// A lon/lat box in degrees. `east` may pass 180° for a box across the antimeridian.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub west: f64,
    pub south: f64,
    pub east: f64,
    pub north: f64,
}

impl Rect {
    pub fn union(self, o: Rect) -> Rect {
        Rect {
            west: self.west.min(o.west),
            south: self.south.min(o.south),
            east: self.east.max(o.east),
            north: self.north.max(o.north),
        }
    }

    fn overlaps(self, o: Rect) -> bool {
        self.west <= o.east && o.west <= self.east && self.south <= o.north && o.south <= self.north
    }

    /// Overlap, also with `o` one turn east or west.
    pub fn intersects(self, o: Rect) -> bool {
        [0.0, 360.0, -360.0].iter().any(|&d| {
            self.overlaps(Rect {
                west: o.west + d,
                east: o.east + d,
                ..o
            })
        })
    }

    pub fn contains(self, lon: f64, lat: f64) -> bool {
        lat >= self.south
            && lat <= self.north
            && [0.0, 360.0, -360.0]
                .iter()
                .any(|d| lon + d >= self.west && lon + d <= self.east)
    }

    pub fn center(self) -> (f64, f64) {
        (
            (self.west + self.east) / 2.0,
            (self.south + self.north) / 2.0,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FeatureKind {
    Point,
    Line,
    Area,
}

/// A map object in a view.
#[derive(Clone, Debug, PartialEq)]
pub struct Feature {
    pub kind: FeatureKind,
    /// The object type as stored in the map (extended types are 0x10000 and up).
    pub typ: u32,
    /// The decoded label, including any grade annotations in the name.
    pub label: Option<String>,
    /// Raw NET1 offset for road lines, even when the name cannot be decoded.
    pub net_offset: Option<u32>,
    /// Index into the source's tile list, for identifying tile boundaries.
    pub tile: usize,
    /// Vertices in map units (2^24 per turn): (longitude, latitude).
    pub units: Vec<(i32, i32)>,
}

impl Feature {
    /// Convert one integer vertex to longitude and latitude in degrees.
    pub fn degrees((x, y): (i32, i32)) -> (f64, f64) {
        (units_to_deg(x.into()), units_to_deg(y.into()))
    }

    /// Vertices in degrees (longitude, latitude).
    pub fn lon_lat(&self) -> impl Iterator<Item = (f64, f64)> + '_ {
        self.units.iter().copied().map(Self::degrees)
    }
}

/// Caps on one query, so memory stays bounded whatever the map and view.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_features: usize,
    pub max_vertices: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_features: 400_000,
            max_vertices: 4_000_000,
        }
    }
}

/// The objects found in a view.
#[derive(Debug, Default)]
pub struct Features {
    pub items: Vec<Feature>,
    pub vertices: usize,
    /// A limit was hit: some objects were left out.
    pub truncated: bool,
    /// The view touches the map's coverage.
    pub in_coverage: bool,
    pub tiles_read: usize,
    pub subdivs_read: usize,
    /// Tiles that could not be read, with the reason.
    pub errors: Vec<String>,
    /// No tile had a level for this resolution (zoom in or out to see the map).
    pub no_level: bool,
}

/// A tile as listed by [`MapSource::tiles`].
#[derive(Clone, Debug)]
pub struct TileSummary {
    pub name: String,
    pub bounds: Rect,
    pub levels: Vec<Level>,
    pub basemap: bool,
    /// Subfile types present (TRE, RGN, LBL, NET, NOD, DEM, ...).
    pub subfiles: Vec<String>,
}

struct Tile {
    name: String,
    parts: BTreeMap<String, Part>,
    header: TreHeader,
    basemap: bool,
}

struct TileIndex {
    subdivs: Vec<Subdiv>,
    lbl: Option<LblHeader>,
    label_error: Option<String>,
    net: Option<NetHeader>,
}

/// Parsed tile indexes kept in memory at once.
const INDEX_CACHE: usize = 48;

/// An opened map: its product info and tile index. Reading is lazy and read-only.
pub struct MapSource {
    path: PathBuf,
    network_files: bool,
    info: BundleInfo,
    tiles: Vec<Tile>,
    /// Tiles skipped at open, with the reason.
    skipped: Vec<String>,
    index: Mutex<Vec<(usize, Arc<TileIndex>)>>,
}

impl std::fmt::Debug for MapSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MapSource")
            .field("path", &self.path)
            .field("tiles", &self.tiles.len())
            .finish()
    }
}

impl MapSource {
    /// Opens a `.gmap` bundle folder or an `.img` file, reading only tile headers.
    pub fn open(path: &Path) -> Result<Self> {
        if !bundle::outside_app(path)? {
            return Err(Error::Unsupported(
                "maps inside an application bundle are not used".into(),
            ));
        }
        let mut skipped = Vec::new();
        let (info, groups) = if path.is_dir() {
            open_bundle(path, &mut skipped)?
        } else if path.is_file() {
            let name = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let info = BundleInfo {
                name,
                ..BundleInfo::default()
            };
            let groups = read_img(path)?.into_iter().map(|t| (t, false)).collect();
            (info, groups)
        } else {
            return Err(format("expected a map folder or regular file"));
        };
        let mut tiles = Vec::new();
        for (group, basemap) in groups {
            match open_tile(&group.parts) {
                Ok(Some(header)) => tiles.push(Tile {
                    name: group.name,
                    parts: group.parts,
                    header,
                    basemap,
                }),
                Ok(None) => {}
                Err(e) => skipped.push(format!("{}: {e}", group.name)),
            }
        }
        if tiles.is_empty() {
            return Err(match skipped.first() {
                Some(reason) => format(format!("no readable map tile ({reason})")),
                None => format("no map tile found"),
            });
        }
        Ok(Self {
            path: path.to_path_buf(),
            network_files: tiles
                .iter()
                .any(|t| !t.basemap && t.parts.contains_key("NET")),
            info,
            tiles,
            skipped,
            index: Mutex::new(Vec::new()),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn info(&self) -> &BundleInfo {
        &self.info
    }

    pub fn name(&self) -> &str {
        &self.info.name
    }

    /// First source notice, if the product supplies one.
    pub fn credit(&self) -> Option<&str> {
        self.tiles
            .iter()
            .map(|t| t.header.credit.as_str())
            .find(|s| !s.is_empty())
    }

    /// Start on a real tile even when separate regions leave a gap in the middle.
    pub fn initial_bounds(&self) -> Option<Rect> {
        self.tiles
            .iter()
            .find(|t| !t.basemap)
            .or_else(|| self.tiles.first())
            .map(|t| t.header.bounds)
    }

    /// Tiles that could not be opened, with the reason.
    pub fn skipped(&self) -> &[String] {
        &self.skipped
    }

    pub fn tile_count(&self) -> usize {
        self.tiles.iter().filter(|t| !t.basemap).count()
    }

    pub fn tile_bounds(&self, index: usize) -> Option<Rect> {
        self.tiles.get(index).map(|t| t.header.bounds)
    }

    /// Only detail tiles can supply the network. The RGN flag on each line
    /// determines actual coverage, even for products with a nearly empty NET.
    pub fn has_network_files(&self) -> bool {
        self.network_files
    }

    pub fn has_basemap(&self) -> bool {
        self.tiles.iter().any(|t| t.basemap)
    }

    pub fn tiles(&self) -> Vec<TileSummary> {
        self.tiles
            .iter()
            .map(|t| TileSummary {
                name: t.name.clone(),
                bounds: t.header.bounds,
                levels: t.header.levels.clone(),
                basemap: t.basemap,
                subfiles: t.parts.keys().cloned().collect(),
            })
            .collect()
    }

    /// The union of the detail tiles' bounds (or of all tiles if there are only overviews).
    pub fn coverage(&self) -> Option<Rect> {
        let detail = self.tiles.iter().filter(|t| !t.basemap);
        let any_detail = self.tiles.iter().any(|t| !t.basemap);
        let mut it: Box<dyn Iterator<Item = &Tile>> = if any_detail {
            Box::new(detail)
        } else {
            Box::new(self.tiles.iter())
        };
        let first = it.next()?.header.bounds;
        Some(it.fold(first, |acc, t| acc.union(t.header.bounds)))
    }

    /// Paths of the files the map is read from (for change checks).
    pub fn files(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = self
            .tiles
            .iter()
            .flat_map(|t| t.parts.values().map(|p| p.path.as_ref().clone()))
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// Number of tile indexes currently held in memory (at most a fixed bound).
    pub fn cached_indexes(&self) -> usize {
        self.index.lock().map(|g| g.len()).unwrap_or(0)
    }

    /// The objects in `view` at resolution `bits` (1-24; 24 is the finest).
    pub fn features(&self, view: Rect, bits: u8, limits: Limits) -> Result<Features> {
        let mut out = Features::default();
        let in_view: Vec<usize> = (0..self.tiles.len())
            .filter(|&i| {
                self.tiles
                    .get(i)
                    .is_some_and(|t| t.header.bounds.intersects(view))
            })
            .collect();
        let detail_in_view = in_view
            .iter()
            .filter_map(|&i| self.tiles.get(i))
            .filter(|t| !t.basemap);
        out.in_coverage = in_view
            .iter()
            .filter_map(|&i| self.tiles.get(i))
            .any(|t| !t.basemap || !self.tiles.iter().any(|d| !d.basemap));
        let detail_has_level = detail_in_view
            .clone()
            .any(|t| t.header.level_for(bits).is_some());
        let has_basemap = self.has_basemap();
        let mut plan = Vec::new();
        for &i in &in_view {
            let Some(t) = self.tiles.get(i) else { continue };
            let level = if t.basemap {
                if detail_has_level {
                    None
                } else {
                    t.header.level_for(bits).or_else(|| t.header.coarsest())
                }
            } else if has_basemap {
                t.header.level_for(bits)
            } else {
                t.header.level_for(bits).or_else(|| t.header.coarsest())
            };
            if let Some(level) = level {
                plan.push((i, level));
            }
        }
        out.no_level = !in_view.is_empty() && plan.is_empty();
        // overview first, so detail objects come after it
        plan.sort_by_key(|&(i, _)| self.tiles.get(i).is_some_and(|t| !t.basemap));
        for (i, level) in plan {
            if out.truncated {
                break;
            }
            if let Err(e) = self.read_tile(i, level, view, limits, &mut out, false) {
                let name = self.tiles.get(i).map_or("?", |t| t.name.as_str());
                out.errors.push(format!("{name}: {e}"));
            }
        }
        Ok(out)
    }

    /// Read only NET-backed lines in the finest non-inherited detail level.
    /// An incomplete graph could be misleading, so fail on read errors or caps.
    pub fn network_lines(&self, view: Rect, limits: Limits) -> Result<Features> {
        let mut out = Features::default();
        for (i, tile) in self.tiles.iter().enumerate() {
            if tile.basemap || !tile.header.bounds.intersects(view) {
                continue;
            }
            out.in_coverage = true;
            if let Some(level) = tile.header.level_for(24) {
                self.read_tile(i, level, view, limits, &mut out, true)?;
            }
            if out.truncated {
                return Err(format("Too many map roads. Choose a smaller area."));
            }
            if let Some(message) = out.errors.first() {
                return Err(format(message.clone()));
            }
        }
        Ok(out)
    }

    fn tile_index(&self, i: usize) -> Result<Arc<TileIndex>> {
        if let Ok(mut cache) = self.index.lock()
            && let Some(pos) = cache.iter().position(|(k, _)| *k == i)
        {
            let entry = cache.remove(pos);
            let idx = entry.1.clone();
            cache.push(entry);
            return Ok(idx);
        }
        let tile = self.tiles.get(i).ok_or_else(|| format("no such tile"))?;
        let part = |k: &str| tile.parts.get(k);
        let tre_part = part("TRE").ok_or_else(|| format("no TRE"))?;
        let rgn_part = part("RGN").ok_or_else(|| format("no RGN"))?;
        let rgn = tre::read_rgn_header(&mut rgn_part.open()?)?;
        let subdivs = tre::read_subdivs(&mut tre_part.open()?, &tile.header, &rgn)?;
        // A tile without readable labels still draws.
        let (lbl, label_error) = match part("LBL")
            .map(|p| p.open().and_then(|mut r| read_lbl_header(&mut r)))
            .transpose()
        {
            Ok(header) => (header.flatten(), None),
            Err(e) => (None, Some(e.to_string())),
        };
        let net = part("NET").and_then(|p| p.open().and_then(|mut r| read_net_header(&mut r)).ok());
        let idx = Arc::new(TileIndex {
            subdivs,
            lbl,
            label_error,
            net,
        });
        if let Ok(mut cache) = self.index.lock() {
            if cache.len() >= INDEX_CACHE {
                cache.remove(0);
            }
            cache.push((i, idx.clone()));
        }
        Ok(idx)
    }

    fn read_tile(
        &self,
        i: usize,
        level: Level,
        view: Rect,
        limits: Limits,
        out: &mut Features,
        network: bool,
    ) -> Result<()> {
        let tile = self.tiles.get(i).ok_or_else(|| format("no such tile"))?;
        let idx = self.tile_index(i)?;
        if let Some(reason) = &idx.label_error {
            out.errors.push(format!("{}: {reason}", tile.name));
        }
        let rgn_part = tile.parts.get("RGN").ok_or_else(|| format("no RGN"))?;
        let mut rgn = rgn_part.open()?;
        let lbl_part = tile.parts.get("LBL");
        let net_part = tile.parts.get("NET");
        let mut labels = match (lbl_part, idx.lbl) {
            (Some(p), Some(h)) => {
                let net = match (net_part, idx.net) {
                    (Some(np), Some(nh)) => np.open().ok().map(|r| (r, nh)),
                    _ => None,
                };
                Some(Labels::new(p.open()?, h, net))
            }
            _ => None,
        };
        out.tiles_read += 1;
        let want = Want {
            points: !network,
            lines: true,
            polygons: !network,
        };
        let mut raw = Vec::new();
        for s in idx
            .subdivs
            .iter()
            .filter(|s| s.level == level.level && s.bounds.intersects(view))
        {
            raw.clear();
            if s.rgn.len() > 0 {
                let data = rgn.read(s.rgn.start, s.rgn.len())?;
                rgn::decode_classic(s, &data, want, &mut raw);
            }
            for (sec, kind) in [
                (s.polygons2, Kind::Polygon),
                (s.lines2, Kind::Line),
                (s.points2, Kind::Point),
            ] {
                if sec.len() > 0 && (!network || kind == Kind::Line) {
                    let data = rgn.read(sec.start, sec.len())?;
                    rgn::decode_extended(s, &data, kind, &mut raw);
                }
            }
            out.subdivs_read += 1;
            for obj in raw.drain(..) {
                let net_offset = match (obj.kind, obj.label) {
                    (Kind::Line, rgn::Label::Net(offset)) => Some(offset),
                    _ if network => continue,
                    _ => None,
                };
                if !Self::keep(&obj, view) {
                    continue;
                }
                if out.items.len() >= limits.max_features
                    || out.vertices + obj.coords.len() > limits.max_vertices
                {
                    out.truncated = true;
                    return Ok(());
                }
                let label = labels.as_mut().and_then(|l| l.get(obj.label));
                out.vertices += obj.coords.len();
                out.items.push(Feature {
                    kind: match obj.kind {
                        Kind::Point => FeatureKind::Point,
                        Kind::Line => FeatureKind::Line,
                        Kind::Polygon => FeatureKind::Area,
                    },
                    typ: obj.typ,
                    label,
                    net_offset,
                    tile: i,
                    units: obj.coords,
                });
            }
        }
        Ok(())
    }

    fn keep(obj: &RawObject, view: Rect) -> bool {
        match obj.kind {
            Kind::Point => obj.coords.first().is_some_and(|&(x, y)| {
                view.contains(units_to_deg(x.into()), units_to_deg(y.into()))
            }),
            _ => bbox_units(&obj.coords).is_some_and(|b| b.intersects(view)),
        }
    }
}

fn bbox_units(c: &[(i32, i32)]) -> Option<Rect> {
    let (mut w, mut s) = *c.first()?;
    let (mut e, mut n) = (w, s);
    for &(x, y) in c {
        w = w.min(x);
        e = e.max(x);
        s = s.min(y);
        n = n.max(y);
    }
    Some(Rect {
        west: units_to_deg(w.into()),
        south: units_to_deg(s.into()),
        east: units_to_deg(e.into()),
        north: units_to_deg(n.into()),
    })
}

/// Reads a tile's TRE header. `Ok(None)` for groups that are not map tiles (e.g. a search
/// index or a TYP file inside an `.img`).
fn open_tile(parts: &BTreeMap<String, Part>) -> Result<Option<TreHeader>> {
    let (Some(tre), Some(_)) = (parts.get("TRE"), parts.get("RGN")) else {
        return Ok(None);
    };
    tre::read_header(&mut tre.open()?).map(Some)
}

type Groups = Vec<(TileParts, bool)>;

fn open_bundle(path: &Path, skipped: &mut Vec<String>) -> Result<(BundleInfo, Groups)> {
    // Older unpacked products accepted by the desktop can lack a manifest.
    // Only infer product folders for a missing file, never for a malformed one.
    let info = match bundle::read_info(path) {
        Err(Error::Io { source, .. })
            if source.kind() == std::io::ErrorKind::NotFound
                && path
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("gmap")) =>
        {
            let products = list_dir(path)?
                .into_iter()
                .filter(|p| p.is_dir())
                .filter_map(|p| {
                    Some(bundle::SubProduct {
                        directory: p.file_name()?.to_str()?.to_owned(),
                        ..Default::default()
                    })
                })
                .collect();
            BundleInfo {
                products,
                ..Default::default()
            }
        }
        other => other?,
    };
    let mut groups = Vec::new();
    for product in &info.products {
        let Some(dir) = safe_child(path, &product.directory) else {
            skipped.push("missing or unsafe product directory".into());
            continue;
        };
        for entry in list_dir(&dir)? {
            if entry.is_dir() {
                let name = entry
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let basemap = product
                    .basemap
                    .as_deref()
                    .is_some_and(|b| b.eq_ignore_ascii_case(&name));
                match loose_tiles(&entry) {
                    Ok(tiles) => groups.extend(tiles.into_iter().map(|t| (t, basemap))),
                    Err(e) => skipped.push(format!("{name}: {e}")),
                }
            } else if entry
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("img"))
            {
                match read_img(&entry) {
                    Ok(tiles) => groups.extend(tiles.into_iter().map(|t| (t, false))),
                    Err(e) => skipped.push(format!("{}: {e}", entry.display())),
                }
            }
        }
    }
    if info.products.is_empty() {
        return Err(format("Info.xml lists no map product"));
    }
    Ok((info, groups))
}

/// Groups the loose subfiles of a tile folder (`NAME.TRE`, `NAME.RGN`, ...) by name.
fn loose_tiles(dir: &Path) -> Result<Vec<TileParts>> {
    let mut by_name: BTreeMap<String, TileParts> = BTreeMap::new();
    for file in list_dir(dir)? {
        let (Some(stem), Some(ext)) = (file.file_stem(), file.extension()) else {
            continue;
        };
        let kind = ext.to_string_lossy().to_ascii_uppercase();
        if kind.len() != 3 || !kind.chars().all(|c| c.is_ascii_alphanumeric()) {
            continue;
        }
        let Ok(meta) = std::fs::metadata(&file) else {
            continue;
        };
        if !meta.is_file() || meta.len() > u64::from(u32::MAX) {
            continue;
        }
        let name = stem.to_string_lossy().into_owned();
        let group = by_name.entry(name.clone()).or_insert_with(|| TileParts {
            name,
            ..TileParts::default()
        });
        group.parts.insert(
            kind,
            Part {
                path: Arc::new(file.clone()),
                offset: 0,
                size: meta.len() as u32,
                xor: 0,
            },
        );
    }
    if by_name.values().any(|t| t.parts.contains_key("GMP")) {
        return Err(Error::Unsupported("NT-format map (GMP subfiles)".into()));
    }
    Ok(by_name.into_values().collect())
}
