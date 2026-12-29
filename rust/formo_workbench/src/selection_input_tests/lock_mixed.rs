// SPDX-License-Identifier: GPL-3.0-or-later
//! Qt 400d6bda^ views/main_window.py:6924 and core/history.py:5327
//! lock the picked groups together and leave the loose geometry selected.
use super::*;

fn lock_and_move(mut t: InputTest, x: f32, menu_x: f32, count: usize) {
    t.app.chinese = false;
    let path = t.app.python_console.edit_ids.clone();
    let original = t.app.part_selection.clone().unwrap();
    assert_eq!(
        original.counts(),
        if x == 0. { [0, 1, 0] } else { [0, 0, 1] }
    );
    let anchor = original.grip.anchor.position;
    let (mut targets, partial) = original.split_owners();
    targets.sort();
    assert_eq!(targets.len(), count);
    assert_eq!(partial.len(), 1);
    let before = t.saved_scene();
    let mut locked = before.clone();
    let roots = locked["groups"].as_array_mut().unwrap();
    let rows = if let Some(parent) = path.first() {
        let outer = roots.iter_mut().find(|g| g["uid"] == *parent).unwrap();
        outer["children"].as_array_mut().unwrap()
    } else {
        roots
    };
    for id in &targets {
        let row = rows.iter_mut().find(|g| g["uid"] == *id).unwrap();
        row["locked"] = json!(true);
    }
    t.context_item([menu_x, 0.5, 0.], "Lock Group");
    let check = |t: &InputTest, applied: bool| {
        assert_eq!(t.app.python_console.edit_ids, path);
        assert_eq!(&t.saved_scene(), if applied { &locked } else { &before });
        let pick = t
            .app
            .part_selection
            .as_ref()
            .expect("missing loose companion");
        assert!(pick.matches(&t.app.selected));
        let (mut closed, loose) = pick.split_owners();
        closed.sort();
        if applied {
            assert!(closed.is_empty());
            assert_eq!(t.app.selected.len(), 1);
        } else {
            assert_eq!(closed, targets);
        }
        assert_eq!(loose, partial);
        assert_eq!(pick.grip.anchor.position, anchor);
    };
    check(&t, true);
    regroup_shortcut(&mut t, Key::Z, false);
    check(&t, false);
    regroup_shortcut(&mut t, Key::Y, false);
    check(&t, true);

    let mut expected = t.edges();
    t.key(Key::M);
    let Gesture::MoveLinked { grip, .. } = &t.app.gesture else {
        panic!("M did not bind to the retained loose row")
    };
    assert_eq!(grip.anchor.position, anchor);
    t.hover([x + 0.25, 0.5, 0.]);
    t.click(x + 0.25, 0.5);
    for p in expected.iter_mut().flatten() {
        if p[0] == 0. || (x != 0. && p[0] == 1.) {
            p[0] += 0.25;
        }
    }
    let moved = t.edges();
    assert_eq!(moved.len(), expected.len());
    for (a, b) in moved.iter().flatten().zip(expected.iter().flatten()) {
        assert!(
            glam::Vec3::from(*a).distance(glam::Vec3::from(*b)) < 0.0001,
            "{a:?} vs {b:?}"
        );
    }
    let saved = t.saved_scene();
    t.reopen();
    assert_eq!(t.saved_scene(), saved);
    assert_eq!(t.edges(), moved);
}

#[test]
fn lock_mixed_one_group_or_component_keeps_the_original_face_or_edge_grip() {
    for component in [false, true] {
        for first in [false, true] {
            let x = if first { 0. } else { 0.5 };
            let at = if first { x } else { 2.5 };
            lock_and_move(mixed_closed_selection(component, first, x), x, at, 1);
            let mut t = open_mixed_group(component);
            t.time += 0.8;
            let (a, b) = if first { (2.5, x) } else { (x, 2.5) };
            t.click(a, 0.5);
            t.modified(b, 0.5, Modifiers::CTRL);
            assert_eq!(t.app.python_console.edit_ids.len(), 1);
            lock_and_move(t, x, at, 1);
        }
    }
}

fn mixed_targets(nested: bool) -> InputTest {
    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","size":[1,1]},
        {"op":"rectangle","origin":[2,0,0],"size":[1,1]},
        {"op":"rectangle","as":"panel","origin":[4,0,0],"size":[1,1]},
        {"op":"make_component","target":{"ref":"panel"}},
        {"op":"instance","target":{"ref":"panel"},"origin":[6,0,0]}
    ]));
    for _ in 0..3 {
        t.click(2.5, 0.5);
    }
    regroup_shortcut(&mut t, Key::G, false);
    if nested {
        t.app.run(&t.ctx, Action::SelectAll);
        regroup_shortcut(&mut t, Key::G, false);
        t.app.run(&t.ctx, Action::EnterGroup);
        t.step(vec![]);
        assert_eq!(t.app.python_console.edit_ids.len(), 1);
    }
    t.time += 0.8;
    t.click(4.5, 0.5);
    t.modified(0., 0.5, Modifiers::CTRL);
    t.modified(2.5, 0.5, Modifiers::CTRL);
    assert_eq!(t.app.selected.len(), 3);
    assert_eq!(t.app.component_targets().len(), 1);
    t
}

#[test]
fn lock_mixed_group_and_component_ignore_unselected_peer_and_undo_in_one_step() {
    for nested in [false, true] {
        lock_and_move(mixed_targets(nested), 0., 4.5, 2);
    }
}

fn refused(t: &mut InputTest) {
    let scene = t.saved_scene();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    let ids = t.app.selected.clone();
    let pick = t.app.part_selection.clone();
    assert!(!t.app.enabled(Action::Lock, &t.ctx));
    t.app.run(&t.ctx, Action::Lock);
    assert_eq!(t.app.selected, ids);
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    assert_eq!(t.saved_scene(), scene);
    if let Some(pick) = pick {
        assert!(std::sync::Arc::ptr_eq(
            &pick,
            t.app.part_selection.as_ref().unwrap()
        ));
    }
}

#[test]
fn lock_mixed_select_all_never_locks_the_loose_mesh_as_a_group() {
    for nested in [false, true] {
        let mut t = mixed_targets(nested);
        regroup_shortcut(&mut t, Key::A, false);
        assert_eq!(t.app.selected.len(), 4);
        if nested {
            // The open group resolves all of the visible edge and face rows.
            // Only the three closed placements are eligible to be locked.
            let pick = t.app.part_selection.as_ref().unwrap();
            assert_eq!(pick.counts(), [0, 4, 1]);
            let (whole, parts) = pick.split_owners();
            assert_eq!((whole.len(), parts.len()), (3, 1));
            assert!(t.app.enabled(Action::Lock, &t.ctx));
            t.app.run(&t.ctx, Action::Lock);
            t.step(vec![]);
            assert_eq!(t.app.part_selection.as_ref().unwrap().split_owners().1, parts);
            assert!(t.app.objects.iter().all(|o| o.locked == whole.contains(&o.id)));
            regroup_shortcut(&mut t, Key::Z, false);
        } else {
            // At the root Ctrl+A supplies only IDs. Never lock the mesh.
            assert!(t.app.part_selection.is_none());
            refused(&mut t);
        }
        t.time += 0.8;
        t.click(2.5, 0.5);
        assert!(t.app.enabled(Action::Lock, &t.ctx));
        t.modified(4.5, 0.5, Modifiers::CTRL);
        assert_eq!(t.app.selected.len(), 2);
        assert!(t.app.enabled(Action::Lock, &t.ctx));
    }
}

#[test]
fn lock_mixed_a_now_locked_row_blocks_the_entire_stale_selection() {
    let mut t = mixed_targets(false);
    let ids = t.app.selected.clone();
    let pick = t.app.part_selection.clone().unwrap();
    t.time += 0.8;
    t.click(2.5, 0.5);
    let group = t.app.selected[0].clone();
    t.app.run(&t.ctx, Action::Lock);
    t.step(vec![]);
    assert!(t.app.objects.iter().any(|o| o.id == group && o.locked));
    t.app.selected = ids;
    t.app.part_selection = Some(pick);
    refused(&mut t);
}

#[test]
fn lock_mixed_vertices_and_annotations_cannot_be_silently_dropped() {
    for with_edge in [false, true] {
        let mut t = open_mixed_group(true);
        t.time += 0.8;
        t.click(2.5, 0.5);
        if with_edge {
            t.modified(1., 0.5, Modifiers::CTRL);
        }
        t.modified(1., 1., Modifiers::CTRL);
        assert_eq!(
            t.app.part_selection.as_ref().unwrap().counts(),
            [1, usize::from(with_edge), 0]
        );
        assert_eq!(t.app.component_targets().len(), 1);
        refused(&mut t);
    }
    let mut t = clipboard_annotated_panels();
    t.click(3.5, 0.5);
    t.modified(7.5, 0.5, Modifiers::CTRL);
    assert!(t.app.enabled(Action::Lock, &t.ctx));
    pick_clipboard_annotations(&mut t, false);
    refused(&mut t);
    assert_eq!(t.app.annotations.selected_dimensions, [0]);
    assert_eq!(t.app.annotations.selected_labels, [0]);
}

#[test]
fn lock_mixed_picture_component_is_not_an_ordinary_lock_target() {
    let mut t = reference_move_fixture();
    t.click(2.25, 0.25);
    t.key(Key::G);
    t.dialog_key(Key::Enter, Some("Facade"));
    t.step(vec![]);
    let id = t.app.selected[0].clone();
    assert!(t.app.viewport.contains_picture(&id));
    t.time += 0.8;
    t.click(0.5, 0.5);
    let loose = t.app.selected.clone();
    let events = t.pointer_events([2.25, 0.25, 0.], Modifiers::CTRL);
    t.process_input(events);
    assert_eq!(t.app.selected, loose);
    assert_eq!(
        t.app.error.take().as_deref(),
        Some("Select loose geometry or whole objects separately.")
    );
    assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [0, 0, 1]);
    refused(&mut t);
}
