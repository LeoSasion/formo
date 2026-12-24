// SPDX-License-Identifier: GPL-3.0-or-later
//! Real coplanar partitions share only part of a loop. Exercise the same
//! attachment rules on a diagonal, a T, corners and interior panels.
use super::*;

#[path = "partition/terrace.rs"]
mod terrace;

fn grid() -> Value {
    let points: Vec<_> = [0, 1000, 2000, 4000]
        .into_iter()
        .flat_map(|y| {
            [0, 1250, 2500, 5000]
                .into_iter()
                .map(move |x| [x, y, y / 2])
        })
        .collect();
    let faces: Vec<_> = (0..3)
        .flat_map(|r| {
            (0..3).map(move |c| {
                let i = r * 4 + c;
                [[i, i + 1, i + 5, i + 4]]
            })
        })
        .collect();
    json!({"op":"build_mesh","as":"line","mesh":{"points":points,"faces":faces}})
}

#[test]
fn lift_a_corner_edge_or_middle_patch_without_replacing_its_neighbors() {
    let read = read(&json!({"ref":"line"}));
    for i in 0..9 {
        for distance in [-300., 300.] {
            for keep in [false, true] {
                let mut lift = pull(i, distance);
                lift["edit"]["keep_base"] = json!(keep);
                let fixed = i != 4 || keep;
                let graph = check_sequence(
                    json!([grid(), lift, read]),
                    [20, 32, 13 + usize::from(fixed)],
                );
                let ends = graph["edges"].as_array().unwrap();
                let loops = graph["faces"].as_array().unwrap();
                let mut triples = 0;
                for edge in ends {
                    let count = loops
                        .iter()
                        .filter(|rings| {
                            let vs = rings[0].as_array().unwrap();
                            vs.contains(&edge[0]) && vs.contains(&edge[1])
                        })
                        .count();
                    if count == 3 {
                        triples += 1;
                    }
                    assert!((1..=3).contains(&count));
                }
                let adjacent = usize::from(i % 3 == 1) + usize::from(i / 3 == 1) + 2;
                assert_eq!(triples, if fixed { adjacent } else { 0 }, "face {i}");
                let panel = &loops[if fixed { 9 } else { i }][0];
                for id in panel.as_array().unwrap() {
                    let point = &graph["points"][id.as_u64().unwrap() as usize];
                    let height = (2. * point[2].as_f64().unwrap() - point[1].as_f64().unwrap())
                        / 5_f64.sqrt();
                    assert!((height - distance * 0.001).abs() < 0.00005);
                }
            }
        }
    }
}

#[test]
fn a_diagonal_can_bound_a_local_prism_on_either_side_of_a_sheet() {
    let seam = change(json!({"kind":"split_face","face":0,"vertices":[0,2]}));
    for face in 0..2 {
        for sign in [-1., 1.] {
            check_sequence(
                json!([
                    sheet(true),
                    seam,
                    pull(face, sign * 800.),
                    read(&json!({"ref":"line"}))
                ]),
                [7, 11, 6],
            );
        }
    }
}

#[test]
fn reopen_and_move_the_same_four_vertices_on_the_original_support() {
    for i in [0, 1, 4] {
        for distance in [-300., 300.] {
            for keep in [false, true] {
                let mut doc = Document::default();
                let mut lift = pull(i, distance);
                lift["edit"]["keep_base"] = json!(keep);
                let made = ok(
                    &mut doc,
                    "apply",
                    json!([grid(), lift, read(&json!({"ref":"line"}))]),
                );
                let before = doc.export_fm();
                let mut doc = Document::from_fm(&before).unwrap();
                let t = json!({"id":made["events"][0]["changes"]["created"][0]});
                let graph = &made["results"][2];
                let h = &graph["instances"][0]["handle"];
                let cap = if i != 4 || keep { 9 } else { i };
                let probe = json!({"op":"pull_target","target":t,"expected":h,"face":cap});
                let found = ok(&mut doc, "query", json!([probe]));
                let direction = if i != 4 && distance < 0. { -1. } else { 1. };
                assert!(found["results"][0]["stop"].is_null());
                assert!(found["results"][0]["axis"][2].as_f64().unwrap() * direction > 0.89);
                let edit = |d: f64| json!({"op":"edit_topology","expected":h,"target":t,"edit":{"kind":"pull_face","face":cap,"distance":d}});
                let denied = send(&mut doc, "apply", json!([edit(-distance * direction)]));
                assert_eq!(denied["error"]["code"], "pull_depth", "{denied}");
                assert_eq!(doc.export_fm(), before);
                let changed = ok(
                    &mut doc,
                    "apply",
                    json!([edit(-distance * direction / 3.), read(&t)]),
                );
                let current = &changed["results"][1]["definitions"][0];
                let old = &graph["definitions"][0];
                assert_eq!(current["edges"], old["edges"]);
                assert_eq!(current["faces"], old["faces"]);
                let at = current["faces"][cap][0].as_array().unwrap();
                for (j, v) in current["points"].as_array().unwrap().iter().enumerate() {
                    if at.contains(&json!(j)) {
                        let height =
                            (2. * v[2].as_f64().unwrap() - v[1].as_f64().unwrap()) / 5_f64.sqrt();
                        assert!((height - distance / 1500.).abs() < 0.00005);
                    } else {
                        assert_eq!(v, &old["points"][j]);
                    }
                }
                let after = doc.export_fm();
                ok(&mut doc, "undo", json!([]));
                assert_eq!(doc.export_fm(), before);
                ok(&mut doc, "redo", json!([]));
                assert_eq!(doc.export_fm(), after);
                assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
            }
        }
    }
}

#[test]
fn a_new_boundary_on_a_moved_patch_leaves_an_independent_island() {
    let height = 100. * 5_f64.sqrt();
    for (start, cap, x, y) in [(0, 9, 0, 0), (4, 4, 1250, 1000)] {
        let point = |a: i32, b: i32| [x + a, y + b - 100, (y + b) / 2 + 200];
        let points = [point(200, 200), point(950, 200), point(550, 800)];
        let cut = change(json!({"kind":"inset_loop","face":cap,"points":points}));
        for by in [height, -0.5 * height] {
            let island = if start == 0 { 14 } else { 13 };
            let mesh = check_sequence(
                json!([
                    grid(),
                    pull(start, height),
                    cut,
                    pull(cap, by),
                    pull(cap, -by / 2.),
                    read(&json!({"ref":"line"}))
                ]),
                [26, 41, island + 4],
            );
            let rings = mesh["faces"][cap].as_array().unwrap();
            assert_eq!(rings.len(), 2);
            let at = |i: &Value| &mesh["points"][i.as_u64().unwrap() as usize];
            for id in mesh["faces"][island][0].as_array().unwrap() {
                let v = at(id);
                assert!(points.iter().any(|q| (0..3)
                    .all(|j| (v[j].as_f64().unwrap() * 1000. - q[j] as f64).abs() < 0.0001)));
            }
            for ring in rings {
                for id in ring.as_array().unwrap() {
                    let v = at(id);
                    let h = (2. * v[2].as_f64().unwrap() - v[1].as_f64().unwrap()) / 5_f64.sqrt()
                        * 1000.;
                    // The authored vertices round once to FM coordinates,
                    // as does each new cap. Here one f32 ULP is up to 0.00024 mm.
                    assert!(
                        (h - height - by / 2.).abs() < 0.0005,
                        "at {v} {start} {h} expected {}",
                        height + by / 2.
                    );
                }
            }
            let mut doc = Document::default();
            let before = doc.export_fm();
            let bad = send(
                &mut doc,
                "apply",
                json!([
                    grid(),
                    pull(start, height),
                    cut,
                    pull(cap, by),
                    pull(cap, -by)
                ]),
            );
            assert_eq!(bad["error"]["code"], "pull_depth", "{bad}");
            assert_eq!(doc.export_fm(), before);
            assert_eq!(bad["events"], json!([]));
        }
    }
}

fn expect_rejection(steps: Value, code: &str) {
    let mut doc = Document::default();
    let before = doc.export_fm();
    for action in ["preview", "apply"] {
        let denied = send(&mut doc, action, steps.clone());
        assert_eq!(denied["error"]["code"], code, "{denied}");
        assert_eq!(denied["events"], json!([]));
        assert_eq!(doc.export_fm(), before);
    }
}

#[test]
fn overlapping_chords_disconnected_fans_and_folded_back_neighbors_are_not_seams() {
    // The neighboring triangle touches two corners. A segment between
    // those corners crosses the square without any proper crossing.
    for extra in [json!([[0, 2, 6]]), json!([[2, 7, 8]])] {
        let build = json!({"op":"build_mesh","as":"line","mesh":{
            "points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0],[2000,0,0],[2000,1000,0],[-500,1500,0],[1500,1500,0],[1000,1500,0]],
            "edges":[[6,8],[7,8]],"faces":[[[0,1,2,3]],[[2,1,4,5]],extra]
        }});
        expect_rejection(json!([build, pull(0, 200.)]), "pull_contact");
    }
    let fold = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0],[2000,0,0],[2000,1500,0],[500,1500,0],[500,500,0],[750,500,0],[750,1200,0],[1500,1200,0],[1500,1000,0]],
        "faces":[[[0,1,2,3]],[[2,1,4,5,6,7,8,9,10,11]]]
    }});
    expect_rejection(json!([fold, pull(0, 200.)]), "pull_contact");
}

#[test]
fn a_hidden_support_or_existing_wall_cannot_be_replaced() {
    let hide = |face: usize| {
        change(
            json!({"kind":"set_attributes","attributes":{"faces":[{"face":face,"hidden":true}]}}),
        )
    };
    expect_rejection(json!([grid(), hide(5), pull(4, 250.)]), "hidden");
    let block = json!({"op":"box","as":"line","size":[1500,2000,1000]});
    expect_rejection(json!([block, hide(2), pull(1, 250.)]), "hidden");
    let keep = change(json!({"kind":"pull_face","face":1,"distance":250,"keep_base":true}));
    expect_rejection(json!([block, keep]), "pull_scope");
    expect_rejection(
        json!([grid(), pull(4, 250.), hide(10), pull(4, 200.)]),
        "hidden",
    );
    // The shared side can be subdivided, but an existing hidden wall
    // cannot be consumed and a near-zero step cannot be created.
    expect_rejection(
        json!([grid(), pull(4, 250.), hide(10), pull(5, 200.)]),
        "hidden",
    );
    for by in [-200., 250.08] {
        expect_rejection(json!([grid(), pull(4, 250.), pull(5, by)]), "pull_depth");
    }
    let mut buried = grid();
    buried["mesh"]["edges"] = json!([[5, 6]]);
    buried["mesh"]["hidden"] = json!([0]);
    expect_rejection(json!([buried, pull(4, 250.)]), "pull_scope");
}

#[test]
fn a_disconnected_vertex_or_wire_in_front_is_an_obstruction() {
    for at in [[[5, 6], [16, 17]], [[5, 6], [16, 6]]] {
        let mut seed = grid();
        seed["mesh"]["edges"] = json!(at);
        let pts = seed["mesh"]["points"].as_array_mut().unwrap();
        pts.push(json!([1850, 1450, 850]));
        if at[1][1] == 17 {
            pts.push(json!([1900, 1450, 850]));
        }
        expect_rejection(json!([seed, pull(4, 250.)]), "pull_contact");
    }
}

#[test]
fn a_moving_cap_must_leave_hidden_and_soft_edges_alone() {
    let mut mesh = check_sequence(
        json!([grid(), pull(4, 250.), read(&json!({"ref":"line"}))]),
        [20, 32, 13],
    );
    for p in mesh["points"].as_array_mut().unwrap() {
        for v in p.as_array_mut().unwrap() {
            *v = json!(v.as_f64().unwrap() * 1000.);
        }
    }
    let top = mesh["faces"][4][0].as_array().unwrap();
    let edges = mesh["edges"].as_array().unwrap();
    for n in 1..=2 {
        let edge = edges
            .iter()
            .position(|e| {
                e.as_array()
                    .unwrap()
                    .iter()
                    .filter(|p| top.contains(p))
                    .count()
                    == n
            })
            .unwrap();
        for mark in ["hidden", "soft"] {
            let mut marked = mesh.clone();
            marked[mark] = json!([edge]);
            let build = json!({"op":"build_mesh","as":"line","mesh":marked});
            expect_rejection(
                json!([build, pull(4, 100.)]),
                if mark == "hidden" {
                    "hidden"
                } else {
                    "pull_scope"
                },
            );
        }
    }
    let mut untouched = mesh;
    untouched["hidden"] = json!([0]);
    check_sequence(
        json!([{"op":"build_mesh","as":"line","mesh":untouched},
                          pull(4,100.),read(&json!({"ref":"line"}))]),
        [20, 32, 13],
    );
}

fn divided_cap() -> Vec<Value> {
    let mut sheet = grid();
    sheet["attributes"] =
        json!({"faces":[{"face":4,"material":"A","back_material":"B","layer":"fixed"}]});
    vec![
        json!({"op":"define_layer","name":"fixed"}),
        json!({"op":"define_material","name":"A","rgb":[160,180,200]}),
        json!({"op":"define_material","name":"B","rgb":[50,40,30]}),
        sheet,
        pull(4, 100. * 5_f64.sqrt()),
        change(
            json!({"kind":"inset_loop","face":4,"points":[[1450,1100,800],[2200,1100,800],[1800,1700,1100]]}),
        ),
    ]
}

#[test]
fn keeping_an_inner_base_cannot_silently_destroy_the_enclosing_pull() {
    let mut ops = divided_cap();
    let mut keep = pull(13, 50.);
    keep["edit"]["keep_base"] = json!(true);
    ops.push(keep);
    expect_rejection(json!(ops), "opening_controls");
    let mut valid = divided_cap();
    valid.extend([
        pull(13, 50.),
        pull(4, 25.),
        pull(13, -10.),
        read(&json!({"ref":"line"})),
    ]);
    check_sequence(json!(valid), [26, 41, 17]);
}

#[test]
fn inner_and_outer_walls_of_the_same_displaced_partition_share_the_paint_rule() {
    let mut ops = divided_cap();
    let mut read_attrs = read(&json!({"ref":"line"}));
    read_attrs["with_attributes"] = json!(true);
    ops.extend([pull(4, 50.), read_attrs]);
    let mut doc = Document::default();
    let result = ok(&mut doc, "apply", json!(ops));
    let table = &result["results"][ops.len() - 1]["attributes"][0];
    let paint = |i: usize| {
        table["faces"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["face"] == i)
            .unwrap()
    };
    for id in [4, 13] {
        assert_eq!(
            paint(id),
            &json!({"face":id,"material":"A","back_material":"B","layer":"fixed"})
        );
    }
    for id in (9..13).chain(14..17) {
        assert_eq!(paint(id), &json!({"face":id,"material":"A"}));
    }
}

#[test]
fn scaling_keeps_every_previous_cap_adjustable_or_rejects_the_batch() {
    let mut doc = Document::default();
    let empty = doc.export_fm();
    let mut lift = pull(4, 223.6068);
    lift["edit"]["keep_base"] = json!(false);
    let run = |f| json!([grid(),lift,{"op":"scale","target":{"ref":"line"},"factors":f,"anchor":[0,0,0]}]);
    let failed = send(&mut doc, "apply", run([1, 2, 1]));
    assert_eq!(
        failed["error"]["code"], "opening_controls",
        "{}",
        failed["error"]
    );
    assert_eq!(empty, doc.export_fm());
    let mut steps = run([2, 1, 1]);
    steps.as_array_mut().unwrap().push(pull(4, 111.8034));
    ok(&mut doc, "apply", steps);
}
