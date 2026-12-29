// SPDX-License-Identifier: GPL-3.0-or-later
use formo_api::{Action, EventEntry, EventSource, Reply, Request, DEFAULT_LAYER};
use formo_core::model::{Access, Document, LayerUsage, RequestControl};
use serde_json::{json, Value};
use std::collections::HashSet;

fn apply(doc: &mut Document, steps: Value) -> Reply {
    let mut request = Request::new(Action::Apply);
    request.base = Some(doc.status().revision);
    request.steps = serde_json::from_value(steps).unwrap();
    let reply = doc.execute_from(
        Access::OWNER,
        request,
        &RequestControl::default(),
        &EventSource {
            entry: EventEntry::Workbench,
            ..Default::default()
        },
    );
    assert!(reply.ok, "{reply:?}");
    assert_eq!(reply.events.len(), 1);
    reply
}

fn history(doc: &mut Document, action: Action) {
    let mut request = Request::new(action);
    request.base = Some(doc.status().revision);
    let reply = doc.execute(Access::OWNER, request);
    assert!(reply.ok, "{reply:?}");
    assert_eq!(reply.events.len(), 1);
}

fn check(doc: &Document, used: &[&str], held: &[&str]) {
    let before = doc.status();
    let bytes = doc.export_fm();
    let names = |rows: &[&str]| rows.iter().map(|s| s.to_string()).collect::<HashSet<_>>();
    let LayerUsage {
        used: actual,
        held: saved,
    } = doc.layer_usage();
    let mut expected = names(used);
    expected.insert(DEFAULT_LAYER.into());
    assert_eq!(actual, expected);
    assert_eq!(saved, names(held));
    assert_eq!(doc.status(), before);
    assert_eq!(doc.export_fm(), bytes);
    let opened = Document::from_fm(&bytes).unwrap();
    let after = opened.layer_usage();
    assert_eq!(after.used, actual);
    assert_eq!(after.held, saved);
    assert_eq!(opened.export_fm(), bytes);
}

#[test]
fn saved_masks_are_independent_of_live_layer_flags_and_follow_rename_history() {
    let mut d = Document::default();
    check(&d, &[], &[]);
    apply(
        &mut d,
        json!([
            {"op":"define_layer","name":"Draw"},
            {"op":"define_layer","name":"Locked"},
            {"op":"define_layer","name":"Future"},
            {"op":"define_layer","name":"Walls"},
            {"op":"activate_layer","name":"Walls"},
            {"op":"rectangle","size":[3.,2.]},
            {"op":"activate_layer","name":"Draw"},
            {"op":"set_layer_state","name":"Locked","locked":true},
            {"op":"set_layer_state","name":"Walls","visible":false},
            {"op":"set_layer_state","name":"Future","visible":false}
        ]),
    );
    check(&d, &["Walls"], &[]);
    apply(
        &mut d,
        json!([{"op":"edit_scene","edit":{"kind":"add","name":"Plan",
            "camera":{"target":[0,1,2],"distance":8.25,"yaw":0.1,"pitch":0.4,"fov_deg":45.,
                      "perspective":true,"two_point":true,"shift_y":0.2}
        }}]),
    );
    apply(
        &mut d,
        json!([
            {"op":"set_layer_state","name":"Future","visible":true},
            {"op":"set_layer_state","name":"Walls","visible":true}
        ]),
    );
    check(&d, &["Walls"], &["Walls", "Future"]);
    apply(
        &mut d,
        json!([{"op":"rename_layer","name":"Walls","new_name":"Shell"}]),
    );
    check(&d, &["Shell"], &["Shell", "Future"]);
    history(&mut d, Action::Undo);
    check(&d, &["Walls"], &["Walls", "Future"]);
    history(&mut d, Action::Redo);
    check(&d, &["Shell"], &["Shell", "Future"]);
}

#[test]
fn nested_shared_edges_faces_and_each_placement_count_under_blocked_layers() {
    let mut d = Document::default();
    let made = apply(
        &mut d,
        json!([
            {"op":"define_layer","name":"Group"},
            {"op":"define_layer","name":"Edge"},
            {"op":"define_layer","name":"Face"},
            {"op":"define_layer","name":"First"},
            {"op":"define_layer","name":"Second"},
            {"op":"rectangle","as":"p","size":[1.,2.]},
            {"op":"edit_topology","target":{"ref":"p"},"edit":{"kind":"set_attributes","attributes":{
                "edges":[{"edge":0,"layer":"Edge"}],"faces":[{"face":0,"layer":"Face"}]}}},
            {"op":"make_component","target":{"ref":"p"}},
            {"op":"instance","target":{"ref":"p"},"as":"q","origin":[3.,0.,0.]},
            {"op":"assign_layer","target":{"ref":"p"},"layer":"First"},
            {"op":"assign_layer","target":{"ref":"q"},"layer":"Second"},
            {"op":"activate_layer","name":"Group"}
        ]),
    );
    let ids = &made.events[0].changes.created;
    let mut request = Request::new(Action::Apply);
    request.base = Some(d.status().revision);
    request.steps =
        serde_json::from_value(json!([{"op":"group_objects","ids":ids,"name":"Pair"}])).unwrap();
    let grouped = d.execute_gesture(request);
    assert!(grouped.ok, "{grouped:?}");
    apply(
        &mut d,
        json!([
            {"op":"set_layer_state","name":"Group","visible":false},
            {"op":"set_layer_state","name":"Edge","locked":true},
            {"op":"set_layer_state","name":"Second","locked":true}
        ]),
    );
    check(&d, &["First", "Second", "Group", "Edge", "Face"], &[]);
}

#[test]
fn unplaced_component_keeps_its_face_layer_in_use() {
    let mut d = Document::default();
    let made = apply(
        &mut d,
        json!([
            {"op":"define_layer","name":"Retained"},
            {"op":"rectangle","as":"a","name":"Panel","size":[1.,2.]},
            {"op":"edit_topology","target":{"ref":"a"},"edit":{"kind":"set_attributes",
                "attributes":{"faces":[{"face":0,"layer":"Retained"}]}}},
            {"op":"make_component","target":{"ref":"a"}},
            {"op":"rectangle","as":"b","name":"Door","origin":[3.,0.,0.],"size":[1.,3.]},
            {"op":"make_component","target":{"ref":"b"}}
        ]),
    );
    let ids = &made.events[0].changes.created;
    let reply = d.replace_components(&d.status().revision, &ids[..1], &ids[1]);
    assert!(reply.ok, "{reply:?}");
    assert_eq!(d.kept_components().count(), 1);
    check(&d, &["Retained"], &[]);
}

fn activate_new(doc: &mut Document, layer: &str) {
    apply(
        doc,
        json!([
            {"op":"define_layer","name":layer},
            {"op":"activate_layer","name":layer}
        ]),
    );
}

#[test]
fn drafting_entities_and_loose_or_grouped_pictures_retain_their_layers() {
    let mut d = Document::default();
    let made = apply(&mut d, json!([{"op":"rectangle","size":[3.,2.]}]));
    let id = &made.events[0].changes.created[0];
    activate_new(&mut d, "Measurements");
    apply(
        &mut d,
        json!([{"op":"add_dimension","target":{"id":id},
        "binding":{"kind":"span","axis":"x"},"offset":[0.,0.25,0.]}]),
    );
    activate_new(&mut d, "Guides");
    apply(&mut d, json!([{"op":"add_guide","point":[1.,0.,0.]}]));
    activate_new(&mut d, "Text");
    apply(
        &mut d,
        json!([{"op":"edit_leader","edit":{"kind":"place",
        "anchor":[2.,1.,0.],"at":[1.5,0.75,0.],"text":"Facade"}}]),
    );
    activate_new(&mut d, "Cuts");
    apply(
        &mut d,
        json!([{"op":"edit_section","edit":{"kind":"place",
        "plane":{"origin":[0.,0.,1.],"normal":[0.,0.,1.]}}}]),
    );
    for (layer, name, x) in [("East", "Scan A", 0.), ("West", "Scan B", 2.)] {
        activate_new(&mut d, layer);
        apply(
            &mut d,
            json!([{"op":"place_reference_image","name":name,"origin":[x,0.,0.],
            "u":[1.,0.,0.],"v":[0.,0.5,0.],
            "image":{"pixels":[2,1],"metres":[1,0.5],"rgba":"/wAAfwAA/wA="}}]),
        );
    }
    let expected = ["Measurements", "Guides", "Text", "Cuts", "East", "West"];
    check(&d, &expected, &[]);
    // Distinct image layers force the outer group onto the default layer.
    apply(
        &mut d,
        json!([{"op":"group_reference_images","materials":["Scan A","Scan B"]}]),
    );
    assert!(d.reference_images().is_empty());
    apply(
        &mut d,
        json!([
            {"op":"set_layer_state","name":"Cuts","visible":false},
            {"op":"set_layer_state","name":"West","locked":true}
        ]),
    );
    check(&d, &expected, &[]);
}
