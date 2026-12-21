// SPDX-License-Identifier: GPL-3.0-or-later
//! Move a straight divider locally. Existing edges, ordered loops and
//! unrelated points must survive the edit, its history and a file reload.
use super::*;

pub(super) fn grid() -> Value {
    let mut sample: Value = serde_json::from_str(include_str!(
        "../../../../examples/model/inclined-grid.json"
    ))
    .unwrap();
    let mut plate = sample["steps"][0].take();
    plate["as"] = json!("line");
    plate["mesh"]["edges"] = json!([[5, 6], [6, 10], [2, 6], [10, 14], [4, 5], [6, 7]]);
    plate
}

fn slide(edge: usize, distance: f64) -> Value {
    change(json!({"kind":"move_partition_edge","edge":edge,"distance":distance}))
}

fn point(mesh: &Value, v: usize) -> [f64; 3] {
    std::array::from_fn(|i| mesh["points"][v][i].as_f64().unwrap())
}

pub(super) fn assertion(doc: &mut Document, steps: Value) -> Value {
    let before = doc.export_fm();
    let probe = ok(doc, "preview", steps.clone());
    assert_eq!(probe["events"], json!([]));
    assert_eq!(doc.export_fm(), before);
    let made = ok(doc, "apply", steps);
    assert_eq!(made["events"].as_array().unwrap().len(), 1);
    let after = doc.export_fm();
    let mut reopened = Document::from_fm(&after).unwrap();
    assert_eq!(reopened.export_fm(), after);
    ok(doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), before);
    ok(doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), after);
    let q = json!({"id":made["results"][1]["instances"][0]["handle"]["path"][0]});
    let saved = ok(&mut reopened, "query", json!([read(&q)]));
    let saved_mesh = &saved["results"][0]["definitions"][0];
    let last = made["results"].as_array().unwrap().len() - 1;
    assert_eq!(saved_mesh, &made["results"][last]["definitions"][0]);
    assert_eq!(saved_mesh, &probe["results"][last]["definitions"][0]);
    made
}

pub(super) fn rejected(seed: Value, stroke: Value) {
    for mode in ["preview", "apply"] {
        let mut doc = Document::default();
        let before = doc.export_fm();
        let bad = send(&mut doc, mode, json!([seed, stroke]));
        assert_eq!(bad["error"]["step"], 1, "{mode}: {:?}", bad.get("error"));
        assert_eq!(bad["events"], json!([]));
        assert_eq!(doc.export_fm(), before);
    }
}

#[test]
fn moving_any_segment_keeps_two_crossings_and_the_original_rows() {
    let q = read(&json!({"ref":"line"}));
    for reversed in [false, true] {
        for vertical in [false, true] {
            let mut seed = grid();
            if vertical {
                for p in seed["mesh"]["points"].as_array_mut().unwrap() {
                    *p = json!([p[0], 850, p[1]]);
                }
            }
            if reversed {
                for e in seed["mesh"]["edges"].as_array_mut().unwrap() {
                    e.as_array_mut().unwrap().reverse();
                }
                for (i, f) in seed["mesh"]["faces"]
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .enumerate()
                {
                    let r = f[0].as_array_mut().unwrap();
                    r.reverse();
                    r.rotate_left(i % 4);
                }
            }
            let mut expected = None;
            for edge in [1, 2, 3] {
                let mut doc = Document::default();
                let made = assertion(&mut doc, json!([seed, q, slide(edge, 350.), q]));
                let old = &made["results"][1]["definitions"][0];
                let now = &made["results"][3]["definitions"][0];
                assert_eq!(now["edges"], old["edges"]);
                assert_eq!(now["faces"], old["faces"]);
                assert_eq!(now["points"].as_array().unwrap().len(), 16);
                let mut moved = 0;
                for i in 0..16 {
                    let p = point(old, i);
                    let changed = point(now, i);
                    if p[0] == 2.5 {
                        assert!((changed[0] - 2.85).abs() < 0.0000003);
                        assert_eq!(p[1..], changed[1..]);
                        moved += 1;
                    } else {
                        assert_eq!(p, changed);
                    }
                }
                assert_eq!(moved, 4);
                assert_eq!(expected.get_or_insert_with(|| now.clone()), now);
            }
        }
    }
}

#[test]
fn intersecting_another_seam_after_a_move_then_pulling_the_resized_panel() {
    let q = read(&json!({"ref":"line"}));
    let mut doc = Document::default();
    let applied = assertion(
        &mut doc,
        json!([
            grid(),
            q,
            slide(1, -250.),
            slide(0, 223.6068),
            q,
            change(json!({"kind":"pull_face","face":4,"distance":223.6068})),
            q
        ]),
    );
    let first = &applied["results"][1]["definitions"][0];
    let changed = &applied["results"][4]["definitions"][0];
    let elevated = &applied["results"][6]["definitions"][0];
    for v in 0..16 {
        let [x, y, z] = point(first, v);
        let [a, b, c] = point(changed, v);
        assert!((a - (if x == 2.5 { 2.25 } else { x })).abs() < 1e-6);
        let t = if y == 1. { 0.2 } else { 0. };
        assert!((b - y - t).abs() < 1e-6 && (c - z - t * 0.5).abs() < 1e-6);
    }
    assert_eq!(elevated["points"].as_array().unwrap().len(), 20);
    assert_eq!(elevated["faces"].as_array().unwrap().len(), 13);
}

#[test]
fn skew_supports_move_the_endpoints_by_different_amounts_and_preserve_a_user_cut() {
    let mesh = json!({"points":[[0,0,0],[2000,500,0],[4000,1000,0],[0,4000,0],[2000,3500,0],[4000,3000,0],[2000,2000,0]],
        "edges":[[1,6],[4,6]],"faces":[[[0,1,6,4,3]],[[1,2,5,4,6]]]});
    let seed = json!({"op":"build_mesh","as":"line","mesh":mesh});
    let q = read(&json!({"ref":"line"}));
    for e in [0, 1] {
        let mut doc = Document::default();
        let out = assertion(&mut doc, json!([seed, q, slide(e, 500.), q]));
        let row = &out["results"][3]["definitions"][0];
        for xyz in [
            json!([2.5, 0.625, 0.]),
            json!([2.5, 2., 0.]),
            json!([2.5, 3.375, 0.]),
        ] {
            assert!(row["points"].as_array().unwrap().contains(&xyz));
        }
    }
    rejected(seed, slide(1, 2001.));
}

#[test]
fn never_cross_fixed_divisions_or_move_hidden_geometry_at_the_far_end() {
    for mm in [-1250., -1300., 2500., 2700., 0., 0.02] {
        rejected(grid(), slide(1, mm));
    }
    let mut hidden = grid();
    hidden["attributes"] = json!({"faces":[{"face":8,"hidden":true}]});
    rejected(hidden, slide(2, 100.));
    for flag in ["hidden", "soft"] {
        let mut marked = grid();
        marked["mesh"][flag] = json!([3]);
        rejected(marked, slide(2, 100.));
    }
    let mut kink = grid();
    kink["mesh"]["points"][14][0] = json!(2800);
    rejected(kink, slide(2, 100.));
    let mut wire = grid();
    wire["mesh"]["points"]
        .as_array_mut()
        .unwrap()
        .push(json!([2900, 3000, 3000]));
    wire["mesh"]["edges"]
        .as_array_mut()
        .unwrap()
        .push(json!([14, 16]));
    rejected(wire, slide(2, 100.));
}

#[test]
fn the_sweep_cannot_skip_a_hole_or_a_free_wire_between_picks() {
    let mut seed = grid();
    let mesh = &mut seed["mesh"];
    mesh["points"].as_array_mut().unwrap().extend([
        json!([2660, 2500, 1250]),
        json!([2750, 2500, 1250]),
        json!([2700, 2620, 1310]),
    ]);
    let mut hole = seed.clone();
    hole["mesh"]["faces"][8]
        .as_array_mut()
        .unwrap()
        .push(json!([18, 17, 16]));
    let mut extra = seed.clone();
    extra["mesh"]["faces"]
        .as_array_mut()
        .unwrap()
        .push(json!([[16, 17, 18]]));
    seed["mesh"]["edges"]
        .as_array_mut()
        .unwrap()
        .extend([json!([16, 17]), json!([17, 18])]);
    let q = read(&json!({"ref":"line"}));
    for plate in [hole, extra, seed] {
        ok(
            &mut Document::default(),
            "preview",
            json!([plate, q, slide(2, 100.), q]),
        );
        rejected(plate, slide(2, 450.));
    }
}

fn sheet(points: Value, edges: Value) -> Value {
    let points = points
        .as_array()
        .unwrap()
        .iter()
        .map(|p| json!([p[0], p[1], 0]))
        .collect::<Vec<_>>();
    json!({"op":"build_mesh","as":"line","mesh":{"points":points,"edges":edges,
        "faces":[[[0,1,4,3]],[[1,2,5,4]]]}})
}

#[test]
fn successive_positive_edits_on_a_45_degree_seam_keep_the_same_sign_after_storage() {
    let seed = sheet(
        json!([
            [-2000, 0],
            [0, 0],
            [2000, 0],
            [-2000, 1000],
            [1000, 1000],
            [2000, 1000]
        ]),
        json!([[1, 4]]),
    );
    let q = read(&json!({"ref":"line"}));
    let mut doc = Document::default();
    let first = assertion(&mut doc, json!([seed, q, slide(0, 250.), q]));
    let id = &first["results"][1]["instances"][0]["handle"]["path"][0];
    let stage = &first["results"][3]["definitions"][0];
    let x_shift = 0.25 * 2f64.sqrt();
    let ends = stage["edges"][0]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap() as usize);
    assert!(ends.clone().all(|v| (point(stage, v)[0]
        - point(&first["results"][1]["definitions"][0], v)[0]
        - x_shift)
        .abs()
        < 1e-6));
    let mut reopened = Document::from_fm(&doc.export_fm()).unwrap();
    let mut move_more = slide(0, 250.);
    let key = json!({"id":id});
    let current = ok(&mut reopened, "query", json!([read(&key)]));
    move_more["target"] = key.clone();
    move_more["expected"] = current["results"][0]["instances"][0]["handle"].clone();
    let second = ok(&mut reopened, "apply", json!([move_more, read(&key)]));
    let final_mesh = &second["results"][1]["definitions"][0];
    let once = ok(
        &mut Document::default(),
        "preview",
        json!([seed, slide(0, 500.), q]),
    );
    for v in ends {
        let x = point(final_mesh, v)[0];
        assert!(
            (x - point(stage, v)[0] - x_shift).abs() < 1e-6,
            "second move ended at {x}"
        );
        assert!((x - point(&once["results"][2]["definitions"][0], v)[0]).abs() < 1e-6);
    }
}

#[test]
fn a_support_wobbling_within_file_tolerance_cannot_sweep_through_a_free_edge() {
    let seed = sheet(
        json!([
            [-2000, 0],
            [0, 0.04],
            [2000, 0],
            [-2000, 2000],
            [0, 2000],
            [2000, 2000],
            [1500, 0.015],
            [1500, 1]
        ]),
        json!([[1, 4], [6, 7]]),
    );
    rejected(seed, slide(0, 1000.));
}

#[test]
fn after_rounding_even_an_originally_straight_support_may_wobble() {
    let seed = sheet(
        json!([
            [1022000, -2000],
            [1024000, 0],
            [1026000, 2000],
            [1022000, 1000],
            [1024000, 3000],
            [1026000, 5000],
            [1025500, 1500.005],
            [1025500, 1501]
        ]),
        json!([[1, 4], [6, 7]]),
    );
    rejected(seed, slide(0, 250.04));
}

#[test]
fn only_the_part_of_a_stray_wire_in_the_tolerance_slab_can_block_a_slide() {
    let mut seed = grid();
    let mesh = &mut seed["mesh"];
    mesh["points"]
        .as_array_mut()
        .unwrap()
        .extend([json!([-1000, 1000, 500]), json!([4000, 1000, 1000])]);
    mesh["edges"].as_array_mut().unwrap().push(json!([16, 17]));
    let q = read(&json!({"ref":"line"}));
    assertion(
        &mut Document::default(),
        json!([seed, q, slide(1, 350.), q]),
    );
    seed["mesh"]["points"][16] = json!([2300, 1000, 300]);
    rejected(seed, slide(1, 350.));
}
#[test]
fn a_t_stop_respects_the_far_side_and_does_not_split_its_face() {
    let mut seed = sheet(
        json!([
            [0, 0],
            [2000, 0],
            [4000, 0],
            [0, 2000],
            [2000, 2000],
            [4000, 2000],
            [0, 4000],
            [4000, 4000]
        ]),
        json!([[1, 4], [4, 5]]),
    );
    seed["mesh"]["faces"]
        .as_array_mut()
        .unwrap()
        .push(json!([[3, 4, 5, 7, 6]]));
    let q = read(&json!({"ref":"line"}));
    let out = assertion(
        &mut Document::default(),
        json!([seed, q, slide(0, -750.), q]),
    );
    let m = &out["results"][3]["definitions"][0];
    assert_eq!(m["faces"], out["results"][1]["definitions"][0]["faces"]);
    assert!(m["edges"][0]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| point(m, v.as_u64().unwrap() as usize) == [1.25, 2., 0.]));
    let mut marked = seed.clone();
    marked["mesh"]["hidden"] = json!([1]);
    rejected(marked, slide(0, 50.));
    seed["attributes"] = json!({"faces":[{"face":2,"hidden":true}]});
    rejected(seed, slide(0, 50.));
}

#[test]
fn every_seed_on_a_slightly_warped_seam_uses_one_support_plane() {
    let mut seed = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[-10000,-10000,0],[0,-10000,0],[10000,-10000,-0.04],
            [-10000,0,0],[0,0,0],[10000,0,0],[-10000,10000,0.04],[0,10000,0.04],[10000,10000,0.04]],
        "edges":[[1,4],[7,4]], "faces":[[[0,1,4,3]],[[1,2,5,4]],[[3,4,7,6]],[[4,5,8,7]]]}});
    let q = read(&json!({"ref":"line"}));
    let run = |s: &Value, edge| {
        let mut doc = Document::default();
        let out = send(&mut doc, "preview", json!([s, q, slide(edge, 100.), q]));
        assert_eq!(out["ok"], true, "{:?}", out["error"]);
        // Reversing the authored edge order changes first use of its vertices.
        let mut points = out["results"][3]["definitions"][0]["points"]
            .as_array()
            .unwrap()
            .clone();
        points.sort_by_cached_key(|v| v.to_string());
        points
    };
    let baseline = run(&seed, 0);
    for _ in 0..2 {
        for edge in [0, 1] {
            assert_eq!(run(&seed, edge), baseline);
        }
        for e in seed["mesh"]["edges"].as_array_mut().unwrap() {
            e.as_array_mut().unwrap().reverse();
        }
    }
}

#[test]
fn small_rail_residuals_are_editable_when_clear_and_larger_rounding_is_refused() {
    let seed = sheet(
        json!([
            [-2000, 0],
            [0, 0.04],
            [2000, 0],
            [-2000, 2000],
            [0, 2000],
            [2000, 2000],
            [1500, 2],
            [1500, 10]
        ]),
        json!([[1, 4], [6, 7]]),
    );
    let q = read(&json!({"ref":"line"}));
    assertion(
        &mut Document::default(),
        json!([seed, q, slide(0, 1000.), q]),
    );
    let far = sheet(
        json!([
            [1022000, -2000],
            [1024000, 0],
            [1026000, 2000],
            [1022000, 1000],
            [1024000, 3000],
            [1026000, 5000]
        ]),
        json!([[1, 4]]),
    );
    assertion(
        &mut Document::default(),
        json!([far, q, slide(0, 250.04), q]),
    );
    rejected(far, slide(0, 250.06));
}
