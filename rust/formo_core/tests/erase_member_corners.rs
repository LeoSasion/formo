// SPDX-License-Identifier: GPL-3.0-or-later
//! Undo a reviewed member removal without losing explicitly picked corners.
use formo_api::{Action, Request};
use formo_core::model::{Access, Document};
use serde_json::{Value, json};

const CONFIRMED: Access = Access {
    remove: true,
    ..Access::OWNER
};

fn run(d: &mut Document, action: &str, steps: Value) -> Value {
    let request = serde_json::from_value(json!({"version":1,"action":action,
        "base":d.status().revision,"unit":"mm","steps":steps}))
    .unwrap();
    let reply = d.execute(Access::OWNER, request);
    assert!(reply.ok, "{reply:?}");
    json!(reply)
}

fn panels(measured: bool) -> (Document, String, Vec<String>) {
    let mut d = Document::default();
    let made = run(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","size":[1000,1000]},
            {"op":"rectangle","origin":[2000,0,0],"size":[1000,1000]},
            {"op":"rectangle","origin":[4000,0,0],"size":[1000,1000]}
        ]),
    );
    let ids: Vec<String> =
        serde_json::from_value(made["events"][0]["changes"]["created"].clone()).unwrap();
    if measured {
        run(
            &mut d,
            "apply",
            json!([{"op":"add_dimension","target":{"id":ids[0]},
            "binding":{"kind":"span","axis":"x"},"offset":[0,200,0]}]),
        );
    }
    let group = run(
        &mut d,
        "apply",
        json!([{"op":"group_objects","name":"Panels","ids":ids}]),
    );
    let parent = group["results"][0]["parent"]["after"]
        .as_str()
        .unwrap()
        .to_owned();
    (d, parent, ids)
}

fn all() -> Value {
    json!([{"kind":"vertex","index":2},{"kind":"face","index":0},
        {"kind":"edge","index":0},{"kind":"edge","index":1},
        {"kind":"edge","index":2},{"kind":"edge","index":3}])
}

fn erase(d: &mut Document, parent: &str, id: &str, rows: Value) -> Value {
    let target = json!({"root_id":parent,"path":[id]});
    let read = run(d, "query", json!([{"op":"read_meshes","targets":[target]}]));
    json!({"op":"edit_topology","target":target,
        "expected":read["results"][0]["instances"][0]["handle"],
        "edit":{"kind":"erase_elements","keep_shared":false,"elements":rows}})
}

fn request(d: &Document, steps: Value) -> Request {
    serde_json::from_value(
        json!({"version":1,"action":"apply","base":d.status().revision,
        "steps":steps}),
    )
    .unwrap()
}

fn history(d: &mut Document, action: Action, grant: Access) -> formo_api::Reply {
    let mut request = Request::new(action);
    request.base = Some(d.status().revision);
    d.execute(grant, request)
}

fn denied(d: &mut Document, grant: Access, r: Request, complete: &[String]) -> String {
    let status = d.status();
    let before = d.export_fm();
    let reply = d.remove_reviewed_member_corners(grant, r, vec![], &[], complete);
    assert!(
        !reply.ok && reply.events.is_empty() && reply.results.is_empty(),
        "{reply:?}"
    );
    assert_eq!(d.status(), status);
    assert_eq!(d.export_fm(), before);
    reply.error.unwrap().code
}

#[test]
fn erase_member_corners_undo_restores_full_members_and_the_separate_edge_or_vertex() {
    for (kind, count, remaining) in [("edge", 1, 3), ("vertex", 2, 2)] {
        let (mut d, root, ids) = panels(false);
        let complete = &ids[..count];
        let companion = &ids[2];
        let rows = json!([{"kind":kind,"index":0}]);
        let mut steps = vec![erase(&mut d, &root, companion, rows.clone())];
        for id in complete {
            steps.push(erase(&mut d, &root, id, all()));
        }
        let before = d.export_fm();
        let mut r = request(&d, json!(steps));
        r.operation_id = Some("1".repeat(32));
        let result = d.remove_reviewed_member_corners(CONFIRMED, r.clone(), vec![], &[], complete);
        assert!(result.ok && result.events.len() == 1, "{result:?}");
        let event = &result.events[0];
        let scope = std::slice::from_ref(&root);
        assert_eq!(event.changes.updated, scope);
        let members = event.changes.members.as_ref().unwrap();
        assert_eq!(members.path, scope);
        assert_eq!(members.removed, complete);
        assert_eq!(members.updated, std::slice::from_ref(companion));
        let after = d.export_fm();
        let mut reopened = Document::from_fm(&after).unwrap();
        assert_eq!(reopened.export_fm(), after);
        let read = run(
            &mut reopened,
            "query",
            json!([{"op":"read_meshes",
            "targets":[{"root_id":root,"path":[companion]}]}]),
        );
        assert_eq!(
            read["results"][0]["definitions"][0]["edges"]
                .as_array()
                .unwrap()
                .len(),
            remaining
        );
        let retry = d.remove_reviewed_member_corners(CONFIRMED, r, vec![], &[], complete);
        assert_eq!(retry.error.unwrap().code, "operation_used");
        assert_eq!(retry.operation_revision, Some(result.revision));
        assert!(retry.events.is_empty());
        let undo = history(&mut d, Action::Undo, Access::OWNER);
        assert!(undo.ok && undo.events.len() == 1, "{undo:?}");
        assert_eq!(d.export_fm(), before);
        let event = &undo.events[0];
        assert_eq!(event.changes.members.as_ref().unwrap().created, complete);
        let restored = d.erased_selection(event, scope).unwrap();
        assert!(restored.whole.is_empty());
        assert_eq!(restored.parts.len(), count + 1);
        for id in complete {
            assert_eq!(json!(restored.parts[id]), all());
        }
        assert_eq!(json!(restored.parts[companion]), rows);
        assert!(d.erased_selection(event, &[]).unwrap().parts.is_empty());
        let refused = history(&mut d, Action::Redo, Access::OWNER);
        assert_eq!(refused.error.unwrap().code, "permission");
        assert_eq!(d.export_fm(), before);
        let redo = history(&mut d, Action::Redo, CONFIRMED);
        assert!(redo.ok && redo.events.len() == 1, "{redo:?}");
        assert_eq!(d.export_fm(), after);
        assert!(d.erased_selection(event, scope).is_none());
    }
}

#[test]
fn erase_member_corners_preserves_closed_instance_review_and_whole_selection() {
    let (mut d, root, ids) = panels(false);
    let source = run(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","as":"leaf","size":[1000,1000],"origin":[6000,0,0]},
            {"op":"make_component","target":{"ref":"leaf"}}
        ]),
    );
    let owner = source["events"][0]["changes"]["created"][0]
        .as_str()
        .unwrap();
    let clip = d
        .capture_geometry(&d.status().revision, &[], vec![(owner.to_owned(), vec![])])
        .unwrap();
    let scope = std::slice::from_ref(&root);
    let added =
        d.paste_geometry_array(&d.status().revision, scope, &clip, &[[0.; 3], [2., 0., 0.]]);
    assert!(added.ok, "{added:?}");
    let children = &added.events[0].changes.members.as_ref().unwrap().created;
    let step = erase(&mut d, &root, &ids[0], all());
    let r = request(&d, json!([step]));
    let before = d.export_fm();
    let wrong = d.remove_reviewed_member_corners(
        CONFIRMED,
        r.clone(),
        children[..1].to_vec(),
        &children[1..],
        &ids[..1],
    );
    assert!(!wrong.ok && wrong.events.is_empty());
    assert_eq!(d.export_fm(), before);
    let result = d.remove_reviewed_member_corners(
        CONFIRMED,
        r,
        children[..1].to_vec(),
        &children[..1],
        &ids[..1],
    );
    assert!(result.ok && result.events.len() == 1, "{result:?}");
    let after = d.export_fm();
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    let undo = history(&mut d, Action::Undo, Access::OWNER);
    assert_eq!(d.export_fm(), before);
    let restored = d.erased_selection(&undo.events[0], scope).unwrap();
    assert_eq!(restored.whole, children[..1]);
    assert_eq!(restored.parts.len(), 1);
    assert_eq!(json!(restored.parts[&ids[0]]), all());
}

#[test]
fn erase_member_corners_rejects_expanded_stale_wrong_path_or_empty_parent_atomically() {
    let (mut d, root, ids) = panels(false);
    let steps: Vec<_> = ids
        .iter()
        .map(|id| erase(&mut d, &root, id, all()))
        .collect();
    let first = &steps[0];
    let good = request(&d, json!([first]));
    assert_eq!(
        denied(&mut d, Access::OWNER, good.clone(), &ids[..1]),
        "permission"
    );
    for complete in [&ids[..0], &ids[1..2]] {
        denied(&mut d, CONFIRMED, good.clone(), complete);
    }
    let pair = request(&d, json!([first, steps[1]]));
    denied(&mut d, CONFIRMED, pair.clone(), &ids[..1]);
    denied(&mut d, CONFIRMED, pair, &[ids[0].clone(), ids[0].clone()]);
    let mut partial = first.clone();
    partial["edit"]["elements"].as_array_mut().unwrap().pop();
    let mut duplicate = first.clone();
    duplicate["edit"]["elements"][5] = first["edit"]["elements"][4].clone();
    let mut stale = first.clone();
    stale["expected"]["stamp"] = json!("old");
    let mut path = first.clone();
    path["target"]["root_id"] = json!(ids[2]);
    let mut point = first.clone();
    point["edit"]["elements"][0]["index"] = json!(99);
    for bad in [partial, duplicate, stale, path, point] {
        let r = request(&d, json!([bad, steps[1]]));
        denied(&mut d, CONFIRMED, r, &ids[..2]);
    }
    let everything = request(&d, json!(steps));
    assert_eq!(denied(&mut d, CONFIRMED, everything, &ids), "empty_group");
    run(
        &mut d,
        "apply",
        json!([{"op":"add_guide","point":[100,100,0]}]),
    );
    assert_eq!(denied(&mut d, CONFIRMED, good, &ids[..1]), "conflict");
}

#[test]
fn erase_member_corners_does_not_detach_a_dimension_from_a_complete_member() {
    let (mut d, root, ids) = panels(true);
    let step = erase(&mut d, &root, &ids[0], all());
    let r = request(&d, json!([step]));
    assert_eq!(denied(&mut d, CONFIRMED, r, &ids[..1]), "object_in_use");
}
