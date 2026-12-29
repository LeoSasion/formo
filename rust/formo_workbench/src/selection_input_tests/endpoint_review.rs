// SPDX-License-Identifier: GPL-3.0-or-later
//! The original review cases inspect or cancel the proposal. The undo cases
//! below confirm each scope explicitly on synthetic, in-memory documents.
use super::*;
use std::sync::Arc;

fn group(count: usize, depth: usize) -> InputTest {
    let mut t = InputTest::drawing(json!(
        (0..count)
            .map(|i| json!({"op":"rectangle","size":[1,1],"origin":[i*2,0,0]}))
            .collect::<Vec<_>>()
    ));
    for _ in 0..depth {
        t.app.run(&t.ctx, Action::SelectAll);
        t.app.run(&t.ctx, Action::MakeGroup);
        t.step(vec![]);
        t.app.run(&t.ctx, Action::EnterGroup);
        t.step(vec![]);
    }
    assert_eq!(t.app.python_console.edit_ids.len(), depth);
    t.time += 0.8;
    t.click(0.5, 0.5);
    t.click(0.5, 0.5);
    t.modified(1., 1., Modifiers::CTRL);
    assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [1, 4, 1]);
    t
}

fn review_text(t: &mut InputTest) -> String {
    let mut frame = || {
        t.time += 0.06;
        t.ctx.run(
            egui::RawInput {
                time: Some(t.time),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(920., 650.),
                )),
                ..Default::default()
            },
            |ctx| t.app.dialogs(ctx),
        )
    };
    let _ = frame();
    let _ = frame();
    frame()
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(text) => Some(text.galley.text()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn endpoint_review_complete_member_and_partial_neighbor_keep_the_original_pick() {
    // A separate vertex in the other member does not change this one's extent.
    for (y, counts, summary) in [
        (0.5, [1, 5, 1], "0 points · 5 edges"),
        (0., [2, 4, 1], "1 point · 4 edges"),
    ] {
        let mut t = group(2, 1);
        t.modified(2., y, Modifiers::CTRL);
        let original = t.app.part_selection.clone().unwrap();
        assert_eq!(original.counts(), counts);
        let before = t.saved_scene();
        assert!(!t.app.enabled(Action::Cut, &t.ctx));
        t.key(Key::Delete);
        let text = review_text(&mut t);
        assert!(text.contains("Entire group member"), "{text}");
        assert!(text.contains("Selected elements"), "{text}");
        assert!(text.contains(summary), "{text}");
        assert!(!text.contains("Delete entire group"));
        t.modal_button("Cancel");
        assert!(Arc::ptr_eq(
            &original,
            t.app.part_selection.as_ref().unwrap()
        ));
        assert_eq!(t.saved_scene(), before);
    }
}

#[test]
fn endpoint_review_stale_identical_pick_cancels_the_review() {
    let mut t = group(1, 1);
    let before = t.saved_scene();
    t.key(Key::Delete);
    assert!(review_text(&mut t).contains("Delete entire group"));
    // Same IDs and revision but a new selection identity.
    let original = t.app.part_selection.as_deref().unwrap().clone();
    t.app.part_selection = Some(Arc::new(original));
    let _ = review_text(&mut t);
    assert!(t.app.dialog.is_none());
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn endpoint_review_partial_or_invalid_rows_do_not_offer_a_whole_member() {
    for case in ["partial", "duplicate", "outside"] {
        let mut t = group(1, 1);
        let before = t.saved_scene();
        match case {
            "partial" => t.modified(0., 0.5, Modifiers::CTRL | Modifiers::SHIFT),
            "duplicate" => {
                let p = Arc::make_mut(t.app.part_selection.as_mut().unwrap());
                p.edges[0] = p.edges[1];
            }
            _ => {
                let p = Arc::make_mut(t.app.part_selection.as_mut().unwrap());
                p.vertices[0].0 = usize::MAX;
            }
        }
        t.app.run(&t.ctx, Action::Delete);
        let text = review_text(&mut t);
        assert!(text.contains("Selected elements"), "{case}: {text}");
        assert!(!text.contains("Entire group member"), "{case}: {text}");
        assert!(!text.contains("Delete entire group"), "{case}: {text}");
        assert!(text.contains("1 point"), "{case}: {text}");
        t.modal_button("Cancel");
        assert_eq!(t.saved_scene(), before);
    }
}

#[test]
fn endpoint_review_last_member_requires_a_separate_group_review() {
    let mut t = group(1, 1);
    let before = t.saved_scene();
    t.key(Key::Delete);
    let text = review_text(&mut t);
    assert!(text.contains("Delete entire group"), "{text}");
    t.dialog_key(Key::Escape, None);
    assert_eq!(t.app.python_console.edit_ids.len(), 1);
    assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [1, 4, 1]);
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn endpoint_review_only_child_does_not_extend_to_the_parent() {
    let mut t = group(1, 2);
    let before = t.saved_scene();
    t.app.run(&t.ctx, Action::Delete);
    assert!(t.app.dialog.is_none());
    let error = t.app.error.take();
    assert!(
        error.as_deref().is_some_and(|s| s.contains("parent")),
        "{error:?}"
    );
    assert_eq!(t.app.python_console.edit_ids.len(), 2);
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn endpoint_review_eraser_and_shared_definition_keep_the_point() {
    for shared in [false, true] {
        let mut t = if shared {
            let mut t = InputTest::drawing(json!([
                {"op":"rectangle","as":"leaf","size":[1,1]},
                {"op":"make_component","target":{"ref":"leaf"}},
                {"op":"instance","target":{"ref":"leaf"},"origin":[2,0,0]}
            ]));
            t.click(0.5, 0.5);
            t.app.run(&t.ctx, Action::EnterGroup);
            t.step(vec![]);
            assert!(t.app.edit_instances.is_some());
            t.time += 0.8;
            t.click(0.5, 0.5);
            t.click(0.5, 0.5);
            t.modified(1., 1., Modifiers::CTRL);
            t
        } else {
            let mut t = group(1, 1);
            t.app.tool = Tool::Erase;
            t
        };
        let before = t.saved_scene();
        assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [1, 4, 1]);
        t.app.request_removal();
        let text = review_text(&mut t);
        assert!(text.contains("1 point · 4 edges"), "{text}");
        assert!(!text.contains("Entire group member"), "{text}");
        assert!(!text.contains("Delete entire group"), "{text}");
        t.modal_button("Cancel");
        assert_eq!(t.saved_scene(), before);
    }
}

// Confirmed removals. A covered corner is omitted from the destructive
// command, but is still part of the selection that preceded the command.
fn confirm_delete(t: &mut InputTest, button: &str, summary: &str) {
    let original = t.app.part_selection.clone().unwrap();
    let before = t.saved_scene();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    t.app.chinese = false;
    t.key(Key::Delete);
    let text = review_text(t);
    assert!(text.contains(summary), "{text}");
    assert!(text.contains(button), "{text}");
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    assert_eq!(t.saved_scene(), before);
    assert!(Arc::ptr_eq(
        &original,
        t.app.part_selection.as_ref().unwrap()
    ));
    t.modal_button(button);
    t.step(vec![]);
    assert_ne!(t.saved_scene(), before, "{:?}", t.app.error);
    assert!(t.app.selected.is_empty() && t.app.part_selection.is_none());
}

fn redo_and_reopen(t: &mut InputTest, path: &[String], removed: &serde_json::Value) {
    regroup_shortcut(t, Key::Y, false);
    assert_eq!(t.app.python_console.edit_ids, path);
    assert!(t.app.selected.is_empty() && t.app.part_selection.is_none());
    assert_eq!(&t.saved_scene(), removed);
    t.reopen();
    assert_eq!(&t.saved_scene(), removed);
}

fn check_member_history(mut t: InputTest, summary: &str, remaining_edges: usize) {
    let scope = t.app.python_console.edit_ids.clone();
    let original = t.app.part_selection.clone().unwrap();
    let before = t.saved_scene();
    let survivor = if remaining_edges == 4 {
        // Only the untouched rectangle survives.
        t.app
            .objects
            .iter()
            .find(|o| !t.app.selected.contains(&o.id))
            .unwrap()
            .id
            .clone()
    } else {
        // The last Ctrl-click selected a single edge or point on the sibling.
        original.id.clone()
    };
    confirm_delete(&mut t, "Confirm deletion", summary);
    assert_eq!(t.app.python_console.edit_ids, scope);
    assert_eq!(t.app.objects.len(), 1);
    assert_eq!(t.app.objects[0].id, survivor);
    let removed = t.saved_scene();
    let edges = t.edges();
    assert_eq!(edges.len(), remaining_edges);
    assert!(edges.iter().flatten().all(|p| p[0] >= 2.));
    if remaining_edges == 4 {
        let old = member_proto_index(&before, &survivor);
        let new = member_proto_index(&removed, &survivor);
        assert_eq!(removed["protos"][new], before["protos"][old]);
    } else {
        // Both picks remove the left edge. Only the lower-left corner
        // also removes the bottom edge. Edge order and direction may vary.
        let expected = [
            [[2., 1., 0.], [3., 1., 0.]],
            [[3., 0., 0.], [3., 1., 0.]],
            [[2., 0., 0.], [3., 0., 0.]],
        ];
        for &[a, b] in &expected[..remaining_edges] {
            assert!(
                edges.contains(&[a, b]) || edges.contains(&[b, a]),
                "{edges:?}"
            );
        }
    }
    regroup_shortcut(&mut t, Key::Z, false);
    assert_eq!(t.app.python_console.edit_ids, scope);
    assert_eq!(t.saved_scene(), before);
    let restored = t.app.part_selection.as_ref().unwrap();
    assert!(restored.matches(&t.app.selected));
    assert_eq!(restored.split_owners(), original.split_owners());
    assert_eq!(restored.motion_targets(), original.motion_targets());
    redo_and_reopen(&mut t, &scope, &removed);
}

#[test]
fn endpoint_review_undo_member_with_a_covered_corner_leaves_its_sibling() {
    check_member_history(group(2, 1), "0 points · 4 edges · 1 face", 4);
}

#[test]
fn endpoint_review_undo_neighbor_edge_or_vertex_keeps_its_own_scope() {
    for (y, counts, summary, remaining) in [
        (0.5, [1, 5, 1], "0 points · 5 edges · 1 face", 3),
        (0., [2, 4, 1], "1 point · 4 edges · 1 face", 2),
    ] {
        let mut t = group(2, 1);
        t.modified(2., y, Modifiers::CTRL);
        assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), counts);
        check_member_history(t, summary, remaining);
    }
}

#[test]
fn endpoint_review_undo_two_complete_members_restores_both_corners() {
    let mut t = group(3, 1);
    t.modified(2.5, 0.5, Modifiers::CTRL);
    t.modified(2.5, 0.5, Modifiers::CTRL);
    t.modified(2., 0., Modifiers::CTRL);
    assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [2, 8, 2]);
    check_member_history(t, "0 points · 8 edges · 2 faces", 4);
}

#[test]
fn endpoint_review_undo_closed_subgroup_stays_whole_next_to_local_rows() {
    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","size":[1,1]},
        {"op":"rectangle","origin":[2,0,0],"size":[1,1]},
        {"op":"rectangle","origin":[4,0,0],"size":[1,1]}
    ]));
    for _ in 0..3 {
        t.click(2.5, 0.5);
    }
    regroup_shortcut(&mut t, Key::G, false);
    t.app.run(&t.ctx, Action::SelectAll);
    regroup_shortcut(&mut t, Key::G, false);
    t.app.run(&t.ctx, Action::EnterGroup);
    t.step(vec![]);
    t.time += 0.8;
    t.click(0.5, 0.5);
    t.click(0.5, 0.5);
    t.modified(1., 1., Modifiers::CTRL);
    t.modified(2.5, 0.5, Modifiers::CTRL);
    let pick = t.app.part_selection.as_ref().unwrap();
    assert_eq!(pick.counts(), [1, 4, 1]);
    assert_eq!(pick.split_owners().0.len(), 1);
    check_member_history(t, "0 points · 4 edges · 1 face", 4);
}

#[test]
fn endpoint_review_undo_last_member_restores_only_the_group_in_its_parent() {
    for nested in [false, true] {
        let mut t = if nested {
            open_mixed_group(false)
        } else {
            mixed_closed_selection(false, false, 0.5)
        };
        let parent = t.app.python_console.edit_ids.clone();
        t.app.run(&t.ctx, Action::SelectNone);
        t.time += 0.8;
        t.click(2.5, 0.5);
        let group_id = t.app.selected.clone();
        assert_eq!(group_id.len(), 1);
        t.app.run(&t.ctx, Action::EnterGroup);
        t.step(vec![]);
        assert_eq!(t.app.python_console.edit_ids.last(), group_id.first());
        t.time += 0.8;
        t.click(2.5, 0.5);
        t.click(2.5, 0.5);
        t.modified(3., 1., Modifiers::CTRL);
        assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [1, 4, 1]);
        let before = t.saved_scene();
        confirm_delete(&mut t, "Delete entire group", "Current group");
        assert_eq!(t.app.python_console.edit_ids, parent);
        let removed = t.saved_scene();
        assert_eq!(t.edges().len(), 4);
        assert!(t.edges().iter().flatten().all(|p| p[0] <= 1.));
        regroup_shortcut(&mut t, Key::Z, false);
        assert_eq!(t.saved_scene(), before);
        assert_eq!(t.app.python_console.edit_ids, parent);
        assert_eq!(t.app.selected, group_id);
        assert!(t.app.part_selection.is_none());
        assert!(t.app.enabled(Action::Explode, &t.ctx));
        redo_and_reopen(&mut t, &parent, &removed);
    }
}

#[test]
fn endpoint_review_undo_keeps_primary_member_and_move_hit() {
    let mut t = group(2, 1);
    t.modified(2., 0.5, Modifiers::CTRL);
    let original = t.app.part_selection.clone().unwrap();
    assert_eq!(original.counts(), [1, 5, 1]);
    let hit = original.grip.anchor;
    assert!(glam::DVec3::from(hit.position).distance(glam::DVec3::new(2., 0.5, 0.)) < 0.00005);
    let before = t.saved_scene();
    confirm_delete(&mut t, "Confirm deletion", "0 points · 5 edges · 1 face");
    regroup_shortcut(&mut t, Key::Z, false);
    let restored = t.app.part_selection.as_ref().unwrap();
    assert_eq!(restored.ids(), original.ids());
    assert_eq!(t.app.selected, original.ids());
    assert_eq!(restored.split_owners(), original.split_owners());
    for (a, b) in restored.parts().zip(original.parts()) {
        assert_eq!(a.grip.anchor.position, b.grip.anchor.position);
        assert_eq!(a.grip.anchor.normal, b.grip.anchor.normal);
    }
    t.key(Key::M);
    let Gesture::MoveLinked { grip, .. } = &t.app.gesture else {
        panic!("M did not bind to the restored member selection");
    };
    assert_eq!(grip.anchor.position, hit.position);
    assert_eq!(grip.anchor.normal, hit.normal);
    assert_eq!(t.saved_scene(), before);
}
