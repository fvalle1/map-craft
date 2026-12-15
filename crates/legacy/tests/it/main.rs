#![forbid(unsafe_code)]
mod fields;
mod synth;

use legacy::{ItemType, LegacyData, Severity, gdb, gfi, prepare, read_library, segments};
use library::{Geometry, Library, View};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const NOW: i64 = 1_800_000_000_000;

fn written() -> (tempfile::TempDir, legacy::LegacyData) {
    let dir = tempfile::tempdir().unwrap();
    synth::library().write(dir.path());
    let data = read_library(dir.path()).unwrap();
    (dir, data)
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// Everything a user could see in the library, in a comparable form.
fn snapshot(lib: &Library) -> String {
    let mut out = String::new();
    for view in [View::All, View::Trash, View::Unlisted] {
        let names: Vec<String> = lib
            .summaries(view)
            .unwrap()
            .iter()
            .map(|s| format!("{}:{}", s.id.0, s.name))
            .collect();
        out += &format!("{view:?}={names:?}\n");
    }
    for f in lib.folders().unwrap() {
        out += &format!("folder {f:?}\n");
    }
    for l in lib.lists().unwrap() {
        let members: Vec<_> = lib
            .summaries(View::List(l.id))
            .unwrap()
            .iter()
            .map(|s| s.id.0)
            .collect();
        out += &format!("list {:?} {members:?}\n", l);
    }
    out
}

#[test]
fn synthetic_library_decodes_items_lists_and_folders() {
    let (_dir, data) = written();
    let names: Vec<&str> = data.waypoints.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(names, ["Alpha hut", "Beta pass", "Gamma lake"]);
    let hut = &data.waypoints[0];
    assert!(close(hut.at.lat(), 46.1) && close(hut.at.lon(), 9.2));
    assert_eq!(hut.comment, "A made-up hut");
    assert_eq!(data.waypoints[2].comment, "line one\nline two");
    assert!(data.waypoints[1].created > data.waypoints[0].created);

    let route = &data.routes[0];
    assert_eq!(route.points.len(), 2);
    assert_eq!(route.points[0].at, hut.at);
    assert_eq!(
        route.points[1].at, data.waypoints[1].at,
        "the last point is resolved by name"
    );
    assert_eq!(route.path.first(), Some(&route.points[0].at));
    assert_eq!(route.path.last(), Some(&route.points[1].at));
    assert!(
        route.path.len() > route.points.len(),
        "the cached path keeps its bends"
    );

    let track = &data.tracks[0];
    let seg = &track.segments[0];
    assert_eq!(
        seg.points.len(),
        synth::walk(130).len(),
        "shared block boundaries count once"
    );
    assert_eq!(seg.elevation.len(), seg.points.len());
    assert!(
        seg.elevation.windows(2).all(|w| w[1] > w[0]),
        "joined by index"
    );
    assert!(seg.times.windows(2).all(|w| w[1] > w[0]));
    assert!(track.created.is_some());

    let summer = data.lists.iter().find(|l| l.name == "Summer").unwrap();
    assert!(
        summer
            .members
            .contains(&(ItemType::Route, "Hut to pass".into()))
    );
    let trips = data.folders.iter().find(|f| f.name == "Trips").unwrap();
    assert_eq!(summer.folder, Some(trips.id));
    assert!(
        data.issues
            .iter()
            .any(|i| i.severity == Severity::NotImportedYet && i.subject.contains("Adventures")),
        "unsupported data is reported, not passed over"
    );
    assert!(!data.issues.iter().any(|i| i.severity == Severity::Skipped));
}

#[test]
fn import_keeps_the_tree_and_turns_smart_lists_into_plain_ones() {
    let (_dir, data) = written();
    let lib = Library::open_in_memory().unwrap();
    let plan = prepare(&data, &lib, NOW).unwrap();
    lib.transaction(|l| plan.apply(l, NOW)).unwrap();

    let folders = lib.folders().unwrap();
    let top = folders.iter().find(|f| f.parent.is_none()).unwrap();
    assert!(top.name.starts_with("Imported from BaseCamp"));
    let trips = folders.iter().find(|f| f.name == "Trips").unwrap();
    assert_eq!(trips.parent, Some(top.id));

    let lists = lib.lists().unwrap();
    let recent = lists.iter().find(|l| l.name == "Recent").unwrap();
    assert!(recent.rule.is_none(), "smart lists become plain lists");
    assert!(!recent.note.is_empty(), "with a note saying so");
    assert_eq!(recent.folder, Some(trips.id));
    let members = lib.summaries(View::List(recent.id)).unwrap();
    assert_eq!(members.len(), 2);

    // Items in no list, and the reference app's unlisted list, end up together.
    let unlisted = lists
        .iter()
        .find(|l| l.name.starts_with("Unlisted"))
        .unwrap();
    let loose: Vec<String> = lib
        .summaries(View::List(unlisted.id))
        .unwrap()
        .into_iter()
        .map(|s| s.name)
        .collect();
    assert!(loose.contains(&"Morning walk".to_owned()));
    assert!(loose.contains(&"Gamma lake".to_owned()));
    assert!(!loose.contains(&"Alpha hut".to_owned()));
    assert!(lib.summaries(View::Unlisted).unwrap().is_empty());

    let all = lib.summaries(View::All).unwrap();
    assert_eq!(all.len(), plan.new.total());
    let track = all.iter().find(|s| s.name == "Morning walk").unwrap();
    let Geometry::Track { segments } = lib.get_item(track.id).unwrap().geometry else {
        panic!("not a track")
    };
    assert_eq!(segments[0].times.len(), segments[0].points.len());
    assert!(segments[0].times[0] < segments[0].times[1]);
}

#[test]
fn sparse_times_keep_their_segment_and_point_indices_through_storage() {
    let dir = tempfile::tempdir().unwrap();
    let mut source = synth::library();
    let attrs: Vec<_> = (0..130)
        .map(|i| (None, (i == 1 || i == 100).then_some(synth::T0 + i)))
        .collect();
    source.segment = synth::segment_file(&attrs);
    source.write(dir.path());
    let mut data = legacy::preview_library(dir.path()).unwrap();
    let track = &mut data.tracks[0];
    track.created = None;
    let mut dense = track.segments[0].clone();
    dense.times.fill(Some(i64::from(synth::T0)));
    track.segments.insert(0, dense);
    let mut empty = track.segments[1].clone();
    empty.times.clear();
    track.segments.push(empty);

    let lib = Library::open_in_memory().unwrap();
    let plan = prepare(&data, &lib, NOW).unwrap();
    assert!(!plan.issues.iter().any(|i| i.severity == Severity::Partial));
    lib.transaction(|l| plan.apply(l, NOW)).unwrap();
    let item = plan
        .items
        .iter()
        .find(|i| matches!(i.geometry, Geometry::Track { .. }))
        .unwrap();
    let saved = lib.get_item(item.id).unwrap();
    assert!(data.issues.iter().any(
        |issue| issue.subject == "track colours" && issue.severity == Severity::NotImportedYet
    ));
    assert!(saved.color.is_none());
    let expected: Vec<_> = attrs
        .iter()
        .map(|(_, t)| t.map(|t| i64::from(t) * 1000))
        .collect();
    assert_eq!(
        saved.extra["partial_times"],
        serde_json::json!({"1": expected})
    );
    let Geometry::Track { segments } = saved.geometry else {
        panic!("not a track")
    };
    assert_eq!(
        segments[0].times,
        vec![i64::from(synth::T0) * 1000; attrs.len()]
    );
    assert!(segments[1].times.is_empty() && segments[2].times.is_empty());
    assert_eq!(segments[1].points.len(), expected.len());
    assert!(prepare(&data, &lib, NOW).unwrap().is_empty());
}

#[test]
fn reimport_adds_nothing() {
    let (_dir, data) = written();
    let lib = Library::open_in_memory().unwrap();
    let first = prepare(&data, &lib, NOW).unwrap();
    lib.transaction(|l| first.apply(l, NOW)).unwrap();
    let after_first = snapshot(&lib);

    let second = prepare(&data, &lib, NOW + 1000).unwrap();
    assert!(second.is_empty());
    assert_eq!(second.already, first.new);
    lib.transaction(|l| second.apply(l, NOW + 1000)).unwrap();
    assert_eq!(snapshot(&lib), after_first);
}

#[test]
fn undo_removes_everything_imported_and_redo_restores_it() {
    let (_dir, data) = written();
    let lib = Library::open_in_memory().unwrap();
    lib.new_list("mine", None, None).unwrap();
    let before = snapshot(&lib);
    let plan = prepare(&data, &lib, NOW).unwrap();
    lib.transaction(|l| plan.apply(l, NOW)).unwrap();
    let applied = snapshot(&lib);
    assert_ne!(applied, before);
    lib.transaction(|l| plan.undo(l)).unwrap();
    assert_eq!(snapshot(&lib), before);
    assert!(prepare(&data, &lib, NOW).unwrap().already.total() == 0);
    lib.transaction(|l| plan.apply(l, NOW)).unwrap();
    assert_eq!(snapshot(&lib), applied);
}

fn fingerprint(dir: &Path) -> BTreeMap<PathBuf, (Vec<u8>, std::time::SystemTime)> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            let meta = std::fs::metadata(&p).unwrap();
            if meta.is_dir() {
                stack.push(p);
            } else {
                out.insert(
                    p.clone(),
                    (std::fs::read(&p).unwrap(), meta.modified().unwrap()),
                );
            }
        }
    }
    out
}

#[test]
fn the_source_folder_is_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    synth::library().write(dir.path());
    let before = fingerprint(dir.path());
    let data = read_library(dir.path()).unwrap();
    let lib = Library::open_in_memory().unwrap();
    let plan = prepare(&data, &lib, NOW).unwrap();
    lib.transaction(|l| plan.apply(l, NOW)).unwrap();
    assert_eq!(fingerprint(dir.path()), before);
}

#[test]
fn a_damaged_main_file_falls_back_to_the_backup_copy() {
    let dir = tempfile::tempdir().unwrap();
    synth::library().write(dir.path());
    let main = dir.path().join("Database/4.8/AllData.gdb");
    std::fs::write(&main, b"garbage").unwrap();
    let data = read_library(dir.path()).unwrap();
    assert_eq!(data.waypoints.len(), 3);
    assert!(data.issues.iter().any(|i| i.reason.contains(".bak")));
}

#[test]
fn one_bad_record_is_skipped_and_reported() {
    let mut data = synth::header(b"MsRcf\0");
    data.extend(synth::waypoint("Fine", 0, 45.0, 8.0, "", synth::T0));
    data.extend(synth::record(b'W', b"Broken\0\x01"));
    data.extend(synth::waypoint("Also fine", 0, 45.1, 8.1, "", synth::T0));
    data.extend(synth::end_record());
    let parsed = gdb::parse(&data).unwrap();
    assert_eq!(parsed.waypoints.len(), 2);
    let skipped: Vec<_> = parsed
        .issues
        .iter()
        .filter(|i| i.severity == Severity::Skipped)
        .collect();
    assert_eq!(skipped.len(), 1);
    assert!(
        skipped[0].subject.contains("Broken"),
        "named where readable"
    );
}

#[test]
fn missing_segment_files_keep_positions_and_say_so() {
    let dir = tempfile::tempdir().unwrap();
    synth::library().write(dir.path());
    std::fs::remove_file(
        dir.path()
            .join("Database/4.8/TrackSegments")
            .join(synth::UUID_A),
    )
    .unwrap();
    let data = read_library(dir.path()).unwrap();
    let seg = &data.tracks[0].segments[0];
    assert!(!seg.points.is_empty() && seg.elevation.is_empty() && seg.times.is_empty());
    assert!(
        data.issues
            .iter()
            .any(|i| i.severity == Severity::Partial && i.subject.contains("Morning walk"))
    );
}

/// Runs every parser on `bytes`; none may panic.
fn parse_all(bytes: &[u8]) -> [bool; 3] {
    [
        gdb::parse(bytes).is_ok(),
        gfi::parse(bytes).is_ok(),
        segments::parse(bytes).is_ok(),
    ]
}

#[test]
fn hostile_input() {
    let lib = synth::library();
    for file in [&lib.data, &lib.folders, &lib.segment] {
        let mut bytes = file.clone();
        for i in 0..bytes.len() {
            // Truncated: an error, or a result that admits data is missing.
            let cut = &bytes[..i];
            if let Ok(d) = gdb::parse(cut) {
                assert!(!d.issues.is_empty(), "truncation at {i} went unnoticed");
            }
            assert!(segments::parse(cut).is_err() || cut.len() == bytes.len());
            let _ = gfi::parse(cut);
            for flip in [0xff, 0x01, 0x80] {
                bytes[i] ^= flip;
                parse_all(&bytes);
                bytes[i] ^= flip;
            }
        }
    }
    // Huge lengths in every record header position.
    let mut huge = lib.data.clone();
    let start = huge
        .windows(12)
        .position(|w| w == b"SynthWriter\0")
        .unwrap()
        + 12;
    huge[start..start + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    let parsed = gdb::parse(&huge).unwrap();
    assert!(parsed.waypoints.is_empty());
    assert!(
        parsed
            .issues
            .iter()
            .any(|i| i.severity == Severity::Skipped)
    );
    // Wrong magic.
    let mut wrong = lib.data.clone();
    wrong[0] = b'X';
    assert_eq!(parse_all(&wrong), [false, false, false]);
    // A point count far beyond the file.
    let mut seg = lib.segment.clone();
    let count_at = seg.windows(12).position(|w| w == b"SynthWriter\0").unwrap() + 12;
    seg[count_at..count_at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(segments::parse(&seg).is_err());
    // Random bytes.
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    for n in 0..300 {
        let garbage: Vec<u8> = (0..n * 7)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                state as u8
            })
            .collect();
        assert_eq!(parse_all(&garbage), [false, false, false]);
    }
    // Random records behind a valid header.
    for n in 0..200 {
        let mut f = synth::header(b"MsRcf\0");
        f.extend((0..n * 13).map(|i| ((i * 31 + n * 7) % 251) as u8));
        let _ = parse_all(&f);
    }
}

#[test]
fn hostile_route_and_track_records_do_not_hang() {
    // A record full of plausible-looking counts must still finish quickly.
    let mut p = b"Spiky\0\x01\x05\x00\x00\x00".to_vec();
    for i in 0..20_000u32 {
        p.extend_from_slice(&(i % 50).to_le_bytes());
    }
    for ty in *b"RT" {
        let mut f = synth::header(b"MsRcf\0");
        f.extend(synth::record(ty, &p));
        f.extend(synth::end_record());
        let started = std::time::Instant::now();
        let parsed = gdb::parse(&f).unwrap();
        assert!(parsed.routes.is_empty() && parsed.tracks.is_empty());
        assert_eq!(parsed.issues.len(), 1);
        assert!(started.elapsed() < std::time::Duration::from_secs(20));
    }
}

#[test]
fn segment_entries_skip_sensor_fields() {
    // Elevation and time, then a f64 and two one-byte sensor fields, each behind a flag.
    let mut f = synth::header(b"MsRcf\0");
    f.extend_from_slice(&2u32.to_le_bytes());
    for i in 0..2u32 {
        f.push(1);
        f.extend_from_slice(&(100.0 + f64::from(i)).to_le_bytes());
        f.push(1);
        f.extend_from_slice(&(synth::T0 + i).to_le_bytes());
        f.extend_from_slice(&[0, 0, 0, 1]);
        f.extend_from_slice(&21.5f64.to_le_bytes());
        f.extend_from_slice(&[1, 120, 1, 80]);
        f.extend_from_slice(&[0; 9]);
    }
    let points = segments::parse(&f).unwrap();
    assert_eq!(points.len(), 2);
    assert!(points[1].elevation > points[0].elevation);
    assert!(points[1].time > points[0].time);
    assert!(points.iter().all(|p| p.sensors));
    // A field whose size is unknown is refused, not guessed.
    let mut unknown = f.clone();
    let first_flag = unknown.len() - 2 * 39 + 14;
    unknown[first_flag] = 1;
    assert!(segments::parse(&unknown).is_err());
}

#[test]
fn segment_names_cannot_escape_the_library() {
    let pts = synth::walk(5);
    let mut f = synth::header(b"MsRcf\0");
    f.extend(synth::track(
        "Sneaky",
        synth::T0,
        &pts,
        100,
        "../../etc/passwd",
    ));
    f.extend(synth::end_record());
    let parsed = gdb::parse(&f).unwrap();
    assert!(parsed.tracks.is_empty());
    assert_eq!(parsed.issues.len(), 1);
}

// ---- opt-in tests on the user's local files -------------------------------------------

fn env_dir(var: &str) -> Option<PathBuf> {
    match std::env::var_os(var) {
        Some(p) => Some(PathBuf::from(p)),
        None => {
            eprintln!("Skipping: {var} is unset");
            None
        }
    }
}

#[test]
fn local_snapshots() {
    let Some(root) = env_dir("MAPCRAFT_LEGACY_SNAPSHOTS") else {
        return;
    };
    let step1 = read_library(&root.join("step1-waypoint")).unwrap();
    let w = step1
        .waypoints
        .iter()
        .find(|w| w.name == "test waypoint")
        .unwrap();
    // N44° 23.372' E7° 32.869', as the reference app displays it.
    assert!((w.at.lat() - (44.0 + 23.372 / 60.0)).abs() < 0.001 / 60.0);
    assert!((w.at.lon() - (7.0 + 32.869 / 60.0)).abs() < 0.001 / 60.0);
    assert!(w.created.is_some());

    let step3 = read_library(&root.join("step3-route-track-list")).unwrap();
    let track = &step3.tracks[0];
    assert_eq!(track.segments[0].points.len(), 142);
    let route = &step3.routes[0];
    assert_eq!(route.points.len(), 3);
    for p in &route.points {
        assert!(
            step3
                .waypoints
                .iter()
                .any(|w| w.name == p.name && w.at == p.at)
        );
    }
    assert!(route.path.first().unwrap().distance(route.points[0].at) < 1.0);
    assert!(route.path.last().unwrap().distance(route.points[2].at) < 1.0);
    assert!(
        route.path.windows(2).all(|w| w[0].distance(w[1]) < 500.0),
        "continuous"
    );

    let step4 = read_library(&root.join("step4-folder-smartlist")).unwrap();
    let folder = step4
        .folders
        .iter()
        .find(|f| f.name == "New Folder")
        .unwrap();
    let test_list = step4.lists.iter().find(|l| l.name == "test list").unwrap();
    assert_eq!(test_list.folder, Some(folder.id));
    let smart = step4.lists.iter().find(|l| l.name == "Last Week").unwrap();
    assert_eq!(smart.kind, gfi::ListKind::Smart);
    assert_eq!(smart.members.len(), 3);
    report(&step4);

    // Step 6: a waypoint saved with elevation 2000 m and proximity 1000.
    let step6_dir = root.join("step6-split-track-new-waypoint");
    if step6_dir.is_dir() {
        let step6 = read_library(&step6_dir).unwrap();
        for w in &step6.waypoints {
            let want = (w.name == "Elevation waypoint").then_some(2000.0);
            assert_eq!(w.elevation, want, "{}", w.name);
        }
        // Splitting a track in the reference app makes two separate tracks.
        assert_eq!(step6.tracks.len(), 2);
    }
}

fn report(data: &LegacyData) {
    eprintln!(
        "{} waypoints, {} routes, {} tracks, {} folders, {} lists",
        data.waypoints.len(),
        data.routes.len(),
        data.tracks.len(),
        data.folders.len(),
        data.lists.len()
    );
    let mut reasons: BTreeMap<(Severity, String), usize> = BTreeMap::new();
    for i in &data.issues {
        let key = i.reason.split(':').next().unwrap_or("").to_owned();
        *reasons.entry((i.severity, key)).or_default() += 1;
    }
    for ((s, r), n) in reasons {
        eprintln!("  {n} × {}: {r}", s.label());
    }
}

#[test]
fn local_library_dry_run() {
    let Some(path) = env_dir("MAPCRAFT_LEGACY_LIBRARY") else {
        return;
    };
    let Ok(data) = legacy::preview_library(&path) else {
        panic!("could not preview the local library")
    };
    eprintln!(
        "{} waypoints, {} routes, {} tracks, {} lists",
        data.waypoints.len(),
        data.routes.len(),
        data.tracks.len(),
        data.lists.len()
    );
    let top: Vec<_> = data
        .lists
        .iter()
        .filter(|l| l.folder == Some(-1))
        .map(|l| l.name.as_str())
        .chain(
            data.folders
                .iter()
                .filter(|f| f.parent == Some(-1))
                .map(|f| f.name.as_str()),
        )
        .collect();
    eprintln!("{} entries at the top of the tree", top.len());
    let lib = Library::open_in_memory().unwrap();
    let plan = prepare(&data, &lib, NOW).unwrap();
    lib.transaction(|l| plan.apply(l, NOW)).unwrap();
    let mut via = 0;
    let mut paths = 0;
    let mut symbols = 0;
    let mut raw = 0;
    let mut sparse = 0;
    for item in &plan.items {
        let saved = lib.get_item(item.id).unwrap();
        match saved.geometry {
            Geometry::Waypoint { .. } => {
                symbols += usize::from(saved.symbol.is_some());
                raw += usize::from(saved.extra["legacy"].get("after_proximity").is_some());
            }
            Geometry::Route { points, path } => {
                assert!(points.iter().all(|p| !p.shaping));
                via += points.len();
                paths += path.len();
            }
            Geometry::Track { .. } => {
                assert!(saved.extra == item.extra);
                sparse += usize::from(saved.extra.get("partial_times").is_some());
            }
        }
    }
    assert_eq!(
        via,
        data.routes.iter().map(|r| r.points.len()).sum::<usize>()
    );
    assert_eq!(
        paths,
        data.routes.iter().map(|r| r.path.len()).sum::<usize>()
    );
    let mixed = data
        .tracks
        .iter()
        .filter(|t| {
            t.segments
                .iter()
                .any(|s| s.times.iter().any(Option::is_some) && s.times.iter().any(Option::is_none))
        })
        .count();
    assert_eq!(sparse, mixed);
    eprintln!(
        "{via} via points, {paths} path points, {symbols} waypoint symbols, {raw} raw waypoint fields, {sparse} tracks with sparse times"
    );
    assert!(plan.new.total() > 0);
    for t in &data.tracks {
        let pts: Vec<_> = t.segments.iter().flat_map(|s| s.points.iter()).collect();
        let km: f64 = pts.windows(2).map(|w| w[0].distance(*w[1])).sum::<f64>() / 1000.0;
        let ele: Vec<f64> = t
            .segments
            .iter()
            .flat_map(|s| s.elevation.iter().flatten())
            .copied()
            .collect();
        let up: f64 = ele.windows(2).map(|w| (w[1] - w[0]).max(0.0)).sum();
        // The reference app showed 13.6 km and 950 m of ascent for this track.
        if t.name.starts_with("Cima d") {
            assert!((km - 13.6).abs() <= 13.6 * 0.01);
            assert!((up - 950.0).abs() <= 5.0);
        }
    }
}

#[test]
fn waypoint_elevation_only_from_the_recognised_shape() {
    use synth::{elevation_tail, end_record, header, waypoint, waypoint_with};
    let cases: Vec<(&str, Vec<u8>, Option<f64>)> = vec![
        ("present", elevation_tail(Some(1234.5), None), Some(1234.5)),
        (
            "below sea level",
            elevation_tail(Some(-20.0), None),
            Some(-20.0),
        ),
        ("absent", elevation_tail(None, None), None),
        // All-zero bytes can't be told apart from "absent", so they stay unknown.
        ("zero", elevation_tail(Some(0.0), None), None),
        (
            "nan",
            elevation_tail(None, Some(f64::NAN.to_le_bytes())),
            None,
        ),
        ("absurd", elevation_tail(Some(1.0e7), None), None),
    ];
    let mut data = header(b"MsRcf\0");
    for (i, (name, tail, _)) in cases.iter().enumerate() {
        data.extend(waypoint_with(
            name,
            0,
            46.0 + i as f64 * 0.01,
            9.0,
            "",
            synth::T0,
            tail,
        ));
    }
    // A record whose bytes don't follow the layout at all.
    data.extend(waypoint("unknown layout", 0, 46.5, 9.0, "", synth::T0));
    data.extend(end_record());
    let all = gdb::parse(&data).unwrap();
    for (name, _, want) in &cases {
        let w = all.waypoints.iter().find(|w| &w.name == name).unwrap();
        assert_eq!(w.elevation, *want, "{name}");
    }
    let w = all
        .waypoints
        .iter()
        .find(|w| w.name == "unknown layout")
        .unwrap();
    assert_eq!(w.elevation, None);
}

#[test]
fn imported_waypoints_keep_their_elevation() {
    let (_dir, data) = written();
    let lib = Library::open_in_memory().unwrap();
    let plan = prepare(&data, &lib, NOW).unwrap();
    lib.transaction(|l| plan.apply(l, NOW)).unwrap();
    let mut seen = BTreeMap::new();
    for s in lib.summaries(View::All).unwrap() {
        let item = lib.get_item(s.id).unwrap();
        if let Geometry::Waypoint { elevation, .. } = item.geometry {
            seen.insert(item.name, elevation);
        }
    }
    assert_eq!(seen.get("Alpha hut"), Some(&Some(2105.5)));
    assert_eq!(seen.get("Beta pass"), Some(&None));
}

#[test]
fn undecoded_waypoint_fields_survive_without_inventing_a_symbol() {
    let mut bytes = synth::header(b"MsRcf\0");
    let mut present = vec![1];
    present.extend_from_slice(&12.5_f64.to_le_bytes());
    for (i, mut prefix) in [present, vec![0], vec![2]].into_iter().enumerate() {
        prefix.extend_from_slice(&7_u32.to_le_bytes());
        prefix.extend_from_slice(&4000_u32.to_le_bytes());
        bytes.extend(synth::waypoint_with(
            &format!("Marker {i}"),
            0,
            40.0,
            8.0,
            "",
            synth::T0,
            &prefix,
        ));
    }
    bytes.extend(synth::end_record());
    let data = LegacyData {
        waypoints: gdb::parse(&bytes).unwrap().waypoints,
        ..Default::default()
    };
    let lib = Library::open_in_memory().unwrap();
    let plan = prepare(&data, &lib, NOW).unwrap();
    lib.transaction(|l| plan.apply(l, NOW)).unwrap();
    assert_eq!(plan.items.len(), 3);
    for (i, item) in plan.items.iter().enumerate() {
        let saved = lib.get_item(item.id).unwrap();
        let fields = saved.extra["legacy"].get("after_proximity");
        if i < 2 {
            assert_eq!(fields, Some(&serde_json::json!([7, 4000])));
        } else {
            assert!(fields.is_none());
        }
        assert!(saved.symbol.is_none());
    }
}
