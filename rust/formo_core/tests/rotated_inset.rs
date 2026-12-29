// SPDX-License-Identifier: GPL-3.0-or-later
use formo_core::model::display::rotated_rectangle_inset as inset;

const UP: [f64; 3] = [0., 0., 1.];
const ZERO: [f64; 3] = [0.; 3];

fn close(actual: [f64; 3], expected: [f64; 3]) {
    assert!(
        (0..3).all(|i| (actual[i] - expected[i]).abs() < 1e-12),
        "{actual:?} vs {expected:?}"
    );
}

#[test]
fn rotated_inset_keeps_exact_anchor_and_both_lengths_in_each_winding() {
    let anchor = [2e-8, -3e-8, 0.];
    let (length, width) = (2.000_003, 1.000_002);
    for sign in [1., -1.] {
        let b = [1.2 * sign, 1.6 * sign, 0.];
        let d = [-0.8, 0.6, 0.];
        let c = [b[0] + d[0], b[1] + d[1], 0.];
        let [a, first, opposite, last] = inset(
            [ZERO, b, c, d],
            [Some(-length), Some(width)],
            UP,
            anchor,
            [0., 0., -2.],
        )
        .unwrap()
        .unwrap();
        assert_eq!(a, anchor);
        let x = [a[0] + sign * length * 0.6, a[1] + sign * length * 0.8, 0.];
        let y = [a[0] - width * 0.8, a[1] + width * 0.6, 0.];
        close(first, if sign > 0. { x } else { y });
        close(last, if sign > 0. { y } else { x });
        close(opposite, [x[0] + y[0] - a[0], x[1] + y[1] - a[1], 0.]);
    }
}

#[test]
fn rotated_inset_restores_the_inclined_support_from_a_rounded_dial() {
    let anchor = [2., -2.125, 1.25];
    let exact = [
        anchor,
        [4., -2.125, 1.25],
        [4., -1.325, 1.85],
        [2., -1.325, 1.85],
    ];
    let support = [0., -0.6, 0.8];
    let display = |p: [f64; 3]| p.map(|x| f64::from(x as f32));
    let result = inset(
        exact.map(display),
        [Some(2.), Some(1.)],
        display(support),
        anchor,
        support,
    )
    .unwrap()
    .unwrap();
    for (actual, expected) in result.into_iter().zip(exact) {
        close(actual, expected);
    }
}

#[test]
fn rotated_inset_keeps_upright_rectangles_independent_but_refuses_a_flat_plane_mismatch() {
    let wall = [ZERO, [2., 0., 0.], [2., 0., 1.], UP];
    assert!(inset(wall, [None; 2], UP, ZERO, UP).unwrap().is_none());
    let flat = [ZERO, [2., 0., 0.], [2., 1., 0.], [0., 1., 0.]];
    for locked in [[0., 1., 0.], [1e-8, 0., 1.]] {
        assert!(inset(flat, [None; 2], locked, ZERO, UP).is_err());
    }
}

#[test]
fn rotated_inset_distinguishes_off_plane_from_unresolved_tilt() {
    let draw = |z| {
        inset(
            [ZERO, [2., 0., 0.], [2., 1., z], [0., 1., z]],
            [None; 2],
            UP,
            ZERO,
            UP,
        )
    };
    for z in [0.0001, -0.01] {
        assert!(draw(z).unwrap().is_none());
    }
    for z in [0.00005, -0.00001, f64::from(0.00001_f32)] {
        assert!(draw(z).is_err());
    }
}

#[test]
fn rotated_inset_rechecks_combined_displacement_instead_of_adding_tolerances() {
    let flat = [ZERO, [2., 0., 0.], [2., 1., 0.], [0., 1., 0.]];
    let typed = [Some(2.000_03), None];
    assert!(inset(flat, typed, UP, ZERO, UP).unwrap().is_some());
    assert!(inset(flat, typed, UP, [0.00003, 0., 0.], UP).is_err());
    assert!(inset(flat, typed, UP, [0., 0., 0.00005], UP).is_err());
    assert!(inset(flat, typed, UP, [f64::NAN; 3], UP).is_err());
    assert!(inset(flat, typed, UP, ZERO, ZERO).is_err());
}
