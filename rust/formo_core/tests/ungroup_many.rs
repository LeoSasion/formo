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
    let input =
        json!({"version":1,"unit":"mm","action":action,"base":doc.status().revision,"steps":steps});
    let reply = doc.execute_json(Access::OWNER, &serde_json::to_vec(&input).unwrap());
    assert!(reply.ok, "{reply:?}");
    reply
}

fn panel(x: i32) -> Value {
    json!({"op":"rectangle","size":[1000,1000],"origin":[x,0,0]})
}

fn create(doc: &mut Document, steps: Value) -> Vec<String> {
    run(doc, "apply", steps).events[0].changes.created.clone()
}

fn wrap(doc: &mut Document, ids: &[String]) -> String {
    let input = request(
        doc,
        "apply",
        json!([{"op":"group_objects","name":"Wall","ids":ids}]),
    );
    let reply = doc.execute_gesture(input);
    assert!(reply.ok, "{reply:?}");
    reply.events[0].changes.created[0].clone()
}

fn steps(groups: &[String]) -> Value {
    Value::Array(
        groups
            .iter()
            .map(|id| json!({"op":"ungroup","id":id}))
            .collect(),
    )
}

fn roots(doc: &mut Document) -> Vec<String> {
    let page = json!(run(doc, "query", json!([{"op":"list"}])));
    page["results"][0]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["id"].as_str().unwrap().to_owned())
        .collect()
}

fn denied(doc: &mut Document, request: Request) {
    let before = (doc.status(), doc.export_fm());
    let reply = doc.execute_gesture(request);
    assert!(
        !reply.ok && reply.events.is_empty() && reply.results.is_empty(),
        "{reply:?}"
    );
    assert_eq!((doc.status(), doc.export_fm()), before);
}

#[test]
fn ungroup_many_preserves_separated_slots_and_restores_the_original_selection() {
    for reverse in [false, true] {
        let mut doc = Document::default();
        let ids = create(
            &mut doc,
            json!([panel(0), panel(2000), panel(4000), panel(6000), panel(8000)]),
        );
        run(
            &mut doc,
            "apply",
            json!([{"op":"add_dimension","target":{"id":ids[4]},
            "binding":{"kind":"span","axis":"x"},"offset":[0,250,0]}]),
        );
        let mut groups = [wrap(&mut doc, &ids[..2]), wrap(&mut doc, &ids[3..])];
        if reverse {
            groups.reverse();
        }
        let before = doc.export_fm();
        let input = request(&doc, "apply", steps(&groups));
        let reply = doc.execute_gesture(input);
        assert!(
            reply.ok && reply.events.len() == 1 && reply.results.len() == 2,
            "{reply:?}"
        );
        let event = &reply.events[0];
        assert_eq!(event.changes.top_level_delta(), 2);
        assert_eq!(roots(&mut doc), ids);
        let parents = &event.changes.reparentings;
        assert_eq!(parents.len(), 2);
        for (i, parent) in parents.iter().enumerate() {
            assert_eq!(parent.before.as_ref(), Some(&groups[i]));
            assert!(parent.after.is_none() && parent.joined.is_empty());
            let start = if (i == 0) != reverse { 0 } else { 3 };
            assert_eq!(parent.members, ids[start..start + 2]);
            assert_eq!(json!(reply.results[i])["parent"], json!(parent));
        }
        let pick = doc.regroup_selection(event, &[]).unwrap();
        assert!(pick.parts.is_empty());
        assert_eq!(pick.whole.len(), 4);
        assert!(!pick.whole.contains(&ids[2]));
        let after = doc.export_fm();
        let undo = run(&mut doc, "undo", json!([]));
        assert_eq!(undo.events.len(), 1);
        assert_eq!(undo.events[0].changes.as_ref(), &event.changes.inverse());
        assert_eq!(
            doc.regroup_selection(&undo.events[0], &[]).unwrap().whole,
            groups
        );
        assert_eq!(doc.export_fm(), before);
        let redo = run(&mut doc, "redo", json!([]));
        assert_eq!(redo.events.len(), 1);
        assert_eq!(redo.events[0].changes, event.changes);
        assert_eq!(doc.export_fm(), after);
        let mut reopened = Document::from_fm(&after).unwrap();
        assert_eq!(reopened.export_fm(), after);
        run(
            &mut reopened,
            "apply",
            json!([{"op":"translate","target":{"id":ids[4]},"delta":[0,500,0]}]),
        );
        Document::from_fm(&reopened.export_fm()).unwrap();
    }
}

#[test]
fn ungroup_many_welds_across_wrappers_once_and_tracks_only_the_lifted_rows() {
    for reverse in [false, true] {
        let mut doc = Document::default();
        let ids = create(&mut doc, json!([panel(0), panel(1000), panel(2000)]));
        let mut groups = [wrap(&mut doc, &ids[..1]), wrap(&mut doc, &ids[1..2])];
        if reverse {
            groups.reverse();
        }
        let before = doc.export_fm();
        let reply = doc.execute_gesture(request(&doc, "apply", steps(&groups)));
        assert!(
            reply.ok && reply.events.len() == 1 && reply.results.len() == 2,
            "{reply:?}"
        );
        let event = &reply.events[0];
        assert_eq!(event.changes.top_level_delta(), -2);
        assert_eq!(roots(&mut doc), ids[..1]);
        assert_eq!(event.changes.updated, ids[..1]);
        assert!(event.changes.removed.contains(&ids[1]) && event.changes.removed.contains(&ids[2]));
        let parent = &event.changes.reparentings[usize::from(!reverse)];
        assert_eq!(parent.members, ids[1..2]);
        assert_eq!(parent.joined, [[ids[1].clone(), ids[0].clone()]]);
        let check = |d: &Document, e: &formo_api::Event| {
            let picked = d.regroup_selection(e, &[]).unwrap();
            assert!(picked.whole.is_empty());
            assert_eq!(picked.parts.len(), 1);
            let parts = &picked.parts[&ids[0]];
            assert_eq!(
                parts.iter().filter(|p| p.kind == ElementKind::Face).count(),
                2
            );
            assert_eq!(
                parts.iter().filter(|p| p.kind == ElementKind::Edge).count(),
                7
            );
        };
        check(&doc, event);
        let after = doc.export_fm();
        assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
        let undo = run(&mut doc, "undo", json!([]));
        assert_eq!(
            doc.regroup_selection(&undo.events[0], &[]).unwrap().whole,
            groups
        );
        assert_eq!(doc.export_fm(), before);
        let redo = run(&mut doc, "redo", json!([]));
        check(&doc, &redo.events[0]);
        assert_eq!(doc.export_fm(), after);
    }
}

#[test]
fn ungroup_many_tracks_chained_joins_to_one_final_owner() {
    let mut doc = Document::default();
    let ids = create(&mut doc, json!([panel(0), panel(1000), panel(2000)]));
    let groups = [
        wrap(&mut doc, &ids[1..2]),
        wrap(&mut doc, &ids[2..]),
        wrap(&mut doc, &ids[..1]),
    ];
    let before = doc.export_fm();
    let reply = doc.execute_gesture(request(&doc, "apply", steps(&groups)));
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    let event = &reply.events[0];
    assert_eq!(event.changes.top_level_delta(), -2);
    assert_eq!(roots(&mut doc), ids[..1]);
    let parents = &event.changes.reparentings;
    assert_eq!(parents.len(), 3);
    // The middle panel absorbs the right panel, then joins the left panel.
    for (i, parent) in parents[..2].iter().enumerate() {
        assert_eq!(parent.joined, [[ids[i + 1].clone(), ids[0].clone()]]);
    }
    assert!(parents[2].joined.is_empty());
    let picked = doc.regroup_selection(event, &[]).unwrap();
    assert!(picked.whole.is_empty());
    assert_eq!(picked.parts.len(), 1);
    assert_eq!(picked.parts[&ids[0]].len(), 10 + 3);
    let after = doc.export_fm();
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    let undo = run(&mut doc, "undo", json!([]));
    assert_eq!(
        doc.regroup_selection(&undo.events[0], &[]).unwrap().whole,
        groups
    );
    assert_eq!(doc.export_fm(), before);
    run(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), after);
}

#[test]
fn ungroup_many_keeps_both_dimension_paths_or_refuses_the_whole_contact() {
    let binding = |doc: &mut Document| {
        json!(run(
            doc,
            "query",
            json!([{"op":"list_dimensions","limit":1}])
        ))["results"][0]["items"][0]["paths"]
            .clone()
    };
    for offset in [1000, 3000] {
        let mut doc = Document::default();
        let ids = create(&mut doc, json!([panel(0), panel(offset), panel(7000)]));
        let expected: Vec<_> = ids[..2]
            .iter()
            .map(|id| {
                json!(run(
                    &mut doc,
                    "query",
                    json!([{"op":"read_meshes","targets":[{"id":id}]}])
                ))["results"][0]["instances"][0]["handle"]
                    .clone()
            })
            .collect();
        run(
            &mut doc,
            "apply",
            json!([{
                "op":"add_dimension","target":{"id":ids[0]},
                "binding":{"kind":"between_vertices","expected":expected,"vertices":[0,0]},
                "offset":[0,250,0]
            }]),
        );
        let paths = binding(&mut doc);
        assert_eq!(paths, json!([[ids[0]], [ids[1]]]));
        let a = wrap(&mut doc, &ids[..1]);
        let b = wrap(&mut doc, &ids[1..2]);
        let wrapped = json!([[a, ids[0]], [b, ids[1]]]);
        assert_eq!(binding(&mut doc), wrapped);
        let before = doc.export_fm();
        let input = request(&doc, "apply", steps(&[b, a]));
        if offset == 1000 {
            denied(&mut doc, input);
            assert_eq!(binding(&mut doc), wrapped);
            // A rejected join adds no history and leaves the last group undoable.
            run(&mut doc, "undo", json!([]));
            assert_eq!(binding(&mut doc)[1], paths[1]);
            run(&mut doc, "redo", json!([]));
            assert_eq!(doc.export_fm(), before);
        } else {
            let result = doc.execute_gesture(input);
            assert!(result.ok && result.events.len() == 1, "{result:?}");
            assert_eq!(binding(&mut doc), paths);
            let after = doc.export_fm();
            run(&mut doc, "undo", json!([]));
            assert_eq!(doc.export_fm(), before);
            run(&mut doc, "redo", json!([]));
            assert_eq!(doc.export_fm(), after);
            let mut reopened = Document::from_fm(&after).unwrap();
            assert_eq!(binding(&mut reopened), paths);
        }
    }
}

#[test]
fn ungroup_many_limits_the_total_member_count_before_releasing_anything() {
    let mut doc = Document::default();
    let panels = (0..=formo_api::MAX_GROUP_MEMBERS)
        .map(|i| panel(2000 * i as i32))
        .collect();
    let ids = create(&mut doc, Value::Array(panels));
    let groups = [wrap(&mut doc, &ids[..128]), wrap(&mut doc, &ids[128..])];
    let input = request(&doc, "apply", steps(&groups));
    denied(&mut doc, input);
}

#[test]
fn ungroup_many_rejects_scope_conflict_and_locked_member_without_partial_release() {
    let mut d = Document::default();
    let ids = create(
        &mut d,
        json!([panel(5000), panel(0), panel(1000), panel(5500)]),
    );
    let groups = [
        wrap(&mut d, &ids[..1]),
        wrap(&mut d, &ids[1..2]),
        wrap(&mut d, &ids[2..3]),
    ];
    let input = request(&d, "apply", steps(&groups));
    let before = d.export_fm();
    let recipe = d.execute_json(Access::OWNER, &serde_json::to_vec(&input).unwrap());
    assert!(!recipe.ok && recipe.events.is_empty());
    assert_eq!(d.export_fm(), before);
    // Slots 2 and 1 weld, then the panel in slot 0 overlaps its neighbor.
    denied(&mut d, input);
    let duplicate = request(&d, "apply", steps(&[groups[0].clone(), groups[0].clone()]));
    denied(&mut d, duplicate);
    let stale = request(&d, "apply", steps(&groups[..2]));
    let outer = wrap(&mut d, &groups[1..2]);
    denied(&mut d, stale);
    let nested = request(&d, "apply", steps(&[groups[0].clone(), outer]));
    denied(&mut d, nested);

    let mut d = Document::default();
    let ids = create(
        &mut d,
        json!([panel(0),{"op":"define_layer","name":"Wall"},
        {"op":"activate_layer","name":"Wall"},panel(3000),{"op":"activate_layer","name":"Layer 0"}]),
    );
    let groups = [wrap(&mut d, &ids[..1]), wrap(&mut d, &ids[1..])];
    run(
        &mut d,
        "apply",
        json!([{"op":"set_layer_state","name":"Wall","locked":true}]),
    );
    let locked = request(&d, "apply", steps(&groups));
    denied(&mut d, locked);
    run(&mut d, "undo", json!([]));
    let ok = d.execute_gesture(request(&d, "apply", steps(&groups)));
    assert!(ok.ok && ok.events.len() == 1, "{ok:?}");
}
