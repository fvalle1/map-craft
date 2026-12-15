use super::*;

fn track() -> (Engine, ItemId) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("walk.gpx");
    let mut xml = String::from(
        r#"<gpx version="1.1" creator="MapCraft"
        xmlns="http://www.topografix.com/GPX/1/1"
        xmlns:t="http://www.garmin.com/xmlschemas/TrackPointExtension/v2"
        xmlns:x="urn:mapcraft:fixture"><trk><name>Test walk</name>"#,
    );
    for start in [0, 5] {
        xml.push_str("<trkseg>");
        for i in start..start + 5 {
            let time = if i == 2 {
                String::new()
            } else {
                format!("<time>2023-02-01T10:00:0{i}Z</time>")
            };
            let lat = if i == 7 { 43.001 } else { 43.0 };
            xml.push_str(&format!(
                r#"<trkpt lat="{lat}" lon="7.00{i}"><ele>{i}</ele>{time}
                <extensions><t:TrackPointExtension><t:hr>10{i}</t:hr></t:TrackPointExtension>
                <x:index>{i}</x:index></extensions></trkpt>"#
            ));
        }
        xml.push_str("</trkseg>");
    }
    xml.push_str("</trk></gpx>");
    std::fs::write(&file, xml).unwrap();
    let mut e = engine();
    e.run("library.new_list", json!({"name":"Group"})).unwrap();
    let list = e.library().lists().unwrap()[0].id;
    e.run("library.import", json!({"path":file,"list":list}))
        .unwrap();
    let id = e.library().summaries(View::All).unwrap()[0].id;
    (e, id)
}

fn export(e: &mut Engine, id: ItemId) -> Vec<Vec<gpx::TrackPoint>> {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("out.gpx");
    e.run("library.export", json!({"items":[id],"path":file}))
        .unwrap();
    gpx::parse(&std::fs::read(&file).unwrap())
        .unwrap()
        .tracks
        .remove(0)
        .segments
        .into_iter()
        .map(|s| s.points)
        .collect()
}

fn distance(points: &[Vec<gpx::TrackPoint>]) -> f64 {
    points
        .iter()
        .flat_map(|s| s.windows(2))
        .map(|w| w[0].point.at.distance(w[1].point.at))
        .sum()
}

fn created(out: &Outcome) -> ItemId {
    serde_json::from_value(json!(out.created[0])).unwrap()
}

#[test]
fn reverse_and_trim_move_every_attribute_with_its_sample() {
    let (mut e, id) = track();
    let mut original = export(&mut e, id);
    let initial = e.library().get_item(id).unwrap();
    e.run("item.reverse", json!({"item":id})).unwrap();
    original.reverse();
    for s in &mut original {
        s.reverse();
    }
    assert_eq!(export(&mut e, id), original);
    e.run("track.trim", json!({"item":id,"start":2,"end":8}))
        .unwrap();
    assert_eq!(
        export(&mut e, id),
        [original[0][2..].to_vec(), original[1][..4].to_vec()]
    );
    e.undo().unwrap();
    e.undo().unwrap();
    assert_eq!(e.library().get_item(id).unwrap(), initial);
}

#[test]
fn split_conserves_distance_and_redo_preserves_identity_and_list() {
    let (mut e, id) = track();
    let before = export(&mut e, id);
    let out = e.run("item.split", json!({"item":id,"point":2})).unwrap();
    let tail = created(&out);
    let left = export(&mut e, id);
    let right = export(&mut e, tail);
    assert_eq!(left[0], before[0][..=2]);
    assert_eq!(right[0], before[0][2..]);
    assert_eq!(right[1], before[1]);
    assert!((distance(&before) - distance(&left) - distance(&right)).abs() < 1e-6);
    let memberships = e.library().memberships(tail).unwrap();
    assert_eq!(memberships.len(), 1);
    e.undo().unwrap();
    assert!(e.library().get_item(tail).is_err());
    assert_eq!(export(&mut e, id), before);
    assert_eq!(created(&e.redo().unwrap()), tail);
    assert_eq!(e.library().memberships(tail).unwrap(), memberships);
    assert_eq!(export(&mut e, tail), right);
}

#[test]
fn join_and_range_copies_keep_originals_and_do_not_bridge_gaps() {
    let (mut e, id) = track();
    let before = export(&mut e, id);
    let part = created(
        &e.run(
            "track.trim",
            json!({"item":id,"start":1,"end":3,"copy":true}),
        )
        .unwrap(),
    );
    let selected = export(&mut e, part);
    assert_eq!(selected, [before[0][1..=3].to_vec()]);
    let joined = created(&e.run("item.join", json!({"items":[part,id]})).unwrap());
    assert_eq!(
        export(&mut e, joined),
        [selected[0].clone(), before[0].clone(), before[1].clone()]
    );
    assert_eq!(export(&mut e, id), before);
    e.undo().unwrap();
    assert!(e.library().get_item(joined).is_err());
    assert_eq!(export(&mut e, part), selected);
}

#[test]
fn simplification_keeps_endpoints_and_the_bend_and_rejects_impossible_limits() {
    let (mut e, id) = track();
    let before = export(&mut e, id);
    for (command, args) in [
        ("track.simplify", json!({"item":id,"max_points":3})),
        ("track.trim", json!({"item":id,"start":4,"end":3})),
        ("item.split", json!({"item":id,"point":usize::MAX})),
        ("item.join", json!({"items":[id,id]})),
    ] {
        assert!(e.run(command, args).is_err());
    }
    assert_eq!(export(&mut e, id), before);
    e.run("track.simplify", json!({"item":id,"max_points":5}))
        .unwrap();
    let after = export(&mut e, id);
    assert_eq!(after.iter().map(Vec::len).sum::<usize>(), 5);
    for (s, original) in after.iter().zip(&before) {
        assert_eq!(s.first(), original.first());
        assert_eq!(s.last(), original.last());
    }
    assert!(after[1].contains(&before[1][2]));
    e.run("track.simplify", json!({"item":id,"max_points":10}))
        .unwrap();
    e.undo().unwrap();
    assert_eq!(export(&mut e, id), before);
    e.undo().unwrap();
    assert!(e.library().summaries(View::All).unwrap().is_empty());
}

#[test]
fn split_route_preserves_its_computed_vertices_controls_and_memberships() {
    use library::RoutePoint;

    let mut e = engine();
    let path: Vec<_> = (0..5)
        .map(|i| Coord::new(44. + 0.001 * i as f64, 7. + 0.001 * i as f64).unwrap())
        .collect();
    let geometry = Geometry::Route {
        points: [0, 1, 4]
            .map(|i| RoutePoint {
                at: path[i],
                shaping: i == 1,
            })
            .into(),
        path: path.clone(),
    };
    let route = Item::new("Test route", geometry, 1);
    let id = route.id;
    e.run("library.new_list", json!({"name":"Routes"})).unwrap();
    let list = e.library().lists().unwrap()[0].id;
    e.execute(Box::new(PutItems {
        items: vec![route],
        list: Some(list),
        provenance: vec![],
    }))
    .unwrap();
    let before = e.library().get_item(id).unwrap();
    let Geometry::Route { path, .. } = &before.geometry else {
        panic!("expected a route")
    };
    let outcome = e.run("item.split", json!({"item":id,"point":2})).unwrap();
    let second: ItemId = serde_json::from_value(json!(outcome.created[0])).unwrap();
    let get = |id| e.library().get_item(id).unwrap().geometry;
    let (
        Geometry::Route {
            points: first_stops,
            path: first,
        },
        Geometry::Route {
            points: second_stops,
            path: rest,
        },
    ) = (get(id), get(second))
    else {
        panic!("both halves must remain routes");
    };
    assert_eq!(first, path[..=2]);
    assert_eq!(rest, path[2..]);
    assert_eq!(first_stops.last().unwrap().at, rest[0]);
    assert_eq!(second_stops.first().unwrap().at, rest[0]);
    assert!(first_stops[1].shaping);
    assert_eq!(e.library().memberships(second).unwrap()[0].list, list);
    e.undo().unwrap();
    assert_eq!(e.library().get_item(id).unwrap(), before);
    assert!(e.library().get_item(second).is_err());
    e.redo().unwrap();
    assert_eq!(e.library().summaries(View::List(list)).unwrap().len(), 2);
}
