// SPDX-License-Identifier: GPL-3.0-or-later
//! A boundary is an ordered chain of original edges. Its vertices and all
//! other incident faces must survive a partition, a sweep and subsequent moves.
use super::*;

/// Split the original edge under an actual point, in its stored direction.
fn subdivide(d: &mut Document, t: &Value, mut data: Value, x: f64, locations: &[f64]) -> Value {
    for &y in locations {
        let mesh = &data[0]["definitions"][0];
        let (edge, parameter) = mesh["edges"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .find_map(|(i, row)| {
                let [a, b] = [0, 1].map(|k| &row[k]);
                if [a, b]
                    .iter()
                    .all(|v| (vertex(mesh, v, 0) - x).abs() < 0.00005 && vertex(mesh, v, 2) == 0.)
                {
                    let [p, q] = [a, b].map(|v| vertex(mesh, v, 1));
                    let f = (y - p) / (q - p);
                    if f > 0. && f < 1. {
                        return Some((i, f));
                    }
                }
                None
            })
            .unwrap();
        data = change(
            d,
            t,
            &data,
            &json!({"kind":"split_edge","edge":edge,"parameter":parameter}),
        );
    }
    data
}

fn pending(data: &Value, x: f64) -> usize {
    let m = &data[0]["definitions"][0];
    m["faces"]
        .as_array()
        .unwrap()
        .iter()
        .position(|f| {
            let on_panel = |v: &Value| {
                (vertex(m, v, 0) - x).abs() < 0.00005
                    && (1.19995..2.10005).contains(&vertex(m, v, 1))
                    && (0.0..2.10005).contains(&vertex(m, v, 2))
            };
            f[0].as_array().unwrap().iter().all(on_panel)
        })
        .unwrap()
}

fn part(data: &Value, x: i32) -> Value {
    contact_op(
        data,
        0,
        f64::from(x) / 1000.,
        [[x, 1200, 0], [x, 2100, 2100]],
    )
}

fn resize(data: &Value, y: f64, mm: i32) -> Value {
    json!({"kind":"move_opening_edge","edge":jamb(data,8.,y),"distance":mm})
}

#[test]
fn existing_straight_vertices_are_reused_on_either_surface() {
    for (outside, inside) in [
        (&[1.2][..], &[][..]),
        (&[2.1], &[1.2]),
        (&[2.1, 1.2], &[1.2, 2.1]),
        (&[], &[2.1, 1.2]),
    ] {
        for x in [7800, 8000] {
            let (mut d, t, start) = perimeter();
            let base = subdivide(&mut d, &t, start, 8., outside);
            let before = subdivide(&mut d, &t, base, 7.8, inside);
            let split = change(&mut d, &t, &before, &part(&before, x));
            let cap = pending(&split, f64::from(x) / 1000.);
            let punched = change(&mut d, &t, &split, &push(cap, -200.));
            let mesh = &punched[0]["definitions"][0];
            assert_eq!(
                ["points", "edges", "faces"].map(|k| mesh[k].as_array().unwrap().len()),
                [24, 37, 14]
            );
            assert!(edge_on(&punched, 0, 8., 2, 0., 1.2, 2.1).is_none());
            assert!(edge_on(&punched, 0, 7.8, 2, 0., 1.2, 2.1).is_some());
            let shifted = change(&mut d, &t, &punched, &resize(&punched, 2.1, 100));
            assert!(edge_on(&shifted, 0, 7.8, 2, 0., 1.2, 2.2).is_some());
            assert_eq!(shifted[1]["topology"]["loose_edges"], 0);
        }
    }
}

#[test]
fn a_chain_remains_on_the_floor_and_limits_the_linked_move() {
    for x in [7800, 8000] {
        for inside in [&[1.8, 1.5][..], &[2.1, 1.8, 1.5, 1.2][..]] {
            let (mut d, t, base) = perimeter();
            let before = subdivide(&mut d, &t, base, 7.8, inside);
            let fixed = edge_on(&before, 0, 7.8, 2, 0., 1.5, 1.8).unwrap();
            let div = change(&mut d, &t, &before, &part(&before, x));
            let cap = pending(&div, f64::from(x) / 1000.);
            let count = div[0]["definitions"][0]["faces"][cap][0]
                .as_array()
                .unwrap()
                .len();
            assert_eq!(count, if x == 7800 { 6 } else { 4 });
            let cut = change(&mut d, &t, &div, &push(cap, -200.));
            let m = &cut[0]["definitions"][0];
            assert_eq!(
                ["points", "edges", "faces"].map(|k| m[k].as_array().unwrap().len()),
                [26, 39, 14]
            );
            let topo = &cut[1]["topology"];
            assert_eq!(
                ["boundary_edges", "loose_edges", "non_manifold_edges"]
                    .map(|k| topo[k].as_u64().unwrap()),
                [3, 0, 5]
            );
            assert!((topo["area_m2"].as_f64().unwrap() - 213.70).abs() < 1e-5);
            for mm in [-300, -301] {
                assert_rejected(&mut d, json!([edit(&t, &cut, &resize(&cut, 2.1, mm))]));
            }
            let narrow = change(&mut d, &t, &cut, &resize(&cut, 2.1, -200));
            for (a, b) in [(1.2, 1.5), (1.5, 1.8), (1.8, 1.9)] {
                assert!(edge_on(&narrow, 0, 7.8, 2, 0., a, b).is_some());
            }
            let kept = edge_on(&narrow, 0, 7.8, 2, 0., 1.5, 1.8).unwrap();
            let resolved = ok(
                &mut d,
                "query",
                json!([{"op":"resolve_elements","target":t,"from":handle(&before),"elements":[{"kind":"edge","index":fixed}]}]),
            );
            assert_eq!(
                resolved["results"][0]["matches"][0]["targets"],
                json!([kept])
            );
        }
    }
}

#[test]
fn no_floating_edge_or_dropped_vertex_when_the_outer_span_would_be_consumed() {
    for x in [7800, 8000] {
        let (mut d, t, base) = perimeter();
        let before = subdivide(&mut d, &t, base, 8., &[1.5, 1.8]);
        let prior = d.export_fm();
        let op = part(&before, x);
        let div = change(&mut d, &t, &before, &op);
        let cap = pending(&div, f64::from(x) / 1000.);
        assert_rejected(&mut d, json!([edit(&t, &div, &push(cap, -200.))]));
        d = Document::from_fm(&prior).unwrap();
        assert_rejected(
            &mut d,
            json!([edit(&t, &before, &op), edit(&t, &div, &push(cap, -200.))]),
        );
    }
}

/// A floor patch may share only the middle segment, with no vertex
/// belonging to the moving jamb. It must still stop the sweep.
#[test]
fn a_partial_abutment_stops_either_jamb_before_its_first_split() {
    for y in [0, 200] {
        let mut d = Document::default();
        let r = ok(
            &mut d,
            "apply",
            json!([{"op":"build_mesh","mesh":{
          "points":[[-1000,0,0],[4000,0,0],[4000,0,3000],[-1000,0,3000],
              [-1000,200,0],[4000,200,0],[4000,200,3000],[-1000,200,3000],
              [300,0,0],[700,0,0],[700,-500,0],[300,-500,0]],
          "faces":[[[0,8,9,1,2,3]],[[5,4,7,6]],[[1,9,8,0,4,5]],[[1,5,6,2]],
              [[3,2,6,7]],[[3,7,4,0]],[[9,8,11,10]]]}}]),
        );
        let t = json!({"id":r["events"][0]["changes"]["created"][0]});
        let before = inspect(&mut d, &t);
        let op = contact_op(
            &before,
            1,
            f64::from(y) / 1000.,
            [[0, y, 0], [1000, y, 2100]],
        );
        let div = change(&mut d, &t, &before, &op);
        let m = &div[0]["definitions"][0];
        let panel = m["faces"]
            .as_array()
            .unwrap()
            .iter()
            .position(|r| {
                r[0].as_array().unwrap().iter().all(|v| {
                    vertex(m, v, 1) == f64::from(y as f32 / 1000.)
                        && (0. ..=1.).contains(&vertex(m, v, 0))
                })
            })
            .unwrap();
        let cut = change(&mut d, &t, &div, &push(panel, -200.));
        assert!(edge_on(&cut, 1, 0., 2, 0., 0.3, 0.7).is_some());
        for x in [0., 1.] {
            let e = jamb(&cut, x, 0.);
            let op = |mm: i32| {
                edit(
                    &t,
                    &cut,
                    &json!({"kind":"move_opening_edge","edge":e,"distance":mm}),
                )
            };
            ok(&mut d, "preview", json!([op(-299)]));
            for mm in [-301, -500, -300] {
                assert_rejected(&mut d, json!([op(mm)]));
            }
        }
    }
}
