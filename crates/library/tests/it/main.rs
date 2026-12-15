use geo::Coord;
use library::*;

fn c(lat: f64, lon: f64) -> Coord {
    Coord::new(lat, lon).unwrap()
}

fn waypoint(name: &str, lat: f64, lon: f64, t: i64) -> Item {
    Item::new(
        name,
        Geometry::Waypoint {
            at: c(lat, lon),
            elevation: Some(534.5),
        },
        t,
    )
}

fn track(name: &str, t: i64) -> Item {
    Item::new(
        name,
        Geometry::Track {
            segments: vec![
                Segment {
                    points: vec![c(44.38, 7.54), c(44.381, 7.541), c(44.382, 7.543)],
                    elevation: vec![Some(530.0), None, Some(541.25)],
                    times: vec![t, t + 7_000, t + 15_500],
                },
                Segment {
                    points: vec![c(44.39, 7.55), c(44.391, 7.552)],
                    ..Default::default()
                },
            ],
        },
        t,
    )
}

fn ids(v: &[Summary]) -> Vec<ItemId> {
    v.iter().map(|s| s.id).collect()
}

#[test]
fn items_round_trip_through_storage() {
    let lib = Library::open_in_memory().unwrap();
    let route = Item::new(
        "loop",
        Geometry::Route {
            points: vec![
                RoutePoint {
                    at: c(44.38, 7.54),
                    shaping: false,
                },
                RoutePoint {
                    at: c(44.385, 7.545),
                    shaping: true,
                },
                RoutePoint {
                    at: c(44.38, 7.54),
                    shaping: false,
                },
            ],
            path: vec![c(44.38, 7.54), c(44.383, 7.542), c(44.385, 7.545)],
        },
        1,
    );
    for item in [
        waypoint("w", 44.389538, 7.547812, 1),
        track("t", 1_700_000_000_000),
        route,
    ] {
        lib.put_item(&item).unwrap();
        assert_eq!(lib.get_item(item.id).unwrap(), item, "{}", item.name);
    }
}

#[test]
fn a_failed_write_leaves_nothing_behind() {
    let lib = Library::open_in_memory().unwrap();
    let mut bad = track("bad", 1);
    if let Geometry::Track { segments } = &mut bad.geometry {
        segments[0].times.pop(); // fewer times than points
    }
    assert!(lib.put_item(&bad).is_err());
    assert!(matches!(lib.get_item(bad.id), Err(Error::NotFound)));
}

#[test]
fn trash_then_restore_keeps_list_places() {
    let lib = Library::open_in_memory().unwrap();
    let list = lib.new_list("hikes", None, None).unwrap();
    let (a, b, d) = (
        waypoint("a", 44.0, 7.0, 1),
        waypoint("b", 44.1, 7.1, 2),
        waypoint("d", 44.2, 7.2, 3),
    );
    for i in [&a, &b, &d] {
        lib.put_item(i).unwrap();
    }
    lib.add_to_list(list.id, &[a.id, b.id, d.id]).unwrap();
    let before = lib.summaries(View::List(list.id)).unwrap();

    lib.trash(&[b.id], 10).unwrap();
    assert!(!ids(&lib.summaries(View::List(list.id)).unwrap()).contains(&b.id));
    assert!(!ids(&lib.summaries(View::All).unwrap()).contains(&b.id));
    assert!(ids(&lib.summaries(View::Trash).unwrap()).contains(&b.id));

    lib.restore(&[b.id]).unwrap();
    assert_eq!(
        ids(&lib.summaries(View::List(list.id)).unwrap()),
        ids(&before)
    );
    assert!(lib.summaries(View::Trash).unwrap().is_empty());
}

#[test]
fn emptying_trash_deletes_only_trashed_items() {
    let lib = Library::open_in_memory().unwrap();
    let (a, b) = (track("a", 1), track("b", 2));
    lib.put_item(&a).unwrap();
    lib.put_item(&b).unwrap();
    lib.trash(&[a.id], 5).unwrap();
    assert_eq!(lib.empty_trash().unwrap(), 1);
    assert!(lib.get_item(a.id).is_err());
    assert!(lib.get_item(b.id).is_ok());
}

#[test]
fn unlisted_means_in_no_plain_list_and_smart_lists_do_not_count() {
    let lib = Library::open_in_memory().unwrap();
    let (a, b) = (waypoint("a", 44.0, 7.0, 1), waypoint("b", 44.1, 7.1, 2));
    lib.put_item(&a).unwrap();
    lib.put_item(&b).unwrap();
    let plain = lib.new_list("plain", None, None).unwrap();
    lib.new_list("everything", None, Some(Rule::default()))
        .unwrap();
    lib.add_to_list(plain.id, &[a.id]).unwrap();
    assert_eq!(ids(&lib.summaries(View::Unlisted).unwrap()), vec![b.id]);
}

#[test]
fn smart_list_follows_item_changes() {
    let lib = Library::open_in_memory().unwrap();
    let rule = Rule {
        all: vec![
            Clause::Text {
                contains: "rifugio".into(),
            },
            Clause::Kind {
                any_of: vec![Kind::Waypoint],
            },
        ],
    };
    let smart = lib.new_list("huts", None, Some(rule)).unwrap();
    let mut w = waypoint("Colle", 44.0, 7.0, 1);
    lib.put_item(&w).unwrap();
    assert!(lib.summaries(View::List(smart.id)).unwrap().is_empty());

    w.name = "Rifugio Garelli".into();
    lib.put_item(&w).unwrap();
    assert_eq!(
        ids(&lib.summaries(View::List(smart.id)).unwrap()),
        vec![w.id]
    );
    assert!(
        lib.add_to_list(smart.id, &[w.id]).is_err(),
        "smart lists take no manual members"
    );
}

#[test]
fn within_clause_uses_item_extent() {
    let lib = Library::open_in_memory().unwrap();
    let near = waypoint("near", 44.39, 7.55, 1);
    let far = waypoint("far", 46.0, 11.0, 1);
    lib.put_item(&near).unwrap();
    lib.put_item(&far).unwrap();
    let rule = Rule {
        all: vec![Clause::Within {
            min_lat: 44.0,
            min_lon: 7.0,
            max_lat: 45.0,
            max_lon: 8.0,
        }],
    };
    let l = lib.new_list("cuneo", None, Some(rule)).unwrap();
    assert_eq!(
        ids(&lib.summaries(View::List(l.id)).unwrap()),
        vec![near.id]
    );
}

#[test]
fn membership_can_be_put_back_exactly() {
    let lib = Library::open_in_memory().unwrap();
    let list = lib.new_list("l", None, None).unwrap();
    let items: Vec<Item> = (0..3)
        .map(|i| waypoint(&i.to_string(), 44.0, 7.0, i))
        .collect();
    for i in &items {
        lib.put_item(i).unwrap();
    }
    lib.add_to_list(list.id, &items.iter().map(|i| i.id).collect::<Vec<_>>())
        .unwrap();
    let before = lib.summaries(View::List(list.id)).unwrap();
    let saved = lib.memberships(items[1].id).unwrap();
    lib.remove_from_list(list.id, &[items[1].id]).unwrap();
    for m in saved {
        lib.set_membership(items[1].id, m).unwrap();
    }
    assert_eq!(
        ids(&lib.summaries(View::List(list.id)).unwrap()),
        ids(&before)
    );
}

#[test]
fn a_folder_cannot_move_inside_itself() {
    let lib = Library::open_in_memory().unwrap();
    let top = lib.new_folder("top", None).unwrap();
    let child = lib.new_folder("child", Some(top.id)).unwrap();
    let mut moved = top.clone();
    moved.parent = Some(child.id);
    assert!(lib.put_folder(&moved).is_err());
}

#[test]
fn deleting_a_folder_keeps_its_items() {
    let lib = Library::open_in_memory().unwrap();
    let f = lib.new_folder("trips", None).unwrap();
    let l = lib.new_list("alps", Some(f.id), None).unwrap();
    let w = waypoint("w", 44.0, 7.0, 1);
    lib.put_item(&w).unwrap();
    lib.add_to_list(l.id, &[w.id]).unwrap();
    lib.delete_folder(f.id).unwrap();
    assert!(lib.lists().unwrap().is_empty());
    assert_eq!(ids(&lib.summaries(View::Unlisted).unwrap()), vec![w.id]);
}

#[test]
fn reimport_finds_the_earlier_item() {
    let lib = Library::open_in_memory().unwrap();
    let w = waypoint("test waypoint", 44.0, 7.0, 1);
    lib.put_item(&w).unwrap();
    assert_eq!(
        lib.imported_item("legacy:abc", "W:test waypoint").unwrap(),
        None
    );
    lib.record_import("legacy:abc", "W:test waypoint", w.id, 100)
        .unwrap();
    assert_eq!(
        lib.imported_item("legacy:abc", "W:test waypoint").unwrap(),
        Some(w.id)
    );
    assert_eq!(
        ids(&lib.summaries(View::ImportedSince(100)).unwrap()),
        vec![w.id]
    );
    assert!(lib.summaries(View::ImportedSince(101)).unwrap().is_empty());
}

#[test]
fn nested_transactions_roll_back_only_on_failure() {
    let lib = Library::open_in_memory().unwrap();
    let a = waypoint("a", 44.0, 7.0, 1);
    let r: Result<(), Error> = lib.transaction(|l| {
        l.put_item(&a)?;
        Err(Error::Invalid("abort"))
    });
    assert!(r.is_err());
    assert!(lib.get_item(a.id).is_err());
    lib.transaction(|l| l.put_item(&a)).unwrap();
    assert!(lib.get_item(a.id).is_ok());
}

#[test]
fn backup_is_a_complete_openable_copy() {
    let dir = std::env::temp_dir().join(format!("mapcraft-lib-{}", ItemId::new().0));
    std::fs::create_dir_all(&dir).unwrap();
    let lib = Library::open(&dir.join("library.mapcraft")).unwrap();
    let t = track("t", 1);
    lib.put_item(&t).unwrap();
    lib.set_setting("units", &serde_json::json!("metric"))
        .unwrap();
    let copy = dir.join("backup.mapcraft");
    lib.backup_to(&copy).unwrap();
    let restored = Library::open(&copy).unwrap();
    assert!(restored.is_intact().unwrap());
    assert_eq!(restored.get_item(t.id).unwrap(), t);
    assert_eq!(
        restored.setting("units").unwrap(),
        Some(serde_json::json!("metric"))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_newer_library_is_refused_not_damaged() {
    let dir = std::env::temp_dir().join(format!("mapcraft-lib-{}", ItemId::new().0));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("future.mapcraft");
    drop(Library::open(&path).unwrap());
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.pragma_update(None, "user_version", 999).unwrap();
    }
    assert!(matches!(
        Library::open(&path),
        Err(Error::NewerSchema { .. })
    ));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn damaged_geometry_is_an_error_not_a_panic() {
    let dir = std::env::temp_dir().join(format!("mapcraft-lib-{}", ItemId::new().0));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("lib.mapcraft");
    let t = track("t", 1);
    Library::open(&path).unwrap().put_item(&t).unwrap();
    let garbage: [&[u8]; 6] = [
        b"",
        b"\xff",
        b"\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff",
        b"\x05\x01",
        b"\x01\x80",
        b"\x01\x00\x00\x00",
    ];
    for g in garbage {
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute("UPDATE geometry SET coords = ?1", [g])
                .unwrap();
        }
        let lib = Library::open(&path).unwrap();
        let _ = lib.get_item(t.id); // must return, Ok or Err, without panicking
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sensor_migration_preserves_existing_tracks_and_checks_alignment() {
    let dir = std::env::temp_dir().join(format!("mapcraft-v1-{}", ItemId::new().0));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("old.mapcraft");
    let mut t = track("walk", 1);
    Library::open(&path).unwrap().put_item(&t).unwrap();
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch("ALTER TABLE geometry DROP COLUMN sensors; PRAGMA user_version=1;")
            .unwrap();
    }
    assert_eq!(
        Library::open_for_preview(&path)
            .unwrap()
            .get_item(t.id)
            .unwrap(),
        t
    );
    {
        let db = Library::open(&path).unwrap();
        assert_eq!(db.get_item(t.id).unwrap(), t);
        let sample = SensorSample {
            cadence: Some(70.),
            ..Default::default()
        };
        t.sensors.insert(1, vec![sample; 2]);
        db.put_item(&t).unwrap();
        let mut bad = t.clone();
        bad.sensors.insert(1, vec![sample]);
        assert!(db.put_item(&bad).is_err());
    }
    assert_eq!(Library::open(&path).unwrap().get_item(t.id).unwrap(), t);
    std::fs::remove_dir_all(dir).unwrap();
}
