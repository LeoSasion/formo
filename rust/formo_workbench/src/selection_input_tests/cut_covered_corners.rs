// SPDX-License-Identifier: GPL-3.0-or-later
//! Compare reviewed cuts on synthetic, in-memory models with identical picks
//! except for the explicit corner rows.
use super::*;
use std::sync::Arc;

fn confirm_and_replay(t: &mut InputTest) -> serde_json::Value {
    t.app.chinese = false;
    let before = t.saved_scene();
    let pick = t.app.part_selection.as_ref().unwrap().split_owners();
    assert!(t.app.enabled(Action::Cut, &t.ctx));
    t.clipboard_key(Key::X);
    assert!(matches!(t.app.dialog, Some(actions::Dialog::Remove(_))));
    assert_eq!(t.saved_scene(), before);
    t.modal_button("Cut and delete");
    t.step(vec![]);
    let cut = t.saved_scene();
    assert_ne!(cut, before);
    assert!(t.app.selected.is_empty() && t.app.part_selection.is_none());
    let clip = t.app.current_clip().unwrap();
    assert!(clip.frozen.is_some());
    let result = json!([cut["protos"], clip.reference, clip.mesh]);
    regroup_shortcut(t, Key::Z, false);
    assert_eq!(t.saved_scene(), before);
    assert_eq!(t.app.part_selection.as_ref().unwrap().split_owners(), pick);
    regroup_shortcut(t, Key::Y, false);
    assert_eq!(t.saved_scene(), cut);
    assert!(t.app.selected.is_empty() && t.app.part_selection.is_none());
    result
}

#[test]
fn cut_covered_corners_seam_and_face_match_plain_cut_and_paste_after_redo() {
    for face in [false, true] {
        let run = |corners: bool| {
            let mut t = endpoint_clipboard_fixture();
            let original = t.saved_scene();
            t.click(if face { 0.5 } else { 1. }, 0.5);
            if corners {
                t.modified(1., 0., Modifiers::CTRL);
                t.modified(1., 1., Modifiers::CTRL);
                let counts = if face { [2, 0, 1] } else { [2, 1, 0] };
                assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), counts);
            }
            let receipt = confirm_and_replay(&mut t);
            let after = t.saved_scene();
            let faces = after["protos"][0]["faces"].as_array().unwrap();
            assert_eq!(faces.len(), 1);
            if face {
                // Cutting the left face leaves all of its edges and the right face.
                assert_eq!(faces[0], original["protos"][0]["faces"][1]);
            }
            let remaining = if face { 8 } else { 7 };
            assert_eq!(t.edges().len(), remaining);
            let added = if face { 4 } else { 1 };
            assert_eq!(t.app.current_clip().unwrap().mesh.len(), added);
            t.clipboard_key(Key::V);
            assert!(t.app.paste_pending);
            t.click(4., 0.);
            t.step(vec![]);
            let pasted = t.saved_scene();
            assert_eq!(t.edges().len(), remaining + added);
            assert_eq!(pasted["protos"][0], after["protos"][0]);
            t.reopen();
            assert_eq!(t.saved_scene(), pasted);
            (receipt, pasted["protos"].clone())
        };
        assert_eq!(run(false), run(true));
    }
}

#[test]
fn cut_covered_corners_outer_and_hole_vertices_preserve_the_inset() {
    let run = |corners: bool| {
        let mut t = InputTest::drawing(json!([{"op":"build_mesh","mesh":{
            "points":[[0,0,0],[4,0,0],[4,4,0],[0,4,0],[1,1,0],[3,1,0],[3,3,0],[1,3,0]],
            "faces":[[[0,1,2,3],[7,6,5,4]],[[4,5,6,7]]]
        }}]));
        let original = t.saved_scene();
        t.click(0.5, 2.);
        if corners {
            t.modified(0., 0., Modifiers::CTRL);
            t.modified(1., 1., Modifiers::CTRL);
            assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [2, 0, 1]);
        }
        let receipt = confirm_and_replay(&mut t);
        assert_eq!(t.edges().len(), 8);
        assert_eq!(t.app.current_clip().unwrap().mesh.len(), 8);
        let cut = t.saved_scene();
        assert_eq!(
            cut["protos"][0]["faces"],
            json!([original["protos"][0]["faces"][1]])
        );
        t.reopen();
        assert_eq!(t.saved_scene(), cut);
        receipt
    };
    assert_eq!(run(false), run(true));
}

#[test]
fn cut_covered_corners_cancel_and_stale_review_preserve_the_previous_clip() {
    let mut t = InputTest::new();
    t.app.chinese = false;
    t.click(2.5, 0.5);
    t.clipboard_key(Key::C);
    let old = t.app.current_clip().unwrap().frozen.clone().unwrap();
    t.click(0.5, 0.5);
    t.modified(1., 1., Modifiers::CTRL);
    let before = t.saved_scene();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    let unchanged = |t: &InputTest| {
        assert_eq!(t.saved_scene(), before);
        assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
        assert!(t.app.dialog.is_none() && t.app.pending_cut.is_none());
        assert!(Arc::ptr_eq(
            &old,
            t.app.current_clip().unwrap().frozen.as_ref().unwrap()
        ));
    };
    t.clipboard_key(Key::X);
    t.modal_button("Cancel");
    t.step(vec![]);
    unchanged(&t);
    t.clipboard_key(Key::X);
    let Some(actions::Dialog::Remove(mut stale)) = t.app.dialog.take() else {
        panic!("expected cut review");
    };
    // Same owner, same face, same projected removal. The approved pick
    // still cannot follow a change of explicitly selected corner.
    t.time += 0.8;
    t.modified(1., 1., Modifiers::CTRL | Modifiers::SHIFT);
    t.modified(0., 0., Modifiers::CTRL);
    let now = t.app.part_selection.clone().unwrap();
    assert_eq!(now.counts(), [1, 0, 1]);
    t.app.submit_removal(&t.ctx, &mut stale);
    t.step(vec![]);
    unchanged(&t);
    assert!(Arc::ptr_eq(&now, t.app.part_selection.as_ref().unwrap()));
}

fn refuse(t: &mut InputTest) {
    let before = t.saved_scene();
    let pick = t.app.part_selection.clone().unwrap();
    assert!(pick.parts().any(|p| !p.vertices.is_empty()));
    assert!(!t.app.enabled(Action::Cut, &t.ctx));
    t.clipboard_key(Key::X);
    assert!(t.app.dialog.is_none() && t.app.pending_cut.is_none());
    assert!(Arc::ptr_eq(&pick, t.app.part_selection.as_ref().unwrap()));
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn cut_covered_corners_rejects_outside_points_complete_owners_and_extra_rows() {
    let mut t = endpoint_copy_pick(true, true);
    t.modified(2., 0., Modifiers::CTRL);
    assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [2, 0, 1]);
    refuse(&mut t);

    let mut t = InputTest::drawing(json!([{"op":"rectangle","size":[1,1]}]));
    t.click(0.5, 0.5);
    t.click(0.5, 0.5);
    t.modified(1., 1., Modifiers::CTRL);
    assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [1, 4, 1]);
    refuse(&mut t);

    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","size":[1,1]},
        {"op":"add_guide","point":[0.25,0.25,0]}
    ]));
    t.click(0.5, 0.5);
    t.modified(1., 1., Modifiers::CTRL);
    t.modified(0.25, 0.25, Modifiers::CTRL);
    assert_eq!(t.app.selected_guides.len(), 1);
    refuse(&mut t);

    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","size":[1,1]},
        {"op":"rectangle","origin":[2,0,0],"size":[1,1]}
    ]));
    t.click(0.5, 0.5);
    t.modified(1., 1., Modifiers::CTRL);
    t.modified(2.5, 0.5, Modifiers::CTRL);
    assert_eq!(t.app.selected.len(), 2);
    refuse(&mut t);
}

#[test]
fn cut_covered_corners_rejects_open_group_and_shared_definition() {
    let mut t = open_mixed_group(false);
    t.time += 0.8;
    t.click(0.5, 0.5);
    t.modified(1., 1., Modifiers::CTRL);
    assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [1, 0, 1]);
    refuse(&mut t);

    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","as":"panel","size":[1,1]},
        {"op":"make_component","target":{"ref":"panel"}},
        {"op":"instance","target":{"ref":"panel"},"origin":[2,0,0]}
    ]));
    t.click(2.5, 0.5);
    t.click(2.5, 0.5);
    assert_eq!(t.app.edit_instances, Some(2));
    t.time += 0.8;
    t.click(2.5, 0.5);
    t.modified(2., 1., Modifiers::CTRL);
    assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [1, 0, 1]);
    refuse(&mut t);
}

#[test]
fn cut_covered_corners_review_distinguishes_cut_from_direct_vertex_deletion() {
    for key in [Key::X, Key::Delete] {
        let mut t = endpoint_copy_pick(true, true);
        t.app.chinese = false;
        let before = t.saved_scene();
        if key == Key::X {
            t.clipboard_key(key);
        } else {
            t.key(key);
        }
        let mut text = String::new();
        for _ in 0..3 {
            let out = t
                .ctx
                .run(egui::RawInput::default(), |ctx| t.app.dialogs(ctx));
            text = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n");
        }
        if key == Key::X {
            assert!(text.contains("0 points · 0 edges · 1 face"), "{text}");
            assert!(text.contains("1 additional vertex"), "{text}");
            assert!(text.contains("will not be deleted separately"), "{text}");
        } else {
            assert!(text.contains("1 point · 0 edges · 1 face"), "{text}");
            assert!(text.contains("incident edges and faces"), "{text}");
            assert!(!text.contains("will not be deleted separately"));
        }
        t.modal_button("Cancel");
        t.step(vec![]);
        assert_eq!(t.saved_scene(), before);
    }
}

#[test]
fn cut_covered_corners_undo_keeps_the_last_vertex_as_the_move_base() {
    let mut t = endpoint_clipboard_fixture();
    t.app.chinese = false;
    t.click(0.5, 0.5);
    t.modified(1., 0., Modifiers::CTRL);
    let lower = t.app.part_selection.as_ref().unwrap().grip.anchor;
    t.modified(1., 1., Modifiers::CTRL);
    let original = t.app.part_selection.clone().unwrap();
    assert_eq!(original.counts(), [2, 0, 1]);
    let hit = original.grip.anchor;
    assert_eq!(lower.position, [1., 0., 0.]);
    assert_eq!(hit.position, [1., 1., 0.]);
    assert_ne!(lower.position, hit.position);
    let before = t.saved_scene();
    t.clipboard_key(Key::X);
    assert_eq!(t.saved_scene(), before);
    t.modal_button("Cut and delete");
    t.step(vec![]);
    assert_ne!(t.saved_scene(), before);
    regroup_shortcut(&mut t, Key::Z, false);
    assert_eq!(t.saved_scene(), before);
    let restored = t.app.part_selection.as_ref().unwrap();
    assert_eq!(restored.split_owners(), original.split_owners());
    assert_eq!(restored.grip.anchor.position, hit.position);
    assert_eq!(restored.grip.anchor.normal, hit.normal);
    t.key(Key::M);
    let Gesture::MoveLinked { grip, .. } = &t.app.gesture else {
        panic!("M did not bind to the restored face and its corners");
    };
    assert_eq!(grip.anchor.position, hit.position);
    assert_eq!(grip.anchor.normal, hit.normal);
    assert_eq!(t.saved_scene(), before);
}
