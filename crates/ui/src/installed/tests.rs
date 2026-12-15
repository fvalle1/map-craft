use super::*;
use egui::{Context, Pos2, Rect, vec2};
use geo::Coord;
use std::time::Instant;

use crate::map_fixture as fixture;

fn desktop() -> Desktop {
    Desktop::new(
        Camera::new(Coord::new(0., 0.).unwrap(), 13.).unwrap(),
        tiles::Source::local("unavailable".into()),
        None,
        None,
    )
    .unwrap()
}

fn settle(app: &mut Desktop, ctx: &Context) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        app.update_map_discovery(ctx);
        app.poll_vectors(ctx);
        if app.vectors.discovery.pending == 0 && app.vectors.reading.is_none() {
            break;
        }
        assert!(Instant::now() < deadline, "worker did not return");
        std::thread::yield_now();
    }
    assert!(app.vectors.discovery.listing.error.is_none());
}

#[test]
fn layers_refresh_lists_products_and_keeps_unreadable_maps_visible() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let tile = fixture::tile(false);
    let path = fixture::bundle(dir, "Ridge", &tile);
    fs::rename(path, dir.join("disk-name.gmap")).unwrap();
    let app_dir = dir.join("Example.app");
    fixture::bundle(&app_dir, "Private", &tile);
    let broken = fixture::bundle(dir, "Damaged", &tile);
    fs::write(broken.join("Product1/00000001/00000001.TRE"), b"broken").unwrap();
    // Standalone images are opened manually, not offered as installed bundles.
    fs::write(dir.join("standalone.img"), fixture::img(&tile, 0)).unwrap();
    let mut app = desktop();
    let ctx = Context::default();
    ctx.enable_accesskit();
    app.vectors.discovery.start(vec![dir.into(), app_dir], None);
    settle(&mut app, &ctx);
    let list = &app.vectors.discovery.listing.maps;
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].name, "Damaged");
    assert!(list[0].coverage.as_ref().unwrap_err().contains("TRE"));
    assert_eq!(list[1].name, "Ridge");
    assert!(
        list[1]
            .coverage
            .as_ref()
            .unwrap()
            .contains(fixture::LON, fixture::LAT)
    );
    app.layers = true;
    settle(&mut app, &ctx);
    let frame = |app: &mut Desktop| {
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1024., 768.))),
            ..Default::default()
        };
        ctx.run(raw, |ctx| app.show(ctx))
            .platform_output
            .accesskit_update
            .unwrap()
    };
    frame(&mut app);
    let tree = frame(&mut app);
    assert!(
        tree.nodes
            .iter()
            .any(|(_, n)| n.label() == Some("Go to map · Ridge"))
    );
    assert!(
        tree.nodes
            .iter()
            .any(|(_, n)| n.label() == Some("Damaged") && n.is_disabled())
    );
    assert!(
        tree.nodes
            .iter()
            .any(|(_, n)| n.label() == Some("Local map path"))
    );
    app.layers = false;
    settle(&mut app, &ctx);
    let third = fixture::bundle(
        dir,
        &fixture::six_text(fixture::TRAIL),
        &fixture::tile(true),
    );
    app.layers = true;
    settle(&mut app, &ctx);
    assert!(
        app.vectors
            .discovery
            .listing
            .maps
            .iter()
            .any(|m| m.path == third)
    );
    app.layers = false;
    settle(&mut app, &ctx);
    fs::rename(&third, dir.join("removed")).unwrap();
    app.layers = true;
    settle(&mut app, &ctx);
    assert_eq!(app.vectors.discovery.listing.maps.len(), 2);
}

#[test]
fn folder_settings_persist_and_removing_a_folder_keeps_the_open_map_usable() {
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().join("maps");
    let settings = temp.path().join("config/map-folders.json");
    let path = fixture::bundle(&folder, "Day walks", &fixture::tile(false));
    let ctx = Context::default();
    let mut discovery = Discovery::default();
    discovery.start(vec![], Some(settings.clone()));
    discovery.send(Request::Add(folder.clone()));
    let mut app = desktop();
    app.vectors.discovery = discovery;
    settle(&mut app, &ctx);
    assert_eq!(app.vectors.discovery.listing.maps.len(), 1);
    let mut app = desktop();
    app.vectors.discovery.start(vec![], Some(settings.clone()));
    settle(&mut app, &ctx);
    let map = &app.vectors.discovery.listing.maps[0];
    assert_eq!(map.path, path);
    let bounds = map.coverage.clone().unwrap();
    let old = app.camera;
    app.open_vector(&ctx, path.clone(), Some(map.name.clone()), false);
    settle(&mut app, &ctx);
    assert_eq!(app.camera, old);
    assert_eq!(app.loader.source().name, "Day walks");
    assert!(!bounds.intersects(viewport(app.camera, vec2(800., 600.))));
    app.open_vector(&ctx, path, None, true);
    settle(&mut app, &ctx);
    assert!(bounds.contains(app.camera.center().lon(), app.camera.center().lat()));
    app.vectors.discovery.send(Request::Remove(folder));
    settle(&mut app, &ctx);
    assert!(app.vectors.discovery.listing.maps.is_empty());
    assert!(read_folders(&settings).unwrap().is_empty());
    let tile = app
        .camera
        .visible(Rect::from_center_size(Pos2::ZERO, vec2(1., 1.)))[0]
        .0;
    assert!(app.loader.request(tile));
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some((id, result)) = app.loader.poll() {
            assert_eq!(id, tile);
            result.unwrap();
            break;
        }
        assert!(Instant::now() < deadline, "tile worker did not return");
        std::thread::yield_now();
    }
}

#[test]
fn viewport_wraps_at_the_dateline_and_tracks_rotation() {
    let mut camera = Camera::new(Coord::new(0., 179.99).unwrap(), 10.).unwrap();
    let size = vec2(600., 100.);
    let point = (-179.8, 0.);
    assert!(viewport(camera, size).contains(point.0, point.1));
    camera.turn(std::f32::consts::FRAC_PI_2);
    assert!(!viewport(camera, size).contains(point.0, point.1));
}

#[test]
fn opt_in_installed_maps_match_cli_discovery() {
    let Some(path) = std::env::var_os("MAPCRAFT_TEST_GMAP") else {
        eprintln!("Skipping installed map comparison because MAPCRAFT_TEST_GMAP is unset");
        return;
    };
    let dirs = vec![PathBuf::from(path)];
    let start = Instant::now();
    let worker = Worker::start(dirs.clone(), None).unwrap();
    worker.requests.send(Request::Refresh).unwrap();
    let result = worker.updates.recv().unwrap();
    let mut found: Vec<_> = result.maps.into_iter().map(|map| map.path).collect();
    eprintln!(
        "Discovered {} products in {:?}",
        found.len(),
        start.elapsed()
    );
    found.sort();
    assert!(!found.is_empty(), "No installed maps found");
    assert!(
        found == gmap::discover(&dirs),
        "Menu and CLI bundle lists differ"
    );
}

#[test]
fn locked_and_nt_products_retain_their_names_and_reasons() {
    let dir = tempfile::tempdir().unwrap();
    let mut tile = fixture::tile(false);
    tile.tre[0x0d] |= 0x80;
    fixture::bundle(dir.path(), "Locked", &tile);
    let nt = fixture::bundle(dir.path(), "NT", &tile);
    fs::write(nt.join("Product1/00000001/00000001.GMP"), []).unwrap();
    let worker = Worker::start(vec![dir.path().to_owned(), nt], None).unwrap();
    worker.requests.send(Request::Refresh).unwrap();
    let rows = worker.updates.recv().unwrap().maps;
    assert_eq!(rows.len(), 2);
    for (row, name, reason) in [
        (&rows[0], "Locked", "locked"),
        (&rows[1], "NT", "NT-format"),
    ] {
        assert_eq!(row.name, name);
        assert!(row.coverage.as_ref().unwrap_err().contains(reason));
    }
}

#[test]
fn invalid_folder_edits_leave_saved_settings_intact() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("folders.json");
    let worker = Worker::start(vec![], Some(file.clone())).unwrap();
    let send = |request| {
        worker.requests.send(request).unwrap();
        worker.updates.recv().unwrap()
    };
    let added = send(Request::Add(dir.path().into()));
    assert!(added.error.is_none());
    for path in [dir.path().to_owned(), dir.path().join("missing")] {
        let refused = send(Request::Add(path));
        assert!(refused.error.is_some());
        assert_eq!(refused.custom, added.custom);
        assert_eq!(read_folders(&file).unwrap(), added.custom);
    }
    fs::write(&file, b"{").unwrap();
    let reopened = Worker::start(vec![], Some(file.clone())).unwrap();
    reopened
        .requests
        .send(Request::Add(dir.path().into()))
        .unwrap();
    assert!(reopened.updates.recv().unwrap().error.is_some());
    assert_eq!(fs::read(&file).unwrap(), b"{");
}
