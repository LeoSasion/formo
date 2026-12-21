// SPDX-License-Identifier: GPL-3.0-or-later
//! Crossing a neighbor must give the same surface as building each
//! adjoining sector at its final height, regardless of storage order.
use super::*;

fn equivalent(m: &Value, direct: &Value) {
    let points = |v: &Value| v["points"].as_array().unwrap().len();
    assert_eq!(points(m), points(direct));
    let names: Vec<_> = m["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            let [x, y, z] = vertex(p);
            at(direct, x, y, z * 1000.)
        })
        .collect();
    let identity: Vec<_> = (0..points(m)).collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, identity);
    let graph = |g: &Value, ids: &[usize]| {
        let rename = |v: &Value| ids[v.as_u64().unwrap() as usize];
        let mut edges: Vec<_> = g["edges"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                let mut edge = [rename(&e[0]), rename(&e[1])];
                edge.sort_unstable();
                edge
            })
            .collect();
        edges.sort_unstable();
        let mut faces: Vec<_> = g["faces"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                assert_eq!(r.as_array().unwrap().len(), 1);
                let mut ring: Vec<_> = r[0].as_array().unwrap().iter().map(rename).collect();
                let at = ring.iter().enumerate().min_by_key(|(_, i)| **i).unwrap().0;
                ring.rotate_left(at);
                ring
            })
            .collect();
        faces.sort_unstable();
        (edges, faces)
    };
    assert_eq!(graph(m, &names), graph(direct, &identity));
}

#[test]
fn lower_cap_can_meet_then_overtake_either_of_two_neighbors() {
    for order in ORDERS {
        for (init, cell, new) in [
            ([450., 250., 150.], 2, 250.),
            ([450., 250., 150.], 2, 450.),
            ([450., 250., 150.], 2, 550.),
            ([450., 250., 550.], 2, 150.),
            ([450., 250., 150.], 0, 150.),
            ([450., 250., 150.], 0, 100.),
            ([450., 250., 150.], 0, 250.), // only a corner in common with D
            ([450., 450., 150.], 2, 450.),
            ([450., 250., 250.], 2, 450.),
            ([450., 250., 250.], 2, 500.),
            ([450., 250., 450.], 2, 100.),
        ] {
            let mut ops = build(order, init);
            let old = snapshot(&ops);
            ops.push(pull(deck(&old, cell, init[cell]), new - init[cell]));
            let m = snapshot(&ops);
            let mut expected = init;
            expected[cell] = new;
            check_spine(&m, &expected);
            for (i, &z) in expected.iter().enumerate() {
                deck(&m, i, z);
            }
            equivalent(&m, &snapshot(&build(order, expected)));
        }
    }
}

#[test]
fn follow_moving_cap_through_multiple_shared_heights_on_disk() {
    let mut h = [450., 250., 150.];
    let mut doc = Document::default();
    let order = [2, 0, 1];
    let made = ok(&mut doc, "apply", json!(build(order, h)));
    let target = json!({"id":made["events"][0]["changes"]["created"][0]});
    for (i, new) in [
        (2, 250.),
        (2, 450.),
        (1, 450.),
        (2, 550.),
        (2, 150.),
        (0, 100.),
        (1, 100.),
        (2, 100.),
        (1, 600.),
    ] {
        let before = doc.export_fm();
        doc = Document::from_fm(&before).unwrap();
        let table = ok(&mut doc, "query", json!([read(&target)]));
        let table = &table["results"][0];
        let mut op = pull(deck(&table["definitions"][0], i, h[i]), new - h[i]);
        op["target"] = target.clone();
        op["expected"] = table["instances"][0]["handle"].clone();
        expect_reopened_refusal(&mut doc, &before, json!([op, op]));
        let batch = json!([op, read(&target)]);
        let preview = ok(&mut doc, "preview", batch.clone());
        assert_eq!(doc.export_fm(), before);
        let r = ok(&mut doc, "apply", batch);
        assert_eq!(r["events"].as_array().unwrap().len(), 1);
        assert_eq!(preview["results"], r["results"]);
        h[i] = new;
        let m = &r["results"][1]["definitions"][0];
        check_spine(m, &h);
        equivalent(m, &snapshot(&build(order, h)));
        let after = doc.export_fm();
        assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
        ok(&mut doc, "undo", json!([]));
        assert_eq!(doc.export_fm(), before);
        ok(&mut doc, "redo", json!([]));
        assert_eq!(doc.export_fm(), after);
    }
}

/// Re-import at file precision, preserving the actual order of all rows.
fn explicit(mut g: Value) -> Value {
    for p in g["points"].as_array_mut().unwrap() {
        for v in p.as_array_mut().unwrap() {
            *v = json!(v.as_f64().unwrap() * 1000.);
        }
    }
    json!({"op":"build_mesh","as":"line","mesh":g})
}

#[test]
fn the_requested_distance_starts_at_each_actual_corner() {
    let seed = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,0],[2000,0,0],[-1000,1800,0],[-1000,-1800,0]],
        "faces":[[[0,1,2]],[[0,2,3]],[[0,3,1]]]}});
    let mut data = explicit(snapshot(&[
        seed,
        pull(0, 600000.),
        pull(1, 601000.),
        pull(2, 600500.),
    ]));
    let pts = data["mesh"]["points"].as_array_mut().unwrap();
    let v = pts
        .iter()
        .position(|p| p == &json!([0., 0., 600000.]))
        .unwrap();
    // A single stored increment is 0.06103515625 mm here.
    pts[v][2] = json!(f64::from(600_f32.next_up()) * 1000.);
    let f = data["mesh"]["faces"]
        .as_array()
        .unwrap()
        .iter()
        .position(|ring| {
            ring[0].as_array().unwrap().iter().all(|v| {
                let z = data["mesh"]["points"][v.as_u64().unwrap() as usize][2]
                    .as_f64()
                    .unwrap();
                (z - 600000.).abs() < 0.1
            })
        })
        .unwrap();
    let gap = 601000. - data["mesh"]["points"][v][2].as_f64().unwrap();
    snapshot(&[data.clone(), pull(f, gap - 0.135)]);
    for clearance in [0.095, 0.075] {
        expect_rejection(json!([data, pull(f, gap - clearance)]), "precision");
    }
}

#[test]
fn protect_changed_shoulders_only_and_never_tunnel_through_a_wire() {
    let seed = explicit(snapshot(&[pair_for_corner(), pull(0, 400.), pull(1, 200.)]));
    let with_wire = |a: [f64; 3], b: [f64; 3]| {
        let mut g = seed.clone();
        let mesh = &mut g["mesh"];
        let pts = mesh["points"].as_array_mut().unwrap();
        let n = pts.len();
        pts.extend([json!(a), json!(b)]);
        mesh["edges"]
            .as_array_mut()
            .unwrap()
            .insert(0, json!([n, n + 1]));
        g
    };
    let disk = snapshot(std::slice::from_ref(&seed));
    let cap = |mm| {
        disk["faces"]
            .as_array()
            .unwrap()
            .iter()
            .position(|ring| {
                ring[0].as_array().unwrap().iter().all(|v| {
                    (disk["points"][v.as_u64().unwrap() as usize][2]
                        .as_f64()
                        .unwrap()
                        * 1000.
                        - mm as f64)
                        .abs()
                        < 0.01
                })
            })
            .unwrap()
    };
    let left = cap(400);
    let right = cap(200);
    let close = with_wire([1500., -0.15, 100.], [1800., -0.15, 100.]);
    snapshot(&[close.clone(), pull(left, -200.)]); // no change to stationary right shoulder
    expect_rejection(json!([close, pull(left, -300.)]), "pull_contact");
    let near = with_wire([100., -0.15, 100.], [300., -0.15, 100.]);
    for delta in [200., 300.] {
        expect_rejection(json!([near, pull(right, delta)]), "pull_contact");
    }
    let floating = with_wire([1200., 300., 300.], [1600., 500., 300.]);
    expect_rejection(json!([floating, pull(right, 300.)]), "pull_contact");
}

#[test]
fn split_or_collapse_a_full_turn_and_a_skew_t_from_either_side() {
    for order in ORDERS {
        let seed = skewed_grid(order[1]);
        for (seed, cells, point, sides) in
            [(seed, L, [3., 4.], 4), (skew_t(), [0, 1, 2], [0., 0.], 5)]
        {
            let make = |mm| {
                let mut steps = vec![seed.clone()];
                let z = [mm, 400., 600.];
                if sides == 4 {
                    steps.push(pull(6, 400.));
                }
                steps.extend(order.map(|i| pull(cells[i], z[i])));
                steps
            };
            let mut current = 200.;
            let mut ops = make(current);
            for next in [400., 700., 150., 600., 400., 275.] {
                let m = snapshot(&ops);
                let corner = json!(at(&m, point[0], point[1], current));
                let faces = m["faces"].as_array().unwrap();
                let picks: Vec<_> = (0..faces.len())
                    .filter(|&i| {
                        let r = faces[i][0].as_array().unwrap();
                        r.len() == sides && r.contains(&corner) && on(&m, i, current)
                    })
                    .collect();
                assert_eq!(picks.len(), 1);
                ops.push(pull(picks[0], next - current));
                equivalent(&snapshot(&ops), &snapshot(&make(next)));
                current = next;
            }
        }
    }
}

fn meet_disk(n: usize, repeats: usize) {
    use std::time::Instant;
    let mut doc = Document::default();
    let seed = ok(
        &mut doc,
        "apply",
        json!([radial_disk(n), pull(1, -75.), read(&json!({"ref":"line"}))]),
    );
    let h = &seed["results"][2]["instances"][0]["handle"];
    let target = json!({"id":h["path"][0]});
    let original = doc.export_fm();
    for mm in [75., 150.] {
        let mut next = pull(1, mm);
        next["target"] = target.clone();
        next["expected"] = h.clone();
        for trial in 0..repeats {
            let mut test = Document::from_fm(&original).unwrap();
            let steps = json!([next]);
            let start = Instant::now();
            let r = ok(&mut test, "apply", steps);
            let us = start.elapsed().as_micros();
            assert_eq!(r["events"].as_array().unwrap().len(), 1);
            let result = ok(&mut test, "query", json!([read(&target)]));
            let g = &result["results"][0]["definitions"][0];
            let above = usize::from(mm > 75.);
            assert_eq!(g["faces"].as_array().unwrap().len(), 4 * n + 2 * above);
            assert_eq!(g["points"].as_array().unwrap().len(), 2 * n + 2 + 3 * above);
            for i in 0..n {
                let z = if i == 0 { 325. + mm } else { 400. };
                let tri = g["faces"][4 * i + 1][0].as_array().unwrap();
                assert_eq!(tri.len(), 3);
                assert!(tri
                    .iter()
                    .all(|id| (g["points"][id.as_u64().unwrap() as usize][2]
                        .as_f64()
                        .unwrap()
                        * 1000.
                        - z)
                        .abs()
                        < 0.0001));
            }
            let after = test.export_fm();
            assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
            ok(&mut test, "undo", json!([]));
            assert_eq!(test.export_fm(), original);
            ok(&mut test, "redo", json!([]));
            assert_eq!(test.export_fm(), after);
            if repeats > 1 {
                println!("meet,{n},{mm},{trial},{us}");
            }
        }
    }
}

#[test]
fn all_stationary_sectors_survive_a_radial_crossing() {
    meet_disk(8, 1);
}

#[test]
#[ignore = "release measurement of an entire relevel command"]
fn measure_level_change() {
    for n in [64, 128, 256, 512] {
        meet_disk(n, 5);
    }
}

#[test]
fn inference_uses_the_observed_cap_including_diagonal_contacts() {
    let heights = [450., 250., 200.];
    let mut steps = build([0, 1, 2], heights);
    let state = snapshot(&steps);
    let [b, d, e] = std::array::from_fn(|i| deck(&state, i, heights[i]));
    let ask = |f| json!({"op":"pull_target","face":f,"target":{"ref":"line"}});
    let mut axis_only = ask(e);
    axis_only["axis_only"] = json!(true);
    let check = |row: &Value, peers: &[(usize, f64)]| {
        let list = row["levels"].as_array().unwrap();
        assert_eq!(list.len(), peers.len());
        assert!(list
            .windows(2)
            .all(|w| w[0]["face"].as_u64().unwrap() < w[1]["face"].as_u64().unwrap()));
        for &(face, by) in peers {
            let entry = list.iter().find(|q| q["face"] == face).unwrap();
            assert!((entry["distance_m"].as_f64().unwrap() - by * 0.001).abs() < 1e-6);
        }
    };
    steps.extend([ask(b), ask(e), axis_only, pull(e, 50.), ask(e)]);
    let mut doc = Document::default();
    let r = ok(&mut doc, "preview", json!(steps));
    assert!(r["events"].as_array().unwrap().is_empty());
    let rows = r["results"].as_array().unwrap();
    let i = rows.len() - 5;
    check(&rows[i], &[(d, -200.), (e, -250.)]);
    check(&rows[i + 1], &[(d, 50.), (b, 250.)]);
    assert!(rows[i + 2].get("levels").is_none());
    check(&rows[i + 4], &[(b, 200.)]);
    assert_ne!(rows[i + 1]["handle"], rows[i + 4]["handle"]);
}
