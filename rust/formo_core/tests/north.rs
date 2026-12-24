// SPDX-License-Identifier: GPL-3.0-or-later
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

fn run(doc: &mut Document, access: Access, action: &str, steps: Value) -> Value {
    let request = json!({
        "version":1,"base":doc.status().revision,"unit":"mm","action":action,"steps":steps
    });
    json!(doc.execute_json(access, &serde_json::to_vec(&request).unwrap()))
}

#[test]
fn north_is_one_reversible_scene_edit_and_cannot_discard_location() {
    let mut doc = Document::from_fm(include_bytes!("../../../examples/model/measured.fm")).unwrap();
    let before = doc.export_fm();
    let read = json!({"op":"get_north"});
    let steps = json!([{"op":"set_north","degrees":-180},read,
                       {"op":"set_north","degrees":350.12345612},read]);
    let denied = Access {
        resources: false,
        ..Access::OWNER
    };
    let r = run(&mut doc, denied, "apply", steps.clone());
    assert_eq!(r["error"]["code"], "permission");
    let dry = run(&mut doc, Access::OWNER, "preview", steps.clone());
    assert_eq!(dry["results"][1]["degrees"], 180.0, "{dry}");
    assert_eq!(dry["results"][3]["degrees"], -9.876544);
    let failed = run(
        &mut doc,
        Access::OWNER,
        "apply",
        json!([
            steps[0], {"op":"activate_layer","name":"missing"}
        ]),
    );
    assert_eq!(failed["ok"], false);
    assert_eq!(doc.export_fm(), before);
    let applied = run(&mut doc, Access::OWNER, "apply", steps);
    let changes = &applied["events"][0]["changes"];
    assert_eq!(changes["topics"], json!(["document_data"]), "{applied}");
    assert_eq!(
        changes["north_deg"],
        json!({"before":0.0,"after":-9.876544})
    );
    let after = doc.export_fm();
    let mut reopened = Document::from_fm(&after).unwrap();
    assert_eq!(reopened.export_fm(), after);
    let query = run(&mut reopened, Access::READ, "query", json!([read]));
    assert_eq!(query["results"][0]["degrees"], -9.876544);
    let undo = run(&mut doc, Access::OWNER, "undo", json!([]));
    assert_eq!(
        undo["events"][0]["changes"]["north_deg"]["before"],
        -9.876544
    );
    assert_eq!(doc.export_fm(), before);
    run(&mut doc, Access::OWNER, "redo", json!([]));
    assert_eq!(doc.export_fm(), after);
    let mut other: Value = serde_json::from_slice(&after).unwrap();
    other["scene"]["location"] = json!({"lat":1,"lon":2});
    assert!(Document::from_fm(&serde_json::to_vec(&other).unwrap()).is_err());
}

#[test]
fn guide_moves_read_the_staged_row_and_reject_stale_or_locked_rows() {
    let mut doc = Document::default();
    let make = json!([{"op":"define_layer","name":"Grid"},{"op":"activate_layer","name":"Grid"},
      {"op":"add_guide","point":[1000,0,0],"origin":[0,0,0]},
      {"op":"activate_layer","name":"Layer 0"}]);
    let init = run(&mut doc, Access::OWNER, "apply", make);
    assert_eq!(init["ok"], true, "{init}");
    let before = doc.export_fm();
    let rev = doc.status().revision;
    let mv = json!({"op":"translate_guide","index":0,"delta":[0,250,0]});
    let steps = json!([mv,{"op":"translate_guide","index":0,"copy":true,"delta":[500,0,0]},
        {"op":"translate_guide","index":1,"delta":[0,-250,0]},
        {"op":"list_guides","limit":2}]);
    let reject = run(
        &mut doc,
        Access::OWNER,
        "apply",
        json!([mv,{"op":"translate_guide","index":7,"delta":[0,500,0]}]),
    );
    assert_eq!(reject["ok"], false);
    assert_eq!(doc.export_fm(), before);
    let denied = run(&mut doc, Access::READ, "apply", steps.clone());
    assert_eq!(denied["ok"], false);
    for mode in ["preview", "apply"] {
        assert_eq!(doc.export_fm(), before);
        let r = run(&mut doc, Access::OWNER, mode, steps.clone());
        assert_eq!(r["ok"], true, "{r}");
        let rows = &r["results"][3]["items"];
        assert_eq!(rows[0]["origin"], json!([0., 0.25, 0.]));
        assert_eq!(rows[1]["point"], json!([1.5, 0., 0.]));
        assert_eq!(rows[1]["layer"], "Grid");
        if mode == "apply" {
            assert_eq!(r["events"][0]["changes"]["guides_changed"], true);
        }
    }
    let after = doc.export_fm();
    let stale = json!({"version":1,"unit":"mm","base":rev,"action":"apply","steps":[mv]});
    let r = doc.execute_json(Access::OWNER, &serde_json::to_vec(&stale).unwrap());
    assert!(!r.ok);
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    run(&mut doc, Access::OWNER, "undo", json!([]));
    assert_eq!(doc.export_fm(), before);
    run(&mut doc, Access::OWNER, "redo", json!([]));
    assert_eq!(doc.export_fm(), after);
    let mut saved: Value = serde_json::from_slice(&after).unwrap();
    saved["scene"]["layers"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["name"] == "Grid")
        .unwrap()["locked"] = json!(true);
    let mut locked = Document::from_fm(&serde_json::to_vec(&saved).unwrap()).unwrap();
    let file = locked.export_fm();
    let bad = run(&mut locked, Access::OWNER, "apply", steps);
    assert_eq!(bad["ok"], false);
    assert_eq!(file, locked.export_fm());
}

#[test]
fn guide_rotation_uses_the_world_axis_and_rechecks_all_selected_rows() {
    let mut doc = Document::default();
    let created = run(
        &mut doc,
        Access::OWNER,
        "apply",
        json!([
            {"op":"add_guide_circle","center":[0,0,1000],"normal":[0,0,1],"radius":250},
            {"op":"add_guide","point":[0,0,0],"parallel_to":[[0,0,0],[0,100,0]]}
        ]),
    );
    assert_eq!(created["ok"], true, "{created}");
    let before = doc.export_fm();
    let rotate = |index, axis: [f64; 3]| json!({"op":"rotate_guide","index":index,"axis":axis,"degrees":90.,"pivot":[0,0,500]});
    let a = rotate(0, [1., 0., 0.]);
    let fail = run(
        &mut doc,
        Access::OWNER,
        "apply",
        json!([a, rotate(1, [0.; 3])]),
    );
    assert_eq!(fail["ok"], false);
    assert_eq!(before, doc.export_fm());
    let result = run(
        &mut doc,
        Access::OWNER,
        "apply",
        json!([a,rotate(1,[1.,0.,0.]),{"op":"list_guides","limit":2}]),
    );
    assert_eq!(result["ok"], true, "{result}");
    let rows = &result["results"][2]["items"];
    assert_eq!(rows[0]["point"], json!([0., -0.5, 0.5]));
    assert_eq!(rows[0]["direction"], json!([0., -1., 0.]));
    assert_eq!(rows[1]["direction"], json!([0., 0., 1.]));
    let saved = doc.export_fm();
    assert_eq!(Document::from_fm(&saved).unwrap().export_fm(), saved);
    run(&mut doc, Access::OWNER, "undo", json!([]));
    assert_eq!(doc.export_fm(), before);
}
