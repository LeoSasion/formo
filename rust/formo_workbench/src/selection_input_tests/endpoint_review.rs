// SPDX-License-Identifier: GPL-3.0-or-later
//! Inspect the proposed scope only. No test here accepts a removal.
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
        (0., [2, 4, 1], "1 points · 4 edges"),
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
        assert!(text.contains("1 points"), "{case}: {text}");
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
        assert!(text.contains("1 points · 4 edges"), "{text}");
        assert!(!text.contains("Entire group member"), "{text}");
        assert!(!text.contains("Delete entire group"), "{text}");
        t.modal_button("Cancel");
        assert_eq!(t.saved_scene(), before);
    }
}
