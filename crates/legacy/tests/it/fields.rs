use super::{NOW, snapshot, synth};
use legacy::{Severity, prepare, preview_library, read_library};
use library::{Geometry, Library, View, track_colors};
use synth::{T0, UUID_A};

fn marker(name: &str, code: u16, proximity: bool) -> Vec<u8> {
    let mut fields = vec![u8::from(proximity)];
    if proximity {
        fields.extend(25.0_f64.to_le_bytes());
    }
    fields.extend(1_u32.to_le_bytes());
    fields.extend(code.to_le_bytes());
    // Unrelated display bytes must not affect the 16-bit code.
    fields.extend([0xf1, 0x23]);
    let (lat, lon) = if name == "Beta pass" {
        (46.11, 9.21)
    } else {
        (46.1, 9.2)
    };
    synth::waypoint_with(name, 0, lat, lon, "sample", T0, &fields)
}

fn route(tail: &[u8]) -> Vec<u8> {
    synth::route_with(
        "Hut to pass",
        &[
            ("Alpha hut", 0, vec![(46.1, 9.2), (46.11, 9.21)]),
            ("Beta pass", 0, vec![]),
        ],
        &[],
        tail,
    )
}

fn activity(code: u32) -> Vec<u8> {
    let mut tail = vec![1, 0];
    tail.extend(code.to_le_bytes());
    tail.extend([0; 10]);
    tail
}

fn example(symbol: u16, tail: &[u8], color: Option<u32>, optional: Option<f64>) -> synth::Library {
    let mut source = synth::library();
    let mut data = synth::header(b"MsRcf\0");
    data.extend(marker("Alpha hut", symbol, true));
    data.extend(marker("Beta pass", 141, false));
    data.extend(route(tail));
    data.extend(synth::track_with(
        "Morning walk",
        T0,
        &synth::walk(130),
        100,
        UUID_A,
        color,
        optional,
    ));
    data.extend(synth::end_record());
    source.data = data;
    source
}

#[test]
fn known_fields_survive_storage_with_lists_geometry_and_sparse_times() {
    for (index, rgb, code, name, optional) in [
        (9, track_colors::SLATE, 7, "Hiking", None),
        (10, track_colors::RED, 1, "Driving", Some(0.0)),
        (11, track_colors::PINE, 8, "Mountaineering", Some(2.5)),
        (13, track_colors::BLUE, 7, "Hiking", None),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut source = example(10, &activity(code), Some(index), optional);
        let mut times = vec![(Some(450.0), None); 130];
        times[1].1 = Some(T0 + 1);
        source.segment = synth::segment_file(&times);
        source.write(dir.path());
        let data = read_library(dir.path()).unwrap();
        assert!(!data.issues.iter().any(|i| i.severity == Severity::Partial
            || i.subject == "track colours"
            || i.subject == "waypoint symbols"
            || i.subject == "route activities"));
        let lib = Library::open_in_memory().unwrap();
        let plan = prepare(&data, &lib, NOW).unwrap();
        lib.transaction(|l| plan.apply(l, NOW)).unwrap();
        let saved = |name: &str| {
            let item = plan.items.iter().find(|item| item.name == name).unwrap();
            lib.get_item(item.id).unwrap()
        };
        let hut = saved("Alpha hut");
        assert_eq!(hut.symbol.as_deref(), Some("hut"));
        assert_eq!(hut.extra["legacy"]["symbol_code"], 10);
        assert_eq!(saved("Beta pass").symbol.as_deref(), Some("pin-blue"));
        let route = saved("Hut to pass");
        assert_eq!(route.activity.as_deref(), Some(name));
        assert_eq!(route.extra["legacy"]["activity_code"], code);
        let Geometry::Route { points, path } = route.geometry else {
            panic!()
        };
        assert_eq!(points.len(), 2);
        assert!(points.iter().all(|p| !p.shaping));
        // The library rounds positions to 1e-7 degrees.
        assert_eq!(path.len(), data.routes[0].path.len());
        assert!(
            path.iter()
                .zip(&data.routes[0].path)
                .all(|(a, b)| a.distance(*b) < 0.01)
        );
        let track = saved("Morning walk");
        assert_eq!(track.color, Some(rgb));
        assert_eq!(track.extra["legacy"]["color_index"], index);
        assert_eq!(track.created_at, i64::from(T0) * 1000);
        assert_eq!(
            track.extra["partial_times"]["0"][1],
            i64::from(T0 + 1) * 1000
        );
        let Geometry::Track { segments } = track.geometry else {
            panic!()
        };
        assert_eq!(segments[0].points.len(), 130);
        assert_eq!(segments[0].elevation, vec![Some(450.0); 130]);
        let summer = plan.lists.iter().find(|l| l.name == "Summer").unwrap();
        let members = lib.summaries(View::List(summer.id)).unwrap();
        assert_eq!(members.len(), 2);
        assert!(members.iter().all(|m| m.id == hut.id || m.id == route.id));
        let before = snapshot(&lib);
        let again = prepare(&preview_library(dir.path()).unwrap(), &lib, NOW).unwrap();
        assert!(again.is_empty());
        assert_eq!(again.already, plan.new);
        lib.transaction(|l| again.apply(l, NOW)).unwrap();
        assert_eq!(snapshot(&lib), before);
    }
}

#[test]
fn all_device_colours_keep_distinct_indices_even_when_swatches_are_shared() {
    let dir = tempfile::tempdir().unwrap();
    let mut source = synth::library();
    let mut bytes = synth::header(b"MsRcf\0");
    for index in 1..=16 {
        bytes.extend(synth::track_with(
            &format!("Walk {index}"),
            T0,
            &synth::walk(130),
            100,
            UUID_A,
            Some(index),
            None,
        ));
    }
    bytes.extend(synth::end_record());
    source.data = bytes;
    source.write(dir.path());
    let data = preview_library(dir.path()).unwrap();
    let lib = Library::open_in_memory().unwrap();
    let plan = prepare(&data, &lib, NOW).unwrap();
    lib.transaction(|l| plan.apply(l, NOW)).unwrap();
    let mut colors = std::collections::BTreeMap::new();
    for item in &plan.items {
        let saved = lib.get_item(item.id).unwrap();
        let index = saved.extra["legacy"]["color_index"].as_u64().unwrap();
        assert_eq!(saved.name, format!("Walk {index}"));
        colors.insert(index, saved.color.unwrap());
    }
    assert_eq!(colors.len(), 16);
    for (a, b) in [
        (1, 8),
        (8, 9),
        (9, 16),
        (2, 10),
        (3, 11),
        (4, 12),
        (5, 13),
        (6, 14),
    ] {
        assert_eq!(colors[&a], colors[&b]);
    }
    // Every imported colour can be selected again in the inspector.
    assert!(
        colors
            .values()
            .all(|rgb| track_colors::PALETTE.iter().any(|(_, c)| c == rgb))
    );
}

#[test]
fn picker_codes_map_to_existing_artwork_and_keep_distinct_source_values() {
    let catalogue: Vec<serde_json::Value> = serde_json::from_str(include_str!(
        "../../../../assets/icons/symbols/symbols.json"
    ))
    .unwrap();
    let mut bytes = synth::header(b"MsRcf\0");
    for code in 0..=265 {
        bytes.extend(marker(&format!("Marker {code}"), code, code % 2 == 0));
    }
    bytes.extend(synth::end_record());
    let data = legacy::LegacyData {
        waypoints: legacy::gdb::parse(&bytes).unwrap().waypoints,
        ..Default::default()
    };
    let lib = Library::open_in_memory().unwrap();
    let plan = prepare(&data, &lib, NOW).unwrap();
    assert_eq!(plan.items.len(), 266);
    for (code, item) in plan.items.iter().enumerate() {
        assert_eq!(item.extra["legacy"]["symbol_code"], code);
        if code == 150 {
            assert!(item.symbol.is_none());
            continue;
        }
        let id = item.symbol.as_deref().unwrap();
        assert!(
            catalogue.iter().any(|entry| entry["id"] == id),
            "code {code}"
        );
    }
    for (code, id) in [
        (10, "hut"),
        (18, "pin-slate"),
        (38, "camp"),
        (44, "info"),
        (45, "parking"),
        (48, "photo"),
        (141, "pin-blue"),
        (146, "pin-red"),
        (148, "pin-pine"),
        (229, "bus-stop"),
        (258, "pin-red"),
    ] {
        assert_eq!(plan.items[code].symbol.as_deref(), Some(id));
    }
}

#[test]
fn each_activity_keeps_its_own_stored_path_between_the_same_waypoints() {
    let mut bytes = synth::header(b"MsRcf\0");
    bytes.extend(marker("Alpha hut", 10, true));
    bytes.extend(marker("Beta pass", 141, false));
    let activities = [
        "Driving",
        "Motorcycling",
        "Walking",
        "Bicycle",
        "Lorry",
        "Direct",
        "Hiking",
        "Mountaineering",
        "Touring bicycle",
        "Mountain bike",
        "Quad bike",
        "Off-road motorcycle",
        "Motorhome",
        "Off-road vehicle",
    ];
    for (code, name) in (1_u32..).zip(activities) {
        let mut path = vec![(46.1, 9.2)];
        if name != "Direct" {
            path.push((46.105, 9.2 + f64::from(code) / 1000.0));
        }
        path.push((46.11, 9.21));
        bytes.extend(synth::route_with(
            &format!("Variation {code}"),
            &[("Alpha hut", 0, path), ("Beta pass", 0, vec![])],
            &[],
            &activity(code),
        ));
    }
    bytes.extend(synth::end_record());
    let mut source = synth::library();
    source.data = bytes;
    let dir = tempfile::tempdir().unwrap();
    source.write(dir.path());
    let data = read_library(dir.path()).unwrap();
    assert!(
        !data
            .issues
            .iter()
            .any(|issue| issue.reason.contains("activity"))
    );
    let lib = Library::open_in_memory().unwrap();
    let plan = prepare(&data, &lib, NOW).unwrap();
    assert_eq!(plan.new.routes, activities.len());
    lib.transaction(|l| plan.apply(l, NOW)).unwrap();
    for (route, name) in data.routes.iter().zip(activities) {
        let item = plan.items.iter().find(|i| i.name == route.name).unwrap();
        let Geometry::Route { path, .. } = &item.geometry else {
            panic!()
        };
        assert_eq!(*path, route.path);
        assert_eq!(path.len(), if name == "Direct" { 2 } else { 3 });
        let saved = lib.get_item(item.id).unwrap();
        assert_eq!(saved.activity.as_deref(), Some(name));
        let Geometry::Route { path: stored, .. } = saved.geometry else {
            panic!()
        };
        assert_eq!(stored.len(), path.len());
        assert!(stored.iter().zip(path).all(|(a, b)| a.distance(*b) < 0.01));
    }
}

#[test]
fn unknown_codes_stay_raw_and_are_reported_before_and_after_import() {
    for (symbol, index, code) in [(150, 0, 0), (266, 17, 15), (u16::MAX, u32::MAX, u32::MAX)] {
        let dir = tempfile::tempdir().unwrap();
        example(symbol, &activity(code), Some(index), None).write(dir.path());
        let preview = preview_library(dir.path()).unwrap();
        let data = read_library(dir.path()).unwrap();
        assert_eq!(preview.issues, data.issues);
        for field in [
            format!("symbol code {symbol}"),
            format!("activity code {code}"),
            format!("colour code {index}"),
        ] {
            assert!(
                data.issues
                    .iter()
                    .any(|i| i.severity == Severity::Partial && i.reason.contains(&field))
            );
        }
        let lib = Library::open_in_memory().unwrap();
        let plan = prepare(&data, &lib, NOW).unwrap();
        lib.transaction(|l| plan.apply(l, NOW)).unwrap();
        assert_eq!(plan.new.total(), 4);
        for item in &plan.items {
            let saved = lib.get_item(item.id).unwrap();
            let raw = &saved.extra["legacy"];
            match saved.geometry {
                Geometry::Waypoint { .. } if saved.name == "Alpha hut" => {
                    assert!(saved.symbol.is_none());
                    assert_eq!(raw["symbol_code"], symbol);
                }
                Geometry::Route { .. } => {
                    assert!(saved.activity.is_none());
                    assert_eq!(raw["activity_code"], code);
                }
                Geometry::Track { .. } => {
                    assert!(saved.color.is_none());
                    assert_eq!(raw["color_index"], index);
                }
                _ => {}
            }
        }
        assert!(prepare(&data, &lib, NOW).unwrap().is_empty());
    }
}

#[test]
fn missing_and_truncated_fields_do_not_borrow_neighbouring_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let mut bad = activity(7);
    bad[0] = 0;
    for tail in [&bad[..], &activity(7)[..15], &[]] {
        let mut source = example(18, tail, None, None);
        let mut bytes = synth::header(b"MsRcf\0");
        for (i, prefix) in [&[0, 1, 0, 0, 0, 10][..], &[1, 0, 0], &[]]
            .iter()
            .enumerate()
        {
            bytes.extend(synth::waypoint_with(
                &format!("Short {i}"),
                0,
                46.0,
                9.0,
                "",
                T0,
                prefix,
            ));
        }
        bytes.extend(&source.data[synth::header(b"MsRcf\0").len()..]);
        source.data = bytes;
        source.write(dir.path());
        let data = preview_library(dir.path()).unwrap();
        assert!(
            data.waypoints[..3]
                .iter()
                .all(|w| w.after_proximity.is_none())
        );
        assert_eq!(data.routes[0].activity_code, None);
        assert_eq!(data.tracks[0].color_index, None);
        for subject in ["waypoint symbols", "route activities", "track colours"] {
            assert!(data.issues.iter().any(|i| i.subject == subject));
        }
    }
}
