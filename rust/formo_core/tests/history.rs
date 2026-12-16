// SPDX-License-Identifier: GPL-3.0-or-later
//! Native history owns created groups only while they are waiting for redo.
use formo_api::Reply;
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

fn send(doc: &mut Document, action: &str, steps: Value) -> Reply {
    let request = json!({"version":1,"action":action,"unit":"mm",
        "base":doc.status().revision,"steps":steps});
    doc.execute_json(Access::OWNER, &serde_json::to_vec(&request).unwrap())
}

fn apply(doc: &mut Document, steps: Value) -> Reply {
    let r = send(doc, "apply", steps);
    assert!(r.ok, "{:?}", r.error);
    r
}

#[test]
fn branch_and_replay_keep_exact_files_through_splits_and_mixed_creations() {
    let mut doc = Document::default();
    let mut snapshots = vec![doc.export_fm()];
    let mut changes = vec![];
    let post = apply(
        &mut doc,
        json!([
            {"op":"cylinder","radius":120,"height":2800,"segments":96,"as":"a"},
            {"op":"make_component","target":{"ref":"a"}},
            {"op":"place_instances","target":{"ref":"a"},"grid":{
                "origin":[0,1000,0],"spacing":[0,1000,0],"counts":[1,128,1]}}
        ]),
    );
    changes.push(post.events[0].changes.clone());
    snapshots.push(doc.export_fm());
    let ids = &post.events[0].changes.created;
    let first = json!({"id":ids[0]});
    let other = json!({"id":ids[128]});
    let split = apply(
        &mut doc,
        json!([
            {"op":"make_unique","target":first},
            {"op":"define_layer","name":"二层"},
            {"op":"activate_layer","name":"二层"},
            {"op":"define_material","name":"Clay","rgb":[72,112,59]},
            {"op":"paint","material":"Clay","target":other},
            {"op":"instance","target":other,"as":"b","origin":[7000,0,0]},
            {"op":"make_unique","target":{"ref":"b"}},
            {"op":"instance","target":{"ref":"b"},"origin":[9000,0,0]},
            {"op":"rectangle","size":[5000,4000]}
        ]),
    );
    changes.push(split.events[0].changes.clone());
    snapshots.push(doc.export_fm());
    let edits = &split.events[0].changes.created;
    let flat = json!({"id":edits[2]});
    let lifted = apply(
        &mut doc,
        json!([
            {"op":"make_unique","target":{"id":edits[0]}},
            {"op":"rotate_z","target":first,"degrees":270},
            {"op":"translate","target":other,"delta":[25,0,2500]},
            {"op":"extrude","target":flat,"height":200},
            {"op":"make_component","target":flat},
            {"op":"instance","target":flat,"origin":[0,0,3200]}
        ]),
    );
    changes.push(lifted.events[0].changes.clone());
    snapshots.push(doc.export_fm());

    for _ in 0..3 {
        for i in (0..changes.len()).rev() {
            let r = send(&mut doc, "undo", json!([]));
            assert_eq!(json!(r.events[0].changes), json!(changes[i].inverse()));
            assert_eq!(doc.export_fm(), snapshots[i]);
            assert!(Document::from_fm(&snapshots[i]).is_ok());
        }
        for (i, original) in changes.iter().enumerate() {
            let r = send(&mut doc, "redo", json!([]));
            assert_eq!(&r.events[0].changes, original);
            assert_eq!(doc.export_fm(), snapshots[i + 1]);
        }
    }
    assert!(send(&mut doc, "undo", json!([])).ok);
    assert!(send(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.export_fm(), snapshots[1]);
    let err = send(
        &mut doc,
        "apply",
        json!([{"op":"get","target":flat},{"op":"make_unique","target":first}]),
    );
    assert_eq!(err.error.unwrap().code, "not_found");
    assert!(send(&mut doc, "redo", json!([])).ok);
    assert_eq!(doc.export_fm(), snapshots[2]);
    apply(
        &mut doc,
        json!([{"op":"rename","target":other,"name":"branch"}]),
    );
    assert_eq!(
        send(&mut doc, "redo", json!([])).error.unwrap().code,
        "history"
    );
    assert_eq!(
        send(
            &mut doc,
            "query",
            json!([{"op":"get","target":{
        "id":lifted.events[0].changes.created[0]}}])
        )
        .error
        .unwrap()
        .code,
        "not_found"
    );
}

#[test]
fn evicting_the_oldest_history_entry_never_drops_a_live_definition() {
    let mut doc = Document::default();
    let first = apply(
        &mut doc,
        json!([
            {"op":"box","size":[200,300,400],"as":"seed"},
            {"op":"make_component","target":{"ref":"seed"}}
        ]),
    );
    let source = &first.events[0].changes.created[0];
    let original = doc.export_fm();
    let mut created = vec![];
    for i in 1..=200 {
        let r = apply(
            &mut doc,
            json!([{"op":"instance","target":{"id":source},"origin":[i*1000,0,0]}]),
        );
        created.push(r.events[0].changes.created[0].clone());
    }
    let saved = doc.export_fm();
    for id in created.iter().rev() {
        let undo = send(&mut doc, "undo", json!([]));
        assert_eq!(&undo.events[0].changes.removed, std::slice::from_ref(id));
    }
    assert_eq!(
        send(&mut doc, "undo", json!([])).error.unwrap().code,
        "history"
    );
    assert_eq!(doc.export_fm(), original);
    for id in &created {
        let redo = send(&mut doc, "redo", json!([]));
        assert_eq!(&redo.events[0].changes.created, std::slice::from_ref(id));
    }
    assert_eq!(doc.export_fm(), saved);
    assert!(Document::from_fm(&saved).is_ok());
}

#[test]
fn expired_journal_releases_reverse_ids_even_if_history_and_forward_reply_survive() {
    use std::sync::Arc;

    let mut doc = Document::default();
    let first = apply(
        &mut doc,
        json!([
            {"op":"box","as":"part","size":[100,200,300]},
            {"op":"make_component","target":{"ref":"part"}},
            {"op":"place_instances","target":{"ref":"part"},"grid":{
                "origin":[2000,0,0],"spacing":[2000,0,0],"counts":[1500,1,1]}}
        ]),
    );
    let expected = &first.events[0].changes;
    let released = {
        let undo = send(&mut doc, "undo", json!([]));
        Arc::downgrade(&undo.events[0].changes)
    };
    assert!(released.upgrade().is_some());
    assert!(send(&mut doc, "redo", json!([])).ok);
    for i in 0..64 {
        apply(
            &mut doc,
            json!([{"op":"rename","target":{"id":expected.created[1]},"name":format!("item {i}")}]),
        );
    }
    assert!(released.upgrade().is_none());
    for _ in 0..64 {
        assert!(send(&mut doc, "undo", json!([])).ok);
    }
    let undo = send(&mut doc, "undo", json!([]));
    assert_eq!(*undo.events[0].changes, expected.inverse());
    assert!(!released.ptr_eq(&Arc::downgrade(&undo.events[0].changes)));
    let redo = send(&mut doc, "redo", json!([]));
    assert!(Arc::ptr_eq(&redo.events[0].changes, expected));
}
