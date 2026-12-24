// SPDX-License-Identifier: GPL-3.0-or-later
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

fn run(doc: &mut Document, action: &str, steps: Value) -> Value {
    let body =
        json!({"action":action,"version":1,"unit":"mm","base":doc.status().revision,"steps":steps});
    json!(doc.execute_json(Access::OWNER, &serde_json::to_vec(&body).unwrap()))
}

fn profile() -> Value {
    json!({"op":"radial_profile","as":"ring","origin":[1000,2000,1500],
      "plane":{"normal":[0,3,4],"x_hint":[1,0,0]},"sides":12,"smooth":true,"radius":750})
}

#[test]
fn oblique_rim_keeps_layer_paint_anchors_and_axes_after_extrusion_and_scale() {
    let mut doc = Document::default();
    let steps = json!([
        {"op":"define_layer","name":"Profiles"},{"op":"activate_layer","name":"Profiles"},
        {"op":"define_material","name":"Clay","rgb":[72,112,59]},
        profile(),{"op":"paint","target":{"ref":"ring"},"material":"Clay"},
        {"op":"read_meshes","targets":[{"ref":"ring"}]}
    ]);
    let empty = doc.export_fm();
    let preview = run(&mut doc, "preview", steps.clone());
    assert_eq!(preview["ok"], true, "{preview}");
    assert_eq!(empty, doc.export_fm());
    let created = run(&mut doc, "apply", steps);
    assert_eq!(created["ok"], true, "{created}");
    let instance = &created["results"][5]["instances"][0];
    let handle = &instance["handle"];
    let target = json!({"id":handle["path"][0]});
    let binding = json!({"op":"add_dimension","target":target,"binding":{"kind":"vertices",
        "expected":handle,"vertices":[0,6]},"offset":[0,0,800]});
    let result = run(&mut doc, "apply", json!([binding]));
    assert_eq!(result["ok"], true, "{result}");
    let flat = doc.export_fm();
    let original: Value = serde_json::from_slice(&flat).unwrap();
    let edits = json!([{"op":"extrude","target":target,"height":500},
                    {"op":"scale","target":target,"factors":[2,2,1],"anchor":[0.5,0.5,0.5]}]);
    let response = run(&mut doc, "apply", edits);
    assert_eq!(response["ok"], true, "{response}");
    assert_eq!(response["events"].as_array().unwrap().len(), 1);
    let saved = doc.export_fm();
    let file: Value = serde_json::from_slice(&saved).unwrap();
    let group = &file["scene"]["groups"][0];
    assert_eq!(group["layer"], "Profiles");
    assert!(!group["material"].is_null());
    assert_eq!(
        group["material"],
        original["scene"]["groups"][0]["material"]
    );
    let radial = &group["ext"]["formo.radial.v1"];
    assert_eq!(radial["radius"], 1.5);
    assert_eq!(radial["height"], 0.5);
    let dim = &file["scene"]["dimensions"][0];
    assert_eq!(dim["a"], json!([2.5, 2., 1.5]));
    assert_eq!(dim["b"], json!([-0.5, 2., 1.5]));
    assert_eq!(dim["anchors"]["a"]["path"], handle["path"]);
    assert_eq!(run(&mut doc, "undo", json!([]))["ok"], true);
    assert_eq!(doc.export_fm(), flat);
    assert_eq!(run(&mut doc, "redo", json!([]))["ok"], true);
    assert_eq!(doc.export_fm(), saved);
    let mut reopened = Document::from_fm(&saved).unwrap();
    assert_eq!(reopened.export_fm(), saved);
    let bad = run(
        &mut reopened,
        "apply",
        json!([{"op":"scale","target":target,"factors":[2,1,1],"anchor":[0.,0.,0.]}]),
    );
    assert_eq!(bad["error"]["code"], "curve", "{bad}");
    assert_eq!(saved, reopened.export_fm());
    let ok = run(
        &mut reopened,
        "apply",
        json!([{"op":"set_height","target":target,"height":900}]),
    );
    assert_eq!(ok["ok"], true, "{ok}");
    Document::from_fm(&reopened.export_fm()).unwrap();
}

#[test]
fn traced_oblique_seam_retains_refs_dimensions_and_circular_history() {
    let mut doc = Document::default();
    let made = run(
        &mut doc,
        "apply",
        json!([
            {"op":"define_layer","name":"Profiles"},{"op":"activate_layer","name":"Profiles"},
            {"op":"define_material","name":"Clay","rgb":[72,112,59]},
            profile(),{"op":"paint","target":{"ref":"ring"},"material":"Clay"},
            {"op":"extrude","target":{"ref":"ring"},"height":500},
            {"op":"read_meshes","targets":[{"ref":"ring"}]}
        ]),
    );
    assert_eq!(made["ok"], true, "{made}");
    let h = &made["results"][6]["instances"][0]["handle"];
    let target = json!({"id":h["path"][0]});
    let result = run(
        &mut doc,
        "apply",
        json!([{"op":"add_dimension","target":target,
        "binding":{"kind":"vertices","expected":h,"vertices":[0,2]},"offset":[800,0,0]}]),
    );
    assert_eq!(result["ok"], true, "{result}");
    let style = |handle: &Value, edges: Value, style: &str| {
        json!([{"op":"edit_topology","target":target,
        "expected":handle,"edit":{"kind":"style_edges","edges":edges,"style":style}}])
    };
    // Simulate a compact file with edge-specific attributes, including
    // stamps whose relative ordering changes when the rims are separated.
    let mut painted = String::from_utf8(doc.export_fm()).unwrap();
    let (_, paint) = painted.split_once("\"material\":").unwrap();
    let stamp = format!("\"material\":{}}}", paint.split_once('}').unwrap().0);
    let start = painted.find("\"edges\":[{").unwrap();
    for i in [12, 11] {
        let (pos, _) = painted[start..].match_indices("{\"a\":").nth(i).unwrap();
        let end = start + pos + painted[start + pos..].find('}').unwrap();
        let (pos, row) = if i == 11 {
            (
                end - ",\"soft\":true".len(),
                format!(",\"layer\":\"Profiles\",{stamp}"),
            )
        } else {
            (end, format!(",{stamp}"))
        };
        painted.insert_str(pos, &row);
    }
    let mut doc = Document::from_fm(painted.as_bytes()).unwrap();
    let original = doc.export_fm();
    for bad in [
        style(h, json!([0, 2]), "restore"),
        style(h, json!([2]), "hide"),
        style(h, json!([2, 2]), "restore"),
    ] {
        assert_eq!(run(&mut doc, "apply", bad)["ok"], false);
        assert_eq!(doc.export_fm(), original);
    }
    let change = style(h, json!([2, 11]), "restore");
    let preview = run(&mut doc, "preview", change.clone());
    assert_eq!(preview["ok"], true, "{preview}");
    assert_eq!(doc.export_fm(), original);
    let changed = run(&mut doc, "apply", change);
    assert_eq!(changed["ok"], true, "{changed}");
    assert_eq!(changed["events"].as_array().unwrap().len(), 1);
    let saved = doc.export_fm();
    let before: Value = serde_json::from_slice(&original).unwrap();
    let file: Value = serde_json::from_slice(&saved).unwrap();
    let scene = &file["scene"];
    assert_eq!(scene["groups"][0]["ext"]["formo.mesh.v1"], 11);
    let edges = &scene["protos"][0]["edges"];
    for (old, new) in [(11, 27), (12, 4)] {
        let mut edge = before["scene"]["protos"][0]["edges"][old].clone();
        edge.as_object_mut().unwrap().remove("soft");
        assert_eq!(edges[new], edge);
    }
    for key in ["material", "layer"] {
        assert_eq!(scene["groups"][0][key], before["scene"]["groups"][0][key]);
    }
    for key in ["a", "b"] {
        assert_eq!(
            scene["dimensions"][0][key],
            before["scene"]["dimensions"][0][key]
        );
    }
    let data = std::str::from_utf8(&saved).unwrap();
    let bad = data.replacen("\"formo.mesh.v1\":11", "\"formo.mesh.v1\":9", 1);
    assert!(Document::from_fm(bad.as_bytes()).is_err());
    assert_eq!(run(&mut doc, "undo", json!([]))["ok"], true);
    assert_eq!(doc.export_fm(), original);
    assert_eq!(run(&mut doc, "redo", json!([]))["ok"], true);
    assert_eq!(doc.export_fm(), saved);
    let mut doc = Document::from_fm(&saved).unwrap();
    let refs = run(
        &mut doc,
        "query",
        json!([{"op":"resolve_elements","target":target,"from":h,
        "elements":[{"kind":"vertex","index":2},{"kind":"edge","index":11},{"kind":"edge","index":1},{"kind":"face","index":2}]},
        {"op":"read_meshes","targets":[target]}]),
    );
    assert_eq!(refs["ok"], true, "{refs}");
    for (i, index) in [12, 27, 12, 2].into_iter().enumerate() {
        assert_eq!(refs["results"][0]["matches"][i]["targets"], json!([index]));
    }
    let current = &refs["results"][1]["instances"][0]["handle"];
    assert_eq!(
        run(&mut doc, "apply", style(h, json!([2]), "restore"))["ok"],
        false
    );
    assert_eq!(doc.export_fm(), saved);
    let reset = run(&mut doc, "apply", style(current, json!([24, 27]), "soften"));
    assert_eq!(reset["ok"], true, "{reset}");
    let restored = doc.export_fm();
    let file: Value = serde_json::from_slice(&restored).unwrap();
    assert_eq!(file["scene"]["groups"][0]["ext"]["formo.mesh.v1"], 9);
    assert_eq!(Document::from_fm(&restored).unwrap().export_fm(), restored);
}

#[test]
fn reject_invalid_profiles_and_disagreement_between_saved_source_and_edges() {
    let mut doc = Document::default();
    let empty = doc.export_fm();
    for (key, n) in [("sides", 2), ("sides", 513), ("radius", 0), ("radius", -1)] {
        let mut step = profile();
        step[key] = json!(n);
        let bad = run(&mut doc, "apply", json!([{"op":"box","size":[1,2,3]},step]));
        assert_eq!(bad["ok"], false, "{bad}");
        assert_eq!(doc.export_fm(), empty);
    }
    let mut far = profile();
    far["origin"] = json!([1000000001., 0, 0]);
    assert_eq!(run(&mut doc, "apply", json!([far]))["ok"], false);
    assert_eq!(doc.export_fm(), empty);
    assert_eq!(run(&mut doc, "apply", json!([profile()]))["ok"], true);
    let file: Value = serde_json::from_slice(&doc.export_fm()).unwrap();
    for ptr in [
        "/scene/groups/0/ext/formo.radial.v1/radius",
        "/scene/protos/0/edges/0/curve",
    ] {
        let mut bad = file.clone();
        *bad.pointer_mut(ptr).unwrap() = json!(1234);
        assert!(
            Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err(),
            "{ptr}"
        );
    }
}

#[test]
fn ordered_curves_survive_scaling_and_refuse_inconsistent_paths() {
    for (points, center, tags) in [
        (json!([[0, 0, 0], [1000, 0, 0]]), Value::Null, 1),
        (
            json!([
                [0, 0, 0],
                [1000, 0, 0],
                [1000, 800, 600],
                [0, 800, 600],
                [0, 0, 0]
            ]),
            Value::Null,
            4,
        ),
        (
            json!([[1000, 0, 0], [800, 0, 600], [0, 0, 1000]]),
            json!([0, 0, 0]),
            2,
        ),
    ] {
        let mut doc = Document::default();
        let create = json!({"op":"draw_curve","points":points,"center":center});
        let applied = run(&mut doc, "apply", json!([create]));
        assert_eq!(applied["ok"], true, "{applied}");
        let target = json!({"id":applied["events"][0]["changes"]["created"][0]});
        let initial = doc.export_fm();
        let mut reopened = Document::from_fm(&initial).unwrap();
        assert_eq!(initial, reopened.export_fm());
        let mut edits = vec![];
        if tags > 1 {
            edits.push(json!({"op":"extrude","target":target,"height":250}));
        }
        edits.push(json!({"op":"scale","target":target,"factors":[2,2,1],"anchor":[0.,0.,0.]}));
        let applied = run(&mut reopened, "apply", json!(edits));
        assert_eq!(applied["ok"], true, "{applied}");
        let saved = reopened.export_fm();
        assert_eq!(Document::from_fm(&saved).unwrap().export_fm(), saved);
        let mut file: Value = serde_json::from_slice(&saved).unwrap();
        let edges = file["scene"]["protos"][0]["edges"].as_array().unwrap();
        assert_eq!(
            edges.iter().filter(|e| e["curve"].is_number()).count(),
            if tags > 1 { tags * 2 } else { tags }
        );
        file["scene"]["groups"][0]["ext"]["formo.curve.v1"] = json!(tags + 1);
        assert!(Document::from_fm(&serde_json::to_vec(&file).unwrap()).is_err());
        run(&mut reopened, "undo", json!([]));
        assert_eq!(reopened.export_fm(), initial);
        run(&mut reopened, "redo", json!([]));
        assert_eq!(reopened.export_fm(), saved);
    }
    let mut doc = Document::default();
    let initial = doc.export_fm();
    for points in [
        json!([]),
        json!([[0, 0, 0], [0, 0, 0]]),
        json!([[0, 0, 0], [1, 0, 0], [0, 0, 0]]),
        json!([[0, 0, 0], [1, 0, 0], [1, 1, 1], [0, 1, 0], [0, 0, 0]]),
        json!([[0, 0, 0], [1, 1, 0], [1, 0, 0], [0, 1, 0], [0, 0, 0]]),
    ] {
        let bad = run(
            &mut doc,
            "apply",
            json!([profile(),{"op":"draw_curve","points":points}]),
        );
        assert_eq!(bad["ok"], false, "{bad}");
        assert_eq!(doc.export_fm(), initial);
    }
}

#[test]
fn grouping_curves_does_not_renumber_them_or_make_counterparts_share_an_id() {
    let mut doc = Document::default();
    let mut other = profile();
    other["as"] = json!("other");
    other["origin"] = json!([5000, 3000, 2000]);
    let created = run(
        &mut doc,
        "apply",
        json!([profile(),{"op":"draw_curve","points":[[0,0,0],[0,250,0],[250,500,0]]},other]),
    );
    assert_eq!(created["ok"], true, "{created}");
    let ids = &created["events"][0]["changes"]["created"];
    let before = doc.export_fm();
    let tags = |bytes: &[u8]| {
        let data: Value = serde_json::from_slice(bytes).unwrap();
        data["scene"]["protos"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|p| p["edges"][0]["curve"].as_u64())
            .collect::<Vec<_>>()
    };
    let original = tags(&before);
    assert_eq!(original.len(), 3);
    assert_ne!(original[0], original[1]);
    let grouped = run(
        &mut doc,
        "apply",
        json!([{"op":"group_objects","name":"Profile","ids":[ids[0],ids[1]]}]),
    );
    assert_eq!(grouped["ok"], true, "{grouped}");
    let file = doc.export_fm();
    assert_eq!(tags(&file), original);
    let mut reopened = Document::from_fm(&file).unwrap();
    let scene: Value = serde_json::from_slice(&file).unwrap();
    let group = &scene["scene"]["groups"][0]["uid"];
    let lifted = run(&mut reopened, "apply", json!([{"op":"ungroup","id":group}]));
    assert_eq!(lifted["ok"], true, "{lifted}");
    assert_eq!(tags(&reopened.export_fm()), original);
    assert_eq!(run(&mut doc, "undo", json!([]))["ok"], true);
    assert_eq!(doc.export_fm(), before);
    let reorder = run(
        &mut doc,
        "apply",
        json!([{"op":"group_objects","name":"Profile","ids":[ids[0],ids[2]]}]),
    );
    assert_eq!(reorder["error"]["code"], "protected_curve");
    assert_eq!(doc.export_fm(), before);
}
