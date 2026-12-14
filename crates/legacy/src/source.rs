//! Finding a library folder, copying it somewhere safe, and parsing the copy.

use crate::gdb::{self, Route, Waypoint};
use crate::gfi::{self, Folder, List};
use crate::segments;
use crate::{Error, Issue, Severity};
use geo::Coord;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const DATA: &str = "AllData.gdb";
const FOLDERS: &str = "FolderData.gfi";
const SEGMENTS: &str = "TrackSegments";
/// Larger files are refused rather than read into memory.
const MAX_FILE: u64 = 1024 * 1024 * 1024;
const MAX_SEGMENT_FILES: usize = 200_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackSegment {
    pub points: Vec<Coord>,
    /// Empty, or one entry per point.
    pub elevation: Vec<Option<f64>>,
    /// Empty, or one entry per point (Unix seconds).
    pub times: Vec<Option<i64>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub name: String,
    pub created: Option<i64>,
    pub segments: Vec<TrackSegment>,
    pub key: String,
}

/// Everything read from one library, before it is mapped onto MapCraft's library.
#[derive(Clone, Debug, Default)]
pub struct LegacyData {
    /// The database folder that was read (the original, not the temporary copy).
    pub source: PathBuf,
    pub waypoints: Vec<Waypoint>,
    pub routes: Vec<Route>,
    pub tracks: Vec<Track>,
    pub folders: Vec<Folder>,
    pub lists: Vec<List>,
    pub issues: Vec<Issue>,
}

/// The reference app's default library folder for the current user, if it can be named.
pub fn default_library_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME")
            .map(|home| PathBuf::from(home).join("Library/Application Support/Garmin/BaseCamp"))
    }
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("Garmin").join("BaseCamp"))
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        None
    }
}

/// Where the data of a library lives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Located {
    /// The folder holding `AllData.gdb`.
    pub database: PathBuf,
    /// The library's top folder (holding `Database/`), when `path` was one.
    pub library: Option<PathBuf>,
}

/// Accepts the folder holding `AllData.gdb`, or a library folder with
/// `Database/<version>/AllData.gdb` (the newest version wins).
pub fn locate(path: &Path) -> Result<Located, Error> {
    if path.join(DATA).is_file() {
        return Ok(Located {
            database: path.to_path_buf(),
            library: None,
        });
    }
    let db = path.join("Database");
    let entries = fs::read_dir(&db).map_err(|_| Error::NotFound(path.to_path_buf()))?;
    let mut best: Option<(Vec<u64>, PathBuf)> = None;
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.join(DATA).is_file() {
            continue;
        }
        let version: Vec<u64> = entry
            .file_name()
            .to_string_lossy()
            .split('.')
            .map(|p| p.parse().unwrap_or(0))
            .collect();
        if best.as_ref().is_none_or(|(v, _)| version > *v) {
            best = Some((version, dir));
        }
    }
    let (_, database) = best.ok_or_else(|| Error::NotFound(path.to_path_buf()))?;
    Ok(Located {
        database,
        library: Some(path.to_path_buf()),
    })
}

/// A private temporary folder, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Result<Self, Error> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let base = std::env::temp_dir();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let mut last = None;
        for _ in 0..16 {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir = base.join(format!(
                "mapcraft-legacy-{}-{stamp}-{n}",
                std::process::id()
            ));
            match fs::create_dir(&dir) {
                Ok(()) => return Ok(Self(dir)),
                Err(e) => last = Some(e),
            }
        }
        Err(Error::Io {
            path: base,
            source: last.unwrap_or_else(|| std::io::Error::other("no temporary folder")),
        })
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0); // best effort: it is our own scratch copy
    }
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> Error + '_ {
    move |source| Error::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Make a private copy in memory. Links and oversized files are refused.
fn read_copy(from: &Path) -> Result<Vec<u8>, Error> {
    let meta = fs::symlink_metadata(from).map_err(io(from))?;
    if !meta.file_type().is_file() {
        return Err(Error::Io {
            path: from.to_path_buf(),
            source: std::io::Error::other("not a regular file"),
        });
    }
    if meta.len() > MAX_FILE {
        return Err(Error::Io {
            path: from.to_path_buf(),
            source: std::io::Error::other("the file is too large"),
        });
    }
    fs::read(from).map_err(io(from))
}

fn copy_file(from: &Path, to: &Path) -> Result<(), Error> {
    fs::write(to, read_copy(from)?).map_err(io(to))
}

fn segment_name_ok(name: &str) -> bool {
    !name.is_empty() && name.len() <= 64 && name.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// Preview without creating a temporary directory. Each parser receives a
/// private in-memory copy of its file, including for backup and segment files.
pub fn preview_library(path: &Path) -> Result<LegacyData, Error> {
    let found = locate(path)?;
    let mut data = read_database(&found.database)?;
    data.issues
        .extend(not_imported(&found.database, found.library.as_deref()));
    Ok(data)
}

/// Copies the library to a temporary folder, then reads the copy.
/// The source folder is only ever read.
pub fn read_library(path: &Path) -> Result<LegacyData, Error> {
    let found = locate(path)?;
    let tmp = TempDir::new()?;
    let src = &found.database;
    let mut issues = Vec::new();
    for name in [DATA, FOLDERS, "AllData.gdb.bak", "FolderData.gfi.bak"] {
        let from = src.join(name);
        if from.is_file() {
            copy_file(&from, &tmp.0.join(name))?;
        }
    }
    let seg_dir = src.join(SEGMENTS);
    if seg_dir.is_dir() {
        let to_dir = tmp.0.join(SEGMENTS);
        fs::create_dir(&to_dir).map_err(io(&to_dir))?;
        let mut n = 0;
        for entry in fs::read_dir(&seg_dir).map_err(io(&seg_dir))?.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !segment_name_ok(&name) {
                continue;
            }
            n += 1;
            if n > MAX_SEGMENT_FILES {
                issues.push(Issue {
                    severity: Severity::Partial,
                    subject: SEGMENTS.into(),
                    reason: format!(
                        "more than {MAX_SEGMENT_FILES} segment files; the rest were not read"
                    ),
                });
                break;
            }
            if let Err(e) = copy_file(&entry.path(), &to_dir.join(&name)) {
                issues.push(Issue {
                    severity: Severity::Partial,
                    subject: format!("{SEGMENTS}/{name}"),
                    reason: format!("could not be copied: {e}"),
                });
            }
        }
    }
    let mut data = read_database(&tmp.0)?;
    data.source = src.clone();
    data.issues.splice(0..0, issues);
    data.issues
        .extend(not_imported(src, found.library.as_deref()));
    Ok(data)
}

/// Parses a main file, falling back to the app's `.bak` copy if the main file is damaged.
fn parse_with_backup<T>(
    dir: &Path,
    name: &str,
    parse: fn(&[u8]) -> Result<T, Error>,
    issues: &mut Vec<Issue>,
) -> Result<Option<T>, Error> {
    let main = dir.join(name);
    if !main.is_file() {
        return Ok(None);
    }
    match parse(&read_copy(&main)?) {
        Ok(v) => Ok(Some(v)),
        Err(main_err) => {
            let bak = dir.join(format!("{name}.bak"));
            let backup = if bak.is_file() {
                read_copy(&bak).and_then(|b| parse(&b)).ok()
            } else {
                None
            };
            match backup {
                Some(v) => {
                    issues.push(Issue {
                        severity: Severity::Partial,
                        subject: name.into(),
                        reason: format!(
                            "the file is damaged ({main_err}); its backup copy {name}.bak was \
                             read instead, which may be older"
                        ),
                    });
                    Ok(Some(v))
                }
                None => Err(main_err),
            }
        }
    }
}

/// Parses a database folder in place. [`read_library`] calls this on its private copy.
pub fn read_database(dir: &Path) -> Result<LegacyData, Error> {
    let mut issues = Vec::new();
    let all = parse_with_backup(dir, DATA, gdb::parse, &mut issues)?
        .ok_or_else(|| Error::NotFound(dir.to_path_buf()))?;
    let folders = parse_with_backup(dir, FOLDERS, gfi::parse, &mut issues)?;
    issues.extend(all.issues);
    let folders = match folders {
        Some(f) => {
            issues.extend(f.issues.iter().cloned());
            f
        }
        None => {
            issues.push(Issue {
                severity: Severity::Partial,
                subject: FOLDERS.into(),
                reason: "the file is missing, so no lists or folders were found".into(),
            });
            gfi::FolderData::default()
        }
    };
    let has_tracks = !all.tracks.is_empty();
    let mut tracks = Vec::with_capacity(all.tracks.len());
    let mut with_sensors = 0;
    for t in all.tracks {
        let mut segments = Vec::with_capacity(t.segments.len());
        let mut lost: Vec<String> = Vec::new();
        for (points, file) in t.segments {
            let mut seg = TrackSegment {
                points,
                ..TrackSegment::default()
            };
            let attrs = match &file {
                None => Err("the track names no segment file".to_owned()),
                Some(f) => {
                    let p = dir.join(SEGMENTS).join(f);
                    match read_copy(&p) {
                        Err(_) => Err(format!("its segment file {f} is missing or unreadable")),
                        Ok(b) => segments::parse(&b).map_err(|e| e.to_string()),
                    }
                }
            };
            match attrs {
                Ok(a) if a.len() == seg.points.len() => {
                    if a.iter().any(|x| x.sensors) {
                        with_sensors += 1;
                    }
                    if a.iter().any(|x| x.elevation.is_some()) {
                        seg.elevation = a.iter().map(|x| x.elevation).collect();
                    }
                    if a.iter().any(|x| x.time.is_some()) {
                        seg.times = a.iter().map(|x| x.time).collect();
                    }
                }
                Ok(a) => lost.push(format!(
                    "its segment file has {} points but the track has {}",
                    a.len(),
                    seg.points.len()
                )),
                Err(e) => lost.push(e),
            }
            segments.push(seg);
        }
        if !lost.is_empty() {
            issues.push(Issue {
                severity: Severity::Partial,
                subject: format!("track \u{201c}{}\u{201d}", t.name),
                reason: format!(
                    "positions imported, but elevations and times were not: {}",
                    lost.join("; ")
                ),
            });
        }
        tracks.push(Track {
            name: t.name,
            created: t.created,
            segments,
            key: t.key,
        });
    }
    let mut later = |any: bool, subject: &str, reason: &str| {
        if any {
            issues.push(Issue {
                severity: Severity::NotImportedYet,
                subject: subject.into(),
                reason: reason.into(),
            });
        }
    };
    later(
        !all.waypoints.is_empty(),
        "waypoint details",
        "symbols, links, address fields and proximity are not imported yet; elevations are \
         imported where the record stores them in the layout we recognise",
    );
    later(
        !all.routes.is_empty(),
        "route details",
        "the route's activity is not imported yet, and turn instructions are not imported",
    );
    later(
        has_tracks,
        "track colours",
        "track colours are not imported yet",
    );
    if with_sensors > 0 {
        issues.push(Issue {
            severity: Severity::NotImportedYet,
            subject: format!("sensor data in {with_sensors} track segments"),
            reason: "temperature, heart rate and cadence are not imported yet".into(),
        });
    }
    Ok(LegacyData {
        source: dir.to_path_buf(),
        waypoints: all.waypoints,
        routes: all.routes,
        tracks,
        folders: folders.folders,
        lists: folders.lists,
        issues,
    })
}

fn count_files(dir: &Path) -> usize {
    fs::read_dir(dir).map_or(0, |d| {
        d.flatten()
            .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
            .count()
    })
}

/// Data next to the database that this importer does not bring over yet.
fn not_imported(database: &Path, library: Option<&Path>) -> Vec<Issue> {
    let mut out = Vec::new();
    let mut check = |dir: PathBuf, what: &str, why: &str| {
        let n = count_files(&dir);
        if n > 0 {
            out.push(Issue {
                severity: Severity::NotImportedYet,
                subject: format!("{what} ({n})"),
                reason: why.into(),
            });
        }
    };
    check(
        database.join("Adventures"),
        "Adventures",
        "adventures are not imported",
    );
    check(
        database.join("GeocacheLogs"),
        "Geocache logs",
        "geocache logs are not imported",
    );
    if let Some(lib) = library {
        check(
            lib.join("GeotaggedPhotos"),
            "Geotagged photos",
            "photo waypoints are not imported yet",
        );
        check(
            lib.join("JnxFiles"),
            "Raster imagery (.jnx)",
            "raster imagery is not imported",
        );
        if let Some(parent) = lib.parent() {
            check(
                parent.join("Custom Waypoint Symbols"),
                "Custom waypoint symbols",
                "custom symbols are not imported yet",
            );
        }
    }
    out
}
