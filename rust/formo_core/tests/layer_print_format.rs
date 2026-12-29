// SPDX-License-Identifier: GPL-3.0-or-later
//! Qt's sparse printable flag and the independent native FM 44 header.
use formo_api::{EventEntry, EventSource};
use formo_core::model::{Access, Document, RequestControl};
use serde_json::{json, Value};

fn qt() -> Value {
    serde_json::from_slice(include_bytes!("fixtures/qt-scenes.fm")).unwrap()
}

fn open(input: &Value) -> Document {
    Document::from_fm(&serde_json::to_vec(input).unwrap()).unwrap()
}

fn saved(d: &Document) -> Value {
    let bytes = d.export_fm();
    let reopened = Document::from_fm(&bytes).unwrap();
    assert_eq!(reopened.export_fm(), bytes);
    serde_json::from_slice(&bytes).unwrap()
}

fn reject(input: &Value, case: &str) {
    assert!(
        Document::from_fm(&serde_json::to_vec(input).unwrap()).is_err(),
        "{case}"
    );
}

fn apply(d: &mut Document, step: Value) {
    let request = json!({"version":1,"action":"apply","base":d.status().revision,"steps":[step]});
    let r = d.execute_from(
        Access::OWNER,
        serde_json::from_value(request).unwrap(),
        &RequestControl::default(),
        &EventSource {
            entry: EventEntry::Workbench,
            ..Default::default()
        },
    );
    assert!(r.ok && r.events.len() == 1, "{r:?}");
}

fn model(folders: bool, cuts: bool) -> Value {
    let mut f = qt();
    let s = &mut f["scene"];
    s["groups"][0]["layer"] = json!("Roof");
    if folders {
        s["layer_folders"] = json!(["Roof", "Detail", "Empty"]);
        s["layer_folder_parents"] = json!({"Detail":"Roof"});
        s["layers"][1]["folder"] = json!("Detail");
    }
    if cuts {
        s["section_planes"] = json!([
            {"uid":43,"name":"East","symbol":"E","normal":[1,0,0],"point":[2,0,0],"layer":"Roof","active":true},
            {"uid":19,"name":"North","symbol":"N","normal":[0,-1,0],"point":[0,1,0]}
        ]);
        s["section_boxes"] = json!([
            {"uid":12,"name":"Outer","lo":[0,-1,-1],"hi":[6,6,2]},
            {"uid":7,"name":"Bay","lo":[0,-1,-1],"hi":[4,4,1],"active":false}
        ]);
        s["saved_views"][0]["section"] =
            json!({"active":19,"box":7,"cuts_shown":true,"planes_shown":false});
    }
    f
}

// Compare the whole file, including the shared definition, view masks and
// material records, against the same model without the printing change.
fn wrapped(mut prior: Value, indices: &[usize]) -> Value {
    let version = prior["igz_format"].take();
    prior["print_content_format"] = version;
    prior["igz_format"] = json!(44);
    for &i in indices {
        prior["scene"]["layers"][i]["printable"] = json!(false);
    }
    prior
}

#[test]
fn layer_print_format_qt_flags_preserve_folders_cut_ids_and_visibility() {
    for (folders, cuts, inner) in [
        (false, false, 20),
        (true, false, 43),
        (false, true, 42),
        (true, true, 43),
    ] {
        let control = model(folders, cuts);
        let prior = saved(&open(&control));
        assert_eq!(prior["igz_format"], inner);
        assert!(prior.get("print_content_format").is_none());
        assert_eq!(prior["scene"]["layers"], control["scene"]["layers"]);
        if folders {
            assert_eq!(prior["layer_content_format"], if cuts { 42 } else { 20 });
        }
        if cuts {
            assert_eq!(prior["content_format"], 20);
        }
        reject(&wrapped(prior.clone(), &[]), "empty print wrapper");
        for indices in [&[0usize][..], &[1], &[0, 1]] {
            let mut input = control.clone();
            for &i in indices {
                input["scene"]["layers"][i]["printable"] = json!(false);
            }
            let result = saved(&open(&input));
            assert_eq!(result, wrapped(prior.clone(), indices));
            // Qt-origin files accept key reordering. Mutations below must
            // fail for their contents, not because we reserialized JSON.
            assert_eq!(saved(&open(&result)), result);
            let mut stripped = prior.clone();
            stripped["scene"]["layers"] = result["scene"]["layers"].clone();
            reject(&stripped, "nonprinting layer in a pre-44 native file");
        }
    }
}

#[test]
fn layer_print_format_default_only_and_independent_layer_flags() {
    let mut plain = qt();
    let scene = &mut plain["scene"];
    scene.as_object_mut().unwrap().remove("layers");
    scene["saved_views"][0]
        .as_object_mut()
        .unwrap()
        .remove("hidden_layers");
    let mut prior = saved(&open(&plain));
    assert!(prior["scene"].get("layers").is_none());
    prior["scene"]["layers"] = json!([{"name":"Layer 0"}]);
    plain["scene"]["layers"] = json!([{"name":"Layer 0","printable":false}]);
    assert_eq!(saved(&open(&plain)), wrapped(prior, &[0]));

    for flag in ["locked", "visible", "active_layer"] {
        let mut input = model(true, true);
        if flag == "active_layer" {
            input["scene"][flag] = json!("Roof");
        } else {
            input["scene"]["layers"][1][flag] = json!(flag == "locked");
        }
        let prior = saved(&open(&input));
        input["scene"]["layers"][1]["printable"] = json!(false);
        let mut d = open(&input);
        assert_eq!(saved(&d), wrapped(prior, &[1]));
        if flag == "active_layer" {
            let plan = d.scenes().views[0].id.clone();
            apply(
                &mut d,
                json!({"op":"edit_scene","edit":{"kind":"show","id":plan}}),
            );
            let after = saved(&d);
            assert_eq!(after["scene"]["layers"][1]["visible"], false);
            assert_eq!(after["scene"]["layers"][1]["printable"], false);
        }
    }
}

#[test]
fn layer_print_format_qt_requires_canonical_fields_and_identity() {
    let mut base = model(true, true);
    base["scene"]["layers"][1]["printable"] = json!(false);
    let _ = open(&base);
    for value in [
        Value::Null,
        json!(0),
        json!(1),
        json!({}),
        json!([]),
        json!("false"),
        json!(true),
    ] {
        let mut bad = base.clone();
        bad["scene"]["layers"][0]["printable"] = value;
        reject(&bad, "invalid printable value beside a valid one");
    }
    let text = serde_json::to_string(&base).unwrap();
    let duplicate = text.replace(
        r#""printable":false"#,
        r#""printable":false,"printable":false"#,
    );
    assert_ne!(text, duplicate);
    assert!(Document::from_fm(duplicate.as_bytes()).is_err());
    for key in ["future_style", "print", "Printable"] {
        let mut bad = base.clone();
        bad["scene"]["layers"][1][key] = json!(false);
        reject(&bad, key);
    }
    let mut bad = qt();
    for key in [
        "saved_views",
        "scene_folders",
        "scene_folder_parents",
        "display_style",
        "scene_animation",
    ] {
        bad["scene"].as_object_mut().unwrap().remove(key);
    }
    bad["scene"]["layers"][1]["printable"] = json!(false);
    let plain = saved(&open(&bad));
    assert_eq!(plain["igz_format"], 44);
    assert_eq!(plain["print_content_format"], 1);
    bad["scene"]
        .as_object_mut()
        .unwrap()
        .remove("dimension_style");
    reject(&bad, "missing Qt marker");
    let mut bad = base.clone();
    bad["scene"]["layer_folders"] = json!((0..129).map(|i| format!("F{i}")).collect::<Vec<_>>());
    reject(&bad, "excess folders");
    let mut bad = base;
    bad["scene"]["layers"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"x".repeat(121),"printable":false}));
    reject(&bad, "overlong layer name");
}

#[test]
fn layer_print_format_cannot_hide_legacy_tables_or_forge_inner_headers() {
    let mut input = model(true, true);
    input["scene"]["layers"][1]["printable"] = json!(false);
    let good = saved(&open(&input));
    assert_eq!(saved(&open(&good)), good);
    for (field, value) in [
        ("igz_format", json!(43)),
        ("igz_format", json!(45)),
        ("print_content_format", json!(0)),
        ("print_content_format", json!(42)),
        ("print_content_format", json!(44)),
        ("print_content_format", json!(256)),
        ("print_content_format", json!("43")),
        ("print_content_format", Value::Null),
        ("layer_content_format", json!(41)),
        ("content_format", json!(7)),
    ] {
        let mut bad = good.clone();
        bad[field] = value;
        reject(&bad, field);
    }
    let mut bad = good.clone();
    bad.as_object_mut().unwrap().remove("print_content_format");
    reject(&bad, "missing inner header");
    for field in [
        "layer_folders",
        "layer_folder_parents",
        "section_planes",
        "section_boxes",
        "saved_views",
    ] {
        let mut bad = good.clone();
        bad["scene"][field] = input["scene"][field].clone();
        reject(&bad, field);
    }
    let mut bad = good;
    bad["scene"]["layers"][1]["linetype"] = json!("dashed");
    reject(&bad, "unversioned line style in FM 44");
}

fn print_step(name: &str, printable: bool) -> Value {
    json!({"op":"set_layer_print","layers":[name],"printable":printable})
}

#[test]
fn layer_print_format_native_default_layer_round_trip_and_edit() {
    let mut d = Document::default();
    let original = d.export_fm();
    apply(&mut d, print_step("Layer 0", false));
    let native = saved(&d);
    let text = String::from_utf8(d.export_fm()).unwrap();
    assert_eq!(native["igz_format"], 44);
    assert_eq!(native["print_content_format"], 1);
    assert_eq!(
        native["scene"]["layers"],
        json!([{"name":"Layer 0","printable":false}])
    );
    let mut reopened = Document::from_fm(&d.export_fm()).unwrap();
    apply(&mut reopened, print_step("Layer 0", true));
    assert_eq!(reopened.export_fm(), original);
    apply(&mut d, json!({"op":"rectangle","size":[3.,2.]}));
    assert_eq!(saved(&d)["scene"]["layers"], native["scene"]["layers"]);

    // Without a Qt identity marker, even a stripped header that is otherwise
    // a canonical native v1 byte stream must fail to load.
    let bad = text.replace(
        r#""igz_format":44,"print_content_format":1"#,
        r#""igz_format":1"#,
    );
    assert_ne!(bad, text);
    assert!(Document::from_fm(bad.as_bytes()).is_err());
}

#[test]
fn layer_print_format_native_wraps_folder_section_image_and_drafting_headers() {
    let mut d = Document::default();
    for step in [
        json!({"op":"edit_layer_folder","edit":{"kind":"create","name":"Notes"}}),
        json!({"op":"place_reference_image","name":"Plan","origin":[0,0,0],
        "u":[1,0,0],"v":[0,0.5,0],
        "image":{"pixels":[2,1],"metres":[1,0.5],"rgba":"/wAAfwAA/wA="}}),
        json!({"op":"edit_section","edit":{"kind":"place","plane":{"origin":[0,0,1],"normal":[0,0,1]}}}),
        json!({"op":"edit_section","edit":{"kind":"assign_layer","id":1,"layer":"Cuts","create":true}}),
        json!({"op":"set_layer_linetype","name":"Cuts","linetype":"dashed"}),
    ] {
        apply(&mut d, step);
    }
    let before = d.export_fm();
    let prior = saved(&d);
    apply(&mut d, print_step("Cuts", false));
    let result = saved(&d);
    assert_eq!(result, wrapped(prior, &[1]));
    assert_eq!(result["print_content_format"], 43);
    assert_eq!(result["layer_content_format"], 41);
    assert_eq!(result["content_format"], 32);
    assert_eq!(result["scene_format"], 27);
    let text = String::from_utf8(d.export_fm()).unwrap();
    for (key, value) in [
        ("print_content_format", 41),
        ("layer_content_format", 42),
        ("content_format", 33),
        ("scene_format", 28),
        ("base_format", 13),
    ] {
        let original = format!(r#""{key}":{}"#, result[key]);
        let bad = text.replacen(&original, &format!(r#""{key}":{value}"#), 1);
        assert_ne!(text, bad);
        assert!(Document::from_fm(bad.as_bytes()).is_err(), "{key}");
    }
    let mut reopened = Document::from_fm(text.as_bytes()).unwrap();
    apply(&mut reopened, print_step("Cuts", true));
    assert_eq!(reopened.export_fm(), before);
}
