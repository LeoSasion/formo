// SPDX-License-Identifier: GPL-3.0-or-later
use formo_api::{ElementKind, Reply, Request};
use formo_core::model::{Access, Document};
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

fn wrap(doc: &mut Document, ids: &[String]) -> String {
    let steps = json!([{"op":"group_objects","name":"Panels","ids":ids}]);
    let reply = doc.execute_gesture(request(doc, "apply", steps));
    assert!(reply.ok, "{reply:?}");
    reply.events[0].changes.created[0].clone()
}

fn release(doc: &mut Document, groups: &[String]) -> Reply {
    let steps = groups
        .iter()
        .map(|id| json!({"op":"ungroup","id":id}))
        .collect();
    doc.execute_gesture(request(doc, "apply", Value::Array(steps)))
}

fn denied(doc: &mut Document, groups: &[String]) -> String {
    let before = (doc.status(), doc.export_fm());
    let reply = release(doc, groups);
    assert!(
        !reply.ok && reply.results.is_empty() && reply.events.is_empty(),
        "{reply:?}"
    );
    assert_eq!((doc.status(), doc.export_fm()), before);
    reply.error.unwrap().code.to_string()
}

fn history(doc: &mut Document, groups: &[String], before: &[u8]) -> Reply {
    let after = doc.export_fm();
    let undo = run(doc, "undo", json!([]));
    assert_eq!(undo.events.len(), 1);
    assert_eq!(
        doc.regroup_selection(&undo.events[0], &[]).unwrap().whole,
        groups
    );
    assert_eq!(doc.export_fm(), before);
    let redo = run(doc, "redo", json!([]));
    assert_eq!(redo.events.len(), 1);
    assert_eq!(doc.export_fm(), after);
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    redo
}

fn fixture() -> (Document, Vec<String>) {
    let mut doc = Document::default();
    let made = run(
        &mut doc,
        "apply",
        json!([
            {"op":"define_material","name":"Oak","rgb":[150,120,90]},
            {"op":"define_layer","name":"Panels"},
            {"op":"activate_layer","name":"Panels"},
            {"op":"rectangle","size":[1000,1000],"as":"leaf"},
            {"op":"make_component","target":{"ref":"leaf"}},
            {"op":"instance","target":{"ref":"leaf"},"origin":[2000,0,0],"as":"peer"},
            {"op":"paint","target":{"ref":"peer"},"material":"Oak"},
            {"op":"add_dimension","target":{"ref":"peer"},"binding":{"kind":"span","axis":"x"},"offset":[0,250,0]},
            {"op":"activate_layer","name":"Layer 0"},
            {"op":"rectangle","origin":[5000,0,0],"size":[1000,1000]},
            {"op":"rectangle","origin":[7000,0,0],"size":[1000,1000]}
        ]),
    );
    (doc, made.events[0].changes.created.clone())
}

#[test]
fn ungroup_many_instances_restores_holder_paint_dimensions_and_slots_in_either_order() {
    for (index, reverse) in [(0, false), (0, true), (1, false), (1, true)] {
        let (mut doc, ids) = fixture();
        let expected = doc.export_fm();
        let mut groups = [
            wrap(&mut doc, &ids[index..=index]),
            wrap(&mut doc, &ids[2..]),
        ];
        if reverse {
            groups.reverse();
        }
        let before = doc.export_fm();
        let mut doc = Document::from_fm(&before).unwrap();
        let made = release(&mut doc, &groups);
        assert!(
            made.ok && made.events.len() == 1 && made.results.len() == 2,
            "{made:?}"
        );
        let event = &made.events[0];
        assert_eq!(event.changes.reparentings.len(), 2);
        assert!(event
            .changes
            .definitions
            .iter()
            .any(|d| d.membership && !d.geometry));
        let pick = doc.regroup_selection(event, &[]).unwrap();
        assert!(pick.parts.is_empty() && pick.whole.len() == 3);
        assert!(pick.whole.contains(&ids[index]) && !pick.whole.contains(&ids[1 - index]));
        assert_eq!(doc.export_fm(), expected);
        history(&mut doc, &groups, &before);
    }
}

#[test]
fn ungroup_many_instances_welds_only_loose_panels_on_a_shared_component_edge() {
    for (split, reverse) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut doc = Document::default();
        let made = run(
            &mut doc,
            "apply",
            json!([
                {"op":"rectangle","size":[1000,1000],"as":"leaf"},
                {"op":"make_component","target":{"ref":"leaf"}},
                {"op":"instance","target":{"ref":"leaf"},"origin":[2000,0,0]},
                {"op":"rectangle","origin":[3000,0,0],"size":[1000,1000]},
                {"op":"rectangle","origin":[4000,0,0],"size":[1000,1000]}
            ]),
        );
        let ids = &made.events[0].changes.created;
        let mut groups = if split {
            vec![wrap(&mut doc, &ids[..1]), wrap(&mut doc, &ids[1..3])]
        } else {
            vec![wrap(&mut doc, &ids[..3])]
        };
        groups.push(wrap(&mut doc, &ids[3..]));
        if reverse {
            groups.reverse();
        }
        let before = doc.export_fm();
        let reply = release(&mut doc, &groups);
        assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
        let event = &reply.events[0];
        let pick = doc.regroup_selection(event, &[]).unwrap();
        let mut closed = ids[..2].to_vec();
        if split && reverse {
            closed.reverse();
        }
        assert_eq!(pick.whole, closed);
        assert_eq!(pick.parts.len(), 1);
        let rows = &pick.parts[&ids[2]];
        assert_eq!(
            rows.iter().filter(|e| e.kind == ElementKind::Face).count(),
            2
        );
        assert_eq!(
            rows.iter().filter(|e| e.kind == ElementKind::Edge).count(),
            7
        );
        let file: Value = serde_json::from_slice(&doc.export_fm()).unwrap();
        let roots = file["scene"]["groups"].as_array().unwrap();
        assert_eq!(roots.len(), 3);
        assert!(roots[..2].iter().all(|r| r["component"] == true));
        assert_eq!(roots[0]["proto"], roots[1]["proto"]);
        assert_ne!(roots[0]["proto"], roots[2]["proto"]);
        history(&mut doc, &groups, &before);
    }
}

#[test]
fn ungroup_many_instances_rejects_protected_peers_atomically() {
    let (mut doc, ids) = fixture();
    let groups = [wrap(&mut doc, &ids[..1]), wrap(&mut doc, &ids[2..])];
    denied(&mut doc, &[ids[1].clone(), groups[1].clone()]);
    for step in [
        json!({"op":"edit_objects","targets":[{"id":ids[1]}],"edit":{"op":"set_locked","locked":true}}),
        json!({"op":"set_layer_state","name":"Panels","visible":false}),
        json!({"op":"set_layer_state","name":"Panels","locked":true}),
    ] {
        run(&mut doc, "apply", json!([step]));
        denied(&mut doc, &groups);
        run(&mut doc, "undo", json!([]));
    }
    run(
        &mut doc,
        "apply",
        json!([{"op":"set_document_data","plugin":"fixture","value":{"tag":"Keep"},
        "schema":{"to":{"version":1,"objects":[{"id":ids[1]}]}}}]),
    );
    assert_eq!(denied(&mut doc, &groups), "object_in_use");
    run(&mut doc, "undo", json!([]));
    let _other = wrap(&mut doc, &ids[1..2]);
    // This unselected embedded peer must keep its definition after the lift.
    let before = doc.export_fm();
    let made = release(&mut doc, &groups);
    assert!(made.ok, "{made:?}");
    history(&mut doc, &groups, &before);
}

fn family(doc: &Document, path: &[String], count: usize) {
    let face = formo_api::Element {
        kind: ElementKind::Face,
        index: 0,
    };
    doc.capture_family_geometry(&doc.status().revision, path, count, &[face])
        .unwrap();
}

// The file follows the original slots. Results, selection and undo follow request order.
fn verify_lift(before: &[u8], expected: &[u8], parents: &[(&String, &[String])]) -> Document {
    let mut doc = Document::from_fm(before).unwrap();
    let groups: Vec<_> = parents.iter().map(|&(id, _)| id.clone()).collect();
    let members: Vec<_> = parents
        .iter()
        .flat_map(|&(_, ids)| ids.iter().cloned())
        .collect();
    let reply = release(&mut doc, &groups);
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    let event = &reply.events[0];
    assert_eq!(reply.results.len(), groups.len());
    assert_eq!(event.changes.reparentings.len(), groups.len());
    for (change, &(wrapper, ids)) in event.changes.reparentings.iter().zip(parents) {
        assert_eq!(change.before.as_ref(), Some(wrapper));
        assert_eq!(change.members, ids);
        assert!(change.after.is_none() && change.joined.is_empty());
    }
    let pick = doc.regroup_selection(event, &[]).unwrap();
    assert_eq!(pick.whole, members);
    assert!(pick.parts.is_empty());
    assert_eq!(doc.export_fm(), expected);
    let redo = history(&mut doc, &groups, before);
    assert_eq!(redo.events[0].changes, event.changes);
    assert_eq!(
        doc.regroup_selection(&redo.events[0], &[]).unwrap().whole,
        members
    );
    doc
}

#[test]
fn ungroup_many_instances_lifts_the_last_two_embedded_occurrences_together() {
    let (mut doc, ids) = fixture();
    let expected = doc.export_fm();
    let first = wrap(&mut doc, &ids[..1]);
    let second = wrap(&mut doc, &ids[1..2]);
    let before = doc.export_fm();
    let mut parents = [(&first, &ids[..1]), (&second, &ids[1..2])];
    for _ in 0..2 {
        let lifted = verify_lift(&before, &expected, &parents);
        family(&lifted, &ids[..1], 2);
        family(&lifted, &ids[1..2], 2);
        parents.reverse();
    }
}

// A B A B A B in file order. Equal outlines must not collapse two definitions.
fn interleaved() -> (Document, Vec<String>) {
    let mut doc = Document::default();
    let made = run(
        &mut doc,
        "apply",
        json!([
            {"op":"define_layer","name":"Cladding"},
            {"op":"define_material","name":"Oak","rgb":[150,120,90]},
            {"op":"define_material","name":"Blue","rgb":[30,60,180]},
            {"op":"build_mesh","as":"a","mesh":{
                "points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0]],
                "edges":[[0,1],[1,2],[2,3],[3,0]],"faces":[[[0,1,2,3]]]},
                "attributes":{"faces":[{"face":0,"material":"Oak","back_material":"Blue"}]}},
            {"op":"make_component","target":{"ref":"a"}},
            {"op":"activate_layer","name":"Cladding"},
            {"op":"rectangle","as":"b","origin":[2000,0,0],"size":[1000,1000]},
            {"op":"make_component","target":{"ref":"b"}},
            {"op":"activate_layer","name":"Layer 0"},
            {"op":"instance","target":{"ref":"a"},"origin":[4000,0,0],"as":"a2"},
            {"op":"instance","target":{"ref":"b"},"origin":[6000,0,0],"as":"b2"},
            {"op":"instance","target":{"ref":"a"},"origin":[8000,0,0]},
            {"op":"instance","target":{"ref":"b"},"origin":[10000,0,0]},
            {"op":"paint","target":{"ref":"a2"},"material":"Oak"},
            {"op":"add_dimension","target":{"ref":"b"},"binding":{"kind":"span","axis":"x"},"offset":[0,250,0]},
            {"op":"add_dimension","target":{"ref":"a2"},"binding":{"kind":"span","axis":"y"},"offset":[250,0,0]}
        ]),
    );
    (doc, made.events[0].changes.created.clone())
}

#[test]
fn ungroup_many_instances_keeps_interleaved_families_with_visible_and_embedded_peers() {
    let (mut doc, ids) = interleaved();
    // Leave one visible A and one embedded B outside the selected wrappers.
    let outside = wrap(&mut doc, &ids[5..]);
    let expected = doc.export_fm();
    let second = wrap(&mut doc, &ids[2..4]);
    let first = wrap(&mut doc, &ids[..2]);
    let before = doc.export_fm();
    let mut parents = [(&first, &ids[..2]), (&second, &ids[2..4])];
    for _ in 0..2 {
        let lifted = verify_lift(&before, &expected, &parents);
        let reopened = Document::from_fm(&lifted.export_fm()).unwrap();
        for current in [&lifted, &reopened] {
            family(current, &ids[4..5], 3);
            family(current, &[outside.clone(), ids[5].clone()], 3);
            family(current, &ids[1..2], 3);
        }
        parents.reverse();
    }
}

#[test]
fn ungroup_many_instances_checks_external_links_for_each_distinct_family_before_lifting() {
    let (mut doc, ids) = interleaved();
    let outside = wrap(&mut doc, &ids[5..]);
    let expected = doc.export_fm();
    let first = wrap(&mut doc, &ids[..1]);
    let second = wrap(&mut doc, &ids[1..2]);
    let before = doc.export_fm();
    let groups = [first, second];
    for step in [
        json!({"op":"set_layer_state","name":"Cladding","locked":true}),
        json!({"op":"edit_objects","targets":[{"id":outside}],"edit":{"op":"set_hidden","hidden":true}}),
        json!({"op":"edit_objects","targets":[{"id":ids[4]}],"edit":{"op":"set_locked","locked":true}}),
    ] {
        run(&mut doc, "apply", json!([step]));
        denied(&mut doc, &groups);
        run(&mut doc, "undo", json!([]));
    }
    for link in [
        json!({"id":ids[4]}),
        json!({"root_id":outside,"path":[ids[5]]}),
    ] {
        run(
            &mut doc,
            "apply",
            json!([{"op":"set_document_data","plugin":"fixture","value":{"tag":"Keep"},
            "schema":{"to":{"version":1,"objects":[link]}}}]),
        );
        assert_eq!(denied(&mut doc, &groups), "object_in_use");
        run(&mut doc, "undo", json!([]));
    }
    assert_eq!(doc.export_fm(), before);
    let mut parents = [(&groups[0], &ids[..1]), (&groups[1], &ids[1..2])];
    for _ in 0..2 {
        verify_lift(&before, &expected, &parents);
        parents.reverse();
    }
}

#[test]
fn ungroup_many_instances_checks_hidden_edges_in_a_peer_without_a_local_mesh() {
    let mut doc = Document::default();
    let made = run(
        &mut doc,
        "apply",
        json!([
            {"op":"build_mesh","as":"part","mesh":{
                "points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0]],
                "edges":[[0,1],[1,2],[2,3],[3,0],[0,2]],
                "faces":[[[0,1,2]],[[0,2,3]]],"hidden":[4]
            }},
            {"op":"make_component","target":{"ref":"part"}},
            {"op":"instance","target":{"ref":"part"},"origin":[2000,0,0]},
            {"op":"rectangle","origin":[5000,0,0],"size":[1000,1000]}
        ]),
    );
    let ids = &made.events[0].changes.created;
    let _owner = wrap(&mut doc, &ids[..1]);
    let groups = [wrap(&mut doc, &ids[1..2]), wrap(&mut doc, &ids[2..])];
    assert_eq!(denied(&mut doc, &groups), "locked");
}

#[test]
fn ungroup_many_instances_rolls_back_the_handoff_on_a_late_contact_conflict() {
    let (mut doc, ids) = fixture();
    let groups = [
        wrap(&mut doc, &ids[..1]),
        wrap(&mut doc, &ids[2..]),
        wrap(&mut doc, &ids[1..2]),
    ];
    let before = doc.export_fm();
    run(
        &mut doc,
        "apply",
        json!([{"op":"rectangle","origin":[5500,0,0],"size":[1000,1000]}]),
    );
    denied(&mut doc, &groups[..2]);
    denied(&mut doc, &groups);
    family(&doc, &[groups[0].clone(), ids[0].clone()], 2);
    run(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), before);
    let made = release(&mut doc, &groups);
    assert!(made.ok, "{made:?}");
    history(&mut doc, &groups, &before);
}

#[test]
fn ungroup_many_instances_preserves_shared_arc_and_cylinder_rims_across_both_lifts() {
    fn topology(doc: &mut Document, ids: &[String]) -> formo_api::MeshTopology {
        let read = run(
            doc,
            "query",
            json!([{"op":"read_meshes","targets":[
                {"id":ids[0]}, {"id":ids[2]}, {"id":ids[3]}
            ]}]),
        );
        let formo_api::Outcome::Meshes {
            instances,
            definitions,
            ..
        } = &read.results[0]
        else {
            panic!("expected component meshes");
        };
        assert_eq!(instances.len(), 3);
        assert_eq!(definitions.len(), 1);
        assert!(instances.iter().all(|item| item.definition == 0));
        definitions[0].clone()
    }
    fn mesh<'a>(scene: &'a Value, row: &Value) -> &'a Value {
        &scene["protos"][row["proto"].as_u64().unwrap() as usize]
    }
    for (part, runs) in [
        (
            json!({"op":"draw_curve","as":"part","points":[[0,0,0],[500,500,0],[1000,0,0]]}),
            1,
        ),
        (
            json!({"op":"cylinder","as":"part","radius":200,"height":1800,"segments":24}),
            2,
        ),
    ] {
        let mut doc = Document::default();
        let made = run(
            &mut doc,
            "apply",
            json!([
                part,
                {"op":"make_component","target":{"ref":"part"}},
                {"op":"rectangle","origin":[2000,0,0],"size":[500,500]},
                {"op":"instance","target":{"ref":"part"},"origin":[4000,0,0]},
                {"op":"instance","target":{"ref":"part"},"origin":[6000,0,0]},
                {"op":"cylinder","origin":[8000,0,0],"radius":120,"height":1200,"segments":32}
            ]),
        );
        let ids = &made.events[0].changes.created;
        let original = topology(&mut doc, ids);
        let old: Value = serde_json::from_slice(&doc.export_fm()).unwrap();
        let scene = &old["scene"];
        let shared = mesh(scene, &scene["groups"][0]);
        let later = mesh(scene, &scene["groups"][4]);
        let mut used = std::collections::HashSet::new();
        for (source, n) in [(shared, runs), (later, 2)] {
            let edges = source["edges"].as_array().unwrap();
            let stride = if n == 1 { 1 } else { 3 };
            assert_eq!(edges.len() % stride, 0);
            for k in 0..n {
                let id = edges[k]["curve"].as_u64().unwrap();
                assert!(id > 0 && used.insert(id));
                assert!(edges
                    .chunks_exact(stride)
                    .all(|chunk| chunk[k]["curve"] == id));
            }
        }
        // Only the third occurrence remains visible outside the wrappers.
        let first = wrap(&mut doc, &ids[..1]);
        let second = wrap(&mut doc, &ids[2..3]);
        let before = doc.export_fm();
        let grouped: Value = serde_json::from_slice(&before).unwrap();
        let tree = &grouped["scene"];
        for i in [0, 2] {
            let child = &tree["groups"][i]["children"][0];
            assert_eq!(child["proto"], tree["groups"][3]["proto"]);
            assert_eq!(mesh(tree, child), shared);
        }
        assert_eq!(mesh(tree, &tree["groups"][4]), later);
        for groups in [[&first, &second], [&second, &first]] {
            let mut lifted = Document::from_fm(&before).unwrap();
            let order = groups.map(String::clone);
            let reply = release(&mut lifted, &order);
            assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
            let flat: Value = serde_json::from_slice(&lifted.export_fm()).unwrap();
            assert_eq!(&flat["scene"], scene);
            assert_eq!(topology(&mut lifted, ids), original);
            history(&mut lifted, &order, &before);
            let mut reopened = Document::from_fm(&lifted.export_fm()).unwrap();
            assert_eq!(topology(&mut reopened, ids), original);
        }
    }
}
