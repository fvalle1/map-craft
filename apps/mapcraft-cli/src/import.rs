//! Multi-file import. Each input has its own report and review policy.
use engine::{Engine, ImportFile, SystemClock};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub const USAGE: &str =
    "  mapcraft-cli import <files…> [--library <file>] [--on-duplicate skip|copy|replace]
    Import GPX tracks, routes and waypoints or FIT activities and courses.";

pub fn main(args: &[String]) -> crate::Result<()> {
    let mut files = Vec::new();
    let mut choice = None;
    let mut library = None;
    let mut it = args.iter();
    while let Some(value) = it.next() {
        match value.as_str() {
            "--library" if library.is_none() => {
                library = Some(Path::new(it.next().ok_or("--library needs a file")?))
            }
            "--on-duplicate" if choice.is_none() => {
                choice = Some(crate::command::duplicate_choice(it.next())?)
            }
            "--" => {
                files.extend(it.map(PathBuf::from));
                break;
            }
            flag if flag.starts_with('-') => {
                return Err(format!("Unknown or repeated option {flag}\n{USAGE}").into());
            }
            _ => files.push(PathBuf::from(value)),
        }
    }
    if files.is_empty() {
        return Err(USAGE.into());
    }
    let mut engine = Engine::new(
        crate::command::open_library(library)?,
        Box::new(SystemClock),
    )?;
    let mut failed = 0;
    for path in files {
        let mut import = ImportFile::new(path.clone(), None);
        import.on_duplicate = choice;
        match engine.execute(Box::new(import)) {
            Ok(outcome) => writeln!(
                io::stdout().lock(),
                "{} · {}",
                path.display(),
                outcome.message
            )?,
            Err(error) => {
                failed += 1;
                writeln!(io::stderr().lock(), "{} · {error}", path.display())?;
            }
        }
    }
    if failed > 0 {
        return Err(format!("Files not imported · {failed}").into());
    }
    Ok(())
}
