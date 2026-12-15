use super::*;
use library::{RoutePoint, Segment};
use std::fs;

fn walk(e: &mut Engine) -> Item {
    let path = (0..700)
        .map(|i| Coord::new(44., 7. + f64::from(i) / 10_000.).unwrap())
        .collect();
    let item = Item::new(
        "../side/track*?",
        Geometry::Track {
            segments: vec![Segment {
                points: path,
                times: (0..700).map(|i| i * 1000).collect(),
                ..Default::default()
            }],
        },
        0,
    );
    let id = item.id;
    e.execute(Box::new(PutItems {
        items: vec![item],
        list: None,
        provenance: vec![],
    }))
    .unwrap();
    e.library().get_item(id).unwrap()
}

#[test]
fn preview_then_send_uses_new_files_and_keeps_endpoints_and_times() {
    let dir = tempfile::tempdir().unwrap();
    let device = dir.path().join("Garmin");
    fs::create_dir(&device).unwrap();
    let mut e = engine();
    let source = walk(&mut e);
    e.view.selection = vec![source.id];
    let args = json!({"folder":dir.path(),"max_points":12});
    let preview = e.run("device.preview", args.clone()).unwrap();
    assert!(preview.message.contains("700 → 12"));
    assert_eq!(fs::read_dir(&device).unwrap().count(), 0);
    e.run("device.send", args.clone()).unwrap();
    let names = engine::device_files(dir.path()).unwrap();
    assert_eq!(names.len(), 1);
    let file = device.join("GPX").join(&names[0]);
    let bytes = fs::read(&file).unwrap();
    let doc = gpx::parse(&bytes).unwrap();
    assert_eq!(doc.version, "1.1");
    let points = &doc.tracks[0].segments[0].points;
    let Geometry::Track { segments } = &source.geometry else {
        panic!()
    };
    assert_eq!(points.len(), 12);
    assert_eq!(points.first().unwrap().point.at, segments[0].points[0]);
    assert_eq!(points.last().unwrap().point.at, segments[0].points[699]);
    assert_eq!(
        points.last().unwrap().point.time,
        segments[0].times.last().copied()
    );
    e.run("device.send", args).unwrap();
    assert_eq!(engine::device_files(dir.path()).unwrap().len(), 2);
    assert_eq!(fs::read(file).unwrap(), bytes);
    assert_eq!(e.library().get_item(source.id).unwrap(), source);
    e.undo().unwrap();
    assert!(e.library().get_item(source.id).is_err());
}

#[test]
fn receive_is_idempotent_undoable_and_does_not_need_the_volume_for_redo() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("GPX")).unwrap();
    let mut sender = engine();
    let source = walk(&mut sender);
    sender
        .run(
            "device.send",
            json!({"folder":dir.path(),"items":[source.id],"max_points":900}),
        )
        .unwrap();
    let file = engine::device_files(dir.path()).unwrap().remove(0);
    let mut e = engine();
    let args = json!({"folder":dir.path(),"file":file});
    let first = e.run("device.receive", args.clone()).unwrap();
    assert!(matches!(
        e.run("device.receive", args.clone()),
        Err(engine::Error::Duplicates(_))
    ));
    let mut skip = args;
    skip["on_duplicate"] = json!("skip");
    assert!(e.run("device.receive", skip).unwrap().created.is_empty());
    let list = e.library().lists().unwrap().remove(0);
    assert_eq!(list.name, "From device");
    let id = e.library().summaries(View::List(list.id)).unwrap()[0].id;
    let loaded = e.library().get_item(id).unwrap();
    assert_eq!(loaded.geometry, source.geometry);
    assert_eq!(loaded.name, source.name);
    drop(dir);
    e.undo().unwrap();
    assert!(e.library().lists().unwrap().is_empty());
    assert!(e.library().summaries(View::All).unwrap().is_empty());
    assert_eq!(e.redo().unwrap().created, first.created);
    assert_eq!(e.library().get_item(id).unwrap(), loaded);
}

#[test]
fn route_as_track_includes_intervening_points() {
    let dir = tempfile::tempdir().unwrap();
    let gpx = dir.path().join("GPX");
    fs::create_dir(&gpx).unwrap();
    let mut e = engine();
    let at = |lon| Coord::new(0., lon).unwrap();
    let points = [0., 2.]
        .map(|lon| RoutePoint {
            at: at(lon),
            shaping: false,
        })
        .to_vec();
    let route = Item::new(
        "Loop",
        Geometry::Route {
            points,
            path: vec![at(1.)],
        },
        0,
    );
    e.view.selection = vec![route.id];
    e.execute(Box::new(PutItems {
        items: vec![route],
        list: None,
        provenance: vec![],
    }))
    .unwrap();
    e.run(
        "device.send",
        json!({"folder":dir.path(),"routes_as_tracks":true}),
    )
    .unwrap();
    let file = engine::device_files(dir.path()).unwrap().remove(0);
    let doc = gpx::parse(&fs::read(gpx.join(file)).unwrap()).unwrap();
    assert!(doc.routes.is_empty());
    assert_eq!(
        doc.tracks[0].segments[0]
            .points
            .iter()
            .map(|p| p.point.at)
            .collect::<Vec<_>>(),
        [at(0.), at(1.), at(2.)]
    );
}

#[test]
fn invalid_receives_leave_no_list_or_history() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = engine();
    assert!(engine::device_files(dir.path()).is_err());
    let folder = dir.path().join("GPX");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("bad.GPX"), b"invalid").unwrap();
    fs::write(folder.join("unsupported.fit"), b"").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(folder.join("bad.GPX"), folder.join("link.gpx")).unwrap();
    assert_eq!(engine::device_files(dir.path()).unwrap(), ["bad.GPX"]);
    for file in [
        "../bad.gpx",
        "/tmp/bad.gpx",
        "bad.GPX",
        "link.gpx",
        "unsupported.fit",
    ] {
        assert!(
            e.run("device.receive", json!({"folder":dir.path(),"file":file}))
                .is_err()
        );
    }
    assert!(e.library().lists().unwrap().is_empty());
    assert!(!e.can_undo());
}

#[cfg(unix)]
#[test]
fn a_linked_gpx_folder_is_not_a_device_destination() {
    let dir = tempfile::tempdir().unwrap();
    let external = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(external.path(), dir.path().join("GPX")).unwrap();
    let mut e = engine();
    let item = walk(&mut e);
    assert!(
        e.run(
            "device.send",
            json!({"folder":dir.path(),"items":[item.id]})
        )
        .is_err()
    );
    assert_eq!(fs::read_dir(external.path()).unwrap().count(), 0);
}
