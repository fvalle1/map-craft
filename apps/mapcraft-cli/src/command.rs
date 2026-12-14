//! `mapcraft-cli command`: list and run engine commands, the same ones the app's menus use.

use engine::{CommandStatus, Engine, SystemClock};
use library::Library;
use std::io::{self, Write};
use std::path::Path;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub const USAGE: &str = "  mapcraft-cli command list [--json]
  mapcraft-cli command run <id> [--library <file>] [--args <json>]
    Uses the desktop library by default.
    library.import  {\"path\":\"walk.gpx\"}  (optional list UUID)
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
    let mut it = rest.iter();
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--library" => library = Some(it.next().ok_or("--library needs a file")?),
            "--args" => args = serde_json::from_str(it.next().ok_or("--args needs JSON")?)?,
            other => return Err(format!("unknown option {other}\nUsage\n{USAGE}").into()),
        }
    }
    let mut engine = Engine::new(open_library(library.map(Path::new))?, Box::new(SystemClock))?;
    let outcome = engine.run(id, args)?;
    writeln!(io::stdout().lock(), "{}", serde_json::to_string(&outcome)?)?;
    Ok(())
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
