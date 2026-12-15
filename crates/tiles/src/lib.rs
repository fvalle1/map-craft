#![forbid(unsafe_code)]
//! On-demand XYZ rasters. Requests are bounded, deduplicated and never prefetched.
mod cache;
pub use cache::{Cache, Record};
use image::RgbaImage;
use std::{
    collections::{HashSet, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    io::{self, Read},
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
const MAX_BYTES: u64 = 4 * 1024 * 1024;
const USER_AGENT: &str = concat!(
    "MapCraft/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/fvalle1/map-craft)"
);

#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq)]
pub struct Tile {
    pub z: u8,
    pub x: u32,
    pub y: u32,
}
impl Tile {
    pub fn valid(self) -> bool {
        self.z <= 22 && self.x < 1 << self.z && self.y < 1 << self.z
    }
}
#[derive(Clone, Debug)]
enum Location {
    Local(PathBuf),
    Vector(Arc<render::Map>),
    Web { template: String, cache_only: bool },
}
#[derive(Clone, Debug)]
pub struct Source {
    pub name: String,
    pub attribution: String,
    pub max_zoom: u8,
    location: Location,
}
impl Source {
    pub fn streets() -> Self {
        Self::web(
            "OpenStreetMap",
            "© OpenStreetMap contributors",
            "https://tile.openstreetmap.org/{z}/{x}/{y}.png",
            19,
        )
    }
    pub fn topo() -> Self {
        Self::web(
            "OpenTopoMap",
            "© OpenStreetMap contributors · SRTM · © OpenTopoMap (CC-BY-SA)",
            "https://a.tile.opentopomap.org/{z}/{x}/{y}.png",
            17,
        )
    }
    pub fn web(name: &str, attribution: &str, template: &str, max_zoom: u8) -> Self {
        Self {
            name: name.into(),
            attribution: attribution.into(),
            max_zoom: max_zoom.min(22),
            location: Location::Web {
                template: template.into(),
                cache_only: false,
            },
        }
    }
    pub fn local(root: PathBuf) -> Self {
        Self {
            name: "Local tiles".into(),
            attribution: "Local XYZ tiles".into(),
            max_zoom: 22,
            location: Location::Local(root),
        }
    }
    pub fn vector(path: &std::path::Path) -> io::Result<Self> {
        let map = render::Map::open(path)?;
        Ok(Self {
            name: "Local vector".into(),
            attribution: map.credit.clone(),
            max_zoom: 22,
            location: Location::Vector(Arc::new(map)),
        })
    }
    pub fn network_path(&self) -> Option<&std::path::Path> {
        match &self.location {
            Location::Vector(map) => map.network_path(),
            _ => None,
        }
    }
    pub fn vector_center(&self) -> Option<(f64, f64)> {
        match &self.location {
            Location::Vector(map) => Some((map.center.lat(), map.center.lon())),
            _ => None,
        }
    }
    pub fn offline(&self) -> bool {
        matches!(self.location, Location::Local(_) | Location::Vector(_))
    }
    /// Keep a web source's identity and credits, but forbid HTTP even on cache misses.
    pub fn cache_only(mut self) -> Self {
        if let Location::Web { cache_only, .. } = &mut self.location {
            *cache_only = true;
        }
        self
    }

    /// Cache address for a web tile. Local XYZ files bypass the cache.
    pub fn cache_key(&self, id: Tile) -> Option<u64> {
        match &self.location {
            Location::Local(_) | Location::Vector(_) => None,
            Location::Web { template, .. } => Some(key(&tile_url(template, id))),
        }
    }

    fn load(&self, id: Tile, cache: &Mutex<Option<Cache>>) -> io::Result<RgbaImage> {
        match &self.location {
            Location::Vector(map) => map.tile(id.z, id.x, id.y),
            Location::Local(root) => {
                let dir = root.join(id.z.to_string()).join(id.x.to_string());
                for ext in ["png", "jpg", "jpeg"] {
                    let path = dir.join(format!("{}.{ext}", id.y));
                    if path.is_file() {
                        return decode(&read_limited(std::fs::File::open(path)?)?);
                    }
                }
                Err(io::Error::new(io::ErrorKind::NotFound, "tile unavailable"))
            }
            Location::Web {
                template,
                cache_only,
            } => {
                let url = tile_url(template, id);
                if *cache_only {
                    let record = cache
                        .lock()
                        .ok()
                        .and_then(|c| c.as_ref()?.get(key(&url)))
                        .ok_or_else(|| {
                            io::Error::new(io::ErrorKind::NotFound, "tile not cached")
                        })?;
                    return decode(&record.bytes);
                }
                download(&url, cache)
            }
        }
    }
}

fn tile_url(template: &str, id: Tile) -> String {
    template
        .replace("{z}", &id.z.to_string())
        .replace("{x}", &id.x.to_string())
        .replace("{y}", &id.y.to_string())
}

fn key(url: &str) -> u64 {
    let mut hash = DefaultHasher::new();
    url.hash(&mut hash);
    hash.finish()
}

fn read_limited(input: impl Read) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    input.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(io::Error::other("oversized raster tile"));
    }
    Ok(bytes)
}
fn decode(bytes: &[u8]) -> io::Result<RgbaImage> {
    let mut reader = image::ImageReader::new(io::Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1024);
    limits.max_image_height = Some(1024);
    limits.max_alloc = Some(16 * 1024 * 1024);
    reader.limits(limits);
    Ok(reader.decode().map_err(io::Error::other)?.into_rgba8())
}
fn epoch(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn download(url: &str, cache: &Mutex<Option<Cache>>) -> io::Result<RgbaImage> {
    let key = key(url);
    let mut cached = cache.lock().ok().and_then(|c| c.as_ref()?.get(key));
    let now = epoch(SystemTime::now());
    let mut request = ureq::get(url).header("User-Agent", USER_AGENT);
    if let Some(record) = &cached {
        match decode(&record.bytes) {
            Ok(img) if record.expires > now => return Ok(img),
            Ok(_) => {
                if !record.etag.is_empty() {
                    request = request.header("If-None-Match", &record.etag)
                }
                if !record.modified.is_empty() {
                    request = request.header("If-Modified-Since", &record.modified)
                }
            }
            Err(_) => cached = None,
        }
    }
    let mut response = request
        .config()
        .timeout_global(Some(Duration::from_secs(12)))
        .build()
        .call()
        .map_err(io::Error::other)?;
    let revalidated = response.status().as_u16() == 304;
    if !revalidated && !response.status().is_success() {
        return Err(io::Error::other("tile request failed"));
    }
    let headers = response.headers();
    let header = |name: &str| headers.get(name).and_then(|s| s.to_str().ok());
    let control = headers
        .get_all("cache-control")
        .iter()
        .filter_map(|s| s.to_str().ok())
        .collect::<Vec<_>>()
        .join(",")
        .to_ascii_lowercase();
    let has = |key| control.split(',').any(|s| s.trim() == key);
    let age = header("age")
        .and_then(|n| n.parse::<u64>().ok())
        .unwrap_or_default();
    let ttl = control.split(',').find_map(|s| {
        s.trim()
            .strip_prefix("max-age=")?
            .trim_matches('"')
            .parse::<u64>()
            .ok()
    });
    let expires = if has("no-cache") {
        0
    } else if let Some(ttl) = ttl {
        now.saturating_add(ttl.saturating_sub(age))
    } else if let Some(s) = header("expires") {
        httpdate::parse_http_date(s).map_or(0, epoch)
    } else if revalidated {
        0
    } else {
        now + 7 * 86400
    };
    let etag = header("etag")
        .map(String::from)
        .or_else(|| {
            cached
                .as_ref()
                .filter(|_| revalidated)
                .map(|r| r.etag.clone())
        })
        .unwrap_or_default();
    let modified = header("last-modified")
        .map(String::from)
        .or_else(|| {
            cached
                .as_ref()
                .filter(|_| revalidated)
                .map(|r| r.modified.clone())
        })
        .unwrap_or_default();
    let bytes = if revalidated {
        cached
            .ok_or_else(|| io::Error::other("304 without cached tile"))?
            .bytes
    } else {
        read_limited(response.body_mut().as_reader())?
    };
    let img = decode(&bytes)?;
    if let Ok(mut guard) = cache.lock()
        && let Some(cache) = guard.as_mut()
    {
        if has("no-store") {
            cache.remove(key)?
        } else {
            cache.put(
                key,
                &Record {
                    bytes,
                    expires,
                    etag,
                    modified,
                },
            )?
        }
    }
    Ok(img)
}

pub type Response = (Tile, io::Result<RgbaImage>);
pub struct Loader {
    source: Source,
    pending: HashSet<Tile>,
    send: mpsc::SyncSender<Tile>,
    results: mpsc::Receiver<Response>,
}
impl Loader {
    pub fn new(source: Source, cache: Arc<Mutex<Option<Cache>>>) -> io::Result<Self> {
        let (send, requests) = mpsc::sync_channel(64);
        let (results_tx, results) = mpsc::channel();
        let queue = Arc::new(Mutex::new(requests));
        for n in 0..3 {
            let (queue, source, cache, tx) = (
                queue.clone(),
                source.clone(),
                cache.clone(),
                results_tx.clone(),
            );
            thread::Builder::new()
                .name(format!("tile-{n}"))
                .spawn(move || {
                    let next = || queue.lock().ok().and_then(|q| q.recv().ok());
                    while let Some(id) = next() {
                        if tx.send((id, source.load(id, &cache))).is_err() {
                            break;
                        }
                    }
                })?;
        }
        Ok(Self {
            source,
            pending: HashSet::new(),
            send,
            results,
        })
    }
    pub fn source(&self) -> &Source {
        &self.source
    }
    pub fn pending(&self) -> usize {
        self.pending.len()
    }
    pub fn request(&mut self, id: Tile) -> bool {
        if !id.valid()
            || id.z > self.source.max_zoom
            || self.pending.contains(&id)
            || self.pending.len() >= 64
        {
            return false;
        }
        if self.send.try_send(id).is_err() {
            return false;
        }
        self.pending.insert(id)
    }
    pub fn poll(&mut self) -> Option<Response> {
        let result = self.results.try_recv().ok()?;
        self.pending.remove(&result.0);
        Some(result)
    }
}
