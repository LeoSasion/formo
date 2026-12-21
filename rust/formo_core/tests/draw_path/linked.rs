// SPDX-License-Identifier: GPL-3.0-or-later
//! Linked edits preserve every original ring. The checks identify exactly
//! which vertices changed, including on tilted sheets and multi-face edges.
use super::{
    seam::{assertion, grid, rejected},
    *,
};

fn translate(kind: &str, index: usize, delta: [i32; 3]) -> Value {
    change(json!({"kind":"move_element","element":{"kind":kind,"index":index},"delta":delta}))
}

fn exercise(seed: &Value, kind: &str, index: usize, delta: [i32; 3]) -> Value {
    let q = read(&json!({"ref":"line"}));
    let run = assertion(
        &mut Document::default(),
        json!([seed, q, translate(kind, index, delta), q]),
    );
    let old = &run["results"][1]["definitions"][0];
    let now = &run["results"][3]["definitions"][0];
    for key in ["edges", "faces", "soft", "hidden"] {
        assert_eq!(old[key], now[key], "{key}");
    }
    let vertices = |row: &Value| {
        row.as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_u64().unwrap() as usize)
            .collect::<Vec<_>>()
    };
    let selected = match kind {
        "vertex" => vec![index],
        "edge" => vertices(&old["edges"][index]),
        "face" => old["faces"][index]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(vertices)
            .collect(),
        _ => unreachable!(),
    };
    for (id, p) in old["points"].as_array().unwrap().iter().enumerate() {
        let q = &now["points"][id];
        if selected.contains(&id) {
            for i in 0..3 {
                assert!(
                    (q[i].as_f64().unwrap() - p[i].as_f64().unwrap() - delta[i] as f64 / 1000.)
                        .abs()
                        < 5e-7
                );
            }
        } else {
            assert_eq!(p, q, "unselected vertex {id}");
        }
    }
    now.clone()
}

#[test]
fn point_edge_and_whole_face_on_an_inclined_grid_keep_all_neighbor_loops() {
    let mut seed = grid();
    for _ in 0..2 {
        exercise(&seed, "vertex", 1, [250, -120, -60]);
        exercise(&seed, "edge", 0, [-120, 240, 120]);
        exercise(&seed, "face", 4, [250, 120, 60]);
        for pair in seed["mesh"]["edges"].as_array_mut().unwrap() {
            pair.as_array_mut().unwrap().reverse();
        }
        for face in seed["mesh"]["faces"].as_array_mut().unwrap() {
            let ring = face[0].as_array_mut().unwrap();
            ring.reverse();
            ring.rotate_left(2);
        }
    }
}

fn wings() -> Value {
    json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,0],[0,0,3000],[2000,0,0],[2000,0,3000],[-2500,0,0],[-2500,0,3000],[0,1700,0],[0,1700,3000],[0,-500,-600],[5000,0,0],[5000,1000,0]],
        "edges":[[0,1],[0,8],[9,10]],
        "faces":[[[0,2,3,1]],[[1,5,4,0]],[[0,6,7,1]]]
    }})
}

#[test]
fn three_wings_and_a_wire_share_real_ids_without_requiring_a_closed_shell() {
    let seed = wings();
    exercise(&seed, "vertex", 0, [0, 0, 150]);
    exercise(&seed, "edge", 0, [300, 150, 0]);
    exercise(&seed, "face", 0, [0, -250, 125]);
    exercise(&seed, "edge", 2, [40, 20, 80]);
    // Twisting two quads is not a silent triangulation operation.
    rejected(seed.clone(), translate("vertex", 0, [125, 225, 0]));
    rejected(seed.clone(), translate("vertex", 0, [0, 0, 3100]));
    rejected(seed, translate("edge", 0, [0, 1850, 0]));
}

#[test]
fn a_translated_face_includes_all_hole_corners_and_the_empty_space_is_clear() {
    let mut seed = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,0],[4000,0,0],[4000,4000,0],[0,4000,0],[1200,1200,0],[1200,2800,0],[2800,2800,0],[2800,1200,0],[1700,2000,250],[2300,2000,250]],
        "edges":[[8,9]], "faces":[[[0,1,2,3],[4,5,6,7]]]
    }});
    exercise(&seed, "face", 0, [0, 0, 500]);
    exercise(&seed, "edge", 0, [0, 0, -750]);
    seed["mesh"]["points"][8] = json!([-200, 2000, 250]);
    seed["mesh"]["points"][9] = json!([4200, 2000, 250]);
    // Both endpoints stay outside and both final graphs are valid, but the
    // middle of the wire enters the material between the two positions.
    rejected(seed.clone(), translate("face", 0, [0, 0, 500]));
    rejected(seed, translate("edge", 0, [0, 0, -750]));
}

#[test]
fn a_pivot_cannot_swing_across_a_spoke_or_an_unconnected_wire() {
    let mut seed = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,0],[2000,500,0],[1000,0,0],[800,0,200],[800,0,-200]],
        "edges":[[0,1],[0,2],[3,4]]
    }});
    exercise(&seed, "vertex", 1, [0, 250, 0]);
    rejected(seed.clone(), translate("vertex", 1, [0, -750, 0]));
    seed["mesh"]["points"][2] = json!([-1000, 0, 0]);
    rejected(seed.clone(), translate("vertex", 1, [0, -750, 0]));
    // A finite edge beyond the stationary tip is not a swept contact.
    seed["mesh"]["points"][3] = json!([2001, 0, 200]);
    seed["mesh"]["points"][4] = json!([2001, 0, -200]);
    exercise(&seed, "vertex", 1, [0, -750, 0]);
}

#[test]
fn reject_hidden_and_rounded_moves_before_the_batch_is_visible() {
    for flag in ["soft", "hidden"] {
        let mut seed = wings();
        seed["mesh"][flag] = json!([1]);
        rejected(seed.clone(), translate("edge", 0, [10, 50, 0]));
        rejected(seed.clone(), translate("face", 0, [0, -50, 0]));
        exercise(&seed, "edge", 2, [100, 0, 0]);
    }
    let seed = grid();
    rejected(seed.clone(), translate("face", 8, [0, 0, 0]));
    rejected(seed.clone(), translate("edge", 800, [210, 0, 0]));
    rejected(seed, translate("vertex", 50, [210, 0, 0]));
    let distant = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[10000000,0,0],[10000000,1000,500]],"edges":[[0,1]]
    }});
    rejected(distant, translate("edge", 0, [3, 0, 0]));
}

#[test]
fn a_real_edge_keeps_clearance_from_the_opposite_vertex_in_a_single_triangle() {
    let seed = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,0],[2000,0,0],[1000,1000,0]],"faces":[[[0,1,2]]]
    }});
    let go = |dy: f64| {
        change(
            json!({"kind":"move_element","element":{"kind":"vertex","index":2},"delta":[0,dy,0]}),
        )
    };
    let q = read(&json!({"ref":"line"}));
    assertion(&mut Document::default(), json!([seed, q, go(-999.89), q]));
    rejected(seed, go(-999.95));
}

#[test]
fn a_concave_move_does_not_depend_on_a_temporary_diagonal_or_start_corner() {
    let mut seed = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,0],[2000,0,0],[2000,2000,0],[0,2000,0]],
        "edges":[[0,1],[1,2],[2,3],[3,0]],"faces":[[[0,1,2,3]]]
    }});
    for _ in 0..2 {
        for _ in 0..4 {
            exercise(&seed, "vertex", 1, [-1500, 1500, 0]);
            seed["mesh"]["faces"][0][0]
                .as_array_mut()
                .unwrap()
                .rotate_left(1);
        }
        seed["mesh"]["faces"][0][0]
            .as_array_mut()
            .unwrap()
            .reverse();
    }
}

#[test]
fn a_non_planar_request_must_not_be_rescued_by_f32_rounding() {
    let seed = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,600000],[2000,0,600000],[2000,2000,600000],[0,2000,600000]],
        "faces":[[[0,1,2,3]]]
    }});
    rejected(
        seed,
        change(
            json!({"kind":"move_element","element":{"kind":"vertex","index":1},"delta":[0,0,0.206]}),
        ),
    );
}

fn fill(eye: Option<[i32; 3]>) -> Value {
    change(json!({"kind":"fill_loops","eye":eye}))
}

#[test]
fn form_a_face_after_moving_a_closed_wire_then_pull_it_in_one_transaction() {
    let wire = start(json!([
        [0, 0, 0],
        [1000, 0, 0],
        [1000, 1000, 0],
        [0, 1000, 0],
        [0, 0, 0]
    ]));
    let q = read(&json!({"ref":"line"}));
    let made = assertion(
        &mut Document::default(),
        json!([
            wire,
            q,
            translate("edge", 1, [200, 0, 0]),
            q,
            fill(None),
            q,
            change(json!({"kind":"pull_face","face":0,"distance":700})),
            q
        ]),
    );
    let get = |i: usize| &made["results"][i]["definitions"][0];
    assert_eq!(get(3)["faces"], json!([]));
    for k in ["points", "edges"] {
        assert_eq!(get(3)[k], get(5)[k]);
    }
    assert_eq!(get(5)["faces"], json!([[[0, 1, 2, 3]]]));
    assert_eq!(get(7)["faces"].as_array().unwrap().len(), 6);
    assert_eq!(get(7)["points"].as_array().unwrap().len(), 8);
}

#[test]
fn inner_boundary_first_on_a_wall_with_a_split_and_either_view_direction() {
    let wire = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[200,0,200],[600,0,200],[600,0,600],[200,0,600],
            [0,0,0],[700,0,0],[1000,0,0],[1000,0,1000],[0,0,1000]],
        "edges":[[0,1],[2,3],[2,1],[3,0],[4,5],[7,6],[6,5],[7,8],[4,8]]
    }});
    let q = read(&json!({"ref":"line"}));
    for view in [-900, 900] {
        let made = assertion(
            &mut Document::default(),
            json!([wire, q, fill(Some([300, view, 100])), q]),
        );
        let before = &made["results"][1]["definitions"][0];
        let after = &made["results"][3]["definitions"][0];
        for key in ["points", "edges"] {
            assert_eq!(before[key], after[key]);
        }
        let coordinates = |ring: usize| {
            after["faces"][0][ring]
                .as_array()
                .unwrap()
                .iter()
                .map(|i| &after["points"][i.as_u64().unwrap() as usize])
                .collect::<Vec<_>>()
        };
        let outer = coordinates(0);
        let hole = coordinates(1);
        assert_eq!(outer.len(), 5);
        assert_eq!(hole.len(), 4);
        let normal_y = |ring: &[&Value]| {
            ring.iter()
                .zip(ring.iter().cycle().skip(1))
                .map(|(a, b)| {
                    a[2].as_f64().unwrap() * b[0].as_f64().unwrap()
                        - a[0].as_f64().unwrap() * b[2].as_f64().unwrap()
                })
                .sum::<f64>()
        };
        assert!(normal_y(&outer) * f64::from(view) > 0.);
        assert!(normal_y(&hole) * f64::from(view) < 0.);
    }
}

#[test]
fn forming_a_face_requires_one_visible_unbranched_planar_set() {
    for points in [
        json!([[0, 0, 0], [500, 0, 0], [500, 500, 0]]),
        json!([
            [0, 0, 0],
            [500, 0, 0],
            [500, 500, 4],
            [0, 500, 0],
            [0, 0, 0]
        ]),
        json!([
            [0, 0, 0],
            [500, 500, 0],
            [0, 500, 0],
            [500, 0, 0],
            [0, 0, 0]
        ]),
    ] {
        rejected(start(points), fill(None));
    }
    let mut wire = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,0],[500,0,0],[500,500,0],[0,500,0]],
        "edges":[[0,1],[1,2],[2,3],[3,0]]
    }});
    for key in ["soft", "hidden"] {
        let mut disabled = wire.clone();
        disabled["mesh"][key] = json!([2]);
        rejected(disabled, fill(None));
    }
    wire["mesh"]["edges"]
        .as_array_mut()
        .unwrap()
        .push(json!([0, 2]));
    rejected(wire, fill(None));
    rejected(grid(), fill(None));
}

#[test]
#[ignore = "release measurement of one interior vertex move"]
fn measure_linked_grid() {
    use std::time::Instant;
    for n in [4_usize, 16, 32, 48] {
        let mut points = Vec::new();
        let mut faces = Vec::new();
        for y in 0..=n {
            for x in 0..=n {
                points.push([250 * x, 250 * y, 0]);
                if x < n && y < n {
                    let a = y * (n + 1) + x;
                    faces.push([[a, a + 1, a + n + 2, a + n + 1]]);
                }
            }
        }
        let seed = json!({"op":"build_mesh","as":"line","mesh":{"points":points,"faces":faces}});
        let mut doc = Document::default();
        let reply = ok(
            &mut doc,
            "apply",
            json!([seed, read(&json!({"ref":"line"}))]),
        );
        let table = &reply["results"][1];
        let h = &table["instances"][0]["handle"];
        let target = json!({"id":h["path"][0]});
        let old = &table["definitions"][0];
        let mid = n as f64 * 0.125;
        let i = old["points"]
            .as_array()
            .unwrap()
            .iter()
            .position(|p| p == &json!([mid, mid, 0.]))
            .unwrap();
        let mut next = translate("vertex", i, [20, 30, 0]);
        next["target"] = target.clone();
        next["expected"] = h.clone();
        let fm = doc.export_fm();
        for trial in 0..5 {
            let mut opened = Document::from_fm(&fm).unwrap();
            let request = json!([next]);
            let start = Instant::now();
            let made = ok(&mut opened, "apply", request);
            let elapsed = start.elapsed().as_micros();
            assert_eq!(made["events"].as_array().unwrap().len(), 1);
            let after = ok(&mut opened, "query", json!([read(&target)]));
            let new = &after["results"][0]["definitions"][0];
            for k in ["edges", "faces"] {
                assert_eq!(old[k], new[k]);
            }
            for (j, p) in old["points"].as_array().unwrap().iter().enumerate() {
                let actual = &new["points"][j];
                if i == j {
                    for (k, d) in [0.02, 0.03].into_iter().enumerate() {
                        assert!((actual[k].as_f64().unwrap() - mid - d).abs() < 5e-7);
                    }
                    assert_eq!(actual[2], p[2]);
                } else {
                    assert_eq!(actual, p);
                }
            }
            ok(&mut opened, "undo", json!([]));
            assert_eq!(opened.export_fm(), fm);
            println!("linked_grid,{n},{trial},{elapsed}");
        }
    }
}
