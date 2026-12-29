// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

fn two_wrappers(t: &mut InputTest, right: f32) {
    t.app.chinese = false;
    for x in [0.5, right] {
        t.time += 0.8;
        t.click(x, 0.5);
        t.click(x, 0.5);
        regroup_shortcut(t, Key::G, false);
        assert!(t.app.enabled(Action::Explode, &t.ctx));
    }
    t.time += 0.8;
}

fn separated() -> InputTest {
    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","size":[1,1]},
        {"op":"rectangle","origin":[2,0,0],"size":[1,1]}
    ]));
    two_wrappers(&mut t, 2.5);
    assert_eq!(t.app.objects.len(), 2);
    t
}

#[test]
fn member_explode_many_ctrl_menu_and_outliner_shortcut_restore_both_wrappers() {
    for menu in [true, false] {
        let mut t = separated();
        if menu {
            t.click(2.5, 0.5);
            t.modified(0.5, 0.5, Modifiers::CTRL);
        } else {
            click_tree(&mut t, "row", 0, Modifiers::NONE);
            click_tree(&mut t, "row", 1, Modifiers::CTRL);
        }
        let wrappers = t.app.selected.clone();
        assert_eq!(wrappers.len(), 2);
        let children: Vec<_> = t
            .app
            .outliner_groups
            .iter()
            .filter(|row| row.parent.as_ref().is_some_and(|id| wrappers.contains(id)))
            .map(|row| row.id.clone())
            .collect();
        assert_eq!(children.len(), 2);
        let before = t.saved_scene();
        assert!(t.app.enabled(Action::Explode, &t.ctx));
        if menu {
            t.context_item([2.5, 0.5, 0.], "Explode Groups");
        } else {
            regroup_shortcut(&mut t, Key::G, true);
        }
        let after = t.saved_scene();
        assert_ne!(after, before);
        for pass in 0..2 {
            assert_eq!(t.saved_scene(), after);
            assert_eq!(t.app.selected.len(), 2);
            assert!(children.iter().all(|id| t.app.selected.contains(id)));
            assert!(t.app.outliner_groups.iter().all(|row| row.parent.is_none()));
            assert!(!t.app.enabled(Action::Explode, &t.ctx));
            if pass == 0 {
                regroup_shortcut(&mut t, Key::Z, false);
                assert_eq!(t.saved_scene(), before);
                assert_eq!(t.app.selected, wrappers);
                assert!(t.app.enabled(Action::Explode, &t.ctx));
                regroup_shortcut(&mut t, Key::Y, false);
            }
        }
        t.reopen();
        assert_eq!(t.saved_scene(), after);
    }
}

#[test]
fn member_explode_many_context_labels_and_shortcuts_fit_both_languages() {
    for tree in [false, true] {
        for chinese in [false, true] {
            let mut t = separated();
            t.app.chinese = chinese;
            let pos = if tree {
                click_tree(&mut t, "row", 0, Modifiers::NONE);
                click_tree(&mut t, "row", 1, Modifiers::CTRL);
                let row = egui::Id::new(format!("qa-tree-row-{}", t.app.selected[0]));
                t.ctx.data(|d| d.get_temp(row)).unwrap()
            } else {
                t.click(2.5, 0.5);
                t.modified(0.5, 0.5, Modifiers::CTRL);
                t.app.viewport.replay_position([2.5, 0.5, 0.]).unwrap()
            };
            assert_eq!(t.app.selected.len(), 2);
            assert!(t.app.enabled(Action::Explode, &t.ctx));
            let frame = |t: &mut InputTest, events| {
                if tree {
                    tree_frame(t, events, Modifiers::NONE)
                } else {
                    t.process_input(events)
                }
            };
            frame(&mut t, vec![Input::PointerMoved(pos)]);
            for pressed in [true, false] {
                frame(
                    &mut t,
                    vec![Input::PointerButton {
                        pos,
                        pressed,
                        button: PointerButton::Secondary,
                        modifiers: Modifiers::NONE,
                    }],
                );
            }
            frame(&mut t, vec![]);
            let output = frame(&mut t, vec![]);
            let text_rect = |expected: &str| {
                let (clip, text) = output
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == expected => {
                            Some((s.clip_rect, t))
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("missing {expected}, tree={tree}"));
                // galley.text() retains the original string even when drawn with an ellipsis.
                assert!(!text.galley.elided, "truncated {expected}, tree={tree}");
                let rect = text.visual_bounding_rect();
                assert!(clip.contains_rect(rect), "clipped {expected}, tree={tree}");
                rect
            };
            let label = text_rect(if chinese {
                "炸开多个组"
            } else {
                "Explode Groups"
            });
            let shortcut = text_rect(&t.app.shortcuts.label(Action::Explode, &t.ctx));
            assert!((label.center().y - shortcut.center().y).abs() < 6.);
            assert!(label.max.x < shortcut.min.x);
        }
    }
}

#[test]
fn member_explode_many_welds_the_seam_and_leaves_the_unrelated_wire_fixed() {
    let mut t = InputTest::new();
    two_wrappers(&mut t, 1.5);
    t.click(0.5, 0.5);
    t.modified(1.5, 0.5, Modifiers::CTRL);
    let wrappers = t.app.selected.clone();
    assert_eq!(wrappers.len(), 2);
    let before = t.saved_scene();
    regroup_shortcut(&mut t, Key::G, true);
    let after = t.saved_scene();
    assert_ne!(after, before);
    for pass in 0..2 {
        assert_eq!(t.saved_scene(), after);
        assert_eq!(t.app.selected.len(), 1);
        assert_eq!(t.edges().len(), 8);
        if pass == 0 {
            regroup_shortcut(&mut t, Key::Z, false);
            assert_eq!(t.saved_scene(), before);
            assert_eq!(t.app.selected, wrappers);
            regroup_shortcut(&mut t, Key::Y, false);
        }
    }
    let mut expected = t.edges();
    t.key(Key::M);
    t.enter("125mm,0,0");
    for point in expected.iter_mut().flatten() {
        if point[0] <= 2. {
            point[0] += 0.125;
        }
    }
    assert_eq!(t.edges(), expected);
}

fn refused(t: &mut InputTest) {
    let before = t.saved_scene();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    let ids = t.app.selected.clone();
    assert!(!t.app.enabled(Action::Explode, &t.ctx));
    regroup_shortcut(t, Key::G, true);
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    assert_eq!(t.app.selected, ids);
    assert_eq!(t.saved_scene(), before);
}

fn tagged_groups(attributes: serde_json::Value) -> InputTest {
    let mut t = InputTest::drawing(json!([
        {"op":"define_layer","name":"Trim"},
        {"op":"build_mesh","mesh":{
            "points":[[0,0,0],[1,0,0],[1,1,0],[0,1,0]],
            "edges":[[0,1],[1,2],[2,3],[3,0]],"faces":[[[0,1,2,3]]]
        },"attributes":attributes},
        {"op":"rectangle","origin":[2,0,0],"size":[1,1]}
    ]));
    two_wrappers(&mut t, 2.5);
    t
}

#[test]
fn member_explode_many_rechecks_child_layers_after_unlock_and_undo() {
    for (attributes, op, property, blocked) in [
        (
            json!({"edges":[{"edge":0,"layer":"Trim"}]}),
            "layer_lock",
            "locked",
            true,
        ),
        (
            json!({"faces":[{"face":0,"layer":"Trim"}]}),
            "layer_visible",
            "visible",
            false,
        ),
    ] {
        let mut t = tagged_groups(attributes);
        let select = |t: &mut InputTest| {
            regroup_shortcut(t, Key::A, false);
            assert_eq!(t.app.selected.len(), 2);
            assert!(t.app.outliner_groups.iter().all(|row| row.layer != "Trim"));
        };
        select(&mut t);
        assert!(t.app.enabled(Action::Explode, &t.ctx));
        t.app
            .edit(&t.ctx, json!({"op":op,"layer":"Trim",(property):blocked}));
        t.step(vec![]);
        select(&mut t);
        refused(&mut t);
        t.app
            .edit(&t.ctx, json!({"op":op,"layer":"Trim",(property):!blocked}));
        t.step(vec![]);
        select(&mut t);
        assert!(t.app.enabled(Action::Explode, &t.ctx));
        regroup_shortcut(&mut t, Key::Z, false);
        select(&mut t);
        refused(&mut t);
        regroup_shortcut(&mut t, Key::Y, false);
        select(&mut t);
        assert!(t.app.enabled(Action::Explode, &t.ctx));
    }
}

fn search_and_enter(t: &mut InputTest, query: &str) {
    t.app.run(&t.ctx, Action::Search);
    for events in [
        vec![],
        vec![Input::Text(query.into())],
        vec![Input::Key {
            key: Key::Enter,
            pressed: true,
            physical_key: Some(Key::Enter),
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    ] {
        t.time += 0.06;
        let _ = t.ctx.run(
            egui::RawInput {
                events,
                time: Some(t.time),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(920., 650.),
                )),
                ..Default::default()
            },
            |ctx| t.app.search_commands(ctx),
        );
    }
    t.wait_for_model();
}

#[test]
fn member_explode_many_search_aliases_never_target_an_image() {
    for (chinese, alias) in [(true, "炸开组"), (false, "爆炸组")] {
        let mut t = separated();
        t.app.chinese = chinese;
        regroup_shortcut(&mut t, Key::A, false);
        assert!(t.app.enabled(Action::Explode, &t.ctx));
        let before = t.saved_scene();
        search_and_enter(&mut t, alias);
        assert!(!t.app.tools_open, "{alias}");
        assert_ne!(t.saved_scene(), before);
        assert!(t.app.outliner_groups.iter().all(|row| row.parent.is_none()));

        let mut t = reference_move_fixture();
        t.app.chinese = chinese;
        t.click(2.25, 0.25);
        assert!(t.app.current_reference().is_some());
        assert!(t.app.enabled(Action::Explode, &t.ctx));
        search_and_enter(&mut t, alias);
        assert!(t.app.tools_open && t.app.dialog.is_none(), "{alias}");
    }
}

#[test]
fn member_explode_many_blocked_child_explained_in_view_tree_and_search() {
    let mut t = tagged_groups(json!({"edges":[{"edge":0,"layer":"Trim"}]}));
    t.app.edit(
        &t.ctx,
        json!({"op":"layer_lock","layer":"Trim","locked":true}),
    );
    t.step(vec![]);
    regroup_shortcut(&mut t, Key::A, false);
    let ids = t.app.selected.clone();
    assert_eq!(ids.len(), 2);
    let before = t.saved_scene();
    refused(&mut t);
    let hint = t.app.command_notice.take().unwrap().1;
    assert!(hint.contains("locked") && hint.contains("layers"));
    let key = egui::Id::new("qa-explode-disabled");
    let take_hint = |t: &InputTest| {
        t.ctx.data_mut(|d| {
            let (_, text) = d.get_temp::<(egui::Pos2, String)>(key).unwrap();
            d.remove::<(egui::Pos2, String)>(key);
            text
        })
    };
    // Exercise the same menu row used by Edit, before the viewport popup.
    t.time += 0.06;
    let _ = t.ctx.run(
        egui::RawInput {
            time: Some(t.time),
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| t.app.menu_item(ui, Action::Explode));
        },
    );
    assert_eq!(take_hint(&t), hint);
    let secondary = |pos, pressed| Input::PointerButton {
        pos,
        pressed,
        button: PointerButton::Secondary,
        modifiers: Modifiers::NONE,
    };
    let pos = t.app.viewport.replay_position([2.5, 0.5, 0.]).unwrap();
    let active = egui::Id::new("qa-context-explode");
    t.ctx.data_mut(|d| d.insert_temp(active, pos));
    t.step(vec![Input::PointerMoved(pos)]);
    t.step(vec![secondary(pos, true), secondary(pos, false)]);
    t.step(vec![]);
    t.step(vec![]);
    assert!(t.ctx.data(|d| d.get_temp::<egui::Pos2>(active)).is_none());
    assert_eq!(take_hint(&t), hint);
    assert_eq!(t.app.selected, ids);
    egui::Popup::close_all(&t.ctx);
    displayed_tree_objects(&mut t);
    let row = egui::Id::new(format!("qa-tree-row-{}", ids[0]));
    let pos = t.ctx.data(|d| d.get_temp(row)).unwrap();
    tree_frame(&mut t, vec![Input::PointerMoved(pos)], Modifiers::NONE);
    for pressed in [true, false] {
        tree_frame(&mut t, vec![secondary(pos, pressed)], Modifiers::NONE);
    }
    tree_frame(&mut t, vec![], Modifiers::NONE);
    assert_eq!(take_hint(&t), hint);
    assert_eq!(t.app.selected, ids);
    egui::Popup::close_all(&t.ctx);
    t.app.chinese = true;
    search_and_enter(&mut t, "爆炸组");
    assert!(t.app.tools_open);
    let hint = take_hint(&t);
    assert!(hint.contains("锁定") && hint.contains("图层"));
    assert_eq!(t.app.selected, ids);
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn member_explode_many_rejects_component_member_scope_and_move_base() {
    let mut t = separated();
    t.click(0.5, 0.5);
    t.modified(2.5, 0.5, Modifiers::CTRL);
    t.key(Key::M);
    t.click(0.5, 0.5);
    t.hover([0.75, 0.5, 0.]);
    refused(&mut t);
    assert!(matches!(t.app.gesture, Gesture::Move { .. }));
    assert!(t.app.transform_preview.is_some());
    t.key(Key::Escape);
    assert!(t.app.enabled(Action::Explode, &t.ctx));

    let mut t = separated();
    regroup_shortcut(&mut t, Key::A, false);
    regroup_shortcut(&mut t, Key::G, false);
    t.app.run(&t.ctx, Action::EnterGroup);
    t.step(vec![]);
    assert_eq!(t.app.edit_path.len(), 1);
    regroup_shortcut(&mut t, Key::A, false);
    assert_eq!(t.app.selected.len(), 2);
    refused(&mut t);

    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","size":[1,1]},
        {"op":"rectangle","as":"panel","origin":[2,0,0],"size":[1,1]},
        {"op":"make_component","target":{"ref":"panel"}}
    ]));
    t.click(0.5, 0.5);
    t.click(0.5, 0.5);
    regroup_shortcut(&mut t, Key::G, false);
    t.time += 0.8;
    t.click(0.5, 0.5);
    t.modified(2.5, 0.5, Modifiers::CTRL);
    assert_eq!(t.app.selected.len(), 2);
    assert_eq!(t.app.component_targets().len(), 1);
    refused(&mut t);
}

#[derive(Clone, Copy)]
enum CornerPick {
    AfterSelectAll,
    BeforeGroupClicks,
    BeforeTreeClicks,
}

fn with_corner(order: CornerPick) -> InputTest {
    let mut t = super::explode_complete::two_groups_and_sheet();
    match order {
        CornerPick::AfterSelectAll => {
            regroup_shortcut(&mut t, Key::A, false);
            assert!(t.app.part_selection.is_none());
            assert!(t.app.enabled(Action::Explode, &t.ctx));
            t.modified(0., 0., Modifiers::CTRL);
        }
        CornerPick::BeforeGroupClicks | CornerPick::BeforeTreeClicks => {
            t.click(0.5, 0.5);
            t.click(0.5, 0.5);
            t.modified(0., 0., Modifiers::CTRL);
            let pick = t.app.part_selection.as_ref().unwrap();
            assert!(pick.whole);
            assert_eq!(pick.counts(), [1, 4, 1]);
            if matches!(order, CornerPick::BeforeTreeClicks) {
                let rows: Vec<_> = t
                    .app
                    .objects
                    .iter()
                    .enumerate()
                    .filter(|(_, o)| o.id != pick.id)
                    .map(|(index, _)| index)
                    .collect();
                assert_eq!(rows.len(), 2);
                for index in rows {
                    click_tree(&mut t, "row", index, Modifiers::CTRL);
                }
                t.step(vec![]);
            } else {
                t.modified(2.5, 0.5, Modifiers::CTRL);
                t.modified(4.5, 0.5, Modifiers::CTRL);
            }
        }
    }
    assert_eq!(t.app.selected.len(), 3);
    let check = |t: &InputTest| {
        let pick = t
            .app
            .part_selection
            .as_ref()
            .expect("lost the explicit corner");
        assert!(pick.matches(&t.app.selected));
        assert_eq!(pick.counts(), [1, 4, 1]);
        assert_eq!(pick.parts().filter(|p| p.closed()).count(), 2);
        let loose = pick.parts().find(|p| !p.closed()).unwrap();
        assert!(loose.whole);
        assert_eq!(loose.vertices.len(), 1);
    };
    check(&t);
    refused(&mut t);
    check(&t);
    t
}

#[test]
fn mixed_many_explicit_corner_after_select_all_must_be_subtracted_before_release() {
    let mut t = with_corner(CornerPick::AfterSelectAll);
    t.time += 0.8;
    t.modified(0., 0., Modifiers::CTRL | Modifiers::SHIFT);
    assert!(
        t.app
            .part_selection
            .as_ref()
            .is_none_or(|p| p.counts() == [0, 4, 1])
    );
    super::explode_complete::release_two(&mut t, None);
}

#[test]
fn mixed_many_explicit_corner_survives_adding_both_groups_in_view_or_tree() {
    for order in [CornerPick::BeforeGroupClicks, CornerPick::BeforeTreeClicks] {
        let mut t = with_corner(order);
        let before = t.saved_scene();
        t.time += 0.8;
        t.modified(0., 0., Modifiers::CTRL | Modifiers::SHIFT);
        assert_eq!(t.saved_scene(), before);
        assert_eq!(t.app.selected.len(), 3);
        assert!(
            t.app
                .part_selection
                .as_ref()
                .is_none_or(|p| p.counts() == [0, 4, 1])
        );
        assert!(t.app.enabled(Action::Explode, &t.ctx));
    }
}

#[test]
fn mixed_many_explicit_corner_preserves_whole_selection_for_move() {
    for order in [
        CornerPick::AfterSelectAll,
        CornerPick::BeforeGroupClicks,
        CornerPick::BeforeTreeClicks,
    ] {
        let mut t = with_corner(order);
        let initial = t.saved_scene();
        let mut expected = t.edges();
        assert_eq!(expected.len(), 12);
        t.key(Key::M);
        let Gesture::Move { ids, .. } = &t.app.gesture else {
            panic!("expected all three complete owners");
        };
        assert_eq!(ids, &t.app.selected);
        assert_eq!(ids.len(), 3);
        t.enter("125mm,0,0");
        for p in expected.iter_mut().flatten() {
            p[0] += 0.125;
        }
        assert_eq!(t.edges(), expected);
        regroup_shortcut(&mut t, Key::Z, false);
        assert_eq!(t.saved_scene(), initial);
    }
}

fn wrap_leaf(t: &mut InputTest, x: f32) {
    t.time += 0.8;
    t.click(x, 0.5);
    assert_eq!(t.app.component_targets().len(), 1);
    regroup_shortcut(t, Key::G, false);
    assert!(t.app.component_targets().is_empty());
    assert!(t.app.enabled(Action::Explode, &t.ctx));
}

fn pick_wrappers_in_tree(t: &mut InputTest) {
    let wrappers: Vec<_> = t
        .app
        .objects
        .iter()
        .enumerate()
        .filter(|(_, obj)| {
            t.app
                .outliner_groups
                .iter()
                .any(|r| r.parent.as_ref() == Some(&obj.id))
        })
        .map(|(index, _)| index)
        .collect();
    assert_eq!(wrappers.len(), 2);
    click_tree(t, "row", wrappers[1], Modifiers::NONE);
    click_tree(t, "row", wrappers[0], Modifiers::CTRL);
    assert_eq!(t.app.selected.len(), 2);
    assert!(t.app.component_targets().is_empty());
}

#[test]
fn mixed_instance_rechecks_the_leaf_layer_and_its_unselected_peer() {
    for protected_x in [4.5, 2.5] {
        let mut t = InputTest::drawing(json!([
            {"op":"rectangle","size":[1,1]},
            {"op":"rectangle","as":"panel","origin":[2,0,0],"size":[1,1]},
            {"op":"make_component","target":{"ref":"panel"}},
            {"op":"instance","target":{"ref":"panel"},"origin":[4,0,0]}
        ]));
        t.click(protected_x, 0.5);
        let id = t.app.component_targets()[0].clone();
        t.app.edit(
            &t.ctx,
            json!({
                "op":"object_layer","ids":[id],"layer":"Panels","create":true
            }),
        );
        t.step(vec![]);
        t.click(0.5, 0.5);
        t.click(0.5, 0.5);
        regroup_shortcut(&mut t, Key::G, false);
        wrap_leaf(&mut t, 4.5);
        let tagged = t.app.outliner_groups.iter().find(|r| r.id == id).unwrap();
        assert_eq!(tagged.layer, "Panels");
        assert_eq!(tagged.parent.is_some(), protected_x == 4.5);
        pick_wrappers_in_tree(&mut t);
        assert!(t.app.enabled(Action::Explode, &t.ctx));
        let writable = t.saved_scene();
        t.app.edit(
            &t.ctx,
            json!({"op":"layer_lock","layer":"Panels","locked":true}),
        );
        t.step(vec![]);
        pick_wrappers_in_tree(&mut t);
        refused(&mut t);
        regroup_shortcut(&mut t, Key::Z, false);
        assert_eq!(t.saved_scene(), writable);
        pick_wrappers_in_tree(&mut t);
        assert!(t.app.enabled(Action::Explode, &t.ctx));
        regroup_shortcut(&mut t, Key::G, true);
        assert_eq!(t.app.selected.len(), 2);
        assert_eq!(t.app.component_targets().len(), 1);
        assert!(t.app.outliner_groups.iter().all(|row| row.parent.is_none()));
        regroup_shortcut(&mut t, Key::Z, false);
        assert_eq!(t.saved_scene(), writable);
    }
}

// Definition indices may change at publication and on reopening. Compare
// which occurrence IDs belong together, including peers left outside.
fn component_families(t: &InputTest) -> Vec<Vec<String>> {
    let mut families = std::collections::BTreeMap::<usize, Vec<String>>::new();
    for row in t.app.outliner_groups.iter().filter(|r| r.component) {
        families
            .entry(row.definition.unwrap())
            .or_default()
            .push(row.id.clone());
    }
    let mut families: Vec<_> = families.into_values().collect();
    for ids in &mut families {
        ids.sort();
    }
    families.sort();
    families
}

fn move_released_leaves(t: &mut InputTest, left: [f32; 2], families: &[Vec<String>]) {
    assert_eq!(t.app.selected.len(), 2);
    assert_eq!(t.app.component_targets().len(), 2);
    assert!(!t.app.enabled(Action::Explode, &t.ctx));
    assert!(t.app.outliner_groups.iter().all(|r| r.parent.is_none()));
    assert_eq!(component_families(t), families);
    let mut expected = t.edges();
    t.key(Key::M);
    if matches!(t.app.gesture, Gesture::Idle) {
        t.click(left[0] + 0.5, 0.5);
    }
    t.enter("0,125mm,0");
    for p in expected.iter_mut().flatten() {
        if left.iter().any(|&x| (x..=x + 1.).contains(&p[0])) {
            p[1] += 0.125;
        }
    }
    assert_eq!(t.edges(), expected);
    assert_eq!(component_families(t), families);
    let moved = t.saved_scene();
    t.reopen();
    assert_eq!(t.saved_scene(), moved);
    assert_eq!(t.edges(), expected);
    assert_eq!(component_families(t), families);
}

#[test]
fn mixed_instance_two_wrappers_release_both_leaves_of_the_same_definition() {
    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","as":"panel","size":[1,1]},
        {"op":"make_component","target":{"ref":"panel"}},
        {"op":"instance","target":{"ref":"panel"},"origin":[2,0,0]},
        {"op":"instance","target":{"ref":"panel"},"origin":[4,0,0]}
    ]));
    wrap_leaf(&mut t, 2.5);
    wrap_leaf(&mut t, 4.5);
    let leaves: Vec<_> = t
        .app
        .outliner_groups
        .iter()
        .filter(|r| r.component)
        .collect();
    assert_eq!(leaves.len(), 3);
    assert_eq!(leaves.iter().filter(|r| r.parent.is_some()).count(), 2);
    assert!(leaves[0].definition.is_some());
    assert!(leaves.iter().all(|r| r.definition == leaves[0].definition));
    let children: Vec<_> = leaves
        .iter()
        .filter(|r| r.parent.is_some())
        .map(|r| r.id.clone())
        .collect();
    let families = component_families(&t);
    pick_wrappers_in_tree(&mut t);
    let selected = t.app.selected.clone();
    let grouped = t.saved_scene();
    assert!(t.app.enabled(Action::Explode, &t.ctx));
    regroup_shortcut(&mut t, Key::G, true);
    let released = t.saved_scene();
    assert_ne!(released, grouped);
    for pass in 0..2 {
        assert_eq!(t.saved_scene(), released);
        assert_eq!(t.app.selected.len(), 2);
        assert!(children.iter().all(|id| t.app.selected.contains(id)));
        assert_eq!(component_families(&t), families);
        if pass == 0 {
            regroup_shortcut(&mut t, Key::Z, false);
            assert_eq!(t.saved_scene(), grouped);
            assert_eq!(t.app.selected, selected);
            regroup_shortcut(&mut t, Key::Y, false);
        }
    }
    move_released_leaves(&mut t, [2., 4.], &families);
}

fn two_families() -> InputTest {
    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","size":[1,1]},
        {"op":"rectangle","as":"a","origin":[2,0,0],"size":[1,1]},
        {"op":"make_component","target":{"ref":"a"}},
        {"op":"rectangle","as":"b","origin":[4,0,0],"size":[1,1]},
        {"op":"make_component","target":{"ref":"b"}},
        {"op":"instance","target":{"ref":"a"},"origin":[6,0,0]},
        {"op":"instance","target":{"ref":"b"},"origin":[8,0,0]}
    ]));
    t.app.chinese = false;
    let families = component_families(&t);
    assert_eq!(families.len(), 2);
    assert!(families.iter().all(|ids| ids.len() == 2));
    t
}

#[test]
fn mixed_instance_different_definitions_restore_order_and_the_exact_loose_edge() {
    for reverse in [false, true] {
        let mut t = two_families();
        let families = component_families(&t);
        // Wrap the original of A and a copy of B. Leave both partners outside.
        wrap_leaf(&mut t, 2.5);
        wrap_leaf(&mut t, 8.5);
        assert_eq!(component_families(&t), families);
        t.time += 0.8;
        let (first, last) = if reverse { (8.5, 2.5) } else { (2.5, 8.5) };
        t.click(first, 0.5);
        t.modified(1., 0.5, Modifiers::CTRL);
        t.modified(last, 0.5, Modifiers::CTRL);
        let pick = t.app.part_selection.as_ref().unwrap();
        assert!(pick.matches(&t.app.selected));
        assert_eq!(pick.counts(), [0, 1, 0]);
        assert_eq!(pick.split_owners().0.len(), 2);
        assert!(t.app.component_targets().is_empty());
        super::explode_complete::release_two(&mut t, reverse.then_some([1., 0.5, 0.]));
        move_released_leaves(&mut t, [2., 8.], &families);
    }
}

#[test]
fn mixed_instance_one_locked_family_prevents_releasing_both_wrappers() {
    for x in [6.5, 8.5] {
        let mut t = two_families();
        t.click(x, 0.5);
        let protected = t.app.component_targets()[0].clone();
        t.app.edit(
            &t.ctx,
            json!({
                "op":"object_layer","ids":[protected],"layer":"Panels","create":true
            }),
        );
        t.step(vec![]);
        wrap_leaf(&mut t, 2.5);
        wrap_leaf(&mut t, 8.5);
        let row = t
            .app
            .outliner_groups
            .iter()
            .find(|r| r.id == protected)
            .unwrap();
        assert_eq!(row.layer, "Panels");
        assert_eq!(row.parent.is_some(), x == 8.5);
        pick_wrappers_in_tree(&mut t);
        assert!(t.app.enabled(Action::Explode, &t.ctx));
        let before = t.saved_scene();
        t.app.edit(
            &t.ctx,
            json!({"op":"layer_lock","layer":"Panels","locked":true}),
        );
        t.step(vec![]);
        pick_wrappers_in_tree(&mut t);
        refused(&mut t);
        regroup_shortcut(&mut t, Key::Z, false);
        assert_eq!(t.saved_scene(), before);
        pick_wrappers_in_tree(&mut t);
        assert!(t.app.enabled(Action::Explode, &t.ctx));
    }
}

// Resolve the expected lift from the observed tree. Grandchildren keep their
// own parent even when the two wrappers disappear in the same transaction.
fn release_nested(t: &mut InputTest, menu: Option<[f32; 3]>) {
    let before = t.saved_scene();
    let ids = t.app.selected.clone();
    let pick = t.app.part_selection.clone();
    let rows = t.app.outliner_groups.clone();
    let roots: Vec<_> = rows
        .iter()
        .filter(|r| {
            r.parent.is_none()
                && ids.contains(&r.id)
                && rows.iter().any(|c| c.parent.as_ref() == Some(&r.id))
        })
        .collect();
    assert_eq!(roots.len(), 2);
    let lifted: Vec<_> = rows
        .iter()
        .filter(|row| roots.iter().any(|r| row.parent.as_ref() == Some(&r.id)))
        .collect();
    let edges = t.edges();
    assert!(t.app.enabled(Action::Explode, &t.ctx));
    if let Some(at) = menu {
        t.context_item(at, "Explode Groups");
    } else {
        regroup_shortcut(t, Key::G, true);
    }
    let flat = t.saved_scene();
    assert_ne!(flat, before);
    for pass in 0..2 {
        assert_eq!(t.saved_scene(), flat);
        assert_eq!(t.app.selected.len(), lifted.len());
        assert!(lifted.iter().all(|r| t.app.selected.contains(&r.id)));
        let current = &t.app.outliner_groups;
        assert_eq!(current.len() + 2, rows.len());
        for row in &rows {
            let found = current.iter().find(|r| r.id == row.id);
            if roots.iter().any(|r| r.id == row.id) {
                assert!(found.is_none());
                continue;
            }
            let now = found.unwrap();
            assert_eq!(now.component, row.component);
            assert_eq!(now.name, row.name);
            assert_eq!(now.layer, row.layer);
            if row.depth == 1 {
                assert!(now.parent.is_none());
            } else {
                assert_eq!(now.parent, row.parent);
            }
            assert_eq!(now.depth, row.depth.saturating_sub(1));
        }
        let after = t.edges();
        assert_eq!(after.len(), edges.len());
        assert!(edges.iter().all(|edge| after.contains(edge)));
        if pass == 0 {
            regroup_shortcut(t, Key::Z, false);
            assert_eq!(t.saved_scene(), before);
            assert_eq!(t.app.selected, ids);
            if let Some(pick) = &pick {
                let restored = t.app.part_selection.as_ref().unwrap();
                assert!(restored.matches(&ids));
                assert_eq!(restored.split_owners(), pick.split_owners());
                assert_eq!(restored.grip.anchor.position, pick.grip.anchor.position);
            }
            regroup_shortcut(t, Key::Y, false);
        }
    }
}

#[test]
fn mixed_nested_two_ordinary_subgroups_survive_one_level_release() {
    let mut t = super::explode_complete::two_groups_and_sheet();
    t.click(2.5, 0.5);
    t.modified(4.5, 0.5, Modifiers::CTRL);
    let inner = t.app.selected.clone();
    regroup_shortcut(&mut t, Key::G, false);
    assert!(t.app.outliner_groups.iter().any(|row| row.depth == 2));
    t.time += 0.8;
    t.click(0.5, 0.5);
    t.click(0.5, 0.5);
    regroup_shortcut(&mut t, Key::G, false);
    regroup_shortcut(&mut t, Key::A, false);
    assert_eq!(t.app.selected.len(), 2);
    assert!(t.app.outliner_groups.iter().all(|row| !row.component));
    release_nested(&mut t, None);
    assert_eq!(t.app.selected.len(), 3);
    assert!(inner.iter().all(|id| t.app.selected.contains(id)));
    let flat = t.saved_scene();
    t.reopen();
    assert_eq!(t.saved_scene(), flat);
    t.view(crate::viewport::CubeFace::Top);
    t.click(2.5, 0.5);
    let group = t.app.selected[0].clone();
    assert!(inner.contains(&group));
    assert!(t.app.enabled(Action::EnterGroup, &t.ctx));
    let mut expected = t.edges();
    t.key(Key::M);
    if matches!(t.app.gesture, Gesture::Idle) {
        t.click(2.5, 0.5);
    }
    t.enter("0,125mm,0");
    for p in expected.iter_mut().flatten() {
        if (2.0..=3.0).contains(&p[0]) {
            p[1] += 0.125;
        }
    }
    assert_eq!(t.edges(), expected);
    t.key(Key::Space);
    t.time += 0.8;
    t.click(2.5, 0.625);
    t.click(2.5, 0.625);
    assert_eq!(t.app.python_console.edit_ids, [group]);
    assert!(t.app.edit_instances.is_none());
}

fn nested_instances() -> InputTest {
    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","as":"door","size":[1,1]},
        {"op":"make_component","target":{"ref":"door"}},
        {"op":"rectangle","origin":[2,0,0],"size":[1,1]},
        {"op":"rectangle","origin":[4,0,0],"size":[1,1]},
        {"op":"place_assembly","name":"Hall","origin":[2,0,0],"children":[
            {"op":"group","name":"Room","origin":[2,0,0],"children":[
                {"op":"group","name":"Frame","origin":[2,0,0],"children":[
                    {"op":"instance","target":{"ref":"door"}}
                ]},
                {"op":"instance","target":{"ref":"door"},"origin":[4,0,0]}
            ]}
        ]}
    ]));
    t.app.chinese = false;
    t.click(4.5, 0.5);
    t.click(4.5, 0.5);
    regroup_shortcut(&mut t, Key::G, false);
    t.time += 0.8;
    t
}

#[test]
fn mixed_nested_shared_instances_keep_their_path_and_move_without_the_companion() {
    let mut t = nested_instances();
    let families = component_families(&t);
    assert_eq!(families.len(), 1);
    assert_eq!(families[0].len(), 3);
    let [room, frame] = ["Room", "Frame"].map(|name| {
        t.app
            .outliner_groups
            .iter()
            .find(|r| r.name == name)
            .unwrap()
            .id
            .clone()
    });
    let door = t
        .app
        .outliner_groups
        .iter()
        .find(|r| r.parent.as_ref() == Some(&frame))
        .unwrap()
        .id
        .clone();
    t.click(6.5, 0.5);
    t.modified(3., 0.5, Modifiers::CTRL);
    t.modified(4.5, 0.5, Modifiers::CTRL);
    assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [0, 1, 0]);
    release_nested(&mut t, Some([3., 0.5, 0.]));
    assert!(t.app.selected.contains(&room));
    assert!(!t.app.selected.contains(&frame));
    assert_eq!(component_families(&t), families);
    let mut expected = t.edges();
    assert_eq!(expected.len(), 20);
    t.key(Key::M);
    if matches!(t.app.gesture, Gesture::Idle) {
        t.click(6.5, 0.5);
    }
    t.enter("0,125mm,0");
    for p in expected.iter_mut().flatten() {
        if p[0] >= 4. {
            p[1] += 0.125;
        }
    }
    assert_eq!(t.edges(), expected);
    let moved = t.saved_scene();
    t.reopen();
    assert_eq!(t.saved_scene(), moved);
    assert_eq!(component_families(&t), families);
    assert_eq!(t.edges(), expected);
    t.view(crate::viewport::CubeFace::Top);
    t.key(Key::Space);
    let mut path = Vec::new();
    for id in [room, frame, door] {
        path.push(id);
        t.time += 0.8;
        t.click(6.5, 0.625);
        t.click(6.5, 0.625);
        assert_eq!(t.app.python_console.edit_ids, path);
    }
    assert_eq!(t.app.edit_instances, Some(3));
}

fn check_nested_layer_guard(t: &mut InputTest, layer: &str) {
    let before = t.saved_scene();
    for step in [
        json!({"op":"layer_lock","layer":layer,"locked":true}),
        json!({"op":"layer_visible","layer":layer,"visible":false}),
    ] {
        pick_wrappers_in_tree(t);
        assert!(t.app.enabled(Action::Explode, &t.ctx));
        t.app.edit(&t.ctx, step);
        t.step(vec![]);
        pick_wrappers_in_tree(t);
        refused(t);
        regroup_shortcut(t, Key::Z, false);
        assert_eq!(t.saved_scene(), before);
    }
}

#[test]
fn mixed_nested_blocked_loose_grandchild_edge_protects_both_wrappers() {
    let mut t = InputTest::drawing(json!([
        {"op":"define_layer","name":"Trim"},
        {"op":"build_mesh","mesh":{
            "points":[[0,0,0],[1,0,0],[1,1,0],[0,1,0]],
            "edges":[[0,1],[1,2],[2,3],[3,0]],"faces":[[[0,1,2,3]]]
        },"attributes":{"edges":[{"edge":0,"layer":"Trim"}]}},
        {"op":"rectangle","origin":[2,0,0],"size":[1,1]},
        {"op":"rectangle","origin":[4,0,0],"size":[1,1]}
    ]));
    two_wrappers(&mut t, 2.5);
    t.click(0.5, 0.5);
    t.modified(2.5, 0.5, Modifiers::CTRL);
    regroup_shortcut(&mut t, Key::G, false);
    t.time += 0.8;
    t.click(4.5, 0.5);
    t.click(4.5, 0.5);
    regroup_shortcut(&mut t, Key::G, false);
    assert_eq!(
        t.app
            .outliner_groups
            .iter()
            .filter(|r| r.depth == 2)
            .count(),
        2
    );
    assert!(t.app.outliner_groups.iter().all(|r| r.layer != "Trim"));
    check_nested_layer_guard(&mut t, "Trim");
}

#[test]
fn mixed_nested_hidden_or_locked_descendants_and_external_peer_block_the_batch() {
    for depth in [0, 2, 3] {
        let mut t = nested_instances();
        // The outside peer, Frame, and then its own instance. The other
        // Room child remains visible even when the entire Frame is hidden.
        for _ in 0..depth {
            t.time += 0.8;
            t.click(6.5, 0.5);
            t.click(6.5, 0.5);
        }
        assert_eq!(t.app.edit_path.len(), depth);
        t.time += 0.8;
        t.click(if depth == 0 { 0.5 } else { 6.5 }, 0.5);
        let target = t.app.selected[0].clone();
        t.app.edit(
            &t.ctx,
            json!({
                "op":"object_layer","ids":[target],"layer":"Protected","create":true
            }),
        );
        t.step(vec![]);
        for _ in 0..depth {
            t.app.run(&t.ctx, Action::LeaveGroup);
            t.step(vec![]);
        }
        assert!(t.app.edit_path.is_empty());
        let tagged = t
            .app
            .outliner_groups
            .iter()
            .find(|r| r.id == target)
            .unwrap();
        assert_eq!(tagged.depth, depth);
        assert_eq!(tagged.layer, "Protected");
        check_nested_layer_guard(&mut t, "Protected");
    }
}

#[test]
fn mixed_nested_a_direct_component_is_never_a_third_wrapper() {
    let mut t = nested_instances();
    t.click(6.5, 0.5);
    t.modified(4.5, 0.5, Modifiers::CTRL);
    assert!(t.app.enabled(Action::Explode, &t.ctx));
    t.modified(0.5, 0.5, Modifiers::CTRL);
    assert_eq!(t.app.selected.len(), 3);
    assert_eq!(t.app.component_targets().len(), 1);
    refused(&mut t);
}

#[test]
fn mixed_many_select_all_undo_preserves_exact_owner_order() {
    // Each panel takes a turn as the loose companion. Wrap the other two in
    // both orders so neither generated IDs nor the order of grouping can
    // substitute for the Ctrl+A selection saved at the time of the command.
    for pair in [[2., 4.], [4., 2.], [0., 4.], [4., 0.], [0., 2.], [2., 0.]] {
        let mut t = InputTest::drawing(json!([
            {"op":"rectangle","size":[1,1]},
            {"op":"rectangle","origin":[2,0,0],"size":[1,1]},
            {"op":"rectangle","origin":[4,0,0],"size":[1,1]}
        ]));
        for x in pair {
            let [a, b] = [[x - 0.125, -0.125, 0.], [x + 1.125, 1.125, 0.]]
                .map(|p| t.app.viewport.replay_position(p).unwrap());
            t.block_drag(a, b);
            assert_eq!(t.app.selected.len(), 1);
            regroup_shortcut(&mut t, Key::G, false);
            assert!(t.app.enabled(Action::Explode, &t.ctx));
        }
        regroup_shortcut(&mut t, Key::A, false);
        let original = t.app.selected.clone();
        assert_eq!(original.len(), 3);
        assert!(t.app.part_selection.is_none());
        let grouped = t.saved_scene();
        regroup_shortcut(&mut t, Key::G, true);
        assert_eq!(t.app.selected.len(), 2);
        assert!(t.app.outliner_groups.iter().all(|row| row.parent.is_none()));
        regroup_shortcut(&mut t, Key::Z, false);
        assert_eq!(t.saved_scene(), grouped);
        assert_eq!(t.app.selected, original, "wrapper order {pair:?}");
        let pick = t
            .app
            .part_selection
            .as_ref()
            .expect("missing restored rows");
        assert!(pick.matches(&t.app.selected));
        assert_eq!(pick.parts().filter(|p| p.closed()).count(), 2);
        let sheet = pick.parts().find(|p| !p.closed()).unwrap();
        assert!(sheet.whole);
        assert_eq!(sheet.counts(), [0, 4, 1]);
    }
}
