use super::engine;
use library::{Geometry, View};
use serde_json::json;
use std::fs;

#[path = "../../../fit/tests/it/fixture.rs"]
mod fixture;

#[test]
fn activity_to_gpx_preserves_pauses_and_all_four_channels() {
    let mut e = engine();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("walk.FIT");
    let gpx = dir.path().join("walk.gpx");
    let bytes = fixture::file(4);
    fs::write(&path, &bytes).unwrap();
    let out = e.run("library.import", json!({"path":path})).unwrap();
    assert!(out.message.contains("difference"), "{out:?}");
    let id = e.library().summaries(View::All).unwrap()[0].id;
    let item = e.library().get_item(id).unwrap();
    let Geometry::Track { segments } = &item.geometry else {
        panic!()
    };
    assert_eq!(segments.len(), 2);
    let source = fit::read(&bytes).unwrap();
    assert_eq!(
        segments.iter().map(|s| s.points.len()).sum::<usize>(),
        source.records.iter().filter(|r| r.at.is_some()).count()
    );
    assert!(
        segments
            .iter()
            .all(|s| s.times.windows(2).all(|p| p[0] < p[1]))
    );
    assert_eq!(segments[1].elevation[0], source.records[2].elevation);
    assert_eq!(item.sensors[&1][0].heart_rate, source.records[2].heart_rate);
    assert_eq!(item.sensors[&0][0].power, Some(175.));
    assert_eq!(item.sensors[&0][0].cadence, Some(72.));
    assert_eq!(item.sensors[&0][0].temperature, Some(15.));
    assert!(matches!(
        e.run("library.import", json!({"path":path})),
        Err(engine::Error::Duplicates(_))
    ));
    e.run("library.export", json!({"path":gpx})).unwrap();
    let mut second = engine();
    second.run("library.import", json!({"path":gpx})).unwrap();
    let id = second.library().summaries(View::All).unwrap()[0].id;
    let restored = second.library().get_item(id).unwrap();
    assert_eq!(item.geometry, restored.geometry);
    assert_eq!(item.sensors, restored.sensors);
    e.run("item.reverse", json!({"item":item.id})).unwrap();
    let reversed = e.library().get_item(item.id).unwrap();
    assert_eq!(reversed.sensors[&0][0], item.sensors[&1][1]);
    e.undo().unwrap();
    assert_eq!(e.library().get_item(item.id).unwrap(), item);
}

#[test]
fn device_course_has_its_own_list_and_never_touches_the_source() {
    let mut e = engine();
    let dir = tempfile::tempdir().unwrap();
    let parent = dir.path().join("Garmin");
    let courses = parent.join("Courses");
    fs::create_dir_all(&courses).unwrap();
    fs::create_dir(parent.join("Activities")).unwrap();
    let bytes = fixture::file(6);
    let path = courses.join("ride.fit");
    fs::write(&path, &bytes).unwrap();
    fs::write(parent.join("Activities/run.FIT"), fixture::file(4)).unwrap();
    assert_eq!(
        engine::device_files(dir.path()).unwrap(),
        ["Activities/run.FIT", "Courses/ride.fit"]
    );
    let args = |file: &str| json!({"folder":dir.path(),"file":file});
    for invalid in [
        "Activities/../Courses/ride.fit",
        "Courses/../../ride.fit",
        "Courses/./ride.fit",
        "../ride.fit",
    ] {
        assert!(e.run("device.receive", args(invalid)).is_err());
    }
    e.run("device.receive", args("Courses/ride.fit")).unwrap();
    let lists = e.library().lists().unwrap();
    assert_eq!(lists.len(), 1);
    assert_eq!(lists[0].name, "Ridge");
    let members = e.library().summaries(View::List(lists[0].id)).unwrap();
    assert_eq!(members.len(), 2);
    assert!(
        members
            .iter()
            .any(|s| s.name == "Well" && s.kind == library::Kind::Waypoint)
    );
    e.undo().unwrap();
    assert!(e.library().lists().unwrap().is_empty());
    assert!(e.library().summaries(View::All).unwrap().is_empty());
    e.redo().unwrap();
    assert_eq!(e.library().list_members(lists[0].id).unwrap().len(), 2);
    assert_eq!(fs::read(path).unwrap(), bytes);
    assert!(!parent.join("GPX").exists());
    e.run("device.receive", args("Activities/run.FIT")).unwrap();
    assert_eq!(e.library().summaries(View::All).unwrap().len(), 3);
}

#[test]
fn unsupported_and_damaged_files_are_reported() {
    let mut e = engine();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("data.fit");
    fs::write(&path, fixture::file(2)).unwrap();
    let error = e.run("library.import", json!({"path":path})).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("settings is not a track or course")
    );
    assert!(!e.can_undo());
    let mut bytes = fixture::file(4);
    bytes.truncate(bytes.len() - 30);
    fs::write(&path, bytes).unwrap();
    let out = e.run("library.import", json!({"path":path})).unwrap();
    assert!(out.message.contains("Damaged") && out.message.contains("Kept"));
    assert_eq!(out.created.len(), 1);
}

#[test]
fn local_files_by_type() -> std::io::Result<()> {
    let Some(dir) = std::env::var_os("MAPCRAFT_TEST_FIT_DIR") else {
        eprintln!("MAPCRAFT_TEST_FIT_DIR unset, local FIT check skipped");
        return Ok(());
    };
    let mut counts = std::collections::BTreeMap::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_file()
            && entry
                .path()
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("fit"))
        {
            // New in-memory library per file, never open the user's library or write to the source.
            let mut e = engine();
            let result = e.run("library.import", json!({"path":entry.path()}));
            match &result {
                Ok(outcome) => assert!(!outcome.created.is_empty()),
                Err(error) => assert!(!error.to_string().is_empty()),
            }
            let category = if entry.metadata()?.len() > fit::MAX_BYTES as u64 {
                "oversized".into()
            } else {
                match fit::read(&std::fs::read(entry.path())?) {
                    Ok(file) if file.damage.is_none() => file.kind,
                    Ok(_) => "damaged".into(),
                    Err(_) => "unreadable".into(),
                }
            };
            *counts.entry(category).or_insert(0usize) += 1;
        }
    }
    eprintln!("{counts:?}");
    Ok(())
}
