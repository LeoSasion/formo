// SPDX-License-Identifier: GPL-3.0-or-later
//! A contact belongs to an edge in a local fan. Neither the number of
//! steps in the row nor the order of the strokes determines its role.
use super::*;

fn counts(h: [f64; 3]) -> [usize; 3] {
    let n = h.windows(2).filter(|w| w[0] == w[1]).count();
    [28 - 2 * n, 48 - 3 * n, 23 - n]
}

fn top(m: &Value, cell: usize, height: f64) -> usize {
    let xs = [0., 1.25, 2.5, 5.];
    let caps: Vec<_> = m["faces"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .filter(|(id, face)| {
            let vertices = face[0].as_array().unwrap();
            vertices.len() == 4
                && on(m, *id, height)
                && vertices.iter().all(|v| {
                    let x = m["points"][v.as_u64().unwrap() as usize][0]
                        .as_f64()
                        .unwrap();
                    x == xs[cell] || x == xs[cell + 1]
                })
        })
        .map(|(i, _)| i)
        .collect();
    assert_eq!(caps.len(), 1, "cell {cell} at {height} mm");
    caps[0]
}

fn row(seed: Value, order: [usize; 3], heights: [f64; 3]) -> Vec<Value> {
    let mut ops = vec![seed];
    ops.extend(order.map(|i| pull(3 + i, heights[i])));
    ops
}

fn check_row(steps: &[Value], h: [f64; 3]) -> Value {
    let mut all = steps.to_vec();
    all.push(read(&json!({"ref":"line"})));
    let mesh = check_sequence(json!(all), counts(h));
    for (k, v) in h.into_iter().enumerate() {
        top(&mesh, k, v);
    }
    for (i, x) in [1.25, 2.5].into_iter().enumerate() {
        let mut bands = vec![];
        for (id, face) in mesh["faces"].as_array().unwrap().iter().enumerate() {
            if face[0]
                .as_array()
                .unwrap()
                .iter()
                .all(|v| mesh["points"][v.as_u64().unwrap() as usize][0] == x)
            {
                let mut band = levels(&mesh, id);
                band.sort_by(f64::total_cmp);
                assert_eq!(band.len(), 4);
                assert!((band[1] - band[0]).abs() < 1e-6 && (band[3] - band[2]).abs() < 1e-6);
                bands.push([band[0], band[3]]);
            }
        }
        bands.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let (low, high) = (h[i].min(h[i + 1]), h[i].max(h[i + 1]));
        let expected = if low == high {
            vec![0., low]
        } else {
            vec![0., low, low, high]
        };
        assert_eq!(bands.len() * 2, expected.len());
        for (z, mm) in bands.into_iter().flatten().zip(expected) {
            assert!((z - mm * 0.001).abs() < 1e-6);
        }
    }
    mesh
}

#[test]
fn every_order_preserves_both_contacts_and_three_editable_caps() {
    for order in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ] {
        for h in [
            [300., 400., 200.],
            [300., 200., 400.],
            [300., 300., 300.],
            [300., 300., 450.],
            [200., 300., 400.],
        ] {
            let mut seed = grid();
            seed["mesh"]["edges"] = json!([[9, 5], [6, 10], [10, 9], [6, 5]]);
            for (i, face) in seed["mesh"]["faces"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .enumerate()
            {
                face[0]
                    .as_array_mut()
                    .unwrap()
                    .rotate_left((i + order[0]) % 4);
            }
            let steps = row(seed, order, h);
            let m = check_row(&steps, h);
            for i in 0..3 {
                let mut more = steps.clone();
                more.push(pull(top(&m, i, h[i]), 25.));
                let mut updated = h;
                updated[i] += 25.;
                check_row(&more, updated);
            }
        }
    }
}

#[test]
fn a_middle_cap_can_leave_both_shared_edges_and_keep_moving_after_reopening() {
    for delta in [-70., 80.] {
        let mut steps = row(grid(), [2, 0, 1], [300.; 3]);
        steps.push(read(&json!({"ref":"line"})));
        let mut doc = Document::default();
        let built = ok(&mut doc, "apply", json!(steps));
        let t = json!({"id":built["results"][4]["instances"][0]["handle"]["path"][0]});
        let mut h = [300.; 3];
        for (cell, by) in [(1, delta), (0, 10.), (2, 15.), (1, 10.)] {
            let before = doc.export_fm();
            doc = Document::from_fm(&before).unwrap();
            let q = ok(&mut doc, "query", json!([read(&t)]));
            let result = &q["results"][0];
            let cap = top(&result["definitions"][0], cell, h[cell]);
            let request = |d: f64| {
                json!({"op":"edit_topology","target":t,"expected":result["instances"][0]["handle"],
                "edit":{"kind":"pull_face","face":cap,"distance":d}})
            };
            let batch = json!([request(by), read(&t)]);
            expect_reopened_refusal(&mut doc, &before, json!([request(by), request(by)]));
            let dry = ok(&mut doc, "preview", batch.clone());
            assert_eq!(before, doc.export_fm());
            let made = ok(&mut doc, "apply", batch);
            assert_eq!(dry["results"], made["results"]);
            assert_eq!(made["events"].as_array().unwrap().len(), 1);
            h[cell] += by;
            let m = &made["results"][1]["definitions"][0];
            for (i, z) in h.into_iter().enumerate() {
                top(m, i, z);
            }
            assert_eq!(
                counts(h),
                ["points", "edges", "faces"].map(|k| m[k].as_array().unwrap().len())
            );
            let after = doc.export_fm();
            ok(&mut doc, "undo", json!([]));
            assert_eq!(before, doc.export_fm());
            ok(&mut doc, "redo", json!([]));
            assert_eq!(after, doc.export_fm());
        }
    }
}

#[test]
fn three_independent_sides_of_an_irregular_hexagon_can_meet_triangles() {
    let seed = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,0],[1000,0,0],[1500,600,300],[1000,1200,600],[0,1200,600],
          [-500,600,300],[500,-500,-250],[1550,1250,625],[-550,1250,625]],
        "faces":[[[0,1,2,3,4,5]],[[1,0,6]],[[3,2,7]],[[5,4,8]]]
    }});
    for t in [150., 350., 500.] {
        let mut ops = vec![
            seed.clone(),
            pull(1, 200.),
            pull(3, 350.),
            pull(2, 400.),
            pull(0, t),
        ];
        let mut query = ops.clone();
        query.push(read(&json!({"ref":"line"})));
        let equal = usize::from(t == 350.);
        let m = check_sequence(json!(query), [24 - 2 * equal, 42 - 3 * equal, 23 - equal]);
        let cap = (0..23 - equal)
            .find(|&i| m["faces"][i][0].as_array().unwrap().len() == 6 && on(&m, i, t))
            .unwrap();
        ops.extend([pull(cap, 15.), read(&json!({"ref":"line"}))]);
        let moved = check_sequence(json!(ops), [24, 42, 23]);
        assert!(on(&moved, cap, t + 15.));
    }
}

#[test]
fn a_retained_middle_base_and_both_split_walls_use_distinct_faces() {
    let t = json!({"ref":"line"});
    let mut center = pull(4, 180.);
    center["edit"]["keep_base"] = json!(true);
    let seq = vec![grid(), pull(3, 300.), pull(5, 400.), center, read(&t)];
    let m = check_sequence(json!(seq), [28, 48, 24]);
    assert!(on(&m, 4, 0.));
    let cap = top(&m, 1, 180.);
    assert_ne!(cap, 4);
    let mut more = seq[..4].to_vec();
    more.extend([pull(cap, 20.), read(&t)]);
    let changed = check_sequence(json!(more), [28, 48, 24]);
    assert_eq!(m["faces"], changed["faces"]);
    assert!(on(&changed, 4, 0.) && on(&changed, cap, 200.));
}

#[test]
fn an_unrelated_wire_still_blocks_a_wing_with_a_fixed_contact_at_the_far_end() {
    let h = [300., 400., 200.];
    let m = check_row(&row(grid(), [0, 1, 2], h), h);
    let cap = top(&m, 2, 200.);
    for z in [350., 600.] {
        let mut mesh = json!({"points":m["points"],"edges":m["edges"],"faces":m["faces"]});
        let points = mesh["points"].as_array_mut().unwrap();
        for point in points.iter_mut() {
            for x in point.as_array_mut().unwrap() {
                *x = json!(x.as_f64().unwrap() * 1000.);
            }
        }
        let first = points.len();
        let offset = z / 5f64.sqrt();
        for y in [950., 1050.] {
            points.push(json!([1700., y - offset, y * 0.5 + 2. * offset]));
        }
        mesh["edges"]
            .as_array_mut()
            .unwrap()
            .push(json!([first, first + 1]));
        let seed = json!({"op":"build_mesh","as":"line","mesh":mesh});
        if z < 400. {
            expect_rejection(json!([seed, pull(cap, 20.)]), "pull_contact");
        } else {
            let updated = check_sequence(
                json!([seed, pull(cap, 20.), read(&json!({"ref":"line"}))]),
                [30, 49, 23],
            );
            assert!(on(&updated, cap, 220.));
        }
    }
}

#[test]
fn contacting_sides_that_meet_at_a_corner_share_one_spine() {
    // The third panel reaches the opposite end of the same common
    // wall as the B-D-E case. Independent spines would duplicate it.
    for [a, b, c] in [[4, 5, 7], [5, 4, 7], [4, 7, 5]] {
        check_sequence(
            json!([
                grid(),
                pull(a, 400.),
                pull(b, 250.),
                pull(c, 200.),
                read(&json!({"ref":"line"}))
            ]),
            [28, 48, 23],
        );
    }
}

#[test]
fn motions_in_a_longer_chain_do_not_move_a_remote_panel() {
    const N: usize = 7;
    let points: Vec<_> = (0..=N)
        .flat_map(|i| [[i * 1000, 0, 0], [i * 1000, 1000, 500]])
        .collect();
    let faces: Vec<_> = (0..N)
        .map(|i| [[2 * i, 2 * i + 2, 2 * i + 3, 2 * i + 1]])
        .collect();
    let seed = json!({"op":"build_mesh","as":"line","mesh":{"points":points,"faces":faces}});
    let sizes = [2 * (N + 1) + 4 * N, 3 * N + 1 + 8 * N, 6 * N];
    let query = read(&json!({"ref":"line"}));
    let heights = [200., 400., 200., 400., 200., 400., 300.];
    for order in [
        [0, 1, 2, 3, 4, 5, 6],
        [1, 5, 3, 0, 4, 2, 6],
        [6, 4, 2, 0, 5, 3, 1],
    ] {
        let mut steps = vec![seed.clone()];
        steps.extend(order.map(|i| pull(i, heights[i])));
        steps.push(query.clone());
        let mesh = check_sequence(json!(steps), sizes);
        steps.pop();
        let cap = |i: usize| {
            (0..sizes[2])
                .find(|&f| {
                    on(&mesh, f, heights[i])
                        && mesh["faces"][f][0].as_array().unwrap().iter().all(|id| {
                            let x = mesh["points"][id.as_u64().unwrap() as usize][0]
                                .as_f64()
                                .unwrap();
                            x >= i as f64 && x <= (i + 1) as f64
                        })
                })
                .unwrap()
        };
        steps.extend([
            pull(cap(3), -50.),
            pull(cap(0), 20.),
            pull(cap(6), 40.),
            query.clone(),
        ]);
        let moved = check_sequence(json!(steps), sizes);
        assert_eq!(mesh["faces"], moved["faces"]);
        assert_eq!(mesh["edges"], moved["edges"]);
        for (i, level) in [220., 400., 200., 350., 200., 400., 340.]
            .into_iter()
            .enumerate()
        {
            assert!(on(&moved, cap(i), level));
        }
    }
}
