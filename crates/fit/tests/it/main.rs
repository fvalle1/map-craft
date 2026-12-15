mod fixture;
mod hostile;
#[test]
fn activity_pause_and_session() {
    let file = fit::read(&fixture::file(4)).unwrap();
    assert_eq!(file.kind, "activity", "{file:?}");
    assert_eq!(file.damage, None, "{file:?}");
    assert_eq!(file.records.len(), 4);
    assert_eq!(
        file.records.iter().filter(|r| r.new_segment).count(),
        1,
        "{file:?}"
    );
    assert_eq!(file.records[0].at.unwrap().lat(), 45.);
    assert_eq!(file.records[0].elevation, Some(100.));
    assert_eq!(file.records[0].heart_rate, Some(125.));
    assert_eq!(
        file.records[1].time.unwrap() - file.records[0].time.unwrap(),
        60000
    );
    assert_eq!(file.sessions[0].sport, "hiking");
    assert_eq!(file.sessions[0].distance, Some(200.));
}
#[test]
fn course_and_settings() {
    let file = fit::read(&fixture::file(6)).unwrap();
    assert_eq!(file.course, "Ridge", "{file:?}");
    assert_eq!(file.course_points[0].name, "Well");
    assert_eq!(file.course_points[0].at, file.records[0].at);
    assert_eq!(fit::read(&fixture::file(2)).unwrap().kind, "settings");
}
