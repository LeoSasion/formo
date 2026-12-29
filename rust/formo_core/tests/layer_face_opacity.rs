// SPDX-License-Identifier: GPL-3.0-or-later
//! Layer face opacity limits the appearance of faces independently of palette alpha.
use formo_api::{Action, EventTopic, Layer, Outcome, Reply, Request, Step, DEFAULT_LAYER};
use formo_core::model::{Access, Document, RequestControl};
use serde_json::{json, Value};

const NO_RESOURCES: Access = Access {
    resources: false,
    ..Access::OWNER
};

fn face(name: &str, opacity: f64) -> Step {
    Step::SetLayerFaceOpacity {
        name: name.into(),
        opacity,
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
        {"op":"define_layer","name":"Glass"},
        {"op":"define_layer","name":"Frame"},
        {"op":"define_layer","name":"Hidden"},
        {"op":"define_layer","name":"Locked"},
        {"op":"set_layer_state","name":"Hidden","visible":false},
        {"op":"set_layer_state","name":"Locked","locked":true},
        {"op":"set_layer_color","name":"Glass","rgba":[37,169,188,51]},
        {"op":"activate_layer","name":"Glass"},
        {"op":"rectangle","size":[3.,4.]}
    ]))
    .unwrap();
    run(&mut d, Action::Apply, setup);
    d
}

fn layers(d: &mut Document) -> Vec<Layer> {
    let req = request(
        d,
        Action::Query,
        vec![Step::Layers {
            offset: 0,
            limit: 20,
        }],
    );
    let r = d.execute(Access::READ, req);
    assert!(r.ok && r.events.is_empty(), "{r:?}");
    let [Outcome::Layers { items, .. }] = r.results.as_slice() else {
        panic!("{r:?}")
    };
    items.clone()
}

#[test]
fn layer_face_opacity_api_is_sparse_and_preserves_finite_values() {
    let plain = Layer::new("Walls".into());
    let mut encoded = serde_json::to_value(&plain).unwrap();
    assert_eq!(plain.opacity, 1.);
    assert!(encoded.get("opacity").is_none());
    assert_eq!(
        serde_json::from_value::<Layer>(encoded.clone()).unwrap(),
        plain
    );
    for value in [0.1, 0.123456789, 0.75, 1.] {
        encoded["opacity"] = json!(value);
        let row = serde_json::from_value::<Layer>(encoded.clone()).unwrap();
        assert_eq!(row.opacity, value);
        assert_eq!(
            serde_json::to_value(row).unwrap().get("opacity").is_none(),
            value == 1.
        );
    }
    for value in [json!(0.099999), json!(1.01), json!(null), json!("0.3")] {
        encoded["opacity"] = value;
        assert!(serde_json::from_value::<Layer>(encoded.clone()).is_err());
    }
    let wire = json!({"op":"set_layer_face_opacity","name":"Walls","opacity":0.375});
    let step: Step = serde_json::from_value(wire.clone()).unwrap();
    assert!(step.writes() && step.writes_resources());
    assert_eq!(serde_json::to_value(step).unwrap(), wire);
}

#[test]
fn layer_face_opacity_multi_select_keeps_palette_and_history_and_skips_net_zero() {
    let mut d = model();
    let original = d.export_fm();
    let before = layers(&mut d);
    let steps = vec![
        face("Glass", 0.25),
        face("Frame", 1.),
        face(DEFAULT_LAYER, 0.1),
        face("Glass", 0.75),
        face("Glass", 0.75),
    ];
    let preview = run(&mut d, Action::Preview, steps.clone());
    assert!(preview.events.is_empty());
    assert_eq!(d.export_fm(), original);
    assert_eq!(layers(&mut d), before);
    assert!(matches!(&preview.results[0],Outcome::Layer{layer,active:true} if layer.opacity==0.25));
    assert!(matches!(&preview.results[4],Outcome::Layer{layer,active:true} if layer.opacity==0.75));
    let req = request(&d, Action::Apply, steps);
    let r = d.execute_gesture(req);
    assert!(r.ok && r.events.len() == 1, "{r:?}");
    assert_eq!(r.results, preview.results);
    let c = &r.events[0].changes;
    assert!(c.layer_face_opacity_changed && c.topics.contains(&EventTopic::Layers));
    assert_eq!(c.layers_updated, ["Glass", DEFAULT_LAYER]);
    assert!(c.active_layer.is_none() && c.updated.is_empty() && c.definitions.is_empty());
    assert!(!c.layer_print_changed && !c.layer_folders_changed && !c.layer_template_changed);
    let mut expected = before.clone();
    expected[0].opacity = 0.1;
    expected[1].opacity = 0.75;
    assert_eq!(layers(&mut d), expected);
    let after = d.export_fm();
    let mut opened = Document::from_fm(&after).unwrap();
    assert_eq!(opened.export_fm(), after);
    assert_eq!(layers(&mut opened), expected);
    let old: Value = serde_json::from_slice(&original).unwrap();
    let new: Value = serde_json::from_slice(&after).unwrap();
    for key in ["active_layer", "groups", "protos"] {
        assert_eq!(old["scene"][key], new["scene"][key]);
    }
    let undo = request(&d, Action::Undo, vec![]);
    reject(&mut d, undo, NO_RESOURCES, "permission");
    let undo = run(&mut d, Action::Undo, vec![]);
    assert_eq!(*undo.events[0].changes, c.inverse());
    assert!(undo.events[0].changes.layer_face_opacity_changed);
    assert_eq!(d.export_fm(), original);
    let status = d.status();
    for steps in [
        vec![face("Glass", 1.)],
        vec![
            face("Glass", 0.5),
            face(DEFAULT_LAYER, 1.),
            face("Glass", 1.),
        ],
    ] {
        let r = run(&mut d, Action::Apply, steps);
        assert!(r.events.is_empty());
        assert_eq!(d.status(), status);
        assert_eq!(d.export_fm(), original);
    }
    let redo = request(&d, Action::Redo, vec![]);
    reject(&mut d, redo, NO_RESOURCES, "permission");
    let redo = run(&mut d, Action::Redo, vec![]);
    assert_eq!(&redo.events[0].changes, c);
    assert_eq!(d.export_fm(), after);
    run(
        &mut d,
        Action::Apply,
        vec![face(DEFAULT_LAYER, 1.), face("Glass", 1.)],
    );
    assert_eq!(d.export_fm(), original);
}

#[test]
fn layer_face_opacity_mixed_steps_never_advertise_a_face_only_change() {
    let mut d = model();
    let before = d.export_fm();
    let mixed = serde_json::from_value(json!([
        {"op":"set_layer_face_opacity","name":"Glass","opacity":0.625},
        {"op":"set_layer_opacity","name":"Glass","alpha":85,"fallback_rgb":[1,2,3]},
        {"op":"set_layer_state","name":"Frame","locked":true}
    ]))
    .unwrap();
    let r = run(&mut d, Action::Apply, mixed);
    let c = &r.events[0].changes;
    assert!(!c.layer_face_opacity_changed);
    assert_eq!(c.layers_updated, ["Frame", "Glass"]);
    let rows = layers(&mut d);
    assert_eq!(rows[1].opacity, 0.625);
    assert_eq!(
        rows[1].color.unwrap().rgba(),
        [37. / 255., 169. / 255., 188. / 255., 85. / 255.]
    );
    assert!(rows[2].locked);
    let undo = run(&mut d, Action::Undo, vec![]);
    assert!(!undo.events[0].changes.layer_face_opacity_changed);
    assert_eq!(d.export_fm(), before);
    run(&mut d, Action::Redo, vec![]);
    let reset = run(
        &mut d,
        Action::Apply,
        vec![Step::ResetLayerColor {
            name: "Glass".into(),
        }],
    );
    assert!(!reset.events[0].changes.layer_face_opacity_changed);
    let rows = layers(&mut d);
    assert!(rows[1].color.is_none());
    assert_eq!(rows[1].opacity, 0.625);
}

#[test]
fn layer_face_opacity_refuses_invalid_or_blocked_members_atomically() {
    let mut d = model();
    for action in [Action::Apply, Action::Preview] {
        for value in [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            0.,
            0.099999999,
            1.000001,
        ] {
            let req = request(&d, action, vec![face("Glass", 0.5), face("Frame", value)]);
            reject(&mut d, req, Access::OWNER, "layer_opacity");
        }
        for (name, code) in [
            ("Locked", "layer"),
            ("Hidden", "layer"),
            ("glass", "missing_layer"),
        ] {
            // The protected step is a no-op in isolation and still needs permission.
            let req = request(&d, action, vec![face("Glass", 0.5), face(name, 1.)]);
            reject(&mut d, req, Access::OWNER, code);
        }
    }
    let req = request(&d, Action::Apply, vec![face("Glass", 0.25)]);
    for access in [Access::READ, NO_RESOURCES] {
        reject(&mut d, req.clone(), access, "permission");
    }
    for (base, code) in [(None, "base_required"), (Some("stale".into()), "conflict")] {
        let mut bad = req.clone();
        bad.base = base;
        reject(&mut d, bad, Access::OWNER, code);
    }
    let control = RequestControl::default();
    assert!(control.cancel());
    let before = (d.status(), d.export_fm());
    let r = d.execute_controlled(Access::OWNER, req, &control);
    assert!(!r.ok && r.events.is_empty());
    assert_eq!(r.error.unwrap().code, "cancelled");
    assert_eq!((d.status(), d.export_fm()), before);
}
