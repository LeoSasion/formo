// SPDX-License-Identifier: GPL-3.0-or-later
//! A project masonry library is a resource, never a set of materialized layer overrides.
use formo_api::{
    Action, BrickSize, EventEntry, EventSource, EventTopic, HatchPattern, Outcome, Reply, Request,
    Step,
};
use formo_core::model::{Access, Document, RequestControl};
use serde_json::{json, Value};

fn workbench() -> EventSource {
    EventSource {
        entry: EventEntry::Workbench,
        plugin_command: None,
    }
}

fn request(d: &Document, action: Action, template: Option<&Value>) -> Request {
    let mut req = Request::new(action);
    req.base = Some(d.status().revision);
    if let Some(value) = template {
        req.steps.push(Step::ImportLayerTemplate {
            text: value.to_string(),
        });
    }
    req
}

fn run(d: &mut Document, action: Action, template: Option<&Value>) -> Reply {
    let req = request(d, action, template);
    let r = d.execute_from(Access::OWNER, req, &RequestControl::default(), &workbench());
    assert!(r.ok, "{r:?}");
    r
}

fn reject(d: &mut Document, req: Request, access: Access, source: EventSource) {
    let before = (d.status(), d.export_fm());
    let r = d.execute_from(access, req, &RequestControl::default(), &source);
    assert!(!r.ok && r.events.is_empty(), "{r:?}");
    assert_eq!((d.status(), d.export_fm()), before);
}

fn exported(d: &Document) -> Value {
    serde_json::from_str(&d.export_layer_template().unwrap()).unwrap()
}

fn project(bricks: Value) -> Value {
    json!({"ingetrazo_layers":1,"layers":[{"name":"Layer 0"}],"bricks":bricks})
}

fn counts(r: &Reply, added: usize, updated: usize) {
    assert_eq!(
        r.results,
        [Outcome::LayerTemplateImported { added, updated }]
    );
}

fn check_event(r: &Reply, updated: &[&str]) {
    assert_eq!(r.events.len(), 1);
    let c = &r.events[0].changes;
    assert!(c.layer_template_changed && c.patterns_changed && !c.line_types_changed);
    assert!(!c.project_brick_changed);
    assert!(c.topics.contains(&EventTopic::Layers) && c.topics.contains(&EventTopic::DocumentData));
    assert_eq!(c.layers_updated.as_slice(), updated);
    assert!(c.updated.is_empty() && c.created.is_empty() && c.removed.is_empty());
    assert!(c.active_layer.is_none() && !c.scenes_changed && !c.sections_changed);
}

#[test]
fn layer_bricks_table_only_changes_are_authorized_previewable_and_reversible() {
    let mut d = Document::default();
    let original = d.export_fm();
    let first = project(json!({"block":[390.0,90.0,190.0,8.0]}));
    let second = project(json!({"brick":[235.125,110.0,72.0,9.0,11.0]}));
    let limited = Access {
        resources: false,
        ..Access::OWNER
    };
    for action in [Action::Apply, Action::Preview] {
        let req = request(&d, action, Some(&first));
        reject(&mut d, req.clone(), limited, workbench());
        reject(&mut d, req.clone(), Access::OWNER, EventSource::default());
        reject(
            &mut d,
            req.clone(),
            Access::OWNER,
            EventSource {
                plugin_command: Some("sample.bricks".into()),
                ..workbench()
            },
        );
        let mut mixed = req.clone();
        mixed.steps.push(Step::DefineLayer {
            name: "Other".into(),
        });
        reject(&mut d, mixed, Access::OWNER, workbench());
    }
    let stale = request(&d, Action::Apply, Some(&second));
    let preview = run(&mut d, Action::Preview, Some(&first));
    counts(&preview, 0, 0);
    assert!(preview.events.is_empty() && d.brick_library().is_empty());
    assert_eq!(d.export_fm(), original);
    let r = run(&mut d, Action::Apply, Some(&first));
    counts(&r, 0, 0);
    check_event(&r, &[]);
    let one = d.export_fm();
    assert_ne!(one, original);
    reject(&mut d, stale, Access::OWNER, workbench());
    let r = run(&mut d, Action::Apply, Some(&second));
    counts(&r, 0, 0);
    check_event(&r, &[]);
    let two = d.export_fm();
    let restored = Document::from_fm(&two).unwrap();
    assert_eq!(restored.export_fm(), two);
    assert_eq!(
        restored.brick_library().get(HatchPattern::Block),
        Some(BrickSize::Common([390., 90., 190., 8.]))
    );
    assert_eq!(
        restored.brick_library().get(HatchPattern::BrickHeader),
        Some(BrickSize::Separate([235.125, 110., 72., 9., 11.]))
    );
    assert_eq!(
        exported(&restored)["bricks"]["block"],
        first["bricks"]["block"]
    );

    let undo = request(&d, Action::Undo, None);
    reject(&mut d, undo, limited, workbench());
    check_event(&run(&mut d, Action::Undo, None), &[]);
    assert_eq!(d.export_fm(), one);
    let status = d.status();
    let skipped = run(&mut d, Action::Apply, Some(&first));
    counts(&skipped, 0, 0);
    assert!(skipped.events.is_empty());
    assert_eq!(d.status(), status);
    let redo = request(&d, Action::Redo, None);
    reject(&mut d, redo, limited, workbench());
    check_event(&run(&mut d, Action::Redo, None), &[]);
    assert_eq!(d.export_fm(), two);
    run(&mut d, Action::Undo, None);
    run(&mut d, Action::Undo, None);
    assert_eq!(d.export_fm(), original);
    assert!(d.brick_library().is_empty());
}

#[test]
fn layer_bricks_protect_unlisted_and_locked_inheritors_even_in_mixed_imports() {
    for locked in [false, true] {
        let mut d = Document::default();
        let mut initial = json!({"ingetrazo_layers":1,"layers":[
            {"name":"Bond","hatch":"brick_header","visible":false},
            {"name":"Wall","hatch":"brick"}
        ]});
        if locked {
            initial["layers"][0]["locked"] = json!(true);
        }
        run(&mut d, Action::Apply, Some(&initial));
        // Recording an explicit project default is harmless for either user.
        let same = project(json!({"brick":[215.0,102.5,65.0,10.0]}));
        let r = run(&mut d, Action::Apply, Some(&same));
        check_event(&r, &[]);
        counts(&r, 0, 0);
        let mut incoming = json!({"ingetrazo_layers":1,
            "folders":["Extra"],"layers":[
                {"name":"Wall","hatch":"brick","color":[0.2,0.5,0.8]},
                {"name":"New","hatch":"block","folder":"Extra"}
            ],
            "linetype_colors":{"dashed":[0.2,0.5,0.8]},
            "bricks":{"block":[390,90,190,10],"brick":[230,110,74,8]}
        });
        if locked {
            incoming["layers"]
                .as_array_mut()
                .unwrap()
                .push(initial["layers"][0].clone());
        }
        for action in [Action::Preview, Action::Apply] {
            let req = request(&d, action, Some(&incoming));
            reject(&mut d, req, Access::OWNER, workbench());
        }
        assert_eq!(exported(&d)["bricks"], same["bricks"]);
        assert!(d.layer_folders().is_empty());
    }
}

#[test]
fn layer_bricks_listed_inheritors_update_once_without_materializing_overrides() {
    let mut d = Document::default();
    let initial = json!({"ingetrazo_layers":1,"layers":[
        {"name":"Wall","hatch":"brick"},
        {"name":"Bond","hatch":"brick_header","visible":false,"printable":false},
        {"name":"Fixed","hatch":"brick","locked":true,"brick":[215.0,102.5,65.0,10.0]},
        {"name":"Unused","hatch":"block"}
    ],"bricks":{"brick":[215.0,102.5,65.0,10.0],"block":[390.0,140.0,190.0,9.0]}});
    run(&mut d, Action::Apply, Some(&initial));
    let before = d.export_fm();
    let incoming = json!({"ingetrazo_layers":1,"layers":[
        {"name":"Wall","hatch":"brick","color":[0.2,0.5,0.8]},
        {"name":"Bond","hatch":"brick_header"},
        {"name":"New","hatch":"brick","visible":false}
    ],"bricks":{"brick":[245.0,115.0,70.0,9.0,12.0]}});
    let preview = run(&mut d, Action::Preview, Some(&incoming));
    counts(&preview, 1, 2);
    assert_eq!(d.export_fm(), before);
    let r = run(&mut d, Action::Apply, Some(&incoming));
    counts(&r, 1, 2);
    check_event(&r, &["Bond", "Wall"]);
    assert_eq!(r.events[0].changes.layers_added, ["New"]);
    let saved = d.export_fm();
    let mut opened = Document::from_fm(&saved).unwrap();
    let standard = exported(&opened);
    let rows = &standard["layers"];
    assert_eq!(rows[1], incoming["layers"][0]);
    assert_eq!(rows[2], initial["layers"][1]);
    assert_eq!(rows[3], initial["layers"][2]);
    assert_eq!(rows[4], initial["layers"][3]);
    assert_eq!(rows[5], incoming["layers"][2]);
    assert_eq!(standard["bricks"]["brick"], incoming["bricks"]["brick"]);
    assert_eq!(standard["bricks"]["block"], initial["bricks"]["block"]);
    let skipped = run(&mut opened, Action::Apply, Some(&incoming));
    counts(&skipped, 0, 0);
    assert!(skipped.events.is_empty());
    assert_eq!(opened.export_fm(), saved);
    let undo = run(&mut d, Action::Undo, None);
    assert_eq!(*undo.events[0].changes, r.events[0].changes.inverse());
    assert_eq!(d.export_fm(), before);
    let redo = run(&mut d, Action::Redo, None);
    assert_eq!(redo.events[0].changes, r.events[0].changes);
    assert_eq!(d.export_fm(), saved);
}

const CHILE: BrickSize = BrickSize::Common([290., 140., 71., 10.]);

fn set_request(d: &Document, action: Action, layer: &str, size: BrickSize) -> Request {
    let mut req = request(d, action, None);
    let step = Step::SetProjectBrick {
        layer: layer.into(),
        size,
    };
    assert!(step.writes_resources());
    req.steps.push(step);
    req
}

fn set_size(d: &mut Document, action: Action, layer: &str, size: BrickSize) -> Reply {
    let req = set_request(d, action, layer, size);
    let r = d.execute_from(Access::OWNER, req, &RequestControl::default(), &workbench());
    assert!(r.ok, "{r:?}");
    r
}

fn refused_size(d: &mut Document, layer: &str, size: BrickSize, code: &str) {
    let before = (d.status(), d.export_fm());
    for action in [Action::Preview, Action::Apply] {
        let req = set_request(d, action, layer, size);
        let r = d.execute_from(Access::OWNER, req, &RequestControl::default(), &workbench());
        assert!(!r.ok && r.events.is_empty(), "{r:?}");
        assert_eq!(r.error.unwrap().code, code);
        assert_eq!((d.status(), d.export_fm()), before);
    }
}

fn project_event(r: &Reply, users: &[&str], table_changed: bool) {
    assert_eq!(r.events.len(), 1);
    let c = &r.events[0].changes;
    assert!(c.project_brick_changed && !c.layer_template_changed && !c.line_types_changed);
    assert_eq!(c.patterns_changed, table_changed);
    assert!(c.topics.contains(&EventTopic::Layers));
    assert_eq!(c.layers_updated.as_slice(), users);
    assert!(c.layers_added.is_empty() && c.layers_removed.is_empty());
    assert!(c.active_layer.is_none() && !c.layer_print_changed && !c.layer_folders_changed);
}

#[test]
fn layer_bricks_project_size_clears_only_the_chosen_family_and_resets_after_reopen() {
    // The legacy "once for the whole document" case plus a matching override
    // on a second bond and an unrelated, protected block layer.
    let mut d = Document::default();
    let initial = json!({"ingetrazo_layers":1,"layers":[
        {"name":"A","hatch":"brick","brick":[240.0,115.0,50.0,10.0],
            "hatch_angle":30.0,"hatch_scale":1.25,"joints":"double","mortar":true},
        {"name":"B","hatch":"brick_bond","printable":false},
        {"name":"C","hatch":"block","locked":true,"brick":[390.0,90.0,190.0,10.0]},
        {"name":"D","hatch":"brick_header","brick":[290.0,140.0,71.0,10.0]}
    ],"bricks":{"block":[390.0,140.0,190.0,8.0]}});
    run(&mut d, Action::Apply, Some(&initial));
    let before = d.export_fm();
    let preview = set_size(&mut d, Action::Preview, "A", CHILE);
    assert!(preview.events.is_empty());
    assert!(matches!(preview.results.as_slice(),
        [Outcome::Layer{layer,active:false}] if layer.name=="A" && layer.hatch.unwrap().brick_mm.is_none()));
    assert_eq!(d.export_fm(), before);
    let r = set_size(&mut d, Action::Apply, "A", CHILE);
    project_event(&r, &["A", "B", "D"], true);
    assert_eq!(r.results, preview.results);
    let after = d.export_fm();
    let mut reopened = Document::from_fm(&after).unwrap();
    assert_eq!(reopened.export_fm(), after);
    let mut expected = initial["layers"].clone();
    for index in [0usize, 3] {
        expected[index].as_object_mut().unwrap().remove("brick");
    }
    let standard = exported(&reopened);
    assert_eq!(
        &standard["layers"].as_array().unwrap()[1..],
        expected.as_array().unwrap().as_slice()
    );
    assert_eq!(standard["bricks"]["block"], initial["bricks"]["block"]);
    assert_eq!(standard["bricks"]["brick"], json!(CHILE));
    let status = reopened.status();
    let same = set_size(&mut reopened, Action::Apply, "B", CHILE);
    assert!(same.events.is_empty());
    assert_eq!(reopened.status(), status);
    let reset = set_size(&mut reopened, Action::Apply, "D", BrickSize::default());
    project_event(&reset, &["A", "B", "D"], true);
    assert_eq!(exported(&reopened)["bricks"], initial["bricks"]);
    let reset_bytes = reopened.export_fm();
    assert_eq!(
        Document::from_fm(&reset_bytes).unwrap().export_fm(),
        reset_bytes
    );
    run(&mut reopened, Action::Undo, None);
    assert_eq!(reopened.export_fm(), after);

    let limited = Access {
        resources: false,
        ..Access::OWNER
    };
    let denied = request(&d, Action::Undo, None);
    reject(&mut d, denied, limited, workbench());
    let undo = run(&mut d, Action::Undo, None);
    project_event(&undo, &["A", "B", "D"], true);
    assert_eq!(*undo.events[0].changes, r.events[0].changes.inverse());
    assert_eq!(d.export_fm(), before);
    let denied = request(&d, Action::Redo, None);
    reject(&mut d, denied, limited, workbench());
    let redo = run(&mut d, Action::Redo, None);
    assert_eq!(redo.events[0].changes, r.events[0].changes);
    assert_eq!(d.export_fm(), after);
}

#[test]
fn layer_bricks_project_size_protects_changed_inheritors_and_equal_overrides() {
    for locked in [false, true] {
        let mut initial = json!({"ingetrazo_layers":1,"layers":[
            {"name":"Layer 0","hatch":"brick","brick":[240.0,110.0,60.0,8.0]},
            {"name":"Peer","hatch":"brick_header"}
        ],"bricks":{"brick":CHILE}});
        if locked {
            initial["layers"][1]["locked"] = json!(true);
        } else {
            initial["layers"][1]["visible"] = json!(false);
        }
        let mut d = Document::default();
        run(&mut d, Action::Apply, Some(&initial));
        refused_size(&mut d, "Peer", CHILE, "layer");
        refused_size(
            &mut d,
            "Layer 0",
            BrickSize::default(),
            "project_brick_locked",
        );
        let original = d.export_fm();
        // Only Layer 0 loses its private size. The peer already inherits this one.
        let r = set_size(&mut d, Action::Apply, "Layer 0", CHILE);
        project_event(&r, &["Layer 0"], false);
        assert!(matches!(
            r.results.as_slice(),
            [Outcome::Layer { active: true, .. }]
        ));
        let undo = run(&mut d, Action::Undo, None);
        project_event(&undo, &["Layer 0"], false);
        assert_eq!(d.export_fm(), original);
        // The peer would lose its own explicit value, even though the size is equal.
        initial["layers"][1]["brick"] = json!(CHILE);
        let mut protected = Document::default();
        run(&mut protected, Action::Apply, Some(&initial));
        refused_size(&mut protected, "Layer 0", CHILE, "project_brick_locked");
    }
}

#[test]
fn layer_bricks_project_size_requires_valid_current_workbench_step() {
    let mut d = Document::default();
    let template = json!({"ingetrazo_layers":1,"layers":[
        {"name":"Wall","hatch":"block"},{"name":"Door","hatch":"wood"}
    ]});
    run(&mut d, Action::Apply, Some(&template));
    refused_size(&mut d, "wall", CHILE, "missing_layer");
    refused_size(&mut d, "Door", CHILE, "layer_hatch");
    refused_size(&mut d, "Layer 0", CHILE, "layer_hatch");
    refused_size(
        &mut d,
        "Wall",
        BrickSize::Common([100., 210., 10., 8.]),
        "layer_hatch",
    );
    for action in [Action::Preview, Action::Apply] {
        let req = set_request(&d, action, "Wall", CHILE);
        for access in [
            Access::READ,
            Access {
                resources: false,
                ..Access::OWNER
            },
        ] {
            reject(&mut d, req.clone(), access, workbench());
        }
        reject(&mut d, req.clone(), Access::OWNER, EventSource::default());
        reject(
            &mut d,
            req.clone(),
            Access::OWNER,
            EventSource {
                plugin_command: Some("sample.bricks".into()),
                ..workbench()
            },
        );
        for base in [None, Some("stale".into())] {
            let mut bad = req.clone();
            bad.base = base;
            reject(&mut d, bad, Access::OWNER, workbench());
        }
        let mut mixed = req.clone();
        mixed.steps.push(Step::DefineLayer {
            name: "Other".into(),
        });
        reject(&mut d, mixed, Access::OWNER, workbench());
        let control = RequestControl::default();
        assert!(control.cancel());
        let before = (d.status(), d.export_fm());
        let r = d.execute_from(Access::OWNER, req, &control, &workbench());
        assert!(!r.ok && r.events.is_empty());
        assert_eq!(r.error.unwrap().code, "cancelled");
        assert_eq!((d.status(), d.export_fm()), before);
    }
    let size = BrickSize::Separate([440., 190., 240., 8., 12.]);
    let applied = set_size(&mut d, Action::Apply, "Wall", size);
    project_event(&applied, &["Wall"], true);
    assert_eq!(exported(&d)["bricks"], json!({"block":size}));
    let reset = set_size(
        &mut d,
        Action::Apply,
        "Wall",
        HatchPattern::Block.default_brick_size(),
    );
    project_event(&reset, &["Wall"], true);
    assert!(exported(&d).get("bricks").is_none());
}
