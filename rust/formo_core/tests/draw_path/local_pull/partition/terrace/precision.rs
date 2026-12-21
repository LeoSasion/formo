// SPDX-License-Identifier: GPL-3.0-or-later
//! Regression samples for stored spines, continuation and affected walls.
use super::*;

#[test]
fn readjustment_cannot_swing_the_upper_panel_through_a_free_edge() {
    // The existing intermediate corners are 0.04 mm away from the ideal
    // axis. Reprojecting them from z=200 to z=250 straightens the wall at
    // z=300 and would move it through an unrelated edge.
    let seed = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[-1000,0,0],[0,0,0],[1000,0,0],[-1000,1000,0],[0,1000,0],[1000,1000,0],
        [-1000,0,200],[0.04,0,200],[0.04,1000,200],[-1000,1000,200],[0,0,400],
        [1000,0,400],[1000,1000,400],[0,1000,400],[-1,500,300],[0.005,500,300]],
        "edges":[[14,15]],"faces":[[[6,7,8,9]],[[10,11,12,13]],[[3,4,1,0]],[[4,5,2,1]],
        [[1,4,8,7]],[[8,7,10,13]],[[0,1,7,6]],[[4,3,9,8]],[[3,0,6,9]],[[1,2,11,10,7]],
        [[2,5,12,11]],[[5,4,8,13,12]]] }});
    expect_rejection(json!([seed, pull(0, 50.)]), "pull_contact");
}

#[test]
fn rounding_a_new_joint_can_pivot_the_upper_wall_above_the_new_cap() {
    // At local x=1024.75 m the original wall is at z=333.33333 mm.
    // Only after f32 storage does the new upper wall cross the wire.
    let seed = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[1021000,0,-3000],[1025000,0,0],[1029000,0,3000],[1021000,1000,-3000],
        [1025000,1000,0],[1029000,1000,3000],[1020625,0,-2500],[1024625,0,500],
        [1024625,1000,500],[1020625,1000,-2500],[1024750,500,333.335],[1024750,500,340]],
        "edges":[[10,11]],"faces":[[[1,2,5,4]],[[3,4,1,0]],[[6,7,8,9]],[[0,1,7,6]],
        [[1,4,8,7]],[[4,3,9,8]],[[3,0,6,9]]]}});
    expect_rejection(json!([seed, pull(0, 200.)]), "pull_contact");
}

fn pair(row: [[f64; 2]; 3]) -> Value {
    let points: Vec<_> = [0., 1000.]
        .into_iter()
        .flat_map(|y| row.map(|[x, z]| [x, y, z]))
        .collect();
    json!({"op":"build_mesh","as":"line","mesh":{"points":points,"faces":[[[0,1,4,3]],[[1,2,5,4]]]}})
}

#[test]
fn the_same_two_stored_spines_must_be_straight_regardless_of_pull_order() {
    let source = pair([
        [1104000., 1100000.],
        [1107000., 1098750.],
        [1110000., 1097500.],
    ]);
    let u = 0.1220703125;
    let (high, low) = (2600. * u, 1306.11 * u);
    for (a, b) in [(pull(0, high), pull(1, low)), (pull(1, low), pull(0, high))] {
        expect_rejection(json!([source, a, b]), "precision");
    }
}

#[test]
fn a_narrow_slope_can_cross_a_float_exponent_boundary() {
    let source = pair([[511937.5, 0.], [512062.5, 125.], [512187.5, 250.]]);
    let u = std::f64::consts::SQRT_2;
    check_sequence(
        json!([
            source,
            pull(0, 15.655517578125 * u),
            pull(1, 7.8125 * u),
            read(&json!({"ref":"line"}))
        ]),
        [14, 23, 12],
    );
}

#[test]
fn a_rising_wire_is_already_clear_when_it_crosses_the_footprint() {
    let mut seed = grid();
    seed["mesh"]["points"]
        .as_array_mut()
        .unwrap()
        .extend([json!([2600, -200, 0]), json!([4700, 5000, 5000])]);
    seed["mesh"]["edges"] = json!([[16, 17]]);
    check_sequence(
        json!([
            seed,
            pull(4, HIGH),
            pull(5, LOW),
            read(&json!({"ref":"line"}))
        ]),
        [26, 41, 18],
    );
}

#[test]
fn a_new_rectangle_cannot_disable_the_two_adjacent_caps() {
    let mut seed = grid();
    for pt in seed["mesh"]["points"].as_array_mut().unwrap() {
        pt[2] = json!(0);
    }
    let rect = change(json!({"kind":"inset_rectangle","face":4,
        "corners":[[1500,1200,400],[2200,1800,400]]}));
    expect_rejection(
        json!([seed, pull(4, 400.), pull(5, 200.), rect]),
        "opening_controls",
    );
}

#[test]
fn the_upper_side_wings_are_checked_without_blocking_the_unused_far_wall() {
    // With only a low cap movement, the shared wall and both adjacent
    // faces on the *other* panel may be affected. Its fourth wall does
    // not move. Test loose and surfaced witnesses separately.
    let base = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[-1000,0,0],[0,0,0],[1000,0,0],[-1000,1000,0],[0,1000,0],[1000,1000,0],
        [-1000,0,200],[0,0.04,200],[0,999.96,200],[-1000,1000,200],[0,0,400],
        [1000,0,400],[1000,1000,400],[0,1000,400]],
        "faces":[[[6,7,8,9]],[[10,11,12,13]],[[3,4,1,0]],[[4,5,2,1]],
        [[1,4,8,7]],[[8,7,10,13]],[[0,1,7,6]],[[4,3,9,8]],[[3,0,6,9]],[[1,2,11,10,7]],
        [[2,5,12,11]],[[5,4,8,13,12]]] }});
    for (inside, outside) in [(0.001, -2.), (999.999, 1002.)] {
        let mut seed = base.clone();
        seed["mesh"]["points"].as_array_mut().unwrap().extend([
            json!([50, inside, 300]),
            json!([50, outside, 300]),
            json!([80, outside, 340]),
        ]);
        seed["mesh"]["edges"] = json!([[14, 15], [15, 16]]);
        expect_rejection(json!([seed, pull(0, 50.)]), "pull_contact");
        seed["mesh"]["faces"]
            .as_array_mut()
            .unwrap()
            .push(json!([[14, 15, 16]]));
        expect_rejection(json!([seed, pull(0, 50.)]), "pull_contact");
    }
    let mut untouched = base;
    untouched["mesh"]["points"]
        .as_array_mut()
        .unwrap()
        .extend([json!([999.9, 500, 300]), json!([998, 500, 300])]);
    untouched["mesh"]["edges"] = json!([[14, 15]]);
    check_sequence(
        json!([untouched, pull(0, 50.), read(&json!({"ref":"line"}))]),
        [16, 24, 12],
    );
}

#[test]
fn the_same_stored_ledge_is_level_even_when_recovered_distance_has_roundoff() {
    for (row, d) in [
        (
            [
                [1028000., 1036000.],
                [1032000., 1033000.],
                [1036000., 1030000.],
            ],
            624.94,
        ),
        (
            [
                [1100000., 1100000.],
                [1104000., 1097000.],
                [1108000., 1094000.],
            ],
            244.20166015625,
        ),
        (
            [
                [1100000., 1100000.],
                [1101000., 1101000.],
                [1102000., 1102000.],
            ],
            125.04 * std::f64::consts::SQRT_2,
        ),
    ] {
        // The offset on each axis is accurate to <0.05 mm. Its scalar
        // projection is not. Both orders must reuse exactly two tips.
        for a in [0, 1] {
            check_sequence(
                json!([
                    pair(row),
                    pull(a, d),
                    pull(1 - a, d),
                    read(&json!({"ref":"line"}))
                ]),
                [12, 20, 11],
            );
        }
    }
}

#[test]
fn a_level_pull_does_not_sweep_the_unchanged_wall_on_the_other_side() {
    let seed = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[-1000,0,0],[0,0,0],[1000,0,0],[-1000,1000,0],[0,1000,0],[1000,1000,0],
            [-1000,0,200],[0,0,200],[0,1000,200],[-1000,1000,200],[-900,0.1,100],[-800,0.1,100]],
        "edges":[[10,11]],"faces":[[[1,2,5,4]],[[3,4,1,0]],[[6,7,8,9]],[[0,1,7,6]],[[1,4,8,7]],[[4,3,9,8]],[[3,0,6,9]]] }});
    for d in [200., 200.001] {
        check_sequence(
            json!([seed, pull(0, d), read(&json!({"ref":"line"}))]),
            [14, 21, 11],
        );
    }
    expect_rejection(json!([seed, pull(0, 180.)]), "pull_contact");
}

#[test]
fn two_tips_rounding_together_cannot_override_the_coordinate_limit() {
    let source = pair([
        [1028000., 1036000.],
        [1032000., 1033000.],
        [1036000., 1030000.],
    ]);
    // Both requested tips round to the existing ones, but z alone is
    // 0.056 mm away. Do not use a wider tolerance along the normal.
    expect_rejection(
        json!([source, pull(0, 625.), pull(1, 625.07)]),
        "pull_depth",
    );
}

#[test]
fn both_caps_keep_using_the_proven_reference_plane_of_a_slightly_tilted_pair() {
    for (left, right, distance) in [(10000., 11000., 400.), (1000., 2000., 8000.)] {
        // 0.008 mm across a narrow panel is within the original plane.
        // Extrapolating its normal over 10 m or 8 m loses that proof.
        let seed = pair([[0., 0.], [left, 0.], [right, 0.008]]);
        let q = read(&json!({"ref":"line"}));
        let m = check_sequence(
            json!([seed, pull(0, distance), pull(1, 200.), q]),
            [14, 23, 12],
        );
        let cap = |z: f64| {
            m["faces"]
                .as_array()
                .unwrap()
                .iter()
                .position(|f| {
                    f[0].as_array().unwrap().iter().all(|v| {
                        let p = &m["points"][v.as_u64().unwrap() as usize];
                        (p[2].as_f64().unwrap() - z * 0.001).abs() < 1e-5
                    })
                })
                .unwrap()
        };
        check_sequence(
            json!([
                seed,
                pull(0, distance),
                pull(1, 200.),
                pull(cap(200.), 20.),
                pull(cap(distance), 50.),
                q
            ]),
            [14, 23, 12],
        );
    }
}
