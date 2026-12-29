// SPDX-License-Identifier: GPL-3.0-or-later
//! Like Qt's views/viewport/interaction.py::_context_pick, menu targeting
//! distinguishes loose elements within one owner and retains a hit selection.
use super::*;
use std::sync::Arc;

fn idle_pick(t: &mut InputTest, key: Key, x: f32) {
    let before = t.saved_scene();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    let path = t.app.python_console.edit_ids.clone();
    t.key(key);
    assert!(matches!(
        (key, t.app.tool),
        (Key::Q, Tool::Rotate) | (Key::M, Tool::Move)
    ));
    assert!(matches!(&t.app.gesture, Gesture::Idle));
    close_endpoint_context(t, [x, 0.5, 0.]);
    assert_eq!(t.saved_scene(), before);
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    assert_eq!(t.app.python_console.edit_ids, path);
    let pick = t
        .app
        .part_selection
        .as_ref()
        .expect("right-click selected the whole owner");
    assert!(pick.matches(&t.app.selected));
    assert!(pick.partial() && !pick.whole);
}

#[test]
fn context_transform_idle_q_and_m_pick_one_face_or_shared_edge_from_empty() {
    for key in [Key::Q, Key::M] {
        for (x, counts) in [(0.5, [0, 0, 1]), (1., [0, 1, 0])] {
            let mut t = InputTest::new();
            assert!(t.app.selected.is_empty());
            idle_pick(&mut t, key, x);
            assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), counts);
        }
    }
}

#[test]
fn context_transform_idle_q_retargets_the_other_face_or_edge_of_one_owner() {
    for x in [1.5, 1., 2.5] {
        let mut t = InputTest::new();
        t.click(0.5, 0.5);
        let original = t.app.part_selection.clone().unwrap();
        assert_eq!(original.counts(), [0, 0, 1]);
        idle_pick(&mut t, Key::Q, x);
        let pick = t.app.part_selection.as_ref().unwrap();
        assert_eq!(pick.id, original.id);
        assert!(!Arc::ptr_eq(pick, &original), "stale pick at x={x}");
        if x == 1.5 {
            assert_eq!(pick.counts(), [0, 0, 1]);
            assert_ne!(pick.faces, original.faces);
        } else {
            assert_eq!(pick.counts(), [0, 1, 0]);
        }
    }
}

#[test]
fn context_transform_idle_q_retains_a_face_and_loose_wire_when_either_is_hit() {
    for x in [0.5, 2.5] {
        let mut t = InputTest::new();
        t.click(0.5, 0.5);
        t.modified(2.5, 0.5, Modifiers::CTRL);
        let before = t.saved_scene();
        let rows = t.app.part_selection.as_ref().unwrap().split_owners();
        // Switching tools ends the consecutive click sequence. Compare
        // geometry across that boundary and identity across the menu click.
        t.key(Key::Q);
        assert_eq!(t.app.tool, Tool::Rotate);
        assert!(matches!(t.app.gesture, Gesture::Idle));
        let selected = t.app.part_selection.clone().unwrap();
        assert_eq!(selected.counts(), [0, 1, 1]);
        assert_eq!(selected.split_owners(), rows);
        close_endpoint_context(&mut t, [x, 0.5, 0.]);
        assert_eq!(t.saved_scene(), before);
        assert!(Arc::ptr_eq(
            &selected,
            t.app.part_selection.as_ref().unwrap()
        ));
        t.clipboard_key(Key::C);
        assert_eq!(t.app.current_clip().unwrap().mesh.len(), 5);
    }
}

#[test]
fn context_transform_idle_inside_group_copies_only_the_new_face_or_wire() {
    for (key, x, min_x, edges) in [(Key::Q, 1.5, 1., 4), (Key::M, 2.5, 2.5, 1)] {
        let mut t = InputTest::new();
        t.app.run(&t.ctx, Action::SelectAll);
        t.app.run(&t.ctx, Action::MakeGroup);
        t.step(vec![]);
        t.app.run(&t.ctx, Action::EnterGroup);
        t.step(vec![]);
        assert_eq!(t.app.python_console.edit_ids.len(), 1);
        t.time += 0.8;
        if key == Key::Q {
            t.click(0.5, 0.5);
        } else {
            regroup_shortcut(&mut t, Key::T, false);
            assert!(t.app.selected.is_empty());
        }
        let before = t.saved_scene();
        idle_pick(&mut t, key, x);
        t.clipboard_key(Key::C);
        let clip = t.app.current_clip().unwrap();
        assert_eq!(clip.mesh.len(), edges);
        assert_eq!(clip.reference, [min_x, 0., 0.]);
        assert_eq!(t.saved_scene(), before);
        assert_eq!(t.app.python_console.edit_ids.len(), 1);
    }
}

#[test]
fn context_transform_q_context_group_lifts_only_the_target_face_after_reopening() {
    let mut t = InputTest::new();
    t.app.chinese = false;
    t.click(0.5, 0.5);
    let before = t.saved_scene();
    let original = t.edges();
    t.key(Key::Q);
    assert!(matches!(t.app.gesture, Gesture::Idle));
    t.context_item([1.5, 0.5, 0.], "Make Group");
    t.step(vec![]);
    let grouped = t.saved_scene();
    assert_ne!(grouped, before);
    assert_eq!(t.app.selected.len(), 1);
    assert!(t.app.enabled(Action::Explode, &t.ctx));
    regroup_shortcut(&mut t, Key::Z, false);
    assert_eq!(t.saved_scene(), before);
    regroup_shortcut(&mut t, Key::Y, false);
    assert_eq!(t.saved_scene(), grouped);
    t.reopen();
    assert_eq!(t.saved_scene(), grouped);
    t.view(crate::viewport::CubeFace::Top);
    t.click(1.5, 0.5);
    assert!(t.app.enabled(Action::Explode, &t.ctx));
    t.key(Key::M);
    t.click(1.5, 0.5);
    t.enter("0,0,1m");
    let (still, moved): (Vec<_>, Vec<_>) = t
        .edges()
        .into_iter()
        .partition(|e| e.iter().all(|p| p[2] == 0.));
    // The shared edge, left face and disconnected wire stay stationary.
    assert_eq!(still, original);
    assert_eq!(moved.len(), 4);
    assert!(
        moved
            .iter()
            .flatten()
            .all(|p| (1. ..=2.).contains(&p[0]) && p[2] == 1.)
    );
}

#[test]
fn context_transform_bound_move_and_rotate_cannot_redirect_to_a_different_owner() {
    for key in [Key::M, Key::Q] {
        let mut t = InputTest::drawing(json!([
            {"op":"rectangle","size":[1,1]},
            {"op":"rectangle","size":[1,1],"origin":[2,0,0]}
        ]));
        t.click(0.5, 0.5);
        t.key(key);
        if key == Key::Q {
            t.key(Key::ArrowUp);
            t.click(0., 0.);
            assert!(matches!(t.app.gesture, Gesture::Rotate { .. }));
        } else {
            assert!(matches!(t.app.gesture, Gesture::MoveLinked { .. }));
        }
        let selected = t.app.part_selection.clone().unwrap();
        let before = t.saved_scene();
        close_endpoint_context(&mut t, [2.5, 0.5, 0.]);
        assert!(Arc::ptr_eq(
            &selected,
            t.app.part_selection.as_ref().unwrap()
        ));
        assert!(selected.matches(&t.app.selected));
        assert!(!matches!(t.app.gesture, Gesture::Idle));
        assert_eq!(t.saved_scene(), before);
    }
}

#[test]
fn context_transform_array_keeps_its_copies_and_seed_on_right_clicking_the_source() {
    let mut t = InputTest::new();
    t.click(0.5, 0.5);
    t.copy_move("0,2m,0");
    t.enter("3x");
    let before = t.saved_scene();
    let ids = t.app.selected.clone();
    assert_eq!(ids.len(), 3);
    let command = t.app.array_seed.as_ref().unwrap().command.clone();
    close_endpoint_context(&mut t, [0.5, 0.5, 0.]);
    assert_eq!(t.app.selected, ids);
    assert_eq!(t.app.array_seed.as_ref().unwrap().command, command);
    assert_eq!(t.saved_scene(), before);
    assert!(t.app.dialog.is_none() && t.app.confirm.is_none());
}

#[test]
fn context_transform_move_rotation_grip_keeps_its_target_until_angle_input_ends() {
    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","as":"panel","size":[2,1]},
        {"op":"make_component","target":{"ref":"panel"}},
        {"op":"instance","target":{"ref":"panel"},"origin":[3,0,0]},
        {"op":"rectangle","origin":[6,0,0],"size":[1,1]}
    ]));
    t.key(Key::M);
    t.click(4.6, 0.5);
    t.click(4., 1.1);
    assert!(t.app.rotating_from_move && t.app.tool == Tool::Rotate);
    assert!(matches!(t.app.gesture, Gesture::Idle));
    let selected = t.app.selected.clone();
    assert_eq!(selected.len(), 1);
    let before = t.saved_scene();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    close_endpoint_context(&mut t, [6.5, 0.5, 0.]);
    assert_eq!(t.app.selected, selected);
    assert!(t.app.part_selection.as_ref().is_none_or(|p| !p.partial()));
    // A fresh modeling click starts a new move. It cannot also place the face.
    t.click(4., 0.5);
    assert_eq!(t.app.tool, Tool::Move);
    assert!(!t.app.rotating_from_move);
    let Gesture::Move { ids, .. } = &t.app.gesture else {
        panic!("first click after grip rotation must start a move");
    };
    assert_eq!(ids, &selected);
    assert_eq!(t.app.selected, selected);
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn context_transform_m_waits_for_a_base_then_copies_the_context_face_only() {
    let mut t = InputTest::new();
    idle_pick(&mut t, Key::M, 1.5);
    let right = t.app.part_selection.clone().unwrap();
    assert!(matches!(t.app.gesture, Gesture::Idle));
    close_endpoint_context(&mut t, [0.5, 0.5, 0.]);
    assert_ne!(t.app.part_selection.as_ref().unwrap().faces, right.faces);
    assert!(matches!(t.app.gesture, Gesture::Idle));
    let before = t.saved_scene();
    t.click(1., 1.);
    assert!(matches!(&t.app.gesture, Gesture::MoveLinked { .. }));
    assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [0, 0, 1]);
    crate::CONTROL_PRESS.set(true);
    t.step(vec![]);
    assert!(t.app.alternate_mode);
    t.enter("0,3m,0");
    let after = t.saved_scene();
    assert_eq!(after["protos"][0], before["protos"][0]);
    let all = t.edges();
    assert_eq!(all.len(), 12);
    let copied: Vec<_> = all.iter().filter(|e| e[0][1] >= 3.).collect();
    assert_eq!(copied.len(), 4);
    assert!(
        copied
            .iter()
            .all(|e| e.iter().all(|p| p[0] <= 1. && p[1] >= 3.))
    );
    regroup_shortcut(&mut t, Key::Z, false);
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn context_transform_idle_q_keeps_a_selected_face_and_a_closed_sibling_in_the_parent() {
    let mut t = open_mixed_group(false);
    t.time += 0.8;
    t.click(0.5, 0.5);
    t.modified(2.5, 0.5, Modifiers::CTRL);
    let selected = t.app.part_selection.clone().unwrap();
    assert!(selected.parts().any(|p| p.closed()));
    assert_eq!(selected.counts(), [0, 0, 1]);
    idle_pick(&mut t, Key::Q, 0.5);
    assert!(Arc::ptr_eq(
        &selected,
        t.app.part_selection.as_ref().unwrap()
    ));
}

#[test]
fn context_transform_idle_q_and_m_respect_visible_images_and_faces_in_front() {
    for key in [Key::Q, Key::M] {
        let mut t = reference_move_fixture();
        if key == Key::Q {
            t.click(0.5, 0.5);
            assert!(t.app.part_selection.is_some());
        }
        let before = t.saved_scene();
        t.key(key);
        assert!(matches!(t.app.gesture, Gesture::Idle));
        close_endpoint_context(&mut t, [2.25, 0.25, 0.]);
        assert!(t.app.current_reference().is_some());
        assert!(t.app.selected.is_empty() && t.app.part_selection.is_none());
        close_endpoint_context(&mut t, [1.75, 0.25, 0.]);
        assert!(t.app.current_reference().is_none());
        assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [0, 0, 1]);
        assert_eq!(t.saved_scene(), before);
    }
}

#[test]
fn context_transform_idle_q_and_m_target_guides_and_dimensions_above_a_face() {
    for key in [Key::Q, Key::M] {
        for dimension in [true, false] {
            let mut t = annotated_square();
            t.key(Key::Space);
            regroup_shortcut(&mut t, Key::T, false);
            if key == Key::Q {
                t.click(2., 1.);
                assert!(t.app.part_selection.is_some());
            }
            let before = t.saved_scene();
            t.key(key);
            assert!(matches!(t.app.gesture, Gesture::Idle));
            if dimension {
                close_endpoint_context(&mut t, [1., 0.5, 0.]);
                assert_eq!(t.app.annotations.selected_dimensions, [0]);
                assert!(t.app.selected_guides.is_empty());
            } else {
                close_endpoint_context(&mut t, [0.25, 1., 0.]);
                assert!(t.app.selected_guides.keys().copied().eq([0]));
                assert!(t.app.annotations.selected_dimensions.is_empty());
            }
            assert!(t.app.selected.is_empty() && t.app.part_selection.is_none());
            assert_eq!(t.saved_scene(), before);
        }
    }
}
