use super::*;
use egui::{Event, Modifiers, PointerButton, pos2};
use engine::{Engine, PutItems, SystemClock, Tool};
use library::{Geometry, Item, ItemId, Library, ListId, RoutePoint, Segment, View};
use serde_json::json;

fn desktop(engine: Engine) -> Desktop {
    Desktop::with_engine(
        engine,
        camera(),
        Source::local("unavailable".into()),
        None,
        None,
    )
    .unwrap()
}

fn input(
    app: &mut Desktop,
    ctx: &egui::Context,
    events: Vec<Event>,
    modifiers: Modifiers,
) -> egui::accesskit::TreeUpdate {
    let raw = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100., 800.))),
        events,
        modifiers,
        ..Default::default()
    };
    ctx.run(raw, |ctx| app.show(ctx))
        .platform_output
        .accesskit_update
        .unwrap()
}

fn click(app: &mut Desktop, ctx: &egui::Context, p: Pos2, m: Modifiers) {
    input(app, ctx, vec![Event::PointerMoved(p)], m);
    for pressed in [true, false] {
        input(
            app,
            ctx,
            vec![Event::PointerButton {
                pos: p,
                button: PointerButton::Primary,
                pressed,
                modifiers: m,
            }],
            m,
        );
    }
}
fn key(k: Key, pressed: bool, m: Modifiers) -> Event {
    Event::Key {
        key: k,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: m,
    }
}

fn cmd(app: &mut Desktop, ctx: &egui::Context, k: Key) {
    let m = Modifiers::COMMAND;
    input(app, ctx, vec![key(k, true, m), key(k, false, m)], m);
}

fn fixture() -> (Desktop, ListId, Vec<ItemId>) {
    let mut engine =
        Engine::new(Library::open_in_memory().unwrap(), Box::new(SystemClock)).unwrap();
    engine
        .run("library.new_list", json!({"name":"Walk"}))
        .unwrap();
    let list = engine.library().lists().unwrap().remove(0).id;
    let at = |x, y| camera().at(vec2(x, y));
    let segment = |a, b| Segment {
        points: vec![at(a, -75.), at(b, -75.)],
        ..Default::default()
    };
    let path = vec![at(-100., 75.), at(100., 75.)];
    let items = vec![
        Item::new(
            "Bridge",
            Geometry::Waypoint {
                at: at(0., 0.),
                elevation: None,
            },
            1,
        ),
        Item::new(
            "Stream",
            Geometry::Track {
                segments: vec![segment(-130., -30.), segment(30., 130.)],
            },
            2,
        ),
        Item::new(
            "Circuit",
            Geometry::Route {
                points: path
                    .iter()
                    .map(|&at| RoutePoint { at, shaping: false })
                    .collect(),
                path,
            },
            3,
        ),
    ];
    let ids = items.iter().map(|i| i.id).collect();
    engine
        .execute(Box::new(PutItems {
            items,
            list: Some(list),
            provenance: vec![],
        }))
        .unwrap();
    let mut app = desktop(engine);
    app.open_view(View::List(list)).unwrap();
    (app, list, ids)
}

fn centre(app: &Desktop) -> Pos2 {
    let theme = egui::vec2(1100., 800.);
    let map = Rect::from_min_max(pos2(0., 56.), pos2(theme.x, theme.y - 30. - 146.));
    assert!(app.layout.profile);
    map.center()
}

#[test]
fn hit_testing_respects_gaps_and_shares_selection_with_sidebar() {
    let (mut app, _, ids) = fixture();
    let ctx = context();
    let c = centre(&app);
    let tree = frame(&mut app, &ctx, 1100., None);
    let row = tree
        .nodes
        .iter()
        .find(|(_, n)| {
            n.role() == egui::accesskit::Role::ListBoxOption
                && n.label().unwrap().starts_with("Bridge")
        })
        .unwrap()
        .1
        .bounds()
        .unwrap();
    click(
        &mut app,
        &ctx,
        pos2(row.x0 as f32 + 20., row.y0 as f32 + 10.),
        Modifiers::NONE,
    );
    assert_eq!(app.engine().view.selection, vec![ids[0]]);
    click(&mut app, &ctx, c + vec2(0., -75.), Modifiers::NONE);
    assert!(app.engine().view.selection.is_empty());
    click(&mut app, &ctx, c + vec2(90., -75.), Modifiers::NONE);
    assert_eq!(app.engine().view.selection, vec![ids[1]]);
    click(&mut app, &ctx, c + vec2(0., 75.), Modifiers::COMMAND);
    assert_eq!(app.engine().view.selection, ids[1..]);
    click(&mut app, &ctx, c, Modifiers::NONE);
    assert_eq!(app.engine().view.selection, vec![ids[0]]);
    let tree = frame(&mut app, &ctx, 1100., None);
    assert!(
        tree.nodes
            .iter()
            .any(|(_, n)| n.role() == egui::accesskit::Role::ListBoxOption
                && n.is_selected() == Some(true)
                && n.label().unwrap().starts_with("Bridge"))
    );
}

#[test]
fn remove_and_trash_are_distinct_and_undo_restores_order() {
    let (mut app, list, ids) = fixture();
    let ctx = context();
    let c = centre(&app);
    let members = |app: &Desktop| {
        app.engine()
            .library()
            .summaries(View::List(list))
            .unwrap()
            .into_iter()
            .map(|i| i.id)
            .collect::<Vec<_>>()
    };
    frame(&mut app, &ctx, 1100., None);
    click(&mut app, &ctx, c + vec2(-90., -75.), Modifiers::NONE);
    frame(&mut app, &ctx, 1100., Some(Key::Delete));
    assert!(!members(&app).contains(&ids[1]));
    assert!(
        app.engine()
            .library()
            .get_item(ids[1])
            .unwrap()
            .trashed_at
            .is_none()
    );
    cmd(&mut app, &ctx, Key::Z);
    assert_eq!(members(&app), ids);
    click(&mut app, &ctx, c + vec2(90., -75.), Modifiers::NONE);
    cmd(&mut app, &ctx, Key::Delete);
    assert!(
        app.engine()
            .library()
            .get_item(ids[1])
            .unwrap()
            .trashed_at
            .is_some()
    );
    cmd(&mut app, &ctx, Key::Z);
    assert_eq!(members(&app), ids);
}

#[test]
fn tool_shortcuts_hold_space_and_escape_restore_selection_tool() {
    let (mut app, _, _) = fixture();
    let ctx = context();
    for (letter, tool) in [
        (Key::H, Tool::Pan),
        (Key::Z, Tool::Zoom),
        (Key::W, Tool::Waypoint),
        (Key::V, Tool::Select),
        (Key::M, Tool::Measure),
        (Key::R, Tool::Route),
        (Key::T, Tool::Track),
    ] {
        frame(&mut app, &ctx, 1100., Some(letter));
        assert_eq!(app.engine().view.tool, tool);
        input(
            &mut app,
            &ctx,
            vec![key(Key::Space, true, Modifiers::NONE)],
            Modifiers::NONE,
        );
        assert_eq!(app.engine().view.tool, Tool::Pan);
        input(
            &mut app,
            &ctx,
            vec![key(Key::Space, false, Modifiers::NONE)],
            Modifiers::NONE,
        );
        assert_eq!(app.engine().view.tool, tool);
    }
    frame(&mut app, &ctx, 1100., Some(Key::Escape));
    assert_eq!(app.engine().view.tool, Tool::Select);
}

#[test]
fn placing_a_waypoint_adds_it_to_the_active_list_as_one_undo_step() {
    let (mut app, list, ids) = fixture();
    let ctx = context();
    let c = centre(&app);
    frame(&mut app, &ctx, 1100., Some(Key::W));
    click(&mut app, &ctx, c + vec2(110., 10.), Modifiers::NONE);
    let id = app.engine().view.selection[0];
    assert!(!ids.contains(&id));
    assert!(
        app.engine()
            .library()
            .memberships(id)
            .unwrap()
            .iter()
            .any(|m| m.list == list)
    );
    cmd(&mut app, &ctx, Key::Z);
    assert!(app.engine().library().get_item(id).is_err());
}

#[test]
fn rename_rechecks_smart_list_without_switching_tools_while_typing() {
    let db = Library::open_in_memory().unwrap();
    let filter = library::Rule {
        all: vec![library::Clause::Text {
            contains: "Ridge".into(),
        }],
    };
    let list = db.new_list("Ridges", None, Some(filter)).unwrap().id;
    let item = Item::new(
        "Ridge",
        Geometry::Waypoint {
            at: camera().center(),
            elevation: None,
        },
        1,
    );
    db.put_item(&item).unwrap();
    let mut app = desktop(Engine::new(db, Box::new(SystemClock)).unwrap());
    app.open_view(View::List(list)).unwrap();
    let ctx = context();
    let c = centre(&app);
    frame(&mut app, &ctx, 1100., None);
    click(&mut app, &ctx, c, Modifiers::NONE);
    frame(&mut app, &ctx, 1100., Some(Key::F2));
    frame(&mut app, &ctx, 1100., None);
    cmd(&mut app, &ctx, Key::A);
    let m = Modifiers::NONE;
    input(
        &mut app,
        &ctx,
        vec![
            key(Key::T, true, m),
            Event::Text("Trail".into()),
            key(Key::T, false, m),
        ],
        m,
    );
    assert_eq!(app.engine().view.tool, Tool::Select);
    frame(&mut app, &ctx, 1100., Some(Key::Enter));
    let tree = frame(&mut app, &ctx, 1100., None);
    assert_eq!(
        app.engine().library().get_item(item.id).unwrap().name,
        "Trail"
    );
    assert!(app.engine().view.selection.is_empty());
    assert!(
        !tree
            .nodes
            .iter()
            .any(|(_, n)| n.role() == egui::accesskit::Role::ListBoxOption)
    );
    cmd(&mut app, &ctx, Key::Z);
    let tree = frame(&mut app, &ctx, 1100., None);
    assert!(
        tree.nodes
            .iter()
            .any(|(_, n)| n.role() == egui::accesskit::Role::ListBoxOption
                && n.label().unwrap().starts_with("Ridge"))
    );
}

#[test]
fn file_shortcuts_import_into_active_list_and_export_only_the_selection() {
    use std::{
        fs,
        time::{Duration, Instant},
    };
    let dir = std::env::temp_dir().join(format!("mc-ui-gpx-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let source = dir.join("summit.gpx");
    let dest = dir.join("export.gpx");
    fs::write(
        &source,
        r#"<gpx version="1.1"><wpt lat="47" lon="8"><name>Summit</name></wpt></gpx>"#,
    )
    .unwrap();
    let (mut app, list, ids) = fixture();
    let ctx = context();
    let tree = frame(&mut app, &ctx, 1100., None);
    assert!(tree.nodes.iter().any(|(_, n)| n.label() == Some("File")));
    let enter_path = |app: &mut Desktop, path: &std::path::Path| {
        let tree = frame(app, &ctx, 1100., None);
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.label() == Some("GPX file path"))
        );
        cmd(app, &ctx, Key::A);
        input(
            app,
            &ctx,
            vec![Event::Text(path.to_string_lossy().to_string())],
            Modifiers::NONE,
        );
        frame(app, &ctx, 1100., Some(Key::Enter));
    };
    cmd(&mut app, &ctx, Key::O);
    enter_path(&mut app, &source);
    let start = Instant::now();
    loop {
        frame(&mut app, &ctx, 1100., None);
        if app
            .engine()
            .library()
            .summaries(View::List(list))
            .unwrap()
            .iter()
            .any(|i| i.name == "Summit")
        {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(8), "import timed out");
        std::thread::yield_now();
    }
    let c = centre(&app);
    click(&mut app, &ctx, c, Modifiers::NONE);
    assert_eq!(app.engine().view.selection, vec![ids[0]]);
    let m = Modifiers::COMMAND | Modifiers::SHIFT;
    input(
        &mut app,
        &ctx,
        vec![key(Key::S, true, m), key(Key::S, false, m)],
        m,
    );
    enter_path(&mut app, &dest);
    let xml = fs::read_to_string(dest).unwrap();
    assert!(xml.contains("Bridge") && !xml.contains("Summit") && !xml.contains("Stream"));
    assert_eq!(app.engine().view.tool, Tool::Select);
    fs::remove_dir_all(dir).unwrap();
}
