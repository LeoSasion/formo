// SPDX-License-Identifier: GPL-3.0-or-later
//! Qt's independent paper pens must survive FM, template and history changes.
use formo_api::{EventEntry, EventSource, Reply};
use formo_core::model::{Access, Document, RequestControl};
use serde_json::{json, Value};

fn qt() -> Value {
    serde_json::from_slice(include_bytes!("fixtures/qt-scenes.fm")).unwrap()
}

fn open(input: &Value) -> Document {
    Document::from_fm(&serde_json::to_vec(input).unwrap()).unwrap()
}

fn saved(doc: &Document) -> Value {
    let bytes = doc.export_fm();
    assert_eq!(Document::from_fm(&bytes).unwrap().export_fm(), bytes);
    serde_json::from_slice(&bytes).unwrap()
}

fn reject(file: &Value, case: &str) {
    assert!(
        Document::from_fm(&serde_json::to_vec(file).unwrap()).is_err(),
        "{case}"
    );
}

fn request(doc: &mut Document, action: &str, steps: Value) -> Reply {
    let req = json!({"version":1,"base":doc.status().revision,"action":action,"steps":steps});
    let r = doc.execute_from(
        Access::OWNER,
        serde_json::from_value(req).unwrap(),
        &RequestControl::default(),
        &EventSource {
            entry: EventEntry::Workbench,
            ..Default::default()
        },
    );
    assert!(r.ok, "{r:?}");
    r
}

fn set(doc: &mut Document, name: &str, pen: &str, mm: Option<f64>) {
    let r = request(
        doc,
        "apply",
        json!([{"op":"set_layer_pen","name":name,"pen":pen,"mm":mm}]),
    );
    assert_eq!(r.events.len(), 1, "{r:?}");
}

fn wrapped(mut prior: Value) -> Value {
    prior["pen_content_format"] = prior["igz_format"].clone();
    prior["igz_format"] = json!(47);
    prior
}

#[test]
fn layer_pens_format_native_default_only_reset_and_history_return_original_bytes() {
    for (pen, key, width) in [("normal", "lineweight", 0.05), ("cut", "cut_weight", 5.)] {
        let mut doc = Document::default();
        let before = doc.export_fm();
        let mut prior = saved(&doc);
        assert_eq!(prior["igz_format"], 1);
        assert!(prior["scene"].get("layers").is_none());
        prior["scene"]["layers"] = json!([{"name":"Layer 0"}]);
        prior["scene"]["layers"][0][key] = json!(width);
        set(&mut doc, "Layer 0", pen, Some(width));
        assert_eq!(saved(&doc), wrapped(prior));
        let text = String::from_utf8(doc.export_fm()).unwrap();
        let downgraded = text.replace(
            r#""igz_format":47,"pen_content_format":1"#,
            r#""igz_format":1"#,
        );
        assert_ne!(text, downgraded);
        assert!(Document::from_fm(downgraded.as_bytes()).is_err());

        let mut doc = Document::from_fm(text.as_bytes()).unwrap();
        set(&mut doc, "Layer 0", pen, None);
        assert_eq!(doc.export_fm(), before);
        let revision = doc.status();
        let r = request(
            &mut doc,
            "apply",
            json!([{"op":"set_layer_pen","name":"Layer 0","pen":pen,"mm":null}]),
        );
        assert!(r.events.is_empty());
        assert_eq!(doc.status(), revision);
        request(&mut doc, "undo", json!([]));
        assert_eq!(doc.export_fm(), text.as_bytes());
        request(&mut doc, "redo", json!([]));
        assert_eq!(doc.export_fm(), before);
    }
}

fn layered() -> Value {
    let mut f = qt();
    let s = &mut f["scene"];
    s["layers"][0]["printable"] = json!(false);
    s["layers"][1]["color"] = json!([0.5, 0.625, 0.75, 0.25]);
    s["layers"][1]["opacity"] = json!(0.725);
    s["layers"][1]["folder"] = json!("Details");
    s["layer_folders"] = json!(["Exterior", "Details"]);
    s["layer_folder_parents"] = json!({"Details":"Exterior"});
    s["layers"][1]["hatch"] = json!("brick");
    s["bricks"] = json!({"brick":[290.,140.,71.,8.,12.]});
    s["section_planes"] = json!([
        {"uid":43,"name":"East","symbol":"E","normal":[1,0,0],"point":[2,0,0],"layer":"Roof","active":true},
        {"uid":19,"name":"North","symbol":"N","normal":[0,-1,0],"point":[0,1,0]}
    ]);
    s["saved_views"][0]["section"] = json!({"active":19,"cuts_shown":true,"planes_shown":false});
    f
}

#[test]
fn layer_pens_format_qt_model_keeps_mixed_resources_and_returns_to_fm46() {
    let mut input = layered();
    let prior = saved(&open(&input));
    assert_eq!(prior["igz_format"], 46);
    assert_eq!(prior["opacity_content_format"], 45);
    assert_eq!(prior["brick_content_format"], 44);
    assert_eq!(prior["print_content_format"], 43);
    assert_eq!(prior["layer_content_format"], 42);
    assert_eq!(prior["content_format"], 20);
    let mut expected = wrapped(prior.clone());
    for file in [&mut input, &mut expected] {
        file["scene"]["layers"][0]["lineweight"] = json!(0.125);
        file["scene"]["layers"][1]["cut_weight"] = json!(0.7);
        file["scene"]["layers"][1]["lineweight"] = json!(0.35);
    }
    // A rounded Qt default is elided only after the original input proof.
    input["scene"]["layers"][0]["opacity"] = json!(1.0);
    let doc = open(&input);
    assert_eq!(saved(&doc), expected);
    let template: Value = serde_json::from_str(&doc.export_layer_template().unwrap()).unwrap();
    assert_eq!(template["layers"], expected["scene"]["layers"]);
    let mut doc = Document::from_fm(&doc.export_fm()).unwrap();
    set(&mut doc, "Roof", "normal", None);
    expected["scene"]["layers"][1]
        .as_object_mut()
        .unwrap()
        .remove("lineweight");
    assert_eq!(saved(&doc), expected);
    set(&mut doc, "Layer 0", "normal", None);
    expected["scene"]["layers"][0]
        .as_object_mut()
        .unwrap()
        .remove("lineweight");
    assert_eq!(saved(&doc), expected);
    set(&mut doc, "Roof", "cut", None);
    assert_eq!(saved(&doc), prior);
}

#[test]
fn layer_pens_format_refuses_forged_wrappers_or_unversioned_fields() {
    let mut input = layered();
    let mut old = saved(&open(&input));
    input["scene"]["layers"][1]["cut_weight"] = json!(0.333);
    old["scene"]["layers"][1]["cut_weight"] = json!(0.333);
    let good = saved(&open(&input));
    assert_eq!(saved(&open(&good)), good);
    reject(&old, "cut pen in unwrapped FM46");
    for (key, n) in [
        ("igz_format", 48),
        ("pen_content_format", 0),
        ("pen_content_format", 47),
        ("pen_content_format", 45),
        ("opacity_content_format", 44),
        ("brick_content_format", 43),
        ("print_content_format", 42),
        ("layer_content_format", 41),
        ("content_format", 1),
    ] {
        let mut bad = good.clone();
        bad[key] = json!(n);
        reject(&bad, key);
    }
    let mut bad = good.clone();
    bad.as_object_mut().unwrap().remove("pen_content_format");
    reject(&bad, "missing header");
    let mut bad = good.clone();
    bad["scene"]["layers"][1]
        .as_object_mut()
        .unwrap()
        .remove("cut_weight");
    reject(&bad, "empty FM47 envelope");
    for key in ["saved_views", "section_planes", "layer_folders"] {
        let mut bad = good.clone();
        bad["scene"][key] = input["scene"][key].clone();
        reject(&bad, key);
    }
}

#[test]
fn layer_pens_format_qt_default_layer_standalone_and_legacy_identity() {
    let mut input = qt();
    let s = &mut input["scene"];
    for key in [
        "saved_views",
        "scene_folders",
        "scene_folder_parents",
        "display_style",
        "scene_animation",
        "layers",
    ] {
        s.as_object_mut().unwrap().remove(key);
    }
    let prior = saved(&open(&input));
    assert_eq!(prior["igz_format"], 1);
    assert!(prior["scene"].get("layers").is_none());
    for key in ["lineweight", "cut_weight"] {
        input["scene"]["layers"] = json!([{"name":"Layer 0"}]);
        input["scene"]["layers"][0][key] = json!(1);
        let mut expected = wrapped(prior.clone());
        expected["scene"]["layers"] = json!([{"name":"Layer 0"}]);
        expected["scene"]["layers"][0][key] = json!(1.0);
        let mut doc = open(&input);
        assert_eq!(saved(&doc), expected);
        for field in ["opacity", "printable", "linetype"] {
            let mut bad = expected.clone();
            bad["scene"]["layers"][0][field] = match field {
                "opacity" => json!(0.5),
                "printable" => json!(false),
                _ => json!("dashed"),
            };
            reject(&bad, field);
        }
        set(
            &mut doc,
            "Layer 0",
            if key == "lineweight" { "normal" } else { "cut" },
            None,
        );
        assert_eq!(saved(&doc), prior);
        let mut bad = input.clone();
        bad["scene"]
            .as_object_mut()
            .unwrap()
            .remove("dimension_style");
        reject(&bad, "missing Qt identity");
    }
}

#[test]
fn layer_pens_format_rejects_malformed_widths_in_both_dialects() {
    let mut source = qt();
    source["scene"]["layers"][0]["lineweight"] = json!(0.777);
    let native = saved(&open(&source));
    for file in [source, native] {
        assert_eq!(saved(&open(&file))["igz_format"], 47);
        for key in ["lineweight", "cut_weight"] {
            for value in [
                Value::Null,
                json!("0.7"),
                json!(true),
                json!({}),
                json!([]),
                json!(0),
                json!(0.049),
                json!(5.001),
                json!(0.5551),
            ] {
                let mut bad = file.clone();
                bad["scene"]["layers"][1][key] = value;
                reject(&bad, key);
            }
        }
        let text = file.to_string();
        for splice in [
            r#""lineweight":0.777,"lineweight":0.777"#,
            r#""lineweight":1e999"#,
        ] {
            let bad = text.replacen(r#""lineweight":0.777"#, splice, 1);
            assert_ne!(bad, text);
            assert!(Document::from_fm(bad.as_bytes()).is_err());
        }
    }
}
