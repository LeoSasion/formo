// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

fn discard_draft(t: &mut InputTest, draft: &str) {
    let before = t.saved_scene();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    let tool = t.app.tool;
    t.step(vec![Input::Text(draft.into())]);
    assert_eq!(t.app.value_text, draft);
    assert!(t.ctx.memory(|m| m.has_focus(Workbench::value_field_id())));
    t.key(Key::Escape);
    assert!(!t.ctx.memory(|m| m.has_focus(Workbench::value_field_id())));
    assert!(t.app.value_text.is_empty() && !t.app.value_invalid);
    assert_eq!(t.app.tool, tool);
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn room_escape_keeps_the_first_corner_offset_edge_and_pull_face() {
    let mut t = InputTest::drawing(json!([]));
    t.key(Key::R);
    t.click(0., 0.);
    t.hover([0.8, 0.6, 0.]);
    discard_draft(&mut t, "75");
    assert!(matches!(t.app.gesture, Gesture::Drawing(..)));
    t.enter("8000mm;6000mm");
    assert_eq!(t.edges().len(), 4);
    t.view(crate::viewport::CubeFace::Top);
    t.key(Key::F);
    t.click(0.1, 3.);
    discard_draft(&mut t, "35");
    assert!(matches!(t.app.gesture, Gesture::Offset { .. }));
    t.enter("+200mm");
    let base = t.edges();
    assert_eq!(base.len(), 8);
    t.key(Key::P);
    t.click(0.1, 3.);
    discard_draft(&mut t, "55");
    assert!(matches!(t.app.gesture, Gesture::Extrude { .. }));
    t.enter("+2600mm");
    discard_draft(&mut t, "2900");
    t.enter("=3*900mm");
    let walls = t.edges();
    assert_eq!(walls.len(), 24);
    assert!(walls.iter().flatten().any(|p| (p[2] - 2.7).abs() < 1e-6));
    t.history(base);
    t.reopen();
    assert_eq!(t.edges(), walls);
}

#[test]
fn circle_escape_discards_one_draft_then_the_center_and_accepts_shortcuts() {
    let mut t = InputTest::drawing(json!([]));
    t.key(Key::C);
    t.click(0., 0.);
    t.hover([0.7, 0., 0.]);
    discard_draft(&mut t, "38");
    assert!(matches!(t.app.gesture, Gesture::Drawing(..)));
    t.key(Key::Escape);
    assert!(matches!(t.app.gesture, Gesture::Idle));
    t.key(Key::L);
    assert_eq!(t.app.tool, Tool::Line);
    assert!(t.edges().is_empty());
}

#[test]
fn turn_escape_retains_the_pivot_and_arm() {
    let mut t = InputTest::drawing(json!([{"op":"rectangle","size":[2,1]}]));
    let before = t.edges();
    t.key(Key::Q);
    t.key(Key::ArrowUp);
    t.click(1., 0.5);
    t.click(2., 0.5);
    discard_draft(&mut t, "45");
    t.enter("90");
    assert!(t.edges().iter().flatten().any(|p| *p == [1.5, 1.5, 0.]));
    t.history(before);
}

#[test]
fn scale_escape_clears_rejected_text_and_reuses_the_original_grip() {
    let mut t = InputTest::drawing(json!([{"op":"rectangle","size":[4,3]}]));
    for _ in 0..3 {
        t.click(1., 1.);
    }
    t.app.run(&t.ctx, Action::MakeGroup);
    t.step(vec![]);
    let before = t.edges();
    t.key(Key::S);
    t.click(4., 1.5);
    refuse_tool_value(&mut t, "0mm");
    assert!(t.app.value_invalid);
    t.key(Key::Escape);
    assert!(t.app.value_text.is_empty() && !t.app.value_invalid);
    assert!(matches!(t.app.gesture, Gesture::Scale { .. }));
    t.enter("=1m*2");
    assert!(t.edges().iter().any(|e| e.contains(&[2., 3., 0.])));
    t.history(before);
}
