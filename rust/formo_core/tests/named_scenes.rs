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
    let bytes = d.export_fm();
    for version in [1, 20] {
        reject_field(&bytes, "/igz_format", json!(version));
    }
    reject_field(&bytes, "/scene/units/precision", json!(8));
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

// Native FM checks the original bytes. Re-serializing a Value reorders the
// scene records, so even an unmodified file would fail to open.
fn reject_field(bytes: &[u8], path: &str, value: Value) {
    assert!(Document::from_fm(bytes).is_ok());
    let raw = std::str::from_utf8(bytes).unwrap();
    let mut expected: Value = serde_json::from_slice(bytes).unwrap();
    let (parent, key) = path.rsplit_once('/').unwrap();
    let object = expected
        .pointer_mut(parent)
        .unwrap()
        .as_object_mut()
        .unwrap();
    let (needle, replacement) = match object.insert(key.into(), value.clone()) {
        Some(old) => {
            assert_ne!(old, value, "{path}");
            (format!(r#""{key}":{old}"#), format!(r#""{key}":{value}"#))
        }
        None => {
            let field = parent.rsplit_once('/').unwrap().1;
            let start = format!(r#""{field}":{{"#);
            (start.clone(), format!(r#"{start}"{key}":{value},"#))
        }
    };
    // Watermark panes may repeat the same field. Verify the exact JSON path.
    for (offset, _) in raw.match_indices(&needle) {
        let mut bad = raw.to_owned();
        bad.replace_range(offset..offset + needle.len(), &replacement);
        if serde_json::from_str::<Value>(&bad).unwrap() == expected {
            assert!(Document::from_fm(bad.as_bytes()).is_err(), "{path}");
            return;
        }
    }
    panic!("could not mutate {path}");
}

// Qt Scene + two Group placements of one Mesh, SavedView::capture and
// formats.igz.save_scene(fmt="json"), version 0.6.3.2.
const QT_SCENES: &[u8] = include_bytes!("fixtures/qt-scenes.fm");

#[test]
fn section_layer_hiding_suspends_live_cut_while_scene_captures_effective_cut() {
    use formo_core::model::display::DrawingLimits;
    let mut d = Document::default();
    let visible = |show| json!({"op":"set_layer_state","name":"Cuts","visible":show});
    let add = |name: &str| scene(json!({"kind":"add","name":name,"camera":camera()}));
    apply(&mut d, cut(json!({"kind":"place","plane":{"origin":[0,0,1],"normal":[0,0,1]}})));
    apply(&mut d, cut(json!({"kind":"assign_layer","id":1,"layer":"Cuts","create":true})));
    apply(&mut d, cut(json!({"kind":"frame","id":1,"shown":false})));
    let live = apply(&mut d, add("Section"))["results"][0]["id"].as_str().unwrap().to_owned();
    apply(&mut d, visible(false));
    let hidden = apply(&mut d, add("Whole"))["results"][0]["id"].as_str().unwrap().to_owned();
    let bytes = d.export_fm();
    let mut d = Document::from_fm(&bytes).unwrap();
    d.bind_drawing(DrawingLimits { placements: 4, triangles: 200, edges: 200 }).unwrap();
    let probe = [0., 0., 2.];
    assert!(d.sections()[0].active && !d.sections()[0].frame);
    assert!(d.window_drawing().unwrap().cuts.contains(probe));
    d.with_scene_drawing(&live, |view, planes, _| {
        assert!(planes[0].active && !planes[0].frame);
        assert!(!view.cuts.contains(probe));
    }).unwrap();
    d.with_scene_drawing(&hidden, |view, planes, _| {
        assert!(!planes[0].active);
        assert!(view.cuts.contains(probe));
    }).unwrap();
    assert_eq!(bytes, d.export_fm());
    apply(&mut d, visible(true));
    assert!(!d.window_drawing().unwrap().cuts.contains(probe));
    let before_rename = d.export_fm();
    let rename = json!({"op":"rename_layer","name":"Cuts","new_name":"Sections"});
    let reply = run(&mut d, "apply", rename, false);
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    let changes = &reply.events[0].changes;
    assert!(changes.sections_changed && changes.scenes_changed);
    assert!(changes.topics.contains(&formo_api::EventTopic::Layers));
    assert!(changes.topics.contains(&formo_api::EventTopic::DocumentData));
    let after_rename = d.export_fm();
    assert!(run(&mut d, "undo", Value::Null, false).ok);
    assert_eq!(d.export_fm(), before_rename);
    assert!(run(&mut d, "redo", Value::Null, false).ok);
    assert_eq!(d.export_fm(), after_rename);
    let mut d = Document::from_fm(&after_rename).unwrap();
    d.bind_drawing(DrawingLimits { placements: 4, triangles: 200, edges: 200 }).unwrap();
    assert_eq!(d.sections()[0].layer_name(), "Sections");
    apply(&mut d, scene(json!({"kind":"show","id":hidden})));
    let view = d.window_drawing().unwrap();
    assert!(view.layers.iter().any(|l| l.name == "Sections" && !l.visible));
    apply(&mut d, json!({"op":"set_layer_state","name":"Sections","visible":true}));
    assert!(!d.sections()[0].active);
    assert!(d.window_drawing().unwrap().cuts.contains(probe));
    apply(&mut d, scene(json!({"kind":"show","id":live})));
    assert!(!d.window_drawing().unwrap().cuts.contains(probe));
}

#[test]
fn section_layer_format_is_required_only_for_nondefault_planes() {
    let mut d = Document::default();
    apply(&mut d, json!({"op":"define_layer","name":"Cuts"}));
    apply(
        &mut d,
        cut(json!({"kind":"place","plane":{"origin":[0,0,1],"normal":[0,0,1]}})),
    );
    apply(&mut d, cut(json!({"kind":"box","lo":[0,0,0],"hi":[3,4,5]})));
    let assign =
        |layer: &str| cut(json!({"kind":"assign_layer","id":1,"layer":layer,"create":false}));
    let old = d.export_fm();
    let plain = file(&d);
    assert_eq!(plain["igz_format"], 7);
    assert!(plain.get("content_format").is_none());
    assert!(plain["scene"]["sections"][0].get("layer").is_none());
    let mut d = Document::from_fm(&old).unwrap();
    apply(&mut d, assign("Cuts"));
    let bytes = d.export_fm();
    let saved = file(&d);
    assert_eq!(saved["igz_format"], 41);
    assert_eq!(saved["content_format"], 7);
    assert_eq!(saved["scene"]["sections"][0]["layer"], "Cuts");
    assert_eq!(saved["scene"]["sections"][1], plain["scene"]["sections"][1]);
    for (key, value) in [
        ("/igz_format", json!(42)),
        ("/content_format", json!(41)),
        ("/content_format", json!(1)),
        ("/scene/sections/0/layer", json!("Gone")),
        ("/scene/sections/0/layer", json!("Layer 0")),
    ] {
        reject_field(&bytes, key, value);
    }
    // A downgrade must fail even after stripping the new header field.
    let raw = std::str::from_utf8(&bytes).unwrap();
    let version = r#""igz_format":41,"content_format":7"#;
    let old_text = std::str::from_utf8(&old).unwrap();
    let forged = old_text.replace(r#""igz_format":7"#, version);
    assert_ne!(forged, old_text);
    assert!(Document::from_fm(forged.as_bytes()).is_err());
    for bad in [
        raw.replace(version, r#""igz_format":7"#),
        raw.replace(version, r#""igz_format":41"#),
        raw.replace(r#""id":2,"#, r#""id":2,"layer":"Cuts","#),
    ] {
        assert_ne!(raw, bad);
        assert!(serde_json::from_str::<Value>(&bad).is_ok());
        assert!(Document::from_fm(bad.as_bytes()).is_err());
    }
    let mut opened = Document::from_fm(&bytes).unwrap();
    assert_eq!(opened.export_fm(), bytes);
    apply(&mut opened, assign("Layer 0"));
    assert_eq!(opened.export_fm(), old);
    assert!(run(&mut opened, "undo", Value::Null, false).ok);
    assert_eq!(opened.export_fm(), bytes);
}

#[test]
fn section_layer_preserves_picture_line_and_scene_formats_through_recall() {
    let mut d = Document::default();
    apply(
        &mut d,
        json!({"op":"place_reference_image","name":"Plan","origin":[0,0,0],
            "u":[1,0,0],"v":[0,0.5,0],
            "image":{"pixels":[2,1],"metres":[1,0.5],"rgba":"/wAAfwAA/wA="}}),
    );
    apply(
        &mut d,
        cut(json!({"kind":"place","plane":{"origin":[0,0,1],"normal":[0,0,1]}})),
    );
    apply(
        &mut d,
        cut(json!({"kind":"assign_layer","id":1,"layer":"Cuts","create":true})),
    );
    apply(
        &mut d,
        json!({"op":"set_layer_linetype","name":"Cuts","linetype":"dashed"}),
    );
    let added = apply(
        &mut d,
        scene(json!({"kind":"add","name":"Section","camera":camera()})),
    );
    let id = &added["results"][0]["id"];
    apply(
        &mut d,
        cut(json!({"kind":"activate","id":1,"active":false})),
    );
    apply(
        &mut d,
        json!({"op":"set_layer_state","name":"Cuts","visible":false}),
    );
    let bytes = d.export_fm();
    let saved = file(&d);
    assert_eq!(saved["igz_format"], 41);
    assert_eq!(saved["content_format"], 32);
    assert_eq!(saved["scene_format"], 27);
    assert_eq!(saved["base_format"], 14);
    reject_field(&bytes, "/content_format", json!(33));
    reject_field(&bytes, "/scene_format", json!(28));
    reject_field(&bytes, "/base_format", json!(13));
    reject_field(&bytes, "/scene/named_scenes/views/0/cuts/0/id", json!(2));
    let mut opened = Document::from_fm(&bytes).unwrap();
    assert_eq!(opened.export_fm(), bytes);
    apply(&mut opened, scene(json!({"kind":"show","id":id})));
    assert!(opened.sections()[0].active);
    assert_eq!(opened.sections()[0].layer_name(), "Cuts");
    let restored = file(&opened);
    for key in ["named_scenes", "material_images", "reference_images"] {
        assert_eq!(restored["scene"][key], saved["scene"][key]);
    }
    let after = opened.export_fm();
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
}

#[test]
fn section_layer_does_not_admit_unmapped_qt_planes_or_scene_ids() {
    let mut qt: Value = serde_json::from_slice(QT_SCENES).unwrap();
    assert!(Document::from_fm(&serde_json::to_vec(&qt).unwrap()).is_ok());
    qt["scene"]["saved_views"][0]["section"]["active"] = json!(1);
    assert!(Document::from_fm(&serde_json::to_vec(&qt).unwrap()).is_err());
    qt["scene"]["saved_views"][0]["section"]["active"] = Value::Null;
    qt["scene"]["section_planes"] = json!([{"uid":1,"point":[0,0,1],"normal":[0,0,1]}]);
    assert!(Document::from_fm(&serde_json::to_vec(&qt).unwrap()).is_err());
}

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
fn qt_scene_without_section_keeps_live_switches_for_preview_and_recall() {
    use formo_core::model::display::DrawingLimits;
    let mut input: Value = serde_json::from_slice(QT_SCENES).unwrap();
    let first = &mut input["scene"]["saved_views"][0];
    first.as_object_mut().unwrap().remove("section");
    first["style"]["section_fill"] = json!(false);
    first["style"]["model_linetypes"] = json!(false);
    let mut d = Document::from_fm(&serde_json::to_vec(&input).unwrap()).unwrap();
    apply(
        &mut d,
        cut(json!({"kind":"place","plane":{"origin":[0,0,1],"normal":[0,0,1]}})),
    );
    apply(
        &mut d,
        cut(json!({"kind":"assign_layer","id":1,"layer":"Cuts","create":true})),
    );
    apply(
        &mut d,
        scene(json!({"kind":"modeling_aids","aids":{
            "show_section_planes":false,"show_section_cuts":false
        }})),
    );
    let before = d.export_fm();
    let mut d = Document::from_fm(&before).unwrap();
    d.bind_drawing(DrawingLimits {
        placements: 20,
        edges: 1000,
        triangles: 1000,
    })
    .unwrap();
    let views = &d.scenes().views;
    let omitted = views[0].id.clone();
    let explicit = views[1].id.clone();
    let mut expected = views[0].aids;
    expected.show_section_planes = false;
    expected.show_section_cuts = false;
    assert!(!expected.show_section_fill && !expected.model_linetypes);
    assert!(d.scenes().aids.show_section_fill && d.scenes().aids.model_linetypes);
    let plane = d.sections()[0].clone();
    assert!(plane.active && plane.frame);
    d.with_scene_drawing(&omitted, |drawing, rows, _| {
        assert_eq!(drawing.aids, expected);
        assert_eq!(rows[0], plane);
        assert!(drawing.cuts.contains([0., 0., 2.]));
    })
    .unwrap();
    assert_eq!(d.export_fm(), before);
    apply(&mut d, scene(json!({"kind":"show","id":omitted})));
    assert_eq!(d.scenes().aids, expected);
    assert_eq!(d.sections()[0], plane);
    let after = d.export_fm();
    assert!(run(&mut d, "undo", Value::Null, false).ok);
    assert_eq!(d.export_fm(), before);
    let mut reopened = Document::from_fm(&after).unwrap();
    assert_eq!(reopened.export_fm(), after);
    // A present section with active:null explicitly clears the current cut.
    apply(&mut reopened, scene(json!({"kind":"show","id":explicit})));
    assert!(!reopened.sections()[0].active);
    assert!(reopened.scenes().aids.show_section_planes && reopened.scenes().aids.show_section_cuts);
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
    let data = file(&d);
    assert_eq!(data["igz_format"], 19);
    assert_eq!(
        data["scene"]["named_scenes"]["animation"]["transition"],
        1.25
    );
    let reopened = Document::from_fm(&saved).unwrap();
    assert_eq!(reopened.export_fm(), saved);
    reject_field(&saved, "/igz_format", json!(18));
    reject_field(&saved, "/scene/named_scenes/animation/pause", json!(61.0));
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
    let path = "/scene/named_scenes/watermarks";
    let key = deck["images"].as_object().unwrap().keys().next().unwrap();
    reject_field(&bytes, "/igz_format", json!(17));
    reject_field(
        &bytes,
        &format!("{path}/panes/3/marks/0/opacity"),
        json!(101),
    );
    reject_field(&bytes, &format!("{path}/images/{key}"), json!("bad"));
    reject_field(
        &bytes,
        &format!("{path}/panes/1/marks/0/image_key"),
        json!("unknown"),
    );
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
    let normal = d.export_fm();
    reject_field(&normal, "/igz_format", json!(16));
    reject_field(
        &normal,
        "/scene/named_scenes/views/1/aids/section_cut_width",
        json!(21.0),
    );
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
    reject_field(&after, "/igz_format", json!(15));
    reject_field(
        &after,
        "/scene/named_scenes/views/0/style/shadow/vector",
        json!([0., 0., 1.]),
    );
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
    let bytes = d.export_fm();
    let opened = Document::from_fm(&bytes).unwrap();
    assert_eq!(file(&opened), updated);
    for (key, value) in [
        ("xray_opacity", json!(0)),
        ("watermarks", json!([])),
        ("background", json!([0, 0, -0.5])),
    ] {
        reject_field(&bytes, &format!("{path}/{key}"), value);
    }
    reject_field(&bytes, "/igz_format", json!(14));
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
    let bytes = d.export_fm();
    for invalid in [json!([id, id]), json!(["stale"])] {
        reject_field(&bytes, mask, invalid);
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
    for (p, v) in [
        ("/igz_format", json!(12)),
        ("/scene/named_scenes/views/0/camera/distance", json!(-1.0)),
        (
            "/scene/named_scenes/views/0/hidden_layers",
            json!(["Missing"]),
        ),
        (
            "/scene/named_scenes/views/0/cuts",
            json!([{"id":1,"active":true,"frame":true}]),
        ),
    ] {
        reject_field(&bytes, p, v);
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

// This file retains its Qt dimension style and permits key reordering.
// Prove the re-encoded control before changing one field at a time.
fn reject_qt_field(bytes: &[u8], path: &str, value: Value) {
    let mut doc: Value = serde_json::from_slice(bytes).unwrap();
    let control = serde_json::to_vec(&doc).unwrap();
    assert!(Document::from_fm(&control).is_ok(), "{path}");
    let (parent, field) = path.rsplit_once('/').unwrap();
    let row = doc.pointer_mut(parent).unwrap().as_object_mut().unwrap();
    assert_ne!(row.insert(field.to_owned(), value.clone()), Some(value));
    assert!(Document::from_fm(&serde_json::to_vec(&doc).unwrap()).is_err(), "{path}");
}

fn qt_plane_input() -> Value {
    let mut input: Value = serde_json::from_slice(QT_SCENES).unwrap();
    input["scene"]["section_planes"] = json!([{
        "point":[2,0,0],"normal":[1,0,0],"uid":43,"name":"East","symbol":"E"
    }]);
    input["scene"]["saved_views"][0]["section"]["active"] = json!(43);
    input
}

#[test]
fn qt_sections_scene_activates_a_plane_by_uid_after_native_reopen() {
    let bytes = serde_json::to_vec(&qt_plane_input()).unwrap();
    let imported = Document::from_fm(&bytes).unwrap();
    let saved = imported.export_fm();
    let mut d = Document::from_fm(&saved).unwrap();
    assert_eq!(d.export_fm(), saved);
    let plane = &d.sections()[0];
    assert_eq!(plane.id, 43);
    assert!(!plane.active && plane.frame);
    let plan = d.scenes().views[0].id.clone();
    apply(&mut d, scene(json!({"kind":"show","id":plan})));
    assert!(d.sections()[0].active);
    assert!(run(&mut d, "undo", Value::Null, false).ok);
    assert_eq!(d.export_fm(), saved);
}

fn qt_pair_input() -> Value {
    let mut input = qt_plane_input();
    input["scene"]["section_boxes"] = json!([{
        "lo":[0,-1,-1],"hi":[4,4,1],"uid":7,"name":"Bay"
    }]);
    input["scene"]["saved_views"][0]["section"]["box"] = json!(7);
    input
}

fn qt_reopened(input: &Value) -> Document {
    let d = Document::from_fm(&serde_json::to_vec(input).unwrap()).unwrap();
    let saved = d.export_fm();
    let reopened = Document::from_fm(&saved).unwrap();
    assert_eq!(reopened.export_fm(), saved);
    reopened
}

fn qt_bind_drawing(d: &mut Document) {
    d.bind_drawing(formo_core::model::display::DrawingLimits {
        placements: 20,
        edges: 1000,
        triangles: 1000,
    })
    .unwrap();
}

#[test]
fn qt_sections_model_only_defaults_and_independent_global_switches() {
    let mut input = qt_pair_input();
    let model = input["scene"].as_object_mut().unwrap();
    for key in [
        "saved_views",
        "scene_folders",
        "scene_folder_parents",
        "scene_animation",
        "display_style",
        "shadows",
    ] {
        model.remove(key);
    }
    let bare = qt_reopened(&input);
    assert_eq!(bare.scenes().aids.section_fill_color, [0.35, 0.37, 0.41]);
    assert_eq!(file(&bare)["igz_format"], 42);
    assert_eq!(file(&bare)["content_format"], 17);
    assert_eq!(file(&bare)["scene"]["sections"][0]["after_plane"], true);
    reject_qt_field(&bare.export_fm(), "/igz_format", json!(41));
    reject_qt_field(&bare.export_fm(), "/scene/sections/1/after_plane", json!(true));
    assert!(bare.scenes().views.is_empty());
    let rows = bare.sections();
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].id, rows[1].id), (7, 43));
    assert!(rows[0].active && !rows[1].active);
    assert!(rows
        .iter()
        .all(|s| s.frame && s.color.is_none() && s.layer.is_none()));
    assert_eq!(rows[1].pattern, formo_api::SectionFill::Solid);
    assert_eq!(rows[1].spacing, None);
    assert_eq!(rows[1].layer_name(), "Layer 0");
    assert!(bare.scenes().aids.show_section_planes && bare.scenes().aids.show_section_cuts);

    let mut empty = input.clone();
    empty["scene"]["section_view"] = json!({});
    assert_eq!(qt_reopened(&empty).export_fm(), bare.export_fm());
    empty["scene"]["section_planes"] = json!([]);
    empty["scene"]["section_boxes"] = json!([]);
    let no_cuts = qt_reopened(&empty);
    assert!(no_cuts.sections().is_empty());
    assert_eq!(file(&no_cuts)["igz_format"], 1);
    assert!(no_cuts.scenes().aids.show_section_planes && no_cuts.scenes().aids.show_section_cuts);

    input["scene"]["section_planes"][0]["active"] = json!(true);
    input["scene"]["section_planes"][0]["hidden"] = json!(true);
    input["scene"]["section_boxes"][0]["hidden"] = json!(true);
    for (switches, planes, cuts) in [
        (json!({"planes_hidden":true}), false, true),
        (json!({"cuts_hidden":true}), true, false),
        (
            json!({"planes_hidden":true,"cuts_hidden":true}),
            false,
            false,
        ),
    ] {
        input["scene"]["section_view"] = switches;
        let mut d = qt_reopened(&input);
        assert_eq!(file(&d)["igz_format"], 42);
        assert_eq!(file(&d)["content_format"], 17);
        assert!(d.sections().iter().all(|s| s.active && !s.frame));
        assert_eq!(d.scenes().aids.show_section_planes, planes);
        assert_eq!(d.scenes().aids.show_section_cuts, cuts);
        qt_bind_drawing(&mut d);
        let visible = d.window_drawing().unwrap().cuts;
        assert!(visible.contains([1., 0., 0.]));
        assert_eq!(visible.contains([3., 0., 0.]), !cuts);
        assert_eq!(visible.contains([-1., 0., 0.]), !cuts);
    }
}

#[test]
fn qt_sections_fill_and_geometry_keep_exact_values_and_style_defaults() {
    let mut input = qt_pair_input();
    input["scene"]["section_boxes"][0]["fill"] = json!({"pattern":"cross"});
    input["scene"]["section_planes"][0]["fill"] =
        json!({"pattern":"hatch","color":[1,0,0],"spacing":0.125});
    let d = qt_reopened(&input);
    let rows = d.sections();
    assert_eq!(rows[0].pattern, formo_api::SectionFill::Cross);
    assert_eq!(rows[0].spacing, Some(0.05));
    assert_eq!(rows[0].color, None);
    assert_eq!(rows[1].pattern, formo_api::SectionFill::Hatch);
    assert_eq!(rows[1].spacing, Some(0.125));
    assert_eq!(rows[1].color, Some([255, 0, 0]));
    let native = file(&d);
    let saved = &native["scene"]["sections"];
    assert_eq!(saved[0]["name"], "Bay");
    assert_eq!(
        saved[0]["shape"],
        json!({"kind":"box","lo":[0.,-1.,-1.],"hi":[4.,4.,1.]})
    );
    assert_eq!(saved[1]["name"], "East");
    assert_eq!(
        saved[1]["shape"],
        json!({"kind":"plane","symbol":"E",
        "plane":{"origin":[2.,0.,0.],"normal":[1.,0.,0.]}})
    );
    let control = file(&Document::from_fm(QT_SCENES).unwrap());
    for key in [
        "groups",
        "protos",
        "layers",
        "dimension_style",
        "ifc_namespace",
    ] {
        assert_eq!(native["scene"][key], control["scene"][key], "{key}");
    }
}

#[test]
fn qt_sections_recall_matches_each_kind_by_uid_but_keeps_live_geometry_and_frames() {
    let mut input = qt_pair_input();
    let model = &mut input["scene"];
    model["section_planes"][0]["active"] = json!(true);
    model["section_planes"].as_array_mut().unwrap().push(json!({
        "point":[0,1,0],"normal":[0,-1,0],"uid":19,"name":"North","symbol":"N"
    }));
    model["section_boxes"][0]["active"] = json!(false);
    model["section_boxes"].as_array_mut().unwrap().push(json!({
        "lo":[0,-1,-1],"hi":[6,6,2],"uid":12,"name":"Outer"
    }));
    model["saved_views"][0]["section"]["active"] = json!(19);
    model["saved_views"][0]["section"]["planes_shown"] = json!(false);
    let mut d = qt_reopened(&input);
    let plan = d.scenes().views[0].id.clone();
    let street = d.scenes().views[1].id.clone();
    assert_eq!(
        d.sections().iter().map(|s| s.id).collect::<Vec<_>>(),
        [7, 12, 19, 43]
    );
    assert!(d.sections()[1].active && d.sections()[3].active);
    let original = file(&d);
    let view = &original["scene"]["named_scenes"]["views"][0];
    assert_eq!(view["cuts"], json!([]));
    assert_eq!(
        view["qt_display"]["section"],
        input["scene"]["saved_views"][0]["section"]
    );
    for id in [7, 19] {
        apply(&mut d, cut(json!({"kind":"frame","id":id,"shown":false})));
    }
    apply(
        &mut d,
        cut(json!({"kind":"translate","id":19,"delta":[0,1,0]})),
    );
    let before = d.export_fm();
    let mut d = Document::from_fm(&before).unwrap();
    qt_bind_drawing(&mut d);
    let mut expected = d.sections().to_vec();
    for row in &mut expected {
        row.active = matches!(row.id, 7 | 19);
    }
    d.with_scene_drawing(&plan, |drawing, rows, _| {
        assert_eq!(rows, expected.as_slice());
        assert!(!drawing.aids.show_section_planes && drawing.aids.show_section_cuts);
        assert!(!drawing.cuts.contains([1., 1.5, 0.]));
        assert!(drawing.cuts.contains([3., 3., 0.]));
        assert!(!drawing.cuts.contains([5., 3., 0.]));
    })
    .unwrap();
    assert_eq!(d.export_fm(), before);
    apply(&mut d, scene(json!({"kind":"show","id":plan})));
    assert_eq!(d.sections(), expected.as_slice());
    assert!(!d.sections()[0].frame && !d.sections()[2].frame);
    assert!(!d.scenes().aids.show_section_planes && d.scenes().aids.show_section_cuts);
    let recalled = d.export_fm();
    assert!(run(&mut d, "undo", Value::Null, false).ok);
    assert_eq!(d.export_fm(), before);
    assert!(run(&mut d, "redo", Value::Null, false).ok);
    assert_eq!(d.export_fm(), recalled);
    let mut reopened = Document::from_fm(&recalled).unwrap();
    apply(&mut reopened, scene(json!({"kind":"show","id":street})));
    assert!(reopened.sections().iter().all(|s| !s.active));
    assert!(!reopened.sections()[0].frame && !reopened.sections()[2].frame);
    assert_eq!(
        file(&reopened)["scene"]["named_scenes"]["views"],
        original["scene"]["named_scenes"]["views"]
    );
}

#[test]
fn qt_sections_omitted_section_preserves_both_kinds_while_null_clears_both() {
    let mut input = qt_pair_input();
    let model = &mut input["scene"];
    model["section_planes"][0]["active"] = json!(true);
    model["section_boxes"][0]["hidden"] = json!(true);
    model["section_view"] = json!({"planes_hidden":true,"cuts_hidden":true});
    model["saved_views"][0]
        .as_object_mut()
        .unwrap()
        .remove("section");
    let mut d = qt_reopened(&input);
    assert_eq!(file(&d)["igz_format"], 42);
    let plan = d.scenes().views[0].id.clone();
    let street = d.scenes().views[1].id.clone();
    let initial = d.sections().to_vec();
    assert!(initial.iter().all(|s| s.active));
    apply(&mut d, scene(json!({"kind":"show","id":plan})));
    assert_eq!(d.sections(), initial.as_slice());
    assert!(!d.scenes().aids.show_section_planes && !d.scenes().aids.show_section_cuts);
    apply(&mut d, scene(json!({"kind":"show","id":street})));
    assert!(d.sections().iter().all(|s| !s.active));
    assert!(!d.sections()[0].frame && d.sections()[1].frame);
    assert!(d.scenes().aids.show_section_planes && d.scenes().aids.show_section_cuts);
}

#[test]
fn qt_sections_layer_masks_suspend_an_active_uid_until_the_layer_is_visible() {
    let mut input = qt_plane_input();
    input["scene"]["section_planes"][0]["layer"] = json!("Roof");
    let mut d = qt_reopened(&input);
    let plan = d.scenes().views[0].id.clone();
    let before = d.export_fm();
    qt_bind_drawing(&mut d);
    let probe = [3., 1., 0.];
    d.with_scene_drawing(&plan, |drawing, rows, _| {
        assert!(rows[0].active && rows[0].frame);
        assert_eq!(rows[0].layer_name(), "Roof");
        assert!(drawing.aids.show_section_cuts && drawing.cuts.contains(probe));
    })
    .unwrap();
    assert_eq!(d.export_fm(), before);
    apply(&mut d, scene(json!({"kind":"show","id":plan})));
    assert!(d.sections()[0].active);
    assert!(d.window_drawing().unwrap().cuts.contains(probe));
    let masked = d.export_fm();
    let mut reopened = Document::from_fm(&masked).unwrap();
    qt_bind_drawing(&mut reopened);
    assert!(reopened.sections()[0].active);
    apply(
        &mut reopened,
        json!({"op":"set_layer_state","name":"Roof","visible":true}),
    );
    assert!(!reopened.window_drawing().unwrap().cuts.contains(probe));
    assert!(run(&mut reopened, "undo", Value::Null, false).ok);
    assert_eq!(reopened.export_fm(), masked);
}

#[test]
fn qt_sections_removal_forgets_only_the_retired_kind_before_uid_reuse() {
    for plane in [true, false] {
        let mut input = qt_pair_input();
        let model = &mut input["scene"];
        let (p, b) = if plane { (2, 1) } else { (1, 2) };
        model["section_planes"][0]["uid"] = json!(p);
        model["section_boxes"][0]["uid"] = json!(b);
        for view in model["saved_views"].as_array_mut().unwrap() {
            view["section"]["active"] = json!(p);
            view["section"]["box"] = json!(b);
        }
        let mut d = qt_reopened(&input);
        let before = d.export_fm();
        let remove = cut(json!({"kind":"remove","id":2}));
        assert!(!run(&mut d, "apply", remove.clone(), false).ok);
        assert_eq!(d.export_fm(), before);
        let reply = run(&mut d, "apply", remove, true);
        assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
        assert!(reply.events[0].changes.scenes_changed && reply.events[0].changes.sections_changed);
        let removed = d.export_fm();
        for view in file(&d)["scene"]["named_scenes"]["views"]
            .as_array()
            .unwrap()
        {
            assert_eq!(view["cuts"], json!([]));
            let section = &view["qt_display"]["section"];
            if plane {
                assert_eq!(section.get("active"), Some(&Value::Null));
                assert_eq!(section["box"], 1);
            } else {
                assert_eq!(section["active"], 1);
                assert!(section.get("box").is_none());
            }
        }
        assert!(run(&mut d, "undo", Value::Null, false).ok);
        assert_eq!(d.export_fm(), before);
        assert!(!run(&mut d, "redo", Value::Null, false).ok);
        assert!(run(&mut d, "redo", Value::Null, true).ok);
        assert_eq!(d.export_fm(), removed);
        let mut reopened = Document::from_fm(&removed).unwrap();
        let replacement = if plane {
            json!({"kind":"place","plane":{"origin":[1,0,0],"normal":[0,1,0]}})
        } else {
            json!({"kind":"box","lo":[0,0,0],"hi":[1,1,1]})
        };
        apply(&mut reopened, cut(replacement));
        assert_eq!(reopened.sections()[1].id, 2);
        assert!(reopened.sections()[1].active);
        let plan = reopened.scenes().views[0].id.clone();
        apply(&mut reopened, scene(json!({"kind":"show","id":plan})));
        assert!(reopened.sections()[0].active && !reopened.sections()[1].active);
    }
}

#[test]
fn qt_sections_version_guards_uid_references_and_forbids_mixed_encodings() {
    for layered in [false, true] {
        for (plane, box_cut) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut input = qt_pair_input();
            if layered {
                input["scene"]["section_planes"][0]["layer"] = json!("Roof");
            }
            let scene_cut = &mut input["scene"]["saved_views"][0]["section"];
            if !plane {
                scene_cut["active"] = Value::Null;
            }
            if !box_cut {
                scene_cut.as_object_mut().unwrap().remove("box");
            }
            if !plane && !box_cut {
                // With no links and IDs already in clipping order, no extension is needed.
                input["scene"]["section_boxes"][0]["uid"] = json!(47);
            }
            let d = qt_reopened(&input);
            let native = file(&d);
            let bytes = d.export_fm();
            let outer = if plane || box_cut {
                42
            } else if layered {
                41
            } else {
                20
            };
            assert_eq!(native["igz_format"], outer);
            if outer == 20 {
                assert!(native.get("content_format").is_none());
                continue;
            }
            assert_eq!(native["content_format"], 20);
            for key in ["section_planes", "section_boxes"] {
                reject_qt_field(
                    &bytes,
                    &format!("/scene/{key}"),
                    input["scene"][key].clone(),
                );
            }
            reject_qt_field(
                &bytes,
                "/igz_format",
                json!(if outer == 42 { 41 } else { 42 }),
            );
            reject_qt_field(&bytes, "/content_format", json!(7));
            let mut downgrade = native.clone();
            downgrade["igz_format"] = json!(20);
            downgrade.as_object_mut().unwrap().remove("content_format").unwrap();
            assert!(Document::from_fm(&serde_json::to_vec(&downgrade).unwrap()).is_err());
            if plane && box_cut {
                let path = "/scene/named_scenes/views/0/qt_display/section";
                for (key, bad) in [("active", 7), ("active", 44), ("box", 43), ("box", 8)] {
                    reject_qt_field(&bytes, &format!("{path}/{key}"), json!(bad));
                }
                reject_qt_field(
                    &bytes,
                    "/scene/named_scenes/views/0/cuts",
                    json!([{"id":7,"active":true,"frame":true}]),
                );
            }
        }
    }
}

#[test]
fn qt_sections_reject_invalid_or_lossy_model_fields_without_skipping_rows() {
    let input = qt_pair_input();
    let plane = &input["scene"]["section_planes"][0];
    let block = &input["scene"]["section_boxes"][0];
    let cases = [
        ("section_planes", json!([plane, plane])),
        ("section_boxes", json!([block, block])),
        ("section_planes/0/uid", json!(7)),
        ("section_planes/0/uid", json!(0)),
        ("section_planes/0/uid", json!(4294967296_u64)),
        ("section_planes/0/uid", json!("43")),
        ("section_planes/0/uid", json!(true)),
        ("section_planes/0/name", json!("")),
        ("section_planes/0/symbol", json!(" ")),
        ("section_planes/0/point", json!([16777216.25, 0, 0])),
        ("section_planes/0/normal", json!([0, 0, 0])),
        ("section_planes/0/normal", json!([2, 0, 0])),
        ("section_planes/0/layer", json!("Gone")),
        ("section_planes/0/layer", Value::Null),
        ("section_planes/0/hidden", Value::Null),
        ("section_planes/0/active", json!(1)),
        ("section_planes/0/fill", json!({"pattern":"future"})),
        ("section_planes/0/fill", json!({"color":[0.5,0,0]})),
        ("section_planes/0/fill", json!({"color":[1,0,0,1]})),
        ("section_planes/0/fill", json!({"spacing":0.00001})),
        ("section_planes/0/fill", json!({"future":true})),
        ("section_boxes/0/layer", json!("Roof")),
        ("section_boxes/0/hi", json!([0, 4, 1])),
        ("section_boxes/0/lo", json!([3.999, -1, -1])),
        ("section_boxes/0/hidden", json!("false")),
        ("section_boxes/0/future", json!({"keep":1})),
        ("section_view", json!({"planes_hidden":1})),
        ("section_view", json!({"cuts_hidden":null})),
        ("section_view", json!({"future":true})),
        ("section_view", Value::Null),
        ("named_scenes", json!({"views":[],"folders":[]})),
        (
            "sections",
            file(&qt_reopened(&input))["scene"]["sections"].clone(),
        ),
    ];
    for (key, value) in cases {
        let mut bad = input.clone();
        let (parent, field) = key.rsplit_once('/').unwrap_or(("", key));
        let path = if parent.is_empty() {
            "/scene".to_owned()
        } else {
            format!("/scene/{parent}")
        };
        bad.pointer_mut(&path).unwrap()[field] = value;
        assert!(
            Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err(),
            "{key}"
        );
    }
    for (table, key) in [
        ("section_planes", "uid"),
        ("section_planes", "symbol"),
        ("section_planes", "name"),
        ("section_boxes", "hi"),
        ("section_boxes", "uid"),
        ("section_boxes", "name"),
    ] {
        let mut bad = input.clone();
        bad["scene"][table][0].as_object_mut().unwrap().remove(key);
        assert!(
            Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err(),
            "{table}/{key}"
        );
    }
    let raw = serde_json::to_string(&input).unwrap();
    for number in ["1e400", "NaN"] {
        let bad = raw.replace(r#""point":[2,0,0]"#, &format!(r#""point":[{number},0,0]"#));
        assert_ne!(bad, raw);
        assert!(Document::from_fm(bad.as_bytes()).is_err());
    }
}

#[test]
fn qt_sections_reject_multiple_active_rows_even_with_unique_uids() {
    for table in ["section_planes", "section_boxes"] {
        let mut input = qt_pair_input();
        let rows = input["scene"][table].as_array_mut().unwrap();
        if table == "section_planes" {
            rows[0]["active"] = json!(true);
        }
        let mut second = rows[0].clone();
        second["uid"] = json!(55);
        second["name"] = json!("Other");
        if table == "section_planes" {
            second["symbol"] = json!("N");
        }
        rows.push(second);
        assert!(
            Document::from_fm(&serde_json::to_vec(&input).unwrap()).is_err(),
            "{table}"
        );
        input["scene"][table][1]["active"] = json!(false);
        assert_eq!(qt_reopened(&input).sections().len(), 3);
    }
}

#[test]
fn qt_sections_reject_missing_mistyped_dangling_and_wrong_kind_view_references() {
    let input = qt_pair_input();
    for (key, value) in [
        ("active", json!(44)),
        ("active", json!(7)),
        ("active", json!(true)),
        ("active", json!("43")),
        ("active", json!(43.5)),
        ("active", json!(0)),
        ("box", json!(8)),
        ("box", json!(43)),
        ("box", json!("7")),
        ("box", Value::Null),
        ("planes_shown", json!(1)),
        ("cuts_shown", Value::Null),
        ("future", json!(true)),
    ] {
        let mut bad = input.clone();
        bad["scene"]["saved_views"][0]["section"][key] = value;
        assert!(
            Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err(),
            "{key}"
        );
    }
    for key in ["active", "planes_shown", "cuts_shown"] {
        let mut bad = input.clone();
        bad["scene"]["saved_views"][0]["section"]
            .as_object_mut()
            .unwrap()
            .remove(key);
        assert!(
            Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err(),
            "{key}"
        );
    }
    let mut bad = input.clone();
    bad["scene"]["saved_views"][0]["section"] = Value::Null;
    assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
}

fn qt_hidden_layer(name: &str, parent: Option<&str>) -> Value {
    let edit = formo_api::LayerFolderEdit::CreateLayerHiddenInScenes {
        name: name.into(),
        parent: parent.map(str::to_owned),
    };
    json!({"op":"edit_layer_folder","edit":edit})
}

fn qt_layer_views() -> Value {
    let mut input = qt_plane_input();
    let model = &mut input["scene"];
    model["layer_folders"] = json!(["Building", "Details"]);
    model["layer_folder_parents"] = json!({"Details":"Building"});
    model["layers"][1]["folder"] = json!("Building");
    model["groups"][0]["layer"] = json!("Roof");
    model["section_planes"][0]["layer"] = json!("Roof");
    // Plan records a cut and an existing layer mask. Street has style only.
    let views = model["saved_views"].as_array_mut().unwrap();
    views[1].as_object_mut().unwrap().remove("section");
    views.push(json!({"name":"Camera","target":[0,1,2],"distance":20.0,"pitch":0.2,"yaw":1.0}));
    views.push(
        json!({"name":"Section","target":[0,1,2],"distance":20.0,"pitch":0.2,"yaw":1.0,
        "hidden_layers":[],"section":{"active":null,"planes_shown":false,"cuts_shown":true}}),
    );
    input
}

#[test]
fn qt_scene_layer_creation_extends_only_existing_masks_including_sparse_views() {
    let mut input = qt_layer_views();
    input["scene"]["active_layer"] = json!("Roof");
    let mut d = qt_reopened(&input);
    let before = d.export_fm();
    let mut expected = file(&d);
    assert_eq!(expected["igz_format"], 43);
    assert_eq!(expected["layer_content_format"], 42);
    assert_eq!(expected["content_format"], 20);
    let model = &mut expected["scene"];
    let views = model["named_scenes"]["views"].as_array_mut().unwrap();
    assert_eq!(views[0]["hidden_layers"], json!(["Roof"]));
    views[0]["hidden_layers"] = json!(["Detail", "Roof"]);
    for view in &mut views[1..] {
        assert_eq!(view["hidden_layers"], json!([]));
        view["hidden_layers"] = json!(["Detail"]);
    }
    model["layers"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"Detail","folder":"Details"}));
    apply(&mut d, qt_hidden_layer("Detail", Some("Details")));
    // This also checks the live layer state, active pencil, cameras, scene IDs,
    // section UIDs, folder order and the original shared occurrences.
    assert_eq!(file(&d), expected);
    assert!(d.layer_usage().held.contains("Detail"));
    assert!(!d.layer_usage().used.contains("Detail"));
    let saved = d.export_fm();
    assert!(run(&mut d, "undo", Value::Null, false).ok);
    assert_eq!(d.export_fm(), before);
    assert!(run(&mut d, "redo", Value::Null, false).ok);
    assert_eq!(d.export_fm(), saved);
    assert_eq!(Document::from_fm(&saved).unwrap().export_fm(), saved);
}

#[test]
fn qt_scene_layer_reopen_rename_and_recall_keep_instance_and_cut_targets() {
    let mut d = qt_reopened(&qt_layer_views());
    apply(&mut d, qt_hidden_layer("Detail", None));
    let saved = d.export_fm();
    let mut d = Document::from_fm(&saved).unwrap();
    let original = file(&d);
    let groups = &original["scene"]["groups"];
    assert!(groups[0]["component"].as_bool().unwrap());
    assert_eq!(groups[0]["layer"], "Roof");
    assert_eq!(groups[0]["proto"], groups[1]["proto"]);
    apply(
        &mut d,
        json!({"op":"rename_layer","name":"Detail","new_name":"Windows"}),
    );
    apply(
        &mut d,
        json!({"op":"assign_layer","target":{"id":groups[1]["uid"]},"layer":"Windows"}),
    );
    let mut expected_groups = (*groups).clone();
    expected_groups[1]["layer"] = json!("Windows");
    let earlier = file(&d)["scene"]["named_scenes"]["views"].clone();
    assert_eq!(earlier[0]["hidden_layers"], json!(["Roof", "Windows"]));
    for view in &earlier.as_array().unwrap()[1..] {
        assert_eq!(view["hidden_layers"], json!(["Windows"]));
    }

    // Ordinary creation, folder creation and template import never opt into
    // this per-command behavior. A later scene captures the live view.
    apply(&mut d, json!({"op":"define_layer","name":"Ordinary"}));
    apply(
        &mut d,
        json!({"op":"edit_layer_folder","edit":{"kind":"create_layer","name":"Nested","parent":"Details"}}),
    );
    let template = json!({"ingetrazo_layers":1,"layers":[{"name":"Office"}]});
    apply(
        &mut d,
        json!({"op":"import_layer_template","text":template.to_string()}),
    );
    assert_eq!(file(&d)["scene"]["named_scenes"]["views"], earlier);
    apply(
        &mut d,
        scene(json!({"kind":"add","name":"Later","camera":camera()})),
    );
    let saved = d.export_fm();
    let mut d = Document::from_fm(&saved).unwrap();
    assert_eq!(d.export_fm(), saved);
    let views = file(&d)["scene"]["named_scenes"]["views"].clone();
    assert_eq!(views[4]["hidden_layers"], json!([]));
    let show = |i: usize| scene(json!({"kind":"show","id":views[i]["id"]}));
    apply(&mut d, show(0));
    let plan = file(&d);
    assert_eq!(plan["scene"]["groups"][0]["hidden"], true);
    assert_eq!(plan["scene"]["layers"][1]["visible"], false);
    assert_eq!(plan["scene"]["layers"][2]["visible"], false);
    assert!(d.sections()[0].active);
    assert_eq!(d.sections()[0].id, 43);
    apply(&mut d, show(1));
    let street = file(&d);
    assert!(street["scene"]["layers"][1].get("visible").is_none());
    assert_eq!(street["scene"]["layers"][2]["visible"], false);
    assert!(d.sections()[0].active);
    apply(
        &mut d,
        json!({"op":"set_layer_state","name":"Windows","visible":true}),
    );
    apply(&mut d, show(2));
    assert_eq!(file(&d)["scene"]["layers"][2]["visible"], false);
    assert!(d.sections()[0].active);
    apply(&mut d, show(3));
    assert!(!d.sections()[0].active);
    apply(&mut d, show(4));
    let final_model = file(&d);
    assert!(final_model["scene"]["layers"][2].get("visible").is_none());
    assert_eq!(final_model["scene"]["named_scenes"]["views"], views);
    assert_eq!(final_model["scene"]["groups"], expected_groups);
    assert_eq!(final_model["scene"]["protos"], original["scene"]["protos"]);
    let bytes = d.export_fm();
    assert_eq!(Document::from_fm(&bytes).unwrap().export_fm(), bytes);
}

#[test]
fn qt_scene_layer_creation_without_saved_views_matches_ordinary_creation() {
    let mut input: Value = serde_json::from_slice(QT_SCENES).unwrap();
    let model = input["scene"].as_object_mut().unwrap();
    for key in [
        "saved_views",
        "display_style",
        "scene_folders",
        "scene_folder_parents",
        "scene_animation",
    ] {
        model.remove(key);
    }
    let mut special = qt_reopened(&input);
    let mut normal = qt_reopened(&input);
    apply(&mut special, qt_hidden_layer("Later", None));
    apply(&mut normal, json!({"op":"define_layer","name":"Later"}));
    assert_eq!(special.export_fm(), normal.export_fm());
    assert!(special.scenes().views.is_empty());
    assert!(special.layer_usage().held.is_empty());
    assert_eq!(file(&special)["igz_format"], 1);
}
