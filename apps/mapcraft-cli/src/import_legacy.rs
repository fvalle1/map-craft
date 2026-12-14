//! `mapcraft-cli import-legacy`: bring a reference-app library over, or preview it.

use engine::{Clock, Engine, ImportLegacy, SystemClock};
use legacy::{LegacyData, Prepared, Severity};
use library::Library;
use std::io::{self, Write};
use std::path::PathBuf;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub const USAGE: &str =
    "  mapcraft-cli import-legacy [--path <dir>] [--dry-run] [--json] --library <file>
      (--library is optional with --dry-run; the default path is the reference app's library folder)";

pub fn main(args: &[String]) -> Result<()> {
    let (mut path, mut library, mut dry_run, mut json) = (None, None, false, false);
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--path" => path = Some(PathBuf::from(it.next().ok_or("--path needs a folder")?)),
            "--library" => {
                library = Some(PathBuf::from(it.next().ok_or("--library needs a file")?))
            }
            "--dry-run" => dry_run = true,
            "--json" => json = true,
            other => return Err(format!("unknown option {other}\nUsage\n{USAGE}").into()),
        }
    }
    let path = match path {
        Some(p) => p,
        None => legacy::default_library_dir()
            .ok_or("no default library folder on this system; pass --path <dir>")?,
    };
    if !dry_run && library.is_none() {
        return Err(
            format!("--library <file> is required unless --dry-run\nUsage\n{USAGE}").into(),
        );
    }
    let mut out = io::stdout().lock();
    if dry_run {
        let data = legacy::preview_library(&path)?;
        let lib = match &library {
            Some(file) => Library::open_for_preview(file)?,
            None => Library::open_in_memory()?,
        };
        let now = SystemClock.now_ms();
        let plan = legacy::prepare(&data, &lib, now)?;
        return report(&mut out, &data, &plan, json, true);
    }
    let data = legacy::read_library(&path)?;
    let file = library.ok_or("--library <file> is required")?;
    let mut engine = Engine::new(Library::open(&file)?, Box::new(SystemClock))?;
    // Preview against the real library first, so the report matches what is written.
    let plan = legacy::prepare(&data, engine.library(), SystemClock.now_ms())?;
    report(&mut out, &data, &plan, json, false)?;
    let outcome = engine.execute(Box::new(ImportLegacy::from_data(data)))?;
    if json {
        writeln!(out, "{}", serde_json::to_string(&outcome)?)?;
    } else {
        writeln!(out, "{}", outcome.message)?;
    }
    Ok(())
}

/// Folder and list tree, one line per entry, children indented under their folder.
fn tree(data: &LegacyData) -> Vec<String> {
    fn walk(
        data: &LegacyData,
        folder: i32,
        depth: usize,
        out: &mut Vec<String>,
        seen: &mut Vec<i32>,
    ) {
        if seen.contains(&folder) || depth > 64 {
            return;
        }
        seen.push(folder);
        let pad = "  ".repeat(depth);
        for f in data.folders.iter().filter(|f| f.parent == Some(folder)) {
            out.push(format!("{pad}{}/", f.name));
            walk(data, f.id, depth + 1, out, seen);
        }
        for l in data
            .lists
            .iter()
            .filter(|l| l.folder.unwrap_or(-1) == folder)
        {
            let kind = match l.kind {
                legacy::gfi::ListKind::Smart => " (smart list: becomes a plain list)",
                legacy::gfi::ListKind::Unlisted => " (becomes \u{201c}Unlisted (imported)\u{201d})",
                _ => "",
            };
            out.push(format!(
                "{pad}{} \u{2014} {} items{kind}",
                l.name,
                l.members.len()
            ));
        }
    }
    let mut out = Vec::new();
    walk(data, -1, 0, &mut out, &mut Vec::new());
    out
}

fn report(
    out: &mut impl Write,
    data: &LegacyData,
    plan: &Prepared,
    json: bool,
    dry: bool,
) -> Result<()> {
    let issues: Vec<&legacy::Issue> = data.issues.iter().chain(&plan.issues).collect();
    if json {
        let value = serde_json::json!({
            "source": data.source,
            "dry_run": dry,
            "found": {
                "waypoints": data.waypoints.len(),
                "routes": data.routes.len(),
                "tracks": data.tracks.len(),
                "folders": data.folders.iter().filter(|f| f.parent.is_some()).count(),
                "lists": data.lists.len(),
            },
            "new": plan.new,
            "already_imported": plan.already,
            "tree": tree(data),
            "issues": issues,
            "complete": !issues.iter().any(|i| matches!(i.severity, Severity::Skipped | Severity::Partial)),
        });
        writeln!(out, "{}", serde_json::to_string_pretty(&value)?)?;
        return Ok(());
    }
    writeln!(out, "Library: {}", data.source.display())?;
    writeln!(
        out,
        "Found {} waypoints, {} routes, {} tracks in {} lists and {} folders",
        data.waypoints.len(),
        data.routes.len(),
        data.tracks.len(),
        data.lists.len(),
        data.folders.iter().filter(|f| f.parent.is_some()).count()
    )?;
    writeln!(
        out,
        "{} {} new ({}), {} already imported",
        if dry { "Would import" } else { "Importing" },
        plan.new.total(),
        plan.new,
        plan.already.total()
    )?;
    writeln!(out, "\nLists:")?;
    for line in tree(data) {
        writeln!(out, "  {line}")?;
    }
    let mut sorted = issues.clone();
    sorted.sort_by_key(|i| i.severity);
    if !sorted.is_empty() {
        writeln!(out, "\nNot imported or only partly imported:")?;
        for i in sorted {
            writeln!(
                out,
                "  [{}] {}: {}",
                i.severity.label(),
                i.subject,
                i.reason
            )?;
        }
    }
    if issues
        .iter()
        .any(|i| matches!(i.severity, Severity::Skipped | Severity::Partial))
    {
        writeln!(out, "\nThe import is not complete: see the items above.")?;
    }
    Ok(())
}
