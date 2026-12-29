// SPDX-License-Identifier: GPL-3.0-or-later
use crate::model::{Access, CopiedSelection, Document};
use formo_api::{Element, ElementKind, Reply, Request, Step};
use serde_json::{json, Value};

fn request(doc: &Document, action: &str, steps: Value) -> Request {
    serde_json::from_value(json!({"version":1,"unit":"mm","action":action,
        "base":doc.status().revision,"steps":steps}))
    .unwrap()
}

fn run(doc: &mut Document, action: &str, steps: Value) -> Reply {
    let reply = doc.execute(Access::OWNER, request(doc, action, steps));
    assert!(reply.ok, "{reply:?}");
    reply
}

fn fixture(touch: bool) -> (Document, Request, CopiedSelection) {
    let mut doc = Document::default();
    let xs = if touch {
        [0, 1000, 2000, 5000]
    } else {
        [0, 2000, 4000, 6000]
    };
    let panels = xs.map(|x| json!({"op":"rectangle","origin":[x,0,0],"size":[1000,1000]}));
    let made = run(&mut doc, "apply", json!(panels));
    let ids = &made.events[0].changes.created;
    // A dimension pins the middle companion as the survivor of both joins.
    run(
        &mut doc,
        "apply",
        json!([{"op":"add_dimension","target":{"id":ids[1]},
        "binding":{"kind":"span","axis":"x"},"offset":[0,250,0]}]),
    );
    let mut pick = CopiedSelection::default();
    let mut steps = Vec::new();
    // Deliberately request a different order from the original root slots.
    let order = [2usize, 0, 3];
    for &i in &order[..if touch { 2 } else { 3 }] {
        let group = json!([{"op":"group_objects","name":"Panel","ids":[ids[i]]}]);
        let wrapped = doc.execute_gesture(request(&doc, "apply", group));
        assert!(wrapped.ok, "{wrapped:?}");
        let id = &wrapped.events[0].changes.created[0];
        pick.whole.push(id.clone());
        steps.push(json!({"op":"ungroup","id":id}));
    }
    let mut rows = vec![Element {
        kind: ElementKind::Face,
        index: 0,
    }];
    if !touch {
        rows.extend((0..4).map(|index| Element {
            kind: ElementKind::Edge,
            index,
        }));
    }
    pick.parts.insert(ids[1].clone(), rows);
    let input = request(&doc, "apply", Value::Array(steps));
    (doc, input, pick)
}

#[test]
fn mixed_many_ungroup_restores_exact_companion_and_selects_only_released_rows() {
    for touch in [true, false] {
        let (mut doc, input, original) = fixture(touch);
        let peer = original.parts.keys().next().unwrap();
        let before = doc.export_fm();
        let reply = doc.execute_ungroup_gesture(input, original.clone());
        assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
        let event = &reply.events[0];
        let parents = &event.changes.reparentings;
        assert_eq!(parents.len(), original.whole.len());
        for (parent, group) in parents.iter().zip(&original.whole) {
            assert_eq!(parent.before.as_ref(), Some(group));
        }
        assert!(doc.regroup_selection(event, &original.whole[..1]).is_none());
        let released = doc.regroup_selection(event, &[]).unwrap();
        if touch {
            assert!(released.whole.is_empty() && released.parts.len() == 1);
            let rows = &released.parts[peer];
            let faces: Vec<_> = rows
                .iter()
                .filter(|e| e.kind == ElementKind::Face)
                .map(|e| e.index)
                .collect();
            assert_eq!(faces, [1, 2]);
            assert_eq!(
                rows.iter().filter(|e| e.kind == ElementKind::Edge).count(),
                8
            );
        } else {
            assert!(released.parts.is_empty());
            assert_eq!(
                released.whole,
                parents
                    .iter()
                    .flat_map(|p| p.members.iter().cloned())
                    .collect::<Vec<_>>()
            );
            assert_eq!(released.whole.len(), 3);
            assert!(!released.whole.contains(peer));
        }
        let after = doc.export_fm();
        let undo = run(&mut doc, "undo", json!([]));
        assert_eq!(undo.events.len(), 1);
        assert_eq!(doc.export_fm(), before);
        assert!(doc.regroup_selection(event, &[]).is_none());
        let pick = doc.regroup_selection(&undo.events[0], &[]).unwrap();
        assert_eq!(pick.whole, original.whole);
        assert_eq!(pick.parts, original.parts);
        let redo = run(&mut doc, "redo", json!([]));
        assert_eq!(redo.events.len(), 1);
        let pick = doc.regroup_selection(&redo.events[0], &[]).unwrap();
        assert_eq!(pick.whole, released.whole);
        assert_eq!(pick.parts, released.parts);
        assert_eq!(doc.export_fm(), after);
        assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    }
}

#[test]
fn mixed_many_ungroup_rejects_partial_reordered_or_stale_requests_atomically() {
    let (mut doc, request, original) = fixture(false);
    let before = (doc.status(), doc.export_fm());
    let mut reject = |input, pick| {
        let reply = doc.execute_ungroup_gesture(input, pick);
        assert!(
            !reply.ok && reply.events.is_empty() && reply.results.is_empty(),
            "{reply:?}"
        );
        assert_eq!((doc.status(), doc.export_fm()), before);
    };
    let mut input = request.clone();
    input.steps.pop();
    reject(input, original.clone());
    let mut pick = original.clone();
    pick.whole.pop();
    reject(request.clone(), pick);
    let mut input = request.clone();
    input.steps.reverse();
    reject(input, original.clone());
    let mut input = request.clone();
    let mut pick = original.clone();
    input.steps[2] = input.steps[0].clone();
    pick.whole[2] = pick.whole[0].clone();
    reject(input, pick);
    let mut input = request.clone();
    input.steps[1] = Step::UngroupMember {
        path: vec![original.whole[0].clone()],
        id: original.whole[1].clone(),
    };
    reject(input, original.clone());
    let mut input = request.clone();
    input.base = Some("stale".into());
    reject(input, original.clone());
    let mut pick = original.clone();
    pick.parts.clear();
    reject(request.clone(), pick);
    let mut pick = original.clone();
    let rows = pick.parts.values().next().unwrap().clone();
    pick.parts.insert(original.whole[0].clone(), rows);
    reject(request.clone(), pick);
    for extra in [
        Element {
            kind: ElementKind::Vertex,
            index: 0,
        },
        Element {
            kind: ElementKind::Edge,
            index: 0,
        },
        Element {
            kind: ElementKind::Face,
            index: 1,
        },
    ] {
        let mut pick = original.clone();
        pick.parts.values_mut().next().unwrap().push(extra);
        reject(request.clone(), pick);
    }
}

#[test]
fn mixed_many_ungroup_refuses_relocating_a_protected_companion() {
    let (mut doc, mut input, original) = fixture(true);
    let peer = original.parts.keys().next().unwrap();
    run(
        &mut doc,
        "apply",
        json!([{"op":"set_document_data","plugin":"fixture","value":{"tag":"Keep"},
            "schema":{"to":{"version":1,"objects":[{"id":peer}]}}}]),
    );
    input.base = Some(doc.status().revision);
    let before = (doc.status(), doc.export_fm());
    let reply = doc.execute_ungroup_gesture(input, original);
    assert!(
        !reply.ok && reply.events.is_empty() && reply.results.is_empty(),
        "{reply:?}"
    );
    assert_eq!(reply.error.unwrap().code, "object_in_use");
    assert_eq!((doc.status(), doc.export_fm()), before);
}
