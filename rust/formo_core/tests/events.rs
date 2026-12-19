// SPDX-License-Identifier: GPL-3.0-or-later
//! Filters never change transaction boundaries, cursor validity or model access.
use formo_api::{EventTopic::*, Outcome, Reply};
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

fn send(doc: &mut Document, action: &str, steps: Value) -> Reply {
    let req =
        json!({"version":1,"action":action,"unit":"mm","base":doc.status().revision,"steps":steps});
    doc.execute_json(Access::OWNER, &serde_json::to_vec(&req).unwrap())
}
fn checked(doc: &mut Document, action: &str, steps: Value) -> Reply {
    let result = send(doc, action, steps);
    assert!(result.ok, "{:?}", result.error);
    result
}
fn page(doc: &mut Document, rev: &str, limit: usize, filter: Value) -> Value {
    let answer = checked(
        doc,
        "query",
        json!([{"op":"changes_since","since":rev,"limit":limit,"filter":filter}]),
    );
    assert!(answer.events.is_empty());
    serde_json::to_value(&answer.results[0]).unwrap()
}

#[test]
fn filtered_page_tracks_the_last_examined_revision_even_without_matches() {
    let mut doc = Document::default();
    let start = doc.status().revision;
    let a = checked(
        &mut doc,
        "apply",
        json!([{"op":"box","size":[200,400,500]}]),
    );
    let uid = &a.events[0].changes.created[0];
    assert_eq!(
        a.events[0].changes.topics,
        [Objects, Geometry, Topology, Placements]
    );
    let b = checked(
        &mut doc,
        "apply",
        json!([{"op":"define_material","name":"Red","rgb":[200,0,0]},
        {"op":"paint","target":{"id":uid},"material":"Red"}]),
    );
    let c = checked(
        &mut doc,
        "apply",
        json!([{"op":"translate","target":{"id":uid},"delta":[1,2,3]}]),
    );
    assert_eq!(b.events[0].changes.topics, [Objects, Materials]);
    assert_eq!(c.events[0].changes.topics, [Objects, Placements]);
    let undo = checked(&mut doc, "undo", json!([]));
    let redo = checked(&mut doc, "redo", json!([]));
    assert_eq!(undo.events[0].changes.topics, c.events[0].changes.topics);
    let filter =
        json!({"topics":["placements"],"origins":["model"],"actions":["undo","redo"],"ids":[uid]});
    let quiet = page(&mut doc, &start, 3, filter.clone());
    assert_eq!(
        quiet,
        json!({"kind":"changes","items":[],"next":c.revision,"more":true})
    );
    let rest = page(&mut doc, quiet["next"].as_str().unwrap(), 3, filter);
    assert_eq!(
        rest,
        json!({"kind":"changes","items":[undo.events[0],redo.events[0]],"next":redo.revision,"more":false})
    );
    for miss in [
        json!({"origins":["menu"]}),
        json!({"ids":["unrelated"]}),
        json!({"topics":["definitions"]}),
    ] {
        assert_eq!(
            page(&mut doc, &start, 64, miss),
            json!({"kind":"changes","items":[],"more":false,"next":redo.revision})
        );
    }
    assert_eq!(
        page(&mut doc, &start, 64, json!({"topics":["materials"]}))["items"],
        json!(b.events)
    );
    assert_eq!(doc.status().revision, redo.revision);
}

#[test]
fn private_geometry_shared_topology_and_metadata_keep_complete_scoped_events() {
    let mut doc = Document::default();
    let first = checked(
        &mut doc,
        "apply",
        json!([{"op":"rectangle","as":"p","size":[2000,4000]},
        {"op":"make_component","target":{"ref":"p"}},
        {"op":"instance","target":{"ref":"p"},"origin":[3000,0,0],"as":"copy"},
        {"op":"read_meshes","targets":[{"ref":"p"}]}]),
    );
    let ch = &first.events[0].changes;
    assert_eq!(
        ch.topics,
        [Objects, Geometry, Topology, Definitions, Placements]
    );
    let Outcome::Meshes { instances, .. } = &first.results[3] else {
        panic!()
    };
    let steps = json!([{"op":"edit_topology","target":{"id":ch.created[0]},"expected":instances[0].handle,
                   "scope":{"kind":"definition","expected":2},
                   "edit":{"kind":"split_face","face":0,"vertices":[0,2]}},
                   {"op":"define_layer","name":"外墙"},
                   {"op":"set_document_data","plugin":"demo.watcher","value":{"project":"private"}}]);
    let dry = checked(&mut doc, "preview", steps.clone());
    assert!(dry.events.is_empty());
    let mut failed = steps.clone();
    failed
        .as_array_mut()
        .unwrap()
        .push(json!({"op":"get","target":{"id":"missing"}}));
    assert!(!send(&mut doc, "apply", failed).ok);
    assert_eq!(
        page(&mut doc, &first.revision, 16, json!({}))["items"],
        json!([])
    );
    let result = checked(&mut doc, "apply", steps);
    assert_eq!(
        result.events[0].changes.topics,
        [
            Objects,
            Geometry,
            Topology,
            Definitions,
            Layers,
            DocumentData
        ]
    );
    let view = page(
        &mut doc,
        &first.revision,
        1,
        json!({"ids":[ch.created[1]],"topics":["topology","layers"]}),
    );
    assert_eq!(view["items"], json!(result.events));
    assert_eq!(view["items"][0]["changes"]["updated"], json!(ch.created));
    assert!(!view.to_string().contains("private"));
}

#[test]
fn validate_filters_even_on_empty_pages_and_never_mask_gaps() {
    let mut doc = Document::default();
    let start = doc.status().revision;
    for filter in [
        json!({"actions":["apply","apply"]}),
        json!({"topics":["layers","layers"]}),
        json!({"origins":["model","model"]}),
        json!({"ids":[""]}),
        json!({"ids":["a","a"]}),
    ] {
        let reply = send(
            &mut doc,
            "query",
            json!([{"op":"changes_since","since":start,"filter":filter}]),
        );
        assert_eq!(reply.error.unwrap().code, "invalid_filter");
    }
    for bad in [
        json!({"actions":["preview"]}),
        json!({"origins":["plugin"]}),
        json!({"topics":["pointer"]}),
        json!({"all":true}),
    ] {
        let reply = send(
            &mut doc,
            "query",
            json!([{"op":"changes_since","since":start,"filter":bad}]),
        );
        assert_eq!(reply.error.unwrap().code, "invalid_request");
    }
    for i in 0..65 {
        checked(
            &mut doc,
            "apply",
            json!([{"op":"define_layer","name":format!("L{i}")}]),
        );
    }
    let reply = send(
        &mut doc,
        "query",
        json!([{"op":"changes_since","since":start,"filter":{"topics":["materials"]}}]),
    );
    assert_eq!(reply.error.unwrap().code, "resync_required");
}
