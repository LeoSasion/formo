// SPDX-License-Identifier: GPL-3.0-or-later
//! Find each edited surface from the current graph, including across reload.
use super::*;

#[path = "splits.rs"]
mod splits;

fn perimeter() -> (Document, Value, Value) {
    let mut d = Document::default();
    let recipe: Value = serde_json::from_str(include_str!(
        "../../../../examples/model/perimeter-walls.json"
    ))
    .unwrap();
    let created = ok(&mut d, "apply", recipe["steps"].clone());
    let t = json!({"id":created["events"][0]["changes"]["created"][0]});
    let data = inspect(&mut d, &t);
    (d, t, data)
}
fn vertex(m: &Value, v: &Value, k: usize) -> f64 {
    m["points"][v.as_u64().unwrap() as usize][k]
        .as_f64()
        .unwrap()
}
fn surface(data: &Value, k: usize, at: f64) -> usize {
    let m = &data[0]["definitions"][0];
    let hits: Vec<_> = m["faces"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .filter(|(_, f)| {
            f[0].as_array()
                .unwrap()
                .iter()
                .all(|v| (vertex(m, v, k) - at).abs() < 0.00005)
        })
        .map(|(i, _)| i)
        .collect();
    let [result] = hits[..] else {
        panic!("multiple or missing surfaces at {k} = {at}, {hits:?}")
    };
    result
}
fn inset(
    d: &mut Document,
    t: &Value,
    data: &Value,
    axis: usize,
    at: f64,
    corners: [[i32; 3]; 2],
) -> Value {
    let f = surface(data, axis, at);
    let old = data[0]["definitions"][0]["faces"].as_array().unwrap().len();
    let result = change(
        d,
        t,
        data,
        &json!({"kind":"inset_rectangle","face":f,"corners":corners}),
    );
    assert_eq!(
        result[0]["definitions"][0]["faces"]
            .as_array()
            .unwrap()
            .len(),
        old + 1
    );
    result
}
fn current_cap(data: &Value) -> usize {
    let faces = data[0]["definitions"][0]["faces"].as_array().unwrap();
    let cap = faces
        .iter()
        .enumerate()
        .filter(|(_, f)| {
            let ring = f[0].as_array().unwrap();
            ring.len() == 4
                && ring
                    .iter()
                    .any(|v| vertex(&data[0]["definitions"][0], v, 2) > 0.0001)
                && f.as_array().unwrap().len() == 1
                && faces.iter().any(|other| {
                    other.as_array().unwrap()[1..]
                        .iter()
                        .any(|h| ring.iter().all(|v| h.as_array().unwrap().contains(v)))
                })
        })
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    let [i] = cap[..] else {
        panic!("expected one coplanar panel {cap:?}")
    };
    i
}
fn floor_check(before: &Value, data: &Value) {
    let topology = &data[1]["topology"];
    for key in [
        "boundary_edges",
        "non_manifold_edges",
        "loose_edges",
        "degenerate_faces",
        "shells",
    ] {
        assert_eq!(topology[key], before[1]["topology"][key], "{key}");
    }
    let m = &data[0]["definitions"][0];
    let base = &before[0]["definitions"][0];
    let floor = |mesh: &Value| {
        mesh["faces"]
            .as_array()
            .unwrap()
            .iter()
            .position(|f| {
                f.as_array().unwrap().len() == 1
                    && f[0]
                        .as_array()
                        .unwrap()
                        .iter()
                        .all(|v| vertex(mesh, v, 2) == 0.)
            })
            .unwrap()
    };
    let f = floor(m);
    assert_eq!(m["faces"][f], base["faces"][floor(base)]);
    for v in m["faces"][f][0].as_array().unwrap() {
        for k in 0..3 {
            assert_eq!(vertex(m, v, k), vertex(base, v, k));
        }
    }
}
#[test]
fn offset_partition_with_shared_floor_accepts_cuts_on_adjacent_surfaces() {
    let (mut d, t, base) = perimeter();
    let a = inset(&mut d, &t, &base, 1, 0., [[1400, 0, 900], [2600, 0, 2400]]);
    let f = current_cap(&a);
    let res = change(&mut d, &t, &a, &push(f, -80.));
    let left = change(&mut d, &t, &res, &push(f, -120.));
    floor_check(&base, &left);
    let b = inset(
        &mut d,
        &t,
        &left,
        0,
        7.8,
        [[7800, 1200, 600], [7800, 2100, 2100]],
    );
    let right = change(&mut d, &t, &b, &push(current_cap(&b), -200.));
    let mut now = right;
    for (x, y, dist) in [
        (2.6, 0.2, 300),
        (8., 2.1, 100),
        (2.9, 0., -100),
        (7.8, 2.2, -50),
    ] {
        let e = jamb(&now, x, y);
        now = change(
            &mut d,
            &t,
            &now,
            &json!({"kind":"move_opening_edge","edge":e,"distance":dist}),
        );
        floor_check(&base, &now);
    }
    for x in [7.8, 8.] {
        jamb(&now, x, 2.15);
    }
    for y in [0., 0.2] {
        jamb(&now, 2.8, y);
    }
    let near_end = edit(
        &t,
        &now,
        &json!({"kind":"move_opening_edge","edge":jamb(&now,1.4,0.),"distance":1250}),
    );
    assert_rejected(&mut d, json!([near_end]));
}

/// A sloped roof, a split eave, a detached loose edge and a separate inclined
/// triangle must not change the target. Nor may a stroke consume an occluder.
fn gable(obstacle: i32) -> (Document, Value, Value) {
    gable_with_sheet(obstacle, None)
}

fn gable_with_sheet(obstacle: i32, from: Option<i32>) -> (Document, Value, Value) {
    let mut points = vec![];
    for y in [0, 200] {
        for [x, z] in [
            [0, 0],
            [2000, 0],
            [4000, 0],
            [4000, 2500],
            [2000, 3500],
            [0, 2500],
        ] {
            points.push([x, y, z]);
        }
    }
    let mut faces = vec![vec![vec![0, 1, 2, 3, 4, 5]], vec![vec![11, 10, 9, 8, 7, 6]]];
    for a in 0..6 {
        let b = (a + 1) % 6;
        faces.push(vec![vec![b, a, a + 6, b + 6]]);
    }
    points.extend([
        [5000, 0, 0],
        [5134, 0, 32],
        [6200, 20, 0],
        [6500, 170, 0],
        [6400, 200, 450],
    ]);
    faces.push(vec![vec![14, 15, 16]]);
    if obstacle != 0 {
        let x = obstacle;
        points.extend([[x, 100, 1700], [x + 350, 100, 1700], [x + 50, 100, 2050]]);
        faces.push(vec![vec![17, 18, 19]]);
    }
    let mut points = json!(points);
    if let Some(y) = from {
        let coords = points.as_array_mut().unwrap();
        let i = coords.len();
        let back = |v: f64| if y == 0 { v } else { 200. - v };
        for (height, corners) in [
            (
                back(200.05),
                [[1200, 700], [2800, 700], [2800, 2300], [1200, 2300]],
            ),
            (
                back(199.98),
                [[2450, 950], [2450, 1250], [2600, 1250], [2600, 950]],
            ),
        ] {
            coords.extend(corners.map(|[x, z]| json!([x, height, z])));
        }
        faces.push(vec![
            vec![i, i + 1, i + 2, i + 3],
            vec![i + 4, i + 5, i + 6, i + 7],
        ]);
    }
    faces.rotate_left(4);
    let mut d = Document::default();
    let r = ok(
        &mut d,
        "apply",
        json!([{"op":"build_mesh","mesh":{"points":points,"edges":[[13,12],[1,0]],"faces":faces}}]),
    );
    let t = json!({"id":r["events"][0]["changes"]["created"][0]});
    let data = inspect(&mut d, &t);
    (d, t, data)
}

#[test]
fn a_local_cut_preserves_other_components_eaves_and_a_user_split() {
    let (mut d, t, data) = gable(0);
    let f = surface(&data, 1, 0.);
    let div = inset(&mut d, &t, &data, 1, 0., [[1500, 0, 800], [2500, 0, 2800]]);
    let opened = change(&mut d, &t, &div, &push(current_cap(&div), -200.));
    let edge = jamb(&opened, 2.5, 0.2);
    let done = change(
        &mut d,
        &t,
        &opened,
        &json!({"kind":"move_opening_edge","edge":edge,"distance":250}),
    );
    let before = &data[0]["definitions"][0];
    let after = &done[0]["definitions"][0];
    assert_eq!(before["faces"][f][0], after["faces"][f][0]);
    for (i, e) in before["edges"].as_array().unwrap().iter().enumerate() {
        assert_eq!(&after["edges"][i], e);
    }
    for (i, p) in before["points"].as_array().unwrap().iter().enumerate() {
        assert_eq!(&after["points"][i], p);
    }
    assert_eq!(done[1]["topology"]["loose_edges"], 1);
    for y in [0., 0.2] {
        jamb(&done, 2.75, y);
    }
    let bad = edit(
        &t,
        &done,
        &json!({"kind":"move_opening_edge","edge":jamb(&done,2.75,0.),"distance":1200}),
    );
    // The bounding box would admit the move, but the sloped roof does not.
    assert_rejected(&mut d, json!([bad]));
}
#[test]
fn do_not_tunnel_through_an_intervening_sheet_or_move_past_it() {
    for x in [1500, 2700] {
        let (mut d, t, data) = gable(x);
        let div = inset(&mut d, &t, &data, 1, 0., [[1500, 0, 800], [2500, 0, 2800]]);
        let op = push(current_cap(&div), -200.);
        if x == 1500 {
            assert_rejected(&mut d, json!([edit(&t, &div, &op)]));
        } else {
            let opened = change(&mut d, &t, &div, &op);
            let edge = jamb(&opened, 2.5, 0.2);
            let cmd = edit(
                &t,
                &opened,
                &json!({"kind":"move_opening_edge","edge":edge,"distance":300}),
            );
            assert_rejected(&mut d, json!([cmd]));
        }
    }
}

fn contact_op(data: &Value, k: usize, at: f64, corners: [[i32; 3]; 2]) -> Value {
    json!({"kind":"inset_rectangle","join_boundary":true,"face":surface(data,k,at),"corners":corners})
}
fn floor_edge(data: &Value, k: usize, at: f64) -> usize {
    let m = &data[0]["definitions"][0];
    m["edges"]
        .as_array()
        .unwrap()
        .iter()
        .position(|row| {
            row.as_array()
                .unwrap()
                .iter()
                .all(|v| vertex(m, v, 2).abs() < 0.00005 && (vertex(m, v, k) - at).abs() < 0.00005)
        })
        .unwrap()
}
#[test]
fn spanning_one_edge_splits_all_incident_loops_and_reports_three_successors() {
    for x in [7800, 8000] {
        let (mut d, t, b) = perimeter();
        let level = f64::from(x) / 1000.;
        let source = floor_edge(&b, 0, level);
        let div = contact_op(&b, 0, level, [[x, 2100, 2100], [x, 1200, 0]]);
        let a = change(&mut d, &t, &b, &div);
        let m = &a[0]["definitions"][0];
        assert_eq!(
            ["points", "edges", "faces"].map(|k| m[k].as_array().unwrap().len()),
            [20, 29, 12]
        );
        let ans = ok(
            &mut d,
            "query",
            json!([{"op":"resolve_elements","target":t,"from":handle(&b),
            "elements":[{"kind":"edge","index":source},{"kind":"face","index":div["face"]}]}]),
        );
        let rows = &ans["results"][0]["matches"];
        assert_eq!(rows[0]["state"], "ambiguous", "{rows}");
        assert_eq!(rows[0]["targets"].as_array().unwrap().len(), 3);
        assert_eq!(rows[1]["targets"].as_array().unwrap().len(), 2);
        for e in rows[0]["targets"].as_array().unwrap() {
            let seg = &m["edges"][e.as_u64().unwrap() as usize];
            let n = m["faces"]
                .as_array()
                .unwrap()
                .iter()
                .flat_map(|f| f.as_array().unwrap())
                .filter(|r| {
                    let verts = r.as_array().unwrap();
                    verts
                        .iter()
                        .zip(verts.iter().cycle().skip(1))
                        .any(|(a, b)| {
                            (*a == seg[0] && *b == seg[1]) || (*b == seg[0] && *a == seg[1])
                        })
                })
                .count();
            assert_eq!(n, if x == 7800 { 3 } else { 2 });
        }
    }
}

fn edge_on(
    data: &Value,
    k: usize,
    level: f64,
    j: usize,
    base: f64,
    low: f64,
    high: f64,
) -> Option<usize> {
    let m = &data[0]["definitions"][0];
    m["edges"].as_array().unwrap().iter().position(|row| {
        let ends = row.as_array().unwrap();
        let on = ends.iter().all(|p| {
            (vertex(m, p, k) - level).abs() < 0.00005 && (vertex(m, p, j) - base).abs() < 0.00005
        });
        let n = 3 - k - j;
        let [a, b] = [0, 1].map(|i| vertex(m, &ends[i], n));
        on && (a.min(b) - low).abs() < 0.00005 && (a.max(b) - high).abs() < 0.00005
    })
}
fn doorway(x: i32) -> (Document, Value, Value, Value, Value) {
    let (mut d, t, base) = perimeter();
    let div = inset(&mut d, &t, &base, 1, 0., [[1400, 0, 900], [2600, 0, 2400]]);
    let before = change(&mut d, &t, &div, &push(current_cap(&div), -200.));
    let level = f64::from(x) / 1000.;
    let part = contact_op(&before, 0, level, [[x, 2100, 2100], [x, 1200, 0]]);
    let a = change(&mut d, &t, &before, &part);
    let cap = surface_with_span(&a, level);
    for depth in [-199.9, -100., -201., 100.] {
        assert_rejected(&mut d, json!([edit(&t, &a, &push(cap, depth))]));
    }
    let b = change(&mut d, &t, &a, &push(cap, -200.));
    (d, t, before, a, b)
}
fn surface_with_span(data: &Value, x: f64) -> usize {
    let m = &data[0]["definitions"][0];
    m["faces"]
        .as_array()
        .unwrap()
        .iter()
        .position(|f| {
            let outer = f[0].as_array().unwrap();
            outer.len() == 4 && outer.iter().all(|v| (vertex(m, v, 0) - x).abs() < 0.00005)
        })
        .unwrap()
}
#[test]
fn a_flush_passage_leaves_only_the_floor_edge_and_both_openings_can_be_resized() {
    for x in [8000, 7800] {
        let (mut d, t, before, div, cut) = doorway(x);
        let topology = &cut[1]["topology"];
        assert_eq!(topology["loose_edges"], 0, "{topology}");
        assert_eq!(topology["degenerate_faces"], 0, "{topology}");
        let m = &cut[0]["definitions"][0];
        assert_eq!(
            ["points", "edges", "faces"].map(|k| m[k].as_array().unwrap().len()),
            [32, 49, 18]
        );
        assert_eq!(edge_on(&cut, 0, 8., 2, 0., 1.2, 2.1), None);
        let floor = edge_on(&cut, 0, 7.8, 2, 0., 1.2, 2.1).unwrap();
        let from = f64::from(x) / 1000.;
        let src = edge_on(&div, 0, from, 2, 0., 1.2, 2.1).unwrap();
        let cap = surface_with_span(&div, from);
        let refs = ok(
            &mut d,
            "query",
            json!([{"op":"resolve_elements","target":t,"from":handle(&div),
            "elements":[{"kind":"edge","index":src},{"kind":"face","index":cap}]},
            {"op":"resolve_elements","target":t,"from":handle(&before),
            "elements":[{"kind":"edge","index":floor_edge(&before,0,8.)},{"kind":"edge","index":floor_edge(&before,0,7.8)}]}]),
        );
        assert_eq!(
            refs["results"][0]["matches"][0]["targets"],
            if x == 8000 { json!([]) } else { json!([floor]) }
        );
        assert_eq!(refs["results"][0]["matches"][1]["state"], "removed");
        for (i, n) in [2, 3].into_iter().enumerate() {
            assert_eq!(
                refs["results"][1]["matches"][i]["targets"]
                    .as_array()
                    .unwrap()
                    .len(),
                n
            );
        }
        let mut latest = cut;
        for (x, y, dist) in [
            (2.6, 0., 300),
            (8., 2.1, 100),
            (2.9, 0.2, -100),
            (7.8, 2.2, -50),
        ] {
            let edge = jamb(&latest, x, y);
            latest = change(
                &mut d,
                &t,
                &latest,
                &json!({"kind":"move_opening_edge","edge":edge,"distance":dist}),
            );
        }
        for x in [7.8, 8.] {
            jamb(&latest, x, 2.15);
        }
        for y in [0., 0.2] {
            jamb(&latest, 2.8, y);
        }
        assert_eq!(edge_on(&latest, 0, 8., 2, 0., 1.2, 2.15), None);
        assert_eq!(edge_on(&latest, 0, 7.8, 2, 0., 1.2, 2.15), Some(floor));
    }
}

/// A surface that just misses the sweep may have an inner ring inside
/// the editable planarity tolerance. No edge may be skipped by culling.
#[test]
fn a_slightly_warped_inner_ring_crossing_the_cut_stops_push_on_both_sides() {
    for y in [0, 200] {
        let (mut d, t, data) = gable_with_sheet(0, Some(y));
        let div = inset(
            &mut d,
            &t,
            &data,
            1,
            f64::from(y) / 1000.,
            [[1500, y, 800], [2500, y, 2800]],
        );
        let op = push(current_cap(&div), -200.);
        assert_rejected(&mut d, json!([edit(&t, &div, &op)]));
    }
}

#[test]
fn a_blocked_panel_does_not_disable_other_clear_partitions() {
    let (mut d, t, data) = gable(1500);
    let first = inset(&mut d, &t, &data, 1, 0., [[1500, 0, 800], [2500, 0, 2800]]);
    let f = current_cap(&first);
    assert_rejected(&mut d, json!([edit(&t, &first, &push(f, -200.))]));
    let host = surface(&data, 1, 0.);
    let next = change(
        &mut d,
        &t,
        &first,
        &json!({"kind":"inset_rectangle","face":host,"corners":[[300,0,800],[950,0,1900]]}),
    );
    let cap = next[0]["definitions"][0]["faces"]
        .as_array()
        .unwrap()
        .iter()
        .position(|r| {
            let vs = r[0].as_array().unwrap();
            vs.len() == 4
                && vs.iter().all(|v| {
                    let m = &next[0]["definitions"][0];
                    vertex(m, v, 1) == 0. && (0.29..0.96).contains(&vertex(m, v, 0))
                })
        })
        .unwrap();
    let opened = change(&mut d, &t, &next, &push(cap, -200.));
    jamb(&opened, 0.95, 0.2);
    assert_rejected(
        &mut d,
        json!([edit(&t, &opened, &push(current_cap(&opened), -200.))]),
    );
}

fn standalone_strip() -> (Document, Value, Value) {
    let points: Vec<_> = [0, 200]
        .into_iter()
        .flat_map(|y| {
            [
                [-1000, y, 0],
                [48000, y, 0],
                [48000, y, 3000],
                [-1000, y, 3000],
            ]
        })
        .collect();
    let mut d = Document::default();
    let r = ok(
        &mut d,
        "apply",
        json!([{"op":"build_mesh","mesh":{"points":points,
        "edges":[[0,1],[5,4]], "faces":[[[0,1,2,3]],[[5,4,7,6]],[[1,0,4,5]],[[1,5,6,2]],[[3,2,6,7]],[[3,7,4,0]]]}}]),
    );
    let t = json!({"id":r["events"][0]["changes"]["created"][0]});
    let data = inspect(&mut d, &t);
    (d, t, data)
}

#[test]
fn contact_uses_exact_known_coordinates_across_zero_and_splits_a_simple_support() {
    for y in [0, 200] {
        let (mut d, t, b) = standalone_strip();
        let op = contact_op(&b, 1, f64::from(y) / 1000., [[0, y, 0], [1000, y, 2100]]);
        let mut no_join = op.clone();
        no_join.as_object_mut().unwrap().remove("join_boundary");
        assert_rejected(&mut d, json!([edit(&t, &b, &no_join)]));
        let div = change(&mut d, &t, &b, &op);
        let m = &div[0]["definitions"][0];
        let cap = m["faces"]
            .as_array()
            .unwrap()
            .iter()
            .position(|f| {
                let pts = f[0].as_array().unwrap();
                pts.len() == 4 && pts.iter().all(|v| matches!(vertex(m, v, 0), 0. | 1.))
            })
            .unwrap();
        let cut = change(&mut d, &t, &div, &push(cap, -200.));
        verify(&cut, [16, 24, 10], 28.98, 311.44);
        for yy in [0., 0.2] {
            assert_eq!(edge_on(&cut, 1, yy, 2, 0., 0., 1.), None);
            jamb(&cut, 0., yy);
        }
        let moved = change(
            &mut d,
            &t,
            &cut,
            &json!({"kind":"move_opening_edge",
            "edge":jamb(&cut,0.,0.),"distance":500}),
        );
        verify(&moved, [16, 24, 10], 28.77, 309.34);
    }
}

/// Do not move a corner which belongs to an unrelated surface. The
/// unchanged floor in the perimeter example has straight-through splits.
#[test]
fn shifting_a_span_does_not_invert_an_extra_face_or_run_over_a_support_loop() {
    let (mut source, t, b) = standalone_strip();
    let left = 0.;
    let div = change(
        &mut source,
        &t,
        &b,
        &contact_op(&b, 1, 0., [[0, 0, 0], [1000, 0, 2100]]),
    );
    let cap = div[0]["definitions"][0]["faces"]
        .as_array()
        .unwrap()
        .iter()
        .position(|r| {
            r[0].as_array().unwrap().iter().all(|v| {
                let m = &div[0]["definitions"][0];
                vertex(m, v, 1) == 0. && (left..=1.).contains(&vertex(m, v, 0))
            })
        })
        .unwrap();
    let open = change(&mut source, &t, &div, &push(cap, -200.));
    let original = &open[0]["definitions"][0];
    let mut points: Vec<[f64; 3]> = serde_json::from_value(original["points"].clone()).unwrap();
    for p in &mut points {
        *p = p.map(|x| (x * 1000.).round());
    }
    let faces: Vec<Vec<Vec<usize>>> = serde_json::from_value(original["faces"].clone()).unwrap();
    let mut accepted = Vec::new();
    for variant in ["extra", "hole", "return", "shelf", "clear"] {
        let mut points = points.clone();
        let mut faces = faces.clone();
        let bottom = |left: bool| {
            faces
                .iter()
                .position(|r| {
                    r[0].iter()
                        .all(|&v| points[v][2] == 0. && (points[v][0] <= 0.) == left)
                })
                .unwrap()
        };
        let [left, right] = [bottom(true), bottom(false)];
        let mut ring = |xy: &[[f64; 2]]| -> Vec<usize> {
            xy.iter()
                .map(|&[x, y]| {
                    let p = [x, y, 0.];
                    points.iter().position(|v| *v == p).unwrap_or_else(|| {
                        points.push(p);
                        points.len() - 1
                    })
                })
                .collect()
        };
        match variant {
            "extra" => faces.push(vec![ring(&[[1000., 0.], [1200., -500.], [1200., -1000.]])]),
            "hole" | "clear" => {
                let i = right;
                let x = if variant == "hole" { 1500.05 } else { 1500.2 };
                faces[i].push(ring(&[[x, 50.], [1900., 50.], [1900., 150.], [x, 150.]]));
            }
            "return" => {
                let i = left;
                faces[i][0] = ring(&[
                    [0., 0.],
                    [-1000., 0.],
                    [-1000., 200.],
                    [-1000., 400.],
                    [800., 400.],
                    [800., 50.],
                    [700., 50.],
                    [700., 300.],
                    [0., 300.],
                    [0., 200.],
                ]);
            }
            "shelf" => {
                let i = left;
                faces[i][0] = ring(&[[0., 0.], [800., 0.], [800., 200.], [0., 200.]]);
            }
            _ => unreachable!(),
        }
        let mut d = Document::default();
        let made = ok(
            &mut d,
            "apply",
            json!([{"op":"build_mesh","mesh":{"points":points,"faces":faces}}]),
        );
        let t = json!({"id":made["events"][0]["changes"]["created"][0]});
        let before = inspect(&mut d, &t);
        let dist = if matches!(variant, "shelf" | "return") {
            -250
        } else {
            500
        };
        for y in [0., 0.2] {
            let op = json!({"kind":"move_opening_edge","edge":jamb(&before,1.,y),"distance":dist});
            if variant == "clear" {
                let done = change(&mut d, &t, &before, &op);
                jamb(&done, 1.5, 0.);
                break;
            }
            let try_it = json!([edit(&t, &before, &op)]);
            if run(&mut d, "preview", try_it.clone())["ok"] == true {
                accepted.push((variant, y));
                continue;
            }
            assert_rejected(&mut d, try_it);
        }
    }
    assert!(accepted.is_empty(), "unsafe rim edits {accepted:?}");
}

#[test]
fn moving_a_door_jamb_respects_the_floor_and_only_the_faces_that_move() {
    for x in [7800, 8000] {
        for (y, other) in [(1.2, 2.1), (2.1, 1.2)] {
            let (d, t, _, _, cut) = doorway(x);
            let mesh = &cut[0]["definitions"][0];
            let edge = jamb(&cut, f64::from(x) / 1000., y);
            let mut found = [false; 3];
            for (i, face) in mesh["faces"].as_array().unwrap().iter().enumerate() {
                let rim = face[0].as_array().unwrap();
                let on_ground = rim.iter().all(|v| vertex(mesh, v, 2).abs() < 1e-6);
                let across = rim
                    .iter()
                    .all(|v| (vertex(mesh, v, 1) - other).abs() < 1e-6);
                let joint = |k: f64| {
                    rim.iter().any(|v| {
                        (vertex(mesh, v, 0) - k).abs() < 1e-6
                            && (vertex(mesh, v, 1) - y).abs() < 1e-6
                    })
                };
                let kind = if across {
                    2
                } else if on_ground && joint(7.8) {
                    usize::from(!joint(8.))
                } else {
                    continue;
                };
                found[kind] = true;
                let mut copy = Document::from_fm(&d.export_fm()).unwrap();
                let mask = json!({"kind":"set_attributes","attributes":{"faces":[{"face":i,"hidden":true}]}});
                let update = change(&mut copy, &t, &cut, &mask);
                let shift = json!({"kind":"move_opening_edge","edge":edge,"distance":100});
                if across {
                    let fresh = change(&mut copy, &t, &update, &shift);
                    assert_eq!(update[0]["attributes"], fresh[0]["attributes"]);
                } else {
                    let before = copy.export_fm();
                    let rejected = run(&mut copy, "apply", json!([edit(&t, &update, &shift)]));
                    assert_eq!(
                        rejected["error"]["code"], "hidden",
                        "x={x} y={y} hidden={i} kind={kind}"
                    );
                    assert_eq!(rejected["events"], json!([]));
                    assert_eq!(copy.export_fm(), before);
                }
            }
            assert_eq!(found, [true; 3]);
        }
    }
}
