// SPDX-License-Identifier: GPL-3.0-or-later
//! Named paints and layers survive native and workbench JSON snapshots.
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

fn run(doc: &mut Document, action: &str, steps: Value) {
    let request = json!({"version":1,"action":action,"unit":"mm",
        "base":doc.status().revision,"steps":steps});
    let reply = doc.execute_json(Access::OWNER, &serde_json::to_vec(&request).unwrap());
    assert!(reply.ok, "{:?}", reply.error);
}

fn decorated() -> Vec<u8> {
    let mut doc = Document::default();
    run(
        &mut doc,
        "apply",
        json!([
            {"op":"define_material","name":"A","rgb":[255,0,0]},
            {"op":"define_material","name":"B","rgb":[0,0,255]},
            {"op":"define_layer","name":"饰面"},
            {"op":"build_mesh","as":"panel",
             "mesh":{"points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0]],
                     "edges":[[0,1],[1,2],[2,3],[3,0],[0,2]],"faces":[[[0,1,2]],[[0,2,3]]]},
             "attributes":{
                 "edges":[{"edge":1,"layer":"饰面"},{"edge":3,"material":"A"},{"edge":4,"layer":"饰面","material":"B"}],
                 "faces":[{"face":0,"material":"A","layer":"饰面","back_material":"B","hidden":true},
                          {"face":1,"material":"B","double_sided":true}]}},
            {"op":"make_component","target":{"ref":"panel"}},
            {"op":"instance","target":{"ref":"panel"},"origin":[2000,0,0]},
            {"op":"set_material_color","name":"A","rgb":[0,255,0]}
        ]),
    );
    doc.export_fm()
}

#[test]
fn stamps_follow_the_palette_through_sharing_fork_and_history() {
    let original = decorated();
    let mut doc = Document::from_fm(&original).unwrap();
    assert_eq!(doc.export_fm(), original);
    let file: Value = serde_json::from_slice(&original).unwrap();
    let protos = file["scene"]["protos"].as_array().unwrap();
    assert_eq!(protos.len(), 1);
    let edges = &protos[0]["edges"];
    let faces = &protos[0]["faces"];
    assert!(edges[0].get("layer").is_none());
    assert_eq!(edges[1]["layer"], "饰面");
    assert_eq!(edges[3]["material"], json!({"mat":"A","color":[0.,1.,0.]}));
    assert_eq!(edges[4]["layer"], "饰面");
    assert_eq!(faces[0]["layer"], "饰面");
    assert_eq!(faces[0]["hidden"], true);
    assert_eq!(faces[0]["color"], edges[3]["material"]["color"]);
    assert_eq!(faces[0]["back"], json!({"mat":"B","color":[0.,0.,1.]}));
    assert_eq!(faces[1]["back"], true);
    let first = &file["scene"]["groups"][0]["uid"];
    run(
        &mut doc,
        "apply",
        json!([
            {"op":"make_unique","target":{"id":first}},
            {"op":"set_material_color","name":"B","rgb":[255,255,0]}
        ]),
    );
    let changed = doc.export_fm();
    let updated: Value = serde_json::from_slice(&changed).unwrap();
    let protos = updated["scene"]["protos"].as_array().unwrap();
    assert_eq!(protos.len(), 2);
    assert_eq!(protos[0], protos[1]);
    let yellow = json!({"mat":"B","color":[1.,1.,0.]});
    assert_eq!(protos[0]["edges"][4]["material"], yellow);
    assert_eq!(protos[0]["faces"][0]["back"], yellow);
    assert_eq!(Document::from_fm(&changed).unwrap().export_fm(), changed);
    run(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), original);
    run(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), changed);
}

#[test]
fn workbench_reordering_preserves_stamps_but_invalid_metadata_is_rejected() {
    let original = decorated();
    let mut file: Value = serde_json::from_slice(&original).unwrap();
    // Reformatting alone is not permitted on a strict native snapshot.
    assert!(Document::from_fm(&serde_json::to_vec_pretty(&file).unwrap()).is_err());
    file["app_version"] = json!("0.6.3.2");
    file["scene"]["dimension_style"] = json!({"decimals":2,"units":"m","font_size":9,
        "color":[45,55,75],"norma":"iso","base_step_mm":8.0,"ends":"tick","show_unit":true});
    for plain in [false, true] {
        if plain {
            file["layout"] = json!("plain-json");
        }
        let doc = Document::from_fm(&serde_json::to_vec_pretty(&file).unwrap()).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&doc.export_fm()).unwrap(),
            file
        );
    }
    for (path, bad) in [
        ("/edges/1/layer", json!("Layer 0")),
        ("/edges/4/layer", json!("unknown")),
        ("/edges/3/material/mat", json!("unknown")),
        ("/edges/3/material/color", json!([0., 0., 0.])),
        ("/faces/0/back/color", json!([0., 0., 0.])),
        ("/faces/0/layer", json!("Layer 0")),
        ("/faces/0/mat", json!("unknown")),
        ("/faces/1/back", json!(false)),
        (
            "/faces/1/back",
            json!({"mat":"A","color":[0.,1.,0.],"texture":{"path":"a.png"}}),
        ),
    ] {
        let mut corrupt = file.clone();
        *corrupt["scene"]["protos"][0].pointer_mut(path).unwrap() = bad;
        let failure = Document::from_fm(&serde_json::to_vec(&corrupt).unwrap())
            .err()
            .unwrap();
        assert_eq!(failure.code, "unsupported_document", "{path}");
    }
}
