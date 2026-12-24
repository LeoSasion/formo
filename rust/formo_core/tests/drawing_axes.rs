// SPDX-License-Identifier: GPL-3.0-or-later
//! Drawing axes belong to the editable context, independent of mesh storage.
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

fn run(d: &mut Document, mode: &str, steps: Value) -> formo_api::Reply {
    let request =
        json!({"version":1,"unit":"mm","action":mode,"base":d.status().revision,"steps":steps});
    d.execute_json(Access::OWNER, &serde_json::to_vec(&request).unwrap())
}
fn ok(d: &mut Document, mode: &str, steps: Value) -> Value {
    let reply = run(d, mode, steps);
    assert!(reply.ok, "{:?}", reply.error);
    json!(reply)
}
fn rejected(d: &mut Document, rows: Value, code: &str) {
    let bytes = d.export_fm();
    let status = d.status();
    let r = run(d, "apply", rows);
    assert!(!r.ok && r.events.is_empty() && r.results.is_empty());
    assert_eq!(r.error.unwrap().code, code);
    assert_eq!(status, d.status());
    assert_eq!(bytes, d.export_fm());
}
fn scene(d: &Document) -> Value {
    serde_json::from_slice::<Value>(&d.export_fm()).unwrap()["scene"].clone()
}
fn change(id: &Value) -> Value {
    json!({"op":"change_axes","target":{"id":id},"origin":[1000,500,0],"red":[1000,1000,0],"green":[0,1500,0]})
}

#[test]
fn group_axes_keep_placement_geometry_and_dimension_paths() {
    let mut d = Document::default();
    let made = ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","as":"floor","size":[2000,1000]},
            {"op":"add_dimension","target":{"ref":"floor"},"binding":{"kind":"span","axis":"x"},"offset":[0,100,0]}
        ]),
    );
    let ids = &made["events"][0]["changes"]["created"];
    let group = ok(
        &mut d,
        "apply",
        json!([{"op":"group_objects","ids":ids,"name":"Studio"}]),
    );
    let root = &group["events"][0]["changes"]["created"][0];
    let before = d.export_fm();
    let original = scene(&d);
    let mut step = change(root);
    step["green"] = json!([1000, 1500, 0]);
    rejected(&mut d, json!([step]), "plane");
    let steps = json!([change(root)]);
    ok(&mut d, "preview", steps.clone());
    assert_eq!(d.export_fm(), before);
    let applied = run(&mut d, "apply", steps);
    assert!(applied.ok, "{:?}", applied.error);
    assert_eq!(applied.events.len(), 1);
    assert_eq!(json!(applied.events[0].changes.updated), json!([root]));
    let mut changed = scene(&d);
    let axes = changed["groups"][0]
        .as_object_mut()
        .unwrap()
        .remove("axes")
        .unwrap();
    assert_eq!(
        axes,
        json!([0., 1., 0., 0., -1., 0., 0., 0., 0., 0., 1., 0., 1., 0.5, 0., 1.])
    );
    assert_eq!(original, changed);
    let after = d.export_fm();
    let mut bad: Value = serde_json::from_slice(&after).unwrap();
    bad["scene"]["groups"][0]["axes"][0] = json!(1.);
    assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
    ok(&mut d, "undo", json!([]));
    assert_eq!(d.export_fm(), before);
    ok(&mut d, "redo", json!([]));
    assert_eq!(d.export_fm(), after);
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
}

#[test]
fn axes_require_all_peers_and_survive_duplicate_grid_and_nested_placement() {
    let mut d = Document::default();
    let setup = ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","as":"panel","size":[2000,1000]},
            {"op":"make_component","target":{"ref":"panel"}},
            {"op":"instance","target":{"ref":"panel"},"origin":[10000,0,0],"as":"other"},
            {"op":"edit_objects","targets":[{"ref":"other"}],"edit":{"op":"set_hidden","hidden":true}}
        ]),
    );
    let ids = &setup["events"][0]["changes"]["created"];
    let mut step = change(&ids[0]);
    step["instances"] = json!(2);
    step["red"] = json!([1325.2, 1000, -52.1]);
    step["green"] = json!([2000, 1000, 900]);
    rejected(&mut d, json!([step]), "locked");
    let target = json!({"id":ids[0]});
    ok(
        &mut d,
        "apply",
        json!([{"op":"edit_objects","targets":[{"id":ids[1]}],"edit":{"op":"set_hidden","hidden":false}}]),
    );
    ok(
        &mut d,
        "apply",
        json!([step,
            {"op":"duplicate","target":target},
            {"op":"place_instances","target":target,"grid":{"counts":[2,1,1],"spacing":[2000,0,0]}},
            {"op":"place_assembly","name":"Wing","children":[
               {"op":"place_instances","target":target,"grid":{"counts":[3,1,1],"spacing":[3000,0,0]}}
            ]}
        ]),
    );
    let s = scene(&d);
    let axes = &s["groups"][0]["axes"];
    assert!(axes.is_array());
    for row in &s["groups"].as_array().unwrap()[..5] {
        assert_eq!(&row["axes"], axes);
    }
    let nested = s["groups"][5]["children"].as_array().unwrap();
    assert_eq!(nested.len(), 3);
    for row in nested {
        assert_eq!(&row["axes"], axes);
    }
    let mut opened = Document::from_fm(&d.export_fm()).unwrap();
    assert_eq!(opened.export_fm(), d.export_fm());
    step["instances"] = json!(5);
    step["red"] = json!([0, 1000, 900]);
    rejected(&mut opened, json!([step]), "definition_conflict");
}

#[test]
fn axes_on_a_rotated_instance_update_every_peer_without_moving_any_mesh() {
    let mut d = Document::default();
    let setup = ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","as":"panel","size":[2000,1000]},
            {"op":"make_component","target":{"ref":"panel"}},
            {"op":"instance","target":{"ref":"panel"},"origin":[10000,0,0],"as":"other"},
            {"op":"rotate","target":{"ref":"other"},"axis":"z","degrees":90.}
        ]),
    );
    let ids = &setup["events"][0]["changes"]["created"];
    let mut step = change(&ids[1]);
    step["origin"] = json!([10000, 1000, 0]);
    step["red"] = json!([9000, 1000, 0]);
    step["green"] = json!([10000, 0, 0]);
    rejected(&mut d, json!([step]), "definition_conflict");
    step["instances"] = json!(1);
    let r = run(&mut d, "apply", json!([step]));
    assert!(!r.ok && r.events.is_empty());
    let before = scene(&d);
    step["instances"] = json!(2);
    let r = run(&mut d, "apply", json!([step]));
    assert!(r.ok, "{:?}", r.error);
    assert_eq!(r.events.len(), 1);
    let changes = &r.events[0].changes;
    assert_eq!(json!(changes.updated), *ids);
    assert!(changes.definitions[0].placement && !changes.definitions[0].geometry);
    let mut after = scene(&d);
    let axes = after["groups"][0]["axes"].clone();
    assert_eq!(
        axes,
        json!([0., 1., 0., 0., -1., 0., 0., 0., 0., 0., 1., 0., 1., 0., 0., 1.])
    );
    for row in after["groups"].as_array_mut().unwrap() {
        assert_eq!(row.as_object_mut().unwrap().remove("axes").unwrap(), axes);
    }
    assert_eq!(after, before);
    let mut opened = Document::from_fm(&d.export_fm()).unwrap();
    ok(
        &mut opened,
        "apply",
        json!([{"op":"instance","target":{"id":ids[1]},"origin":[20000,0,0]}]),
    );
    assert_eq!(scene(&opened)["groups"][2]["axes"], axes);
    let mut bad: Value = serde_json::from_slice(&opened.export_fm()).unwrap();
    bad["scene"]["groups"][1]["axes"][12] = json!(2.);
    assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
}
