//! Finding `.gmap` bundles and reading their product description (`Info.xml`).
//!
//! Bundles are read where they are. Nothing is copied, and a map inside an application
//! bundle (a path with a `*.app` folder) is ignored.

use crate::error::{Result, format, io_err};
use quick_xml::Reader;
use quick_xml::events::Event;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_INFO_BYTES: u64 = 1 << 20;
const MAX_DIR_ENTRIES: usize = 100_000;

/// A bundle's product description.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BundleInfo {
    pub name: String,
    pub id: Option<u32>,
    pub data_version: Option<u32>,
    /// The bundle's TYP (custom style) file, if it names one. Not used yet.
    pub typ: Option<String>,
    pub products: Vec<SubProduct>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SubProduct {
    pub name: String,
    pub id: Option<u32>,
    /// The overview map's tile name, drawn at scales the detail tiles don't cover.
    pub basemap: Option<String>,
    /// Folder, relative to the bundle, that holds one folder per tile.
    pub directory: String,
}

/// The folders searched for maps by default. Empty where the platform has no standard
/// folder; the user adds folders (an external disk, a device's card) on top.
pub fn default_map_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if cfg!(target_os = "macos") {
        if let Some(home) = std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
        {
            dirs.push(home.join("Library/Application Support/Garmin/Maps"));
        }
        dirs.push(PathBuf::from("/Library/Application Support/Garmin/Maps"));
    } else if cfg!(windows)
        && let Some(base) = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    {
        dirs.push(base.join("Garmin").join("Maps"));
    }
    dirs
}

/// True for paths inside an application bundle, whose maps are never used.
fn inside_app(path: &Path) -> bool {
    path.components().any(|c| {
        Path::new(c.as_os_str())
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("app"))
    })
}

/// Check both the chosen path and its target before traversing a map folder.
pub(crate) fn outside_app(path: &Path) -> Result<bool> {
    Ok(!inside_app(path) && !inside_app(&path.canonicalize().map_err(|e| io_err(path, e))?))
}

/// Lists the `.gmap` bundles directly inside `dirs` (and any dir that is itself a bundle).
/// Missing folders are skipped. Sorted by path, without duplicates.
pub fn discover(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for dir in dirs {
        if !outside_app(dir).unwrap_or(false) {
            continue;
        }
        if is_bundle(dir) {
            found.push(dir.clone());
            continue;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten().take(MAX_DIR_ENTRIES) {
            let path = entry.path();
            if is_bundle(&path) && outside_app(&path).unwrap_or(false) {
                found.push(path);
            }
        }
    }
    found.sort();
    found.dedup();
    found
}

fn is_bundle(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("gmap"))
        && path.is_dir()
}

/// Reads `Info.xml` of a bundle.
pub(crate) fn read_info(bundle: &Path) -> Result<BundleInfo> {
    let path = bundle.join("Info.xml");
    let meta = fs::symlink_metadata(&path).map_err(|e| io_err(&path, e))?;
    if !meta.is_file() {
        return Err(format("Info.xml must be a regular file"));
    }
    if meta.len() > MAX_INFO_BYTES {
        return Err(format("Info.xml is too large"));
    }
    let text = fs::read(&path).map_err(|e| io_err(&path, e))?;
    parse_info(&text)
}

pub(crate) fn parse_info(text: &[u8]) -> Result<BundleInfo> {
    let mut reader = Reader::from_reader(text);
    let mut info = BundleInfo::default();
    let mut stack: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut buf = Vec::new();
    let mut seen_root = false;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let name = AsRef::<str>::as_ref(&e.local_name()).to_owned();
                if stack.is_empty() {
                    if name != "MapProduct" {
                        return Err(format("Info.xml: not a map product"));
                    }
                    seen_root = true;
                }
                if name == "SubProduct" && stack.len() == 1 {
                    info.products.push(SubProduct::default());
                }
                stack.push(name);
                if stack.len() > 16 {
                    return Err(format("Info.xml: nested too deeply"));
                }
                text.clear();
            }
            Ok(Event::Text(t)) => text.push_str(&t.xml10_content()),
            Ok(Event::CData(t)) => text.push_str(&t.xml10_content()),
            Ok(Event::GeneralRef(r)) => {
                let name = r.clone().into_inner();
                match name.as_ref() {
                    "lt" => text.push('<'),
                    "gt" => text.push('>'),
                    "amp" => text.push('&'),
                    "apos" => text.push('\''),
                    "quot" => text.push('"'),
                    _ => {
                        if let Ok(Some(c)) = r.resolve_char_ref() {
                            text.push(c);
                        }
                    }
                }
            }
            Ok(Event::End(_)) => {
                let value = std::mem::take(&mut text).trim().to_string();
                let path: Vec<&str> = stack.iter().map(String::as_str).collect();
                match path.as_slice() {
                    ["MapProduct", "Name"] => info.name = value,
                    ["MapProduct", "ID"] => info.id = value.parse().ok(),
                    ["MapProduct", "DataVersion"] => info.data_version = value.parse().ok(),
                    ["MapProduct", "TYP"] => info.typ = Some(value),
                    ["MapProduct", "SubProduct", field] => {
                        if let Some(p) = info.products.last_mut() {
                            match *field {
                                "Name" => p.name = value,
                                "ID" => p.id = value.parse().ok(),
                                "BaseMap" => p.basemap = Some(value),
                                "Directory" => p.directory = value,
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
                stack.pop();
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(e) => return Err(format(format!("Info.xml: {e}"))),
        }
        buf.clear();
    }
    if !seen_root {
        return Err(format("Info.xml: no MapProduct"));
    }
    Ok(info)
}

/// A product folder name must stay inside the bundle.
pub(crate) fn safe_child(bundle: &Path, dir: &str) -> Option<PathBuf> {
    let rel = Path::new(dir);
    if dir.is_empty() || inside_app(rel) {
        return None;
    }
    let mut child = bundle.to_path_buf();
    for component in rel.components() {
        let std::path::Component::Normal(component) = component else {
            return None;
        };
        child.push(component);
        if !fs::symlink_metadata(&child).is_ok_and(|m| m.is_dir()) {
            return None;
        }
    }
    Some(child)
}

/// The entries of a folder, bounded.
pub(crate) fn list_dir(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| io_err(dir, e))?
        .flatten()
        .take(MAX_DIR_ENTRIES)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file() || t.is_dir()))
        .map(|e| e.path())
        .filter(|p| !inside_app(p))
        .collect();
    out.sort();
    Ok(out)
}
