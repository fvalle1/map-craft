use super::*;
use eframe::egui::{Event, Modifiers, PointerButton};
use egui_kittest::{Harness, kittest::Queryable};
use engine::{Engine, PutItems, SystemClock};
use library::{FolderId, Geometry, Item, ItemId, Library, ListId, Segment, View};
use serde_json::json;

fn make_engine() -> Engine {
    Engine::new(Library::open_in_memory().unwrap(), Box::new(SystemClock)).unwrap()
}

fn app(engine: Engine) -> Desktop {
    Desktop::with_engine(
        engine,
        camera(),
        Source::local("unavailable".into()),
        None,
        None,
    )
    .unwrap()
}

fn harness(app: Desktop) -> Harness<'static, Desktop> {
    Harness::builder()
        .with_size([1100., 800.])
        .build_state(|ctx, app: &mut Desktop| app.show(ctx), app)
}

fn tab_to(harness: &mut Harness<'_, Desktop>, label: &str) {
    for _ in 0..60 {
        if harness
            .query_all_by_label(label)
            .any(|node| node.is_focused())
        {
            return;
        }
        harness.key_press(Key::Tab);
        harness.step();
    }
    panic!("Keyboard focus did not reach {label}: {harness:#?}");
}

fn make_track(engine: &mut Engine, name: &str) -> ItemId {
    let points = [-120., -60., -10., 40., 105.].map(|x| camera().at(vec2(x, -25.)));
    let item = Item::new(
        name,
        Geometry::Track {
            segments: vec![Segment {
                points: points.into(),
                ..Default::default()
            }],
        },
        1,
    );
    let id = item.id;
    engine
        .execute(Box::new(PutItems {
            items: vec![item],
            list: None,
            provenance: vec![],
        }))
        .unwrap();
    id
}

fn pointer(harness: &mut Harness<'_, Desktop>, pos: Pos2, pressed: Option<bool>) {
    harness.input_mut().events.push(Event::PointerMoved(pos));
    if let Some(pressed) = pressed {
        harness.input_mut().events.push(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    harness.step();
}

fn track_points(app: &Desktop, id: ItemId) -> Vec<Coord> {
    match app.engine().library().get_item(id).unwrap().geometry {
        Geometry::Track { segments } => segments
            .into_iter()
            .flat_map(|segment| segment.points)
            .collect(),
        _ => panic!("expected a track"),
    }
}

fn length(points: &[Coord]) -> f64 {
    points.windows(2).map(|p| p[0].distance(p[1])).sum()
}

fn map_bounds(harness: &Harness<'_, Desktop>) -> Rect {
    use egui_kittest::kittest::By;
    harness
        .get(
            By::new()
                .role(egui::accesskit::Role::Image)
                .label_contains("Map,"),
        )
        .rect()
}

#[test]
fn split_click_snaps_to_nearest_point_and_selects_both_distance_preserving_parts() {
    let mut engine = make_engine();
    let id = make_track(&mut engine, "River walk");
    engine.view.selection = vec![id];
    let mut harness = harness(app(engine));
    let before = track_points(harness.state(), id);
    harness.get_by_label("Split Track").click();
    harness.step();
    let map = map_bounds(&harness);
    let place = map.center() + vec2(48., -23.);
    pointer(&mut harness, place, Some(true));
    pointer(&mut harness, place, Some(false));

    let selected = &harness.state().engine().view.selection;
    assert_eq!(selected.len(), 2);
    assert_eq!(selected[0], id);
    let head = track_points(harness.state(), id);
    let tail = track_points(harness.state(), selected[1]);
    assert_eq!(head, before[..=3]);
    assert_eq!(tail, before[3..]);
    assert!((length(&head) + length(&tail) - length(&before)).abs() < 1e-8);
}

#[test]
fn split_can_be_completed_from_toolbar_and_arrows_without_a_pointer() {
    let mut engine = make_engine();
    let id = make_track(&mut engine, "River walk");
    engine.view.selection = vec![id];
    let mut harness = harness(app(engine));
    let original = track_points(harness.state(), id);
    tab_to(&mut harness, "Split Track");
    harness.key_press(Key::Enter);
    harness.step();
    harness.key_press(Key::ArrowLeft);
    harness.step();
    harness.key_press(Key::Enter);
    harness.step();
    assert_eq!(track_points(harness.state(), id), original[..=1]);
}

fn collections(engine: &mut Engine) -> (FolderId, ListId) {
    let folder = engine
        .run("library.new_folder", json!({"name":"Valley"}))
        .unwrap();
    let folder = serde_json::from_value(json!(folder.created[0])).unwrap();
    let list = engine
        .run("library.new_list", json!({"name":"Weekend"}))
        .unwrap();
    let list = serde_json::from_value(json!(list.created[0])).unwrap();
    (folder, list)
}

#[test]
fn keyboard_add_and_move_pickers_and_empty_folder_hint_use_accesskit_names() {
    let mut engine = make_engine();
    let track = make_track(&mut engine, "River walk");
    let (folder, list) = collections(&mut engine);
    engine.view.selection = vec![track];
    let mut harness = harness(app(engine));

    harness.key_press_modifiers(Modifiers::COMMAND, Key::L);
    harness.step();
    assert!(harness.get_by_label("Search lists").is_focused());
    tab_to(&mut harness, "Weekend");
    harness.key_press(Key::Enter);
    harness.step();
    assert_eq!(
        harness
            .state()
            .engine()
            .library()
            .summaries(View::List(list))
            .unwrap()[0]
            .id,
        track
    );

    tab_to(&mut harness, "Valley");
    harness.key_press(Key::Enter);
    harness.step();
    harness.get_by_label("Folders hold lists. Drag a list here, or create one.");
    harness.get_by_label("New List in this folder");
    tab_to(&mut harness, "Weekend");
    harness.key_press_modifiers(Modifiers::SHIFT, Key::F10);
    harness.step();
    tab_to(&mut harness, "Move to Folder");
    harness.key_press(Key::Enter);
    harness.step();
    tab_to(&mut harness, "Choose Folder…");
    harness.key_press(Key::Enter);
    harness.step();
    assert!(harness.get_by_label("Search folders").is_focused());
    harness.key_press(Key::Enter);
    harness.step();
    assert_eq!(
        harness
            .state()
            .engine()
            .library()
            .list(list)
            .unwrap()
            .folder,
        Some(folder)
    );
}

#[test]
fn dragging_items_to_a_folder_focuses_the_name_and_creates_one_undoable_list() {
    use egui_kittest::kittest::By;
    let mut engine = make_engine();
    let track = make_track(&mut engine, "River walk");
    let (folder, _) = collections(&mut engine);
    let mut harness = harness(app(engine));
    let item = harness.get(
        By::new()
            .role(egui::accesskit::Role::ListBoxOption)
            .label_contains("River walk"),
    );
    let from = item.rect().center();
    let to = harness.get_by_label("Valley").rect().center();
    pointer(&mut harness, from, Some(true));
    pointer(&mut harness, from + vec2(0., -15.), None);
    pointer(&mut harness, to, None);
    pointer(&mut harness, to, Some(false));
    harness.step();
    assert!(harness.get_by_label("Name").is_focused());
    harness
        .input_mut()
        .events
        .push(Event::Text("New walks".into()));
    harness.step();
    harness.key_press(Key::Enter);
    harness.step();

    let lib = harness.state().engine().library();
    let lists = lib.lists().unwrap();
    let only = lists
        .iter()
        .find(|list| list.folder == Some(folder))
        .unwrap();
    assert_eq!(lib.summaries(View::List(only.id)).unwrap()[0].id, track);
    assert_eq!(only.name, "New walks");
    let created = only.id;
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.step();
    let lib = harness.state().engine().library();
    assert!(lib.list(created).is_err());
    assert!(lib.get_item(track).is_ok());
}

#[test]
fn typed_library_backup_and_restore_share_the_path_actions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("walks.mapcraft");
    let mut engine = make_engine();
    let track = make_track(&mut engine, "River walk");
    let mut harness = harness(app(engine));

    let submit = |harness: &mut Harness<'_, Desktop>, command: &str| {
        harness.get_by_label("File").click();
        harness.step();
        harness.get_by_label(&format!("{command}…")).click();
        harness.step();
        assert!(harness.get_by_label("Library path").is_focused());
        harness
            .input_mut()
            .events
            .push(Event::Text(path.to_str().unwrap().into()));
        harness.step();
        harness.key_press(Key::Enter);
        harness.step();
    };
    submit(&mut harness, "Back Up Library");
    assert!(path.is_file());
    let before = std::fs::read(&path).unwrap();
    submit(&mut harness, "Restore Library");
    assert!(harness.state().engine().library().get_item(track).is_ok());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(
        dir.path()
            .read_dir()
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry
                .path()
                .extension()
                .is_some_and(|ext| ext == "mapcraft"))
            .count(),
        2
    );
}

#[test]
fn file_menu_opens_smart_lists_and_the_palette_and_find_only_searches() {
    let mut harness = harness(app(make_engine()));
    let open_from_file = |harness: &mut Harness<'_, Desktop>, entry: &str| {
        harness.get_by_label("File").click();
        harness.step();
        harness.get_by_label(entry).click();
        harness.step();
    };
    let shown = |harness: &Harness<'_, Desktop>, label: &str| {
        harness.query_all_by_label(label).next().is_some()
    };

    open_from_file(&mut harness, "Command palette");
    assert!(shown(&harness, "Command palette"), "{harness:#?}");
    harness.key_press(Key::Escape);
    harness.step();

    open_from_file(&mut harness, "New smart list");
    assert!(shown(&harness, "Smart list name"), "{harness:#?}");
    harness.key_press(Key::Escape);
    harness.step();

    // Find is one action now, not a menu holding the other two.
    harness.get_by_label("Find").click();
    harness.step();
    assert!(!shown(&harness, "Smart list name"));
    assert!(!shown(&harness, "Command palette"));
    assert!(
        shown(&harness, "Library or coordinates") || harness.query_all_by_label("Find").count() > 1,
        "{harness:#?}"
    );
}

fn imported_points(points: &str) -> (tempfile::TempDir, Engine, ListId) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("walk.gpx");
    std::fs::write(&path, format!(r#"<gpx version="1.1">{points}</gpx>"#)).unwrap();
    let mut engine = make_engine();
    let (_, list) = collections(&mut engine);
    engine.run("library.import", json!({"path":path})).unwrap();
    (dir, engine, list)
}

fn imported_spring() -> (tempfile::TempDir, Engine, ListId) {
    imported_points(r#"<wpt lat="47" lon="8"><name>Spring</name></wpt>"#)
}

fn drop_for_review(h: &mut Harness<'_, Desktop>, dir: &tempfile::TempDir, list: ListId) {
    let count = h
        .state()
        .engine()
        .library()
        .summaries(View::All)
        .unwrap()
        .len();
    let path = dir.path().join("walk.gpx");
    let to = h
        .get(
            egui_kittest::kittest::By::new()
                .role(egui::accesskit::Role::Button)
                .label("Weekend"),
        )
        .rect()
        .center();
    pointer(h, to, None);
    h.input_mut().dropped_files.push(egui::DroppedFile {
        path: Some(path),
        ..Default::default()
    });
    let start = std::time::Instant::now();
    while h.query_by_label("Import as copies").is_none() {
        h.step();
        assert!(start.elapsed().as_secs() < 5, "missing duplicate sheet");
        std::thread::yield_now();
    }
    h.step();

    assert_eq!(
        h.state()
            .engine()
            .library()
            .summaries(View::All)
            .unwrap()
            .len(),
        count
    );
    assert!(
        h.state()
            .engine()
            .library()
            .list_members(list)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn dropped_duplicate_waits_for_review_and_keyboard_cancel_or_copy() {
    let (dir, engine, list) = imported_spring();
    let mut h = harness(app(engine));
    drop_for_review(&mut h, &dir, list);
    assert!(h.get_by_label("Skip").is_focused());
    tab_to(&mut h, "Cancel");
    h.key_press(Key::Enter);
    h.step();
    assert!(h.query_by_label("Import as copies").is_none());
    drop_for_review(&mut h, &dir, list);
    tab_to(&mut h, "Import as copies");
    h.key_press(Key::Enter);
    h.step();
    let lib = h.state().engine().library();
    assert_eq!(
        lib.summaries(View::List(list)).unwrap()[0].name,
        "Spring (2)"
    );
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.step();
    assert_eq!(
        h.state()
            .engine()
            .library()
            .summaries(View::All)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn dropped_duplicate_with_edits_focuses_cancel_and_honours_keyboard_override() {
    let (dir, mut engine, list) = imported_spring();
    let id = engine.library().summaries(View::All).unwrap()[0].id;
    engine
        .run("item.rename", json!({"item":id, "name":"My spring"}))
        .unwrap();
    let mut h = harness(app(engine));
    drop_for_review(&mut h, &dir, list);
    assert!(h.get_by_label("Cancel").is_focused());
    assert!(
        h.query_by_label("Replace will overwrite edits made in MapCraft.")
            .is_some()
    );
    tab_to(&mut h, "Replace · My spring");
    h.key_press(Key::Space);
    h.step();
    assert_eq!(
        h.state().engine().library().get_item(id).unwrap().name,
        "My spring"
    );
    tab_to(&mut h, "Skip");
    h.key_press(Key::Enter);
    h.step();
    assert_eq!(
        h.state().engine().library().get_item(id).unwrap().name,
        "Spring"
    );
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.step();
    assert_eq!(
        h.state().engine().library().get_item(id).unwrap().name,
        "My spring"
    );
}

#[test]
fn dropped_duplicate_review_keeps_choices_across_pages() {
    let points = (1..=26)
        .map(|i| format!(r#"<wpt lat="47" lon="8"><name>Point {i}</name></wpt>"#))
        .collect::<String>();
    let (dir, engine, list) = imported_points(&points);
    let mut h = harness(app(engine));
    drop_for_review(&mut h, &dir, list);
    h.get_by_label("Copy · Point 1").click();
    h.step();
    h.get_by_label("Next page").click();
    h.step();
    h.step();
    h.get_by_label("Copy · Point 26").click();
    h.step();
    h.get_by_label("Skip").click();
    h.step();
    let mut names = h
        .state()
        .engine()
        .library()
        .summaries(View::List(list))
        .unwrap()
        .into_iter()
        .map(|s| s.name)
        .collect::<Vec<_>>();
    names.sort();
    assert_eq!(names, ["Point 1 (2)", "Point 26 (2)"]);
}

#[test]
fn window_close_buttons_sit_left_of_the_title_and_close_it() {
    let mut harness = harness(app(make_engine()));
    harness.get_by_label("File").click();
    harness.step();
    harness.get_by_label("Command palette").click();
    harness.step();
    let close = harness.get_by_label("Close Command palette").rect();
    let title = harness
        .query_all_by_label("Command palette")
        .next()
        .expect("palette title")
        .rect();
    assert!(
        close.right() <= title.left(),
        "close {close:?} title {title:?}"
    );
    harness.get_by_label("Close Command palette").click();
    harness.step();
    harness.step();
    assert!(
        harness
            .query_all_by_label("Close Command palette")
            .next()
            .is_none()
    );

    // The Maps window: its close button is left of its own title, not the toolbar's.
    harness.get_by_label("Maps").click();
    harness.step();
    let close = harness.get_by_label("Close Maps").rect();
    assert!(
        harness
            .query_all_by_label("Maps")
            .any(|n| n.rect().left() >= close.right()
                && (n.rect().center().y - close.center().y).abs() < close.height()),
        "no Maps title right of its close button"
    );
    harness.get_by_label("Close Maps").click();
    harness.step();
    harness.step();
    assert!(harness.query_all_by_label("Close Maps").next().is_none());
}

#[path = "../../../fit/tests/it/fixture.rs"]
mod fit_fixture;

#[test]
fn dropping_multiple_files_preserves_the_list_and_continues_after_an_unsupported_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = make_engine();
    let (_, list) = collections(&mut engine);
    let mut h = harness(app(engine));
    let to = h
        .get(
            egui_kittest::kittest::By::new()
                .role(egui::accesskit::Role::Button)
                .label("Weekend"),
        )
        .rect()
        .center();
    pointer(&mut h, to, None);
    for (name, kind) in [("walk.fit", 4), ("settings.fit", 2), ("tour.FIT", 6)] {
        let path = dir.path().join(name);
        std::fs::write(&path, fit_fixture::file(kind)).unwrap();
        h.input_mut().dropped_files.push(egui::DroppedFile {
            path: Some(path),
            ..Default::default()
        });
    }
    let start = std::time::Instant::now();
    loop {
        h.step();
        let lib = h.state().engine().library();
        if lib.list_members(list).unwrap().len() == 3 {
            break;
        }
        assert!(start.elapsed().as_secs() < 5, "imports did not finish");
        std::thread::yield_now();
    }
    assert_eq!(h.state().engine().tasks().len(), 3);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.step();
    assert_eq!(
        h.state()
            .engine()
            .library()
            .list_members(list)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn empty_trash_asks_first_and_deletes_only_trashed_items() {
    let mut engine = make_engine();
    let gone = make_track(&mut engine, "Old ridge");
    let kept = make_track(&mut engine, "River walk");
    engine
        .run("library.delete", json!({"items": [gone]}))
        .unwrap();
    let mut harness = harness(app(engine));
    let in_trash = |h: &Harness<'_, Desktop>| {
        h.state()
            .engine()
            .library()
            .summaries(View::Trash)
            .unwrap()
            .len()
    };

    // Edit ▸ Empty Trash… asks; Cancel keeps everything.
    harness.get_by_label("Edit").click();
    harness.step();
    harness.get_by_label("Empty Trash").click();
    harness.step();
    harness.get_by_label("Empty the Trash?");
    assert!(harness.get_by_label("Cancel").is_focused());
    harness.get_by_label("Cancel").click();
    harness.step();
    harness.step();
    assert_eq!(in_trash(&harness), 1);

    // ⇧⌘⌫ asks too; confirming deletes only what was in the Trash.
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Backspace);
    harness.step();
    harness.get_by_label("Empty Trash").click();
    harness.step();
    harness.step();
    assert_eq!(in_trash(&harness), 0);
    let library = harness.state().engine().library();
    assert!(library.get_item(gone).is_err());
    assert!(library.get_item(kept).is_ok());
    assert!(!harness.state().engine().can_undo());
}

#[test]
fn convert_to_track_from_the_inspector_keeps_the_route_and_selects_the_track() {
    let mut engine = make_engine();
    let stops = [(44.39, 7.55), (44.40, 7.56), (44.41, 7.55)];
    let route = Item::new(
        "Sunday loop",
        Geometry::Route {
            points: stops
                .iter()
                .map(|&(lat, lon)| library::RoutePoint {
                    at: Coord::new(lat, lon).unwrap(),
                    shaping: false,
                })
                .collect(),
            path: vec![],
        },
        1,
    );
    let id = route.id;
    engine
        .execute(Box::new(PutItems {
            items: vec![route],
            list: None,
            provenance: vec![],
        }))
        .unwrap();
    engine.view.selection = vec![id];
    let mut harness = harness(app(engine));
    harness.step();
    harness.get_by_label("Convert to Track").click();
    harness.step();
    harness.step();

    let state = harness.state();
    let all = state.engine().library().summaries(View::All).unwrap();
    assert!(all.iter().any(|s| s.id == id), "the route stays");
    let track = all
        .iter()
        .find(|s| s.id != id && s.name == "Sunday loop")
        .expect("a track named after the route");
    assert!(matches!(
        state
            .engine()
            .library()
            .get_item(track.id)
            .unwrap()
            .geometry,
        Geometry::Track { .. }
    ));
    assert_eq!(state.engine().view.selection, vec![track.id]);
}
