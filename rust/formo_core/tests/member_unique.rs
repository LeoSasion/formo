// SPDX-License-Identifier: GPL-3.0-or-later
//! Make one component placement in an ordinary group independent.
use formo_api::{Action, EventEntry, EventSource, MeshHandle, Reply, Request, Step};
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

fn family(top_peer: bool) -> (Document, String, Vec<String>) {
    let mut doc = Document::default();
    let init = run(
        &mut doc,
        "apply",
        json!([
            {"op":"define_material","name":"Blue","rgb":[0,0,255]},
            {"op":"define_material","name":"Red","rgb":[255,0,0]},
            {"op":"build_mesh","as":"p","mesh":{
                "points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0]],
                "edges":[[0,1],[1,2],[2,3],[3,0]],"faces":[[[0,1,2,3]]]
            },"attributes":{
                "edges":[{"edge":0,"material":"Red"}],
                "faces":[{"face":0,"material":"Blue","back_material":"Red"}]
            }},
            {"op":"make_component","target":{"ref":"p"}},
            {"op":"instance","target":{"ref":"p"},"origin":[2000,0,0],"name":"Panel"},
            {"op":"instance","target":{"ref":"p"},"origin":[4000,0,0],"name":"Panel"}
        ]),
    );
    let ids = init.events[0].changes.created.clone();
    let members = &ids[usize::from(top_peer)..];
    let req = json!({"version":1,"unit":"mm","action":"apply","base":doc.status().revision,
        "steps":[{"op":"group_objects","name":"Room","ids":members}]});
    let grouped = doc.execute_gesture(serde_json::from_value(req).unwrap());
    assert!(grouped.ok, "{grouped:?}");
    let root = json!(grouped)["results"][0]["parent"]["after"]
        .as_str()
        .unwrap()
        .to_owned();
    (doc, root, ids)
}

fn handle(doc: &mut Document, root: &str, id: &str) -> MeshHandle {
    let reply = run(
        doc,
        "query",
        json!([{"op":"read_meshes","targets":[{"root_id":root,"path":[id]}]}]),
    );
    serde_json::from_value(json!(reply)["results"][0]["instances"][0]["handle"].clone()).unwrap()
}

fn make(doc: &mut Document, root: &str, id: &str, name: Option<&str>) -> Request {
    let mut req = Request::new(Action::Apply);
    req.base = Some(doc.status().revision);
    req.steps.push(Step::MakeUniqueMember {
        path: vec![root.into()],
        id: id.into(),
        name: name.map(str::to_owned),
        expected: handle(doc, root, id),
    });
    req
}

fn row<'a>(scene: &'a Value, id: &str) -> &'a Value {
    let roots = scene["groups"].as_array().unwrap();
    roots
        .iter()
        .chain(
            roots
                .iter()
                .flat_map(|r| r["children"].as_array().into_iter().flatten()),
        )
        .find(|r| r["uid"] == id)
        .unwrap()
}

fn detach(top_peer: bool) {
    let (mut doc, root, ids) = family(top_peer);
    let (target, a, b, name) = if top_peer {
        (&ids[2], &ids[0], &ids[1], Some("Panel #2"))
    } else {
        (&ids[0], &ids[1], &ids[2], None)
    };
    for id in [target, b] {
        run(
            &mut doc,
            "apply",
            json!([{"op":"add_dimension","target":{"root_id":root,"path":[id]},
            "binding":{"kind":"span","axis":"x"},"offset":[0,250,0]}]),
        );
    }
    let before = scene(&doc);
    let old_proto = row(&before, target)["proto"].as_u64().unwrap() as usize;
    let req = make(&mut doc, &root, target, name);
    let made = doc.execute_gesture(req);
    assert!(made.ok && made.events.len() == 1, "{made:?}");
    let event = &made.events[0];
    let members = event.changes.members.as_ref().unwrap();
    let path = [root.clone()];
    assert_eq!(members.path, path);
    assert!(members.updated.contains(target));
    assert!(members.removed.is_empty() && members.created.is_empty());
    assert!(event.changes.created.is_empty() && event.changes.removed.is_empty());
    let check = |doc: &Document, event: &formo_api::Event| {
        assert!(doc.make_unique_rows_with_annotations(event, &[]).is_none());
        let selected = doc
            .make_unique_rows_with_annotations(event, &path)
            .unwrap()
            .0;
        assert_eq!(selected.whole, [target.clone()]);
        assert!(selected.parts.is_empty());
    };
    check(&doc, event);
    let after = scene(&doc);
    assert_ne!(row(&after, target)["proto"], row(&after, a)["proto"]);
    assert_eq!(row(&after, a)["proto"], row(&after, b)["proto"]);
    for id in &ids {
        let item = row(&after, id);
        assert_eq!(item["xform"], row(&before, id)["xform"]);
        if id == target {
            assert_eq!(item["component"], true);
        }
        if id == target && name.is_some() {
            assert_eq!(item["name"], "Panel #2");
        } else {
            assert_eq!(item["name"], row(&before, id)["name"]);
        }
        let proto = item["proto"].as_u64().unwrap() as usize;
        assert_eq!(after["protos"][proto], before["protos"][old_proto]);
    }
    for (i, id) in [target, b].iter().enumerate() {
        for end in ["a", "b"] {
            let anchor = &after["dimensions"][i]["anchors"][end];
            assert_eq!(anchor["path"], json!([root, id]));
            assert_eq!(anchor["proto"], row(&after, id)["proto"]);
        }
    }
    let undo = run(&mut doc, "undo", json!([]));
    assert_eq!(undo.events.len(), 1);
    check(&doc, &undo.events[0]);
    assert_eq!(scene(&doc), before);
    let redo = run(&mut doc, "redo", json!([]));
    assert_eq!(redo.events.len(), 1);
    check(&doc, &redo.events[0]);
    assert_eq!(scene(&doc), after);
    let mut reopened = Document::from_fm(&doc.export_fm()).unwrap();
    let singleton = make(&mut reopened, &root, target, None);
    let refusal = reject(&mut reopened, singleton, Access::OWNER, workbench());
    assert_eq!(refusal.error.unwrap().code, "not_shared");
}

#[test]
fn member_unique_non_owner_keeps_both_finishes_and_separate_anchors() {
    detach(true);
}

#[test]
fn member_unique_first_owner_hands_off_siblings_with_their_anchors() {
    detach(false);
}

fn workbench() -> EventSource {
    EventSource {
        entry: EventEntry::Workbench,
        plugin_command: None,
    }
}

fn reject(doc: &mut Document, req: Request, access: Access, source: EventSource) -> Reply {
    let before = (doc.status(), doc.export_fm());
    let reply = doc.execute_from(access, req, &RequestControl::default(), &source);
    assert!(
        !reply.ok && reply.events.is_empty() && reply.results.is_empty(),
        "{reply:?}"
    );
    assert_eq!((doc.status(), doc.export_fm()), before);
    reply
}

#[test]
fn member_unique_requires_native_single_write_and_exact_observed_placement() {
    let (mut doc, root, ids) = family(true);
    let req = make(&mut doc, &root, &ids[2], None);
    reject(&mut doc, req.clone(), Access::READ, workbench());
    reject(&mut doc, req.clone(), Access::OWNER, EventSource::default());
    let mut plugin = workbench();
    plugin.plugin_command = Some("test.unique".into());
    reject(&mut doc, req.clone(), Access::OWNER, plugin);
    let mut unbound = req.clone();
    unbound.base = None;
    reject(&mut doc, unbound, Access::OWNER, workbench());
    let mut mixed = req.clone();
    mixed.steps.push(req.steps[0].clone());
    reject(&mut doc, mixed, Access::OWNER, workbench());
    let mut wrong = req.clone();
    let Step::MakeUniqueMember { path, .. } = &mut wrong.steps[0] else {
        unreachable!()
    };
    path[0] = ids[0].clone();
    reject(&mut doc, wrong, Access::OWNER, workbench());
    let mut sibling = req.clone();
    let Step::MakeUniqueMember { expected, .. } = &mut sibling.steps[0] else {
        unreachable!()
    };
    *expected = handle(&mut doc, &root, &ids[1]);
    reject(&mut doc, sibling, Access::OWNER, workbench());
    run(
        &mut doc,
        "apply",
        json!([{"op":"define_layer","name":"Later"}]),
    );
    reject(&mut doc, req, Access::OWNER, workbench());
    let mut stale = make(&mut doc, &root, &ids[2], None);
    let Step::MakeUniqueMember { expected, .. } = &mut stale.steps[0] else {
        unreachable!()
    };
    expected.stamp.push('0');
    reject(&mut doc, stale, Access::OWNER, workbench());
}

#[test]
fn member_unique_refuses_locked_peer_or_parent_without_history() {
    for parent in [false, true] {
        let (mut doc, root, ids) = family(true);
        let id = if parent { &root } else { &ids[0] };
        let mut req = make(&mut doc, &root, &ids[2], None);
        let before = scene(&doc);
        run(
            &mut doc,
            "apply",
            json!([{"op":"edit_objects","targets":[{"id":id}],
            "edit":{"op":"set_locked","locked":true}}]),
        );
        req.base = Some(doc.status().revision);
        let reply = reject(&mut doc, req, Access::OWNER, workbench());
        assert_eq!(reply.error.unwrap().code, "locked");
        run(&mut doc, "undo", json!([]));
        assert_eq!(scene(&doc), before);
    }
}
