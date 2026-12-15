#![forbid(unsafe_code)]
use eframe::egui::{self, Key, Pos2, Rect, vec2};
use geo::Coord;
use tiles::Source;
use ui::{Camera, Desktop, Layout};

fn camera() -> Camera {
    Camera::new(Coord::new(44.39, 7.55).unwrap(), 13.).unwrap()
}

#[test]
fn zoom_preserves_pointer_and_wraps_at_date_line() {
    let mut c = camera();
    let pointer = vec2(200., 120.);
    let target = c.at(pointer);
    c.zoom_at(1.4, pointer, 19);
    assert!(c.at(pointer).distance(target) < 0.001);
    let date = Camera::new(Coord::new(0., 179.99).unwrap(), 4.).unwrap();
    let tiles = date.visible(Rect::from_center_size(Pos2::ZERO, vec2(800., 500.)));
    assert!(tiles.iter().all(|(id, _)| id.valid()));
    assert!(tiles.iter().any(|(id, _)| id.x == 0));
}

fn frame(
    app: &mut Desktop,
    ctx: &egui::Context,
    width: f32,
    key: Option<Key>,
) -> egui::accesskit::TreeUpdate {
    let mut input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 800.))),
        ..Default::default()
    };
    if let Some(key) = key {
        for pressed in [true, false] {
            input.events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Default::default(),
            })
        }
    }
    ctx.run(input, |ctx| app.show(ctx))
        .platform_output
        .accesskit_update
        .unwrap()
}
fn context() -> egui::Context {
    let ctx = egui::Context::default();
    ui::install_fonts(&ctx).unwrap();
    ctx.enable_accesskit();
    ctx
}

fn reading_order(tree: &egui::accesskit::TreeUpdate) -> Vec<&egui::accesskit::Node> {
    let nodes = tree
        .nodes
        .iter()
        .map(|(id, node)| (*id, node))
        .collect::<std::collections::HashMap<_, _>>();
    let mut stack = vec![tree.tree.as_ref().unwrap().root];
    let mut result = Vec::new();
    while let Some(id) = stack.pop() {
        let node = nodes[&id];
        stack.extend(node.children().iter().rev());
        result.push(node);
    }
    result
}

fn tab_to(app: &mut Desktop, ctx: &egui::Context, label: &str) -> egui::accesskit::TreeUpdate {
    for _ in 0..50 {
        let t = frame(app, ctx, 1100., Some(Key::Tab));
        if t.nodes
            .iter()
            .any(|(i, n)| *i == t.focus && n.label() == Some(label))
        {
            return t;
        }
    }
    panic!("Tab did not reach {label}");
}

#[test]
fn named_controls_receive_keyboard_focus_in_panel_order() {
    use egui::accesskit::Role;
    let ctx = context();
    let mut app = Desktop::new(camera(), Source::local("unavailable".into()), None, None).unwrap();
    let tree = frame(&mut app, &ctx, 1100., None);
    let order = reading_order(&tree);
    let names: Vec<_> = order
        .iter()
        .filter(|n| matches!(n.role(), Role::Image | Role::Button))
        .map(|n| n.label().unwrap().to_owned())
        .collect();
    let mut seen = Vec::new();
    for _ in 0..names.len() + 3 {
        let t = frame(&mut app, &ctx, 1100., Some(Key::Tab));
        if let Some((_, n)) = t.nodes.iter().find(|(i, _)| *i == t.focus)
            && let Some(l) = n.label()
        {
            seen.push(l.to_owned());
        }
    }
    assert!(
        seen.starts_with(&names),
        "Tab order {seen:?}, tree {names:?}"
    );
    let index = |label: &str| names.iter().position(|name| name.contains(label)).unwrap();
    let expected = [
        "File",
        "Select (V)",
        "Pan (H)",
        "Zoom box (Z)",
        "Measure (M)",
        "Maps",
        "Reverse scroll direction",
        "Hide sidebar",
        "Hide elevation profile",
        "Hide inspector",
        "Collections",
        "Items",
        "Map,",
        "Zoom out",
        "Collapse Elevation",
        "Collapse Inspector",
    ];
    assert_eq!(names.first().unwrap(), expected.first().unwrap());
    assert!(expected.map(index).is_sorted(), "{names:?}");
    let last = order.iter().rfind(|n| n.label().is_some()).unwrap();
    assert_eq!(last.role(), Role::Status);
    assert!(!last.label().unwrap().contains("  "));
}

#[test]
fn panel_state_and_focus_follow_keyboard_toggles() {
    use egui::accesskit::Toggled;
    let ctx = context();
    let mut app = Desktop::new(camera(), Source::local("missing".into()), None, None).unwrap();
    frame(&mut app, &ctx, 1100., None);
    for panel in ["sidebar", "elevation profile", "inspector"] {
        let focused = tab_to(&mut app, &ctx, &format!("Hide {panel}")).focus;
        for (verb, state) in [("Show", Toggled::False), ("Hide", Toggled::True)] {
            let tree = frame(&mut app, &ctx, 1100., Some(Key::Enter));
            assert_eq!(tree.focus, focused);
            let (_, node) = tree.nodes.iter().find(|(id, _)| *id == focused).unwrap();
            assert_eq!(node.toggled(), Some(state));
            assert_eq!(node.label().unwrap(), format!("{verb} {panel}"));
        }
    }
}

#[test]
fn only_active_tool_is_selected_in_the_accessibility_tree() {
    let ctx = context();
    let mut app = Desktop::new(camera(), Source::local("missing".into()), None, None).unwrap();
    for (key, expected) in [
        (Key::H, "Pan (H)"),
        (Key::Z, "Zoom box (Z)"),
        (Key::Escape, "Select (V)"),
    ] {
        let tree = frame(&mut app, &ctx, 760., Some(key));
        let tools: Vec<_> = reading_order(&tree)
            .into_iter()
            .skip_while(|n| n.label() != Some("Select (V)"))
            .take_while(|n| n.label() != Some("Maps"))
            .filter(|n| n.role() == egui::accesskit::Role::Button)
            .collect();
        assert!(tools.iter().any(|n| n.label() == Some(expected)));
        for tool in tools {
            assert_eq!(tool.is_selected(), Some(tool.label() == Some(expected)));
        }
    }
}

#[test]
fn resize_and_keyboard_collapse_preserve_camera_and_persist() {
    let path = std::env::temp_dir().join(format!("mc-layout-{}", std::process::id()));
    let mut app = Desktop::new(
        camera(),
        Source::local("missing".into()),
        None,
        Some(path.clone()),
    )
    .unwrap();
    let ctx = context();
    frame(&mut app, &ctx, 1200., None);
    tab_to(&mut app, &ctx, "Hide sidebar");
    let before = app.layout;
    frame(&mut app, &ctx, 900., Some(Key::Enter));
    assert_ne!(before, app.layout);
    assert_eq!(Layout::load(&path), app.layout);
    frame(&mut app, &ctx, 900., Some(Key::Enter));
    assert_eq!(before, app.layout);
    assert_eq!(camera(), app.camera);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn keyboard_map_pans_and_zooms() {
    let ctx = context();
    let mut app = Desktop::new(camera(), Source::local("missing".into()), None, None).unwrap();
    frame(&mut app, &ctx, 1100., None);
    let mut focused = false;
    for _ in 0..50 {
        let tree = frame(&mut app, &ctx, 1100., Some(Key::Tab));
        if tree
            .nodes
            .iter()
            .any(|(id, node)| *id == tree.focus && node.role() == egui::accesskit::Role::Image)
        {
            focused = true;
            break;
        }
    }
    assert!(focused, "Tab must reach the map after all sidebar controls");
    frame(&mut app, &ctx, 1100., Some(Key::ArrowRight));
    assert!(app.camera.center().lon() > camera().center().lon());
    frame(&mut app, &ctx, 1100., Some(Key::Plus));
    assert!(app.camera.zoom() > camera().zoom());
}

#[test]
fn rotation_and_north_reset_preserve_centre() {
    let ctx = context();
    let mut app = Desktop::new(camera(), Source::local("unavailable".into()), None, None).unwrap();
    frame(&mut app, &ctx, 1000., None);
    let p = vec2(65., 35.);
    frame(&mut app, &ctx, 1000., Some(Key::CloseBracket));
    assert_ne!(app.camera.at(p), camera().at(p));
    assert_eq!(camera().center(), app.camera.center());
    frame(&mut app, &ctx, 1000., Some(Key::N));
    assert_eq!(camera(), app.camera);
}

#[test]
fn pointer_zoom_scroll_direction_and_pan() {
    use egui::{Event, Modifiers, MouseWheelUnit, PointerButton};
    let ctx = context();
    let mut app = Desktop::new(camera(), Source::local("missing".into()), None, None).unwrap();
    let origin = egui::pos2(480., 280.);
    let paint = |app: &mut Desktop, events| {
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100., 800.))),
                events,
                ..Default::default()
            },
            |ctx| app.show(ctx),
        );
    };
    let scroll = || Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0., 120.),
        modifiers: Modifiers::NONE,
    };
    paint(&mut app, vec![]);
    paint(&mut app, vec![Event::PointerMoved(origin)]);
    paint(&mut app, vec![scroll()]);
    assert!(app.camera.zoom() > camera().zoom());
    app.layout.reverse_scroll = true;
    paint(&mut app, vec![scroll()]);
    assert_eq!(app.camera.zoom(), camera().zoom());
    paint(&mut app, vec![Event::Zoom(1.5)]);
    assert!(app.camera.zoom() > camera().zoom());
    let start = app.camera;
    let end = origin + vec2(65., 0.);
    let click = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    paint(&mut app, vec![click(origin, true)]);
    paint(&mut app, vec![Event::PointerMoved(end)]);
    paint(&mut app, vec![click(end, false)]);
    assert!(app.camera.center().lon() < start.center().lon());
}

#[test]
fn hiding_and_reopening_each_panel_keeps_the_same_view() {
    let ctx = context();
    let mut app = Desktop::new(camera(), Source::local("unavailable".into()), None, None).unwrap();
    let view = app.camera;
    let original = app.layout;
    for panel in [ui::Panel::Sidebar, ui::Panel::Inspector, ui::Panel::Profile] {
        app.layout.toggle(panel);
        frame(&mut app, &ctx, 1000., None);
        assert_ne!(original, app.layout);
        assert_eq!(view, app.camera);
        app.layout.toggle(panel);
        frame(&mut app, &ctx, 1250., None);
        assert_eq!(original, app.layout);
        assert_eq!(view, app.camera);
    }
}

mod library_ui;

#[test]
fn web_credits_fit_on_the_map_and_do_not_cover_the_scale() {
    for source in [Source::streets(), Source::topo()] {
        let credit = source.attribution.clone();
        let ctx = context();
        let mut app = Desktop::new(camera(), source.cache_only(), None, None).unwrap();
        for size in [vec2(760., 480.), vec2(1070., 700.), vec2(1280., 800.)] {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ctx| app.show(ctx),
            );
            let bounds = |label: &str| {
                let (clip, rect) = output
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(text) if text.galley.text() == label => Some((
                            s.clip_rect,
                            Rect::from_min_size(text.pos, text.galley.size()),
                        )),
                        _ => None,
                    })
                    .unwrap();
                assert!(clip.contains_rect(rect), "{label} at {size:?} is clipped");
                rect
            };
            let attribution = bounds(&credit);
            let scale = bounds(&app.camera.scale().1);
            assert!(scale.right() < attribution.left());
            let tree = output.platform_output.accesskit_update.unwrap();
            let labels = reading_order(&tree)
                .into_iter()
                .filter_map(|n| n.label())
                .collect::<Vec<_>>();
            assert!(labels.contains(&credit.as_str()));
            assert!(labels.contains(&app.camera.scale().1.as_str()));
        }
    }
}

#[test]
fn toolbar_targets_stay_separate_when_labels_collapse() -> Result<(), Box<dyn std::error::Error>> {
    let ctx = context();
    let mut app = Desktop::new(camera(), Source::streets().cache_only(), None, None)?;
    for width in [760., 940., 1080., 1140., 1250., 1280., 1470., 1600.] {
        let tree = frame(&mut app, &ctx, width, None);
        let mut edge = 0.;
        let mut reached_end = false;
        for node in reading_order(&tree) {
            if node.role() == egui::accesskit::Role::Button {
                let bounds = node.bounds().ok_or("missing button bounds")?;
                assert!(
                    bounds.x0 >= edge && bounds.x1 <= f64::from(width),
                    "{:?} at {width}",
                    node.label()
                );
                edge = bounds.x1;
                if node.label() == Some("Hide inspector") {
                    reached_end = true;
                    break;
                }
            }
        }
        assert!(reached_end);
    }
    Ok(())
}

#[test]
fn switching_local_map_preserves_position_and_updates_credit() {
    let mut app = Desktop::new(camera(), Source::local("empty".into()), None, None).unwrap();
    let context = context();
    let mut source = Source::local("other".into());
    source.attribution = "Synthetic source".into();
    app.set_base(source).unwrap();
    let tree = frame(&mut app, &context, 900., None);
    assert!(
        reading_order(&tree)
            .iter()
            .any(|n| n.label() == Some("Synthetic source"))
    );
    assert_eq!(camera(), app.camera);
}

#[test]
fn notification_history_reopens_and_clears_from_keyboard() {
    let mut app = Desktop::new(camera(), Source::local("empty".into()), None, None).unwrap();
    let ctx = context();
    app.notify("First message".into());
    app.notify("Second message".into());
    let step = |app: &mut Desktop, key| frame(app, &ctx, 1100., key);
    step(&mut app, None);
    tab_to(&mut app, &ctx, "Notifications · 2 new");
    step(&mut app, Some(Key::Enter));
    let visible = |tree: &egui::accesskit::TreeUpdate, label: &str| {
        tree.nodes
            .iter()
            .any(|(_, n)| n.label() == Some(label) || n.value() == Some(label))
    };
    let shown = step(&mut app, None);
    assert!(visible(&shown, "Clear history"));
    assert!(visible(&shown, "First message"));
    tab_to(&mut app, &ctx, "Notifications · Close panel");
    step(&mut app, Some(Key::Enter));
    assert!(!visible(&step(&mut app, None), "Clear history"));
    app.show_notifications();
    assert!(visible(&step(&mut app, None), "Second message"));
    tab_to(&mut app, &ctx, "Clear history");
    step(&mut app, Some(Key::Enter));
    assert!(visible(&step(&mut app, None), "No messages yet"));
}

#[test]
fn import_dialog_explains_mapped_fields_and_remaining_limits_before_import() {
    let mut app = Desktop::new(camera(), Source::local("empty".into()), None, None).unwrap();
    let ctx = context();
    // Avoid auto-discovery of any installed library on macOS and Windows.
    let source = tempfile::tempdir().unwrap();
    app.preview_migration(source.path().to_owned());
    frame(&mut app, &ctx, 1100., None);
    let tree = frame(&mut app, &ctx, 1100., None);
    let text = reading_order(&tree)
        .into_iter()
        .flat_map(|node| [node.label(), node.value()])
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(text.contains("matches known waypoint symbols, route activities and track colours"));
    assert!(text.contains("custom icons") && text.contains("routing settings"));
}

#[test]
fn opt_in_review_and_import_through_the_desktop() {
    let Some(path) = std::env::var_os("MAPCRAFT_LEGACY_LIBRARY") else {
        eprintln!("Skipping local desktop migration without MAPCRAFT_LEGACY_LIBRARY");
        return;
    };
    let mut app = Desktop::new(camera(), Source::local("empty".into()), None, None).unwrap();
    let ctx = context();
    let start = std::time::Instant::now();
    for confirm in [false, true] {
        app.preview_migration(path.clone().into());
        loop {
            let tree = frame(&mut app, &ctx, 1100., None);
            if tree
                .nodes
                .iter()
                .any(|(_, n)| n.label() == Some("Keep list structure"))
            {
                break;
            }
            assert!(
                start.elapsed() < std::time::Duration::from_secs(60),
                "Preview not available"
            );
            std::thread::yield_now();
        }
        assert!(!app.engine().can_undo());
        tab_to(
            &mut app,
            &ctx,
            if confirm { "Import library" } else { "Cancel" },
        );
        frame(&mut app, &ctx, 1100., Some(Key::Enter));
        frame(&mut app, &ctx, 1100., None);
    }
    while !app.engine().can_undo() {
        frame(&mut app, &ctx, 1100., None);
        assert!(
            start.elapsed() < std::time::Duration::from_secs(60),
            "Import did not complete"
        );
    }
    assert!(
        !app.engine()
            .library()
            .summaries(library::View::All)
            .unwrap()
            .is_empty()
    );
}

mod collections_split;

#[test]
fn long_map_credits_show_one_line_until_hovered_or_clicked() {
    let credit = "Map data from the contributors of a test project, licensed openly. ".repeat(8);
    let mut source = Source::local("long-credit".into());
    source.attribution = credit.trim().into();
    let mut app = Desktop::new(camera(), Source::local("empty".into()), None, None).unwrap();
    app.set_base(source).unwrap();
    let ctx = context();
    let size = vec2(1070., 700.);
    let mut run = |events: Vec<egui::Event>| {
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                events,
                ..Default::default()
            },
            |ctx| app.show(ctx),
        );
        output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(text) if text.galley.text() == credit.trim() => Some((
                    text.galley.rows.len(),
                    Rect::from_min_size(text.pos, text.galley.size()),
                )),
                _ => None,
            })
            .unwrap()
    };
    let (rows, collapsed) = run(vec![]);
    assert_eq!(rows, 1, "collapsed credit is one line");
    let away = Pos2::new(size.x / 2., size.y / 2.);
    let on = collapsed.center();
    let at = |pos| vec![egui::Event::PointerMoved(pos)];

    // Hover opens it and leaving closes it again.
    run(at(on));
    let (rows, expanded) = run(at(on));
    assert!(rows > 1, "hover shows the whole credit");
    assert!(expanded.height() > collapsed.height());
    run(at(away));
    assert_eq!(run(at(away)).0, 1, "leaving collapses it");

    // A click keeps it open after the pointer leaves; a second click closes it.
    let click = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    run(at(on));
    run(vec![click(on, true)]);
    run(vec![click(on, false)]);
    run(at(away));
    assert!(run(at(away)).0 > 1, "a click pins it open");
    let (_, open) = run(vec![]);
    let inside = open.center();
    run(at(inside));
    run(vec![click(inside, true)]);
    run(vec![click(inside, false)]);
    run(at(away));
    assert_eq!(run(at(away)).0, 1, "a second click closes it");
}
