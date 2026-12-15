#[path = "../../../gmap/tests/it/fixture.rs"]
pub mod map_fixture;
mod routing;
use engine::Error;
use engine::*;
use geo::Coord;
use library::{Geometry, Item, ItemId, Library, View};
use serde_json::json;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, Instant};

#[derive(Clone, Default)]
struct TestClock(Arc<AtomicI64>);
impl Clock for TestClock {
    fn now_ms(&self) -> i64 {
        self.0.fetch_add(1000, Ordering::Relaxed) + 1_800_000_000_000
    }
}

fn engine() -> Engine {
    Engine::new(
        Library::open_in_memory().unwrap(),
        Box::new(TestClock::default()),
    )
    .unwrap()
}

fn wpt(name: &str, i: usize) -> Item {
    let at = Coord::new(44.0 + i as f64 * 0.01, 7.0).unwrap();
    Item::new(
        name,
        Geometry::Waypoint {
            at,
            elevation: None,
        },
        1,
    )
}

/// Everything a user could observe, in a comparable form.
fn snapshot(e: &Engine) -> String {
    let lib = e.library();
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
        out += &format!("folder {:?}\n", f);
    }
    for l in lib.lists().unwrap() {
        let members: Vec<_> = lib
            .summaries(View::List(l.id))
            .unwrap()
            .iter()
            .map(|s| s.id.0)
            .collect();
        out += &format!("list {} {} {:?} {:?}\n", l.id.0, l.name, l.folder, members);
    }
    out
}

fn seed(e: &mut Engine, n: usize) -> Vec<ItemId> {
    let items: Vec<Item> = (0..n).map(|i| wpt(&format!("w{i}"), i)).collect();
    let ids = items.iter().map(|i| i.id).collect();
    e.execute(Box::new(PutItems {
        items,
        list: None,
        provenance: vec![],
    }))
    .unwrap();
    ids
}

#[test]
fn every_menu_command_is_registered_or_reported_as_not_implemented() {
    let e = engine();
    let catalogue = e.registry().catalogue();
    assert!(
        catalogue
            .iter()
            .any(|c| c.id == "library.import_legacy" && c.in_menus),
        "menus.md was read"
    );
    for c in &catalogue {
        let r = engine().run(&c.id, json!({}));
        match c.status {
            CommandStatus::NotImplemented => {
                assert!(matches!(r, Err(Error::NotImplemented(_))), "{}", c.id)
            }
            CommandStatus::Implemented => assert!(
                !matches!(r, Err(Error::NotImplemented(_) | Error::UnknownCommand(_))),
                "{}",
                c.id
            ),
        }
    }
    assert!(matches!(
        engine().run("no.such_command", json!({})),
        Err(Error::UnknownCommand(_))
    ));
}

#[test]
fn bad_arguments_change_nothing() {
    let mut e = engine();
    let before = snapshot(&e);
    assert!(matches!(
        e.run("library.new_list", json!({"nmae": "typo"})),
        Err(Error::BadArgs { .. })
    ));
    assert!(e.run("library.new_list", json!({"name": "   "})).is_err());
    assert_eq!(snapshot(&e), before);
    assert!(!e.can_undo());
}

#[test]
fn delete_then_undo_restores_exact_list_positions() {
    let mut e = engine();
    let ids = seed(&mut e, 4);
    let out = e.run("library.new_list", json!({"name": "hikes"})).unwrap();
    let list = out.created[0].clone();
    e.run("library.add_to_list", json!({"list": list, "items": ids}))
        .unwrap();
    let before = snapshot(&e);
    e.run("library.delete", json!({"items": [ids[1], ids[2]]}))
        .unwrap();
    assert_ne!(snapshot(&e), before);
    e.run("edit.undo", json!(null)).unwrap();
    assert_eq!(snapshot(&e), before);
}

#[test]
fn random_command_sequences_undo_to_the_start_and_redo_to_the_end() {
    // Small deterministic generator, so failures reproduce.
    let mut state = 0x2545_f491_4f6c_dd1du64;
    let mut next = |n: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % n as u64) as usize
    };
    for round in 0..20 {
        let mut e = engine();
        let ids = seed(&mut e, 6);
        let start = snapshot(&e);
        let mut lists: Vec<String> = Vec::new();
        let mut folders: Vec<String> = Vec::new();
        let mut applied = 0;
        for _ in 0..25 {
            let pick = |k: usize, next: &mut dyn FnMut(usize) -> usize| -> Vec<ItemId> {
                (0..k).map(|_| ids[next(ids.len())]).collect()
            };
            let r = match next(6) {
                0 => e.run("library.new_folder", json!({"name": format!("f{round}"), "parent": folders.get(next(folders.len() + 1))})),
                1 => e.run("library.new_list", json!({"name": "l", "folder": folders.get(next(folders.len() + 1))})),
                2 if !lists.is_empty() => e.run("library.add_to_list", json!({"list": lists[next(lists.len())], "items": pick(3, &mut next)})),
                3 if !lists.is_empty() => e.run("library.remove_from_list", json!({"list": lists[next(lists.len())], "items": pick(2, &mut next)})),
                4 => e.run("library.delete", json!({"items": pick(2, &mut next)})),
                _ => e.run("item.rename", json!({"item": ids[next(ids.len())], "name": format!("r{}", next(100))})),
            };
            if let Ok(o) = &r {
                applied += 1;
                if let Some(id) = o.created.first() {
                    if o.message.starts_with("Created list") {
                        lists.push(id.clone())
                    } else {
                        folders.push(id.clone())
                    }
                }
            }
        }
        let end = snapshot(&e);
        for _ in 0..applied {
            e.undo().unwrap();
        }
        assert_eq!(snapshot(&e), start, "round {round}: undo all");
        for _ in 0..applied {
            e.redo().unwrap();
        }
        assert_eq!(snapshot(&e), end, "round {round}: redo all");
    }
}

#[test]
fn a_new_command_clears_redo() {
    let mut e = engine();
    e.run("library.new_list", json!({"name": "a"})).unwrap();
    e.undo().unwrap();
    assert!(e.can_redo());
    e.run("library.new_list", json!({"name": "b"})).unwrap();
    assert!(!e.can_redo());
}

#[test]
fn undo_history_is_bounded() {
    let mut e = engine();
    for i in 0..150 {
        e.run("library.new_list", json!({"name": format!("l{i}")}))
            .unwrap();
    }
    let mut undone = 0;
    while e.undo().is_ok() {
        undone += 1;
    }
    assert!(undone < 150 && undone > 0);
    assert!(
        !e.library().lists().unwrap().is_empty(),
        "the oldest commands are no longer undoable"
    );
}

#[test]
fn view_survives_a_restart() {
    let dir = std::env::temp_dir().join(format!("mapcraft-engine-{}", ItemId::new().0));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("lib.mapcraft");
    {
        let mut e = Engine::new(Library::open(&path).unwrap(), Box::new(SystemClock)).unwrap();
        e.view.camera = Camera {
            lat: 44.39,
            lon: 7.55,
            zoom: 13.0,
        };
        e.view.panels.profile = true;
        e.save_view().unwrap();
    }
    let e = Engine::new(Library::open(&path).unwrap(), Box::new(SystemClock)).unwrap();
    assert_eq!(
        e.view.camera,
        Camera {
            lat: 44.39,
            lon: 7.55,
            zoom: 13.0
        }
    );
    assert!(e.view.panels.profile);
    let _ = std::fs::remove_dir_all(&dir);
}

struct Import {
    items: Vec<Item>,
    wait_for_cancel: bool,
    fail: bool,
}
impl Task for Import {
    fn label(&self) -> String {
        "Importing".into()
    }
    fn run(
        self: Box<Self>,
        progress: &Progress,
        cancel: &CancelToken,
    ) -> Result<Box<dyn Command>, Error> {
        if self.wait_for_cancel {
            let start = Instant::now();
            while !cancel.is_cancelled() && start.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        progress.set(0.5);
        if self.fail {
            return Err(Error::Task("file is damaged".into()));
        }
        Ok(Box::new(PutItems {
            items: self.items,
            list: None,
            provenance: vec![],
        }))
    }
}

fn wait(e: &mut Engine) -> Vec<(TaskId, Result<Outcome, Error>)> {
    let start = Instant::now();
    loop {
        let done = e.poll();
        if !done.is_empty() || start.elapsed() > Duration::from_secs(5) {
            return done;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_finished_task_applies_as_one_undoable_step() {
    let mut e = engine();
    let before = snapshot(&e);
    e.spawn(Box::new(Import {
        items: vec![wpt("a", 0), wpt("b", 1)],
        wait_for_cancel: false,
        fail: false,
    }))
    .unwrap();
    let done = wait(&mut e);
    assert!(done[0].1.is_ok());
    assert_eq!(e.library().summaries(View::All).unwrap().len(), 2);
    assert!(matches!(e.tasks()[0].state, TaskState::Done(_)));
    e.undo().unwrap();
    assert_eq!(snapshot(&e), before);
}

#[test]
fn a_cancelled_task_leaves_the_library_unchanged() {
    let mut e = engine();
    let before = snapshot(&e);
    let id = e
        .spawn(Box::new(Import {
            items: vec![wpt("a", 0)],
            wait_for_cancel: true,
            fail: false,
        }))
        .unwrap();
    e.cancel(id);
    let done = wait(&mut e);
    assert!(matches!(done[0].1, Err(Error::Cancelled)));
    assert_eq!(snapshot(&e), before);
    assert_eq!(e.tasks()[0].state, TaskState::Cancelled);
}

#[test]
fn a_failed_task_is_reported_not_applied() {
    let mut e = engine();
    let before = snapshot(&e);
    e.spawn(Box::new(Import {
        items: vec![wpt("a", 0)],
        wait_for_cancel: false,
        fail: true,
    }))
    .unwrap();
    let done = wait(&mut e);
    assert!(done[0].1.is_err());
    assert!(matches!(e.tasks()[0].state, TaskState::Failed(_)));
    assert_eq!(snapshot(&e), before);
}

fn legacy_data() -> legacy::LegacyData {
    let waypoint = |name: &str, lat: f64| legacy::gdb::Waypoint {
        name: name.into(),
        class: 0,
        after_proximity: None,
        at: Coord::new(lat, 7.0).unwrap(),
        comment: String::new(),
        created: Some(1_700_000_000),
        elevation: None,
        key: format!("W:{name}"),
    };
    legacy::LegacyData {
        waypoints: vec![waypoint("north", 45.0), waypoint("south", 44.0)],
        lists: vec![legacy::gfi::List {
            id: 1,
            name: "trip".into(),
            kind: legacy::gfi::ListKind::Plain,
            folder: Some(-1),
            members: vec![(legacy::ItemType::Waypoint, "north".into())],
        }],
        ..Default::default()
    }
}

#[test]
fn legacy_import_is_one_undoable_step_and_does_not_repeat() {
    let mut e = engine();
    seed(&mut e, 1);
    let before = snapshot(&e);
    let out = e
        .execute(Box::new(ImportLegacy::from_data(legacy_data())))
        .unwrap();
    assert!(out.message.starts_with("Imported"), "{}", out.message);
    let imported = snapshot(&e);
    assert_ne!(imported, before);

    let Err(Error::Duplicates(plan)) = e.execute(Box::new(ImportLegacy::from_data(legacy_data())))
    else {
        panic!("expected a duplicate plan")
    };
    assert_eq!(snapshot(&e), imported);
    let again = e
        .execute(plan.resolve(OnDuplicate::Skip, Default::default()))
        .unwrap();
    assert!(
        again
            .message
            .contains("0 new, 2 skipped, 0 copied, 0 replaced"),
        "{}",
        again.message
    );
    assert_eq!(snapshot(&e), imported);

    // Skip did not add an undo step.
    e.undo().unwrap();
    assert_eq!(snapshot(&e), before);
    e.redo().unwrap();
    assert_eq!(snapshot(&e), imported);
}

#[test]
fn legacy_import_of_a_missing_folder_changes_nothing() {
    let mut e = engine();
    let before = snapshot(&e);
    let r = e.run(
        "library.import_legacy",
        json!({"path": "/nonexistent/mapcraft-test-library"}),
    );
    assert!(r.is_err());
    assert_eq!(snapshot(&e), before);
    assert!(!e.can_undo());
}

mod exchange;
mod tracks;

mod inspector;
#[test]
fn reviewed_snapshot_can_skip_lists_and_undo() {
    let mut e = engine();
    let before = snapshot(&e);
    let task = ReviewedImport {
        data: legacy_data(),
        keep_lists: false,
    };
    e.spawn(Box::new(task)).unwrap();
    let start = Instant::now();
    loop {
        if let Some((_, outcome)) = e.poll().pop() {
            outcome.unwrap();
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(8));
        std::thread::yield_now();
    }
    assert!(e.library().folders().unwrap().is_empty());
    assert!(e.library().lists().unwrap().is_empty());
    assert!(!e.library().summaries(View::Unlisted).unwrap().is_empty());
    e.undo().unwrap();
    assert_eq!(snapshot(&e), before);
}

#[test]
fn smart_list_follows_edits_and_survives_undo_and_redo() -> Result<(), Box<dyn std::error::Error>> {
    let mut e = engine();
    let item = wpt("River", 0);
    e.library().put_item(&item)?;
    let rule = library::Rule {
        all: vec![
            library::Clause::Text {
                contains: "hut".to_owned(),
            },
            library::Clause::Kind {
                any_of: vec![library::Kind::Waypoint],
            },
        ],
    };
    let create = json!({"name":"Huts","rule":rule});
    e.run("library.new_smart_list", create)?;
    let list = e.library().lists()?.first().ok_or("list missing")?.id;
    assert!(e.library().summaries(View::List(list))?.is_empty());
    e.run("item.rename", json!({"item":item.id,"name":"Hut"}))?;
    assert_eq!(
        e.library()
            .summaries(View::List(list))?
            .first()
            .map(|s| s.id),
        Some(item.id)
    );
    e.undo()?;
    assert!(e.library().summaries(View::List(list))?.is_empty());
    e.undo()?;
    assert!(e.library().lists()?.is_empty());
    e.redo()?;
    assert_eq!(e.library().list(list)?.rule, Some(rule));
    assert!(e.library().add_to_list(list, &[item.id]).is_err());
    Ok(())
}
mod devices;

mod collections;

#[test]
fn legacy_review_replaces_only_changed_records_and_undo_restores_the_import_date() {
    let mut e = engine();
    e.execute(Box::new(ImportLegacy::from_data(legacy_data())))
        .unwrap();
    let initial = snapshot(&e);
    let record = |e: &Engine, name: &str| {
        e.library()
            .import_record(legacy::SOURCE, &format!("W:{name}"))
            .unwrap()
            .unwrap()
    };
    let north = record(&e, "north");
    let south = record(&e, "south");
    let original = e.library().get_item(north.0).unwrap();
    let mut data = legacy_data();
    data.waypoints[0].comment = "From source".into();
    data.waypoints[0].elevation = Some(407.25);
    let Err(Error::Duplicates(plan)) = e.execute(Box::new(ImportLegacy::from_data(data.clone())))
    else {
        panic!("expected a plan")
    };
    assert_eq!(plan.duplicates()[0].state, DuplicateState::Changed);
    assert_eq!(plan.duplicates()[1].state, DuplicateState::Unchanged);
    assert_eq!(snapshot(&e), initial);
    let outcome = e
        .execute(plan.resolve(OnDuplicate::Replace, Default::default()))
        .unwrap();
    assert_eq!(
        outcome.message,
        "Imported 0 new, 1 skipped, 0 copied, 1 replaced"
    );
    assert_eq!(record(&e, "south"), south);
    assert_eq!(record(&e, "north").0, north.0);
    assert_eq!(e.library().get_item(north.0).unwrap().notes, "From source");
    assert_eq!(snapshot(&e), initial);
    let fresh = ImportLegacy::from_data(data)
        .plan(e.library(), 2_000_000_000_000)
        .unwrap();
    assert!(
        fresh
            .duplicates()
            .iter()
            .all(|d| d.state == DuplicateState::Unchanged)
    );
    e.undo().unwrap();
    assert_eq!(record(&e, "north"), north);
    assert_eq!(e.library().get_item(north.0).unwrap(), original);
    assert_eq!(snapshot(&e), initial);
}

mod fit_exchange;

#[test]
fn emptying_the_trash_deletes_only_trashed_items_and_cannot_be_undone() {
    let mut e = engine();
    let ids = seed(&mut e, 3);
    e.run("library.delete", json!({"items": [ids[0], ids[1]]}))
        .unwrap();
    assert!(e.can_undo());

    let out = e.run("library.empty_trash", json!({})).unwrap();
    assert!(out.message.contains('2'), "{}", out.message);
    assert!(e.library().summaries(View::Trash).unwrap().is_empty());
    assert!(e.library().get_item(ids[0]).is_err());
    assert!(e.library().get_item(ids[1]).is_err());
    assert!(e.library().get_item(ids[2]).is_ok());
    // Earlier steps refer to deleted items, so the history is gone rather than broken.
    assert!(!e.can_undo() && !e.can_redo());

    // An empty Trash changes nothing and keeps the history.
    e.run("item.rename", json!({"item": ids[2], "name": "kept"}))
        .unwrap();
    let before = snapshot(&e);
    e.run("library.empty_trash", json!({})).unwrap();
    assert_eq!(snapshot(&e), before);
    assert!(e.can_undo());
}

fn route(name: &str, stops: &[(f64, f64)], path: &[(f64, f64)]) -> Item {
    let at = |&(lat, lon): &(f64, f64)| Coord::new(lat, lon).unwrap();
    let mut item = Item::new(
        name,
        Geometry::Route {
            points: stops
                .iter()
                .map(|p| library::RoutePoint {
                    at: at(p),
                    shaping: false,
                })
                .collect(),
            path: path.iter().map(at).collect(),
        },
        1,
    );
    item.activity = Some("hiking".into());
    item
}

fn track_line(e: &Engine, id: &str) -> (Vec<Coord>, Vec<Option<f64>>) {
    let id = ItemId(id.parse().unwrap());
    match e.library().get_item(id).unwrap().geometry {
        Geometry::Track { segments } => (segments[0].points.clone(), segments[0].elevation.clone()),
        other => panic!("not a track: {other:?}"),
    }
}

#[test]
fn route_to_track_follows_the_calculated_line_keeps_the_route_and_undoes() {
    let mut e = engine();
    let calculated = route(
        "Ridge",
        &[(44.30, 7.50), (44.32, 7.52)],
        &[(44.30, 7.50), (44.31, 7.505), (44.315, 7.51), (44.32, 7.52)],
    );
    let sketched = route(
        "Sketch",
        &[(44.30, 7.50), (44.31, 7.51), (44.32, 7.50)],
        &[],
    );
    let not_a_route = wpt("Spring", 0);
    let ids = [calculated.id, sketched.id, not_a_route.id];
    e.execute(Box::new(PutItems {
        items: vec![calculated.clone(), sketched.clone(), not_a_route],
        list: None,
        provenance: vec![],
    }))
    .unwrap();
    let list = e
        .run("library.new_list", json!({"name": "trip"}))
        .unwrap()
        .created[0]
        .clone();
    e.run(
        "library.add_to_list",
        json!({"list": list, "items": [ids[0]]}),
    )
    .unwrap();
    let before = snapshot(&e);

    let out = e.run("item.route_to_track", json!({"items": ids})).unwrap();
    assert_eq!(out.created.len(), 2, "{}", out.message);
    assert!(out.message.contains("straight"), "{}", out.message);
    assert!(out.message.contains("skipped"), "{}", out.message);
    // The calculated route's track follows its path, not its two stops.
    let (line, elevation) = track_line(&e, &out.created[0]);
    let Geometry::Route { path, .. } = &calculated.geometry else {
        unreachable!()
    };
    assert_eq!(&line, path);
    assert!(elevation.is_empty());
    // An uncalculated route joins its stops.
    let (line, _) = track_line(&e, &out.created[1]);
    assert_eq!(line.len(), 3);
    // Routes stay; the track joins the route's list.
    assert!(e.library().get_item(ids[0]).is_ok());
    let made = ItemId(out.created[0].parse().unwrap());
    assert_eq!(e.library().memberships(made).unwrap().len(), 1);

    e.run("edit.undo", json!(null)).unwrap();
    assert_eq!(snapshot(&e), before);
    e.run("edit.redo", json!(null)).unwrap();
    assert!(
        e.library().get_item(made).is_ok(),
        "redo restores the same track"
    );
}

#[test]
fn route_to_track_takes_heights_from_elevation_data() {
    let dir = tempfile::tempdir().unwrap();
    // A flat 1000 m tile covering N44 E007.
    std::fs::write(
        dir.path().join("N44E007.hgt"),
        1000i16.to_be_bytes().repeat(1201 * 1201),
    )
    .unwrap();
    let mut e = engine();
    let r = route("Ridge", &[(44.30, 7.50), (44.32, 7.52)], &[]);
    let id = r.id;
    e.execute(Box::new(PutItems {
        items: vec![r],
        list: None,
        provenance: vec![],
    }))
    .unwrap();
    let out = e
        .run(
            "item.route_to_track",
            json!({"items": [id], "dem": dir.path()}),
        )
        .unwrap();
    let (line, elevation) = track_line(&e, &out.created[0]);
    assert_eq!(elevation.len(), line.len());
    assert!(
        elevation
            .iter()
            .all(|z| z.is_some_and(|z| (z - 1000.).abs() < 1.))
    );
}
