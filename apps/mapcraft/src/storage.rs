//! Startup and recovery. Keep the damaged file and every backup separate from
//! the working copy. Panels only receive the resulting engine.
use crate::Result;
use chrono::{NaiveDateTime, Utc};
use engine::{Engine, SystemClock};
use library::{Error, Library};
use std::{
    fs,
    path::{Path, PathBuf},
};

const STAMP: &str = "%Y%m%d-%H%M%S";
const KEEP: usize = 5;

fn checked(path: &Path) -> std::result::Result<Library, Error> {
    // SQLite treats a zero-byte database as new. Do not mask a truncated
    // existing library or replace a useful backup with an empty database.
    if fs::metadata(path).is_ok_and(|m| m.len() == 0) {
        return Err(Error::Corrupt("empty library file"));
    }
    let lib = Library::open(path)?;
    if !lib.is_intact()? {
        return Err(Error::Corrupt("library integrity check failed"));
    }
    Ok(lib)
}

fn backups(dir: &Path, stem: &str) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    if dir.try_exists()? {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            if entry.file_type()?.is_file()
                && let Some(name) = entry.file_name().to_str()
                && let Some(date) = name
                    .strip_prefix(stem)
                    .and_then(|s| s.strip_prefix('-'))
                    .and_then(|s| s.strip_suffix(".mapcraft"))
                && NaiveDateTime::parse_from_str(date, STAMP)
                    .is_ok_and(|d| d.format(STAMP).to_string() == date)
            {
                files.push(entry.path());
            }
        }
    }
    files.sort_unstable_by(|a, b| b.cmp(a));
    Ok(files)
}

fn rotate(lib: &Library, dir: &Path, stem: &str) -> Result<()> {
    fs::create_dir_all(dir)?;
    let dest = dir.join(format!("{stem}-{}.mapcraft", Utc::now().format(STAMP)));
    if dest.try_exists()? {
        return Ok(());
    }
    let partial = dest.with_extension("partial");
    fs::File::create_new(&partial)?;
    if let Err(e) = lib.backup_to(&partial) {
        let _ = fs::remove_file(&partial);
        return Err(e.into());
    }
    fs::rename(partial, dest)?;
    for old in backups(dir, stem)?.into_iter().skip(KEEP) {
        fs::remove_file(old)?;
    }
    Ok(())
}

pub fn open(path: Option<&Path>, snapshot: bool) -> Result<(Engine, Option<String>)> {
    let mut notice = None;
    let lib = if let Some(path) = path {
        let folder = path.parent().ok_or("invalid library location")?;
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("invalid library name")?;
        let dir = folder.join("Backups");
        let existing = path.try_exists()?;
        if snapshot && !existing {
            return Err("snapshot library does not exist".into());
        }
        if !existing {
            fs::create_dir_all(folder)?;
        }
        match checked(path) {
            Ok(lib) => {
                if existing
                    && !snapshot
                    && let Err(e) = rotate(&lib, &dir, stem)
                {
                    notice = Some(format!("Backup failed. {e}"));
                }
                lib
            }
            Err(e @ Error::NewerSchema { .. }) => return Err(e.into()),
            Err(e) if existing && !snapshot && path.is_file() => {
                let mut recovered = None;
                for backup in backups(&dir, stem)? {
                    let copy = folder.join(format!(
                        "{stem}-recovered-{}.mapcraft",
                        Utc::now().format("%Y%m%d-%H%M%S-%f")
                    ));
                    let Ok(mut source) = fs::File::open(&backup) else {
                        continue;
                    };
                    let mut target = fs::File::create_new(&copy)?;
                    if std::io::copy(&mut source, &mut target).is_err() {
                        drop(target);
                        fs::remove_file(copy)?;
                        continue;
                    }
                    drop(target);
                    if let Ok(lib) = checked(&copy) {
                        notice = Some(format!(
                            "Could not open library. Recovered backup in {}",
                            copy.file_name().unwrap_or_default().to_string_lossy()
                        ));
                        recovered = Some(lib);
                        break;
                    }
                    fs::remove_file(copy)?;
                }
                recovered.ok_or(e)?
            }
            Err(e) => return Err(e.into()),
        }
    } else {
        Library::open_in_memory()?
    };
    Ok((Engine::new(lib, Box::new(SystemClock))?, notice))
}
