//! `mapcraft-cli command`: list and run engine commands, the same ones the app's menus use.

use engine::{CommandStatus, Engine, SystemClock};
use library::Library;
use std::io::{self, Write};
use std::path::Path;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub const USAGE: &str = "  mapcraft-cli command list [--json]
  mapcraft-cli command run <id> [--library <file>] [--args <json>] [--device-folder DIR]
    Imports and device.receive accept --on-duplicate skip|copy|replace.
    device.preview / device.send  {\"items\":[\"UUID\"],\"max_points\":500,\"routes_as_tracks\":false}
    device.receive  {\"file\":\"walk.gpx\"}
    Receive GPX files, Activities/ride.fit or Courses/trip.fit. Send GPX only. MTP and eject are unsupported.
    Uses the desktop library by default.
    library.import  {\"path\":\"walk.gpx\"}  (GPX or FIT, optional list UUID)
    library.export  {\"path\":\"out.gpx\"}   (optional list UUID or items array)";

pub fn main(args: &[String]) -> Result<()> {
    match args {
        [list] if list == "list" => list_commands(false),
        [list, json] if list == "list" && json == "--json" => list_commands(true),
        [run, id, rest @ ..] if run == "run" => run_command(id, rest),
        _ => Err(format!("Usage\n{USAGE}").into()),
    }
}

fn list_commands(json: bool) -> Result<()> {
    let catalogue = engine::Registry::default().catalogue();
    let mut out = io::stdout().lock();
    if json {
        writeln!(out, "{}", serde_json::to_string_pretty(&catalogue)?)?;
        return Ok(());
    }
    for c in catalogue {
        let status = match c.status {
            CommandStatus::Implemented => "",
            CommandStatus::NotImplemented => "  (not implemented yet)",
        };
        writeln!(out, "{}{status}", c.id)?;
    }
    Ok(())
}

fn run_command(id: &str, rest: &[String]) -> Result<()> {
    let (mut library, mut args) = (None, serde_json::Value::Object(Default::default()));
    let mut folder = None;
    let mut duplicate = None;
    let mut it = rest.iter();
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--on-duplicate"
                if matches!(
                    id,
                    "library.import" | "library.import_legacy" | "device.receive"
                ) =>
            {
                if duplicate.is_some() {
                    return Err("Supply --on-duplicate only once".into());
                }
                duplicate = Some(duplicate_choice(it.next())?);
            }
            "--device-folder"
                if matches!(id, "device.preview" | "device.receive" | "device.send") =>
            {
                folder = Some(it.next().ok_or("--device-folder needs a directory")?);
            }
            "--library" => library = Some(it.next().ok_or("--library needs a file")?),
            "--args" => args = serde_json::from_str(it.next().ok_or("--args needs JSON")?)?,
            other => return Err(format!("unknown option {other}\nUsage\n{USAGE}").into()),
        }
    }
    if let Some(choice) = duplicate {
        let options = args.as_object_mut().ok_or("expected an options object")?;
        if options
            .insert("on_duplicate".into(), serde_json::to_value(choice)?)
            .is_some()
        {
            return Err("Supply the duplicate choice only once".into());
        }
    }
    if let Some(folder) = folder {
        let options = args.as_object_mut().ok_or("expected an options object")?;
        if options
            .insert("folder".into(), serde_json::Value::String(folder.clone()))
            .is_some()
        {
            return Err("Supply the device folder only once".into());
        }
    }
    let lib = if matches!(id, "device.preview" | "device.send") {
        let path = match library {
            Some(path) => std::path::PathBuf::from(path),
            None => library::default_path()?,
        };
        Library::open_for_preview(&path)?
    } else {
        open_library(library.map(Path::new))?
    };
    let mut engine = Engine::new(lib, Box::new(SystemClock))?;
    let outcome = engine.run(id, args)?;
    writeln!(io::stdout().lock(), "{}", serde_json::to_string(&outcome)?)?;
    Ok(())
}

pub(crate) fn duplicate_choice(value: Option<&String>) -> Result<engine::OnDuplicate> {
    match value.map(String::as_str) {
        Some("skip") => Ok(engine::OnDuplicate::Skip),
        Some("copy") => Ok(engine::OnDuplicate::Copy),
        Some("replace") => Ok(engine::OnDuplicate::Replace),
        _ => Err("--on-duplicate needs skip, copy or replace".into()),
    }
}

/// Only the implicit destination may require a new application directory.
/// Preserve the caller's choice of directory for an explicit path.
pub(crate) fn open_library(path: Option<&Path>) -> Result<Library> {
    if let Some(path) = path {
        return Ok(Library::open(path)?);
    }
    let file = library::default_path()?;
    std::fs::create_dir_all(file.parent().ok_or("invalid library location")?)?;
    Ok(Library::open(&file)?)
}
