// SPDX-License-Identifier: GPL-3.0-or-later
//! Pass through a real interior vertex, without merging disconnected sheets.
use super::*;

fn grid() -> Value {
    let mut example: Value = serde_json::from_str(include_str!(
        "../../../../../examples/model/inclined-grid.json"
    ))
    .unwrap();
    let mut plate = example["steps"][0].take();
    plate["as"] = json!("line");
    // Explicitly address both endpoints. Interior edge order is independent.
    plate["mesh"]["edges"] = json!([[0, 1], [14, 15], [5, 6], [6, 10]]);
    plate
}

fn diagonal() -> Value {
    json!({"kind":"cut_across","faces":[0,4,8],"ends":[
        {"edge":0,"parameter":0.},{"edge":1,"parameter":1.}],"join_crossings":true})
}

#[test]
fn reuse_two_original_intersections_on_the_same_slope_in_either_direction() {
    for vertical in [false, true] {
        for turn in [false, true] {
            for reverse in [false, true] {
                let mut sheet = grid();
                let mut stroke = diagonal();
                if vertical {
                    for p in sheet["mesh"]["points"].as_array_mut().unwrap() {
                        let (a, b) = (p[0].take(), p[1].take());
                        *p = json!([900, -a.as_i64().unwrap(), b]);
                    }
                }
                if turn {
                    for (k, f) in sheet["mesh"]["faces"]
                        .as_array_mut()
                        .unwrap()
                        .iter_mut()
                        .enumerate()
                    {
                        let ring = f[0].as_array_mut().unwrap();
                        ring.reverse();
                        ring.rotate_left(k % 4);
                    }
                    for e in sheet["mesh"]["edges"].as_array_mut().unwrap() {
                        e.as_array_mut().unwrap().reverse();
                    }
                    stroke["ends"][0]["parameter"] = json!(1.);
                    stroke["ends"][1]["parameter"] = json!(0.);
                }
                if reverse {
                    stroke["faces"].as_array_mut().unwrap().reverse();
                    stroke["ends"].as_array_mut().unwrap().reverse();
                }
                let t = json!({"ref":"line"});
                let ops = json!([sheet, read(&t), change(stroke), read(&t)]);
                let mut doc = Document::default();
                let empty = doc.export_fm();
                let preview = ok(&mut doc, "preview", ops.clone());
                assert_eq!(doc.export_fm(), empty);
                let made = ok(&mut doc, "apply", ops);
                assert_eq!(length(&made["events"]), 1);
                let old = &made["results"][1]["definitions"][0];
                let g = &made["results"][3]["definitions"][0];
                assert_eq!(size(g), [16, 27, 12]);
                assert_eq!(g["points"], old["points"]);
                assert_eq!(
                    g["edges"].as_array().unwrap()[..24],
                    old["edges"].as_array().unwrap()[..]
                );
                assert_eq!(g, &preview["results"][3]["definitions"][0]);
                for j in [1, 2, 3, 5, 6, 7] {
                    assert_eq!(g["faces"][j], old["faces"][j]);
                }
                for n in [2, 3] {
                    let v = &old["edges"][n][if turn { 3 - n } else { n - 2 }];
                    assert_eq!(
                        g["edges"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .filter(|e| e.as_array().unwrap().contains(v))
                            .count(),
                        6
                    );
                    assert_eq!(
                        g["faces"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .filter(|e| e[0].as_array().unwrap().contains(v))
                            .count(),
                        6
                    );
                }
                let saved = doc.export_fm();
                assert_eq!(Document::from_fm(&saved).unwrap().export_fm(), saved);
                ok(&mut doc, "undo", json!([]));
                assert_eq!(doc.export_fm(), empty);
                ok(&mut doc, "redo", json!([]));
                assert_eq!(doc.export_fm(), saved);
            }
        }
    }
}

#[test]
fn a_point_in_common_is_not_proof_of_a_continuous_sheet() {
    let mut hole = grid();
    hole["mesh"]["faces"].as_array_mut().unwrap().remove(3);
    let mut disconnected = grid();
    disconnected["mesh"]["faces"] = json!([[[0, 1, 5, 4]], [[5, 6, 10, 9]], [[10, 11, 15, 14]]]);
    disconnected["mesh"]["edges"] = json!([[0, 1], [14, 15], [2, 3], [7, 6], [8, 9], [12, 13]]);
    let mut folded = grid();
    folded["mesh"]["points"][2][2] = json!(200);
    folded["mesh"]["points"][3][2] = json!(200);
    // This neighbor is no longer coplanar with the rest of the fan.
    folded["mesh"]["faces"][1] = json!([[1, 2, 5]]);
    folded["mesh"]["faces"]
        .as_array_mut()
        .unwrap()
        .push(json!([[2, 6, 5]]));
    let mut covered = grid();
    covered["attributes"] = json!({"faces":[{"face":3,"hidden":true}]});
    let mut extra = grid();
    extra["mesh"]["points"]
        .as_array_mut()
        .unwrap()
        .push(json!([1875, 1240, 2345]));
    extra["mesh"]["faces"]
        .as_array_mut()
        .unwrap()
        .push(json!([[6, 5, 16]]));
    let mut hidden = grid();
    hidden["mesh"]["hidden"] = json!([2]);
    let mut soft = grid();
    soft["mesh"]["soft"] = json!([3]);
    for (seed, faces) in [
        (hole, json!([0, 3, 7])),
        (disconnected, json!([0, 1, 2])),
        (folded, json!([0, 4, 8])),
        (extra, json!([0, 4, 8])),
        (covered, json!([0, 4, 8])),
        (hidden, json!([0, 4, 8])),
        (soft, json!([0, 4, 8])),
        (grid(), json!([0, 1, 4, 8])),
        (grid(), json!([0, 8])),
    ] {
        let mut stroke = diagonal();
        stroke["faces"] = faces;
        for mode in ["preview", "apply"] {
            let mut doc = Document::default();
            let before = doc.export_fm();
            let bad = send(&mut doc, mode, json!([seed, change(stroke.clone())]));
            assert_eq!(bad["error"]["step"], 1, "{bad}");
            assert_eq!(bad["events"], json!([]));
            assert_eq!(doc.export_fm(), before);
        }
    }
}

#[test]
fn a_stroke_can_reuse_a_corner_and_split_further_seams_in_the_same_edit() {
    let mut grid = grid();
    grid["mesh"]["edges"] = json!([[0, 4], [11, 15]]);
    let mut stroke = diagonal();
    stroke["faces"] = json!([0, 4, 5, 8]);
    stroke["ends"][0]["parameter"] = json!(0.5);
    stroke["ends"][1]["parameter"] = json!(0.25);
    let mut doc = Document::default();
    let read = read(&json!({"ref":"line"}));
    let mut miss = stroke.clone();
    miss["ends"][1]["parameter"] = json!(0.250000001);
    let denied = send(&mut doc, "apply", json!([grid, change(miss)]));
    assert_eq!(denied["error"]["step"], 1);
    assert_eq!(denied["events"], json!([]));
    let reply = ok(&mut doc, "apply", json!([grid, change(stroke), read]));
    let g = &reply["results"][2]["definitions"][0];
    assert_eq!(size(g), [20, 32, 13]);
    check_crossing(g, [2.5, 1.5, 0.75]);
    check_crossing(g, [3.75, 2., 1.]);
    let at = g["points"]
        .as_array()
        .unwrap()
        .iter()
        .position(|p| p == &json!([1.25, 1., 0.5]))
        .unwrap();
    assert_eq!(
        g["edges"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e.as_array().unwrap().contains(&json!(at)))
            .count(),
        6
    );
    let fm = doc.export_fm();
    assert_eq!(Document::from_fm(&fm).unwrap().export_fm(), fm);
}

fn fan(boundary: &[[i32; 2]]) -> Value {
    let mut points = vec![json!([0, 0, 0])];
    points.extend(boundary.iter().map(|&[x, y]| json!([x, y, 0])));
    let faces = (0..boundary.len())
        .map(|k| json!([[0, k + 1, (k + 1) % boundary.len() + 1]]))
        .collect::<Vec<_>>();
    json!({"op":"build_mesh","as":"line","mesh":{"points":points,"faces":faces,"edges":[[1,2],[3,4]]}})
}

#[test]
fn a_triangle_fan_can_be_crossed_twice_in_different_directions() {
    let plate = fan(&[[1000, 1000], [-1000, 1000], [-1000, -1000], [1000, -1000]]);
    let cross = |faces: [usize; 2], edges: [usize; 2]| {
        change(json!({"kind":"cut_across","faces":faces,
        "ends":edges.map(|edge|json!({"edge":edge,"parameter":0.5}))}))
    };
    let read = read(&json!({"ref":"line"}));
    let mut doc = Document::default();
    let pass = ok(
        &mut doc,
        "apply",
        json!([plate, cross([0, 2], [0, 1]), read]),
    );
    let mesh = &pass["results"][2]["definitions"][0];
    assert_eq!(size(mesh), [7, 12, 6]);
    let pick = |f: usize| {
        let row = mesh["faces"][f][0].as_array().unwrap();
        mesh["edges"]
            .as_array()
            .unwrap()
            .iter()
            .position(|e| {
                e.as_array().unwrap().iter().all(|v| {
                    mesh["points"][v.as_u64().unwrap() as usize] != json!([0., 0., 0.])
                        && row.contains(v)
                })
            })
            .unwrap()
    };
    let first = doc.export_fm();
    let mut again = Document::from_fm(&first).unwrap();
    let target = json!({"id":pass["results"][2]["instances"][0]["handle"]["path"][0]});
    let query = super::read(&target);
    let loaded = ok(&mut again, "query", json!([query]));
    assert_eq!(&loaded["results"][0]["definitions"][0], mesh);
    let mut next = cross([1, 3], [pick(1), pick(3)]);
    next["target"] = target;
    next["expected"] = loaded["results"][0]["instances"][0]["handle"].clone();
    let second = ok(&mut again, "apply", json!([next, query]));
    let mesh = &second["results"][1]["definitions"][0];
    assert_eq!(size(mesh), [9, 16, 8]);
    let center = mesh["points"]
        .as_array()
        .unwrap()
        .iter()
        .position(|p| p == &json!([0., 0., 0.]))
        .unwrap();
    assert_eq!(
        mesh["edges"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e.as_array().unwrap().contains(&json!(center)))
            .count(),
        8
    );
    ok(&mut again, "undo", json!([]));
    assert_eq!(again.export_fm(), first);
}

#[test]
fn a_closed_cycle_overlapping_itself_does_not_connect_surfaces() {
    let seed = fan(&[
        [1000, 1000],
        [-1000, 1000],
        [-1000, -1000],
        [1000, -1000],
        [2000, 2000],
        [-2000, 2000],
        [-2000, -2000],
        [2000, -2000],
    ]);
    let mut doc = Document::default();
    let stroke = json!({"kind":"cut_across","faces":[0,2],"ends":[{"edge":0,"parameter":0.5},{"edge":1,"parameter":0.5}]});
    let reply = send(&mut doc, "apply", json!([seed, change(stroke)]));
    assert_eq!(reply["error"]["step"], 1, "{reply}");
    assert_eq!(reply["error"]["code"], "partition");
    assert_eq!(reply["events"], json!([]));
}

fn across(from: usize, to: usize) -> Value {
    change(json!({"kind":"cut_across","faces":[from,to],
       "ends":[{"edge":0,"parameter":0.5},{"edge":1,"parameter":0.5}],"join_crossings":true}))
}

#[test]
fn crossing_a_common_edge_at_its_endpoint_checks_the_other_sectors_too() {
    let seed = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,0],[0,1000,0],[-1000,-1000,0],[1000,-1000,0],[0,-2000,0]],
        "edges":[[1,2],[3,1],[0,4]],"faces":[[[0,1,2]],[[0,3,1]],[[0,2,4]],[[0,4,3]]]}});
    let mut doc = Document::default();
    let empty = doc.export_fm();
    ok(&mut doc, "preview", json!([seed, across(0, 1)]));
    let mut fold = seed.clone();
    fold["mesh"]["points"][4][2] = json!(500);
    let mut hidden = seed.clone();
    hidden["attributes"] = json!({"faces":[{"face":3,"hidden":true}]});
    let mut seam = seed;
    seam["mesh"]["hidden"] = json!([2]);
    for (i, mesh) in [fold, hidden, seam].into_iter().enumerate() {
        let reply = send(&mut doc, "apply", json!([mesh, across(0, 1)]));
        assert_eq!(reply["error"]["step"], 1, "case {i}: {}", reply["ok"]);
        assert_eq!(reply["events"], json!([]));
        assert_eq!(doc.export_fm(), empty);
    }
}

#[test]
fn do_not_weld_a_wire_when_a_joint_is_only_collinear_in_projection() {
    let mut plate = fan(&[[1000, 1000], [-1000, 1000], [-1000, -1000], [1000, -1000]]);
    let mesh = &mut plate["mesh"];
    mesh["points"]
        .as_array_mut()
        .unwrap()
        .extend([json!([-100, 500, 0]), json!([100, 500, 0])]);
    mesh["edges"].as_array_mut().unwrap().push(json!([5, 6]));
    let mut doc = Document::default();
    let read = read(&json!({"ref":"line"}));
    let probe = ok(&mut doc, "preview", json!([plate, across(0, 2), read]));
    assert_eq!(size(&probe["results"][2]["definitions"][0]), [10, 15, 6]);
    plate["mesh"]["points"][0][2] = json!(0.004);
    let bad = send(&mut doc, "apply", json!([plate, across(0, 2), read]));
    assert_eq!(
        bad["error"]["step"], 1,
        "{:?}",
        bad["results"][2]["definitions"][0]["points"]
    );
    assert_eq!(bad["events"], json!([]));
}

#[test]
fn check_the_entire_fan_in_both_support_planes() {
    let mut plate = fan(&[
        [1000, 1000],
        [-1000, 1000],
        [-30000, 15000],
        [-1000, -1000],
        [1000, -1000],
    ]);
    let mesh = &mut plate["mesh"];
    mesh["edges"][1] = json!([4, 5]);
    mesh["points"][4][2] = json!(-0.004);
    mesh["points"][5][2] = json!(0.004);
    let mut doc = Document::default();
    for reverse in [false, true] {
        let mut step = across(0, 3);
        if reverse {
            step["edit"]["faces"].as_array_mut().unwrap().reverse();
            step["edit"]["ends"].as_array_mut().unwrap().reverse();
        }
        let reply = send(&mut doc, "preview", json!([plate, step]));
        assert_eq!(
            reply["error"]["step"], 1,
            "reverse {reverse}: {}",
            reply["ok"]
        );
    }
}

#[test]
fn a_mixed_t_and_four_way_crossing_cannot_hide_a_fold_or_a_missing_sector() {
    let mut seed = grid();
    seed["mesh"]["faces"][0] = json!([[0, 1, 2, 6, 5, 4]]);
    seed["mesh"]["faces"].as_array_mut().unwrap().remove(1);
    let mut blocked = seed.clone();
    blocked["attributes"] = json!({"faces":[{"face":2,"hidden":true}]});
    let mut doc = Document::default();
    let empty = doc.export_fm();
    let mut stroke = diagonal();
    stroke["faces"] = json!([0, 3, 7]);
    for _ in 0..2 {
        let probe = ok(
            &mut doc,
            "preview",
            json!([seed, change(stroke.clone()), read(&json!({"ref":"line"}))]),
        );
        assert_eq!(size(&probe["results"][2]["definitions"][0]), [16, 26, 11]);
        for mode in ["preview", "apply"] {
            let bad = send(&mut doc, mode, json!([blocked, change(stroke.clone())]));
            assert_eq!(bad["error"]["step"], 1);
            assert_eq!(bad["error"]["code"], "hidden");
            assert_eq!(bad["events"], json!([]));
            assert_eq!(doc.export_fm(), empty);
        }
        stroke["faces"].as_array_mut().unwrap().reverse();
        stroke["ends"].as_array_mut().unwrap().reverse();
    }
}
