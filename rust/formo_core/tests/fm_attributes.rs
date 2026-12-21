// SPDX-License-Identifier: GPL-3.0-or-later
//! Named paints and layers survive native and workbench JSON snapshots.
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

fn run(doc: &mut Document, action: &str, steps: Value) -> formo_api::Reply {
    let request = json!({"version":1,"action":action,"unit":"mm",
        "base":doc.status().revision,"steps":steps});
    let reply = doc.execute_json(Access::OWNER, &serde_json::to_vec(&request).unwrap());
    assert!(reply.ok, "{:?}", reply.error);
    reply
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

fn mark_workbench(file: &mut Value) {
    file["app_version"] = json!("0.6.3.2");
    file["scene"]["dimension_style"] = json!({"decimals":2,"units":"m","font_size":9,
        "color":[45,55,75],"norma":"iso","base_step_mm":8.0,"ends":"tick","show_unit":true});
}

#[test]
fn workbench_reordering_preserves_stamps_but_invalid_metadata_is_rejected() {
    let original = decorated();
    let mut file: Value = serde_json::from_slice(&original).unwrap();
    // Reformatting alone is not permitted on a strict native snapshot.
    assert!(Document::from_fm(&serde_json::to_vec_pretty(&file).unwrap()).is_err());
    mark_workbench(&mut file);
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

fn source_with_colors(a: [f64; 3], b: [f64; 3]) -> Value {
    let mut file: Value = serde_json::from_slice(&decorated()).unwrap();
    mark_workbench(&mut file);
    set_colors(&mut file["scene"], a, b);
    file
}

fn set_colors(scene: &mut Value, a: [f64; 3], b: [f64; 3]) {
    scene["materials"][0]["color"] = json!(a);
    scene["materials"][1]["color"] = json!(b);
    scene["groups"][1]["material"] = json!({"mat":"A","color":a});
    let mesh = &mut scene["protos"][0];
    mesh["edges"][3]["material"]["color"] = json!(a);
    mesh["faces"][0]["color"] = json!(a);
    mesh["edges"][4]["material"]["color"] = json!(b);
    mesh["faces"][0]["back"]["color"] = json!(b);
    mesh["faces"][1]["color"] = json!(b);
}

#[test]
fn precise_paints_preserve_groups_edges_and_both_face_sides_through_history() {
    let a = [0.3, 0.5, 0.7];
    let b = [0.5 / 255., 126.5 / 255., 253.5 / 255.];
    let file = source_with_colors(a, b);
    let mut doc = Document::from_fm(&serde_json::to_vec(&file).unwrap()).unwrap();
    let initial = doc.export_fm();
    assert_eq!(serde_json::from_slice::<Value>(&initial).unwrap(), file);
    // Eight-bit queries use ties to even. A net no-op must keep the original channels.
    let change = json!([
        {"op":"set_material_color","name":"A","rgb":[76,128,178]},
        {"op":"set_material_color","name":"B","rgb":[80,90,100]},
        {"op":"set_material_color","name":"B","rgb":[0,126,254]}
    ]);
    let applied = run(&mut doc, "apply", change);
    assert_eq!(applied.events.len(), 1);
    assert!(applied.events[0].changes.materials_updated.is_empty());
    assert_eq!(doc.export_fm(), initial);
    let next = json!([
        {"op":"set_material_color","name":"B","rgb":[1,2,3]},
        {"op":"set_material_color","name":"A","rgb":[100,200,30]}
    ]);
    run(&mut doc, "preview", next.clone());
    assert_eq!(doc.export_fm(), initial);
    run(&mut doc, "apply", next);
    let updated = doc.export_fm();
    let mut expected = file;
    set_colors(
        &mut expected["scene"],
        [100. / 255., 200. / 255., 30. / 255.],
        [1. / 255., 2. / 255., 3. / 255.],
    );
    assert_eq!(serde_json::from_slice::<Value>(&updated).unwrap(), expected);
    assert_eq!(Document::from_fm(&updated).unwrap().export_fm(), updated);
    for _ in 0..3 {
        run(&mut doc, "undo", json!([]));
        assert_eq!(doc.export_fm(), initial);
        run(&mut doc, "redo", json!([]));
        assert_eq!(doc.export_fm(), updated);
    }
}

#[test]
fn independent_paints_with_the_same_chip_survive_a_failed_display_check() {
    use formo_core::model::display::DrawingLimits;
    let b = [0.310001, 0.5, 0.7];
    let mut file = source_with_colors([0.31, 0.5, 0.7], b);
    let mut doc = Document::from_fm(&serde_json::to_vec(&file).unwrap()).unwrap();
    doc.bind_drawing(DrawingLimits {
        placements: 2,
        triangles: 48,
        edges: 48,
    })
    .unwrap();
    let initial = doc.export_fm();
    let paint = json!({"op":"set_material_color","name":"A","rgb":[225,32,67]});
    run(&mut doc, "apply", json!([paint]));
    let updated = doc.export_fm();
    set_colors(&mut file["scene"], [225. / 255., 32. / 255., 67. / 255.], b);
    assert_eq!(serde_json::from_slice::<Value>(&updated).unwrap(), file);
    run(&mut doc, "undo", json!([]));
    let (before, state) = (doc.status(), doc.history_state());
    // The third placement fails admission after the palette swap.
    let request = json!({"version":1,"action":"apply","unit":"mm","base":before.revision,
        "steps":[paint,{"op":"box","size":[1000,2000,3000]}]});
    let fail = doc.execute_json(Access::OWNER, &serde_json::to_vec(&request).unwrap());
    assert!(!fail.ok && fail.events.is_empty() && fail.results.is_empty());
    assert_eq!(fail.error.unwrap().code, "display_limit");
    assert_eq!(
        (doc.status(), doc.history_state(), doc.export_fm()),
        (before, state, initial)
    );
    run(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), updated);
}

#[test]
fn invalid_channels_and_inconsistent_stamps_are_not_rounded_into_agreement() {
    for invalid in [-0.000001, 1.000001] {
        let file = source_with_colors([invalid, 0., 0.], [0., 1., 0.]);
        assert!(Document::from_fm(&serde_json::to_vec(&file).unwrap()).is_err());
    }
    for path in [
        "/groups/1/material/color/0",
        "/protos/0/edges/3/material/color/0",
        "/protos/0/faces/0/color/0",
        "/protos/0/faces/0/back/color/0",
    ] {
        let mut file = source_with_colors([0.31, 0.5, 0.7], [0.31, 0.4, 0.6]);
        *file["scene"].pointer_mut(path).unwrap() = json!(0.310001);
        assert!(
            Document::from_fm(&serde_json::to_vec(&file).unwrap()).is_err(),
            "{path}"
        );
    }
}

#[test]
fn imported_box_keeps_element_names_on_a_private_height_change() {
    let mut make = Document::default();
    run(
        &mut make,
        "apply",
        json!([
            {"op":"define_material","name":"红砖","rgb":[255,0,0]},
            {"op":"define_layer","name":"砌体"},
            {"op":"box","size":[1200,400,3200],"as":"column"},
            {"op":"make_component","target":{"ref":"column"}},
            {"op":"instance","target":{"ref":"column"},"origin":[5000,0,0]}
        ]),
    );
    let mut file: Value = serde_json::from_slice(&make.export_fm()).unwrap();
    mark_workbench(&mut file);
    let source = &mut file["scene"]["protos"][0];
    let paint = json!({"mat":"红砖","color":[1.,0.,0.]});
    source["edges"][0]["material"] = paint.clone();
    source["edges"][1]["layer"] = json!("砌体");
    source["faces"][3]["back"] = paint;
    let mut doc = Document::from_fm(&serde_json::to_vec(&file).unwrap()).unwrap();
    let original = doc.export_fm();
    let groups = &file["scene"]["groups"];
    let second = json!({"id":groups[1]["uid"]});
    let private = json!({"op":"make_unique","target":second});
    let resize = json!({"op":"set_component_height","target":second,"expected":1,"height":3600});
    // The separated placement must still honor layers used only by its source.
    let request = json!({"version":1,"action":"apply","unit":"mm","base":doc.status().revision,
        "steps":[private,{"op":"set_layer_state","name":"砌体","locked":true},resize]});
    let blocked = doc.execute_json(Access::OWNER, &serde_json::to_vec(&request).unwrap());
    assert_eq!(blocked.error.unwrap().code, "layer");
    assert_eq!(doc.export_fm(), original);
    let changed = run(&mut doc, "apply", json!([private, resize]));
    assert_eq!(changed.events.len(), 1);
    let updated = doc.export_fm();
    let result: Value = serde_json::from_slice(&updated).unwrap();
    let protos = &result["scene"]["protos"];
    assert_eq!(protos[0], file["scene"]["protos"][0]);
    assert_ne!(protos[0]["edges"][0]["a"][2], protos[1]["edges"][0]["a"][2]);
    for attr in ["/edges/0/material", "/edges/1/layer", "/faces/3/back"] {
        assert_eq!(protos[0].pointer(attr), protos[1].pointer(attr));
    }
    assert_eq!(Document::from_fm(&updated).unwrap().export_fm(), updated);
    run(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), original);
    run(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), updated);

    // A known shape and a valid paint do not authorize coercing other metadata.
    for (pointer, key, value) in [
        (
            "/edges/0/material",
            "texture",
            json!({"path":"unknown.png"}),
        ),
        ("/edges/1", "layer", json!("not declared")),
        ("/faces/3/back", "color", json!([0.999, 0., 0.])),
        ("/faces/2", "uv", json!([0, 0])),
        ("/edges/0", "soft", json!(true)),
    ] {
        let mut bad = file.clone();
        bad["scene"]["protos"][0].pointer_mut(pointer).unwrap()[key] = value;
        assert!(
            Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err(),
            "{pointer} {key}"
        );
    }
}

#[test]
fn painted_profile_transfers_sides_by_cap_orientation_and_edges_by_vertex_pair() {
    for profile in [
        json!({"op":"rectangle","size":[3000,1000]}),
        json!({"op":"polygon","vertices":[[0,0],[3000,0],[3000,1000],[0,1000]],
               "holes":[[[500,200],[500,400],[700,400],[700,200]]]}),
    ] {
        let mut build = Document::default();
        run(
            &mut build,
            "apply",
            json!([
                {"op":"define_material","name":"红砖","rgb":[255,0,0]},
                {"op":"define_material","name":"青石","rgb":[0,255,0]},
                {"op":"define_layer","name":"内饰"}, profile
            ]),
        );
        let mut file: Value = serde_json::from_slice(&build.export_fm()).unwrap();
        // Editing a Value reorders the holes key ahead of vertices.
        if profile["holes"].is_array() {
            mark_workbench(&mut file);
        }
        let id = file["scene"]["groups"][0]["uid"].clone();
        let graph = &mut file["scene"]["protos"][0];
        let red = json!({"mat":"红砖","color":[1.,0.,0.]});
        let green = json!({"mat":"青石","color":[0.,1.,0.]});
        let edge = graph["edges"].as_array_mut().unwrap().last_mut().unwrap();
        edge["material"] = red.clone();
        edge["layer"] = json!("内饰");
        let edge = edge.clone();
        let face = &mut graph["faces"][0];
        face["mat"] = red["mat"].clone();
        face["color"] = red["color"].clone();
        face["back"] = green.clone();
        face["layer"] = json!("内饰");
        face["hidden"] = json!(true);
        let mut doc = Document::from_fm(&serde_json::to_vec(&file).unwrap()).unwrap();
        let original = doc.export_fm();
        let steps = json!([{"op":"extrude","target":{"id":id},"height":250}]);
        run(&mut doc, "preview", steps.clone());
        assert_eq!(doc.export_fm(), original);
        run(&mut doc, "apply", steps);
        let raised = doc.export_fm();
        let after: Value = serde_json::from_slice(&raised).unwrap();
        let graph = &after["scene"]["protos"][0];
        let mut painted = graph["edges"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e.get("material").is_some());
        let stamped = painted.next().unwrap();
        assert!(painted.next().is_none());
        assert_eq!(stamped["layer"], edge["layer"]);
        assert_eq!(stamped["material"], red);
        assert!([&edge["a"], &edge["b"]].contains(&&stamped["a"]));
        assert!([&edge["a"], &edge["b"]].contains(&&stamped["b"]));
        for f in graph["faces"].as_array().unwrap() {
            let vs = f["vertices"].as_array().unwrap();
            let cap = vs.iter().all(|v| v[2] == vs[0][2]);
            if cap {
                let bottom = vs[0][2] == 0.;
                assert_eq!(f["hidden"], true);
                assert_eq!(f["layer"], "内饰");
                assert_eq!(f["mat"], if bottom { "青石" } else { "红砖" });
                assert_eq!(&f["back"], if bottom { &red } else { &green });
            } else {
                assert_eq!(f["mat"], "红砖");
                assert!(["back", "layer", "hidden"]
                    .iter()
                    .all(|k| f.get(*k).is_none()));
            }
        }
        assert_eq!(Document::from_fm(&raised).unwrap().export_fm(), raised);
        run(&mut doc, "undo", json!([]));
        assert_eq!(doc.export_fm(), original);
        run(&mut doc, "redo", json!([]));
        assert_eq!(doc.export_fm(), raised);
    }
}
