// SPDX-License-Identifier: GPL-3.0-or-later
use formo_api::{ElementKind, Reply};
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

fn run(doc: &mut Document, action: &str, steps: Value) -> Reply {
    let body =
        json!({"version":1,"unit":"mm","action":action,"base":doc.status().revision,"steps":steps});
    let reply = doc.execute_json(Access::OWNER, &serde_json::to_vec(&body).unwrap());
    assert!(reply.ok, "{reply:?}");
    reply
}

fn gesture(doc: &mut Document, steps: Value) -> Reply {
    let body = json!({"version":1,"unit":"mm","action":"apply","base":doc.status().revision,"steps":steps});
    doc.execute_gesture(serde_json::from_value(body).unwrap())
}

fn bindings(doc: &mut Document) -> Value {
    let steps = json!([
        {"op":"list_dimensions","limit":1},
        {"op":"get_document_data","plugin":"fixture"}
    ]);
    json!(run(doc, "query", steps).results)
}

#[test]
fn ungroup_many_stationary_preserves_both_seams_or_rejects_a_protected_host() {
    for (reverse, protected) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut doc = Document::default();
        let panels = [0, 1000, 2000, 5000]
            .map(|x| json!({"op":"rectangle","origin":[x,0,0],"size":[1000,1000]}));
        let created = run(&mut doc, "apply", json!(panels));
        let ids = &created.events[0].changes.created;
        let middle = &ids[1];
        run(
            &mut doc,
            "apply",
            json!([{"op":"add_dimension","target":{"id":middle},
                "binding":{"kind":"span","axis":"x"},"offset":[0,250,0]}]),
        );
        let mut wings = [0usize, 2].map(|i| {
            let step = json!([{"op":"group_objects","name":"Wing","ids":[ids[i]]}]);
            let wrapped = gesture(&mut doc, step);
            assert!(wrapped.ok, "{wrapped:?}");
            (wrapped.events[0].changes.created[0].clone(), ids[i].clone())
        });
        if reverse {
            wings.reverse();
        }
        // The same record is harmless on a detached panel, but a measured
        // survivor must pass the relocation guard even though it keeps its ID.
        let linked = if protected { middle } else { &ids[3] };
        let grouped = doc.export_fm();
        run(
            &mut doc,
            "apply",
            json!([{"op":"set_document_data","plugin":"fixture","value":{"tag":"Keep"},
                "schema":{"to":{"version":1,"objects":[{"id":linked}]}}}]),
        );
        let expected = bindings(&mut doc);
        assert_eq!(
            expected[0]["items"][0]["paths"],
            json!([[middle], [middle]])
        );
        assert_eq!(expected[1]["schema"]["objects"][0]["id"], json!(linked));
        let before = doc.export_fm();
        let status = doc.status();
        let steps = wings
            .each_ref()
            .map(|(id, _)| json!({"op":"ungroup","id":id}));
        let reply = gesture(&mut doc, json!(steps));
        if protected {
            assert!(
                !reply.ok && reply.events.is_empty() && reply.results.is_empty(),
                "{reply:?}"
            );
            assert_eq!(reply.error.unwrap().code, "object_in_use");
            assert_eq!(doc.status(), status);
            assert_eq!(doc.export_fm(), before);
            assert_eq!(bindings(&mut doc), expected);
            run(&mut doc, "undo", json!([]));
            assert_eq!(doc.export_fm(), grouped);
            run(&mut doc, "redo", json!([]));
            assert_eq!(doc.export_fm(), before);
            continue;
        }
        assert!(
            reply.ok && reply.events.len() == 1 && reply.results.len() == 2,
            "{reply:?}"
        );
        let event = &reply.events[0];
        let changes = &event.changes;
        assert_eq!(changes.top_level_delta(), -2);
        assert!(changes.created.is_empty());
        assert_eq!(changes.updated, ids[1..2]);
        assert_eq!(changes.removed.len(), 4);
        assert_eq!(changes.reparentings.len(), 2);
        for (parent, (wrapper, child)) in changes.reparentings.iter().zip(&wings) {
            assert_eq!(parent.before.as_ref(), Some(wrapper));
            assert_eq!(parent.joined, [[child.clone(), middle.clone()]]);
            assert!(changes.removed.contains(wrapper) && changes.removed.contains(child));
        }
        let pick = doc.regroup_selection(event, &[]).unwrap();
        assert!(pick.whole.is_empty() && pick.parts.len() == 1);
        let rows = &pick.parts[middle];
        let indices = |kind| {
            rows.iter()
                .filter_map(|e| (e.kind == kind).then_some(e.index))
                .collect::<Vec<_>>()
        };
        assert_eq!(indices(ElementKind::Face), [1, 2]);
        let edges = indices(ElementKind::Edge);
        assert_eq!(edges.len(), 8);
        assert_eq!(edges.iter().filter(|&&e| e < 4).count(), 2);
        assert_eq!(bindings(&mut doc), expected);
        let after = doc.export_fm();
        let mut reopened = Document::from_fm(&after).unwrap();
        assert_eq!(reopened.export_fm(), after);
        assert_eq!(bindings(&mut reopened), expected);
        let undo = run(&mut doc, "undo", json!([]));
        assert_eq!(undo.events[0].changes.as_ref(), &changes.inverse());
        assert_eq!(
            doc.regroup_selection(&undo.events[0], &[]).unwrap().whole,
            wings.map(|(id, _)| id)
        );
        assert_eq!(doc.export_fm(), before);
        let redo = run(&mut doc, "redo", json!([]));
        assert_eq!(redo.events[0].changes.as_ref(), changes.as_ref());
        assert_eq!(
            doc.regroup_selection(&redo.events[0], &[]).unwrap().parts,
            pick.parts
        );
        assert_eq!(doc.export_fm(), after);
    }
}
