// SPDX-License-Identifier: GPL-3.0-or-later
use formo_api::{EventEntry, EventSource, Reply};
use formo_core::model::{Access, Document, RequestControl};
use serde_json::{json, Value};

fn run(d: &mut Document, action: &str, step: Value, remove: bool) -> Reply {
    let steps = if step.is_null() { vec![] } else { vec![step] };
    let req = serde_json::from_value(
        json!({"version":1,"action":action,"base":d.status().revision,"steps":steps}),
    )
    .unwrap();
    d.execute_from(
        Access {
            remove,
            ..Access::OWNER
        },
        req,
        &RequestControl::default(),
        &EventSource {
            entry: EventEntry::Workbench,
            ..Default::default()
        },
    )
}
fn apply(d: &mut Document, step: Value) -> Value {
    let r = run(d, "apply", step, false);
    assert!(r.ok, "{r:?}");
    assert_eq!(r.events.len(), 1);
    json!(r)
}
fn scene(edit: Value) -> Value {
    json!({"op":"edit_scene","edit":edit})
}
#[test]
fn dimension_style_is_independent_and_keeps_imported_records_through_history() {
    let changes = json!({"length":"cm","precision":3,"show_unit":false,"ends":"tick",
        "font_size":16,"color":[120,66,2],"base_step_mm":13.625});
    let step = scene(json!({"kind":"dimension_style","changes":changes}));
    for bytes in [
        Document::default().export_fm(),
        include_bytes!("../../../examples/model/measured.fm").to_vec(),
        include_bytes!("fixtures/qt-scenes.fm").to_vec(),
    ] {
        let mut d = Document::from_fm(&bytes).unwrap();
        let before = d.export_fm();
        let old = file(&d);
        let key = if old["scene"]["dimension_style"].is_object() {
            "dimension_style"
        } else {
            "native_dimension_style"
        };
        assert!(apply(&mut d, step.clone())["events"][0]["changes"]["scenes_changed"] == true);
        let new = file(&d);
        assert_eq!(new["igz_format"], 22);
        for field in [
            "units",
            "dimensions",
            "groups",
            "protos",
            "materials",
            "layers",
            "named_scenes",
        ] {
            assert_eq!(old["scene"][field], new["scene"][field], "{field}");
        }
        let style = &new["scene"][key];
        assert_eq!(style["units"], "cm");
        assert_eq!(style["decimals"], 3);
        for field in ["show_unit", "ends", "font_size", "color", "base_step_mm"] {
            assert_eq!(style[field], changes[field]);
        }
        if old["scene"][key].is_object() {
            assert_eq!(style["norma"], old["scene"][key]["norma"]);
        }
        let after = d.export_fm();
        assert!(run(&mut d, "undo", Value::Null, true).ok);
        assert_eq!(d.export_fm(), before);
        assert!(run(&mut d, "redo", Value::Null, true).ok);
        assert_eq!(d.export_fm(), after);
        let mut d = Document::from_fm(&after).unwrap();
        assert_eq!(d.export_fm(), after);
        apply(
            &mut d,
            scene(
                json!({"kind":"document_units","settings":{"length":"mm","precision":1,"decimal":","}}),
            ),
        );
        let mut expected = style.clone();
        expected["units"] = json!("mm");
        expected["decimals"] = json!(1);
        assert_eq!(file(&d)["scene"][key], expected);
        let mut reopened = Document::from_fm(&d.export_fm()).unwrap();
        apply(
            &mut reopened,
            scene(json!({"kind":"dimension_style","changes":{"length":"ft","ends":"none"}})),
        );
        expected["units"] = json!("ft");
        expected["ends"] = json!("none");
        assert_eq!(file(&reopened)["scene"][key], expected);
        assert_eq!(file(&reopened)["scene"]["units"]["length"], "mm");
        assert!(Document::from_fm(&reopened.export_fm()).is_ok());
        assert!(run(&mut d, "undo", Value::Null, true).ok);
        assert_eq!(d.export_fm(), after);
    }
}

#[test]
fn dimension_style_never_promotes_unvalidated_legacy_units_to_unreadable_fm22() {
    let mut legacy: Value =
        serde_json::from_slice(include_bytes!("../../../examples/model/measured.fm")).unwrap();
    legacy["scene"]["units"] = json!({"length":"m","precision":2,"volume":"unsupported"});
    let mut doc = Document::from_fm(&serde_json::to_vec(&legacy).unwrap()).unwrap();
    let before = doc.export_fm();
    let step = scene(json!({"kind":"dimension_style","changes":{"ends":"tick"}}));
    for action in ["apply", "preview"] {
        let r = run(&mut doc, action, step.clone(), false);
        if r.ok && action == "apply" {
            assert!(
                Document::from_fm(&doc.export_fm()).is_ok(),
                "accepted edit failed to reopen"
            );
        }
        assert!(!r.ok && r.events.is_empty());
        assert_eq!(doc.export_fm(), before);
    }
    apply(
        &mut doc,
        scene(json!({"kind":"document_units","settings":{"length":"mm","precision":1}})),
    );
    apply(&mut doc, step);
    assert!(Document::from_fm(&doc.export_fm()).is_ok());
}

#[test]
fn dimension_style_invalid_edits_and_lossy_files_are_refused() {
    let mut d = Document::default();
    apply(
        &mut d,
        scene(json!({"kind":"document_units","settings":{"length":"in-frac","precision":4}})),
    );
    let before = d.export_fm();
    let edit = |changes: Value| scene(json!({"kind":"dimension_style","changes":changes}));
    for invalid in [
        json!({}),
        json!({"length":"m2"}),
        json!({"precision":7}),
        json!({"ends":"bad"}),
        json!({"color":[0,1,2],"font_size":5}),
        json!({"font_size":29}),
        json!({"base_step_mm":0.99}),
        json!({"base_step_mm":60.1}),
    ] {
        let r = run(&mut d, "apply", edit(invalid), false);
        assert!(!r.ok && r.events.is_empty());
        assert_eq!(d.export_fm(), before);
    }
    let good = edit(json!({"color":[0,9,255]}));
    let req = serde_json::from_value(
        json!({"version":1,"action":"apply","base":d.status().revision,"steps":[good]}),
    )
    .unwrap();
    assert!(!d.execute(Access::OWNER, req).ok);
    assert_eq!(d.export_fm(), before);
    assert!(run(&mut d, "preview", good.clone(), false).ok);
    assert_eq!(d.export_fm(), before);
    apply(&mut d, good);
    let raw = String::from_utf8(d.export_fm()).unwrap();
    assert_eq!(
        file(&d)["scene"]["native_dimension_style"]["units"],
        "in-frac"
    );
    for (a, b) in [
        ("\"igz_format\":22", "\"igz_format\":21"),
        ("\"font_size\":9", "\"font_size\":0"),
        ("\"decimals\":4", "\"decimals\":9"),
    ] {
        let bad = raw.replace(a, b);
        assert_ne!(bad, raw);
        assert!(Document::from_fm(bad.as_bytes()).is_err());
    }
}

#[test]
fn document_units_roundtrip_without_rescaling_or_changing_the_recipe_unit() {
    let settings = json!({"length":"mm","precision":1,"area":"ha","volume":"gal",
        "volume_precision":4,"angle":"grad","angle_precision":3,"decimal":","});
    let edit = scene(json!({"kind":"document_units","settings":settings}));
    for bytes in [
        include_bytes!("../../../examples/model/measured.fm").as_slice(),
        include_bytes!("fixtures/qt-scenes.fm").as_slice(),
    ] {
        let mut d = Document::from_fm(bytes).unwrap();
        let before = d.export_fm();
        let old = file(&d);
        let result = apply(&mut d, edit.clone());
        assert_eq!(result["events"][0]["changes"]["scenes_changed"], true);
        let current = file(&d);
        assert_eq!(current["igz_format"], 21);
        assert_eq!(current["scene"]["units"], settings);
        for field in [
            "groups",
            "protos",
            "materials",
            "layers",
            "dimensions",
            "named_scenes",
        ] {
            assert_eq!(current["scene"][field], old["scene"][field], "{field}");
        }
        if old["scene"]["dimension_style"].is_object() {
            let mut expected = old["scene"]["dimension_style"].clone();
            expected["units"] = json!("mm");
            expected["decimals"] = json!(1);
            assert_eq!(current["scene"]["dimension_style"], expected);
        }
        let after = d.export_fm();
        assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
        assert!(run(&mut d, "undo", Value::Null, true).ok);
        assert_eq!(d.export_fm(), before);
        assert!(run(&mut d, "redo", Value::Null, true).ok);
        assert_eq!(d.export_fm(), after);
        let mut reopened = Document::from_fm(&after).unwrap();
        apply(
            &mut reopened,
            scene(
                json!({"kind":"document_units","settings":{"length":"ft-in-frac","precision":4}}),
            ),
        );
        assert_eq!(file(&reopened)["scene"]["units"]["length"], "ft-in-frac");
        assert!(run(&mut reopened, "undo", Value::Null, true).ok);
        assert_eq!(reopened.export_fm(), after);
    }
}

#[test]
fn document_units_validate_file_version_ranges_and_authority() {
    let mut d = Document::default();
    let original = d.export_fm();
    let valid = json!({"length":"ft","precision":2,"area":"ft2","volume":"ft3","angle":"rad"});
    for (field, value) in [
        ("length", json!("km")),
        ("precision", json!(7)),
        ("area", json!("ft3")),
        ("volume", json!("yd2")),
        ("angle", json!("gon")),
        ("decimal", json!(":")),
        ("area_precision", json!(8)),
        ("volume_precision", json!(7)),
        ("angle_precision", json!(10)),
    ] {
        let mut bad = valid.clone();
        bad[field] = value;
        let r = run(
            &mut d,
            "apply",
            scene(json!({"kind":"document_units","settings":bad})),
            false,
        );
        assert!(!r.ok && r.events.is_empty());
        assert_eq!(d.export_fm(), original);
    }
    let step = scene(json!({"kind":"document_units","settings":valid}));
    let req = serde_json::from_value(
        json!({"version":1,"action":"apply","base":d.status().revision,"steps":[step]}),
    )
    .unwrap();
    assert!(!d.execute(Access::READ, req).ok);
    assert_eq!(d.export_fm(), original);
    apply(&mut d, step);
    for (field, value) in [("igz_format", json!(1)), ("igz_format", json!(20))] {
        let mut raw = file(&d);
        raw[field] = value;
        assert!(Document::from_fm(&serde_json::to_vec(&raw).unwrap()).is_err());
    }
    let mut malformed = String::from_utf8(d.export_fm()).unwrap();
    malformed = malformed.replace("\"precision\":2", "\"precision\":8");
    assert!(Document::from_fm(malformed.as_bytes()).is_err());
    let r = run(
        &mut d,
        "apply",
        json!({"op":"rectangle","size":[2,1]}),
        false,
    );
    assert!(r.ok);
    assert_eq!(
        file(&d)["scene"]["protos"][0]["faces"][0]["vertices"][1][0],
        2.
    );
}

fn camera() -> Value {
    json!({"target":[0,1,2],"distance":8.25,"yaw":0.1,"pitch":0.4,"fov_deg":45.0,"perspective":true,"two_point":true,"shift_y":0.2})
}
fn cut(edit: Value) -> Value {
    json!({"op":"edit_section","edit":edit})
}

fn hide(id: &Value, hidden: bool) -> Value {
    json!({"op":"edit_objects","targets":[{"id":id}],"edit":{"op":"set_hidden","hidden":hidden}})
}
fn file(d: &Document) -> Value {
    serde_json::from_slice(&d.export_fm()).unwrap()
}

// Qt Scene + two Group placements of one Mesh, SavedView::capture and
// formats.igz.save_scene(fmt="json"), version 0.6.3.2.
const QT_SCENES: &[u8] = include_bytes!("fixtures/qt-scenes.fm");

#[test]
fn qt_scene_spiral_rotation_and_flips_survive_native_reopen() {
    let mut raw: Value = serde_json::from_slice(QT_SCENES).unwrap();
    for turn in 4..=8 {
        let lens = &mut raw["scene"]["saved_views"][0]["lens"];
        lens["composition_guide"] = json!("spiral");
        lens["composition_turn"] = json!(turn);
        let imported = Document::from_fm(&serde_json::to_vec(&raw).unwrap());
        if turn == 8 {
            assert!(imported.is_err());
            continue;
        }
        let reopened = Document::from_fm(&imported.unwrap().export_fm()).unwrap();
        let camera = &reopened.scenes().views[0].camera;
        assert_eq!(camera.composition_guide.as_deref(), Some("spiral"));
        assert_eq!(camera.composition_turn, turn);
    }
}

#[test]
fn qt_scene_import_preserves_the_shared_model_camera_and_history() {
    let mut d = Document::from_fm(QT_SCENES).unwrap();
    let saved = d.export_fm();
    let out = file(&d);
    assert_eq!(out["igz_format"], 20);
    let s = &out["scene"];
    let views = &s["named_scenes"]["views"];
    assert_eq!(views[0]["qt_display"]["yaw"], -0.1234567890123456);
    assert_eq!(views[0]["qt_display"]["lens"]["roll_deg"], 5.123456789);
    assert_eq!(views[1]["style"]["profile_width"], 3);
    assert_eq!(views[0]["folder"], "Upper");
    assert_eq!(s["named_scenes"]["folders"][1]["parent"], "Exterior");
    assert_eq!(s["named_scenes"]["folders"][2]["name"], "Empty");
    assert_eq!(
        s["named_scenes"]["animation"],
        json!({"enabled":true,"transition":0.375,"pause":1.0})
    );
    assert_eq!(Document::from_fm(QT_SCENES).unwrap().export_fm(), saved);
    let show = |i: usize| scene(json!({"kind":"show","id":views[i]["id"]}));
    apply(&mut d, show(0));
    let hidden = file(&d);
    assert_eq!(hidden["scene"]["groups"][0]["hidden"], true);
    assert!(hidden["scene"]["groups"][1].get("hidden").is_none());
    assert_eq!(hidden["scene"]["layers"][1]["visible"], false);
    assert!(run(&mut d, "undo", Value::Null, false).ok);
    assert_eq!(d.export_fm(), saved);
    assert!(run(&mut d, "redo", Value::Null, false).ok);
    let mut opened = Document::from_fm(&d.export_fm()).unwrap();
    assert_eq!(file(&opened), hidden);
    apply(&mut opened, show(1));
    apply(
        &mut opened,
        scene(json!({"kind":"rename_folder","folder":"Upper","name":"Levels"})),
    );
    let edited = file(&opened);
    assert_eq!(
        edited["scene"]["named_scenes"]["views"][0]["folder"],
        "Levels"
    );
    assert_eq!(edited["scene"]["groups"], s["groups"]);
    assert_eq!(edited["scene"]["protos"], s["protos"]);
    assert_eq!(
        Document::from_fm(&opened.export_fm()).unwrap().export_fm(),
        opened.export_fm()
    );
}

#[test]
fn qt_scene_sparse_import_resolves_defaults_and_absent_masks() {
    let mut raw: Value = serde_json::from_slice(QT_SCENES).unwrap();
    let s = &mut raw["scene"];
    let map = s.as_object_mut().unwrap();
    for name in [
        "saved_views",
        "display_style",
        "scene_folders",
        "scene_folder_parents",
    ] {
        map.remove(name);
    }
    let read = |raw: &Value| Document::from_fm(&serde_json::to_vec(raw).unwrap()).unwrap();
    let d = read(&raw);
    assert_eq!(file(&d)["igz_format"], 19);
    assert_eq!(d.scenes().animation.transition, 0.375);
    let s = &mut raw["scene"];
    s.as_object_mut().unwrap().remove("scene_animation");
    s["groups"][0]["hidden"] = json!(true);
    s["saved_views"] = json!([
        {"name":"No mask","target":[0,1,2],"distance":20.0,"pitch":0.2,"yaw":1.0},
        {"name":"Reveal","target":[0,1,2],"distance":20.0,"pitch":0.2,"yaw":1.0,"hidden_objects":[]}
    ]);
    let mut d = read(&raw);
    let v = file(&d);
    let views = &v["scene"]["named_scenes"]["views"];
    assert!(d.scenes().animation.is_default());
    assert_eq!(views[0]["camera"]["fov_deg"], 45.);
    assert!(views[0].get("style").is_none());
    assert!(views[0].get("hidden_objects").is_none());
    assert_eq!(views[1]["hidden_objects"], json!([]));
    let show = |i: usize| scene(json!({"kind":"show","id":views[i]["id"]}));
    let recall = run(&mut d, "apply", show(0), false);
    assert!(recall.ok && recall.events.is_empty());
    assert_eq!(file(&d), v);
    apply(&mut d, show(1));
    assert!(file(&d)["scene"]["groups"][0].get("hidden").is_none());
    assert_eq!(
        Document::from_fm(&d.export_fm()).unwrap().export_fm(),
        d.export_fm()
    );
}

#[test]
fn qt_scene_fill_switch_and_color_survive_native_history_and_reopen() {
    let mut input: Value = serde_json::from_slice(QT_SCENES).unwrap();
    input["scene"]["display_style"]["section_fill_color"] = json!([0.5, 0.25, 0.75]);
    let view = &mut input["scene"]["saved_views"][0]["style"];
    view["section_fill"] = json!(false);
    view["model_linetypes"] = json!(false);
    view["section_fill_color"] = json!([0.25, 0.75, 0.5]);
    let mut d = Document::from_fm(&serde_json::to_vec(&input).unwrap()).unwrap();
    let normal = d.export_fm();
    let parsed = file(&d);
    let book = &parsed["scene"]["named_scenes"];
    assert_eq!(book["aids"]["section_fill_color"], json!([0.5, 0.25, 0.75]));
    let first = &book["views"][0];
    assert_eq!(first["aids"]["show_section_fill"], false);
    assert_eq!(first["aids"]["model_linetypes"], false);
    assert!(d.scenes().aids.model_linetypes);
    assert_eq!(
        first["aids"]["section_fill_color"],
        json!([0.25, 0.75, 0.5])
    );
    apply(&mut d, scene(json!({"kind":"show","id":first["id"]})));
    let shown = d.export_fm();
    assert!(!d.scenes().aids.model_linetypes);
    assert_eq!(
        file(&d)["scene"]["named_scenes"]["aids"]["show_section_fill"],
        false
    );
    assert_eq!(Document::from_fm(&shown).unwrap().export_fm(), shown);
    assert!(run(&mut d, "undo", Value::Null, false).ok);
    assert_eq!(d.export_fm(), normal);
    assert!(run(&mut d, "redo", Value::Null, false).ok);
    assert_eq!(d.export_fm(), shown);
    input["scene"]["saved_views"][0]["style"]["section_fill_color"] = json!([1.000000001, 0., 0.]);
    assert!(Document::from_fm(&serde_json::to_vec(&input).unwrap()).is_err());
}

#[test]
fn qt_scene_import_rejects_lossy_or_ambiguous_data() {
    let base: Value = serde_json::from_slice(QT_SCENES).unwrap();
    let reject = |f: fn(&mut Value)| {
        let mut v = base.clone();
        f(&mut v["scene"]);
        assert!(Document::from_fm(&serde_json::to_vec(&v).unwrap()).is_err());
    };
    reject(|s| s["saved_views"][0]["photo"] = json!({}));
    reject(|s| s["saved_views"][0]["lens"]["future"] = json!(true));
    reject(|s| s["saved_views"][0]["hidden_layers"] = json!(["missing"]));
    reject(|s| s["saved_views"][0]["hidden_objects"] = json!(["gone"]));
    reject(|s| s["saved_views"][0]["section"]["active"] = json!("missing"));
    reject(|s| s["scene_folder_parents"]["Exterior"] = json!("Upper"));
    reject(|s| s["scene_folder_parents"]["Missing"] = json!("Upper"));
    reject(|s| s["scene_animation"]["transition"] = json!(60.5));
    reject(|s| s["saved_views"][1]["style"]["ambient_occlusion"] = json!(true));
    reject(|s| s["saved_views"][0]["lens"]["shift_x"] = json!(1.000000000001));
    reject(|s| s["groups"][0]["unknown"] = json!(0));
    let mut v = file(&Document::from_fm(QT_SCENES).unwrap());
    v["scene"]["named_scenes"]["views"][0]["camera"]["yaw"] = json!(0);
    assert!(Document::from_fm(&serde_json::to_vec(&v).unwrap()).is_err());
}

#[test]
fn animation_timing_uses_a_single_revision_and_a_lossless_version() {
    let mut d = Document::default();
    let original = d.export_fm();
    let op = |transition: f64, pause: f64| {
        scene(
            json!({"kind":"animation","settings":{"enabled":false,"transition":transition,"pause":pause}}),
        )
    };
    apply(&mut d, op(1.25, 0.5));
    let saved = d.export_fm();
    let mut data = file(&d);
    assert_eq!(data["igz_format"], 19);
    assert_eq!(
        data["scene"]["named_scenes"]["animation"]["transition"],
        1.25
    );
    let reopened = Document::from_fm(&saved).unwrap();
    assert_eq!(reopened.export_fm(), saved);
    data["igz_format"] = json!(18);
    assert!(Document::from_fm(&serde_json::to_vec(&data).unwrap()).is_err());
    data["igz_format"] = json!(19);
    data["scene"]["named_scenes"]["animation"]["pause"] = json!(61);
    assert!(Document::from_fm(&serde_json::to_vec(&data).unwrap()).is_err());
    for op in [op(61., 0.), op(-0.01, 1.), op(0., 61.)] {
        let bad = run(&mut d, "apply", op, false);
        assert!(!bad.ok && bad.events.is_empty());
        assert_eq!(d.export_fm(), saved);
    }
    let same = run(&mut d, "apply", op(1.25, 0.5), false);
    assert!(same.ok && same.events.is_empty());
    assert!(run(&mut d, "undo", Value::Null, false).ok);
    assert_eq!(d.export_fm(), original);
    assert!(run(&mut d, "redo", Value::Null, false).ok);
    assert_eq!(d.export_fm(), saved);
}

#[test]
fn scene_preview_checks_the_expanded_view_budget_even_if_live_objects_are_hidden() {
    use formo_core::model::display::DrawingLimits;
    let mut d = Document::default();
    apply(&mut d, json!({"op":"rectangle","size":[1000,1000]}));
    let second = apply(
        &mut d,
        json!({"op":"rectangle","origin":[3000,0,0],"size":[1000,1000]}),
    );
    let id = &second["events"][0]["changes"]["created"][0];
    let scene = apply(
        &mut d,
        scene(json!({"kind":"add","name":"Both","camera":camera()})),
    );
    apply(&mut d, hide(id, true));
    let mut d = Document::from_fm(&d.export_fm()).unwrap();
    d.bind_drawing(DrawingLimits {
        placements: 20,
        triangles: 2,
        edges: 100,
    })
    .unwrap();
    let before = d.export_fm();
    let key = scene["results"][0]["id"].as_str().unwrap();
    assert!(d
        .with_scene_drawing(key, |_, _, _| panic!("over budget"))
        .is_err());
    assert_eq!(
        d.window_drawing()
            .unwrap()
            .items
            .iter()
            .filter(|i| i.visible)
            .count(),
        1
    );
    assert_eq!(d.export_fm(), before);
}

#[test]
fn scene_preview_uses_live_geometry_saved_masks_and_cuts_without_editing() {
    use formo_core::model::display::DrawingLimits;
    let limits = || DrawingLimits {
        placements: 20,
        edges: 1000,
        triangles: 1000,
    };
    let mut d = Document::default();
    d.bind_drawing(limits()).unwrap();
    apply(&mut d, json!({"op":"define_layer","name":"Roof"}));
    apply(
        &mut d,
        json!({"op":"set_layer_state","name":"Roof","visible":false}),
    );
    let first = apply(&mut d, json!({"op":"rectangle","size":[1000,1000]}));
    let id = &first["events"][0]["changes"]["created"][0];
    apply(&mut d, hide(id, true));
    apply(&mut d, cut(json!({"kind":"box","lo":[0,0,0],"hi":[3,4,5]})));
    let added = apply(
        &mut d,
        scene(json!({"kind":"add","name":"Cut","camera":camera()})),
    );
    let key = added["results"][0]["id"].as_str().unwrap();
    apply(&mut d, hide(id, false));
    apply(
        &mut d,
        json!({"op":"set_layer_state","name":"Roof","visible":true}),
    );
    apply(
        &mut d,
        cut(json!({"kind":"activate","id":1,"active":false})),
    );
    apply(
        &mut d,
        json!({"op":"rectangle","origin":[2000,0,0],"size":[1000,1000]}),
    );
    let mut opened = Document::from_fm(&d.export_fm()).unwrap();
    opened.bind_drawing(limits()).unwrap();
    for doc in [opened, d] {
        let before = doc.export_fm();
        let rev = doc.status().revision;
        let history = doc.history_state();
        assert!(doc.with_scene_drawing("missing", |_, _, _| ()).is_err());
        doc.with_scene_drawing(key, |drawing, sections, v| {
            assert_eq!(v.name, "Cut");
            assert!(drawing.items.iter().all(|i| !i.editable));
            assert!(sections[0].active);
            assert!(!drawing.cuts.contains([4., 0., 0.]));
            assert!(
                !drawing
                    .layers
                    .iter()
                    .find(|l| l.name == "Roof")
                    .unwrap()
                    .visible
            );
            assert_eq!(
                drawing.items.iter().map(|i| i.visible).collect::<Vec<_>>(),
                [false, true]
            );
        })
        .unwrap();
        let live = doc.window_drawing().unwrap();
        assert!(live.items.iter().all(|i| i.visible));
        assert!(live.cuts.contains([4., 0., 0.]));
        assert!(live.layers.iter().all(|l| l.visible));
        assert_eq!(doc.status().revision, rev);
        assert_eq!(doc.history_state().state, history.state);
        assert_eq!(doc.export_fm(), before);
    }
}

#[test]
fn watermark_stacks_share_originals_and_restore_scenes_across_panes() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let mut png = vec![];
    {
        let mut enc = png::Encoder::new(&mut png, 2, 1);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()
            .unwrap()
            .write_image_data(&[255, 0, 0, 128, 0, 0, 255, 255])
            .unwrap();
    }
    let data = STANDARD.encode(png);
    let mut d = Document::default();
    let op = |edit: Value| scene(json!({"kind":"watermarks","pane":1,"edit":edit}));
    let add = |name: &str| op(json!({"op":"import","name":name,"png":data}));
    let original = d.export_fm();
    let bad = run(
        &mut d,
        "apply",
        op(json!({"op":"import","name":"bad","png":"YQ=="})),
        false,
    );
    assert!(!bad.ok && bad.events.is_empty());
    assert_eq!(d.export_fm(), original);
    apply(&mut d, add("Logo"));
    let saved = file(&d);
    assert_eq!(saved["igz_format"], 18);
    let scene_id = apply(
        &mut d,
        scene(json!({"kind":"add","pane":1,"name":"Draft","camera":camera()})),
    )["results"][0]["id"]
        .clone();
    let id = saved["scene"]["named_scenes"]["watermarks"]["panes"][1]["marks"][0]["id"].clone();
    apply(&mut d, add("Stamp"));
    apply(&mut d, op(json!({"op":"move","id":null,"delta":-1})));
    let show = scene(json!({"kind":"show","pane":3,"id":scene_id}));
    apply(&mut d, show);
    let saved = file(&d);
    let deck = &saved["scene"]["named_scenes"]["watermarks"];
    assert_eq!(deck["images"].as_object().unwrap().len(), 1);
    assert_eq!(deck["panes"][3]["marks"][0]["id"], id);
    assert_eq!(deck["panes"][1]["marks"][1]["layer"], "background");
    assert_eq!(deck["panes"][0]["marks"], json!([]));
    let bytes = d.export_fm();
    let mut d = Document::from_fm(&bytes).unwrap();
    let remove = op(json!({"op":"remove","id":id}));
    assert!(!run(&mut d, "apply", remove.clone(), false).ok);
    assert_eq!(bytes, d.export_fm());
    let removed = run(&mut d, "apply", remove, true);
    assert!(removed.ok && removed.events.len() == 1);
    let after = d.export_fm();
    assert_eq!(
        file(&d)["scene"]["named_scenes"]["watermarks"]["panes"][3],
        deck["panes"][3]
    );
    assert!(run(&mut d, "undo", Value::Null, false).ok);
    assert_eq!(bytes, d.export_fm());
    assert!(!run(&mut d, "redo", Value::Null, false).ok);
    assert!(run(&mut d, "redo", Value::Null, true).ok);
    assert_eq!(after, d.export_fm());
    for i in 0..3 {
        let mut bad = saved.clone();
        match i {
            0 => bad["igz_format"] = json!(17),
            1 => {
                bad["scene"]["named_scenes"]["watermarks"]["panes"][3]["marks"][0]["opacity"] =
                    json!(101)
            }
            _ => {
                *bad["scene"]["named_scenes"]["watermarks"]["images"]
                    .as_object_mut()
                    .unwrap()
                    .values_mut()
                    .next()
                    .unwrap() = json!("bad")
            }
        }
        assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
    }
    let mut bad = saved;
    bad["scene"]["named_scenes"]["watermarks"]["panes"][1]["marks"][0]["image_key"] =
        json!("unknown");
    assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
}

#[test]
fn pane_preset_uses_one_revision_and_returns_only_the_committed_pane() {
    let mut d = Document::default();
    let before = d.export_fm();
    let preset = |pane: usize, width: u8, show: bool| {
        scene(json!({"kind":"apply_style",
        "change":{"pane":pane,"before":{},"after":{"profile_width":width}},
        "aids":{"show_guides":show}}))
    };
    for bad in [
        preset(4, 2, false),
        preset(1, 0, false),
        preset(1, 21, false),
    ] {
        let reply = run(&mut d, "apply", bad, false);
        assert!(!reply.ok && reply.events.is_empty());
    }
    let noop = run(&mut d, "apply", preset(1, 1, true), false);
    assert!(noop.ok && noop.events.is_empty());
    assert_eq!(d.export_fm(), before);
    for aids in [false, true] {
        let apply = run(&mut d, "apply", preset(3, 6, !aids), false);
        assert!(apply.ok && apply.events.len() == 1);
        let event = &apply.events[0];
        assert!(event.changes.scenes_changed && !event.changes.sections_changed);
        let (pane, style) = d.committed_pane_style(event).unwrap();
        assert_eq!((pane, style.profile_width), (3, 6));
        assert_eq!(d.scenes().aids.show_guides, !aids);
        let undo = run(&mut d, "undo", Value::Null, false);
        assert!(undo.ok && undo.events.len() == 1);
        assert!(d.committed_pane_style(event).is_none());
        assert_eq!(
            d.committed_pane_style(&undo.events[0]),
            Some((3, Default::default()))
        );
        assert_eq!(d.export_fm(), before);
        let redo = run(&mut d, "redo", Value::Null, false);
        assert!(redo.ok && redo.events.len() == 1);
        assert_eq!(d.committed_pane_style(&redo.events[0]), Some((3, style)));
        assert_eq!(d.scenes().aids.show_guides, !aids);
        assert!(run(&mut d, "undo", Value::Null, false).ok);
    }
}

#[test]
fn modeling_aids_follow_scene_history_and_reject_bad_settings_and_downgrades() {
    let mut d = Document::default();
    let aids = |a: Value| scene(json!({"kind":"modeling_aids","aids":a}));
    let add = |name: &str| scene(json!({"kind":"add","name":name,"camera":camera()}));
    let first = apply(&mut d, add("Normal"));
    let before = d.export_fm();
    for bad in [
        json!({"show_axes":true}),
        json!({"section_fill_color":[0.,-0.01,0.]}),
        json!({"section_cut_width":0.99}),
        json!({"section_cut_width":20.01}),
        json!({"guides":[0.1,1.1,0.3]}),
        json!({"locked":[0.1,0.9,-0.001]}),
    ] {
        let r = run(&mut d, "apply", aids(bad), false);
        assert!(!r.ok && r.events.is_empty());
        assert_eq!(d.export_fm(), before);
    }
    apply(
        &mut d,
        aids(json!({"show_guides":false,"section_cut_width":4.25,"color_by_layer":true,"model_linetypes":false})),
    );
    let second = apply(&mut d, add("Layers"));
    let captured = d.export_fm();
    assert!(!d.scenes().aids.model_linetypes);
    let show = |r: &Value| scene(json!({"kind":"show","id":r["results"][0]["id"]}));
    apply(&mut d, show(&first));
    let saved = file(&d);
    assert_eq!(saved["igz_format"], 17);
    assert!(saved["scene"]["named_scenes"]["aids"].is_null());
    let mut bad = saved.clone();
    bad["igz_format"] = json!(16);
    assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
    let mut bad = saved;
    bad["scene"]["named_scenes"]["views"][1]["aids"]["section_cut_width"] = json!(21);
    assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
    let normal = d.export_fm();
    let mut d = Document::from_fm(&normal).unwrap();
    apply(&mut d, show(&second));
    assert_eq!(d.export_fm(), captured);
    assert_eq!(run(&mut d, "undo", Value::Null, false).events.len(), 1);
    assert_eq!(d.export_fm(), normal);
    assert_eq!(run(&mut d, "redo", Value::Null, false).events.len(), 1);
    assert_eq!(d.export_fm(), captured);
}

#[test]
fn viewport_environment_is_versioned_and_invalid_edits_are_atomic() {
    let mut d = Document::default();
    let add = apply(
        &mut d,
        scene(json!({"kind":"add","name":"Day","camera":camera(),"style":{"sky":true}})),
    );
    let id = &add["results"][0]["id"];
    assert_eq!(file(&d)["igz_format"], 15);
    let base = d.export_fm();
    let update =
        |style: Value| scene(json!({"kind":"update","id":id,"camera":camera(),"style":style}));
    for invalid in [
        json!({"shadow":{"month":0}}),
        json!({"shadow":{"month":2,"day":30}}),
        json!({"shadow":{"minute":60}}),
        json!({"shadow":{"hour":24}}),
        json!({"shadow":{"darkness":1.0001}}),
        json!({"shadow":{"utc_offset":-13}}),
        json!({"fog":{"distance":40000.1}}),
        json!({"fog":{"thickness":0.009}}),
        json!({"fog":{"color":[0.7,-0.01,0.5]}}),
    ] {
        let reply = run(&mut d, "apply", update(invalid), false);
        assert!(!reply.ok && reply.events.is_empty());
        assert_eq!(d.export_fm(), base);
    }
    let settings = json!({"fog":{"enabled":false,"distance":5.123456789123,"thickness":0.01},
        "shadow":{"enabled":true,"utc_offset":14,"month":2,"day":29,"hour":6}});
    apply(&mut d, update(settings));
    let after = d.export_fm();
    let saved = file(&d);
    assert_eq!(saved["igz_format"], 16);
    assert_eq!(
        saved["scene"]["named_scenes"]["views"][0]["style"]["fog"]["distance"],
        5.123456789123
    );
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    assert!(run(&mut d, "undo", Value::Null, false).ok);
    assert_eq!(d.export_fm(), base);
    assert!(run(&mut d, "redo", Value::Null, false).ok);
    assert_eq!(d.export_fm(), after);
    let mut bad = saved.clone();
    bad["igz_format"] = json!(15);
    assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
    let mut bad = saved;
    bad["scene"]["named_scenes"]["views"][0]["style"]["shadow"]["vector"] = json!([0., 0., 1.]);
    assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
}

#[test]
fn style_is_bounded_versioned_and_preserved_by_camera_updates() {
    let mut d = Document::default();
    let original = d.export_fm();
    for invalid in [
        json!({"profile_width":0}),
        json!({"sky_color":[1.01,0,0]}),
        json!({"xray_opacity":90}),
        json!({"extension_length":-51}),
    ] {
        let step = scene(json!({"kind":"add","name":"Bad","camera":camera(),"style":invalid}));
        let reply = run(&mut d, "apply", step, false);
        assert!(!reply.ok && reply.events.is_empty());
        assert_eq!(d.export_fm(), original);
    }
    let style = json!({"face_mode":"monochrome","profile_width":5,"background":[0.2,0.3,0.4]});
    let add = apply(
        &mut d,
        scene(json!({"kind":"add","name":"Styled","camera":camera(),"style":style})),
    );
    let id = &add["results"][0]["id"];
    let path = "/scene/named_scenes/views/0/style";
    let base = file(&d);
    assert_eq!(base["igz_format"], 15);
    let stored = base.pointer(path).unwrap();
    assert_eq!(stored["profile_width"], 5);
    let mut changed = camera();
    changed["yaw"] = json!(1.5);
    apply(
        &mut d,
        scene(json!({"kind":"update","id":id,"camera":changed})),
    );
    assert_eq!(file(&d).pointer(path), Some(stored));
    apply(
        &mut d,
        scene(json!({"kind":"update","id":id,"camera":camera(),"style":{"face_mode":"wireframe"}})),
    );
    let updated = file(&d);
    assert_eq!(updated.pointer(path).unwrap()["face_mode"], "wireframe");
    assert!(run(&mut d, "undo", Value::Null, false).ok);
    assert_eq!(file(&d).pointer(path), Some(stored));
    assert!(run(&mut d, "redo", Value::Null, false).ok);
    let opened = Document::from_fm(&d.export_fm()).unwrap();
    assert_eq!(file(&opened), updated);
    for (key, value) in [
        ("xray_opacity", json!(0)),
        ("watermarks", json!([])),
        ("background", json!([0, 0, -0.5])),
    ] {
        let mut bad = updated.clone();
        bad.pointer_mut(path).unwrap()[key] = value;
        assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
    }
    let mut old = updated;
    old["igz_format"] = json!(14);
    assert!(Document::from_fm(&serde_json::to_vec(&old).unwrap()).is_err());
}

#[test]
fn object_mask_tracks_regroup_and_removal_without_retargeting() {
    let mut d = Document::default();
    let first = apply(&mut d, json!({"op":"rectangle","size":[1000,1000]}));
    let id = &first["events"][0]["changes"]["created"][0];
    apply(&mut d, hide(id, true));
    let added = apply(
        &mut d,
        scene(json!({"kind":"add","name":"Empty","camera":camera()})),
    );
    let view = &added["results"][0]["id"];
    let show = scene(json!({"kind":"show","id":view}));
    apply(&mut d, hide(id, false));
    let clear = apply(
        &mut d,
        scene(json!({"kind":"add","name":"Whole","camera":camera()})),
    );
    let all = scene(json!({"kind":"show","id":clear["results"][0]["id"]}));
    let mask = "/scene/named_scenes/views/0/hidden_objects";
    assert_eq!(file(&d).pointer(mask), Some(&json!([id])));
    for invalid in [json!([id, id]), json!(["stale"])] {
        let mut bad = file(&d);
        *bad.pointer_mut(mask).unwrap() = invalid;
        assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
    }
    let group = apply(
        &mut d,
        json!({"op":"group_objects","ids":[id],"name":"Wrapper"}),
    );
    let root = &group["events"][0]["changes"]["created"][0];
    let before = d.export_fm();
    let preview = run(&mut d, "preview", show.clone(), false);
    assert!(preview.ok && preview.events.is_empty());
    assert_eq!(d.export_fm(), before);
    let applied = apply(&mut d, show.clone());
    assert_eq!(applied["events"][0]["changes"]["updated"], json!([root]));
    let nested = file(&d);
    assert_eq!(nested["scene"]["groups"][0]["children"][0]["hidden"], true);
    assert_ne!(nested["scene"]["groups"][0]["hidden"], true);
    let mut d = Document::from_fm(&d.export_fm()).unwrap();
    apply(&mut d, all);
    assert_eq!(d.export_fm(), before);
    let remove = json!({"op":"remove_objects","ids":[root]});
    assert!(!run(&mut d, "apply", remove.clone(), false).ok);
    assert_eq!(before, d.export_fm());
    let removed = d.remove_confirmed_objects(
        Access {
            remove: true,
            ..Access::OWNER
        },
        d.status().revision,
        vec![root.as_str().unwrap().to_owned()],
    );
    assert!(removed.ok, "{removed:?}");
    assert!(removed.events[0].changes.scenes_changed);
    assert_eq!(file(&d).pointer(mask), Some(&json!([])));
    let after = d.export_fm();
    assert!(Document::from_fm(&after).is_ok());
    let undo = run(&mut d, "undo", Value::Null, false);
    assert!(undo.events[0].changes.scenes_changed);
    assert_eq!(d.export_fm(), before);
    assert!(run(&mut d, "redo", Value::Null, true).ok);
    assert_eq!(d.export_fm(), after);
    apply(&mut d, json!({"op":"rectangle","size":[1000,1000]}));
    let noop = run(&mut d, "apply", show, false);
    assert!(noop.ok && noop.events.is_empty());
    assert_ne!(file(&d)["scene"]["groups"][0]["hidden"], true);
}

#[test]
fn scene_hides_one_instance_and_retires_only_the_exploded_wrapper() {
    let mut d = Document::default();
    apply(&mut d, json!({"op":"define_layer","name":"Tiles"}));
    apply(&mut d, json!({"op":"activate_layer","name":"Tiles"}));
    let first = apply(&mut d, json!({"op":"rectangle","size":[1000,1000]}));
    let owner = &first["events"][0]["changes"]["created"][0];
    apply(&mut d, json!({"op":"make_component","target":{"id":owner}}));
    let second = apply(
        &mut d,
        json!({"op":"instance","target":{"id":owner},"origin":[2000,0,0]}),
    );
    let id = &second["events"][0]["changes"]["created"][0];
    apply(&mut d, json!({"op":"activate_layer","name":"Layer 0"}));
    apply(
        &mut d,
        json!({"op":"define_material","name":"Oak","rgb":[150,120,90]}),
    );
    apply(
        &mut d,
        json!({"op":"paint","target":{"id":id},"material":"Oak"}),
    );
    apply(
        &mut d,
        json!({"op":"add_dimension","target":{"id":id},"binding":{"kind":"span","axis":"x"},"offset":[0,250,0]}),
    );
    apply(&mut d, hide(id, true));
    let saved = apply(
        &mut d,
        scene(json!({"kind":"add","name":"Owner only","camera":camera()})),
    );
    let show = scene(json!({"kind":"show","id":saved["results"][0]["id"]}));
    apply(&mut d, hide(id, false));
    let gesture = |d: &mut Document, step: Value| {
        let req = json!({"version":1,"action":"apply","base":d.status().revision,"steps":[step]});
        let r = d.execute_gesture(serde_json::from_value(req).unwrap());
        assert!(r.ok && r.events.len() == 1, "{r:?}");
        json!(r)
    };
    let group = gesture(&mut d, json!({"op":"group_objects","ids":[id],"name":"G"}));
    let root = &group["events"][0]["changes"]["created"][0];
    apply(&mut d, hide(root, true));
    apply(
        &mut d,
        scene(json!({"kind":"add","name":"No wrapper","camera":camera()})),
    );
    apply(&mut d, hide(root, false));
    apply(
        &mut d,
        json!({"op":"set_layer_state","name":"Tiles","locked":true}),
    );
    let locked = d.export_fm();
    let bad = run(&mut d, "apply", show.clone(), false);
    assert!(!bad.ok && bad.events.is_empty());
    assert_eq!(d.export_fm(), locked);
    assert!(run(&mut d, "undo", Value::Null, false).ok);
    let wrapped = d.export_fm();
    let outcome = apply(&mut d, show.clone());
    let event = &outcome["events"][0]["changes"];
    assert_eq!(event["updated"], json!([root]));
    assert_eq!(event["definitions"][0]["placement"], true);
    let f = file(&d);
    assert_ne!(f["scene"]["groups"][0]["hidden"], true);
    assert_eq!(f["scene"]["groups"][1]["children"][0]["hidden"], true);
    assert!(Document::from_fm(&d.export_fm()).is_ok());
    assert!(run(&mut d, "undo", Value::Null, false).ok);
    assert_eq!(d.export_fm(), wrapped);
    let lifted = gesture(&mut d, json!({"op":"ungroup","id":root}));
    assert_eq!(lifted["events"][0]["changes"]["scenes_changed"], true);
    let mut d = Document::from_fm(&d.export_fm()).unwrap();
    let f = file(&d);
    let views = &f["scene"]["named_scenes"]["views"];
    assert_eq!(views[0]["hidden_objects"], json!([id]));
    assert_eq!(views[1]["hidden_objects"], json!([]));
    apply(&mut d, show);
    let mut after = file(&d);
    assert_eq!(
        after["scene"]["groups"][1]
            .as_object_mut()
            .unwrap()
            .remove("hidden"),
        Some(json!(true))
    );
    assert_eq!(after, f);
}

#[test]
fn old_scene_skips_object_visibility_until_update_and_locked_hide_is_atomic() {
    let mut d = Document::default();
    let first = apply(&mut d, json!({"op":"rectangle","size":[1000,1000]}));
    let id = &first["events"][0]["changes"]["created"][0];
    let add = apply(
        &mut d,
        scene(json!({"kind":"add","name":"Old","camera":camera()})),
    );
    let view = &add["results"][0]["id"];
    let show = scene(json!({"kind":"show","id":view}));
    let legacy = String::from_utf8(d.export_fm())
        .unwrap()
        .replace("\"igz_format\":14", "\"igz_format\":13")
        .replace(",\"hidden_objects\":[]", "");
    let mut d = Document::from_fm(legacy.as_bytes()).unwrap();
    assert_eq!(file(&d)["igz_format"], 13);
    apply(&mut d, hide(id, true));
    let result = run(&mut d, "apply", show.clone(), false);
    assert!(result.ok && result.events.is_empty());
    assert_eq!(file(&d)["scene"]["groups"][0]["hidden"], true);
    apply(
        &mut d,
        scene(json!({"kind":"update","id":view,"camera":camera()})),
    );
    assert_eq!(file(&d)["igz_format"], 14);
    apply(&mut d, hide(id, false));
    apply(
        &mut d,
        json!({"op":"edit_objects","targets":[{"id":id}],"edit":{"op":"set_locked","locked":true}}),
    );
    let before = d.export_fm();
    let bad = run(&mut d, "apply", show, false);
    assert!(!bad.ok && bad.events.is_empty());
    assert_eq!(d.export_fm(), before);
}

#[test]
fn unhide_last_skips_restored_objects_and_preserves_scenes_layers_and_redo() {
    let mut d = Document::default();
    let mut ids = vec![];
    for x in [0, 2000, 4000] {
        let made = apply(
            &mut d,
            json!({"op":"rectangle","size":[1000,1000],"origin":[x,0,0]}),
        );
        ids.push(made["events"][0]["changes"]["created"][0].clone());
    }
    apply(&mut d, json!({"op":"define_layer","name":"Tiles"}));
    apply(
        &mut d,
        json!({"op":"edit_objects","targets":[{"id":ids[2]}],"edit":{"op":"assign_layer","layer":"Tiles"}}),
    );
    apply(&mut d, hide(&ids[0], true));
    apply(
        &mut d,
        json!({"op":"edit_objects","targets":[{"id":ids[1]},{"id":ids[2]}],"edit":{"op":"set_hidden","hidden":true}}),
    );
    apply(&mut d, hide(&ids[1], false));
    apply(
        &mut d,
        json!({"op":"set_layer_state","name":"Tiles","visible":false,"locked":true}),
    );
    apply(
        &mut d,
        scene(json!({"kind":"add","name":"Two hidden","camera":camera()})),
    );
    let before = d.export_fm();
    let last = json!({"op":"unhide_objects","last":true});
    let all = json!({"op":"unhide_objects","last":false});
    let req = serde_json::from_value(
        json!({"version":1,"action":"apply","base":d.status().revision,"steps":[all]}),
    )
    .unwrap();
    assert!(!d.execute(Access::OWNER, req).ok);
    assert_eq!(d.export_fm(), before);
    let event = apply(&mut d, last.clone());
    assert_eq!(event["events"][0]["changes"]["updated"], json!([ids[2]]));
    let once = d.export_fm();
    assert_eq!(file(&d)["scene"]["layers"][1]["visible"], false);
    assert_eq!(file(&d)["scene"]["layers"][1]["locked"], true);
    let event = apply(&mut d, last.clone());
    assert_eq!(event["events"][0]["changes"]["updated"], json!([ids[0]]));
    let done = d.status();
    let none = run(&mut d, "apply", all.clone(), false);
    assert_eq!(json!(&none)["results"][0]["count"],0);
    assert!(none.ok && none.events.is_empty());
    assert_eq!(done, d.status());
    assert!(run(&mut d, "undo", Value::Null, false).ok);
    assert_eq!(d.export_fm(), once);
    assert!(run(&mut d, "undo", Value::Null, false).ok);
    assert_eq!(d.export_fm(), before);
    let mut d = Document::from_fm(&before).unwrap();
    let none = run(&mut d, "apply", last, false);
    assert!(none.ok && none.events.is_empty());
    let f = file(&d);
    let result = apply(&mut d, all.clone());
    assert_eq!(
        result["events"][0]["changes"]["updated"],
        json!([ids[0], ids[2]])
    );
    assert_eq!(result["results"][0]["count"], 2);
    let restored = d.export_fm();
    for field in ["layers", "named_scenes", "protos"] {
        assert_eq!(file(&d)["scene"][field], f["scene"][field]);
    }
    assert!(run(&mut d, "undo", Value::Null, false).ok);
    assert_eq!(before, d.export_fm());
    assert!(run(&mut d, "redo", Value::Null, false).ok);
    assert_eq!(restored, d.export_fm());
}

#[test]
fn camera_only_preserves_redo_and_files_cannot_silently_drop_scene_data() {
    let mut d = Document::default();
    let base = d.status().revision;
    let created = apply(
        &mut d,
        scene(json!({"kind":"add","name":"North","camera":camera()})),
    );
    let id = &created["results"][0]["id"];
    apply(
        &mut d,
        scene(json!({"kind":"rename","id":id,"name":"South"})),
    );
    assert!(run(&mut d, "undo", Value::Null, false).ok);
    let before = d.status();
    let bytes = d.export_fm();
    let stale=serde_json::from_value(json!({"version":1,"action":"apply","base":base,"steps":[scene(json!({"kind":"remove","id":id}))]})).unwrap();
    let stale = d.execute_from(
        Access {
            remove: true,
            ..Access::OWNER
        },
        stale,
        &RequestControl::default(),
        &EventSource {
            entry: EventEntry::Workbench,
            ..Default::default()
        },
    );
    assert!(!stale.ok && stale.events.is_empty());
    let noop = run(
        &mut d,
        "apply",
        scene(json!({"kind":"show","id":id})),
        false,
    );
    assert!(noop.ok && noop.events.is_empty());
    assert_eq!(before, d.status());
    assert_eq!(d.export_fm(), bytes);
    assert!(run(&mut d, "redo", Value::Null, false).ok);
    assert_eq!(d.scenes().views[0].name, "South");
    let file: Value = serde_json::from_slice(&bytes).unwrap();
    for (p, v) in [
        ("/igz_format", json!(12)),
        ("/scene/named_scenes/views/0/camera/distance", json!(-1)),
        (
            "/scene/named_scenes/views/0/hidden_layers",
            json!(["Missing"]),
        ),
        (
            "/scene/named_scenes/views/0/cuts",
            json!([{"id":1,"active":true,"frame":true}]),
        ),
    ] {
        let mut bad = file.clone();
        *bad.pointer_mut(p).unwrap() = v;
        assert!(
            Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err(),
            "{p}"
        );
    }
    let mut legacy: Value = serde_json::from_slice(&Document::default().export_fm()).unwrap();
    legacy["scene"]["saved_views"] = json!([{"name":"North","target":[0,0,0]}]);
    assert!(Document::from_fm(&serde_json::to_vec(&legacy).unwrap()).is_err());
}

#[test]
fn capture_restore_reopen_and_no_op_do_not_lose_history() {
    let mut d = Document::default();
    apply(&mut d, json!({"op":"define_layer","name":"Roof"}));
    apply(
        &mut d,
        json!({"op":"set_layer_state","name":"Roof","visible":false}),
    );
    apply(
        &mut d,
        cut(json!({"kind":"place","plane":{"origin":[0,0,0],"normal":[0,0,1]}})),
    );
    apply(&mut d, cut(json!({"kind":"box","lo":[0,0,0],"hi":[3,4,5]})));
    let add = scene(json!({"kind":"add","name":"Floor","camera":camera()}));
    let before = d.export_fm();
    let preview = run(&mut d, "preview", add.clone(), false);
    assert!(preview.ok && preview.events.is_empty(), "{preview:?}");
    assert_eq!(d.export_fm(), before);
    let result = apply(&mut d, add.clone());
    assert_eq!(result["events"][0]["changes"]["scenes_changed"], true);
    let id = &result["results"][0]["id"];
    let show = scene(json!({"kind":"show","id":id}));
    let duplicate = run(&mut d, "apply", add, false);
    assert!(!duplicate.ok);
    let floor = d.export_fm();
    assert_eq!(
        serde_json::from_slice::<Value>(&floor).unwrap()["igz_format"],
        14
    );
    let mut d = Document::from_fm(&floor).unwrap();
    apply(
        &mut d,
        cut(json!({"kind":"activate","id":1,"active":false})),
    );
    apply(&mut d, cut(json!({"kind":"frame","id":2,"shown":false})));
    apply(
        &mut d,
        json!({"op":"set_layer_state","name":"Roof","visible":true,"locked":true}),
    );
    let changed = d.export_fm();
    let r = apply(&mut d, show.clone());
    assert_eq!(r["events"][0]["changes"]["sections_changed"], true);
    assert_eq!(r["events"][0]["changes"]["layers_updated"], json!(["Roof"]));
    assert!(d.sections().iter().all(|s| s.active && s.frame));
    let restored = d.export_fm();
    assert!(run(&mut d, "undo", Value::Null, false).ok);
    assert_eq!(d.export_fm(), changed);
    assert!(run(&mut d, "redo", Value::Null, false).ok);
    assert_eq!(d.export_fm(), restored);
    let before = d.status();
    let noop = run(&mut d, "apply", show, false);
    assert!(noop.ok && noop.events.is_empty());
    assert_eq!(before, d.status());
    assert_eq!(Document::from_fm(&restored).unwrap().export_fm(), restored);
}
#[test]
fn scene_recall_keeps_the_moved_section_and_its_original_binding() {
    let mut d = Document::default();
    apply(
        &mut d,
        cut(json!({"kind":"place","plane":{"origin":[0,0,0],"normal":[0,0,1]}})),
    );
    let id = apply(
        &mut d,
        scene(json!({"kind":"add","name":"First","camera":camera()})),
    )["results"][0]["id"]
        .clone();
    let before = file(&d);
    apply(
        &mut d,
        cut(json!({"kind":"translate","id":1,"delta":[0,0,1]})),
    );
    apply(
        &mut d,
        cut(json!({"kind":"rotate","id":1,"axis":"y","pivot":[0,0,0],"degrees":90})),
    );
    let moved = d.sections()[0].clone();
    assert_eq!(
        file(&d)["scene"]["named_scenes"],
        before["scene"]["named_scenes"]
    );
    apply(
        &mut d,
        cut(json!({"kind":"activate","id":1,"active":false})),
    );
    let mut d = Document::from_fm(&d.export_fm()).unwrap();
    assert!(!d.sections()[0].active);
    apply(&mut d, scene(json!({"kind":"show","id":id})));
    assert_eq!(d.sections(), &[moved]);
}

#[test]
fn forgotten_cut_never_retargets_a_reused_id_and_confirmations_cover_redo() {
    let mut d = Document::default();
    let place = cut(json!({"kind":"place","plane":{"origin":[0,0,0],"normal":[0,0,1]}}));
    apply(&mut d, place.clone());
    let id = apply(
        &mut d,
        scene(json!({"kind":"add","name":"First","camera":camera()})),
    )["results"][0]["id"]
        .clone();
    let original = d.export_fm();
    let reply = run(&mut d, "apply", cut(json!({"kind":"remove","id":1})), true);
    assert!(reply.ok && reply.events[0].changes.scenes_changed);
    let removed = d.export_fm();
    assert!(run(&mut d, "undo", Value::Null, false).ok);
    assert_eq!(d.export_fm(), original);
    assert!(!run(&mut d, "redo", Value::Null, false).ok);
    assert!(run(&mut d, "redo", Value::Null, true).ok);
    assert_eq!(d.export_fm(), removed);
    let mut d = Document::from_fm(&removed).unwrap();
    apply(&mut d, place);
    assert!(d.sections()[0].active && d.sections()[0].id == 1);
    apply(&mut d, scene(json!({"kind":"show","id":id})));
    assert!(!d.sections()[0].active);
    let delete = scene(json!({"kind":"remove","id":id}));
    assert!(!run(&mut d, "apply", delete.clone(), false).ok);
    assert!(run(&mut d, "apply", delete, true).ok);
    assert!(d.scenes().views.is_empty());
    assert!(run(&mut d, "undo", Value::Null, false).ok);
    assert!(!run(&mut d, "redo", Value::Null, false).ok);
    assert_eq!(d.scenes().views.len(), 1);
}

#[test]
fn scene_folder_cycles_bad_lenses_and_external_writes_leave_history_intact() {
    let mut d = Document::default();
    let step = scene(json!({"kind":"add_folder","name":"Parent"}));
    let req = serde_json::from_value(
        json!({"version":1,"action":"apply","base":d.status().revision,"steps":[step]}),
    )
    .unwrap();
    assert!(!d.execute(Access::OWNER, req).ok);
    apply(&mut d, step);
    apply(
        &mut d,
        scene(json!({"kind":"add_folder","name":"Child","parent":"Parent"})),
    );
    let mut invalid = camera();
    invalid["clip_near"] = json!(3.0);
    invalid["clip_far"] = json!(1.0);
    let original = d.export_fm();
    let base = d.status();
    for step in [
        json!({"kind":"move_folder","folder":"Parent","parent":"Child"}),
        json!({"kind":"add","name":"Bad","camera":invalid}),
        json!({"kind":"add","name":"Missing","camera":camera(),"folder":"other"}),
    ] {
        let r = run(&mut d, "apply", scene(step), false);
        assert!(!r.ok && r.events.is_empty());
        assert_eq!(d.status(), base);
        assert_eq!(d.export_fm(), original);
    }
    let a = apply(
        &mut d,
        scene(json!({"kind":"add","name":"A","camera":camera(),"folder":"Child"})),
    )["results"][0]["id"]
        .clone();
    let b = apply(
        &mut d,
        scene(json!({"kind":"add","name":"B","camera":camera()})),
    )["results"][0]["id"]
        .clone();
    apply(
        &mut d,
        scene(json!({"kind":"move","id":b,"parent":"Child","before":a})),
    );
    apply(
        &mut d,
        scene(json!({"kind":"rename_folder","folder":"Child","name":"Inside"})),
    );
    assert_eq!(d.scenes().views[0].name, "B");
    assert!(d
        .scenes()
        .views
        .iter()
        .all(|v| v.folder.as_deref() == Some("Inside")));
    let prior = d.export_fm();
    let remove = scene(json!({"kind":"remove_folder","folder":"Inside"}));
    assert!(!run(&mut d, "apply", remove.clone(), false).ok);
    assert!(run(&mut d, "apply", remove, true).ok);
    let mut reopen = Document::from_fm(&d.export_fm()).unwrap();
    assert!(reopen
        .scenes()
        .views
        .iter()
        .all(|v| v.folder.as_deref() == Some("Parent")));
    apply(
        &mut reopen,
        scene(json!({"kind":"rename","id":a,"name":"New"})),
    );
    assert!(run(&mut d, "undo", Value::Null, false).ok);
    assert_eq!(d.export_fm(), prior);
}
