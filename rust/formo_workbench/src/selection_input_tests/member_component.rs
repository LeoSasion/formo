// SPDX-License-Identifier: GPL-3.0-or-later
//! At 400d6bda^ tests/test_make_group_inside.py:141–180 creates Ladrillo
//! inside the open wall, and refuses the same action inside a definition.
use super::*;

fn child<'a>(scene: &'a Value, id: &str) -> &'a Value {
    scene["groups"][0]["children"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["uid"] == id)
        .unwrap()
}

fn mesh<'a>(scene: &'a Value, id: &str) -> &'a Value {
    &scene["protos"][member_proto_index(scene, id)]
}

fn make_leaf(t: &mut InputTest) -> String {
    let before = t.saved_scene();
    let scope = t.app.python_console.edit_ids.clone();
    let picked = t.app.part_selection.as_ref().unwrap().split_owners();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    assert!(t.app.enabled(Action::MakeComponent, &t.ctx));
    t.key(Key::G);
    assert!(matches!(t.app.dialog, Some(actions::Dialog::Name { .. })));
    t.dialog_key(Key::Escape, Some("Cancelled"));
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    assert_eq!(t.saved_scene(), before);
    assert_eq!(
        t.app.part_selection.as_ref().unwrap().split_owners(),
        picked
    );
    t.key(Key::G);
    t.dialog_key(Key::Enter, Some("Ladrillo"));
    assert_eq!(t.app.python_console.edit_ids, scope);
    assert_eq!(t.app.selected.len(), 1);
    assert_eq!(t.app.component_targets(), t.app.selected);
    assert!(!t.app.local_selection());
    let id = t.app.selected[0].clone();
    let made = t.saved_scene();
    assert_eq!(made["groups"].as_array().unwrap().len(), 1);
    assert_eq!(made["groups"][0]["uid"], scope[0]);
    assert_eq!(child(&made, &id)["component"], true);
    assert_eq!(child(&made, &id)["name"], "Ladrillo");
    regroup_shortcut(t, Key::Z, false);
    assert_eq!(t.app.python_console.edit_ids, scope);
    assert_eq!(t.saved_scene(), before);
    assert_eq!(
        t.app.part_selection.as_ref().unwrap().split_owners(),
        picked
    );
    regroup_shortcut(t, Key::Y, false);
    assert_eq!(t.app.python_console.edit_ids, scope);
    assert_eq!(t.saved_scene(), made);
    assert_eq!(t.app.selected, [id.clone()]);
    assert_eq!(t.app.component_targets(), t.app.selected);
    id
}

#[test]
fn member_component_context_menu_uses_the_same_member_and_corner_as_g() {
    let mut t = open_painted_members();
    t.click(0.5, 0.5);
    t.modified(1., 1., Modifiers::CTRL);
    let parent = t.app.python_console.edit_ids.clone();
    let picked = t.app.part_selection.as_ref().unwrap().split_owners();
    let before = t.saved_scene();
    t.context_item([0.5, 0.5, 0.], "Make Component…");
    assert!(matches!(
        t.app.dialog,
        Some(actions::Dialog::Name {
            target: actions::NameTarget::LocalComponent { .. },
            ..
        })
    ));
    t.dialog_key(Key::Enter, Some("Window leaf"));
    assert_eq!(t.app.python_console.edit_ids, parent);
    assert_eq!(t.app.selected.len(), 1);
    assert_eq!(t.app.component_targets(), t.app.selected);
    let scene = t.saved_scene();
    let id = &t.app.selected[0];
    assert_eq!(child(&scene, id)["name"], "Window leaf");
    assert_eq!(mesh(&scene, id)["faces"].as_array().unwrap().len(), 1);
    regroup_shortcut(&mut t, Key::Z, false);
    assert_eq!(t.app.part_selection.as_ref().unwrap().split_owners(), picked);
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn member_component_face_and_common_edge_keep_the_other_face_and_parent() {
    for (x, edges, faces) in [(0.5, 4, 1), (1., 1, 0)] {
        let mut t = open_painted_members();
        t.click(x, 0.5);
        let source = t.app.selected[0].clone();
        let before = t.saved_scene();
        let sibling = before["groups"][0]["children"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["uid"] != source)
            .unwrap()["uid"]
            .as_str()
            .unwrap();
        let id = make_leaf(&mut t);
        let made = t.saved_scene();
        assert_ne!(id, source);
        assert_eq!(made["groups"][0]["children"].as_array().unwrap().len(), 3);
        assert_eq!(mesh(&made, sibling), mesh(&before, sibling));
        assert_eq!(made["materials"], before["materials"]);
        let old = mesh(&before, &source);
        let rest = mesh(&made, &source);
        let leaf = mesh(&made, &id);
        // A face alone does not consume its boundary. A shared edge alone
        // must still support both original faces after it becomes a component.
        assert_eq!(rest["edges"], old["edges"]);
        assert_eq!(rest["faces"].as_array().unwrap().len(), 2 - faces);
        assert_eq!(leaf["edges"].as_array().unwrap().len(), edges);
        assert_eq!(leaf["faces"].as_array().unwrap().len(), faces);
        if faces == 1 {
            assert_eq!(leaf["faces"][0]["mat"], "Blue");
            assert_eq!(leaf["faces"][0]["back"], old["faces"][0]["back"]);
        } else {
            assert_eq!(rest["faces"], old["faces"]);
            assert_eq!(leaf["edges"][0]["material"], old["edges"][0]["material"]);
        }
        t.reopen();
        assert_eq!(t.saved_scene(), made);
    }
}

#[test]
fn member_component_whole_member_keeps_uid_and_array_shares_edits_after_reopen() {
    let mut t = open_painted_members();
    t.click(3.5, 0.5);
    t.click(3.5, 0.5);
    t.modified(4., 1., Modifiers::CTRL);
    let pick = t.app.part_selection.as_ref().unwrap();
    assert_eq!(pick.counts(), [1, 4, 1]);
    let original = pick.id.clone();
    let parent = t.app.python_console.edit_ids.clone();
    let before = t.saved_scene();
    let id = make_leaf(&mut t);
    assert_eq!(id, original);
    let made = t.saved_scene();
    assert_eq!(made["groups"][0]["children"].as_array().unwrap().len(), 2);
    assert_eq!(mesh(&made, &id), mesh(&before, &id));
    t.reopen();
    assert_eq!(t.saved_scene(), made);
    t.view(crate::viewport::CubeFace::Top);
    t.time += 0.8;
    t.click(3.5, 0.5);
    t.click(3.5, 0.5);
    assert_eq!(t.app.python_console.edit_ids, parent);
    t.time += 0.8;
    t.click(3.5, 0.5);
    assert_eq!(t.app.component_targets(), [id.clone()]);
    t.key(Key::M);
    t.click(3., 0.);
    crate::CONTROL_PRESS.set(true);
    t.step(vec![]);
    assert!(t.app.alternate_mode);
    t.enter("0,2m,0");
    t.enter("2x");
    assert_eq!(t.app.python_console.edit_ids, parent);
    assert_eq!(t.app.selected.len(), 2);
    let array = t.saved_scene();
    assert_eq!(array["groups"].as_array().unwrap().len(), 1);
    let children = array["groups"][0]["children"].as_array().unwrap();
    assert_eq!(children.len(), 4);
    let proto = &child(&array, &id)["proto"];
    assert_eq!(
        children
            .iter()
            .filter(|row| row["component"] == true && &row["proto"] == proto)
            .count(),
        3
    );
    t.reopen();
    assert_eq!(t.saved_scene(), array);
    t.view(crate::viewport::CubeFace::Top);
    for _ in 0..2 {
        t.time += 0.8;
        t.click(3.5, 4.5);
        t.click(3.5, 4.5);
    }
    assert_eq!(t.app.edit_instances, Some(3));
    assert_eq!(t.app.python_console.edit_ids[0], parent[0]);
    let mut expected = t.edges();
    t.click(3., 4.5);
    assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [0, 1, 0]);
    t.key(Key::M);
    t.enter("125mm,0,0");
    for point in expected.iter_mut().flatten() {
        if point[0] == 3. {
            point[0] = 3.125;
        }
    }
    for y in [0., 2., 4.] {
        assert!(expected.iter().flatten().any(|p| *p == [3.125, y, 0.]));
    }
    assert_eq!(t.edges(), expected);
    let moved = t.saved_scene();
    t.reopen();
    assert_eq!(t.saved_scene(), moved);
    assert_eq!(t.edges(), expected);
}

#[test]
fn member_component_pending_name_rejects_changed_face_and_parent() {
    for leave in [false, true] {
        let mut t = open_painted_members();
        t.click(0.5, 0.5);
        let before = t.saved_scene();
        let original = t.app.selected.clone();
        let revision = t.app.modeling.revision().unwrap().to_owned();
        t.key(Key::G);
        let pending = t.app.dialog.take().unwrap();
        t.step(vec![]);
        if leave {
            t.app.run(&t.ctx, Action::LeaveGroup);
            t.step(vec![]);
            assert!(t.app.edit_path.is_empty());
        }
        t.time += 0.8;
        t.click(1.5, 0.5);
        if !leave {
            assert_eq!(t.app.selected, original);
            assert_eq!(t.app.part_selection.as_ref().unwrap().faces, [1]);
        }
        t.app.dialog = Some(pending);
        t.dialog_key(Key::Enter, Some("Stale"));
        assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
        assert_eq!(t.saved_scene(), before);
    }
}

fn refuse_g(t: &mut InputTest) {
    let before = t.saved_scene();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    let path = t.app.python_console.edit_ids.clone();
    let ids = t.app.selected.clone();
    let picked = t.app.part_selection.as_ref().map(|p| p.split_owners());
    assert!(!t.app.enabled(Action::MakeComponent, &t.ctx));
    modified_tree_key(t, Key::G, Modifiers::NONE);
    assert!(t.app.dialog.is_none());
    assert_eq!(t.app.python_console.edit_ids, path);
    assert_eq!(t.app.selected, ids);
    assert_eq!(
        t.app.part_selection.as_ref().map(|p| p.split_owners()),
        picked
    );
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn member_component_refuses_shared_edits_and_mixed_closed_children() {
    let mut t = open_mixed_group(true);
    t.time += 0.8;
    t.click(0.5, 0.5);
    t.modified(2.5, 0.5, Modifiers::CTRL);
    assert_eq!(t.app.selected.len(), 2);
    assert_eq!(t.app.component_targets().len(), 1);
    refuse_g(&mut t);

    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","as":"panel","size":[1,1]},
        {"op":"make_component","target":{"ref":"panel"}},
        {"op":"instance","target":{"ref":"panel"},"origin":[2,0,0]}
    ]));
    for _ in 0..3 {
        t.click(2.5, 0.5);
    }
    assert_eq!(t.app.edit_instances, Some(2));
    assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [0, 0, 1]);
    refuse_g(&mut t);
}

#[test]
fn member_component_refuses_two_loose_sources_or_an_unrelated_vertex() {
    for (x, y) in [(3.5, 0.5), (2., 1.)] {
        let mut t = open_painted_members();
        t.click(0.5, 0.5);
        t.modified(x, y, Modifiers::CTRL);
        if x > 3. {
            assert_eq!(t.app.selected.len(), 2);
        } else {
            assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [1, 0, 1]);
        }
        refuse_g(&mut t);
    }
}

#[test]
fn member_component_locked_seam_cannot_seed_a_component_on_reentry() {
    let mut t = open_painted_members();
    t.click(1., 0.5);
    let source = t.app.selected[0].clone();
    assign_existing_layer(&mut t, "Trim");
    t.app.run(&t.ctx, Action::LeaveGroup);
    t.step(vec![]);
    t.app.edit(
        &t.ctx,
        json!({"op":"layer_lock","layer":"Trim","locked":true}),
    );
    t.step(vec![]);
    t.time += 0.8;
    t.click(3.5, 0.5);
    t.click(3.5, 0.5);
    assert_eq!(t.app.python_console.edit_ids.len(), 1);
    t.time += 0.8;
    t.click(0.5, 0.5);
    assert_eq!(mesh(&t.saved_scene(), &source)["edges"][0]["layer"], "Trim");
    refuse_g(&mut t);
}
