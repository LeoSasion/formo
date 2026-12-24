// SPDX-License-Identifier: GPL-3.0-or-later
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

fn run(doc: &mut Document, action: &str, steps: Value) -> formo_api::Reply {
    let body = json!({"version":1, "action":action, "unit":"mm",
        "base":doc.status().revision,"steps":steps});
    doc.execute_json(Access::OWNER, &serde_json::to_vec(&body).unwrap())
}

fn ok(doc: &mut Document, action: &str, steps: Value) -> Value {
    let reply = run(doc, action, steps);
    assert!(reply.ok, "{:?}", reply.error);
    json!(reply)
}

fn resize(target: Value) -> Value {
    json!({"op":"resize_prism","target":target,"x":[0,1800,4600,8300],
        "y":[0,650,2180,3700],"height":240})
}

#[test]
fn reopened_wall_keeps_the_same_anchor_addresses_and_visible_opening() {
    let mut model = Document::default();
    let file: Value = serde_json::from_str(include_str!(
        "../../../examples/model/standalone-building.json"
    ))
    .unwrap();
    let built = ok(&mut model, "apply", file["steps"].clone());
    let id = built["results"][10]["object"]["id"].as_str().unwrap();
    let target = json!({"id":id});
    ok(
        &mut model,
        "apply",
        json!([
            {"op":"add_dimension","target":target,"binding":{"kind":"span","axis":"z"},"offset":[400,0,0]},
            {"op":"set_document_data","plugin":"wall.note","value":{"note":"Keep"},
             "schema":{"to":{"version":1,"objects":[target]}}}
        ]),
    );
    let original = model.export_fm();
    let mut doc = Document::from_fm(&original).unwrap();
    let before = doc.status();
    let scan = json!({"op":"cast_rays","targets":[target],
        "rays":[{"origin":[2000,0,800],"direction":[0,1,0]},
                {"origin":[5200,0,1700],"direction":[0,1,0]}]});
    let steps = json!([scan, resize(target.clone()), scan]);
    assert_eq!(run(&mut doc, "validate", steps.clone()), before);
    let dry = ok(&mut doc, "preview", steps.clone());
    assert_eq!(dry["events"], json!([]));
    assert_eq!(doc.export_fm(), original);
    let mut invalid = resize(target.clone());
    invalid["x"] = json!([0, 1800, 1800, 8300]);
    let failed = run(&mut doc, "apply", json!([steps[1], invalid]));
    assert_eq!(failed.error.unwrap().code, "profile_planes");
    assert!(failed.events.is_empty());
    assert_eq!(doc.status(), before);
    assert_eq!(doc.export_fm(), original);
    let edited = ok(&mut doc, "apply", steps);
    assert_eq!(edited["results"], dry["results"]);
    assert_eq!(edited["events"].as_array().unwrap().len(), 1);
    assert_eq!(edited["events"][0]["changes"]["updated"], json!([id]));
    for (step, hits) in [(0, [true, false]), (2, [false, true])] {
        let rows = edited["results"][step]["items"].as_array().unwrap();
        assert_eq!(rows.iter().map(|v| !v.is_null()).collect::<Vec<_>>(), hits);
    }
    let saved = doc.export_fm();
    let from = |file: &[u8]| serde_json::from_slice::<Value>(file).unwrap()["scene"].clone();
    let (old, new) = (from(&original), from(&saved));
    for key in ["groups", "layers", "materials", "plugin_data"] {
        assert_eq!(old[key], new[key]);
    }
    let (a, b) = (
        old["dimensions"].as_array().unwrap(),
        new["dimensions"].as_array().unwrap(),
    );
    assert_eq!(a.len(), 4);
    assert_eq!(b.len(), a.len());
    for (from, to) in a.iter().zip(b) {
        for side in ["a", "b"] {
            for key in ["path", "proto", "edge", "end"] {
                assert_eq!(from["anchors"][side][key], to["anchors"][side][key]);
            }
        }
    }
    ok(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), original);
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), saved);
    let mut reopened = Document::from_fm(&saved).unwrap();
    let dims = ok(
        &mut reopened,
        "query",
        json!([{"op":"list_dimensions","limit":50}]),
    );
    let page = &dims["results"][0];
    let items = page["items"].as_array().unwrap();
    assert_eq!(page["total"], b.len());
    assert_eq!(items.len(), b.len());
    let height = items.last().unwrap();
    assert_eq!(height["paths"], json!([[id], [id]]));
    assert!((height["length_m"].as_f64().unwrap() - 3.7).abs() < 1e-6);
    ok(
        &mut reopened,
        "apply",
        json!([{"op":"set_height","target":target,"height":280}]),
    );
    let bytes = reopened.export_fm();
    assert_eq!(Document::from_fm(&bytes).unwrap().export_fm(), bytes);
}

#[test]
fn profile_rejects_level_merges_shared_objects_and_unsupported_sources_atomically() {
    let mut doc = Document::default();
    let steps = json!([
        {"op":"box","as":"b","size":[1000,1000,2000]},
        {"op":"resize_prism","target":{"ref":"b"},"x":[0,500],"y":[0,1500],"height":3250},
        {"op":"cylinder","radius":30,"height":90,"segments":24},
        {"op":"polygon","vertices":[[0,0],[200,0],[0,300]],"as":"t"},
        {"op":"extrude","height":200,"target":{"ref":"t"}},
        {"op":"box","as":"c","size":[200,200,200]},
        {"op":"make_component","target":{"ref":"c"}}
    ]);
    let r = ok(&mut doc, "apply", steps);
    let ids = &r["events"][0]["changes"]["created"];
    let bytes = doc.export_fm();
    let mut doc = Document::from_fm(&bytes).unwrap();
    for (idx, x, code) in [
        (0, json!([0, 200, 300]), "profile_planes"),
        (0, json!([0, 0]), "profile_planes"),
        (0, json!([20, 40]), "profile_planes"),
        (1, json!([0, 200]), "not_prism"),
        (2, json!([0, 200]), "not_orthogonal"),
        (3, json!([0, 200]), "shared_geometry"),
    ] {
        let failed = run(
            &mut doc,
            "apply",
            json!([
                {"op":"rename","target":{"id":ids[0]},"name":"discard me"},
                {"op":"resize_prism","target":{"id":ids[idx]},"x":x,"y":[0,200],"height":250}
            ]),
        );
        assert_eq!(failed.error.unwrap().code, code);
        assert_eq!(doc.export_fm(), bytes);
    }
}

#[test]
fn repeated_profile_rebuilds_are_charged_once_per_step_even_after_an_earlier_edit() {
    // A split perimeter and a window use exactly 512 profile corners.
    let mut vertices = Vec::new();
    for [x, y, dx, dy] in [
        [0, 0, 10, 0],
        [1270, 0, 0, 10],
        [1270, 1270, -10, 0],
        [0, 1270, 0, -10],
    ] {
        vertices.extend((0..127).map(|i| [x + i * dx, y + i * dy]));
    }
    let create = vec![
        json!({"op":"polygon","as":"wall","vertices":vertices,
            "holes":[[[200,200],[200,500],[500,500],[500,200]]]}),
        json!({"op":"extrude","target":{"ref":"wall"},"height":250}),
    ];
    for existing in [true, false] {
        let mut doc = Document::default();
        let (target, mut steps) = if existing {
            let made = ok(&mut doc, "apply", json!(create));
            let id = &made["events"][0]["changes"]["created"][0];
            doc = Document::from_fm(&doc.export_fm()).unwrap();
            (json!({"id":id}), Vec::new())
        } else {
            (json!({"ref":"wall"}), create.clone())
        };
        let original = doc.export_fm();
        let y: Vec<_> = (0..128).map(|i| i * 10).collect();
        let count = if existing { 16 } else { 15 };
        for i in 0..=count {
            let mut x = y.clone();
            x[127] = 1280 + (i % 2) * 10;
            steps.push(json!({"op":"resize_prism","target":target,"x":x,"y":y,"height":250}));
        }
        let failed = run(&mut doc, "apply", json!(steps));
        assert!(!failed.ok, "existing={existing}");
        let error = failed.error.unwrap();
        assert_eq!(error.code, "limit");
        assert_eq!(error.step, Some(steps.len() - 1));
        assert_eq!(doc.export_fm(), original);
        steps.pop();
        ok(&mut doc, "apply", json!(steps));
        ok(&mut doc, "undo", json!([]));
        assert_eq!(doc.export_fm(), original);
    }
}

#[test]
fn wall_recipe_updates_a_dimension_bound_earlier_in_the_batch() {
    let mut doc = Document::default();
    let example: Value =
        serde_json::from_slice(include_bytes!("../../../examples/model/resize-wall.json")).unwrap();
    let reply = run(&mut doc, "apply", example["steps"].clone());
    assert!(reply.ok, "{:?}", reply.error);
    assert_eq!(reply.events.len(), 1);
    let expected = doc.export_fm();
    let mut opened = Document::from_fm(&expected).unwrap();
    let dims = ok(
        &mut opened,
        "query",
        json!([{"op":"list_dimensions","limit":10}]),
    );
    let label = &dims["results"][0]["items"][0];
    assert!((label["length_m"].as_f64().unwrap() - 3.6).abs() < 1e-6);
    assert_eq!(opened.export_fm(), expected);
}
