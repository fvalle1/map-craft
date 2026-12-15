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
