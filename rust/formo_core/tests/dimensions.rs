// SPDX-License-Identifier: GPL-3.0-or-later
//! Workbench FM v1. The first two components coincide. Only the second is measured.
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

const MEASURED: &[u8] = include_bytes!("../../../examples/model/measured.fm");

fn run(doc: &mut Document, action: &str, steps: Value) -> Value {
    let body =
        json!({"action":action,"version":1,"unit":"mm","base":doc.status().revision,"steps":steps});
    json!(doc.execute_json(Access::OWNER, &serde_json::to_vec(&body).unwrap()))
}

fn read(doc: &Document) -> Value {
    let bytes = doc.export_fm();
    let reopened = Document::from_fm(&bytes).unwrap();
    assert_eq!(bytes, reopened.export_fm());
    serde_json::from_slice(&bytes).unwrap()
}

#[test]
fn drawing_preserves_attached_dimension_fields_and_bindings() {
    let mut file: Value = serde_json::from_slice(MEASURED).unwrap();
    let row = &mut file["scene"]["dimensions"][0];
    row["axis"] = json!("z");
    row["text"] = json!("高度 <>");
    let mut doc = Document::from_fm(&serde_json::to_vec(&file).unwrap()).unwrap();
    let saved = doc.export_fm();
    doc.bind_drawing(formo_core::model::display::DrawingLimits {
        placements: 100,
        triangles: 1000,
        edges: 1000,
    })
    .unwrap();
    let drawing = doc.window_drawing().unwrap();
    let line = &drawing.dimensions[0];
    assert_eq!(line.anchors, [[0., 0., 0.], [0., 0., 2.]]);
    assert_eq!(line.offset, [0., -0.5, 0.]);
    assert_eq!(line.axis.as_deref(), Some("z"));
    assert_eq!(line.layer.as_deref(), Some("二层"));
    assert_eq!(line.text.as_deref(), Some("高度 <>"));
    assert_eq!(doc.dimension_bindings(0), Some([true, true]));
    assert_eq!(doc.export_fm(), saved);
}

#[test]
fn mixed_dimensions_ride_only_the_measured_occurrence_and_guard_deletion() {
    let mut doc = Document::from_fm(MEASURED).unwrap();
    let fixed =
        json!({"op":"add_fixed_dimension","points":[[0,0,0],[3000,0,0]],"offset":[0,750,0]});
    assert_eq!(run(&mut doc, "apply", json!([fixed]))["ok"], true);
    let before = read(&doc);
    let scene = &before["scene"];
    let n = scene["dimensions"].as_array().unwrap().len() - 1;
    let measured = &scene["groups"][1]["uid"];
    let other = &scene["groups"][0]["uid"];
    let shift = |id: &Value| json!({"op":"edit_objects","targets":[{"id":id}],"edit":{"op":"translate","delta":[125,0,0]}});
    let dims =
        json!({"op":"edit_dimension","edit":{"kind":"move","indices":[0,n],"delta":[125,0,0]}});
    let send = |doc: &mut Document, action: &str, steps: Value, remove: bool, ok: bool| {
        let original = doc.export_fm();
        let status = doc.status();
        let req = serde_json::from_value(
            json!({"version":1,"action":action,"unit":"mm","base":status.revision,"steps":steps}),
        )
        .unwrap();
        let reply = doc.execute_from(
            Access {
                remove,
                ..Access::OWNER
            },
            req,
            &Default::default(),
            &formo_api::EventSource {
                entry: formo_api::EventEntry::Workbench,
                ..Default::default()
            },
        );
        assert_eq!(reply.ok, ok, "{reply:?}");
        if !ok || action == "preview" {
            assert_eq!(doc.status(), status);
            assert_eq!(doc.export_fm(), original);
            assert!(reply.events.is_empty());
        } else {
            assert_eq!(reply.events.len(), 1);
            assert!(json!(reply.events[0].changes)["topics"]
                .as_array()
                .unwrap()
                .contains(&json!("dimensions")));
        }
    };
    let invalid =
        json!({"op":"edit_dimension","edit":{"kind":"move","indices":[0],"delta":[0,125,0]}});
    send(
        &mut doc,
        "apply",
        json!([shift(measured), invalid]),
        false,
        false,
    );
    send(
        &mut doc,
        "apply",
        json!([shift(measured), dims, dims]),
        false,
        false,
    );
    // Moving the unmeasured occurrence cannot carry either endpoint. The
    // final line would collapse onto its measured edge after geometry staging.
    let mut collapse = json!([shift(other), dims]);
    for step in collapse.as_array_mut().unwrap() {
        step["edit"]["delta"] = json!([0, 500, 0]);
    }
    for action in ["preview", "apply"] {
        send(&mut doc, action, collapse.clone(), false, false);
    }
    send(&mut doc, "apply", json!([shift(other), dims]), false, true);
    let stationary = read(&doc);
    let source = &scene["dimensions"][0];
    let stationary = &stationary["scene"]["dimensions"][0];
    assert_eq!(stationary["a"], source["a"]);
    assert_ne!(stationary["offset"], source["offset"]);
    send(&mut doc, "undo", json!([]), false, true);
    for action in ["preview", "apply"] {
        send(
            &mut doc,
            action,
            json!([shift(measured), dims]),
            false,
            true,
        );
    }
    let moved = read(&doc);
    let rows = &moved["scene"]["dimensions"];
    assert_eq!(rows[0]["offset"], source["offset"]);
    assert_eq!(rows[0]["a"], json!([0.125, 0., 0.]));
    assert_eq!(rows[n]["a"], json!([0.125, 0., 0.]));
    send(&mut doc, "undo", json!([]), false, true);
    assert_eq!(read(&doc), before);
    send(&mut doc, "redo", json!([]), false, true);
    assert_eq!(read(&doc), moved);
    let remove = json!({"op":"remove_objects","ids":[measured]});
    let erase = |index| json!({"op":"edit_dimension","edit":{"kind":"remove","indices":[index]}});
    send(&mut doc, "apply", json!([erase(n), remove]), true, false);
    send(&mut doc, "apply", json!([erase(0), remove]), false, false);
    send(
        &mut doc,
        "apply",
        json!([erase(0), shift(measured)]),
        true,
        false,
    );
    send(&mut doc, "apply", json!([erase(0), remove]), true, true);
    let reduced = read(&doc);
    assert_eq!(reduced["scene"]["dimensions"][n - 1], rows[n]);
    send(&mut doc, "undo", json!([]), false, true);
    assert_eq!(read(&doc), moved);
    send(&mut doc, "redo", json!([]), false, false);
    send(&mut doc, "redo", json!([]), true, true);
    assert_eq!(read(&doc), reduced);
}

#[test]
fn workbench_dimension_edits_keep_bindings_and_restore_removed_rows() {
    let mut doc = Document::from_fm(MEASURED).unwrap();
    let fixed =
        json!({"op":"add_fixed_dimension","points":[[0,0,0],[3000,0,0]],"offset":[0,750,0]});
    assert_eq!(run(&mut doc, "apply", json!([fixed, fixed]))["ok"], true);
    let before = read(&doc);
    let first = &before["scene"]["dimensions"][0];
    let n = before["scene"]["dimensions"].as_array().unwrap().len() - 1;
    let text = json!({"kind":"text","index":0,"text":"墙高 <> / <>"});
    let slide = json!({"kind":"move","indices":[0,n],"delta":[125,0,250]});
    let erase = json!({"kind":"remove","indices":[n,0]});
    let unauthorized = run(
        &mut doc,
        "apply",
        json!([{"op":"edit_dimension","edit":text}]),
    );
    assert_eq!(unauthorized["ok"], false);
    let send = |doc: &mut Document, action: &str, edit: Value, remove: bool, ok: bool| {
        let original = doc.export_fm();
        let status = doc.status();
        let steps = if edit.is_null() {
            json!([])
        } else {
            json!([{"op":"edit_dimension","edit":edit}])
        };
        let req = serde_json::from_value(
            json!({"version":1,"action":action,"unit":"mm","base":status.revision,"steps":steps}),
        )
        .unwrap();
        let reply = doc.execute_from(
            Access {
                remove,
                ..Access::OWNER
            },
            req,
            &Default::default(),
            &formo_api::EventSource {
                entry: formo_api::EventEntry::Workbench,
                ..Default::default()
            },
        );
        assert_eq!(reply.ok, ok, "{reply:?}");
        if !ok || action == "preview" {
            assert_eq!(doc.status(), status);
            assert_eq!(doc.export_fm(), original);
            assert!(reply.events.is_empty());
        } else {
            assert_eq!(reply.events.len(), 1);
            assert_eq!(
                json!(reply.events[0].changes)["topics"],
                json!(["dimensions"])
            );
        }
    };
    send(&mut doc, "preview", text.clone(), false, true);
    send(
        &mut doc,
        "apply",
        json!({"kind":"text","index":0,"text":"<>".repeat(33)}),
        false,
        false,
    );
    send(&mut doc, "apply", text, false, true);
    send(&mut doc, "apply", slide, false, true);
    let after = read(&doc);
    let rows = &after["scene"]["dimensions"];
    for k in ["anchors", "a", "b", "layer", "axis"] {
        assert_eq!(rows[0][k], first[k]);
    }
    assert_eq!(rows[0]["text"], "墙高 <> / <>");
    assert_eq!(rows[0]["offset"][2], first["offset"][2]);
    assert!(
        (rows[0]["offset"][0].as_f64().unwrap() - first["offset"][0].as_f64().unwrap() - 0.125)
            .abs()
            < 1e-6
    );
    assert_eq!(rows[n]["a"], json!([0.125, 0., 0.25]));
    assert_eq!(rows[n]["offset"], json!([0., 0.75, 0.]));
    send(
        &mut doc,
        "apply",
        json!({"kind":"move","indices":[n,n],"delta":[1,0,0]}),
        false,
        false,
    );
    send(&mut doc, "apply", erase.clone(), false, false);
    send(&mut doc, "apply", erase, true, true);
    let removed = read(&doc);
    let mut kept = rows.as_array().unwrap().clone();
    kept.remove(n);
    kept.remove(0);
    assert_eq!(removed["scene"]["dimensions"], json!(kept));
    send(&mut doc, "undo", Value::Null, false, true);
    assert_eq!(read(&doc), after);
    send(&mut doc, "redo", Value::Null, false, false);
    send(&mut doc, "redo", Value::Null, true, true);
    assert_eq!(read(&doc), removed);
    for _ in 0..3 {
        send(&mut doc, "undo", Value::Null, false, true);
    }
    assert_eq!(read(&doc), before);
    assert_eq!(
        run(
            &mut doc,
            "apply",
            json!([
                {"op":"define_layer","name":"Dimensions"},
                {"op":"activate_layer","name":"Dimensions"},fixed
            ])
        )["ok"],
        true
    );
    let original = before["scene"]["dimensions"][n]["layer"]
        .as_str()
        .unwrap_or(formo_api::DEFAULT_LAYER);
    assert_eq!(
        run(
            &mut doc,
            "apply",
            json!([{"op":"activate_layer","name":original},{"op":"set_layer_state","name":"Dimensions","locked":true}])
        )["ok"],
        true
    );
    send(
        &mut doc,
        "apply",
        json!({"kind":"move","indices":[0,n+1],"delta":[100,250,0]}),
        false,
        false,
    );
    send(
        &mut doc,
        "apply",
        json!({"kind":"remove","indices":[0,n+1]}),
        true,
        false,
    );
    send(
        &mut doc,
        "apply",
        json!({"kind":"text","index":n+1,"text":"Locked"}),
        false,
        false,
    );
}

#[test]
fn branching_preserves_a_measured_occurrence_and_rejects_stale_handles() {
    let mut doc = Document::from_fm(MEASURED).unwrap();
    let original = read(&doc);
    let scene = &original["scene"];
    let id = &scene["groups"][1]["uid"];
    let other = &scene["groups"][0]["uid"];
    let target = json!({"id":id});
    let inspect = json!({"op":"read_meshes","targets":[target, {"id":other}]});
    let before = run(&mut doc, "query", json!([inspect]));
    let handle = &before["results"][0]["instances"][0]["handle"];
    let split = json!({"op":"edit_topology","scope":{"kind":"instance"},"target":target,"expected":handle,
                "edit":{"kind":"split_edge","edge":0,"parameter":0.5}});
    let move_one = json!({"op":"translate","target":target,"delta":[0,0,250]});
    let plan = json!([split, move_one]);
    for action in ["validate", "preview"] {
        let dry = run(&mut doc, action, plan.clone());
        assert_eq!(dry["ok"], true, "{dry:?}");
        assert_eq!(dry["events"], json!([]));
        assert_eq!(read(&doc), original);
    }
    let failed = run(&mut doc, "apply", json!([split, move_one, split]));
    assert_eq!(failed["error"]["code"], "conflict");
    assert_eq!(failed["error"]["step"], 2);
    assert_eq!(failed["events"], json!([]));
    assert_eq!(read(&doc), original);
    let applied = run(&mut doc, "apply", plan);
    assert_eq!(applied["ok"], true, "{applied:?}");
    assert_eq!(applied["events"].as_array().unwrap().len(), 1);
    let done = read(&doc);
    let saved = &done["scene"];
    let dim = &saved["dimensions"][0];
    assert_eq!(dim["a"], json!([0., 0., 0.25]));
    assert_eq!(dim["b"], json!([0., 0., 2.25]));
    assert_ne!(saved["groups"][0]["proto"], saved["groups"][1]["proto"]);
    for side in ["a", "b"] {
        let binding = &dim["anchors"][side];
        assert_eq!(binding["path"], json!([id]));
        assert_eq!(binding["proto"], saved["groups"][1]["proto"]);
        assert_ne!(
            binding["proof"],
            scene["dimensions"][0]["anchors"][side]["proof"]
        );
    }
    let back = run(&mut doc, "undo", json!([]));
    assert_eq!(back["ok"], true);
    assert_eq!(read(&doc), original);
    assert_eq!(run(&mut doc, "redo", json!([]))["ok"], true);
    assert_eq!(read(&doc), done);
}

#[test]
fn a_valid_point_is_not_proof_of_ownership() {
    let file: Value = serde_json::from_slice(MEASURED).unwrap();
    let mut changed = file.clone();
    changed["scene"]["dimensions"][0]["anchors"]["a"]["path"][0] =
        file["scene"]["groups"][0]["uid"].clone();
    let mut other_endpoint = file.clone();
    other_endpoint["scene"]["dimensions"][0]["anchors"]["b"]["proof"] =
        file["scene"]["dimensions"][0]["anchors"]["a"]["proof"].clone();
    let mut missing = file.clone();
    missing["scene"]["dimensions"][0]["anchors"]
        .as_object_mut()
        .unwrap()
        .remove("a");
    for bad in [changed, other_endpoint, missing] {
        let result = Document::from_fm(&serde_json::to_vec(&bad).unwrap());
        assert_eq!(result.err().unwrap().code, "unsupported_document");
    }
}

#[test]
fn a_measured_courtyard_keeps_all_boundary_vertices_on_the_bottom() {
    let file = include_bytes!("../../../examples/model/measured-slab.fm");
    for single_batch in [false, true] {
        let mut doc = Document::from_fm(file).unwrap();
        let source = read(&doc);
        let target = json!({"id": source["scene"]["groups"][0]["uid"]});
        let fill = json!({"op":"fill_profile", "target":target});
        let raise = json!({"op":"extrude","height":250,"target":target});
        let mut ops = vec![];
        if single_batch {
            ops.push(fill);
        } else {
            assert_eq!(run(&mut doc, "apply", json!([fill]))["ok"], true);
            let flat = read(&doc);
            assert_eq!(source["scene"]["dimensions"], flat["scene"]["dimensions"]);
            doc = Document::from_fm(&doc.export_fm()).unwrap();
        }
        ops.push(raise.clone());
        let initial = read(&doc);
        let mut bad = ops.clone();
        bad.push(raise);
        let failed = run(&mut doc, "apply", json!(bad));
        assert_eq!(failed["error"]["code"], "not_rectangle");
        assert_eq!(failed["events"], json!([]));
        assert_eq!(read(&doc), initial);
        let applied = run(&mut doc, "apply", json!(ops));
        assert_eq!(applied["ok"], true, "{applied:?}");
        assert_eq!(applied["events"].as_array().unwrap().len(), 1);
        let saved = read(&doc);
        let original = source["scene"]["dimensions"].as_array().unwrap();
        let dims = saved["scene"]["dimensions"].as_array().unwrap();
        assert_eq!(original.len(), 9);
        assert_eq!(dims.len(), original.len());
        let mut remapped = false;
        for (a, b) in original.iter().zip(dims) {
            for side in ["a", "b"] {
                let old = &a["anchors"][side];
                let new = &b["anchors"][side];
                for field in ["path", "proto", "local"] {
                    assert_eq!(old[field], new[field]);
                }
                assert_eq!(a[side], b[side]);
                let changed = old["edge"] != new["edge"] || old["end"] != new["end"];
                assert_eq!(changed, old["proof"] != new["proof"]);
                remapped |= changed;
            }
        }
        assert!(remapped);
        assert_eq!(run(&mut doc, "undo", json!([]))["ok"], true);
        assert_eq!(read(&doc), initial);
        assert_eq!(run(&mut doc, "redo", json!([]))["ok"], true);
        assert_eq!(read(&doc), saved);
    }
}

fn span(target: Value, axis: &str, offset: [i32; 3]) -> Value {
    json!({"op":"add_dimension","target":target,"binding":{"kind":"span","axis":axis},"offset":offset})
}

fn listed(doc: &mut Document) -> Value {
    let query = run(doc, "query", json!([{"op":"list_dimensions","limit":50}]));
    assert_eq!(query["ok"], true, "{query}");
    query["results"][0].clone()
}

#[test]
fn identical_dimension_lines_preserve_both_occurrences_after_reopen_and_history() {
    let mut doc = Document::default();
    let steps = json!([
        {"op":"box","size":[500,500,2000],"as":"a"},
        {"op":"make_component","target":{"ref":"a"}},
        {"op":"instance","target":{"ref":"a"},"as":"b","origin":[0,0,0]},
        span(json!({"ref":"a"}), "z", [250,0,0]),
        span(json!({"ref":"b"}), "z", [250,0,0])
    ]);
    let reply = run(&mut doc, "apply", steps);
    assert_eq!(reply["ok"], true, "{reply}");
    let before = read(&doc);
    let scene = &before["scene"];
    let rows = &scene["dimensions"];
    assert_eq!(rows.as_array().unwrap().len(), 2);
    for key in ["a", "b", "offset"] {
        assert_eq!(rows[0][key], rows[1][key]);
    }
    let mut reopened = Document::from_fm(&doc.export_fm()).unwrap();
    let dims = listed(&mut reopened);
    for i in 0..2 {
        let id = &scene["groups"][i]["uid"];
        assert_eq!(dims["items"][i]["paths"], json!([[id], [id]]));
    }
    let shift = json!({"op":"translate","target":{"id":scene["groups"][1]["uid"]},"delta":[125,0,0]});
    assert_eq!(run(&mut reopened, "apply", json!([shift]))["ok"], true);
    let after = read(&reopened);
    let moved = &after["scene"]["dimensions"];
    assert_eq!(moved[0], rows[0]);
    for end in ["a", "b"] {
        assert_eq!(moved[1][end][0], rows[1][end][0].as_f64().unwrap() + 0.125);
        assert_eq!(moved[1]["anchors"][end], rows[1]["anchors"][end]);
    }
    assert_eq!(run(&mut reopened, "undo", json!([]))["ok"], true);
    assert_eq!(read(&reopened), before);
    assert_eq!(run(&mut reopened, "redo", json!([]))["ok"], true);
    assert_eq!(read(&reopened), after);
}

#[test]
fn a_dimension_created_with_its_instance_survives_detach_resize_and_reopening() {
    let mut doc = Document::default();
    let initial = doc.export_fm();
    let steps = json!([
        {"op":"box","size":[300,300,3200],"as":"post"},
        {"op":"make_component","target":{"ref":"post"}},
        {"op":"instance","target":{"ref":"post"},"as":"second","origin":[3300,0,0]},
        {"op":"define_layer","name":"标注"},
        {"op":"activate_layer","name":"标注"},
        span(json!({"ref":"second"}),"z",[450,0,0])
    ]);
    for action in ["validate", "preview"] {
        let r = run(&mut doc, action, steps.clone());
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(doc.export_fm(), initial);
        assert_eq!(r["events"], json!([]));
    }
    let applied = run(&mut doc, "apply", steps);
    assert_eq!(applied["ok"], true, "{applied}");
    let result = &applied["results"][5];
    let second = &applied["events"][0]["changes"]["created"][1];
    assert_eq!(result["handle"]["path"], json!([second]));
    assert_eq!(result["dimension"]["layer"], "标注");
    assert_eq!(listed(&mut doc)["items"][0], result["dimension"]);
    let before = read(&doc);
    let first = doc.export_fm();
    assert_eq!(run(&mut doc, "undo", json!([]))["ok"], true);
    assert_eq!(doc.export_fm(), initial);
    assert_eq!(listed(&mut doc)["total"], 0);
    assert_eq!(run(&mut doc, "redo", json!([]))["ok"], true);
    assert_eq!(doc.export_fm(), first);

    let mut reopened = Document::from_fm(&first).unwrap();
    let edit = json!([
        {"op":"make_unique","target":{"id":second}},
        {"op":"set_component_height","target":{"id":second},"expected":1,"height":3600}
    ]);
    let changed = run(&mut reopened, "apply", edit);
    assert_eq!(changed["ok"], true, "{changed}");
    let after = read(&reopened);
    let dim = &listed(&mut reopened)["items"][0];
    assert!(
        (dim["length_m"].as_f64().unwrap() - 3.6).abs() < 1e-6,
        "{dim}"
    );
    assert_eq!(dim["paths"], json!([[second], [second]]));
    for end in ["a", "b"] {
        let record = &after["scene"]["dimensions"][0]["anchors"][end];
        assert_eq!(record["proto"], after["scene"]["groups"][1]["proto"]);
        assert_ne!(record["proto"], after["scene"]["groups"][0]["proto"]);
    }
    assert_eq!(run(&mut reopened, "undo", json!([]))["ok"], true);
    assert_eq!(read(&reopened), before);
    assert_eq!(run(&mut reopened, "redo", json!([]))["ok"], true);
    assert_eq!(read(&reopened), after);
}

#[test]
fn attached_and_fixed_dimensions_validate_both_sources_and_round_trip_together() {
    let mut doc = Document::default();
    let result = run(
        &mut doc,
        "apply",
        json!([
            {"op":"rectangle","as":"a","size":[1000,1000]},
            {"op":"rectangle","as":"b","origin":[3000,0,0],"size":[1000,1000]},
            {"op":"read_meshes","targets":[{"ref":"a"},{"ref":"b"}]}
        ]),
    );
    assert_eq!(result["ok"], true, "{result}");
    let instances = &result["results"][2]["instances"];
    let a = &instances[0]["handle"];
    let b = &instances[1]["handle"];
    let attached = json!({"op":"add_dimension","target":{"id":a["path"][0]},
        "binding":{"kind":"between_vertices","expected":[a,b],"vertices":[0,0]},
        "offset":[0,500,0]});
    let fixed =
        json!({"op":"add_fixed_dimension","points":[[0,0,0],[3000,0,0]],"offset":[0,750,0]});
    let base = read(&doc);
    for i in 0..2 {
        let mut stale = attached.clone();
        stale["binding"]["expected"][i]["stamp"] = json!("stale");
        let failed = run(&mut doc, "apply", json!([fixed, stale]));
        assert_eq!(failed["error"]["code"], "stale", "{failed}");
        assert_eq!(failed["events"], json!([]));
        assert_eq!(read(&doc), base);
    }
    for mode in ["preview", "validate"] {
        let dry = run(&mut doc, mode, json!([fixed, attached]));
        assert_eq!(dry["ok"], true, "{dry}");
        assert_eq!(read(&doc), base);
    }
    let written = run(&mut doc, "apply", json!([fixed, attached]));
    assert_eq!(written["ok"], true, "{written}");
    assert_eq!(written["events"].as_array().unwrap().len(), 1);
    assert_eq!(written["results"][1]["second_handle"], *b);
    let saved = read(&doc);
    let dims = listed(&mut doc);
    assert_eq!(dims["items"][0]["paths"], json!([null, null]));
    assert_eq!(dims["items"][1]["paths"], json!([a["path"], b["path"]]));
    assert_eq!(dims["items"][0]["length_m"], 3.);
    assert_eq!(run(&mut doc, "undo", json!([]))["ok"], true);
    assert_eq!(read(&doc), base);
    assert_eq!(run(&mut doc, "redo", json!([]))["ok"], true);
    assert_eq!(read(&doc), saved);
}

#[test]
fn two_explicit_vertices_require_the_observed_graph_and_do_not_retarget() {
    let mut doc = Document::default();
    let created = run(
        &mut doc,
        "apply",
        json!([
            {"op":"linework","as":"guide","points":[[0,0,0],[1000,0,0],[1000,2000,0]]},
            {"op":"read_meshes","targets":[{"ref":"guide"}]}
        ]),
    );
    assert_eq!(created["ok"], true, "{created}");
    let handle = &created["results"][1]["instances"][0]["handle"];
    let target = json!({"id":handle["path"][0]});
    let bind = json!({"op":"add_dimension","target":target,"binding":{"kind":"vertices",
        "expected":handle,"vertices":[0,2]},"offset":[0,0,800]});
    let initial = doc.export_fm();
    let status = doc.status();
    let mut stale = bind.clone();
    stale["binding"]["expected"]["stamp"] = json!("wrong");
    let mut missing = bind.clone();
    missing["binding"]["vertices"][1] = json!(50);
    let mut same = bind.clone();
    same["binding"]["vertices"][1] = json!(0);
    for (bad, code) in [
        (stale, "stale"),
        (missing, "vertex"),
        (same, "dimension"),
        (span(target.clone(), "z", [100, 0, 0]), "dimension_span"),
    ] {
        let failed = run(&mut doc, "apply", json!([bind, bad]));
        assert_eq!(failed["error"]["code"], code, "{failed}");
        assert_eq!(failed["error"]["step"], 1);
        assert_eq!(failed["events"], json!([]));
        assert_eq!(doc.status(), status);
        assert_eq!(doc.export_fm(), initial);
    }
    let event = run(&mut doc, "apply", json!([bind]));
    assert_eq!(event["ok"], true, "{event}");
    assert_eq!(
        event["events"][0]["changes"]["topics"],
        json!(["dimensions"])
    );
    let file = read(&doc);
    assert_eq!(
        listed(&mut doc)["items"][0]["length_m"],
        json!(5.0_f64.sqrt())
    );
    let back = run(&mut doc, "undo", json!([]));
    assert_eq!(
        back["events"][0]["changes"]["topics"],
        json!(["dimensions"])
    );
    assert_eq!(doc.export_fm(), initial);
    assert_eq!(run(&mut doc, "redo", json!([]))["ok"], true);
    assert_eq!(read(&doc), file);
    let history = run(
        &mut doc,
        "query",
        json!([{"op":"changes_since","since":status.revision,"filter":{"topics":["dimensions"]}}]),
    );
    assert_eq!(
        history["results"][0]["items"].as_array().map(Vec::len),
        Some(3),
        "{history}"
    );
}

#[test]
fn attach_to_a_mirrored_nested_occurrence_and_keep_its_path_after_moving_the_root() {
    let mut doc = Document::default();
    let recipe: Value =
        serde_json::from_str(include_str!("../../../examples/model/place-assembly.json")).unwrap();
    let result = run(&mut doc, "apply", recipe["steps"].clone());
    assert_eq!(result["ok"], true);
    let scene = &read(&doc)["scene"];
    let root = &scene["groups"][1];
    let level = &root["children"][0];
    let column = &level["children"][1];
    let path = json!([root["uid"], level["uid"], column["uid"]]);
    let member = json!({"root_id":root["uid"],"path":[level["uid"],column["uid"]]});
    let add = span(member, "z", [500, 0, 0]);
    let version = doc.status();
    let denied = doc.execute_json(
        Access {
            write: false,
            ..Access::OWNER
        },
        &serde_json::to_vec(
            &json!({"version":1,"action":"apply","base":version.revision,"steps":[add]}),
        )
        .unwrap(),
    );
    assert_eq!(denied.error.unwrap().code, "permission");
    let initial = read(&doc);
    let original = run(&mut doc, "apply", json!([add]));
    assert_eq!(original["ok"], true, "{original}");
    let projected = &original["results"][0]["dimension"];
    assert_eq!(projected["paths"], json!([path, path]));
    assert_eq!(projected, &listed(&mut doc)["items"][0]);
    let file = read(&doc);
    assert_eq!(run(&mut doc, "undo", json!([]))["ok"], true);
    assert_eq!(read(&doc), initial);
    assert_eq!(run(&mut doc, "redo", json!([]))["ok"], true);
    assert_eq!(read(&doc), file);
    let moved = run(
        &mut doc,
        "apply",
        json!([{"op":"translate","target":{"id":root["uid"]},"delta":[1000,0,0]}]),
    );
    assert_eq!(moved["ok"], true, "{moved}");
    assert!(moved["events"][0]["changes"]["topics"]
        .as_array()
        .unwrap()
        .contains(&json!("dimensions")));
    let updated = &listed(&mut doc)["items"][0];
    for i in 0..2 {
        assert_eq!(
            updated["anchors_m"][i][0].as_f64().unwrap(),
            projected["anchors_m"][i][0].as_f64().unwrap() + 1.
        );
    }
    assert_eq!(updated["paths"], json!([path, path]));
    let _ = read(&doc);
}

#[test]
fn dimension_pull_slide_respects_the_displayed_extension_and_free_ends() {
    use formo_core::model::display::DimensionLine;
    let ends = [[0.; 3], [4., 3., 3.], [0., 6., 6.]];
    let step = [1., 0., 1.];
    let projected = |bound| DimensionLine::moved_on_axis(ends, bound, step, Some("x")).unwrap();
    assert_eq!(projected([true, true]), [ends[0], ends[1], [0., 6.5, 6.5]]);
    assert_eq!(projected([true, false]), [ends[0], [5., 3., 4.], ends[2]]);
    assert_eq!(projected([false, false]), [step, [5., 3., 4.], ends[2]]);
    let parallel =
        DimensionLine::moved_on_axis(ends, [true, true], [1., 0., 0.], Some("x")).unwrap();
    assert_eq!(parallel, ends);
}

#[test]
fn dimension_pull_uses_the_same_projection_for_preview_and_stored_layout() {
    use formo_api::Axis;
    use formo_core::model::display::DimensionPull;
    let pull = DimensionPull::Free;
    let ends = [[0., 0., 0.], [4., 3., 0.]];
    for (cursor, axis, length) in [
        ([2., 6., 0.], Some(0), 4.),
        ([-2., 1.5, 0.], Some(1), 3.),
        ([1.4, 2.3, 0.], None, 5.),
        ([-0.4, 4.7, 0.], None, 5.),
        ([-1., 6., 0.], None, 5.),
    ] {
        for pair in [ends, [ends[1], ends[0]]] {
            let p = pull.placement(pair, cursor).unwrap();
            assert_eq!(p.axis.map(Axis::index), axis);
            assert_eq!(p.length_m, length);
            let mut doc = Document::default();
            let step = json!({"op":"add_fixed_dimension","points":pair.map(|q|q.map(|x|x*1000.)),
                "axis":p.axis,"offset":p.offset.map(|x|x*1000.)});
            let original = doc.export_fm();
            for action in ["preview", "validate", "apply"] {
                let r = run(&mut doc, action, json!([step]));
                assert_eq!(r["ok"], true, "{r}");
                if action != "apply" {
                    assert_eq!(doc.export_fm(), original);
                    assert_eq!(r["events"], json!([]));
                } else {
                    assert_eq!(r["events"].as_array().unwrap().len(), 1);
                }
            }
            let saved = read(&doc);
            let d = doc.drawing(&mut Default::default()).unwrap();
            assert_eq!(d.dimensions[0].layout(), (p.line, p.length_m));
            assert_eq!(run(&mut doc, "undo", json!([]))["ok"], true);
            assert_eq!(doc.export_fm(), original);
            assert_eq!(run(&mut doc, "redo", json!([]))["ok"], true);
            assert_eq!(read(&doc), saved);
        }
    }
    let x = pull.placement(ends, [2., 6., 0.]).unwrap();
    let held = x.hold().placement(ends, [-2., 1.5, 0.]).unwrap();
    assert_eq!(held.line, [[0., 1.5, 0.], [4., 1.5, 0.]]);
    assert_eq!(
        DimensionPull::Along(Axis::X)
            .placement(ends, [2., 6., 0.])
            .unwrap()
            .length_m,
        3.
    );
    let raised = DimensionPull::Along(Axis::Z)
        .placement(ends, [2., 6., 3.])
        .unwrap();
    assert_eq!(raised.line, [[0., 0., 3.], [4., 3., 3.]]);
    assert_eq!(raised.length_m, 5.);
    let tilt = [[0.; 3], [4., 0., 3.]];
    assert_eq!(pull.placement(tilt, [2., 0., 6.]).unwrap().length_m, 4.);
    assert_eq!(
        pull.placement(tilt, [-2., 0., 1.5])
            .unwrap()
            .axis
            .unwrap()
            .index(),
        2
    );
    // At (2,6,6) all three projected spans are overshot. At (2,5,5) only X is.
    assert!(pull
        .placement([[0.; 3], [4., 3., 3.]], [2., 6., 6.])
        .unwrap()
        .axis
        .is_none());
    let oblique = pull
        .placement([[0.; 3], [4., 3., 3.]], [2., 5., 5.])
        .unwrap();
    assert_eq!(oblique.length_m, 4.);
    assert!(oblique
        .line
        .iter()
        .all(|p| (p[1] - 5.).abs() < 1e-5 && (p[2] - 5.).abs() < 1e-5));
    assert!(pull
        .placement([[0.; 3], [4., 0.5, 0.]], [2., 3., 0.])
        .unwrap()
        .axis
        .is_none());
    assert!(pull.placement(ends, [2., 1.5, 0.]).is_none());
    assert!(pull.placement(ends, [f32::NAN, 0., 0.]).is_none());
    let mut doc = Document::default();
    let original = doc.export_fm();
    let invalid = json!({"op":"add_fixed_dimension","points":[[0,0,0],[4000,3000,0]],"axis":"z","offset":[0,500,0]});
    for action in ["preview", "validate", "apply"] {
        let r = run(
            &mut doc,
            action,
            json!([{"op":"define_layer","name":"rollback"},invalid]),
        );
        assert_eq!(r["error"]["code"], "dimension");
        assert_eq!(r["events"], json!([]));
        assert_eq!(doc.export_fm(), original);
    }
}

#[test]
fn projected_measurements_use_only_the_visible_offset_and_preserve_the_undo_stack() {
    let mut doc = Document::default();
    let created = run(
        &mut doc,
        "apply",
        json!([
            {"op":"linework","as":"guide","points":[[0,0,0],[1000,0,0],[1000,2000,0]]},
            {"op":"read_meshes","targets":[{"ref":"guide"}]}
        ]),
    );
    let handle = &created["results"][1]["instances"][0]["handle"];
    let mut row = json!({"op":"add_dimension","target":{"id":handle["path"][0]},
        "binding":{"kind":"vertices","expected":handle,"vertices":[0,2],"axis":"x"},
        "offset":[0,0,800]});
    let original = doc.export_fm();
    let before = doc.status();
    for action in ["validate", "preview", "apply"] {
        let result = run(
            &mut doc,
            action,
            json!([{"op":"define_layer","name":"Test"},row]),
        );
        assert_eq!(result["error"]["code"], "dimension", "{result}");
        assert_eq!(result["error"]["step"], 1);
        assert_eq!(result["events"], json!([]));
        assert_eq!(doc.status(), before);
        assert_eq!(original, doc.export_fm());
    }
    row["offset"] = json!([500, 1000, 0]);
    let success = run(&mut doc, "apply", json!([row]));
    assert_eq!(success["ok"], true, "{success}");
    let drawing = doc.drawing(&mut Default::default()).unwrap();
    assert_eq!(
        drawing.dimensions[0].layout(),
        ([[0., 1., 0.], [1., 1., 0.]], 1.)
    );
    assert_eq!(run(&mut doc, "undo", json!([]))["ok"], true);
    assert_eq!(original, doc.export_fm());
}

#[test]
fn precise_offsets_cannot_silently_collapse_at_distant_origins() {
    let mut doc = Document::default();
    let original = doc.export_fm();
    let before = doc.status();
    for action in ["validate", "preview", "apply"] {
        let steps = json!([
            {"op":"box","as":"base","origin":[0,4000000000_i64,0],"size":[8000,6000,200]},
            span(json!({"ref":"base"}),"x",[0,-100,0])
        ]);
        let fail = run(&mut doc, action, steps);
        assert_eq!(fail["error"]["code"], "dimension_precision", "{fail}");
        assert_eq!(fail["events"], json!([]));
        assert_eq!(doc.status(), before);
        assert_eq!(original, doc.export_fm());
    }
    let ok = run(
        &mut doc,
        "apply",
        json!([
            {"op":"box","as":"base","origin":[0,4000000000_i64,0],"size":[8000,6000,200]},
            span(json!({"ref":"base"}),"x",[0,-500,0])
        ]),
    );
    assert_eq!(ok["ok"], true, "{ok}");
    let _ = read(&doc);
}

fn static_labels(count: usize, text: &str) -> Document {
    let mut file: Value = serde_json::from_slice(MEASURED).unwrap();
    let mut dim = file["scene"]["dimensions"][0].clone();
    dim["anchors"] = json!({"version":1,"a":null,"b":null});
    dim["text"] = json!(text);
    file["scene"]["dimensions"] = Value::Array(vec![dim; count]);
    Document::from_fm(&serde_json::to_vec(&file).unwrap()).unwrap()
}

#[test]
fn repeated_pages_consume_one_string_budget_and_never_publish_a_partial_batch() {
    let mut doc = static_labels(1, &"m".repeat(65536));
    let original = doc.export_fm();
    let step = json!({"op":"list_dimensions","limit":1});
    let ok = run(&mut doc, "query", json!([step]));
    assert_eq!(ok["ok"], true);
    let fail = run(&mut doc, "query", Value::Array(vec![step; 16]));
    assert_eq!(fail["error"]["code"], "limit");
    assert_eq!(fail["error"]["step"], 15);
    assert!(fail["results"].as_array().is_none_or(Vec::is_empty));
    assert_eq!(fail["events"], json!([]));
    assert_eq!(doc.export_fm(), original);
}

#[test]
fn desktop_label_limits_are_checked_before_expanding_placeholders() {
    use formo_core::model::display::DrawingLimits;
    let limits = DrawingLimits {
        placements: 100,
        triangles: 1000,
        edges: 1000,
    };
    let full = "<>".repeat(32);
    let mut fits = static_labels(512, &full);
    fits.bind_drawing(limits).unwrap();
    assert_eq!(fits.window_drawing().unwrap().dimensions.len(), 512);
    for mut large in [
        static_labels(1, &"<>".repeat(33)),
        static_labels(513, &full),
        static_labels(1, &"x".repeat(4097)),
        static_labels(8193, "1"),
    ] {
        let original = large.export_fm();
        assert_eq!(
            large.bind_drawing(limits).unwrap_err().code,
            "dimension_limit"
        );
        assert_eq!(original, large.export_fm());
    }
}

#[test]
fn hiding_a_layer_invalidates_static_dimensions_also_on_undo_and_redo() {
    let mut doc = static_labels(1, "Length <>");
    let steps = json!([{"op":"activate_layer","name":"Layer 0"},
        {"op":"set_layer_state","name":"二层","visible":false}]);
    let initial = doc.export_fm();
    for (action, ops) in [("apply", steps), ("undo", json!([])), ("redo", json!([]))] {
        let reply = run(&mut doc, action, ops);
        assert_eq!(reply["ok"], true, "{reply}");
        assert!(
            reply["events"][0]["changes"]["topics"]
                .as_array()
                .unwrap()
                .contains(&json!("dimensions")),
            "{reply}"
        );
        assert_eq!(initial == doc.export_fm(), action == "undo");
    }
}

#[test]
fn final_dimension_placement_is_checked_before_preview_or_publication() {
    let t = json!({"ref":"part"});
    let create = json!({"op":"box","as":"part","size":[100,6000,200]});
    for (code, offset, mut edit) in [
        (
            "dimension_precision",
            -500,
            json!({"op":"translate","target":t,"delta":[1_500_000_000,0,0]}),
        ),
        (
            "dimension_precision",
            -100,
            json!({"op":"translate","target":t,"delta":[0,4_000_000_000_i64,0]}),
        ),
        (
            "dimension",
            -500,
            json!({"op":"rotate","target":t,"axis":"z","degrees":90}),
        ),
    ] {
        let mut doc = Document::default();
        let add = span(t.clone(), "x", [0, offset, 0]);
        for separate in [false, true] {
            let plan = if separate {
                let ok = run(&mut doc, "apply", json!([create, add]));
                assert_eq!(ok["ok"], true, "{ok}");
                edit["target"] = json!({"id":read(&doc)["scene"]["groups"][0]["uid"]});
                json!([edit])
            } else {
                json!([create, add, edit])
            };
            let original = doc.export_fm();
            let before = doc.status();
            let history = doc.history_state();
            for action in ["validate", "preview", "apply"] {
                let fail = run(&mut doc, action, plan.clone());
                assert_eq!(
                    fail["error"]["code"], code,
                    "{action} separate={separate} {fail}"
                );
                assert_eq!(fail["events"], json!([]));
                assert_eq!(doc.status(), before);
                assert_eq!(doc.history_state(), history);
                assert_eq!(doc.export_fm(), original);
            }
        }
    }
}

#[test]
fn reprojected_measurements_follow_the_final_pose_and_survive_history_replay() {
    let mut doc = Document::default();
    let t = json!({"ref":"part"});
    let create = json!([
        {"op":"box","as":"part","size":[100,6000,200]},
        span(t.clone(),"x",[0,-500,0]),
        {"op":"translate","target":t,"delta":[1_500_000_000,0,0]},
        {"op":"translate","target":t,"delta":[-1_500_000_000,0,0]}
    ]);
    for action in ["validate", "preview", "apply"] {
        let ok = run(&mut doc, action, create.clone());
        assert_eq!(ok["ok"], true, "{action}: {ok}");
    }
    let id = read(&doc)["scene"]["groups"][0]["uid"].clone();
    let before = listed(&mut doc);
    let old = doc.export_fm();
    let moves = json!([{"op":"translate","target":{"id":id},"delta":[0,2000,0]}]);
    for action in ["validate", "preview", "apply"] {
        let ok = run(&mut doc, action, moves.clone());
        assert_eq!(ok["ok"], true, "{action}: {ok}");
        if action != "apply" {
            assert_eq!(before, listed(&mut doc));
            assert_eq!(old, doc.export_fm());
        }
    }
    let after = listed(&mut doc);
    assert_eq!(after["items"][0]["anchors_m"][0][1], 2.);
    let new = doc.export_fm();
    let mut reopened = Document::from_fm(&new).unwrap();
    assert_eq!(after, listed(&mut reopened));
    for (action, expected, bytes) in [("undo", &before, &old), ("redo", &after, &new)] {
        assert_eq!(run(&mut doc, action, json!([]))["ok"], true);
        assert_eq!(&listed(&mut doc), expected);
        assert_eq!(&doc.export_fm(), bytes);
    }
}

#[test]
fn failed_placement_restores_earlier_anchor_changes_and_keeps_a_redo_branch() {
    let mut doc = Document::default();
    doc.bind_drawing(formo_core::model::display::DrawingLimits {
        placements: 3,
        triangles: 48,
        edges: 48,
    })
    .unwrap();
    let start = run(
        &mut doc,
        "apply",
        json!([
            {"op":"box","as":"post","size":[100,300,3200]},
            span(json!({"ref":"post"}),"z",[0,-500,0]),
            span(json!({"ref":"post"}),"x",[0,-500,0])
        ]),
    );
    let id = &start["events"][0]["changes"]["created"][0];
    let edit = json!({"op":"translate","target":{"id":id},"delta":[0,0,500]});
    let accepted = run(&mut doc, "apply", json!([edit]));
    assert_eq!(accepted["ok"], true, "{accepted}");
    let moved = listed(&mut doc);
    assert_eq!(run(&mut doc, "undo", json!([]))["ok"], true);
    let old = listed(&mut doc);
    let original = doc.export_fm();
    let history = doc.history_state();
    assert!(history.can_redo);
    for action in ["validate", "preview", "apply"] {
        let mut bad = edit.clone();
        bad["delta"] = json!([1_500_000_000, 0, 0]);
        let rejected = run(
            &mut doc,
            action,
            json!([
                {"op":"box","as":"other","size":[200,300,400]},
                span(json!({"ref":"other"}),"z",[400,0,0]),
                bad
            ]),
        );
        assert_eq!(
            rejected["error"]["code"], "dimension_precision",
            "{rejected}"
        );
        assert_eq!(history, doc.history_state());
        assert_eq!(old, listed(&mut doc));
        assert_eq!(original, doc.export_fm());
        let drawing = doc.window_drawing().unwrap();
        assert_eq!(drawing.items.len(), 1);
        assert_eq!(drawing.dimensions.len(), 2);
        assert_eq!(
            json!(drawing.dimensions[0].anchors),
            old["items"][0]["anchors_m"]
        );
    }
    assert_eq!(run(&mut doc, "redo", json!([]))["ok"], true);
    assert_eq!(listed(&mut doc), moved);
    assert_eq!(
        json!(doc.window_drawing().unwrap().dimensions[0].anchors),
        moved["items"][0]["anchors_m"]
    );
}

#[test]
fn changing_the_local_height_must_not_disappear_inside_a_world_coordinate_cell() {
    for shared in [false, true] {
        let mut doc = Document::default();
        let mut steps =
            vec![json!({"op":"box","as":"post","origin":[0,0,10000000],"size":[1000,1000,1000]})];
        if shared {
            steps.push(json!({"op":"make_component","target":{"ref":"post"}}));
            steps.push(json!({"op":"instance","as":"peer","target":{"ref":"post"},"origin":[5000,0,10000000]}));
        }
        steps.push(span(
            json!({"ref":if shared {"peer"} else {"post"}}),
            "z",
            [500, 0, 0],
        ));
        let made = run(&mut doc, "apply", json!(steps));
        assert_eq!(made["ok"], true, "{made}");
        let id = &made["events"][0]["changes"]["created"][0];
        let target = json!({"id":id});
        let height = |mm: f64| {
            if shared {
                json!({"op":"set_component_height","target":target,"expected":2,"height":mm})
            } else {
                json!({"op":"set_height","target":target,"height":mm})
            }
        };
        let file = doc.export_fm();
        let mut reopened = Document::from_fm(&file).unwrap();
        for doc in [&mut doc, &mut reopened] {
            let original = doc.status();
            let history = doc.history_state();
            for action in ["validate", "preview", "apply"] {
                let result = run(doc, action, json!([height(1000.4)]));
                assert_eq!(
                    result["error"]["code"], "dimension_precision",
                    "shared={shared}, action={action}, {result}"
                );
                assert_eq!(result["events"], json!([]));
                assert_eq!(doc.status(), original);
                assert_eq!(doc.history_state(), history);
                assert_eq!(doc.export_fm(), file);
            }
            assert_eq!(run(doc, "apply", json!([height(1250.)]))["ok"], true);
            let changed = read(doc);
            let d = &changed["scene"]["dimensions"][0];
            assert_eq!(
                (d["b"][2].as_f64().unwrap() - d["a"][2].as_f64().unwrap()).abs(),
                1.25
            );
            assert_eq!(run(doc, "undo", json!([]))["ok"], true);
            assert_eq!(doc.export_fm(), file);
            assert_eq!(run(doc, "redo", json!([]))["ok"], true);
            assert_eq!(read(doc), changed);
        }
    }
}
