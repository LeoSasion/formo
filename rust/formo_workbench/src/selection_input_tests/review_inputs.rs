// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn drawing_support_preserves_partial_selection_on_cancel_and_switch() {
    for tool in [Key::C, Key::R] {
        for cancel in [Key::Escape, Key::Space] {
            let mut t = InputTest::drawing(json!([
                {"op":"rectangle","size":[2,2]},
                {"op":"rectangle","origin":[3,0,0],"size":[2,2]}
            ]));
            t.click(4., 1.);
            let original = t.app.selected.clone();
            let parts = t.app.part_selection.as_ref().unwrap().split_owners();
            let before = t.saved_scene();
            t.key(tool);
            t.click(1., 1.);
            assert!(matches!(t.app.gesture, Gesture::Drawing(_, Some(_))));
            assert_eq!(t.app.selected, original);
            t.key(cancel);
            assert!(matches!(t.app.gesture, Gesture::Idle));
            assert_eq!(t.app.selected, original);
            assert_eq!(t.app.part_selection.as_ref().unwrap().split_owners(), parts);
            assert_eq!(t.saved_scene(), before);
        }
    }
}

#[test]
fn reference_scale_drag_cancel_and_commit_share_world_corners_in_both_panes() {
    let mut t = reference_move_fixture();
    t.app.read_view_home(json!({"layout":"two"}));
    t.step(vec![]);
    t.view(crate::viewport::CubeFace::Top);
    t.click(2.25, 0.25);
    t.key(Key::S);
    let before = t.saved_scene();
    let check_preview = |t: &InputTest| {
        let first = &t.app.lookup_pane(0).unwrap().image_preview;
        let second = &t.app.lookup_pane(1).unwrap().image_preview;
        assert_eq!(first, second);
        let corners = first.as_ref().unwrap()[&0];
        assert!((corners[1][0] - 2.25).abs() < 1e-5, "{corners:?}");
        corners
    };
    t.click(2.5, 0.25);
    t.hover([2.25, 0.25, 0.]);
    check_preview(&t);
    t.key(Key::Escape);
    for slot in [0, 1] {
        assert!(t.app.lookup_pane(slot).unwrap().image_preview.is_none());
    }
    assert_eq!(t.saved_scene(), before);

    let from = t.pointer_events([2.5, 0.25, 0.], Modifiers::NONE);
    let to = t.pointer_events([2.25, 0.25, 0.], Modifiers::NONE);
    t.step(from[..2].to_vec());
    t.step(vec![to[0].clone()]);
    let draft = check_preview(&t);
    assert_eq!(t.saved_scene(), before);
    t.step(vec![to[2].clone()]);
    t.step(vec![]);
    for slot in [0, 1] {
        let pane = t.app.lookup_pane(slot).unwrap();
        assert!(pane.image_preview.is_none());
        assert_eq!(pane.visible_reference("Survey").unwrap().1.corners(), draft);
    }
    let after = t.saved_scene();
    assert_ne!(before, after);
    t.app.undo(&t.ctx);
    t.step(vec![]);
    assert_eq!(t.saved_scene(), before);
    t.app.run(&t.ctx, Action::Redo);
    t.step(vec![]);
    t.reopen();
    assert_eq!(t.saved_scene(), after);
}

#[test]
#[ignore = "requires a WGPU adapter for playback and PNG readback"]
fn face_me_playback_and_png_follow_the_saved_camera_and_section() {
    use crate::viewport::CubeFace;
    let mut t = InputTest::new();
    t.app
        .test_face_me_image(&Workbench::test_stripe_png(), "Tree.png");
    t.step(vec![]);
    t.click(1.5, 0.);
    t.hover([2.5, 0., 0.]);
    t.enter("1000mm");
    t.app.run(&t.ctx, Action::Parallel);
    let mut sources = vec![];
    for cut in [false, true] {
        if cut {
            t.app.edit(
                &t.ctx,
                json!({"op":"section_place","point":[1.5,0.25,0.],"normal":[0.,1.,0.]}),
            );
            t.step(vec![]);
        }
        for view in [CubeFace::Front, CubeFace::Right] {
            t.view(view);
            let mut source = t.app.viewport.capture_source();
            source.hide_construction_grid();
            sources.push(source);
        }
    }
    let before = t.saved_scene();
    let outputs = t.app.viewport.test_playback_and_png(&sources);
    for ((played, exported), visible) in outputs.into_iter().zip([true, true, true, false]) {
        let colors = |rgba: &[u8]| {
            [0, 2].map(|i| {
                rgba.chunks_exact(4)
                    .filter(|p| p[i] > 150 && p[1] < 40 && p[2 - i] < 100)
                    .count()
            })
        };
        let playback = colors(&played);
        let png = colors(&exported);
        assert_eq!(playback, png);
        assert_eq!(png.iter().all(|&count| count > 100), visible, "{png:?}");
    }
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn review_cancel_circle_then_move_other_face() {
    for cancel_circle in [false, true] {
        let mut t = InputTest::drawing(json!([
            {"op":"rectangle","as":"plate","size":[2,2]},
            {"op":"extrude","target":{"ref":"plate"},"height":0.2},
            {"op":"rectangle","origin":[3,0,0],"size":[2,2]}
        ]));
        t.key(Key::Space);
        t.app.run(&t.ctx, Action::SelectNone);
        t.step(vec![]);
        assert!(t.app.selected.is_empty());
        let halves = |t: &InputTest| {
            t.edges()
                .into_iter()
                .partition::<Vec<_>, _>(|edge| edge[0][0] < 2.5)
        };
        let (a, b) = halves(&t);
        assert_eq!((a.len(), b.len()), (12, 4));
        if cancel_circle {
            t.key(Key::C);
            t.point([1., 1., 0.2]);
            assert!(matches!(t.app.gesture, Gesture::Drawing(_, Some(_))));
            t.key(Key::Escape);
            assert!(matches!(t.app.gesture, Gesture::Idle));
        }
        let after_cancel = t.app.selected.clone();
        t.key(Key::M);
        let from = t.pointer_events([4., 1., 0.], Modifiers::NONE);
        let to = t.pointer_events([4., 1.5, 0.], Modifiers::NONE);
        t.step(from[..2].to_vec());
        t.step(vec![to[0].clone()]);
        t.step(vec![to[2].clone()]);
        t.step(vec![]);
        let (new_a, new_b) = halves(&t);
        assert_eq!(
            a,
            new_a,
            "A moved while dragging B, cancel={cancel_circle}, selected={after_cancel:?}, B changed={}",
            b != new_b
        );
        assert_ne!(b, new_b, "drag on B had no effect, cancel={cancel_circle}");
        assert!(
            after_cancel.is_empty(),
            "unexpected selection {after_cancel:?}"
        );
    }
}

#[test]
fn first_frame_enter_routes_bevel_settings_before_any_model_commit() {
    let mut t = bevel_scene();
    let before = t.edges();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    t.point([0.5, 0., 1.]);
    bevel_key(&mut t);
    let submit = |t: &mut InputTest, text: &str| {
        let mut batch = vec![Input::Text(text.into())];
        batch.extend([true, false].map(|pressed| Input::Key {
            key: Key::Enter,
            physical_key: Some(Key::Enter),
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        }));
        t.step(batch);
        t.step(vec![]);
    };
    for setting in ["4s", "0.5p"] {
        submit(&mut t, setting);
        assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
        assert_eq!(t.edges(), before);
    }
    submit(&mut t, "100mm");
    assert_eq!(t.edges().len(), 24);
    t.history(before);
}

#[test]
fn axis_before_typing_and_cursor_edits_after_typing_work_across_frames() {
    let button = |key, pressed| Input::Key {
        key,
        physical_key: Some(key),
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    for split in [false, true] {
        let mut t = InputTest::drawing(json!([]));
        let before = t.saved_scene();
        t.key(Key::L);
        t.click(0., 0.);
        t.hover([1., 0.3, 0.]);
        let mut events = vec![
            button(Key::ArrowRight, true),
            button(Key::ArrowRight, false),
            Input::Text("23".into()),
        ];
        if split {
            t.step(std::mem::take(&mut events));
            assert!(t.ctx.memory(|m| m.has_focus(Workbench::value_field_id())));
        }
        for key in [Key::ArrowLeft, Key::Backspace, Key::End] {
            events.extend([button(key, true), button(key, false)]);
        }
        t.step(events);
        assert_eq!(
            t.app.viewport.axis_lock,
            Some(crate::viewport::ModelAxis::X),
            "split={split}"
        );
        assert_eq!(t.app.value_text, "3");
        assert!(t.ctx.memory(|m| m.has_focus(Workbench::value_field_id())));
        t.step(vec![
            button(Key::M, true),
            Input::Text("m".into()),
            button(Key::M, false),
        ]);
        assert_eq!(t.app.tool, Tool::Line);
        assert_eq!(t.app.value_text, "3m");
        assert_eq!(t.saved_scene(), before);
        t.key(Key::Enter);
        t.step(vec![]);
        assert_eq!(t.edges().len(), 1);
        assert!(t.edges()[0].contains(&[3., 0., 0.]));
        let after = t.saved_scene();
        t.key(Key::Space);
        regroup_shortcut(&mut t, Key::Z, false);
        assert_eq!(t.saved_scene(), before);
        t.app.run(&t.ctx, Action::Redo);
        t.step(vec![]);
        t.reopen();
        assert_eq!(t.saved_scene(), after);
    }
}

#[test]
fn review_first_frame_backspace_in_array_value() {
    let mut t = mixed_drawing();
    t.click(0.5, 0.5);
    t.modified(0.25, 0.25, Modifiers::CTRL);
    t.copy_move("0,1m,0");
    assert_eq!(t.saved_guides().len(), 3);
    assert!(!t.ctx.memory(|m| m.has_focus(Workbench::value_field_id())));
    let mut events = Vec::new();
    for (key, text) in [
        (Key::Num2, "2"),
        (Key::Backspace, ""),
        (Key::Num3, "3"),
        (Key::X, "x"),
        (Key::Enter, ""),
    ] {
        for pressed in [true, false] {
            events.push(Input::Key {
                key,
                physical_key: Some(key),
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
            if pressed && !text.is_empty() {
                events.push(Input::Text(text.into()));
            }
        }
    }
    t.step(events);
    t.step(vec![]);
    let copies = t.saved_guides().len() - 2;
    assert_eq!(
        copies, 3,
        "2, Backspace, 3x, Enter created {copies} guide copies"
    );
}

#[test]
fn review_paint_alt_release_and_plain_press_in_one_frame() {
    let mut t = paint_sample_fixture();
    let before = t.saved_scene();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    t.with_modifiers(vec![], false, Modifiers::ALT);
    assert!(t.app.sampling_paint(&t.ctx));
    let click = t.pointer_events([0.5, 0.5, 0.], Modifiers::NONE);
    t.step(click[..2].to_vec());
    t.step(vec![click[2].clone()]);
    t.step(vec![]);
    let after = t.saved_scene();
    assert_eq!(
        t.app.modeling.revision(),
        Some(revision.as_str()),
        "sample changed the source from {:?} to {:?}, active paint={:?}",
        before["protos"][0]["faces"][0]["mat"],
        after["protos"][0]["faces"][0]["mat"],
        t.app.paint_material
    );
    assert_eq!(after, before);
    assert_eq!(t.app.paint_material.as_deref(), Some("Brick"));
}

fn review_picture_over_edge(lifted: bool, grouped: bool) -> InputTest {
    let mut t = InputTest::drawing(json!([{"op":"build_mesh","mesh":{
        "points":[[0,0,0],[3,0,0],[1.5,0,0],[1.5,1,0]],
        "edges":[[0,2],[2,1],[2,3]],"faces":[]
    }}]));
    t.app
        .test_reference_image(&Workbench::test_stripe_png(), "Survey.png");
    t.step(vec![]);
    t.click(1., 0.25);
    t.click(2., 0.75);
    t.step(vec![]);
    t.view(crate::viewport::CubeFace::Top);
    t.key(Key::Space);
    t.click(1.75, 0.5);
    assert!(t.app.current_reference().is_some());
    if lifted {
        t.key(Key::M);
        t.click(1.75, 0.5);
        t.enter("<0;0;250mm>");
        t.step(vec![]);
        assert_eq!(
            t.saved_scene()["reference_images"][0]["origin"][2],
            json!(0.25)
        );
        t.key(Key::Space);
        t.key(Key::Escape);
        t.click(1.75, 0.5);
        assert!(t.app.current_reference().is_some());
    }
    if grouped {
        t.app.run(&t.ctx, Action::MakeGroup);
        t.step(vec![]);
        assert_eq!(
            t.saved_scene()["groups"][1]["picture"]["material"],
            "Survey"
        );
        assert!(t.app.current_reference().is_none());
    }
    t.app.run(&t.ctx, Action::SelectNone);
    t.step(vec![]);
    assert!(t.app.selected.is_empty() && t.app.current_reference().is_none());
    t.time += 0.8;
    t
}

#[test]
fn review_picture_select_does_not_pick_farther_wire_after_grouping() {
    let mut t = review_picture_over_edge(true, true);
    let before = t.saved_scene();
    let picture = before["groups"][1]["uid"].as_str().unwrap();
    t.click(1.5, 0.5);
    assert_eq!(
        t.app.selected,
        [picture],
        "picked {:?} instead of the raised picture group",
        t.app.part_selection.as_ref().map(|p| p.grip.kind)
    );
    assert!(t.app.part_selection.is_none());
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn review_picture_move_does_not_grab_farther_wire_after_grouping() {
    let mut t = review_picture_over_edge(true, true);
    let before = t.saved_scene();
    let picture = before["groups"][1]["uid"].as_str().unwrap();
    t.key(Key::M);
    t.click(1.5, 0.5);
    if let Gesture::MoveLinked { grip, .. } = &t.app.gesture {
        panic!(
            "direct M captured the occluded {} behind the raised picture group",
            grip.kind
        );
    }
    assert!(
        matches!(t.app.gesture, Gesture::Move { .. }),
        "{:?}",
        t.app.error
    );
    assert_eq!(t.app.selected, [picture]);
    t.key(Key::Escape);
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn review_picture_controls_keep_loose_image_and_coplanar_trace_priorities() {
    for direct in [false, true] {
        for (lifted, grouped) in [(true, false), (false, true)] {
            let mut t = review_picture_over_edge(lifted, grouped);
            let before = t.saved_scene();
            if direct {
                t.key(Key::M);
            }
            t.click(1.5, 0.5);
            match (lifted, direct) {
                (true, false) => assert!(t.app.current_reference().is_some()),
                (true, true) => assert!(matches!(t.app.gesture, Gesture::MoveReference { .. })),
                (false, false) => assert!(
                    t.app
                        .part_selection
                        .as_ref()
                        .is_some_and(|p| p.grip.kind == "edge")
                ),
                (false, true) => assert!(
                    matches!(&t.app.gesture, Gesture::MoveLinked { grip, .. } if grip.kind == "edge")
                ),
            }
            t.key(Key::Escape);
            assert_eq!(t.saved_scene(), before);
        }
    }
}
#[test]
fn review_reference_rejected_copy_escape_disarms_before_deselecting() {
    let mut t = reference_move_fixture();
    t.app.chinese = false;
    let before = t.saved_scene();
    t.key(Key::M);
    crate::CONTROL_PRESS.set(true);
    t.step(vec![]);
    assert!(t.app.alternate_mode);
    t.process_input(t.pointer_events([2.25, 0.25, 0.], Modifiers::NONE));
    assert!(
        t.app
            .error
            .as_deref()
            .is_some_and(|s| s.contains("copying")),
        "{:?}",
        t.app.error
    );
    assert!(t.app.current_reference().is_some() && matches!(t.app.gesture, Gesture::Idle));
    assert_eq!(t.saved_scene(), before);

    // process_input lets the assertion distinguish a stale error from a stuck mode.
    t.process_input(
        [true, false]
            .map(|pressed| Input::Key {
                key: Key::Escape,
                physical_key: Some(Key::Escape),
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            })
            .into(),
    );
    let state = (t.app.alternate_mode, t.app.current_reference().is_some());
    assert_eq!(
        state,
        (false, true),
        "Esc should cancel copying before deselecting the image"
    );
    assert_eq!(t.saved_scene(), before);
    t.click(2.25, 0.25);
    assert!(matches!(t.app.gesture, Gesture::MoveReference { .. }));
    t.key(Key::Escape);
    assert!(t.app.current_reference().is_some());
    t.key(Key::Escape);
    assert!(t.app.current_reference().is_none());
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn drawing_support_on_visible_floor_keeps_unrelated_hidden_row_and_saved_scene() {
    for key in [Key::R, Key::C] {
        let mut t = tree_visibility_fixture();
        t.key(Key::P);
        t.click(0.5, 0.5);
        t.enter("+200mm");
        t.key(Key::Space);
        t.view(crate::viewport::CubeFace::Top);
        t.app.edit(
            &t.ctx,
            json!({"op":"scene_add","name":"Omit","camera":t.app.viewport.camera_pose()}),
        );
        t.step(vec![]);
        let omit = t.app.views[0].id.clone();
        let before = t.saved_scene();
        let hidden = t.app.objects[2].id.clone();
        let hidden_row = &before["groups"][2];
        assert_eq!(hidden_row["uid"], hidden);
        assert_eq!(hidden_row["hidden"], true);
        assert_eq!(
            before["named_scenes"]["views"][0]["hidden_objects"],
            json!([hidden])
        );
        let hidden_proto = hidden_row["proto"].as_u64().unwrap() as usize;
        let floor = before["groups"][0]["proto"].as_u64().unwrap() as usize;
        assert_eq!(
            before["protos"][floor]["faces"].as_array().unwrap().len(),
            6
        );

        click_tree(&mut t, "row", 2, Modifiers::NONE);
        let original_pick = |t: &InputTest| {
            assert!(t.app.selected.is_empty() && t.app.part_selection.is_none());
            assert_eq!(
                t.app.hidden_selection.as_slice(),
                std::slice::from_ref(&hidden)
            );
        };
        original_pick(&t);
        let (start, end) = if key == Key::R {
            ([0.25, 0.25, 0.2], [0.75, 0.75, 0.2])
        } else {
            ([0.5, 0.5, 0.2], [0.75, 0.5, 0.2])
        };
        t.key(key);
        t.point(start);
        assert!(matches!(t.app.gesture, Gesture::Drawing(_, Some(_))));
        original_pick(&t);
        t.key(Key::Escape);
        assert!(matches!(t.app.gesture, Gesture::Idle));
        original_pick(&t);
        assert_eq!(t.saved_scene(), before);

        t.point(start);
        original_pick(&t);
        t.point(end);
        t.step(vec![]);
        let after = t.saved_scene();
        let sides = if key == Key::R {
            4
        } else {
            t.app.radial_sides() as usize
        };
        // Only Floor gains a topology record. All other rows must survive verbatim.
        let mut groups = after["groups"].clone();
        let ext = groups[0].as_object_mut().unwrap().remove("ext").unwrap();
        let topology = &ext["formo.topology.v1"][0];
        assert_eq!(topology["input"], json!([8, 12, 6]));
        assert_eq!(topology["output"], json!([8 + sides, 12 + sides, 7]));
        assert_eq!(groups, before["groups"]);
        assert_eq!(
            after["protos"][hidden_proto],
            before["protos"][hidden_proto]
        );
        assert_eq!(after["named_scenes"], before["named_scenes"]);
        let mesh = &after["protos"][floor];
        assert_eq!(mesh["faces"].as_array().unwrap().len(), 7, "{key:?}");
        assert_eq!(mesh["edges"].as_array().unwrap().len(), 12 + sides);
        t.key(Key::Space);
        t.app.undo(&t.ctx);
        t.step(vec![]);
        assert_eq!(t.saved_scene(), before);
        t.app.run(&t.ctx, Action::Redo);
        t.step(vec![]);
        assert_eq!(t.saved_scene(), after);
        t.reopen();
        assert_eq!(t.saved_scene(), after);
        t.app.run(&t.ctx, Action::UnhideAll);
        t.step(vec![]);
        assert!(!t.app.objects[2].hidden);
        t.app.show_scene(&t.ctx, &omit);
        t.step(vec![]);
        assert!(t.app.objects[2].hidden);
        assert_eq!(t.saved_scene(), after);
    }
}
