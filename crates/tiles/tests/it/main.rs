#![forbid(unsafe_code)]
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use tiles::{Cache, Loader, Record, Source, Tile};
fn directory(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mapcraft-{}-{label}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    dir
}
#[test]
fn bounded_on_every_write_and_reopen() {
    let root = directory("eviction");
    let size = || {
        fs::read_dir(&root)
            .unwrap()
            .map(|p| p.unwrap().metadata().unwrap().len())
            .sum::<u64>()
    };
    let cap = 1024;
    let mut cache = Cache::new(root.clone(), cap).unwrap();
    for key in 1..30 {
        let r = Record {
            expires: key,
            etag: format!("etag-{key}"),
            modified: String::new(),
            bytes: vec![0; key as usize * 42],
        };
        cache.put(key, &r).unwrap();
        assert!(size() <= cap);
        if r.bytes.len() as u64 > cap {
            assert!(cache.get(key).is_none())
        } else if key < 20 {
            assert_eq!(cache.get(key).unwrap().bytes, r.bytes)
        }
    }
    Cache::new(root.clone(), cap / 2).unwrap();
    assert!(size() <= cap / 2);
    fs::remove_dir_all(root).unwrap()
}

fn wait(loader: &mut Loader) -> tiles::Response {
    let start = Instant::now();
    loop {
        if let Some(result) = loader.poll() {
            return result;
        }
        assert!(
            start.elapsed() < Duration::from_secs(8),
            "tile worker timed out"
        );
        thread::sleep(Duration::from_millis(5))
    }
}
const ID: Tile = Tile { z: 1, x: 0, y: 1 };
#[test]
fn local_xyz_deduplicates_and_reports_errors() {
    let root = directory("xyz");
    fs::create_dir_all(root.join("1/0")).unwrap();
    image::RgbImage::new(16, 16)
        .save(root.join("1/0/1.png"))
        .unwrap();
    let mut loader = Loader::new(Source::local(root.clone()), Arc::new(Mutex::new(None))).unwrap();
    assert!(loader.request(ID));
    assert!(!loader.request(ID));
    assert!(wait(&mut loader).1.is_ok());
    fs::write(root.join("1/0/1.png"), b"not a png").unwrap();
    assert!(loader.request(ID));
    assert!(wait(&mut loader).1.is_err());
    assert!(!loader.request(Tile { z: 255, ..ID }));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn loopback_cache_revalidates_then_reuses() {
    let root = directory("http");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let template = format!(
        "http://{}/{{z}}/{{x}}/{{y}}.png",
        listener.local_addr().unwrap()
    );
    let server = thread::spawn(move || {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(16, 16)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        let body = bytes.into_inner();
        for n in 0..2 {
            let (mut client, _) = listener.accept().unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut b = [0];
                client.read_exact(&mut b).unwrap();
                request.extend(b);
            }
            let request = String::from_utf8(request).unwrap().to_lowercase();
            assert!(
                request.contains("user-agent: mapcraft/") && request.starts_with("get /1/0/1.png")
            );
            if n == 0 {
                write!(client,"HTTP/1.1 200 OK\r\nETag: \"test\"\r\nCache-Control: no-cache\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len()).unwrap();
                client.write_all(&body).unwrap()
            } else {
                assert!(request.contains("if-none-match: \"test\""));
                client.write_all(b"HTTP/1.1 304 Not Modified\r\nCache-Control: max-age=3600\r\nConnection: close\r\n\r\n").unwrap()
            }
        }
    });
    let cache = Cache::new(root.clone(), 8192).unwrap();
    let mut loader = Loader::new(
        Source::web("Fixture", "MapCraft", &template, 2),
        Arc::new(Mutex::new(Some(cache))),
    )
    .unwrap();
    for _ in 0..3 {
        assert!(loader.request(ID));
        wait(&mut loader).1.unwrap();
    }
    server.join().unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn cache_only_source_never_requests_a_missing_tile() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let template = format!(
        "http://{}/{{z}}/{{x}}/{{y}}.png",
        listener.local_addr().unwrap()
    );
    let source = Source::web("Fixture", "MapCraft", &template, 2).cache_only();
    assert!(!source.offline());
    let mut loader = Loader::new(source, Arc::new(Mutex::new(None))).unwrap();
    assert!(loader.request(ID));
    assert_eq!(
        wait(&mut loader).1.unwrap_err().kind(),
        std::io::ErrorKind::NotFound
    );
    listener.set_nonblocking(true).unwrap();
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}
