// SPDX-License-Identifier: GPL-3.0-or-later
use formo_api::Reply;
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

fn run(d: &mut Document, action: &str, steps: Value) -> Reply {
    let request = json!({"version":1,"action":action,"base":d.status().revision,"steps":steps});
    d.execute_json(Access::OWNER, &serde_json::to_vec(&request).unwrap())
}
fn ok(d: &mut Document, action: &str, steps: Value) -> Value {
    let result = run(d, action, steps);
    assert!(result.ok, "{:?}", result.error);
    assert_eq!(
        result.events.len(),
        usize::from(!matches!(action, "query" | "preview"))
    );
    json!(result)
}
fn scene(d: &Document) -> Value {
    serde_json::from_slice::<Value>(&d.export_fm()).unwrap()["scene"].take()
}
fn edit(d: &mut Document, id: &Value, hidden: bool) -> Value {
    let t = json!({"id":id});
    let read = ok(d, "query", json!([{"op":"read_meshes","targets":[t]}]));
    json!({"op":"edit_topology","target":t,"expected":read["results"][0]["instances"][0]["handle"],
        "edit":{"kind":"set_hidden","elements":[{"kind":"edge","index":4},{"kind":"face","index":0}],"hidden":hidden}})
}
fn panel(d: &mut Document) -> Value {
    let result = ok(
        d,
        "apply",
        json!([
            {"op":"define_material","name":"A","rgb":[255,0,0]},
            {"op":"define_material","name":"B","rgb":[0,0,255]},
            {"op":"define_layer","name":"Stone"},
            {"op":"build_mesh","as":"p","mesh":{
             "points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0]],"edges":[[0,1],[1,2],[2,3],[3,0],[0,2]],
             "faces":[[[0,1,2]],[[0,2,3]]],"soft":[4]},
             "attributes":{"edges":[{"edge":4,"material":"B","layer":"Stone"}],
                           "faces":[{"face":0,"material":"A","back_material":"B","layer":"Stone"}]}},
            {"op":"add_dimension","target":{"ref":"p"},"binding":{"kind":"span","axis":"x"},"offset":[0,100,0]}
        ]),
    );
    result["events"][0]["changes"]["created"][0].clone()
}
#[test]
fn edge_and_face_visibility_preserve_softness_references_paint_and_layers() {
    let mut d = Document::default();
    let id = panel(&mut d);
    let before = d.export_fm();
    let original = scene(&d);
    let hide = edit(&mut d, &id, true);
    ok(&mut d, "preview", json!([hide]));
    assert_eq!(before, d.export_fm());
    ok(&mut d, "apply", json!([hide]));
    let after = d.export_fm();
    let mut f = scene(&d);
    for (kind, index) in [("edges", 4), ("faces", 0)] {
        assert_eq!(
            f["protos"][0][kind][index]
                .as_object_mut()
                .unwrap()
                .remove("hidden"),
            Some(json!(true))
        );
    }
    for key in ["protos", "dimensions", "materials", "layers"] {
        assert_eq!(f[key], original[key], "{key}");
    }
    assert_eq!(
        d.hidden_selection(&[], true).unwrap().elements[id.as_str().unwrap()].len(),
        2
    );
    ok(&mut d, "undo", json!([]));
    assert_eq!(before, d.export_fm());
    ok(&mut d, "redo", json!([]));
    assert_eq!(after, d.export_fm());
    let mut d = Document::from_fm(&after).unwrap();
    assert!(d.hidden_selection(&[], true).unwrap().is_empty());
    assert_eq!(
        d.hidden_selection(&[], false).unwrap().elements[id.as_str().unwrap()].len(),
        2
    );
    let show = edit(&mut d, &id, false);
    assert!(!run(&mut d, "apply", json!([hide])).ok);
    assert_eq!(after, d.export_fm());
    ok(&mut d, "apply", json!([show]));
    let restored = scene(&d);
    for key in ["protos", "dimensions", "materials", "layers"] {
        assert_eq!(restored[key], original[key]);
    }
    assert!(Document::from_fm(&d.export_fm()).is_ok());
}

#[test]
fn stale_repeated_and_locked_targets_refuse_the_entire_visibility_change() {
    let mut d = Document::default();
    let id = panel(&mut d);
    let hide = edit(&mut d, &id, true);
    let mut missing = hide.clone();
    missing.as_object_mut().unwrap().remove("expected");
    let unbound = run(&mut d, "apply", json!([missing]));
    assert!(!unbound.ok && unbound.events.is_empty());
    for item in [
        json!({"kind":"edge","index":4}),
        json!({"kind":"face","index":0}),
        json!({"kind":"vertex","index":1}),
        json!({"kind":"face","index":2}),
    ] {
        let mut bad = hide.clone();
        bad["edit"]["elements"].as_array_mut().unwrap().push(item);
        let before = d.export_fm();
        let r = run(
            &mut d,
            "apply",
            json!([{"op":"define_layer","name":"Temp"},bad]),
        );
        assert!(!r.ok && r.events.is_empty());
        assert_eq!(before, d.export_fm());
    }
    ok(
        &mut d,
        "apply",
        json!([{"op":"set_layer_state","name":"Stone","locked":true}]),
    );
    let locked = d.export_fm();
    let r = run(&mut d, "apply", json!([hide]));
    assert!(!r.ok && r.events.is_empty(), "{r:?}");
    assert_eq!(locked, d.export_fm());
}
