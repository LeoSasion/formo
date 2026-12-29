// SPDX-License-Identifier: GPL-3.0-or-later
use formo_api::{Element, ElementKind, Reply, Request};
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

fn wrap(doc: &mut Document, id: &str) -> String {
    let steps = json!([{"op":"group_objects","name":"Frame","ids":[id]}]);
    let reply = doc.execute_gesture(request(doc, "apply", steps));
    assert!(reply.ok, "{reply:?}");
    reply.events[0].changes.created[0].clone()
}

fn explode(doc: &mut Document, groups: &[String]) -> Reply {
    let steps = groups
        .iter()
        .map(|id| json!({"op":"ungroup","id":id}))
        .collect();
    doc.execute_gesture(request(doc, "apply", Value::Array(steps)))
}

fn denied(doc: &mut Document, groups: &[String]) -> String {
    let before = (doc.status(), doc.export_fm());
    let reply = explode(doc, groups);
    assert!(
        !reply.ok && reply.events.is_empty() && reply.results.is_empty(),
        "{reply:?}"
    );
    assert_eq!((doc.status(), doc.export_fm()), before);
    reply.error.unwrap().code
}

fn lift(doc: &mut Document, groups: &[String], released: &[String]) -> Document {
    let before = doc.export_fm();
    let reply = explode(doc, groups);
    assert!(
        reply.ok && reply.events.len() == 1 && reply.results.len() == groups.len(),
        "{reply:?}"
    );
    let event = &reply.events[0];
    assert_eq!(event.changes.reparentings.len(), groups.len());
    for ((change, group), member) in event.changes.reparentings.iter().zip(groups).zip(released) {
        assert_eq!(change.before.as_ref(), Some(group));
        assert!(change.after.is_none() && change.joined.is_empty());
        assert_eq!(change.members, std::slice::from_ref(member));
    }
    let pick = doc.regroup_selection(event, &[]).unwrap();
    assert!(pick.parts.is_empty());
    assert_eq!(pick.whole, released);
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
    assert_eq!(
        doc.regroup_selection(&redo.events[0], &[]).unwrap().whole,
        released
    );
    assert_eq!(doc.export_fm(), after);
    let reopened = Document::from_fm(&after).unwrap();
    assert_eq!(reopened.export_fm(), after);
    reopened
}

fn world(doc: &mut Document, target: Value) -> Vec<[f64; 3]> {
    let read = run(
        doc,
        "query",
        json!([{"op":"read_meshes","targets":[target]}]),
    );
    let formo_api::Outcome::Meshes {
        instances,
        definitions,
        ..
    } = &read.results[0]
    else {
        panic!("expected leaf mesh");
    };
    definitions[0]
        .points
        .iter()
        .map(|&p| instances[0].world_point(p))
        .collect()
}

#[test]
fn ungroup_many_nested_lifts_one_level_keeps_painted_pose_and_never_welds_the_child() {
    let mut d = Document::default();
    let made = run(
        &mut d,
        "apply",
        json!([
            {"op":"define_material","name":"Oak","rgb":[130,80,30]},
            {"op":"rectangle","as":"panel","size":[1000,1000]},
            {"op":"add_dimension","target":{"ref":"panel"},"binding":{"kind":"span","axis":"x"},"offset":[0,0,250]},
            {"op":"rectangle","origin":[2000,0,0],"size":[1000,1000]}
        ]),
    );
    let ids = &made.events[0].changes.created;
    let inner = wrap(&mut d, &ids[0]);
    let middle = wrap(&mut d, &inner);
    let outer = wrap(&mut d, &middle);
    let neighbor = wrap(&mut d, &ids[1]);
    // The rotated inner panel touches the released loose panel at x=2 m.
    run(
        &mut d,
        "apply",
        json!([
            {"op":"rotate","target":{"id":outer},"axis":"z","degrees":90,"pivot":[0,0,0]},
            {"op":"translate","target":{"id":outer},"delta":[2000,0,0]},
            {"op":"paint","target":{"id":outer},"material":"Oak"}
        ]),
    );
    let points = world(
        &mut d,
        json!({"root_id":outer,"path":[middle,inner,ids[0]]}),
    );
    assert_eq!(points.iter().filter(|p| p[0] == 2.0).count(), 2);
    let before = d.export_fm();
    let original: Value = serde_json::from_slice(&before).unwrap();
    let mut groups = [outer, neighbor];
    let mut released = [middle.clone(), ids[1].clone()];
    for _ in 0..2 {
        let mut doc = Document::from_fm(&before).unwrap();
        let mut reopened = lift(&mut doc, &groups, &released);
        let file: Value = serde_json::from_slice(&reopened.export_fm()).unwrap();
        let roots = file["scene"]["groups"].as_array().unwrap();
        assert_eq!(roots.len(), 2);
        assert_eq!(roots[0]["uid"], middle);
        assert_eq!(roots[0]["material"]["mat"], "Oak");
        assert_eq!(roots[0]["children"][0]["uid"], inner);
        assert_eq!(roots[1]["uid"], ids[1]);
        let dimension = &file["scene"]["dimensions"][0];
        for end in ["a", "b"] {
            assert_eq!(
                dimension["anchors"][end]["path"],
                json!([middle, inner, ids[0]])
            );
            assert_eq!(dimension[end], original["scene"]["dimensions"][0][end]);
        }
        assert_eq!(
            world(
                &mut reopened,
                json!({"root_id":middle,"path":[inner,ids[0]]})
            ),
            points
        );
        groups.reverse();
        released.reverse();
    }
}

fn check_family(doc: &Document, path: &[String]) {
    doc.capture_family_geometry(
        &doc.status().revision,
        path,
        2,
        &[Element {
            kind: ElementKind::Face,
            index: 0,
        }],
    )
    .unwrap();
}

#[test]
fn ungroup_many_nested_rebinds_the_shared_anchor_with_or_without_a_visible_holder() {
    for direct in [false, true] {
        let mut d = Document::default();
        let made = run(
            &mut d,
            "apply",
            json!([
                {"op":"rectangle","as":"panel","size":[1000,1000]},
                {"op":"make_component","target":{"ref":"panel"}},
                {"op":"instance","target":{"ref":"panel"},"origin":[3000,0,0],"as":"copy"},
                {"op":"add_dimension","target":{"ref":"copy"},"binding":{"kind":"span","axis":"x"},"offset":[0,250,0]}
            ]),
        );
        let ids = &made.events[0].changes.created;
        let first = if direct {
            ids[0].clone()
        } else {
            wrap(&mut d, &ids[0])
        };
        let second = wrap(&mut d, &ids[1]);
        let expected = d.export_fm();
        let mut groups = [wrap(&mut d, &first), wrap(&mut d, &second)];
        let before = d.export_fm();
        let mut released = [first.clone(), second.clone()];
        for _ in 0..2 {
            let mut doc = Document::from_fm(&before).unwrap();
            let reopened = lift(&mut doc, &groups, &released);
            assert_eq!(reopened.export_fm(), expected);
            for current in [&doc, &reopened] {
                check_family(current, &[second.clone(), ids[1].clone()]);
                if direct {
                    check_family(current, &ids[..1]);
                } else {
                    check_family(current, &[first.clone(), ids[0].clone()]);
                }
            }
            groups.reverse();
            released.reverse();
        }
    }
}

#[test]
fn ungroup_many_nested_checks_leaf_layer_hidden_seam_and_plugin_member_path() {
    for hidden in [false, true] {
        let mut doc = Document::default();
        let seams: Vec<usize> = if hidden { vec![4] } else { vec![] };
        let made = run(
            &mut doc,
            "apply",
            json!([
                {"op":"define_layer","name":"Trim"},
                {"op":"build_mesh","mesh":{
                    "points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0]],
                    "edges":[[0,1],[1,2],[2,3],[3,0],[0,2]],
                    "faces":[[[0,1,2]],[[0,2,3]]],"hidden":seams},
                    "attributes":{"edges":[{"edge":4,"layer":"Trim"}]}},
                {"op":"rectangle","origin":[3000,0,0],"size":[1000,1000]}
            ]),
        );
        let ids = &made.events[0].changes.created;
        let inner = wrap(&mut doc, &ids[0]);
        let outer = wrap(&mut doc, &inner);
        let other = wrap(&mut doc, &ids[1]);
        let groups = [other, outer];
        if hidden {
            denied(&mut doc, &groups);
            continue;
        }
        for step in [
            json!({"op":"set_layer_state","name":"Trim","locked":true}),
            json!({"op":"set_layer_state","name":"Trim","visible":false}),
        ] {
            run(&mut doc, "apply", json!([step]));
            denied(&mut doc, &groups);
            run(&mut doc, "undo", json!([]));
        }
        run(
            &mut doc,
            "apply",
            json!([{"op":"set_document_data","plugin":"fixture","value":{"tag":"Keep"},
            "schema":{"to":{"version":1,"objects":[{"root_id":groups[1],"path":[inner,ids[0]]}]}}}]),
        );
        assert_eq!(denied(&mut doc, &groups), "object_in_use");
        run(&mut doc, "undo", json!([]));
        lift(&mut doc, &groups, &[ids[1].clone(), inner]);
    }
}

#[test]
fn ungroup_many_nested_restores_deep_placements_after_a_late_weld_conflict() {
    let mut doc = Document::default();
    let made = run(
        &mut doc,
        "apply",
        json!([
            {"op":"rectangle","origin":[5000,0,0],"size":[1000,1000]},
            {"op":"rectangle","size":[1000,1000]},
            {"op":"rectangle","origin":[1000,0,0],"size":[1000,1000]},
            {"op":"rectangle","origin":[8000,0,0],"size":[1000,1000],"as":"panel"},
            {"op":"make_component","target":{"ref":"panel"}},
            {"op":"instance","target":{"ref":"panel"},"origin":[10000,0,0]}
        ]),
    );
    let ids = &made.events[0].changes.created;
    let inner = wrap(&mut doc, &ids[3]);
    let outer = wrap(&mut doc, &inner);
    let mut groups = [
        wrap(&mut doc, &ids[0]),
        wrap(&mut doc, &ids[1]),
        wrap(&mut doc, &ids[2]),
        outer.clone(),
        wrap(&mut doc, &ids[4]),
    ];
    let before = doc.export_fm();
    // The panels at 0 and 1 m can join. The overlap at 5.5 m must roll
    // that back along with the temporary lift of both component occurrences.
    run(
        &mut doc,
        "apply",
        json!([
            {"op":"rectangle","origin":[5500,0,0],"size":[1000,1000]}
        ]),
    );
    for _ in 0..2 {
        denied(&mut doc, &groups);
        check_family(&doc, &[outer.clone(), inner.clone(), ids[3].clone()]);
        groups.reverse();
    }
    run(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), before);
    let reply = explode(&mut doc, &groups);
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    let picked = doc.regroup_selection(&reply.events[0], &[]).unwrap();
    assert_eq!(
        picked.whole,
        [ids[0].clone(), inner.clone(), ids[4].clone()]
    );
    assert_eq!(picked.parts.len(), 1);
    assert_eq!(
        picked.parts[&ids[1]]
            .iter()
            .filter(|e| e.kind == ElementKind::Face)
            .count(),
        2
    );
    let reopened = Document::from_fm(&doc.export_fm()).unwrap();
    check_family(&reopened, &[inner, ids[3].clone()]);
}
