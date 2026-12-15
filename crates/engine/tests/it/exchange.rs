use super::{engine, snapshot};
use engine::Engine;
use library::{Item, View};
use serde_json::json;
use std::fs;

const MIXED: &str = r#"<gpx version="1.1" creator="MapCraft" xmlns="http://www.topografix.com/GPX/1/1"
 xmlns:other="urn:mapcraft:fixture"
 xmlns:trp="http://www.garmin.com/xmlschemas/TripExtensions/v1"
 xmlns:t="http://www.garmin.com/xmlschemas/TrackPointExtension/v2"
 xmlns:gpxx="http://www.garmin.com/xmlschemas/GpxExtensions/v3">
 <wpt lat="44" lon="7"><ele>120</ele><name>Crag</name><cmt>A &amp; B</cmt><desc>North</desc>
 <link href="https://example.org/hike"/><sym>Summit</sym><extensions><other:marker a="b">keep</other:marker></extensions></wpt>
 <rte><name>Traverse</name><type>hike</type>
 <rtept lat="44" lon="7"><extensions><trp:ViaPoint/><gpxx:RoutePointExtension><gpxx:rpt lat="44.05" lon="7.5"/></gpxx:RoutePointExtension></extensions></rtept>
 <rtept lat="44.1" lon="8"><extensions><trp:ShapingPoint/></extensions></rtept></rte>
 <trk><name>Descent</name><extensions><gpxx:TrackExtension><gpxx:DisplayColor>Red</gpxx:DisplayColor></gpxx:TrackExtension></extensions>
 <trkseg><trkpt lat="44" lon="7"><ele>280</ele><time>2023-02-01T10:00:00Z</time>
 <extensions><t:TrackPointExtension><t:hr>92</t:hr></t:TrackPointExtension></extensions></trkpt>
 <trkpt lat="44.1" lon="7.2"/></trkseg>
 <trkseg><trkpt lat="44.5" lon="7.3"><time>2023-02-01T10:04:00Z</time></trkpt></trkseg></trk></gpx>"#;

fn items(e: &Engine) -> Vec<Item> {
    let mut items = e
        .library()
        .summaries(View::All)
        .unwrap()
        .iter()
        .map(|s| e.library().get_item(s.id).unwrap())
        .collect::<Vec<_>>();
    items.sort_by_key(|i| i.name.clone());
    items
}

#[test]
fn round_trip_preserves_item_data_and_extensions() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("input.gpx");
    let output = dir.path().join("out.gpx");
    fs::write(&input, MIXED).unwrap();
    let mut first = engine();
    first.run("library.import", json!({"path":input})).unwrap();
    first.run("library.export", json!({"path":output})).unwrap();
    let doc = gpx::parse(&fs::read(&output).unwrap()).unwrap();
    let expected = gpx::parse(MIXED.as_bytes()).unwrap();
    assert_eq!(doc.waypoints, expected.waypoints);
    assert_eq!(doc.tracks, expected.tracks);
    assert_eq!(doc.routes, expected.routes);
    let mut second = engine();
    second
        .run("library.import", json!({"path":output}))
        .unwrap();
    let before = items(&first);
    let mut after = items(&second);
    for (a, b) in before.iter().zip(&mut after) {
        b.id = a.id;
    }
    assert_eq!(before, after);
}

#[test]
fn repeated_import_is_one_undo_step_and_redo_needs_no_source() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("walk.gpx");
    fs::write(&input, MIXED).unwrap();
    let mut e = engine();
    e.run("library.new_list", json!({"name":"Walk"})).unwrap();
    let list = e.library().lists().unwrap()[0].id;
    let before = snapshot(&e);
    let args = json!({"path":input,"list":list});
    let result = e.run("library.import", args.clone()).unwrap();
    assert!(!result.created.is_empty());
    assert_eq!(
        e.library().summaries(View::List(list)).unwrap().len(),
        result.created.len()
    );
    let imported = snapshot(&e);
    assert!(e.run("library.import", args).unwrap().created.is_empty());
    fs::remove_file(input).unwrap();
    e.undo().unwrap();
    assert_eq!(snapshot(&e), before);
    e.redo().unwrap();
    assert_eq!(snapshot(&e), imported);
}

#[test]
fn scope_is_explicit_and_export_preserves_history_and_existing_files() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("in.gpx");
    let output = dir.path().join("out.gpx");
    fs::write(&input, MIXED).unwrap();
    let mut e = engine();
    e.run("library.import", json!({"path":input})).unwrap();
    let id = items(&e).into_iter().find(|i| i.name == "Crag").unwrap().id;
    e.run("item.rename", json!({"item":id,"name":"Saddle"}))
        .unwrap();
    assert!(
        e.run("library.export_selection", json!({"path":output}))
            .is_err()
    );
    assert!(!output.exists());
    e.view.selection = vec![id];
    e.run("library.export_selection", json!({"path":output}))
        .unwrap();
    let xml = fs::read_to_string(&output).unwrap();
    assert!(xml.contains("Saddle") && xml.contains("marker"));
    assert!(!xml.contains("Descent") && !xml.contains("Traverse"));
    assert!(e.run("library.export_all", json!({"path":output})).is_err());
    assert_eq!(xml, fs::read_to_string(output).unwrap());
    e.undo().unwrap();
    assert_eq!(e.library().get_item(id).unwrap().name, "Crag");
}

#[test]
fn invalid_inputs_leave_library_unchanged() {
    let mut e = engine();
    let before = snapshot(&e);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("broken.gpx");
    for data in [
        "",
        "<gpx/>",
        "<gpx><wpt lat='1' lon='1'/><trk>",
        "<gpx><wpt lat='500' lon='0'/></gpx>",
        "random",
    ] {
        fs::write(&file, data).unwrap();
        assert!(
            e.run("library.import", json!({"path":file})).is_err(),
            "{data}"
        );
        assert_eq!(snapshot(&e), before);
        assert!(!e.can_undo());
    }
}

fn export_route(geometry: library::Geometry) -> gpx::Route {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("planned.gpx");
    let mut e = engine();
    e.execute(Box::new(engine::PutItems {
        items: vec![Item::new("Traverse", geometry, 0)],
        list: None,
        provenance: vec![],
    }))
    .unwrap();
    e.run("library.export", json!({"path":output})).unwrap();
    let doc = gpx::parse(&fs::read(&output).unwrap()).unwrap();
    let mut imported = engine();
    imported
        .run("library.import", json!({"path":output}))
        .unwrap();
    let expected = items(&e).pop().unwrap();
    let actual = items(&imported).pop().unwrap();
    let library::Geometry::Route { path, .. } = expected.geometry else {
        panic!()
    };
    let library::Geometry::Route { path: saved, .. } = actual.geometry else {
        panic!()
    };
    assert_eq!(saved, path);
    doc.routes.into_iter().next().unwrap()
}

#[test]
fn computed_route_uses_only_via_stops_and_keeps_each_leg_in_order() {
    let at = |i: u32| geo::Coord::new(43.0, f64::from(i) / 1000.0).unwrap();
    let via = |i| library::RoutePoint {
        at: at(i),
        shaping: false,
    };
    let shape = library::RoutePoint {
        at: at(92),
        shaping: true,
    };
    let path: Vec<_> = (0..=200)
        .chain((0..200).rev())
        .chain(1..=140)
        .map(at)
        .collect();
    let route = export_route(library::Geometry::Route {
        points: vec![via(0), shape, via(200), via(0), via(140)],
        path: path.clone(),
    });
    let stops = route.points;
    assert_eq!(
        stops.iter().map(|p| p.point.at).collect::<Vec<_>>(),
        [at(0), at(200), at(0), at(140)]
    );
    assert!(stops.iter().all(|p| p.role == gpx::Role::Via));
    assert_eq!(stops[0].path, path[..=200]);
    assert_eq!(stops[1].path, path[201..=400]);
    assert_eq!(stops[2].path, path[401..]);
    assert!(stops[3].path.is_empty());
}

#[test]
fn snapped_legs_use_the_nearest_path_vertex_and_unrouted_points_stay_explicit() {
    let stop = |lon, shaping| library::RoutePoint {
        at: geo::Coord::new(0.0, lon).unwrap(),
        shaping,
    };
    let points = vec![
        stop(0.0, false),
        stop(1.0, true),
        stop(2.00001, false),
        stop(3.0, false),
    ];
    let route = export_route(library::Geometry::Route {
        points: points.clone(),
        path: Vec::new(),
    });
    assert_eq!(route.points[1].role, gpx::Role::Shaping);
    assert!(route.points.iter().all(|p| p.path.is_empty()));
    let path = vec![
        points[0].at,
        points[1].at,
        stop(2.0, false).at,
        points[3].at,
    ];
    let route = export_route(library::Geometry::Route {
        points,
        path: path.clone(),
    });
    assert_eq!(route.points[0].path, path[..3]);
    assert_eq!(route.points[1].path, path[3..]);
}
