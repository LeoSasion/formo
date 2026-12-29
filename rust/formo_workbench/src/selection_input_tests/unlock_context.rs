// SPDX-License-Identifier: GPL-3.0-or-later
//! Qt 400d6bda^ tests/test_lock_group_context_menu.py:119–185:
//! a visible object lock has a context action but not a normal selection hit.
use super::*;

fn open_menu(t: &mut InputTest, point: [f32; 3]) -> bool {
    let id = egui::Id::new("qa-context-unlock");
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
    assert!(egui::Popup::is_any_open(&t.ctx));
    t.ctx.data(|d| d.get_temp::<egui::Pos2>(id).is_some())
}

fn unlock_and_move(nested: bool, component: bool) {
    let mut t = if nested {
        open_mixed_group(component)
    } else {
        mixed_closed_selection(component, false, 0.5)
    };
    t.app.chinese = false;
    t.time += 0.8;
    t.click(2.5, 0.5);
    let path = t.app.python_console.edit_ids.clone();
    assert_eq!(path.len(), usize::from(nested));
    assert_eq!(t.app.selected.len(), 1);
    let id = t.app.selected[0].clone();
    let row = t
        .app
        .outliner_groups
        .iter()
        .find(|row| row.id == id)
        .unwrap();
    assert_eq!(row.component, component);
    let label = format!("Unlock “{}”", row.name);
    let before = t.saved_scene();
    let mut expected = t.edges();
    t.context_item([2.5, 0.5, 0.], "Lock Group");
    let locked = t.saved_scene();
    assert_ne!(locked, before);
    assert!(t.app.objects.iter().any(|o| o.id == id && o.locked));
    t.time += 0.8;
    t.click(2.5, 0.5);
    assert!(t.app.selected.is_empty());
    t.click(0., 0.5);
    let edge = t.app.part_selection.as_ref().unwrap().split_owners();
    assert!(open_menu(&mut t, [2.5, 0.5, 0.]));
    t.key(Key::Escape);
    t.step(vec![]);
    assert_eq!(t.app.part_selection.as_ref().unwrap().split_owners(), edge);
    assert_eq!(t.saved_scene(), locked);
    t.context_item([2.5, 0.5, 0.], &label);
    assert_eq!(t.app.python_console.edit_ids, path);
    assert_eq!(t.app.selected, [id]);
    assert!(t.app.part_selection.is_none());
    assert_eq!(t.saved_scene(), before);
    t.key(Key::M);
    if matches!(t.app.gesture, Gesture::Idle) {
        t.click(2., 0.);
    }
    t.enter("125mm,0,0");
    for p in expected.iter_mut().flatten() {
        if (2.0..=3.0).contains(&p[0]) {
            p[0] += 0.125;
        }
    }
    assert_eq!(t.edges(), expected);
    let moved = t.saved_scene();
    for (key, scene) in [
        (Key::Z, &before),
        (Key::Z, &locked),
        (Key::Y, &before),
        (Key::Y, &moved),
    ] {
        regroup_shortcut(&mut t, key, false);
        assert_eq!(t.app.python_console.edit_ids, path);
        assert_eq!(&t.saved_scene(), scene);
    }
    t.reopen();
    assert_eq!(t.saved_scene(), moved);
    assert_eq!(t.edges(), expected);
}

#[test]
fn unlock_context_root_group_or_component_selects_only_the_unlocked_object_for_move() {
    for component in [false, true] {
        unlock_and_move(false, component);
    }
}

#[test]
fn unlock_context_in_parent_keeps_the_scope_and_shared_peer_through_history() {
    for component in [false, true] {
        unlock_and_move(true, component);
    }
}

#[test]
fn unlock_context_front_face_blank_and_layer_state_gate_the_object_action() {
    for (visible, locked) in [(true, false), (true, true), (false, false)] {
        let mut t = InputTest::drawing(json!([
            {"op":"define_layer","name":"Walls"},
            {"op":"activate_layer","name":"Walls"},
            {"op":"rectangle","as":"door","name":"Door","size":[2,1]},
            {"op":"make_component","target":{"ref":"door"}},
            {"op":"edit_objects","targets":[{"ref":"door"}],"edit":{"op":"set_locked","locked":true}},
            {"op":"activate_layer","name":"Layer 0"},
            {"op":"rectangle","origin":[0,0,1],"size":[1,1]},
            {"op":"rectangle","as":"other","origin":[4,0,0],"size":[1,1]},
            {"op":"make_component","target":{"ref":"other"}},
            {"op":"set_layer_state","name":"Walls","visible":visible,"locked":locked}
        ]));
        t.app.chinese = false;
        let before = t.saved_scene();
        let revision = t.app.modeling.revision().unwrap().to_owned();
        for (at, offered) in [
            ([0.5, 0.5, 1.], false),
            ([3., 0.5, 0.], false),
            ([4.5, 0.5, 0.], false),
            ([1.5, 0.5, 0.], visible && !locked),
        ] {
            assert_eq!(
                open_menu(&mut t, at),
                offered,
                "{at:?} visible={visible} locked={locked}"
            );
            t.key(Key::Escape);
            t.step(vec![]);
            assert_eq!(t.saved_scene(), before);
            assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
        }
    }
}
