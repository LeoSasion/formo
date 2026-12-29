// SPDX-License-Identifier: GPL-3.0-or-later
use formo_api::Step;
use formo_core::model::{
    display::{rotated_rectangle, rotated_rectangle_facing},
    work_plane,
};

type Point = [f64; 3];

fn check(step: Step, expected: [Point; 4]) -> [f64; 2] {
    let Step::Rectangle {
        origin,
        size: [w, h],
        plane: Some(plane),
        ..
    } = step
    else {
        panic!("expected a placed rectangle");
    };
    assert_eq!(origin, expected[0]);
    let frame = work_plane(plane).unwrap();
    for (corner, local) in
        expected
            .into_iter()
            .zip([[0., 0., 0.], [w, 0., 0.], [w, h, 0.], [0., h, 0.]])
    {
        let offset = frame.apply(local);
        assert!((0..3).all(|i| (origin[i] + offset[i] - corner[i]).abs() < 0.00005));
    }
    [w, h]
}

#[test]
fn rotated_front_keeps_the_first_corner_and_swaps_the_typed_sides_only_when_reversed() {
    let a = [1., 1., 0.];
    let b = [4., 1., 0.];
    let (length, width) = (3.000_001, 2.000_002);
    for y in [3., -1.] {
        let c = [4., y, 0.];
        let d = [1., y, 0.];
        let typed = [Some(-length), Some(width)];
        let points = [a, b, c, d];
        let step = rotated_rectangle_facing(points, typed, [0., 0., 1.]).unwrap();
        if y < 0. {
            assert_eq!(check(step, [a, d, c, b]), [width, length]);
        } else {
            assert_eq!(check(step, points), [length, width]);
        }
        assert_eq!(
            check(rotated_rectangle(points, typed).unwrap(), points),
            [length, width]
        );
    }
}

#[test]
fn rotated_front_follows_an_inclined_work_plane_in_either_direction() {
    let a = [3., -4., 5.];
    let b = [4., -3., 5.];
    let c = [5., -4., 7.];
    let d = [4., -5., 7.];
    let points = [a, b, c, d];
    let draw = |normal| rotated_rectangle_facing(points, [None; 2], normal).unwrap();
    check(draw([2., -2., -2.]), points);
    check(draw([-1., 1., 1.]), [a, d, c, b]);
}

#[test]
fn rotated_front_keeps_both_upright_turns_despite_rounded_world_corners() {
    for sign in [-1., 1.] {
        let a = [0., 100., 100.];
        let b = [2., 100., 100.];
        let y = f64::from(100.0_f32 + sign * 0.8);
        let z = f64::from(100.0_f32 + sign * 0.6);
        let points = [a, b, [2., y, z], [0., y, z]];
        let typed = [Some(2.), Some(1.)];
        let step = rotated_rectangle_facing(points, typed, [0., 0.8, 0.6]).unwrap();
        assert_eq!(check(step, points), [2., 1.]);
    }
    // A real tilt beyond the vertical still has a distinguishable front.
    let [a, b, c, d] = [
        [0., 0., 0.],
        [2., 0., 0.],
        [2., -0.0001, 1.],
        [0., -0.0001, 1.],
    ];
    let step = rotated_rectangle_facing([a, b, c, d], [None; 2], [0., 0., 1.]).unwrap();
    check(step, [a, d, c, b]);
}

#[test]
fn rotated_front_flat_small_panel_far_from_origin_is_not_upright() {
    let x = 1000.;
    let y = x + 1. / 8192.;
    let [a, b, c, d] = [[x, y, 0.], [y, y, 0.], [y, x, 0.], [x, x, 0.]];
    let step = rotated_rectangle_facing([a, b, c, d], [None; 2], [0., 0., 1.]).unwrap();
    check(step, [a, d, c, b]);
}

#[test]
fn rotated_front_rejects_invalid_planes_and_preserves_the_corner_precision_gate() {
    let mut points = [[0., 0., 0.], [3., 0., 0.], [3., -2., 0.], [0., -2., 0.]];
    for normal in [[0.; 3], [f64::NAN, 0., 1.]] {
        assert!(rotated_rectangle_facing(points, [None; 2], normal).is_err());
    }
    points[2][2] = 0.0001;
    let error = rotated_rectangle_facing(points, [None; 2], [0., 0., 1.]).unwrap_err();
    assert_eq!(error.code, "precision");
}
