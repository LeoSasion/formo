// SPDX-License-Identifier: GPL-3.0-or-later
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

const CONFIRMED: Access = Access {
    remove: true,
    ..Access::OWNER
};

fn call(doc: &mut Document, grant: Access, action: &str, steps: Value) -> formo_api::Reply {
    let req = json!({"version":1, "unit":"mm", "action":action,
        "base":doc.status().revision, "steps":steps});
    doc.execute_json(grant, &serde_json::to_vec(&req).unwrap())
}

fn ok(doc: &mut Document, action: &str, steps: Value) -> Value {
    let reply = call(doc, CONFIRMED, action, steps);
    assert!(reply.ok, "{:?}", reply.error);
    json!(reply)
}

fn reject(doc: &mut Document, grant: Access, action: &str, steps: Value, code: &str) {
    let before = doc.export_fm();
    let revision = doc.status().revision;
    let reply = call(doc, grant, action, steps);
    assert!(
        !reply.ok && reply.events.is_empty() && reply.results.is_empty(),
        "{reply:?}"
    );
    assert_eq!(reply.error.unwrap().code, code);
    assert_eq!(doc.status().revision, revision);
    assert_eq!(doc.export_fm(), before);
}

fn building() -> (Document, Vec<String>) {
    let bytes = include_bytes!("../../../tests/data/standalone/revised-building.fm");
    let file: Value = serde_json::from_slice(bytes).unwrap();
    let ids = file["scene"]["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["uid"].as_str().unwrap().to_string())
        .collect();
    (Document::from_fm(bytes).unwrap(), ids)
}

fn remove(ids: Value) -> Value {
    json!([{"op":"remove_objects", "ids":ids}])
}

#[test]
fn every_subset_preserves_survivor_order_indexes_and_both_history_directions() {
    let mut doc = Document::default();
    let make = Value::Array(
        (0..6)
            .map(|i| json!({"op":"box","size":[100+i,100,100]}))
            .collect(),
    );
    let reply = ok(&mut doc, "apply", make);
    let ids = reply["events"][0]["changes"]["created"].as_array().unwrap();
    let before = doc.export_fm();
    for mask in 1usize..64 {
        let selected = |i: usize| mask & (1usize << i) != 0;
        let removed: Vec<_> = (0..6)
            .rev()
            .filter(|&i| selected(i))
            .map(|i| &ids[i])
            .collect();
        let keep: Vec<_> = (0..6).filter(|&i| !selected(i)).map(|i| &ids[i]).collect();
        let applied = ok(&mut doc, "apply", remove(json!(removed)));
        assert_eq!(
            applied["results"][0],
            json!({"kind":"removed","ids":removed})
        );
        assert_eq!(applied["events"][0]["changes"]["removed"], json!(removed));
        let after = doc.export_fm();
        assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
        let file: Value = serde_json::from_slice(&after).unwrap();
        let order: Vec<_> = file["scene"]["groups"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| &g["uid"])
            .collect();
        assert_eq!(order, keep);
        for (i, id) in ids.iter().enumerate() {
            let get = json!([{"op":"get","target":{"id":id}}]);
            if selected(i) {
                reject(&mut doc, Access::READ, "query", get, "not_found");
            } else {
                assert_eq!(
                    ok(&mut doc, "query", get)["results"][0]["object"]["id"],
                    *id
                );
            }
        }
        for _ in 0..2 {
            let undo = ok(&mut doc, "undo", json!([]));
            assert_eq!(undo["events"][0]["changes"]["created"], json!(removed));
            assert_eq!(doc.export_fm(), before);
            let redo = ok(&mut doc, "redo", json!([]));
            assert_eq!(
                redo["events"][0]["changes"],
                applied["events"][0]["changes"]
            );
            assert_eq!(doc.export_fm(), after);
        }
        ok(&mut doc, "undo", json!([]));
        assert_eq!(doc.export_fm(), before);
    }
}

#[test]
fn removing_a_wall_and_one_instance_keeps_all_four_dimensions_and_the_view() {
    let (mut doc, ids) = building();
    let before = doc.export_fm();
    let query =
        json!([{"op":"list_dimensions","limit":10},{"op":"measure","target":{"id":ids[6]}}]);
    let measured = ok(&mut doc, "query", query.clone())["results"].clone();
    let origin = doc.status().revision;
    let selected = json!([ids[7], ids[2]]);
    let req = remove(selected.clone());
    for action in ["validate", "preview"] {
        let preview = call(&mut doc, Access::READ, action, req.clone());
        assert!(
            preview.ok && preview.events.is_empty(),
            "{:?}",
            preview.error
        );
        assert_eq!(doc.status().revision, origin);
        assert_eq!(doc.export_fm(), before);
    }
    let result = ok(&mut doc, "apply", req);
    let changes = &result["events"][0]["changes"];
    assert_eq!(changes["removed"], selected);
    assert_eq!(
        changes["topics"],
        json!([
            "objects",
            "geometry",
            "topology",
            "definitions",
            "placements",
            "materials",
            "layers",
            "dimensions"
        ])
    );
    assert_eq!(changes["definitions"][0]["prototype_id"], ids[5]);
    assert_eq!(changes["definitions"][0]["membership"], true);
    let bytes = doc.export_fm();
    let mut reopened = Document::from_fm(&bytes).unwrap();
    assert_eq!(
        ok(&mut reopened, "query", query.clone())["results"],
        measured
    );
    assert_eq!(ok(&mut doc, "query", query)["results"], measured);
    let saved: Value = serde_json::from_slice(&bytes).unwrap();
    let start: Value = serde_json::from_slice(&before).unwrap();
    for key in ["views", "camera", "layers", "materials", "ifc_namespace"] {
        assert_eq!(saved["scene"][key], start["scene"][key]);
    }
    let replay = ok(
        &mut doc,
        "query",
        json!([{"op":"changes_since","since":origin}]),
    );
    assert_eq!(replay["results"][0]["items"][0]["changes"], *changes);
    ok(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), before);
    reject(&mut doc, Access::OWNER, "redo", json!([]), "permission");
    reject(
        &mut doc,
        CONFIRMED,
        "apply",
        remove(json!([ids[3], ids[6]])),
        "object_in_use",
    );
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), bytes);
}

#[test]
fn exact_targets_require_a_separate_confirmation_and_protected_items_stop_the_set() {
    let (mut doc, ids) = building();
    let step = remove(json!([ids[3], ids[7]]));
    for grant in [
        Access::OWNER,
        Access::READ,
        CONFIRMED.intersect(Access::OWNER),
    ] {
        reject(&mut doc, grant, "apply", step.clone(), "permission");
    }
    reject(
        &mut doc,
        CONFIRMED,
        "apply",
        json!([step[0], {"op":"list","limit":10}]),
        "invalid_request",
    );
    reject(&mut doc, CONFIRMED, "apply", remove(json!([])), "limit");
    reject(
        &mut doc,
        CONFIRMED,
        "apply",
        remove(json!(vec![&ids[3]; 256])),
        "limit",
    );
    for (id, code) in [
        (&ids[3], "duplicate_target"),
        (&ids[1], "object_in_use"),
        (&ids[5], "definition_conflict"),
        (&ids[0], "object_in_use"),
    ] {
        reject(
            &mut doc,
            CONFIRMED,
            "apply",
            remove(json!([ids[3], id])),
            code,
        );
    }
    reject(
        &mut doc,
        CONFIRMED,
        "apply",
        remove(json!([ids[3], "missing"])),
        "not_found",
    );
    ok(
        &mut doc,
        "apply",
        json!([{"op":"set_layer_state","name":"结构","locked":true}]),
    );
    reject(&mut doc, CONFIRMED, "apply", step, "locked");
}

#[test]
fn plugin_metadata_and_unversioned_payloads_are_preserved_without_inference() {
    for typed in [true, false] {
        let (mut doc, ids) = building();
        let mut put = json!({"op":"set_document_data","plugin":"fixture","value":{"note":ids[3]}});
        if typed {
            put["schema"] = json!({"to":{"version":1,"objects":[{"id":ids[7]}]}});
        }
        ok(&mut doc, "apply", json!([put]));
        let mut doc = Document::from_fm(&doc.export_fm()).unwrap();
        reject(
            &mut doc,
            CONFIRMED,
            "apply",
            remove(json!([ids[3], ids[7]])),
            if typed {
                "object_in_use"
            } else {
                "protected_record"
            },
        );
        if typed {
            let before: Value = serde_json::from_slice(&doc.export_fm()).unwrap();
            ok(&mut doc, "apply", remove(json!([ids[3]])));
            let after: Value = serde_json::from_slice(&doc.export_fm()).unwrap();
            assert_eq!(
                before["scene"]["plugin_data"],
                after["scene"]["plugin_data"]
            );
            Document::from_fm(&doc.export_fm()).unwrap();
        }
    }
}

#[test]
fn a_cross_scope_definition_still_belongs_to_the_first_instance_after_compaction() {
    let mut doc = Document::default();
    let start = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"box","size":[1,2,3]},
            {"op":"box","size":[4,5,6]},
            {"op":"box","size":[200,300,3600],"as":"post"},
            {"op":"make_component","target":{"ref":"post"}},
            {"op":"place_assembly","name":"hall","children":[{"op":"instance","target":{"ref":"post"}}]},
            {"op":"instance","target":{"ref":"post"},"origin":[5000,0,0]},
            {"op":"box","size":[20,30,40]}
        ]),
    );
    let ids = &start["events"][0]["changes"]["created"];
    let pivot = json!({"id":ids[2]});
    let assembly = json!({"id":ids[3]});
    let instance = json!({"id":ids[4]});
    ok(
        &mut doc,
        "apply",
        json!([{"op":"make_unique","target":pivot}]),
    );
    let before = doc.export_fm();
    for working in [&mut doc, &mut Document::from_fm(&before).unwrap()] {
        let q = json!([{"op":"measure","target":assembly},{"op":"measure","target":instance}]);
        let prior = ok(working, "query", q.clone());
        reject(
            working,
            CONFIRMED,
            "apply",
            remove(json!([ids[3]])),
            "placement",
        );
        reject(
            working,
            CONFIRMED,
            "apply",
            remove(json!([ids[4]])),
            "definition_conflict",
        );
        let selection = remove(json!([ids[0], ids[1]]));
        ok(working, "apply", selection);
        let saved = working.export_fm();
        let mut reopened = Document::from_fm(&saved).unwrap();
        let stored: Value = serde_json::from_slice(&saved).unwrap();
        let rows = &stored["scene"]["groups"];
        assert_eq!(rows[1]["children"][0]["proto"], rows[2]["proto"]);
        assert!(rows[2]["proto"].is_number());
        assert_eq!(stored["scene"]["protos"].as_array().unwrap().len(), 4);
        assert_eq!(ok(&mut reopened, "query", q)["results"], prior["results"]);
        ok(working, "undo", json!([]));
        assert_eq!(working.export_fm(), before);
        ok(working, "redo", json!([]));
        assert_eq!(working.export_fm(), saved);
    }
}

#[test]
fn native_rim_numbers_must_survive_removal_of_a_different_placement() {
    let mut doc = Document::default();
    let result = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"box","size":[200,20,50]},
            {"op":"cylinder","radius":200,"height":2000,"segments":48},
            {"op":"box","size":[300,20,50]}
        ]),
    );
    let ids = &result["events"][0]["changes"]["created"];
    reject(
        &mut doc,
        CONFIRMED,
        "apply",
        remove(json!([ids[2], ids[0]])),
        "protected_curve",
    );
    ok(&mut doc, "apply", remove(json!([ids[2]])));
    let mut doc = Document::from_fm(&doc.export_fm()).unwrap();
    ok(&mut doc, "apply", remove(json!([ids[1], ids[0]])));
    Document::from_fm(&doc.export_fm()).unwrap();
}

#[test]
fn cancellation_plugin_source_and_obsolete_revision_cannot_publish_removal() {
    use formo_api::{EventEntry, EventSource};
    use formo_core::model::RequestControl;
    let (mut doc, ids) = building();
    let before = doc.export_fm();
    let request: formo_api::Request = serde_json::from_value(json!({
        "version":1,"action":"apply","base":doc.status().revision,"steps":remove(json!([ids[7]]))
    }))
    .unwrap();
    let stop = RequestControl::default();
    assert!(stop.cancel());
    let reply = doc.execute_controlled(CONFIRMED, request.clone(), &stop);
    assert_eq!(reply.error.unwrap().code, "cancelled");
    let source = EventSource {
        entry: EventEntry::Mcp,
        plugin_command: Some("example.cut".into()),
    };
    let reply = doc.execute_from(
        CONFIRMED,
        request.clone(),
        &RequestControl::default(),
        &source,
    );
    assert_eq!(reply.error.unwrap().code, "permission");
    assert_eq!(doc.export_fm(), before);
    ok(
        &mut doc,
        "apply",
        json!([{"op":"box","size":[200,150,300]}]),
    );
    let prior = doc.export_fm();
    let reply = doc.execute(CONFIRMED, request);
    assert_eq!(reply.error.unwrap().code, "conflict");
    assert_eq!(doc.export_fm(), prior);
}

#[test]
fn complete_top_level_family_is_allowed_only_if_every_occurrence_is_explicit() {
    let mut doc = Document::default();
    let created = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"box","size":[300,200,3000],"as":"c"},
            {"op":"make_component","target":{"ref":"c"}},
            {"op":"instance","target":{"ref":"c"},"origin":[4000,0,0]},
            {"op":"instance","target":{"ref":"c"},"origin":[8000,0,0]},
            {"op":"box","size":[1000,200,3000]}
        ]),
    );
    let ids = &created["events"][0]["changes"]["created"];
    let before = doc.export_fm();
    reject(
        &mut doc,
        CONFIRMED,
        "apply",
        remove(json!([ids[0], ids[2]])),
        "definition_conflict",
    );
    let done = ok(&mut doc, "apply", remove(json!([ids[2], ids[0], ids[1]])));
    let changes = &done["events"][0]["changes"];
    assert_eq!(changes["removed"], json!([ids[2], ids[0], ids[1]]));
    assert_eq!(changes["definitions"].as_array().unwrap().len(), 1);
    assert_eq!(changes["definitions"][0]["geometry"], true);
    let stored = doc.export_fm();
    let mut opened = Document::from_fm(&stored).unwrap();
    let list = ok(&mut opened, "query", json!([{"op":"list"}]));
    let items = &list["results"][0]["items"];
    assert_eq!(items.as_array().unwrap().len(), 1);
    assert_eq!(items[0]["id"], ids[3]);
    ok(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), before);
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), stored);
}
