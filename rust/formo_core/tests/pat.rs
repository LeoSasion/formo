// SPDX-License-Identifier: GPL-3.0-or-later
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

const PAT:&str=";%UNITS=INCH\n*Board, Board joint\n0,0,0,0,0.1\n*Zig,stagger\n-45,0.5,0,1,0.25,1,-0.5,0,-0.5\n";
fn execute(d: &mut Document, action: &str, steps: Value, access: Access, ok: bool) -> Value {
    let before = (d.status(), d.export_fm());
    let req =
        json!({"version":1,"base":before.0.revision,"unit":"m","action":action,"steps":steps});
    let r = d.execute_from(
        access,
        serde_json::from_value(req).unwrap(),
        &Default::default(),
        &formo_api::EventSource {
            entry: formo_api::EventEntry::Workbench,
            ..Default::default()
        },
    );
    assert_eq!(r.ok, ok, "{r:?}");
    if !ok || action == "preview" {
        assert_eq!(before, (d.status(), d.export_fm()));
        assert!(r.events.is_empty());
    } else {
        assert_eq!(r.events.len(), 1);
    }
    json!(r)
}
fn import(text: &str) -> Value {
    json!({"op":"import_pat","text":text})
}
fn assign(layer: &str, pat: &str) -> Value {
    json!({"op":"set_layer_pat","name":layer,"pat":pat,"hatch":{"pattern":"pat","angle":30,"scale":1.5,"ink":"layer","ground":[1.,0.8,0.7]}})
}
fn apply(d: &mut Document, steps: Value) -> Value {
    execute(d, "apply", steps, Access::OWNER, true)
}
fn denied(d: &mut Document, steps: Value) {
    execute(d, "apply", steps, Access::OWNER, false);
}
fn fm(d: &Document) -> Value {
    serde_json::from_slice(&d.export_fm()).unwrap()
}

#[test]
fn pat_project_library_replacement_and_guarded_history() {
    let mut d = Document::default();
    let initial = d.export_fm();
    let ops = json!([import(PAT),assign("Layer 0","Board"),{"op":"define_layer","name":"Other"},assign("Other","Board")]);
    execute(
        &mut d,
        "apply",
        ops.clone(),
        Access {
            resources: false,
            ..Access::OWNER
        },
        false,
    );
    execute(&mut d, "preview", ops.clone(), Access::OWNER, true);
    denied(&mut d, json!([import(PAT), assign("Layer 0", "absent")]));
    let r = apply(&mut d, ops);
    assert_eq!(r["events"][0]["changes"]["patterns_changed"], true);
    let stored = fm(&d);
    assert_eq!(stored["igz_format"], 26);
    assert_eq!(stored["scene"]["layers"][0]["hatch"], "pat:Board");
    assert_eq!(stored["scene"]["layers"][1]["hatch"], "pat:Board");
    let lib = &stored["scene"]["hatch_patterns"];
    assert_eq!(
        lib["Board"]["families"][0],
        json!([0., 0., 0., 0., 2.54, []])
    );
    assert_eq!(
        lib["Zig"]["families"][0],
        json!([315., 12.7, 0., 25.4, 6.35, [25.4, -12.7, 0., -12.7]])
    );
    execute(&mut d, "undo", json!([]), Access::OWNER, true);
    assert_eq!(d.export_fm(), initial);
    execute(&mut d, "redo", json!([]), Access::OWNER, true);
    assert_eq!(fm(&d), stored);
    let mut d = Document::from_fm(&d.export_fm()).unwrap();
    assert_eq!(fm(&d), stored);
    let update = import("*Board,board\n90,0,0,1,2,3,-2");
    apply(&mut d, json!([update]));
    let changed = fm(&d);
    assert_eq!(changed["scene"]["hatch_patterns"]["Zig"], lib["Zig"]);
    assert_eq!(changed["scene"]["layers"], stored["scene"]["layers"]);
    assert_eq!(
        changed["scene"]["hatch_patterns"]["Board"]["families"][0][0],
        90.
    );
    execute(&mut d, "undo", json!([]), Access::OWNER, true);
    assert_eq!(fm(&d), stored);
    for state in [json!({"locked":true}), json!({"visible":false})] {
        let mut set = state;
        set["op"] = json!("set_layer_state");
        set["name"] = json!("Other");
        apply(&mut d, json!([set]));
        denied(&mut d, json!([update]));
        denied(&mut d, json!([assign("Other", "Zig")]));
        execute(&mut d, "undo", json!([]), Access::OWNER, true);
    }
    apply(
        &mut d,
        json!([{"op":"set_layer_hatch","name":"Layer 0","hatch":{"pattern":"grid"}}]),
    );
    assert_eq!(fm(&d)["scene"]["layers"][0]["hatch"], "grid");
    assert_eq!(fm(&d)["scene"]["hatch_patterns"], *lib);
}

#[test]
fn pat_qt_envelope_requires_old_scene_proof() {
    let mut d = Document::default();
    apply(&mut d, json!([import(PAT), assign("Layer 0", "Board")]));
    let mut old = fm(&d);
    old["igz_format"] = old["base_format"].take();
    old.as_object_mut().unwrap().remove("base_format");
    assert!(Document::from_fm(&serde_json::to_vec(&old).unwrap()).is_err());
    // Qt omits empty collections for groups and definitions.
    for key in ["groups", "protos"] {
        assert_eq!(
            old["scene"].as_object_mut().unwrap().remove(key),
            Some(json!([]))
        );
    }
    old["app_version"] = json!("0.6.3.2");
    old["scene"]["dimension_style"] = json!({"decimals":2,"units":"m","font_size":9,
        "color":[45,55,75],"norma":"iso","base_step_mm":8.0,"ends":"tick","show_unit":true});
    let imported = Document::from_fm(&serde_json::to_vec(&old).unwrap()).unwrap();
    assert_eq!(fm(&imported)["igz_format"], 26);
    assert_eq!(fm(&imported)["scene"], old["scene"]);
    old["scene"]["hatch_patterns"]["Board"]["families"][0][4] = json!(0);
    assert!(Document::from_fm(&serde_json::to_vec(&old).unwrap()).is_err());
}

#[test]
fn pat_invalid_input_is_atomic() {
    let mut d = Document::default();
    for raw in [
        "",
        "*Bad\ninvalid",
        "*Empty\n0,0,0,0,0.001",
        "*A\n0,0,0,0,nan",
        "*Bad\n0,0,0,0,1,-2,-1",
    ] {
        denied(&mut d, json!([import(raw)]));
    }
    denied(
        &mut d,
        json!([{"op":"set_layer_hatch","name":"Layer 0","hatch":{"pattern":"pat"}}]),
    );
    denied(
        &mut d,
        json!([import(PAT),{"op":"set_layer_pat","name":"Layer 0","pat":"Board","hatch":{"pattern":"wood"}}]),
    );
    apply(
        &mut d,
        json!([
            import(";comment\n*工程,测试\ninvalid\n0,0,0,0,1; comment"),
            assign("Layer 0", "工程")
        ]),
    );
    let mut corrupted = fm(&d);
    corrupted["scene"]["layers"][0]["hatch"] = json!("pat:missing");
    assert!(Document::from_fm(&serde_json::to_vec(&corrupted).unwrap()).is_err());
}

#[test]
fn pat_holed_cut_and_neighbour_are_independent_after_reopen() {
    use formo_core::model::display::DrawingLimits;
    let mut d = Document::default();
    let bind = |d: &mut Document| {
        d.bind_drawing(DrawingLimits {
            placements: 8,
            triangles: 300,
            edges: 2000,
        })
        .unwrap()
    };
    bind(&mut d);
    apply(
        &mut d,
        json!([
           {"op":"define_layer","name":"Grid"},
           {"op":"set_layer_hatch","name":"Grid","hatch":{"pattern":"grid"}},
           {"op":"polygon","as":"wall","vertices":[[0,0],[2,0],[2,2],[0,2]],"holes":[[[0.5,0.5],[0.5,1.5],[1.5,1.5],[1.5,0.5]]]},
           {"op":"extrude","target":{"ref":"wall"},"height":1},
           {"op":"box","as":"cube","origin":[2.25,0,0],"size":[2,2,1]},
           {"op":"assign_layer","target":{"ref":"cube"},"layer":"Grid"}
        ]),
    );
    for edit in [
        json!({"kind":"place","plane":{"origin":[0,0,0.5],"normal":[0,0,1]}}),
        json!({"kind":"fill","id":1,"pattern":"layers"}),
    ] {
        apply(&mut d, json!([{"op":"edit_section","edit":edit}]));
    }
    let initial = fm(&d);
    apply(
        &mut d,
        json!([import("*Rows\n0,0,0,-1,-2,2,-2"),{"op":"set_layer_pat","name":"Layer 0","pat":"Rows","hatch":{"pattern":"pat"}}]),
    );
    let check = |d: &Document| {
        let drawing = d.window_drawing().unwrap();
        assert!(drawing.clipped[&1].pat_ink.is_empty());
        let piece = &drawing.clipped[&0];
        let lines = &piece.pat_ink[0].2;
        assert!(lines.len() > 100);
        for &[a, b] in lines {
            let y = a[1];
            assert!((y - b[1]).abs() < 1e-5 && (a[2] - 0.5).abs() < 1e-5);
            let k = (y * 10.).round();
            assert!((k - y * 10.).abs() < 1e-5);
            if y > 0.5001 && y < 1.4999 {
                assert!(b[0] <= 0.5001 || a[0] >= 1.4999);
            }
            let mid = (a[0] + b[0]) * 0.5;
            assert!((mid - 0.05 * k).rem_euclid(0.2) < 0.10001, "{a:?} {b:?}");
        }
        lines.clone()
    };
    let ink = check(&d);
    let mut back = Document::from_fm(&d.export_fm()).unwrap();
    bind(&mut back);
    assert_eq!(ink, check(&back));
    let new = fm(&back);
    for k in ["groups", "protos", "sections"] {
        assert_eq!(initial["scene"][k], new["scene"][k]);
    }
    let set = json!({"op":"set_layer_pat","name":"Layer 0","pat":"Rows","hatch":{"pattern":"pat","angle":90,"scale":2}});
    apply(&mut back, json!([set]));
    let view = back.window_drawing().unwrap();
    assert!(view.clipped[&0].pat_ink[0]
        .2
        .iter()
        .all(|[a, b]| (a[0] - b[0]).abs() < 1e-5));
    execute(&mut back, "undo", json!([]), Access::OWNER, true);
    assert_eq!(check(&back), ink);
    denied(
        &mut back,
        json!([import("*Rows\n0,0,0,0,0.05,0.0000001,-0.0000001")]),
    );
    assert_eq!(check(&back), ink);
}

#[test]
fn pat_combined_export_checks_limits_without_dropping_the_last_pattern() {
    use formo_core::model::pat::{decode, MAX_BYTES};
    assert!(decode(&vec![b' '; MAX_BYTES + 1]).is_err());
    let raw = decode(b"; % UNITS = INCH ; source\n*Caf\xe9\n0,0,0,0,0.1").unwrap();
    let mut d = Document::default();
    apply(&mut d, json!([import(&raw)]));
    assert_eq!(
        fm(&d)["scene"]["hatch_patterns"]["Café"]["families"][0][4],
        2.54
    );
    let rows: String = (1..470).map(|n| format!("*Test{n}\n0,0,0,0,1\n")).collect();
    apply(&mut d, json!([import(&rows)]));
    let packed = d.export_pat().unwrap();
    assert_eq!(packed.lines().filter(|l| l.starts_with('*')).count(), 512);
    apply(&mut d, json!([import("*Extra\n0,0,0,0,1")]));
    let before = (d.status(), d.export_fm());
    assert!(d.export_pat().is_err());
    assert_eq!(before, (d.status(), d.export_fm()));
    execute(&mut d, "undo", json!([]), Access::OWNER, true);
    assert_eq!(d.export_pat().unwrap(), packed);
}

#[test]
fn pat_export_round_trips_lines_with_no_model_change() {
    let mut d = Document::default();
    apply(
        &mut d,
        json!([
            import(PAT),
            import("*木 纹,木材, A\n-35.5678912345,0.00000003,3,-0.3,-1.5,1.000000012,-0.1,0,-2"),
            assign("Layer 0", "Board")
        ]),
    );
    let before = (d.status(), d.export_fm());
    let text = d.export_pat().unwrap();
    assert!(text.contains(";%UNITS=MM"));
    assert_eq!(before, (d.status(), d.export_fm()));
    let mut fresh = Document::default();
    apply(&mut fresh, json!([import(&text)]));
    let restored = fm(&fresh);
    let library = restored["scene"]["hatch_patterns"].as_object().unwrap();
    assert_eq!(library.len(), 45);
    assert_eq!(
        library
            .iter()
            .filter(|(k, _)| k.starts_with("IT-"))
            .map(|(_, v)| v["families"].as_array().unwrap().len())
            .sum::<usize>(),
        109
    );
    assert_eq!(
        library["IT-DIAG-2"]["families"][1],
        json!([45., -0.247487, 0.247487, 0., 2., []])
    );
    for (key, p) in fm(&d)["scene"]["hatch_patterns"].as_object().unwrap() {
        assert_eq!(&library[key], p);
    }
    assert_eq!(fresh.export_pat().unwrap(), text);
    assert_eq!(
        Document::from_fm(&fresh.export_fm())
            .unwrap()
            .export_pat()
            .unwrap(),
        text
    );
    apply(&mut fresh, json!([import("*IT-DIAG\n0,0,0,0,10")]));
    let original = (fresh.status(), fresh.export_fm());
    assert!(fresh.export_pat().is_err());
    assert_eq!(original, (fresh.status(), fresh.export_fm()));
}
