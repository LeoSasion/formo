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
