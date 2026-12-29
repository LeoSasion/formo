// SPDX-License-Identifier: GPL-3.0-or-later
//! Qt 400d6bda^ views/main_window.py:5856 filters the groups before exploding.
//! Loose companion rows belong to the undo selection, not the released pieces.
use super::*;

fn explode_with_companion(nested: bool, group_first: bool, face: bool, menu: bool) {
    let x = if face { 0.5 } else { 0. };
    let mut t = if nested {
        let mut t = open_mixed_group(false);
        t.time += 0.8;
        let (a, b) = if group_first { (2.5, x) } else { (x, 2.5) };
        t.click(a, 0.5);
        t.modified(b, 0.5, Modifiers::CTRL);
        t
    } else {
        mixed_closed_selection(false, group_first, x)
    };
    t.app.chinese = false;
    let path = t.app.python_console.edit_ids.clone();
    assert_eq!(path.len(), usize::from(nested));
    let grouped = t.saved_scene();
    let original = t.app.part_selection.clone().unwrap();
    assert_eq!(original.counts(), if face { [0, 0, 1] } else { [0, 1, 0] });
    let (whole, loose) = original.split_owners();
    assert_eq!(whole.len(), 1);
    assert_eq!(loose.len(), 1);
    let child = t
        .app
        .outliner_groups
        .iter()
        .find(|row| row.parent.as_ref() == whole.first())
        .unwrap()
        .id
        .clone();
    let mut expected = t.edges();
    assert_eq!(expected.len(), 8);
    if menu {
        t.context_item(
            [if group_first { x } else { 2.5 }, 0.5, 0.],
            "Explode Group",
        );
    } else {
        regroup_shortcut(&mut t, Key::G, true);
    }
    let flat = t.saved_scene();
    assert_ne!(flat, grouped);
    for cycle in 0..2 {
        assert_eq!(t.app.python_console.edit_ids, path);
        assert_eq!(t.saved_scene(), flat);
        assert_eq!(t.app.selected, [child.clone()]);
        assert!(!t.app.local_selection());
        assert!(
            t.app
                .outliner_groups
                .iter()
                .any(|row| row.id == child && row.parent.as_ref() == path.last())
        );
        assert!(!t.app.outliner_groups.iter().any(|row| row.id == whole[0]));
        regroup_shortcut(&mut t, Key::Z, false);
        assert_eq!(t.app.python_console.edit_ids, path);
        assert_eq!(t.saved_scene(), grouped);
        assert_eq!(t.edges(), expected);
        let restored = t.app.part_selection.as_ref().unwrap();
        assert!(restored.matches(&t.app.selected));
        assert_eq!(restored.split_owners(), original.split_owners());
        assert_eq!(restored.center, original.center);
        assert_eq!(restored.ids(), original.ids());
        assert_eq!(restored.grip.anchor.position, original.grip.anchor.position);
        if cycle == 0 {
            regroup_shortcut(&mut t, Key::Y, false);
        }
    }
    t.key(Key::M);
    t.enter("125mm,0,0");
    for point in expected.iter_mut().flatten() {
        if face || point[0] != 1. {
            point[0] += 0.125;
        }
    }
    assert_eq!(t.edges(), expected);
    let moved = t.saved_scene();
    t.reopen();
    assert_eq!(t.saved_scene(), moved);
    assert_eq!(t.edges(), expected);
}

#[test]
fn member_explode_mixed_menu_on_companion_or_group_releases_only_the_child() {
    for nested in [false, true] {
        explode_with_companion(nested, true, false, true);
        explode_with_companion(nested, false, true, true);
    }
}

#[test]
fn member_explode_mixed_shortcut_undo_restores_exact_edge_or_face_for_move() {
    for nested in [false, true] {
        explode_with_companion(nested, true, true, false);
        explode_with_companion(nested, false, false, false);
    }
}

fn refused(t: &mut InputTest) {
    let revision = t.app.modeling.revision().unwrap().to_owned();
    let before = t.saved_scene();
    let ids = t.app.selected.clone();
    let pick = t.app.part_selection.clone().unwrap();
    assert!(!t.app.enabled(Action::Explode, &t.ctx));
    regroup_shortcut(t, Key::G, true);
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    assert_eq!(t.saved_scene(), before);
    assert_eq!(t.app.selected, ids);
    assert_eq!(
        t.app.part_selection.as_ref().unwrap().split_owners(),
        pick.split_owners()
    );
}

#[test]
fn member_explode_mixed_rejects_a_component_or_an_explicit_vertex() {
    let mut t = mixed_closed_selection(true, false, 0.5);
    refused(&mut t);
    let mut t = mixed_closed_selection(false, true, 0.);
    t.modified(0., 1., Modifiers::CTRL);
    assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [1, 1, 0]);
    refused(&mut t);
}

#[test]
fn member_explode_mixed_never_ignores_another_group_component_or_annotation() {
    for extra in ["group", "component", "annotation"] {
        let mut t = clipboard_annotated_panels();
        for _ in 0..3 {
            t.click(3.5, 0.5);
        }
        regroup_shortcut(&mut t, Key::G, false);
        assert!(t.app.enabled(Action::Explode, &t.ctx));
        if extra == "group" {
            t.click(7.5, 0.5);
            regroup_shortcut(&mut t, Key::G, false);
            assert!(t.app.enabled(Action::Explode, &t.ctx));
        }
        t.time += 0.8;
        t.click(3.5, 0.5);
        t.modified(2., 1., Modifiers::CTRL);
        assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [0, 1, 0]);
        if extra == "annotation" {
            pick_clipboard_annotations(&mut t, false);
            refused(&mut t);
            assert_eq!(t.app.annotations.selected_dimensions, [0]);
            assert_eq!(t.app.annotations.selected_labels, [0]);
        } else {
            t.modified(7.5, 0.5, Modifiers::CTRL);
            assert_eq!(
                t.app
                    .part_selection
                    .as_ref()
                    .unwrap()
                    .split_owners()
                    .0
                    .len(),
                2
            );
            assert_eq!(
                t.app.component_targets().len(),
                usize::from(extra == "component")
            );
            refused(&mut t);
        }
    }
}
