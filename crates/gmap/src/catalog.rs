//! Read-only installed product summaries. Keep headers out of the UI and never
//! hold a tile reader or an open file handle in the discovery cache.
use crate::{MapSource, Rect, bundle};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::SystemTime;

#[derive(Clone, Debug)]
pub struct InstalledMap {
    pub path: PathBuf,
    pub name: String,
    /// Either the union of the detail tile bounds or the reason opening failed.
    pub coverage: Result<Rect, String>,
}

impl InstalledMap {
    fn inspect(path: PathBuf) -> Self {
        // Use the same header-only index as "map list". No feature decoding.
        let (name, coverage) = match MapSource::open(&path) {
            Ok(map) => (
                map.name().to_owned(),
                map.coverage()
                    .ok_or_else(|| "Missing map bounds".to_owned()),
            ),
            Err(error) => {
                // A locked or damaged product can still have a valid product name.
                let name = if bundle::outside_app(&path).unwrap_or(false) {
                    bundle::read_info(&path)
                        .ok()
                        .map(|info| info.name)
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                (name, Err(error.to_string()))
            }
        };
        let name = if name.trim().is_empty() {
            path.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        } else {
            name
        };
        Self {
            path,
            name,
            coverage,
        }
    }
}

struct Folder {
    modified: SystemTime,
    maps: Vec<InstalledMap>,
}

/// Session cache. A folder leaving the search list never invalidates a map
/// that a caller has opened separately.
#[derive(Default)]
pub struct Catalog {
    folders: BTreeMap<PathBuf, Folder>,
}
impl Catalog {
    /// Blocking filesystem work. Call this on a worker thread.
    pub fn scan(&mut self, dirs: &[PathBuf]) -> Vec<InstalledMap> {
        self.folders.retain(|dir, _| dirs.contains(dir));
        let mut maps = Vec::new();
        for dir in dirs {
            if !bundle::outside_app(dir).unwrap_or(false) {
                self.folders.remove(dir);
                continue;
            }
            let modified = std::fs::metadata(dir).and_then(|m| m.modified()).ok();
            if let Some(cached) = self.folders.get(dir)
                && Some(cached.modified) == modified
            {
                maps.extend_from_slice(&cached.maps);
                continue;
            }
            let entries: Vec<_> = bundle::discover(std::slice::from_ref(dir))
                .into_iter()
                .map(InstalledMap::inspect)
                .collect();
            maps.extend_from_slice(&entries);
            if let Some(modified) = modified {
                self.folders.insert(
                    dir.clone(),
                    Folder {
                        modified,
                        maps: entries,
                    },
                );
            } else {
                self.folders.remove(dir);
            }
        }
        maps.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.path.cmp(&b.path)));
        maps.dedup_by(|a, b| a.path == b.path);
        maps
    }
}
