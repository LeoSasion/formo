// SPDX-License-Identifier: GPL-3.0-or-later
//! Scene-wide piece sizes, the sparse Qt v1 source and the native FM 45 gate.
use formo_api::{BrickSize, EventEntry, EventSource, HatchPattern};
use formo_core::model::{Access, Document, RequestControl};
use serde_json::{json, Value};

fn qt() -> Value {
    serde_json::from_slice(include_bytes!("fixtures/qt-scenes.fm")).unwrap()
}

fn library() -> Value {
    json!({
        "brick":[290.0,140.0,71.0,8.0,12.0],
        "block":[390.0,190.0,190.0,10.0],
        "hollow":[250.0,80.0,170.0,10.0],
        "perforated":[330.0,180.0,190.0,10.0],
        "cored":[290.0,140.0,90.0,10.0],
        "aac":[600.0,250.0,200.0,3.0]
    })
}

fn open(input: &Value) -> Document {
    Document::from_fm(&serde_json::to_vec(input).unwrap()).unwrap()
}

fn saved(doc: &Document) -> Value {
    let bytes = doc.export_fm();
    let reopened = Document::from_fm(&bytes).unwrap();
    assert_eq!(reopened.brick_library(), doc.brick_library());
    assert_eq!(reopened.export_fm(), bytes);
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

fn import(doc: &mut Document, template: Value) {
    apply(
        doc,
        json!({"op":"import_layer_template","text":template.to_string()}),
    );
}

// Compare every field with the same model saved without a project catalogue.
fn wrapped(mut file: Value, sizes: Value) -> Value {
    file["brick_content_format"] = file["igz_format"].clone();
    file["igz_format"] = json!(45);
    file["scene"]["bricks"] = sizes;
    file
}

#[test]
fn layer_bricks_format_qt_template_preserves_overrides_and_unused_kinds() {
    let mut input = qt();
    input["scene"]["layers"][0]["hatch"] = json!("brick");
    input["scene"]["layers"][1]["hatch"] = json!("brick");
    input["scene"]["layers"][1]["brick"] = json!([240.0, 115.0, 50.0, 7.0]);
    let prior = saved(&open(&input));
    assert_eq!(prior["igz_format"], 20);
    assert!(prior["scene"].get("bricks").is_none());
    input["scene"]["bricks"] = library();
    let doc = open(&input);
    assert_eq!(
        doc.brick_library().get(HatchPattern::BrickBond),
        Some(BrickSize::Separate([290., 140., 71., 8., 12.]))
    );
    assert_eq!(saved(&doc), wrapped(prior, library()));
    let template: Value = serde_json::from_str(&doc.export_layer_template().unwrap()).unwrap();
    assert_eq!(template["bricks"], library());
    assert_eq!(template["layers"], input["scene"]["layers"]);
    let mut target = Document::default();
    import(&mut target, template);
    let native = saved(&target);
    assert_eq!(native["scene"]["layers"], input["scene"]["layers"]);
    assert_eq!(native["scene"]["bricks"], library());
    assert_eq!(target.brick_library(), doc.brick_library());
}

fn layered() -> Value {
    let mut f = qt();
    let scene = &mut f["scene"];
    scene["layer_folders"] = json!(["External", "Details"]);
    scene["layer_folder_parents"] = json!({"Details":"External"});
    scene["layers"][1]["folder"] = json!("Details");
    scene["layers"][1]["printable"] = json!(false);
    scene["section_planes"] = json!([
        {"uid":43,"name":"East","symbol":"E","normal":[1,0,0],"point":[2,0,0],"layer":"Roof","active":true},
        {"uid":19,"name":"North","symbol":"N","normal":[0,-1,0],"point":[0,1,0]}
    ]);
    scene["saved_views"][0]["section"] =
        json!({"active":19,"cuts_shown":true,"planes_shown":false});
    f
}

#[test]
fn layer_bricks_format_qt_keeps_print_folders_sections_and_scene_references() {
    let mut input = layered();
    let prior = saved(&open(&input));
    assert_eq!(prior["igz_format"], 44);
    assert_eq!(prior["print_content_format"], 43);
    assert_eq!(prior["layer_content_format"], 42);
    assert_eq!(prior["content_format"], 20);
    input["scene"]["bricks"] = library();
    let result = saved(&open(&input));
    assert_eq!(result, wrapped(prior.clone(), library()));
    assert_eq!(saved(&open(&result)), result);

    let mut downgraded = prior;
    downgraded["scene"]["bricks"] = library();
    reject(&downgraded, "native pre-45 table");
    for (key, value) in [
        ("igz_format", 46),
        ("brick_content_format", 45),
        ("brick_content_format", 0),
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
    bad.as_object_mut().unwrap().remove("brick_content_format");
    reject(&bad, "missing header");
    let mut bad = result.clone();
    bad["scene"].as_object_mut().unwrap().remove("bricks");
    reject(&bad, "missing table");
    for key in ["layer_folders", "section_planes", "saved_views"] {
        let mut bad = result.clone();
        bad["scene"][key] = input["scene"][key].clone();
        reject(&bad, key);
    }
    let mut bad = result;
    bad["scene"]["layers"][1]["linetype"] = json!("dashed");
    reject(&bad, "unversioned linetype");
}

#[test]
fn layer_bricks_format_native_empty_model_and_later_inner_format_changes() {
    let mut d = Document::default();
    let mut control = Document::from_fm(&d.export_fm()).unwrap();
    let prior = saved(&d);
    assert_eq!(prior["igz_format"], 1);
    assert!(prior.get("brick_content_format").is_none());
    assert!(d.brick_library().is_empty());
    import(
        &mut d,
        json!({"ingetrazo_layers":1,"layers":[{"name":"Layer 0"}],"bricks":library()}),
    );
    assert_eq!(saved(&d), wrapped(prior, library()));
    // Remove only the new header, preserving native field order and spelling.
    let text = String::from_utf8(d.export_fm()).unwrap();
    let downgraded = text.replace(
        r#""igz_format":45,"brick_content_format":1"#,
        r#""igz_format":1"#,
    );
    assert_ne!(text, downgraded);
    assert!(Document::from_fm(downgraded.as_bytes()).is_err());

    let mut d = Document::from_fm(text.as_bytes()).unwrap();
    for step in [
        json!({"op":"place_reference_image","name":"Plan","origin":[0,0,0],
        "u":[1,0,0],"v":[0,0.5,0],
        "image":{"pixels":[2,1],"metres":[1,0.5],"rgba":"/wAAfwAA/wA="}}),
        json!({"op":"edit_layer_folder","edit":{"kind":"create","name":"Notes"}}),
        json!({"op":"set_layer_print","layers":["Layer 0"],"printable":false}),
    ] {
        apply(&mut d, step.clone());
        apply(&mut control, step);
        assert_eq!(saved(&d), wrapped(saved(&control), library()));
    }
}

#[test]
fn layer_bricks_format_v1_identity_and_precision() {
    let mut plain = qt();
    for key in [
        "saved_views",
        "scene_folders",
        "scene_folder_parents",
        "display_style",
        "scene_animation",
    ] {
        plain["scene"].as_object_mut().unwrap().remove(key);
    }
    let prior = saved(&open(&plain));
    assert_eq!(prior["igz_format"], 1);
    let sizes = json!({"brick":[60.0,30.0,20.0,0.0],"block":[600.0,400.0,400.0,40.0,0.0],
        "aac":[599.999875,120.0,150.0,2.625]});
    plain["scene"]["bricks"] = sizes.clone();
    let result = saved(&open(&plain));
    assert_eq!(result, wrapped(prior, sizes));
    let mut bad = result.clone();
    bad["scene"]["layers"][1]["printable"] = json!(false);
    reject(
        &bad,
        "native inner v1 must not accept unversioned print flags",
    );
    let mut bad = plain.clone();
    bad["scene"]
        .as_object_mut()
        .unwrap()
        .remove("dimension_style");
    reject(&bad, "missing Qt identity");
    plain["brick_content_format"] = json!(1);
    reject(&plain, "native header mixed with Qt v1");
}

#[test]
fn layer_bricks_format_rejects_invalid_or_lossy_tables_before_and_after_upgrade() {
    let mut source = qt();
    source["scene"]["bricks"] = json!({"brick":[240,115,50,8,9]});
    let native = saved(&open(&source));
    for input in [source, native] {
        for table in [
            Value::Null,
            json!({}),
            json!([]),
            json!({"unknown":[240,115,50,10]}),
            json!({"brick":null}),
            json!({"brick":[240,115,50]}),
            json!({"brick":[240,115,50,10,8,7]}),
            json!({"brick":[240,115,50,"10"]}),
            json!({"brick":[240,241,50,10]}),
            json!({"aac":[601,115,50,10]}),
            json!({"block":[240,29,50,10]}),
            json!({"perforated":[240,115,19,10]}),
            json!({"hollow":[240,115,50,-1]}),
            json!({"cored":[240,115,50,10,41]}),
            json!({"brick":[240,115,50,10,10.0000000005]}),
        ] {
            let mut bad = input.clone();
            bad["scene"]["bricks"] = table;
            reject(&bad, "bad table");
        }
        let text = input.to_string();
        for (key, splice) in [
            (r#""bricks":"#, r#""bricks":{},"bricks":"#),
            (r#""brick":"#, r#""brick":[240,115,50,9],"brick":"#),
            (r#""brick":[240"#, r#""brick":[1e999"#),
        ] {
            let bad = text.replacen(key, splice, 1);
            assert_ne!(bad, text);
            assert!(Document::from_fm(bad.as_bytes()).is_err(), "{splice}");
        }
    }
}

#[test]
fn layer_bricks_format_implicit_default_printing_preserves_empty_folders_and_scenes() {
    let mut input = qt();
    let scene = &mut input["scene"];
    scene.as_object_mut().unwrap().remove("layers");
    scene["saved_views"][0]
        .as_object_mut()
        .unwrap()
        .remove("hidden_layers");
    scene["layer_folders"] = json!(["Exterior", "Details"]);
    scene["layer_folder_parents"] = json!({"Details":"Exterior"});
    scene["bricks"] = library();

    let mut doc = open(&input);
    let original = saved(&doc);
    assert!(original["scene"].get("layers").is_none());
    assert_eq!(original["igz_format"], 45);
    assert_eq!(original["brick_content_format"], 43);
    assert_eq!(original["layer_content_format"], 20);
    assert!(original.get("print_content_format").is_none());
    assert_eq!(original["scene"]["bricks"], library());
    assert_eq!(
        original["scene"]["native_layer_folders"],
        json!([{"name":"Exterior"},{"name":"Details","parent":"Exterior"}])
    );
    assert_eq!(
        doc.scenes().views.len(),
        input["scene"]["saved_views"].as_array().unwrap().len()
    );

    apply(
        &mut doc,
        json!({"op":"set_layer_print","layers":["Layer 0"],"printable":false}),
    );
    let mut expected = original.clone();
    expected["brick_content_format"] = json!(44);
    expected["print_content_format"] = json!(43);
    expected["scene"]["layers"] = json!([{"name":"Layer 0","printable":false}]);
    assert_eq!(saved(&doc), expected);
    let mut reopened = Document::from_fm(&doc.export_fm()).unwrap();
    apply(
        &mut reopened,
        json!({"op":"set_layer_print","layers":["Layer 0"],"printable":true}),
    );
    assert_eq!(saved(&reopened), original);
}

#[test]
fn layer_bricks_format_qt_equal_joints_keep_five_fields_but_resolve_as_common() {
    let mut input = qt();
    let sizes = json!({"brick":[240.0,115.0,50.0,8.0,8.0]});
    input["scene"]["bricks"] = sizes.clone();
    let doc = open(&input);
    let reopened = Document::from_fm(&doc.export_fm()).unwrap();
    for d in [&doc, &reopened] {
        assert_eq!(
            d.brick_library().get(HatchPattern::Brick),
            Some(BrickSize::Common([240., 115., 50., 8.]))
        );
        let stored = saved(d);
        assert_eq!(stored["igz_format"], 45);
        assert_eq!(stored["scene"]["bricks"], sizes);
    }
}
