//! Render the same egui frame offscreen, without opening a native window.
use super::Result;
use eframe::{
    egui,
    egui_wgpu::{Renderer, ScreenDescriptor},
};
use std::{
    fs,
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};
use ui::{Desktop, install_fonts};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 800;
const STRIDE: u32 = WIDTH * 4; // Aligned to the WebGPU 256-byte row boundary.

pub fn save(mut app: Desktop, path: &Path, dark: bool) -> Result<()> {
    let ctx = egui::Context::default();
    install_fonts(&ctx)?;
    ctx.enable_accesskit();
    ctx.set_theme(if dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });
    let adapter = pollster::block_on(
        wgpu::Instance::default().request_adapter(&wgpu::RequestAdapterOptions::default()),
    )?;
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))?;
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let mut renderer = Renderer::new(&device, format, None, 1, false);
    let start = Instant::now();
    // Optional input replay for deterministic desktop reviews.
    let import_dialog = std::env::var_os("MAPCRAFT_SNAPSHOT_GPX_IMPORT").is_some();
    let route = std::env::var_os("MAPCRAFT_SNAPSHOT_ROUTE").is_some();
    let transfer = std::env::var_os("MAPCRAFT_SNAPSHOT_SEND").is_some();
    let track_tools = std::env::var_os("MAPCRAFT_SNAPSHOT_TRACK_TOOLS").is_some();
    let profile = std::env::var_os("MAPCRAFT_SNAPSHOT_PROFILE").is_some();
    let notifications = std::env::var_os("MAPCRAFT_SNAPSHOT_NOTICES").is_some();
    if std::env::var_os("MAPCRAFT_SNAPSHOT_TERRAIN").is_some() {
        app.terrain_layers = ui::TerrainLayers {
            hillshade: true,
            contours: true,
            grid: true,
            steep: Some(12),
        };
    }
    let waypoint = std::env::var_os("MAPCRAFT_SNAPSHOT_INSPECTOR").is_some();
    let planner = std::env::var_os("MAPCRAFT_SNAPSHOT_PLANNER").is_some();
    if planner {
        app.open_planner();
    }
    let find = std::env::var("MAPCRAFT_SNAPSHOT_FIND").ok();
    if notifications {
        app.notify("Imported 2 waypoints, 1 route and 1 track.".into());
        app.notify("Exported 2 waypoints to GPX.".into());
        app.show_notifications();
    }
    let mut frames = 0;
    let frame = loop {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(WIDTH as f32, HEIGHT as f32),
            )),
            time: Some(start.elapsed().as_secs_f64()),
            ..Default::default()
        };
        if (import_dialog || route || find.is_some()) && frames == 1 {
            if import_dialog || find.is_some() {
                input.modifiers = egui::Modifiers::COMMAND;
            }
            for pressed in [true, false] {
                input.events.push(egui::Event::Key {
                    key: match find.as_deref() {
                        Some("palette") => egui::Key::K,
                        Some(_) => egui::Key::F,
                        None if route => egui::Key::R,
                        None => egui::Key::O,
                    },
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: input.modifiers,
                });
            }
        }
        if let Some(mode) = &find
            && frames == 3
        {
            let query = if mode == "palette" { "tool" } else { "spring" };
            input.events.push(egui::Event::Text(query.to_owned()));
        }
        if waypoint && (1..=3).contains(&frames) {
            let pos = egui::pos2(706., 292.);
            input.events.push(egui::Event::PointerMoved(pos));
            if frames > 1 {
                input.events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: frames == 2,
                    modifiers: input.modifiers,
                });
            }
        }
        if route && (2..8).contains(&frames) {
            let pos = if frames < 5 {
                egui::pos2(380., 480.)
            } else {
                egui::pos2(900., 200.)
            };
            input.events.push(egui::Event::PointerMoved(pos));
            if !matches!(frames, 2 | 5) {
                input.events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: matches!(frames, 3 | 6),
                    modifiers: input.modifiers,
                });
            }
        }
        if profile && (1..=7).contains(&frames) {
            let pos = match frames {
                1..=3 => egui::pos2(484., 237.),
                4..=5 => egui::pos2(426., 695.),
                _ => egui::pos2(893., 695.),
            };
            input.events.push(egui::Event::PointerMoved(pos));
            if matches!(frames, 2 | 3 | 5 | 7) {
                input.events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: matches!(frames, 2 | 5),
                    modifiers: input.modifiers,
                });
            }
        }
        if (track_tools || transfer) && (1..=3).contains(&frames) {
            let pos = egui::pos2(90., 600.);
            input.events.push(egui::Event::PointerMoved(pos));
            if frames > 1 {
                input.events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: frames == 2,
                    modifiers: input.modifiers,
                });
            }
        }
        if (track_tools || transfer) && frames == 4 {
            input.modifiers = egui::Modifiers::SHIFT;
            if transfer {
                input.modifiers |= egui::Modifiers::COMMAND;
            }
            for pressed in [true, false] {
                input.events.push(egui::Event::Key {
                    key: if transfer {
                        egui::Key::E
                    } else {
                        egui::Key::F10
                    },
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: input.modifiers,
                });
            }
        }
        let output = ctx.run(input, |ctx| app.show(ctx));
        if !profile || frames != 4 || app.settled() {
            frames += 1;
        }
        for (id, delta) in &output.textures_delta.set {
            renderer.update_texture(&device, &queue, *id, delta)
        }
        if app.settled()
            && (!planner || frames >= 5)
            && (!waypoint || frames >= 6)
            && (find.is_none() || frames >= 8)
            && (!import_dialog || frames >= 5)
            && (!route || frames >= 9)
            && (!profile || frames >= 10)
            && (!(track_tools || transfer) || frames >= 10)
            && (!notifications || frames >= 5)
        {
            break output;
        }
        if start.elapsed() > Duration::from_secs(90) {
            return Err("map did not settle".into());
        }
        std::thread::sleep(Duration::from_millis(12));
    };
    let tree = frame
        .platform_output
        .accesskit_update
        .ok_or("missing accessibility tree")?;
    let mut report = String::new();
    let root = tree.tree.ok_or("no accessibility root")?.root;
    let mut nodes: std::collections::HashMap<_, _> = tree.nodes.into_iter().collect();
    let mut stack = vec![(root, 0)];
    while let Some((id, depth)) = stack.pop() {
        let node = nodes.remove(&id).ok_or("incomplete accessibility tree")?;
        for child in node.children().iter().rev() {
            stack.push((*child, depth + 1))
        }

        if let Some(label) = node.label() {
            let indent = "  ".repeat(depth);
            report.push_str(&format!("{indent}{:?}  {label}", node.role()));
            if let Some(selected) = node.is_selected() {
                report.push_str(&format!(" [selected={selected}]"));
            }
            if let Some(toggled) = node.toggled() {
                report.push_str(&format!(" [toggled={toggled:?}]"));
            }
            if let Some(expanded) = node.is_expanded() {
                report.push_str(&format!(" [expanded={expanded}]"));
            }
            report.push('\n');
        } else if matches!(
            node.role(),
            egui::accesskit::Role::Button | egui::accesskit::Role::Image
        ) {
            return Err("unlabelled control".into());
        }
    }
    let jobs = ctx.tessellate(frame.shapes, frame.pixels_per_point);
    let screen = ScreenDescriptor {
        size_in_pixels: [WIDTH, HEIGHT],
        pixels_per_point: frame.pixels_per_point,
    };
    let size = wgpu::Extent3d {
        width: WIDTH,
        height: HEIGHT,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Map snapshot"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let mut encoder = device.create_command_encoder(&Default::default());
    let buffers = renderer.update_buffers(&device, &queue, &mut encoder, &jobs, &screen);
    {
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            })
            .forget_lifetime();
        renderer.render(&mut pass, &jobs, &screen);
    }
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(STRIDE) * u64::from(HEIGHT),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(STRIDE),
                rows_per_image: Some(HEIGHT),
            },
        },
        size,
    );
    queue.submit(buffers.into_iter().chain([encoder.finish()]));
    let slice = readback.slice(..);
    let (tx, rx) = mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    device
        .poll(wgpu::PollType::Wait)
        .map_err(|_| "readback failed")?;
    rx.recv_timeout(Duration::from_secs(10))??;
    image::save_buffer_with_format(
        path,
        &slice.get_mapped_range(),
        WIDTH,
        HEIGHT,
        image::ColorType::Rgba8,
        image::ImageFormat::Png,
    )?;
    fs::write(path.with_extension("accesskit.txt"), report)?;
    if !app.has_map() {
        return Err("no visible tiles could be loaded".into());
    }
    Ok(())
}
