// SPDX-License-Identifier: GPL-3.0-or-later
use formo_api::{EventEntry, EventSource, Reply, Request};
use formo_core::model::{Access, Document, RequestControl};
use serde_json::{json, Value};

fn request(doc: &Document, steps: Value) -> Request {
    serde_json::from_value(json!({"version":1,"unit":"mm","action":"apply",
        "base":doc.status().revision,"steps":steps}))
    .unwrap()
}

fn apply(doc: &mut Document, steps: Value) -> Reply {
    let reply = doc.execute_from(
        Access::OWNER,
        request(doc, steps),
        &RequestControl::default(),
        &EventSource {
            entry: EventEntry::Workbench,
            ..Default::default()
        },
    );
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    reply
}

fn panels(doc: &mut Document, origins: &[i32]) -> Vec<String> {
    let steps = origins
        .iter()
        .map(|x| json!({"op":"rectangle","size":[1000,1000],"origin":[x,0,0]}))
        .collect();
    apply(doc, Value::Array(steps)).events[0]
        .changes
        .created
        .clone()
}

fn wrap_pair(doc: &mut Document, ids: &[String]) -> [String; 2] {
    [0, 1].map(|i| {
        let steps = json!([{"op":"group_objects","name":"Wall","ids":[ids[i]]}]);
        let reply = doc.execute_gesture(request(doc, steps));
        assert!(reply.ok, "{reply:?}");
        reply.events[0].changes.created[0].clone()
    })
}

fn scenes(doc: &Document) -> Value {
    let file: Value = serde_json::from_slice(&doc.export_fm()).unwrap();
    file["scene"]["named_scenes"].clone()
}

fn capture_hidden(doc: &mut Document, id: &str) {
    let name = format!("Hide {id}");
    let hide = |hidden: bool| {
        json!([{"op":"edit_objects","targets":[{"id":id}],
            "edit":{"op":"set_hidden","hidden":hidden}}])
    };
    apply(doc, hide(true));
    let camera = json!({"target":[0,1,2],"distance":8.25,"yaw":0.1,"pitch":0.4,
        "fov_deg":45.0,"perspective":true,"two_point":true,"shift_y":0.2});
    apply(
        doc,
        json!([{"op":"edit_scene","edit":{"kind":"add","name":name,"camera":camera}}]),
    );
    apply(doc, hide(false));
    let book = scenes(doc);
    let last = book["views"].as_array().unwrap().last().unwrap();
    assert_eq!(last["hidden_objects"], json!([id]));
}

fn release(doc: &mut Document, groups: &[String; 2]) -> Reply {
    let steps = json!([{"op":"ungroup","id":groups[0]},{"op":"ungroup","id":groups[1]}]);
    doc.execute_gesture(request(doc, steps))
}

fn denied(doc: &mut Document, mut groups: [String; 2], hidden: &str) {
    let before = (doc.status(), doc.export_fm());
    let book = scenes(doc);
    assert_eq!(book["views"][0]["hidden_objects"], json!([hidden]));
    for _ in 0..2 {
        let reply = release(doc, &groups);
        assert!(
            !reply.ok && reply.events.is_empty() && reply.results.is_empty(),
            "hidden {hidden}, groups {groups:?}: {reply:?}"
        );
        assert_eq!(scenes(doc), book);
        assert_eq!((doc.status(), doc.export_fm()), before);
        groups.reverse();
    }
}

#[test]
fn ungroup_many_scene_retires_only_the_wrapper_mask_and_undo_restores_it() {
    let mut doc = Document::default();
    let ids = panels(&mut doc, &[0, 5000]);
    capture_hidden(&mut doc, &ids[1]);
    let groups = wrap_pair(&mut doc, &ids);
    capture_hidden(&mut doc, &groups[0]);
    let before = doc.export_fm();
    let mut expected = scenes(&doc);
    assert_eq!(expected["views"][0]["hidden_objects"], json!([ids[1]]));
    expected["views"][1]["hidden_objects"] = json!([]);
    let reply = release(&mut doc, &groups);
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    let changes = &reply.events[0].changes;
    assert!(changes.scenes_changed);
    assert!(groups.iter().all(|id| changes.removed.contains(id)));
    assert!(ids.iter().all(|id| changes.updated.contains(id)));
    assert_eq!(scenes(&doc), expected);
    let after = doc.export_fm();
    assert_eq!(scenes(&Document::from_fm(&after).unwrap()), expected);
    for (action, snapshot) in [("undo", &before), ("redo", &after)] {
        let input = json!({"version":1,"action":action,"base":doc.status().revision,"steps":[]});
        let r = doc.execute_json(Access::OWNER, &serde_json::to_vec(&input).unwrap());
        assert!(r.ok && r.events.len() == 1, "{r:?}");
        assert_eq!(&doc.export_fm(), snapshot);
    }
}

#[test]
fn ungroup_many_scene_rejects_a_partial_visibility_mask_across_a_weld() {
    // The first two panels are released, the third is a stationary neighbor.
    // Hiding the survivor would hide too much. Retiring a hidden panel reveals it.
    for index in 0..3 {
        let mut doc = Document::default();
        let ids = panels(&mut doc, &[0, 1000, 2000, 5000]);
        capture_hidden(&mut doc, &ids[index]);
        let groups = wrap_pair(&mut doc, &ids);
        denied(&mut doc, groups, &ids[index]);
    }
}

#[test]
fn ungroup_many_scene_keeps_an_unrelated_mask_after_welding_and_reopening() {
    let mut doc = Document::default();
    let ids = panels(&mut doc, &[0, 1000, 2000, 5000]);
    capture_hidden(&mut doc, &ids[3]);
    let groups = wrap_pair(&mut doc, &ids);
    let book = scenes(&doc);
    let reply = release(&mut doc, &groups);
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    let changes = &reply.events[0].changes;
    assert!(changes.removed.contains(&ids[1]) && changes.removed.contains(&ids[2]));
    assert!(!changes.scenes_changed);
    let mut reopened = Document::from_fm(&doc.export_fm()).unwrap();
    assert_eq!(scenes(&reopened), book);
    let id = &book["views"][0]["id"];
    let shown = apply(
        &mut reopened,
        json!([{"op":"edit_scene","edit":{"kind":"show","id":id}}]),
    );
    assert_eq!(shown.events[0].changes.updated, ids[3..]);
}
