// SPDX-License-Identifier: GPL-3.0-or-later
use formo_api::{Action, Request};
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

const CONFIRMED: Access = Access {
    remove: true,
    ..Access::OWNER
};
fn request(doc: &Document, steps: Value) -> Request {
    serde_json::from_value(
        json!({"action":"apply","version":1,"base":doc.status().revision,"unit":"m","steps":steps}),
    )
    .unwrap()
}
fn copies(doc: &Document, id: &str, offsets: &[f64]) -> Request {
    let mut steps = vec![];
    for (i, &x) in offsets.iter().enumerate() {
        let name = format!("p{i}");
        steps.push(json!({"op":"duplicate","target":{"id":id},"as":name}));
        steps.push(json!({"op":"edit_objects","targets":[{"ref":name}],"edit":{"op":"translate","delta":[x,0.,0.]}}));
    }
    request(doc, json!(steps))
}
fn history(doc: &mut Document, action: Action, expected: &[u8]) {
    replay_event(doc, action, expected);
}
fn replay_event(doc: &mut Document, action: Action, expected: &[u8]) -> formo_api::Event {
    let mut r = Request::new(action);
    r.base = Some(doc.status().revision);
    let reply = doc.execute(CONFIRMED, r);
    assert!(reply.ok, "{:?}", reply.error);
    assert_eq!(reply.events.len(), 1);
    assert_eq!(doc.export_fm(), expected);
    reply.events.into_iter().next().unwrap()
}
#[test]
fn copying_nested_independent_geometry_notifies_geometry_and_topology_observers() {
    use formo_api::EventTopic::{Geometry, Topology};
    let mut doc = Document::default();
    let mut reply = doc.execute_gesture(request(&doc, json!([{"op":"rectangle","size":[1.,1.]}])));
    assert!(reply.ok, "{reply:?}");
    for name in ["Inner", "Outer"] {
        let id = &reply.events[0].changes.created[0];
        let steps = json!([{"op":"group_objects","ids":[id],"name":name}]);
        reply = doc.execute_gesture(request(&doc, steps));
        assert!(reply.ok, "{reply:?}");
    }
    let root = &reply.events[0].changes.created[0];
    let copy = doc.execute_gesture(copies(&doc, root, &[3.]));
    assert!(copy.ok, "{copy:?}");
    let topics = &copy.events[0].changes.topics;
    assert!(topics.contains(&Geometry));
    assert!(topics.contains(&Topology));
}

#[test]
fn copy_rows_follow_the_current_array_and_never_include_a_stationary_split() {
    use formo_api::ElementKind::{Edge, Face};
    let mut d = Document::default();
    let start = d.execute(
        Access::OWNER,
        request(
            &d,
            json!([
                {"op":"rectangle","size":[1.,1.]},
                {"op":"rectangle","origin":[4.,0.5,0.],"size":[1.,1.]}
            ]),
        ),
    );
    let ids = &start.events[0].changes.created;
    let before = d.export_fm();
    let copied = d.execute_gesture(copies(&d, &ids[0], &[3.]));
    assert!(copied.ok, "{:?}", copied.error);
    let base = &copied.revision;
    let query = |d: &Document| d.copied_selection(base, base, 1, &[]);
    let selection = query(&d).unwrap();
    assert!(selection.whole.is_empty());
    assert_eq!(selection.parts.len(), 1);
    let rows = &selection.parts[&ids[1]];
    assert_eq!(rows.iter().filter(|r| r.kind == Edge).count(), 4);
    assert_eq!(rows.iter().filter(|r| r.kind == Face).count(), 1);
    assert!(rows.iter().all(|r| if r.kind == Edge {
        r.index >= 5
    } else {
        r.index == 1
    }));
    assert!(d.copied_selection(base, base, 2, &[]).is_none());
    assert!(d.copied_selection(base, base, 1, &ids[..1]).is_none());
    let after = d.export_fm();
    assert!(d.history_copy_selection(&copied.events[0], &[]).is_none());
    let undo = replay_event(&mut d, Action::Undo, &before);
    assert!(query(&d).is_none());
    let original = d.history_copy_selection(&undo, &[]).unwrap();
    assert_eq!(original.whole, ids[..1]);
    assert!(original.parts.is_empty());
    assert!(d.history_copy_selection(&undo, &ids[..1]).is_none());
    let redo = replay_event(&mut d, Action::Redo, &after);
    assert!(query(&d).is_none());
    assert!(d.history_copy_selection(&undo, &[]).is_none());
    let copied_rows = d.history_copy_selection(&redo, &[]).unwrap();
    assert!(copied_rows.whole.is_empty());
    assert_eq!(copied_rows.parts, selection.parts);
    assert!(Document::from_fm(&after)
        .unwrap()
        .history_copy_selection(&redo, &[])
        .is_none());
    assert!(query(&Document::from_fm(&after).unwrap()).is_none());
}

#[test]
fn appended_history_is_bound_to_the_confirmed_prefix_only() {
    let mut d = Document::default();
    let start = d.execute_gesture(request(&d, json!([{"op":"rectangle","size":[1.,1.]}])));
    let id = &start.events[0].changes.created[0];
    let other = d.execute_gesture(copies(&d, id, &[2.]));
    let unrelated = d.export_fm();
    let first = d.execute_gesture(copies(&d, id, &[4.]));
    let before = d.export_fm();
    let more = d.execute_gesture(copies(&d, id, &[8., 12.]));
    let after = d.export_fm();
    assert!(other.ok && first.ok && more.ok);
    // Independent copies from the same root are not proof of an array.
    assert!(d.confirmed_copy_selection(&first.revision, &other.revision, 4, &[]).is_none());
    d.confirmed_copy_selection(&more.revision, &first.revision, 3, &[]);
    let undo = replay_event(&mut d, Action::Undo, &before);
    let prior = d.history_copy_selection(&undo, &[]).unwrap();
    assert_eq!(prior.whole, first.events[0].changes.created);
    let undo = replay_event(&mut d, Action::Undo, &unrelated);
    assert_eq!(d.history_copy_selection(&undo, &[]).unwrap().whole, [id.clone()]);
    history(&mut d, Action::Redo, &before);
    let redo = replay_event(&mut d, Action::Redo, &after);
    let mut expected = first.events[0].changes.created.clone();
    expected.extend(more.events[0].changes.created.iter().cloned());
    assert_eq!(d.history_copy_selection(&redo, &[]).unwrap().whole, expected);
    d.set_undo_limit(1);
    let undo = replay_event(&mut d, Action::Undo, &before);
    let missing = d.history_copy_selection(&undo, &[]).unwrap();
    assert!(missing.whole.is_empty() && missing.parts.is_empty());
}

#[test]
fn changing_undo_depth_keeps_redo_and_a_measured_array_as_whole_transactions() {
    let mut d = Document::from_fm(include_bytes!("../../../examples/model/measured.fm")).unwrap();
    let original = d.export_fm();
    let scene: Value = serde_json::from_slice(&original).unwrap();
    let id = scene["scene"]["groups"][1]["uid"].as_str().unwrap();
    let first = d.execute_gesture(copies(&d, id, &[5., 10., 15.]));
    assert!(first.ok);
    let before = d.export_fm();
    let replaced = d.replace_copy_array(CONFIRMED, &first.revision, 3, copies(&d, id, &[6., 12.]));
    assert!(replaced.ok);
    let after = d.export_fm();
    let undo = replay_event(&mut d, Action::Undo, &before);
    let restored = d.history_copy_selection(&undo, &[]).unwrap();
    assert_eq!(restored.whole, first.events[0].changes.created);
    assert!(restored.parts.is_empty());
    let rev = d.status().revision;
    d.set_undo_limit(1);
    assert_eq!(d.status().revision, rev);
    assert_eq!(d.export_fm(), before);
    history(&mut d, Action::Redo, &after);
    history(&mut d, Action::Undo, &before);
    let mut undo = Request::new(Action::Undo);
    undo.base = Some(d.status().revision);
    let failed = d.execute(CONFIRMED, undo);
    assert_eq!(failed.error.unwrap().code, "history");
    assert!(failed.events.is_empty());
    assert_eq!(d.export_fm(), before);
    history(&mut d, Action::Redo, &after);
    // Redo restores geometry, not the original array's editing revision.
    let stale = d.replace_copy_array(CONFIRMED, &replaced.revision, 2, copies(&d, id, &[4.]));
    assert_eq!(stale.error.unwrap().code, "conflict");
    assert_eq!(d.export_fm(), after);
    let mut d = Document::from_fm(&original).unwrap();
    d.set_undo_limit(1);
    let current = d.execute_gesture(copies(&d, id, &[6., 12.]));
    assert!(current.ok);
    let after = d.export_fm();
    let shrink = d.replace_copy_array(CONFIRMED, &current.revision, 2, copies(&d, id, &[4.]));
    assert!(shrink.ok, "{:?}", shrink.error);
    let smaller = d.export_fm();
    history(&mut d, Action::Undo, &after);
    history(&mut d, Action::Redo, &smaller);
    let reopened = Document::from_fm(&smaller).unwrap();
    assert_eq!(reopened.export_fm(), smaller);
    assert_ne!(smaller, original);
}

#[test]
fn undo_limit_defaults_to_200_and_zero_retains_every_accepted_step() {
    for limit in [None, Some(0), Some(201), Some(2)] {
        let mut d = Document::default();
        if let Some(n) = limit {
            d.set_undo_limit(n);
        }
        for i in 0..202 {
            let r = request(&d, json!([{"op":"add_guide","point":[i,0,0]}]));
            assert!(d.execute(Access::OWNER, r).ok);
        }
        let before = d.export_fm();
        let revision = d.status().revision;
        if limit == Some(2) {
            d.set_undo_limit(1);
            d.set_undo_limit(0);
            assert_eq!(d.status().revision, revision);
            assert_eq!(d.export_fm(), before);
        }
        let expected = match limit {
            None => 200,
            Some(0) => 202,
            Some(2) => 1,
            Some(_) => 201,
        };
        for _ in 0..expected {
            let mut undo = Request::new(Action::Undo);
            undo.base = Some(d.status().revision);
            let reply = d.execute(CONFIRMED, undo);
            assert!(reply.ok && reply.events.len() == 1);
        }
        let mut undo = Request::new(Action::Undo);
        undo.base = Some(d.status().revision);
        assert_eq!(d.execute(CONFIRMED, undo).error.unwrap().code, "history");
    }
}

#[test]
fn rotation_copies_bind_the_frozen_group_parent_and_world_axis() {
    let mut d = Document::default();
    let built = d.execute(
        Access::OWNER,
        request(
            &d,
            json!([
                {"op":"rectangle","origin":[2,0,0],"size":[1,1]},
                {"op":"rectangle","origin":[5,0,0],"size":[1,1]}
            ]),
        ),
    );
    let ids = &built.events[0].changes.created;
    let group = |d: &mut Document, id: &str| {
        let reply = d.execute(
            Access::OWNER,
            request(
                d,
                json!([
                    {"op":"group_objects","ids":[id],"name":"Group"}
                ]),
            ),
        );
        reply.events[0].changes.created[0].clone()
    };
    let source = group(&mut d, &ids[0]);
    let path = [group(&mut d, &ids[1])];
    let clip = d
        .capture_geometry(&d.status().revision, &[], vec![(source, vec![])])
        .unwrap();
    let before = d.export_fm();
    let z = [0., 0., 1.];
    let p = [0.; 3];
    let first = d.paste_rotation_array(
        &d.status().revision,
        &path,
        &clip,
        z,
        p,
        &[-90., -180.],
        None,
    );
    assert!(first.ok, "{first:?}");
    assert_eq!(first.events.len(), 1);
    let two = d.export_fm();
    let base = &first.revision;
    for (access, axis, pivot, degrees) in [
        (Access::OWNER, z, p, vec![-90.]),
        (CONFIRMED, [1., 0., 0.], p, vec![-90.]),
        (CONFIRMED, z, [1., 0., 0.], vec![-90.]),
        (CONFIRMED, z, p, vec![-90., 270.]),
        (CONFIRMED, z, p, vec![-90., 360.]),
        (CONFIRMED, z, p, vec![f64::NAN]),
    ] {
        let failed = d.paste_rotation_array(
            base,
            &path,
            &clip,
            axis,
            pivot,
            &degrees,
            Some((access, base, 2)),
        );
        assert!(!failed.ok && failed.events.is_empty());
        assert_eq!(&d.status().revision, base);
        assert_eq!(d.export_fm(), two);
    }
    let translation =
        d.replace_paste_array(CONFIRMED, base, 2, base, &path, &clip, &[[0., 1., 0.]]);
    assert!(!translation.ok && translation.events.is_empty());
    let reply = d.paste_rotation_array(
        base,
        &path,
        &clip,
        z,
        p,
        &[-90.],
        Some((CONFIRMED, base, 2)),
    );
    assert!(reply.ok, "{reply:?}");
    assert_eq!(reply.events.len(), 1);
    let one = d.export_fm();
    assert_eq!(Document::from_fm(&one).unwrap().export_fm(), one);
    history(&mut d, Action::Undo, &two);
    history(&mut d, Action::Redo, &one);
    history(&mut d, Action::Undo, &two);
    history(&mut d, Action::Undo, &before);
}

#[test]
fn member_copy_history_restores_the_picked_instance_and_original_face_only_for_direct_copies() {
    use formo_api::{Element, ElementKind::Face};
    let mut d = Document::default();
    let made = d.execute(
        Access::OWNER,
        request(&d, json!([
            {"op":"rectangle","as":"pad","size":[1,1]},
            {"op":"add_dimension","target":{"ref":"pad"},"binding":{"kind":"span","axis":"x"},"offset":[0,0.25,0]},
            {"op":"rectangle","as":"panel","origin":[3,0,0],"size":[1,1]},
            {"op":"make_component","target":{"ref":"panel"}}
        ])),
    );
    assert!(made.ok, "{made:?}");
    let ids = &made.events[0].changes.created;
    let group = d.execute(
        Access::OWNER,
        request(
            &d,
            json!([{"op":"group_objects","name":"Room","ids":[ids[0]]}]),
        ),
    );
    let path = group.events[0].changes.created.clone();
    let panel = d
        .capture_geometry(&d.status().revision, &[], vec![(ids[1].clone(), vec![])])
        .unwrap();
    let seed = d.paste_geometry(&d.status().revision, &path, &panel, [0.; 3]);
    assert!(seed.ok, "{seed:?}");
    let child = &seed.events[0].changes.members.as_ref().unwrap().created[0];
    let before = d.export_fm();
    let face = Element {
        kind: Face,
        index: 0,
    };

    // Each trial starts in the same open room, without the history that
    // created it. M and Q both place the pad flush against one original edge.
    for (direct, turn, mixed) in [
        (true, false, false),
        (true, true, false),
        (true, false, true),
        (true, true, true),
        (false, false, true),
    ] {
        let mut doc = Document::from_fm(&before).unwrap();
        let base = doc.status().revision;
        let mut picked = vec![(child.clone(), vec![])];
        if mixed {
            picked.insert(0, (ids[0].clone(), vec![face]));
        }
        let clip = if direct {
            doc.capture_member_copy(&base, &path, picked)
        } else {
            doc.capture_geometry(&base, &path, picked)
        }
        .unwrap();
        assert_eq!(
            clip.linked_instances().collect::<Vec<_>>(),
            [child.as_str()]
        );
        let placed = if turn {
            doc.paste_rotation_array(&base, &path, &clip, [0., 0., 1.], [0.; 3], &[90.], None)
        } else {
            doc.paste_geometry_array(&base, &path, &clip, &[[0., 1., 0.]])
        };
        assert!(placed.ok, "turn={turn}, mixed={mixed}: {placed:?}");
        assert_eq!(placed.events.len(), 1);
        let after = doc.export_fm();
        let rows = doc
            .confirmed_copy_selection(&placed.revision, &placed.revision, 1, &path)
            .unwrap();
        assert_eq!(rows.whole.len(), 1);
        let copy = &rows.whole[0];
        assert_ne!(copy, child);
        assert_eq!(rows.parts.len(), usize::from(mixed));
        if mixed {
            let added = &rows.parts[&ids[0]];
            assert_eq!(added.len(), 4);
            assert!(added.contains(&Element {
                kind: Face,
                index: 1
            }));
            assert!(!added.contains(&face));
        }
        let undo = replay_event(&mut doc, Action::Undo, &before);
        assert!(doc.history_copy_rows(&undo, &[]).is_none());
        assert!(doc.history_copy_rows(&undo, &ids[1..]).is_none());
        let (source, guides) = doc.history_copy_rows(&undo, &path).unwrap();
        assert!(guides.is_empty());
        if direct {
            assert_eq!(source.whole.as_slice(), std::slice::from_ref(child));
            assert_eq!(source.parts.len(), usize::from(mixed));
            if mixed {
                assert_eq!(source.parts[&ids[0]], [face]);
            }
        } else {
            // A Ctrl+V clip supplies no evidence that its source is selected.
            assert!(source.whole.is_empty() && source.parts.is_empty());
        }
        let redo = replay_event(&mut doc, Action::Redo, &after);
        assert!(doc.history_copy_rows(&undo, &path).is_none());
        let (restored, guides) = doc.history_copy_rows(&redo, &path).unwrap();
        assert!(guides.is_empty());
        assert_eq!(restored.whole, rows.whole);
        assert_eq!(restored.parts, rows.parts);

        let reopened = Document::from_fm(&after).unwrap();
        assert_eq!(reopened.export_fm(), after);
        assert!(reopened.history_copy_rows(&redo, &path).is_none());
        assert_eq!(reopened.dimension_bindings(0), Some([true; 2]));
        // The root, the original child and the new child still share one
        // definition after reopening. Check the exact copied occurrence.
        reopened
            .capture_family_geometry(
                &reopened.status().revision,
                &[path[0].clone(), copy.clone()],
                3,
                &[face],
            )
            .unwrap();

        // Undo returns to identical content, but the old gesture cannot
        // vouch for what the operator has selected in the new revision.
        if direct && !mixed && !turn {
            replay_event(&mut doc, Action::Undo, &before);
            let current = doc.status().revision;
            assert_ne!(base, current);
            let reused = doc.paste_geometry(&current, &path, &clip, [0., 2., 0.]);
            assert!(reused.ok, "{reused:?}");
            let undo = replay_event(&mut doc, Action::Undo, &before);
            let rows = doc.history_copy_selection(&undo, &path).unwrap();
            assert!(rows.whole.is_empty() && rows.parts.is_empty());
        }
    }
}

#[test]
fn pasted_array_requires_the_original_clip_scope_and_confirmation_and_reports_net_members() {
    for anchored in [false, true] {
        let mut d = Document::default();
        let built = d.execute(
            Access::OWNER,
            request(
                &d,
                json!([
                    {"op":"rectangle","size":[1,1]},
                    {"op":"rectangle","origin":[4,0,0],"size":[1,1]}
                ]),
            ),
        );
        let ids = &built.events[0].changes.created;
        if anchored {
            let dim=d.execute(Access::OWNER,request(&d,json!([{"op":"add_dimension","target":{"id":ids[1]},"binding":{"kind":"span","axis":"x"},"offset":[0,1,0]}])));
            assert!(dim.ok, "{dim:?}");
        }
        let grouped = d.execute(
            Access::OWNER,
            request(
                &d,
                json!([{"op":"group_objects","ids":[ids[1]],"name":"Target"}]),
            ),
        );
        let path = grouped.events[0].changes.created.clone();
        let before = d.export_fm();
        let source = vec![(ids[0].clone(), vec![])];
        let clip = d
            .capture_geometry(&d.status().revision, &[], source.clone())
            .unwrap();
        let other = d
            .capture_geometry(&d.status().revision, &[], source)
            .unwrap();
        let first = d.paste_geometry(&d.status().revision, &path, &clip, [1., 0., 0.]);
        assert!(first.ok, "{first:?}");
        let member = first.events[0].changes.members.as_ref().unwrap().created[0].clone();
        let picked = d
            .copied_selection(&first.revision, &first.revision, 1, &path)
            .unwrap();
        assert_eq!(picked.whole, [member.clone()]);
        assert!(picked.parts.is_empty());
        let one = d.export_fm();
        let next =
            d.paste_geometry_array(&first.revision, &path, &clip, &[[2., 0., 0.], [3., 0., 0.]]);
        assert!(next.ok, "{next:?}");
        assert_eq!(next.events.len(), 1);
        let joined = d.export_fm();
        let revision = d.status().revision;
        let picked = d
            .copied_selection(&revision, &first.revision, 3, &path)
            .unwrap();
        assert!(picked.whole.is_empty());
        assert_eq!(picked.parts.len(), 1);
        let owner = if anchored { &ids[1] } else { &member };
        let rows = &picked.parts[owner];
        assert_eq!(rows.len(), 12);
        let faces: Vec<_> = rows
            .iter()
            .filter(|r| r.kind == formo_api::ElementKind::Face)
            .map(|r| r.index)
            .collect();
        assert_eq!(faces, if anchored { [1, 2, 3] } else { [0, 1, 2] });
        assert!(d
            .copied_selection(&revision, &first.revision, 3, &[])
            .is_none());
        // A callback from the wrong edit context must not bind a prefix.
        assert!(d
            .confirmed_copy_selection(&revision, &first.revision, 3, &[])
            .is_none());
        let reduced = [[1., 0., 0.]];
        for (grant, base, count, destination, selection, positions) in [
            (
                Access::OWNER,
                &revision,
                3,
                path.as_slice(),
                &clip,
                &reduced[..],
            ),
            (CONFIRMED, &first.revision, 3, &path, &clip, &reduced),
            (CONFIRMED, &revision, 2, &path, &clip, &reduced),
            (CONFIRMED, &revision, 3, &[], &clip, &reduced),
            (CONFIRMED, &revision, 3, &path, &other, &reduced),
            (
                CONFIRMED,
                &revision,
                3,
                &path,
                &clip,
                &[[1., 0., 0.], [1.5, 0., 0.]],
            ),
        ] {
            let refused = d.replace_paste_array(
                grant,
                &first.revision,
                count,
                base,
                destination,
                selection,
                positions,
            );
            assert!(!refused.ok && refused.events.is_empty(), "{refused:?}");
            assert_eq!(d.status().revision, revision);
            assert_eq!(d.export_fm(), joined);
        }
        let reply = d.replace_paste_array(
            CONFIRMED,
            &first.revision,
            3,
            &revision,
            &path,
            &clip,
            &reduced,
        );
        assert!(reply.ok, "{reply:?}");
        assert_eq!(reply.events.len(), 1);
        let change = reply.events[0].changes.members.as_ref().unwrap();
        assert_eq!(change.path, path);
        let restored = d
            .copied_selection(&reply.revision, &reply.revision, 1, &path)
            .unwrap();
        assert_eq!(restored.whole, change.created[..1]);
        assert!(restored.parts.is_empty());
        let weld = next.events[0].changes.members.as_ref().unwrap();
        if anchored {
            // The first paste was absorbed while extending the row. It must
            // not be removed a second time on replacement.
            assert_eq!(weld.removed, vec![member]);
            assert_eq!(change.created.len(), 1);
            assert!(change.removed.is_empty());
            assert_eq!(change.updated, vec![ids[1].clone()]);
        } else {
            assert_eq!(weld.removed, vec![ids[1].clone()]);
            assert_eq!(change.created.len(), 2);
            assert_eq!(change.created[1], ids[1]);
            assert_eq!(change.removed, vec![member]);
            assert!(change.updated.is_empty());
        }
        let after = d.export_fm();
        assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
        history(&mut d, Action::Undo, &joined);
        let mut redo = Request::new(Action::Redo);
        redo.base = Some(d.status().revision);
        assert!(!d.execute(Access::OWNER, redo).ok);
        history(&mut d, Action::Redo, &after);
        history(&mut d, Action::Undo, &joined);
        // Both independent pastes had no proven source pick in this group.
        for bytes in [&one, &before] {
            let undo = replay_event(&mut d, Action::Undo, bytes);
            let rows = d.history_copy_selection(&undo, &path).unwrap();
            assert!(rows.whole.is_empty() && rows.parts.is_empty());
        }
    }
}

#[test]
fn independent_group_array_preserves_members_materials_and_the_source_dimension() {
    let mut d = Document::default();
    let built = d.execute(
        Access::OWNER,
        request(
            &d,
            json!([
                {"op":"define_layer","name":"Stone"},
                {"op":"define_material","name":"Slab","rgb":[1,2,3]},
                {"op":"activate_layer","name":"Stone"},
                {"op":"rectangle","as":"tile","size":[1,1]},
                {"op":"paint","target":{"ref":"tile"},"material":"Slab"},
                {"op":"activate_layer","name":"Layer 0"},
                {"op":"rectangle","size":[1,1],"origin":[1,0,0]}
            ]),
        ),
    );
    assert!(built.ok, "{built:?}");
    let ids = &built.events[0].changes.created;
    let target = json!({"id":ids[0]});
    let mut query = request(&d, json!([{"op":"read_meshes","targets":[target]}]));
    query.action = Action::Query;
    let handle =
        json!(d.execute(Access::READ, query))["results"][0]["instances"][0]["handle"].clone();
    let bound = d.execute(
        Access::OWNER,
        request(
            &d,
            json!([{"op":"add_dimension","target":target,
        "binding":{"kind":"vertices","expected":handle,"vertices":[0,1]},"offset":[0,1,0]}]),
        ),
    );
    assert!(bound.ok, "{bound:?}");
    let group = d.execute(
        Access::OWNER,
        request(&d, json!([{"op":"group_objects","ids":ids,"name":"Pair"}])),
    );
    assert!(group.ok, "{group:?}");
    let id = &group.events[0].changes.created[0];
    let before = d.export_fm();
    let original: Value = serde_json::from_slice(&before).unwrap();
    let plan = copies(&d, id, &[2., 4.]);
    // Do not extend a general-purpose recipe or plugin grant.
    let denied = d.execute(Access::OWNER, plan.clone());
    assert!(!denied.ok && denied.events.is_empty());
    let mut preview = plan.clone();
    preview.action = Action::Preview;
    let dry = d.execute_gesture(preview);
    assert!(dry.ok && dry.events.is_empty(), "{dry:?}");
    assert_eq!(d.export_fm(), before);
    let first = d.execute_gesture(plan);
    assert!(first.ok, "{first:?}");
    assert_eq!(first.events.len(), 1);
    let array = d.export_fm();
    let scene: Value = serde_json::from_slice(&array).unwrap();
    assert_eq!(
        scene["scene"]["dimensions"],
        original["scene"]["dimensions"]
    );
    let roots = scene["scene"]["groups"].as_array().unwrap();
    assert_eq!(roots.len(), 3);
    let mut keys = std::collections::HashSet::new();
    for g in roots {
        assert!(keys.insert(g["uid"].as_str().unwrap()));
        let members = g["children"].as_array().unwrap();
        assert_eq!(members.len(), 2);
        for (i, member) in members.iter().enumerate() {
            assert!(keys.insert(member["uid"].as_str().unwrap()));
            for key in ["layer", "material"] {
                assert_eq!(member[key], roots[0]["children"][i][key]);
            }
        }
    }
    assert_eq!(Document::from_fm(&array).unwrap().export_fm(), array);
    let small = copies(&d, id, &[3.]);
    assert!(
        !d.replace_copy_array(Access::OWNER, &first.revision, 2, small.clone())
            .ok
    );
    assert_eq!(d.export_fm(), array);
    let changed = d.replace_copy_array(CONFIRMED, &first.revision, 2, small);
    assert!(changed.ok, "{changed:?}");
    assert_eq!(changed.events.len(), 1);
    let reduced = d.export_fm();
    history(&mut d, Action::Undo, &array);
    history(&mut d, Action::Redo, &reduced);
    let mut d = Document::from_fm(&reduced).unwrap();
    let lock = d.execute(
        Access::OWNER,
        request(
            &d,
            json!([{"op":"set_layer_state","name":"Stone","locked":true}]),
        ),
    );
    assert!(lock.ok, "{lock:?}");
    let protected = d.export_fm();
    let refused = d.execute_gesture(copies(&d, id, &[5.]));
    assert!(!refused.ok && refused.events.is_empty(), "{refused:?}");
    assert_eq!(d.export_fm(), protected);
}

#[test]
fn fold_turn_checks_the_arc_and_preserves_the_painted_sheet() {
    for case in ["clear", "arc", "strict", "stale", "hidden"] {
        let mut mesh = json!({"points":[[0,0,0],[1,0,0],[1,1,0],[0,1,0]],
            "edges":[[0,1],[1,2],[2,3],[3,0]],"faces":[[[0,1,2,3]]]});
        if case == "arc" {
            // The corner reaches this wire at 30 degrees. A linear sweep
            // to the 60 degree endpoint would miss it by over 100 mm.
            mesh["points"].as_array_mut().unwrap().extend([
                json!([0.133974596, -0.02, 0.5]),
                json!([0.133974596, 0.02, 0.5]),
            ]);
            mesh["edges"].as_array_mut().unwrap().push(json!([4, 5]));
        }
        if case == "hidden" {
            mesh["hidden"] = json!([0]);
        }
        let mut d = Document::default();
        let target = fold_source(&mut d, mesh);
        let input = fold_read(&mut d, &target);
        let kind = if case == "strict" {
            "rotate_elements"
        } else {
            "rotate_with_folds"
        };
        let mut steps = json!([{"op":"edit_topology","target":target,"expected":input["instances"][0]["handle"],
            "edit":{"kind":kind,"elements":[{"kind":"vertex","index":0}],"axis":"y","pivot":[1,0,0],"degrees":60}}]);
        if case == "stale" {
            steps[0].as_object_mut().unwrap().remove("expected");
        }
        let before = d.export_fm();
        let rev = d.status().revision;
        let r = d.execute_gesture(request(&d, steps.clone()));
        if case != "clear" {
            assert!(!r.ok && r.events.is_empty(), "{case} {r:?}");
            if case == "arc" {
                assert!(format!("{r:?}").contains("move_contact"), "{r:?}");
            }
            assert_eq!(d.export_fm(), before);
            assert_eq!(d.status().revision, rev);
            continue;
        }
        assert!(r.ok && r.events.len() == 1, "{r:?}");
        let after = d.export_fm();
        let data: Value = serde_json::from_slice(&after).unwrap();
        let graph = &data["scene"]["protos"][0];
        assert_eq!(graph["edges"].as_array().unwrap().len(), 5);
        assert_eq!(graph["faces"].as_array().unwrap().len(), 2);
        for f in graph["faces"].as_array().unwrap() {
            for key in ["Outside", "Inside", "Sheet"] {
                assert!(f.to_string().contains(key), "{f}");
            }
            assert!(f["vertices"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v[0] == 0.5 && v[2].as_f64().unwrap() > 0.866));
        }
        assert_eq!(
            data["scene"]["groups"][0]["ext"]["formo.topology.v1"][0]["relations"][0]["targets"],
            json!([0, 1])
        );
        assert!(!d.execute_gesture(request(&d, steps)).ok);
        history(&mut d, Action::Undo, &before);
        history(&mut d, Action::Redo, &after);
        assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    }
}

#[test]
fn fold_move_rejects_swept_wire_hidden_layer_lost_precision_and_stale_input() {
    for why in [
        "wire",
        "hidden",
        "precision",
        "locked",
        "missing",
        "legacy",
        "reverse",
    ] {
        let mut mesh = json!({"points":[[0,0,0],[1,0,0],[1,1,0],[0,1,0]],
            "edges":[[0,1],[1,2],[2,3],[3,0]],"faces":[[[0,1,2,3]]]});
        if why == "wire" {
            // A small wire strictly inside the swept volume, clear at both ends.
            mesh["points"]
                .as_array_mut()
                .unwrap()
                .extend([json!([0.2, 0.3, 0.12]), json!([0.25, 0.3, 0.12])]);
            mesh["edges"].as_array_mut().unwrap().push(json!([4, 5]));
        } else if why == "precision" {
            for v in mesh["points"].as_array_mut().unwrap() {
                v[2] = json!(600);
            }
        } else if why == "hidden" {
            mesh["hidden"] = json!([0]);
        }
        let mut d = Document::default();
        let target = fold_source(&mut d, mesh);
        if why == "locked" {
            let locked = d.execute(
                Access::OWNER,
                request(
                    &d,
                    json!([{"op":"set_layer_state","name":"Sheet","locked":true}]),
                ),
            );
            assert!(locked.ok, "{locked:?}");
        }
        let input = fold_read(&mut d, &target);
        let h = &input["instances"][0]["handle"];
        let delta = match why {
            "precision" => json!([0, 0, 0.000206]),
            "reverse" => json!([1.5, 1.5, 0.5]),
            _ => json!([0, 0, 0.5]),
        };
        let kind = if why == "legacy" {
            "move_elements"
        } else {
            "move_with_folds"
        };
        let mut step = json!({"op":"edit_topology","target":target,"expected":h,
            "edit":{"kind":kind,"elements":[{"kind":"vertex","index":0}],"delta":delta}});
        if why == "missing" {
            step.as_object_mut().unwrap().remove("expected");
        }
        let before = d.export_fm();
        let rev = d.status().revision;
        let r = d.execute(Access::OWNER, request(&d, json!([step])));
        assert!(!r.ok && r.events.is_empty(), "{why} {r:?}");
        assert_eq!(d.status().revision, rev);
        assert_eq!(d.export_fm(), before);
    }
}

#[test]
fn fold_move_tilted_pentagon_keeps_original_edge_order() {
    let mut d = Document::default();
    let target = fold_source(
        &mut d,
        json!({"points":[[0,0,0],[2,0,0],[3,1,0.5],[1,2,1],[0,1,0.5]],
        "edges":[[0,1],[1,2],[2,3],[3,4],[4,0]],"faces":[[[2,3,4,0,1]]]}),
    );
    let original = fold_read(&mut d, &target);
    let h = &original["instances"][0]["handle"];
    let step = json!({"op":"edit_topology","target":target,"expected":h,
        "edit":{"kind":"move_with_folds","elements":[{"kind":"vertex","index":0}],"delta":[0,0,0.4]}});
    let r = d.execute(Access::OWNER, request(&d, json!([step])));
    assert!(r.ok && r.events.len() == 1, "{r:?}");
    let updated = fold_read(&mut d, &target);
    let graph = &updated["definitions"][0];
    assert_eq!(graph["faces"].as_array().unwrap().len(), 3);
    assert_eq!(graph["edges"].as_array().unwrap().len(), 7);
    assert_eq!(
        &graph["edges"].as_array().unwrap()[..5],
        original["definitions"][0]["edges"].as_array().unwrap()
    );
    let data: Value = serde_json::from_slice(&d.export_fm()).unwrap();
    let graph = &data["scene"]["protos"][0];
    assert!(
        graph["faces"]
            .as_array()
            .unwrap()
            .iter()
            .chain(&graph["edges"].as_array().unwrap()[5..])
            .all(|row| row.to_string().contains("Sheet")),
        "{graph}"
    );
}

fn fold_source(d: &mut Document, mesh: Value) -> Value {
    let built = d.execute(Access::OWNER, request(d, json!([
        {"op":"define_layer","name":"Sheet"},
        {"op":"define_material","name":"Inside","rgb":[12,10,20]},
        {"op":"define_material","name":"Outside","rgb":[125,10,20]},
        {"op":"build_mesh","mesh":mesh,
         "attributes":{"faces":[{"face":0,"material":"Outside","back_material":"Inside","layer":"Sheet"}]}}
    ])));
    assert!(built.ok, "{built:?}");
    json!({"id":built.events[0].changes.created[0]})
}

fn fold_read(d: &mut Document, target: &Value) -> Value {
    let mut q = request(d, json!([{"op":"read_meshes","targets":[target]}]));
    q.action = Action::Query;
    json!(d.execute(Access::READ, q))["results"][0].clone()
}

#[test]
fn fold_move_links_both_sides_of_a_shared_vertex_and_keeps_paint_and_history() {
    for rev in [false, true] {
        let mut d = Document::default();
        let target = fold_source(
            &mut d,
            json!({
                "points":[[0,0,0],[1,0,0],[2,0,0],[0,1,0],[1,1,0],[2,1,0]],
                "edges":if rev {json!([[4,1],[3,4]])} else {json!([[1,4],[4,3]])},
                "faces":if rev {json!([[[4,3,0,1]],[[2,5,4,1]]])} else {json!([[[0,1,4,3]],[[1,2,5,4]]])}
            }),
        );
        let original = fold_read(&mut d, &target);
        let h = &original["instances"][0]["handle"];
        let points = original["definitions"][0]["points"].as_array().unwrap();
        let corner = points
            .iter()
            .position(|p| p == &json!([1., 1., 0.]))
            .unwrap();
        let other = points
            .iter()
            .position(|p| p == &json!([1., 0., 0.]))
            .unwrap();
        let bind = d.execute(Access::OWNER,request(&d,json!([{"op":"add_dimension","target":target,
            "binding":{"kind":"vertices","expected":h,"vertices":[corner,other]},"offset":[0,0,1]}])));
        assert!(bind.ok, "{bind:?}");
        let input = fold_read(&mut d, &target);
        let handle = &input["instances"][0]["handle"];
        let before = d.export_fm();
        let steps = json!([{"op":"edit_topology","target":target,"expected":handle,
            "edit":{"kind":"move_with_folds","elements":[{"kind":"vertex","index":corner}],"delta":[0,0,0.4]}}]);
        let mut preview = request(&d, steps.clone());
        preview.action = Action::Preview;
        let checked = d.execute(Access::OWNER, preview);
        assert!(checked.ok && checked.events.is_empty(), "{checked:?}");
        assert_eq!(d.export_fm(), before);
        let done = d.execute_gesture(request(&d, steps.clone()));
        assert!(done.ok && done.events.len() == 1, "{done:?}");
        let after = d.export_fm();
        let data: Value = serde_json::from_slice(&after).unwrap();
        let graph = &data["scene"]["protos"][0];
        let faces = graph["faces"].as_array().unwrap();
        assert_eq!(faces.len(), 4);
        assert_eq!(graph["edges"].as_array().unwrap().len(), 9);
        for f in faces {
            let vertices = f["vertices"].as_array().unwrap();
            assert_eq!(vertices.len(), 3);
            assert_eq!(
                vertices
                    .iter()
                    .filter(|p| p[2].as_f64().unwrap() > 0.39)
                    .count(),
                1
            );
        }
        for side in ["Outside", "Inside"] {
            assert_eq!(
                faces
                    .iter()
                    .filter(|f| f.to_string().contains(side))
                    .count(),
                2,
                "{graph}"
            );
        }
        let change = &data["scene"]["groups"][0]["ext"]["formo.topology.v1"][0];
        assert_eq!(change["relations"].as_array().unwrap().len(), 2, "{change}");
        assert_eq!(change["output"], json!([6, 9, 4]));
        assert_ne!(
            data["scene"]["dimensions"],
            serde_json::from_slice::<Value>(&before).unwrap()["scene"]["dimensions"]
        );
        let stale = d.execute_gesture(request(&d, steps));
        assert!(!stale.ok && stale.events.is_empty());
        history(&mut d, Action::Undo, &before);
        history(&mut d, Action::Redo, &after);
        let mut reopened = Document::from_fm(&after).unwrap();
        assert_eq!(reopened.export_fm(), after);
        let next = fold_read(&mut reopened, &target);
        let again = reopened.execute_gesture(request(
            &reopened,
            json!([{"op":"edit_topology","target":target,
            "expected":next["instances"][0]["handle"],"edit":{"kind":"move_with_folds",
            "elements":[{"kind":"vertex","index":corner}],"delta":[0,0,0.1]}}]),
        ));
        assert!(again.ok && again.events.len() == 1, "{again:?}");
    }
}

#[test]
fn hinge_rotation_keeps_the_original_seam_and_stationary_face() {
    for (angle, selected, flipped) in [
        (90., 0usize, false),
        (-45., 1, false),
        (-90., 0, true),
        (30., 1, true),
    ] {
        let mut d = Document::default();
        let mut edges = vec![[1, 4], [0, 1], [4, 3], [3, 0], [1, 2], [2, 5], [5, 4]];
        if flipped {
            edges.reverse();
        }
        let built = d.execute(
            Access::OWNER,
            request(
                &d,
                json!([
                    {"op":"define_material","name":"Keep","rgb":[12,10,20]},
                    {"op":"build_mesh","mesh":{
                        "points":[[0,0,0],[1,0,0],[2,0,0],[0,1,0],[1,1,0],[2,1,0]],
                        "edges":edges,"faces":[[[1,4,3,0]],[[4,1,2,5]]]
                    },"attributes":{"faces":[{"face":1-selected,"back_material":"Keep"}]}}
                ]),
            ),
        );
        assert!(built.ok, "{built:?}");
        let target = json!({"id":built.events[0].changes.created[0]});
        let handle = |doc: &mut Document| {
            let mut query = request(doc, json!([{"op":"read_meshes","targets":[target]}]));
            query.action = Action::Query;
            let data = json!(doc.execute(Access::READ, query));
            let points = data["results"][0]["definitions"][0]["points"]
                .as_array()
                .unwrap();
            let seam = points
                .iter()
                .enumerate()
                .filter_map(|(i, p)| (p[0] == 1. && p[2] == 0.).then_some(i))
                .collect::<Vec<_>>();
            assert_eq!(seam.len(), 2);
            (data["results"][0]["instances"][0]["handle"].clone(), seam)
        };
        let (first, seam) = handle(&mut d);
        let bound = d.execute(
            Access::OWNER,
            request(
                &d,
                json!([{"op":"add_dimension","target":target,
            "binding":{"kind":"vertices","expected":first,"vertices":seam},"offset":[0,0,1]}]),
            ),
        );
        assert!(bound.ok, "{bound:?}");
        let (h, _) = handle(&mut d);
        let before = d.export_fm();
        let turn = |degrees: f64, pivot: f64, axis: Value| {
            json!([{"op":"edit_topology","target":target,"expected":h,
            "edit":{"kind":"rotate_elements","elements":[{"kind":"face","index":selected}],"pivot":[pivot,0,0],"axis":axis,"degrees":degrees}}])
        };
        for steps in [
            turn(180., 1., json!("y")),
            turn(45., 1.00001, json!("y")),
            turn(45., 1., json!([0., 1., 1e-10])),
            turn(45., 1., json!("z")),
        ] {
            let rejected = d.execute_gesture(request(&d, steps));
            assert!(!rejected.ok && rejected.events.is_empty(), "{rejected:?}");
            assert_eq!(d.export_fm(), before);
        }
        let steps = turn(angle, 1., json!("y"));
        let mut preview = request(&d, steps.clone());
        preview.action = Action::Preview;
        let probed = d.execute(Access::OWNER, preview);
        assert!(probed.ok && probed.events.is_empty(), "{probed:?}");
        assert_eq!(d.export_fm(), before);
        let done = d.execute_gesture(request(&d, steps));
        assert!(done.ok && done.events.len() == 1, "{done:?}");
        let after = d.export_fm();
        let old: Value = serde_json::from_slice(&before).unwrap();
        let new: Value = serde_json::from_slice(&after).unwrap();
        let faces = |scene: &Value| scene["scene"]["protos"][0]["faces"].clone();
        assert_eq!(faces(&old)[1 - selected], faces(&new)[1 - selected]);
        assert_ne!(faces(&old)[selected], faces(&new)[selected]);
        assert_eq!(old["scene"]["dimensions"], new["scene"]["dimensions"]);
        history(&mut d, Action::Undo, &before);
        history(&mut d, Action::Redo, &after);
        let mut reopened = Document::from_fm(&after).unwrap();
        assert_eq!(reopened.export_fm(), after);
        if angle.abs() == 90. {
            let (next, _) = handle(&mut reopened);
            let mut collision = turn(angle, 1., json!("y"));
            collision[0]["expected"] = next.clone();
            let blocked = reopened.execute_gesture(request(&reopened, collision));
            assert!(!blocked.ok && blocked.events.is_empty(), "{blocked:?}");
            assert_eq!(reopened.export_fm(), after);
            let mut inverse = turn(-angle, 1., json!("y"));
            inverse[0]["expected"] = next;
            let back = reopened.execute_gesture(request(&reopened, inverse));
            assert!(back.ok, "{back:?}");
            let mut restored: Value = serde_json::from_slice(&reopened.export_fm()).unwrap();
            // The reverse turn is a second edit with its own provenance.
            let ext = &mut restored["scene"]["groups"][0]["ext"];
            let lineage = ext
                .as_object_mut()
                .unwrap()
                .remove("formo.topology.v1")
                .unwrap();
            assert_eq!(lineage.as_array().unwrap().len(), 2);
            assert_eq!(restored, old);
        }
    }
}

#[test]
fn hinge_rotation_continues_from_stored_angles_and_rejects_crossing_in_both_directions() {
    for sign in [1., -1.] {
        let mut d = Document::default();
        let built = d.execute(
            Access::OWNER,
            request(
                &d,
                json!([{"op":"build_mesh","mesh":{
                    "points":[[0,0,0],[1,0,0],[2,0,0],[0,1,0],[1,1,0],[2,1,0]],
                    "edges":[[1,4]],"faces":[[[1,4,3,0]],[[4,1,2,5]]]
                }}]),
            ),
        );
        assert!(built.ok, "{built:?}");
        let target = json!({"id":built.events[0].changes.created[0]});
        let turn = |doc: &mut Document, index: usize, degrees: f64, ok: bool| {
            let mut query = request(doc, json!([{"op":"read_meshes","targets":[target]}]));
            query.action = Action::Query;
            let data = json!(doc.execute(Access::READ, query));
            let h = &data["results"][0]["instances"][0]["handle"];
            let steps = json!([{"op":"edit_topology","target":target,"expected":h,
                "edit":{"kind":"rotate_elements","elements":[{"kind":"face","index":index}],
                        "pivot":[1,0.75,0],"axis":[0.,sign,0.],"degrees":degrees}}]);
            let before = doc.export_fm();
            let mut preview = request(doc, steps.clone());
            preview.action = Action::Preview;
            let check = doc.execute(Access::OWNER, preview);
            assert_eq!(check.ok, ok, "{degrees} {check:?}");
            assert!(check.events.is_empty());
            assert_eq!(doc.export_fm(), before);
            let applied = doc.execute_gesture(request(doc, steps));
            assert_eq!(applied.ok, ok, "{degrees} {applied:?}");
            assert_eq!(applied.events.len(), usize::from(ok));
            let after = doc.export_fm();
            if ok {
                let [a, b] =
                    [&before, &after].map(|bytes| serde_json::from_slice::<Value>(bytes).unwrap());
                let faces = |s: &Value| s["scene"]["protos"][0]["faces"].clone();
                assert_eq!(faces(&a)[1 - index], faces(&b)[1 - index]);
                assert_ne!(faces(&a)[index], faces(&b)[index]);
                history(doc, Action::Undo, &before);
                history(doc, Action::Redo, &after);
                *doc = Document::from_fm(&after).unwrap();
                assert_eq!(doc.export_fm(), after);
            } else {
                assert_eq!(after, before);
            }
        };
        turn(&mut d, 0, 31., true);
        turn(&mut d, 0, 17., true);
        turn(&mut d, 1, -101., true);
        // Both panels now tilt. A safe-looking endpoint past contact must fail.
        turn(&mut d, 0, 50., false);
        turn(&mut d, 1, -50., false);
        turn(&mut d, 0, -335., false);
        turn(&mut d, 0, -212., true);
        turn(&mut d, 1, 122., false);
        turn(&mut d, 1, 10., true);
    }
}

#[test]
fn hinge_rotation_checks_the_entire_split_seam_and_all_incident_faces() {
    for case in ["split", "third-face", "hidden", "outside-plane", "partial"] {
        let mut d = Document::default();
        let mut points = vec![
            [0., 0., 0.],
            [1., 0., 0.],
            [2., 0., 0.],
            [0., 1., 0.],
            [1., 1., 0.],
            [2., 1., 0.],
            [1., 0.5, 0.],
        ];
        let mut faces = vec![vec![vec![0, 1, 6, 4, 3]], vec![vec![4, 6, 1, 2, 5]]];
        let mut edges = vec![[4, 6], [6, 1]];
        if case == "third-face" {
            points.push([1., 0.5, 1.]);
            faces.push(vec![vec![4, 6, 7]]);
        }
        if case == "outside-plane" {
            points.extend([[0.5, 0.2, 0.5], [0.5, 0.8, 0.5]]);
            edges.push([7, 8]);
        }
        let hidden = if case == "hidden" {
            json!([0])
        } else {
            json!([])
        };
        let built = d.execute(
            Access::OWNER,
            request(
                &d,
                json!([{"op":"build_mesh","mesh":{
                    "points":points,"edges":edges,"hidden":hidden,"faces":faces
                }}]),
            ),
        );
        assert!(built.ok, "{case} {built:?}");
        let target = json!({"id":built.events[0].changes.created[0]});
        let before = d.export_fm();
        let mut q = request(&d, json!([{"op":"read_meshes","targets":[target]}]));
        q.action = Action::Query;
        let read = json!(d.execute(Access::READ, q));
        let h = &read["results"][0]["instances"][0]["handle"];
        let mut elements = vec![json!({"kind":"face","index":0})];
        if case == "partial" {
            let v = read["results"][0]["definitions"][0]["points"]
                .as_array()
                .unwrap()
                .iter()
                .position(|p| p[0] == 2.)
                .unwrap();
            elements.push(json!({"kind":"vertex","index":v}));
        }
        let steps = json!([{"op":"edit_topology","target":target,"expected":h,
            "edit":{"kind":"rotate_elements","elements":elements,"pivot":[1,0.5,0],"axis":[0,-1,0],"degrees":-90}}]);
        let result = d.execute_gesture(request(&d, steps));
        if case == "split" {
            assert!(result.ok && result.events.len() == 1, "{result:?}");
            let after = d.export_fm();
            let stored: Value = serde_json::from_slice(&after).unwrap();
            let faces = &stored["scene"]["protos"][0]["faces"];
            for i in 0..2 {
                let vertices = faces[i]["vertices"].as_array().unwrap();
                assert_eq!(vertices.len(), 5);
                for y in [0., 0.5, 1.] {
                    assert!(vertices.contains(&json!([1., y, 0.])));
                }
            }
            history(&mut d, Action::Undo, &before);
            history(&mut d, Action::Redo, &after);
            assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
        } else {
            assert!(!result.ok && result.events.is_empty(), "{case} {result:?}");
            assert_eq!(d.export_fm(), before);
        }
    }
}

#[test]
fn island_rotation_checks_the_sweep_original_handle_and_stored_orientation() {
    for (x, y, hidden, expected) in [
        (0, 2, false, Some("move_contact")),
        (5, 2, true, Some("hidden")),
        (5, 2, false, None),
    ] {
        let mut d = Document::default();
        let flags = if hidden { json!([1]) } else { json!([]) };
        let built = d.execute(
            Access::OWNER,
            request(
                &d,
                json!([
                    {"op":"define_material","name":"Panel","rgb":[1,2,3]},
                    {"op":"build_mesh","as":"panel","mesh":{
                        "points":[[1,0,0],[3,0,0],[3,1,0],[1,1,0],[x,y,-1],[x,y,1]],
                        "edges":[[4,5],[0,1],[1,2],[2,3],[3,0]],"hidden":flags,"faces":[[[0,1,2,3]]]
                    },"attributes":{"faces":[{"face":0,"back_material":"Panel"}]}}
                ]),
            ),
        );
        assert!(built.ok, "{built:?}");
        let target = json!({"id":built.events[0].changes.created[0]});
        let mut query = request(&d, json!([{"op":"read_meshes","targets":[target]}]));
        query.action = Action::Query;
        let handle =
            json!(d.execute(Access::READ, query))["results"][0]["instances"][0]["handle"].clone();
        if expected.is_none() {
            let bound=d.execute(Access::OWNER, request(&d,json!([{"op":"add_dimension","target":target,
                "binding":{"kind":"vertices","expected":handle,"vertices":[2,3]},"offset":[0,1,0]}])));
            assert!(bound.ok, "{bound:?}");
        }
        let turn = |h: Value, axis: Value, degrees: f64| {
            json!([{"op":"edit_topology","target":target,"expected":h,
            "edit":{"kind":"rotate_elements","elements":[{"kind":"face","index":0}],"pivot":[0,0,0],"axis":axis,"degrees":degrees}}])
        };
        let before = d.export_fm();
        for steps in [
            turn(Value::Null, json!("z"), 90.),
            turn(handle.clone(), json!([0, 0, 0]), 90.),
            turn(handle.clone(), json!("z"), 360.),
        ] {
            let res = d.execute_gesture(request(&d, steps));
            assert!(!res.ok && res.events.is_empty(), "{res:?}");
            assert_eq!(d.export_fm(), before);
        }
        let steps = turn(handle.clone(), json!("z"), 180.);
        let mut preview = request(&d, steps.clone());
        preview.action = Action::Preview;
        let probed = d.execute(Access::OWNER, preview);
        assert_eq!(probed.ok, expected.is_none(), "{probed:?}");
        assert!(probed.events.is_empty());
        assert_eq!(d.export_fm(), before);
        let res = d.execute_gesture(request(&d, steps.clone()));
        if let Some(code) = expected {
            assert!(!res.ok && res.events.is_empty(), "{res:?}");
            assert_eq!(res.error.unwrap().code, code);
            assert_eq!(d.export_fm(), before);
        } else {
            assert!(res.ok, "{res:?}");
            assert_eq!(res.events.len(), 1);
            let after = d.export_fm();
            let reopened = Document::from_fm(&after).unwrap();
            assert_eq!(reopened.export_fm(), after);
            let stale = d.execute_gesture(request(&d, steps));
            assert!(!stale.ok && stale.events.is_empty());
            assert_eq!(d.export_fm(), after);
            history(&mut d, Action::Undo, &before);
            history(&mut d, Action::Redo, &after);
            let drawing = reopened.drawing(&mut Default::default()).unwrap();
            assert_eq!(
                drawing.definitions[0].attributes.unwrap().faces[0]
                    .back_material
                    .as_deref(),
                Some("Panel")
            );
            history(&mut d, Action::Undo, &before);
            let tilt = d.execute_gesture(request(&d, turn(handle, json!([1, 0, 0]), -90.)));
            assert!(tilt.ok, "{tilt:?}");
            assert_eq!(tilt.events.len(), 1);
        }
    }
}

#[test]
fn radial_array_uses_the_original_pivot_and_cannot_be_replaced_with_a_translation() {
    let mut d = Document::default();
    let start = d.execute(
        Access::OWNER,
        request(
            &d,
            json!([{"op":"rectangle","origin":[2,0,0],"size":[1,1]}]),
        ),
    );
    let ids = &start.events[0].changes.created;
    let grouped = d.execute(
        Access::OWNER,
        request(
            &d,
            json!([{"op":"group_objects","ids":ids,"name":"Blades"}]),
        ),
    );
    let root = &grouped.events[0].changes.created[0];
    let target = json!({"root_id":root,"path":[ids[0]]});
    let mut query = request(&d, json!([{"op":"read_meshes","targets":[target]}]));
    query.action = Action::Query;
    let handle =
        json!(d.execute(Access::READ, query))["results"][0]["instances"][0]["handle"].clone();
    let turn = |axis: Value, degrees: Value| {
        json!({"op":"edit_topology","target":target,"expected":handle,
        "edit":{"kind":"rotate_within","axis":axis,"degrees":degrees,"pivot":[0,0,0],"elements":[{"kind":"face","index":0}]}})
    };
    let before = d.export_fm();
    for (axis, angles) in [
        (json!("z"), json!([])),
        (json!("z"), json!([90, 360])),
        (json!([0, 0, 0]), json!([90])),
        (json!("z"), json!([90, -270])),
        (json!("z"), json!([90, 0.0000001])),
    ] {
        let refused = d.execute_gesture(request(&d, json!([turn(axis, angles)])));
        assert!(!refused.ok && refused.events.is_empty(), "{refused:?}");
        assert_eq!(d.export_fm(), before);
    }
    // Four independently rounded coordinates can miss the support
    // plane even when each point fits the scalar displacement budget.
    let lossy = turn(json!([1, 1, 2]), json!([-90, -180]));
    let denied = d.execute_gesture(request(&d, json!([lossy])));
    assert_eq!(denied.error.unwrap().code, "precision");
    assert_eq!(d.export_fm(), before);
    let steps = json!([turn(json!([1, 1, 1]), json!([-120, -240]))]);
    let applied = d.execute_gesture(request(&d, steps));
    assert!(applied.ok, "{:?}", applied.error);
    let after = d.export_fm();
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    let translated = json!([{"op":"edit_topology","target":target,"edit":{"kind":"copy_within",
        "elements":[{"kind":"face","index":0}],"offsets":[[5,0,0]]}}]);
    let refused = d.replace_copy_array(CONFIRMED, &applied.revision, 2, request(&d, translated));
    assert!(!refused.ok && refused.events.is_empty());
    assert_eq!(d.export_fm(), after);
    history(&mut d, Action::Undo, &before);
    history(&mut d, Action::Redo, &after);
}

#[test]
fn copied_selection_is_bound_to_the_picked_occurrence_and_live_revision() {
    let mut d = Document::default();
    let initial = d.execute(
        Access::OWNER,
        request(
            &d,
            json!([
                {"op":"rectangle","as":"sheet","size":[1,1]},
                {"op":"make_component","target":{"ref":"sheet"}},
                {"op":"instance","target":{"ref":"sheet"},"origin":[3,0,0]}
            ]),
        ),
    );
    assert!(initial.ok, "{initial:?}");
    let ids = &initial.events[0].changes.created;
    let target = json!({"id":ids[1]});
    let mut query = request(&d, json!([{"op":"read_meshes","targets":[target]}]));
    query.action = Action::Query;
    let handle =
        json!(d.execute(Access::READ, query))["results"][0]["instances"][0]["handle"].clone();
    let copy = json!({"op":"edit_topology","target":target,"expected":handle,
        "scope":{"kind":"definition","expected":2},
        "edit":{"kind":"copy_within","elements":[{"kind":"face","index":0}],
            "offsets":[[0,1,0],[0,2,0]]}});
    let before = d.export_fm();
    let result = d.execute_gesture(request(&d, json!([copy])));
    assert!(result.ok, "{result:?}");
    assert_eq!(result.events.len(), 1);
    let after = d.export_fm();
    let read = |doc: &Document, path: &[String]| {
        doc.copied_selection(&result.revision, &result.revision, 2, path)
    };
    for wrong in [&ids[..0], &ids[..1], &ids[..]] {
        assert!(read(&d, wrong).is_none());
    }
    let selection = read(&d, &ids[1..]).unwrap();
    assert!(selection.whole.is_empty());
    assert_eq!(selection.parts.len(), 1);
    assert_eq!(selection.parts[&ids[1]].len(), 8);
    assert_eq!(d.export_fm(), after);
    let undo = replay_event(&mut d, Action::Undo, &before);
    assert!(read(&d, &ids[1..]).is_none());
    assert!(d.history_copy_selection(&undo, &ids[..1]).is_none());
    let source = d.history_copy_selection(&undo, &ids[1..]).unwrap();
    assert!(source.whole.is_empty());
    assert_eq!(
        json!(source.parts[&ids[1]]),
        json!([{"kind":"face","index":0}])
    );
    let redo = replay_event(&mut d, Action::Redo, &after);
    assert!(read(&d, &ids[1..]).is_none());
    assert!(d.history_copy_selection(&redo, &ids[..1]).is_none());
    let restored = d.history_copy_selection(&redo, &ids[1..]).unwrap();
    assert!(restored.whole.is_empty());
    assert_eq!(restored.parts, selection.parts);
}

#[test]
fn scoped_soft_seams_agree_on_every_interval_or_refuse_the_whole_array() {
    for (soft, hidden, offset, ok) in [
        (json!([1, 3]), json!([]), [1., 0.5, 0.], true),
        (json!([1]), json!([]), [1., 0.5, 0.], false),
        (json!([3]), json!([]), [1., 0.5, 0.], false),
        // Only exact endpoint contact with a hidden line is permitted.
        (json!([]), json!([0, 2]), [1., 0., 0.], true),
        (json!([]), json!([0, 2]), [-1., 0., 0.], true),
        (json!([]), json!([0]), [1., 0.5, 0.], false),
        (json!([]), json!([1]), [1., 0., 0.], false),
        (json!([]), json!([3]), [1., 0., 0.], false),
        (json!([]), json!([1, 3]), [1., 0., 0.], false),
    ] {
        let mut d = Document::default();
        let initial=d.execute(Access::OWNER,request(&d,json!([
            {"op":"build_mesh","as":"panel","mesh":{"points":[[0,0,0],[1,0,0],[1,1,0],[0,1,0]],"edges":[[0,1],[1,2],[2,3],[3,0]],"soft":soft,"hidden":hidden,"faces":[[[0,1,2,3]]]}},
            {"op":"make_component","target":{"ref":"panel"}}
        ])));
        assert!(initial.ok, "{initial:?}");
        let target = json!({"id":initial.events[0].changes.created[0]});
        let mut query = request(&d, json!([{"op":"read_meshes","targets":[target]}]));
        query.action = Action::Query;
        let handle =
            json!(d.execute(Access::READ, query))["results"][0]["instances"][0]["handle"].clone();
        let copy = json!({"op":"edit_topology","target":target,"expected":handle,
            "scope":{"kind":"definition","expected":1},
            "edit":{"kind":"copy_within","elements":[{"kind":"face","index":0}],"offsets":[[0,3,0],offset]}});
        let before = d.export_fm();
        let out = d.execute_gesture(request(&d, json!([copy])));
        assert_eq!(out.ok, ok, "{out:?}");
        if ok {
            assert_eq!(out.events.len(), 1);
            let after = d.export_fm();
            let stored: Value = serde_json::from_slice(&after).unwrap();
            let edges = stored["scene"]["protos"][0]["edges"].as_array().unwrap();
            if hidden.as_array().unwrap().is_empty() {
                // Three y-parallel pairs, one split on either side of the shared interval.
                assert_eq!(edges.len(), 13);
                assert_eq!(edges.iter().filter(|e| e["soft"] == true).count(), 7);
            } else {
                assert_eq!(edges.len(), 11);
                assert_eq!(edges.iter().filter(|e| e["hidden"] == true).count(), 6);
            }
            assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
            history(&mut d, Action::Undo, &before);
            history(&mut d, Action::Redo, &after);
        } else {
            assert!(out.events.is_empty());
            assert_eq!(out.error.unwrap().code, "join_conflict");
            assert_eq!(d.export_fm(), before);
        }
    }
}

#[test]
fn scoped_array_composes_two_splits_of_one_original_and_rejects_a_lossy_third() {
    for offsets in [
        json!([[1, -2, 0], [3, -2, 0]]),
        json!([[3, -2, 0], [1, -2, 0]]),
    ] {
        let mut d = Document::default();
        let initial=d.execute(Access::OWNER,request(&d,json!([
            {"op":"build_mesh","as":"panel","mesh":{"points":[[0,0,0],[4,0,0],[0,2,0],[0,3,0]],"edges":[[0,1],[2,3]],"faces":[]}},
            {"op":"make_component","target":{"ref":"panel"}}
        ])));
        assert!(initial.ok, "{:?}", initial.error);
        let target = json!({"id":initial.events[0].changes.created[0]});
        let mut query = request(&d, json!([{"op":"read_meshes","targets":[target]}]));
        query.action = Action::Query;
        let handle =
            json!(d.execute(Access::READ, query))["results"][0]["instances"][0]["handle"].clone();
        let copy = |offsets: Value| {
            json!({"op":"edit_topology","target":target,"expected":handle,
            "scope":{"kind":"definition","expected":1},
            "edit":{"kind":"copy_within","elements":[{"kind":"edge","index":1}],"offsets":offsets}})
        };
        let before = d.export_fm();
        let mut excess = offsets.clone();
        excess.as_array_mut().unwrap().push(json!([2, -2, 0]));
        let rejected = d.execute_gesture(request(&d, json!([copy(excess)])));
        assert!(!rejected.ok && rejected.events.is_empty());
        assert_eq!(d.export_fm(), before);
        let done = d.execute_gesture(request(&d, json!([copy(offsets)])));
        assert!(done.ok, "{:?}", done.error);
        let formo_api::Outcome::TopologyChanged { change, .. } = &done.results[0] else {
            panic!()
        };
        let edge = change
            .relations
            .iter()
            .find(|r| r.source.kind == formo_api::ElementKind::Edge && r.source.index == 0)
            .unwrap();
        assert_eq!(edge.targets.len(), 3);
        assert_eq!(change.output, [8, 6, 0]);
        let path = &initial.events[0].changes.created;
        let read = |doc: &Document, scope: &[String]| {
            doc.copied_selection(&done.revision, &done.revision, 2, scope)
        };
        assert!(read(&d, &[]).is_none());
        let selected = read(&d, path).unwrap();
        let rows = &selected.parts[&path[0]];
        assert!(selected.whole.is_empty());
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|e| {
            e.kind == formo_api::ElementKind::Edge
                && e.index != 1
                && !edge.targets.contains(&e.index)
        }));
        let after = d.export_fm();
        assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
        history(&mut d, Action::Undo, &before);
        history(&mut d, Action::Redo, &after);
    }
}

#[test]
fn scoped_copies_validate_siblings_paths_and_the_entire_array_before_commit() {
    let mut d = Document::default();
    let start = d.execute(
        Access::OWNER,
        request(
            &d,
            json!([
                {"op":"rectangle","size":[1,1]},
                {"op":"rectangle","origin":[4,0,0],"size":[1,1]}
            ]),
        ),
    );
    let ids = &start.events[0].changes.created;
    let grouped = d.execute(
        Access::OWNER,
        request(&d, json!([{"op":"group_objects","ids":ids,"name":"Pads"}])),
    );
    assert!(grouped.ok, "{:?}", grouped.error);
    let root = &grouped.events[0].changes.created[0];
    let target = json!({"root_id":root,"path":[ids[0]]});
    let mut query = request(&d, json!([{"op":"read_meshes","targets":[target]}]));
    query.action = Action::Query;
    let reply = d.execute(Access::READ, query);
    assert!(reply.ok, "{:?}", reply.error);
    let handle = json!(reply)["results"][0]["instances"][0]["handle"].clone();
    let copy = |offsets: Value| {
        json!({"op":"edit_topology","target":target,"expected":handle,
        "edit":{"kind":"copy_within","elements":[{"kind":"face","index":0}],"offsets":offsets}})
    };
    let before = d.export_fm();
    let mut wrong = copy(json!([[1, 0, 0]]));
    wrong["target"]["path"] = json!([ids[1]]);
    for step in [
        wrong,
        copy(json!([])),
        copy(json!([[0, 0, 0]])),
        copy(json!([[1, 0, 0], [1, 0, 0]])),
        copy(json!([[1, 0, 0], [3.5, 0, 0]])),
        copy(json!([[1, 0, 0], [4, 0, 0]])),
        copy(json!([[1, 0, 0], [1.25, 0, 0]])),
    ] {
        let reply = d.execute_gesture(request(&d, json!([step])));
        assert!(
            !reply.ok && reply.events.is_empty() && reply.results.is_empty(),
            "{reply:?}"
        );
        assert_eq!(d.export_fm(), before);
        assert_eq!(d.status().revision, grouped.revision);
    }
    let good = copy(json!([[1, 0, 0], [2, 0, 0]]));
    let mut preview = request(&d, json!([good]));
    preview.action = Action::Preview;
    let planned = d.execute(Access::OWNER, preview);
    assert!(planned.ok, "{:?}", planned.error);
    assert_eq!(d.export_fm(), before);
    let done = d.execute_gesture(request(&d, json!([good])));
    assert!(done.ok, "{:?}", done.error);
    assert_eq!(done.events.len(), 1);
    assert_eq!(done.events[0].changes.updated, [root.clone()]);
    assert!(done.events[0].changes.created.is_empty());
    let after = d.export_fm();
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    let mut replacement = copy(json!([[3.5, 0, 0]]));
    replacement.as_object_mut().unwrap().remove("expected");
    let refused = d.replace_copy_array(
        CONFIRMED,
        &done.revision,
        2,
        request(&d, json!([replacement])),
    );
    assert!(!refused.ok && refused.events.is_empty());
    assert_eq!(d.status().revision, done.revision);
    assert_eq!(d.export_fm(), after);
    let undo = replay_event(&mut d, Action::Undo, &before);
    let parent = std::slice::from_ref(root);
    let original = d.history_copy_selection(&undo, parent).unwrap();
    assert!(original.whole.is_empty());
    assert_eq!(
        json!(original.parts[&ids[0]]),
        json!([{"kind":"face","index":0}])
    );
    assert!(d.history_copy_selection(&undo, &[]).is_none());
    history(&mut d, Action::Redo, &after);
    history(&mut d, Action::Undo, &before);
    let touching = copy(json!([[1, 0, 0], [2, 0, 0], [3, 0, 0]]));
    let explicit = d.execute(Access::OWNER, request(&d, json!([touching])));
    assert_eq!(explicit.error.unwrap().code, "member_contact");
    let joined = d.execute_gesture(request(&d, json!([touching])));
    assert!(joined.ok, "{:?}", joined.error);
    let changes = joined.events[0].changes.members.as_ref().unwrap();
    assert_eq!(changes.updated, [ids[0].clone()]);
    assert_eq!(changes.removed, [ids[1].clone()]);
    let read = |doc: &Document, scope: &[String]| {
        doc.copied_selection(&joined.revision, &joined.revision, 3, scope)
    };
    assert!(read(&d, &[]).is_none());
    assert!(read(&d, &ids[..1]).is_none());
    let selected = read(&d, parent).unwrap();
    assert!(selected.whole.is_empty());
    assert_eq!(selected.parts.len(), 1);
    assert_eq!(selected.parts[&ids[0]].len(), 11);
    let welded = d.export_fm();
    assert!(read(&Document::from_fm(&welded).unwrap(), parent).is_none());
    assert_eq!(Document::from_fm(&welded).unwrap().export_fm(), welded);
    let mut shorter = good;
    shorter.as_object_mut().unwrap().remove("expected");
    let reduced = d.replace_copy_array(
        CONFIRMED,
        &joined.revision,
        3,
        request(&d, json!([shorter])),
    );
    assert!(reduced.ok, "{:?}", reduced.error);
    assert_eq!(
        reduced.events[0].changes.members.as_ref().unwrap().created,
        [ids[1].clone()]
    );
    assert!(read(&d, parent).is_none());
    let smaller = d
        .copied_selection(&reduced.revision, &reduced.revision, 2, parent)
        .unwrap();
    assert_eq!(smaller.parts[&ids[0]].len(), 8);
    assert_eq!(d.export_fm(), after);
    let undo = replay_event(&mut d, Action::Undo, &welded);
    assert!(d.history_copy_selection(&undo, &[]).is_none());
    let previous = d.history_copy_selection(&undo, parent).unwrap();
    assert_eq!(previous.parts, selected.parts);
    assert!(previous.whole.is_empty());
    let redo = replay_event(&mut d, Action::Redo, &after);
    let restored = d.history_copy_selection(&redo, parent).unwrap();
    assert_eq!(restored.parts, smaller.parts);
    // The resurrected sibling is not one of the copies.
    assert!(restored.whole.is_empty());
}

#[test]
fn re_layout_reports_membership_and_preserves_measured_instances() {
    let mut d = Document::from_fm(include_bytes!("../../../examples/model/measured.fm")).unwrap();
    let original: Value = serde_json::from_slice(&d.export_fm()).unwrap();
    let id = original["scene"]["groups"][1]["uid"].as_str().unwrap();
    let first = d.execute_gesture(copies(&d, id, &[5., 10., 15.]));
    assert!(first.ok, "{:?}", first.error);
    let before = d.export_fm();
    let replaced = d.replace_copy_array(CONFIRMED, &first.revision, 3, copies(&d, id, &[6., 12.]));
    assert!(replaced.ok, "{:?}", replaced.error);
    let changes = &replaced.events[0].changes;
    assert_eq!(changes.top_level_delta(), -1);
    assert_eq!(changes.definitions.len(), 1);
    assert!(changes.definitions[0].membership);
    assert_eq!(changes.removed.len(), 3);
    assert_eq!(changes.created.len(), 2);
    let mut query = request(&d, json!([{"op":"changes_since","since":first.revision}]));
    query.action = Action::Query;
    assert_eq!(
        json!(d.execute(Access::READ, query))["results"][0]["items"],
        json!(replaced.events)
    );
    let after = d.export_fm();
    let reopened = Document::from_fm(&after).unwrap();
    let scene: Value = serde_json::from_slice(&reopened.export_fm()).unwrap();
    assert_eq!(
        scene["scene"]["dimensions"],
        original["scene"]["dimensions"]
    );
    assert_eq!(scene["scene"]["protos"], original["scene"]["protos"]);
    assert!(scene["scene"]["groups"]
        .as_array()
        .unwrap()
        .iter()
        .all(|g| g["proto"] == 0));
    history(&mut d, Action::Undo, &before);
    let mut redo = Request::new(Action::Redo);
    redo.base = Some(d.status().revision);
    assert_eq!(
        d.execute(Access::OWNER, redo).error.unwrap().code,
        "permission"
    );
    assert_eq!(before, d.export_fm());
    history(&mut d, Action::Redo, &after);
}

#[test]
fn relayout_restores_absorbed_neighbors_and_reports_only_net_root_changes() {
    let mut d = Document::default();
    let source = d.execute(
        Access::OWNER,
        request(
            &d,
            json!([
                {"op":"rectangle","size":[1,1]},
                {"op":"rectangle","origin":[2,0,0],"size":[1,1]},
                {"op":"rectangle","origin":[4,0,0],"size":[1,1]}
            ]),
        ),
    );
    let ids = &source.events[0].changes.created;
    let id = &ids[0];
    let original = d.export_fm();
    let joined = d.execute_gesture(copies(&d, id, &[1., 3.]));
    assert!(joined.ok, "{joined:?}");
    let all = d.export_fm();
    assert_eq!(joined.events[0].changes.removed.len(), 2);
    let rows = d
        .copied_selection(&joined.revision, &joined.revision, 2, &[])
        .unwrap();
    assert!(rows.whole.is_empty());
    assert_eq!(rows.parts.len(), 1);
    let picked = &rows.parts[id];
    assert_eq!(picked.len(), 6);
    let faces: Vec<_> = picked
        .iter()
        .filter(|e| e.kind == formo_api::ElementKind::Face)
        .map(|e| e.index)
        .collect();
    assert_eq!(faces, [1, 3]);
    for (grant, offsets) in [(Access::OWNER, &[1.][..]), (CONFIRMED, &[0.5][..])] {
        let denied = d.replace_copy_array(grant, &joined.revision, 2, copies(&d, id, offsets));
        assert!(!denied.ok && denied.events.is_empty(), "{denied:?}");
        assert_eq!(d.status().revision, joined.revision);
        assert_eq!(d.export_fm(), all);
    }
    let shorter = d.replace_copy_array(CONFIRMED, &joined.revision, 2, copies(&d, id, &[1.]));
    assert!(shorter.ok, "{shorter:?}");
    assert_eq!(shorter.events.len(), 1);
    let c = &shorter.events[0].changes;
    assert_eq!(c.created, ids[2..]);
    assert_eq!(c.updated, ids[..1]);
    assert!(c.removed.is_empty());
    let one = d.export_fm();
    let rows = d
        .copied_selection(&shorter.revision, &shorter.revision, 1, &[])
        .unwrap();
    assert_eq!(rows.parts[id].len(), 3);
    assert!(rows.whole.is_empty());
    let detached = d.replace_copy_array(CONFIRMED, &shorter.revision, 1, copies(&d, id, &[7.]));
    assert!(detached.ok, "{detached:?}");
    let c = &detached.events[0].changes;
    assert_eq!(c.created.len(), 2);
    assert!(c.created.contains(&ids[1]));
    assert_eq!(c.updated, ids[..1]);
    assert!(c.removed.is_empty());
    let apart = d.export_fm();
    let mut undo = Request::new(Action::Undo);
    undo.base = Some(detached.revision.clone());
    let undone = d.execute(CONFIRMED, undo);
    assert_eq!(*undone.events[0].changes, c.inverse());
    assert_eq!(d.export_fm(), one);
    for bytes in [&all, &original] {
        history(&mut d, Action::Undo, bytes);
    }
    for bytes in [&all, &one, &apart] {
        let redo = replay_event(&mut d, Action::Redo, bytes);
        assert_eq!(Document::from_fm(bytes).unwrap().export_fm(), *bytes);
        let selection = d.history_copy_selection(&redo, &[]).unwrap();
        if bytes == &apart {
            // The net event also creates a previously absorbed neighbour.
            assert!(selection.parts.is_empty());
            assert_eq!(selection.whole.len(), 1);
            assert!(!ids.contains(&selection.whole[0]));
            assert!(c.created.contains(&selection.whole[0]));
        } else {
            assert!(selection.whole.is_empty());
            assert_eq!(selection.parts[id].len(), if bytes == &all { 6 } else { 3 });
        }
    }
}

#[test]
fn later_copy_reaches_the_far_edge_of_a_newly_joined_owner() {
    let mut d = Document::default();
    let r = d.execute(
        Access::OWNER,
        request(
            &d,
            json!([
                {"op":"rectangle","size":[1,1]},
                {"op":"rectangle","size":[1,1],"origin":[2,0,0]}
            ]),
        ),
    );
    let ids = &r.events[0].changes.created;
    let before = d.export_fm();
    // The first copy bridges both originals. Only the expanded owner
    // reaches the second copy, which never touches the first one.
    let reply = d.execute_gesture(copies(&d, &ids[0], &[1., 3.]));
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    let changes = &reply.events[0].changes;
    assert!(changes.created.is_empty());
    assert_eq!(changes.updated, ids[..1]);
    assert_eq!(changes.removed, ids[1..]);
    let after = d.export_fm();
    let opened = Document::from_fm(&after).unwrap();
    let drawn = opened.drawing(&mut Default::default()).unwrap();
    assert_eq!(drawn.items.len(), 1);
    assert_eq!(drawn.definitions[0].face_count(), 4);
    assert_eq!(drawn.items[0].bounds.unwrap()[1], [4., 1., 0.]);
    history(&mut d, Action::Undo, &before);
    history(&mut d, Action::Redo, &after);
}

#[test]
fn replace_copies_is_one_reversible_event_even_across_welds() {
    let mut d = Document::default();
    let r = d.execute_gesture(request(&d, json!([{"op":"rectangle","size":[1,1]}])));
    let id = &r.events[0].changes.created[0];
    let base = d.export_fm();
    let first = d.execute_gesture(copies(&d, id, &[1.]));
    assert!(first.ok, "{:?}", first.error);
    let one = d.export_fm();
    // Once joined, the source occupies only the original rows.
    let mut inspect = request(&d, json!([{"op":"read_meshes","targets":[{"id":id}]}]));
    inspect.action = Action::Query;
    let handle =
        json!(d.execute(Access::READ, inspect))["results"][0]["instances"][0]["handle"].clone();
    let mut more = copies(&d, id, &[2., 3.]);
    for step in more.steps.iter_mut().step_by(2) {
        let formo_api::Step::Duplicate { alias, .. } = step else {
            unreachable!()
        };
        *step = serde_json::from_value(json!({"op":"copy_elements","target":{"id":id},"as":alias,
            "expected":handle,"elements":[{"kind":"face","index":0}]}))
        .unwrap();
    }
    let more = d.execute_gesture(more);
    assert!(more.ok, "{:?}", more.error);
    let before = d.export_fm();
    let new = copies(&d, id, &[4., 8.]);
    assert!(
        !d.replace_copy_array(Access::OWNER, &first.revision, 3, new.clone())
            .ok
    );
    assert!(
        !d.replace_copy_array(CONFIRMED, &r.revision, 3, new.clone())
            .ok
    );
    assert!(
        !d.replace_copy_array(CONFIRMED, &first.revision, 3, copies(&d, id, &[0.5]))
            .ok
    );
    assert_eq!(d.export_fm(), before);
    assert_eq!(d.status().revision, more.revision);
    assert!(
        !d.replace_copy_array(CONFIRMED, &first.revision, 2, new.clone())
            .ok
    );
    let reshaped = d.replace_copy_array(CONFIRMED, &first.revision, 3, new.clone());
    assert!(reshaped.ok, "{:?}", reshaped.error);
    assert_eq!(reshaped.events.len(), 1);
    let changes = &reshaped.events[0].changes;
    assert_eq!(changes.created.len(), 2);
    assert_eq!(changes.updated, [id.clone()]);
    assert!(changes.removed.is_empty());
    let after = d.export_fm();
    assert!(!d.replace_copy_array(CONFIRMED, &first.revision, 3, new).ok);
    assert_eq!(d.export_fm(), after);
    let again = d.replace_copy_array(CONFIRMED, &reshaped.revision, 2, copies(&d, id, &[1.]));
    assert!(again.ok, "{:?}", again.error);
    assert_eq!(again.events[0].changes.removed, changes.created);
    assert_eq!(d.export_fm(), one);
    for bytes in [&after, &before, &one, &base] {
        let undo = replay_event(&mut d, Action::Undo, bytes);
        let picked = d.history_copy_selection(&undo, &[]).unwrap();
        if bytes == &before {
            // Both displaced patches contribute to the original welded array.
            assert!(picked.whole.is_empty());
            assert_eq!(
                picked.parts[id]
                    .iter()
                    .filter(|e| e.kind == formo_api::ElementKind::Face)
                    .map(|e| e.index)
                    .collect::<Vec<_>>(),
                [1, 2, 3]
            );
        } else if bytes == &one {
            assert!(picked.whole.is_empty());
            assert_eq!(json!(picked.parts[id]), json!([{"kind":"face","index":0}]));
        }
    }
    for bytes in [&one, &before, &after, &one] {
        history(&mut d, Action::Redo, bytes);
    }
    assert_eq!(Document::from_fm(&one).unwrap().export_fm(), one);
}

#[test]
fn history_copy_rows_restore_guide_sources_welds_and_displaced_arrays() {
    for (mixed, rotate) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut d = Document::default();
        let made = d.execute(
            Access::OWNER,
            request(
                &d,
                json!([
                    {"op":"rectangle","size":[1,1]},
                    {"op":"add_guide","point":[0,0,3]},
                    {"op":"add_guide","point":[1,1,0],"parallel_to":[[0,0,0],[0,1,0]]},
                    {"op":"add_guide","point":[1,2,3]},
                    {"op":"add_guide","point":[3,1,0]},
                    {"op":"add_guide_circle","center":[2,0,0],"normal":[0,0,1],"radius":0.25}
                ]),
            ),
        );
        assert!(made.ok, "{made:?}");
        let id = &made.events[0].changes.created[0];
        let target = json!({"id":id});
        let elements = if rotate {
            json!([{"kind":"edge","index":0}])
        } else {
            json!([{"kind":"face","index":0}])
        };
        let original = fold_read(&mut d, &target)["instances"][0]["handle"].clone();
        let batch = |d: &Document, handle: &Value, positions: &[i32]| {
            let mut steps = vec![];
            for &x in positions {
                let alias = format!("p{x}");
                if mixed {
                    steps.push(json!({"op":"copy_elements","target":target,"as":alias,
                        "expected":handle,"elements":elements}));
                }
                let edit = if rotate {
                    json!({"op":"rotate","axis":[0,0,1],"pivot":[-2,0,0],"degrees":90*x})
                } else {
                    json!({"op":"translate","delta":[x,0,0]})
                };
                for index in [1, 3, 4] {
                    let mut guide = edit.clone();
                    guide["op"] = json!(if rotate {
                        "rotate_guide"
                    } else {
                        "translate_guide"
                    });
                    guide["index"] = json!(index);
                    guide["copy"] = json!(true);
                    steps.push(guide);
                }
                if mixed {
                    steps.push(json!({"op":"edit_objects","targets":[{"ref":alias}],"edit":edit}));
                }
            }
            request(d, json!(steps))
        };
        let before = d.export_fm();
        let first = d.execute_gesture(batch(&d, &original, &[1]));
        assert!(first.ok, "{first:?}");
        assert!(d.history_copy_rows(&first.events[0], &[]).is_none());
        let one = d.export_fm();
        let current = fold_read(&mut d, &target)["instances"][0]["handle"].clone();
        let more = d.execute_gesture(batch(&d, &current, &[2, 3]));
        assert!(more.ok, "{more:?}");
        let three = d.export_fm();
        let _ = d.confirmed_copy_selection(&more.revision, &first.revision, 3, &[]);
        let replace =
            d.replace_copy_array(CONFIRMED, &first.revision, 3, batch(&d, &original, &[1, 2]));
        assert!(replace.ok, "{replace:?}");
        let two = d.export_fm();
        assert_eq!(Document::from_fm(&two).unwrap().export_fm(), two);
        for (action, bytes, count) in [
            (Action::Undo, &three, 3),
            (Action::Undo, &one, 1),
            (Action::Undo, &before, 0),
            (Action::Redo, &one, 1),
            (Action::Redo, &three, 3),
            (Action::Redo, &two, 2),
        ] {
            let event = replay_event(&mut d, action, bytes);
            assert!(d
                .history_copy_rows(&event, std::slice::from_ref(id))
                .is_none());
            let (rows, guides) = d.history_copy_rows(&event, &[]).unwrap();
            if count == 0 {
                assert_eq!(guides, [1, 3, 4]);
            } else {
                assert_eq!(guides, (5..5 + 3 * count).collect::<Vec<_>>());
            }
            if !mixed {
                assert!(rows.whole.is_empty() && rows.parts.is_empty());
            } else if count == 0 {
                assert!(rows.whole.is_empty());
                assert_eq!(json!(rows.parts[id]), elements);
            } else if rotate {
                assert!(rows.parts.is_empty());
                assert_eq!(rows.whole.len(), count);
                assert!(!rows.whole.contains(id));
            } else {
                assert!(rows.whole.is_empty());
                let faces = rows.parts[id]
                    .iter()
                    .filter(|e| e.kind == formo_api::ElementKind::Face)
                    .map(|e| e.index)
                    .collect::<Vec<_>>();
                assert_eq!(faces, (1..=count).collect::<Vec<_>>());
            }
        }
    }
}

#[test]
fn history_copy_rows_never_guess_missing_guide_prefix_or_staged_source() {
    let mut d = Document::default();
    let start = d.execute(
        Access::OWNER,
        request(&d, json!([{"op":"add_guide","point":[0,0,0]}])),
    );
    assert!(start.ok);
    let before = d.export_fm();
    let copy = |index| json!({"op":"translate_guide","delta":[1,0,0],"index":index,"copy":true});
    // A recipe can copy from a guide it just appended. No such original exists.
    let staged = d.execute_gesture(request(&d, json!([copy(0), copy(1)])));
    assert!(staged.ok, "{staged:?}");
    let after = d.export_fm();
    let undo = replay_event(&mut d, Action::Undo, &before);
    let redo = replay_event(&mut d, Action::Redo, &after);
    assert!(d.history_copy_rows(&undo, &[]).is_none());
    assert!(d.history_copy_rows(&redo, &[]).unwrap().1.is_empty());
    let first = d.execute_gesture(request(&d, json!([copy(0)])));
    let prior = d.export_fm();
    let last = d.execute_gesture(request(&d, json!([copy(0)])));
    assert!(first.ok && last.ok);
    let _ = d.confirmed_copy_selection(&last.revision, &first.revision, 2, &[]);
    d.set_undo_limit(1);
    let undo = replay_event(&mut d, Action::Undo, &prior);
    assert!(d.history_copy_rows(&undo, &[]).unwrap().1.is_empty());
}

fn annotated_copy_scene() -> (Document, Vec<String>) {
    let mut d = Document::default();
    let made = d.execute(
        Access::OWNER,
        request(
            &d,
            json!([
                {"op":"rectangle","size":[1,1]},
                {"op":"rectangle","as":"tile","origin":[0,4,0],"size":[1,1]},
                {"op":"make_component","target":{"ref":"tile"}},
                {"op":"add_guide","point":[0,0,2]},
                {"op":"add_guide","point":[0,1,2]},
                {"op":"add_guide","point":[0,2,2]},
                {"op":"add_fixed_dimension","points":[[0,0,0],[1,0,0]],"offset":[0,0.5,0]}
            ]),
        ),
    );
    assert!(made.ok, "{made:?}");
    let ids = made.events[0].changes.created.clone();
    for (index, text) in ["Loose", "Tile"].into_iter().enumerate() {
        if index == 1 {
            let notes=d.execute(Access::OWNER,request(&d,json!([
                {"op":"define_layer","name":"Notes"},{"op":"activate_layer","name":"Notes"},
                {"op":"add_dimension","target":{"id":ids[1]},"binding":{"kind":"span","axis":"x"},"offset":[0,0.25,0]}
            ])));
            assert!(notes.ok, "{notes:?}");
        }
        let placed = d.execute_gesture(request(
            &d,
            json!([{"op":"edit_leader","edit":{
                "kind":"place","anchor":[0,4*index,0],"at":[0.5,4*index,1],"text":text
            }}]),
        ));
        assert!(placed.ok, "{placed:?}");
    }
    let reset = d.execute(
        Access::OWNER,
        request(&d, json!([{"op":"activate_layer","name":"Layer 0"}])),
    );
    assert!(reset.ok);
    (d, ids)
}

fn assert_copy_annotations(before: &[u8], after: &[u8], guide_count: usize) {
    let old: Value = serde_json::from_slice(before).unwrap();
    let reopened = Document::from_fm(after).unwrap();
    assert_eq!(reopened.export_fm(), after);
    let saved: Value = serde_json::from_slice(after).unwrap();
    for key in ["dimensions", "text_labels"] {
        assert_eq!(saved["scene"][key].as_array().unwrap().len(), 2);
        assert_eq!(saved["scene"][key], old["scene"][key]);
    }
    assert_eq!(
        saved["scene"]["guides"].as_array().unwrap().len(),
        guide_count
    );
}

#[test]
fn mixed_copy_annotations_first_undo_restores_welded_face_guides_and_exact_annotation_rows() {
    let (mut d, ids) = annotated_copy_scene();
    let id = &ids[0];
    let target = json!({"id":id});
    let elements = json!([{"kind":"face","index":0}]);
    let original = fold_read(&mut d, &target)["instances"][0]["handle"].clone();
    let batch = |doc: &Document, handle: &Value, positions: &[usize]| {
        let mut steps = vec![];
        for x in positions {
            let alias = format!("panel{x}");
            steps.push(json!({"op":"copy_elements","target":target,"as":alias,"expected":handle,"elements":elements}));
            for index in [0, 2] {
                steps.push(
                    json!({"op":"translate_guide","index":index,"copy":true,"delta":[x,0,0]}),
                );
            }
            steps.push(json!({"op":"edit_objects","targets":[{"ref":alias}],"edit":{"op":"translate","delta":[x,0,0]}}));
        }
        request(doc, json!(steps))
    };
    let before = d.export_fm();
    let mut req = batch(&d, &original, &[1]);
    req.operation_id = Some("c".repeat(32));
    let first = d.execute_copy_gesture_with_annotations(req.clone(), vec![1, 0], vec![1]);
    assert!(first.ok && first.events.len() == 1, "{first:?}");
    let event = &first.events[0];
    assert_eq!(event.source.entry, formo_api::EventEntry::Workbench);
    assert!(event.changes.guides_changed && !event.changes.labels_changed);
    assert!(d.history_copy_rows_with_annotations(event, &[]).is_none());
    let one = d.export_fm();
    assert_copy_annotations(&before, &one, 5);
    let retry = d.execute_copy_gesture_with_annotations(req, vec![0], vec![0]);
    assert!(!retry.ok && retry.events.is_empty());
    assert_eq!(d.export_fm(), one);
    let current = fold_read(&mut d, &target)["instances"][0]["handle"].clone();
    let more = d.execute_gesture(batch(&d, &current, &[2, 3]));
    assert!(more.ok && more.events.len() == 1, "{more:?}");
    let three = d.export_fm();
    assert_copy_annotations(&before, &three, 9);
    let _ = d.confirmed_copy_selection(&more.revision, &first.revision, 3, &[]);
    let replacement =
        d.replace_copy_array(CONFIRMED, &first.revision, 3, batch(&d, &original, &[1, 2]));
    assert!(
        replacement.ok && replacement.events.len() == 1,
        "{replacement:?}"
    );
    assert_eq!(replacement.events[0].origin, formo_api::EventOrigin::Model);
    assert_eq!(replacement.events[0].source, event.source);
    assert!(event.source.plugin_command.is_none());
    let two = d.export_fm();
    assert_copy_annotations(&before, &two, 7);
    for (action, bytes, n) in [
        (Action::Undo, &three, 3),
        (Action::Undo, &one, 1),
        (Action::Undo, &before, 0),
        (Action::Redo, &one, 1),
        (Action::Redo, &three, 3),
        (Action::Redo, &two, 2),
    ] {
        let event = replay_event(&mut d, action, bytes);
        assert!(d
            .history_copy_rows_with_annotations(&event, &ids[..1])
            .is_none());
        let (geometry, guides, dims, labels) =
            d.history_copy_rows_with_annotations(&event, &[]).unwrap();
        assert!(geometry.whole.is_empty());
        assert_eq!(geometry.parts.len(), 1);
        if n == 0 {
            assert_eq!(json!(geometry.parts[id]), elements);
            assert_eq!(guides, [0, 2]);
            assert_eq!(dims, [1, 0]);
            assert_eq!(labels, [1]);
            assert!(d.history_copy_rows(&event, &[]).is_none());
            assert!(d.history_copy_selection(&event, &[]).is_none());
        } else {
            assert!(dims.is_empty() && labels.is_empty());
            let faces: Vec<_> = geometry.parts[id]
                .iter()
                .filter(|e| e.kind == formo_api::ElementKind::Face)
                .map(|e| e.index)
                .collect();
            assert_eq!(faces, (1..=n).collect::<Vec<_>>());
            assert_eq!(guides, (3..3 + 2 * n).collect::<Vec<_>>());
            let legacy = d.history_copy_rows(&event, &[]).unwrap();
            assert_eq!(legacy.0.parts, geometry.parts);
            assert_eq!(legacy.1, guides);
        }
    }
}

#[test]
fn mixed_copy_annotations_dimensioned_component_or_guide_does_not_copy_the_annotation() {
    for component in [true, false] {
        let (mut d, ids) = annotated_copy_scene();
        let before = d.export_fm();
        let (req, dimensions, labels) = if component {
            (copies(&d, &ids[1], &[2.]), vec![1], vec![])
        } else {
            (
                request(
                    &d,
                    json!([{"op":"translate_guide","index":1,"delta":[2,0,0],"copy":true}]),
                ),
                vec![],
                vec![1, 0],
            )
        };
        let made = d.execute_copy_gesture_with_annotations(req, dimensions.clone(), labels.clone());
        assert!(made.ok && made.events.len() == 1, "{made:?}");
        let after = d.export_fm();
        assert_copy_annotations(&before, &after, if component { 3 } else { 4 });
        if component {
            let saved: Value = serde_json::from_slice(&after).unwrap();
            let groups = &saved["scene"]["groups"];
            assert_ne!(groups[1]["uid"], groups[2]["uid"]);
            assert_eq!(groups[1]["proto"], groups[2]["proto"]);
        }
        let undo = replay_event(&mut d, Action::Undo, &before);
        let (rows, g, m, l) = d.history_copy_rows_with_annotations(&undo, &[]).unwrap();
        assert_eq!((m, l), (dimensions, labels));
        assert!(d.history_copy_rows(&undo, &[]).is_none());
        assert!(rows.parts.is_empty());
        if component {
            assert_eq!(rows.whole, ids[1..]);
            assert!(g.is_empty());
        } else {
            assert!(rows.whole.is_empty());
            assert_eq!(g, [1]);
        }
        let redo = replay_event(&mut d, Action::Redo, &after);
        assert!(d.history_copy_rows_with_annotations(&undo, &[]).is_none());
        let (rows, g, m, l) = d.history_copy_rows_with_annotations(&redo, &[]).unwrap();
        assert!(m.is_empty() && l.is_empty());
        assert_eq!(rows.whole, made.events[0].changes.created);
        assert_eq!(g, if component { vec![] } else { vec![3] });
        let opened = Document::from_fm(&after).unwrap();
        assert!(opened
            .history_copy_rows_with_annotations(&redo, &[])
            .is_none());
    }
}

#[test]
fn mixed_copy_annotations_reject_invalid_rows_layers_and_unrelated_commands() {
    let (mut d, ids) = annotated_copy_scene();
    let before = d.export_fm();
    let id = &ids[1];
    let check = |d: &mut Document, req, dims, labels| {
        let status = d.status();
        let original = d.export_fm();
        let failed = d.execute_copy_gesture_with_annotations(req, dims, labels);
        assert!(!failed.ok && failed.events.is_empty(), "{failed:?}");
        assert_eq!(d.status(), status);
        assert_eq!(d.export_fm(), original);
    };
    let valid = copies(&d, id, &[2.]);
    for (dims, labels) in [
        (vec![], vec![]),
        (vec![1, 1], vec![0]),
        (vec![0], vec![0, 0]),
        (vec![2], vec![]),
        (vec![], vec![usize::MAX]),
    ] {
        check(&mut d, valid.clone(), dims, labels);
    }
    let handle = fold_read(&mut d, &json!({"id":id}))["instances"][0]["handle"].clone();
    let copy =
        |index, dx| json!({"op":"translate_guide","index":index,"copy":true,"delta":[dx,0,0]});
    let mut preview = valid.clone();
    preview.action = Action::Preview;
    for req in [
        preview,
        copies(&d, id, &[2., 4.]),
        request(&d, json!([copy(0, 2), copy(3, 2)])),
        request(&d, json!([copy(0, 2), copy(1, 3)])),
        request(
            &d,
            json!([{"op":"edit_topology","target":{"id":id},"expected":handle,
            "scope":{"kind":"definition","expected":1},"edit":{"kind":"copy_within",
            "elements":[{"kind":"face","index":0}],"offsets":[[2,0,0]]}}]),
        ),
        request(
            &d,
            json!([{"op":"translate","target":{"id":id},"delta":[2,0,0]}]),
        ),
        request(
            &d,
            json!([{"op":"edit_leader","edit":{"kind":"text","index":0,"text":"Other"}}]),
        ),
    ] {
        check(&mut d, req, vec![0], vec![1]);
    }
    for state in [
        json!({"op":"set_layer_state","name":"Notes","locked":true}),
        json!({"op":"set_layer_state","name":"Notes","visible":false}),
    ] {
        let changed = d.execute(Access::OWNER, request(&d, json!([state])));
        assert!(changed.ok, "{changed:?}");
        let current = copies(&d, id, &[2.]);
        check(&mut d, current.clone(), vec![1], vec![0]);
        check(&mut d, current, vec![0], vec![1]);
        check(&mut d, valid.clone(), vec![0], vec![0]);
        let undo = replay_event(&mut d, Action::Undo, &before);
        assert!(d.history_copy_rows_with_annotations(&undo, &[]).is_none());
    }
}

#[test]
fn mixed_rotate_copy_annotations_single_guide_or_component_keeps_the_original_labels() {
    for component in [false, true] {
        let (mut d, ids) = annotated_copy_scene();
        let before = d.export_fm();
        let steps = if component {
            json!([
                {"op":"duplicate","target":{"id":ids[1]},"as":"turn"},
                {"op":"edit_objects","targets":[{"ref":"turn"}],
                "edit":{"op":"rotate","axis":[0,0,1],"pivot":[0,0,0],"degrees":90}}
            ])
        } else {
            json!([{"op":"rotate_guide","index":0,"copy":true,
                "axis":[0,0,1],"pivot":[-1,0,0],"degrees":90}])
        };
        let made = d.execute_copy_gesture_with_annotations(request(&d, steps), vec![1], vec![0, 1]);
        assert!(made.ok && made.events.len() == 1, "{made:?}");
        let after = d.export_fm();
        assert_copy_annotations(&before, &after, if component { 3 } else { 4 });
        let file: Value = serde_json::from_slice(&after).unwrap();
        if component {
            let rows = &file["scene"]["groups"];
            assert_eq!(rows[1]["proto"], rows[2]["proto"]);
            assert_ne!(rows[1]["xform"], rows[2]["xform"]);
        } else {
            assert_eq!(file["scene"]["guides"][3]["point"], json!([-1., 1., 2.]));
        }
        let undo = replay_event(&mut d, Action::Undo, &before);
        let (rows, g, m, l) = d.history_copy_rows_with_annotations(&undo, &[]).unwrap();
        assert!(d.history_copy_rows(&undo, &[]).is_none());
        assert_eq!(m, [1]);
        assert_eq!(l, [0, 1]);
        assert!(rows.parts.is_empty());
        if component {
            assert_eq!(rows.whole, ids[1..]);
            assert!(g.is_empty());
        } else {
            assert!(rows.whole.is_empty());
            assert_eq!(g, [0]);
        }
        let redo = replay_event(&mut d, Action::Redo, &after);
        let (rows, g, m, l) = d.history_copy_rows_with_annotations(&redo, &[]).unwrap();
        assert!(m.is_empty() && l.is_empty());
        assert_eq!(rows.whole, made.events[0].changes.created);
        assert_eq!(g, if component { vec![] } else { vec![3] });
    }
}

#[test]
fn mixed_rotate_copy_annotations_radial_array_keeps_paint_links_and_only_restores_marks_on_first_undo(
) {
    let (mut d, ids) = annotated_copy_scene();
    let painted = d.execute(
        Access::OWNER,
        request(
            &d,
            json!([
                {"op":"define_material","name":"Tile","rgb":[90,150,210]},
                {"op":"paint","target":{"id":ids[1]},"material":"Tile"}
            ]),
        ),
    );
    assert!(painted.ok, "{painted:?}");
    let target = json!({"id":ids[0]});
    let handle = fold_read(&mut d, &target)["instances"][0]["handle"].clone();
    let elements = json!([{"kind":"face","index":0}]);
    let batch = |d: &Document, positions: &[i32]| {
        let mut steps = vec![];
        for &pos in positions {
            let a = format!("face{pos}");
            let b = format!("tile{pos}");
            steps.push(json!({"op":"copy_elements","as":a,"target":target,"expected":handle,"elements":elements}));
            steps.push(json!({"op":"duplicate","target":{"id":ids[1]},"as":b}));
            steps.push(json!({"op":"rotate_guide","index":2,"copy":true,
                "axis":[0,0,1],"pivot":[-2,0,0],"degrees":-90*pos}));
            steps.push(json!({"op":"edit_objects","targets":[{"ref":a},{"ref":b}],
                "edit":{"op":"rotate","axis":[0,0,1],"pivot":[-2,0,0],"degrees":-90*pos}}));
        }
        request(d, json!(steps))
    };
    let before = d.export_fm();
    let first = d.execute_copy_gesture_with_annotations(batch(&d, &[1]), vec![1, 0], vec![1]);
    assert!(first.ok && first.events.len() == 1, "{first:?}");
    let event = &first.events[0];
    assert!(event.changes.guides_changed && !event.changes.labels_changed);
    assert!(d.history_copy_rows_with_annotations(event, &[]).is_none());
    let one = d.export_fm();
    let more = d.execute_gesture(batch(&d, &[2, 3]));
    assert!(more.ok && more.events.len() == 1, "{more:?}");
    let three = d.export_fm();
    let _ = d.confirmed_copy_selection(&more.revision, &first.revision, 3, &[]);
    let changed = d.replace_copy_array(CONFIRMED, &first.revision, 3, batch(&d, &[1, 2]));
    assert!(changed.ok && changed.events.len() == 1, "{changed:?}");
    let two = d.export_fm();
    for (action, fm, n) in [
        (Action::Undo, &three, 3),
        (Action::Undo, &one, 1),
        (Action::Undo, &before, 0),
        (Action::Redo, &one, 1),
        (Action::Redo, &three, 3),
        (Action::Redo, &two, 2),
    ] {
        let replay = replay_event(&mut d, action, fm);
        assert_copy_annotations(&before, fm, 3 + n);
        let (pick, g, m, l) = d.history_copy_rows_with_annotations(&replay, &[]).unwrap();
        assert!(d
            .history_copy_rows_with_annotations(&replay, &ids[..1])
            .is_none());
        if n == 0 {
            assert_eq!(pick.whole, ids[1..]);
            assert_eq!(json!(pick.parts[&ids[0]]), elements);
            assert_eq!(g, [2]);
            assert_eq!(m, [1, 0]);
            assert_eq!(l, [1]);
            assert!(d.history_copy_rows(&replay, &[]).is_none());
            continue;
        }
        assert!(m.is_empty() && l.is_empty() && pick.parts.is_empty());
        assert_eq!(g, (3..3 + n).collect::<Vec<_>>());
        let file: Value = serde_json::from_slice(fm).unwrap();
        let groups = file["scene"]["groups"].as_array().unwrap();
        assert_eq!(groups.len(), 2 + 2 * n);
        assert_eq!(pick.whole.len(), 2 * n);
        for row in &groups[2..] {
            assert!(pick.whole.iter().any(|id| row["uid"] == id.as_str()));
        }
        let family: Vec<_> = groups
            .iter()
            .filter(|g| g["proto"] == groups[1]["proto"])
            .collect();
        assert_eq!(family.len(), n + 1);
        assert!(family.iter().all(|g| g["material"]["mat"] == "Tile"));
        assert_eq!(file["scene"]["guides"][3]["point"], json!([0., -2., 2.]));
    }
}

#[test]
fn mixed_rotate_copy_annotations_require_one_axis_pivot_and_angle_on_unlocked_rows() {
    let (mut d, ids) = annotated_copy_scene();
    let duplicate = json!({"op":"duplicate","target":{"id":ids[1]},"as":"tile"});
    let rotate = json!({"op":"edit_objects","targets":[{"ref":"tile"}],
        "edit":{"op":"rotate","axis":[0,0,1],"pivot":[-1,0,0],"degrees":90}});
    let guide = |index| {
        json!({"op":"rotate_guide","index":index,"copy":true,
        "axis":[0,0,1],"pivot":[-1,0,0],"degrees":90})
    };
    let reject = |doc: &mut Document, steps, dims, labels| {
        let before = doc.export_fm();
        let status = doc.status();
        let refused = doc.execute_copy_gesture_with_annotations(request(doc, steps), dims, labels);
        assert!(!refused.ok && refused.events.is_empty(), "{refused:?}");
        assert_eq!(doc.status(), status);
        assert_eq!(doc.export_fm(), before);
    };
    for (field, value) in [
        ("axis", json!([0, 1, 0])),
        ("pivot", json!([-1, 0.5, 0])),
        ("degrees", json!(-90)),
    ] {
        let mut mismatch = guide(1);
        mismatch[field] = value;
        reject(
            &mut d,
            json!([duplicate, mismatch, rotate]),
            vec![0],
            vec![0],
        );
        reject(&mut d, json!([guide(0), mismatch]), vec![0], vec![0]);
    }
    let mut no_pivot = rotate.clone();
    no_pivot["edit"]["pivot"] = Value::Null;
    let mut coordinate = rotate.clone();
    coordinate["edit"]["axis"] = json!("z");
    for steps in [
        json!([duplicate, no_pivot]),
        json!([duplicate, coordinate]),
        json!([guide(0), guide(0)]),
        json!([guide(0), guide(3)]),
        json!([duplicate, guide(1), guide(1), rotate]),
        json!([guide(0),{"op":"translate_guide","index":1,"copy":true,"delta":[1,0,0]}]),
    ] {
        reject(&mut d, steps, vec![1], vec![]);
    }
    let added = d.execute(
        Access::OWNER,
        request(
            &d,
            json!([
                {"op":"activate_layer","name":"Notes"},{"op":"add_guide","point":[0,3,2]},
                {"op":"activate_layer","name":"Layer 0"}
            ]),
        ),
    );
    assert!(added.ok, "{added:?}");
    let before = d.export_fm();
    for state in [
        json!({"op":"set_layer_state","name":"Notes","locked":true}),
        json!({"op":"set_layer_state","name":"Notes","visible":false}),
    ] {
        let locked = d.execute(Access::OWNER, request(&d, json!([state])));
        assert!(locked.ok, "{locked:?}");
        reject(
            &mut d,
            json!([duplicate, guide(3), rotate]),
            vec![0],
            vec![0],
        );
        reject(
            &mut d,
            json!([duplicate, guide(1), rotate]),
            vec![1],
            vec![0],
        );
        reject(&mut d, json!([guide(0)]), vec![0], vec![1]);
        history(&mut d, Action::Undo, &before);
    }
}

#[test]
fn mixed_rotate_copy_annotations_original_revises_angle_and_restores_attached_picks() {
    for component in [false, true] {
        let (mut d, ids) = annotated_copy_scene();
        let before = d.export_fm();
        let mut steps = Vec::new();
        let mut whole = Vec::new();
        if component {
            whole.push(ids[1].clone());
            steps.push(json!({"op":"edit_objects","targets":[{"id":ids[1]}],
                "edit":{"op":"rotate","axis":[0,1,0],"pivot":[-2,0,0],"degrees":90}}));
        }
        steps.push(json!({"op":"rotate_guide","index":2,"copy":false,
            "axis":[0,1,0],"pivot":[-2,0,0],"degrees":90}));
        let check = |doc: &Document, event: &formo_api::Event| {
            let (pick, g, m, l) = doc.rotation_rows_with_annotations(event, &[]).unwrap();
            assert_eq!(pick.whole, whole);
            assert!(pick.parts.is_empty());
            assert_eq!(g, [2]);
            assert_eq!(m, [1, 0]);
            assert_eq!(l, [1]);
            assert!(doc
                .rotation_rows_with_annotations(event, &ids[..1])
                .is_none());
        };
        let first = d.execute_rotation_gesture_with_annotations(
            request(&d, Value::Array(steps)),
            vec![1, 0],
            vec![1],
        );
        assert!(first.ok && first.events.len() == 1, "{first:?}");
        check(&d, &first.events[0]);
        let turn = formo_core::model::ProfileValue::TurnSelection {
            ids: whole.clone(),
            angle: 180.,
        };
        let revised = d.revise_profile(&first.revision, &[], turn);
        assert!(revised.ok && revised.events.len() == 1, "{revised:?}");
        check(&d, &revised.events[0]);
        assert!(d
            .rotation_rows_with_annotations(&first.events[0], &[])
            .is_none());
        let after = d.export_fm();
        assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
        let old: Value = serde_json::from_slice(&before).unwrap();
        let new: Value = serde_json::from_slice(&after).unwrap();
        let (a, b) = (&old["scene"], &new["scene"]);
        assert_eq!(b["guides"][2]["point"], json!([-4., 2., -2.]));
        assert_eq!(b["guides"].as_array().unwrap().len(), 3);
        assert_eq!(b["text_labels"], a["text_labels"]);
        assert_eq!(b["dimensions"][0], a["dimensions"][0]);
        let (span, moved) = (&a["dimensions"][1], &b["dimensions"][1]);
        assert_eq!(moved["anchors"], span["anchors"]);
        assert_eq!(moved["a"] != span["a"], component);
        assert_eq!(moved["b"] != span["b"], component);
        for (action, bytes) in [(Action::Undo, &before), (Action::Redo, &after)] {
            let event = replay_event(&mut d, action, bytes);
            check(&d, &event);
        }
    }
}

#[test]
fn mixed_rotate_copy_annotations_local_correction_requires_the_live_event() {
    let (mut d, ids) = annotated_copy_scene();
    let target = json!({"id":ids[0]});
    let handle = fold_read(&mut d, &target)["instances"][0]["handle"].clone();
    let req = request(&d, json!([{"op":"edit_topology","target":target,"expected":handle,
        "edit":{"kind":"rotate_with_folds","elements":[{"kind":"face","index":0}],
        "pivot":[0,0,0],"axis":[0,0,1],"degrees":45}}]));
    let before = d.export_fm();
    let first = d.execute_rotation_gesture_with_annotations(req, vec![0], vec![1]);
    assert!(first.ok, "{first:?}");
    let revised = d.revise_profile(&first.revision, &[], formo_core::model::ProfileValue::Turn {
        id: ids[0].clone(),
        angle: 180.,
    });
    assert!(revised.ok && revised.events.len() == 1, "{revised:?}");
    let event = &revised.events[0];
    let check = |doc: &Document, event: &formo_api::Event| {
        let (selection, guides, dims, labels) =
            doc.rotation_rows_with_annotations(event, &[]).unwrap();
        assert!(guides.is_empty() && selection.whole.is_empty());
        assert_eq!(selection.parts[&ids[0]].len(), 1);
        assert_eq!(selection.parts[&ids[0]][0].kind, formo_api::ElementKind::Face);
        assert_eq!(selection.parts[&ids[0]][0].index, 0);
        assert_eq!((dims, labels), (vec![0], vec![1]));
    };
    check(&d, event);
    let mut detached = event.clone();
    detached.changes = std::sync::Arc::new((*event.changes).clone());
    assert!(d.rotation_rows_with_annotations(&detached, &[]).is_none());
    assert!(d.rotation_rows_with_annotations(&first.events[0], &[]).is_none());
    let after = d.export_fm();
    for (action, bytes) in [(Action::Undo, &before), (Action::Redo, &after)] {
        let current = replay_event(&mut d, action, bytes);
        check(&d, &current);
        assert!(d.rotation_rows_with_annotations(event, &[]).is_none());
    }
}

#[test]
fn mixed_rotate_copy_annotations_original_rejects_copies_and_unrelated_motion() {
    let (mut d, ids) = annotated_copy_scene();
    let before = d.export_fm();
    let status = d.status();
    let turn = json!({"op":"edit_objects","targets":[{"id":ids[1]}],
        "edit":{"op":"rotate","axis":[0,1,0],"pivot":[-2,0,0],"degrees":90}});
    let guide = |copy, degrees| {
        json!({"op":"rotate_guide","index":2,"copy":copy,
        "axis":[0,1,0],"pivot":[-2,0,0],"degrees":degrees})
    };
    for steps in [
        json!([guide(true, 90)]),
        json!([turn, guide(false, -90)]),
        json!([guide(false, 90), guide(false, 90)]),
        json!([{"op":"duplicate","target":{"id":ids[1]},"as":"tile"},
            {"op":"edit_objects","targets":[{"ref":"tile"}],"edit":turn["edit"]}]),
        json!([{"op":"translate_guide","index":2,"copy":false,"delta":[1,0,0]}]),
        json!([turn,{"op":"edit_leader","edit":{"kind":"text","index":1,"text":"Changed"}}]),
    ] {
        let reply =
            d.execute_rotation_gesture_with_annotations(request(&d, steps), vec![1], vec![0]);
        assert!(!reply.ok && reply.events.is_empty(), "{reply:?}");
        assert_eq!(d.status(), status);
        assert_eq!(d.export_fm(), before);
    }
}
