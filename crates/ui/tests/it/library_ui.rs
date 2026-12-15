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

fn wait_settled(app: &mut Desktop, ctx: &egui::Context) -> egui::accesskit::TreeUpdate {
    let start = std::time::Instant::now();
    loop {
        let tree = frame(app, ctx, 1100., None);
        if app.settled() {
            return tree;
        }
        assert!(
            start.elapsed() < std::time::Duration::from_secs(8),
            "desktop did not settle"
        );
        std::thread::yield_now();
    }
}

fn drag(app: &mut Desktop, ctx: &egui::Context, from: Pos2, to: Pos2) {
    let pointer = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    for event in [
        Event::PointerMoved(from),
        pointer(from, true),
        Event::PointerMoved(to),
        pointer(to, false),
    ] {
        input(app, ctx, vec![event], Modifiers::NONE);
    }
}

#[test]
fn route_follows_bends_during_drawing_and_after_reopening() -> Result<(), Box<dyn std::error::Error>>
{
    let root = std::env::temp_dir().join(format!("mc-ui-route-{}", std::process::id()));
    std::fs::create_dir(&root)?;
    let path = root.join("walks.mapcraft");
    let graph = root.join("trails.graph");
    let at = |x, y| camera().at(vec2(x, y));
    let a = at(-140., 0.);
    let bend = at(0., -80.);
    let b = at(140., 0.);
    let alternate = at(0., 120.);
    let turn = at(-90., -54.);
    let way = |id, nodes| osm::Way {
        id,
        nodes,
        tags: [("highway".into(), "path".into())].into(),
    };
    route::Graph::build(&osm::Extract {
        nodes: [(1, a), (2, bend), (3, b), (4, alternate), (5, turn)].into(),
        ways: vec![way(1, vec![1, 5, 2, 3]), way(2, vec![1, 4, 3])],
        ..Default::default()
    })
    .save(std::fs::File::create(&graph)?)?;
    let open = || Engine::new(Library::open(&path)?, Box::new(SystemClock));
    let mut app = desktop(open()?);
    app.load_graph(&graph)?;
    let ctx = context();
    let c = centre(&app);
    let cursor = |p| c + camera().offset(p);
    frame(&mut app, &ctx, 1100., Some(Key::R));
    click(&mut app, &ctx, cursor(a), Modifiers::NONE);
    click(&mut app, &ctx, cursor(b), Modifiers::NONE);
    let tree = wait_settled(&mut app, &ctx);
    assert!(tree.nodes.iter().any(|(_, n)| {
        n.label()
            .is_some_and(|s| s.contains("Tobler") && s.contains("no elevation"))
    }));
    // The bend lies far from the chord. Picking it can only succeed on the full trail.
    drag(&mut app, &ctx, cursor(bend), cursor(alternate));
    let tree = wait_settled(&mut app, &ctx);
    assert!(
        tree.nodes
            .iter()
            .any(|(_, n)| n.label().is_some_and(|s| s.contains("3 points")))
    );
    drag(&mut app, &ctx, cursor(alternate), cursor(bend));
    wait_settled(&mut app, &ctx);
    frame(&mut app, &ctx, 1100., Some(Key::Enter));
    let id = *app
        .engine()
        .view
        .selection
        .first()
        .ok_or("no saved route")?;
    let Geometry::Route { points, path: line } = app.engine().library().get_item(id)?.geometry
    else {
        return Err("wrong item".into());
    };
    assert!(
        matches!(points.as_slice(), [_, shape, _] if shape.shaping && shape.at.distance(bend) < 0.1)
    );
    assert!(line.iter().any(|p| p.distance(bend) < 0.1));
    assert!(line.len() > points.len() && line.iter().any(|p| p.distance(turn) < 0.1));
    assert!(line.iter().all(|p| p.distance(alternate) > 1.));
    drop(app);
    let mut reopened = desktop(open()?);
    let ctx = context();
    frame(&mut reopened, &ctx, 1100., None);
    click(&mut reopened, &ctx, cursor(turn), Modifiers::NONE);
    assert_eq!(reopened.engine().view.selection, vec![id]);
    click(&mut reopened, &ctx, c, Modifiers::NONE);
    assert!(reopened.engine().view.selection.is_empty());
    drop(reopened);
    std::fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn missing_graph_requires_explicit_straight_and_backspace_protects_selection()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut app, list, ids) = fixture();
    let ctx = context();
    let c = centre(&app);
    frame(&mut app, &ctx, 1100., None);
    click(&mut app, &ctx, c, Modifiers::NONE);
    frame(&mut app, &ctx, 1100., Some(Key::R));
    frame(&mut app, &ctx, 1100., Some(Key::A));
    click(&mut app, &ctx, c + vec2(80., 0.), Modifiers::NONE);
    frame(&mut app, &ctx, 1100., Some(Key::Enter));
    let tree = wait_settled(&mut app, &ctx);
    assert!(tree.nodes.iter().any(|(_, n)| {
        n.label()
            .is_some_and(|s| s.contains("Leg 1 failed") && s.contains("--graph"))
    }));
    assert_eq!(
        app.engine().library().summaries(View::List(list))?.len(),
        ids.len()
    );
    frame(&mut app, &ctx, 1100., Some(Key::Backspace));
    wait_settled(&mut app, &ctx);
    assert_eq!(
        app.engine().library().summaries(View::List(list))?.len(),
        ids.len()
    );
    click(&mut app, &ctx, c + vec2(100., 0.), Modifiers::ALT);
    frame(&mut app, &ctx, 1100., Some(Key::Enter));
    wait_settled(&mut app, &ctx);
    let id = *app.engine().view.selection.first().ok_or("no route")?;
    let Geometry::Route { points, path } = app.engine().library().get_item(id)?.geometry else {
        return Err("wrong item".into());
    };
    assert_eq!(path, points.iter().map(|p| p.at).collect::<Vec<_>>());
    assert_eq!(path.len(), 2);
    cmd(&mut app, &ctx, Key::Z);
    assert!(app.engine().library().get_item(id).is_err());
    Ok(())
}

#[test]
fn route_double_click_finishes_without_zooming_or_duplicating_destination()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut app, _, _) = fixture();
    let ctx = context();
    let camera = app.camera;
    let end = centre(&app) + vec2(120., 10.);
    frame(&mut app, &ctx, 1100., Some(Key::R));
    frame(&mut app, &ctx, 1100., Some(Key::A));
    click(&mut app, &ctx, end, Modifiers::ALT);
    click(&mut app, &ctx, end, Modifiers::ALT);
    wait_settled(&mut app, &ctx);
    assert_eq!(app.camera, camera);
    assert_eq!(app.engine().view.tool, Tool::Select);
    let id = *app.engine().view.selection.first().ok_or("no route")?;
    let item = app.engine().library().get_item(id)?;
    assert_eq!(item.activity.as_deref(), Some("Hiking"));
    assert!(item.notes.contains("straight"));
    assert!(
        matches!(item.geometry, Geometry::Route{points,path} if points.len() == 2 && path.len() == 2)
    );
    Ok(())
}

#[test]
fn keep_straight_resolves_only_the_displayed_failure() -> Result<(), Box<dyn std::error::Error>> {
    let (mut app, _, _) = fixture();
    let ctx = context();
    let c = centre(&app);
    frame(&mut app, &ctx, 1100., Some(Key::R));
    for x in [-120., 0., 120.] {
        click(&mut app, &ctx, c + vec2(x, 20.), Modifiers::NONE);
    }
    for i in [1, 2] {
        let tree = wait_settled(&mut app, &ctx);
        let reason = format!("Leg {i} failed");
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.label().is_some_and(|s| s.contains(&reason)))
        );
        let action = tree
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some("Keep this failed leg straight"))
            .and_then(|(_, n)| n.bounds())
            .ok_or("missing keep straight action")?;
        click(
            &mut app,
            &ctx,
            pos2(
                (action.x0 + action.x1) as f32 * 0.5,
                (action.y0 + action.y1) as f32 * 0.5,
            ),
            Modifiers::NONE,
        );
    }
    let tree = wait_settled(&mut app, &ctx);
    assert!(
        tree.nodes
            .iter()
            .any(|(_, n)| n.label() == Some("Finish route"))
    );
    frame(&mut app, &ctx, 1100., Some(Key::Enter));
    let id = *app.engine().view.selection.first().ok_or("no route")?;
    assert!(
        matches!(app.engine().library().get_item(id)?.geometry,Geometry::Route{path,..} if path.len()==3)
    );
    Ok(())
}

#[test]
fn inspector_moves_a_waypoint_and_undo_restores_the_original_map_hit()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut app, _, ids) = fixture();
    let ctx = context();
    let c = centre(&app);
    let id = *ids.first().ok_or("no waypoint")?;
    let original = app.engine().library().get_item(id)?;
    let control = |app: &mut Desktop, label: &str| -> Result<Pos2, String> {
        let tree = frame(app, &ctx, 1100., None);
        let b = tree
            .nodes
            .iter()
            .find(|(_, n)| {
                n.label() == Some(label)
                    && matches!(
                        n.role(),
                        egui::accesskit::Role::TextInput | egui::accesskit::Role::Button
                    )
            })
            .and_then(|(_, n)| n.bounds())
            .ok_or_else(|| format!("no {label} control"))?;
        Ok(pos2((b.x0 + b.x1) as f32 / 2., (b.y0 + b.y1) as f32 / 2.))
    };
    frame(&mut app, &ctx, 1100., None);
    click(&mut app, &ctx, c, Modifiers::NONE);
    let longitude = control(&mut app, "Longitude")?;
    click(&mut app, &ctx, longitude, Modifiers::NONE);
    cmd(&mut app, &ctx, Key::A);
    let moved = app.camera.at(vec2(90., 0.));
    input(
        &mut app,
        &ctx,
        vec![Event::Text(moved.lon().to_string())],
        Modifiers::NONE,
    );
    let save = control(&mut app, "Save")?;
    click(&mut app, &ctx, save, Modifiers::NONE);
    let edited = app.engine().library().get_item(id)?;
    assert_ne!(original.geometry, edited.geometry);
    click(&mut app, &ctx, c, Modifiers::NONE);
    assert!(app.engine().view.selection.is_empty());
    click(&mut app, &ctx, c + vec2(90., 0.), Modifiers::NONE);
    assert_eq!(app.engine().view.selection, vec![id]);
    cmd(&mut app, &ctx, Key::Z);
    assert_eq!(app.engine().library().get_item(id)?, original);
    click(&mut app, &ctx, c, Modifiers::NONE);
    assert_eq!(app.engine().view.selection, vec![id]);
    Ok(())
}

#[test]
fn profile_links_the_map_keyboard_and_undoable_range_copy() -> Result<(), Box<dyn std::error::Error>>
{
    let mut engine = Engine::new(Library::open_in_memory()?, Box::new(SystemClock))?;
    let segment = |dy, start| Segment {
        points: [-100., 0., 100.]
            .into_iter()
            .map(|x| camera().at(vec2(x, dy)))
            .collect(),
        elevation: vec![Some(400.), Some(460.), Some(445.)],
        times: vec![start, start + 10_000, start + 30_000],
    };
    let item = Item::new(
        "Hills",
        Geometry::Track {
            segments: vec![segment(-50., 0), segment(50., 60_000)],
        },
        0,
    );
    let id = item.id;
    engine.execute(Box::new(PutItems {
        items: vec![item],
        list: None,
        provenance: vec![],
    }))?;
    let mut app = desktop(engine);
    let ctx = context();
    let c = centre(&app);
    let m = Modifiers::NONE;
    frame(&mut app, &ctx, 1100., None);
    click(&mut app, &ctx, c - vec2(0., 50.), m);
    wait_settled(&mut app, &ctx);
    let tree = input(
        &mut app,
        &ctx,
        vec![Event::PointerMoved(c + vec2(0., 50.))],
        m,
    );
    assert_eq!(app.profile_range(), Some((id, 4, 4)));
    let chart = tree
        .nodes
        .iter()
        .find(|(_, n)| n.role() == egui::accesskit::Role::Slider)
        .and_then(|(_, n)| n.bounds())
        .ok_or("missing chart")?;
    let x = |fraction: f64| {
        pos2(
            (chart.x0 + (chart.x1 - chart.x0) * fraction) as f32,
            ((chart.y0 + chart.y1) * 0.5) as f32,
        )
    };
    input(&mut app, &ctx, vec![Event::PointerMoved(x(0.25))], m);
    assert_eq!(app.profile_range(), Some((id, 1, 1)));
    click(&mut app, &ctx, x(0.25), m);
    let shift = Modifiers::SHIFT;
    input(
        &mut app,
        &ctx,
        vec![
            key(Key::ArrowRight, true, shift),
            key(Key::ArrowRight, false, shift),
        ],
        shift,
    );
    assert_eq!(app.profile_range(), Some((id, 1, 2)));
    drag(&mut app, &ctx, x(0.25), x(0.75));
    let tree = frame(&mut app, &ctx, 1100., None);
    assert_eq!(app.profile_range(), Some((id, 1, 4)));
    let copy = tree
        .nodes
        .iter()
        .find(|(_, n)| n.label() == Some("New track from profile range"))
        .and_then(|(_, n)| n.bounds())
        .ok_or("missing range action")?;
    click(
        &mut app,
        &ctx,
        pos2(
            (copy.x0 + copy.x1) as f32 * 0.5,
            (copy.y0 + copy.y1) as f32 * 0.5,
        ),
        m,
    );
    let new_id = *app.engine().view.selection.first().ok_or("no range copy")?;
    assert_ne!(id, new_id);
    let Geometry::Track { segments } = app.engine().library().get_item(new_id)?.geometry else {
        return Err("wrong copy type".into());
    };
    assert!(
        matches!(segments.as_slice(), [a,b] if a.times==[10_000,30_000] && b.times==[60_000,70_000])
    );
    cmd(&mut app, &ctx, Key::Z);
    assert!(app.engine().library().get_item(new_id).is_err());
    assert!(app.engine().library().get_item(id).is_ok());
    Ok(())
}

#[test]
fn keyboard_track_tools_reverse_the_selected_track_and_support_undo() {
    let (mut app, _, ids) = fixture();
    let ctx = context();
    let c = centre(&app);
    frame(&mut app, &ctx, 1100., None);
    click(&mut app, &ctx, c + vec2(-90., -75.), Modifiers::NONE);
    let id = ids[1];
    let geometry = |app: &Desktop| app.engine().library().get_item(id).unwrap().geometry;
    let original = geometry(&app);
    let m = Modifiers::SHIFT;
    input(
        &mut app,
        &ctx,
        vec![key(Key::F10, true, m), key(Key::F10, false, m)],
        m,
    );
    let tree = frame(&mut app, &ctx, 1100., None);
    let button = tree
        .nodes
        .iter()
        .find(|(_, n)| n.label() == Some("Reverse track"))
        .unwrap()
        .1
        .bounds()
        .unwrap();
    click(
        &mut app,
        &ctx,
        pos2(
            ((button.x0 + button.x1) / 2.) as f32,
            ((button.y0 + button.y1) / 2.) as f32,
        ),
        Modifiers::NONE,
    );
    assert_ne!(geometry(&app), original);
    cmd(&mut app, &ctx, Key::Z);
    assert_eq!(geometry(&app), original);
}

#[test]
fn find_selects_an_offscreen_item_by_its_notes_and_jumps_to_coordinates()
-> Result<(), Box<dyn std::error::Error>> {
    let mut engine = Engine::new(Library::open_in_memory()?, Box::new(SystemClock))?;
    let at = Coord::new(47., 8.).ok_or("coordinate")?;
    let mut item = Item::new(
        "Marker",
        Geometry::Waypoint {
            at,
            elevation: None,
        },
        1,
    );
    item.notes = "Orchard above the river".into();
    engine.library().put_item(&item)?;
    engine.run("library.new_list", json!({"name":"Empty"}))?;
    let list = engine.library().lists()?.first().ok_or("list")?.id;
    let mut app = desktop(engine);
    app.open_view(View::List(list))?;
    let ctx = context();
    frame(&mut app, &ctx, 1100., None);
    cmd(&mut app, &ctx, Key::F);
    let tree = input(
        &mut app,
        &ctx,
        vec![Event::Text("ORCHARD".into())],
        Modifiers::NONE,
    );
    assert!(
        tree.nodes
            .iter()
            .any(|(_, n)| n.label().is_some_and(|s| s.contains("Marker · waypoint")))
    );
    frame(&mut app, &ctx, 1100., Some(Key::Enter));
    assert_eq!(app.engine().view.selection, [item.id]);
    assert!(app.camera.center().distance(at) < 1.);
    cmd(&mut app, &ctx, Key::L);
    input(
        &mut app,
        &ctx,
        vec![Event::Text("44°30′N, 7°15′E".into())],
        Modifiers::NONE,
    );
    frame(&mut app, &ctx, 1100., Some(Key::Enter));
    assert!(
        app.camera
            .center()
            .distance(Coord::new(44.5, 7.25).ok_or("coordinate")?)
            < 1.
    );
    Ok(())
}

#[test]
fn palette_search_is_fuzzy_and_escape_preserves_selection() -> Result<(), Box<dyn std::error::Error>>
{
    let (mut app, _, ids) = fixture();
    let ctx = context();
    frame(&mut app, &ctx, 1100., None);
    let p = centre(&app);
    click(&mut app, &ctx, p, Modifiers::NONE);
    cmd(&mut app, &ctx, Key::K);
    let catalogue = frame(&mut app, &ctx, 1100., None);
    for command in app.engine().registry().catalogue() {
        assert!(
            catalogue
                .nodes
                .iter()
                .any(|(_, n)| n.label().is_some_and(|s| s.starts_with(&command.id))),
            "missing {}",
            command.id
        );
    }
    input(
        &mut app,
        &ctx,
        vec![Event::Text("tlmsr".into())],
        Modifiers::NONE,
    );
    frame(&mut app, &ctx, 1100., Some(Key::Enter));
    assert_eq!(app.engine().view.tool, Tool::Measure);
    cmd(&mut app, &ctx, Key::F);
    frame(&mut app, &ctx, 1100., Some(Key::Escape));
    assert_eq!(app.engine().view.selection.first(), ids.first());
    assert_eq!(app.engine().view.tool, Tool::Measure);
    Ok(())
}

#[test]
fn mounted_device_picker_imports_the_selected_file_and_allows_undo()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut app, _, _) = fixture();
    let ctx = context();
    let root = std::env::temp_dir().join(format!("mapcraft-fake-volume-{}", std::process::id()));
    std::fs::create_dir(&root)?;
    let mounted = root.join("Trail GPS");
    let gpx = mounted.join("GPX");
    std::fs::create_dir_all(&gpx)?;
    std::fs::write(gpx.join("walk.gpx"),br#"<gpx version="1.1" creator="MapCraft" xmlns="http://www.topografix.com/GPX/1/1"><wpt lat="44" lon="7"><name>Spring</name></wpt></gpx>"#)?;
    app.set_device_folder(&mounted)?;
    for label in ["Devices · Trail GPS", "walk.gpx", "Import GPX"] {
        frame(&mut app, &ctx, 1100., None);
        let tree = frame(&mut app, &ctx, 1100., None);
        let rect = tree
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some(label))
            .and_then(|(_, n)| n.bounds())
            .ok_or_else(|| format!("Missing {label}"))?;
        let pos = pos2(
            ((rect.x0 + rect.x1) / 2.) as f32,
            ((rect.y0 + rect.y1) / 2.) as f32,
        );
        click(&mut app, &ctx, pos, Modifiers::NONE);
    }
    let list = app
        .engine()
        .library()
        .lists()?
        .into_iter()
        .find(|l| l.name == "From device")
        .ok_or("Missing device list")?;
    let items = app.engine().library().summaries(View::List(list.id))?;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "Spring");
    cmd(&mut app, &ctx, Key::Z);
    assert!(app.engine().library().list(list.id).is_err());
    assert!(gpx.join("walk.gpx").exists());
    std::fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn hiding_tracks_removes_their_grade_overlay() -> Result<(), Box<dyn std::error::Error>> {
    let mut engine = Engine::new(Library::open_in_memory()?, Box::new(SystemClock))?;
    let item = Item::new(
        "Slope",
        Geometry::Track {
            segments: vec![Segment {
                points: vec![camera().center(), camera().at(vec2(70., 0.))],
                elevation: vec![Some(120.), Some(420.)],
                times: vec![],
            }],
        },
        0,
    );
    engine.execute(Box::new(PutItems {
        items: vec![item],
        list: None,
        provenance: vec![],
    }))?;
    let mut app = desktop(engine);
    let ctx = context();
    let control = |app: &mut Desktop, name: &str| -> Result<Pos2, Box<dyn std::error::Error>> {
        let tree = frame(app, &ctx, 1100., None);
        let b = tree
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some(name))
            .and_then(|(_, n)| n.bounds())
            .ok_or_else(|| format!("{name} unavailable"))?;
        Ok(pos2((b.x0 + b.x1) as f32 * 0.5, (b.y0 + b.y1) as f32 * 0.5))
    };
    let layers = control(&mut app, "Data layers")?;
    click(&mut app, &ctx, layers, Modifiers::NONE);
    frame(&mut app, &ctx, 1100., None);
    for name in ["Hillshade", "Contours", "WGS84 grid", "Steep sections"] {
        control(&mut app, name)?;
    }
    let steep = control(&mut app, "Steep sections")?;
    click(&mut app, &ctx, steep, Modifiers::NONE);
    let tree = wait_settled(&mut app, &ctx);
    assert!(
        tree.nodes
            .iter()
            .any(|(_, n)| n.label().is_some_and(|s| s.contains("Steep ≥")))
    );
    let tracks = control(&mut app, "Tracks")?;
    click(&mut app, &ctx, tracks, Modifiers::NONE);
    let tree = wait_settled(&mut app, &ctx);
    assert!(tree.nodes.iter().any(|(_, n)| {
        n.label()
            .is_some_and(|s| s.contains("No visible line heights"))
    }));
    Ok(())
}
#[test]
fn palette_opens_the_route_planner_without_switching_tools() {
    let (mut app, _, _) = fixture();
    let ctx = context();
    frame(&mut app, &ctx, 1100., None);
    let initial = app.engine().view.tool;
    cmd(&mut app, &ctx, Key::K);
    frame(&mut app, &ctx, 1100., None);
    input(
        &mut app,
        &ctx,
        vec![Event::Text("route.plan".into())],
        Modifiers::NONE,
    );
    frame(&mut app, &ctx, 1100., Some(Key::Enter));
    let tree = frame(&mut app, &ctx, 1100., None);
    assert!(
        tree.nodes
            .iter()
            .any(|(_, n)| n.label() == Some("Graph or .osm.pbf path"))
    );
    frame(&mut app, &ctx, 1100., Some(Key::Escape));
    assert_eq!(app.engine().view.tool, initial);
}
