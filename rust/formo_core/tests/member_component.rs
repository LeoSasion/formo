// SPDX-License-Identifier: GPL-3.0-or-later
//! A component made in an open group stays a child of that group.
use formo_api::{Action, ElementSelection, EventEntry, EventSource, Outcome, Reply, Request, Step};
use formo_core::model::{Access, Document, RequestControl};
use serde_json::{Value, json};

fn run(doc: &mut Document, action: &str, steps: Value) -> Reply {
    let request = json!({
        "version":1,"unit":"mm","action":action,"base":doc.status().revision,"steps":steps
    });
    let reply = doc.execute_json(Access::OWNER, &serde_json::to_vec(&request).unwrap());
    assert!(reply.ok, "{reply:?}");
    reply
}

fn scene(doc: &Document) -> Value {
    let bytes = doc.export_fm();
    assert_eq!(Document::from_fm(&bytes).unwrap().export_fm(), bytes);
    serde_json::from_slice::<Value>(&bytes).unwrap()["scene"].clone()
}

fn wall() -> (Document, String, String, String) {
    let mut doc = Document::default();
    let init = run(
        &mut doc,
        "apply",
        json!([
            {"op":"define_layer","name":"Trim"},
            {"op":"define_material","name":"Blue","rgb":[0,0,255]},
            {"op":"define_material","name":"Red","rgb":[255,0,0]},
            {"op":"build_mesh","mesh":{
                "points":[[0,0,0],[1000,0,0],[2000,0,0],[0,1000,0],[1000,1000,0],[2000,1000,0]],
                "edges":[[1,4],[0,1],[1,2],[2,5],[5,4],[4,3],[3,0]],
                "faces":[[[0,1,4,3]],[[1,2,5,4]]]
            },"attributes":{
                "edges":[{"edge":0,"material":"Red","layer":"Trim"}],
                "faces":[{"face":0,"material":"Blue","back_material":"Red"}]
            }},
            {"op":"rectangle","as":"fixed","origin":[3000,0,0],"size":[1000,1000]},
            {"op":"add_dimension","target":{"ref":"fixed"},"binding":{"kind":"span","axis":"x"},
                "offset":[0,200,0]}
        ]),
    );
    let ids = &init.events[0].changes.created;
    let grouped = run(
        &mut doc,
        "apply",
        json!([{"op":"group_objects","name":"Wall","ids":ids}]),
    );
    let parent = json!(grouped)["results"][0]["parent"]["after"]
        .as_str()
        .unwrap()
        .to_owned();
    (doc, parent, ids[0].clone(), ids[1].clone())
}

fn select(doc: &mut Document, root: &str, id: &str, elements: Value) -> ElementSelection {
    let query = run(
        doc,
        "query",
        json!([{"op":"read_meshes","targets":[{"root_id":root,"path":[id]}]}]),
    );
    let handle = &json!(query)["results"][0]["instances"][0]["handle"];
    serde_json::from_value(json!({"id":id,"expected":handle,"elements":elements})).unwrap()
}

fn make(doc: &Document, parent: &str, selection: ElementSelection) -> Request {
    let mut req = Request::new(Action::Apply);
    req.base = Some(doc.status().revision);
    req.steps.push(Step::ComponentMembers {
        path: vec![parent.into()],
        name: "Ladrillo".into(),
        selections: vec![selection],
    });
    req
}

fn child<'a>(scene: &'a Value, id: &str) -> &'a Value {
    scene["groups"][0]["children"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["uid"] == id)
        .unwrap()
}

fn mesh<'a>(scene: &'a Value, id: &str) -> &'a Value {
    &scene["protos"][child(scene, id)["proto"].as_u64().unwrap() as usize]
}

fn apply(doc: &mut Document, parent: &str, pick: &ElementSelection) -> String {
    let before = scene(doc);
    let req = make(doc, parent, pick.clone());
    let reply = doc.execute_gesture(req);
    assert!(reply.ok, "{reply:?}");
    let [Outcome::Object { object }] = reply.results.as_slice() else {
        panic!("{reply:?}");
    };
    assert_eq!(object.prototype_id.as_ref(), Some(&object.id));
    let path = [parent.to_owned()];
    assert_eq!(reply.events.len(), 1);
    let event = &reply.events[0];
    assert!(event.changes.created.is_empty() && event.changes.removed.is_empty());
    let members = event.changes.members.as_ref().unwrap();
    assert_eq!(members.path, path);
    assert_eq!(members.updated, [pick.id.clone()]);
    assert!(members.removed.is_empty());
    if object.id == pick.id {
        assert!(members.created.is_empty());
    } else {
        assert_eq!(members.created, [object.id.clone()]);
    }
    assert!(doc.regroup_rows(event, &[]).is_none());
    let selected = doc.regroup_rows(event, &path).unwrap().0;
    assert_eq!(selected.whole, [object.id.clone()]);
    assert!(selected.parts.is_empty());
    let after = scene(doc);
    assert_eq!(after["groups"].as_array().unwrap().len(), 1);
    assert_eq!(after["groups"][0]["uid"], parent);
    assert_eq!(child(&after, &object.id)["component"], true);
    assert_eq!(child(&after, &object.id)["name"], "Ladrillo");
    assert_eq!(after["dimensions"], before["dimensions"]);
    let undo = run(doc, "undo", json!([]));
    assert_eq!(undo.events.len(), 1);
    assert_eq!(*undo.events[0].changes, event.changes.inverse());
    let restored = doc.regroup_rows(&undo.events[0], &path).unwrap().0;
    assert!(restored.whole.is_empty());
    assert_eq!(restored.parts.len(), 1);
    assert_eq!(restored.parts[&pick.id], pick.elements);
    assert_eq!(scene(doc), before);
    let redo = run(doc, "redo", json!([]));
    assert_eq!(redo.events.len(), 1);
    assert_eq!(redo.events[0].changes, event.changes);
    assert_eq!(
        doc.regroup_rows(&redo.events[0], &path).unwrap().0.whole,
        selected.whole
    );
    assert_eq!(scene(doc), after);
    object.id.clone()
}

#[test]
fn member_component_complete_rows_promote_in_place_with_one_history_entry() {
    let (mut doc, root, id, fixed) = wall();
    let mut elements = vec![json!({"kind":"vertex","index":0})];
    elements.extend((0..7).map(|index| json!({"kind":"edge","index":index})));
    elements.extend((0..2).map(|index| json!({"kind":"face","index":index})));
    let pick = select(&mut doc, &root, &id, json!(elements));
    let before = scene(&doc);
    assert_eq!(apply(&mut doc, &root, &pick), id);
    let after = scene(&doc);
    assert_eq!(after["groups"][0]["children"].as_array().unwrap().len(), 2);
    assert_eq!(after["protos"], before["protos"]);
    assert_eq!(child(&after, &fixed), child(&before, &fixed));
}

#[test]
fn member_component_partial_face_preserves_seam_finishes_and_measured_sibling() {
    let (mut doc, root, id, fixed) = wall();
    let pick = select(
        &mut doc,
        &root,
        &id,
        json!([{"kind":"face","index":0},{"kind":"edge","index":0}]),
    );
    let before = scene(&doc);
    let leaf = apply(&mut doc, &root, &pick);
    assert_ne!(leaf, id);
    let after = scene(&doc);
    assert_eq!(after["groups"][0]["children"].as_array().unwrap().len(), 3);
    assert_eq!(mesh(&after, &fixed), mesh(&before, &fixed));
    let old = mesh(&before, &id);
    let rest = mesh(&after, &id);
    let new = mesh(&after, &leaf);
    assert_eq!(rest["edges"], old["edges"]);
    assert_eq!(rest["faces"], json!([old["faces"][1]]));
    assert_eq!(new["edges"].as_array().unwrap().len(), 4);
    let seam = new["edges"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["layer"] == "Trim")
        .unwrap();
    assert_eq!(seam["material"], old["edges"][0]["material"]);
    assert_eq!(new["faces"].as_array().unwrap().len(), 1);
    assert_eq!(new["faces"][0]["mat"], "Blue");
    assert_eq!(new["faces"][0]["back"], old["faces"][0]["back"]);
}

fn workbench() -> EventSource {
    EventSource {
        entry: EventEntry::Workbench,
        plugin_command: None,
    }
}

fn reject(doc: &mut Document, request: Request, access: Access, source: EventSource) {
    let before = (doc.status(), doc.export_fm());
    let reply = doc.execute_from(access, request, &RequestControl::default(), &source);
    assert!(
        !reply.ok && reply.events.is_empty() && reply.results.is_empty(),
        "{reply:?}"
    );
    assert_eq!((doc.status(), doc.export_fm()), before);
}

#[test]
fn member_component_requires_single_native_write_current_base_and_protocol() {
    let (mut doc, root, id, _) = wall();
    let pick = select(&mut doc, &root, &id, json!([{"kind":"face","index":0}]));
    let req = make(&doc, &root, pick);
    reject(&mut doc, req.clone(), Access::READ, workbench());
    reject(&mut doc, req.clone(), Access::OWNER, EventSource::default());
    let mut plugin = workbench();
    plugin.plugin_command = Some("test.component".into());
    reject(&mut doc, req.clone(), Access::OWNER, plugin);
    let mut unbound = req.clone();
    unbound.base = None;
    reject(&mut doc, unbound, Access::OWNER, workbench());
    let mut old = req.clone();
    old.version = 0;
    reject(&mut doc, old, Access::OWNER, workbench());
    let mut mixed = req.clone();
    mixed.steps.push(req.steps[0].clone());
    reject(&mut doc, mixed, Access::OWNER, workbench());
    run(
        &mut doc,
        "apply",
        json!([{"op":"define_layer","name":"Later"}]),
    );
    reject(&mut doc, req, Access::OWNER, workbench());
}

#[test]
fn member_component_binds_parent_occurrence_and_exact_original_rows() {
    let (mut doc, root, id, fixed) = wall();
    let pick = select(&mut doc, &root, &id, json!([{"kind":"face","index":0}]));
    let other = select(&mut doc, &root, &fixed, json!([{"kind":"face","index":0}]));
    let mut missing = pick.clone();
    missing.expected = None;
    let mut unrelated = pick.clone();
    unrelated.expected = other.expected.clone();
    let mut duplicate = pick.clone();
    duplicate.elements.push(pick.elements[0]);
    // Two corners lie on the right face alone, regardless of first-use order.
    let mut isolated = pick.clone();
    isolated
        .elements
        .extend((0..6).map(|index| formo_api::Element {
            kind: formo_api::ElementKind::Vertex,
            index,
        }));
    let mut empty = pick.clone();
    empty.elements.clear();
    for row in [missing, unrelated, duplicate, isolated, empty] {
        let req = make(&doc, &root, row);
        reject(&mut doc, req, Access::OWNER, workbench());
    }
    let wrong = make(&doc, &fixed, pick.clone());
    reject(&mut doc, wrong, Access::OWNER, workbench());
    let mut pair = make(&doc, &root, pick.clone());
    let Step::ComponentMembers { selections, .. } = &mut pair.steps[0] else {
        unreachable!()
    };
    selections.push(other);
    reject(&mut doc, pair, Access::OWNER, workbench());

    // The other original face takes index zero. A current revision alone
    // must not make the first face's obsolete handle valid again.
    let component = apply(&mut doc, &root, &pick);
    let stale = make(&doc, &root, pick);
    reject(&mut doc, stale, Access::OWNER, workbench());
    let shared = select(
        &mut doc,
        &root,
        &component,
        json!([{"kind":"face","index":0}]),
    );
    let req = make(&doc, &root, shared);
    reject(&mut doc, req, Access::OWNER, workbench());
}

#[test]
fn member_component_rejects_a_lost_dimension_endpoint_and_locked_boundary() {
    let (mut doc, root, id, fixed) = wall();
    let before = scene(&doc);
    assert_eq!(before["dimensions"].as_array().unwrap().len(), 1);
    // Retaining only a vertical wire cannot preserve both X span anchors.
    let edges = mesh(&before, &fixed)["edges"].as_array().unwrap();
    let keep = edges.iter().position(|e| e["a"][0] == e["b"][0]).unwrap();
    let mut rows = vec![json!({"kind":"face","index":0})];
    rows.extend(
        (0..4)
            .filter(|&i| i != keep)
            .map(|index| json!({"kind":"edge","index":index})),
    );
    let measured = select(&mut doc, &root, &fixed, json!(rows));
    let req = make(&doc, &root, measured);
    reject(&mut doc, req, Access::OWNER, workbench());
    let pick = select(&mut doc, &root, &id, json!([{"kind":"face","index":0}]));
    run(
        &mut doc,
        "apply",
        json!([{"op":"set_layer_state","name":"Trim","locked":true}]),
    );
    let req = make(&doc, &root, pick);
    reject(&mut doc, req, Access::OWNER, workbench());
}
