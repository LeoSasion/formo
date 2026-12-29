// SPDX-License-Identifier: GPL-3.0-or-later
//! Paper pen widths are independent resources. Changing them does not edit geometry.
use formo_api::LayerPen::{Cut, Normal};
use formo_api::{
    Action, EventTopic, Layer, LayerPen, Outcome, Reply, Request, Step, DEFAULT_LAYER,
};
use formo_core::model::{Access, Document, RequestControl};
use serde_json::{json, Value};

const LIMITED: Access = Access {
    resources: false,
    ..Access::OWNER
};

fn pen(name: &str, pen: LayerPen, mm: Option<f64>) -> Step {
    Step::SetLayerPen {
        name: name.into(),
        pen,
        mm,
    }
}

fn request(d: &Document, action: Action, steps: Vec<Step>) -> Request {
    let mut req = Request::new(action);
    req.base = Some(d.status().revision);
    req.steps = steps;
    req
}

fn run(d: &mut Document, action: Action, steps: Vec<Step>) -> Reply {
    let req = request(d, action, steps);
    let r = d.execute(Access::OWNER, req);
    assert!(r.ok, "{r:?}");
    r
}

fn reject(d: &mut Document, req: Request, access: Access, code: &str) {
    let before = (d.status(), d.export_fm());
    let r = d.execute(access, req);
    assert!(!r.ok && r.events.is_empty(), "{r:?}");
    assert_eq!(r.error.unwrap().code, code);
    assert_eq!((d.status(), d.export_fm()), before);
}

fn model() -> Document {
    let mut d = Document::default();
    let setup = serde_json::from_value(json!([
        {"op":"define_layer","name":"Wall"},
        {"op":"set_layer_color","name":"Wall","rgba":[110,90,60,51]},
        {"op":"set_layer_face_opacity","name":"Wall","opacity":0.625},
        {"op":"set_layer_linetype","name":"Wall","linetype":"dashed"},
        {"op":"activate_layer","name":"Wall"},
        {"op":"rectangle","as":"panel","size":[2.,1.]},
        {"op":"make_component","target":{"ref":"panel"}},
        {"op":"instance","target":{"ref":"panel"},"origin":[3.,0.,0.]}
    ]))
    .unwrap();
    run(&mut d, Action::Apply, setup);
    d
}

fn rows(d: &Document) -> Vec<Layer> {
    d.drawing(&mut Default::default()).unwrap().layers.to_vec()
}

#[test]
fn layer_pens_require_explicit_nullable_mm_and_accept_every_stored_micron() {
    let schema = formo_api::discovery::operation_schema("set_layer_pen").unwrap();
    assert!(
        schema["required"]
            .as_array()
            .unwrap()
            .iter()
            .any(|k| k == "mm"),
        "{schema}"
    );
    let mm = &schema["properties"]["mm"];
    assert_eq!(mm["type"], json!(["number", "null"]));
    assert_eq!(mm["minimum"], 0.05);
    assert_eq!(mm["maximum"], 5.);
    assert_eq!(mm["multipleOf"], 0.001);
    let mut wire = json!({"op":"set_layer_pen","name":"Wall","pen":"normal"});
    assert!(serde_json::from_value::<Step>(wire.clone()).is_err());
    wire["mm"] = Value::Null;
    let reset: Step = serde_json::from_value(wire.clone()).unwrap();
    assert!(reset.writes() && reset.writes_resources());
    assert_eq!(serde_json::to_value(reset).unwrap(), wire);
    let layer = Layer::new("Wall".into());
    let mut encoded = serde_json::to_value(&layer).unwrap();
    assert!(encoded.get("lineweight").is_none() && encoded.get("cut_weight").is_none());
    assert_eq!(
        serde_json::from_value::<Layer>(encoded.clone()).unwrap(),
        layer
    );
    for n in 50..=5000 {
        let decimal = format!("{}.{:03}", n / 1000, n % 1000);
        let text = format!(r#"{{"op":"set_layer_pen","name":"Wall","pen":"cut","mm":{decimal}}}"#);
        let Step::SetLayerPen {
            pen: Cut,
            mm: Some(v),
            ..
        } = serde_json::from_str(&text).unwrap()
        else {
            panic!("missing cut width {decimal}");
        };
        assert!(Layer::valid_pen_mm(v), "{decimal}");
        assert_eq!(v, f64::from(n) / 1000., "{decimal}");
    }
    for key in ["lineweight", "cut_weight"] {
        encoded[key] = json!(0.1234);
        assert!(serde_json::from_value::<Layer>(encoded.clone()).is_err());
        encoded[key] = json!(0.123);
        assert_eq!(
            serde_json::to_value(serde_json::from_value::<Layer>(encoded.clone()).unwrap())
                .unwrap(),
            encoded
        );
    }
}

#[test]
fn layer_pens_multi_select_updates_both_kinds_once_and_reverses_exactly() {
    let mut d = model();
    let before = d.export_fm();
    let mut expected = rows(&d);
    let steps = vec![
        pen("Wall", Normal, Some(0.13)),
        pen(DEFAULT_LAYER, Cut, Some(5.)),
        pen("Wall", Cut, Some(0.7)),
        pen("Wall", Normal, Some(0.355)),
        pen(DEFAULT_LAYER, Normal, Some(0.05)),
        pen("Wall", Cut, Some(0.7)),
    ];
    let preview = run(&mut d, Action::Preview, steps.clone());
    assert!(preview.events.is_empty());
    assert_eq!(d.export_fm(), before);
    assert!(
        matches!(&preview.results[2],Outcome::Layer{layer,active:true}
        if layer.lineweight==Some(0.13) && layer.cut_weight==Some(0.7))
    );
    let req = request(&d, Action::Apply, steps);
    let r = d.execute_gesture(req);
    assert!(r.ok && r.events.len() == 1, "{r:?}");
    assert_eq!(r.results, preview.results);
    let c = &r.events[0].changes;
    assert!(c.layer_pen_changed && c.topics.contains(&EventTopic::Layers));
    assert!(!c.layer_face_opacity_changed && !c.layer_template_changed && !c.line_types_changed);
    assert_eq!(c.layers_updated, [DEFAULT_LAYER, "Wall"]);
    assert!(c.active_layer.is_none() && c.updated.is_empty() && c.definitions.is_empty());
    expected[0].lineweight = Some(0.05);
    expected[0].cut_weight = Some(5.);
    expected[1].lineweight = Some(0.355);
    expected[1].cut_weight = Some(0.7);
    assert_eq!(rows(&d), expected);
    let saved = d.export_fm();
    let mut opened = Document::from_fm(&saved).unwrap();
    assert_eq!(opened.export_fm(), saved);
    assert_eq!(rows(&opened), expected);
    let old: Value = serde_json::from_slice(&before).unwrap();
    let new: Value = serde_json::from_slice(&saved).unwrap();
    for key in ["groups", "protos", "active_layer"] {
        assert_eq!(old["scene"][key], new["scene"][key]);
    }
    run(
        &mut opened,
        Action::Apply,
        vec![pen("Wall", Normal, None), pen(DEFAULT_LAYER, Cut, None)],
    );
    expected[1].lineweight = None;
    expected[0].cut_weight = None;
    assert_eq!(rows(&opened), expected);
    run(
        &mut opened,
        Action::Apply,
        vec![pen("Wall", Cut, None), pen(DEFAULT_LAYER, Normal, None)],
    );
    assert_eq!(opened.export_fm(), before);
    let denied = request(&d, Action::Undo, vec![]);
    reject(&mut d, denied, LIMITED, "permission");
    let undo = run(&mut d, Action::Undo, vec![]);
    assert_eq!(*undo.events[0].changes, c.inverse());
    assert!(undo.events[0].changes.layer_pen_changed);
    assert_eq!(d.export_fm(), before);
    let status = d.status();
    let skipped = run(
        &mut d,
        Action::Apply,
        vec![
            pen("Wall", Normal, Some(0.25)),
            pen(DEFAULT_LAYER, Cut, None),
            pen("Wall", Normal, None),
        ],
    );
    assert!(skipped.events.is_empty());
    assert_eq!(d.status(), status);
    let denied = request(&d, Action::Redo, vec![]);
    reject(&mut d, denied, LIMITED, "permission");
    let redo = run(&mut d, Action::Redo, vec![]);
    assert_eq!(&redo.events[0].changes, c);
    assert_eq!(d.export_fm(), saved);
    let idempotent = run(&mut d, Action::Apply, vec![pen("Wall", Cut, Some(0.7))]);
    assert!(idempotent.events.is_empty());
}

#[test]
fn layer_pens_mixed_steps_keep_selection_flags_narrow_and_errors_atomic() {
    let mut d = model();
    let mixed = vec![
        pen("Wall", Cut, Some(0.25)),
        Step::SetLayerFaceOpacity {
            name: "Wall".into(),
            opacity: 0.5,
        },
        Step::SetLayerState {
            name: "Wall".into(),
            visible: None,
            locked: Some(true),
        },
    ];
    let r = run(&mut d, Action::Apply, mixed);
    let c = &r.events[0].changes;
    assert!(!c.layer_pen_changed && !c.layer_face_opacity_changed);
    assert_eq!(c.layers_updated, ["Wall"]);
    assert_eq!(rows(&d)[1].cut_weight, Some(0.25));
    let denied = request(
        &d,
        Action::Apply,
        vec![
            pen(DEFAULT_LAYER, Normal, Some(0.13)),
            pen("Wall", Cut, None),
        ],
    );
    reject(&mut d, denied, Access::OWNER, "layer");
    let undo = run(&mut d, Action::Undo, vec![]);
    assert!(!undo.events[0].changes.layer_pen_changed);
    for action in [Action::Apply, Action::Preview] {
        for mm in [
            0.049,
            5.001,
            0.1351,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            let req = request(
                &d,
                action,
                vec![pen("Wall", Normal, Some(0.35)), pen("Wall", Cut, Some(mm))],
            );
            reject(&mut d, req, Access::OWNER, "layer_pen");
        }
        let hidden = request(
            &d,
            action,
            vec![
                Step::SetLayerState {
                    name: "Wall".into(),
                    visible: Some(false),
                    locked: None,
                },
                pen("Wall", Normal, None),
            ],
        );
        reject(&mut d, hidden, Access::OWNER, "layer");
        let missing = request(&d, action, vec![pen("wall", Normal, None)]);
        reject(&mut d, missing, Access::OWNER, "missing_layer");
    }
    let req = request(&d, Action::Apply, vec![pen("Wall", Normal, Some(0.18))]);
    for access in [Access::READ, LIMITED] {
        reject(&mut d, req.clone(), access, "permission");
    }
    for (base, code) in [(None, "base_required"), (Some("stale".into()), "conflict")] {
        let mut bad = req.clone();
        bad.base = base;
        reject(&mut d, bad, Access::OWNER, code);
    }
    let before = (d.status(), d.export_fm());
    let control = RequestControl::default();
    assert!(control.cancel());
    let r = d.execute_controlled(Access::OWNER, req, &control);
    assert!(!r.ok && r.events.is_empty());
    assert_eq!(r.error.unwrap().code, "cancelled");
    assert_eq!((d.status(), d.export_fm()), before);
}

#[test]
fn layer_pens_round_trip_through_templates_and_protect_shared_model_inserts() {
    let mut src = model();
    run(
        &mut src,
        Action::Apply,
        vec![pen("Wall", Normal, Some(0.18)), pen("Wall", Cut, Some(0.7))],
    );
    let original = src.export_fm();
    let text = src.export_layer_template().unwrap();
    let standard: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(standard["layers"][1]["lineweight"], 0.18);
    assert_eq!(standard["layers"][1]["cut_weight"], 0.7);
    let bind = |dst: &Document| {
        dst.prepare_model_insert(
            &dst.status().revision,
            &src,
            &src.status().revision,
            "Panels".into(),
        )
    };
    let mut fresh = Document::default();
    let clip = bind(&fresh).unwrap();
    let paste = fresh.paste_geometry(&fresh.status().revision, &[], &clip, [0., 3., 0.]);
    assert!(paste.ok && paste.events.len() == 1, "{paste:?}");
    assert_eq!(paste.events[0].changes.layers_added, ["Wall"]);
    assert!(!paste.events[0].changes.layer_pen_changed);
    let saved = fresh.export_fm();
    let opened = Document::from_fm(&saved).unwrap();
    assert_eq!(opened.export_fm(), saved);
    assert_eq!(rows(&opened), rows(&src));
    let file: Value = serde_json::from_slice(&saved).unwrap();
    let pair = &file["scene"]["groups"][0]["children"];
    assert_eq!(pair.as_array().unwrap().len(), 2);
    assert_eq!(pair[0]["proto"], pair[1]["proto"]);
    assert_ne!(pair[0]["uid"], pair[1]["uid"]);
    for kind in [Normal, Cut] {
        let mut dst = Document::default();
        let req = request(
            &dst,
            Action::Apply,
            vec![Step::ImportLayerTemplate { text: text.clone() }],
        );
        let imported = dst.execute_gesture(req);
        assert!(imported.ok && imported.events.len() == 1, "{imported:?}");
        let c = &imported.events[0].changes;
        assert!(c.layer_template_changed && !c.layer_pen_changed);
        assert_eq!(dst.export_layer_template().unwrap(), text);
        let clip = bind(&dst).unwrap();
        let matching = dst.export_fm();
        run(&mut dst, Action::Apply, vec![pen("Wall", kind, None)]);
        let changed = (dst.status(), dst.export_fm());
        let fail = bind(&dst).err().expect("different pen widths");
        assert_eq!(fail.code, "layer");
        let paste = dst.paste_geometry(&dst.status().revision, &[], &clip, [0., 3., 0.]);
        assert!(!paste.ok && paste.events.is_empty(), "{paste:?}");
        assert_eq!(paste.error.unwrap().code, "conflict");
        assert_eq!((dst.status(), dst.export_fm()), changed);
        run(&mut dst, Action::Undo, vec![]);
        assert_eq!(dst.export_fm(), matching);
        let paste = dst.paste_geometry(&dst.status().revision, &[], &clip, [0., 3., 0.]);
        assert!(paste.ok, "{paste:?}");
        assert!(paste.events[0].changes.layers_added.is_empty());
    }
    assert_eq!(src.export_fm(), original);
}
