//! Read GPX and FIT, send GPX to a folder explicitly designated by the user.
//! No volume discovery or automatic writes.
use crate::OnDuplicate;
use crate::{Command, Error, ImportFile, Outcome, exchange::convert, tracks};
use library::{ItemId, Library};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::{
    collections::HashSet,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

fn failure(message: impl std::fmt::Display) -> Error {
    Error::Task(format!("Device transfer failed. {message}"))
}

fn directory(path: &Path) -> Result<bool, Error> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => Ok(true),
        Ok(_) => Err(failure("Expected a directory without symbolic links")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(failure(e)),
    }
}

/// A Garmin directory may be empty on a new volume. Only an actual send
/// creates its GPX directory. Reads, listing and preview never create it.
fn gpx_dir(root: &Path, create: bool) -> Result<PathBuf, Error> {
    if root.as_os_str().is_empty() || !directory(root)? {
        return Err(failure("Choose a mounted device folder"));
    }
    let root = root.canonicalize().map_err(failure)?;
    let parent = if directory(&root.join("Garmin"))? {
        root.join("Garmin")
    } else if directory(&root.join("GPX"))? {
        return Ok(root.join("GPX"));
    } else {
        return Err(failure(
            "Choose a folder containing GPX or Garmin. MTP is unsupported",
        ));
    };
    let dir = parent.join("GPX");
    if !directory(&dir)? && create {
        fs::create_dir(&dir).map_err(failure)?;
    }
    Ok(dir)
}

fn safe_file(name: &str, extension: &str) -> bool {
    !name.contains(['/', '\\', ':', '\0'])
        && !name.starts_with('.')
        && Path::new(name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case(extension))
}

fn device_path(root: &Path, file: &str) -> Result<PathBuf, Error> {
    let dir = gpx_dir(root, false)?;
    let path = if safe_file(file, "gpx") {
        dir.join(file)
    } else if let Some((folder, name)) = file.split_once('/')
        && matches!(folder, "Activities" | "Courses")
        && safe_file(name, "fit")
        && let Some(parent) = dir.parent()
    {
        let fit_dir = parent.join(folder);
        if !directory(&fit_dir)? {
            return Err(failure("Missing activity or course folder"));
        }
        fit_dir.join(name)
    } else {
        return Err(failure("Choose a GPX file or FIT activity or course"));
    };
    if !fs::symlink_metadata(&path).map_err(failure)?.is_file() {
        return Err(failure("Choose a regular file"));
    }
    Ok(path)
}

/// The file picker and CLI use the same mounted folder layout.
pub fn device_files(root: &Path) -> Result<Vec<String>, Error> {
    let dir = gpx_dir(root, false)?;
    let mut files = Vec::new();
    let parent = dir
        .parent()
        .ok_or_else(|| failure("Missing device directory"))?;
    for (folder, extension) in [("GPX", "gpx"), ("Activities", "fit"), ("Courses", "fit")] {
        let dir = parent.join(folder);
        if !directory(&dir)? {
            continue;
        }
        for entry in fs::read_dir(dir).map_err(failure)? {
            let entry = entry.map_err(failure)?;
            if entry.file_type().map_err(failure)?.is_file()
                && let Ok(name) = entry.file_name().into_string()
                && safe_file(&name, extension)
            {
                files.push(if folder == "GPX" {
                    name
                } else {
                    format!("{folder}/{name}")
                });
            }
        }
    }
    files.sort();
    Ok(files)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Receive {
    folder: PathBuf,
    file: String,
    #[serde(skip)]
    import: Option<ImportFile>,
    on_duplicate: Option<OnDuplicate>,
    #[serde(default)]
    overrides: BTreeMap<ItemId, OnDuplicate>,
}

impl Command for Receive {
    fn id(&self) -> &'static str {
        "device.receive"
    }
    fn changed(&self) -> bool {
        self.import.as_ref().is_some_and(Command::changed)
    }
    fn apply(&mut self, lib: &Library, now: i64) -> Result<Outcome, Error> {
        if self.import.is_none() {
            let path = device_path(&self.folder, &self.file)?;
            let mut import = ImportFile::new(path, None);
            import.device = true;
            import.on_duplicate = self.on_duplicate;
            import.overrides = std::mem::take(&mut self.overrides);
            self.import = Some(import);
        }
        self.import
            .as_mut()
            .ok_or_else(|| failure("Missing device import"))?
            .apply(lib, now)
    }
    fn undo(&mut self, lib: &Library) -> Result<(), Error> {
        if let Some(import) = &mut self.import {
            import.undo(lib)?;
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SendOptions {
    folder: PathBuf,
    items: Option<Vec<ItemId>>,
    max_points: Option<usize>,
    #[serde(default)]
    routes_as_tracks: bool,
}

fn as_track(route: gpx::Route) -> gpx::Track {
    let mut line = route.line;
    line.extensions
        .retain(|e| !e.is(gpx::NS_GPXX, "RouteExtension"));
    let mut points = Vec::new();
    for stop in route.points {
        // Device GPX can store only the intervening vertices on each leg.
        points.push(stop.point.at);
        points.extend(stop.path);
    }
    points.dedup();
    let points = points
        .into_iter()
        .map(|at| gpx::TrackPoint {
            point: gpx::Point::new(at),
            sensors: Default::default(),
        })
        .collect();
    gpx::Track {
        line,
        segments: vec![gpx::Segment {
            points,
            ..Default::default()
        }],
    }
}

pub(super) fn send(
    lib: &Library,
    selection: &[ItemId],
    id: &str,
    args: serde_json::Value,
    now: i64,
) -> Result<Outcome, Error> {
    let options: SendOptions = serde_json::from_value(args).map_err(failure)?;
    let limit = options.max_points.unwrap_or(500);
    if limit < 2 {
        return Err(failure("Choose a point limit of at least two"));
    }
    gpx_dir(&options.folder, false)?;
    let mut doc = gpx::Gpx::default();
    let mut seen = HashSet::new();
    let mut name = String::new();
    for &item_id in options.items.as_deref().unwrap_or(selection) {
        if !seen.insert(item_id) {
            continue;
        }
        let item = lib.get_item(item_id)?;
        if item.trashed_at.is_some() {
            return Err(failure("Cannot send items in Trash"));
        }
        if seen.len() == 1 {
            name = item
                .name
                .chars()
                .take(40)
                .map(|c| if c.is_alphanumeric() { c } else { '-' })
                .collect();
        }
        convert::append(&mut doc, item)?;
    }
    if seen.is_empty() {
        return Err(failure("Select at least one library item"));
    }
    let converted = if options.routes_as_tracks {
        doc.routes.len()
    } else {
        0
    };
    if options.routes_as_tracks {
        doc.tracks.extend(doc.routes.drain(..).map(as_track));
    }
    let mut before = 0;
    let mut after = 0;
    for track in &mut doc.tracks {
        let n = tracks::point_count(track);
        before += n;
        if n > limit {
            tracks::simplify(track, limit).ok_or_else(|| {
                failure("Increase the point limit to keep every segment's endpoints")
            })?;
        }
        after += tracks::point_count(track);
    }
    let mut summary = if seen.len() == 1 {
        "1 item".to_owned()
    } else {
        format!("{} items", seen.len())
    };
    if !doc.tracks.is_empty() {
        summary.push_str(&format!(" · {before} → {after} track points"));
    }
    if converted == 1 {
        summary.push_str(" · 1 route as a track");
    } else if converted > 1 {
        summary.push_str(&format!(" · {converted} routes as tracks"));
    }
    let message = if id == "device.preview" {
        format!("Preview · {summary}")
    } else {
        let date = chrono::DateTime::from_timestamp_millis(now)
            .ok_or_else(|| failure("Invalid transfer date"))?;
        let stem = format!("{}-{name}", date.format("%Y-%m-%d"));
        let xml = gpx::to_string(&doc);
        let dir = gpx_dir(&options.folder, true)?;
        let file = write_new(&dir, &stem, xml.as_bytes())?;
        format!("Sent {file} · {summary}")
    };
    Ok(Outcome {
        message,
        created: vec![],
    })
}

/// Exclusive creation also works on volumes without hard links. Only a
/// partial file created by this call is removed on a failed write.
fn write_new(dir: &Path, stem: &str, bytes: &[u8]) -> Result<String, Error> {
    for n in 1..=10_000 {
        let file = if n == 1 {
            format!("{stem}.gpx")
        } else {
            format!("{stem}-{n}.gpx")
        };
        let path = dir.join(&file);
        let mut out = match fs::File::create_new(&path) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(failure(e)),
        };
        if let Err(e) = out.write_all(bytes).and_then(|_| out.sync_all()) {
            drop(out);
            let _ = fs::remove_file(&path);
            return Err(failure(e));
        }
        return Ok(file);
    }
    Err(failure("Too many files with the same name"))
}
