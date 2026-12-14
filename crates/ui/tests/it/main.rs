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

#[test]
fn named_controls_receive_keyboard_focus_in_panel_order() {
    let ctx = context();
    let mut app = Desktop::new(camera(), Source::local("unavailable".into()), None, None).unwrap();
    let tree = frame(&mut app, &ctx, 1100., None);
    let names: Vec<_> = tree
        .nodes
        .iter()
        .filter(|(_, n)| {
            matches!(
                n.role(),
                egui::accesskit::Role::Image | egui::accesskit::Role::Button
            )
        })
        .map(|(_, n)| n.label().unwrap().to_owned())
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
    for name in names {
        assert!(seen.contains(&name), "missing {name} in {seen:?}")
    }
    let index = |label: &str| seen.iter().position(|name| name.contains(label)).unwrap();
    assert!(
        index("Collections") < index("Map,")
            && index("Map,") < index("Collapse Elevation")
            && index("Collapse Elevation") < index("Collapse Inspector"),
        "{seen:?}"
    );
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
    frame(&mut app, &ctx, 1200., Some(Key::Tab));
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
