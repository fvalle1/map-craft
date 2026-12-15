#![forbid(unsafe_code)]
use std::{fs, path::Path, process::Command};

#[test]
fn rejects_bad_coordinates_without_creating_a_window() {
    for pos in ["99,1", "1,181", "0,NaN", ""] {
        let output = Command::new(env!("CARGO_BIN_EXE_mapcraft"))
            .args(["--center", pos, "--tiles", "missing"])
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(!String::from_utf8_lossy(&output.stderr).contains("panicked"));
    }
}

// Invented contours, paths and river. Only the tile addresses use real-world coordinates.
fn generate(root: &Path) {
    use eframe::egui::{Pos2, Rect, vec2};
    let mut cache = tiles::Cache::new(root.join("mapcraft/tiles"), 64 * 1024 * 1024).unwrap();
    let center = geo::Coord::new(44.39, 7.55).unwrap();
    let camera = ui::Camera::new(center, 13.).unwrap();
    for (tile, rect) in camera.visible(Rect::from_center_size(Pos2::ZERO, vec2(1280., 800.))) {
        let dir = root.join(tile.z.to_string()).join(tile.x.to_string());
        fs::create_dir_all(&dir).unwrap();
        let image = image::RgbImage::from_fn(512, 512, |i, j| {
            let x = (rect.left() + i as f32 * 0.5) * 0.01;
            let y = (rect.top() + j as f32 * 0.5) * 0.01;
            let river =
                (y + 0.36 * x - 0.44 * (x * 1.6).sin() - 0.05 * (x * 5.).sin() - 0.18).abs();
            let ridge = (1.45 * x + 0.42 * y).sin() * 0.32
                + (1.6 * y - 0.31 * x).cos() * 0.26
                + 0.12 * (x * 3.1 + y * 2.7).sin();
            let z = river * 0.88 + ridge + 0.055 * (x * 6. - y * 2.).cos();
            let woods = z + 0.085 * (x * 10. + y * 4.).sin() + 0.04 * (y * 19. - x * 5.).sin();
            let mut rgb = if woods < 0.24 || woods > 2.65 {
                [243, 239, 216]
            } else if woods < 1.6 {
                [191, 218, 176]
            } else {
                [221, 229, 199]
            };
            if (z * 8.).rem_euclid(1.) < 0.105 && river > 0.1 {
                rgb = if (z * 8.).floor().rem_euclid(5.) < 1. {
                    [174, 150, 116]
                } else {
                    [198, 185, 152]
                }
            }
            if river < 0.032 {
                rgb = [99, 178, 205]
            }
            let trail = (x - 0.7 * y - 0.3 * (3. * y).sin() - 0.09 * (11. * y).cos() - 1.6).abs();
            if trail < 0.016 && (y * 13.).rem_euclid(1.) < 0.65 {
                rgb = [166, 88, 49]
            }
            let road = (y + 0.36 * x - 0.37 * (x * 1.6).sin() + 0.11).abs();
            if road < 0.043 {
                rgb = [183, 156, 111]
            }
            if road < 0.032 {
                rgb = [255, 251, 242]
            }
            image::Rgb(rgb)
        });
        let file = dir.join(format!("{}.png", tile.y));
        image::imageops::resize(&image, 256, 256, image::imageops::FilterType::Triangle)
            .save(&file)
            .unwrap();
        let record = tiles::Record {
            bytes: fs::read(file).unwrap(),
            expires: u64::MAX,
            etag: String::new(),
            modified: String::new(),
        };
        for source in [tiles::Source::streets(), tiles::Source::topo()] {
            cache.put(source.cache_key(tile).unwrap(), &record).unwrap();
        }
    }
}

fn synthetic_graph(path: &Path) -> Result<()> {
    let center = geo::Coord::new(44.39, 7.55).ok_or("invalid centre")?;
    let camera = ui::Camera::new(center, 13.).ok_or("invalid camera")?;
    let bends = [
        (-260., 140.),
        (-225., 113.),
        (-238., 93.),
        (-169., 89.),
        (-143., 40.),
        (-107., 24.),
        (-100., -17.),
        (-64., -30.),
        (-32., -11.),
        (-16., 16.),
        (34., 20.),
        (80., -27.),
        (46., -43.),
        (116., -68.),
        (94., -89.),
        (136., -108.),
        (175., -80.),
        (212., -87.),
        (260., -140.),
    ];
    let nodes = (1_i64..)
        .zip(bends)
        .map(|(i, (x, y))| (i, camera.at(eframe::egui::vec2(x, y))))
        .collect();
    let way = osm::Way {
        id: 1,
        nodes: (1..=bends.len() as i64).collect(),
        tags: [("highway".into(), "path".into())].into(),
    };
    route::Graph::build(&osm::Extract {
        nodes,
        ways: vec![way],
        ..Default::default()
    })
    .save(fs::File::create(path)?)?;
    Ok(())
}

fn synthetic_terrain(root: &Path) -> Result<()> {
    let mut tile = Vec::with_capacity(1201 * 1201 * 2);
    for row in 0..=1200 {
        let y = (f64::from(row) - 732.) * 0.07;
        for col in 0..=1200 {
            let x = (f64::from(col) - 660.) * 0.05;
            let river =
                (y + 0.36 * x - 0.44 * (x * 1.6).sin() - 0.05 * (x * 5.).sin() - 0.18).abs();
            let ridge = (1.45 * x + 0.42 * y).sin() * 0.32
                + (1.6 * y - 0.31 * x).cos() * 0.26
                + 0.12 * (x * 3.1 + y * 2.7).sin();
            let height = 900. + 320. * (river * 0.88 + ridge + 0.055 * (x * 6. - y * 2.).cos());
            // A void at the eastern edge exposes the original river through
            // both layers and exercises the partial coverage indication.
            let sample = if x > 3.7 { i16::MIN } else { height as i16 };
            tile.extend_from_slice(&sample.to_be_bytes());
        }
    }
    fs::write(root.join("N44E007.hgt"), tile)?;
    Ok(())
}

#[test]
fn offline_snapshot() -> Result<()> {
    let Some(dir) = std::env::var_os("MAPCRAFT_SNAPSHOT_DIR") else {
        eprintln!("Skipping GPU readback because MAPCRAFT_SNAPSHOT_DIR is unset");
        return Ok(());
    };
    let root = std::env::temp_dir().join(format!("mapcraft-xyz-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    generate(&root);
    let db = root.join("demo.mapcraft");
    synthetic_library(&db);
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    for mode in [
        "light",
        "dark",
        "find",
        "palette",
        "inspector",
        "gpx-import",
        "notifications",
        "osm",
        "topo",
        "route",
        "route-failed",
        "planner",
        "profile",
        "track-tools",
        "device-send",
        "terrain",
    ] {
        let path = dir.join(format!("map-{mode}.png"));
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_mapcraft"));
        if mode.starts_with("route") {
            cmd.env("MAPCRAFT_SNAPSHOT_ROUTE", "1");
            if mode == "route" {
                let graph = root.join("trail.graph");
                synthetic_graph(&graph)?;
                cmd.arg("--graph").arg(graph);
            }
        } else {
            cmd.arg("--library").arg(&db);
        }
        cmd.args(["--center", "44.39,7.55", "--zoom", "13", "--snapshot"])
            .arg(&path);
        let source = match mode {
            "osm" => Some(tiles::Source::streets()),
            "topo" => Some(tiles::Source::topo()),
            _ => None,
        };
        if source.is_some() {
            cmd.args(["--cached-map", mode])
                .env("XDG_CACHE_HOME", &root);
        } else {
            cmd.arg("--tiles")
                .arg(&root)
                .env("MAPCRAFT_TILE_ATTRIBUTION", "MapCraft · Synthetic terrain");
            if mode == "dark" {
                cmd.arg("--dark");
            }
        }
        if mode == "planner" {
            cmd.env("MAPCRAFT_SNAPSHOT_PLANNER", "1");
        }
        if mode == "gpx-import" {
            cmd.env("MAPCRAFT_SNAPSHOT_GPX_IMPORT", "1");
        }
        if matches!(mode, "find" | "palette") {
            cmd.env("MAPCRAFT_SNAPSHOT_FIND", mode);
        }
        if mode == "inspector" {
            cmd.env("MAPCRAFT_SNAPSHOT_INSPECTOR", "1");
        }
        if mode == "device-send" {
            let mount = root.join("Trail GPS");
            fs::create_dir_all(mount.join("GPX"))?;
            cmd.arg("--device-folder")
                .arg(mount)
                .env("MAPCRAFT_SNAPSHOT_SEND", "1");
        }
        if mode == "track-tools" {
            cmd.env("MAPCRAFT_SNAPSHOT_TRACK_TOOLS", "1");
        }
        if mode == "profile" {
            cmd.env("MAPCRAFT_SNAPSHOT_PROFILE", "1");
        }
        if mode == "terrain" {
            synthetic_terrain(&root)?;
            cmd.arg("--dem")
                .arg(&root)
                .env("MAPCRAFT_SNAPSHOT_TERRAIN", "1");
        }
        if mode == "notifications" {
            cmd.env("MAPCRAFT_SNAPSHOT_NOTICES", "1");
        }
        let result = cmd.output().unwrap();
        assert!(
            result.status.success(),
            "{:?}",
            String::from_utf8_lossy(&result.stderr)
        );
        let tree = fs::read_to_string(path.with_extension("accesskit.txt")).unwrap();
        if mode == "planner" {
            for label in [
                "Maximum SAC grade",
                "Graph or .osm.pbf path",
                "Destination latitude, longitude",
                "Preview route",
                "Return to start",
            ] {
                assert!(tree.contains(label), "{label} missing in {tree}");
            }
            continue;
        }
        if mode == "find" {
            assert!(
                tree.contains("Name, notes or coordinates")
                    && tree.contains("Save filters as a smart list"),
                "{tree}"
            );
        }
        if mode == "palette" {
            assert!(
                tree.contains("Search commands") && tree.contains("tool.measure"),
                "{tree}"
            );
        }
        if mode == "terrain" {
            for label in [
                "Local HGT",
                "partial coverage",
                "WGS84",
                "m contours",
                "Steep ≥12%",
            ] {
                assert!(tree.contains(label), "{tree}");
            }
        }
        if mode == "inspector" {
            for label in ["Latitude", "Longitude", "Elevation (m)", "Notes", "Cancel"] {
                assert!(tree.contains(label), "{tree}");
            }
        }
        if mode == "device-send" {
            for label in [
                "Devices · Trail GPS",
                "Send to device",
                "Maximum points per track",
                "Send routes as tracks",
                "Preview",
                "Send GPX",
                "Cancel",
            ] {
                assert!(tree.contains(label), "{tree}");
            }
            assert_eq!(fs::read_dir(root.join("Trail GPS/GPX"))?.count(), 0);
            continue;
        }
        if mode == "track-tools" {
            for label in [
                "Track tools",
                "First point",
                "Last point",
                "Split point",
                "Split Track on Map",
                "Trim to range",
                "New track from range",
                "Maximum points",
                "Simplify",
                "Reverse track",
                "Cancel",
            ] {
                assert!(tree.contains(label), "{tree}");
            }
            continue;
        }
        if mode == "profile" {
            for label in [
                "New track from profile range",
                "Split Here at Profile Cursor",
                "Range",
                "Play or pause track",
                "Switch profile between distance and time",
            ] {
                assert!(tree.contains(label), "{tree}");
            }
            continue;
        }
        if mode == "notifications" {
            assert!(
                tree.contains("Clear history")
                    && tree.contains("Notifications · Close panel [toggled=True]"),
                "{tree}"
            );
        }
        if mode.starts_with("route") {
            assert!(tree.contains("Route (R) [selected=true]"), "{tree}");
            if mode == "route" {
                assert!(
                    tree.contains("Finish route") && tree.contains("Tobler"),
                    "{tree}"
                );
            } else {
                assert!(
                    tree.contains("Leg 1 failed") && tree.contains("Keep this failed leg straight"),
                    "{tree}"
                );
                assert!(!tree.contains("Finish route"));
            }
            continue;
        }
        if mode == "gpx-import" {
            for label in ["GPX file path", "Import", "Cancel"] {
                assert!(tree.contains(label), "{tree}");
            }
            continue;
        }
        for label in [
            "File",
            "Zoom in",
            "North valley",
            "Weekend walks",
            "Ridge traverse",
            "Valley walk",
            "Birch spring · waypoint · Spring",
            "Upper saddle · waypoint · Pass",
            "Zoom out",
            "Reset north up",
            "Centre",
            "Hide inspector [toggled=True]",
            "Hide sidebar [toggled=True]",
            "Hide elevation profile [toggled=True]",
            "Select (V) [selected=true]",
            "Pan (H) [selected=false]",
        ] {
            assert!(tree.contains(label), "{tree}");
        }
        if let Some(source) = source {
            assert!(tree.contains(&format!("Map, {}.", source.name)), "{tree}");
            assert!(
                tree.contains("Button  © OpenStreetMap contributors"),
                "{tree}"
            );
            assert_eq!(tree.contains("OpenTopoMap (CC-BY-SA)"), mode == "topo");
            assert!(tree.contains("Map loaded"), "{tree}");
        } else {
            assert!(
                tree.contains("Button  MapCraft · Synthetic terrain"),
                "{tree}"
            );
        }
        let img = image::open(path).unwrap().to_rgb8();
        assert!(img.pixels().any(|p| p.0 == [99, 178, 205]));
    }
    fs::remove_dir_all(root).unwrap();
    Ok(())
}

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
#[path = "../../src/storage.rs"]
mod storage;

fn synthetic_library(path: &Path) {
    use library::{Geometry, Item, Library, RoutePoint, Segment};
    let mut engine =
        engine::Engine::new(Library::open(path).unwrap(), Box::new(engine::SystemClock)).unwrap();
    let at = |x, y| {
        ui::Camera::new(geo::Coord::new(44.39, 7.55).unwrap(), 13.)
            .unwrap()
            .at(eframe::egui::vec2(x, y))
    };
    let route = vec![
        at(-206., 102.),
        at(-143., 83.),
        at(-123., 48.),
        at(-69., 44.),
        at(-46., 12.),
        at(23., -2.),
        at(6., -24.),
        at(66., -48.),
        at(48., -77.),
        at(113., -92.),
        at(153., -146.),
    ];
    let track = vec![
        at(-193., -148.),
        at(-156., -103.),
        at(-118., -99.),
        at(-109., -71.),
        at(-95., -30.),
        at(-35., -39.),
        at(8., 13.),
        at(52., 105.),
        at(112., 116.),
        at(153., 171.),
    ];
    let when = 1_750_000_000_000;
    let mut items = vec![
        Item::new(
            "Birch spring",
            Geometry::Waypoint {
                at: at(66., -48.),
                elevation: None,
            },
            when,
        ),
        Item::new(
            "Upper saddle",
            Geometry::Waypoint {
                at: at(-143., 83.),
                elevation: None,
            },
            when,
        ),
        Item::new(
            "Ridge traverse",
            Geometry::Route {
                points: route
                    .iter()
                    .map(|&at| RoutePoint { at, shaping: false })
                    .collect(),
                path: route,
            },
            when,
        ),
        Item::new(
            "Valley walk",
            Geometry::Track {
                segments: vec![Segment {
                    elevation: [860., 905., 886., 907., 949., 930., 942., 965., 926., 936.]
                        .into_iter()
                        .map(Some)
                        .collect(),
                    times: (0..track.len())
                        .map(|i| when + i as i64 * 480_000)
                        .collect(),
                    points: track,
                }],
            },
            when,
        ),
    ];
    for (item, symbol) in items.iter_mut().zip(["spring", "Pass"]) {
        item.symbol = Some(symbol.to_owned());
    }
    engine
        .run(
            "library.new_folder",
            serde_json::json!({"name":"Weekend walks"}),
        )
        .unwrap();
    let folder = engine.library().folders().unwrap().remove(0);
    engine
        .run(
            "library.new_list",
            serde_json::json!({"name":"North valley","folder":folder.id}),
        )
        .unwrap();
    let list = engine.library().lists().unwrap().remove(0);
    engine
        .execute(Box::new(engine::PutItems {
            items,
            list: Some(list.id),
            provenance: vec![],
        }))
        .unwrap();
}

#[test]
fn recovery_skips_bad_and_unrelated_backups_and_preserves_original() {
    let root = std::env::temp_dir().join(format!("mc-recovery-{}", std::process::id()));
    let backups = root.join("Backups");
    fs::create_dir_all(&backups).unwrap();
    let db = root.join("walks.mapcraft");
    synthetic_library(&db);
    let (engine, notice) = storage::open(Some(&db), false).unwrap();
    assert!(notice.is_none());
    let original = engine.library().summaries(library::View::All).unwrap();
    drop(engine);
    fs::write(&db, b"broken library").unwrap();
    fs::write(
        backups.join("walks-99990101-000000.mapcraft"),
        b"broken backup",
    )
    .unwrap();
    drop(library::Library::open(&backups.join("other-99990101-000000.mapcraft")).unwrap());
    let (engine, notice) = storage::open(Some(&db), false).unwrap();
    assert!(notice.unwrap().contains("Recovered"));
    assert_eq!(fs::read(&db).unwrap(), b"broken library");
    let restored = engine.library().summaries(library::View::All).unwrap();
    assert!(!restored.is_empty());
    assert!(
        original
            .iter()
            .all(|r| restored.iter().any(|s| s.id == r.id))
    );
    drop(engine);
    fs::remove_dir_all(root).unwrap();
}
