use super::*;
use library::{FolderId, ListId};

fn list(engine: &mut Engine, name: &str, folder: Option<FolderId>, items: &[ItemId]) -> ListId {
    let outcome = engine
        .run(
            "library.new_list",
            json!({"name":name,"folder":folder,"items":items}),
        )
        .unwrap();
    serde_json::from_value(json!(outcome.created[0])).unwrap()
}

fn folder(engine: &mut Engine, name: &str, parent: Option<FolderId>) -> FolderId {
    let outcome = engine
        .run("library.new_folder", json!({"name":name,"parent":parent}))
        .unwrap();
    serde_json::from_value(json!(outcome.created[0])).unwrap()
}

#[test]
fn deleted_list_leaves_items_in_place_and_undo_restores_exact_membership() {
    let mut engine = engine();
    let ids = seed(&mut engine, 3);
    let list_id = list(&mut engine, "Walk", None, &[ids[2], ids[0], ids[1]]);
    let shared = list(&mut engine, "Shared", None, &[ids[0]]);
    engine
        .run("library.delete", json!({"items":[ids[1]]}))
        .unwrap();
    let before = snapshot(&engine);
    let members = engine.library().list_members(list_id).unwrap();

    engine
        .run("library.delete_collection", json!({"list":list_id}))
        .unwrap();
    let db = engine.library();
    assert!(db.list(list_id).is_err());
    assert_eq!(db.summaries(View::All).unwrap().len(), 2);
    assert_eq!(db.summaries(View::List(shared)).unwrap()[0].id, ids[0]);
    assert_eq!(db.summaries(View::Unlisted).unwrap()[0].id, ids[2]);
    assert!(db.get_item(ids[1]).unwrap().trashed_at.is_some());
    engine.undo().unwrap();
    assert_eq!(snapshot(&engine), before);
    assert_eq!(engine.library().list_members(list_id).unwrap(), members);
}

#[test]
fn deleting_folder_and_nested_lists_is_one_reversible_change() {
    let mut engine = engine();
    let ids = seed(&mut engine, 2);
    let parent = folder(&mut engine, "Region", None);
    let child = folder(&mut engine, "Valley", Some(parent));
    let grandchild = folder(&mut engine, "Village", Some(child));
    let near = list(&mut engine, "Near", Some(parent), &ids);
    let far = list(&mut engine, "Far", Some(grandchild), &ids[1..]);
    let other = list(&mut engine, "Elsewhere", None, &ids[..1]);
    let observe = |engine: &Engine| {
        let snapshot = snapshot(engine);
        let mut lines: Vec<_> = snapshot.lines().map(str::to_owned).collect();
        lines.sort();
        lines
    };
    let before = observe(&engine);

    engine
        .run("library.delete_collection", json!({"folder":parent}))
        .unwrap();
    let db = engine.library();
    assert!(db.folders().unwrap().is_empty());
    assert!(db.list(near).is_err() && db.list(far).is_err());
    assert_eq!(db.list(other).unwrap().name, "Elsewhere");
    assert_eq!(db.summaries(View::All).unwrap().len(), 2);
    engine.undo().unwrap();
    assert_eq!(observe(&engine), before);
    engine.redo().unwrap();
    assert!(engine.library().folders().unwrap().is_empty());
}

#[test]
fn rename_and_moves_recover_names_parents_and_order_after_undo() {
    let mut engine = engine();
    let list_id = list(&mut engine, "Walk", None, &[]);
    let parent = folder(&mut engine, "Region", None);
    let child = folder(&mut engine, "Valley", Some(parent));
    list(&mut engine, "First in region", Some(parent), &[]);
    let before = snapshot(&engine);

    engine
        .run(
            "library.rename_collection",
            json!({"list":list_id,"name":"Weekend"}),
        )
        .unwrap();
    assert_eq!(engine.library().list(list_id).unwrap().name, "Weekend");
    engine
        .run(
            "library.rename_collection",
            json!({"folder":parent,"name":"Mountains"}),
        )
        .unwrap();
    assert_eq!(engine.library().folder(parent).unwrap().name, "Mountains");
    engine
        .run(
            "library.move_to_folder",
            json!({"list":list_id,"folder":parent}),
        )
        .unwrap();
    assert_eq!(engine.library().list(list_id).unwrap().folder, Some(parent));
    engine
        .run(
            "library.move_to_folder",
            json!({"list":list_id,"folder":null}),
        )
        .unwrap();
    assert_eq!(engine.library().list(list_id).unwrap().folder, None);
    engine.undo().unwrap();
    assert_eq!(engine.library().list(list_id).unwrap().folder, Some(parent));

    let moved = snapshot(&engine);
    let error = engine
        .run(
            "library.move_to_folder",
            json!({"folder":parent,"parent":child}),
        )
        .unwrap_err();
    assert!(error.to_string().contains("inside itself"), "{error}");
    assert_eq!(snapshot(&engine), moved);
    engine
        .run(
            "library.move_to_folder",
            json!({"folder":child,"parent":null}),
        )
        .unwrap();
    assert_eq!(engine.library().folder(child).unwrap().parent, None);
    for _ in 0..4 {
        engine.undo().unwrap();
    }
    assert_eq!(snapshot(&engine), before);
}

#[test]
fn a_new_list_with_items_is_one_undo_step_and_redo_keeps_it() {
    let mut engine = engine();
    let ids = seed(&mut engine, 2);
    let folder = folder(&mut engine, "Region", None);
    let before = snapshot(&engine);
    let list_id = list(&mut engine, "Dropped items", Some(folder), &ids);
    let db = engine.library();
    assert_eq!(db.lists().unwrap().len(), 1);
    assert_eq!(db.list(list_id).unwrap().folder, Some(folder));
    assert_eq!(
        db.list_members(list_id)
            .unwrap()
            .into_iter()
            .map(|(id, _)| id)
            .collect::<Vec<_>>(),
        ids
    );

    engine.undo().unwrap();
    assert_eq!(snapshot(&engine), before);
    engine.redo().unwrap();
    assert_eq!(engine.library().list_members(list_id).unwrap().len(), 2);

    let invalid = ItemId::new();
    assert!(
        engine
            .run(
                "library.new_list",
                json!({"name":"Invalid", "items":[ids[0], invalid]})
            )
            .is_err()
    );
    assert_eq!(engine.library().lists().unwrap().len(), 1);
}
