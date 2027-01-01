// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

fn navigate(
    key: Key,
    button: PointerButton,
    modifiers: Modifiers,
    after_release: Option<Input>,
) -> crate::viewport::HomeCamera {
    let mut t = InputTest::new();
    if key == Key::M {
        t.click(1., 0.5);
    }
    t.key(key);
    if key == Key::L {
        t.click(0., 0.);
    }
    let anchor = |t: &InputTest| match &t.app.gesture {
        Gesture::MoveLinked { grip, .. } => grip.anchor.display().position,
        Gesture::Line { points, .. } => points[0].position,
        _ => panic!("lost {key:?} gesture"),
    };
    let base = anchor(&t);
    let revision = t.app.modeling.revision().unwrap().to_owned();
    let start = if button == PointerButton::Primary {
        let cube = egui::pos2(874., 42.);
        assert!(t.app.viewport.cube_at(cube));
        cube
    } else {
        egui::pos2(400., 300.)
    };
    let press = |pos, pressed| Input::PointerButton {
        pos,
        pressed,
        button,
        modifiers,
    };
    let initial = t.app.viewport.camera_pose();
    t.step(vec![Input::PointerMoved(start), press(start, true)]);
    let mid = start + egui::vec2(-48., 31.);
    t.with_modifiers(vec![Input::PointerMoved(mid)], false, modifiers);
    let during = t.app.viewport.camera_pose();
    assert_ne!(during, initial);
    let end = mid + egui::vec2(-22., 14.);
    let mut events = vec![Input::PointerMoved(end), press(end, false)];
    events.extend(after_release);
    t.step(events);
    let released = t.app.viewport.camera_pose();
    assert_ne!(released, during, "dropped the last segment of {button:?}");
    assert_eq!(anchor(&t), base);
    t.key(Key::Escape);
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    released
}

#[test]
fn line_orbit_and_move_pan_stop_at_middle_release() {
    for (key, modifiers) in [(Key::L, Modifiers::NONE), (Key::M, Modifiers::SHIFT)] {
        let pose = |tail| navigate(key, PointerButton::Middle, modifiers, tail);
        let expected = pose(None);
        assert_eq!(
            pose(Some(Input::PointerMoved(egui::pos2(612., 204.)))),
            expected
        );
        assert_eq!(pose(Some(Input::PointerGone)), expected);
    }
}

#[test]
fn cube_drag_stops_at_primary_release_during_move() {
    let pose = |tail| navigate(Key::M, PointerButton::Primary, Modifiers::NONE, tail);
    let expected = pose(None);
    assert_eq!(
        pose(Some(Input::PointerMoved(egui::pos2(612., 204.)))),
        expected
    );
    assert_eq!(pose(Some(Input::PointerGone)), expected);
}

#[test]
fn fast_middle_pan_uses_shift_at_release_and_ignores_later_motion() {
    let mut t = InputTest::new();
    t.key(Key::L);
    t.click(0., 0.);
    let before = t.app.viewport.camera_pose();
    let start = egui::pos2(400., 300.);
    let end = start + egui::vec2(46., 35.);
    let middle = |pos, pressed, modifiers| Input::PointerButton {
        pos,
        pressed,
        button: PointerButton::Middle,
        modifiers,
    };
    t.step(vec![
        Input::PointerMoved(start),
        middle(start, true, Modifiers::NONE),
        middle(start, false, Modifiers::NONE),
        Input::PointerMoved(end),
    ]);
    assert_eq!(t.app.viewport.camera_pose(), before);
    t.with_modifiers(
        vec![
            Input::PointerMoved(start),
            middle(start, true, Modifiers::SHIFT),
            Input::PointerMoved(end),
            middle(end, false, Modifiers::SHIFT),
            Input::PointerGone,
        ],
        false,
        Modifiers::NONE,
    );
    let after = t.app.viewport.camera_pose();
    assert_eq!(before.orbit().yaw, after.orbit().yaw);
    assert_ne!(before.target, after.target);
    assert!(t.app.gesture.drawing_line());
}

#[test]
fn pointer_boundary_middle_release_ignores_a_later_primary_click() {
    for streamed in [false, true] {
        for modifiers in [Modifiers::NONE, Modifiers::SHIFT] {
            let navigate = |next_click: bool| {
                let mut t = InputTest::new();
                t.key(Key::L);
                t.click(0., 0.);
                let before = t.app.viewport.camera_pose();
                let start = egui::pos2(400., 300.);
                let end = egui::pos2(461., 347.);
                let middle = |pos, pressed| Input::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Middle,
                    modifiers,
                };
                let mut events = vec![Input::PointerMoved(start), middle(start, true)];
                if streamed {
                    t.step(std::mem::take(&mut events));
                    t.with_modifiers(
                        vec![Input::PointerMoved(egui::pos2(426., 315.))],
                        false,
                        modifiers,
                    );
                }
                events.extend([Input::PointerMoved(end), middle(end, false)]);
                if next_click {
                    let at = egui::pos2(635., 215.);
                    events.extend(InputTest::modified_block_events(at, at, Modifiers::NONE));
                }
                t.with_modifiers(events, false, Modifiers::NONE);
                let after = t.app.viewport.camera_pose();
                assert_ne!(after, before);
                assert!(t.app.gesture.drawing_line());
                after
            };
            assert_eq!(
                navigate(true),
                navigate(false),
                "streamed={streamed} modifiers={modifiers:?}"
            );
        }
    }
}

#[test]
fn pointer_boundary_click_drifting_off_cube_keeps_the_selected_edge() {
    let mut t = InputTest::new();
    t.click(1., 0.5);
    let camera = t.app.viewport.camera_pose();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    let center = egui::pos2(874., 42.);
    assert!(t.app.viewport.cube_at(center));
    // Use the real hit silhouette, including the compact cube's extended target.
    let outside = (1..100)
        .map(|dx| center - egui::vec2(dx as f32, 0.))
        .find(|&p| !t.app.viewport.cube_at(p))
        .unwrap();
    let inside = outside + egui::vec2(1., 0.);
    assert!(t.app.viewport.cube_at(inside));
    assert!(inside.distance(outside) < t.ctx.options(|o| o.input_options.max_click_dist));
    t.block_drag(inside, outside);
    assert_eq!(t.app.viewport.camera_pose(), camera);
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    assert_eq!(t.app.part_selection.as_ref().unwrap().edges, [0]);
}

#[test]
fn orbit_and_zoom_follow_shift_at_primary_release() {
    for (key, tool) in [(Key::O, Tool::Orbit), (Key::Z, Tool::Zoom)] {
        for streamed in [false, true] {
            for (release, tail) in [
                (Modifiers::SHIFT, Modifiers::NONE),
                (Modifiers::NONE, Modifiers::SHIFT),
            ] {
                let mut t = InputTest::new();
                t.app.run(&t.ctx, Action::Isometric);
                t.app.run(&t.ctx, Action::Perspective);
                t.key(key);
                assert_eq!(t.app.tool, tool);
                let start = egui::pos2(415., 365.);
                let end = start + egui::vec2(84., -110.);
                let mut events = InputTest::modified_block_events(start, end, release);
                if streamed {
                    let mut first: Vec<_> = events.drain(..2).collect();
                    first.push(Input::PointerMoved(start.lerp(end, 0.5)));
                    t.with_modifiers(first, false, release);
                }
                let before = t.app.viewport.camera_pose();
                // Shift changed after mouse-up, before the next repaint.
                t.with_modifiers(events, false, tail);
                let after = t.app.viewport.camera_pose();
                if tool == Tool::Orbit {
                    assert_eq!(after.orbit().yaw == before.orbit().yaw, release.shift);
                    if release.shift {
                        assert_ne!(after.target, before.target);
                    }
                } else if release.shift {
                    assert!(after.fov_deg < before.fov_deg);
                    assert_eq!(after.eye(), before.eye());
                    assert_eq!(after.target, before.target);
                } else {
                    assert_eq!(after.fov_deg, before.fov_deg);
                    assert!(after.distance < before.distance);
                }
            }
        }
    }
}

#[test]
fn two_button_pan_releases_cannot_become_a_move_or_selection() {
    use PointerButton::{Middle, Primary};

    for moving in [true, false] {
        for (first, last) in [(Middle, Primary), (Primary, Middle)] {
            let mut t = InputTest::new();
            t.click(1., 0.5);
            if moving {
                t.key(Key::M);
            }
            let before = t.edges();
            let revision = t.app.modeling.revision().unwrap().to_owned();
            let camera = t.app.viewport.camera_pose();
            let a = egui::pos2(400., 300.);
            let b = a + egui::vec2(40., 24.);
            let button = |button, pos, pressed| Input::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            };
            t.step(vec![Input::PointerMoved(a), button(Middle, a, true)]);
            t.step(vec![button(Primary, a, true)]);
            t.step(vec![Input::PointerMoved(b)]);
            let panned = t.app.viewport.camera_pose();
            assert_ne!(camera.target, panned.target);
            assert_eq!(camera.orbit().yaw, panned.orbit().yaw);

            // The button still held after the pan does not own a new modeling press.
            t.step(vec![button(first, b, false)]);
            t.step(vec![button(last, b, false)]);
            assert_eq!(t.app.viewport.camera_pose(), panned);
            assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
            assert_eq!(t.edges(), before);
            assert_eq!(t.app.part_selection.as_ref().unwrap().edges, [0]);
            if moving {
                assert!(matches!(t.app.gesture, Gesture::MoveLinked { .. }));
            }
            // A new press after the chord is still usable.
            t.key(Key::Space);
            t.click(1.5, 0.5);
            assert_eq!(t.app.part_selection.as_ref().unwrap().faces.len(), 1);
        }
    }
}

fn click_then_move(t: &mut InputTest, button: PointerButton, point: [f32; 3], drift: bool) {
    let pos = t.app.viewport.replay_position(point).unwrap();
    let mut events = vec![Input::PointerMoved(pos)];
    events.extend([true, false].map(|pressed| Input::PointerButton {
        button,
        pos,
        pressed,
        modifiers: Modifiers::NONE,
    }));
    if drift {
        events.push(Input::PointerMoved(
            t.app.viewport.replay_position([1.5, 0.5, 0.]).unwrap(),
        ));
    }
    t.step(events);
}

#[test]
fn pointer_boundary_secondary_click_targets_released_edge() {
    for drift in [false, true] {
        let mut t = InputTest::new();
        click_then_move(&mut t, PointerButton::Secondary, [1., 0.5, 0.], drift);
        let part = t.app.part_selection.as_ref().unwrap();
        assert_eq!(part.edges, [0], "drift {drift}");
        assert!(part.faces.is_empty());
    }
}

#[test]
fn pointer_boundary_middle_double_click_recenters_at_release() {
    let recenter = |drift| {
        let mut t = InputTest::new();
        let before = t.app.viewport.camera_pose();
        for moved in [false, drift] {
            click_then_move(&mut t, PointerButton::Middle, [0.5, 0.5, 0.], moved);
        }
        let after = t.app.viewport.camera_pose();
        assert_ne!(after, before, "drift {drift}");
        after
    };
    assert_eq!(recenter(false), recenter(true));
}
