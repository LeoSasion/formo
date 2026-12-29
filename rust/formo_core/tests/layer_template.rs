// SPDX-License-Identifier: GPL-3.0-or-later
//! Workbench-bound layer template merges use the document's single history.
use formo_api::{Action, EventEntry, EventSource, Outcome, Reply, Request, Step};
use formo_core::model::{Access, Document, RequestControl};
use serde_json::{json, Value};

const WITHOUT_RESOURCES: Access = Access {
    resources: false,
    ..Access::OWNER
};

fn source() -> EventSource {
    EventSource {
        entry: EventEntry::Workbench,
        plugin_command: None,
    }
}

fn import(template: &Value) -> Step {
    serde_json::from_value(json!({"op":"import_layer_template","text":template.to_string()}))
        .unwrap()
}

fn request(d: &Document, action: Action, steps: Vec<Step>) -> Request {
    let mut req = Request::new(action);
    req.base = Some(d.status().revision);
    req.steps = steps;
    req
}

fn run(d: &mut Document, action: Action, steps: Vec<Step>) -> Reply {
    let req = request(d, action, steps);
    let r = d.execute_from(Access::OWNER, req, &RequestControl::default(), &source());
    assert!(r.ok, "{r:?}");
    r
}

fn reject(d: &mut Document, req: Request, access: Access, entry: EventSource) {
    let before = (d.status(), d.export_fm());
    let r = d.execute_from(access, req, &RequestControl::default(), &entry);
    assert!(!r.ok && r.events.is_empty(), "{r:?}");
    assert_eq!((d.status(), d.export_fm()), before);
}

fn reject_import(d: &mut Document, template: &Value) {
    let req = request(d, Action::Apply, vec![import(template)]);
    reject(d, req, Access::OWNER, source());
}

fn model() -> Document {
    let mut d = Document::default();
    let setup = serde_json::from_value(json!([
        {"op":"define_layer","name":"Roof"},
        {"op":"define_layer","name":"Locked"},
        {"op":"define_layer","name":"Active"},
        {"op":"activate_layer","name":"Roof"},
        {"op":"rectangle","size":[2.5,1.25]},
        {"op":"activate_layer","name":"Active"},
        {"op":"set_layer_state","name":"Roof","visible":false},
        {"op":"set_layer_state","name":"Locked","locked":true}
    ]))
    .unwrap();
    run(&mut d, Action::Apply, setup);
    run(
        &mut d,
        Action::Apply,
        vec![Step::SetLayerPrint {
            layers: vec!["Roof".into()],
            printable: false,
        }],
    );
    d
}

fn template() -> Value {
    json!({
        "ingetrazo_layers":1,
        "folders":["Site","Envelope","Empty"],
        "folder_parents":{"Envelope":"Site","Empty":"Envelope"},
        "layers":[
            {"name":"Layer 0","color":[0.25,0.5,0.75]},
            {"name":"Roof","folder":"Envelope","linetype":"dashed","hatch":"brick"},
            {"name":"Locked","visible":false,"printable":false},
            {"name":"Footing","visible":false,"locked":true,"printable":false,"folder":"Site"},
            {"name":"Gas","linetype":"lin:GAS"}
        ],
        "line_types":{"GAS":{"label":"Gas","pattern":[5.,-4.,0.,-2.],"color":[0.5,0.25,0.75]}},
        "linetype_colors":{"dashed":[0.125,0.25,0.5]}
    })
}

fn verify_counts(r: &Reply, added: usize, updated: usize) {
    assert_eq!(
        r.results,
        [Outcome::LayerTemplateImported { added, updated }]
    );
}

fn verify_event(r: &Reply, undo: bool) {
    assert_eq!(r.events.len(), 1);
    let c = &r.events[0].changes;
    assert!(c.layer_template_changed && c.layer_folders_changed && c.line_types_changed);
    assert!(!c.layer_print_changed && c.active_layer.is_none());
    assert!(c.updated.is_empty() && c.created.is_empty() && c.removed.is_empty());
    assert_eq!(c.layers_updated, ["Layer 0", "Roof"]);
    if undo {
        assert_eq!(c.layers_removed, ["Footing", "Gas"]);
    } else {
        assert_eq!(c.layers_added, ["Footing", "Gas"]);
    }
}

fn check_no_change(d: &mut Document, input: &Value) {
    let before = (d.status(), d.export_fm());
    let r = run(d, Action::Apply, vec![import(input)]);
    verify_counts(&r, 0, 0);
    assert!(r.events.is_empty());
    assert_eq!((d.status(), d.export_fm()), before);
}

#[test]
fn template_without_folders_still_reaches_document_subscriptions() {
    use formo_api::EventTopic::{DocumentData, Layers};
    let mut d = Document::default();
    let template = json!({"ingetrazo_layers":1,"layers":[{"name":"Stone"}]});
    for r in [
        run(&mut d, Action::Apply, vec![import(&template)]),
        run(&mut d, Action::Undo, vec![]),
        run(&mut d, Action::Redo, vec![]),
    ] {
        assert_eq!(r.events.len(), 1);
        let c = &r.events[0].changes;
        assert!(c.layer_template_changed && !c.layer_folders_changed);
        assert!(c.topics.contains(&Layers) && c.topics.contains(&DocumentData));
    }
}

#[test]
fn layer_template_merge_keeps_screen_state_and_records_one_reversible_event() {
    let mut d = model();
    let input = template();
    let before = d.export_fm();
    let preview = run(&mut d, Action::Preview, vec![import(&input)]);
    verify_counts(&preview, 2, 2);
    assert!(preview.events.is_empty());
    assert_eq!(d.export_fm(), before);
    let result = run(&mut d, Action::Apply, vec![import(&input)]);
    verify_counts(&result, 2, 2);
    verify_event(&result, false);
    let after = d.export_fm();
    let mut opened = Document::from_fm(&after).unwrap();
    assert_eq!(opened.export_fm(), after);
    let folders = opened.layer_folders();
    assert_eq!(
        folders.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
        ["Site", "Envelope", "Empty"]
    );
    assert_eq!(folders[2].parent.as_deref(), Some("Envelope"));
    let old: Value = serde_json::from_slice(&before).unwrap();
    let saved: Value = serde_json::from_slice(&after).unwrap();
    let scene = &saved["scene"];
    for key in ["active_layer", "groups", "protos"] {
        assert_eq!(scene[key], old["scene"][key]);
    }
    let rows = &scene["layers"];
    assert_eq!(rows[0]["color"], input["layers"][0]["color"]);
    assert_eq!(
        rows[1],
        json!({
            "name":"Roof","folder":"Envelope","linetype":"dashed","hatch":"brick",
            "visible":false,"printable":false
        })
    );
    assert_eq!(rows[2], json!({"name":"Locked","locked":true}));
    assert_eq!(rows[3], json!({"name":"Active"}));
    assert_eq!(rows[4], input["layers"][3]);
    assert_eq!(rows[5], input["layers"][4]);
    assert_eq!(scene["line_types"], input["line_types"]);
    assert_eq!(scene["linetype_colors"], input["linetype_colors"]);
    check_no_change(&mut opened, &input);
    check_no_change(&mut d, &input);
    let undo = request(&d, Action::Undo, vec![]);
    reject(&mut d, undo, WITHOUT_RESOURCES, source());
    verify_event(&run(&mut d, Action::Undo, vec![]), true);
    assert_eq!(d.export_fm(), before);
    // A skipped import must leave the real redo available.
    check_no_change(
        &mut d,
        &json!({"ingetrazo_layers":1,"folders":[],"layers":[{"name":"Locked"}]}),
    );
    let redo = request(&d, Action::Redo, vec![]);
    reject(&mut d, redo, WITHOUT_RESOURCES, source());
    verify_event(&run(&mut d, Action::Redo, vec![]), false);
    assert_eq!(d.export_fm(), after);
    for layer in ["Roof", "Locked", "Footing"] {
        let activate = request(
            &d,
            Action::Apply,
            vec![Step::ActivateLayer { name: layer.into() }],
        );
        reject(&mut d, activate, Access::OWNER, source());
    }
}

#[test]
fn layer_template_rejects_conflicts_and_stale_or_untrusted_imports_atomically() {
    let mut d = model();
    let input = template();
    let valid = request(&d, Action::Apply, vec![import(&input)]);
    reject(&mut d, valid.clone(), WITHOUT_RESOURCES, source());
    reject(&mut d, valid.clone(), Access::OWNER, EventSource::default());
    reject(
        &mut d,
        valid.clone(),
        Access::OWNER,
        EventSource {
            plugin_command: Some("sample.import".into()),
            ..source()
        },
    );
    for base in [None, Some("stale".into())] {
        let mut bad = valid.clone();
        bad.base = base;
        reject(&mut d, bad, Access::OWNER, source());
    }
    let mut mixed = valid;
    mixed.steps.push(Step::DefineLayer {
        name: "Extra".into(),
    });
    reject(&mut d, mixed, Access::OWNER, source());
    for (path, value) in [
        ("/layers/2", json!({"name":"Locked","folder":"Site"})),
        ("/layers/2", json!({"name":"Locked","linetype":"dotted"})),
        ("/layers/3/name", json!("Roof")),
        ("/layers/4/linetype", json!("lin:Missing")),
        ("/folder_parents/Envelope", json!("Empty")),
    ] {
        let mut bad = input.clone();
        *bad.pointer_mut(path).unwrap() = value;
        reject_import(&mut d, &bad);
    }
    run(&mut d, Action::Apply, vec![import(&input)]);
    for (path, value) in [
        ("/folder_parents/Empty", json!("Site")),
        ("/line_types/GAS/pattern", json!([2., -1.])),
        ("/linetype_colors/dashed", json!([1., 0., 0.])),
    ] {
        let mut bad = input.clone();
        *bad.pointer_mut(path).unwrap() = value;
        bad["layers"]
            .as_array_mut()
            .unwrap()
            .push(json!({"name":"Extra"}));
        reject_import(&mut d, &bad);
    }
}

#[test]
fn layer_template_protects_unlisted_and_locked_users_of_shared_colours() {
    let mut d = model();
    let mut input = json!({
        "ingetrazo_layers":1, "folders":[],
        "layers":[{"name":"First","linetype":"dashed"}, {"name":"Second","linetype":"dashed"}]
    });
    run(&mut d, Action::Apply, vec![import(&input)]);
    input["linetype_colors"] = json!({"dashed":[0.25,0.5,0.625]});
    let mut partial = input.clone();
    partial["layers"].as_array_mut().unwrap().pop();
    reject_import(&mut d, &partial);
    let lock =
        serde_json::from_value(json!({"op":"set_layer_state","name":"Second","locked":true}))
            .unwrap();
    run(&mut d, Action::Apply, vec![lock]);
    reject_import(&mut d, &input);
    run(&mut d, Action::Undo, vec![]);
    let before = d.export_fm();
    let changed = run(&mut d, Action::Apply, vec![import(&input)]);
    verify_counts(&changed, 0, 0);
    assert!(changed.events[0].changes.line_types_changed);
    check_no_change(&mut d, &input);
    run(&mut d, Action::Undo, vec![]);
    assert_eq!(d.export_fm(), before);
}

#[test]
fn layer_template_empty_folder_only_import_respects_combined_tree_limit() {
    let mut d = Document::default();
    let before = d.export_fm();
    let mut input = json!({
        "ingetrazo_layers":1,
        "folders":(0..128).map(|i| format!("F{i}")).collect::<Vec<_>>(),
        "layers":[{"name":"Layer 0"}]
    });
    let result = run(&mut d, Action::Apply, vec![import(&input)]);
    verify_counts(&result, 0, 0);
    assert!(result.events[0].changes.layer_folders_changed);
    assert_eq!(
        Document::from_fm(&d.export_fm())
            .unwrap()
            .layer_folders()
            .len(),
        128
    );
    check_no_change(&mut d, &input);
    input["folders"] = json!(["OneMore"]);
    reject_import(&mut d, &input);
    run(&mut d, Action::Undo, vec![]);
    assert_eq!(d.export_fm(), before);
}
