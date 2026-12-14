//! Behaviour tests for GPX reading and writing. Fixtures are hand-written, with made-up data.

use gpx::{Color, Gpx, Role, parse, to_string};

const PLANNED: &str = include_str!("fixtures/planned-hike.gpx");
const RECORDED_V2: &str = include_str!("fixtures/recorded-v2.gpx");
const OLD_1_0: &str = include_str!("fixtures/old-1-0.gpx");

fn read(s: &str) -> Gpx {
    match parse(s.as_bytes()) {
        Ok(g) => g,
        Err(e) => panic!("fixture should parse: {e}"),
    }
}

/// Export then import again.
fn again(g: &Gpx) -> Gpx {
    read(&to_string(g))
}

#[test]
fn round_trip_keeps_everything() {
    for (name, src) in [("planned", PLANNED), ("recorded v2", RECORDED_V2)] {
        let first = read(src);
        let second = again(&first);
        assert_eq!(
            first, second,
            "{name}: import → export → import changed the data"
        );
        // A second export is byte-identical: writing is deterministic.
        assert_eq!(to_string(&first), to_string(&second), "{name}");
    }
}

#[test]
fn unknown_extensions_survive_unchanged() {
    let g = read(PLANNED);
    let note = |g: &Gpx| {
        g.waypoints[0]
            .extensions
            .iter()
            .find(|e| e.ns.as_deref() == Some("urn:example:unknown"))
            .cloned()
    };
    let before = note(&g).expect("the fixture has an unknown extension");
    assert_eq!(before.attr("kind"), Some("private"));
    assert_eq!(note(&again(&g)), Some(before));
    // Other standard fields we don't model are kept too.
    let w = &again(&g).waypoints[0];
    for field in ["magvar", "fix", "hdop"] {
        assert!(w.other.iter().any(|e| e.name == field), "{field} was lost");
    }
}

#[test]
fn route_point_roles_survive_round_trip_and_edits() {
    let mut g = read(PLANNED);
    let roles = |g: &Gpx| {
        g.routes[0]
            .points
            .iter()
            .map(|p| p.role)
            .collect::<Vec<_>>()
    };
    assert_eq!(roles(&g), [Role::Via, Role::Shaping, Role::Via]);
    assert_eq!(roles(&again(&g)), roles(&g));

    // Changing a role in the app changes the file, and nothing else on that point.
    g.routes[0].points[1].role = Role::Via;
    g.routes[0].points[0].role = Role::Shaping;
    let h = again(&g);
    assert_eq!(roles(&h), [Role::Shaping, Role::Via, Role::Via]);
    assert_eq!(
        h.routes[0].points[0].path, g.routes[0].points[0].path,
        "computed path kept"
    );
}

#[test]
fn computed_route_path_is_read() {
    let g = read(PLANNED);
    let p = &g.routes[0].points;
    assert_eq!(p[0].path.len(), 2);
    assert!(p[1].path.is_empty());
}

#[test]
fn colour_edits_reach_devices_and_keep_the_exact_value() {
    let mut g = read(RECORDED_V2);
    let named = g.tracks[0]
        .line
        .color
        .expect("fixture track has a device colour");
    assert_eq!(named.device_name(), "Cyan");

    let orange = Color(0xE8_7A_1E);
    g.tracks[0].line.color = Some(orange);
    let out = to_string(&g);
    let h = read(&out);
    assert_eq!(
        h.tracks[0].line.color,
        Some(orange),
        "exact colour comes back"
    );
    // Devices get the nearest named colour, which differs from the old one.
    assert!(out.contains(&format!(">{}<", orange.device_name())));
    assert!(!out.contains(">Cyan<"));

    g.tracks[0].line.color = None;
    assert_eq!(again(&g).tracks[0].line.color, None);
}

#[test]
fn unchanged_colour_keeps_the_files_own_encoding() {
    let g = read(PLANNED);
    let out = to_string(&g);
    assert!(out.contains("IsAutoNamed"), "sibling elements kept");
    assert!(
        !out.contains("map-craft"),
        "no colour of ours added when nothing changed"
    );
}

#[test]
fn track_point_extension_v2_is_read_and_kept() {
    let g = read(RECORDED_V2);
    let t = &g.tracks[0];
    assert_eq!(t.segments.len(), 2);
    let first = &t.segments[0].points[0].sensors;
    assert!(first.speed.is_some() && first.course.is_some() && first.heart_rate.is_some());
    let second = &t.segments[0].points[1].sensors;
    assert!(second.cadence.is_some() && second.speed.is_none());
    let out = to_string(&g);
    assert!(
        out.contains("TrackPointExtension/v2"),
        "the file's version is kept"
    );
    assert!(
        !out.contains("TrackPointExtension/v1"),
        "no v1 element is invented"
    );
}

#[test]
fn sensor_values_are_never_invented() {
    let mut g = read(PLANNED);
    let mut t = gpx::Track::default();
    let mut seg = gpx::Segment::default();
    let mut tp = gpx::TrackPoint {
        point: g.waypoints[0].clone(),
        sensors: gpx::Sensors::default(),
    };
    tp.point.extensions.clear();
    tp.sensors.heart_rate = Some(120.0);
    seg.points.push(tp);
    t.segments.push(seg);
    g.tracks.push(t);
    assert!(!to_string(&g).contains("TrackPointExtension"));
}

#[test]
fn gpx_1_0_is_read_and_written_as_1_1() {
    let g = read(OLD_1_0);
    assert_eq!(g.version, "1.0");
    assert_eq!(g.metadata.name.as_deref(), Some("Old file"));
    assert_eq!(g.metadata.links[0].text.as_deref(), Some("Old page"));
    assert_eq!(g.waypoints[0].links[0].text.as_deref(), Some("Spring page"));
    assert_eq!(g.tracks[0].line.number, Some(1));
    let p = &g.tracks[0].segments[0].points;
    // A time without a zone is UTC, so the two points are one minute apart.
    assert_eq!(
        p[1].point.time.zip(p[0].point.time).map(|(b, a)| b - a),
        Some(60_000)
    );
    // 1.0-only speed and course are kept and readable.
    assert!(p[0].sensors.speed.is_some() && p[0].sensors.course.is_some());

    let out = to_string(&g);
    assert!(out.contains("http://www.topografix.com/GPX/1/1"));
    assert!(!out.contains("GPX/1/0"));
    let h = read(&out);
    assert_eq!(h.version, "1.1");
    assert_eq!(h.waypoints, g.waypoints);
    assert_eq!(h.tracks, g.tracks);
    assert!(
        h.metadata.other.iter().any(|e| e.name == "author"),
        "author kept"
    );
    assert!(
        h.metadata.other.iter().any(|e| e.name == "bounds"),
        "bounds kept"
    );
}

#[test]
fn output_follows_gpx_1_1_element_order() {
    let out = to_string(&read(PLANNED));
    let pos = |s: &str| out.find(s).unwrap_or_else(|| panic!("{s} missing"));
    // Waypoint: ele, time, magvar, name, cmt, sym, fix, hdop, extensions.
    let order = [
        "<ele>2450.5",
        "<time>2026-07-01T08:00:00.250Z",
        "<magvar>",
        "<name>Hut",
        "<cmt>",
        "<sym>",
        "<fix>",
        "<hdop>",
        "<extensions>",
    ];
    assert!(order.windows(2).all(|w| pos(w[0]) < pos(w[1])), "{out}");
    // Metadata: name, author, link, time, bounds.
    let meta = [
        "<name>Test hike",
        "<author>",
        "<link href=\"https://example.org/hike\"",
        "<time>2026-07-01T06:30:00Z",
        "<bounds",
    ];
    assert!(meta.windows(2).all(|w| pos(w[0]) < pos(w[1])), "{out}");
    // Route: name, number, extensions, then points.
    let rte = [
        "<name>Over the pass",
        "<number>3",
        "<gpxx:RouteExtension",
        "<rtept",
    ];
    assert!(rte.windows(2).all(|w| pos(w[0]) < pos(w[1])), "{out}");
}

#[test]
fn text_with_markup_characters_round_trips() {
    let g = read(PLANNED);
    assert_eq!(g.metadata.name.as_deref(), Some("Test hike & detours"));
    assert_eq!(g.waypoints[0].name.as_deref(), Some("Hut <A>"));
    assert_eq!(again(&g).waypoints[0].name, g.waypoints[0].name);
}

#[test]
fn hostile_input_returns_errors() {
    let big = format!(
        "<gpx xmlns=\"http://www.topografix.com/GPX/1/1\">{}</gpx>",
        "<a>".repeat(10_000)
    );
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("empty", Vec::new()),
        ("truncated", PLANNED.as_bytes()[..PLANNED.len() / 2].to_vec()),
        ("not xml", b"\x00\x01garbage".to_vec()),
        ("invalid utf-8", b"<gpx xmlns=\"http://www.topografix.com/GPX/1/1\"><wpt lat=\"1\" lon=\"2\"><name>\xff\xfe</name></wpt></gpx>".to_vec()),
        ("wrong root", b"<kml/>".to_vec()),
        ("wrong namespace", b"<gpx xmlns=\"urn:other\"/>".to_vec()),
        ("huge latitude", b"<gpx xmlns=\"http://www.topografix.com/GPX/1/1\"><wpt lat=\"1e400\" lon=\"2\"/></gpx>".to_vec()),
        ("lat out of range", b"<gpx xmlns=\"http://www.topografix.com/GPX/1/1\"><wpt lat=\"91\" lon=\"2\"/></gpx>".to_vec()),
        ("missing lon", b"<gpx xmlns=\"http://www.topografix.com/GPX/1/1\"><wpt lat=\"1\"/></gpx>".to_vec()),
        ("nan", b"<gpx xmlns=\"http://www.topografix.com/GPX/1/1\"><trk><trkseg><trkpt lat=\"NaN\" lon=\"2\"/></trkseg></trk></gpx>".to_vec()),
        ("undeclared prefix", b"<gpx xmlns=\"http://www.topografix.com/GPX/1/1\"><q:x/></gpx>".to_vec()),
        ("custom entity", b"<!DOCTYPE gpx [<!ENTITY a \"aaaa\">]><gpx xmlns=\"http://www.topografix.com/GPX/1/1\"><metadata><name>&a;</name></metadata></gpx>".to_vec()),
        ("deep nesting", big.into_bytes()),
        ("two roots", b"<gpx xmlns=\"http://www.topografix.com/GPX/1/1\"/><gpx xmlns=\"http://www.topografix.com/GPX/1/1\"/>".to_vec()),
        ("mismatched tags", b"<gpx xmlns=\"http://www.topografix.com/GPX/1/1\"><wpt lat=\"1\" lon=\"2\"></trk></gpx>".to_vec()),
    ];
    for (name, bytes) in cases {
        assert!(parse(&bytes).is_err(), "{name} should be rejected");
    }
    // Every prefix of a valid file is handled without panicking.
    for n in (0..PLANNED.len()).step_by(7) {
        let _ = parse(&PLANNED.as_bytes()[..n]);
    }
}

#[test]
fn bad_optional_values_are_dropped_not_fatal() {
    let g = read(
        "<gpx xmlns=\"http://www.topografix.com/GPX/1/1\"><wpt lat=\"1\" lon=\"2\"><ele>1e400</ele><time>yesterday</time></wpt></gpx>",
    );
    assert_eq!(g.waypoints[0].ele, None);
    assert_eq!(g.waypoints[0].time, None);
}

#[test]
fn replacing_or_clearing_a_path_preserves_unrelated_extensions() {
    let source = r#"<gpx version="1.1" creator="MapCraft"
        xmlns="http://www.topografix.com/GPX/1/1"
        xmlns:d="http://www.garmin.com/xmlschemas/GpxExtensions/v3"
        xmlns:custom="urn:mapcraft:test">
        <rte><rtept lat="3" lon="4"><extensions>
          <d:RoutePointExtension keep="yes">
            <d:rpt lat="3.100000008" lon="4"><custom:turn/></d:rpt>
            <d:Extensions><custom:rpt/></d:Extensions>
          </d:RoutePointExtension>
          <custom:other/>
        </extensions></rtept></rte></gpx>"#;
    let mut doc = read(source);
    assert_eq!(doc, again(&doc));
    let path = vec![geo::Coord::new(1.0, 2.0).unwrap(); 2];
    doc.routes[0].points[0].path.clone_from(&path);
    let mut changed = again(&doc);
    assert_eq!(changed.routes[0].points[0].path, path);
    let xml = to_string(&changed);
    assert!(!xml.contains("custom:turn"));
    assert!(xml.contains("custom:rpt") && xml.contains("custom:other"));
    assert!(xml.contains("keep=\"yes\""));
    changed.routes[0].points[0].path.clear();
    let cleared = again(&changed);
    assert!(cleared.routes[0].points[0].path.is_empty());
    assert!(to_string(&cleared).contains("custom:rpt"));
}
