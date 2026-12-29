// SPDX-License-Identifier: GPL-3.0-or-later
use formo_api::{Action, EventEntry, EventSource, Outcome, Reply, Request, Step, DEFAULT_LAYER};
use formo_core::model::{display::DrawingLimits, Access, Document, RequestControl};
use serde_json::json;

const WITHOUT_RESOURCES: Access = Access {
    resources: false,
    ..Access::OWNER
};

fn workbench() -> EventSource {
    EventSource {
        entry: EventEntry::Workbench,
        plugin_command: None,
    }
}

fn request(d: &Document, action: Action, steps: Vec<Step>) -> Request {
    let mut req = Request::new(action);
    req.base = Some(d.status().revision);
    req.steps = steps;
    req
}

fn print(names: &[&str], printable: bool) -> Step {
    serde_json::from_value(json!({
        "op":"set_layer_print", "layers":names, "printable":printable
    }))
    .unwrap()
}

fn run(d: &mut Document, action: Action, steps: Vec<Step>) -> Reply {
    let req = request(d, action, steps);
    let reply = d.execute_from(Access::OWNER, req, &RequestControl::default(), &workbench());
    assert!(reply.ok, "{reply:?}");
    reply
}

fn reject(d: &mut Document, req: Request, access: Access, source: EventSource) {
    let before = (d.status(), d.export_fm());
    let reply = d.execute_from(access, req, &RequestControl::default(), &source);
    assert!(!reply.ok && reply.events.is_empty(), "{reply:?}");
    assert_eq!((d.status(), d.export_fm()), before);
}

fn model() -> Document {
    let mut d = Document::default();
    bind_screen(&mut d);
    let steps = serde_json::from_value(json!([
        {"op":"define_layer","name":"Hidden"},
        {"op":"define_layer","name":"Locked"},
        {"op":"define_layer","name":"Panel"},
        {"op":"set_layer_state","name":"Hidden","visible":false},
        {"op":"set_layer_state","name":"Locked","locked":true},
        {"op":"activate_layer","name":"Panel"},
        {"op":"box","size":[2.,2.,2.]}
    ]))
    .unwrap();
    let setup = run(&mut d, Action::Apply, steps);
    assert!(!setup.events[0].changes.layer_print_changed);
    let cut = serde_json::from_value(json!({
        "op":"edit_section","edit":{"kind":"place","plane":{"origin":[0,0,1],"normal":[0,0,1]}}
    }))
    .unwrap();
    run(&mut d, Action::Apply, vec![cut]);
    d
}

fn bind_screen(d: &mut Document) {
    d.bind_drawing(DrawingLimits {
        placements: 8,
        triangles: 4096,
        edges: 4096,
    })
    .unwrap();
}

fn check_screen(d: &Document) {
    let drawing = d.window_drawing().unwrap();
    assert_eq!(drawing.active_layer, "Panel");
    assert!(drawing.items[0].visible && drawing.items[0].editable);
    assert_eq!(d.sections()[0].layer_name(), "Panel");
    assert!(!drawing.cuts.contains([0., 0., 2.]));
    assert!(drawing.layers.iter().all(|l| !l.printable));
    assert!(drawing.layers[0].writable() && drawing.layers[3].writable());
    assert!(!drawing.layers[1].visible && !drawing.layers[1].locked);
    assert!(drawing.layers[2].visible && drawing.layers[2].locked);
}

fn check_event(reply: &Reply) {
    assert_eq!(reply.events.len(), 1);
    let changes = &reply.events[0].changes;
    assert_eq!(
        changes.layers_updated,
        ["Hidden", DEFAULT_LAYER, "Locked", "Panel"]
    );
    assert!(changes.layer_print_changed);
    assert!(!changes.layer_folders_changed && !changes.sections_changed);
    assert!(changes.active_layer.is_none() && changes.updated.is_empty());
}

#[test]
fn layer_print_history_requires_resources_and_keeps_screen_cuts_and_redo() {
    let mut d = model();
    let before = d.export_fm();
    let names = ["Panel", "Locked", DEFAULT_LAYER, "Hidden"];
    let preview = run(&mut d, Action::Preview, vec![print(&names, false)]);
    assert!(preview.events.is_empty());
    assert_eq!(d.export_fm(), before);
    let applied = run(&mut d, Action::Apply, vec![print(&names, false)]);
    assert!(matches!(
        applied.results.as_slice(),
        [Outcome::LayerPrint { changed: 4 }]
    ));
    check_event(&applied);
    let after = d.export_fm();
    let mut opened = Document::from_fm(&after).unwrap();
    assert_eq!(opened.export_fm(), after);
    bind_screen(&mut opened);
    check_screen(&opened);
    let undo = request(&d, Action::Undo, vec![]);
    reject(&mut d, undo, WITHOUT_RESOURCES, workbench());
    check_event(&run(&mut d, Action::Undo, vec![]));
    assert_eq!(d.export_fm(), before);
    let status = d.status();
    let same = run(&mut d, Action::Apply, vec![print(&names, true)]);
    assert!(matches!(
        same.results.as_slice(),
        [Outcome::LayerPrint { changed: 0 }]
    ));
    assert!(same.events.is_empty());
    assert_eq!(d.status(), status);
    let redo = request(&d, Action::Redo, vec![]);
    reject(&mut d, redo, WITHOUT_RESOURCES, workbench());
    check_event(&run(&mut d, Action::Redo, vec![]));
    assert_eq!(d.export_fm(), after);
    check_screen(&d);
}

#[test]
fn layer_print_only_reports_changed_rows_and_rename_preserves_the_mark() {
    let mut d = model();
    run(&mut d, Action::Apply, vec![print(&["Panel"], false)]);
    let mixed = run(
        &mut d,
        Action::Apply,
        vec![print(&["Hidden", "Panel"], false)],
    );
    assert_eq!(mixed.events[0].changes.layers_updated, ["Hidden"]);
    assert!(matches!(
        mixed.results.as_slice(),
        [Outcome::LayerPrint { changed: 1 }]
    ));
    let rename = Step::RenameLayer {
        name: "Panel".into(),
        new_name: "Wall".into(),
    };
    let changed = run(&mut d, Action::Apply, vec![rename]);
    assert!(!changed.events[0].changes.layer_print_changed);
    let mut reopened = Document::from_fm(&d.export_fm()).unwrap();
    let same = run(&mut reopened, Action::Apply, vec![print(&["Wall"], false)]);
    assert!(same.events.is_empty());
    let undo = run(&mut d, Action::Undo, vec![]);
    assert!(!undo.events[0].changes.layer_print_changed);
}

#[test]
fn layer_print_rejects_stale_ambiguous_or_unauthorized_batches_atomically() {
    let mut d = model();
    let op = || print(&[DEFAULT_LAYER, "Hidden"], false);
    for steps in [
        vec![op(), op()],
        vec![print(&[], false)],
        vec![print(&[DEFAULT_LAYER, "Missing"], false)],
        vec![print(&["Panel", "Panel"], false)],
        vec![print(&[DEFAULT_LAYER, ""], false)],
    ] {
        let req = request(&d, Action::Apply, steps);
        reject(&mut d, req, Access::OWNER, workbench());
    }
    let valid = request(&d, Action::Apply, vec![op()]);
    let before = (d.status(), d.export_fm());
    let over = print(&vec!["Panel"; formo_api::MAX_OBJECT_EDITS + 1], false);
    let oversized = request(&d, Action::Apply, vec![over]);
    let reply = d.execute_from(
        Access::OWNER,
        oversized,
        &RequestControl::default(),
        &workbench(),
    );
    assert!(!reply.ok && reply.events.is_empty());
    assert_eq!(reply.error.unwrap().code, "limit");
    assert_eq!((d.status(), d.export_fm()), before);
    for base in [None, Some("stale".into())] {
        let mut req = valid.clone();
        req.base = base;
        reject(&mut d, req, Access::OWNER, workbench());
    }
    for access in [Access::READ, WITHOUT_RESOURCES] {
        reject(&mut d, valid.clone(), access, workbench());
    }
    for source in [
        EventSource::default(),
        EventSource {
            plugin_command: Some("sample.print".into()),
            ..workbench()
        },
    ] {
        reject(&mut d, valid.clone(), Access::OWNER, source);
    }
}
