// SPDX-License-Identifier: GPL-3.0-or-later
//! Disabled Make Unique in an open group. Keep the original picks and scope.
use super::*;

fn notice(t: &mut InputTest) -> Option<String> {
    let revision = t.app.modeling.revision().unwrap().to_owned();
    let ids = t.app.selected.clone();
    let path = t.app.python_console.edit_ids.clone();
    t.app.command_notice = None;
    assert!(!t.app.enabled(Action::MakeUnique, &t.ctx));
    t.app.run(&t.ctx, Action::MakeUnique);
    assert!(!t.app.busy);
    assert_eq!(t.app.selected, ids);
    assert_eq!(t.app.python_console.edit_ids, path);
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    t.app.command_notice.take().map(|(_, hint)| hint)
}

fn disabled_row(t: &InputTest) -> Option<(egui::Pos2, String)> {
    t.ctx.data(|d| d.get_temp(egui::Id::new("qa-unique-disabled")))
}

fn secondary(pos: egui::Pos2, pressed: bool) -> Input {
    Input::PointerButton {
        pos,
        pressed,
        button: PointerButton::Secondary,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn member_unique_hint_viewport_vertex_and_loose_only() {
    for component in [false, true] {
        let mut t = open_mixed_group(true);
        t.app.chinese = false;
        t.time += 0.8;
        t.click(1., 0.5);
        t.modified(1., 1., Modifiers::CTRL);
        if component {
            t.modified(2.5, 0.5, Modifiers::CTRL);
        }
        let picks = |t: &InputTest| t.app.part_selection.as_ref().unwrap().counts();
        assert_eq!(picks(&t), [1, 1, 0]);
        let hint = notice(&mut t);
        assert_eq!(hint.is_some(), component);
        let at = if component { [2.5, 0.5, 0.] } else { [1., 0.5, 0.] };
        let pos = t.app.viewport.replay_position(at).unwrap();
        t.step(vec![Input::PointerMoved(pos)]);
        t.step(vec![secondary(pos, true), secondary(pos, false)]);
        t.step(vec![]);
        let menu = t.process_input(vec![]);
        assert!(menu.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Text(text) if text.galley.text() == "Make Unique")
        }) == component);
        assert_eq!(picks(&t), [1, 1, 0]);
        if let Some(expected) = hint {
            assert!(expected.contains("vertices"), "{expected}");
            let (pos, actual) = disabled_row(&t).unwrap();
            assert_eq!(actual, expected);
            assert!(t.ctx.content_rect().contains(pos));
            t.step(vec![Input::PointerMoved(pos)]);
            t.time += 1.;
            t.step(vec![]);
            let tooltip = t.process_input(vec![]);
            assert!(tooltip.shapes.iter().any(|s| {
                matches!(&s.shape, egui::Shape::Text(text) if text.galley.text().contains("explicit vertices"))
            }));
            assert_eq!(picks(&t), [1, 1, 0]);
        } else {
            assert!(disabled_row(&t).is_none());
        }
    }
}

#[test]
fn member_unique_hint_component_editing_in_search() {
    let mut t = open_mixed_group(true);
    t.time += 0.8;
    t.click(2.5, 0.5);
    t.app.run(&t.ctx, Action::EnterGroup);
    t.step(vec![]);
    assert_eq!(t.app.edit_instances, Some(2));
    t.time += 0.8;
    t.click(2.5, 0.5);
    t.app.chinese = true;
    let expected = notice(&mut t).unwrap();
    assert!(expected.contains("退出组件编辑"), "{expected}");
    t.app.run(&t.ctx, Action::Search);
    for events in [vec![], vec![Input::Text("Make Unique".into())], vec![]] {
        t.time += 0.06;
        let _ = t.ctx.run(
            egui::RawInput {
                events,
                time: Some(t.time),
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(920., 650.))),
                ..Default::default()
            },
            |ctx| t.app.search_commands(ctx),
        );
    }
    assert_eq!(t.app.command_search, "Make Unique");
    assert_eq!(disabled_row(&t).unwrap().1, expected);
}

#[test]
fn member_unique_hint_outliner_singleton_and_locked_peer() {
    for lock_peer in [false, true] {
        let (mut t, ids, parent) = tree_instance_fixture();
        t.app.chinese = false;
        if lock_peer {
            t.app.select([ids[2].clone()], Modifiers::NONE);
            t.app.run(&t.ctx, Action::Lock);
            t.step(vec![]);
            t.app.select([parent.clone()], Modifiers::NONE);
        }
        t.app.run(&t.ctx, Action::EnterGroup);
        t.step(vec![]);
        assert_eq!(t.app.python_console.edit_ids, [parent]);
        t.app.select([ids[0].clone()], Modifiers::NONE);
        if !lock_peer {
            assert!(t.app.enabled(Action::MakeUnique, &t.ctx));
            t.app.run(&t.ctx, Action::MakeUnique);
            t.step(vec![]);
        }
        let expected = notice(&mut t).unwrap();
        assert!(expected.contains("shared") && expected.contains("unlocked"), "{expected}");
        displayed_tree_objects(&mut t);
        let pos = t.ctx.data(|d| d.get_temp(egui::Id::new(format!("qa-tree-row-{}", ids[0])))).unwrap();
        tree_frame(&mut t, vec![Input::PointerMoved(pos)], Modifiers::NONE);
        for pressed in [true, false] {
            tree_frame(&mut t, vec![secondary(pos, pressed)], Modifiers::NONE);
        }
        tree_frame(&mut t, vec![], Modifiers::NONE);
        assert_eq!(disabled_row(&t).unwrap().1, expected);
        assert_eq!(t.app.selected, ids[..1]);
    }
}

#[test]
fn member_unique_hint_limit_counts_components() {
    let children: Vec<_> = (0..formo_api::MAX_STEPS - 1)
        .map(|i| json!({
            "op":"instance","target":{"ref":"p"},"name":"Panel",
            "origin":[2 + 2 * (i % 16), 2 * (i / 16), 0]
        }))
        .collect();
    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","as":"p","name":"Panel","size":[1,1]},
        {"op":"make_component","target":{"ref":"p"}},
        {"op":"place_assembly","name":"Rack","children":children}
    ]));
    t.click(2.5, 0.5);
    t.app.run(&t.ctx, Action::EnterGroup);
    t.step(vec![]);
    t.app.run(&t.ctx, Action::SelectAll);
    assert_eq!(t.app.component_targets().len(), 255);
    assert!(t.app.enabled(Action::MakeUnique, &t.ctx));
    // The last grid cell is empty. Copy the cell immediately below it.
    t.time += 0.8;
    t.click(32.5, 28.5);
    assert_eq!(t.app.selected.len(), 1);
    t.key(Key::M);
    t.click(32., 28.);
    crate::CONTROL_PRESS.set(true);
    t.step(vec![]);
    assert!(t.app.alternate_mode);
    t.enter("0,2m,0");
    t.key(Key::Space);
    t.app.run(&t.ctx, Action::SelectAll);
    assert_eq!(t.app.component_targets().len(), 256);
    for chinese in [false, true] {
        t.app.chinese = chinese;
        let hint = notice(&mut t).unwrap();
        assert!(hint.contains("255"), "{hint}");
    }
}
