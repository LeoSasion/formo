// SPDX-License-Identifier: GPL-3.0-or-later
//! Synthetic, in-memory transfer of named layer references. Existing target
//! assignments are controls, including implicit Layer 0 on unlabelled rows.
use formo_api::{Action, EventEntry, EventSource, EventTopic, Reply, Request, DEFAULT_LAYER};
use formo_core::model::{Access, Document, RequestControl};
use serde_json::{json, Value};

const REVIEWED: Access = Access {
    remove: true,
    ..Access::OWNER
};

fn request(d: &mut Document, action: Action, access: Access, steps: Value) -> Reply {
    let mut req = Request::new(action);
    req.base = Some(d.status().revision);
    req.steps = serde_json::from_value(steps).unwrap();
    d.execute_from(
        access,
        req,
        &RequestControl::default(),
        &EventSource {
            entry: EventEntry::Workbench,
            ..Default::default()
        },
    )
}

fn apply(d: &mut Document, steps: Value) -> Reply {
    let reply = request(d, Action::Apply, Access::OWNER, steps);
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    reply
}

fn model() -> Document {
    let mut d = Document::default();
    apply(
        &mut d,
        json!([
            {"op":"define_layer","name":"Source"},
            {"op":"define_layer","name":"Target"},
            {"op":"define_layer","name":"Parent"},
            {"op":"set_layer_color","name":"Source","rgba":[17,77,88,43]}
        ]),
    );
    d
}

fn transfer(into: &str) -> Value {
    json!([{"op":"remove_layer","name":"Source","into":into}])
}

fn blocked(d: &mut Document) {
    let before = d.export_fm();
    let state = d.status();
    for target in ["Target", DEFAULT_LAYER] {
        let r = request(d, Action::Apply, REVIEWED, transfer(target));
        assert!(!r.ok && r.events.is_empty(), "{r:?}");
        assert_eq!(
            r.error.as_ref().map(|e| e.code.as_str()),
            Some("locked"),
            "{r:?}"
        );
        assert_eq!(d.status(), state);
        assert_eq!(d.export_fm(), before);
    }
}

// Build the expected FM from its public fields, independently of the
// internal mesh index and the order of stored image and annotation slots.
fn expected_references(value: &mut Value, into: &str) {
    match value {
        Value::Array(rows) => rows.iter_mut().for_each(|v| expected_references(v, into)),
        Value::Object(row) => {
            if row.get("layer").and_then(Value::as_str) == Some("Source") {
                if into == DEFAULT_LAYER && !(row.contains_key("u") && row.contains_key("v")) {
                    row.remove("layer");
                } else {
                    row.insert("layer".into(), json!(into));
                }
            }
            for field in row.values_mut() {
                expected_references(field, into);
            }
        }
        _ => {}
    }
}

fn verify(d: &mut Document, into: &str) -> Reply {
    let before = d.export_fm();
    let mut expected: Value = serde_json::from_slice(&before).unwrap();
    let layers = expected["scene"]["layers"].as_array_mut().unwrap();
    assert_eq!(layers[1]["name"], "Source");
    let filed = layers[1].get("folder").is_some();
    layers.remove(1);
    expected_references(&mut expected, into);
    let reply = request(d, Action::Apply, REVIEWED, transfer(into));
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    let changes = &reply.events[0].changes;
    assert_eq!(changes.layers_removed, ["Source"]);
    assert!(changes.layers_added.is_empty() && changes.removed.is_empty());
    assert_eq!(changes.layer_folders_changed, filed);
    assert!(changes.topics.contains(&EventTopic::Layers));
    assert!(!d.layer_usage().used.contains("Source"));
    let after = d.export_fm();
    assert_eq!(serde_json::from_slice::<Value>(&after).unwrap(), expected);
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    for (action, bytes) in [(Action::Undo, &before), (Action::Redo, &after)] {
        let undo = action == Action::Undo;
        let access = if undo { Access::OWNER } else { REVIEWED };
        let r = request(d, action, access, json!([]));
        assert!(r.ok && r.events.len() == 1, "{r:?}");
        if undo {
            assert_eq!(d.pending_layer_removal(), Some(("Source", into)));
            let changes = &r.events[0].changes;
            assert!(changes.layers_removed.is_empty());
            assert_eq!(changes.layers_added, ["Source"]);
        } else {
            assert_eq!(d.pending_layer_removal(), None);
            assert_eq!(&r.events[0].changes, changes);
        }
        assert_eq!(&d.export_fm(), bytes);
    }
    reply
}

fn shared(d: &mut Document) -> Vec<String> {
    let made = apply(
        d,
        json!([
            {"op":"define_material","name":"Source","rgb":[150,60,25]},
            {"op":"define_material","name":"Back","rgb":[50,75,50]},
            {"op":"build_mesh","as":"panel",
              "mesh":{"points":[[0,0,0],[2,0,0],[2,1,0],[0,1,0]],
                    "edges":[[0,1],[1,2],[2,3],[3,0],[0,2]],"faces":[[[0,1,2]],[[0,2,3]]]},
              "attributes":{"edges":[{"edge":0,"layer":"Source"},{"edge":1,"layer":"Target"},
                {"edge":4,"layer":"Source","material":"Back"}],
                "faces":[{"face":0,"layer":"Source","material":"Source","back_material":"Back"},
                {"face":1,"layer":"Target","material":"Back","double_sided":true}]}},
            {"op":"make_component","target":{"ref":"panel"}},
            {"op":"instance","target":{"ref":"panel"},"as":"peer","origin":[4,0,0]},
            {"op":"assign_layer","target":{"ref":"panel"},"layer":"Source"},
            {"op":"assign_layer","target":{"ref":"peer"},"layer":"Target"},
            {"op":"activate_layer","name":"Parent"}
        ]),
    );
    made.events[0].changes.created.clone()
}

fn group_shared(d: &mut Document, ids: &[String]) -> String {
    // Only the native regroup gesture can relocate component instances.
    let mut req = Request::new(Action::Apply);
    req.base = Some(d.status().revision);
    req.steps =
        serde_json::from_value(json!([{"op":"group_objects","ids":ids,"name":"Pair"}])).unwrap();
    let r = d.execute_gesture(req);
    assert!(r.ok && r.events.len() == 1, "{r:?}");
    let [formo_api::Outcome::Reparented { parent, .. }] = r.results.as_slice() else {
        panic!("{r:?}");
    };
    parent.after.clone().unwrap()
}

#[test]
fn layer_merge_carriers_nested_shared_members_preserve_styles_paint_and_existing_targets() {
    let mut d = model();
    for edit in [
        json!({"kind":"create","name":"Details"}),
        json!({"kind":"move","layers":["Source"],"folders":[],"parent":"Details"}),
    ] {
        apply(&mut d, json!([{"op":"edit_layer_folder","edit":edit}]));
    }
    let ids = shared(&mut d);
    let root = group_shared(&mut d, &ids);
    let source = d.export_fm();
    for target in ["Target", DEFAULT_LAYER] {
        let mut doc = Document::from_fm(&source).unwrap();
        let reply = verify(&mut doc, target);
        let c = &reply.events[0].changes;
        assert_eq!(c.updated.as_slice(), std::slice::from_ref(&root));
        assert!(c.definitions.iter().any(|d| d.geometry && d.placement));
        assert!(c.materials_removed.is_empty() && c.materials_added.is_empty());
    }
}

#[test]
fn layer_merge_carriers_unplaced_definition_can_lose_its_last_sparse_override() {
    let mut d = model();
    let made = apply(
        &mut d,
        json!([
            {"op":"rectangle","as":"a","name":"Panel","size":[1.,2.]},
            {"op":"edit_topology","target":{"ref":"a"},"edit":{"kind":"set_attributes",
                "attributes":{"faces":[{"face":0,"layer":"Source"}]}}},
            {"op":"make_component","target":{"ref":"a"}},
            {"op":"rectangle","as":"b","name":"Door","origin":[3.,0.,0.],"size":[1.,3.]},
            {"op":"make_component","target":{"ref":"b"}}
        ]),
    );
    let ids = &made.events[0].changes.created;
    let replaced = d.replace_components(&d.status().revision, &ids[..1], &ids[1]);
    assert!(replaced.ok, "{replaced:?}");
    assert_eq!(d.kept_components().count(), 1);
    assert!(d.layer_usage().used.contains("Source"));
    let r = verify(&mut d, DEFAULT_LAYER);
    let c = &r.events[0].changes;
    assert!(c.updated.is_empty());
    assert!(c.definitions.iter().any(|def| def.geometry));
    assert_eq!(d.kept_components().count(), 1);
}

#[test]
fn layer_merge_carriers_drafting_rows_use_their_exact_slots_through_history() {
    let mut d = model();
    for (i, layer) in ["Target", "Source", DEFAULT_LAYER, "Source"]
        .iter()
        .enumerate()
    {
        let x = 4.0 * i as f64;
        apply(
            &mut d,
            json!([
                {"op":"activate_layer","name":"Layer 0"},
                {"op":"rectangle","as":"panel","size":[2.,1.],"origin":[x,0.,0.]},
                {"op":"activate_layer","name":layer},
                {"op":"add_dimension","target":{"ref":"panel"},"binding":{"kind":"span","axis":"x"},"offset":[0.,0.25,0.]},
                {"op":"add_guide","point":[x,1.,0.]}
            ]),
        );
        apply(
            &mut d,
            json!([{"op":"edit_leader","edit":{"kind":"place",
            "anchor":[x,1.,0.],"at":[x+1.,0.75,0.],"text":"Source"}}]),
        );
    }
    apply(&mut d, json!([{"op":"activate_layer","name":"Layer 0"}]));
    let bytes = d.export_fm();
    for into in ["Target", DEFAULT_LAYER] {
        let mut doc = Document::from_fm(&bytes).unwrap();
        let r = verify(&mut doc, into);
        let c = &r.events[0].changes;
        assert!(c.guides_changed && c.labels_changed);
        assert!(c.topics.contains(&EventTopic::Dimensions));
        assert!(c.updated.is_empty());
    }
}

fn picture(d: &mut Document, layer: &str, name: &str, x: f64) {
    if layer != DEFAULT_LAYER {
        apply(d, json!([{"op":"activate_layer","name":layer}]));
    }
    apply(
        d,
        json!([{"op":"place_reference_image","name":name,"origin":[x,0.,0.],
        "u":[1.,0.,0.],"v":[0.,0.5,0.],
        "image":{"pixels":[2,1],"metres":[1,0.5],"rgba":"/wAAfwAA/wA="}}]),
    );
    if layer != DEFAULT_LAYER {
        apply(d, json!([{"op":"activate_layer","name":"Layer 0"}]));
    }
}

#[test]
fn layer_merge_carriers_grouped_and_free_images_keep_explicit_default_and_texture() {
    let mut d = model();
    picture(&mut d, "Target", "East", 0.);
    picture(&mut d, "Source", "West", 2.);
    apply(
        &mut d,
        json!([{"op":"group_reference_images","materials":["East","West"]}]),
    );
    picture(&mut d, DEFAULT_LAYER, "North", 4.);
    picture(&mut d, "Source", "South", 6.);
    picture(&mut d, "Target", "Existing", 8.);
    let bytes = d.export_fm();
    for target in ["Target", DEFAULT_LAYER] {
        let mut doc = Document::from_fm(&bytes).unwrap();
        let r = verify(&mut doc, target);
        assert!(r.events[0].changes.reference_images_changed);
        assert_eq!(doc.reference_images()[0].layer, DEFAULT_LAYER);
        assert_eq!(doc.reference_images()[1].layer, target);
        assert_eq!(doc.reference_images()[2].layer, "Target");
    }
    apply(
        &mut d,
        json!([{"op":"set_reference_lock","material":"South","locked":true}]),
    );
    blocked(&mut d);
}

#[test]
fn layer_merge_carriers_reject_blocked_occurrences_parents_and_hidden_faces() {
    let mut d = model();
    let ids = shared(&mut d);
    // The second instance does not carry Source, but its shared definition does.
    apply(
        &mut d,
        json!([{"op":"edit_objects","targets":[{"id":ids[1]}],"edit":{"op":"set_hidden","hidden":true}}]),
    );
    blocked(&mut d);
    assert!(request(&mut d, Action::Undo, Access::OWNER, json!([])).ok);
    group_shared(&mut d, &ids);
    apply(
        &mut d,
        json!([{"op":"set_layer_state","name":"Parent","locked":true}]),
    );
    blocked(&mut d);
    let mut d = model();
    apply(
        &mut d,
        json!([
            {"op":"rectangle","as":"panel","size":[2.,1.]},
            {"op":"edit_topology","target":{"ref":"panel"},"edit":{"kind":"set_attributes",
                "attributes":{"faces":[{"face":0,"layer":"Source","hidden":true}]}}}
        ]),
    );
    blocked(&mut d);
}
