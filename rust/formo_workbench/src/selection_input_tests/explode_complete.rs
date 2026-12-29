// SPDX-License-Identifier: GPL-3.0-or-later
//! A completely selected loose mesh is still a companion, never a second wrapper.
use super::*;

fn group_at(t: &mut InputTest, x: f32) {
    t.time += 0.8;
    t.click(x, 0.5);
    t.click(x, 0.5);
    regroup_shortcut(t, Key::G, false);
    assert!(t.app.enabled(Action::Explode, &t.ctx));
    t.time += 0.8;
}

fn separated() -> InputTest {
    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","size":[1,1]},
        {"op":"rectangle","origin":[2,0,0],"size":[1,1]}
    ]));
    t.app.chinese = false;
    group_at(&mut t, 2.5);
    t
}

fn check_release(mut t: InputTest, menu: bool) {
    let ids = t.app.selected.clone();
    assert_eq!(ids.len(), 2);
    let pick = t.app.part_selection.clone();
    let child = t
        .app
        .outliner_groups
        .iter()
        .find(|row| row.parent.as_ref().is_some_and(|id| ids.contains(id)))
        .unwrap()
        .id
        .clone();
    let grouped = t.saved_scene();
    let mut expected = t.edges();
    assert_eq!(expected.len(), 8);
    assert!(t.app.enabled(Action::Explode, &t.ctx));
    if menu {
        t.context_item([0.5, 0.5, 0.], "Explode Group");
    } else {
        regroup_shortcut(&mut t, Key::G, true);
    }
    let flat = t.saved_scene();
    assert_ne!(flat, grouped);
    for cycle in 0..2 {
        assert_eq!(t.saved_scene(), flat);
        assert_eq!(t.app.selected, [child.clone()]);
        assert!(t.app.outliner_groups.iter().all(|row| row.parent.is_none()));
        assert!(!t.app.enabled(Action::Explode, &t.ctx));
        regroup_shortcut(&mut t, Key::Z, false);
        assert_eq!(t.saved_scene(), grouped);
        assert_eq!(t.app.selected.len(), 2);
        assert!(ids.iter().all(|id| t.app.selected.contains(id)));
        assert!(t.app.enabled(Action::Explode, &t.ctx));
        if let Some(original) = &pick {
            let restored = t.app.part_selection.as_ref().unwrap();
            assert_eq!(restored.ids(), original.ids());
            assert_eq!(restored.counts(), original.counts());
            assert_eq!(restored.split_owners(), original.split_owners());
            assert_eq!(restored.grip.anchor.position, original.grip.anchor.position);
        }
        if cycle == 0 {
            regroup_shortcut(&mut t, Key::Y, false);
        }
    }
    t.key(Key::M);
    if matches!(t.app.gesture, Gesture::Idle) {
        t.click(0.5, 0.5);
    }
    t.enter("125mm,0,0");
    for p in expected.iter_mut().flatten() {
        p[0] += 0.125;
    }
    assert_eq!(t.edges(), expected);
    let moved = t.saved_scene();
    t.reopen();
    assert_eq!(t.saved_scene(), moved);
    assert_eq!(t.edges(), expected);
}

#[test]
fn member_explode_complete_double_and_triple_click_release_only_the_group() {
    for clicks in [2, 3] {
        let mut t = separated();
        for _ in 0..clicks {
            t.click(0.5, 0.5);
        }
        let pick = t.app.part_selection.as_ref().unwrap();
        assert_eq!(pick.counts(), [0, 4, 1]);
        assert!(pick.whole && !pick.closed());
        // Adding a closed occurrence can compact this complete pick to IDs.
        t.modified(2.5, 0.5, Modifiers::CTRL);
        check_release(t, clicks == 3);
    }
}

#[test]
fn member_explode_complete_select_all_and_tree_ids_restore_both_for_move() {
    for tree in [false, true] {
        let mut t = separated();
        if tree {
            click_tree(&mut t, "row", 1, Modifiers::NONE);
            click_tree(&mut t, "row", 0, Modifiers::CTRL);
        } else {
            regroup_shortcut(&mut t, Key::A, false);
        }
        assert!(t.app.part_selection.is_none());
        check_release(t, false);
    }
}

#[test]
fn member_explode_complete_weld_selects_only_released_face_and_leaves_wire_fixed() {
    for wire in [false, true] {
        let mut t = if wire {
            InputTest::new()
        } else {
            InputTest::drawing(json!([{"op":"build_mesh","mesh":{
                "points":[[0,0,0],[1,0,0],[2,0,0],[0,1,0],[1,1,0],[2,1,0]],
                "edges":[[1,4]],"faces":[[[0,1,4,3]],[[1,2,5,4]]]
            }}]))
        };
        group_at(&mut t, 1.5);
        for _ in 0..3 {
            t.click(0.5, 0.5);
        }
        let original = t.app.part_selection.clone().unwrap();
        assert_eq!(original.counts(), [0, 4, 1]);
        assert_eq!(original.partial(), wire);
        t.modified(1.5, 0.5, Modifiers::CTRL);
        let ids = t.app.selected.clone();
        assert_eq!(ids.len(), 2);
        let before = t.saved_scene();
        assert!(t.app.enabled(Action::Explode, &t.ctx));
        regroup_shortcut(&mut t, Key::G, true);
        let after = t.saved_scene();
        assert_ne!(before, after);
        for cycle in 0..2 {
            assert_eq!(t.saved_scene(), after);
            assert_eq!(t.edges().len(), 7 + usize::from(wire));
            assert_eq!(t.app.selected.len(), 1);
            let released = t.app.part_selection.as_ref().unwrap();
            assert!(released.partial() && released.matches(&t.app.selected));
            assert_eq!(released.counts()[2], 1);
            if cycle == 0 {
                regroup_shortcut(&mut t, Key::Z, false);
                assert_eq!(t.saved_scene(), before);
                assert_eq!(t.app.selected.len(), 2);
                assert!(ids.iter().all(|id| t.app.selected.contains(id)));
                if wire {
                    let restored = t.app.part_selection.as_ref().unwrap();
                    assert_eq!(restored.split_owners().1, original.split_owners().1);
                    assert_eq!(restored.grip.anchor.position, original.grip.anchor.position);
                }
                regroup_shortcut(&mut t, Key::Y, false);
            }
        }
        let mut expected = t.edges();
        t.key(Key::M);
        t.enter("125mm,0,0");
        for p in expected.iter_mut().flatten() {
            if (1.0..=2.0).contains(&p[0]) {
                p[0] += 0.125;
            }
        }
        assert_eq!(t.edges(), expected);
    }
}

fn refused(t: &mut InputTest, count: usize) {
    regroup_shortcut(t, Key::A, false);
    let ids = t.app.selected.clone();
    assert_eq!(ids.len(), count);
    let revision = t.app.modeling.revision().unwrap().to_owned();
    let before = t.saved_scene();
    assert!(!t.app.enabled(Action::Explode, &t.ctx));
    regroup_shortcut(t, Key::G, true);
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    assert_eq!(t.app.selected, ids);
    assert_eq!(t.saved_scene(), before);
}

fn three_panels(component: bool) -> InputTest {
    let mut steps = json!([
        {"op":"rectangle","size":[1,1]},
        {"op":"rectangle","origin":[2,0,0],"size":[1,1]},
        {"op":"rectangle","as":"extra","origin":[4,0,0],"size":[1,1]}
    ]);
    if component {
        steps.as_array_mut().unwrap().push(json!({
            "op":"make_component","target":{"ref":"extra"}
        }));
    }
    let mut t = InputTest::drawing(steps);
    t.app.chinese = false;
    group_at(&mut t, 2.5);
    t
}

#[test]
fn member_explode_complete_rejects_a_component_alongside_an_ordinary_group() {
    refused(&mut three_panels(true), 3);
}

pub(super) fn two_groups_and_sheet() -> InputTest {
    let mut t = three_panels(false);
    group_at(&mut t, 4.5);
    t
}

pub(super) fn release_two(t: &mut InputTest, menu: Option<[f32; 3]>) {
    let ids = t.app.selected.clone();
    assert_eq!(ids.len(), 3);
    let pick = t.app.part_selection.clone();
    let children: Vec<_> = t
        .app
        .outliner_groups
        .iter()
        .filter(|row| row.parent.as_ref().is_some_and(|id| ids.contains(id)))
        .map(|row| row.id.clone())
        .collect();
    assert_eq!(children.len(), 2);
    let grouped = t.saved_scene();
    assert!(t.app.enabled(Action::Explode, &t.ctx));
    if let Some(point) = menu {
        t.context_item(point, "Explode Groups");
    } else {
        regroup_shortcut(t, Key::G, true);
    }
    let released = t.saved_scene();
    assert_ne!(grouped, released);
    for pass in 0..2 {
        assert_eq!(t.saved_scene(), released);
        assert!(t.app.outliner_groups.iter().all(|row| row.parent.is_none()));
        assert_eq!(t.app.selected.len(), 2);
        assert!(children.iter().all(|id| t.app.selected.contains(id)));
        assert!(!t.app.enabled(Action::Explode, &t.ctx));
        if pass == 0 {
            regroup_shortcut(t, Key::Z, false);
            assert_eq!(t.saved_scene(), grouped);
            assert_eq!(t.app.selected.len(), 3);
            assert!(ids.iter().all(|id| t.app.selected.contains(id)));
            if let Some(original) = &pick {
                let restored = t.app.part_selection.as_ref().unwrap();
                assert!(restored.matches(&t.app.selected));
                assert_eq!(restored.ids(), original.ids());
                assert_eq!(restored.split_owners(), original.split_owners());
                assert_eq!(restored.grip.anchor.position, original.grip.anchor.position);
            }
            assert!(t.app.enabled(Action::Explode, &t.ctx));
            regroup_shortcut(t, Key::Y, false);
        }
    }
}

#[test]
fn mixed_many_complete_select_all_and_tree_release_only_group_members() {
    for tree in [false, true] {
        let mut t = two_groups_and_sheet();
        if tree {
            click_tree(&mut t, "row", 2, Modifiers::NONE);
            click_tree(&mut t, "row", 0, Modifiers::CTRL);
            click_tree(&mut t, "row", 1, Modifiers::CTRL);
        } else {
            regroup_shortcut(&mut t, Key::A, false);
        }
        assert!(t.app.part_selection.is_none());
        release_two(&mut t, None);
        let mut expected = t.edges();
        assert_eq!(expected.len(), 12);
        t.key(Key::M);
        if matches!(t.app.gesture, Gesture::Idle) {
            t.click(2.5, 0.5);
        }
        t.enter("125mm,0,0");
        for p in expected.iter_mut().flatten() {
            if p[0] >= 2. {
                p[0] += 0.125;
            }
        }
        assert_eq!(t.edges(), expected);
        let moved = t.saved_scene();
        t.reopen();
        assert_eq!(t.saved_scene(), moved);
        assert_eq!(t.edges(), expected);
    }
}

#[test]
fn member_explode_complete_rejects_hidden_or_locked_edge_layers_on_either_side() {
    for x in [0, 2] {
        for (op, property, blocked) in [
            ("layer_lock", "locked", true),
            ("layer_visible", "visible", false),
        ] {
            let mut t = InputTest::drawing(json!([
                {"op":"define_layer","name":"Trim"},
                {"op":"build_mesh","mesh":{
                    "points":[[x,0,0],[x+1,0,0],[x+1,1,0],[x,1,0]],
                    "edges":[[0,1],[1,2],[2,3],[3,0]],"faces":[[[0,1,2,3]]]
                },"attributes":{"edges":[{"edge":0,"layer":"Trim"}]}},
                {"op":"rectangle","origin":[2-x,0,0],"size":[1,1]}
            ]));
            group_at(&mut t, 2.5);
            t.app
                .edit(&t.ctx, json!({"op":op,"layer":"Trim",(property):blocked}));
            t.step(vec![]);
            refused(&mut t, 2);
            regroup_shortcut(&mut t, Key::Z, false);
            regroup_shortcut(&mut t, Key::A, false);
            assert!(t.app.enabled(Action::Explode, &t.ctx));
        }
    }
}

#[test]
fn mixed_many_contact_weld_reselects_only_the_two_released_regions() {
    for local in [false, true] {
        let mut t = InputTest::drawing(json!([
            {"op":"rectangle","size":[1,1]},
            {"op":"rectangle","origin":[1,0,0],"size":[1,1]},
            {"op":"rectangle","origin":[2,0,0],"size":[1,1]}
        ]));
        group_at(&mut t, 1.5);
        group_at(&mut t, 2.5);
        if local {
            t.click(2.5, 0.5);
            t.modified(1.5, 0.5, Modifiers::CTRL);
            t.modified(0., 0.5, Modifiers::CTRL);
            assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [0, 1, 0]);
        } else {
            regroup_shortcut(&mut t, Key::A, false);
        }
        let ids = t.app.selected.clone();
        assert_eq!(ids.len(), 3);
        let original = t.app.part_selection.clone();
        let grouped = t.saved_scene();
        assert!(t.app.enabled(Action::Explode, &t.ctx));
        regroup_shortcut(&mut t, Key::G, true);
        let flat = t.saved_scene();
        for pass in 0..2 {
            assert_eq!(t.saved_scene(), flat);
            assert_eq!(t.app.objects.len(), 1);
            assert_eq!(t.edges().len(), 10);
            let released = t.app.part_selection.as_ref().unwrap();
            assert!(released.partial() && released.matches(&t.app.selected));
            assert_eq!(released.counts(), [0, 7, 2]);
            if pass == 0 {
                regroup_shortcut(&mut t, Key::Z, false);
                assert_eq!(t.saved_scene(), grouped);
                assert_eq!(t.app.selected.len(), 3);
                assert!(ids.iter().all(|id| t.app.selected.contains(id)));
                if let Some(pick) = &original {
                    let restored = t.app.part_selection.as_ref().unwrap();
                    assert_eq!(restored.split_owners(), pick.split_owners());
                    assert_eq!(restored.grip.anchor.position, pick.grip.anchor.position);
                }
                regroup_shortcut(&mut t, Key::Y, false);
            }
        }
        // Stretch the companion only along its new shared seam.
        let mut expected = t.edges();
        t.key(Key::M);
        t.enter("125mm,0,0");
        for p in expected.iter_mut().flatten() {
            if p[0] >= 1. {
                p[0] += 0.125;
            }
        }
        assert_eq!(t.edges(), expected);
        let moved = t.saved_scene();
        t.reopen();
        assert_eq!(t.saved_scene(), moved);
        assert_eq!(t.edges(), expected);
    }
}

#[test]
fn mixed_many_protected_companion_or_member_cannot_partially_release() {
    for x in [0, 4] {
        for (op, property, blocked) in [
            ("layer_lock", "locked", true),
            ("layer_visible", "visible", false),
        ] {
            let mut t = InputTest::drawing(json!([
                {"op":"define_layer","name":"Trim"},
                {"op":"build_mesh","mesh":{
                    "points":[[x,0,0],[x+1,0,0],[x+1,1,0],[x,1,0]],
                    "edges":[[0,1],[1,2],[2,3],[3,0]],"faces":[[[0,1,2,3]]]
                },"attributes":{"edges":[{"edge":0,"layer":"Trim"}]}},
                {"op":"rectangle","origin":[2,0,0],"size":[1,1]},
                {"op":"rectangle","origin":[4-x,0,0],"size":[1,1]}
            ]));
            group_at(&mut t, 2.5);
            group_at(&mut t, 4.5);
            let writable = t.saved_scene();
            t.app
                .edit(&t.ctx, json!({"op":op,"layer":"Trim",(property):blocked}));
            t.step(vec![]);
            refused(&mut t, 3);
            // No failed history entry between the layer edit and its undo.
            regroup_shortcut(&mut t, Key::Z, false);
            assert_eq!(t.saved_scene(), writable);
            regroup_shortcut(&mut t, Key::A, false);
            assert!(t.app.enabled(Action::Explode, &t.ctx));
        }
    }
}
