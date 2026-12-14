use geo::{Coord, ElevationSource};
use std::collections::{HashMap, VecDeque};
use std::fs::{self, File};
use std::io::{self, Error, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// One degree square, identified by its southwest corner.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    south: i16,
    west: i16,
}

impl Key {
    fn parse(name: &str) -> Option<Self> {
        let upper = name.to_ascii_uppercase();
        let stem = upper.strip_suffix(".HGT")?;
        let stem = stem
            .strip_suffix(".SRTMGL1")
            .or_else(|| stem.strip_suffix(".SRTMGL3"))
            .map_or(stem, |s| s);
        let [ns @ (b'N' | b'S'), a, b, ew @ (b'E' | b'W'), c, d, e] = *stem.as_bytes() else {
            return None;
        };
        let digit = |b: u8| b.checked_sub(b'0').filter(|n| *n < 10).map(i16::from);
        let south = (10 * digit(a)? + digit(b)?) * if ns == b'S' { -1 } else { 1 };
        let west = (100 * digit(c)? + 10 * digit(d)? + digit(e)?) * if ew == b'W' { -1 } else { 1 };
        ((-90..90).contains(&south) && (-180..180).contains(&west)).then_some(Self { south, west })
    }
}

struct Tile {
    side: usize,
    bytes: Vec<u8>,
}

impl Tile {
    fn read(path: &Path) -> io::Result<Self> {
        let mut file = File::open(path)?;
        let metadata = file.metadata()?;
        let invalid = || {
            Error::new(
                ErrorKind::InvalidData,
                "expected a 1201 or 3601 square HGT grid",
            )
        };
        if !metadata.is_file() {
            return Err(invalid());
        }
        let side = [1201usize, 3601]
            .into_iter()
            .find(|&n| (n * n * 2) as u64 == metadata.len())
            .ok_or_else(invalid)?;
        // An HGT file has no header. Never allocate from an unchecked file size.
        let mut bytes = vec![0; side * side * 2];
        file.read_exact(&mut bytes)?;
        if file.read(&mut [0])? != 0 {
            return Err(invalid());
        }
        Ok(Self { side, bytes })
    }

    fn interpolate(&self, x: f64, y: f64) -> Option<f64> {
        // Coordinates are measured east and south from the northwest post.
        // Round away coordinate conversion noise before testing void neighbours.
        let axis = |f: f64| {
            let grid = f * (self.side - 1) as f64;
            let grid = if (grid - grid.round()).abs() < 1e-9 {
                grid.round()
            } else {
                grid
            };
            (grid.floor() as usize, grid.fract())
        };
        let (col, dx) = axis(x);
        let (row, dy) = axis(y);
        let read = |row: usize, col: usize| {
            let offset = (row * self.side + col) * 2;
            let sample = i16::from_be_bytes(*self.bytes.get(offset..)?.first_chunk()?);
            (sample != i16::MIN).then_some(f64::from(sample))
        };
        // At an exact post or edge a neighbouring void has zero weight.
        let along = |row| {
            let a = read(row, col)?;
            if dx == 0. {
                Some(a)
            } else {
                Some(a + (read(row, col + 1)? - a) * dx)
            }
        };
        let top = along(row)?;
        if dy == 0. {
            Some(top)
        } else {
            Some(top + (along(row + 1)? - top) * dy)
        }
    }
}

/// Read-only index of local 1″ and 3″ HGT files such as N45E007.hgt.
/// A four-tile cache keeps repeated route samples in memory.
pub struct Dem {
    paths: HashMap<Key, PathBuf>,
    tiles: Mutex<VecDeque<(Key, Tile)>>,
}

impl Dem {
    /// Index regular files only, ignoring unrelated names and subdirectories.
    /// Two files for the same square are ambiguous and rejected.
    pub fn open(directory: impl AsRef<Path>) -> io::Result<Self> {
        let mut paths = HashMap::new();
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let Some(key) = entry.file_name().to_str().and_then(Key::parse) else {
                continue;
            };
            if entry.file_type()?.is_file() && paths.insert(key, entry.path()).is_some() {
                return Err(Error::new(ErrorKind::InvalidData, "duplicate HGT tile"));
            }
        }
        Ok(Self {
            paths,
            tiles: Mutex::new(VecDeque::new()),
        })
    }

    /// Missing coverage and voids return Ok(None). At shared posts we can also
    /// read the bordering tile, including the opposite side of the date line.
    pub fn try_elevation_m(&self, point: Coord) -> io::Result<Option<f64>> {
        let lat = point.lat();
        let lon = point.lon();
        let row = lat.floor() as i16;
        let col = lon.floor() as i16;
        let mut tiles = self
            .tiles
            .lock()
            .map_err(|_| Error::other("HGT tile cache unavailable"))?;
        for south in [row, row - 1] {
            let y = f64::from(south + 1) - lat;
            if !(0.0..=1.0).contains(&y) {
                continue;
            }
            for left in [col, col - 1] {
                let x = lon - f64::from(left);
                if !(0.0..=1.0).contains(&x) {
                    continue;
                }
                let west = (left + 180).rem_euclid(360) - 180;
                let key = Key { south, west };
                let Some(path) = self.paths.get(&key) else {
                    continue;
                };
                if let Some(i) = tiles.iter().position(|(id, _)| *id == key) {
                    if let Some(pair) = tiles.remove(i) {
                        tiles.push_front(pair);
                    }
                } else {
                    if tiles.len() == 4 {
                        tiles.pop_back();
                    }
                    tiles.push_front((key, Tile::read(path)?));
                }
                if let Some((_, tile)) = tiles.front()
                    && let Some(height) = tile.interpolate(x, y)
                {
                    return Ok(Some(height));
                }
            }
        }
        Ok(None)
    }
}

impl ElevationSource for Dem {
    fn elevation_m(&self, point: Coord) -> Option<f64> {
        self.try_elevation_m(point).ok().flatten()
    }
}
