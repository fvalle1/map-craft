//! A size-capped disk cache of rendered tiles (PNG). It holds only rendered images, never
//! the source map, and it can be cleared at any time.

use crate::error::{Result, io_err};
use crate::map::MapSource;
use crate::style::Theme;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Bumped whenever the drawing changes, so old tiles are not reused.
const RENDER_VERSION: u32 = 1;
const EXT: &str = "tile.png";

#[derive(Clone, Debug)]
pub struct TileCache {
    dir: PathBuf,
    max_bytes: u64,
}

/// The default cache folder for rendered map tiles, per platform.
pub fn default_cache_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let base = if cfg!(target_os = "macos") {
        home.map(|h| h.join("Library/Caches"))
    } else if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| home.map(|h| h.join(".cache")))
    }?;
    Some(base.join("MapCraft").join("map-tiles"))
}

fn fnv(data: &[u8], mut h: u64) -> u64 {
    for &b in data {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

impl TileCache {
    /// A cache in `dir`, holding at most `max_bytes` of tiles.
    pub fn new(dir: impl Into<PathBuf>, max_bytes: u64) -> Result<Self> {
        let dir = dir.into();
        fs::create_dir_all(&dir).map_err(|e| io_err(&dir, e))?;
        Ok(Self { dir, max_bytes })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The key of a tile: the map (path, and size and time of its files' folder), the style,
    /// and the tile.
    pub(crate) fn key(
        &self,
        map: &MapSource,
        z: u8,
        x: u32,
        y: u32,
        theme: &Theme,
        labels: bool,
    ) -> String {
        let stamp = fs::metadata(map.path())
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        let id = format!(
            "{}|{stamp}|{}|{RENDER_VERSION}|{:?}|{labels}",
            map.path().display(),
            map.tile_count(),
            theme
        );
        format!(
            "{:016x}-{z}-{x}-{y}",
            fnv(id.as_bytes(), 0xcbf2_9ce4_8422_2325)
        )
    }

    fn file(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{key}.{EXT}"))
    }

    pub fn get(&self, key: &str) -> Option<Vec<u8>> {
        fs::read(self.file(key)).ok()
    }

    pub fn put(&self, key: &str, png: &[u8]) -> Result<()> {
        let path = self.file(key);
        let tmp = self.dir.join(format!("{key}.{}.tmp", std::process::id()));
        fs::write(&tmp, png).map_err(|e| io_err(&tmp, e))?;
        fs::rename(&tmp, &path).map_err(|e| io_err(&path, e))?;
        self.trim()
    }

    fn entries(&self) -> Vec<(PathBuf, u64, SystemTime)> {
        let Ok(dir) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        dir.flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(EXT))
            .filter_map(|e| {
                let m = e.metadata().ok()?;
                Some((
                    e.path(),
                    m.len(),
                    m.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                ))
            })
            .collect()
    }

    /// Bytes of tiles held.
    pub fn size(&self) -> u64 {
        self.entries().iter().map(|e| e.1).sum()
    }

    /// Removes the oldest tiles until the cache fits its cap.
    fn trim(&self) -> Result<()> {
        let mut entries = self.entries();
        let mut total: u64 = entries.iter().map(|e| e.1).sum();
        if total <= self.max_bytes {
            return Ok(());
        }
        entries.sort_by_key(|e| e.2);
        for (path, len, _) in entries {
            if total <= self.max_bytes {
                break;
            }
            fs::remove_file(&path).map_err(|e| io_err(&path, e))?;
            total = total.saturating_sub(len);
        }
        Ok(())
    }

    /// Deletes every cached tile (only the cache's own files).
    pub fn clear(&self) -> Result<usize> {
        let entries = self.entries();
        for (path, _, _) in &entries {
            fs::remove_file(path).map_err(|e| io_err(path, e))?;
        }
        Ok(entries.len())
    }
}
