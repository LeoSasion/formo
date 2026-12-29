// SPDX-License-Identifier: GPL-3.0-or-later
//! Qt tools/rotated_rectangle.py and test_rotated_rectangle_protractors.py
//! measure the first angle in the drawing plane and the second about the base.
use super::*;
use glam::Vec3;

fn started() -> InputTest {
    let mut t = InputTest::drawing(json!([]));
    t.app.edit(
        &t.ctx,
        json!({"op":"units_set","settings":{"length":"mm","precision":3}}),
    );
    t.step(vec![]);
    t.app.run(&t.ctx, Action::Tool(Tool::RotatedRectangle));
    t.click(0., 0.);
    t.hover([1., 0., 0.]);
    t
}

fn base(t: &InputTest) -> Option<Vec3> {
    let Gesture::Sketch { second, .. } = &t.app.gesture else {
        panic!("lost the rotated rectangle gesture");
    };
    second.map(Vec3::from)
}

fn check_edges(t: &InputTest, along: Vec3, across: Vec3) {
    let edges = t.edges();
    assert_eq!(edges.len(), 4);
    let corners = [Vec3::ZERO, along, along + across, across, Vec3::ZERO];
    let near = |a: [f32; 3], b: Vec3| Vec3::from(a).distance(b) < 0.00005;
    for side in corners.windows(2) {
        assert!(
            edges.iter().any(|&[a, b]| {
                near(a, side[0]) && near(b, side[1]) || near(b, side[0]) && near(a, side[1])
            }),
            "missing {side:?} in {edges:?}"
        );
    }
}

#[test]
fn rotated_values_mm_base_and_upright_width_survive_history_reopen_and_pull() {
    let mut t = started();
    let camera = t.app.viewport.camera_pose();
    let before = t.saved_scene();
    let along = Vec3::new(1.2990381, 0.75, 0.);
    t.enter("1500mm;30");
    assert!(base(&t).unwrap().distance(along) < 0.00005);
    assert_eq!(t.saved_scene(), before);
    t.hover([0., 1., 0.]);
    t.enter("500mm;90");
    let across = Vec3::Z * 0.5;
    check_edges(&t, along, across);
    assert_eq!(t.app.viewport.camera_pose(), camera);
    let saved = t.saved_scene();
    t.history(vec![]);
    t.reopen();
    assert_eq!(t.saved_scene(), saved);
    check_edges(&t, along, across);
    t.view(crate::viewport::CubeFace::Front);
    t.key(Key::P);
    t.point(((along + across) * 0.5).to_array());
    t.enter("+200mm");
    assert_eq!(t.edges().len(), 12);
}

#[test]
fn rotated_values_signed_angles_and_bare_lengths_use_different_units() {
    let mut t = started();
    t.enter("1500;-30");
    let along = Vec3::new(1.2990381, -0.75, 0.);
    assert!(base(&t).unwrap().distance(along) < 0.00005);
    // The cursor points above the base in the drawing plane. An explicit
    // negative tilt must still send the far edge below that plane.
    t.hover([0., 1., 0.]);
    t.enter("500;-30°");
    check_edges(&t, along, Vec3::new(0.21650635, 0.375, -0.25));
}

#[test]
fn rotated_values_reversed_base_and_explicit_flat_width_ignore_cursor_side() {
    let mut t = started();
    t.enter("-1000；90deg");
    assert!(base(&t).unwrap().distance(Vec3::NEG_Y) < 0.00005);
    t.hover([-1., 0., 0.]);
    t.enter("500;0");
    check_edges(&t, Vec3::NEG_Y, Vec3::X * 0.5);
}

#[test]
fn rotated_values_invalid_pairs_keep_the_stage_and_allow_correction() {
    let mut t = started();
    let before = t.saved_scene();
    let camera = t.app.viewport.camera_pose();
    for (expected, invalid, valid) in [
        (None, ["0;30", "1500;30mm", "1500;30;60"], "1500;0"),
        (
            Some(Vec3::X * 1.5),
            ["-500;90", "500;", "500;90mm"],
            "500;90",
        ),
    ] {
        for text in invalid {
            refuse_tool_value(&mut t, text);
            assert_eq!(base(&t), expected);
            assert_eq!(t.app.value_text, text);
            assert!(t.app.value_invalid);
            assert_eq!(t.app.viewport.camera_pose(), camera);
            assert_eq!(t.saved_scene(), before);
            // The invalid entry stays selected for a keyboard correction.
            t.step(vec![]);
        }
        t.enter(valid);
        if expected.is_none() {
            t.hover([0., 1., 0.]);
        }
    }
    check_edges(&t, Vec3::X * 1.5, Vec3::Z * 0.5);
}

#[test]
fn rotated_values_escape_discards_the_typed_base_before_a_new_rectangle() {
    let mut t = started();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    let before = t.saved_scene();
    t.enter("1500;30");
    assert!(base(&t).is_some());
    t.hover([0., 1., 0.]);
    t.key(Key::Escape);
    assert!(matches!(t.app.gesture, Gesture::Idle));
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    assert_eq!(t.saved_scene(), before);
    t.click(0., 0.);
    t.hover([1., 0., 0.]);
    t.enter("1000");
    t.hover([0., 1., 0.]);
    t.enter("+500mm");
    check_edges(&t, Vec3::X, Vec3::Y * 0.5);
}

#[test]
fn rotated_values_single_lengths_still_follow_the_cursor_on_both_steps() {
    let mut t = started();
    t.hover([0., 1., 0.]);
    t.enter("1000mm");
    assert!(base(&t).unwrap().distance(Vec3::Y) < 0.00005);
    t.hover([1., 0., 0.]);
    t.enter("500");
    check_edges(&t, Vec3::Y, Vec3::X * 0.5);
}

#[test]
fn rotated_values_both_angles_follow_the_vertical_work_plane() {
    let mut t = InputTest::drawing(json!([]));
    t.view(crate::viewport::CubeFace::Front);
    t.app.run(&t.ctx, Action::Tool(Tool::RotatedRectangle));
    t.point([0.; 3]);
    let Gesture::Sketch { start, .. } = &t.app.gesture else {
        panic!("missing vertical plane");
    };
    let normal = Vec3::from(start.normal);
    assert!(normal.y.abs() > 0.99999);
    // The zero direction on this plane is X. The base turns in the XZ
    // plane, then the width swings toward the plane normal, not world Z.
    let along = normal.cross(Vec3::X);
    t.hover([1., 0., 0.]);
    t.enter("1m;90");
    assert!(base(&t).unwrap().distance(along) < 0.00005);
    t.hover([-1., 0., 0.]);
    t.enter("500mm;90");
    check_edges(&t, along, normal * 0.5);
}

#[test]
fn rotated_values_unrepresentable_base_cannot_advance_the_gesture() {
    let mut t = InputTest::drawing(json!([{"op":"build_mesh","mesh":{
        "points":[[8192,0,0],[8192,2,0]],"edges":[[0,1]],"faces":[]
    }}]));
    t.app.run(&t.ctx, Action::Tool(Tool::RotatedRectangle));
    t.click(8192., 0.);
    t.hover([8192.5, 0., 0.]);
    let Gesture::Sketch { start, .. } = &t.app.gesture else {
        panic!("missing snapped endpoint");
    };
    assert_eq!(start.position, [8192., 0., 0.]);
    // f32(8192.2) overshoots by 0.1953125 mm.
    refuse_tool_value(&mut t, "200mm;0");
    assert_eq!(base(&t), None);
    t.step(vec![]);
    t.enter("250mm;0");
    assert_eq!(base(&t), Some(Vec3::new(8192.25, 0., 0.)));
}
