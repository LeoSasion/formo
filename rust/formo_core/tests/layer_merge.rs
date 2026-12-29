// SPDX-License-Identifier: GPL-3.0-or-later
//! All examples use fresh, synthetic, in-memory documents.
use formo_api::{Action, EventEntry, EventSource, Outcome, Reply, Request, Step, DEFAULT_LAYER};
use formo_core::model::{Access, Document, RequestControl};
use serde_json::{json, Value};

const REVIEWED: Access = Access {
    remove: true,
    ..Access::OWNER
};
const LIMITED: Access = Access {
    resources: false,
    ..REVIEWED
};

fn workbench() -> EventSource {
    EventSource {
        entry: EventEntry::Workbench,
        ..Default::default()
    }
}

fn command(d: &Document, action: Action, steps: Vec<Step>) -> Request {
    let mut req = Request::new(action);
    req.base = Some(d.status().revision);
    req.steps = steps;
    req
}

fn merge(name: &str, into: &str) -> Step {
    let step: Step =
        serde_json::from_value(json!({"op":"remove_layer","name":name,"into":into})).unwrap();
    assert!(step.writes_resources() && step.writes());
    step
}

fn run(d: &mut Document, action: Action, access: Access, steps: Vec<Step>) -> Reply {
    let req = command(d, action, steps);
    let r = d.execute_from(access, req, &RequestControl::default(), &workbench());
    assert!(r.ok, "{r:?}");
    assert_eq!(r.events.len(), usize::from(action != Action::Preview));
    r
}

fn edit(d: &mut Document, steps: Value) {
    run(
        d,
        Action::Apply,
        Access::OWNER,
        serde_json::from_value(steps).unwrap(),
    );
}

fn reject(d: &mut Document, req: Request, access: Access, source: EventSource) {
    let before = (d.status(), d.export_fm());
    let r = d.execute_from(access, req, &RequestControl::default(), &source);
    assert!(!r.ok && r.events.is_empty(), "{r:?}");
    assert_eq!((d.status(), d.export_fm()), before);
}

fn file(d: &Document) -> Value {
    serde_json::from_slice(&d.export_fm()).unwrap()
}

fn drawing() -> Document {
    let mut d = Document::default();
    edit(
        &mut d,
        json!([{"op":"edit_layer_folder","edit":{"kind":"create","name":"Upper"}}]),
    );
    edit(
        &mut d,
        json!([{"op":"edit_layer_folder","edit":{
            "kind":"create_layer","name":"Roof","parent":"Upper"
        }}]),
    );
    edit(
        &mut d,
        json!([
            {"op":"define_layer","name":"Grid"},
            {"op":"set_layer_color","name":"Grid","rgba":[20,50,80,170]},
            {"op":"activate_layer","name":"Grid"},
            {"op":"rectangle","size":[0.75,0.5],"origin":[4.,0.,0.]},
            {"op":"activate_layer","name":"Roof"},
            {"op":"rectangle","size":[1.25,0.75]}
        ]),
    );
    edit(
        &mut d,
        json!([{"op":"edit_section","edit":{
            "kind":"place","plane":{"origin":[0.625,0.,0.],"normal":[1.,0.,0.]}
        }}]),
    );
    for (name, roof, grid) in [
        ("Without roof", false, true),
        ("Without grid", true, false),
        ("Without either", false, false),
        ("Both", true, true),
    ] {
        edit(
            &mut d,
            json!([
                {"op":"set_layer_state","name":"Roof","visible":roof},
                {"op":"set_layer_state","name":"Grid","visible":grid}
            ]),
        );
        edit(
            &mut d,
            json!([{"op":"edit_scene","edit":{"kind":"add","name":name,
                "camera":{"target":[0,1,2],"distance":8.25,"yaw":0.1,"pitch":0.4,"fov_deg":45.,"perspective":true}
            }}]),
        );
    }
    edit(&mut d, json!([{"op":"activate_layer","name":"Roof"}]));
    Document::from_fm(&d.export_fm()).unwrap()
}

#[test]
fn layer_merge_keeps_target_visibility_members_and_section_identity_in_history() {
    for into in ["Grid", DEFAULT_LAYER] {
        let mut d = drawing();
        let before = d.export_fm();
        let old = file(&d);
        let base = d.status().revision;
        let preview = run(&mut d, Action::Preview, REVIEWED, vec![merge("Roof", into)]);
        assert!(matches!(preview.results.as_slice(),
            [Outcome::Layer{layer,active:true}] if layer.name == into));
        assert_eq!(d.status().revision, base);
        assert_eq!(d.export_fm(), before);
        let result = run(&mut d, Action::Apply, REVIEWED, vec![merge("Roof", into)]);
        let c = &result.events[0].changes;
        assert_eq!(c.layers_removed, ["Roof"]);
        assert!(c.layers_added.is_empty() && c.layers_updated.is_empty());
        assert!(c.scenes_changed && c.sections_changed && c.layer_folders_changed);
        assert!(c.created.is_empty() && c.removed.is_empty());
        let active = c.active_layer.as_ref().unwrap();
        assert_eq!(active.before, "Roof");
        assert_eq!(active.after, into);
        assert_eq!(d.pending_layer_removal(), None);
        let saved = d.export_fm();
        let mut reopened = Document::from_fm(&saved).unwrap();
        assert_eq!(reopened.export_fm(), saved);
        assert_eq!(reopened.layer_folders()[0].name, "Upper");
        assert_eq!(reopened.sections()[0].layer_name(), into);
        let fresh = file(&reopened);
        let scene = &fresh["scene"];
        assert_eq!(scene["protos"], old["scene"]["protos"]);
        assert_eq!(scene["groups"][0], old["scene"]["groups"][0]);
        assert_eq!(scene["layers"][1], old["scene"]["layers"][2]);
        let mut expected = old["scene"]["named_scenes"].clone();
        for view in expected["views"].as_array_mut().unwrap() {
            view["hidden_layers"]
                .as_array_mut()
                .unwrap()
                .retain(|key| key != "Roof");
        }
        assert_eq!(scene["named_scenes"], expected);
        let mut section = old["scene"]["sections"][0].clone();
        if into == DEFAULT_LAYER {
            section.as_object_mut().unwrap().remove("layer");
            assert!(scene.get("active_layer").is_none());
            assert!(scene["groups"][1].get("layer").is_none());
        } else {
            section["layer"] = json!(into);
            assert_eq!(scene["active_layer"], into);
            assert_eq!(scene["groups"][1]["layer"], into);
        }
        assert_eq!(scene["sections"][0], section);
        assert!(!reopened.layer_usage().held.contains("Roof"));
        let views = &expected["views"];
        for i in [1usize, 0] {
            edit(
                &mut reopened,
                json!([{"op":"edit_scene","edit":{"kind":"show","id":views[i]["id"]}}]),
            );
            let draw = reopened.drawing(&mut Default::default()).unwrap();
            assert_eq!(draw.items[0].visible, i == 0);
            assert_eq!(draw.items[1].visible, into == DEFAULT_LAYER || i == 0);
        }
        let undo = run(&mut d, Action::Undo, Access::OWNER, vec![]);
        assert_eq!(*undo.events[0].changes, c.inverse());
        assert_eq!(d.pending_layer_removal(), Some(("Roof", into)));
        assert_eq!(d.export_fm(), before);
        let redo = run(&mut d, Action::Redo, REVIEWED, vec![]);
        assert_eq!(&redo.events[0].changes, c);
        assert_eq!(d.pending_layer_removal(), None);
        assert_eq!(d.export_fm(), saved);
    }
}

#[test]
fn layer_merge_empty_source_and_history_review_track_only_the_next_redo() {
    let mut d = Document::default();
    edit(
        &mut d,
        json!([
            {"op":"define_layer","name":"Other"},
            {"op":"define_layer","name":"Empty"},
            {"op":"define_layer","name":"Last"},
            {"op":"activate_layer","name":"Other"}
        ]),
    );
    let before = d.export_fm();
    let reply = run(
        &mut d,
        Action::Apply,
        REVIEWED,
        vec![merge("Empty", DEFAULT_LAYER)],
    );
    let c = &reply.events[0].changes;
    assert_eq!(c.layers_removed, ["Empty"]);
    assert!(c.active_layer.is_none() && c.updated.is_empty());
    assert!(!c.scenes_changed && !c.sections_changed && !c.layer_folders_changed);
    let saved = d.export_fm();
    assert_eq!(Document::from_fm(&saved).unwrap().export_fm(), saved);
    edit(
        &mut d,
        json!([{"op":"rename_layer","name":"Last","new_name":"Renamed"}]),
    );
    run(&mut d, Action::Undo, Access::OWNER, vec![]);
    assert_eq!(d.pending_layer_removal(), None);
    run(&mut d, Action::Undo, Access::OWNER, vec![]);
    assert_eq!(d.pending_layer_removal(), Some(("Empty", DEFAULT_LAYER)));
    assert_eq!(d.export_fm(), before);
    run(&mut d, Action::Redo, REVIEWED, vec![]);
    assert_eq!(d.pending_layer_removal(), None);
    assert_eq!(d.export_fm(), saved);
    run(&mut d, Action::Redo, Access::OWNER, vec![]);
    assert_eq!(file(&d)["scene"]["layers"][2]["name"], "Renamed");
}

#[test]
fn layer_merge_requires_current_workbench_confirmation_on_apply_and_redo() {
    let mut d = drawing();
    let before = d.export_fm();
    let step = merge("Roof", "Grid");
    let mut mixed = command(&d, Action::Apply, vec![step.clone()]);
    mixed.steps.push(Step::DefineLayer {
        name: "Extra".into(),
    });
    reject(&mut d, mixed, REVIEWED, workbench());
    let unreviewed = command(&d, Action::Preview, vec![step.clone()]);
    reject(&mut d, unreviewed, Access::OWNER, workbench());
    for action in [Action::Apply, Action::Redo] {
        let steps = if action == Action::Apply {
            vec![step.clone()]
        } else {
            vec![]
        };
        let req = command(&d, action, steps.clone());
        for source in [
            EventSource::default(),
            EventSource {
                entry: EventEntry::Cli,
                ..Default::default()
            },
            EventSource {
                entry: EventEntry::Mcp,
                ..Default::default()
            },
            EventSource {
                plugin_command: Some("sample.layer".into()),
                ..workbench()
            },
        ] {
            reject(&mut d, req.clone(), REVIEWED, source);
        }
        for denied in [Access::OWNER, LIMITED, Access::READ] {
            reject(&mut d, req.clone(), denied, workbench());
        }
        for base in [None, Some("stale".into())] {
            let mut bad = req.clone();
            bad.base = base;
            reject(&mut d, bad, REVIEWED, workbench());
        }
        let control = RequestControl::default();
        assert!(control.cancel());
        let r = d.execute_from(REVIEWED, req.clone(), &control, &workbench());
        assert!(!r.ok && r.events.is_empty());
        assert_eq!(r.error.unwrap().code, "cancelled");
        assert!(!d.execute_gesture(req).ok);
        assert_eq!(d.export_fm(), before);
        if action == Action::Redo {
            assert_eq!(d.pending_layer_removal(), Some(("Roof", "Grid")));
        }
        run(&mut d, action, REVIEWED, steps);
        let undo = command(&d, Action::Undo, vec![]);
        reject(&mut d, undo, LIMITED, workbench());
        run(&mut d, Action::Undo, Access::OWNER, vec![]);
        assert_eq!(d.export_fm(), before);
    }
}

#[test]
fn layer_merge_never_creates_destinations_or_moves_locked_or_hidden_layers() {
    let mut d = drawing();
    for (name, into) in [
        (DEFAULT_LAYER, "Grid"),
        ("Roof", "Roof"),
        ("Missing", "Grid"),
        ("Roof", "Missing"),
    ] {
        let req = command(&d, Action::Apply, vec![merge(name, into)]);
        reject(&mut d, req, REVIEWED, workbench());
    }
    for name in ["Roof", "Grid", DEFAULT_LAYER] {
        for (field, value) in [("visible", false), ("locked", true)] {
            edit(
                &mut d,
                json!([{"op":"set_layer_state","name":name,(field):value}]),
            );
            let target = if name == DEFAULT_LAYER {
                DEFAULT_LAYER
            } else {
                "Grid"
            };
            let req = command(&d, Action::Apply, vec![merge("Roof", target)]);
            reject(&mut d, req, REVIEWED, workbench());
            run(&mut d, Action::Undo, Access::OWNER, vec![]);
        }
    }
}
