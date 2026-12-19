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

#[test]
fn topology_fork_carries_only_the_selected_handle_across_history_and_reopen() {
    let mut doc = Document::default();
    let create = apply(
        &mut doc,
        json!([
            {"op":"rectangle","as":"p","size":[2000,1000]},
            {"op":"make_component","target":{"ref":"p"}},
            {"op":"place_instances","target":{"ref":"p"},"origins":[[3000,0,0],[6000,0,0]]}
        ]),
    );
    let refs: Vec<_> = create.events[0]
        .changes
        .created
        .iter()
        .map(|id| json!({"id":id}))
        .collect();
    let inspect = json!({"op":"read_meshes","targets":refs});
    let prior = send(&mut doc, "query", json!([inspect]));
    let before = json!(prior.results);
    let original = doc.export_fm();
    let handle = &before[0]["instances"][1]["handle"];
    let op = json!({"op":"edit_topology","target":refs[1],"scope":{"kind":"instance"},
       "expected":handle, "edit":{"kind":"split_face","face":0,"vertices":[0,2]}});
    let follow = json!({"op":"resolve_elements","target":refs[1],"from":handle,
       "elements":[{"kind":"face","index":0}]});
    let mut peer = follow.clone();
    peer["target"] = refs[2].clone();
    let mut wrong = follow.clone();
    wrong["from"]["owner"] = json!("00000000000000000000000000000000");
    let query = json!([inspect, follow, peer, wrong]);
    let result = apply(&mut doc, json!([op, inspect, follow, peer, wrong]));
    let rows = json!(result.results);
    assert!(rows[0]["change"]["fork"].is_string());
    assert_eq!(rows[1]["definitions"].as_array().unwrap().len(), 2);
    assert_eq!(rows[2]["matches"][0]["state"], "ambiguous");
    assert_eq!(rows[3]["matches"][0]["state"], "stale");
    assert_eq!(rows[4]["matches"][0]["state"], "stale");
    let edited = doc.export_fm();
    let mut opened = Document::from_fm(&edited).unwrap();
    assert_eq!(opened.export_fm(), edited);
    let expected = &result.results[1..];
    assert_eq!(send(&mut opened, "query", query.clone()).results, expected);
    let prior_revision = doc.status().revision;
    let failed = send(
        &mut doc,
        "apply",
        json!([{"op":"make_unique","target":refs[0]},op]),
    );
    assert_eq!(failed.error.unwrap().code, "conflict");
    assert_eq!(doc.status().revision, prior_revision);
    assert_eq!(doc.export_fm(), edited);
    assert!(send(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.export_fm(), original);
    assert!(send(&mut doc, "redo", json!([])).ok);
    assert_eq!(doc.export_fm(), edited);
    assert_eq!(send(&mut doc, "query", query).results, expected);
    let mut damaged: Value = serde_json::from_slice(&edited).unwrap();
    damaged["scene"]["groups"][1]["ext"]["formo.topology.v1"][0]["fork"] =
        json!("11111111111111111111111111111111");
    assert!(Document::from_fm(&serde_json::to_vec(&damaged).unwrap()).is_err());
}

#[test]
fn private_and_shared_changes_in_a_single_creation_batch_survive_native_redo() {
    for root in ["p", "q"] {
        let mut doc = Document::default();
        let start = doc.export_fm();
        let created = apply(
            &mut doc,
            json!([
              {"op":"rectangle","as":"p","size":[1000,1000]},
              {"op":"make_component","target":{"ref":"p"}},
              {"op":"place_instances","target":{"ref":"p"},"origins":[[2000,0,0],[4000,0,0]],"first_as":"q","last_as":"r"},
              {"op":"edit_topology","target":{"ref":"q"},"scope":{"kind":"definition","expected":3},
                 "edit":{"kind":"split_face","face":0,"vertices":[0,2]}},
              {"op":"edit_topology","target":{"ref":root},"scope":{"kind":"instance"},
                 "edit":{"kind":"merge_faces","edge":4}},
              {"op":"instance","target":{"ref":root},"origin":[8000,0,0],"as":"copy"},
              {"op":"read_meshes","targets":[{"ref":root},{"ref":"r"},{"ref":"copy"}]}
            ]),
        );
        let rows = json!(created.results.last().unwrap());
        assert_eq!(rows["definitions"][0]["faces"].as_array().unwrap().len(), 1);
        assert_eq!(rows["definitions"][1]["faces"].as_array().unwrap().len(), 2);
        assert_eq!(rows["instances"][2]["definition"], 0);
        let saved = doc.export_fm();
        assert_eq!(Document::from_fm(&saved).unwrap().export_fm(), saved);
        assert!(send(&mut doc, "undo", json!([])).ok);
        assert_eq!(doc.export_fm(), start);
        assert!(send(&mut doc, "redo", json!([])).ok);
        assert_eq!(doc.export_fm(), saved);
    }
}

#[test]
fn shared_history_is_stored_once_and_only_identical_inline_copies_are_accepted() {
    let mut doc = Document::default();
    apply(
        &mut doc,
        json!([
            {"op":"rectangle","size":[2400,3200],"as":"p"},
            {"op":"make_component","target":{"ref":"p"}},
            {"op":"place_instances","target":{"ref":"p"},"origins":[[3000,0,0],[6000,0,0]]},
            {"op":"edit_topology","target":{"ref":"p"},"scope":{"kind":"definition","expected":3},
             "edit":{"kind":"split_edge","edge":0,"parameter":0.25}}
        ]),
    );
    let saved = doc.export_fm();
    let data: Value = serde_json::from_slice(&saved).unwrap();
    let groups = &data["scene"]["groups"];
    assert_eq!(
        groups[1]["ext"],
        json!({"formo.mesh.v1":1,"formo.topology.ref.v1":0})
    );
    assert_eq!(groups[2]["ext"], groups[1]["ext"]);
    // The native file proof is byte-exact, including the declaration
    // order of history keys. Only replace the actual reference field.
    let raw = std::str::from_utf8(&saved).unwrap();
    let trail: Vec<formo_api::TopologyChange> =
        serde_json::from_value(groups[0]["ext"]["formo.topology.v1"].clone()).unwrap();
    let inline = format!(
        r#""formo.topology.v1":{}"#,
        serde_json::to_string(&trail).unwrap()
    );
    let key = r#""formo.topology.ref.v1":0"#;
    let old = raw.replace(key, &inline);
    assert!(old.len() > saved.len());
    assert_eq!(old.matches(&inline).count(), 3);
    assert_eq!(
        Document::from_fm(old.as_bytes()).unwrap().export_fm(),
        saved
    );
    let mixed = raw.replacen(key, &inline, 1);
    let broken = raw.replacen(key, r#""formo.topology.ref.v1":2"#, 1);
    let missing = raw.replacen(&inline, key, 1);
    let wrong = old.replacen(&inline, &inline.replace(&trail[0].graph, "mismatch"), 1);
    for corrupt in [mixed, broken, missing, wrong] {
        assert!(Document::from_fm(corrupt.as_bytes()).is_err());
    }
}
