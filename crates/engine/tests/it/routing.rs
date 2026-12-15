use super::*;
use library::RoutePoint;
use route::{Activity, Graph};

#[path = "../../../osm/tests/it/fixture.rs"]
mod fixture;

fn cache() -> tempfile::NamedTempFile {
    let mut file = tempfile::NamedTempFile::new().unwrap();
    let data = osm::read_pbf(std::io::Cursor::new(fixture::snapshot(true))).unwrap();
    Graph::build(&data).save(&mut file).unwrap();
    file
}

fn imported(activity: &str) -> Item {
    let a = Coord::new(0., 0.).unwrap();
    let b = Coord::new(0., 0.002).unwrap();
    let mut item = Item::new(
        "Tour",
        Geometry::Route {
            points: vec![a, b]
                .into_iter()
                .map(|at| RoutePoint { at, shaping: false })
                .collect(),
            path: vec![a, Coord::new(0.0005, 0.001).unwrap(), b],
        },
        1,
    );
    item.activity = Some(activity.into());
    item
}

#[test]
fn routes_use_imported_activity_only_on_request() {
    let graph = cache();
    for (name, profile) in [
        ("Bicycle", Activity::Cycling),
        ("Touring bicycle", Activity::Cycling),
        ("Mountain bike", Activity::Mtb),
        ("Walking", Activity::Walking),
        ("Hiking", Activity::Hiking),
        ("Mountaineering", Activity::Alpine),
        ("Direct", Activity::Direct),
    ] {
        let mut e = engine();
        let item = imported(name);
        e.library().put_item(&item).unwrap();
        let outcome = e
            .run(
                "route.recalculate",
                json!({"item":item.id,"graph":graph.path()}),
            )
            .unwrap();
        assert!(outcome.message.contains(profile.label()));
        let updated = e.library().get_item(item.id).unwrap();
        assert_eq!(updated.activity, item.activity);
        assert_ne!(updated.geometry, item.geometry);
        e.undo().unwrap();
        assert_eq!(e.library().get_item(item.id).unwrap(), item);
    }
}

#[test]
fn unsupported_activities_require_a_choice_and_undo_restores_the_original() {
    for name in [
        "Driving",
        "Motorcycling",
        "Lorry",
        "Motorhome",
        "Quad bike",
        "Off-road motorcycle",
        "Off-road vehicle",
    ] {
        let mut e = engine();
        let item = imported(name);
        e.library().put_item(&item).unwrap();
        let mut args = json!({"item":item.id,"point":0,"location":[0.0001,0.]});
        assert!(
            e.run("route.recalculate", args.clone())
                .unwrap_err()
                .to_string()
                .contains("cannot route")
        );
        assert_eq!(e.library().get_item(item.id).unwrap(), item);
        for choice in ["keep", "direct", "cycling"] {
            let graph = cache();
            args["profile"] = json!(choice);
            args["graph"] = json!(graph.path());
            e.run("route.recalculate", args.clone()).unwrap();
            drop(graph);
            let updated = e.library().get_item(item.id).unwrap();
            let Geometry::Route { points, path } = &updated.geometry else {
                panic!()
            };
            assert_eq!(points[0].at.lat(), 0.0001);
            match choice {
                "keep" => {
                    assert_eq!(item.activity, updated.activity);
                    let Geometry::Route { path: old, .. } = &item.geometry else {
                        panic!()
                    };
                    assert_eq!(&path[1..], old);
                }
                "direct" => {
                    assert_eq!(path.len(), 2);
                    assert_eq!(path[0], points[0].at);
                }
                _ => assert!(path.contains(&Coord::new(0.001, 0.001).unwrap())),
            }
            e.undo().unwrap();
            assert_eq!(e.library().get_item(item.id).unwrap(), item);
            e.redo().unwrap();
            assert_eq!(e.library().get_item(item.id).unwrap(), updated);
            e.undo().unwrap();
        }
    }
}

#[test]
fn plan_and_recalculate_on_map_keep_source_and_undo_without_map_files() {
    let dir = tempfile::tempdir().unwrap();
    let map = map_fixture::network(dir.path());
    let mut e = engine();
    let args = json!({"profile":"hiking","map":map,"via":[[46.,6.992],[46.,7.008]]});
    let result = e.run("route.plan", args).unwrap();
    assert!(result.message.contains("Local Trails"));
    let id: ItemId = serde_json::from_value(json!(result.created[0])).unwrap();
    let saved = e.library().get_item(id).unwrap();
    assert!(saved.notes.contains("one-way and access unknown"));
    let changed = e
        .run(
            "route.recalculate",
            json!({"map":map,"item":id,"point":1,"location":[46.,7.]}),
        )
        .unwrap();
    assert!(changed.message.contains("Local Trails"));
    drop(dir);
    e.undo().unwrap();
    assert_eq!(e.library().get_item(id).unwrap(), saved);
    let explicit = cache();
    e.run(
        "route.plan",
        json!({"profile":"cycling","map":map,"graph":explicit.path(),"via":[[0.,0.],[0.,0.002]]}),
    )
    .unwrap();
}

#[test]
fn new_plans_are_undoable_with_stable_ids() {
    for profile in ["cycling", "mtb", "direct"] {
        let mut e = engine();
        let graph = cache();
        let mut args = json!({"profile":profile,"via":[[0.,0.],[0.,0.002]]});
        if profile != "direct" {
            args["graph"] = json!(graph.path());
        }
        let result = e.run("route.plan", args).unwrap();
        let id: ItemId = serde_json::from_value(json!(result.created[0])).unwrap();
        let saved = e.library().get_item(id).unwrap();
        drop(graph);
        e.undo().unwrap();
        assert!(e.library().get_item(id).is_err());
        e.redo().unwrap();
        assert_eq!(e.library().get_item(id).unwrap(), saved);
    }
}
