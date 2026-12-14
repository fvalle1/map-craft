use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Dedicated directory, one record per tile including validation metadata.
pub struct Cache {
    root: PathBuf,
    cap: u64,
}

pub struct Record {
    pub expires: u64,
    pub etag: String,
    pub modified: String,
    pub bytes: Vec<u8>,
}

impl Cache {
    pub fn new(root: PathBuf, cap: u64) -> io::Result<Self> {
        fs::create_dir_all(&root)?;
        let cache = Self { root, cap };
        cache.reserve(0)?;
        Ok(cache)
    }
    fn reserve(&self, additional: u64) -> io::Result<()> {
        let mut files = Vec::new();
        let mut used = additional;
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            if !entry.file_type()?.is_file() || entry.path().extension().is_none_or(|x| x != "tile")
            {
                continue;
            }
            let info = entry.metadata()?;
            used = used.saturating_add(info.len());
            files.push((info.modified().ok(), entry.path(), info.len()));
        }
        if used > self.cap {
            files.sort_unstable();
            for (_, path, n) in files {
                if used <= self.cap {
                    break;
                }
                fs::remove_file(path)?;
                used = used.saturating_sub(n);
            }
        }
        Ok(())
    }
    fn path(&self, key: u64) -> PathBuf {
        self.root.join(format!("{key:016x}.tile"))
    }
    pub fn get(&self, key: u64) -> Option<Record> {
        let path = self.path(key);
        if path.metadata().ok()?.len() > super::MAX_BYTES + 16384 {
            return None;
        }
        let data = fs::read(path).ok()?;
        let mut parts = data.splitn(4, |b| *b == b'\n');
        let mut line = || std::str::from_utf8(parts.next()?).ok().map(String::from);
        let expires = line()?.parse().ok()?;
        let etag = line()?;
        let modified = line()?;
        Some(Record {
            expires,
            etag,
            modified,
            bytes: parts.next()?.to_vec(),
        })
    }
    pub fn remove(&mut self, key: u64) -> io::Result<()> {
        match fs::remove_file(self.path(key)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }
    pub fn put(&mut self, key: u64, r: &Record) -> io::Result<()> {
        let mut data = format!("{}\n{}\n{}\n", r.expires, r.etag, r.modified).into_bytes();
        data.extend_from_slice(&r.bytes);
        self.remove(key)?;
        let size = data.len() as u64;
        if size > self.cap {
            return Ok(());
        }
        self.reserve(size)?;
        write_new(&self.path(key), &data)
    }
}

fn write_new(path: &Path, data: &[u8]) -> io::Result<()> {
    use io::Write;
    let mut file = fs::File::create_new(path)?;
    if let Err(e) = file.write_all(data) {
        let _ = fs::remove_file(path);
        return Err(e);
    }
    Ok(())
}
