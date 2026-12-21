// SPDX-License-Identifier: GPL-3.0-or-later
//! Use real adjoining sectors. Identify the caps and each station from
//! coordinates, independently of construction order and first-use ranks.
use super::*;

#[path = "relevel.rs"]
mod relevel;

const L: [usize; 3] = [7, 3, 4]; // upper middle B, middle left D, center E
const ORDERS: [[usize; 3]; 6] = [
    [0, 1, 2],
    [1, 0, 2],
    [0, 2, 1],
    [1, 2, 0],
    [2, 0, 1],
    [2, 1, 0],
];

fn snapshot(ops: &[Value]) -> Value {
    let mut rows = ops.to_vec();
    rows.push(read(&json!({"ref":"line"})));
    let r = ok(&mut Document::default(), "preview", json!(rows));
    r["results"][ops.len()]["definitions"][0].clone()
}

fn vertex(p: &Value) -> [f64; 3] {
    let [x, y, z] = std::array::from_fn(|i| p[i].as_f64().unwrap());
    [x, (y + z * 0.5) / 1.25, (2. * z - y) / 5f64.sqrt()]
}

fn at(mesh: &Value, x: f64, y: f64, mm: f64) -> usize {
    let candidates: Vec<_> = mesh["points"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            vertex(p)
                .into_iter()
                .zip([x, y, mm * 0.001])
                .all(|(u, v)| (u - v).abs() < 1e-6)
                .then_some(i)
        })
        .collect();
    assert_eq!(candidates.len(), 1, "station at {x} {y} {mm} mm");
    candidates[0]
}

fn deck(mesh: &Value, cell: usize, height: f64) -> usize {
    let (x, y) = [(2.5, 4.), (0., 1.), (2.5, 1.)][cell];
    let corner = json!(at(mesh, x, y, height));
    let found: Vec<_> = mesh["faces"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, f)| {
            (f[0].as_array().unwrap().contains(&corner) && on(mesh, i, height)).then_some(i)
        })
        .collect();
    assert_eq!(found.len(), 1, "cap {cell} at {height} mm");
    found[0]
}

fn check_spine(m: &Value, h: &[f64]) {
    let mut levels = vec![0.];
    levels.extend(h);
    levels.sort_by(f64::total_cmp);
    levels.dedup();
    let stations: Vec<_> = levels.iter().map(|&z| at(m, 1.25, 2., z)).collect();
    let edges = m["edges"].as_array().unwrap();
    let faces = m["faces"].as_array().unwrap();
    for i in 0..stations.len() {
        for j in i + 1..stations.len() {
            let pair = [stations[i], stations[j]];
            let same = |a: &Value, b: &Value| {
                (*a == pair[0] && *b == pair[1]) || (*a == pair[1] && *b == pair[0])
            };
            let count = edges.iter().filter(|e| same(&e[0], &e[1])).count();
            assert_eq!(
                count,
                usize::from(i + 1 == j),
                "overlap or missing {pair:?} {h:?}"
            );
            if count == 0 {
                continue;
            }
            let walls = faces
                .iter()
                .filter(|f| {
                    let ring = f[0].as_array().unwrap();
                    ring.iter()
                        .zip(ring.iter().cycle().skip(1))
                        .any(|(a, b)| same(a, b))
                })
                .count();
            // B and D each have two radial walls. E uses their two
            // common directions once and only adds a wall above a neighbor.
            let z = levels[j];
            let b = h[0] >= z;
            let d = h[1] >= z;
            let e = h.get(2).is_some_and(|&v| v >= z);
            let expected = [b, d, b || e, d || e].into_iter().filter(|&v| v).count();
            assert_eq!(walls, expected, "incidence at {z} mm for {h:?}");
        }
    }
}

fn counts([b, d, e]: [f64; 3]) -> [usize; 3] {
    let joins = usize::from(b == e) + usize::from(d == e);
    let extra = usize::from(b == d && b != e);
    [28 - 2 * joins - extra, 48 - 3 * joins - extra, 23 - joins]
}

fn build(order: [usize; 3], heights: [f64; 3]) -> Vec<Value> {
    let mut ops = vec![grid()];
    ops.extend(order.map(|i| pull(L[i], heights[i])));
    ops
}

#[test]
fn diagonal_patches_use_one_complete_spine() {
    for h in [[LOW, LOW], [HIGH, LOW], [LOW, HIGH]] {
        for order in [[0, 1], [1, 0]] {
            let mut ops = vec![grid()];
            ops.extend(order.map(|i| pull(L[i], h[i])));
            ops.push(read(&json!({"ref":"line"})));
            let n = usize::from(h[0] == h[1]);
            let mesh = check_sequence(json!(ops), [24 - n, 40 - n, 19]);
            check_spine(&mesh, &h);
        }
    }
}

#[test]
fn every_lift_order_has_the_same_junction_and_complete_wall_intervals() {
    for order in ORDERS {
        for h in [
            [LOW; 3],
            [HIGH, LOW, LOW],
            [LOW, LOW, HIGH],
            [LOW, HIGH, HIGH],
            [HIGH, HIGH, LOW],
            [HIGH, LOW, 3. * LOW],
            [HIGH, 3. * LOW, LOW],
            [LOW, 3. * LOW, HIGH],
        ] {
            let mut ops = build(order, h);
            ops.push(read(&json!({"ref":"line"})));
            let m = check_sequence(json!(ops), counts(h));
            for (i, &z) in h.iter().enumerate() {
                deck(&m, i, z);
            }
            check_spine(&m, &h);
        }
    }
}

#[test]
fn a_shared_station_keeps_the_other_caps_when_one_moves_after_reopen() {
    for h in [
        [LOW; 3],
        [HIGH, LOW, LOW],
        [LOW, LOW, HIGH],
        [HIGH, 3. * LOW, LOW],
        [LOW, 3. * LOW, HIGH],
    ] {
        let ops = build([0, 1, 2], h);
        let mut doc = Document::default();
        let made = ok(&mut doc, "apply", json!(ops));
        let target = json!({"id":made["events"][0]["changes"]["created"][0]});
        let saved = doc.export_fm();
        for cell in 0..3 {
            for by in [-55.9017, 55.9017] {
                let mut doc = Document::from_fm(&saved).unwrap();
                let before = ok(&mut doc, "query", json!([read(&target)]));
                let table = &before["results"][0];
                let face = deck(&table["definitions"][0], cell, h[cell]);
                let mut op = pull(face, by);
                op["target"] = target.clone();
                op["expected"] = table["instances"][0]["handle"].clone();
                let out = ok(&mut doc, "apply", json!([op, read(&target)]));
                assert_eq!(out["events"].as_array().unwrap().len(), 1);
                let mesh = &out["results"][1]["definitions"][0];
                let mut next = h;
                next[cell] += by;
                for (i, &z) in next.iter().enumerate() {
                    deck(mesh, i, z);
                }
                assert_eq!(
                    ["points", "edges", "faces"].map(|k| mesh[k].as_array().unwrap().len()),
                    counts(next)
                );
                check_spine(mesh, &next);
                let after = doc.export_fm();
                assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
                ok(&mut doc, "undo", json!([]));
                assert_eq!(doc.export_fm(), saved);
                ok(&mut doc, "redo", json!([]));
                assert_eq!(doc.export_fm(), after);
            }
        }
    }
}
fn skewed_grid(offset: usize) -> Value {
    let mut seed = grid();
    seed["mesh"]["edges"] = json!([[9, 5], [10, 9], [9, 13], [8, 9]]);
    for p in seed["mesh"]["points"].as_array_mut().unwrap() {
        p[0] = json!(p[0].as_i64().unwrap() + (p[1].as_i64().unwrap() - 2000) / 4);
    }
    for (i, f) in seed["mesh"]["faces"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        f[0].as_array_mut().unwrap().rotate_left((i + offset) % 4);
    }
    seed
}

#[test]
fn shearing_an_inclined_sheet_or_reversing_edges_does_not_change_its_fan() {
    for order in ORDERS {
        let seed = skewed_grid(order[1]);
        let h = [HIGH, LOW, 3. * LOW];
        let mut ops = vec![seed];
        ops.extend(order.map(|i| pull(L[i], h[i])));
        let m = snapshot(&ops);
        check_spine(&m, &h);
        let mut next = ops;
        next.push(pull(4, -25.));
        check_spine(&snapshot(&next), &[HIGH, LOW, 3. * LOW - 25.]);
    }
}

fn skew_t() -> Value {
    json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,0],[1250,0,0],[3200,0,0],[2700,1300,650],
          [3600,4000,2000],[1250,4000,2000],[-500,3000,1500],[1250,2000,1000]],
        "faces":[[[0,1,7,5,6]],[[1,2,3,7]],[[7,3,4,5]]]
    }})
}

#[test]
fn a_t_joint_with_one_straight_corner_and_two_skew_cells() {
    let seed = skew_t();
    for order in ORDERS {
        for h in [[LOW; 3], [HIGH, LOW, HIGH], [3. * LOW, HIGH, LOW]] {
            let mut ops = vec![seed.clone()];
            ops.extend(order.map(|i| pull(i, h[i])));
            ops.push(read(&json!({"ref":"line"})));
            let n = (0..3).filter(|&i| h[i] == h[(i + 1) % 3]).count();
            let adjust = usize::from(n == 3);
            let m = check_sequence(
                json!(ops),
                [21 - 2 * n + adjust, 36 - 3 * n + adjust, 19 - n],
            );
            let mut levels = h.to_vec();
            levels.sort_by(f64::total_cmp);
            levels.dedup();
            let mut bottom = at(&m, 1.25, 2., 0.);
            for z in levels {
                let tip = at(&m, 1.25, 2., z);
                let edge = [bottom, tip];
                assert_eq!(
                    m["edges"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter(|e| **e == json!(edge) || **e == json!([tip, bottom]))
                        .count(),
                    1
                );
                bottom = tip;
            }
            let face = (0..19 - n)
                .find(|&i| m["faces"][i][0].as_array().unwrap().len() == 5 && on(&m, i, h[0]))
                .unwrap();
            ops.pop();
            ops.push(pull(face, 25.));
            assert!(on(&snapshot(&ops), face, h[0] + 25.));
        }
    }
}

#[test]
fn a_full_turn_does_not_double_a_station_on_the_last_sector() {
    let read = read(&json!({"ref":"line"}));
    for order in [[7, 3, 4, 6], [4, 6, 3, 7], [6, 3, 7, 4], [4, 7, 6, 3]] {
        for equal in [true, false] {
            let mut ops = vec![grid()];
            for (i, c) in order.into_iter().enumerate() {
                ops.push(pull(c, if equal { LOW } else { LOW * (i + 1) as f64 }));
            }
            ops.push(read.clone());
            let m = check_sequence(json!(ops), if equal { [25, 45, 24] } else { [32, 56, 28] });
            let mut bottom = at(&m, 1.25, 2., 0.);
            for i in 1..=if equal { 1 } else { 4 } {
                let top = at(&m, 1.25, 2., LOW * i as f64);
                let uses = m["faces"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|f| {
                        let ring = f[0].as_array().unwrap();
                        ring.iter()
                            .zip(ring.iter().cycle().skip(1))
                            .any(|(a, b)| *a == bottom && *b == top || *b == bottom && *a == top)
                    })
                    .count();
                assert!((2..=4).contains(&uses));
                bottom = top;
            }
            ops.pop();
            ops.push(pull(4, 25.));
            let updated = snapshot(&ops);
            assert_ne!(m, updated);
        }
    }
}

#[test]
fn a_fully_surrounded_patch_is_independent_of_the_order_of_its_neighbors() {
    let read = read(&json!({"ref":"line"}));
    for order in [[7, 3, 1, 5, 4], [4, 7, 5, 3, 1], [1, 4, 3, 5, 7]] {
        for equal in [true, false] {
            let mut ops = vec![grid()];
            let height = |cell: usize| if equal { LOW } else { LOW * cell as f64 };
            for c in order {
                ops.push(pull(c, height(c)));
            }
            ops.push(read.clone());
            let mesh = check_sequence(json!(ops), if equal { [28, 52, 29] } else { [36, 64, 33] });
            assert!(on(&mesh, 4, height(4)));
            ops.pop();
            ops.push(pull(4, 25.));
            assert!(on(&snapshot(&ops), 4, height(4) + 25.));
        }
    }
}

#[test]
fn an_open_fan_must_not_close_on_an_unwelded_overlapping_ray() {
    let seed = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,0],[1000,0,0],[1000,1000,0],[-1000,1000,0],
                  [-1000,-1000,0],[1000,-1000,0],[2000,0,0]],
        "faces":[[[0,1,2]],[[0,2,3]],[[0,3,4]],[[0,4,5]],[[0,5,6]]]
    }});
    let mut doc = Document::default();
    let made = ok(
        &mut doc,
        "apply",
        json!([seed, pull(1, 400.), read(&json!({"ref":"line"}))]),
    );
    let h = &made["results"][2]["instances"][0]["handle"];
    let mut next = pull(3, 200.);
    next["target"] = json!({"id":h["path"][0]});
    next["expected"] = h.clone();
    let saved = doc.export_fm();
    expect_reopened_refusal(&mut doc, &saved, json!([next]));
}

#[test]
fn a_rounded_remote_ledge_cannot_spend_the_local_weld_clearance() {
    let next_mm = f64::from(600_f32.next_up()) * 1000.;
    let mut seed = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,0],[1000,0,0],[0,1000,0],[-1000,0,0],[0,-1000,0],
            [0,0,600000],[1000,0,next_mm],[0,1000,next_mm]],
        "faces":[[[2,1,0]],[[0,2,3]],[[0,3,4]],[[5,6,7]],[[0,1,6,5]],[[1,2,7,6]],[[2,0,5,7]]]
    }});
    for more in [false, true] {
        if more {
            seed["mesh"]["points"][5][2] = json!(next_mm);
            for i in [6, 7] {
                seed["mesh"]["points"][i][2] = json!(600000);
            }
        }
        let delta = if more { 600000.156 } else { 599999.905 };
        let mut doc = Document::default();
        let before = doc.export_fm();
        expect_reopened_refusal(&mut doc, &before, json!([seed, pull(2, delta)]));
    }
}

fn radial_disk(n: usize) -> Value {
    let mut points = vec![[0., 0., 0.], [0., 0., 400.]];
    let mut faces = vec![];
    for i in 0..n {
        let (y, x) = (std::f64::consts::TAU * i as f64 / n as f64).sin_cos();
        points.extend([0., 400.].map(|z| [1000. * x, 1000. * y, z]));
        let a = 2 * i + 2;
        let c = 2 * ((i + 1) % n) + 2;
        faces.extend([
            json!([[0, c, a]]),
            json!([[1, a + 1, c + 1]]),
            json!([[0, a, a + 1, 1]]),
            json!([[a, c, c + 1, a + 1]]),
        ]);
    }
    json!({"op":"build_mesh","as":"line","mesh":{"points":points,"faces":faces}})
}

fn check_disk(n: usize, trials: usize) {
    use formo_core::model::display::DrawingCache;
    use std::time::Instant;
    let mut doc = Document::default();
    let built = ok(
        &mut doc,
        "apply",
        json!([radial_disk(n), read(&json!({"ref":"line"}))]),
    );
    let h = &built["results"][1]["instances"][0]["handle"];
    let target = json!({"id":h["path"][0]});
    let mut next = pull(1, -75.);
    next["target"] = target.clone();
    next["expected"] = h.clone();
    let fm = doc.export_fm();
    for trial in 0..trials {
        let mut doc = Document::from_fm(&fm).unwrap();
        let mut cache = DrawingCache::default();
        let draw = doc.drawing(&mut cache).unwrap();
        let mesh = &draw.definitions[0];
        let start = Instant::now();
        let controls = mesh.edit_controls();
        let controls_us = start.elapsed().as_micros();
        assert!(
            (0..n).all(|i| controls.pulls.binary_search(&(4 * i + 1)).is_ok()),
            "missing cap at {n} sectors: {:?}",
            controls.pulls
        );
        let request = json!([next]);
        let start = Instant::now();
        let reply = ok(&mut doc, "apply", request);
        let commit_us = start.elapsed().as_micros();
        assert_eq!(reply["events"].as_array().unwrap().len(), 1);
        let verified = ok(&mut doc, "query", json!([read(&target)]));
        let edited = &verified["results"][0]["definitions"][0];
        assert_eq!(edited["points"].as_array().unwrap().len(), 2 * n + 5);
        assert_eq!(edited["faces"].as_array().unwrap().len(), 4 * n + 2);
        ok(&mut doc, "undo", json!([]));
        assert_eq!(doc.export_fm(), fm);
        if trials > 1 {
            println!("disk,{n},{trial},{controls_us},{commit_us}");
        }
    }
}

#[test]
fn one_cap_can_lower_at_a_radial_joint() {
    check_disk(8, 1);
}

#[test]
#[ignore = "release measurement of all controls and one atomic edit"]
fn measure_shared_spine() {
    for n in [64, 128, 256] {
        check_disk(n, 3);
    }
}
