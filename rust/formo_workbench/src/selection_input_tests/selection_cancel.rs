// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn selection_escape_cancels_only_the_box_and_ignores_its_release() {
    for (inside, before_motion, same_frame) in [
        (false, true, false),
        (false, false, false),
        (true, false, false),
        (true, false, true),
    ] {
        let mut t = InputTest::drawing(json!([{"op":"rectangle","size":[4,3]}]));
        if inside {
            t.app.run(&t.ctx, Action::SelectAll);
            t.app.run(&t.ctx, Action::MakeGroup);
            t.step(vec![]);
            t.app.run(&t.ctx, Action::EnterGroup);
            t.step(vec![]);
            assert_eq!(t.app.edit_path.len(), 1);
        }
        t.click(0., 1.5);
        let path = t.app.edit_path.clone();
        let edge = t.app.part_selection.as_ref().unwrap().edges.clone();
        assert_eq!(edge.len(), 1);
        let revision = t.app.modeling.revision().unwrap().to_owned();
        let [a, b] =
            [[2., 1., 0.], [4.1, 2., 0.]].map(|p| t.app.viewport.replay_position(p).unwrap());
        let (start, end) = if inside { (b, a) } else { (a, b) };
        let mut events = InputTest::modified_block_events(start, end, Modifiers::NONE);
        let release = events.pop().unwrap();
        let motion = events.pop().unwrap();
        if before_motion {
            t.step(events);
        } else if same_frame {
            t.step(events);
            t.step(vec![motion]);
        } else {
            events.push(motion);
            t.step(events);
        }
        assert!(t.app.viewport.has_model_press());
        if same_frame {
            t.step(vec![escape_down(), release]);
        } else {
            t.key(Key::Escape);
            t.step(vec![]);
            assert_eq!(t.app.edit_path, path);
            assert_eq!(t.app.part_selection.as_ref().map(|p| &p.edges), Some(&edge));
            t.step(vec![Input::PointerMoved(end), release]);
        }
        assert_eq!(t.app.edit_path, path);
        assert_eq!(t.app.part_selection.as_ref().map(|p| &p.edges), Some(&edge));
        t.click(2., 1.5);
        assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [0, 0, 1]);
        assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    }
}

#[test]
fn selection_double_click_group_uses_release_before_moving_to_another_instance() {
    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","size":[1,1]},
        {"op":"rectangle","as":"peer","origin":[2,0,0],"size":[1,1]},
        {"op":"make_component","target":{"ref":"peer"}}
    ]));
    for _ in 0..3 {
        t.click(0.5, 0.5);
    }
    t.app.run(&t.ctx, Action::MakeGroup);
    t.step(vec![]);
    t.time += 0.8;
    t.click(2.5, 0.5);
    t.click(0.5, 0.5);
    assert!(t.app.edit_path.is_empty());
    let group = t.app.selected.clone();
    assert_eq!(group.len(), 1);
    let mut second = t.pointer_events([0.5, 0.5, 0.], Modifiers::NONE);
    let peer = t.app.viewport.replay_position([2.5, 0.5, 0.]).unwrap();
    second.push(Input::PointerMoved(peer));
    t.step(second);
    assert_eq!(t.app.python_console.edit_ids, group);
}

fn escape_down() -> Input {
    Input::Key {
        key: Key::Escape,
        physical_key: Some(Key::Escape),
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

fn escape_placement(paste: bool) {
    for (split_press, split_release) in [(false, false), (false, true), (true, false), (true, true)]
    {
        let mut t = InputTest::drawing(json!([
            {"op":"rectangle","size":[1,1]},
            {"op":"box","origin":[4,0,0],"size":[1,1,1]}
        ]));
        t.click(0.5, 0.5);
        let selected = t.app.selected.clone();
        assert_eq!(selected.len(), 1);
        let before = t.saved_scene();
        let revision = t.app.modeling.revision().unwrap().to_owned();
        let point = if paste {
            t.clipboard_key(Key::C);
            t.clipboard_key(Key::V);
            assert!(t.app.paste_pending);
            [2., 0., 0.]
        } else {
            t.app.run(&t.ctx, Action::Section);
            assert!(matches!(
                t.app.annotation_viewport_tool(),
                Some(crate::viewport::ViewportTool::Section { .. })
            ));
            [4.5, 0.5, 1.]
        };
        assert_eq!(t.app.tool, Tool::Select);
        let mut events = t.pointer_events(point, Modifiers::NONE);
        let release = events.pop().unwrap();
        if split_press {
            t.step(std::mem::take(&mut events));
        }
        events.push(escape_down());
        if split_release {
            t.step(std::mem::take(&mut events));
        }
        events.push(release);
        t.step(events);
        assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
        assert_eq!(t.saved_scene(), before);
        assert!(!t.app.paste_pending && t.app.annotation_viewport_tool().is_none());
        assert_eq!(t.app.selected, selected);
        assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [0, 0, 1]);
    }
}

#[test]
fn selection_escape_cancels_section_placement_before_mouse_up() {
    escape_placement(false);
}

#[test]
fn selection_escape_cancels_paste_before_mouse_up() {
    escape_placement(true);
}

fn check_fresh_edge_clicks(t: &mut InputTest) {
    for click in 0..=2 {
        if click != 0 {
            t.click(1., 0.5);
        }
        let part = t.app.part_selection.as_ref().unwrap();
        assert_eq!(part.edges, [0]);
        if click == 2 {
            assert_eq!(part.faces, [0, 1]);
        } else {
            assert!(
                part.faces.is_empty(),
                "unexpected expansion at click {click}"
            );
        }
    }
}

#[test]
fn selection_cancelled_box_restarts_edge_clicks() {
    let mut t = InputTest::new();
    t.click(1., 0.5);
    let [a, b] =
        [[1.3, 0.2, 0.], [1.8, 0.8, 0.]].map(|p| t.app.viewport.replay_position(p).unwrap());
    let mut events = InputTest::modified_block_events(a, b, Modifiers::NONE);
    let release = events.pop().unwrap();
    t.step(events);
    t.step(vec![escape_down(), release]);
    check_fresh_edge_clicks(&mut t);
}

fn grouped_panel() -> InputTest {
    let mut t = InputTest::drawing(json!([{"op":"rectangle","size":[4,3]}]));
    t.app.run(&t.ctx, Action::SelectAll);
    t.app.run(&t.ctx, Action::MakeGroup);
    t.step(vec![]);
    t
}

#[test]
fn selection_refocus_restarts_edge_and_group_clicks() {
    let refocus = || vec![Input::WindowFocused(false), Input::WindowFocused(true)];
    let mut t = InputTest::new();
    t.click(1., 0.5);
    t.step(refocus());
    check_fresh_edge_clicks(&mut t);

    let mut t = grouped_panel();
    t.click(2., 1.5);
    let group = t.app.selected.clone();
    assert_eq!(group.len(), 1);
    t.step(refocus());
    t.click(2., 1.5);
    assert!(t.app.edit_path.is_empty());
    assert_eq!(t.app.selected, group);
    t.click(2., 1.5);
    assert_eq!(t.app.python_console.edit_ids, group);
}

#[test]
fn selection_press_then_escape_in_one_frame_preserves_edit_scope() {
    let mut t = grouped_panel();
    t.app.run(&t.ctx, Action::EnterGroup);
    t.step(vec![]);
    let path = t.app.edit_path.clone();
    assert_eq!(path.len(), 1);
    t.click(0., 1.5);
    let edge = t.app.part_selection.as_ref().unwrap().edges.clone();
    assert_eq!(edge.len(), 1);
    let [a, b] = [[4.1, 2., 0.], [2., 1., 0.]].map(|p| t.app.viewport.replay_position(p).unwrap());
    let mut events = InputTest::modified_block_events(a, b, Modifiers::NONE);
    let release = events.pop().unwrap();
    events.push(escape_down());
    for frame in [events, vec![release]] {
        t.step(frame);
        assert_eq!(t.app.edit_path, path);
        assert_eq!(t.app.part_selection.as_ref().map(|p| &p.edges), Some(&edge));
    }
    t.click(2., 1.5);
    assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [0, 0, 1]);
}

#[test]
fn selection_outliner_double_click_uses_the_row_release_before_pointer_drift() {
    for dx in [0., -54., -600.] {
        let mut t = grouped_panel();
        let before = t.saved_scene();
        click_tree(&mut t, "row", 0, Modifiers::NONE);
        let group = t.app.selected.clone();
        assert_eq!(group.len(), 1);
        assert!(t.app.edit_path.is_empty());
        let id = egui::Id::new(format!("qa-tree-row-{}", group[0]));
        let pos = t.ctx.data(|data| data.get_temp::<egui::Pos2>(id)).unwrap();
        let mut events = InputTest::modified_block_events(pos, pos, Modifiers::NONE);
        if dx != 0. {
            events.push(Input::PointerMoved(pos + egui::vec2(dx, 0.)));
        }
        tree_frame(&mut t, events, Modifiers::NONE);
        assert_eq!(t.app.python_console.edit_ids, group, "drift {dx}");
        assert_eq!(t.saved_scene(), before);
    }
}

#[test]
fn selection_quick_row_click_does_not_activate_a_control_crossed_after_release() {
    for control in ["eye", "lock"] {
        let mut t = grouped_panel();
        t.app.select([], Modifiers::NONE);
        t.app.inspector_open = Some(true);
        t.app.run(&t.ctx, Action::ShowPanel(Panel::Structure));
        let before = t.saved_scene();
        let group = t.app.objects[0].id.clone();
        for _ in 0..2 {
            tree_frame(&mut t, vec![], Modifiers::NONE);
        }
        let point = |item| {
            let id = egui::Id::new(format!("qa-tree-{item}-{group}"));
            t.ctx.data(|d| d.get_temp::<egui::Pos2>(id)).unwrap()
        };
        let (row, button) = (point("row"), point(control));
        tree_frame(&mut t, vec![Input::PointerMoved(row)], Modifiers::NONE);
        let mut events = InputTest::modified_block_events(row, row, Modifiers::NONE);
        events.push(Input::PointerMoved(row + egui::vec2(18., 0.)));
        events.push(Input::MouseMoved(egui::vec2(4., 0.)));
        events.push(Input::PointerMoved(button));
        tree_frame(&mut t, events, Modifiers::NONE);
        assert_eq!(t.saved_scene(), before, "{control}");
        assert_eq!(t.app.selected, [group], "{control}");
        tree_frame(&mut t, vec![], Modifiers::NONE);
        assert_eq!(t.ctx.pointer_hover_pos(), Some(button));
        assert_eq!(t.saved_scene(), before, "{control}");
    }
}

#[test]
fn selection_post_click_hover_yields_to_new_input_and_does_not_split_drags() {
    let mut t = grouped_panel();
    let (a, b, c) = (
        egui::pos2(90., 90.),
        egui::pos2(330., 90.),
        egui::pos2(12., 170.),
    );
    let mut hook = |events| {
        let mut input = egui::RawInput {
            events,
            ..Default::default()
        };
        eframe::App::raw_input_hook(&mut t.app, &t.ctx, &mut input);
        input.events
    };
    let stroke = |to| {
        let mut events = InputTest::modified_block_events(a, to, Modifiers::NONE);
        events.push(Input::PointerMoved(c));
        events
    };

    let mut keyed = stroke(a);
    keyed.push(escape_down());
    let mut expected = InputTest::modified_block_events(a, a, Modifiers::NONE);
    expected.push(escape_down());
    assert_eq!(hook(keyed), expected);
    assert_eq!(hook(vec![]), [Input::PointerMoved(c)]);
    assert!(hook(vec![]).is_empty());
    let drag = stroke(b);
    assert_eq!(hook(drag.clone()), drag);
    let mut drag_back = stroke(a);
    drag_back.insert(2, Input::PointerMoved(b));
    assert_eq!(hook(drag_back.clone()), drag_back);
    let mut chord = stroke(a);
    chord.insert(
        2,
        Input::PointerButton {
            pos: a,
            button: PointerButton::Middle,
            pressed: true,
            modifiers: Modifiers::NONE,
        },
    );
    assert_eq!(hook(chord.clone()), chord);
    for newer in [
        Input::PointerMoved(b),
        Input::PointerGone,
        Input::WindowFocused(false),
    ] {
        assert_eq!(
            hook(stroke(a)),
            InputTest::modified_block_events(a, a, Modifiers::NONE)
        );
        assert_eq!(hook(vec![newer.clone()]), [newer]);
        assert!(hook(vec![]).is_empty());
    }
}
