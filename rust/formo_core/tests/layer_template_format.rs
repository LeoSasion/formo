// SPDX-License-Identifier: GPL-3.0-or-later
//! Layer templates use the legacy Qt keys, never geometry or an FM envelope.
use formo_api::{
    Action, EventEntry, EventSource, Outcome, Reply, Request, MAX_LAYER_TEMPLATE_BYTES,
    MAX_OBJECT_EDITS,
};
use formo_core::model::{Access, Document, RequestControl};
use serde_json::{json, Value};

fn apply(d: &mut Document, steps: Value) -> Reply {
    let mut request = Request::new(Action::Apply);
    request.base = Some(d.status().revision);
    request.steps = serde_json::from_value(steps).unwrap();
    d.execute_from(
        Access::OWNER,
        request,
        &RequestControl::default(),
        &EventSource {
            entry: EventEntry::Workbench,
            ..Default::default()
        },
    )
}

fn import(d: &mut Document, text: &str) -> Reply {
    apply(d, json!([{"op":"import_layer_template","text":text}]))
}

fn export(d: &Document) -> Value {
    let before = d.status();
    let bytes = d.export_fm();
    let text = d.export_layer_template().unwrap();
    assert_eq!(before, d.status());
    assert_eq!(bytes, d.export_fm());
    assert_eq!(d.export_layer_template().unwrap(), text);
    serde_json::from_str(&text).unwrap()
}

fn reject(d: &mut Document, text: &str) {
    let before = d.status();
    let bytes = d.export_fm();
    let r = import(d, text);
    assert!(!r.ok && r.events.is_empty(), "{r:?}");
    assert_eq!(d.status(), before);
    assert_eq!(d.export_fm(), bytes);
}

fn standard() -> Value {
    json!({
        "ingetrazo_layers":1,"folders":["Exterior","细部","Empty"],
        "folder_parents":{"细部":"Exterior"},
        "layers":[
            {"name":"Layer 0"},
            {"name":"Roof","folder":"细部","locked":true,"visible":false,
                "printable":false,"color":[0.125,0.5,0.75,0.6],"linetype":"dashed",
                "hatch":"brick","hatch_color":"layer","hatch_ground":[0.1,0.2,0.3],
                "hatch_offset":[1.25,-2.0],"hatch_scale":1.5,"hatch_angle":45.0,
                "hatch_on_paper":false,"brick":[215.0,100.0,65.0,8.0,10.0],"joints":"double","mortar":true},
            {"name":"管道","folder":"Exterior","linetype":"lin:GAS","hatch":"wood","hatch_cross":true}
        ],
        "line_types":{"GAS":{"label":"Gas","pattern":[5.0,-9.0,0.0,-2.0],
            "text":"GAS","text_size":1.25,"text_at":1,"color":[1.0,0.6,0.1]}},
        "linetype_colors":{"dashed":[0.2,0.3,0.4],"center":[0.1,0.7,0.9]}
    })
}

#[test]
fn layer_template_format_qt_styles_folders_and_line_library_round_trip() {
    let mut d = Document::default();
    assert_eq!(
        export(&d),
        json!({"ingetrazo_layers":1,"folders":[],"layers":[{"name":"Layer 0"}]})
    );
    let source = standard();
    let reply = import(&mut d, &serde_json::to_string_pretty(&source).unwrap());
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    assert!(matches!(
        reply.results.as_slice(),
        [Outcome::LayerTemplateImported { added: 2, .. }]
    ));
    assert_eq!(export(&d), source);
    let bytes = d.export_fm();
    let file: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(file["igz_format"], 44);
    assert_eq!(file["print_content_format"], 43);
    assert_eq!(file["layer_content_format"], 30);
    for field in ["layers", "line_types", "linetype_colors"] {
        assert_eq!(file["scene"][field], source[field]);
    }
    let reopened = Document::from_fm(&bytes).unwrap();
    assert_eq!(reopened.export_fm(), bytes);
    assert_eq!(export(&reopened), source);
    let mut target = Document::default();
    let r = import(&mut target, &reopened.export_layer_template().unwrap());
    assert!(r.ok, "{r:?}");
    assert_eq!(export(&target), source);
}

#[test]
fn layer_template_format_old_office_standard_keeps_existing_flags_and_unlisted_layers() {
    let mut d = Document::default();
    let setup = apply(
        &mut d,
        json!([
            {"op":"define_layer","name":"Muros"},
            {"op":"define_layer","name":"Propia"},
            {"op":"set_layer_state","name":"Muros","visible":false}
        ]),
    );
    assert!(setup.ok, "{setup:?}");
    let source = json!({"ingetrazo_layers":1,"layers":[
        {"name":"Muros","color":[0.5,0.1,0.1],"folder":"Arq","linetype":"dashed"},
        {"name":"Ejes","linetype":"dashdot"}
    ]});
    let reply = import(&mut d, &source.to_string());
    assert!(reply.ok, "{reply:?}");
    let out = export(&d);
    assert_eq!(out["folders"], json!(["Arq"]));
    assert_eq!(
        out["layers"],
        json!([
            {"name":"Layer 0"},
            {"name":"Muros","visible":false,"color":[0.5,0.1,0.1],"folder":"Arq","linetype":"dashed"},
            {"name":"Propia"},{"name":"Ejes","linetype":"dashdot"}
        ])
    );
}

#[test]
fn layer_template_format_native_rgba_and_only_used_line_definitions_travel() {
    let mut d = Document::default();
    let reply = apply(
        &mut d,
        json!([
            {"op":"define_layer","name":"Glass"},
            {"op":"set_layer_color","name":"Glass","rgba":[17,77,88,43]},
            {"op":"define_lin","name":"Unused","pieces":[2.0,-1.0]},
            {"op":"define_lin","name":"Detail","pieces":[4.0,-2.0]},
            {"op":"set_layer_lin","name":"Glass","lin":"Detail"}
        ]),
    );
    assert!(reply.ok, "{reply:?}");
    let out = export(&d);
    assert_eq!(
        out["layers"][1]["color"],
        json!([17. / 255., 77. / 255., 88. / 255., 43. / 255.])
    );
    assert_eq!(out["line_types"].as_object().unwrap().len(), 1);
    assert!(out["line_types"].get("Detail").is_some());
    let mut peer = Document::default();
    let reply = import(&mut peer, &out.to_string());
    assert!(reply.ok, "{reply:?}");
    assert_eq!(export(&peer), out);
    assert_eq!(export(&Document::from_fm(&peer.export_fm()).unwrap()), out);
}

#[test]
fn layer_template_format_rejects_unrepresentable_styles_or_incomplete_resources_atomically() {
    let mut d = Document::default();
    let setup = apply(&mut d, json!([{"op":"rectangle","size":[2.,3.]}]));
    assert!(setup.ok);
    for (key, value) in [
        ("opacity", json!(0.7)),
        ("lineweight", json!(0.2)),
        ("cut_weight", json!(0.4)),
        ("hatch", json!("pat:Unknown")),
        ("future_flag", json!(false)),
        ("linetype", json!("lin:Missing")),
        ("color", json!([0, 0, 0, 0.99999])),
        ("color", json!([0, 2, 0])),
        ("visible", Value::Null),
        ("printable", json!(true)),
        ("hatch_offset", json!([0, 0])),
        ("hatch_angle", json!(-12.)),
        ("hatch_scale", json!(35.)),
        ("brick", json!([215, 100, 65, 8.0, 8.0000000001])),
        ("folder", json!("")),
    ] {
        let mut bad = standard();
        bad["layers"][1][key] = value;
        reject(&mut d, &bad.to_string());
    }
    for (key, value) in [
        ("ingetrazo_layers", json!(2)),
        ("bricks", json!({"brick":[240,115,50,10]})),
        ("groups", json!([])),
        ("line_types", json!({})),
        (
            "folder_parents",
            json!({"Exterior":"细部","细部":"Exterior"}),
        ),
        ("folder_parents", json!({"Empty":"Missing"})),
        ("folders", json!(["Exterior", "Exterior"])),
        ("layers", json!([])),
        ("linetype_colors", json!({"lin:GAS":[1,0,0]})),
        ("linetype_colors", json!({"center":[1.1,0,0]})),
    ] {
        let mut bad = standard();
        bad[key] = value;
        reject(&mut d, &bad.to_string());
    }
    for (field, value) in [
        ("pattern", json!([1.00001, -2.])),
        ("pieces", json!([3, -2])),
        ("text_at", json!(0)),
        ("text", json!("G\u{200b}AS")),
        ("text_size", json!(1.0001)),
    ] {
        let mut bad = standard();
        bad["line_types"]["GAS"][field] = value;
        reject(&mut d, &bad.to_string());
    }
    let mut bad = standard();
    bad["layers"][0]["folder"] = json!("Empty");
    reject(&mut d, &bad.to_string());
    let mut bad = standard();
    bad["layers"][1]["name"] = json!("管道");
    reject(&mut d, &bad.to_string());
}

#[test]
fn layer_template_format_rejects_duplicate_keys_excess_rows_and_bytes() {
    let mut d = Document::default();
    for text in [
        r#"{"layers":[{"name":"A"}]}"#,
        r#"{"ingetrazo_layers":1,"ingetrazo_layers":1,"layers":[{"name":"A"}]}"#,
        r#"{"ingetrazo_layers":1,"layers":[{"name":"A","name":"A"}]}"#,
        r#"{"ingetrazo_layers":1,"layers":[{"name":"A"}],"linetype_colors":{"center":[0,1,0],"center":[1,0,0]}}"#,
        r#"{"ingetrazo_layers":1,"layers":[{"name":"A"}],"folders":["A","B"],"folder_parents":{"B":"A","B":"A"}}"#,
    ] {
        reject(&mut d, text);
    }
    let rows: Vec<_> = (0..=MAX_OBJECT_EDITS)
        .map(|n| json!({"name":format!("Layer-{n}")}))
        .collect();
    reject(
        &mut d,
        &json!({"ingetrazo_layers":1,"layers":rows}).to_string(),
    );
    let mut large = standard().to_string();
    large.push_str(&" ".repeat(MAX_LAYER_TEMPLATE_BYTES + 1 - large.len()));
    reject(&mut d, &large);
}

#[test]
fn layer_template_format_export_refuses_an_external_pat_reference_without_mutation() {
    let mut d = Document::default();
    let r = apply(
        &mut d,
        json!([
            {"op":"import_pat","text":"*Dots\n0,0,0,1,2,0,-1"},
            {"op":"set_layer_pat","name":"Layer 0","pat":"Dots","hatch":{"pattern":"pat","on_paper":false}}
        ]),
    );
    assert!(r.ok, "{r:?}");
    let before = d.status();
    let bytes = d.export_fm();
    assert_eq!(
        d.export_layer_template().unwrap_err().code,
        "layer_template"
    );
    assert_eq!(d.status(), before);
    assert_eq!(d.export_fm(), bytes);
}
