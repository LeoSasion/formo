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
    assert_eq!(*undo.events[0].changes, changes.inverse());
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

#[test]
fn analysis_uses_current_overlay_and_is_side_effect_free() {
    let mut doc = Document::default();
    let empty = doc.export_fm();
    let steps = json!([
        {"op":"rectangle","as":"p","size":[4000,250]},
        {"op":"inspect","target":{"ref":"p"}},
        {"op":"extrude","target":{"ref":"p"},"height":3000},
        {"op":"inspect","target":{"ref":"p"}},
        {"op":"translate","target":{"ref":"p"},"delta":[500,0,2000]},
        {"op":"section","target":{"ref":"p"},"z":3000},
        {"op":"select_faces","target":{"ref":"p"},"by":"top"},
        {"op":"features","target":{"ref":"p"}},
        {"op":"box","as":"q","origin":[5000,0,2000],"size":[1000,250,3000]},
        {"op":"clearance","a":{"ref":"p"},"b":{"ref":"q"}},
        {"op":"translate","target":{"ref":"q"},"delta":[-500,0,0]},
        {"op":"clearance","a":{"ref":"p"},"b":{"ref":"q"}},
        {"op":"translate","target":{"ref":"q"},"delta":[-500,0,0]},
        {"op":"clearance","a":{"ref":"p"},"b":{"ref":"q"}},
        {"op":"render","target":{"ref":"p"},"size":128}
    ]);
    let reply = run(&mut doc, "preview", steps.clone());
    assert!(reply.ok, "{:?}", reply.error);
    let rows = json!(reply.results);
    assert_eq!(rows[1]["topology"]["boundary_edges"], 4);
    assert_eq!(rows[1]["topology"]["volume_m3"], Value::Null);
    assert_eq!(rows[3]["topology"]["volume_m3"], 3.0);
    assert_eq!(rows[5]["loops"], 1);
    assert!((rows[5]["area_m2"].as_f64().unwrap() - 1.).abs() <= f64::EPSILON);
    assert!((rows[5]["perimeter_m"].as_f64().unwrap() - 8.5).abs() <= 8.5 * f64::EPSILON);
    assert_eq!(rows[6]["total"], 1);
    assert_eq!(rows[6]["items"][0]["center"], json!([2.5, 0.125, 5.0]));
    assert_eq!(rows[7]["planar_regions"], 6);
    assert_eq!(rows[9]["gap_m"], 0.5);
    assert_eq!(rows[9]["contact"], "separated");
    assert_eq!(rows[11]["contact"], "contact_or_thin_overlap");
    assert_eq!(rows[13]["contact"], "likely_overlap");
    assert!(rows[14]["png_base64"]
        .as_str()
        .unwrap()
        .starts_with("iVBOR"));
    assert_eq!(doc.export_fm(), empty);
    let applied = run(&mut doc, "apply", steps);
    assert!(applied.ok && applied.events.len() == 1);
    let saved = doc.export_fm();
    let ids = &applied.events[0].changes.created;
    let checks = run(
        &mut doc,
        "query",
        json!([
            {"op":"select_faces","target":{"id":ids[0]},"by":"max_x"},
            {"op":"clearance","a":{"id":ids[0]},"b":{"id":ids[1]}}
        ]),
    );
    assert_eq!(
        json!(checks.results)[0]["items"][0]["center"],
        json!([4.5, 0.125, 3.5])
    );
    assert_eq!(json!(checks.results)[1], json!(applied.results)[13]);
    assert_eq!(doc.export_fm(), saved);
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.export_fm(), empty);
    assert!(run(&mut doc, "redo", json!([])).ok);
    assert_eq!(doc.export_fm(), saved);
}

#[test]
fn invalid_inspection_never_publishes_partial_edits() {
    let mut doc = Document::default();
    let before = doc.export_fm();
    for (steps, code) in [
        (
            json!([{"op":"rectangle","as":"p","size":[5,9]},
            {"op":"section","target":{"ref":"p"},"z":1}]),
            "solid_required",
        ),
        (
            json!([{"op":"box","as":"p","size":[10,20,30]},
            {"op":"section","target":{"ref":"p"},"z":0}]),
            "section_plane",
        ),
        (
            json!([{"op":"box","as":"p","size":[10,20,30]},
            {"op":"clearance","a":{"ref":"p"},"b":{"ref":"p"}}]),
            "same_object",
        ),
        (
            json!([{"op":"rectangle","as":"p","size":[5,9]},
            {"op":"render","target":{"ref":"p"},"size":513}]),
            "limit",
        ),
        (
            json!([{"op":"rectangle","as":"p","size":[5,9]},
            {"op":"render","target":{"ref":"p"},"size":128},
            {"op":"render","target":{"ref":"p"},"size":128}]),
            "limit",
        ),
    ] {
        let response = run(&mut doc, "apply", steps);
        assert_eq!(response.error.unwrap().code, code);
        assert!(response.results.is_empty() && response.events.is_empty());
        assert_eq!(doc.export_fm(), before);
    }
}

#[test]
fn analytic_export_is_explicit_and_keeps_the_segmented_model() {
    let mut doc = Document::default();
    let old = doc.export_fm();
    let steps = json!([
        {"op":"cylinder","as":"c","radius":1000,"height":2000,"segments":768,"origin":[2000,0,0]},
        {"op":"translate","target":{"ref":"c"},"delta":[0,3000,0]},
        {"op":"measure","target":{"ref":"c"}},
        {"op":"inspect","target":{"ref":"c"}},
        {"op":"export_step","target":{"ref":"c"},"representation":"analytic_cylinder"}
    ]);
    let preview = run(&mut doc, "preview", steps.clone());
    assert!(preview.ok, "{:?}", preview.error);
    assert_eq!(doc.export_fm(), old);
    let applied = run(&mut doc, "apply", steps);
    assert!(applied.ok, "{:?}", applied.error);
    let result = json!(applied.results);
    assert_eq!(
        result[2]["geometry"],
        json!({"vertices":1536,"edges":2304,"faces":770,"bounds":[[1.,2.,0.],[3.,4.,2.]]})
    );
    let volume = result[3]["topology"]["volume_m3"].as_f64().unwrap();
    let polygon = 768. * (std::f64::consts::TAU / 768.).sin();
    assert!((volume - polygon).abs() < 1e-7);
    assert!(volume < std::f64::consts::TAU);
    assert!((result[4]["volume_m3"].as_f64().unwrap() - std::f64::consts::TAU).abs() < 1e-10);
    assert_eq!(result[4]["faces"], 3);
    assert_eq!(result[4]["geometry_only"], true);
    let text = result[4]["text"].as_str().unwrap();
    assert_eq!(text.matches("CYLINDRICAL_SURFACE(").count(), 1);
    assert!(text.contains("SI_UNIT(.MILLI.,.METRE.)"));
    assert_eq!(text, json!(preview.results)[4]["text"]);
    let saved = doc.export_fm();
    let body: Value = serde_json::from_slice(&saved).unwrap();
    let edges = body["scene"]["protos"][0]["edges"].as_array().unwrap();
    assert_eq!(edges.iter().filter(|e| e["soft"] == true).count(), 768);
    assert_eq!(
        edges.iter().filter(|e| e["curve"].is_number()).count(),
        1536
    );
    let target = json!({"id":applied.events[0].changes.created[0]});
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.export_fm(), old);
    assert!(run(&mut doc, "redo", json!([])).ok);
    assert_eq!(doc.export_fm(), saved);
    let q = run(
        &mut doc,
        "query",
        json!([{"op":"export_step","target":target,"representation":"analytic_cylinder"}]),
    );
    assert!(q.ok);
    assert_eq!(json!(q.results)[0], result[4]);
}

#[test]
fn step_export_rejects_open_geometry_and_does_not_guess_curves() {
    let mut d = Document::default();
    let before = d.export_fm();
    for (spec, error) in [
        (
            json!([{"op":"cylinder","height":1,"radius":1,"segments":2}]),
            "segments",
        ),
        (
            json!([{"op":"cylinder","height":1,"radius":1,"segments":2049}]),
            "segments",
        ),
        (
            json!([{"op":"cylinder","height":1,"radius":1,"segments":768}]),
            "size",
        ),
        (
            json!([{"op":"rectangle","size":[500,500],"as":"r"},{"op":"export_step","target":{"ref":"r"}}]),
            "solid_required",
        ),
        (
            json!([{"op":"box","size":[500,500,500],"as":"r"},{"op":"export_step","representation":"analytic_cylinder","target":{"ref":"r"}}]),
            "surface_source",
        ),
        (
            json!([{"op":"box","size":[500,500,500],"as":"r"},{"op":"export_step","target":{"ref":"r"}},{"op":"export_step","target":{"ref":"r"}}]),
            "limit",
        ),
    ] {
        let reply = run(&mut d, "apply", spec);
        assert_eq!(reply.error.unwrap().code, error);
        assert_eq!(d.export_fm(), before);
    }
    let q = run(
        &mut d,
        "apply",
        json!([{"op":"box","size":[500,700,800],"as":"r"},{"op":"export_step","target":{"ref":"r"}}]),
    );
    assert!(q.ok, "{:?}", q.error);
    assert_eq!(json!(q.results)[1]["faces"], 6);
}

// Standalone documents are deliberately limited to our canonical, complete
// snapshots. Preserve identities while rejecting revisions from other sessions.
#[test]
fn native_files_reopen_with_stable_objects_and_a_fresh_revision_scope() {
    let mut doc = Document::default();
    let empty = doc.export_fm();
    assert_eq!(Document::from_fm(&empty).unwrap().export_fm(), empty);
    let made = run(&mut doc, "apply", recipe());
    let id = &made.events[0].changes.created[0];
    let extra = run(
        &mut doc,
        "apply",
        json!([
            {"op":"rectangle","size":[4200,200],"name":"底面"},
            {"op":"cylinder","radius":350,"height":3100,"segments":768,"origin":[-150,20,100]},
            {"op":"cylinder","radius":130,"height":550,"segments":3},
            {"op":"cylinder","radius":250,"height":400,"segments":2048}
        ]),
    );
    assert!(extra.ok);
    let start = doc.status();
    let bytes = doc.export_fm();
    let mut reopened = Document::from_fm(&bytes).unwrap();
    assert_ne!(reopened.status().document_id, start.document_id);
    assert_eq!(reopened.export_fm(), bytes);
    let previous = json!({"version":1,"action":"apply","base":start.revision,
        "steps":[{"op":"rename","target":{"id":id},"name":"stale"}]});
    let conflict = reopened.execute_json(Access::OWNER, previous.to_string().as_bytes());
    assert_eq!(conflict.error.unwrap().code, "conflict");
    assert_eq!(
        run(&mut reopened, "undo", json!([])).error.unwrap().code,
        "history"
    );
    let lookup = json!([
        {"op":"get","target":{"id":id}},
        {"op":"measure","target":{"id":id}},
        {"op":"materials"},
        {"op":"list"},
        {"op":"export_step","target":{"id":extra.events[0].changes.created[1]},"representation":"analytic_cylinder"}
    ]);
    let a = run(&mut doc, "query", lookup.clone());
    let b = run(&mut reopened, "query", lookup);
    assert!(a.ok && b.ok);
    assert_eq!(a.results, b.results);
    assert!(
        run(
            &mut reopened,
            "apply",
            json!([
                {"op":"translate","target":{"id":id},"delta":[125,0,0]},
                {"op":"rename","target":{"id":id},"name":"墙二"}
            ])
        )
        .ok
    );
    let changed = reopened.export_fm();
    assert_ne!(changed, bytes);
    assert!(run(&mut reopened, "undo", json!([])).ok);
    assert_eq!(reopened.export_fm(), bytes);
    assert!(run(&mut reopened, "redo", json!([])).ok);
    assert_eq!(reopened.export_fm(), changed);
    assert_eq!(Document::from_fm(&changed).unwrap().export_fm(), changed);
}

#[test]
fn native_open_requires_exact_bytes_across_buffer_boundaries() {
    let mut doc = Document::default();
    let payload = "x".repeat(48 * 1024);
    let result = run(
        &mut doc,
        "apply",
        json!([
            {"op":"set_document_data","plugin":"test.a","value":payload},
            {"op":"set_document_data","plugin":"test.b","value":payload},
            {"op":"set_document_data","plugin":"test.c","value":payload},
            {"op":"set_document_data","plugin":"test.d","value":{"tail":100.0}}
        ]),
    );
    assert!(result.ok, "{:?}", result.error);
    let saved = String::from_utf8(doc.export_fm()).unwrap();
    assert!(saved.find(r#""tail":100.0"#).unwrap() > 128 * 1024);
    let opened = Document::from_fm(saved.as_bytes()).unwrap();
    assert_eq!(opened.export_fm(), saved.as_bytes());

    // All alternatives are valid JSON with the same data. Only the Qt
    // dialect allows field reordering or a different number spelling.
    let canonical: Value = serde_json::from_str(&saved).unwrap();
    let mut fields = saved[1..].splitn(3, ',');
    let first = fields.next().unwrap();
    let second = fields.next().unwrap();
    let rest = fields.next().unwrap();
    for changed in [
        format!("{{{second},{first},{rest}"),
        saved.replace(r#""tail":100.0"#, r#""tail":1e+02"#),
        saved.replace(r#""tail":100.0"#, r#""tail":1e2"#),
        format!("{saved} "),
    ] {
        assert_eq!(serde_json::from_str::<Value>(&changed).unwrap(), canonical);
        let error = Document::from_fm(changed.as_bytes()).err().unwrap();
        assert_eq!(error.code, "unsupported_document");
    }
}

#[test]
fn native_read_refuses_to_guess_or_drop_file_data() {
    let mut doc = Document::default();
    assert!(run(&mut doc, "apply", recipe()).ok);
    assert!(
        run(
            &mut doc,
            "apply",
            json!([
                {"op":"cylinder","radius":300,"height":1000,"segments":12}
            ])
        )
        .ok
    );
    let bytes = doc.export_fm();
    for data in [
        &bytes[..bytes.len() - 1],
        b"PK\x03\x04".as_slice(),
        b"{}".as_slice(),
        b"",
    ] {
        assert!(Document::from_fm(data).is_err());
    }
    let base: Value = serde_json::from_slice(&bytes).unwrap();
    // serde_json's field order is also the order in native v1 snapshots.
    assert_eq!(serde_json::to_vec(&base).unwrap(), bytes);
    let reject = |edit: fn(&mut Value)| {
        let mut tree = base.clone();
        edit(&mut tree["scene"]);
        assert!(Document::from_fm(&serde_json::to_vec(&tree).unwrap()).is_err());
    };
    reject(|s| s["user_data"] = json!({"keep":true}));
    reject(|s| s["groups"][1]["uid"] = s["groups"][0]["uid"].clone());
    reject(|s| s["groups"][0]["uid"] = json!("bad"));
    reject(|s| s["groups"][1]["proto"] = json!(0));
    reject(|s| s["groups"][0]["xform"][1] = json!(0.25));
    reject(|s| s["groups"][0]["material"]["mat"] = json!("missing"));
    reject(|s| s["materials"][0]["color"][0] = json!(0.123456789));
    reject(|s| s["groups"][1]["ext"]["formo.cylinder.v1"]["segments"] = json!(2048));
    reject(|s| s["groups"][1]["ext"]["formo.cylinder.v1"]["radius"] = json!(0.5));
    reject(|s| {
        s["protos"][0]["faces"][0]["vertices"]
            .as_array_mut()
            .unwrap()
            .reverse()
    });
    reject(|s| s["protos"][0]["faces"][0]["material"] = json!({"mat":"砖"}));
    reject(|s| s["protos"][1]["edges"][0]["curve"] = json!(999));
    reject(|s| s["protos"][1]["edges"][2]["soft"] = json!(false));
}

#[test]
fn find_objects_only_binds_unambiguous_ids_in_the_pending_state() {
    let mut doc = Document::default();
    let made = run(&mut doc, "apply", recipe());
    let original = &made.events[0].changes.created[0];
    let saved = doc.export_fm();
    let pending = json!([
        {"op":"find_objects","filter":{"material":"砂岩","editable":true},"as":"one"},
        {"op":"rename","target":{"ref":"one"},"name":"北墙"},
        {"op":"box","name":"北墙","size":[300,400,500]},
        {"op":"find_objects","filter":{"name":"北墙"},"limit":1,"offset":1},
        {"op":"find_objects","filter":{"name":"北墙","material":"砂岩"},"as":"same"},
        {"op":"translate","target":{"ref":"same"},"delta":[1000,0,0]},
        {"op":"measure","target":{"ref":"one"}}
    ]);
    let preview = run(&mut doc, "preview", pending.clone());
    assert!(preview.ok, "{:?}", preview.error);
    let rows = json!(preview.results);
    assert_eq!(rows[0]["items"][0]["id"], *original);
    assert_eq!(rows[3]["total"], 2);
    assert_eq!(rows[3]["items"][0]["id"], "preview:0");
    assert_eq!(rows[4]["items"][0]["id"], *original);
    assert_eq!(rows[6]["geometry"]["bounds"][0][0], 1.5);
    assert_eq!(doc.export_fm(), saved);
    let mut mistake = pending.clone();
    mistake[4]["filter"] = json!({"name":"北墙"});
    mistake[4]["limit"] = json!(1);
    let error = run(&mut doc, "apply", mistake).error.unwrap();
    assert_eq!(error.code, "ambiguous");
    assert_eq!(error.step, Some(4));
    assert_eq!(doc.export_fm(), saved);
    let changed = run(&mut doc, "apply", pending);
    assert!(changed.ok);
    let delta = &changed.events[0].changes;
    assert_eq!(delta.updated, std::slice::from_ref(original));
    assert_eq!(delta.created.len(), 1);
    let find = json!([{"op":"find_objects","filter":{"name":"北墙"}}]);
    let listed = run(&mut doc, "query", find.clone());
    assert_eq!(json!(listed.results)[0]["total"], 2);
    let edited = doc.export_fm();
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.export_fm(), saved);
    for (step, code) in [
        (json!({"op":"find_objects","filter":{} }), "invalid_filter"),
        (
            json!({"op":"find_objects","filter":{"name":" 北墙"},"as":"m"}),
            "not_found",
        ),
        (
            json!({"op":"find_objects","filter":{"material":"砂岩"},"as":"m","offset":1}),
            "invalid_filter",
        ),
        (
            json!({"op":"find_objects","filter":{"name":"x","regex":true}}),
            "invalid_request",
        ),
    ] {
        assert_eq!(
            run(&mut doc, "query", json!([step])).error.unwrap().code,
            code
        );
    }
    let duplicate = json!([
        {"op":"find_objects","filter":{"material":"砂岩"},"as":"m"},
        {"op":"rectangle","size":[20,25],"as":"m"}
    ]);
    assert_eq!(
        run(&mut doc, "apply", duplicate).error.unwrap().code,
        "duplicate_ref"
    );
    assert!(run(&mut doc, "redo", json!([])).ok);
    assert_eq!(doc.export_fm(), edited);
    let mut copy = Document::from_fm(&edited).unwrap();
    assert_eq!(run(&mut copy, "query", find).results, listed.results);
}

#[test]
fn search_never_confuses_page_end_with_a_unique_hit() {
    let mut doc = Document::default();
    let objects: Vec<Value> = (0..256)
        .map(|i| json!({"op":"box","name":if i==0||i==255{"A"}else{"B"},"size":[300,200,100]}))
        .collect();
    let made = run(&mut doc, "apply", Value::Array(objects));
    assert!(made.ok);
    let ids = &made.events[0].changes.created;
    let listed = run(
        &mut doc,
        "query",
        json!([
            {"op":"find_objects","filter":{"name":"A"},"offset":1,"limit":1},
            {"op":"find_objects","filter":{"editable":false}},
            {"op":"find_objects","filter":{"name":"B"},"offset":500}
        ]),
    );
    assert!(listed.ok);
    let rows = json!(listed.results);
    assert_eq!(rows[0]["total"], 2);
    assert_eq!(rows[0]["items"][0]["id"], ids[255]);
    assert_eq!(rows[1]["total"], 0);
    assert_eq!(rows[2]["total"], 254);
    assert_eq!(rows[2]["items"], json!([]));
    let rejected = run(
        &mut doc,
        "query",
        json!([
            {"op":"find_objects","filter":{"name":"A"},"limit":1,"as":"a"}
        ]),
    );
    assert_eq!(rejected.error.unwrap().code, "ambiguous");
}

fn instance_recipe() -> Value {
    json!([
        {"op":"rectangle","name":"A","as":"a","size":[2000,2000]},
        {"op":"extrude","target":{"ref":"a"},"height":3000},
        {"op":"make_component","target":{"ref":"a"}},
        {"op":"define_material","name":"砖","rgb":[144,80,30]},
        {"op":"paint","target":{"ref":"a"},"material":"砖"},
        {"op":"instance","as":"b","name":"B","target":{"ref":"a"},"origin":[4000,0,0]},
        {"op":"box","as":"independent","size":[2000,2000,3000]},
        {"op":"instance","as":"c","target":{"ref":"b"},"origin":[9000,0,0]},
        {"op":"translate","target":{"ref":"b"},"delta":[500,0,0]},
        {"op":"clearance","a":{"ref":"a"},"b":{"ref":"b"}},
        {"op":"measure","target":{"ref":"c"}},
        {"op":"find_objects","filter":{"instances_of":{"ref":"b"}},"limit":2},
        {"op":"inspect","target":{"ref":"c"}}
    ])
}

#[test]
fn shared_instances_have_distinct_placements_and_a_single_definition_on_disk() {
    let mut doc = Document::default();
    let empty = doc.export_fm();
    let preview = run(&mut doc, "preview", instance_recipe());
    assert!(preview.ok, "{:?}", preview.error);
    assert_eq!(
        json!(preview.results)[7]["object"]["prototype_id"],
        "preview:0"
    );
    assert_eq!(doc.export_fm(), empty);
    let reply = run(&mut doc, "apply", instance_recipe());
    assert!(reply.ok, "{:?}", reply.error);
    let ids = &reply.events[0].changes.created;
    assert_eq!(ids.len(), 4);
    let rows = json!(reply.results);
    assert_eq!(rows[2]["object"]["prototype_id"], ids[0]);
    assert_eq!(rows[5]["object"]["prototype_id"], ids[0]);
    assert_eq!(rows[7]["object"]["prototype_id"], ids[0]);
    assert!(rows[6]["object"].get("prototype_id").is_none());
    assert_eq!(rows[9]["a"], ids[0]);
    assert_eq!(rows[9]["b"], ids[1]);
    assert_eq!(rows[9]["gap_m"], 2.5);
    assert_eq!(rows[10]["id"], ids[3]);
    assert_eq!(
        rows[10]["geometry"]["bounds"],
        json!([[9., 0., 0.], [11., 2., 3.]])
    );
    assert_eq!(rows[11]["total"], 3);
    assert_eq!(rows[11]["items"][0]["material"], "砖");
    assert_eq!(rows[11]["items"][1]["material"], Value::Null);
    assert_eq!(rows[11]["items"][1]["translation"][0], 4.5);
    assert_eq!(rows[12]["id"], ids[3]);
    assert_eq!(rows[12]["topology"]["volume_m3"], 12.0);

    let file = doc.export_fm();
    let json: Value = serde_json::from_slice(&file).unwrap();
    let groups = &json["scene"]["groups"];
    assert_eq!(json["scene"]["protos"].as_array().unwrap().len(), 2);
    for (i, proto) in [0, 0, 1, 0].iter().enumerate() {
        assert_eq!(groups[i]["proto"], *proto);
        assert_eq!(groups[i]["component"], i != 2);
    }
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.export_fm(), empty);
    assert_eq!(
        &run(&mut doc, "redo", json!([])).events[0].changes.created,
        ids
    );
    assert_eq!(doc.export_fm(), file);

    let mut reopened = Document::from_fm(&file).unwrap();
    let more = run(
        &mut reopened,
        "apply",
        json!([
            {"op":"instance","as":"d","name":"D","target":{"id":ids[3]},"origin":[0,0,6000]},
            {"op":"find_objects","filter":{"instances_of":{"ref":"d"},"name":"D"},"as":"exact"},
            {"op":"inspect","target":{"ref":"exact"}},
            {"op":"measure","target":{"ref":"d"}}
        ]),
    );
    assert!(more.ok, "{:?}", more.error);
    let out = json!(more.results);
    assert_eq!(out[0]["object"]["prototype_id"], ids[0]);
    assert_eq!(out[1]["total"], 1);
    assert_eq!(out[2]["id"], more.events[0].changes.created[0]);
    assert_eq!(out[3]["geometry"]["bounds"][0][2], 6.0);
    assert!(run(&mut reopened, "undo", json!([])).ok);
    assert_eq!(reopened.export_fm(), file);
    let stale = run(
        &mut reopened,
        "apply",
        json!([
            {"op":"rename","target":{"id":ids[0]},"name":"changed"},
            {"op":"instance","target":{"id":ids[2]},"origin":[0,0,0]}
        ]),
    );
    assert_eq!(stale.error.unwrap().code, "not_component");
    assert_eq!(reopened.export_fm(), file);
    assert_eq!(
        run(&mut reopened, "redo", json!([])).events,
        vec![formo_api::Event {
            origin: formo_api::EventOrigin::Model,
            source: Default::default(),
            replay_of: Some(more.revision.clone()),
            action: Action::Redo,
            revision: reopened.status().revision,
            changes: more.events[0].changes.clone()
        }]
    );
}

#[test]
fn invalid_sharing_and_geometry_mutation_abort_the_whole_batch() {
    let mut doc = Document::default();
    let start = doc.export_fm();
    let base = json!([
        {"op":"rectangle","as":"p","size":[100,100]},
        {"op":"make_component","target":{"ref":"p"}},
        {"op":"instance","as":"q","target":{"ref":"p"},"origin":[500,0,0]}
    ]);
    for (extra, code) in [
        (
            json!({"op":"extrude","target":{"ref":"p"},"height":100}),
            "shared_geometry",
        ),
        (
            json!({"op":"extrude","target":{"ref":"q"},"height":100}),
            "shared_geometry",
        ),
        (
            json!({"op":"make_component","target":{"ref":"q"}}),
            "already_component",
        ),
        (
            json!({"op":"instance","as":"p","target":{"ref":"q"},"origin":[0,0,0]}),
            "duplicate_ref",
        ),
        (
            json!({"op":"instance","target":{"ref":"q"},"origin":[1e11,0,0]}),
            "precision",
        ),
        (
            json!({"op":"find_objects","filter":{"instances_of":{"ref":"p"}},"as":"only","limit":1}),
            "ambiguous",
        ),
    ] {
        let mut steps = base.clone();
        steps.as_array_mut().unwrap().push(extra);
        let r = run(&mut doc, "apply", steps);
        let e = r.error.unwrap();
        assert_eq!(e.step, Some(3));
        assert_eq!(e.code, code);
        assert!(r.events.is_empty());
        assert_eq!(doc.export_fm(), start);
    }
    assert!(run(&mut doc, "apply", base).ok);
    let scene: Value = serde_json::from_slice(&doc.export_fm()).unwrap();
    for (idx, key, bad) in [
        (0, "component", json!(false)),
        (1, "component", json!(false)),
        (0, "proto", json!(1)),
        (1, "proto", json!(1000000000)),
    ] {
        let mut file = scene.clone();
        file["scene"]["groups"][idx][key] = bad;
        assert!(Document::from_fm(&serde_json::to_vec(&file).unwrap()).is_err());
    }
}

#[test]
fn dense_instances_preserve_source_and_share_one_tessellation() {
    let mut doc = Document::default();
    let src = json!({"ref":"root"});
    let mut steps = vec![
        json!({"op":"cylinder","as":"root","segments":768,"radius":1000,"height":3000}),
        json!({"op":"make_component","target":src}),
    ];
    for i in 1..=200 {
        steps
            .push(json!({"op":"instance","target":src,"as":format!("c{i}"),"origin":[i*3000,0,0]}));
    }
    steps.push(
        json!({"op":"export_step","target":{"ref":"c200"},"representation":"analytic_cylinder"}),
    );
    let r = run(&mut doc, "apply", Value::Array(steps));
    assert!(r.ok, "{:?}", r.error);
    let file = doc.export_fm();
    let scene: Value = serde_json::from_slice(&file).unwrap();
    assert_eq!(scene["scene"]["protos"].as_array().unwrap().len(), 1);
    assert_eq!(scene["scene"]["groups"].as_array().unwrap().len(), 201);
    assert_eq!(json!(r.results)[202]["faces"], 3);
    let mut other = Document::from_fm(&file).unwrap();
    let id = &r.events[0].changes.created[200];
    let copy = run(
        &mut other,
        "query",
        json!([
            {"op":"export_step","target":{"id":id},"representation":"analytic_cylinder"},
            {"op":"inspect","target":{"id":id}}
        ]),
    );
    assert_eq!(json!(copy.results)[0], json!(r.results)[202]);
    assert_eq!(json!(copy.results)[1]["id"], *id);
    let mut corrupt = scene.clone();
    corrupt["scene"]["groups"][200]["ext"]["formo.cylinder.v1"]["segments"] = json!(384);
    assert!(Document::from_fm(&serde_json::to_vec(&corrupt).unwrap()).is_err());
}

#[test]
fn layer_order_and_placement_ownership_survive_history_and_reopen() {
    let mut doc = Document::default();
    let empty = doc.export_fm();
    let steps = json!([
        {"op":"rectangle","size":[1000,1000],"as":"first"},
        {"op":"make_component","target":{"ref":"first"}},
        {"op":"define_layer","name":"外墙"},
        {"op":"layers"},
        {"op":"activate_layer","name":"外墙"},
        {"op":"instance","target":{"ref":"first"},"as":"part","origin":[3000,0,0]},
        {"op":"define_layer","name":"内墙"},
        {"op":"assign_layer","target":{"ref":"part"},"layer":"内墙"},
        {"op":"layers","offset":1,"limit":1},
        {"op":"find_objects","filter":{"layer":"Layer 0"}},
        {"op":"find_objects","filter":{"layer":"内墙"}}
    ]);
    assert!(run(&mut doc, "validate", steps.clone()).ok);
    let dry = run(&mut doc, "preview", steps.clone());
    assert!(dry.ok && dry.events.is_empty());
    assert_eq!(doc.export_fm(), empty);
    let reply = run(&mut doc, "apply", steps);
    assert!(reply.ok, "{reply:?}");
    let changes = &reply.events[0].changes;
    assert_eq!(changes.layers_added, ["外墙", "内墙"]);
    assert_eq!(changes.active_layer.as_ref().unwrap().before, "Layer 0");
    assert_eq!(changes.active_layer.as_ref().unwrap().after, "外墙");
    let result = json!(reply.results);
    assert_eq!(result[3]["active"], "Layer 0");
    assert_eq!(result[5]["object"]["layer"], "外墙");
    assert_eq!(result[8]["total"], 3);
    assert_eq!(
        result[8]["items"],
        json!([{"name":"外墙","locked":false,"visible":true}])
    );
    assert_eq!(result[8]["active"], "外墙");
    assert_eq!(result[9]["total"], 1);
    assert_eq!(result[9]["items"][0]["id"], changes.created[0]);
    assert_eq!(result[10]["items"][0]["id"], changes.created[1]);
    assert_eq!(result[10]["items"][0]["prototype_id"], changes.created[0]);
    let saved = doc.export_fm();
    let mut loaded = Document::from_fm(&saved).unwrap();
    assert_eq!(loaded.export_fm(), saved);
    let next = run(
        &mut loaded,
        "apply",
        json!([{"op":"box","size":[100,100,100]}]),
    );
    assert_eq!(json!(next.results)[0]["object"]["layer"], "外墙");
    let undo = run(&mut doc, "undo", json!([]));
    assert_eq!(*undo.events[0].changes, changes.inverse());
    assert_eq!(doc.export_fm(), empty);
    assert_eq!(run(&mut doc, "redo", json!([])).events[0].changes, *changes);
    assert_eq!(doc.export_fm(), saved);

    let moved = run(
        &mut doc,
        "apply",
        json!([
            {"op":"activate_layer","name":"Layer 0"},
            {"op":"assign_layer","target":{"id":changes.created[1]},"layer":"Layer 0"},
            {"op":"find_objects","filter":{"layer":"Layer 0"}}
        ]),
    );
    assert_eq!(json!(moved.results)[2]["total"], 2);
    assert_eq!(
        moved.events[0].changes.updated,
        [changes.created[1].clone()]
    );
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.export_fm(), saved);

    let file: Value = serde_json::from_slice(&saved).unwrap();
    for pointer in [
        "/scene/active_layer",
        "/scene/groups/1/layer",
        "/scene/layers/2/name",
    ] {
        let mut altered = file.clone();
        *altered.pointer_mut(pointer).unwrap() = json!(if pointer.ends_with("name") {
            "外墙"
        } else {
            "missing"
        });
        assert!(Document::from_fm(&serde_json::to_vec(&altered).unwrap()).is_err());
    }
}

#[test]
fn layer_definitions_require_resources_and_errors_do_not_publish_partial_state() {
    let mut doc = Document::default();
    let before = doc.export_fm();
    let start = doc.status();
    for (last, code) in [
        (
            json!({"op":"define_layer","name":"Layer 0"}),
            "layer_exists",
        ),
        (json!({"op":"define_layer","name":"A"}), "layer_exists"),
        (json!({"op":"activate_layer","name":"B"}), "missing_layer"),
        (
            json!({"op":"assign_layer","target":{"ref":"r"},"layer":"B"}),
            "missing_layer",
        ),
    ] {
        let recipe = json!([{"op":"define_layer","name":"A"},{"op":"activate_layer","name":"A"},
            {"op":"rectangle","size":[100,200],"as":"r"},last]);
        let err = run(&mut doc, "apply", recipe).error.unwrap();
        assert_eq!(err.code, code);
        assert_eq!(err.step, Some(3));
        assert_eq!(doc.status(), start);
        assert_eq!(doc.export_fm(), before);
    }
    for action in ["define_layer", "activate_layer"] {
        let req = json!({"version":1,"action":"apply","base":start.revision,
            "steps":[{"op":action,"name":"A"}]});
        let error = doc.execute_json(
            Access {
                resources: false,
                ..Access::OWNER
            },
            &serde_json::to_vec(&req).unwrap(),
        );
        assert_eq!(error.error.unwrap().code, "permission");
    }
    assert_eq!(
        run(&mut doc, "undo", json!([])).error.unwrap().code,
        "history"
    );
}

#[test]
fn upright_rotations_follow_world_axes_and_preserve_the_definition() {
    let mut doc = Document::default();
    let steps = json!([
        {"op":"box","as":"w","size":[4000,250,3000],"origin":[1000,2000,500]},
        {"op":"make_component","target":{"ref":"w"}},
        {"op":"rotate_z","target":{"ref":"w"},"degrees":450,"pivot":[1000,1000]},
        {"op":"instance","as":"copy","target":{"ref":"w"},"origin":[6000,1000,500]},
        {"op":"select_faces","target":{"ref":"copy"},"by":"max_x"},
        {"op":"rotate_z","target":{"ref":"copy"},"degrees":-90},
        {"op":"select_faces","target":{"ref":"copy"},"by":"max_x"},
        {"op":"measure","target":{"ref":"w"}},
        {"op":"measure","target":{"ref":"copy"}},
        {"op":"clearance","a":{"ref":"w"},"b":{"ref":"copy"}},
        {"op":"section","target":{"ref":"w"},"z":1500},
        {"op":"translate","target":{"ref":"w"},"delta":[1000,0,0]},
        {"op":"measure","target":{"ref":"w"}},
        {"op":"inspect","target":{"ref":"copy"}},
        {"op":"export_step","target":{"ref":"w"}}
    ]);
    let reply = run(&mut doc, "apply", steps);
    assert!(reply.ok, "{:?}", reply.error);
    let items = json!(reply.results);
    assert_eq!(items[2]["object"]["translation"], json!([0., 1., 0.5]));
    assert_eq!(items[3]["object"]["rotation_z"], 90);
    assert_eq!(items[4]["items"][0]["center"], json!([6., 3., 2.]));
    assert_eq!(items[4]["items"][0]["normal"], json!([1., 0., 0.]));
    assert!(items[5]["object"].get("rotation_z").is_none());
    assert_eq!(items[6]["items"][0]["center"], json!([10., 1.125, 2.]));
    assert_eq!(
        items[7]["geometry"]["bounds"],
        json!([[-0.25, 1., 0.5], [0., 5., 3.5]])
    );
    assert_eq!(
        items[8]["geometry"]["bounds"],
        json!([[6., 1., 0.5], [10., 1.25, 3.5]])
    );
    assert_eq!(items[9]["gap_m"], 6.);
    assert!((items[10]["area_m2"].as_f64().unwrap() - 1.).abs() <= f64::EPSILON);
    assert_eq!(
        items[12]["geometry"]["bounds"],
        json!([[0.75, 1., 0.5], [1., 5., 3.5]])
    );
    assert_eq!(items[13]["topology"]["volume_m3"], 3.);
    assert!((items[14]["volume_m3"].as_f64().unwrap() - 3.).abs() < 1e-8);
    let ids = &reply.events[0].changes.created;
    let data = doc.export_fm();
    let scene: Value = serde_json::from_slice(&data).unwrap();
    assert_eq!(scene["scene"]["protos"].as_array().unwrap().len(), 1);
    assert_eq!(
        scene["scene"]["groups"][0]["xform"],
        json!([0, 1, 0, 0, -1, 0, 0, 0, 0, 0, 1, 0, 1., 1., 0.5, 1])
    );
    let mut loaded = Document::from_fm(&data).unwrap();
    let failed = run(
        &mut loaded,
        "apply",
        json!([
            {"op":"rotate_z","target":{"id":ids[0]},"degrees":180},
            {"op":"rotate_z","target":{"id":ids[1]},"degrees":2147483648_f64}
        ]),
    );
    assert_eq!(failed.error.unwrap().code, "rotation");
    assert_eq!(loaded.export_fm(), data);
    let rotated = run(
        &mut loaded,
        "apply",
        json!([
            {"op":"rotate_z","target":{"id":ids[0]},"degrees":-180},
            {"op":"get","target":{"id":ids[1]}}
        ]),
    );
    assert!(rotated.ok);
    assert_eq!(json!(rotated.results)[0]["object"]["rotation_z"], 270);
    assert!(json!(rotated.results)[1]["object"]
        .get("rotation_z")
        .is_none());
    let changed = loaded.export_fm();
    assert!(run(&mut loaded, "undo", json!([])).ok);
    assert_eq!(loaded.export_fm(), data);
    assert!(run(&mut loaded, "redo", json!([])).ok);
    assert_eq!(loaded.export_fm(), changed);
}

#[test]
fn rotated_irregular_rims_use_actual_extrema_and_validate_analytic_source() {
    let mut doc = Document::default();
    let result = run(
        &mut doc,
        "apply",
        json!([
            {"op":"cylinder","radius":1000,"height":2000,"segments":9,"as":"r"},
            {"op":"measure","target":{"ref":"r"}},
            {"op":"rotate_z","target":{"ref":"r"},"degrees":-90},
            {"op":"measure","target":{"ref":"r"}},
            {"op":"export_step","target":{"ref":"r"},"representation":"analytic_cylinder"}
        ]),
    );
    assert!(result.ok, "{:?}", result.error);
    let v = json!(result.results);
    let a = &v[1]["geometry"]["bounds"];
    let b = &v[3]["geometry"]["bounds"];
    assert_eq!(b[0][0], a[0][1]);
    assert_eq!(b[0][1], -a[1][0].as_f64().unwrap());
    assert_eq!(b[1][0], a[1][1]);
    assert_eq!(b[1][1], -a[0][0].as_f64().unwrap());
    assert_eq!(v[4]["faces"], 3);
    assert_eq!(
        Document::from_fm(&doc.export_fm()).unwrap().export_fm(),
        doc.export_fm()
    );
}

#[test]
fn making_a_box_unique_preserves_later_cylinder_rims() {
    let mut doc = Document::default();
    let made = run(
        &mut doc,
        "apply",
        json!([
            {"op":"box","as":"a","size":[1000,1000,1000]},
            {"op":"make_component","target":{"ref":"a"}},
            {"op":"instance","target":{"ref":"a"},"origin":[4000,0,0]},
            {"op":"cylinder","segments":7,"radius":500,"height":3000}
        ]),
    );
    assert!(made.ok, "{:?}", made.error);
    let ids = &made.events[0].changes.created;
    let original = doc.export_fm();
    let before: Value = serde_json::from_slice(&original).unwrap();
    let cylinder = &before["scene"]["protos"][1];
    assert_eq!(cylinder["edges"][0]["curve"], 3);
    assert_eq!(cylinder["edges"][1]["curve"], 4);
    for target in &ids[..2] {
        let step = json!([{"op":"make_unique","target":{"id":target}}]);
        assert!(run(&mut doc, "preview", step.clone()).ok);
        assert_eq!(doc.export_fm(), original);
        let edit = run(&mut doc, "apply", step);
        assert!(edit.ok, "{:?}", edit.error);
        let saved = doc.export_fm();
        let after: Value = serde_json::from_slice(&saved).unwrap();
        assert_eq!(&after["scene"]["protos"][2], cylinder);
        assert_eq!(after["curve_ids"][&ids[2]], json!([3, 4]));
        assert_eq!(Document::from_fm(&saved).unwrap().export_fm(), saved);
        assert!(run(&mut doc, "undo", json!([])).ok);
        assert_eq!(doc.export_fm(), original);
        assert!(run(&mut doc, "redo", json!([])).ok);
        assert_eq!(doc.export_fm(), saved);
        assert!(run(&mut doc, "undo", json!([])).ok);
    }
}

#[test]
fn split_first_placement_rekeys_the_remaining_family_atomically() {
    let mut doc = Document::default();
    let start = run(&mut doc, "apply", instance_recipe());
    let ids = &start.events[0].changes.created;
    let old = doc.export_fm();
    let steps = json!([
        {"op":"rename","target":{"id":ids[3]},"name":"Sibling"},
        {"op":"make_unique","target":{"id":ids[0]}},
        {"op":"get","target":{"id":ids[1]}},
        {"op":"find_objects","filter":{"instances_of":{"id":ids[3]}}},
        {"op":"find_objects","filter":{"instances_of":{"id":ids[0]}}},
        {"op":"instance","target":{"id":ids[0]},"origin":[0,0,7000]},
        {"op":"instance","target":{"id":ids[3]},"origin":[6000,0,7000]},
        {"op":"inspect","target":{"id":ids[3]}},
        {"op":"measure","target":{"id":ids[1]}},
        {"op":"list"}
    ]);
    assert_eq!(
        run(&mut doc, "query", steps.clone()).error.unwrap().code,
        "read_only"
    );
    for action in ["validate", "preview"] {
        let reply = run(&mut doc, action, steps.clone());
        assert!(reply.ok, "{:?}", reply.error);
        assert!(reply.events.is_empty());
        assert_eq!(old, doc.export_fm());
    }
    let mut invalid = steps.clone();
    invalid
        .as_array_mut()
        .unwrap()
        .push(json!({"op":"make_unique","target":{"id":ids[2]}}));
    let error = run(&mut doc, "apply", invalid);
    assert_eq!(error.error.unwrap().code, "not_component");
    assert_eq!(error.revision, start.revision);
    assert!(error.results.is_empty() && error.events.is_empty());
    assert_eq!(doc.export_fm(), old);
    let reply = run(&mut doc, "apply", steps);
    assert!(reply.ok, "{:?}", reply.error);
    let changes = &reply.events[0].changes;
    assert_eq!(changes.updated.len(), 3);
    for i in [0, 1, 3] {
        assert!(changes.updated.contains(&ids[i]));
    }
    let out = json!(&reply.results);
    assert_eq!(out[1]["object"]["material"], "砖");
    assert_eq!(out[2]["object"]["prototype_id"], ids[1]);
    assert_eq!(out[3]["total"], 2);
    assert_eq!(out[3]["items"][1]["name"], "Sibling");
    assert_eq!(out[4]["total"], 1);
    assert_eq!(out[5]["object"]["prototype_id"], ids[0]);
    assert_eq!(out[6]["object"]["prototype_id"], ids[1]);
    assert_eq!(out[7]["topology"]["volume_m3"], 12.0);
    assert_eq!(out[8]["geometry"]["faces"], 6);
    let new = doc.export_fm();
    let saved: Value = serde_json::from_slice(&new).unwrap();
    assert_eq!(saved["scene"]["protos"].as_array().unwrap().len(), 3);
    for (i, proto) in [0, 1, 2, 1, 0, 1].iter().enumerate() {
        assert_eq!(saved["scene"]["groups"][i]["proto"], *proto);
    }
    let mut opened = Document::from_fm(&new).unwrap();
    let listing = run(&mut opened, "query", json!([{"op":"list"}]));
    assert_eq!(json!(listing.results)[0], out[9]);
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.export_fm(), old);
    assert_eq!(&run(&mut doc, "redo", json!([])).events[0].changes, changes);
    assert_eq!(doc.export_fm(), new);
}

#[test]
fn fork_promotes_new_placements_and_keeps_dense_sources() {
    let mut doc = Document::default();
    let reply = run(
        &mut doc,
        "apply",
        json!([
            {"op":"cylinder","as":"a","radius":400,"height":5000,"segments":768},
            {"op":"make_component","target":{"ref":"a"}},
            {"op":"instance","target":{"ref":"a"},"as":"b","origin":[2000,0,0]},
            {"op":"instance","target":{"ref":"a"},"as":"c","origin":[4000,0,0]},
            {"op":"make_unique","target":{"ref":"b"}},
            {"op":"make_unique","target":{"ref":"a"}},
            {"op":"instance","target":{"ref":"c"},"as":"d","origin":[6000,0,0]},
            {"op":"inspect","target":{"ref":"b"}},
            {"op":"measure","target":{"ref":"d"}},
            {"op":"list"}
        ]),
    );
    assert!(reply.ok, "{:?}", reply.error);
    let ids = &reply.events[0].changes.created;
    let out = json!(reply.results);
    assert_eq!(out[7]["id"], ids[1]);
    assert_eq!(out[8]["geometry"]["faces"], 770);
    for (i, owner) in [0, 1, 2, 2].iter().enumerate() {
        assert_eq!(out[9]["items"][i]["prototype_id"], ids[*owner]);
    }
    let original = doc.export_fm();
    let mut reopened = Document::from_fm(&original).unwrap();
    let split = run(
        &mut reopened,
        "apply",
        json!([
            {"op":"instance","target":{"id":ids[2]},"as":"e","origin":[8000,0,0]},
            {"op":"make_unique","target":{"id":ids[2]}},
            {"op":"make_unique","target":{"id":ids[3]}},
            {"op":"instance","target":{"ref":"e"},"origin":[10000,0,0]},
            {"op":"find_objects","filter":{"instances_of":{"ref":"e"}}},
            {"op":"measure","target":{"ref":"e"}}
        ]),
    );
    assert!(split.ok, "{:?}", split.error);
    assert_eq!(json!(split.results)[4]["total"], 2);
    assert_eq!(json!(split.results)[5]["geometry"]["faces"], 770);
    let after = reopened.export_fm();
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    assert!(run(&mut reopened, "undo", json!([])).ok);
    assert_eq!(reopened.export_fm(), original);
    assert!(run(&mut reopened, "redo", json!([])).ok);
    assert_eq!(reopened.export_fm(), after);
}

// One new profile, including an L-shaped outline and two independent voids.
fn slab() -> Value {
    let file: Value =
        serde_json::from_str(include_str!("../../../examples/model/courtyard.json")).unwrap();
    file["steps"].clone()
}

#[test]
fn two_voids_keep_one_top_and_one_bottom_through_history_and_reopen() {
    let mut doc = Document::default();
    let before = doc.export_fm();
    let mut steps = slab();
    let preview = run(&mut doc, "preview", steps.clone());
    assert!(preview.ok, "{:?}", preview.error);
    assert_eq!(doc.export_fm(), before);
    steps.as_array_mut().unwrap().extend([
        json!({"op":"select_faces","by":"bottom","target":{"ref":"floor"}}),
        json!({"op":"export_step","target":{"ref":"floor"}}),
    ]);
    let reply = run(&mut doc, "apply", steps);
    assert!(reply.ok, "{:?}", reply.error);
    let rows = json!(reply.results);
    let id = &rows[0]["object"]["id"];
    assert_eq!(rows[1]["object"]["id"], *id);
    assert_eq!(
        rows[2]["geometry"],
        json!({"vertices":28,"edges":42,"faces":16,
        "bounds":[[1.0,-2.0,3.0],[9.0,4.0,3.25]]})
    );
    let solid = &rows[3]["topology"];
    assert_eq!(solid["watertight"], true);
    assert_eq!(solid["volume_m3"], 9.25);
    assert_eq!(solid["area_m2"], 83.);
    for (j, n) in [(4, 1.), (6, -1.)] {
        assert_eq!(rows[j]["total"], 1);
        assert_eq!(rows[j]["items"][0]["holes"], 2);
        assert_eq!(rows[j]["items"][0]["normal"][2], n);
        assert_eq!(rows[j]["items"][0]["area_m2"], 37.);
    }
    assert_eq!(rows[5]["area_m2"], 37.);
    assert_eq!(rows[5]["perimeter_m"], 36.);
    assert_eq!(rows[5]["loops"], 3);
    assert_eq!(rows[7]["faces"], 16);
    assert_eq!(
        rows[7]["text"]
            .as_str()
            .unwrap()
            .matches("ADVANCED_FACE(")
            .count(),
        16
    );
    let fm = doc.export_fm();
    let raw: Value = serde_json::from_slice(&fm).unwrap();
    let block = &raw["scene"]["protos"][0];
    assert_eq!(block["edges"].as_array().unwrap().len(), 42);
    assert_eq!(block["faces"].as_array().unwrap().len(), 16);
    for i in 0..2 {
        assert_eq!(block["faces"][i]["holes"].as_array().unwrap().len(), 2);
    }
    let mut reloaded = Document::from_fm(&fm).unwrap();
    assert_eq!(reloaded.export_fm(), fm);
    let query = run(
        &mut reloaded,
        "query",
        json!([{"op":"inspect","target":{"id":id}}]),
    );
    assert_eq!(query.results, reply.results[3..4]);
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.export_fm(), before);
    assert!(run(&mut doc, "redo", json!([])).ok);
    assert_eq!(doc.export_fm(), fm);
    for field in ["holes", "vertices"] {
        let mut changed = raw.clone();
        changed["scene"]["protos"][0]["faces"][0][field] = json!([]);
        assert!(Document::from_fm(&serde_json::to_vec(&changed).unwrap()).is_err());
    }
}

#[test]
fn flat_profiles_and_quads_are_not_assumed_to_be_boxes() {
    for corners in [
        json!([[0, 0], [0, 3000], [4000, 3000], [4000, 0], [0, 0]]),
        json!([[-1000, -1000], [2000, 0], [3000, 2500], [0, 2000]]),
        json!([[0, 0], [3000, 0], [2000, 2000]]),
        json!([[0, 0], [1000, 0], [2000, 0], [1000, 3000]]),
    ] {
        for extruded in [false, true] {
            let mut doc = Document::default();
            let mut steps = vec![json!({"op":"polygon","vertices":corners,"as":"shape"})];
            let target = json!({"ref":"shape"});
            if extruded {
                steps.push(json!({"op":"extrude","height":1000,"target":target}));
            }
            steps.push(json!({"op":"measure","target":target}));
            steps.push(json!({"op":"inspect","target":target}));
            let response = run(&mut doc, "apply", json!(steps));
            assert!(response.ok, "{:?}", response.error);
            let rows = json!(response.results);
            let n = if corners.as_array().unwrap().len() == 3 {
                3
            } else {
                4
            };
            let i = 1 + usize::from(extruded);
            assert_eq!(
                rows[i]["geometry"]["edges"],
                n * if extruded { 3 } else { 1 }
            );
            assert_eq!(rows[i + 1]["topology"]["watertight"], extruded);
            let file = doc.export_fm();
            assert_eq!(Document::from_fm(&file).unwrap().export_fm(), file);
        }
    }
}

#[test]
fn invalid_profiles_leave_no_resources_or_history() {
    let rect = json!([[0, 0], [5000, 0], [5000, 5000], [0, 5000]]);
    let inside = json!([[1000, 1000], [4000, 1000], [4000, 4000], [1000, 4000]]);
    let mut doc = Document::default();
    let original = doc.export_fm();
    let status = doc.status();
    for (outer, holes) in [
        (json!([]), json!([])),
        (json!([[0, 0], [1000, 0], [2000, 0]]), json!([])),
        (
            json!([[0, 0], [2000, 0], [1000, 0], [1000, 2000]]),
            json!([]),
        ),
        (
            json!([[0, 0], [3000, 3000], [0, 4000], [3000, 0]]),
            json!([]),
        ),
        (
            json!([[0, 0], [4000, 0], [4000, 2000], [2000, 0], [0, 2000]]),
            json!([]),
        ),
        (
            json!([[0, 0], [0.05, 0], [1000, 1000], [0, 1000]]),
            json!([]),
        ),
        (
            json!([[0.051, 0], [0.149, 0], [1000, 1000], [0, 1000]]),
            json!([]),
        ),
        (
            rect.clone(),
            json!([[[-100, 100], [200, 100], [200, 1000]]]),
        ),
        (rect.clone(), json!([[[0, 100], [200, 100], [200, 1000]]])),
        (rect.clone(), json!([inside, inside])),
        (
            rect.clone(),
            json!([inside, [[2000, 2000], [3000, 2000], [2000, 3000]]]),
        ),
        (
            rect.clone(),
            json!([inside, [[3000, 2000], [4300, 2000], [3100, 3000]]]),
        ),
        (
            rect.clone(),
            json!([[[6000, 1000], [7000, 2000], [6000, 3000]]]),
        ),
        (rect.clone(), json!([[]])),
        (json!(vec![[0, 0]; 513]), json!([])),
        (rect, json!(vec![inside; 33])),
    ] {
        let steps = json!([
            {"op":"define_material","name":"sand","rgb":[1,2,3]},
            {"op":"box","size":[100,200,300]},
            {"op":"polygon","vertices":outer,"holes":holes}
        ]);
        for action in ["validate", "preview", "apply"] {
            let response = run(&mut doc, action, steps.clone());
            assert!(!response.ok && response.results.is_empty());
            let failure = response.error.unwrap();
            assert_eq!(failure.step, Some(2));
            assert!(matches!(
                failure.code.as_str(),
                "polygon" | "size" | "limit"
            ));
            assert_eq!(doc.status(), status);
            assert_eq!(doc.export_fm(), original);
        }
    }
    assert!(!run(&mut doc, "undo", json!([])).ok);
}

#[test]
fn polygon_reports_the_first_bad_edge_before_later_contacts() {
    let mut doc = Document::default();
    let before = doc.status();
    for (ring, fragment) in [
        (
            json!([
                [0, 0],
                [5000, 5000],
                [0, 5000],
                [5000, 0],
                [4000, 0],
                [4800, 0]
            ]),
            "crosses",
        ),
        (
            json!([
                [5000, 0],
                [4000, 0],
                [4800, 0],
                [0, 0],
                [5000, 5000],
                [0, 5000]
            ]),
            "doubles back",
        ),
    ] {
        let steps = json!([{"op":"polygon","vertices":ring}]);
        let reply = run(&mut doc, "apply", steps);
        let error = reply.error.unwrap();
        assert_eq!(error.code, "polygon");
        assert!(error.message.contains(fragment), "{:?}", error);
        assert_eq!(doc.status(), before);
    }
}

#[test]
fn old_profiles_have_a_single_update_and_one_geometry_snapshot_per_edit() {
    let courtyard: Value =
        serde_json::from_str(include_str!("../../../examples/model/courtyard.json")).unwrap();
    for shape in [
        courtyard["steps"][0].clone(),
        json!({"op":"rectangle","as":"floor","size":[8000,6000]}),
        json!({"op":"polygon","as":"floor","vertices":[[0,0],[8000,0],[8000,6000],[0,6000]]}),
    ] {
        let mut doc = Document::default();
        let is_open = shape.get("holes").is_some();
        let steps = json!([
            {"op":"define_layer","name":"Level 3"}, {"op":"activate_layer","name":"Level 3"},
            shape, {"op":"define_material","name":"sand","rgb":[13,64,199]},
            {"op":"paint","target":{"ref":"floor"},"material":"sand"}
        ]);
        let first = run(&mut doc, "apply", steps);
        let id = &first.events[0].changes.created[0];
        let before = doc.export_fm();
        let mut doc = Document::from_fm(&before).unwrap();
        let revision = doc.status();
        let t = json!({"id":id});
        let read = json!({"op":"inspect","target":t});
        let measure = json!({"op":"measure","target":t});
        let extrude = json!({"op":"extrude","target":{"ref":"fromfile"},"height":250});
        let mut edit = json!([
            {"op":"find_objects","filter":{"layer":"Level 3"},"as":"fromfile"},
            measure,read,{"op":"rename","target":t,"name":"Floor"},
            {"op":"rotate_z","target":t,"degrees":90},
            extrude,measure,read,{"op":"select_faces","by":"top","target":t}
        ]);
        let preview = run(&mut doc, "preview", edit.clone());
        assert!(
            preview.ok && preview.events.is_empty(),
            "{:?}",
            preview.error
        );
        assert!(run(&mut doc, "validate", edit.clone()).ok);
        assert_eq!(doc.export_fm(), before);
        let mut invalid = edit.clone();
        invalid.as_array_mut().unwrap().push(extrude);
        let rejected = run(&mut doc, "apply", invalid);
        assert_eq!(rejected.error.unwrap().step, Some(9));
        assert_eq!(doc.status(), revision);
        assert_eq!(doc.export_fm(), before);
        assert!(run(&mut doc, "undo", json!([])).error.is_some());
        let reply = run(&mut doc, "apply", edit.take());
        assert_eq!(reply.results, preview.results);
        let data = json!(&reply.results);
        assert_eq!(data[1]["geometry"]["faces"], 1);
        assert_eq!(data[2]["topology"]["watertight"], false);
        assert_eq!(data[5]["object"]["id"], *id);
        assert_eq!(data[5]["object"]["layer"], "Level 3");
        assert_eq!(data[5]["object"]["material"], "sand");
        assert_eq!(data[6]["geometry"]["faces"], if is_open { 16 } else { 6 });
        assert_eq!(
            data[7]["topology"]["volume_m3"],
            if is_open { 9.25 } else { 12. }
        );
        assert_eq!(data[8]["items"][0]["holes"], if is_open { 2 } else { 0 });
        let changes = &reply.events[0].changes;
        assert!(changes.created.is_empty() && changes.removed.is_empty());
        assert_eq!(changes.updated, std::slice::from_ref(id));
        let after = doc.export_fm();
        let mut reloaded = Document::from_fm(&after).unwrap();
        for d in [&mut doc, &mut reloaded] {
            assert_eq!(
                run(d, "query", json!([measure, read])).results,
                reply.results[6..=7]
            );
        }
        assert!(run(&mut doc, "undo", json!([])).ok);
        assert_eq!(doc.export_fm(), before);
        let redo = run(&mut doc, "redo", json!([]));
        assert_eq!(redo.events[0].changes, *changes);
        assert_eq!(doc.export_fm(), after);
    }
}

#[test]
fn reusing_a_shared_plate_or_exceeding_the_corner_budget_is_atomic() {
    let mut doc = Document::default();
    let make = run(
        &mut doc,
        "apply",
        json!([
            {"op":"rectangle","size":[1000,1000],"as":"p"},
            {"op":"make_component","target":{"ref":"p"}},
            {"op":"instance","target":{"ref":"p"},"origin":[0,0,500]},
            {"op":"rectangle","size":[1000,1000],"origin":[0,0,750]}
        ]),
    );
    let ids = &make.events[0].changes.created;
    let extrude = |i: usize| json!({"op":"extrude","target":{"id":ids[i]},"height":250});
    let before = doc.export_fm();
    for i in 0..2 {
        let denied = run(&mut doc, "apply", json!([extrude(2), extrude(i)]));
        assert_eq!(denied.error.unwrap().code, "shared_geometry");
        assert_eq!(doc.export_fm(), before);
    }
    let mut batch = vec![json!({"op":"cylinder","segments":2048,"radius":2000,"height":2000}); 4];
    batch.push(extrude(2));
    let denied = run(&mut doc, "apply", json!(batch));
    assert_eq!(denied.error.unwrap().code, "limit");
    assert_eq!(doc.export_fm(), before);
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(
        run(&mut doc, "query", json!([{"op":"list"}])).results.len(),
        1
    );
}

#[test]
fn promote_existing_profile_then_reuse_and_split_the_staged_solid() {
    for split in ["none", "owner", "copy"] {
        let mut doc = Document::default();
        let made = run(
            &mut doc,
            "apply",
            json!([
                {"op":"rectangle","size":[4000,3000],"name":"Slab","origin":[2000,3000,0],"as":"base"},
                {"op":"define_material","name":"Clay","rgb":[125,60,48]},
                {"op":"paint","target":{"ref":"base"},"material":"Clay"}
            ]),
        );
        let id = &made.events[0].changes.created[0];
        let before = doc.export_fm();
        let t = json!({"ref":"slab"});
        let s = json!({"ref":"second"});
        let mut steps = vec![
            json!({"op":"find_objects","filter":{"name":"Slab"},"as":"slab"}),
            json!({"op":"extrude","target":t,"height":250}),
            json!({"op":"make_component","target":t}),
            json!({"op":"rotate_z","degrees":90,"target":t}),
            json!({"op":"instance","target":t,"origin":[9000,0,0],"as":"second"}),
            json!({"op":"instance","target":s,"origin":[16000,0,0]}),
            json!({"op":"find_objects","filter":{"instances_of":s}}),
        ];
        if split != "none" {
            steps.push(json!({"op":"make_unique","target":if split=="owner" {&t} else {&s}}));
        }
        steps.extend([
            json!({"op":"find_objects","filter":{"instances_of":s}}),
            json!({"op":"inspect","target":s}),
            json!({"op":"measure","target":s}),
            json!({"op":"list"}),
        ]);
        let rev = doc.status().revision;
        let mut bad = steps.clone();
        bad.push(json!({"op":"make_component","target":t}));
        let refused = run(&mut doc, "apply", json!(bad));
        assert_eq!(refused.error.unwrap().code, "already_component");
        assert!(refused.results.is_empty() && refused.events.is_empty());
        assert_eq!(doc.status().revision, rev);
        for action in ["validate", "preview"] {
            let check = run(&mut doc, action, json!(steps));
            assert!(check.ok, "{:?}", check.error);
            assert_eq!(check.revision, rev);
            assert!(check.events.is_empty());
        }
        assert_eq!(doc.export_fm(), before);
        let reply = run(&mut doc, "apply", json!(steps));
        assert!(reply.ok, "{:?}", reply.error);
        let changes = &reply.events[0].changes;
        assert_eq!(changes.updated, std::slice::from_ref(id));
        assert_eq!(changes.created.len(), 2);
        let rows = json!(reply.results);
        assert_eq!(rows[2]["object"]["id"], *id);
        assert_eq!(rows[2]["object"]["prototype_id"], *id);
        assert_eq!(rows[6]["total"], 3);
        let end = steps.len() - 1;
        assert_eq!(
            rows[end - 3]["total"],
            match split {
                "owner" => 2,
                "copy" => 1,
                _ => 3,
            }
        );
        assert_eq!(rows[end - 2]["topology"]["volume_m3"], 3.);
        assert_eq!(
            rows[end - 1]["geometry"]["bounds"],
            json!([[6., 0., 0.], [9., 4., 0.25]])
        );
        let items = &rows[end]["items"];
        assert_eq!(items[0]["material"], "Clay");
        assert!(items[1]["material"].is_null());
        assert_eq!(
            items[1]["prototype_id"],
            if split == "none" {
                id
            } else {
                &changes.created[0]
            }
            .as_str()
        );
        assert_eq!(
            items[2]["prototype_id"],
            if split == "owner" {
                &changes.created[0]
            } else {
                id
            }
            .as_str()
        );
        let file = doc.export_fm();
        let saved: Value = serde_json::from_slice(&file).unwrap();
        assert_eq!(
            saved["scene"]["protos"].as_array().unwrap().len(),
            if split == "none" { 1 } else { 2 }
        );
        let mut open = Document::from_fm(&file).unwrap();
        for host in [&mut doc, &mut open] {
            let check = run(
                host,
                "query",
                json!([
                    {"op":"inspect","target":{"id":changes.created[0]}},
                    {"op":"measure","target":{"id":changes.created[0]}},
                    {"op":"list"}
                ]),
            );
            assert_eq!(check.results, reply.results[end - 2..]);
        }
        assert!(run(&mut doc, "undo", json!([])).ok);
        assert_eq!(doc.export_fm(), before);
        assert_eq!(run(&mut doc, "redo", json!([])).events[0].changes, *changes);
        assert_eq!(doc.export_fm(), file);
    }
}

#[test]
fn compact_placements_keep_order_pose_aliases_and_unique_edits() {
    let mut doc = Document::default();
    let before = doc.export_fm();
    let steps = json!([
        {"op":"box","size":[200,500,3000],"as":"seed","name":"Post"},
        {"op":"make_component","target":{"ref":"seed"}},
        {"op":"rotate_z","target":{"ref":"seed"},"degrees":90},
        {"op":"define_layer","name":"East"},{"op":"activate_layer","name":"East"},
        {"op":"place_instances","target":{"ref":"seed"},
            "origins":[[1000,2000,0],[2000,2000,0],[3000,2000,0]],
            "names":["A","B","C"],"first_as":"a","last_as":"c"},
        {"op":"measure","target":{"ref":"a"}},
        {"op":"make_unique","target":{"ref":"c"}},
        {"op":"place_instances","target":{"ref":"c"},
            "origins":[[4000,2000,0]],"first_as":"single","last_as":"last"},
        {"op":"get","target":{"ref":"last"}},
        {"op":"find_objects","filter":{"instances_of":{"ref":"single"}}},
        {"op":"list"}
    ]);
    let preview = run(&mut doc, "preview", steps.clone());
    assert!(preview.ok, "{:?}", preview.error);
    assert!(preview.events.is_empty());
    assert_eq!(json!(preview.results)[5]["first_id"], "preview:1");
    assert_eq!(json!(preview.results)[8]["last_id"], "preview:4");
    assert!(run(&mut doc, "validate", steps.clone()).ok);
    assert_eq!(doc.export_fm(), before);
    let r = run(&mut doc, "apply", steps);
    assert!(r.ok, "{:?}", r.error);
    let c = &r.events[0].changes;
    assert_eq!(c.created.len(), 5);
    let ids = &c.created;
    let rows = json!(r.results);
    let items = &rows[11]["items"];
    assert_eq!(
        rows[5],
        json!({"kind":"placements","count":3,"start":1,
        "first_id":ids[1],"last_id":ids[3],"prototype_id":ids[0]})
    );
    assert_eq!(rows[6]["id"], ids[1]);
    assert_eq!(rows[6]["geometry"]["bounds"][0], json!([0.5, 2., 0.]));
    assert_eq!(
        rows[8],
        json!({"kind":"placements","count":1,"start":4,
        "first_id":ids[4],"last_id":ids[4],"prototype_id":ids[3]})
    );
    assert_eq!(rows[9]["object"], items[4]);
    assert_eq!(rows[10]["total"], 2);
    for (i, name) in ["Post", "A", "B", "C", "C"].iter().enumerate() {
        assert_eq!(items[i]["name"], *name);
        assert_eq!(items[i]["id"], ids[i]);
        assert_eq!(items[i]["rotation_z"], 90);
        assert_eq!(items[i]["prototype_id"], ids[if i >= 3 { 3 } else { 0 }]);
        if i > 0 {
            assert_eq!(items[i]["layer"], "East");
        }
    }
    let file = doc.export_fm();
    let mut loaded = Document::from_fm(&file).unwrap();
    assert_eq!(
        run(&mut loaded, "query", json!([{"op":"list"}])).results,
        r.results[11..]
    );
    let undone = run(&mut doc, "undo", json!([]));
    assert_eq!(undone.events[0].changes.removed, *ids);
    assert_eq!(doc.export_fm(), before);
    assert_eq!(run(&mut doc, "redo", json!([])).events[0].changes, *c);
    assert_eq!(doc.export_fm(), file);
}

#[test]
fn compact_failures_report_the_bad_row_and_consume_no_history() {
    let mut doc = Document::default();
    let made = run(
        &mut doc,
        "apply",
        json!([{"op":"box","size":[200,400,100]}]),
    );
    let t = json!({"id":made.events[0].changes.created[0]});
    let before = doc.export_fm();
    let rev = doc.status().revision;
    let rows = json!({"op":"place_instances","target":t,"origins":[[0,0,0],[1000,0,0]]});
    let bad = [
        ("origins", json!([]), "limit", Value::Null),
        (
            "origins",
            json!([[0, 0, 0], [100000000000., 0, 0]]),
            "precision",
            json!(1),
        ),
        ("names", json!(["ok", " "]), "name", json!(1)),
        ("names", json!(["too few"]), "names", Value::Null),
        ("last_as", json!("same"), "duplicate_ref", Value::Null),
    ];
    for (field, value, code, at) in bad {
        let mut step = rows.clone();
        step["first_as"] = json!("same");
        step[field] = value;
        let recipe = json!([{"op":"make_component","target":t},step]);
        for action in ["validate", "preview", "apply"] {
            let r = run(&mut doc, action, recipe.clone());
            assert!(!r.ok && r.results.is_empty() && r.events.is_empty());
            let failure = json!(r.error);
            assert_eq!(failure["step"], 1);
            assert_eq!(failure["code"], code);
            assert_eq!(failure["item"], at);
            assert_eq!(r.revision, rev);
        }
    }
    assert_eq!(
        run(&mut doc, "query", json!([rows])).error.unwrap().code,
        "read_only"
    );
    assert_eq!(
        run(&mut doc, "apply", json!([rows])).error.unwrap().code,
        "not_component"
    );
    assert_eq!(doc.export_fm(), before);
    let many = vec![[0; 3]; 4097];
    let failed = run(
        &mut doc,
        "apply",
        json!([
            {"op":"make_component","target":t},{"op":"place_instances","target":t,"origins":many},
            {"op":"place_instances","target":t,"origins":many}
        ]),
    );
    assert_eq!(failed.error.unwrap().code, "limit");
    assert_eq!(doc.export_fm(), before);
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(
        json!(run(&mut doc, "query", json!([{"op":"list"}])).results)[0]["total"],
        0
    );
}

#[test]
fn regular_grid_reuses_one_mesh_and_is_reversible_at_five_thousand() {
    let mut doc = Document::default();
    let before = doc.export_fm();
    let steps = json!([
        {"op":"cylinder","radius":200,"height":2800,"segments":768,"as":"p","name":"Column"},
        {"op":"make_component","target":{"ref":"p"}},
        {"op":"place_instances","target":{"ref":"p"},"grid":{
            "origin":[4000,0,0],"counts":[25,20,10],"spacing":[4000,-4000,3000]
        },"first_as":"a","last_as":"z"},
        {"op":"get","target":{"ref":"a"}},{"op":"get","target":{"ref":"z"}},
        {"op":"find_objects","filter":{"instances_of":{"ref":"z"}},"offset":5000,"limit":1}
    ]);
    for action in ["validate", "preview"] {
        let r = run(&mut doc, action, steps.clone());
        assert!(r.ok && r.events.is_empty());
        assert_eq!(doc.export_fm(), before);
    }
    let r = run(&mut doc, "apply", steps);
    assert!(r.ok, "{:?}", r.error);
    let ids = &r.events[0].changes.created;
    assert_eq!(
        ids.iter().collect::<std::collections::HashSet<_>>().len(),
        5001
    );
    let result = json!(r.results);
    assert_eq!(result[2]["count"], 5000);
    assert_eq!(result[2]["start"], 1);
    assert_eq!(result[3]["object"]["id"], ids[1]);
    assert_eq!(result[4]["object"]["id"], ids[5000]);
    assert_eq!(result[5]["total"], 5001);
    assert_eq!(result[5]["items"][0], result[4]["object"]);
    let bytes = doc.export_fm();
    let saved: Value = serde_json::from_slice(&bytes).unwrap();
    let scene = &saved["scene"];
    assert_eq!(scene["protos"].as_array().unwrap().len(), 1);
    assert_eq!(scene["protos"][0]["faces"].as_array().unwrap().len(), 770);
    for (i, row) in scene["groups"].as_array().unwrap()[1..].iter().enumerate() {
        assert_eq!(row["uid"], ids[i + 1]);
        assert_eq!(row["proto"], 0);
        assert_eq!(row["name"], "Column");
        let matrix = &row["xform"];
        assert_eq!(matrix[12], ((1 + i % 25) * 4) as f64);
        assert_eq!(matrix[13], -((i / 25 % 20 * 4) as f64));
        assert_eq!(matrix[14], (i / 500 * 3) as f64);
    }
    let mut other = Document::from_fm(&bytes).unwrap();
    assert_eq!(other.export_fm(), bytes);
    let q = run(
        &mut other,
        "query",
        json!([{"op":"get","target":{"id":ids[5000]}}]),
    );
    assert_eq!(q.results[0], r.results[4]);
    assert_eq!(
        run(&mut doc, "undo", json!([])).events[0].changes.removed,
        *ids
    );
    assert_eq!(doc.export_fm(), before);
    assert_eq!(
        run(&mut doc, "redo", json!([])).events[0].changes.created,
        *ids
    );
    assert_eq!(doc.export_fm(), bytes);
}

#[test]
fn grid_precision_and_capacity_fail_before_publication() {
    let mut doc = Document::default();
    let before = doc.export_fm();
    let base = json!({"op":"place_instances","target":{"ref":"p"}});
    let op = |grid: Value| {
        let mut s = base.clone();
        s["grid"] = grid;
        s
    };
    let regular = json!({"counts":[3,2,1],"spacing":[50,-50,0]});
    let mut mixed = op(regular);
    mixed["origins"] = json!([[0, 0, 0]]);
    for (step, code, item) in [
        (base.clone(), "placement", None),
        (mixed, "placement", None),
        (
            op(json!({"counts":[0,2,1],"spacing":[400,400,0]})),
            "grid",
            None,
        ),
        (
            op(json!({"counts":[1,3,1],"spacing":[400,0,0]})),
            "grid",
            None,
        ),
        (
            op(json!({"counts":[4096,4096,4294967295u32],"spacing":[1,1,1]})),
            "limit",
            None,
        ),
        (
            op(json!({"counts":[8192,1,1],"spacing":[1,0,0]})),
            "limit",
            None,
        ),
        (
            op(json!({"counts":[3,2,1],"spacing":[1000,0.01,0],"origin":[0,1000000,0]})),
            "precision",
            Some(3),
        ),
        (
            op(json!({"counts":[2,2,2],"spacing":[1000,1000,0.001],"origin":[0,0,1000000]})),
            "precision",
            Some(4),
        ),
    ] {
        let r = run(
            &mut doc,
            "apply",
            json!([
                {"op":"box","size":[1000,1000,1000],"as":"p"},
                {"op":"make_component","target":{"ref":"p"}},step
            ]),
        );
        let error = r.error.unwrap();
        assert_eq!(error.step, Some(2));
        assert_eq!(error.code, code);
        assert_eq!(error.item, item);
        assert!(r.results.is_empty() && r.events.is_empty());
        assert_eq!(doc.export_fm(), before);
    }
}

fn changes(doc: &mut Document, since: &str, limit: usize) -> Reply {
    let request = json!({"version":1,"action":"query","steps":[
        {"op":"changes_since","since":since,"limit":limit}]});
    doc.execute_json(Access::READ, &serde_json::to_vec(&request).unwrap())
}

#[test]
fn observe_committed_events_only_and_resume_without_replaying_edits() {
    let mut doc = Document::default();
    let rev = doc.status().revision;
    let empty = json!([{"kind":"changes","items":[],"more":false,"next":rev}]);
    assert_eq!(json!(changes(&mut doc, &rev, 2).results), empty);
    assert!(run(&mut doc, "validate", recipe()).ok);
    assert!(run(&mut doc, "preview", recipe()).ok);
    assert_eq!(json!(changes(&mut doc, &rev, 2).results), empty);
    let created = run(&mut doc, "apply", recipe());
    let uid = &created.events[0].changes.created[0];
    let bad = run(
        &mut doc,
        "apply",
        json!([
            {"op":"rename","target":{"id":uid},"name":"temporary"},
            {"op":"translate","target":{"ref":"missing"},"delta":[1,1,1]}
        ]),
    );
    assert!(!bad.ok && bad.events.is_empty());
    let assigned = run(
        &mut doc,
        "apply",
        json!([
            {"op":"define_layer","name":"墙"},
            {"op":"activate_layer","name":"墙"},
            {"op":"assign_layer","layer":"墙","target":{"id":uid}}
        ]),
    );
    let undone = run(&mut doc, "undo", json!([]));
    let redone = run(&mut doc, "redo", json!([]));
    let file = doc.export_fm();
    let first = changes(&mut doc, &rev, 2);
    assert!(first.ok && first.events.is_empty());
    assert_eq!(first.revision, redone.revision);
    assert_eq!(
        json!(first.results),
        json!([{"kind":"changes","next":assigned.revision,
        "items":[created.events[0],assigned.events[0]],"more":true}])
    );
    let second = changes(&mut doc, &assigned.revision, 3);
    assert_eq!(
        json!(second.results),
        json!([{"kind":"changes","next":redone.revision,
        "items":[undone.events[0],redone.events[0]],"more":false}])
    );
    assert_eq!(doc.export_fm(), file);
    assert_eq!(doc.status().revision, redone.revision);
    let mut reopened = Document::from_fm(&file).unwrap();
    assert_eq!(
        changes(&mut reopened, &redone.revision, 2)
            .error
            .unwrap()
            .code,
        "resync_required"
    );
    assert_eq!(
        changes(&mut doc, &reopened.status().revision, 2)
            .error
            .unwrap()
            .code,
        "resync_required"
    );
    let prior = run(&mut doc, "undo", json!([]));
    assert_eq!(prior.events[0].changes, undone.events[0].changes);
}

#[test]
fn event_window_and_page_limits_never_return_a_partial_history_as_complete() {
    let mut doc = Document::default();
    let rev = doc.status().revision;
    let first = run(&mut doc, "apply", recipe());
    let uid = &first.events[0].changes.created[0];
    for i in 0..64 {
        assert!(
            run(
                &mut doc,
                "apply",
                json!([
            {"op":"rename","target":{"id":uid},"name":format!("wall-{i}")}])
            )
            .ok
        );
    }
    let current = doc.status().revision;
    for limit in [0, 65] {
        assert_eq!(
            changes(&mut doc, &current, limit).error.unwrap().code,
            "limit"
        );
    }
    let expired = changes(&mut doc, &rev, 1);
    assert!(!expired.ok && expired.results.is_empty() && expired.events.is_empty());
    assert_eq!(expired.error.unwrap().code, "resync_required");
    let full = changes(&mut doc, &first.revision, 64);
    let page = &json!(full.results)[0];
    assert_eq!(page["items"].as_array().unwrap().len(), 64);
    assert_eq!(page["next"], current);
    assert_eq!(page["more"], false);
    let mixed = run(
        &mut doc,
        "apply",
        json!([
      {"op":"rename","target":{"id":uid},"name":"bad"},
      {"op":"changes_since","since":current}]),
    );
    assert_eq!(mixed.error.unwrap().code, "invalid_request");
    assert_eq!(doc.status().revision, current);
    let stale = json!({"version":1,"action":"query","base":rev,
        "steps":[{"op":"changes_since","since":current}]});
    assert_eq!(
        doc.execute_json(Access::READ, &serde_json::to_vec(&stale).unwrap())
            .error
            .unwrap()
            .code,
        "conflict"
    );
}

#[test]
fn event_references_are_shared_and_evicted_in_whole_transactions() {
    use formo_api::Outcome;
    use std::sync::Arc;
    let mut doc = Document::default();
    let source = run(
        &mut doc,
        "apply",
        json!([
            {"op":"box","as":"p","size":[100,100,100]},
            {"op":"make_component","target":{"ref":"p"}}
        ]),
    );
    let id = &source.events[0].changes.created[0];
    let grid = json!([{"op":"place_instances","target":{"id":id},
        "grid":{"origin":[2000,0,0],"spacing":[2000,0,0],"counts":[8192,1,1]}}]);
    let created = run(&mut doc, "apply", grid);
    let undo = run(&mut doc, "undo", json!([]));
    let read = changes(&mut doc, &source.revision, 2);
    let Outcome::Changes { items, more, next } = &read.results[0] else {
        panic!()
    };
    assert!(!more && next == &undo.revision);
    assert!(
        Arc::ptr_eq(&items[0].changes, &created.events[0].changes)
            && Arc::ptr_eq(&items[1].changes, &undo.events[0].changes)
    );
    assert_eq!(items[0].changes.created.len(), 8192);
    for event in items {
        assert_eq!(event.changes.reference_count(), 8192);
        assert_eq!(event.changes.definitions.len(), 1);
        assert_eq!(&event.changes.definitions[0].prototype_id, id);
    }
    assert_eq!(items[0].changes.created, items[1].changes.removed);
    let redo = run(&mut doc, "redo", json!([]));
    assert_eq!(
        changes(&mut doc, &source.revision, 2).error.unwrap().code,
        "resync_required"
    );
    let recent = changes(&mut doc, &created.revision, 2);
    let Outcome::Changes { items: tail, .. } = &recent.results[0] else {
        panic!()
    };
    assert!(
        Arc::ptr_eq(&items[1].changes, &tail[0].changes)
            && Arc::ptr_eq(&redo.events[0].changes, &tail[1].changes)
    );
    assert!(Arc::ptr_eq(&tail[1].changes, &items[0].changes));
    assert_eq!(tail[1].changes.created, items[0].changes.created);
    let again = run(&mut doc, "undo", json!([]));
    assert!(Arc::ptr_eq(&again.events[0].changes, &items[1].changes));
    assert_ne!(again.revision, undo.revision);
}

#[test]
fn mirrored_family_preserves_definitions_outward_faces_and_exact_history() {
    let mut doc = Document::default();
    let base = run(
        &mut doc,
        "apply",
        json!([
            {"op":"define_layer","name":"西区"}, {"op":"activate_layer","name":"西区"},
            {"op":"define_material","name":"灰","rgb":[75,86,99]},
            {"op":"box","as":"a","size":[4000,250,3000],"origin":[1000,2000,500]},
            {"op":"make_component","target":{"ref":"a"}},
            {"op":"paint","target":{"ref":"a"},"material":"灰"},
            {"op":"instance","target":{"ref":"a"},"origin":[10000,2000,500]}
        ]),
    );
    let ids = &base.events[0].changes.created;
    let a = json!({"id":ids[0]});
    let b = json!({"id":ids[1]});
    let original = doc.export_fm();
    let steps = json!([
        {"op":"inspect","target":b},
        {"op":"mirror","axis":"x","at":2000,"target":a},
        {"op":"measure","target":a},
        {"op":"select_faces","target":a,"by":"max_x"},
        {"op":"inspect","target":a},
        {"op":"section","target":a,"z":2000},
        {"op":"clearance","a":a,"b":b},
        {"op":"get","target":b},
        {"op":"instance","target":a,"as":"peer","origin":[13000,5000,500]},
        {"op":"rotate_z","target":{"ref":"peer"},"degrees":90},
        {"op":"measure","target":{"ref":"peer"}},
        {"op":"export_step","target":a}
    ]);
    let p = run(&mut doc, "preview", steps.clone());
    assert!(p.ok, "{:?}", p.error);
    assert_eq!(doc.export_fm(), original);
    let r = run(&mut doc, "apply", steps);
    assert!(r.ok, "{:?}", r.error);
    assert_eq!(r.events[0].changes.updated, ids[..1]);
    let row = json!(r.results);
    let item = &row[1]["object"];
    assert_eq!(item["id"], ids[0]);
    assert_eq!(item["prototype_id"], ids[0]);
    assert_eq!(item["material"], "灰");
    assert_eq!(item["layer"], "西区");
    assert_eq!(item["mirrored"], true);
    assert_eq!(item["rotation_z"], 180);
    assert_eq!(
        row[2]["geometry"]["bounds"],
        json!([[-1., 2., 0.5], [3., 2.25, 3.5]])
    );
    assert_eq!(row[3]["items"][0]["normal"], json!([1., 0., 0.]));
    assert_eq!(row[3]["items"][0]["center"], json!([3., 2.125, 2.]));
    assert_eq!(row[4]["topology"], row[0]["topology"]);
    assert_eq!(row[4]["topology"]["volume_m3"], 3.);
    assert_eq!(row[5]["area_m2"], 1.);
    assert_eq!(row[6]["gap_m"], 7.);
    assert!(row[7]["object"].get("mirrored").is_none());
    assert_eq!(row[8]["object"]["mirrored"], true);
    assert_eq!(row[9]["object"]["rotation_z"], 270);
    assert_eq!(
        row[10]["geometry"]["bounds"],
        json!([[12.75, 1., 0.5], [13., 5., 3.5]])
    );
    assert_eq!(row[11]["volume_m3"], 3.);
    let after = doc.export_fm();
    let mut reopened = Document::from_fm(&after).unwrap();
    let read = json!([{"op":"list"},{"op":"select_faces","target":a,"by":"max_x"},
                      {"op":"measure","target":b},{"op":"inspect","target":a}]);
    assert_eq!(
        run(&mut doc, "query", read.clone()).results,
        run(&mut reopened, "query", read).results
    );
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.export_fm(), original);
    assert!(run(&mut doc, "redo", json!([])).ok);
    assert_eq!(doc.export_fm(), after);
}

#[test]
fn mirrored_hole_and_its_center_use_projected_winding_without_changing_the_source() {
    let mut doc = Document::default();
    let mut steps = slab();
    steps.as_array_mut().unwrap().extend([
        json!({"op":"mirror","target":{"ref":"floor"},"axis":"y","at":0}),
        json!({"op":"select_faces","by":"top","target":{"ref":"floor"}}),
        json!({"op":"section","z":3125,"target":{"ref":"floor"}}),
        json!({"op":"inspect","target":{"ref":"floor"}}),
        json!({"op":"export_step","target":{"ref":"floor"}}),
    ]);
    let r = run(&mut doc, "apply", steps);
    assert!(r.ok, "{:?}", r.error);
    let row = json!(r.results);
    let original = &row[4]["items"][0];
    let mirrored = &row[7]["items"][0];
    assert_eq!(mirrored["holes"], 2);
    assert_eq!(mirrored["normal"], original["normal"]);
    assert_eq!(mirrored["area_m2"], original["area_m2"]);
    assert_eq!(mirrored["center"][0], original["center"][0]);
    assert_eq!(
        mirrored["center"][1],
        -original["center"][1].as_f64().unwrap()
    );
    assert_eq!(row[8]["loops"], 3);
    assert_eq!(row[8]["area_m2"], 37.);
    assert_eq!(row[9]["topology"]["volume_m3"], 9.25);
    assert_eq!(row[10]["faces"], 16);
    // AP214 recomputes volume from the reflected shell in millimetres.
    assert!((row[10]["volume_m3"].as_f64().unwrap() - 9.25).abs() <= 16. * f64::EPSILON * 9.25);
}

#[test]
fn reflected_odd_segment_cylinder_is_verified_in_every_upright_orientation() {
    for axis in ["x", "y"] {
        for turn in [0, 90, 180, 270] {
            let mut doc = Document::default();
            let r = run(
                &mut doc,
                "apply",
                json!([
                    {"op":"cylinder","as":"c","origin":[1250,2500,3000],"height":2000,"radius":1000,"segments":37},
                    {"op":"make_component","target":{"ref":"c"}},
                    {"op":"rotate_z","degrees":turn,"target":{"ref":"c"}},
                    {"op":"mirror","target":{"ref":"c"},"axis":axis},
                    {"op":"inspect","target":{"ref":"c"}},
                    {"op":"instance","target":{"ref":"c"},"as":"p","origin":[8500,0,0]},
                    {"op":"mirror","target":{"ref":"p"},"axis":axis},
                    {"op":"select_faces","target":{"ref":"p"},"by":"top"},
                    {"op":"export_step","target":{"ref":"c"},"representation":"analytic_cylinder"}
                ]),
            );
            assert!(r.ok, "{axis} {turn} {:?}", r.error);
            let fields = json!(r.results);
            assert_eq!(fields[4]["topology"]["watertight"], true);
            assert!(fields[6]["object"].get("mirrored").is_none());
            assert_eq!(
                fields[6]["object"]["rotation_z"].as_i64().unwrap_or(0),
                turn
            );
            assert_eq!(fields[7]["items"][0]["normal"][2], 1.);
            assert_eq!(fields[8]["faces"], 3);
            let mut open = Document::from_fm(&doc.export_fm()).unwrap();
            let id = &r.events[0].changes.created[0];
            let check = run(
                &mut open,
                "query",
                json!([
                {"op":"export_step","target":{"id":id},"representation":"analytic_cylinder"}]),
            );
            assert!(check.ok, "{:?}", check.error);
            assert_eq!(json!(check.results)[0]["volume_m3"], fields[8]["volume_m3"]);
        }
    }
}

#[test]
fn mirror_batch_is_an_involution_and_a_bad_plane_writes_nothing() {
    let mut doc = Document::default();
    let base = run(
        &mut doc,
        "apply",
        json!([
            {"op":"box","as":"p","size":[125,500,1600],"origin":[2000,-1000,0]},
            {"op":"make_component","target":{"ref":"p"}},
            {"op":"place_instances","target":{"ref":"p"},"origins":[[3500,2000,0],[6500,-1500,0]]},
            {"op":"rotate_z","target":{"ref":"p"},"degrees":90}
        ]),
    );
    let ids = &base.events[0].changes.created;
    let before = doc.export_fm();
    let step = json!({"op":"edit_objects","targets":{"expected":3,"filter":{"instances_of":{"id":ids[0]}}},
                    "edit":{"op":"mirror","axis":"y","at":250}});
    for _ in 0..2 {
        let done = run(&mut doc, "apply", json!([step]));
        assert!(done.ok, "{:?}", done.error);
        assert_eq!(&done.events[0].changes.updated, ids);
    }
    assert_eq!(doc.export_fm(), before);
    let v = doc.status().revision;
    let bad = run(
        &mut doc,
        "apply",
        json!([
            step,{"op":"mirror","axis":"x","at":9e12,"target":{"id":ids[1]}}
        ]),
    );
    assert_eq!(bad.error.unwrap().code, "range");
    assert!(bad.results.is_empty() && bad.events.is_empty());
    assert_eq!(bad.revision, v);
    assert_eq!(doc.export_fm(), before);
}

#[test]
fn mirror_and_resize_reject_plane_rounding_before_the_edit_is_committed() {
    let mut doc = Document::default();
    let base = run(&mut doc, "apply", json!([{"op":"box","size":[1000,1000,1000]}]));
    let target = json!({"id":base.events[0].changes.created[0]});
    let before = doc.export_fm();
    for edit in [
        json!({"op":"mirror","axis":"x","at":10000000.4,"target":target}),
        json!({"op":"resize_prism","x":[0,10000000.4],"y":[0,1000],"height":1000,"target":target}),
        json!({"op":"resize_prism","x":[0,1000],"y":[0,10000000.4],"height":1000,"target":target}),
    ] {
        for action in ["preview", "apply"] {
            let result = run(&mut doc, action, json!([
                {"op":"rename","target":target,"name":"discard me"}, edit
            ]));
            assert_eq!(result.error.unwrap().code, "precision");
            assert!(result.events.is_empty() && result.results.is_empty());
            assert_eq!(result.revision, base.revision);
            assert_eq!(doc.export_fm(), before);
        }
    }
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert!(run(&mut doc, "redo", json!([])).ok);
    assert_eq!(doc.export_fm(), before);
}

#[test]
fn move_vertices_checks_each_requested_endpoint_before_rounding() {
    let mut doc = Document::default();
    let before = doc.export_fm();
    let steps = |x: f64| {
        json!([
            {"op":"linework","as":"line","points":[[0,0,0],[1000,0,0]]},
            {"op":"edit_topology","target":{"ref":"line"},"edit":{
                "kind":"move_vertices","positions":[
                    {"vertex":0,"point":[500,0,0]},
                    {"vertex":1,"point":[x,0,0]}
                ]
            }}
        ])
    };
    for action in ["preview", "apply"] {
        let failed = run(&mut doc, action, steps(10_000_000.4));
        assert_eq!(failed.error.unwrap().code, "precision");
        assert!(failed.events.is_empty() && failed.results.is_empty());
        assert_eq!(doc.export_fm(), before);
    }
    assert!(run(&mut doc, "apply", steps(10_000_000.)).ok);
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.export_fm(), before);
}

fn workbench_scene(doc: &Document) -> Value {
    let mut file: Value = serde_json::from_slice(&doc.export_fm()).unwrap();
    file["app_version"] = json!("0.6.3.2");
    file["layout"] = json!("plain-json");
    let scene = file["scene"].as_object_mut().unwrap();
    scene.insert(
        "dimension_style".into(),
        json!({"decimals":2,"units":"m","font_size":9,
        "color":[45,55,75],"norma":"iso","base_step_mm":8.0,"ends":"tick","show_unit":true}),
    );
    scene.insert(
        "units".into(),
        json!({"length":"ft","precision":4,"decimal":","}),
    );
    if scene["materials"] == json!([]) {
        scene.remove("materials");
    }
    if scene["groups"] == json!([]) {
        scene.remove("groups");
        scene.remove("protos");
    }
    file
}

#[test]
fn empty_workbench_saves_gain_and_lose_their_first_object_in_one_edit() {
    let source = Document::default();
    let file = workbench_scene(&source);
    let mut doc = Document::from_fm(&serde_json::to_vec(&file).unwrap()).unwrap();
    let empty = doc.export_fm();
    assert_eq!(serde_json::from_slice::<Value>(&empty).unwrap(), file);
    assert!(run(&mut doc, "apply", recipe()).ok);
    let painted = doc.export_fm();
    let grown: Value = serde_json::from_slice(&painted).unwrap();
    assert_eq!(grown["scene"]["materials"][0]["name"], "砂岩");
    assert_eq!(grown["scene"]["units"], file["scene"]["units"]);
    assert_eq!(Document::from_fm(&painted).unwrap().export_fm(), painted);
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.export_fm(), empty);
    assert!(run(&mut doc, "redo", json!([])).ok);
    assert_eq!(doc.export_fm(), painted);
}

fn junction_line(doc: &mut Document, points: Value) -> Reply {
    doc.execute_gesture(
        serde_json::from_value(json!({"version":1,"action":"apply",
        "base":doc.status().revision,"unit":"m","steps":[{"op":"linework","points":points}]}))
        .unwrap(),
    )
}

#[test]
fn arc_across_tilted_panels_preserves_lineage_and_finishes() {
    for reverse in [false, true] {
        let mut doc = Document::default();
        let mut edges = [
            [0, 1],
            [1, 2],
            [2, 3],
            [3, 7],
            [7, 6],
            [6, 5],
            [5, 4],
            [4, 0],
            [1, 5],
            [2, 6],
        ];
        let mut faces = [[[0, 1, 5, 4]], [[1, 2, 6, 5]], [[2, 3, 7, 6]]];
        if reverse {
            edges.reverse();
            faces.reverse();
        }
        let made = run(
            &mut doc,
            "apply",
            json!([
                {"op":"define_layer","name":"Panel"},
                {"op":"define_material","name":"A","rgb":[24,12,99]},
                {"op":"define_material","name":"B","rgb":[92,44,12]},
                {"op":"build_mesh","mesh":{
                    "points":[[0,0,0],[750,0,0],[1500,0,0],[2000,0,0],[0,2000,2000],[750,2000,2000],[1500,2000,2000],[2000,2000,2000]],
                    "edges":edges,"faces":faces},
                 "attributes":{"faces":[{"face":1,"layer":"Panel","material":"A","back_material":"B"}]}}
            ]),
        );
        assert!(made.ok, "{:?}", made.error);
        let t = json!({"id":made.events[0].changes.created[0]});
        let read = json!({"op":"read_meshes","targets":[t],"with_attributes":true});
        let q = run(&mut doc, "query", json!([read]));
        let h = json!(q.results)[0]["instances"][0]["handle"].clone();
        let bound = run(
            &mut doc,
            "apply",
            json!([{"op":"add_dimension","target":t,"binding":{"kind":"vertices","expected":h,"vertices":[1,5]},"offset":[150,0,0]}]),
        );
        assert!(bound.ok, "{:?}", bound.error);
        let mut points = [[0., 0.75, 0.75], [1., 1., 1.], [2., 0.75, 0.75]];
        if reverse {
            points.reverse();
        }
        let draw = |doc: &mut Document, p: Value| {
            doc.execute_gesture(
                serde_json::from_value(
                    json!({"version":1,"base":doc.status().revision,"unit":"m","action":"apply",
            "steps":[{"op":"get","target":t},{"op":"draw_curve","points":p}]}),
                )
                .unwrap(),
            )
        };
        let before = doc.export_fm();
        for state in [json!({"locked":true}), json!({"visible":false})] {
            let mut step = json!({"op":"set_layer_state","name":"Panel"});
            step.as_object_mut()
                .unwrap()
                .extend(state.as_object().unwrap().clone());
            assert!(run(&mut doc, "apply", json!([step])).ok);
            let locked = doc.export_fm();
            let failed = draw(&mut doc, json!(points));
            assert!(!failed.ok && failed.events.is_empty());
            assert_eq!(doc.export_fm(), locked);
            assert!(run(&mut doc, "undo", json!([])).ok);
        }
        let back = draw(&mut doc, json!([[0, 0.5, 0.5], [1, 1, 1], [0, 1.5, 1.5]]));
        assert!(!back.ok && back.events.is_empty());
        assert_eq!(doc.export_fm(), before);
        let split = draw(&mut doc, json!(points));
        assert!(split.ok, "{:?}", split.error);
        assert_eq!(split.events.len(), 1);
        let after = doc.export_fm();
        let [e, f] = if reverse { [0, 1] } else { [8, 9] };
        let refs = json!({"op":"resolve_elements","target":t,"from":h,"elements":[
            {"kind":"edge","index":e},{"kind":"edge","index":f},{"kind":"face","index":0},{"kind":"face","index":1},{"kind":"face","index":2}]});
        let verify = |doc: &mut Document| {
            let r = run(doc, "query", json!([refs, read]));
            assert!(r.ok, "{:?}", r.error);
            let data = json!(r.results);
            let rows = data[0]["matches"].as_array().unwrap();
            assert_eq!(rows.len(), 5);
            for row in rows {
                assert_eq!(row["state"], "ambiguous");
                assert_eq!(row["targets"].as_array().unwrap().len(), 2);
            }
            let mesh = &data[1]["definitions"][0];
            assert_eq!(mesh["faces"].as_array().unwrap().len(), 6);
            assert_eq!(mesh["edges"].as_array().unwrap().len(), 18);
            let paint = data[1]["attributes"][0]["faces"].as_array().unwrap();
            assert_eq!(paint.len(), 2);
            assert!(paint.iter().all(|p| p["material"] == "A"
                && p["back_material"] == "B"
                && p["layer"] == "Panel"
                && rows[3]["targets"].as_array().unwrap().contains(&p["face"])));
        };
        verify(&mut doc);
        assert!(run(&mut doc, "undo", json!([])).ok);
        assert_eq!(doc.export_fm(), before);
        assert!(run(&mut doc, "redo", json!([])).ok);
        assert_eq!(doc.export_fm(), after);
        let mut opened = Document::from_fm(&after).unwrap();
        verify(&mut opened);
    }
}

#[test]
fn arc_across_a_vertex_needs_a_complete_planar_fan() {
    for (gap, rise) in [(false, 0), (false, 500), (true, 0)] {
        let mut doc = Document::default();
        let mut faces = vec![[[0, 1, 4, 3]], [[4, 5, 8, 7]]];
        if !gap {
            faces.extend([[[1, 2, 5, 4]], [[3, 4, 7, 6]]]);
        }
        let made = run(
            &mut doc,
            "apply",
            json!([{"op":"build_mesh","mesh":{
            "points":[[0,0,0],[1000,0,0],[2000,0,rise],[0,1000,0],[1000,1000,0],[2000,1000,rise],[0,2000,0],[1000,2000,0],[2000,2000,rise]],
            "edges":[[0,1],[1,2],[3,4],[4,5],[6,7],[7,8],[0,3],[3,6],[1,4],[4,7],[2,5],[5,8]],
            "faces":faces}}]),
        );
        assert!(made.ok, "{:?}", made.error);
        let t = json!({"id":made.events[0].changes.created[0]});
        let before = doc.export_fm();
        let split=doc.execute_gesture(serde_json::from_value(json!({"version":1,"base":doc.status().revision,"unit":"mm","action":"apply",
            "steps":[{"op":"get","target":t},{"op":"draw_curve","points":[[0,250,0],[1000,1000,0],[2000,1500,rise]]}]})).unwrap());
        if gap || rise != 0 {
            assert!(!split.ok && split.events.is_empty());
            assert_eq!(doc.export_fm(), before);
        } else {
            assert!(split.ok, "{:?}", split.error);
            assert_eq!(split.events.len(), 1);
            let mut reopened = Document::from_fm(&doc.export_fm()).unwrap();
            let r = run(
                &mut reopened,
                "query",
                json!([{"op":"read_meshes","targets":[t]}]),
            );
            assert!(r.ok, "{:?}", r.error);
            let d = &json!(r.results)[0]["definitions"][0];
            assert_eq!(d["faces"].as_array().unwrap().len(), 6);
            assert_eq!(d["points"].as_array().unwrap().len(), 11);
        }
    }
}

#[test]
fn arc_terrace_handle_lineage_and_protected_ledge() {
    for flipped in [false, true] {
        let mut doc = Document::default();
        let made = run(
            &mut doc,
            "apply",
            json!([{"op":"rectangle","size":[2000,2000]}]),
        );
        let t = json!({"id":made.events[0].changes.created[0]});
        let mut points = [[1., 0., 0.], [1.5, 0.125, 0.], [2., 1., 0.]];
        if flipped {
            points.reverse();
        }
        let split = doc.execute_gesture(
            serde_json::from_value(
                json!({"version":1,"base":doc.status().revision,"unit":"m","action":"apply",
            "steps":[{"op":"get","target":t},{"op":"draw_curve","points":points}]}),
            )
            .unwrap(),
        );
        assert!(split.ok, "{:?}", split.error);
        let read = json!({"op":"read_meshes","targets":[t]});
        let inspect = |doc: &mut Document| {
            let r = run(doc, "query", json!([read]));
            assert!(r.ok, "{:?}", r.error);
            json!(r.results)[0].clone()
        };
        let pull = |h: &Value, face: usize, by: i32| json!({"op":"edit_topology","target":t,"expected":h,"edit":{"kind":"pull_face","face":face,"distance":by}});
        for (face, height) in [(0, 400), (1, 250)] {
            let q = inspect(&mut doc);
            let h = &q["instances"][0]["handle"];
            let result = run(&mut doc, "apply", json!([pull(h, face, height)]));
            assert!(result.ok, "{:?}", result.error);
            assert_eq!(result.events.len(), 1);
        }
        let q = inspect(&mut doc);
        let h = &q["instances"][0]["handle"];
        let definition = &q["definitions"][0];
        let locate = |z: f64| {
            definition["edges"]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
                .find(|(_, e)| {
                    let [a, b] =
                        [0, 1].map(|j| &definition["points"][e[j].as_u64().unwrap() as usize]);
                    (a[2].as_f64().unwrap() * 1000. - z).abs() < 0.001
                        && b[2] == a[2]
                        && a[0] != b[0]
                        && a[1] != b[1]
                })
                .unwrap()
                .0
        };
        let moving = locate(400.);
        let fixed = locate(250.);
        let base = locate(0.);
        let source = &definition["edges"][moving];
        let bind = json!({"op":"add_dimension","target":t,"binding":{"kind":"vertices","expected":h,"vertices":source},"offset":[0,0,150]});
        let bound = run(&mut doc, "apply", json!([bind]));
        assert!(bound.ok, "{:?}", bound.error);
        let locked = doc.export_fm();
        let reach = pull(h, 2, -150);
        let rejected = run(&mut doc, "apply", json!([reach]));
        assert!(
            !rejected.ok && rejected.events.is_empty(),
            "must not detach a dimension"
        );
        assert_eq!(doc.export_fm(), locked);
        assert!(run(&mut doc, "undo", json!([])).ok);
        let prior = doc.export_fm();
        let ok = run(&mut doc, "apply", json!([reach]));
        assert!(ok.ok, "{:?}", ok.error);
        assert_eq!(ok.events.len(), 1);
        let merged = doc.export_fm();
        let stale = run(&mut doc, "apply", json!([reach]));
        assert!(!stale.ok && stale.events.is_empty());
        assert_eq!(doc.export_fm(), merged);
        let refs = json!({"op":"resolve_elements","target":t,"from":h,"elements":[
            {"kind":"edge","index":moving},{"kind":"edge","index":fixed},{"kind":"edge","index":base}]});
        let verify = |doc: &mut Document| {
            let r = run(doc, "query", json!([refs]));
            assert!(r.ok, "{:?}", r.error);
            let data = json!(r.results);
            let matches = &data[0]["matches"];
            for i in 0..3 {
                assert_eq!(matches[i]["state"], "unique");
            }
            assert_eq!(matches[0]["targets"], matches[1]["targets"]);
            assert_eq!(matches[2]["targets"], json!([base]));
        };
        verify(&mut doc);
        assert!(run(&mut doc, "undo", json!([])).ok);
        assert_eq!(doc.export_fm(), prior);
        assert!(run(&mut doc, "redo", json!([])).ok);
        assert_eq!(doc.export_fm(), merged);
        let mut opened = Document::from_fm(&merged).unwrap();
        verify(&mut opened);
    }
}

#[test]
fn arc_junction_split_lineage_and_anchored_tail_after_reopen() {
    for crossing in [false, true] {
        let mut doc = Document::default();
        let made = run(
            &mut doc,
            "apply",
            json!([{"op":"draw_curve","points":[[0,0,0],[1000,1000,0],[2000,0,0],[3000,1000,0]]}]),
        );
        assert!(made.ok, "{:?}", made.error);
        let id = &made.events[0].changes.created[0];
        let t = json!({"id":id});
        let read = json!({"op":"read_meshes","targets":[t]});
        let q = run(&mut doc, "query", json!([read]));
        let handle = &json!(q.results)[0]["instances"][0]["handle"];
        let bound = run(
            &mut doc,
            "apply",
            json!([{"op":"add_dimension","target":t,
            "binding":{"kind":"vertices","expected":handle,"vertices":[2,3]},"offset":[0,0,250]}]),
        );
        assert!(bound.ok, "{:?}", bound.error);
        let before = doc.export_fm();
        let line = if crossing {
            json!([[-0.25, 0.5, 0.], [2., 0.5, 0.]])
        } else {
            json!([[0.25, 0.25, 0.], [0.25, 0.25, 1.]])
        };
        let r = junction_line(&mut doc, line);
        assert!(r.ok, "{:?}", r.error);
        assert_eq!(r.events.len(), 1);
        let query = json!([read,{"op":"resolve_elements","target":t,"from":handle,"elements":[
            {"kind":"edge","index":0},{"kind":"edge","index":1},{"kind":"edge","index":2},
            {"kind":"vertex","index":2},{"kind":"vertex","index":3}]}]);
        let resolve = run(&mut doc, "query", query.clone());
        assert!(resolve.ok, "{:?}", resolve.error);
        let data = json!(resolve.results);
        let matches = &data[1]["matches"];
        assert_eq!(matches[0]["state"], "ambiguous");
        assert_eq!(matches[0]["targets"], json!([0, 1]));
        assert_eq!(
            matches[1]["targets"],
            if crossing { json!([2, 3]) } else { json!([2]) }
        );
        let tail = if crossing { 4 } else { 3 };
        assert_eq!(matches[2]["targets"], json!([tail]));
        for v in 2..=3 {
            let m = &matches[v + 1];
            assert_eq!(m["state"], "unique");
            let dest = m["targets"][0].as_u64().unwrap() as usize;
            assert_eq!(
                data[0]["definitions"][0]["points"][dest],
                json!(q.results)[0]["definitions"][0]["points"][v]
            );
        }
        let bytes = doc.export_fm();
        let saved: Value = serde_json::from_slice(&bytes).unwrap();
        let dimension = &saved["scene"]["dimensions"][0];
        assert_eq!(dimension["a"], json!([2., 0., 0.]));
        assert_eq!(dimension["b"], json!([3., 1., 0.]));
        let mut reopened = Document::from_fm(&bytes).unwrap();
        assert_eq!(reopened.export_fm(), bytes);
        assert_eq!(run(&mut reopened, "query", query).results, resolve.results);
        assert!(run(&mut doc, "undo", json!([])).ok);
        assert_eq!(doc.export_fm(), before);
        assert!(run(&mut doc, "redo", json!([])).ok);
        assert_eq!(doc.export_fm(), bytes);
    }
}

#[test]
fn arc_junction_gaps_overlap_lock_and_rounded_near_miss() {
    for case in 0..5 {
        let mut doc = Document::default();
        let recipe = json!([{"op":"define_layer","name":"Arc"},{"op":"activate_layer","name":"Arc"},
            {"op":"draw_curve","points":[[0,0,0],[1000,1000,0],[2000,0,0]]},
            {"op":"activate_layer","name":"Layer 0"}]);
        let mut recipe = recipe;
        if case != 2 {
            recipe.as_array_mut().unwrap().pop();
        }
        assert!(run(&mut doc, "apply", recipe).ok);
        if case == 2 {
            assert!(
                run(
                    &mut doc,
                    "apply",
                    json!([{"op":"set_layer_state","name":"Arc","locked":true}])
                )
                .ok
            );
        }
        let before = doc.export_fm();
        let p = f32::from_bits(0.5f32.to_bits() + 1) as f64;
        let line = match case {
            0 => json!([[0.25, 0.25, 0.], [0.75, 0.75, 0.]]),
            1 => json!([[0.00003, 0.00003, 0.], [0.00003, 0.00003, 1.]]),
            2 => json!([[0.5, 0.5, 0.], [0.5, 0.5, 1.]]),
            3 => json!([[0.5, p, 0.], [0.5, p, 1.]]),
            _ => json!([[0.5, 0.5, 0.], [0.5, 0.5, 1.]]),
        };
        let reply = junction_line(&mut doc, line);
        if !reply.ok {
            assert_ne!(case, 4, "{:?}", reply.error);
            assert!(reply.events.is_empty());
            assert_eq!(doc.export_fm(), before);
        } else {
            assert!(case >= 2, "{case}");
            let file: Value = serde_json::from_slice(&doc.export_fm()).unwrap();
            let old: Value = serde_json::from_slice(&before).unwrap();
            if case != 4 {
                assert_eq!(file["scene"]["protos"][0], old["scene"]["protos"][0]);
                assert_eq!(file["scene"]["protos"].as_array().unwrap().len(), 2);
            }
        }
    }
}

#[test]
fn arc_contact_bridge_binds_sparse_ids_and_preserves_later_primitives() {
    for imported in [false, true] {
        let mut doc = Document::default();
        let created = run(
            &mut doc,
            "apply",
            json!([
                {"op":"draw_curve","points":[[0,0,0],[500,500,0],[1000,0,0]]},
                {"op":"draw_curve","points":[[2000,0,0],[2500,500,0],[3000,0,0]]},
                {"op":"draw_curve","points":[[4000,0,0],[4500,500,0],[5000,0,0]]},
                {"op":"cylinder","origin":[7000,0,0],"segments":12,"radius":250,"height":800}
            ]),
        );
        assert!(created.ok, "{:?}", created.error);
        let ids = &created.events[0].changes.created;
        if imported {
            let mut file = workbench_scene(&doc);
            for (i, id) in [19_u64, 1 << 40, 890_432_432_185].into_iter().enumerate() {
                for e in file["scene"]["protos"][i]["edges"].as_array_mut().unwrap() {
                    e["curve"] = json!(id);
                }
            }
            doc = Document::from_fm(&serde_json::to_vec(&file).unwrap()).unwrap();
        }
        let before = doc.export_fm();
        let src: Value = serde_json::from_slice(&before).unwrap();
        let request = serde_json::from_value(
            json!({"version":1,"action":"apply","base":doc.status().revision,"unit":"mm","steps":[
               {"op":"draw_curve","points":[[1000,0,0],[1500,-500,0],[2000,0,0]]}
            ]}),
        )
        .unwrap();
        let r = doc.execute_gesture(request);
        assert!(r.ok, "{:?}", r.error);
        assert_eq!(r.events.len(), 1);
        assert_eq!(r.events[0].changes.updated, ids[..1]);
        assert_eq!(r.events[0].changes.removed, ids[1..2]);
        let joined = doc.export_fm();
        let out: Value = serde_json::from_slice(&joined).unwrap();
        assert_eq!(out["igz_format"], 23);
        assert_eq!(out["base_format"], src["igz_format"]);
        let rows = &out["scene"]["protos"];
        let curves = &out["curve_ids"][&ids[0]];
        assert_eq!(curves.as_array().unwrap().len(), 3);
        for (old, slot) in [(0, 0), (1, 2)] {
            assert_eq!(
                curves[slot],
                src["scene"]["protos"][old]["edges"][0]["curve"]
            );
            for i in [2 * slot, 2 * slot + 1] {
                assert_eq!(rows[0]["edges"][i]["curve"], curves[slot]);
            }
        }
        for i in [1, 2] {
            assert_eq!(rows[i], src["scene"]["protos"][i + 1]);
        }
        assert_ne!(curves[1], curves[0]);
        assert_ne!(curves[1], curves[2]);
        for (op, bytes) in [("undo", &before), ("redo", &joined)] {
            let reply = run(&mut doc, op, json!([]));
            assert!(reply.ok, "{:?}", reply.error);
            assert_eq!(reply.events.len(), 1);
            assert_eq!(doc.export_fm(), *bytes);
        }
        let mut reopened = Document::from_fm(&joined).unwrap();
        assert_eq!(reopened.export_fm(), joined);
        let extra = run(
            &mut reopened,
            "apply",
            json!([{"op":"draw_curve","points":[[9000,0,0],[9500,500,0],[10000,0,0]]}]),
        );
        assert!(extra.ok, "{:?}", extra.error);
        let new = reopened.export_fm();
        let added: Value = serde_json::from_slice(&new).unwrap();
        assert_eq!(
            &added["scene"]["protos"].as_array().unwrap()[..3],
            rows.as_array().unwrap()
        );
        assert_eq!(Document::from_fm(&new).unwrap().export_fm(), new);
        assert!(run(&mut reopened, "undo", json!([])).ok);
        assert_eq!(reopened.export_fm(), joined);
        for case in 0..7 {
            let mut altered = out.clone();
            match case {
                0 => altered["curve_ids"][&ids[0]][0] = json!(0),
                1 => altered["curve_ids"][&ids[0]] = json!([]),
                2 => altered["curve_ids"][&ids[0]][0] = curves[1].clone(),
                3 => altered["curve_ids"][&ids[1]] = json!([654]),
                4 => altered["igz_format"] = json!(1),
                5 => altered["scene"]["protos"][0]["edges"][1]["curve"] = curves[1].clone(),
                _ => altered["base_format"] = json!(23),
            }
            assert!(
                Document::from_fm(&serde_json::to_vec(&altered).unwrap()).is_err(),
                "{case}"
            );
        }
    }
}

#[test]
fn arc_contact_bridge_protects_bindings_and_unrelated_shared_cylinder() {
    for anchored in [1, 2] {
        let mut doc = Document::default();
        let created = run(
            &mut doc,
            "apply",
            json!([
                {"op":"draw_curve","points":[[0,0,0],[500,500,0],[1000,0,0]]},
                {"op":"draw_curve","points":[[2000,0,0],[2500,500,0],[3000,0,0]]},
                {"op":"define_layer","name":"Columns"},
                {"op":"define_material","name":"Sand","rgb":[180,100,40]},
                {"op":"cylinder","as":"col","origin":[7000,0,0],"segments":12,"radius":250,"height":800},
                {"op":"paint","target":{"ref":"col"},"material":"Sand"},
                {"op":"assign_layer","target":{"ref":"col"},"layer":"Columns"},
                {"op":"make_component","target":{"ref":"col"}},
                {"op":"instance","target":{"ref":"col"},"origin":[9000,0,0]}
            ]),
        );
        assert!(created.ok, "{:?}", created.error);
        let ids = &created.events[0].changes.created;
        let target = json!({"id":ids[anchored]});
        let q = run(
            &mut doc,
            "query",
            json!([{"op":"read_meshes","targets":[target]}]),
        );
        assert!(q.ok, "{:?}", q.error);
        let h = &json!(q.results)[0]["instances"][0]["handle"];
        let bound = run(
            &mut doc,
            "apply",
            json!([{"op":"add_dimension","target":target,
            "binding":{"kind":"vertices","expected":h,"vertices":[0,1]},"offset":[0,0,250]}]),
        );
        assert!(bound.ok, "{:?}", bound.error);
        let before = doc.export_fm();
        let cmd = |doc: &mut Document, action: &str| {
            doc.execute_gesture(
                serde_json::from_value(json!({"version":1,"action":action,
                "base":doc.status().revision,"unit":"mm","steps":[
                    {"op":"draw_curve","points":[[1000,0,0],[1500,-500,0],[2000,0,0]]}
                ]}))
                .unwrap(),
            )
        };
        let dry = cmd(&mut doc, "preview");
        assert!(dry.events.is_empty());
        assert_eq!(doc.export_fm(), before);
        let result = cmd(&mut doc, "apply");
        if anchored == 1 {
            assert!(!result.ok && result.events.is_empty(), "{result:?}");
            assert_eq!(result.error.unwrap().code, "object_in_use");
            assert_eq!(doc.export_fm(), before);
            continue;
        }
        assert!(dry.ok && result.ok, "{:?} {:?}", dry.error, result.error);
        let after = doc.export_fm();
        let old = &serde_json::from_slice::<Value>(&before).unwrap()["scene"];
        let new = &serde_json::from_slice::<Value>(&after).unwrap()["scene"];
        for field in ["layers", "materials"] {
            assert_eq!(old[field], new[field]);
        }
        // Dropping the second arc shifts the cylinder's file ordinal. Both
        // proofs must be refreshed for that ordinal on the original path.
        let mut dimensions = old["dimensions"].clone();
        for endpoint in ["a", "b"] {
            let anchor = &mut dimensions[0]["anchors"][endpoint];
            let current = &new["dimensions"][0]["anchors"][endpoint];
            assert_eq!(anchor["path"], json!([ids[2]]));
            assert_eq!(anchor["proto"], 2);
            assert_ne!(anchor["proof"], current["proof"]);
            anchor["proto"] = json!(1);
            anchor["proof"] = current["proof"].clone();
        }
        assert_eq!(dimensions, new["dimensions"]);
        assert_eq!(old["protos"][2], new["protos"][1]);
        for i in [2, 3] {
            let mut original = old["groups"][i].clone();
            original["proto"] = json!(1);
            assert_eq!(original, new["groups"][i - 1]);
        }
        assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
        assert!(run(&mut doc, "undo", json!([])).ok);
        assert_eq!(doc.export_fm(), before);
        assert!(run(&mut doc, "redo", json!([])).ok);
        assert_eq!(doc.export_fm(), after);
    }
}

#[test]
fn workbench_more_curves_preserve_sparse_ids_and_protect_new_numbers() {
    let round = |d: &mut Document, id: &str, edges: [usize; 2]| {
        let target = json!({"id":id});
        let q = run(d, "query", json!([{"op":"read_meshes","targets":[target]}]));
        assert!(q.ok, "{:?}", q.error);
        let handle = &json!(q.results)[0]["instances"][0]["handle"];
        let reply = run(
            d,
            "apply",
            json!([{"op":"edit_topology","target":target,"expected":handle,
            "edit":{"kind":"round_corner","edges":edges,"distance":200,"segments":6}}]),
        );
        assert!(reply.ok, "{:?}", reply.error);
    };
    let mut source = Document::default();
    let made = run(
        &mut source,
        "apply",
        json!([
            {"op":"cylinder","segments":8,"radius":400,"height":1000},
            {"op":"rectangle","origin":[2000,0,0],"size":[2000,2000]},
            {"op":"rectangle","origin":[5000,0,0],"size":[2000,2000]}
        ]),
    );
    let ids = &made.events[0].changes.created;
    for id in &ids[1..] {
        round(&mut source, id, [0, 1]);
        round(&mut source, id, [1, 2]);
    }
    let mut input = workbench_scene(&source);
    let protos = input["scene"]["protos"].as_array_mut().unwrap();
    for row in protos[0]["edges"].as_array_mut().unwrap().chunks_mut(3) {
        row[0]["curve"] = json!(2147483906_u64);
        row[1]["curve"] = json!(999_999_999_999_999_u64);
    }
    for row in &mut protos[1]["edges"].as_array_mut().unwrap()[4..10] {
        row["curve"] = json!(871_234_567_890_u64);
    }
    let mut doc = Document::from_fm(&serde_json::to_vec(&input).unwrap()).unwrap();
    round(&mut doc, &ids[2], [2, 3]);
    let third = doc.export_fm();
    round(&mut doc, &ids[1], [2, 3]);
    let final_bytes = doc.export_fm();
    let data: Value = serde_json::from_slice(&final_bytes).unwrap();
    let rows = &data["scene"]["protos"];
    assert_eq!(rows[0], input["scene"]["protos"][0]);
    assert_eq!(
        rows[2],
        serde_json::from_slice::<Value>(&third).unwrap()["scene"]["protos"][2]
    );
    let mut tags = std::collections::HashSet::from([2147483906_u64, 999_999_999_999_999]);
    for i in [1, 2] {
        for edge in [4, 10, 16] {
            let id = &rows[i]["edges"][edge]["curve"];
            if edge < 16 {
                assert_eq!(id, &input["scene"]["protos"][i]["edges"][edge]["curve"]);
            }
            assert!(tags.insert(id.as_u64().unwrap()));
        }
    }
    let group = json!([{"op":"group_objects","ids":[ids[0],ids[2]],"name":"partial"}]);
    // The reserved ranges belong to the imported definitions even
    // before another save. Moving either definition keeps all its IDs.
    let ok = run(&mut doc, "apply", group.clone());
    assert!(ok.ok, "{:?}", ok.error);
    let moved: Value = serde_json::from_slice(&doc.export_fm()).unwrap();
    assert_eq!(moved["scene"]["protos"][2], rows[2]);
    assert_eq!(moved["scene"]["protos"][3], rows[1]);
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.export_fm(), final_bytes);
    let mut reopen = Document::from_fm(&final_bytes).unwrap();
    assert_eq!(reopen.export_fm(), final_bytes);
    assert!(run(&mut reopen, "apply", group).ok);
    let after: Value = serde_json::from_slice(&reopen.export_fm()).unwrap();
    assert_eq!(after["scene"]["protos"][2], rows[2]);
    assert_eq!(after["scene"]["protos"][3], rows[1]);
    assert!(run(&mut reopen, "undo", json!([])).ok);
    assert_eq!(reopen.export_fm(), final_bytes);
}

#[test]
fn workbench_removal_keeps_sparse_and_new_cylinder_ids() {
    let mut source = Document::default();
    let made = run(
        &mut source,
        "apply",
        json!([
            {"op":"box","size":[300,300,300]},
            {"op":"cylinder","segments":7,"radius":500,"height":3000},
            {"op":"cylinder","segments":9,"radius":350,"height":3000}
        ]),
    );
    let ids = &made.events[0].changes.created;
    let mut input = workbench_scene(&source);
    for (i, numbers) in [[1_u64, 999_999_999_999_999], [4, 7]]
        .into_iter()
        .enumerate()
    {
        for row in input["scene"]["protos"][i + 1]["edges"]
            .as_array_mut()
            .unwrap()
            .chunks_mut(3)
        {
            row[0]["curve"] = json!(numbers[0]);
            row[1]["curve"] = json!(numbers[1]);
        }
    }
    let mut doc = Document::from_fm(&serde_json::to_vec(&input).unwrap()).unwrap();
    let added = run(
        &mut doc,
        "apply",
        json!([
            {"op":"cylinder","segments":11,"radius":250,"height":3000},
            {"op":"cylinder","segments":13,"radius":200,"height":3000}
        ]),
    );
    let new = &added.events[0].changes.created;
    let before = doc.export_fm();
    let remove = |d: &mut Document, ids: Value| {
        let request = serde_json::from_value(
            json!({"version":1,"action":"apply","base":d.status().revision,
            "steps":[{"op":"remove_objects","ids":ids}]}),
        )
        .unwrap();
        d.execute(
            Access {
                remove: true,
                ..Access::OWNER
            },
            request,
        )
    };
    // The first newly numbered cylinder must not make the second take its IDs.
    assert_eq!(
        remove(&mut doc, json!([new[0]])).error.unwrap().code,
        "protected_curve"
    );
    assert_eq!(doc.export_fm(), before);
    assert!(remove(&mut doc, json!([ids[0], ids[1]])).ok);
    let after = doc.export_fm();
    let old: Value = serde_json::from_slice(&before).unwrap();
    let kept: Value = serde_json::from_slice(&after).unwrap();
    assert_eq!(
        kept["scene"]["protos"].as_array().unwrap(),
        &old["scene"]["protos"].as_array().unwrap()[2..]
    );
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.export_fm(), before);
    assert!(
        doc.execute(
            Access {
                remove: true,
                ..Access::OWNER
            },
            serde_json::from_value(
                json!({"version":1, "action":"redo","base":doc.status().revision})
            )
            .unwrap()
        )
        .ok
    );
    assert_eq!(doc.export_fm(), after);
}

#[test]
fn workbench_rim_ids_survive_forks_and_never_merge_two_circles() {
    let mut doc = Document::default();
    let r = run(
        &mut doc,
        "apply",
        json!([
            {"op":"cylinder","segments":7,"radius":500,"height":3000,"as":"c"},
            {"op":"make_component","target":{"ref":"c"}},
            {"op":"instance","target":{"ref":"c"},"origin":[4000,0,0]}
        ]),
    );
    assert!(r.ok, "{:?}", r.error);
    let id = &r.events[0].changes.created[1];
    let mut file = workbench_scene(&doc);
    let first = &mut file["scene"]["protos"][0]["edges"];
    for row in first.as_array_mut().unwrap().chunks_mut(3) {
        row[0]["curve"] = json!(4);
        row[1]["curve"] = json!(999_999_999_999_999_u64);
    }
    let mut doc = Document::from_fm(&serde_json::to_vec(&file).unwrap()).unwrap();
    let original = doc.export_fm();
    assert_eq!(serde_json::from_slice::<Value>(&original).unwrap(), file);
    let edit = run(
        &mut doc,
        "apply",
        json!([
            {"op":"make_unique","target":{"id":id}},
            {"op":"cylinder","segments":5,"radius":100,"height":800}
        ]),
    );
    assert!(edit.ok, "{:?}", edit.error);
    let changed = doc.export_fm();
    let added: Value = serde_json::from_slice(&changed).unwrap();
    let defs = added["scene"]["protos"].as_array().unwrap();
    assert_eq!(defs[0], file["scene"]["protos"][0]);
    let mut ids = std::collections::HashSet::new();
    for item in defs {
        let edges = item["edges"].as_array().unwrap();
        for j in 0..2 {
            assert!(ids.insert(edges[j]["curve"].as_u64().unwrap()));
            assert!(edges
                .chunks(3)
                .all(|e| e[j]["curve"] == edges[j]["curve"] && e[2]["soft"] == true));
        }
    }
    assert_eq!(ids.len(), 6);
    assert_eq!(Document::from_fm(&changed).unwrap().export_fm(), changed);
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.export_fm(), original);
    assert!(run(&mut doc, "redo", json!([])).ok);
    assert_eq!(doc.export_fm(), changed);
}

#[test]
fn workbench_reads_reject_partial_proofs_duplicate_keys_and_changed_geometry() {
    let mut doc = Document::default();
    assert!(run(&mut doc, "apply", recipe()).ok);
    assert!(run(&mut doc,"apply",json!([
        {"op":"cylinder","segments":8,"radius":125,"height":350},
        {"op":"set_document_data","plugin":"test.read","value":{"a":true,"text":"x\"y\\z","d":[1,null]}}
    ])).ok);
    let native: Value = serde_json::from_slice(&doc.export_fm()).unwrap();
    assert!(Document::from_fm(&serde_json::to_vec_pretty(&native).unwrap()).is_err());
    let base = workbench_scene(&doc);
    let encoded = base.to_string();
    let ok = encoded
        .replace("\"a\":true", "\"\\u0061\":true")
        .replace("\"xform\":[1,", "\"xform\":[1.0,");
    assert_ne!(ok, encoded);
    assert!(Document::from_fm(ok.as_bytes()).is_ok());
    for (a, b) in [
        ("\"a\":true", "\"a\":true,\"\\u0061\":true"),
        ("\"curve\":3", "\"curve\":3,\"curve\":3"),
        ("\"mat\":", "\"mat\":\"砖\",\"mat\":"),
        (
            "\"show_unit\":true",
            "\"show_unit\":true,\"show_unit\":true",
        ),
        ("\"igz_format\":1", "\"igz_format\":1,\"igz_format\":1"),
        ("\"xform\":[1,", "\"xform\":[1.0000000000000002,"),
    ] {
        let broken = encoded.replacen(a, b, 1);
        assert_ne!(broken, encoded, "{a}");
        assert!(Document::from_fm(broken.as_bytes()).is_err(), "{a}");
    }
    let reject = |edit: fn(&mut Value)| {
        let mut tree = base.clone();
        edit(&mut tree);
        assert_ne!(tree, base);
        assert!(Document::from_fm(&serde_json::to_vec_pretty(&tree).unwrap()).is_err());
    };
    reject(|v| v["app_version"] = json!("0.1.0"));
    reject(|v| v["layout"] = json!("archive"));
    reject(|v| v["assets"] = json!([]));
    reject(|v| v["scene"]["layers"] = json!(null));
    reject(|v| v["scene"]["dimension_style"]["future"] = json!(false));
    reject(|v| v["scene"]["units"]["future"] = json!(false));
    reject(|v| v["scene"]["groups"][1]["children"] = json!([]));
    reject(|v| v["scene"]["protos"][1]["edges"][0]["curve"] = json!(4));
    reject(|v| v["scene"]["protos"][1]["edges"][3]["curve"] = json!(5));
    reject(|v| v["scene"]["protos"][1]["edges"][2]["soft"] = json!(false));
    reject(|v| v["scene"]["protos"][1]["edges"][0]["a"][0] = json!(0.12500000000000003));
    reject(|v| {
        v["scene"]["protos"][0]["faces"][0]["vertices"]
            .as_array_mut()
            .unwrap()
            .reverse()
    });
    reject(|v| v["scene"]["protos"][0]["faces"][0]["holes"] = json!([]));
    reject(|v| v["scene"]["protos"][0]["faces"][0]["material"] = json!({"mat":"砂岩"}));
    reject(|v| v["scene"]["groups"][0]["material"]["color"][2] = json!(0.1));
    reject(|v| {
        v["scene"]["plugin_data"]["formo.plugin.v1/private:unknown"] = json!([{"s":"test"}])
    });
    reject(|v| v["scene"]["plugin_data"]["private"] = json!([9007199254740992_i64]));
    let mut legacy = base;
    legacy["scene"]["plugin_data"]["private"] = json!([{"s":"test","p":false,"n":null}]);
    let mut doc = Document::from_fm(&serde_json::to_vec_pretty(&legacy).unwrap()).unwrap();
    let before: Value = serde_json::from_slice(&doc.export_fm()).unwrap();
    assert_eq!(
        before["scene"]["plugin_data"],
        legacy["scene"]["plugin_data"]
    );
    let read = run(
        &mut doc,
        "query",
        json!([{"op":"get_document_data","plugin":"private"}]),
    );
    assert!(read.ok);
    assert_eq!(json!(read.results[0])["value"], Value::Null);
    assert!(
        run(
            &mut doc,
            "apply",
            json!([{"op":"set_document_data","plugin":"private","value":42}])
        )
        .ok
    );
    let after = Document::from_fm(&doc.export_fm()).unwrap();
    let saved: Value = serde_json::from_slice(&after.export_fm()).unwrap();
    assert_eq!(
        saved["scene"]["plugin_data"]["private"],
        legacy["scene"]["plugin_data"]["private"]
    );
    assert_eq!(saved["scene"]["plugin_data"]["formo.plugin.v1/private"], 42);
}

#[test]
fn staged_layer_controls_authorize_each_step_and_keep_one_resource_event() {
    let mut doc = Document::default();
    let created = run(
        &mut doc,
        "apply",
        json!([
            {"op":"define_layer","name":"East"},{"op":"activate_layer","name":"East"},
            {"op":"box","size":[1000,1000,2000],"as":"a"},
            {"op":"make_component","target":{"ref":"a"}},
            {"op":"instance","origin":[1000,0,0],"target":{"ref":"a"}}
        ]),
    );
    assert!(created.ok);
    let before = doc.export_fm();
    let id = &created.events[0].changes.created[0];
    let steps = json!([
        {"op":"set_layer_state","name":"East","visible":false},
        {"op":"set_layer_state","name":"East","locked":true},
        {"op":"layers","offset":1,"limit":1},
        {"op":"get","target":{"id":id}},
        {"op":"find_objects","filter":{"editable":false}},
        {"op":"rectangle","size":[2000,3000]},
        {"op":"list"}
    ]);
    for action in ["validate", "preview"] {
        let dry = run(&mut doc, action, steps.clone());
        assert!(dry.ok && dry.events.is_empty());
        assert_eq!(doc.export_fm(), before);
    }
    let committed = run(&mut doc, "apply", steps);
    assert!(committed.ok, "{:?}", committed.error);
    let result = json!(committed.results);
    assert_eq!(result[0]["active"], false);
    assert_eq!(result[2]["active"], "Layer 0");
    assert_eq!(
        result[2]["items"],
        json!([{"name":"East","visible":false,"locked":true}])
    );
    assert_eq!(result[3]["object"]["editable"], false);
    assert_eq!(result[4]["total"], 2);
    assert_eq!(result[4]["items"][1]["editable"], false);
    assert_eq!(result[5]["object"]["layer"], Value::Null);
    assert_eq!(result[6]["items"][0]["editable"], false);
    assert_eq!(result[6]["items"][2]["editable"], true);
    let delta = &committed.events[0].changes;
    assert_eq!(delta.layers_updated, ["East"]);
    assert_eq!(delta.active_layer.as_ref().unwrap().before, "East");
    assert!(delta.updated.is_empty());
    let saved = doc.export_fm();
    let mut loaded = Document::from_fm(&saved).unwrap();
    let query =
        json!([{"op":"layers"},{"op":"list"},{"op":"find_objects","filter":{"editable":true}}]);
    assert_eq!(
        run(&mut doc, "query", query.clone()).results,
        run(&mut loaded, "query", query).results
    );
    let original = loaded.status();
    for last in [
        json!({"op":"rename","target":{"id":id},"name":"protected"}),
        json!({"op":"instance","target":{"id":id},"origin":[0,0,0]}),
        json!({"op":"make_unique","target":{"id":id}}),
        json!({"op":"activate_layer","name":"East"}),
        json!({"op":"assign_layer","target":{"id":delta.created[0]},"layer":"East"}),
        json!({"op":"edit_objects","targets":{"filter":{"layer":"East"},"expected":2},"edit":{"op":"translate","delta":[1000,0,0]}}),
    ] {
        let err = run(
            &mut loaded,
            "apply",
            json!([
                {"op":"set_layer_state","name":"East","visible":true},last
            ]),
        )
        .error
        .unwrap();
        assert!(matches!(err.code.as_str(), "locked" | "layer"), "{err:?}");
        assert_eq!(loaded.status(), original);
        assert_eq!(loaded.export_fm(), saved);
    }
    let ok = run(
        &mut loaded,
        "apply",
        json!([
            {"op":"set_layer_state","name":"East","visible":true,"locked":false},
            {"op":"rename","target":{"id":id},"name":"allowed"},
            {"op":"find_objects","filter":{"editable":true}},{"op":"layers"}
        ]),
    );
    assert!(ok.ok, "{:?}", ok.error);
    assert_eq!(json!(ok.results)[2]["total"], 3);
    assert_eq!(json!(ok.results)[3]["active"], "Layer 0");
    assert!(run(&mut loaded, "undo", json!([])).ok);
    assert_eq!(loaded.export_fm(), saved);
    assert_eq!(
        *run(&mut doc, "undo", json!([])).events[0].changes,
        delta.inverse()
    );
    assert_eq!(doc.export_fm(), before);
    assert_eq!(run(&mut doc, "redo", json!([])).events[0].changes, *delta);
    assert_eq!(doc.export_fm(), saved);
}

#[test]
fn hidden_default_and_new_layers_cannot_leak_past_history_or_batch_boundaries() {
    let mut doc = Document::default();
    let start = doc.export_fm();
    let protect = json!({"op":"set_layer_state","name":"Layer 0","visible":false});
    let create = json!({"op":"box","size":[800,100,900]});
    let req = json!({"action":"apply","version":1,"base":doc.status().revision,"steps":[protect]});
    let no_resources = Access {
        resources: false,
        ..Access::OWNER
    };
    assert_eq!(
        doc.execute_json(no_resources, req.to_string().as_bytes())
            .error
            .unwrap()
            .code,
        "permission"
    );
    assert_eq!(
        run(
            &mut doc,
            "apply",
            json!([{"op":"set_layer_state","name":"Layer 0"}])
        )
        .error
        .unwrap()
        .code,
        "layer_state"
    );
    assert_eq!(
        run(&mut doc, "apply", json!([protect, create]))
            .error
            .unwrap()
            .code,
        "layer"
    );
    assert_eq!(doc.export_fm(), start);
    assert!(run(&mut doc, "apply", json!([protect])).ok);
    let protected = doc.export_fm();
    let mut loaded = Document::from_fm(&protected).unwrap();
    assert_eq!(
        run(&mut loaded, "apply", json!([create]))
            .error
            .unwrap()
            .code,
        "layer"
    );
    let define = json!({"op":"define_layer","name":"Plan"});
    let activate = json!({"op":"activate_layer","name":"Plan"});
    // Activating Plan only assigns the group. A primitive would still
    // create its unlabelled elements on the hidden default layer.
    for action in ["preview", "apply"] {
        let rejected = run(&mut doc, action, json!([define, activate, create]));
        assert_eq!(rejected.error.unwrap().code, "layer");
        assert!(rejected.events.is_empty());
        assert_eq!(doc.export_fm(), protected);
    }
    let drawing = json!({
        "op":"build_mesh",
        "mesh":{"points":[[0,0,0],[800,0,0]],"edges":[[0,1]]},
        "attributes":{"edges":[{"edge":0,"layer":"Plan"}]}
    });
    let batch = run(
        &mut doc,
        "apply",
        json!([
            define, activate, drawing,
            {"op":"set_layer_state","name":"Plan","locked":true},{"op":"list"}
        ]),
    );
    assert!(batch.ok, "{:?}", batch.error);
    assert_eq!(json!(batch.results)[4]["items"][0]["editable"], false);
    let changes = &batch.events[0].changes;
    assert_eq!(changes.layers_added, ["Plan"]);
    assert!(changes.layers_updated.is_empty() && changes.active_layer.is_none());
    assert_eq!(
        run(&mut doc, "apply", json!([create])).error.unwrap().code,
        "layer"
    );
    let both = doc.export_fm();
    assert_eq!(Document::from_fm(&both).unwrap().export_fm(), both);
    for _ in 0..2 {
        assert!(run(&mut doc, "undo", json!([])).ok);
        assert_eq!(doc.export_fm(), protected);
        assert!(run(&mut doc, "preview", json!([define, activate, drawing])).ok);
        assert!(run(&mut doc, "redo", json!([])).ok);
        assert_eq!(doc.export_fm(), both);
    }
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.export_fm(), start);
    assert!(run(&mut doc, "apply", json!([create])).ok);
}

#[test]
fn palette_edits_are_staged_once_and_work_on_reopened_objects() {
    let mut doc = Document::default();
    let made = run(&mut doc, "apply", recipe());
    let id = &made.events[0].changes.created[0];
    let start = doc.export_fm();
    let base = doc.status().revision;
    let steps = json!([
        {"op":"set_material_color","name":"砂岩","rgb":[0,1,2]},
        {"op":"materials","offset":0,"limit":1},
        {"op":"define_material","name":"石灰","rgb":[1,1,1]},
        {"op":"set_material_color","name":"石灰","rgb":[2,3,4]},
        {"op":"set_material_color","name":"砂岩","rgb":[255,199,0]},
        {"op":"materials"},
        {"op":"get","target":{"id":id}}
    ]);
    let denied = doc.execute_json(
        Access {
            resources: false,
            ..Access::OWNER
        },
        &serde_json::to_vec(&json!({"version":1,"action":"apply","base":base,"steps":steps}))
            .unwrap(),
    );
    assert_eq!(denied.error.unwrap().code, "permission");
    let mut failing = steps.clone();
    failing
        .as_array_mut()
        .unwrap()
        .push(json!({"op":"set_material_color","name":"missing","rgb":[0,0,0]}));
    let err = run(&mut doc, "apply", failing);
    assert_eq!(err.error.unwrap().code, "missing_material");
    assert_eq!(err.revision, base);
    assert!(err.events.is_empty());
    let dry = run(&mut doc, "preview", steps.clone());
    assert!(dry.ok && dry.events.is_empty());
    assert_eq!(doc.export_fm(), start);
    let put = run(&mut doc, "apply", steps);
    assert!(put.ok);
    assert_eq!(put.results, dry.results);
    let values = json!(put.results);
    assert_eq!(values[1]["items"][0]["rgb"], json!([0, 1, 2]));
    assert_eq!(
        values[5]["items"],
        json!([{"name":"砂岩","rgb":[255,199,0]},{"name":"石灰","rgb":[2,3,4]}])
    );
    assert_eq!(values[6]["object"]["material"], "砂岩");
    let changes = &put.events[0].changes;
    assert_eq!(changes.materials_added, ["石灰"]);
    assert_eq!(changes.materials_updated, ["砂岩"]);
    assert!(changes.updated.is_empty());
    let updated = doc.export_fm();
    let file: Value = serde_json::from_slice(&updated).unwrap();
    let stamp = &file["scene"]["groups"][0]["material"];
    assert_eq!(stamp["color"], json!([1., 199. / 255., 0.]));
    let mut reopened = Document::from_fm(&updated).unwrap();
    let q = json!([{"op":"materials"},{"op":"get","target":{"id":id}}]);
    assert_eq!(run(&mut reopened, "query", q).results, put.results[5..]);
    let undo = run(&mut doc, "undo", json!([]));
    assert_eq!(undo.events[0].changes.materials_removed, ["石灰"]);
    assert_eq!(undo.events[0].changes.materials_updated, ["砂岩"]);
    assert_eq!(doc.export_fm(), start);
    assert_eq!(&run(&mut doc, "redo", json!([])).events[0].changes, changes);
    assert_eq!(doc.export_fm(), updated);
    let cancel = run(
        &mut reopened,
        "apply",
        json!([
        {"op":"set_material_color","name":"砂岩","rgb":[0,1,2]},
        {"op":"set_material_color","name":"砂岩","rgb":[255,199,0]}]),
    );
    assert!(cancel.events[0].changes.materials_updated.is_empty());
    assert_eq!(reopened.export_fm(), updated);
}

#[test]
fn palette_insertion_order_survives_paging_undo_rebranch_and_duplicate_rejection() {
    let mut doc = Document::default();
    let initial = run(
        &mut doc,
        "apply",
        json!([
            {"op":"define_material","name":"Z","rgb":[128,0,0]},
            {"op":"define_material","name":"A","rgb":[0,128,0]},
            {"op":"define_material","name":"墙","rgb":[0,0,128]},
            {"op":"box","as":"wall","size":[1000,300,3000]},
            {"op":"paint","target":{"ref":"wall"},"material":"墙"}
        ]),
    );
    assert!(initial.ok);
    let bytes = doc.export_fm();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["scene"]["materials"][0]["name"], "Z");
    let mut other = Document::from_fm(&bytes).unwrap();
    let changes = json!([
        {"op":"define_material","name":"B","rgb":[128,10,20]},
        {"op":"set_material_color","name":"A","rgb":[133,144,155]},
        {"op":"materials","offset":1,"limit":2},
        {"op":"materials","offset":2,"limit":2}
    ]);
    let result = run(&mut other, "apply", changes.clone());
    let check = json!(result.results);
    assert_eq!(
        check[2]["items"],
        json!([{"name":"A","rgb":[133,144,155]},{"name":"墙","rgb":[0,0,128]}])
    );
    assert_eq!(check[3]["items"][1]["name"], "B");
    let added = other.export_fm();
    assert!(run(&mut other, "undo", json!([])).ok);
    assert_eq!(other.export_fm(), bytes);
    assert!(run(&mut other, "redo", json!([])).ok);
    assert_eq!(other.export_fm(), added);
    assert!(run(&mut other, "undo", json!([])).ok);
    let bad = run(
        &mut other,
        "apply",
        json!([
            {"op":"set_material_color","name":"墙","rgb":[0,0,255]},
            {"op":"define_material","name":"Z","rgb":[100,0,0]}
        ]),
    );
    assert_eq!(bad.error.unwrap().code, "material_exists");
    assert_eq!(other.export_fm(), bytes);
    assert!(run(&mut other, "apply", changes).ok);
    assert_eq!(other.export_fm(), added);
    assert!(!run(&mut other, "redo", json!([])).ok);
    for name in ["", "Z"] {
        let mut invalid = value.clone();
        invalid["scene"]["materials"][2]["name"] = json!(name);
        assert!(Document::from_fm(&serde_json::to_vec(&invalid).unwrap()).is_err());
    }
}

#[test]
fn preview_selection_resolves_staged_placements_and_reuses_the_single_view() {
    let mut doc = Document::default();
    let before = doc.export_fm();
    let a = json!({"ref":"a"});
    let b = json!({"ref":"b"});
    let steps = json!([
        {"op":"box","as":"a","size":[4000,200,3000]},
        {"op":"make_component","target":a},
        {"op":"instance","target":a,"as":"b","origin":[5000,1000,0]},
        {"op":"rotate_z","target":b,"degrees":90},
        {"op":"mirror","target":b,"axis":"x"},
        {"op":"render_selection","targets":[a,b],"size":128,"view":"iso"}
    ]);
    let pending = run(&mut doc, "preview", steps.clone());
    assert!(pending.ok, "{:?}", pending.error);
    let rows = json!(pending.results);
    assert_eq!(rows[5]["ids"], json!(["preview:0", "preview:1"]));
    assert!(pending.events.is_empty());
    assert_eq!(doc.export_fm(), before);
    let committed = run(&mut doc, "apply", steps);
    assert!(committed.ok, "{:?}", committed.error);
    let ids = &committed.events[0].changes.created;
    let current = json!(committed.results);
    assert_eq!(current[5]["ids"], json!(ids));
    assert_eq!(current[5]["png_base64"], rows[5]["png_base64"]);
    let first = json!({"id":ids[0]});
    let second = json!({"id":ids[1]});
    let all = json!({"filter":{"instances_of":first},"expected":2});
    let query = json!({"op":"render_selection","targets":all,"view":"iso","size":128});
    let shown = run(&mut doc, "query", json!([query]));
    assert_eq!(json!(shown.results)[0], current[5]);
    assert!(shown.events.is_empty());
    let single = run(&mut doc, "query", json!([{"op":"render","target":second}]));
    let one = run(
        &mut doc,
        "query",
        json!([{"op":"render_selection","targets":[second]}]),
    );
    let one = json!(one.results);
    assert_eq!(one[0]["view"], "quad");
    assert_eq!(one[0]["size"], 256);
    assert_eq!(json!(single.results)[0]["png_base64"], one[0]["png_base64"]);
    let changed = run(
        &mut doc,
        "apply",
        json!([{"op":"translate","target":second,"delta":[1000,500,0]},query]),
    );
    let moved = json!(changed.results);
    assert!(changed.ok);
    assert_ne!(moved[1]["png_base64"], current[5]["png_base64"]);
    for (action, expected) in [("undo", &current[5]), ("redo", &moved[1])] {
        assert!(run(&mut doc, action, json!([])).ok);
        let reply = run(&mut doc, "query", json!([query]));
        assert_eq!(&json!(reply.results)[0], expected);
    }
}

#[test]
fn bad_selections_do_not_publish_partial_results_or_history() {
    let mut doc = Document::default();
    let empty = doc.export_fm();
    let p = json!({"ref":"p"});
    let q = json!({"op":"render_selection","targets":[p]});
    for (targets, code, item) in [
        (json!([]), "limit", None),
        (json!([p, p]), "duplicate_target", Some(1)),
        (json!([p,{"id":"not-there"}]), "not_found", Some(1)),
        (
            json!({"filter":{"name":"Sheet"},"expected":2}),
            "count_mismatch",
            None,
        ),
        (
            json!({"filter":{"name":"Sheet"},"expected":65}),
            "limit",
            None,
        ),
    ] {
        let reply = run(
            &mut doc,
            "apply",
            json!([
                {"op":"rectangle","as":"p","name":"Sheet","size":[100,30]},
                {"op":"render_selection","targets":targets}
            ]),
        );
        let failure = reply.error.unwrap();
        assert_eq!(failure.code, code, "{failure:?}");
        assert_eq!(failure.item, item);
        assert!(reply.events.is_empty() && reply.results.is_empty());
        assert_eq!(doc.export_fm(), empty);
    }
    for step in [json!({"op":"render","target":p}), q.clone()] {
        let bad = run(
            &mut doc,
            "apply",
            json!([
            {"op":"box","as":"p","size":[100,200,300]},step,q]),
        );
        assert_eq!(bad.error.unwrap().code, "limit");
    }
    let mut steps = vec![json!({"op":"box","as":"p","size":[1,2,3]})];
    steps.extend(vec![json!({"op":"inspect","target":p}); 64]);
    steps.push(q);
    let bad = run(&mut doc, "apply", json!(steps));
    let err = bad.error.unwrap();
    assert_eq!(err.code, "limit");
    assert_eq!(err.item, Some(0));
    assert_eq!(doc.export_fm(), empty);
    assert_eq!(
        run(&mut doc, "undo", json!([])).error.unwrap().code,
        "history"
    );
}

#[test]
fn clearance_pages_keep_pair_order_and_limit_analysis_work() {
    let mut doc = Document::default();
    let setup = json!([
        {"op":"box","as":"seed","origin":[-2000,0,0],"size":[1000,1000,1000]},
        {"op":"make_component","target":{"ref":"seed"}},
        {"op":"place_instances","target":{"ref":"seed"},"grid":{
            "origin":[0,0,0],"counts":[8,8,1],"spacing":[1500,1500,0]}}
    ]);
    let made = run(&mut doc, "apply", setup);
    assert!(made.ok, "{:?}", made.error);
    let saved = doc.export_fm();
    let ids = &made.events[0].changes.created;
    let targets = json!({"filter":{"origin":{"min":[0,0,0],"max":[10500,10500,0]}},"expected":64});
    let page =
        json!({"op":"check_clearances","targets":targets,"max_gap":500,"offset":100,"limit":100});
    let queried = run(&mut doc, "query", json!([page]));
    assert!(queried.ok, "{:?}", queried.error);
    let row = &json!(queried.results)[0];
    assert_eq!(row["pairs"], 2016);
    assert_eq!(row["total"], 112);
    assert_eq!(row["ids"], json!(&ids[1..]));
    let expected: Vec<_> = (0..64)
        .flat_map(|i| {
            (i + 1..64)
                .filter(move |&j| (j == i + 1 && i % 8 != 7) || j == i + 8)
                .map(move |j| (&ids[i + 1], &ids[j + 1]))
        })
        .skip(100)
        .collect();
    let hits = row["items"].as_array().unwrap();
    assert_eq!(hits.len(), 12);
    for (hit, (a, b)) in hits.iter().zip(expected) {
        assert_eq!(&hit["a"], a);
        assert_eq!(&hit["b"], b);
        assert_eq!(hit["gap_m"], 0.5);
        assert_eq!(hit["contact"], "separated");
    }
    let bad = run(
        &mut doc,
        "apply",
        json!([
            {"op":"rename","target":{"id":ids[0]},"name":"Pending"},
            {"op":"inspect","target":{"id":ids[0]}},page
        ]),
    );
    let error = bad.error.unwrap();
    assert_eq!(error.code, "limit");
    assert_eq!(error.item, Some(63));
    assert_eq!(doc.export_fm(), saved);
    assert_eq!(doc.status().revision, made.revision);
}

#[test]
fn clearance_units_large_origins_and_thresholds_match_each_single_query() {
    let mut doc = Document::default();
    let made = run(
        &mut doc,
        "apply",
        json!([
            {"op":"box","as":"a","origin":[1000000000,0,0],"size":[3000,750,2000]},
            {"op":"make_component","target":{"ref":"a"}},
            {"op":"instance","as":"b","target":{"ref":"a"},"origin":[1000003500,0,0]}
        ]),
    );
    assert!(made.ok, "{:?}", made.error);
    let ids = &made.events[0].changes.created;
    let a = json!({"id":ids[0]});
    let b = json!({"id":ids[1]});
    let scalar = run(&mut doc, "query", json!([{"op":"clearance","a":b,"b":a}]));
    let mut want = json!(scalar.results)[0].clone();
    want.as_object_mut().unwrap().remove("kind");
    assert_eq!(want["gap_m"], 0.5);
    for (unit, gap) in [("m", 0.5), ("cm", 50.), ("mm", 500.)] {
        let request = json!({"version":1, "action":"query","base":made.revision,"unit":unit,"steps":[
            {"op":"check_clearances","targets":[b,a],"max_gap":gap},
            {"op":"check_clearances","targets":[b,a],"max_gap":gap*0.99999}
        ]});
        let result = doc.execute_json(Access::OWNER, &serde_json::to_vec(&request).unwrap());
        assert!(result.ok, "{:?}", result.error);
        assert_eq!(json!(result.results)[0]["items"], json!([want]));
        assert_eq!(json!(result.results)[1]["total"], 0);
    }
}

#[test]
fn linework_graph_is_editable_across_history_and_fm_without_becoming_a_profile() {
    let mut doc = Document::default();
    let empty = doc.export_fm();
    let graph = json!({"op":"linework","as":"edge","origin":[1000,-2000,3000],
        "points":[[1000,0,0],[1000,1000,0],[0,1000,0],[0,0,0]],
        "edges":[[3,0],[0,1],[1,2],[2,3]]});
    let ref_id = json!({"ref":"edge"});
    let check =
        |target: &Value| json!([{"op":"measure","target":target},{"op":"inspect","target":target}]);
    let mut steps = json!([graph]);
    steps
        .as_array_mut()
        .unwrap()
        .extend(check(&ref_id).as_array().unwrap().iter().cloned());
    for when in ["validate", "preview", "apply"] {
        let bad = run(
            &mut doc,
            when,
            json!([graph,{"op":"extrude","target":ref_id,"height":500}]),
        );
        assert_eq!(bad.error.unwrap().code, "not_rectangle");
        assert_eq!(doc.export_fm(), empty);
    }
    let dry = run(&mut doc, "preview", steps.clone());
    assert!(dry.ok && dry.events.is_empty());
    assert_eq!(doc.export_fm(), empty);
    let reply = run(&mut doc, "apply", steps);
    assert!(reply.ok, "{:?}", reply.error);
    let id = &reply.events[0].changes.created[0];
    let results = json!(reply.results);
    assert_eq!(
        results[1]["geometry"],
        json!({"vertices":4,"edges":4,"faces":0,
        "bounds":[[1.,-2.,3.],[2.,-1.,3.]]})
    );
    assert_eq!(results[2]["topology"]["loose_edges"], 4);
    assert_eq!(results[2]["topology"]["boundary_edges"], 0);
    assert!(results[2]["topology"]["volume_m3"].is_null());
    let data = doc.export_fm();
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.export_fm(), empty);
    assert!(run(&mut doc, "redo", json!([])).ok);
    assert_eq!(doc.export_fm(), data);
    let mut read = Document::from_fm(&data).unwrap();
    let target = json!({"id":id});
    let state = read.status();
    let rows = run(&mut read, "query", check(&target));
    assert_eq!(rows.results, reply.results[1..]);
    for (last, code) in [
        (
            json!({"op":"extrude","target":target,"height":1000}),
            "not_rectangle",
        ),
        (
            json!({"op":"section","target":target,"z":0}),
            "solid_required",
        ),
    ] {
        let bad = run(
            &mut read,
            "apply",
            json!([{"op":"rename","target":target,"name":"temporary"},last]),
        );
        assert_eq!(bad.error.unwrap().code, code);
        assert!(bad.events.is_empty() && bad.results.is_empty());
        assert_eq!(read.status(), state);
        assert_eq!(read.export_fm(), data);
    }
}

#[test]
fn linework_indices_cells_and_batch_budget_fail_before_publication() {
    let mut doc = Document::default();
    let start = doc.status();
    let points = json!([[0, 0, 0], [0, 0, 1000], [0, 0, 2000]]);
    for (edges, i) in [
        (json!([[0, 0]]), 0),
        (json!([[0, 1], [2, 3]]), 1),
        (json!([[1, 0], [0, 1]]), 1),
    ] {
        let err = run(
            &mut doc,
            "apply",
            json!([{"op":"box","size":[100,100,100]},
            {"op":"linework","points":points,"edges":edges}]),
        )
        .error
        .unwrap();
        assert_eq!(
            (err.code.as_str(), err.item, err.step),
            ("edge", Some(i), Some(1))
        );
    }
    let path: Vec<_> = (0..8192).map(|z| [0, 0, z]).collect();
    let full = json!({"op":"linework","points":path});
    assert!(run(&mut doc, "validate", json!([full])).ok);
    for (step, code) in [
        (
            json!({"op":"linework","points":points,"edges":[[1,0]]}),
            "linework",
        ),
        (
            json!({"op":"linework","points":[[0,0,0],[0,0,0.09]]}),
            "size",
        ),
        (
            json!({"op":"linework","points":[[0,0,0],[0,0,2000],[0,0,0.01]]}),
            "size",
        ),
        (json!({"op":"linework","points":[[0,0,0],[0,0,0]]}), "edge"),
        (full, "limit"),
    ] {
        let failed = run(
            &mut doc,
            "apply",
            json!([{"op":"cylinder","radius":10,"height":20,"segments":32},step]),
        );
        assert_eq!(failed.error.unwrap().code, code);
        assert_eq!(doc.status(), start);
    }
}

#[test]
fn edge_pages_follow_staged_edits_splits_and_saved_definitions() {
    let mut doc = Document::default();
    let plate = json!({"ref":"p"});
    let leg = json!({"ref":"other"});
    let read = |target: &Value| json!({"op":"list_edges","target":target,"offset":2,"limit":4});
    let profile = json!({"op":"polygon","as":"p","vertices":[[0,0],[3000,0],[3000,3000],[0,3000]],
        "holes":[[[1000,1000],[1000,2000],[2000,2000],[2000,1000]]]});
    let steps = json!([
        profile, read(&plate), {"op":"extrude","target":plate,"height":500},
        read(&plate), {"op":"make_component","target":plate},
        {"op":"instance","target":plate,"as":"other","origin":[20000,0,1000]},
        {"op":"mirror","target":leg,"axis":"y"},
        {"op":"make_unique","target":leg},read(&leg)]);
    let before = doc.export_fm();
    let dry = run(&mut doc, "preview", steps.clone());
    assert!(dry.ok, "{:?}", dry.error);
    assert_eq!(doc.export_fm(), before);
    let reply = run(&mut doc, "apply", steps);
    assert!(reply.ok, "{:?}", reply.error);
    let rows = json!(reply.results);
    assert_eq!(rows[1]["total"], 8);
    assert_eq!(rows[3]["total"], 24);
    for row in rows[1]["items"].as_array().unwrap() {
        assert_eq!(row["faces"], 1);
    }
    for (i, row) in rows[3]["items"].as_array().unwrap().iter().enumerate() {
        let other = &rows[8]["items"][i];
        assert_eq!(row["index"], i + 2);
        assert_eq!(row["faces"], 2);
        assert_eq!(other["vertices"], row["vertices"]);
        assert_eq!(other["length_m"], row["length_m"]);
        assert_eq!(other["start"][0], row["start"][0].as_f64().unwrap() + 20.);
        assert_eq!(other["end"][1], -row["end"][1].as_f64().unwrap());
        assert_eq!(other["start"][2], row["start"][2].as_f64().unwrap() + 1.);
    }
    let ids = &reply.events[0].changes.created;
    let data = doc.export_fm();
    let mut open = Document::from_fm(&data).unwrap();
    for (id, index) in ids.iter().zip([3, 8]) {
        let query = run(&mut open, "query", json!([read(&json!({"id":id}))]));
        assert_eq!(json!(query.results)[0], rows[index]);
        assert!(query.events.is_empty());
    }
    assert_eq!(open.export_fm(), data);
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.export_fm(), before);
    assert!(run(&mut doc, "redo", json!([])).ok);
    assert_eq!(doc.export_fm(), data);
}

#[test]
fn edge_page_budget_and_ranges_are_validated_before_publication() {
    let mut doc = Document::default();
    let before = doc.export_fm();
    let initial = json!({"op":"box","as":"b","size":[1000,2000,3000]});
    let one = json!({"op":"list_edges","target":{"ref":"b"},"limit":100});
    let mut steps = vec![initial.clone()];
    steps.extend(vec![one.clone(); 10]);
    let mut last = one.clone();
    last["limit"] = json!(24);
    last["offset"] = json!(1234567);
    steps.push(last);
    let ok = run(&mut doc, "preview", json!(steps));
    assert!(ok.ok);
    assert_eq!(json!(ok.results)[11]["items"], json!([]));
    for count in [0, 25, 101] {
        steps.last_mut().unwrap()["limit"] = json!(count);
        let failure = run(&mut doc, "apply", json!(steps));
        assert_eq!(failure.error.unwrap().code, "limit");
        assert!(failure.events.is_empty() && failure.results.is_empty());
        assert_eq!(doc.export_fm(), before);
    }
}

#[test]
fn fill_profile_keeps_split_and_reversed_edges_until_explicit_extrusion() {
    let mut doc = Document::default();
    let mut recipe: Value =
        serde_json::from_str(include_str!("../../../examples/model/fill-profile.json")).unwrap();
    let line = recipe["steps"][0].take();
    let first = run(&mut doc, "apply", json!([line]));
    let id = &first.events[0].changes.created[0];
    let target = json!({"id":id});
    let lines = doc.export_fm();
    let page = json!({"op":"list_edges","target":target});
    let check = json!({"op":"inspect","target":target});
    let fill = json!({"op":"fill_profile","target":target});
    let extrude = json!({"op":"extrude","target":target,"height":250});
    let steps = json!([page, check, fill, page, check]);
    let preview = run(&mut doc, "preview", steps.clone());
    assert!(preview.ok, "{:?}", preview.error);
    assert_eq!(doc.export_fm(), lines);
    let result = run(&mut doc, "apply", steps);
    assert!(result.ok);
    assert_eq!(result.results, preview.results);
    assert_eq!(result.events[0].changes.updated, std::slice::from_ref(id));
    let rows = json!(result.results);
    assert_eq!(rows[1]["topology"]["loose_edges"], 9);
    assert_eq!(rows[4]["topology"]["boundary_edges"], 9);
    assert_eq!(rows[4]["topology"]["area_m2"], 20.);
    let mut previous = rows[0].clone();
    for row in previous["items"].as_array_mut().unwrap() {
        assert_eq!(row["faces"], 0);
        row["faces"] = json!(1);
    }
    assert_eq!(rows[3], previous);
    let sheet = doc.export_fm();
    let mut back = Document::from_fm(&sheet).unwrap();
    assert_eq!(back.export_fm(), sheet);
    let inspect = run(&mut back, "query", json!([page, check]));
    assert_eq!(inspect.results, result.results[3..]);
    let solid = run(&mut back, "apply", json!([extrude, check]));
    assert!(solid.ok, "{:?}", solid.error);
    assert!(
        (json!(solid.results)[1]["topology"]["volume_m3"]
            .as_f64()
            .unwrap()
            - 5.)
            .abs()
            < 1e-10
    );
    let bytes = back.export_fm();
    assert_eq!(Document::from_fm(&bytes).unwrap().export_fm(), bytes);
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.export_fm(), lines);
    let compound = run(&mut doc, "apply", json!([fill, extrude, check]));
    assert!(compound.ok, "{:?}", compound.error);
    assert_eq!(compound.events[0].changes.updated, std::slice::from_ref(id));
    assert_eq!(doc.export_fm(), bytes);
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.export_fm(), lines);
    assert!(run(&mut doc, "redo", json!([])).ok);
    assert_eq!(doc.export_fm(), bytes);
}

#[test]
fn fill_profile_rejects_open_nonplanar_branched_disjoint_and_crossing_wires_atomically() {
    let mut doc = Document::default();
    let start = doc.status();
    let bytes = doc.export_fm();
    for (wire, code) in [
        (
            json!({"points":[[0,0,0],[1000,0,0],[0,1000,0]]}),
            "open_wire",
        ),
        (
            json!({"points":[[0,0,0],[1000,0,0],[0,1000,30],[0,0,0]]}),
            "not_wire",
        ),
        (
            json!({"points":[[0,0,0],[1000,0,0],[0,1000,0],[0,-1000,0]],
            "edges":[[0,1],[1,2],[2,0],[0,3]]}),
            "open_wire",
        ),
        (
            json!({"points":[[0,0,0],[1000,0,0],[0,1000,0],[2000,0,0],[3000,0,0],[2000,1000,0]],
            "edges":[[0,1],[1,2],[2,0],[3,4],[4,5],[5,3]]}),
            "polygon",
        ),
        (
            json!({"points":[[0,0,0],[1000,1000,0],[0,1000,0],[1000,0,0],[0,0,0]]}),
            "polygon",
        ),
    ] {
        let mut input = wire;
        input["op"] = json!("linework");
        input["as"] = json!("p");
        let steps = json!([{"op":"define_layer","name":"Test"},input,{"op":"fill_profile","target":{"ref":"p"}}]);
        for phase in ["validate", "preview", "apply"] {
            let failure = run(&mut doc, phase, steps.clone());
            let err = failure.error.unwrap();
            assert_eq!((err.code.as_str(), err.step), (code, Some(2)));
            assert!(failure.events.is_empty() && failure.results.is_empty());
            assert_eq!(doc.status(), start);
            assert_eq!(doc.export_fm(), bytes);
        }
    }
}

#[test]
fn ray_batch_reopens_with_stable_face_order_and_respects_model_units() {
    let mut doc = Document::default();
    let mut input: Value =
        serde_json::from_str(include_str!("../../../examples/model/cast-rays.json")).unwrap();
    let dry = run(&mut doc, "preview", input["steps"].clone());
    assert!(dry.ok && dry.events.is_empty());
    let reply = run(&mut doc, "apply", input["steps"].clone());
    assert!(reply.ok, "{:?}", reply.error);
    let ids = &reply.events[0].changes.created;
    let actual = json!(reply.results)[3].clone();
    let hits = &actual["items"];
    assert_eq!(
        hits[0],
        json!({"id":ids[0],"face":1,"normal":[0.,0.,1.],
        "point":[1.,2.,3.25],"front":true,"distance_m":1.75})
    );
    assert_eq!(hits[1]["id"], ids[1]);
    assert_eq!(hits[1]["distance_m"], 5.);
    assert!(hits[2].is_null());
    assert_eq!(hits[3]["face"], 8);
    assert_eq!(hits[3]["normal"], json!([-1., 0., 0.]));
    let saved = doc.export_fm();
    let mut reopened = Document::from_fm(&saved).unwrap();
    let mut step = input["steps"][3].take();
    step["targets"] = json!([{"id":ids[0]},{"id":ids[1]}]);
    let q = run(&mut reopened, "query", json!([step]));
    assert!(q.ok && q.events.is_empty());
    assert_eq!(json!(q.results)[0], actual);
    for r in step["rays"].as_array_mut().unwrap() {
        for x in r["origin"].as_array_mut().unwrap() {
            *x = json!(x.as_f64().unwrap() / 1000.);
        }
        if let Some(v) = r["max_distance"].as_f64() {
            r["max_distance"] = json!(v / 1000.);
        }
    }
    input["steps"] = json!([step]);
    input["unit"] = json!("m");
    input["action"] = json!("query");
    let metres = reopened.execute_json(Access::OWNER, &serde_json::to_vec(&input).unwrap());
    assert_eq!(json!(metres.results)[0], actual);
    assert_eq!(saved, reopened.export_fm());
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert!(run(&mut doc, "redo", json!([])).ok);
    assert_eq!(doc.export_fm(), saved);
}

#[test]
fn ray_batch_rolls_back_earlier_steps_without_consuming_redo() {
    let mut doc = Document::default();
    assert!(run(&mut doc, "apply", recipe()).ok);
    assert!(run(&mut doc, "undo", json!([])).ok);
    let saved = doc.export_fm();
    let state = doc.status();
    let good = json!({"origin":[10,20,5000],"direction":[0.,0.,-1.]});
    let bad = json!({"origin":[10,20,5000],"direction":[0.,0.,0.]});
    for (rays, code, index) in [
        (vec![good.clone(), bad], "ray", Some(1)),
        (vec![], "limit", None),
        (vec![good; 257], "limit", None),
    ] {
        let mut batch = recipe();
        batch.as_array_mut().unwrap().push(json!({"op":"cast_rays",
            "targets":[{"ref":"p"}],"rays":rays}));
        let rejected = run(&mut doc, "apply", batch);
        assert!(!rejected.ok && rejected.events.is_empty() && rejected.results.is_empty());
        let e = rejected.error.unwrap();
        assert_eq!((e.code.as_str(), e.step, e.item), (code, Some(6), index));
        assert_eq!(doc.export_fm(), saved);
        assert_eq!(doc.status(), state);
    }
    assert!(run(&mut doc, "redo", json!([])).ok);
}

#[test]
fn axes_panel_preserves_placement_face_order_history_and_native_reopen() {
    let mut doc = Document::default();
    let file: Value =
        serde_json::from_str(include_str!("../../../examples/model/turn-axes.json")).unwrap();
    let before = doc.export_fm();
    let dry = run(&mut doc, "preview", file["steps"].clone());
    assert!(dry.ok, "{:?}", dry.error);
    assert_eq!(before, doc.export_fm());
    let applied = run(&mut doc, "apply", file["steps"].clone());
    assert!(applied.ok, "{:?}", applied.error);
    let ids = &applied.events[0].changes.created;
    assert_eq!(ids.len(), 3);
    let rows = json!(applied.results);
    assert_eq!(
        rows[2]["object"]["frame"],
        json!([[1, 0, 0], [0, 0, -1], [0, 1, 0]])
    );
    assert_eq!(
        rows[5]["object"]["frame"],
        json!([[1, 0, 0], [0, 0, -1], [0, -1, 0]])
    );
    assert_eq!(rows[5]["object"]["mirrored"], true);
    assert_eq!(rows[5]["object"]["prototype_id"], ids[0]);
    assert_eq!(
        rows[8]["geometry"]["bounds"],
        json!([[0., -0.25, 0.], [4., 0., 3.]])
    );
    assert_eq!(rows[9]["topology"]["volume_m3"], 2.5);
    let hits = &rows[10]["items"];
    assert_eq!(hits[0]["id"], ids[0]);
    assert_eq!(hits[0]["normal"], json!([0., -1., 0.]));
    assert!(hits[1].is_null());
    assert_eq!(hits[2]["id"], ids[1]);
    assert_eq!(hits[2]["normal"], hits[0]["normal"]);
    let after = doc.export_fm();
    let mut back = Document::from_fm(&after).unwrap();
    let mut query = file["steps"][10].clone();
    query["targets"] = json!([{"id":ids[0]},{"id":ids[1]}]);
    let reread = run(&mut back, "query", json!([query]));
    assert!(reread.ok);
    assert_eq!(json!(reread.results)[0], rows[10]);
    assert_eq!(after, back.export_fm());
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(before, doc.export_fm());
    assert!(run(&mut doc, "redo", json!([])).ok);
    assert_eq!(after, doc.export_fm());
}

#[test]
fn set_height_reuses_current_profile_topology_and_history() {
    for (make, faces) in [
        (json!([{"op":"box","size":[4000,3000,1500]}]), 6),
        (
            json!([{"op":"polygon","as":"s","vertices":[[0,0],[4000,0],[4000,3000],[0,3000]],
                 "holes":[[[1000,1000],[1000,2000],[3000,2000],[3000,1000]]]},
                {"op":"extrude","target":{"ref":"s"},"height":1500}]),
            10,
        ),
        (
            json!([{"op":"cylinder","radius":1000,"height":1500,"segments":768}]),
            770,
        ),
    ] {
        let mut doc = Document::default();
        let made = run(&mut doc, "apply", make);
        assert!(made.ok, "{:?}", made.error);
        let uid = &made.events[0].changes.created[0];
        let t = json!({"id":uid});
        let before = doc.export_fm();
        let mut doc = Document::from_fm(&before).unwrap();
        let steps = json!([
            {"op":"measure","target":t}, {"op":"inspect","target":t},
            {"op":"set_height","target":t,"height":4000},
            {"op":"measure","target":t},{"op":"inspect","target":t},
            {"op":"set_height","target":t,"height":750},
            {"op":"measure","target":t},{"op":"inspect","target":t}]);
        let start = doc.status();
        assert_eq!(
            run(&mut doc, "query", steps.clone()).error.unwrap().code,
            "read_only"
        );
        assert_eq!(run(&mut doc, "validate", steps.clone()), start);
        let preview = run(&mut doc, "preview", steps.clone());
        assert!(preview.ok && preview.events.is_empty());
        let rows = json!(preview.results);
        for (i, h) in [(0, 1.5), (3, 4.), (6, 0.75)] {
            assert_eq!(rows[i]["geometry"]["bounds"][1][2], h);
            assert_eq!(rows[i]["geometry"]["faces"], faces);
            assert_eq!(rows[i + 1]["topology"]["watertight"], true);
        }
        let v = |i: usize| rows[i]["topology"]["volume_m3"].as_f64().unwrap();
        assert!((v(4) / v(1) - 4. / 1.5).abs() < 1e-10);
        assert!((v(7) / v(1) - 0.5).abs() < 1e-10);
        assert_eq!(doc.export_fm(), before);
        let applied = run(&mut doc, "apply", steps);
        assert_eq!(applied.results, preview.results);
        assert_eq!(applied.events.len(), 1);
        assert_eq!(applied.events[0].changes.updated, std::slice::from_ref(uid));
        let saved = doc.export_fm();
        assert_eq!(Document::from_fm(&saved).unwrap().export_fm(), saved);
        assert!(run(&mut doc, "undo", json!([])).ok);
        assert_eq!(doc.export_fm(), before);
        for h in [-1., 0., 0.01, 1e16] {
            let failed = run(
                &mut doc,
                "apply",
                json!([
                {"op":"set_height","target":t,"height":500},
                {"op":"set_height","target":t,"height":h}]),
            );
            assert_eq!(failed.error.unwrap().step, Some(1));
            assert!(failed.events.is_empty() && failed.results.is_empty());
            assert_eq!(doc.export_fm(), before);
        }
        assert!(run(&mut doc, "redo", json!([])).ok);
        assert_eq!(doc.export_fm(), saved);
    }
}

#[test]
fn resizing_requires_independence_and_obeys_the_batch_budget() {
    let mut doc = Document::default();
    for i in 0..5 {
        let made = run(
            &mut doc,
            "apply",
            json!([
            {"op":"cylinder","radius":500,"height":3000,"segments":2048,"origin":[i*2000,0,0]}]),
        );
        assert!(made.ok);
    }
    let page = run(&mut doc, "query", json!([{"op":"list"}]));
    let steps: Vec<_> = json!(page.results)[0]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| json!({"op":"set_height","target":{"id":item["id"]},"height":2500}))
        .collect();
    let initial = doc.export_fm();
    let refused = run(&mut doc, "apply", json!(steps)).error.unwrap();
    assert_eq!((refused.code.as_str(), refused.step), ("limit", Some(4)));
    assert_eq!(doc.export_fm(), initial);
    let steps = json!([
        {"op":"box","as":"x","size":[1200,900,2200]},
        {"op":"set_height","target":{"ref":"x"},"height":3000},
        {"op":"make_component","target":{"ref":"x"}},
        {"op":"set_height","target":{"ref":"x"},"height":4000}]);
    let rejected = run(&mut doc, "apply", steps).error.unwrap();
    assert_eq!(
        (rejected.code.as_str(), rejected.step),
        ("shared_geometry", Some(3))
    );
    assert_eq!(doc.export_fm(), initial);
}

#[test]
fn snap_points_respect_edge_order_and_shared_analysis_limits() {
    let mut doc = Document::default();
    let steps = json!([
        {"op":"linework","as":"wire","points":[[0,0,0],[1000,0,0],[0,0,-1000],[0,0,1000]],"edges":[[1,0],[2,3]]},
        {"op":"snap_points","targets":[{"ref":"wire"}],"tolerance":3,
         "points":[[0,0,0],[500,0,0],[750,3,0],[750,4,0]]},
        {"op":"snap_points","targets":[{"ref":"wire"}],"feature":"midpoint","tolerance":0,"points":[[0,0,0]]},
        {"op":"snap_points","targets":[{"ref":"wire"}],"feature":"edge","tolerance":10,"points":[[1002,0,0]]}
    ]);
    let created = run(&mut doc, "apply", steps);
    assert!(created.ok, "{:?}", created.error);
    let rows = json!(created.results);
    let out = &rows[1]["items"];
    assert_eq!(out[0]["feature"], "vertex");
    assert_eq!(out[0]["vertex"], 1);
    assert_eq!(out[1]["feature"], "midpoint");
    assert_eq!(out[2]["feature"], "edge");
    assert_eq!(out[2]["parameter"], 0.25);
    assert_eq!(out[2]["distance_m"], 0.003);
    assert_eq!(out[3], Value::Null);
    assert_eq!(rows[2]["items"][0]["edge"], 1);
    assert_eq!(rows[3]["items"][0]["parameter"], 0.);
    let saved = doc.export_fm();
    let mut reopened = Document::from_fm(&saved).unwrap();
    let uid = &rows[0]["object"]["id"];
    let pick = json!({"op":"snap_points","targets":[{"id":uid}],"points":[[0,0,0]],"tolerance":0});
    let reply = run(&mut reopened, "query", json!([pick]));
    assert_eq!(json!(reply.results)[0]["items"][0], out[0]);
    let mut over = vec![pick; 64];
    over.push(json!({"op":"inspect","target":{"id":uid}}));
    let error = run(&mut doc, "query", json!(over)).error.unwrap();
    assert_eq!(error.step, Some(64));
    assert_eq!(error.code, "limit");
    assert_eq!(doc.export_fm(), saved);
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert!(run(&mut doc, "redo", json!([])).ok);
    assert_eq!(doc.export_fm(), saved);
}

#[test]
fn snap_point_failure_reverts_prior_edits_and_preserves_redo() {
    let mut doc = Document::default();
    let original = doc.export_fm();
    assert!(run(&mut doc, "apply", recipe()).ok);
    let redo = doc.export_fm();
    assert!(run(&mut doc, "undo", json!([])).ok);
    let mut steps = recipe();
    steps
        .as_array_mut()
        .unwrap()
        .push(json!({"op":"snap_points","targets":[{"ref":"p"}],
        "points":[[0,0,0],[0,0,1e14]],"tolerance":0.5}));
    let failed = run(&mut doc, "apply", steps);
    assert!(failed.results.is_empty() && failed.events.is_empty());
    let error = failed.error.unwrap();
    assert_eq!(
        (error.code.as_str(), error.step, error.item),
        ("range", Some(6), Some(1))
    );
    assert_eq!(doc.export_fm(), original);
    assert!(run(&mut doc, "redo", json!([])).ok);
    assert_eq!(doc.export_fm(), redo);
}

#[test]
fn summaries_match_the_current_profile_instances_and_one_step_history() {
    let mut doc = Document::default();
    let plan: Value =
        serde_json::from_str(include_str!("../../../examples/model/summarize.json")).unwrap();
    let steps = plan["steps"].clone();
    let empty = doc.export_fm();
    let dry = run(&mut doc, "preview", steps.clone());
    assert!(dry.ok, "{:?}", dry.error);
    assert!(dry.events.is_empty());
    assert_eq!(doc.export_fm(), empty);
    let built = run(&mut doc, "apply", steps);
    assert!(built.ok, "{:?}", built.error);
    let ids = &built.events[0].changes.created;
    assert_eq!(ids.len(), 4);
    let rows = json!(built.results);
    assert_eq!(rows[4], json!(dry.results)[4]);
    assert_eq!(rows[4]["placements"], 3);
    assert_eq!(rows[4]["sources"], 1);
    assert_eq!(rows[4]["solids"], 3);
    assert_eq!(
        rows[4]["geometry"],
        json!({"vertices":48,"edges":72,"faces":30,
        "bounds":[[0.0,0.0,3.0],[6.0,4.0,9.25]]})
    );
    assert!((rows[4]["area_m2"].as_f64().unwrap() - 141.).abs() < 1e-10);
    assert!((rows[4]["volume_m3"].as_f64().unwrap() - 15.).abs() < 1e-10);
    assert_eq!(rows[6]["volume_m3"], Value::Null);
    assert_eq!(rows[6]["sources"], 2);
    assert_eq!(rows[6]["geometry"]["edges"], 73);

    let saved = doc.export_fm();
    let select = json!([{"op":"summarize_objects","targets":{
        "filter":{"instances_of":{"id":ids[0]}},"expected":3}}]);
    let check = run(&mut doc, "query", select.clone());
    assert_eq!(json!(check.results)[0], rows[4]);
    assert!(check.events.is_empty());
    let abort = run(
        &mut doc,
        "apply",
        json!([
            {"op":"translate","target":{"id":ids[1]},"delta":[500,0,0]},
            {"op":"summarize_objects","targets":[{"id":ids[0]},{"id":ids[0]}]}
        ]),
    );
    let error = abort.error.unwrap();
    assert_eq!(error.code, "duplicate_target");
    assert_eq!((error.step, error.item), (Some(1), Some(1)));
    assert_eq!(doc.export_fm(), saved);
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.export_fm(), empty);
    assert!(run(&mut doc, "redo", json!([])).ok);
    assert_eq!(doc.export_fm(), saved);
    assert_eq!(json!(run(&mut doc, "query", select).results)[0], rows[4]);
}

#[test]
fn shared_height_tracks_each_fork_and_uses_one_history_item() {
    let mut doc = Document::default();
    let made = run(
        &mut doc,
        "apply",
        json!([
            {"op":"box","size":[1000,2000,3000],"as":"a"},
            {"op":"make_component","target":{"ref":"a"}},
            {"op":"place_instances","target":{"ref":"a"},"origins":[[5000,0,0],[9000,0,0]]}
        ]),
    );
    let ids = &made.events[0].changes.created;
    let original = doc.export_fm();
    let select =
        json!({"op":"summarize_objects","targets":{"filter":{"layer":"Layer 0"},"expected":3}});
    let split = json!([
        {"op":"make_unique","target":{"id":ids[0]}},
        {"op":"set_component_height","target":{"id":ids[0]},"expected":1,"height":1000},
        select,
        {"op":"set_component_height","target":{"id":ids[2]},"expected":2,"height":4000},
        select,
        {"op":"make_unique","target":{"id":ids[2]}},
        {"op":"set_component_height","target":{"id":ids[1]},"expected":1,"height":2500},
        select
    ]);
    let preview = run(&mut doc, "preview", split.clone());
    assert!(preview.ok, "{:?}", preview.error);
    assert_eq!(doc.export_fm(), original);
    let resized = run(&mut doc, "apply", split);
    assert!(resized.ok, "{:?}", resized.error);
    assert_eq!(resized.results, preview.results);
    let rows = json!(resized.results);
    for (i, sources, volume) in [(2, 2, 14.), (4, 2, 18.), (7, 3, 15.)] {
        assert_eq!(rows[i]["sources"], sources);
        assert!((rows[i]["volume_m3"].as_f64().unwrap() - volume).abs() < 1e-10);
    }
    assert_eq!(resized.events[0].changes.updated.len(), 3);
    let changes = &resized.events[0].changes;
    // Each fork kept its own edited shape. Replaying the transaction must
    // invalidate all three local analyses even when the keys stay in use.
    assert_eq!(changes.reference_count(), 3);
    assert_eq!(changes.definitions.len(), 3);
    for id in ids {
        let key = changes
            .definitions
            .iter()
            .find(|d| &d.prototype_id == id)
            .unwrap();
        assert!(key.geometry && key.membership && !key.placement);
    }
    assert_eq!(changes.inverse().definitions, changes.definitions);
    let after = doc.export_fm();
    let mut reopened = Document::from_fm(&after).unwrap();
    assert_eq!(
        json!(run(&mut reopened, "query", json!([select])).results)[0],
        rows[7]
    );
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.export_fm(), original);
    let bad = run(
        &mut doc,
        "apply",
        json!([
            {"op":"set_component_height","target":{"id":ids[2]},"expected":3,"height":5000},
            {"op":"set_component_height","target":{"id":ids[1]},"expected":2,"height":1500}
        ]),
    );
    assert_eq!(bad.error.unwrap().code, "count_mismatch");
    assert!(bad.events.is_empty() && bad.results.is_empty());
    assert_eq!(doc.export_fm(), original);
    assert!(run(&mut doc, "redo", json!([])).ok);
    assert_eq!(doc.export_fm(), after);
}

#[test]
fn shared_height_resolves_preview_aliases_without_accepting_external_preview_ids() {
    let mut doc = Document::default();
    let plan: Value = serde_json::from_str(include_str!(
        "../../../examples/model/component-height.json"
    ))
    .unwrap();
    let mut steps = plan["steps"].clone();
    let dry = run(&mut doc, "preview", steps.clone());
    assert!(dry.ok, "{:?}", dry.error);
    assert!(run(&mut doc, "validate", steps.clone()).ok);
    let rows = json!(dry.results);
    assert_eq!(rows[3]["count"], 3);
    assert_eq!(rows[6]["sources"], 2);
    let made = run(&mut doc, "apply", steps.clone());
    assert!(made.ok, "{:?}", made.error);
    assert_eq!(json!(made.results)[6], rows[6]);
    let after = doc.export_fm();
    assert!(run(&mut doc, "undo", json!([])).ok);
    steps[3]["target"] = json!({"id":"preview:0"});
    let bad = run(&mut doc, "preview", steps);
    assert_eq!(bad.error.unwrap().code, "id");
    assert!(run(&mut doc, "redo", json!([])).ok);
    assert_eq!(doc.export_fm(), after);
}

#[test]
fn placement_flags_survive_io_and_replay_without_weakening_layers() {
    let mut doc = Document::default();
    let plan: Value =
        serde_json::from_str(include_str!("../../../examples/model/object-state.json")).unwrap();
    let steps = plan["steps"].clone();
    let dry = run(&mut doc, "preview", steps.clone());
    assert!(dry.ok, "{:?}", dry.error);
    assert!(dry.events.is_empty());
    let made = run(&mut doc, "apply", steps);
    let ids = &made.events[0].changes.created;
    let rows = json!(made.results);
    for i in 0..3 {
        assert_eq!(rows[7 + i]["total"], 1);
    }
    assert_eq!(rows[7]["items"][0]["id"], ids[1]);
    assert_eq!(rows[7]["items"][0]["hidden"], true);
    assert_eq!(rows[8]["items"][0]["id"], ids[2]);
    assert_eq!(rows[8]["items"][0]["locked"], true);
    assert_eq!(rows[9]["items"][0]["id"], ids[0]);
    let saved = doc.export_fm();
    let mut other = Document::from_fm(&saved).unwrap();
    assert_eq!(other.export_fm(), saved);
    let unhide = json!({"op":"edit_objects","targets":{"filter":{"hidden":true},"expected":1},
        "edit":{"op":"set_hidden","hidden":false}});
    let unlock = json!({"op":"edit_objects","targets":[{"id":ids[2]}],
        "edit":{"op":"set_locked","locked":false}});
    let layer = json!({"op":"set_layer_state","name":"审核","locked":true});
    let rejected = run(
        &mut other,
        "apply",
        json!([layer,unhide,unlock,
        {"op":"translate","target":{"id":ids[2]},"delta":[1,2,3]}]),
    );
    assert_eq!(rejected.error.unwrap().code, "locked");
    assert_eq!(other.export_fm(), saved);
    let ok = run(
        &mut other,
        "apply",
        json!([layer,unhide,unlock,
        {"op":"find_objects","filter":{"editable":true}},
        {"op":"set_layer_state","name":"审核","locked":false},
        {"op":"find_objects","filter":{"hidden":false,"locked":false,"editable":true}}]),
    );
    assert!(ok.ok, "{:?}", ok.error);
    assert_eq!(json!(ok.results)[3]["total"], 1);
    assert_eq!(json!(ok.results)[5]["total"], 3);
    let clear = other.export_fm();
    assert!(run(&mut other, "undo", json!([])).ok);
    assert_eq!(other.export_fm(), saved);
    assert!(run(&mut other, "redo", json!([])).ok);
    assert_eq!(other.export_fm(), clear);
}
fn nested_workbench_file() -> Value {
    let mut doc = Document::default();
    assert!(
        run(
            &mut doc,
            "apply",
            json!([
                {"op":"box","size":[4000,250,3200],"as":"panel"},
                {"op":"make_component","target":{"ref":"panel"}},
                {"op":"instance","target":{"ref":"panel"},"origin":[0,4000,0]}
            ])
        )
        .ok
    );
    let mut file = workbench_scene(&doc);
    let scene = &mut file["scene"];
    let mut first = scene["groups"][0].take();
    let mut second = scene["groups"][1].take();
    first["proto"] = json!(2);
    second["proto"] = json!(2);
    second["locked"] = json!(true);
    let mesh = scene["protos"][0].take();
    scene["protos"] = json!([{"edges":[],"faces":[]},{"edges":[],"faces":[]},mesh]);
    scene["groups"] = json!([{
        "uid":"0123456789abcdef","name":"单元","component":false,"proto":0,
        "xform":[0,1,0,0,-1,0,0,0,0,0,1,0,10.,0.,0.,1],
        "children":[{"uid":"0123456789abcdee","name":"楼层","component":true,"proto":1,
        "xform":[1,0,0,0,0,-1,0,0,0,0,1,0,0.,0.,6.,1],
        "children":[first,second]}]}]);
    file
}

#[test]
fn nested_workbench_containers_preserve_order_references_and_history() {
    let file = nested_workbench_file();
    let mut doc = Document::from_fm(&serde_json::to_vec(&file).unwrap()).unwrap();
    let original = doc.export_fm();
    assert_eq!(serde_json::from_slice::<Value>(&original).unwrap(), file);
    let root = &file["scene"]["groups"][0];
    let target = json!({"id":root["uid"]});
    let child = json!({"id":root["children"][0]["children"][1]["uid"]});
    let info = run(&mut doc, "query", json!([{"op":"list"}]));
    let rows = json!(info.results);
    assert_eq!(rows[0]["total"], 1);
    assert_eq!(rows[0]["items"][0]["id"], root["uid"]);
    assert_eq!(rows[0]["items"][0]["translation"], json!([10., 0., 0.]));
    assert_eq!(rows[0]["items"][0]["child_count"], 1);
    for (bad, code) in [
        (
            json!({"op":"translate","target":target,"delta":[1e11,0,0]}),
            "precision",
        ),
        (
            json!({"op":"rename","target":child,"name":"Detached"}),
            "not_found",
        ),
        (
            json!({"op":"rotate","axis":"x","degrees":-2147483649_f64,"target":target}),
            "rotation",
        ),
        (
            json!({"op":"make_component","target":target}),
            "not_primitive",
        ),
        (
            json!({"op":"set_height","target":target,"height":6000}),
            "not_prism",
        ),
        (json!({"op":"inspect","target":target}), "placement"),
    ] {
        let error = run(
            &mut doc,
            "apply",
            json!([
            {"op":"rename","target":target,"name":"Unpublished"},bad]),
        );
        assert_eq!(error.error.unwrap().code, code);
        assert!(error.events.is_empty() && error.results.is_empty());
        assert_eq!(doc.export_fm(), original);
    }
    let applied = run(
        &mut doc,
        "apply",
        json!([
            {"op":"rename","target":target,"name":"大堂"},
            {"op":"edit_objects","targets":[target],"edit":{"op":"set_hidden","hidden":true}},
            {"op":"box","size":[200,200,200]}
        ]),
    );
    assert!(applied.ok, "{:?}", applied.error);
    let saved = doc.export_fm();
    let value: Value = serde_json::from_slice(&saved).unwrap();
    let current = &value["scene"]["groups"][0];
    assert_eq!(current["children"], root["children"]);
    assert_eq!(current["xform"], root["xform"]);
    assert_eq!(current["hidden"], true);
    assert_eq!(current["name"], "大堂");
    assert_eq!(value["scene"]["groups"][1]["proto"], 3);
    assert_eq!(Document::from_fm(&saved).unwrap().export_fm(), saved);
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(doc.export_fm(), original);
    assert!(run(&mut doc, "redo", json!([])).ok);
    assert_eq!(doc.export_fm(), saved);
}

#[test]
fn nested_workbench_invalid_references_cannot_drop_or_redirect_geometry() {
    let file = nested_workbench_file();
    let reject = |change: fn(&mut Value)| {
        let mut bad = file.clone();
        change(&mut bad["scene"]);
        assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
    };
    reject(|s| s["groups"][0]["children"][0]["uid"] = s["groups"][0]["uid"].clone());
    reject(|s| s["groups"][0]["children"][0]["uid"] = json!("0123456789abcdeX"));
    reject(|s| s["groups"][0]["children"][0]["xform"][0] = json!(0.5));
    reject(|s| s["groups"][0]["children"][0]["children"][1]["proto"] = json!(4));
    reject(|s| s["groups"][0]["children"][0]["children"][1]["proto"] = json!(1));
    reject(|s| s["groups"][0]["children"][0]["children"][1]["source"] = json!("external"));
    reject(|s| s["groups"][0]["children"][0]["children"][1]["component"] = json!(false));
    reject(|s| s["groups"][0]["children"][0]["children"][0]["material"] = json!({"mat":"missing"}));
    reject(|s| s["groups"][0]["children"][0]["children"][0]["layer"] = json!("absent"));
    reject(|s| {
        let mut alias = s["groups"][0]["children"][0]["children"][1].clone();
        alias["uid"] = json!("0123456789abcded");
        alias["component"] = json!(false);
        s["groups"].as_array_mut().unwrap().push(alias);
    });
}

#[test]
fn nested_workbench_depth_limit_counts_from_the_root() {
    // Each container needs its own ID and an empty definition in traversal order.
    for depth in [32, 33] {
        let mut file = nested_workbench_file();
        let scene = &mut file["scene"];
        let mesh = scene["protos"][2].take();
        let mut protos = vec![scene["protos"][0].clone(); depth];
        protos.push(mesh);
        scene["protos"] = json!(protos);
        let mut children = scene["groups"][0]["children"][0]["children"].take();
        for child in children.as_array_mut().unwrap() {
            child["proto"] = json!(depth);
        }
        for index in (2..depth).rev() {
            children = json!([{
                "uid":format!("{index:016x}"),"name":"Container","component":false,"proto":index,
                "xform":[1,0,0,0,0,1,0,0,0,0,1,0,0.,0.,0.,1],"children":children
            }]);
        }
        scene["groups"][0]["children"][0]["children"] = children;
        let result = Document::from_fm(&serde_json::to_vec(&file).unwrap());
        if depth == 32 {
            let saved = result.unwrap().export_fm();
            assert_eq!(serde_json::from_slice::<Value>(&saved).unwrap(), file);
        } else {
            assert!(result.is_err());
        }
    }
}

#[test]
fn nested_workbench_query_composes_each_parent_and_checks_the_exact_path() {
    let source = nested_workbench_file();
    let root = &source["scene"]["groups"][0];
    let floor = &root["children"][0];
    let mut doc = Document::from_fm(&serde_json::to_vec(&source).unwrap()).unwrap();
    let start = doc.status();
    let branch = json!({"op":"list_children","target":{"id":root["uid"]},"path":[floor["uid"]],"offset":1,"limit":1});
    let page = run(&mut doc, "query", json!([branch]));
    assert!(page.ok && page.events.is_empty());
    let rows = json!(page.results);
    assert_eq!(rows[0]["total"], 2);
    assert_eq!(rows[0]["parent_id"], floor["uid"]);
    let child = &rows[0]["items"][0];
    assert_eq!(child["id"], floor["children"][1]["uid"]);
    assert_eq!(child["locked"], true);
    assert_eq!(child["local"]["origin"], json!([0., 4., 0.]));
    assert_eq!(child["world"]["origin"], json!([14., 0., 6.]));
    assert_eq!(
        child["world"]["frame"],
        json!([[0, 1, 0], [1, 0, 0], [0, 0, 1]])
    );
    let mut bad = branch.clone();
    bad["path"] = json!([child["id"]]);
    let rejected = run(
        &mut doc,
        "apply",
        json!([
        {"op":"rename","target":{"id":root["uid"]},"name":"A"},bad]),
    );
    assert_eq!(rejected.error.unwrap().code, "not_found");
    assert!(rejected.events.is_empty() && rejected.results.is_empty());
    assert_eq!(doc.status(), start);
    let alias = run(
        &mut doc,
        "query",
        json!([
        {"op":"find_objects","filter":{"name":"单元"},"as":"base"},
        {"op":"list_children","target":{"ref":"base"},"path":[floor["uid"]],"offset":1,"limit":1}]),
    );
    assert_eq!(alias.results[1], page.results[0]);
}

fn mixed_family(top_first: bool) -> Value {
    let mut file = nested_workbench_file();
    let scene = &mut file["scene"];
    let mut tower = scene["groups"][0].take();
    if top_first {
        scene["protos"].as_array_mut().unwrap().rotate_right(1);
        tower["proto"] = json!(1);
        let floor = &mut tower["children"][0];
        floor["proto"] = json!(2);
        for member in floor["children"].as_array_mut().unwrap() {
            member["proto"] = json!(0);
        }
    }
    let mut members = Vec::new();
    for i in 1..=3 {
        let mut item = tower["children"][0]["children"][0].clone();
        item["uid"] = json!(format!("{i:016x}"));
        item["xform"][12] = json!(i as f64);
        members.push(item);
    }
    members.insert(usize::from(top_first), tower);
    scene["groups"] = json!(members);
    file
}

#[test]
fn mixed_family_protects_nested_uses_and_replays_successive_owner_splits() {
    for top_first in [false, true] {
        let file = mixed_family(top_first);
        let mut doc = Document::from_fm(&serde_json::to_vec(&file).unwrap()).unwrap();
        let old = doc.export_fm();
        assert_eq!(serde_json::from_slice::<Value>(&old).unwrap(), file);
        let target = |i: i32| json!({"id":format!("{i:016x}")});
        let resize = |i, expected: usize| json!({"op":"set_component_height","target":target(i),"height":2000,"expected":expected});
        let separate = |i| json!({"op":"make_unique","target":target(i)});
        let measure = |i| json!({"op":"measure","target":target(i)});
        let try_resize = |doc: &mut Document, i, count| {
            let revision = doc.status().revision;
            let data = doc.export_fm();
            let result = run(
                doc,
                "apply",
                json!([
                    {"op":"rename","target":target(i),"name":"unpublished"},resize(i,count)
                ]),
            );
            assert_eq!(result.error.unwrap().code, "definition_conflict");
            assert!(result.results.is_empty() && result.events.is_empty());
            assert_eq!(revision, doc.status().revision);
            assert_eq!(data, doc.export_fm());
        };
        try_resize(&mut doc, 2, 3);
        let read = run(
            &mut doc,
            "query",
            json!([{"op":"get","target":target(3)}, measure(1)]),
        );
        let rows = json!(read.results);
        assert_eq!(rows[0]["object"]["prototype_id"], target(1)["id"]);
        assert_eq!(rows[1]["geometry"]["vertices"], 8);
        let split = run(&mut doc, "apply", json!([separate(1), separate(2)]));
        assert!(split.ok, "{:?}", split.error);
        let definitions = &split.events[0].changes.definitions;
        assert_eq!(definitions.len(), 3);
        for (i, key) in definitions.iter().enumerate() {
            assert_eq!(key.prototype_id, target(i as i32 + 1)["id"]);
            assert!(key.membership && !key.geometry && !key.placement);
        }
        let partial = doc.export_fm();
        let paused: Value = serde_json::from_slice(&partial).unwrap();
        let groups = paused["scene"]["groups"].as_array().unwrap();
        let panel = &groups[usize::from(top_first)]["children"][0]["children"][0];
        assert_eq!(paused["scene"]["protos"].as_array().unwrap().len(), 5);
        assert_eq!(groups[3]["proto"], panel["proto"]);
        assert_ne!(groups[2]["proto"], panel["proto"]);
        let mut reopened = Document::from_fm(&partial).unwrap();
        assert_eq!(reopened.export_fm(), partial);
        try_resize(&mut reopened, 3, 1);
        try_resize(&mut doc, 3, 1);
        assert!(run(&mut doc, "apply", json!([separate(3)])).ok);
        let private = doc.export_fm();
        assert!(run(&mut doc, "apply", json!([resize(3, 1), measure(3)])).ok);
        let resized = doc.export_fm();
        assert_eq!(Document::from_fm(&resized).unwrap().export_fm(), resized);
        for expected in [&private, &partial, &old] {
            assert!(run(&mut doc, "undo", json!([])).ok);
            assert_eq!(&doc.export_fm(), expected);
        }
        try_resize(&mut doc, 1, 3);
        for expected in [&partial, &private, &resized] {
            assert!(run(&mut doc, "redo", json!([])).ok);
            assert_eq!(&doc.export_fm(), expected);
        }
    }
}

#[test]
fn nested_workbench_full_assembly_transform_reports_current_pose_and_geometry() {
    let original = include_bytes!("../../../examples/model/assembly.fm");
    let plan: Value =
        serde_json::from_slice(include_bytes!("../../../examples/model/move-assembly.json"))
            .unwrap();
    let mut doc = Document::from_fm(original).unwrap();
    let start = doc.export_fm();
    let before = doc.status().revision;
    let preview = run(&mut doc, "preview", plan["steps"].clone());
    assert!(
        preview.ok && preview.events.is_empty(),
        "{:?}",
        preview.error
    );
    assert_eq!(doc.status().revision, before);
    assert_eq!(doc.export_fm(), start);
    let answer = run(&mut doc, "apply", plan["steps"].clone());
    assert_eq!(preview.results, answer.results);
    let rows = json!(answer.results);
    assert_eq!(rows[1]["geometry"]["vertices"], 48);
    assert_eq!(rows[6]["geometry"]["edges"], 72);
    assert_eq!(rows[6]["geometry"]["faces"], 36);
    assert_eq!(
        rows[6]["geometry"]["bounds"][1],
        json!([f64::from(16.2_f32), 9.75, 12.5])
    );
    assert_eq!(
        rows[7]["items"][2]["world"]["origin"],
        json!([13., 9.5, 12.])
    );
    assert_eq!(rows[8]["total"], 1);
    let current = doc.export_fm();
    let mut again = Document::from_fm(&current).unwrap();
    let geometry = run(
        &mut again,
        "query",
        json!([plan["steps"][0], plan["steps"][6], plan["steps"][7]]),
    );
    assert_eq!(geometry.results[1..], answer.results[6..8]);
    assert!(run(&mut doc, "undo", json!([])).ok);
    assert_eq!(start, doc.export_fm());
    let bad = run(
        &mut doc,
        "apply",
        json!([
            plan["steps"][0],plan["steps"][2],
            {"op":"translate","target":{"ref":"tower"},"delta":[1e11,0,0]}
        ]),
    );
    assert_eq!(bad.error.unwrap().code, "precision");
    assert_eq!(start, doc.export_fm());
    assert!(run(&mut doc, "redo", json!([])).ok);
    assert_eq!(current, doc.export_fm());
}

#[test]
fn mixed_family_world_bounds_follow_parent_without_moving_top_level_peers() {
    for top_first in [false, true] {
        let bytes = serde_json::to_vec(&mixed_family(top_first)).unwrap();
        let mut doc = Document::from_fm(&bytes).unwrap();
        let root = json!({"id":"0123456789abcdef"});
        let member = json!({"id":"0000000000000001"});
        let check = json!({"op":"measure","target":member});
        let combined = json!({"op":"measure","target":root});
        let answer = run(
            &mut doc,
            "apply",
            json!([
                check,combined,
                {"op":"translate","target":root,"delta":[2000,-3000,1000]},
                combined,check
            ]),
        );
        assert!(answer.ok, "{:?}", answer.error);
        let rows = json!(answer.results);
        assert_eq!(rows[0], rows[4]);
        assert_eq!(rows[1]["geometry"]["faces"], 12);
        assert_eq!(rows[3]["geometry"]["bounds"][0], json!([12., -3., 7.]));
        let saved = doc.export_fm();
        assert_eq!(Document::from_fm(&saved).unwrap().export_fm(), saved);
    }
}
