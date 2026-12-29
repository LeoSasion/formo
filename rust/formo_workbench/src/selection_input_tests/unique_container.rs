// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

// This container has one ordinary loose child and no shared definition.
// Keep a separate shared leaf pair next to one such container.
fn container_and_leaves() -> InputTest {
    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","as":"p","name":"Leaf","size":[1,1]},
        {"op":"make_component","target":{"ref":"p"}},
        {"op":"instance","target":{"ref":"p"},"origin":[2,0,0],"name":"Peer"},
        {"op":"rectangle","origin":[4,0,0],"size":[1,1]}
    ]));
    for _ in 0..3 {
        t.click(4.5, 0.5);
    }
    regroup_shortcut(&mut t, Key::G, false);
    let id = t.app.selected[0].clone();
    let host = t.app.native.as_ref().unwrap();
    let session = t.app.session.as_deref().unwrap();
    let bytes = host
        .save(session, t.app.modeling.revision().unwrap(), None)
        .unwrap();
    let mut file: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let root = file["scene"]["groups"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["uid"] == id)
        .unwrap();
    assert_eq!(root["children"].as_array().unwrap().len(), 1);
    root["component"] = json!(true);
    let opened = host
        .run(Job::Open {
            name: "container.fm".into(),
            bytes: serde_json::to_vec(&file).unwrap(),
        })
        .unwrap();
    t.app.apply_snapshot(opened, Update::Opened, None);
    t.step(vec![]);
    t.view(crate::viewport::CubeFace::Top);
    t.time += 0.8;
    t.app.chinese = false;
    let rows = &t.app.outliner_groups;
    assert!(rows.iter().any(|row| row.id == id && row.component));
    assert!(rows.iter().any(|row| row.parent.as_ref() == Some(&id)));
    t
}

// Two legacy top-level components share an empty definition. Their placed
// children share a second definition. Identical names must stay unchanged.
fn shared_container_pair() -> InputTest {
    legacy_pair(false)
}

fn legacy_pair(two_columns: bool) -> InputTest {
    open_containers(legacy_file(two_columns))
}

fn legacy_file(two_columns: bool) -> serde_json::Value {
    let mut file: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../formo_core/tests/fixtures/qt-scenes.fm"
    ))
    .unwrap();
    let scene = &mut file["scene"];
    scene["protos"]
        .as_array_mut()
        .unwrap()
        .insert(0, json!({"edges":[],"faces":[]}));
    for (root, uid) in scene["groups"].as_array_mut().unwrap().iter_mut().zip([
        "dddddddddddddddddddddddddddddddd",
        "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee",
    ]) {
        root["name"] = json!("Panel");
        root["layer"] = json!("Roof");
        root["children"] = json!([{
            "uid":uid, "component":true, "proto":1, "name":"Panel",
            "xform":[1,0,0,0,0,1,0,0,0,0,1,0,0.,0.,2.,1]
        }]);
    }
    if two_columns {
        // The original Plan hides the first root and the Roof layer. Keep
        // that negative fixture above. Here both children can become roots
        // without changing visibility in either saved view.
        scene["saved_views"][0]["hidden_objects"] = json!([]);
        scene["saved_views"][0]["hidden_layers"] = json!([]);
        let second = scene["protos"][1].clone();
        scene["protos"].as_array_mut().unwrap().push(second);
        for (root, uid) in scene["groups"].as_array_mut().unwrap().iter_mut().zip([
            "11111111111111111111111111111111",
            "22222222222222222222222222222222",
        ]) {
            let children = root["children"].as_array_mut().unwrap();
            children[0]["layer"] = json!("Roof");
            children.push(json!({
                "uid":uid, "component":true, "proto":2, "name":"Shelf", "layer":"Roof",
                "xform":[1,0,0,0,0,1,0,0,0,0,1,0,0.,4.,2.,1]
            }));
        }
    }
    file
}

fn open_containers(file: serde_json::Value) -> InputTest {
    let mut t = InputTest::drawing(json!([]));
    let host = t.app.native.as_ref().unwrap();
    host.close(t.app.session.as_deref().unwrap());
    let snapshot = host
        .run(Job::Open {
            name: "shared-containers.fm".into(),
            bytes: serde_json::to_vec(&file).unwrap(),
        })
        .unwrap();
    t.app.apply_snapshot(snapshot, Update::Opened, None);
    t.app.chinese = false;
    t.step(vec![]);
    t.view(crate::viewport::CubeFace::Top);
    t
}

#[test]
fn unique_container_single_root_forks_both_definitions_and_restores_only_the_root() {
    for (index, x) in [(0usize, 2.), (1, 8.)] {
        let mut t = shared_container_pair();
        let before = t.saved_scene();
        let id = before["groups"][index]["uid"].as_str().unwrap().to_owned();
        let at = [x, 1.5, 2.];
        t.pointer(at, Modifiers::NONE);
        let check_pick = |t: &InputTest| {
            assert_eq!(t.app.selected, std::slice::from_ref(&id));
            assert!(t.app.edit_path.is_empty() && !t.app.local_selection());
            // Even after detaching, lifting this Layer 0 leaf would make
            // geometry visible in Plan where the Roof parent is hidden.
            assert!(!t.app.enabled(Action::Explode, &t.ctx));
        };
        check_pick(&t);
        assert!(t.app.enabled(Action::MakeUnique, &t.ctx));
        if index == 0 {
            t.context_item(at, "Make Unique");
        } else {
            component_from_edit_menu(&mut t, "Make Unique");
        }
        check_pick(&t);
        let after = t.saved_scene();
        let mut original = before["groups"].clone();
        let rows = &after["groups"];
        assert_ne!(rows[0]["proto"], rows[1]["proto"]);
        assert_ne!(
            rows[0]["children"][0]["proto"],
            rows[1]["children"][0]["proto"]
        );
        for i in 0usize..2 {
            // Compare content by definition, since file indices can change.
            for child in [false, true] {
                let (a, b) = if child {
                    (&mut original[i]["children"][0], &rows[i]["children"][0])
                } else {
                    (&mut original[i], &rows[i])
                };
                let old = a["proto"].as_u64().unwrap() as usize;
                let new = b["proto"].as_u64().unwrap() as usize;
                assert_eq!(before["protos"][old], after["protos"][new]);
                a["proto"] = b["proto"].clone();
            }
        }
        assert_eq!(original, *rows);
        for (key, expected) in [(Key::Z, &before), (Key::Y, &after)] {
            t.app.run(&t.ctx, Action::SelectNone);
            assert!(t.app.selected.is_empty());
            regroup_shortcut(&mut t, key, false);
            assert_eq!(&t.saved_scene(), expected);
            check_pick(&t);
            assert_eq!(t.app.enabled(Action::MakeUnique, &t.ctx), key == Key::Z);
        }
        t.reopen();
        assert_eq!(t.saved_scene(), after);
    }
}

#[test]
fn unique_container_explode_private_root_by_shortcut_or_menu_and_reselect_children() {
    for (index, x) in [(0usize, 2.), (1, 8.)] {
        let mut t = legacy_pair(true);
        let at = [x, 1.5, 2.];
        t.pointer(at, Modifiers::NONE);
        let root = t.app.selected[0].clone();
        let shared = t.saved_scene();
        assert_eq!(t.app.enabled(Action::Explode, &t.ctx), index != 0);
        if index == 0 {
            // The first placement still holds both child definitions.
            regroup_shortcut(&mut t, Key::G, true);
            assert_eq!(t.saved_scene(), shared);
            assert_eq!(t.app.selected, [root.clone()]);
            assert!(!t.app.can_undo);
        }
        assert!(t.app.enabled(Action::MakeUnique, &t.ctx));
        t.app.run(&t.ctx, Action::MakeUnique);
        t.step(vec![]);
        let private = t.saved_scene();
        assert_ne!(private, shared);
        assert_eq!(private["groups"][index]["uid"], root);
        let children: Vec<_> = private["groups"][index]["children"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["uid"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(children.len(), 2);
        let edges = t.edges();
        assert!(t.app.enabled(Action::Explode, &t.ctx));
        if index == 0 {
            regroup_shortcut(&mut t, Key::G, true);
        } else {
            t.context_item(at, "Explode Component");
        }
        let released = t.saved_scene();
        let check_release = |t: &InputTest| {
            assert_eq!(t.app.selected, children);
            assert!(t.app.edit_path.is_empty() && !t.app.local_selection());
            assert!(!t.app.enabled(Action::Explode, &t.ctx));
            assert_eq!(t.app.objects.len(), 3);
            let tree = &t.app.outliner_groups;
            assert!(!tree.iter().any(|row| row.id == root));
            for id in &children {
                assert!(tree.iter().any(|row| {
                    row.id == *id && row.parent.is_none() && row.component && row.layer == "Roof"
                }));
            }
            let actual = t.edges();
            assert_eq!(actual.len(), edges.len());
            assert!(edges.iter().all(|segment| actual.contains(segment)));
        };
        check_release(&t);
        t.app.run(&t.ctx, Action::SelectNone);
        regroup_shortcut(&mut t, Key::Z, false);
        assert_eq!(t.saved_scene(), private);
        assert_eq!(t.app.selected, [root.clone()]);
        assert!(t.app.enabled(Action::Explode, &t.ctx));
        t.app.run(&t.ctx, Action::SelectNone);
        regroup_shortcut(&mut t, Key::Y, false);
        assert_eq!(t.saved_scene(), released);
        check_release(&t);
        t.reopen();
        assert_eq!(t.saved_scene(), released);
        t.view(crate::viewport::CubeFace::Top);
        for (id, y) in children.iter().zip([1.5, 5.5]) {
            t.pointer([x, y, 2.], Modifiers::NONE);
            assert_eq!(t.app.selected, std::slice::from_ref(id));
        }
    }
}

#[test]
fn unique_container_shared_copy_explode_and_move_only_lifted_instances() {
    for menu in [false, true] {
        let mut t = legacy_pair(true);
        let at = [8., 1.5, 2.];
        t.pointer(at, Modifiers::NONE);
        let before = t.saved_scene();
        let owner = &before["groups"][0];
        let copy = &before["groups"][1];
        let root = copy["uid"].as_str().unwrap().to_owned();
        let children: Vec<_> = copy["children"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["uid"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(children.len(), 2);
        let shell_selected = |t: &InputTest| {
            assert_eq!(t.app.selected, [root.clone()]);
            assert!(t.app.enabled(Action::MakeUnique, &t.ctx));
            assert!(t.app.enabled(Action::Explode, &t.ctx));
        };
        shell_selected(&t);
        if menu {
            t.context_item(at, "Explode Component");
        } else {
            regroup_shortcut(&mut t, Key::G, true);
        }
        let released = t.saved_scene();
        let check = |t: &InputTest, x: f64| {
            let scene = t.saved_scene();
            let groups = scene["groups"].as_array().unwrap();
            assert_eq!(groups.len(), 3);
            assert!(!groups.iter().any(|g| g["uid"] == root));
            assert_eq!(&groups[0], owner);
            assert_eq!(scene["protos"], before["protos"]);
            let rows = &t.app.outliner_groups;
            for (i, id) in children.iter().enumerate() {
                // Names repeat. Match by occurrence UID, then compare the
                // definition with the corresponding still-nested leaf.
                let original = &owner["children"][i];
                let peer = rows.iter().find(|r| original["uid"] == r.id).unwrap();
                let leaf = rows.iter().find(|r| &r.id == id).unwrap();
                assert!(peer.component && peer.definition.is_some());
                assert!(leaf.component && leaf.parent.is_none());
                assert_eq!(leaf.definition, peer.definition);
                let mut expected = copy["children"][i].clone();
                expected["xform"][12] = json!(x);
                assert_eq!(groups.iter().find(|g| g["uid"] == *id), Some(&expected));
            }
        };
        for pass in 0..2 {
            check(&t, 6.);
            assert_eq!(t.app.selected, children);
            assert!(!t.app.local_selection() && t.app.edit_path.is_empty());
            assert_eq!(t.saved_scene(), released);
            if pass == 0 {
                t.app.run(&t.ctx, Action::SelectNone);
                regroup_shortcut(&mut t, Key::Z, false);
                assert_eq!(t.saved_scene(), before);
                assert!(!t.app.can_undo);
                shell_selected(&t);
                t.app.run(&t.ctx, Action::SelectNone);
                regroup_shortcut(&mut t, Key::Y, false);
            }
        }
        t.key(Key::M);
        if matches!(t.app.gesture, Gesture::Idle) {
            t.pointer([7., 0.75, 2.], Modifiers::NONE);
        }
        t.enter("125mm,0,0");
        check(&t, 6.125);
        let moved = t.saved_scene();
        regroup_shortcut(&mut t, Key::Z, false);
        assert_eq!(t.saved_scene(), released);
        regroup_shortcut(&mut t, Key::Y, false);
        assert_eq!(t.saved_scene(), moved);
        t.reopen();
        check(&t, 6.125);
        t.view(crate::viewport::CubeFace::Top);
        for (id, y) in children.iter().zip([1.5, 5.5]) {
            t.pointer([8.125, y, 2.], Modifiers::NONE);
            assert_eq!(t.app.selected, std::slice::from_ref(id));
        }
    }
}

#[test]
fn unique_container_shared_copy_requires_a_single_pick_and_an_editable_owner() {
    let (mut t, owner) = container_with_loose(true, false);
    let at = [8., 1.5, 2.];
    let reject = |t: &mut InputTest| {
        let before = t.saved_scene();
        let revision = t.app.modeling.revision().unwrap().to_owned();
        let ids = t.app.selected.clone();
        assert!(!t.app.enabled(Action::Explode, &t.ctx));
        regroup_shortcut(t, Key::G, true);
        assert_eq!(t.app.selected, ids);
        assert_eq!(t.saved_scene(), before);
        assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    };
    t.pointer(at, Modifiers::NONE);
    assert!(t.app.enabled(Action::Explode, &t.ctx));
    t.pointer([5., 1.5, 2.], Modifiers::CTRL);
    assert_eq!(t.app.selected.len(), 2);
    reject(&mut t);
    reject_container_group(&mut t);
    t.app.run(&t.ctx, Action::SelectNone);
    t.app
        .edit(&t.ctx, json!({"op":"object_lock","ids":[owner]}));
    t.step(vec![]);
    assert!(t.app.objects.iter().any(|o| o.id == owner && o.locked));
    t.time += 0.8;
    t.pointer(at, Modifiers::NONE);
    assert_eq!(t.app.selected.len(), 1);
    assert!(!t.app.enabled(Action::MakeUnique, &t.ctx));
    reject(&mut t);
    regroup_shortcut(&mut t, Key::Z, false);
    t.time += 0.8;
    t.pointer(at, Modifiers::NONE);
    assert!(t.app.enabled(Action::Explode, &t.ctx));
    assert!(t.app.enabled(Action::MakeUnique, &t.ctx));
}

#[test]
fn unique_container_explode_rejects_a_second_root_without_losing_selection() {
    let mut t = legacy_pair(true);
    t.pointer([2., 1.5, 2.], Modifiers::NONE);
    t.app.run(&t.ctx, Action::MakeUnique);
    t.step(vec![]);
    assert!(t.app.enabled(Action::Explode, &t.ctx));
    t.pointer([8., 1.5, 2.], Modifiers::CTRL);
    let ids = t.app.selected.clone();
    assert_eq!(ids.len(), 2);
    let before = t.saved_scene();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    assert!(!t.app.enabled(Action::Explode, &t.ctx));
    regroup_shortcut(&mut t, Key::G, true);
    assert_eq!(t.app.selected, ids);
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn unique_container_explode_refuses_to_drop_a_private_roots_own_face() {
    let mut file = legacy_file(true);
    let scene = &mut file["scene"];
    scene["groups"].as_array_mut().unwrap().truncate(1);
    // Same geometry, distinct definitions. The root's face sits below its
    // first child's face, so lifting only the two children would lose it.
    scene["protos"][0] = scene["protos"][1].clone();
    let mut t = open_containers(file);
    t.pointer([2., 1.5, 2.], Modifiers::NONE);
    let before = t.saved_scene();
    let ids = t.app.selected.clone();
    assert_eq!(ids.len(), 1);
    assert!(!t.app.enabled(Action::Explode, &t.ctx));
    regroup_shortcut(&mut t, Key::G, true);
    assert!(!t.app.can_undo);
    assert_eq!(t.app.selected, ids);
    assert_eq!(t.saved_scene(), before);
}

fn container_with_loose(two_columns: bool, detach: bool) -> (InputTest, String) {
    let mut t = legacy_pair(two_columns);
    t.app.edit(
        &t.ctx,
        json!({"op":"rectangle","start":[4.5,1,2],"end":[5.5,2,2],"normal":[0,0,1]}),
    );
    t.step(vec![]);
    t.pointer([2., 1.5, 2.], Modifiers::NONE);
    let root = t.app.selected[0].clone();
    if detach {
        assert!(t.app.enabled(Action::MakeUnique, &t.ctx));
        t.app.run(&t.ctx, Action::MakeUnique);
        t.step(vec![]);
        assert_eq!(t.app.selected, std::slice::from_ref(&root));
        assert_eq!(t.app.enabled(Action::Explode, &t.ctx), two_columns);
    }
    t.time += 0.8;
    (t, root)
}

#[test]
fn unique_container_group_whole_edge_and_face_release_only_the_outer_group() {
    for (x, clicks) in [(5., 2), (4.5, 1), (5., 1)] {
        let (mut t, root) = container_with_loose(true, true);
        let before = t.saved_scene();
        let original = before["groups"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["uid"] == root)
            .unwrap();
        let check_shell = |t: &InputTest, parent: Option<&String>| {
            let rows = &t.app.outliner_groups;
            let shell = rows.iter().find(|r| r.id == root).unwrap();
            assert!(shell.component && shell.layer == "Roof");
            assert_eq!(shell.parent.as_ref(), parent);
            let inner: Vec<_> = rows
                .iter()
                .filter(|r| r.parent.as_ref() == Some(&root))
                .collect();
            assert_eq!(inner.len(), 2);
            for (i, leaf) in inner.iter().enumerate() {
                assert!(leaf.component && leaf.layer == "Roof");
                assert_eq!(original["children"][i]["uid"], leaf.id);
            }
        };
        let at = [x, 1.5, 2.];
        for _ in 0..clicks {
            t.pointer(at, Modifiers::NONE);
        }
        let loose = t.app.selected[0].clone();
        let counts = t.app.part_selection.as_ref().unwrap().counts();
        assert_eq!(
            counts,
            match (clicks, x == 5.) {
                (2, _) => [0, 4, 1],
                (_, true) => [0, 0, 1],
                _ => [0, 1, 0],
            }
        );
        t.pointer([2., 1.5, 2.], Modifiers::CTRL);
        assert_eq!(t.app.selected.len(), 2);
        assert!(t.app.enabled(Action::MakeGroup, &t.ctx));
        if clicks == 1 && x == 5. {
            t.context_item(at, "Make Group");
        } else {
            regroup_shortcut(&mut t, Key::G, false);
        }
        let grouped = t.saved_scene();
        assert_ne!(grouped, before);
        assert_eq!(t.app.selected.len(), 1);
        let wrapper = t.app.selected[0].clone();
        check_shell(&t, Some(&wrapper));
        assert!(t.app.enabled(Action::Explode, &t.ctx));
        assert_eq!(
            t.app.objects.iter().any(|row| row.id == loose),
            clicks == 1,
            "a partial pick leaves the original loose geometry outside"
        );

        regroup_shortcut(&mut t, Key::Z, false);
        assert_eq!(t.saved_scene(), before);
        assert_eq!(t.app.selected.len(), 2);
        assert!(t.app.selected.contains(&root) && t.app.selected.contains(&loose));
        if clicks == 1 {
            assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), counts);
        }
        regroup_shortcut(&mut t, Key::Y, false);
        assert_eq!(t.saved_scene(), grouped);
        assert_eq!(t.app.selected, [wrapper.clone()]);
        t.reopen();
        assert_eq!(t.saved_scene(), grouped);
        check_shell(&t, Some(&wrapper));
        t.view(crate::viewport::CubeFace::Top);
        t.time += 0.8;
        t.pointer([2., 1.5, 2.], Modifiers::NONE);
        assert_eq!(t.app.selected, [wrapper.clone()]);
        regroup_shortcut(&mut t, Key::G, true);
        let released = t.saved_scene();
        check_shell(&t, None);
        assert!(t.app.selected.contains(&root));
        assert!(!t.app.outliner_groups.iter().any(|row| row.id == wrapper));
        regroup_shortcut(&mut t, Key::Z, false);
        assert_eq!(t.saved_scene(), grouped);
        assert_eq!(t.app.selected, [wrapper]);
        regroup_shortcut(&mut t, Key::Y, false);
        assert_eq!(t.saved_scene(), released);
        t.reopen();
        assert_eq!(t.saved_scene(), released);
        check_shell(&t, None);
        t.view(crate::viewport::CubeFace::Top);
        t.time += 0.8;
        t.pointer([2., 5.5, 2.], Modifiers::NONE);
        assert_eq!(t.app.selected, [root]);
        assert!(t.app.enabled(Action::Explode, &t.ctx));
    }
}

// Compare a direct M preview with the same input after a grouping round trip.
// A rebuilt face or edge grip must not silently start at its first vertex.
fn check_group_pick(mut select: impl FnMut() -> InputTest, at: [f32; 3]) {
    let mut direct = None;
    for undo in [false, true] {
        let mut t = select();
        let before = t.saved_scene();
        let picked = t.app.part_selection.clone().unwrap();
        let ids = picked.ids();
        assert_eq!(ids.len(), 2);
        assert!(picked.partial() && picked.matches(&t.app.selected));
        let hit = picked.grip.anchor.position;
        assert!(
            glam::DVec3::from(hit).distance(glam::Vec3::from(at).as_dvec3()) < 0.00005,
            "initial hit {hit:?}"
        );
        if undo {
            assert!(t.app.enabled(Action::MakeGroup, &t.ctx));
            regroup_shortcut(&mut t, Key::G, false);
            let grouped = t.saved_scene();
            assert_ne!(grouped, before);
            let wrapper = t.app.selected.clone();
            assert_eq!(wrapper.len(), 1);
            for cycle in 0..2 {
                t.app.run(&t.ctx, Action::SelectNone);
                regroup_shortcut(&mut t, Key::Z, false);
                assert_eq!(t.saved_scene(), before);
                assert_eq!(t.app.selected, ids, "restore the primary row and order");
                let restored = t.app.part_selection.as_ref().unwrap();
                assert_eq!(restored.split_owners(), picked.split_owners());
                for (old, new) in picked.parts().zip(restored.parts()) {
                    if !old.closed() {
                        assert_eq!(new.grip.anchor.position, old.grip.anchor.position);
                    }
                }
                if cycle == 0 {
                    regroup_shortcut(&mut t, Key::Y, false);
                    assert_eq!(t.saved_scene(), grouped);
                    assert_eq!(t.app.selected, wrapper);
                    assert!(!t.app.local_selection());
                }
            }
        }
        t.key(Key::M);
        let Gesture::MoveLinked { grip, .. } = &t.app.gesture else {
            panic!("M did not use the restored loose selection")
        };
        assert_eq!(t.app.part_selection.as_ref().unwrap().id, ids[0]);
        assert_eq!(grip.anchor.position, hit);
        assert!(!grip.segments.is_empty());
        let [x, y, z] = at;
        t.hover([x + 0.25, y, z]);
        let delta = glam::DVec3::from(t.app.value_point.unwrap().position) - glam::DVec3::from(hit);
        assert!(delta.length() > 0.1, "no move preview: {delta:?}");
        if let Some(expected) = direct {
            assert!(
                delta.distance(expected) < 0.00005,
                "preview changed: {delta:?}"
            );
        }
        direct = Some(delta);
        assert_eq!(t.saved_scene(), before);
    }
}

#[test]
fn unique_container_group_anchor_edge_midpoint_and_face_center_survive_undo_for_m() {
    for at in [[4.5, 1.5, 2.], [5., 1.5, 2.]] {
        check_group_pick(
            || {
                let (mut t, _) = container_with_loose(true, true);
                if at[0] == 4.5 {
                    t.pointer(at, Modifiers::CTRL);
                } else {
                    t.pointer(at, Modifiers::NONE);
                    t.pointer([2., 1.5, 2.], Modifiers::CTRL);
                }
                t
            },
            at,
        );
    }
}

#[test]
fn unique_container_group_anchor_two_loose_rows_keep_last_hit_in_either_order() {
    let edge = [0., 0.5, 0.];
    let face = [2.5, 0.5, 0.];
    for (a, b) in [(edge, face), (face, edge)] {
        check_group_pick(
            || {
                let mut t = InputTest::drawing(json!([
                    {"op":"rectangle","size":[1,1]},
                    {"op":"rectangle","origin":[2,0,0],"size":[1,1]}
                ]));
                t.pointer(a, Modifiers::NONE);
                t.pointer(b, Modifiers::CTRL);
                assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [0, 1, 1]);
                t
            },
            b,
        );
    }
}

fn reject_container_group(t: &mut InputTest) {
    let selected = t.app.selected.clone();
    let parts = t.app.part_selection.as_ref().map(|p| p.split_owners());
    let revision = t.app.modeling.revision().unwrap().to_owned();
    let before = t.saved_scene();
    let history = (t.app.can_undo, t.app.can_redo, t.app.dirty);
    t.app.command_notice = None;
    assert!(!t.app.enabled(Action::MakeGroup, &t.ctx));
    regroup_shortcut(t, Key::G, false);
    let hint = t.app.command_notice.take().unwrap().1;
    assert!(
        hint.contains(if t.app.chinese { "组件" } else { "component" }),
        "{hint}"
    );
    assert!(!t.app.busy && t.app.dialog.is_none());
    assert_eq!(t.app.selected, selected);
    assert_eq!(
        t.app.part_selection.as_ref().map(|p| p.split_owners()),
        parts
    );
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    assert_eq!((t.app.can_undo, t.app.can_redo, t.app.dirty), history);
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn unique_container_group_rejects_shared_scene_bound_and_multiple_containers() {
    for (eligible, detach) in [(true, false), (false, true), (true, true)] {
        let (mut t, _) = container_with_loose(eligible, detach);
        reject_container_group(&mut t);
        t.pointer([5., 1.5, 2.], Modifiers::CTRL);
        assert_eq!(t.app.selected.len(), 2);
        t.app.chinese = true;
        if eligible && detach {
            assert!(t.app.enabled(Action::MakeGroup, &t.ctx));
            t.pointer([8., 1.5, 2.], Modifiers::CTRL);
            assert_eq!(t.app.selected.len(), 3);
        }
        reject_container_group(&mut t);
    }
}

#[test]
fn unique_container_group_rejects_attached_vertex_and_closed_companions() {
    let (mut t, _) = container_with_loose(true, true);
    t.pointer([5., 1.5, 2.], Modifiers::CTRL);
    assert!(t.app.enabled(Action::MakeGroup, &t.ctx));
    t.pointer([4.5, 1., 2.], Modifiers::CTRL);
    assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [1, 0, 1]);
    reject_container_group(&mut t);
    t.time += 0.8;
    for _ in 0..2 {
        t.pointer([5., 1.5, 2.], Modifiers::NONE);
    }
    // Ordinary grouping is unchanged. This new closed object cannot stand
    // in for the loose rectangle when a private component is added.
    regroup_shortcut(&mut t, Key::G, false);
    assert!(t.app.enabled(Action::Explode, &t.ctx));
    t.pointer([2., 1.5, 2.], Modifiers::CTRL);
    assert_eq!(t.app.selected.len(), 2);
    reject_container_group(&mut t);
}

#[test]
fn unique_container_group_does_not_ignore_a_guide_or_regroup_inside_the_wrapper() {
    let (mut t, root) = container_with_loose(true, true);
    t.app
        .edit(&t.ctx, json!({"op":"guide_point","point":[5.,3.,2.]}));
    t.step(vec![]);
    t.pointer([2., 1.5, 2.], Modifiers::NONE);
    t.pointer([5., 1.5, 2.], Modifiers::CTRL);
    assert!(t.app.enabled(Action::MakeGroup, &t.ctx));
    t.pointer([5., 3., 2.], Modifiers::CTRL);
    assert_eq!(t.app.selected_guides.len(), 1);
    reject_container_group(&mut t);
    assert_eq!(t.app.selected_guides.len(), 1);

    t.time += 0.8;
    t.pointer([5., 1.5, 2.], Modifiers::NONE);
    t.pointer([5., 1.5, 2.], Modifiers::NONE);
    t.pointer([2., 1.5, 2.], Modifiers::CTRL);
    assert!(t.app.selected_guides.is_empty());
    regroup_shortcut(&mut t, Key::G, false);
    assert!(t.app.enabled(Action::EnterGroup, &t.ctx));
    regroup_shortcut(&mut t, Key::Enter, false);
    assert_eq!(t.app.edit_path.len(), 1);
    t.time += 0.8;
    t.pointer([2., 1.5, 2.], Modifiers::NONE);
    t.pointer([5., 1.5, 2.], Modifiers::CTRL);
    assert!(t.app.selected.contains(&root) && t.app.selected.len() == 2);
    reject_container_group(&mut t);
    assert_eq!(t.app.edit_path.len(), 1);
}

#[test]
fn unique_container_two_eligible_roots_are_not_a_single_detach() {
    let mut t = shared_container_pair();
    let before = t.saved_scene();
    t.pointer([2., 1.5, 2.], Modifiers::NONE);
    assert!(t.app.enabled(Action::MakeUnique, &t.ctx));
    t.pointer([8., 1.5, 2.], Modifiers::CTRL);
    let ids = t.app.selected.clone();
    assert_eq!(ids.len(), 2);
    assert!(!t.app.enabled(Action::MakeUnique, &t.ctx));
    t.app.run(&t.ctx, Action::MakeUnique);
    assert!(!t.app.busy && !t.app.can_undo);
    assert_eq!(t.app.selected, ids);
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn unique_container_loose_face_companion_is_not_filtered_out() {
    let mut t = shared_container_pair();
    t.app.edit(
        &t.ctx,
        json!({"op":"rectangle","start":[4.5,1,2],"end":[5.5,2,2],"normal":[0,0,1]}),
    );
    t.step(vec![]);
    let before = t.saved_scene();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    t.pointer([2., 1.5, 2.], Modifiers::NONE);
    assert!(t.app.enabled(Action::MakeUnique, &t.ctx));
    t.pointer([5., 1.5, 2.], Modifiers::CTRL);
    let ids = t.app.selected.clone();
    assert_eq!(ids.len(), 2);
    assert_eq!(t.app.component_targets().len(), 1);
    assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [0, 0, 1]);
    assert!(!t.app.enabled(Action::MakeUnique, &t.ctx));
    t.app.run(&t.ctx, Action::MakeUnique);
    assert!(!t.app.busy);
    assert_eq!(t.app.selected, ids);
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn mixed_many_container_single_component_blocks_explode_shortcut_and_context() {
    let mut t = container_and_leaves();
    t.click(4.5, 0.5);
    let ids = t.app.selected.clone();
    assert_eq!(ids.len(), 1);
    let rows = &t.app.outliner_groups;
    assert!(rows.iter().any(|r| r.id == ids[0] && r.component));
    assert!(rows.iter().any(|r| r.parent.as_ref() == Some(&ids[0])));
    let before = t.saved_scene();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    let history = (t.app.dirty, t.app.can_undo, t.app.can_redo);
    let unchanged = |t: &InputTest| {
        assert!(!t.app.busy && t.app.edit_path.is_empty());
        assert_eq!(t.app.selected, ids);
        assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
        assert_eq!((t.app.dirty, t.app.can_undo, t.app.can_redo), history);
        assert_eq!(t.saved_scene(), before);
    };
    assert!(!t.app.enabled(Action::Explode, &t.ctx));
    regroup_shortcut(&mut t, Key::G, true);
    unchanged(&t);
    let hint = t.app.command_notice.take().unwrap().1;
    assert!(hint.to_lowercase().contains("component"), "{hint}");

    let pos = t.app.viewport.replay_position([4.5, 0.5, 0.]).unwrap();
    let pointer = |pos, button, pressed| Input::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    };
    t.step(vec![Input::PointerMoved(pos)]);
    t.step(vec![
        pointer(pos, PointerButton::Secondary, true),
        pointer(pos, PointerButton::Secondary, false),
    ]);
    t.step(vec![]);
    t.step(vec![]);
    let (item, message) = t.ctx.data(|d| {
        assert!(
            d.get_temp::<egui::Pos2>(egui::Id::new("qa-context-explode"))
                .is_none()
        );
        d.get_temp::<(egui::Pos2, String)>(egui::Id::new("qa-explode-disabled"))
            .expect("the popup must explain why the component cannot be exploded")
    });
    assert_eq!(message, hint);
    unchanged(&t);
    t.step(vec![Input::PointerMoved(item)]);
    for pressed in [true, false] {
        t.step(vec![pointer(item, PointerButton::Primary, pressed)]);
    }
    t.step(vec![]);
    unchanged(&t);
}

#[test]
fn unique_container_never_forks_only_the_leaf_in_a_mixed_pick() {
    let mut t = container_and_leaves();
    let before = t.saved_scene();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    for (first, second) in [(4.5, None), (4.5, Some(2.5)), (2.5, Some(4.5))] {
        t.time += 0.8;
        t.click(first, 0.5);
        if let Some(x) = second {
            t.modified(x, 0.5, Modifiers::CTRL);
        }
        let ids = t.app.selected.clone();
        assert_eq!(ids.len(), 1 + usize::from(second.is_some()));
        assert_eq!(t.app.component_targets().len(), ids.len());
        assert!(!t.app.enabled(Action::MakeUnique, &t.ctx));
        t.app.run(&t.ctx, Action::MakeUnique);
        assert!(!t.app.busy);
        assert_eq!(t.app.selected, ids);
        assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
        assert_eq!(t.saved_scene(), before);
    }
    t.time += 0.8;
    t.click(2.5, 0.5);
    assert!(t.app.enabled(Action::MakeUnique, &t.ctx));
    t.app.run(&t.ctx, Action::MakeUnique);
    t.step(vec![]);
    assert_ne!(t.saved_scene(), before);
    regroup_shortcut(&mut t, Key::Z, false);
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn unique_container_menu_tree_and_search_explain_the_same_block() {
    let mut t = container_and_leaves();
    t.click(4.5, 0.5);
    let root = t.app.selected[0].clone();
    t.modified(2.5, 0.5, Modifiers::CTRL);
    let ids = t.app.selected.clone();
    let before = t.saved_scene();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    let take_hint = |t: &InputTest| {
        let key = egui::Id::new("qa-unique-disabled");
        t.ctx.data_mut(|d| {
            let (_, text) = d.get_temp::<(egui::Pos2, String)>(key).unwrap();
            d.remove::<(egui::Pos2, String)>(key);
            text
        })
    };
    let secondary = |pos, pressed| Input::PointerButton {
        pos,
        pressed,
        button: PointerButton::Secondary,
        modifiers: Modifiers::NONE,
    };
    // Right-clicking the eligible leaf must keep the ineligible parent in the pick.
    let pos = t.app.viewport.replay_position([2.5, 0.5, 0.]).unwrap();
    t.step(vec![Input::PointerMoved(pos)]);
    t.step(vec![secondary(pos, true), secondary(pos, false)]);
    t.step(vec![]);
    t.step(vec![]);
    let hint = take_hint(&t);
    assert!(hint.contains("with children"), "{hint}");
    assert_eq!(t.app.selected, ids);
    assert!(!t.app.enabled(Action::MakeUnique, &t.ctx));
    egui::Popup::close_all(&t.ctx);

    displayed_tree_objects(&mut t);
    let row = egui::Id::new(format!("qa-tree-row-{root}"));
    let pos = t.ctx.data(|d| d.get_temp(row)).unwrap();
    tree_frame(&mut t, vec![Input::PointerMoved(pos)], Modifiers::NONE);
    for pressed in [true, false] {
        tree_frame(&mut t, vec![secondary(pos, pressed)], Modifiers::NONE);
    }
    tree_frame(&mut t, vec![], Modifiers::NONE);
    assert_eq!(take_hint(&t), hint);
    assert_eq!(t.app.selected, ids);
    egui::Popup::close_all(&t.ctx);

    t.app.chinese = true;
    t.app.run(&t.ctx, Action::Search);
    for events in [
        vec![],
        vec![Input::Text("Make Unique".into())],
        vec![Input::Key {
            key: Key::Enter,
            physical_key: Some(Key::Enter),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    ] {
        t.time += 0.06;
        let _ = t.ctx.run(
            egui::RawInput {
                events,
                time: Some(t.time),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(920., 650.),
                )),
                ..Default::default()
            },
            |ctx| t.app.search_commands(ctx),
        );
    }
    assert!(take_hint(&t).contains("子件"));
    assert!(t.app.tools_open && !t.app.busy);
    assert_eq!(t.app.selected, ids);
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn unique_container_shared_copy_external_leaves_never_enable_private_wrapping() {
    let mut file = legacy_file(true);
    let groups = file["scene"]["groups"].as_array_mut().unwrap();
    let mut third = groups[1].clone();
    third["uid"] = json!("ffffffffffffffffffffffffffffffff");
    third["children"][0]["uid"] = json!("33333333333333333333333333333333");
    third["children"][1]["uid"] = json!("44444444444444444444444444444444");
    third["xform"][12] = json!(12.);
    groups.push(third);
    let mut t = open_containers(file);
    t.app.edit(
        &t.ctx,
        json!({"op":"rectangle","start":[4.5,1,2],"end":[5.5,2,2],"normal":[0,0,1]}),
    );
    t.step(vec![]);
    t.pointer([14., 1.5, 2.], Modifiers::NONE);
    assert!(t.app.enabled(Action::MakeUnique, &t.ctx));
    assert!(t.app.enabled(Action::Explode, &t.ctx));
    regroup_shortcut(&mut t, Key::G, true);
    assert_eq!(t.app.selected.len(), 2);
    let first_release = t.saved_scene();

    for reopened in [false, true] {
        if reopened {
            t.reopen();
            assert_eq!(t.saved_scene(), first_release);
            t.view(crate::viewport::CubeFace::Top);
        }
        // Each column still shares a definition with the two lifted leaves.
        // Only release is available on the second placement now.
        t.time += 0.8;
        t.pointer([8., 1.5, 2.], Modifiers::NONE);
        assert!(!t.app.enabled(Action::MakeUnique, &t.ctx));
        assert!(t.app.enabled(Action::Explode, &t.ctx));
        t.pointer([5., 1.5, 2.], Modifiers::CTRL);
        assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [0, 0, 1]);
        reject_container_group(&mut t);
    }

    t.time += 0.8;
    t.pointer([8., 1.5, 2.], Modifiers::NONE);
    regroup_shortcut(&mut t, Key::G, true);
    assert_eq!(t.app.selected.len(), 2);
    // A single remaining shell is not private if its leaves still have peers.
    t.pointer([2., 1.5, 2.], Modifiers::NONE);
    t.pointer([5., 1.5, 2.], Modifiers::CTRL);
    assert_eq!(t.app.selected.len(), 2);
    reject_container_group(&mut t);
    regroup_shortcut(&mut t, Key::Z, false);
    assert_eq!(t.saved_scene(), first_release);
    assert!(t.app.enabled(Action::Explode, &t.ctx));
    assert!(!t.app.enabled(Action::MakeUnique, &t.ctx));
}
