use super::*;
use library::Segment;

fn track() -> Result<Item, &'static str> {
    let a = Coord::new(46., 7.).ok_or("coordinate")?;
    let b = Coord::new(46.001, 7.).ok_or("coordinate")?;
    let c = Coord::new(47., 8.).ok_or("coordinate")?;
    let segments = vec![
        Segment {
            points: vec![a, b, b],
            elevation: vec![Some(120.), Some(130.), Some(127.)],
            times: vec![1000, 11000, 15000],
        },
        Segment {
            points: vec![c, b, a],
            elevation: vec![Some(1000.), None, Some(300.)],
            times: vec![],
        },
    ];
    let mut item = Item::new("Track", Geometry::Track { segments }, 0);
    item.extra = json!({"partial_times":{"1":[20000,null,30000]}});
    Ok(item)
}

#[test]
fn track_statistics_never_bridge_segments_or_missing_samples()
-> Result<(), Box<dyn std::error::Error>> {
    let mut item = track()?;
    let stats = TrackStats::from_item(&item).ok_or("track")?;
    assert_eq!((stats.ascent, stats.descent), (10., 3.));
    assert_eq!((stats.elapsed, stats.moving), (14., 10.));
    assert_eq!(
        stats.mean_height,
        Some((120. + 130. + 127. + 1000. + 300.) / 5.)
    );
    assert!(stats.distance > stats.max_speed.ok_or("maximum")? * stats.elapsed);
    assert!(stats.average_speed() < stats.moving_speed());
    assert_eq!(stats.moving_speed(), stats.max_speed);
    let Geometry::Track { segments } = &mut item.geometry else {
        return Err("track".into());
    };
    let segment = segments.first_mut().ok_or("missing first segment")?;
    segment.times.clear();
    let no_speed = TrackStats::from_item(&item).ok_or("track")?;
    assert_eq!(no_speed.average_speed(), None);
    assert_eq!(no_speed.moving_speed(), None);
    assert_eq!(no_speed.max_speed, None);
    item.extra = json!({"partial_times":{"1":[null,20000,21000]}});
    assert_eq!(TrackStats::from_item(&item).ok_or("track")?.elapsed, 1.);
    Ok(())
}

#[test]
fn bulk_colour_is_atomic_and_one_undo_restores_both_tracks()
-> Result<(), Box<dyn std::error::Error>> {
    let mut e = engine();
    let (a, b, w) = (track()?, track()?, wpt("Point", 0));
    for item in [&a, &b, &w] {
        e.library().put_item(item)?;
    }
    let color = TRACK_COLORS.first().ok_or("colour")?.1;
    assert!(
        e.run("item.update", json!({"items":[a.id,w.id],"color":color}))
            .is_err()
    );
    assert_eq!(e.library().get_item(a.id)?, a);
    assert!(!e.can_undo());
    let args = json!({"items":[a.id,b.id],"color":color});
    e.run("item.update", args.clone())?;
    e.run("item.update", args)?;
    for item in [&a, &b] {
        assert_eq!(e.library().get_item(item.id)?.color, Some(color));
    }
    e.undo()?;
    assert!(!e.can_undo());
    for item in [&a, &b] {
        assert_eq!(&e.library().get_item(item.id)?, item);
    }
    e.redo()?;
    assert_eq!(e.library().get_item(b.id)?.color, Some(color));
    Ok(())
}

#[test]
fn point_edits_keep_segment_and_timestamp_alignment() -> Result<(), Box<dyn std::error::Error>> {
    let mut e = engine();
    let item = track()?;
    e.library().put_item(&item)?;
    for args in [
        json!({"items":[item.id],"sample":[1,99],"elevation":1}),
        json!({"items":[item.id],"sample":[1,1],"location":[91,5]}),
        json!({"items":[item.id],"sample":[1,1],"elevation":1e100}),
    ] {
        assert!(e.run("item.update", args).is_err());
    }
    assert_eq!(e.library().get_item(item.id)?, item);
    e.run(
        "item.update",
        json!({"items":[item.id],"sample":[1,1],"location":[45,7],"elevation":25.5}),
    )?;
    let edited = e.library().get_item(item.id)?;
    assert_eq!(edited.extra, item.extra);
    let Geometry::Track { segments } = edited.geometry else {
        return Err("track".into());
    };
    let seg = segments.get(1).ok_or("segment")?;
    assert_eq!(seg.points.get(1).copied(), Coord::new(45., 7.));
    assert_eq!(seg.elevation, vec![Some(1000.), Some(25.5), Some(300.)]);
    e.undo()?;
    assert_eq!(e.library().get_item(item.id)?, item);
    Ok(())
}
