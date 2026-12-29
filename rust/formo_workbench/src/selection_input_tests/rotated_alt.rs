// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::viewport::ModelAxis;
use glam::Vec3;

fn start() -> InputTest {
    let mut t = InputTest::drawing(json!([{"op":"rectangle","size":[6,6]}]));
    t.app.run(&t.ctx, Action::Tool(Tool::RotatedRectangle));
    t.click(1., 2.);
    t.hover([3., 2., 0.]);
    t
}

fn tap(t: &mut InputTest) {
    t.with_modifiers(vec![], false, Modifiers::ALT);
    t.step(vec![]);
}

fn reverse_baseline(t: &mut InputTest) {
    t.hover([3., 1., 0.]);
    tap(t);
    let angle = t.app.plane.rotated_baseline.unwrap();
    assert!((angle.abs() - 180.).abs() < 1e-5, "{angle}");
}

fn corners(t: &InputTest, y: f32, z: f32) {
    let edges = t.edges();
    for x in [1., 3.] {
        let target = Vec3::new(x, y, z);
        assert!(
            edges
                .iter()
                .flatten()
                .any(|p| Vec3::from(*p).distance(target) < 0.00005),
            "missing {target:?} in {edges:?}"
        );
    }
}

fn panel(t: &InputTest, y: f32) {
    assert_eq!(t.app.objects.len(), 1);
    assert_eq!(t.edges().len(), 8);
    let source = t.app.viewport.copy_source(&t.app.objects[0].id).unwrap();
    assert_eq!(source.internal_face_edges(&[0, 1]).unwrap().len(), 4);
    corners(t, 2., 0.);
    corners(t, y, 0.);
    assert!(t.app.plane.rotated_baseline.is_none());
}

#[test]
fn rotated_alt_pin_uses_in_plane_arrows_until_the_second_click() {
    let mut t = start();
    let before = t.saved_scene();
    t.with_modifiers(vec![], false, Modifiers::ALT);
    assert!(!t.app.plane.rotated_pinned);
    t.step(vec![]);
    assert!(t.app.plane.rotated_pinned);
    t.key(Key::ArrowLeft);
    assert_eq!(t.app.viewport.axis_lock, Some(ModelAxis::Y));
    t.key(Key::ArrowUp);
    assert_eq!(t.app.viewport.axis_lock, Some(ModelAxis::Y));
    t.key(Key::ArrowRight);
    assert_eq!(t.app.viewport.axis_lock, Some(ModelAxis::X));
    t.hover([3., 2.45, 0.]);
    let preview = t.app.value_point.unwrap().display().position;
    assert!(Vec3::from(preview).distance(Vec3::new(3., 2., 0.)) < 0.00005);
    t.click(3., 2.45);
    let Gesture::Sketch {
        start,
        second: Some(end),
    } = &t.app.gesture
    else {
        panic!("missing pinned base");
    };
    assert_eq!(start.normal, [0., 0., 1.]);
    assert_eq!(*end, preview);
    assert!(t.app.viewport.axis_lock.is_none());
    assert_eq!(t.saved_scene(), before);
    t.hover([3., 3., 0.]);
    t.enter("1m;0");
    panel(&t, 3.);
}

#[test]
fn rotated_alt_pin_toggles_and_a_typed_base_releases_the_axis() {
    let mut t = start();
    let before = t.saved_scene();
    tap(&mut t);
    assert!(t.app.plane.rotated_pinned);
    tap(&mut t);
    assert!(!t.app.plane.rotated_pinned);
    tap(&mut t);
    t.key(Key::ArrowRight);
    assert_eq!(t.app.viewport.axis_lock, Some(ModelAxis::X));
    t.enter("2m;0");
    assert!(t.app.viewport.axis_lock.is_none());
    reverse_baseline(&mut t);
    t.key(Key::Escape);
    assert!(t.app.plane.rotated_baseline.is_none());
    assert!(!t.app.plane.rotated_pinned);
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn rotated_alt_relative_zero_checks_the_actual_side_then_allows_a_retry() {
    let mut t = start();
    let flat = t.edges();
    t.enter("2m;0");
    reverse_baseline(&mut t);
    let angle = t.app.plane.rotated_baseline;
    // Crossing back over the base must not change the stored reference.
    t.hover([3., 4., 0.]);
    // y = -1 crosses the support. Interpreting 0 as absolute would accept y = 5.
    refuse_tool_value(&mut t, "3m;0");
    assert_eq!(t.app.plane.rotated_baseline, angle);
    assert!(t.app.value_invalid);
    t.step(vec![]);
    t.enter("1m;0");
    panel(&t, 1.);
    t.history(flat);
    t.reopen();
    panel(&t, 1.);
}

#[test]
fn rotated_alt_second_tap_restores_absolute_angles() {
    let mut t = start();
    t.enter("2m;0");
    reverse_baseline(&mut t);
    tap(&mut t);
    assert!(t.app.plane.rotated_baseline.is_none());
    t.enter("1m;0");
    panel(&t, 3.);
}

#[test]
fn rotated_alt_negative_quarter_turn_from_reverse_raises_the_far_edge() {
    let mut t = start();
    t.enter("2m;0");
    reverse_baseline(&mut t);
    t.enter("1m;-90");
    assert_eq!(t.app.objects.len(), 2);
    corners(&t, 2., 1.);
    assert!(t.app.plane.rotated_baseline.is_none());
}

#[test]
fn rotated_alt_relative_flat_on_a_locked_vertical_plane_cannot_overlap_support() {
    let mut t = start();
    t.key(Key::ArrowLeft);
    t.enter("2m;0");
    // A top view would see both the XZ plane and the width dial edge-on.
    t.app.run(&t.ctx, Action::Isometric);
    t.step(vec![]);
    // In the +Y-normal plane, +90 degrees about +X points along world +Y.
    t.hover([3., 3., 0.]);
    tap(&mut t);
    let angle = t.app.plane.rotated_baseline.unwrap();
    assert!((angle - 90.).abs() < 1e-5, "{angle}");
    refuse_tool_value(&mut t, "1m;0");
    t.step(vec![]);
    t.enter("1m;-45");
    assert_eq!(t.app.objects.len(), 2);
    let offset = std::f32::consts::FRAC_1_SQRT_2;
    corners(&t, 2. + offset, -offset);
}

#[test]
fn rotated_alt_held_motion_bypasses_axis_magnet_without_pinning() {
    let mut t = shape_axis_scene(Tool::RotatedRectangle);
    let before = t.saved_scene();
    t.click(-2., 0.);
    t.hover([2., 0.16, 0.]);
    assert!(t.app.value_point.unwrap().position[1].abs() < 1e-5);
    let p = t.app.viewport.replay_position([2., -0.16, 0.]).unwrap();
    t.with_modifiers(vec![], false, Modifiers::ALT);
    t.with_modifiers(vec![Input::PointerMoved(p)], false, Modifiers::ALT);
    assert!((t.app.value_point.unwrap().position[1] + 0.16).abs() < 1e-5);
    t.step(vec![]);
    assert!(!t.app.plane.rotated_pinned);
    assert!(t.app.plane.rotated_baseline.is_none());
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn rotated_alt_focus_loss_cannot_finish_a_tap_on_either_dial() {
    for width in [false, true] {
        let mut t = start();
        let before = t.saved_scene();
        if width {
            t.enter("2m;0");
            t.hover([3., 1., 0.]);
        }
        t.with_modifiers(vec![], false, Modifiers::ALT);
        t.step(vec![
            Input::WindowFocused(false),
            Input::WindowFocused(true),
        ]);
        t.step(vec![]);
        assert!(!t.app.plane.rotated_pinned);
        assert!(t.app.plane.rotated_baseline.is_none());
        assert_eq!(t.saved_scene(), before);
    }
}
