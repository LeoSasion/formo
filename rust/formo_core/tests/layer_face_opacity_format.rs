// SPDX-License-Identifier: GPL-3.0-or-later
//! Sparse Qt layer opacity and the native FM 46 envelope. Layer colour
//! alpha and the opacity of placed reference images have separate meanings.
use formo_api::{EventEntry, EventSource};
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

fn reject(input: &Value, label: &str) {
    assert!(
        Document::from_fm(&serde_json::to_vec(input).unwrap()).is_err(),
        "{label}"
    );
}

fn apply(doc: &mut Document, step: Value) {
    let request = json!({"version":1,"action":"apply","base":doc.status().revision,"steps":[step]});
    let r = doc.execute_from(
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

fn set(doc: &mut Document, name: &str, opacity: f64) {
    apply(
        doc,
        json!({"op":"set_layer_face_opacity","name":name,"opacity":opacity}),
    );
}

fn wrapped(mut prior: Value, index: usize, opacity: f64) -> Value {
    prior["opacity_content_format"] = prior["igz_format"].clone();
    prior["igz_format"] = json!(46);
    prior["scene"]["layers"][index]["opacity"] = json!(opacity);
    prior
}

#[test]
fn layer_face_opacity_format_native_default_only_and_color_alpha_are_independent() {
    let mut doc = Document::default();
    let original = doc.export_fm();
    let mut prior = saved(&doc);
    assert_eq!(prior["igz_format"], 1);
    assert!(prior["scene"].get("layers").is_none());
    set(&mut doc, "Layer 0", 0.1);
    prior["scene"]["layers"] = json!([{"name":"Layer 0"}]);
    assert_eq!(saved(&doc), wrapped(prior, 0, 0.1));
    let text = String::from_utf8(doc.export_fm()).unwrap();
    // Keep every unrelated byte, including native key order, unchanged.
    let old = text.replace(
        r#""igz_format":46,"opacity_content_format":1"#,
        r#""igz_format":1"#,
    );
    assert_ne!(old, text);
    assert!(Document::from_fm(old.as_bytes()).is_err());
    let mut doc = Document::from_fm(text.as_bytes()).unwrap();
    set(&mut doc, "Layer 0", 1.);
    assert_eq!(doc.export_fm(), original);

    let alpha = |alpha: u8| json!({"op":"set_layer_opacity","name":"Layer 0","fallback_rgb":[22,33,44],"alpha":alpha});
    apply(&mut doc, alpha(51));
    let rgba = saved(&doc);
    assert_eq!(rgba["igz_format"], 1);
    set(&mut doc, "Layer 0", 0.999987625);
    assert_eq!(saved(&doc), wrapped(rgba, 0, 0.999987625));
    apply(&mut doc, alpha(102));
    let changed = saved(&doc);
    let row = &changed["scene"]["layers"][0];
    assert_eq!(row["opacity"], 0.999987625);
    assert_eq!(row["color"][3], 102. / 255.);
    let mut doc = Document::from_fm(&doc.export_fm()).unwrap();
    set(&mut doc, "Layer 0", 1.);
    let final_file = saved(&doc);
    assert_eq!(final_file["igz_format"], 1);
    assert_eq!(final_file["scene"]["layers"][0]["color"], row["color"]);
}

#[test]
fn layer_face_opacity_format_qt_accepts_rounded_one_then_elides_only_the_default() {
    let mut input = qt();
    let scene = &mut input["scene"];
    scene.as_object_mut().unwrap().remove("layers");
    scene["saved_views"][0]
        .as_object_mut()
        .unwrap()
        .remove("hidden_layers");
    let prior = saved(&open(&input));
    input["scene"]["layers"] = json!([{"name":"Layer 0","opacity":1.0}]);
    assert_eq!(saved(&open(&input)), prior);
    let mut expected = prior;
    expected["scene"]["layers"] = json!([{"name":"Layer 0"}]);
    input["scene"]["layers"][0]["opacity"] = json!(0.375);
    assert_eq!(saved(&open(&input)), wrapped(expected, 0, 0.375));

    let mut input = qt();
    let prior = saved(&open(&input));
    input["scene"]["layers"][1]["opacity"] = json!(1);
    input["scene"]["layers"][0]["opacity"] = json!(0.333);
    let result = saved(&open(&input));
    assert_eq!(result, wrapped(prior, 0, 0.333));
    let mut bad = result;
    bad["scene"]["layers"][1]["opacity"] = json!(1.0);
    reject(&bad, "native noncanonical default beside a valid opacity");
}

fn layered() -> Value {
    let mut f = qt();
    let scene = &mut f["scene"];
    scene["layer_folders"] = json!(["Exterior", "Details"]);
    scene["layer_folder_parents"] = json!({"Details":"Exterior"});
    scene["layers"][0]["printable"] = json!(false);
    scene["layers"][1]["folder"] = json!("Details");
    scene["layers"][1]["color"] = json!([0.5, 0.625, 0.75, 0.25]);
    scene["layers"][1]["hatch"] = json!("brick");
    scene["bricks"] = json!({"brick":[290.,140.,71.,8.,12.]});
    scene["section_planes"] = json!([
        {"uid":43,"name":"East","symbol":"E","normal":[1,0,0],"point":[2,0,0],"layer":"Roof","active":true},
        {"uid":19,"name":"North","symbol":"N","normal":[0,-1,0],"point":[0,1,0]}
    ]);
    scene["saved_views"][0]["section"] =
        json!({"active":19,"cuts_shown":true,"planes_shown":false});
    f
}

#[test]
fn layer_face_opacity_format_keeps_nested_headers_and_downgrades_after_last_reset() {
    let mut input = layered();
    let prior = saved(&open(&input));
    assert_eq!(prior["igz_format"], 45);
    assert_eq!(prior["brick_content_format"], 44);
    assert_eq!(prior["print_content_format"], 43);
    assert_eq!(prior["layer_content_format"], 42);
    assert_eq!(prior["content_format"], 20);
    input["scene"]["layers"][1]["opacity"] = json!(0.75);
    let result = saved(&open(&input));
    assert_eq!(result, wrapped(prior.clone(), 1, 0.75));
    let mut doc = open(&result);
    set(&mut doc, "Layer 0", 0.45);
    set(&mut doc, "Roof", 1.);
    assert_eq!(saved(&doc), wrapped(prior.clone(), 0, 0.45));
    set(&mut doc, "Layer 0", 1.);
    assert_eq!(saved(&doc), prior);

    let mut downgraded = prior;
    downgraded["scene"]["layers"][1]["opacity"] = json!(0.75);
    reject(&downgraded, "non-default opacity in FM45");
    for (key, value) in [
        ("igz_format", 47),
        ("opacity_content_format", 46),
        ("opacity_content_format", 0),
        ("opacity_content_format", 44),
        ("brick_content_format", 43),
        ("print_content_format", 42),
        ("layer_content_format", 41),
        ("content_format", 1),
    ] {
        let mut bad = result.clone();
        bad[key] = json!(value);
        reject(&bad, key);
    }
    let mut bad = result.clone();
    bad.as_object_mut()
        .unwrap()
        .remove("opacity_content_format");
    reject(&bad, "missing inner header");
    let mut bad = result.clone();
    bad["scene"]["layers"][1]
        .as_object_mut()
        .unwrap()
        .remove("opacity");
    reject(&bad, "empty FM46 header");
    for key in ["layer_folders", "section_planes", "saved_views"] {
        let mut bad = result.clone();
        bad["scene"][key] = input["scene"][key].clone();
        reject(&bad, key);
    }
}

#[test]
fn layer_face_opacity_format_v1_requires_qt_identity_and_a_clean_native_inner_header() {
    let mut input = qt();
    for key in [
        "saved_views",
        "scene_folders",
        "scene_folder_parents",
        "display_style",
        "scene_animation",
    ] {
        input["scene"].as_object_mut().unwrap().remove(key);
    }
    let prior = saved(&open(&input));
    assert_eq!(prior["igz_format"], 1);
    input["scene"]["layers"][1]["opacity"] = json!(0.55);
    let native = saved(&open(&input));
    assert_eq!(native, wrapped(prior, 1, 0.55));
    for (field, value) in [
        ("linetype", json!("dashed")),
        ("printable", json!(false)),
        ("folder", json!("A")),
    ] {
        let mut bad = native.clone();
        bad["scene"]["layers"][1][field] = value;
        reject(&bad, field);
    }
    let mut bad = native;
    bad["scene"]["bricks"] = json!({"brick":[290,140,71,10]});
    reject(&bad, "missing brick envelope");
    input["scene"]
        .as_object_mut()
        .unwrap()
        .remove("dimension_style");
    reject(&input, "missing Qt identity");
}

#[test]
fn layer_face_opacity_format_refuses_invalid_values_in_both_dialects() {
    let mut input = qt();
    input["scene"]["layers"][0]["opacity"] = json!(0.625);
    let native = saved(&open(&input));
    for source in [input, native] {
        assert_eq!(saved(&open(&source))["igz_format"], 46);
        for value in [
            Value::Null,
            json!(false),
            json!("0.2"),
            json!([]),
            json!({}),
            json!(0),
            json!(0.09999),
            json!(1.00001),
        ] {
            let mut bad = source.clone();
            bad["scene"]["layers"][1]["opacity"] = value;
            reject(&bad, "invalid opacity beside valid row");
        }
        let text = source.to_string();
        for splice in [r#""opacity":0.625,"opacity":0.625"#, r#""opacity":1e999"#] {
            let bad = text.replacen(r#""opacity":0.625"#, splice, 1);
            assert_ne!(bad, text);
            assert!(Document::from_fm(bad.as_bytes()).is_err());
        }
    }
}
