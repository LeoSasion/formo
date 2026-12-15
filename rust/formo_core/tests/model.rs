// SPDX-License-Identifier: GPL-3.0-or-later
use formo_api::{Action, Reply};
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

fn run(doc: &mut Document, action: &str, steps: Value) -> Reply {
    let r =
        json!({"version":1,"base":doc.status().revision,"action":action,"unit":"mm","steps":steps});
    doc.execute_json(Access::OWNER, &serde_json::to_vec(&r).unwrap())
}

fn recipe() -> Value {
    json!([
        {"op":"rectangle","size":[2000,3000],"as":"p"},
        {"op":"extrude","height":4000,"target":{"ref":"p"}},
        {"op":"translate","delta":[500,0,-2000],"target":{"ref":"p"}},
        {"op":"define_material","name":"砂岩","rgb":[235,198,162]},
        {"op":"paint","material":"砂岩","target":{"ref":"p"}},
        {"op":"measure","target":{"ref":"p"}}
    ])
}

#[test]
fn query_preview_validate_commit_and_history_use_one_plan() {
    let mut doc = Document::default();
    let start = doc.status();
    let empty = doc.export_fm();
    let valid = run(&mut doc, "validate", recipe());
    assert_eq!(valid, start);
    let dry = run(&mut doc, "preview", recipe());
    assert!(dry.ok && dry.events.is_empty());
    assert_eq!(dry.revision, start.revision);
    let results = json!(dry.results);
    assert_eq!(results[0]["object"]["id"], "preview:0");
    let geometry = json!({"vertices":8,"faces":6,"edges":12,
                          "bounds":[[0.5,0.0,-2.0],[2.5,3.0,2.0]]});
    assert_eq!(results[5]["geometry"], geometry);
    assert_eq!(doc.export_fm(), empty);
    assert_eq!(
        run(&mut doc, "undo", json!([])).error.unwrap().code,
        "history"
    );
    let applied = run(&mut doc, "apply", recipe());
    assert!(applied.ok);
    assert_eq!(applied.events.len(), 1);
    assert_eq!(applied.events[0].action, Action::Apply);
    let changes = applied.events[0].changes.clone();
    assert_eq!(changes.materials_added, ["砂岩"]);
    assert_eq!(changes.created.len(), 1);
    let id = &changes.created[0];
    assert!(!id.starts_with("preview:"));
    let saved = doc.export_fm();
    let file: Value = serde_json::from_slice(&saved).unwrap();
    assert_eq!(file["scene"]["groups"][0]["uid"], *id);
    let query = run(
        &mut doc,
        "query",
        json!([
            {"op":"measure","target":{"id":id}}, {"op":"list"}, {"op":"materials"}
        ]),
    );
    assert_eq!(json!(query.results)[0]["geometry"], geometry);
    assert_eq!(json!(query.results)[1]["items"][0]["material"], "砂岩");
    assert_eq!(
        json!(query.results)[2]["items"][0]["rgb"],
        json!([235, 198, 162])
    );
    let undo = run(&mut doc, "undo", json!([]));
    assert_eq!(undo.events[0].changes, changes.inverse());
    assert_eq!(doc.export_fm(), empty);
    assert_ne!(undo.revision, start.revision);
    let mut bad = recipe();
    bad.as_array_mut()
        .unwrap()
        .push(json!({"op":"rename","target":{"ref":"missing"},"name":"bad"}));
    let rejected = run(&mut doc, "apply", bad);
    assert!(rejected.results.is_empty() && rejected.events.is_empty());
    assert_eq!(rejected.error.unwrap().step, Some(6));
    assert_eq!(rejected.revision, undo.revision);
    assert_eq!(doc.export_fm(), empty);
    let redo = run(&mut doc, "redo", json!([]));
    assert_eq!(redo.events[0].changes, changes);
    assert_eq!(doc.export_fm(), saved);
}

#[test]
fn edits_overlay_pages_and_do_not_rebuild_history_on_failure() {
    let mut doc = Document::default();
    let first = run(&mut doc, "apply", recipe());
    let id = &first.events[0].changes.created[0];
    let saved = doc.export_fm();
    let steps = json!([
        {"op":"rename","target":{"id":id},"name":"A"},
        {"op":"translate","target":{"id":id},"delta":[500,0,0]},
        {"op":"box","name":"B","size":[100,200,300]},
        {"op":"list","limit":1},{"op":"list","limit":2,"offset":1},
        {"op":"list","offset":3},{"op":"get","target":{"id":id}}
    ]);
    let mut bad = steps.clone();
    bad.as_array_mut()
        .unwrap()
        .push(json!({"op":"define_material","name":"砂岩","rgb":[0,0,0]}));
    assert_eq!(
        run(&mut doc, "apply", bad).error.unwrap().code,
        "material_exists"
    );
    assert_eq!(doc.export_fm(), saved);
    let ok = run(&mut doc, "apply", steps);
    assert_eq!(
        &ok.events[0].changes.updated,
        &first.events[0].changes.created
    );
    let rows = json!(ok.results);
    assert_eq!(rows[3]["items"][0]["name"], "A");
    assert_eq!(rows[3]["items"][0], rows[6]["object"]);
    assert_eq!(rows[4]["items"][0]["name"], "B");
    assert_eq!(rows[4]["total"], 2);
    assert_eq!(rows[5]["items"], json!([]));
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.export_fm(), saved);
    assert!(run(&mut doc, "apply", json!([{"op":"box","size":[1,2,3]}])).ok);
    assert_eq!(
        run(&mut doc, "redo", json!([])).error.unwrap().code,
        "history"
    );
}

#[test]
fn stale_bases_permissions_and_malformed_wire_cannot_publish() {
    let mut doc = Document::default();
    let state = doc.status();
    for (request, code) in [
        (json!({"version":2,"action":"query"}), "version"),
        (
            json!({"version":1,"action":"apply","steps":recipe()}),
            "base_required",
        ),
        (
            json!({"version":1,"action":"apply","steps":recipe(),"base":"other-0"}),
            "conflict",
        ),
        (
            json!({"version":1,"action":"query","steps":recipe()}),
            "read_only",
        ),
        (
            json!({"version":1,"action":"query","allow_edit":true}),
            "invalid_request",
        ),
        (
            json!({"version":1,"action":"query","steps":[{"op":"get","target":{"id":"a","ref":"b"}}]}),
            "invalid_request",
        ),
        (
            json!({"version":1,"action":"query","steps":[{"op":"list","limit":101}]}),
            "limit",
        ),
        (
            json!({"version":1,"action":"preview","steps":[{"op":"box","size":[1,2,0.00001]}]}),
            "size",
        ),
        (
            json!({"version":1,"action":"preview","steps":[{"op":"box","origin":[1e8,0,0],"size":[1,2,3]}]}),
            "precision",
        ),
        (
            json!({"version":1,"action":"preview","steps":[{"op":"box","as":"x","size":[1,1,1]},{"op":"rectangle","as":"x","size":[1,1]}]}),
            "duplicate_ref",
        ),
    ] {
        let reply = doc.execute_json(Access::OWNER, request.to_string().as_bytes());
        assert_eq!(reply.error.unwrap().code, code);
        assert_eq!(doc.status(), state);
    }
    let r = json!({"version":1,"action":"apply","steps":recipe(),"base":state.revision});
    for access in [
        Access::READ,
        Access {
            resources: false,
            ..Access::OWNER
        },
        Access::default(),
    ] {
        assert_eq!(
            doc.execute_json(access, r.to_string().as_bytes())
                .error
                .unwrap()
                .code,
            "permission"
        );
    }
    assert_eq!(doc.status(), state);
}
