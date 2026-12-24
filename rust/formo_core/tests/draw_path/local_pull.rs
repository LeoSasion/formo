// SPDX-License-Identifier: GPL-3.0-or-later
//! A pull depends on the selected rings and the actual sweep. Additional
//! disjoint regions must not change its result or be consumed by it.
use super::*;

#[path = "local_pull/partition.rs"]
mod partition;

fn sheet(tilted: bool) -> Value {
    let z = if tilted { 1500 } else { 0 };
    json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,0],[4000,0,0],[4000,3000,z],[0,3000,z]],
        "faces":[[[0,1,2,3]]]
    }})
}

fn triangle(tilted: bool, x: i32) -> Value {
    let z = if tilted { 250 } else { 0 };
    change(json!({"kind":"inset_loop","face":0,"points":
        [[x-500,500,z],[x+500,500,z],[x,1500,3*z]]}))
}

fn pull(face: usize, distance: f64) -> Value {
    change(json!({"kind":"pull_face","face":face,"distance":distance}))
}

fn check_sequence(steps: Value, counts: [usize; 3]) -> Value {
    let mut doc = Document::default();
    let empty = doc.export_fm();
    let preview = ok(&mut doc, "preview", steps.clone());
    assert_eq!(doc.export_fm(), empty);
    let out = ok(&mut doc, "apply", steps);
    assert_eq!(out["events"].as_array().unwrap().len(), 1);
    let last = |reply: &Value| {
        reply["results"].as_array().unwrap().last().unwrap()["definitions"][0].clone()
    };
    let graph = last(&out);
    assert_eq!(last(&preview), graph);
    assert_eq!(
        ["points", "edges", "faces"].map(|k| graph[k].as_array().unwrap().len()),
        counts
    );
    let saved = doc.export_fm();
    assert_eq!(saved, Document::from_fm(&saved).unwrap().export_fm());
    ok(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), empty);
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), saved);
    graph
}

#[test]
fn pull_either_of_two_disjoint_panels_then_the_other_above_and_below_a_sheet() {
    let read = read(&json!({"ref":"line"}));
    for slope in [false, true] {
        for (first, next) in [(1, 2), (2, 1)] {
            let graph = check_sequence(
                json!([
                    sheet(slope),
                    triangle(slope, 1000),
                    triangle(slope, 3000),
                    pull(first, 600.),
                    pull(next, -350.),
                    read
                ]),
                [16, 22, 9],
            );
            assert_eq!(graph["faces"][0].as_array().unwrap().len(), 3);
            let signed = |i: usize| {
                let id = graph["faces"][i][0][0].as_u64().unwrap() as usize;
                let p = &graph["points"][id];
                let y = p[1].as_f64().unwrap();
                let z = p[2].as_f64().unwrap();
                if slope {
                    (z - y * 0.5) / 1.25_f64.sqrt()
                } else {
                    z
                }
            };
            assert!((signed(first) - 0.6).abs() < 1e-6);
            assert!((signed(next) + 0.35).abs() < 1e-6);
        }
    }
}

fn blocked(steps: Value) {
    let mut doc = Document::default();
    let initial = doc.export_fm();
    for action in ["preview", "apply"] {
        let out = send(&mut doc, action, steps.clone());
        assert_eq!(out["error"]["code"], "pull_contact", "{out}");
        assert_eq!(out["events"], json!([]));
        assert_eq!(doc.export_fm(), initial);
    }
}

#[test]
fn whole_band_can_rise_between_multiple_ground_panels() {
    let graph = check_sequence(
        json!([
            sheet(false),
            triangle(false, 1000),
            triangle(false, 3000),
            pull(0, 300.),
            read(&json!({"ref":"line"}))
        ]),
        [20, 30, 14],
    );
    for face in [1, 2] {
        let rim = graph["faces"][face][0].as_array().unwrap();
        assert!(rim
            .iter()
            .all(|v| graph["points"][v.as_u64().unwrap() as usize][2] == 0.));
        for vertex in rim {
            assert_eq!(
                graph["edges"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|edge| edge.as_array().unwrap().contains(vertex))
                    .count(),
                3
            );
        }
    }
}

fn add_wire(mut source: Value, a: [i32; 3], b: [i32; 3]) -> Value {
    let m = &mut source["mesh"];
    let points = m["points"].as_array_mut().unwrap();
    let start = points.len();
    points.extend([json!(a), json!(b)]);
    m["edges"] = json!([[start, start + 1]]);
    m["hidden"] = json!([0]);
    source
}

#[test]
fn continue_a_free_prism_in_place_with_reordered_loops_and_an_unrelated_wire() {
    let mut seed = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,0],[2000,0,0],[0,1000,0],[0,0,500],[2000,0,500],[0,1000,500]],
        "faces":[[[1,4,3,0]],[[4,5,3]],[[5,2,0,3]],[[2,1,0]],[[4,1,2,5]]]
    },"attributes":{"faces":[{"face":1,"material":"Front","back_material":"Back"}]}});
    let a = json!({"op":"define_material","name":"Front","rgb":[26,79,147]});
    let b = json!({"op":"define_material","name":"Back","rgb":[175,150,90]});
    let mut query = read(&json!({"ref":"line"}));
    query["with_attributes"] = json!(true);
    for _ in 0..2 {
        let source = add_wire(seed.clone(), [5000, 0, 750], [5100, 0, 750]);
        let steps = json!([a, b, source, query, pull(1, 500.), pull(1, -200.), query]);
        let reply = ok(&mut Document::default(), "apply", steps);
        let before = &reply["results"][3];
        let after = &reply["results"][6];
        assert_eq!(before["attributes"], after["attributes"]);
        let old = &before["definitions"][0];
        let new = &after["definitions"][0];
        for k in ["edges", "faces", "hidden"] {
            assert_eq!(old[k], new[k]);
        }
        for (i, point) in old["points"].as_array().unwrap().iter().enumerate() {
            let mut expected = point.clone();
            if point[2] == 0.5 {
                expected[2] = json!(f64::from(0.8_f32));
            }
            assert_eq!(new["points"][i], expected);
        }
        let obstacle = add_wire(seed.clone(), [500, 100, 750], [600, 100, 750]);
        blocked(json!([a, b, obstacle, pull(1, 500.)]));
        for face in seed["mesh"]["faces"].as_array_mut().unwrap() {
            face[0].as_array_mut().unwrap().rotate_left(1);
        }
    }
}

#[test]
fn reject_loose_segments_inside_the_sweep_and_contact_at_either_end() {
    for z in [0, 250, 500] {
        blocked(json!([
            add_wire(sheet(false), [950, 900, z], [1050, 900, z]),
            triangle(false, 1000),
            pull(1, 500.)
        ]));
    }
    blocked(json!([
        add_wire(sheet(false), [100, 950, 150], [3900, 950, 150]),
        triangle(false, 1000),
        pull(1, 500.)
    ]));
    // The projected wire is in the triangle's box but outside its footprint.
    let graph = check_sequence(
        json!([
            add_wire(sheet(false), [510, 1380, 200], [620, 1390, 200]),
            triangle(false, 1000),
            pull(1, 500.),
            read(&json!({"ref":"line"}))
        ]),
        [12, 14, 5],
    );
    assert_eq!(graph["hidden"], json!([0]));
}

#[test]
fn a_whole_foreign_sheet_can_cross_the_sweep_with_every_edge_outside() {
    let mut base = sheet(false);
    let m = &mut base["mesh"];
    m["points"].as_array_mut().unwrap().extend([
        json!([-1000, -1000, 170]),
        json!([5000, -1000, 160]),
        json!([5000, 4000, 160]),
        json!([-1000, 4000, 170]),
    ]);
    m["faces"]
        .as_array_mut()
        .unwrap()
        .push(json!([[4, 5, 6, 7]]));
    blocked(json!([base, triangle(false, 1000), pull(2, 500.)]));
    let mesh = &mut base["mesh"];
    mesh["points"].as_array_mut().unwrap().extend([
        json!([200, 200, 168]),
        json!([200, 1900, 168]),
        json!([2000, 1900, 165]),
        json!([2000, 200, 165]),
    ]);
    mesh["faces"][1]
        .as_array_mut()
        .unwrap()
        .push(json!([8, 9, 10, 11]));
    check_sequence(
        json!([
            base,
            triangle(false, 1000),
            pull(2, 500.),
            read(&json!({"ref":"line"}))
        ]),
        [18, 21, 6],
    );
}

#[test]
fn match_a_late_host_despite_reordered_edges_or_arbitrary_start_corners() {
    let mut doc = Document::default();
    let t = json!({"ref":"line"});
    // The host follows the two panels and its holes start at other vertices.
    // An independent non-manifold junction is present elsewhere.
    let create = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,0],[4000,0,0],[4000,3000,0],[0,3000,0],
            [500,500,0],[1500,500,0],[1000,1500,0],
            [2500,500,0],[3500,500,0],[3000,1500,0],
            [6000,0,0],[7000,0,0],[6700,250,0],[6600,-300,0],[6400,0,400]],
        "edges":[[4,6],[10,11],[9,7],[8,7],[3,2]],
        "faces":[[[9,7,8]],[[5,6,4]],[[0,1,2,3],[8,7,9],[4,6,5]],
            [[10,11,12]],[[11,10,13]],[[10,11,14]]]}});
    let answer = ok(
        &mut doc,
        "apply",
        json!([create, read(&t), pull(1, -200.), pull(0, 700.), read(&t)]),
    );
    let before = &answer["results"][1]["definitions"][0];
    let after = &answer["results"][4]["definitions"][0];
    assert_eq!(
        &after["faces"].as_array().unwrap()[2..6],
        &before["faces"].as_array().unwrap()[2..6]
    );
    for k in ["points", "edges"] {
        let items = before[k].as_array().unwrap();
        assert_eq!(&after[k].as_array().unwrap()[..items.len()], items);
    }
    assert_eq!(after["faces"].as_array().unwrap().len(), 12);
}

#[test]
fn a_partial_or_triple_seam_cannot_be_taken_over() {
    let mut doc = Document::default();
    let initial = doc.export_fm();
    let mut mesh = sheet(false);
    mesh["mesh"]["points"].as_array_mut().unwrap().extend([
        json!([500, 500, 0]),
        json!([1500, 500, 0]),
        json!([1000, 1500, 0]),
        json!([1000, 500, 500]),
    ]);
    mesh["mesh"]["faces"] = json!([[[0, 1, 2, 3], [6, 5, 4]], [[4, 5, 6]], [[4, 5, 7]]]);
    for i in 0..=2 {
        let denied = send(&mut doc, "apply", json!([mesh, pull(i, 200.)]));
        assert_eq!(denied["error"]["code"], "pull_scope", "{denied}");
        assert_eq!(doc.export_fm(), initial);
    }
}

#[test]
fn holes_and_concave_notches_are_empty_for_a_whole_pull() {
    let mut seed = sheet(false);
    seed["mesh"]["points"].as_array_mut().unwrap().extend([
        json!([900, 600, 0]),
        json!([900, 1300, 0]),
        json!([1800, 1300, 0]),
        json!([1800, 600, 0]),
    ]);
    seed["mesh"]["faces"] = json!([[[0, 1, 2, 3], [4, 5, 6, 7]]]);
    let draw = change(json!({"kind":"inset_loop","face":0,"points":[
        [250,250,0],[3500,250,0],[3500,1500,0],[2000,1500,0],[2000,2600,0],[250,2600,0]]}));
    for (x, y) in [(1000, 950), (2600, 1750)] {
        let input = add_wire(seed.clone(), [x, y, -300], [x + 200, y, -300]);
        let graph = check_sequence(
            json!([input, draw, pull(1, -600.), read(&json!({"ref":"line"}))]),
            [26, 35, 12],
        );
        assert_eq!(graph["faces"][1].as_array().unwrap().len(), 2);
    }
    blocked(json!([
        add_wire(seed, [400, 1000, -300], [550, 1100, -300]),
        draw,
        pull(1, -600.)
    ]));
}

#[test]
fn near_a_tilted_sweep_keep_unrelated_edges_and_reject_only_potential_contacts() {
    let distant = add_wire(sheet(true), [600, 1100, 300], [1700, 1100, 300]);
    // Overlapping world AABBs on a slope are insufficient. A wire below
    // the support is independent of a lift along the positive normal.
    check_sequence(
        json!([
            distant,
            triangle(true, 1000),
            pull(1, 500.),
            read(&json!({"ref":"line"}))
        ]),
        [12, 14, 5],
    );
    let hit = add_wire(sheet(true), [920, 800, 650], [1080, 800, 650]);
    blocked(json!([hit, triangle(true, 1000), pull(1, 500.)]));
}

#[test]
fn per_coordinate_rounding_cannot_turn_a_narrow_panel_inside_out() {
    for (a, b, c, travel) in [
        (
            [0., 0., 0.],
            [2., 2., 2.],
            [1. + 1. / 32768., 1. + 1. / 65536., 1. + 1. / 32768.],
            1100.,
        ),
        (
            [510., 0., -510.],
            [511., 1., -509.],
            [510.5 + 1. / 32768., 0.5 + 1. / 65536., -509.5 + 1. / 32768.],
            4.,
        ),
    ] {
        let mm = |p: [f64; 3]| p.map(|x| x * 1000.);
        let base = json!({"op":"build_mesh","as":"line","mesh":{
            "points":[mm(a),mm(b),mm(c)],"faces":[[[0,1,2]]]
        }});
        let mut doc = Document::default();
        ok(&mut doc, "preview", json!([base]));
        let empty = doc.export_fm();
        for action in ["preview", "apply"] {
            let out = send(
                &mut doc,
                action,
                json!([base, pull(0, travel * 1000. * 2_f64.sqrt())]),
            );
            assert_eq!(out["error"]["code"], "precision", "{out}");
            assert_eq!(out["events"], json!([]));
            assert_eq!(doc.export_fm(), empty);
        }
    }
}

#[test]
fn a_valid_dominant_projection_may_cross_itself_in_the_actual_pull_direction() {
    for (x, z) in [(0.02, -0.065), (0.01, -0.04)] {
        let base = json!({"op":"build_mesh","as":"line","mesh":{
            "points":[[0,0,0],[4000,0,3000],[4000,1000,3000],[x,2000,z],
                [4000,3000,3000],[4000,4000,3000],[0,4000,0]],
            "faces":[[[0,1,2,3,4,5,6]]]
        }});
        let mut doc = Document::default();
        ok(&mut doc, "preview", json!([base]));
        let empty = doc.export_fm();
        for action in ["preview", "apply"] {
            for distance in [-500., 500.] {
                let out = send(&mut doc, action, json!([base, pull(0, distance)]));
                assert_eq!(out["error"]["code"], "precision", "{out}");
                assert_eq!(out["events"], json!([]));
                assert_eq!(doc.export_fm(), empty);
            }
        }
    }
}

#[test]
fn a_shared_seam_must_not_hide_a_folded_neighbor_inside_the_pull() {
    let mut doc = Document::default();
    let mut base = json!({"op":"build_mesh","as":"line","mesh":{"points":[[-2000,-2000,-1500],
        [6000,-2000,4500],[6000,6000,4500],[-2000,6000,-1500],[-2000,3000,-1500],
        [-0.01,2000,0.04],[-2000,1000,-1500],[0,0,0],[4000,0,3000],[4000,4000,3000],[0,4000,0]],
        "faces":[[[0,1,2,3,4,5,6],[10,9,8,7]],[[7,8,9,10]]] }});
    ok(&mut doc, "preview", json!([base]));
    let before = doc.export_fm();
    for action in ["preview", "apply"] {
        let denied = send(&mut doc, action, json!([base, pull(1, 500.)]));
        assert_eq!(denied["error"]["code"], "precision", "{denied}");
        assert_eq!(denied["events"], json!([]));
        assert_eq!(doc.export_fm(), before);
    }
    base["mesh"]["points"][5] = json!([-5, 2000, -3.75]);
    ok(&mut doc, "apply", json!([base, pull(1, 500.)]));
}
