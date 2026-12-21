// SPDX-License-Identifier: GPL-3.0-or-later
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

fn run(doc: &mut Document, action: &str, steps: Value) -> Value {
    let r =
        json!({"version":1,"base":doc.status().revision,"action":action,"unit":"mm","steps":steps});
    json!(doc.execute_json(Access::OWNER, &serde_json::to_vec(&r).unwrap()))
}

fn apply(doc: &mut Document, steps: Value) -> Value {
    let r = run(doc, "apply", steps);
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["events"].as_array().unwrap().len(), 1);
    r
}

fn round_trip(doc: &mut Document, before: &[u8]) -> Value {
    let saved = doc.export_fm();
    let opened = Document::from_fm(&saved).unwrap();
    assert_eq!(opened.export_fm(), saved);
    for (action, bytes) in [("undo", before), ("redo", &saved)] {
        let reply = run(doc, action, json!([]));
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(doc.export_fm(), bytes);
    }
    serde_json::from_slice::<Value>(&saved).unwrap()["scene"].take()
}

#[test]
fn copy_uses_the_staged_shape_and_paint_but_never_takes_an_anchor() {
    let mut doc = Document::default();
    let first = apply(
        &mut doc,
        json!([
            {"op":"box","as":"part","size":[300,300,3000],"name":"Post"},
            {"op":"add_dimension","target":{"ref":"part"},"binding":{"kind":"span","axis":"z"},"offset":[500,0,0]},
            {"op":"define_material","name":"A","rgb":[60,80,90]},
            {"op":"define_layer","name":"Walls"},
            {"op":"define_layer","name":"Details"},
            {"op":"activate_layer","name":"Details"}
        ]),
    );
    let id = &first["events"][0]["changes"]["created"][0];
    let t = json!({"id":id});
    let steps = json!([
        {"op":"duplicate","target":t,"as":"plain"},
        {"op":"assign_layer","target":t,"layer":"Walls"},
        {"op":"set_height","target":t,"height":3500},
        {"op":"paint","target":t,"material":"A"},
        {"op":"rotate","target":t,"axis":"z","degrees":90},
        {"op":"duplicate","target":t,"as":"copy","name":"Post two"},
        {"op":"set_height","target":t,"height":4000},
        {"op":"translate","target":{"ref":"copy"},"delta":[1000,0,0]},
        {"op":"measure","target":{"ref":"copy"}},
        {"op":"measure","target":{"ref":"plain"}}
    ]);
    let before = doc.export_fm();
    for action in ["validate", "preview"] {
        let r = run(&mut doc, action, steps.clone());
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["events"], json!([]));
        assert_eq!(doc.export_fm(), before);
    }
    let created = apply(&mut doc, steps);
    let results = &created["results"];
    assert_eq!(results[8]["geometry"]["bounds"][1][2], 3.5);
    assert_eq!(results[9]["geometry"]["bounds"][1][2], 3.);
    let scene = round_trip(&mut doc, &before);
    let groups = scene["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 3);
    assert_eq!(scene["protos"].as_array().unwrap().len(), 3);
    for (g, name, layer) in [
        (&groups[0], "Post", "Walls"),
        (&groups[1], "Post", "Details"),
        (&groups[2], "Post two", "Walls"),
    ] {
        assert_eq!(g["name"], name);
        assert_eq!(g["layer"], layer);
        assert_ne!(g["component"], true);
    }
    assert_eq!(groups[1]["material"], Value::Null);
    assert_eq!(groups[2]["material"]["mat"], "A");
    assert_eq!(groups[2]["xform"][12], 1.);
    assert_ne!(groups[2]["uid"], id.clone());
    assert_eq!(groups[2]["uid"], results[5]["object"]["id"]);
    let dims = run(
        &mut doc,
        "query",
        json!([{"op":"list_dimensions","limit":3}]),
    );
    let table = &dims["results"][0];
    assert_eq!(table["total"], 1);
    assert_eq!(table["items"][0]["paths"], json!([[id], [id]]));
    assert_eq!(table["items"][0]["length_m"], 4.);
}

#[test]
fn component_copy_follows_a_definition_handoff_in_the_same_batch() {
    let mut doc = Document::default();
    let made = apply(
        &mut doc,
        json!([
            {"op":"box","as":"a","size":[300,300,3200]},
            {"op":"make_component","target":{"ref":"a"}},
            {"op":"instance","target":{"ref":"a"},"origin":[2000,0,0]},
            {"op":"instance","target":{"ref":"a"},"origin":[4000,0,0]}
        ]),
    );
    let ids = &made["events"][0]["changes"]["created"];
    let before = doc.export_fm();
    let plan = json!([
        {"op":"make_unique","target":{"id":ids[0]}},
        {"op":"duplicate","target":{"id":ids[2]},"as":"copy"},
        {"op":"translate","target":{"ref":"copy"},"delta":[2000,0,0]},
        {"op":"set_component_height","target":{"ref":"copy"},"expected":3,"height":4100},
        {"op":"measure","target":{"id":ids[1]}},
        {"op":"measure","target":{"ref":"copy"}}
    ]);
    let mut bad = plan.clone();
    bad[3]["expected"] = json!(2);
    let fail = run(&mut doc, "apply", bad);
    assert_eq!(fail["ok"], false);
    assert_eq!(fail["error"]["step"], 3, "{fail}");
    assert_eq!(doc.export_fm(), before);
    let done = apply(&mut doc, plan);
    assert_eq!(done["results"][1]["object"]["prototype_id"], ids[1]);
    for i in [4, 5] {
        assert!(
            (done["results"][i]["geometry"]["bounds"][1][2]
                .as_f64()
                .unwrap()
                - 4.1)
                .abs()
                < 1e-6
        );
    }
    let scene = round_trip(&mut doc, &before);
    assert_eq!(scene["protos"].as_array().unwrap().len(), 2);
    let groups = scene["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 4);
    assert_ne!(groups[0]["proto"], groups[1]["proto"]);
    assert!(groups[1..]
        .iter()
        .all(|g| g["component"] == true && g["proto"] == groups[1]["proto"]));
}

#[test]
fn independent_graph_keeps_open_faces_edge_stamps_and_free_edges() {
    let mut doc = Document::default();
    let first = apply(
        &mut doc,
        json!([
            {"op":"define_layer","name":"Edges"},
            {"op":"define_material","name":"Ink","rgb":[10,70,160]},
            {"op":"build_mesh","mesh":{"points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0],[0,0,2000]],
              "edges":[[0,1],[1,2],[2,3],[3,0],[0,2],[0,4]],"faces":[[[0,1,2]],[[0,2,3]]]},
              "attributes":{"edges":[{"edge":5,"layer":"Edges","material":"Ink"}],
                             "faces":[{"face":0,"material":"Ink","hidden":true},{"face":1,"back_material":"Ink"}]}}
        ]),
    );
    let id = &first["events"][0]["changes"]["created"][0];
    let before = doc.export_fm();
    let step = json!({"op":"duplicate","target":{"id":id},"as":"copy"});
    let request = json!({"version":1,"action":"apply","steps":[step],"base":doc.status().revision});
    let denied = doc.execute_json(Access::READ, &serde_json::to_vec(&request).unwrap());
    assert_eq!(denied.error.unwrap().code, "permission");
    let rejected = run(
        &mut doc,
        "apply",
        json!([step,{"op":"duplicate","target":{"ref":"copy"},"as":"copy"}]),
    );
    assert_eq!(rejected["ok"], false);
    assert_eq!(doc.export_fm(), before);
    let added = apply(
        &mut doc,
        json!([step,{"op":"translate","target":{"ref":"copy"},"delta":[2000,0,0]}]),
    );
    let topics = added["events"][0]["changes"]["topics"].as_array().unwrap();
    for topic in ["layers", "materials", "geometry", "topology"] {
        assert!(topics.contains(&json!(topic)), "{topics:?}");
    }
    let scene = round_trip(&mut doc, &before);
    assert_eq!(scene["protos"].as_array().unwrap().len(), 2);
    assert_eq!(scene["protos"][0], scene["protos"][1]);
}

#[test]
fn copying_is_bounded_and_rejects_hidden_or_nested_roots_before_publication() {
    let mut doc = Document::default();
    let items = apply(
        &mut doc,
        json!([
            {"op":"cylinder","radius":2000,"height":1200,"segments":2048},
            {"op":"box","size":[100,100,500],"as":"hidden"},
            {"op":"edit_objects","targets":[{"ref":"hidden"}],"edit":{"op":"set_hidden","hidden":true}},
            {"op":"box","size":[300,300,1000],"as":"p"},
            {"op":"make_component","target":{"ref":"p"}},
            {"op":"place_assembly","name":"Frame","children":[{"op":"instance","target":{"ref":"p"}}]}
        ]),
    );
    let ids = &items["events"][0]["changes"]["created"];
    let before = doc.export_fm();
    let large = json!({"op":"duplicate","target":{"id":ids[0]}});
    for (steps, code) in [
        (Value::Array(vec![large.clone(); 32]), "limit"),
        (
            json!([large,{"op":"duplicate","target":{"id":ids[1]}}]),
            "locked",
        ),
        (
            json!([{"op":"duplicate","target":{"id":ids[3]}}]),
            "not_primitive",
        ),
    ] {
        let rejected = run(&mut doc, "apply", steps);
        assert_eq!(rejected["error"]["code"], code, "{rejected}");
        assert_eq!(doc.export_fm(), before);
    }
}
