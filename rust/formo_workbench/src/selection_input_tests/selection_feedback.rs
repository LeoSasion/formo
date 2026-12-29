// SPDX-License-Identifier: GPL-3.0-or-later
//! Keyboard and viewport routes must describe the same selection.
use super::*;
use std::sync::Arc;

fn state(t: &InputTest) -> serde_json::Value {
    json!([
        t.app.modeling.revision(),
        t.app.can_undo,
        t.app.can_redo,
        t.app.dirty,
        t.app.python_console.edit_ids,
        t.saved_scene()
    ])
}

fn blocked(t: &mut InputTest, key: Key) {
    let before = state(t);
    let selected = t.app.selected.clone();
    let rows = t.app.part_selection.clone().unwrap();
    let copy = key == Key::C;
    let action = if copy { Action::Copy } else { Action::Cut };
    assert!(!t.app.enabled(action, &t.ctx));
    t.app.command_notice = None;
    t.clipboard_key(key);
    assert_eq!(state(t), before);
    assert_eq!(t.app.selected, selected);
    assert!(Arc::ptr_eq(t.app.part_selection.as_ref().unwrap(), &rows));
    assert!(t.app.dialog.is_none() && t.app.pending_cut.is_none() && t.app.confirm.is_none());
    assert!(!t.app.paste_pending);
    let (expires, notice) = t
        .app
        .command_notice
        .as_ref()
        .expect("explain rejected shortcut");
    assert!(*expires > t.time);
    let (reason, effect) = match (t.app.chinese, copy) {
        (false, true) => ("vertex", "clipboard was cleared"),
        (false, false) => ("vertices", "clipboard is unchanged"),
        (true, true) => ("顶点", "已清空内部几何剪贴板"),
        (true, false) => ("顶点", "内部几何剪贴板内容未变"),
    };
    assert!(
        notice.contains(reason) && notice.contains(effect),
        "{notice}"
    );
}

#[test]
fn selection_feedback_unrelated_vertex_explains_clearing_a_previous_copy() {
    for chinese in [false, true] {
        let mut t = InputTest::new();
        t.app.chinese = chinese;
        t.click(2.5, 0.5);
        t.clipboard_key(Key::C);
        assert!(t.app.current_clip().is_some());
        t.time += 0.8;
        t.click(0.5, 0.5);
        t.modified(2., 1., Modifiers::CTRL);
        assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [1, 0, 1]);
        blocked(&mut t, Key::C);
        assert!(t.app.clip.is_none() && !t.app.enabled(Action::Paste, &t.ctx));
        t.clipboard_key(Key::V);
        assert!(!t.app.paste_pending);
    }
}

#[test]
fn selection_feedback_covered_corner_copies_and_cancelled_cut_keeps_the_frozen_clip() {
    for face in [false, true] {
        let mut t = endpoint_copy_pick(face, true);
        t.app.chinese = face;
        assert!(t.app.enabled(Action::Copy, &t.ctx));
        t.clipboard_key(Key::C);
        let saved = t.app.current_clip().unwrap().frozen.clone().unwrap();
        let before = state(&t);
        let rows = t.app.part_selection.clone().unwrap();
        assert!(t.app.enabled(Action::Cut, &t.ctx));
        t.clipboard_key(Key::X);
        assert!(matches!(t.app.dialog, Some(actions::Dialog::Remove(_))));
        t.dialog_key(Key::Escape, None);
        t.step(vec![]);
        assert_eq!(state(&t), before);
        assert!(t.app.pending_cut.is_none());
        assert!(Arc::ptr_eq(t.app.part_selection.as_ref().unwrap(), &rows));
        assert!(Arc::ptr_eq(
            &saved,
            t.app.current_clip().unwrap().frozen.as_ref().unwrap()
        ));
        t.clipboard_key(Key::V);
        assert!(t.app.paste_pending);
        t.key(Key::Escape);
        assert!(!t.app.paste_pending);
        assert_eq!(state(&t), before);

        let mut unrelated = endpoint_copy_pick(face, false);
        unrelated.app.chinese = face;
        blocked(&mut unrelated, Key::X);
    }
}

fn context_clear(t: &mut InputTest, point: [f32; 3]) {
    let id = egui::Id::new("qa-context-clear-selection");
    t.ctx.data_mut(|d| d.remove::<egui::Pos2>(id));
    let pos = t.app.viewport.replay_position(point).unwrap();
    t.step(vec![Input::PointerMoved(pos)]);
    t.step(
        [true, false]
            .map(|pressed| Input::PointerButton {
                pos,
                pressed,
                button: PointerButton::Secondary,
                modifiers: Modifiers::NONE,
            })
            .to_vec(),
    );
    t.step(vec![]);
    t.step(vec![]);
    let target = t
        .ctx
        .data(|d| d.get_temp::<egui::Pos2>(id))
        .expect("clear selection in the viewport menu");
    t.step(vec![Input::PointerMoved(target)]);
    for pressed in [true, false] {
        t.step(vec![Input::PointerButton {
            pos: target,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        }]);
    }
    t.step(vec![]);
}

fn cleared(t: &InputTest) {
    assert!(t.app.selected.is_empty() && t.app.hidden_selection.is_empty());
    assert!(t.app.part_selection.is_none() && t.app.focused_object.is_none());
    assert!(t.app.command_notice.is_none() && t.app.array_seed.is_none());
    assert!(!t.app.enabled(Action::SelectNone, &t.ctx));
    assert!(t.app.dialog.is_none() && t.app.confirm.is_none());
}

#[test]
fn selection_feedback_context_and_ctrl_t_clear_mixed_rows_inside_the_same_group() {
    let mut t = open_mixed_group(false);
    assert_eq!(t.app.python_console.edit_ids.len(), 1);
    let before = state(&t);
    for menu in [false, true] {
        t.time += 0.8;
        t.click(1., 0.5);
        t.modified(2.5, 0.5, Modifiers::CTRL);
        assert_eq!(t.app.selected.len(), 2);
        let pick = t.app.part_selection.as_ref().unwrap();
        assert_eq!(pick.counts(), [0, 1, 0]);
        assert!(pick.parts().any(|p| p.closed()));
        if menu {
            context_clear(&mut t, [1., 0., 0.]);
        } else {
            regroup_shortcut(&mut t, Key::T, false);
        }
        cleared(&t);
        assert_eq!(state(&t), before);
    }
}

#[test]
fn selection_feedback_group_edge_and_unrelated_corner_keep_the_scope_and_clip_on_cut() {
    let mut t = open_mixed_group(false);
    assert_eq!(t.app.python_console.edit_ids.len(), 1);
    t.time += 0.8;
    t.click(0.5, 0.5);
    t.clipboard_key(Key::C);
    let old = t.app.current_clip().unwrap().frozen.clone().unwrap();
    t.time += 0.8;
    t.click(1., 0.5);
    t.modified(0., 1., Modifiers::CTRL);
    assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [1, 1, 0]);
    let before = state(&t);
    blocked(&mut t, Key::X);
    assert!(Arc::ptr_eq(
        &old,
        t.app.current_clip().unwrap().frozen.as_ref().unwrap()
    ));
    blocked(&mut t, Key::C);
    assert!(t.app.clip.is_none());
    regroup_shortcut(&mut t, Key::T, false);
    cleared(&t);
    assert_eq!(state(&t), before);
}

#[test]
fn selection_feedback_context_clears_a_face_and_the_blocked_copy_notice() {
    for chinese in [true, false] {
        let mut t = endpoint_copy_pick(true, false);
        t.app.chinese = chinese;
        let before = state(&t);
        blocked(&mut t, Key::C);
        context_clear(&mut t, [0.5, 0.5, 0.]);
        cleared(&t);
        assert_eq!(state(&t), before);
    }
}

#[test]
fn selection_feedback_ctrl_t_retires_the_array_seed_without_consuming_a_history_entry() {
    let mut t = InputTest::new();
    t.click(0.5, 0.5);
    t.copy_move("0,6m,0");
    let first = t.saved_scene();
    t.enter("3x");
    let array = t.saved_scene();
    assert_eq!(t.app.selected.len(), 3);
    assert!(t.app.array_seed.is_some());
    let before = state(&t);
    regroup_shortcut(&mut t, Key::T, false);
    cleared(&t);
    assert_eq!(state(&t), before);
    regroup_shortcut(&mut t, Key::Z, false);
    assert_eq!(t.saved_scene(), first);
    regroup_shortcut(&mut t, Key::Y, false);
    assert_eq!(t.saved_scene(), array);
}
