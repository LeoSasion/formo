// SPDX-License-Identifier: GPL-3.0-or-later
//! Qt 400d6bda^ views/main_window.py:6838–6847 offered Edit Group or
//! Edit Component for exactly one group, even alongside loose geometry.
use super::*;

fn enter_mixed(nested: bool, component: bool, first: bool, x: f32, menu_x: Option<f32>) {
    let mut t = if nested {
        let mut t = open_mixed_group(component);
        t.time += 0.8;
        let (a, b) = if first { (2.5, x) } else { (x, 2.5) };
        t.click(a, 0.5);
        t.modified(b, 0.5, Modifiers::CTRL);
        t
    } else {
        mixed_closed_selection(component, first, x)
    };
    t.app.chinese = false;
    let parent = t.app.python_console.edit_ids.clone();
    assert_eq!(parent.len(), usize::from(nested));
    let pick = t.app.part_selection.as_ref().unwrap();
    assert_eq!(pick.counts(), if x == 0. { [0, 1, 0] } else { [0, 0, 1] });
    let (whole, parts) = pick.split_owners();
    assert_eq!(whole.len(), 1);
    assert_eq!(parts.len(), 1);
    let loose = parts.keys().next().unwrap();
    let mut path = parent.clone();
    path.push(whole[0].clone());
    let scene = t.saved_scene();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    let history = (t.app.can_undo, t.app.can_redo);
    let unchanged = |t: &InputTest| {
        assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
        assert_eq!(t.saved_scene(), scene);
        assert!(!t.app.selected.contains(loose));
        assert!(t.app.part_selection.is_none());
    };
    if let Some(at) = menu_x {
        let label = if component {
            "Edit Component"
        } else {
            "Enter Group"
        };
        t.context_item([at, 0.5, 0.], label);
    } else {
        regroup_shortcut(&mut t, Key::Enter, false);
    }
    assert_eq!(t.app.python_console.edit_ids, path);
    assert_eq!(
        t.app.edit_instances,
        component.then_some(if nested { 2 } else { 1 })
    );
    assert!(t.app.selected.is_empty());
    unchanged(&t);
    t.key(Key::Escape);
    t.step(vec![]);
    assert_eq!(t.app.python_console.edit_ids, parent);
    assert_eq!(t.app.edit_instances, None);
    assert_eq!((t.app.can_undo, t.app.can_redo), history);
    unchanged(&t);
}

#[test]
fn member_enter_mixed_context_on_loose_face_or_closed_target_uses_the_right_label() {
    for nested in [false, true] {
        for component in [false, true] {
            enter_mixed(nested, component, false, 0.5, Some(0.5));
            enter_mixed(nested, component, true, 0., Some(2.5));
        }
    }
}

#[test]
fn member_enter_mixed_ctrl_enter_opens_only_the_closed_target_in_either_order() {
    for nested in [false, true] {
        for component in [false, true] {
            enter_mixed(nested, component, false, 0., None);
            enter_mixed(nested, component, true, 0.5, None);
        }
    }
}
