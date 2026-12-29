// SPDX-License-Identifier: GPL-3.0-or-later
//! Qt 400d6bda^ views/main_window.py:5495,6884 and core/history.py:4854
//! target a picked instance and reserve its display name in the same action.
use super::*;

fn open_room() -> InputTest {
    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","name":"Panel","as":"p","size":[1,1]},
        {"op":"make_component","target":{"ref":"p"}},
        {"op":"place_assembly","name":"Panel #2","children":[
            {"op":"instance","target":{"ref":"p"},"name":"Panel","origin":[2,0,0]}
        ]}
    ]));
    t.app.chinese = false;
    t.click(2.5, 0.5);
    t.click(2.5, 0.5);
    assert_eq!(t.app.python_console.edit_ids.len(), 1);
    assert!(t.app.edit_instances.is_none());
    t.time += 0.8;
    t.click(2.5, 0.5);
    assert_eq!(t.app.component_targets(), t.app.selected);
    assert_eq!(t.app.selected.len(), 1);
    t
}

fn check_copy(rotate: bool) {
    let mut t = open_room();
    let path = t.app.python_console.edit_ids.clone();
    let first = t.app.selected[0].clone();
    copy_scoped_child(&mut t, rotate, false);
    let copy = t.app.selected[0].clone();
    assert_ne!(copy, first);
    t.key(Key::Space);
    t.view(crate::viewport::CubeFace::Top);
    let x = if rotate { -0.5 } else { 2.5 };
    t.time += 0.8;
    t.click(x, 2.5);
    assert_eq!(t.app.selected, [copy.clone()]);
    let before = t.saved_scene();
    let before_edges = t.edges();
    let children = &before["groups"][1]["children"];
    assert_eq!(children[0]["uid"], first);
    assert_eq!(children[1]["uid"], copy);
    assert_eq!(children[1]["name"], "Panel");
    for row in children.as_array().unwrap() {
        assert_eq!(row["proto"], before["groups"][0]["proto"]);
    }
    assert!(t.app.enabled(Action::MakeUnique, &t.ctx));
    t.context_item([x, 2.5, 0.], "Make Unique");
    let after = t.saved_scene();
    let detached = &after["groups"][1]["children"][1];
    assert_eq!(detached["uid"], copy);
    assert_eq!(detached["name"], "Panel #3");
    assert_eq!(detached["component"], true);
    assert_eq!(detached["xform"], children[1]["xform"]);
    assert_ne!(detached["proto"], children[0]["proto"]);
    assert_eq!(after["groups"][0], before["groups"][0]);
    assert_eq!(after["groups"][1]["children"][0], children[0]);
    let check = |t: &InputTest| {
        assert_eq!(t.app.python_console.edit_ids, path);
        assert_eq!(t.app.selected, [copy.clone()]);
        assert_eq!(t.app.component_targets(), t.app.selected);
        assert_eq!(t.edges(), before_edges);
    };
    check(&t);
    assert!(!t.app.enabled(Action::MakeUnique, &t.ctx));
    regroup_shortcut(&mut t, Key::Z, false);
    check(&t);
    assert_eq!(t.saved_scene(), before);
    assert!(t.app.enabled(Action::MakeUnique, &t.ctx));
    regroup_shortcut(&mut t, Key::Y, false);
    check(&t);
    assert_eq!(t.saved_scene(), after);
    t.reopen();
    assert_eq!(t.saved_scene(), after);
    t.view(crate::viewport::CubeFace::Top);
    for _ in 0..2 {
        t.time += 0.8;
        t.click(x, 2.5);
        t.click(x, 2.5);
    }
    assert_eq!(t.app.edit_instances, Some(1));
    assert_eq!(t.app.python_console.edit_ids, [path[0].clone(), copy]);
    let edge_x = x + 0.5;
    t.click(edge_x, 2.5);
    assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [0, 1, 0]);
    t.key(Key::M);
    t.enter("125mm,0,0");
    let mut expected = before_edges;
    let mut moved = 0;
    for p in expected.iter_mut().flatten() {
        if p[1] >= 2. && p[0] == edge_x {
            p[0] += 0.125;
            moved += 1;
        }
    }
    assert_eq!(moved, 4);
    assert_eq!(t.edges(), expected);
    let edited = t.saved_scene();
    t.reopen();
    assert_eq!(t.saved_scene(), edited);
    assert_eq!(t.edges(), expected);
}

#[test]
fn member_unique_move_copy_preserves_top_and_sibling_after_reopen() {
    check_copy(false);
}

#[test]
fn member_unique_rotated_copy_preserves_top_and_sibling_after_reopen() {
    check_copy(true);
}

fn three_frames() -> InputTest {
    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","name":"Frame","as":"p","size":[1,1]},
        {"op":"make_component","target":{"ref":"p"}},
        {"op":"instance","name":"Frame","target":{"ref":"p"},"origin":[2,0,0]},
        {"op":"instance","name":"Frame","target":{"ref":"p"},"origin":[4,0,0]}
    ]));
    t.app.chinese = false;
    t.app.run(&t.ctx, Action::SelectAll);
    t.app.run(&t.ctx, Action::MakeGroup);
    t.step(vec![]);
    t.app.run(&t.ctx, Action::EnterGroup);
    t.step(vec![]);
    t.time += 0.8;
    t
}

#[test]
fn member_unique_first_embedded_owner_hands_off_to_the_remaining_pair() {
    let mut t = three_frames();
    t.click(0.5, 0.5);
    let before = t.saved_scene();
    let target = t.app.selected.clone();
    let original = &before["groups"][0]["children"];
    assert_eq!(original[0]["uid"], target[0]);
    assert_eq!(original[0]["proto"], original[1]["proto"]);
    assert_eq!(original[0]["proto"], original[2]["proto"]);
    assert!(t.app.enabled(Action::MakeUnique, &t.ctx));
    t.context_item([0.5, 0.5, 0.], "Make Unique");
    let after = t.saved_scene();
    let children = &after["groups"][0]["children"];
    assert_eq!(children[0]["name"], "Frame #2");
    assert_ne!(children[0]["proto"], children[1]["proto"]);
    assert_eq!(children[1]["proto"], children[2]["proto"]);
    for i in 0..3 {
        assert_eq!(children[i]["uid"], original[i]["uid"]);
        assert_eq!(children[i]["xform"], original[i]["xform"]);
    }
    assert_eq!(t.app.selected, target);
    regroup_shortcut(&mut t, Key::Z, false);
    assert_eq!(t.saved_scene(), before);
    assert_eq!(t.app.selected, target);
    regroup_shortcut(&mut t, Key::Y, false);
    assert_eq!(t.saved_scene(), after);
    assert_eq!(t.app.selected, target);
    t.reopen();
    assert_eq!(t.saved_scene(), after);
    move_last_frame(&mut t, true);
}

fn move_last_frame(t: &mut InputTest, shared: bool) {
    t.view(crate::viewport::CubeFace::Top);
    for _ in 0..2 {
        t.time += 0.8;
        t.click(4.5, 0.5);
        t.click(4.5, 0.5);
    }
    assert_eq!(t.app.edit_instances, Some(if shared { 2 } else { 1 }));
    let mut expected = t.edges();
    t.click(5., 0.5);
    t.key(Key::M);
    t.enter("125mm,0,0");
    for p in expected.iter_mut().flatten() {
        if (shared && p[0] == 3.) || p[0] == 5. {
            p[0] += 0.125;
        }
    }
    assert_eq!(t.edges(), expected);
}

fn refused(t: &mut InputTest) {
    let before = t.saved_scene();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    let path = t.app.python_console.edit_ids.clone();
    let ids = t.app.selected.clone();
    assert!(!t.app.enabled(Action::MakeUnique, &t.ctx));
    t.app.run(&t.ctx, Action::MakeUnique);
    assert_eq!(t.app.python_console.edit_ids, path);
    assert_eq!(t.app.selected, ids);
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn member_unique_rejects_definition_edits() {
    let mut t = open_room();
    t.app.run(&t.ctx, Action::EnterGroup);
    t.step(vec![]);
    assert_eq!(t.app.edit_instances, Some(2));
    t.time += 0.8;
    t.click(2.5, 0.5);
    assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [0, 0, 1]);
    refused(&mut t);
}

fn detach_mixed(t: &mut InputTest, at: [f32; 3]) {
    detach_targets(t, at, 1);
}

// Keep companions in the history selection without detaching their contents.
fn detach_targets(t: &mut InputTest, at: [f32; 3], count: usize) {
    let path = t.app.python_console.edit_ids.clone();
    assert_eq!(path.len(), 1);
    let components = t.app.component_targets();
    assert_eq!(components.len(), count);
    let selection = |t: &InputTest| {
        let mut ids = t.app.selected.clone();
        ids.sort();
        let local = t
            .app
            .part_selection
            .as_ref()
            .filter(|p| p.partial())
            .map(|p| {
                assert!(p.matches(&t.app.selected));
                let (mut whole, parts) = p.split_owners();
                whole.sort();
                (whole, parts, p.center)
            });
        (ids, local)
    };
    let rows = selection(t);
    let edges = t.edges();
    let before = t.saved_scene();
    let check = |t: &InputTest| {
        assert_eq!(t.app.python_console.edit_ids, path);
        assert_eq!(t.app.component_targets(), components);
        assert_eq!(selection(t), rows);
        assert_eq!(t.edges(), edges);
    };
    assert!(t.app.enabled(Action::MakeUnique, &t.ctx));
    t.context_item(at, "Make Unique");
    check(t);
    let detached = t.saved_scene();
    assert_ne!(detached, before);
    assert!(!t.app.enabled(Action::MakeUnique, &t.ctx));
    regroup_shortcut(t, Key::Z, false);
    assert_eq!(t.saved_scene(), before);
    check(t);
    assert!(t.app.enabled(Action::MakeUnique, &t.ctx));
    regroup_shortcut(t, Key::Y, false);
    check(t);
    assert_eq!(t.saved_scene(), detached);
}

#[test]
fn member_unique_mixed_one_face_or_edge_and_one_child_in_both_pick_orders() {
    for face in [true, false] {
        for component_first in [true, false] {
            let mut t = open_mixed_group(true);
            t.app.chinese = false;
            let x = if face { 0.5 } else { 0. };
            let (a, b) = if component_first { (2.5, x) } else { (x, 2.5) };
            t.time += 0.8;
            t.click(a, 0.5);
            t.modified(b, 0.5, Modifiers::CTRL);
            assert_eq!(t.app.selected.len(), 2);
            let pick = t.app.part_selection.as_ref().unwrap();
            assert_eq!(pick.counts(), if face { [0, 0, 1] } else { [0, 1, 0] });
            let target = t.app.component_targets()[0].clone();
            let before = t.saved_scene();
            detach_mixed(&mut t, [b, 0.5, 0.]);
            let detached = t.saved_scene();
            let definition = |scene: &Value| {
                let roots = scene["groups"].as_array().unwrap();
                let peer = roots.iter().find(|r| r["component"] == true).unwrap();
                let children = roots.iter().find_map(|r| r["children"].as_array()).unwrap();
                let child = children.iter().find(|r| r["uid"] == target).unwrap();
                assert_eq!(child["component"], true);
                (
                    child["proto"].as_u64().unwrap(),
                    peer["proto"].as_u64().unwrap(),
                )
            };
            let (child, peer) = definition(&before);
            assert_eq!(child, peer);
            let (child, peer) = definition(&detached);
            assert_ne!(child, peer);
            let mut expected = t.edges();
            for p in expected.iter_mut().flatten() {
                if p[0] < 4. && (face || p[0] != 1.) {
                    p[0] += 0.125;
                }
            }
            t.key(Key::M);
            t.enter("125mm,0,0");
            assert_eq!(t.edges(), expected);
            let moved = t.saved_scene();
            t.reopen();
            assert_eq!(t.saved_scene(), moved);
            assert_eq!(t.edges(), expected);
            let (child, peer) = definition(&moved);
            assert_ne!(child, peer);
        }
    }
}

#[test]
fn member_unique_locked_top_level_peer_blocks_a_child_detach() {
    let mut t = open_room();
    let id = t.app.selected[0].clone();
    t.app.run(&t.ctx, Action::LeaveGroup);
    t.step(vec![]);
    t.time += 0.8;
    t.click(0.5, 0.5);
    t.app.run(&t.ctx, Action::Lock);
    t.step(vec![]);
    assert!(t.app.objects[0].locked);
    t.time += 0.8;
    t.click(2.5, 0.5);
    t.click(2.5, 0.5);
    t.time += 0.8;
    t.click(2.5, 0.5);
    assert_eq!(t.app.python_console.edit_ids.len(), 1);
    assert_eq!(t.app.selected, [id]);
    refused(&mut t);
}

fn nested_room() -> InputTest {
    InputTest::drawing(json!([
        {"op":"rectangle","as":"p","name":"Panel","size":[1,1]},
        {"op":"make_component","target":{"ref":"p"}},
        {"op":"place_assembly","name":"Hall","children":[
            {"op":"group","name":"Room","children":[
                {"op":"instance","name":"Panel","target":{"ref":"p"},"origin":[2,0,0]}]},
            {"op":"instance","name":"Panel","target":{"ref":"p"},"origin":[4,0,0]},
            {"op":"instance","name":"Panel","target":{"ref":"p"},"origin":[6,0,0]}
        ]}
    ]))
}

#[test]
fn member_unique_mixed_closed_group_is_a_companion_not_its_nested_instance() {
    for component_first in [true, false] {
        let mut t = nested_room();
        t.app.chinese = false;
        t.click(2.5, 0.5);
        t.app.run(&t.ctx, Action::EnterGroup);
        t.step(vec![]);
        let (a, b) = if component_first {
            (4.5, 2.5)
        } else {
            (2.5, 4.5)
        };
        t.time += 0.8;
        t.click(a, 0.5);
        t.modified(b, 0.5, Modifiers::CTRL);
        assert_eq!(t.app.selected.len(), 2);
        assert!(t.app.editable_child_selection(2));
        let before = t.saved_scene();
        let children = &before["groups"][1]["children"];
        assert_eq!(children[1]["uid"], t.app.component_targets()[0]);
        assert_eq!(children[0]["children"][0]["proto"], children[1]["proto"]);
        assert_eq!(children[2]["proto"], children[1]["proto"]);
        detach_mixed(&mut t, [b, 0.5, 0.]);
        let after = t.saved_scene();
        let next = &after["groups"][1]["children"];
        assert_eq!(after["groups"][0], before["groups"][0]);
        assert_eq!(next[0], children[0]);
        assert_eq!(next[2], children[2]);
        assert_eq!(next[1]["uid"], children[1]["uid"]);
        assert_eq!(next[1]["xform"], children[1]["xform"]);
        assert_eq!(next[1]["name"], "Panel #2");
        assert_ne!(next[1]["proto"], next[2]["proto"]);
        let mut expected = t.edges();
        for p in expected.iter_mut().flatten() {
            if (2.0..=5.0).contains(&p[0]) {
                p[0] += 0.125;
            }
        }
        t.key(Key::M);
        t.click(2., 0.);
        t.enter("125mm,0,0");
        assert_eq!(t.edges(), expected);
        let moved = t.saved_scene();
        t.reopen();
        assert_eq!(t.saved_scene(), moved);
        assert_eq!(t.edges(), expected);
    }
}

#[test]
fn member_unique_many_non_leaf_component_is_not_an_ordinary_group_companion() {
    let mut t = nested_room();
    // The assembly recipe builds ordinary containers. FM also supports a
    // component container, whose children must not become implicit targets.
    let host = t.app.native.as_ref().unwrap();
    let session = t.app.session.as_deref().unwrap();
    let bytes = host
        .save(session, t.app.modeling.revision().unwrap(), None)
        .unwrap();
    let mut file: Value = serde_json::from_slice(&bytes).unwrap();
    file["scene"]["groups"][1]["children"][0]["component"] = json!(true);
    host.close(session);
    let snapshot = host
        .run(Job::Open {
            name: "component-room.fm".into(),
            bytes: serde_json::to_vec(&file).unwrap(),
        })
        .unwrap();
    t.app.apply_snapshot(snapshot, Update::Opened, None);
    t.step(vec![]);
    t.view(crate::viewport::CubeFace::Top);
    t.click(4.5, 0.5);
    t.app.run(&t.ctx, Action::EnterGroup);
    t.step(vec![]);
    t.time += 0.8;
    t.click(4.5, 0.5);
    t.modified(6.5, 0.5, Modifiers::CTRL);
    assert!(t.app.enabled(Action::MakeUnique, &t.ctx));
    t.modified(2.5, 0.5, Modifiers::CTRL);
    assert_eq!(t.app.component_targets().len(), 3);
    refused(&mut t);
}

#[test]
fn member_unique_many_distinct_families_require_both_top_level_peers_to_be_writable() {
    for locked in [false, true] {
        let mut t = InputTest::drawing(json!([
            {"op":"rectangle","name":"Panel","as":"p","size":[1,1]},
            {"op":"make_component","target":{"ref":"p"}},
            {"op":"rectangle","name":"Beam","as":"q","size":[1,1],"origin":[0,2,0]},
            {"op":"make_component","target":{"ref":"q"}},
            {"op":"place_assembly","name":"Hall","children":[
                {"op":"instance","name":"Panel","target":{"ref":"p"},"origin":[2,0,0]},
                {"op":"instance","name":"Beam","target":{"ref":"q"},"origin":[4,0,0]}
            ]}
        ]));
        t.app.chinese = false;
        if locked {
            t.click(0.5, 2.5);
            t.app.run(&t.ctx, Action::Lock);
            t.step(vec![]);
            assert!(t.app.objects[1].locked);
        }
        t.click(2.5, 0.5);
        t.app.run(&t.ctx, Action::EnterGroup);
        t.step(vec![]);
        t.time += 0.8;
        t.click(2.5, 0.5);
        assert!(t.app.enabled(Action::MakeUnique, &t.ctx));
        t.app.run(&t.ctx, Action::SelectAll);
        assert_eq!(t.app.component_targets().len(), 2);
        if locked {
            refused(&mut t);
            continue;
        }
        let before = t.saved_scene();
        detach_targets(&mut t, [2.5, 0.5, 0.], 2);
        let after = t.saved_scene();
        let roots = &after["groups"];
        let children = &roots[2]["children"];
        assert_ne!(children[0]["proto"], children[1]["proto"]);
        for (i, name) in ["Panel #2", "Beam #2"].into_iter().enumerate() {
            assert_eq!(roots[i], before["groups"][i]);
            assert_eq!(
                before["groups"][2]["children"][i]["proto"],
                roots[i]["proto"]
            );
            assert_eq!(children[i]["name"], name);
            assert_ne!(children[i]["proto"], roots[0]["proto"]);
            assert_ne!(children[i]["proto"], roots[1]["proto"]);
        }
        t.reopen();
        assert_eq!(t.saved_scene(), after);
    }
}

#[test]
fn member_unique_many_detach_both_copies_and_skip_the_parent_name() {
    let mut t = open_room();
    copy_scoped_child(&mut t, false, false);
    t.key(Key::Space);
    t.view(crate::viewport::CubeFace::Top);
    t.time += 0.8;
    t.click(2.5, 2.5);
    t.modified(2.5, 0.5, Modifiers::CTRL);
    assert_eq!(t.app.selected.len(), 2);
    let before = t.saved_scene();
    detach_targets(&mut t, [2.5, 2.5, 0.], 2);
    let after = t.saved_scene();
    assert_eq!(after["groups"][0], before["groups"][0]);
    let children = &after["groups"][1]["children"];
    assert_eq!(children[0]["name"], "Panel #3");
    assert_eq!(children[1]["name"], "Panel #4");
    assert_ne!(children[0]["proto"], children[1]["proto"]);
    for i in 0..2 {
        assert_ne!(children[i]["proto"], after["groups"][0]["proto"]);
        let prior = &before["groups"][1]["children"][i];
        assert_eq!(children[i]["uid"], prior["uid"]);
        assert_eq!(children[i]["xform"], prior["xform"]);
    }
    t.reopen();
    assert_eq!(t.saved_scene(), after);
}

#[test]
fn member_unique_many_model_order_and_last_available_name_when_all_are_picked() {
    for all in [false, true] {
        let mut t = three_frames();
        t.click(4.5, 0.5);
        t.modified(2.5, 0.5, Modifiers::CTRL);
        if all {
            t.modified(0.5, 0.5, Modifiers::CTRL);
        }
        let before = t.saved_scene();
        detach_targets(&mut t, [2.5, 0.5, 0.], if all { 3 } else { 2 });
        let after = t.saved_scene();
        let children = &after["groups"][0]["children"];
        let names = if all {
            ["Frame #2", "Frame #3", "Frame"]
        } else {
            ["Frame", "Frame #2", "Frame #3"]
        };
        for (i, name) in names.into_iter().enumerate() {
            let prior = &before["groups"][0]["children"][i];
            assert_eq!(children[i]["name"], name);
            assert_eq!(children[i]["uid"], prior["uid"]);
            assert_eq!(children[i]["xform"], prior["xform"]);
            assert_eq!(children[i]["component"], true);
            for j in 0..i {
                assert_ne!(children[i]["proto"], children[j]["proto"]);
            }
        }
        if !all {
            assert_eq!(children[0], before["groups"][0]["children"][0]);
        }
        t.reopen();
        assert_eq!(t.saved_scene(), after);
        move_last_frame(&mut t, false);
    }
}

#[test]
fn member_unique_many_handles_cross_query_chunks_in_one_undo_step() {
    for count in [formo_api::MAX_ANALYSES + 1, formo_api::MAX_GROUP_MEMBERS] {
        let children: Vec<_> = (0..count)
            .map(|i| json!({
                "op":"instance", "target":{"ref":"p"}, "name":"Panel",
                "origin":[2 + 2 * (i % 16), 2 * (i / 16), 0]
            }))
            .collect();
        let mut t = InputTest::drawing(json!([
            {"op":"rectangle","name":"Panel","as":"p","size":[1,1]},
            {"op":"make_component","target":{"ref":"p"}},
            {"op":"place_assembly","name":"Rack","children":children}
        ]));
        t.click(2.5, 0.5);
        t.app.run(&t.ctx, Action::EnterGroup);
        t.step(vec![]);
        assert_eq!(t.app.python_console.edit_ids.len(), 1);
        t.app.run(&t.ctx, Action::SelectAll);
        let targets = t.app.component_targets();
        assert_eq!(targets.len(), count);
        assert!(t.app.enabled(Action::MakeUnique, &t.ctx));
        let before = t.saved_scene();
        t.app.run(&t.ctx, Action::MakeUnique);
        t.step(vec![]);
        let detached = t.saved_scene();
        assert_eq!(t.app.component_targets(), targets);
        let root = &detached["groups"][0];
        assert_eq!(root, &before["groups"][0]);
        let mut definitions = std::collections::HashSet::from([root["proto"].as_u64().unwrap()]);
        for (i, id) in targets.iter().enumerate() {
            let row = &detached["groups"][1]["children"][i];
            assert_eq!(row["uid"], *id);
            assert_eq!(row["name"], format!("Panel #{}", i + 2));
            assert!(definitions.insert(row["proto"].as_u64().unwrap()));
        }
        regroup_shortcut(&mut t, Key::Z, false);
        assert_eq!(t.saved_scene(), before);
        assert_eq!(t.app.component_targets(), targets);
        regroup_shortcut(&mut t, Key::Y, false);
        assert_eq!(t.saved_scene(), detached);
        t.reopen();
        assert_eq!(t.saved_scene(), detached);
    }
}

#[test]
fn member_unique_many_one_singleton_blocks_the_remaining_pair() {
    let mut t = three_frames();
    let before = t.saved_scene();
    t.click(0.5, 0.5);
    t.context_item([0.5, 0.5, 0.], "Make Unique");
    t.time += 0.8;
    t.click(2.5, 0.5);
    t.modified(4.5, 0.5, Modifiers::CTRL);
    assert!(t.app.enabled(Action::MakeUnique, &t.ctx));
    t.modified(0.5, 0.5, Modifiers::CTRL);
    assert_eq!(t.app.component_targets().len(), 3);
    refused(&mut t);
    regroup_shortcut(&mut t, Key::Z, false);
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn member_unique_mixed_lone_and_redundant_vertices_keep_the_original_picks() {
    for with_edge in [false, true] {
        let mut t = open_mixed_group(true);
        t.time += 0.8;
        t.click(2.5, 0.5);
        if with_edge {
            t.modified(1., 0.5, Modifiers::CTRL);
        }
        t.modified(1., 1., Modifiers::CTRL);
        let pick = t.app.part_selection.clone().unwrap();
        assert_eq!(pick.counts(), [1, usize::from(with_edge), 0]);
        assert_eq!(t.app.component_targets().len(), 1);
        refused(&mut t);
        assert_eq!(
            t.app.part_selection.as_ref().unwrap().split_owners(),
            pick.split_owners()
        );
    }
}

#[test]
fn member_unique_mixed_face_group_and_component_move_leaves_the_far_edge_and_wire_fixed() {
    check_mixed_member_motion(false);
}

#[test]
fn member_unique_many_face_and_group_move_preserves_the_unselected_panel_and_wire() {
    check_mixed_member_motion(true);
}

// A typed vector bypasses the grip. Use the very same mouse destination
// before and after the command and each history transition.
fn check_member_anchor(face: bool, component_first: bool) {
    let (x, y) = if face { (0.25, 0.375) } else { (0., 0.5) };
    let mut baseline = None;
    for stage in ["direct", "unique", "undo", "redo"] {
        let mut t = open_mixed_group(true);
        t.app.chinese = false;
        t.time += 0.8;
        if component_first {
            t.click(2.5, 0.5);
            t.modified(x, y, Modifiers::CTRL);
        } else {
            t.click(x, y);
            let hit = t.app.part_selection.as_ref().unwrap().grip.anchor.position;
            t.modified(2.5, 0.5, Modifiers::CTRL);
            assert_eq!(
                t.app.part_selection.as_ref().unwrap().grip.anchor.position,
                hit
            );
        }
        let pick = t.app.part_selection.as_ref().unwrap();
        assert_eq!(pick.counts(), if face { [0, 0, 1] } else { [0, 1, 0] });
        let rows = pick.split_owners();
        assert_eq!(rows.0.len(), 1);
        let hit = pick.grip.anchor.position;
        assert!(
            (glam::DVec3::from(hit) - glam::DVec3::new(x.into(), y.into(), 0.)).length() < 0.00005,
            "initial pick: {hit:?}"
        );
        let before = t.edges();
        if stage != "direct" {
            t.context_item([2.5, 0.5, 0.], "Make Unique");
            assert!(!t.app.enabled(Action::MakeUnique, &t.ctx));
            if matches!(stage, "undo" | "redo") {
                regroup_shortcut(&mut t, Key::Z, false);
                assert!(t.app.enabled(Action::MakeUnique, &t.ctx));
            }
            if stage == "redo" {
                regroup_shortcut(&mut t, Key::Y, false);
                assert!(!t.app.enabled(Action::MakeUnique, &t.ctx));
            }
        }
        assert_eq!(t.app.part_selection.as_ref().unwrap().split_owners(), rows);
        assert_eq!(t.edges(), before);
        t.key(Key::M);
        let Gesture::MoveLinked { grip, .. } = &t.app.gesture else {
            panic!("{stage}: missing mixed move")
        };
        let anchor = grip.anchor.position;
        t.hover([x + 0.25, y, 0.]);
        t.click(x + 0.25, y);
        let moved = t.edges();
        assert_eq!(anchor, hit, "{stage}: original hit changed");
        if let Some(direct) = &baseline {
            assert_eq!(&moved, direct, "{stage}: mouse displacement changed");
        } else {
            let mut expected = before;
            for p in expected.iter_mut().flatten() {
                if p[0] < 4. && (face || p[0] != 1.) {
                    p[0] += 0.25;
                }
            }
            assert_eq!(moved.len(), expected.len());
            for (a, b) in moved.iter().flatten().zip(expected.iter().flatten()) {
                assert!(
                    glam::Vec3::from(*a).distance(glam::Vec3::from(*b)) < 0.0001,
                    "direct: got {a:?}, expected {b:?}"
                );
            }
            baseline = Some(moved);
        }
    }
}

#[test]
fn member_unique_anchor_edge_midpoint_survives_mouse_move_and_history() {
    check_member_anchor(false, false);
}

#[test]
fn member_unique_anchor_face_interior_and_reverse_pick_survive_mouse_move_and_history() {
    check_member_anchor(true, true);
    check_member_anchor(false, true);
    check_member_anchor(true, false);
}

fn check_mixed_member_motion(many: bool) {
    let mut steps = json!([
        {"op":"rectangle","name":"Panel","as":"p","size":[1,1]},
        {"op":"make_component","target":{"ref":"p"}},
        {"op":"instance","name":"Panel","target":{"ref":"p"},"origin":[2,0,0]},
        {"op":"build_mesh","mesh":{
            "points":[[4,0,0],[5,0,0],[6,0,0],[4,1,0],[5,1,0],[6,1,0],[6.5,0,0],[6.5,1,0]],
            "edges":[[1,4],[6,7]],"faces":[[[0,1,4,3]],[[1,2,5,4]]]
        }},
        {"op":"rectangle","size":[1,1],"origin":[8,0,0]}
    ]);
    if many {
        steps.as_array_mut().unwrap().push(json!(
            {"op":"instance","name":"Panel","target":{"ref":"p"},"origin":[10,0,0]}
        ));
    }
    let mut t = InputTest::drawing(steps);
    t.app.chinese = false;
    for _ in 0..3 {
        t.click(8.5, 0.5);
    }
    regroup_shortcut(&mut t, Key::G, false);
    t.app.run(&t.ctx, Action::SelectAll);
    t.app.run(&t.ctx, Action::MakeGroup);
    t.step(vec![]);
    t.app.run(&t.ctx, Action::EnterGroup);
    t.step(vec![]);
    t.time += 0.8;
    t.click(4.5, 0.5);
    t.modified(8.5, 0.5, Modifiers::CTRL);
    if many {
        t.modified(10.5, 0.5, Modifiers::CTRL);
    }
    t.modified(2.5, 0.5, Modifiers::CTRL);
    let pick = t.app.part_selection.as_ref().unwrap();
    assert_eq!(pick.counts(), [0, 0, 1]);
    assert_eq!(
        pick.parts().filter(|p| p.closed()).count(),
        2 + usize::from(many)
    );
    detach_targets(&mut t, [4.5, 0.5, 0.], 1 + usize::from(many));
    let mut expected = t.edges();
    assert_eq!(expected.len(), 20 + 4 * usize::from(many));
    // Move the picked left face and its seam, the picked instances and the group.
    // The first Panel, the opposite edge and the wire have no picked vertices.
    for p in expected.iter_mut().flatten() {
        if (2.0..=5.0).contains(&p[0]) || p[0] >= 8. {
            p[0] += 0.125;
        }
    }
    t.key(Key::M);
    t.enter("125mm,0,0");
    assert_eq!(t.edges(), expected);
    let moved = t.saved_scene();
    t.reopen();
    assert_eq!(t.saved_scene(), moved);
    assert_eq!(t.edges(), expected);
}
