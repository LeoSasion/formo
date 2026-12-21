// SPDX-License-Identifier: GPL-3.0-or-later
//! A picked rim belongs to two intact loops. Both endpoints must slide
//! along their own neighboring segments, whichever side was picked.
use super::*;

fn pair_of_holes(tilt: bool) -> Vec<Value> {
    let mut ops = steps(tilt);
    let t = thickness(tilt);
    ops.extend([lift(6, -t), hole(1, tilt, &CONCAVE), lift(9, -t)]);
    ops
}

fn coordinates(mesh: &Value, vertex: &Value) -> [f64; 3] {
    let p = &mesh["points"][vertex.as_u64().unwrap() as usize];
    std::array::from_fn(|i| p[i].as_f64().unwrap())
}

fn locate(mesh: &Value, a: [f64; 3], b: [f64; 3]) -> usize {
    let at = |i: &Value, p: [f64; 3]| {
        coordinates(mesh, i)
            .iter()
            .zip(p)
            .all(|(x, y)| (x - y).abs() < 1e-6)
    };
    mesh["edges"]
        .as_array()
        .unwrap()
        .iter()
        .position(|edge| {
            (at(&edge[0], a) && at(&edge[1], b)) || (at(&edge[0], b) && at(&edge[1], a))
        })
        .unwrap_or_else(|| panic!("missing edge {a:?} to {b:?}"))
}

fn slide(edge: usize, distance: f64) -> Value {
    change(json!({"kind":"move_opening_edge","edge":edge,"distance":distance}))
}

fn skin(tilt: bool, rear: bool, x: f64, y: f64) -> [f64; 3] {
    [
        x,
        y - if tilt && !rear { 0.1 } else { 0. },
        if rear { 0. } else { 0.2 } + if tilt { y / 2. } else { 0. },
    ]
}

fn snapshot(ops: &[Value]) -> Value {
    let mut doc = Document::default();
    let mut recipe = ops.to_vec();
    recipe.push(read(&json!({"ref":"line"})));
    let r = ok(&mut doc, "preview", json!(recipe));
    r["results"][ops.len()]["definitions"][0].clone()
}

#[test]
fn move_an_inclined_triangle_and_a_concave_corner_from_either_skin() {
    for slope in [false, true] {
        let mut ops = pair_of_holes(slope);
        if slope {
            ops[2]["edit"]["points"].as_array_mut().unwrap().reverse();
        }
        let before = snapshot(&ops);
        let factor = if slope { 1.25f64.sqrt() } else { 1. };
        let mut other = None;
        for rear in [false, true] {
            let mut doc = Document::default();
            let original = doc.export_fm();
            let on = |x, y| skin(slope, rear, x, y);
            let triangle = locate(&before, on(0.5, 0.5), on(1.8, 0.5));
            let l = locate(&before, on(3.1, 1.4), on(3.1, 2.7));
            let target = json!({"ref":"line"});
            let mut recipe = ops.clone();
            recipe.extend([
                slide(triangle, 170. * factor),
                slide(l, 220.),
                read(&target),
                json!({"op":"inspect","target":target}),
                probe(&[[1000, 380], [3250, 2000], [3600, 2200]]),
            ]);
            let preview = ok(&mut doc, "preview", json!(recipe));
            assert_eq!(doc.export_fm(), original);
            let reply = ok(&mut doc, "apply", json!(recipe));
            assert_eq!(reply["events"].as_array().unwrap().len(), 1);
            let r = &reply["results"];
            let result = &r[8]["definitions"][0];
            assert_eq!(result, &preview["results"][8]["definitions"][0]);
            assert_eq!(result["edges"], before["edges"]);
            assert_eq!(result["faces"], before["faces"]);
            for back in [true, false] {
                let pos = |x, y| skin(slope, back, x, y);
                assert_eq!(
                    locate(result, pos(0.45, 0.33), pos(1.88, 0.33)),
                    locate(&before, pos(0.5, 0.5), pos(1.8, 0.5))
                );
                assert_eq!(
                    locate(result, pos(3.32, 1.4), pos(3.32, 2.7)),
                    locate(&before, pos(3.1, 1.4), pos(3.1, 2.7))
                );
            }
            let t = &r[9]["topology"];
            assert_eq!(t["watertight"], true);
            assert_eq!(t["consistent_winding"], true);
            let volume =
                (20. - 1.105 * 1.21 - 2.93 - 0.22 * 1.30) * factor * thickness(slope) / 1000.;
            assert!((t["volume_m3"].as_f64().unwrap() - volume).abs() < 1e-5);
            for (j, n) in [0, 0, 2].into_iter().enumerate() {
                assert_eq!(r[10]["items"][j]["total"], n);
            }
            assert_eq!(other.get_or_insert_with(|| result.clone()), result);
            let saved = doc.export_fm();
            assert_eq!(Document::from_fm(&saved).unwrap().export_fm(), saved);
            ok(&mut doc, "undo", json!([]));
            assert_eq!(doc.export_fm(), original);
            ok(&mut doc, "redo", json!([]));
            assert_eq!(doc.export_fm(), saved);
        }
    }
}

#[test]
fn opposite_picks_on_a_deep_rounded_plate_use_the_same_frame() {
    let mut ops = steps(false);
    ops.push(lift(6, -200.));
    let source = snapshot(&ops);
    let mut built = authored(&source);
    for point in built["mesh"]["points"].as_array_mut().unwrap() {
        if point[2].as_f64().unwrap() > 100. {
            point[2] = if point[0].as_f64().unwrap() > 4900. {
                json!(10000.04)
            } else {
                json!(10000.)
            };
        }
    }
    let mut expected = None;
    for z in [0., 0.2] {
        let edge = locate(&source, [0.5, 0.5, z], [1.8, 0.5, z]);
        let after = snapshot(&[built.clone(), slide(edge, 100.)]);
        assert_eq!(expected.get_or_insert_with(|| after.clone()), &after);
    }
}

#[test]
fn support_and_stored_aperture_can_have_slightly_different_normals() {
    let plate = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,32000],[5000,0,32000],[5000,4000,34000],[0,4000,34000],
                    [0,0,37000],[5000,0,37000],[5000,4000,39000],[0,4000,39000]],
        "faces":[[[3,2,1,0]],[[4,5,6,7]],[[0,1,5,4]],[[1,2,6,5]],[[2,3,7,6]],[[3,0,4,7]]]
    }});
    let inset = change(json!({"kind":"inset_loop","face":1,"points":[
        [500,1750,37875],[1800,1750,37875],[1000,1840,37920]
    ]}));
    let mut ops = vec![plate, inset, lift(6, -5000. / 1.25_f64.sqrt())];
    let mesh = snapshot(&ops);
    let edge = locate(&mesh, [0.5, 1.75, 37.875], [1.8, 1.75, 37.875]);
    ops.push(slide(edge, 20.));
    let after = snapshot(&ops);
    assert_eq!(after["edges"], mesh["edges"]);
    assert_ne!(after["points"], mesh["points"]);
}

fn authored(mesh: &Value) -> Value {
    let points = mesh["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|point| {
            point
                .as_array()
                .unwrap()
                .iter()
                .map(|n| n.as_f64().unwrap() * 1000.)
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    json!({"op":"build_mesh","as":"line","mesh":{"points":points,"edges":mesh["edges"],"faces":mesh["faces"]}})
}

#[test]
fn do_not_amplify_rounding_on_a_short_rear_support() {
    let mut ops = steps(false);
    ops[2] = hole(
        1,
        false,
        &[[1000, 2000], [2000, 2000], [2000, 2001], [1000, 2001]],
    );
    ops.push(lift(6, -200.));
    let source = snapshot(&ops);
    let mut built = authored(&source);
    let mut count = 0;
    for point in built["mesh"]["points"].as_array_mut().unwrap() {
        if (point[1].as_f64().unwrap() - 2000.).abs() < 0.01 && point[2].as_f64().unwrap() > 100. {
            point[0] = json!(point[0].as_f64().unwrap() + 0.04);
            count += 1;
        }
    }
    assert_eq!(count, 2);
    for _ in 0..2 {
        built["mesh"]["faces"].as_array_mut().unwrap().swap(0, 1);
        for z in [0., 0.2] {
            let edge = locate(&source, [1., 2., z], [2., 2., z]);
            let mut doc = Document::default();
            let before = doc.export_fm();
            let recipe = json!([built, slide(edge, 1000.)]);
            let failed = send(&mut doc, "apply", recipe);
            assert_eq!(
                failed["ok"], false,
                "moved 40 mm off the neighboring line on {z}"
            );
            assert_eq!(failed["error"]["step"], 1, "{}", failed["error"]);
            assert_eq!(failed["events"], json!([]));
            assert_eq!(doc.export_fm(), before);
        }
    }
}

#[test]
fn reject_only_a_wire_in_the_slide_and_never_drag_a_shared_tip() {
    let mut ops = steps(false);
    ops.push(lift(6, -200.));
    let graph = snapshot(&ops);
    let edge = locate(&graph, [0.5, 0.5, 0.2], [1.8, 0.5, 0.2]);
    for (connected, x, ok_move) in [
        (false, 1050, false),
        (false, 800, true),
        (true, 500, false),
        (false, 2020, true),
        (false, 451, true),
    ] {
        let mut base = authored(&graph);
        let mesh = &mut base["mesh"];
        let end = mesh["points"].as_array().unwrap().len();
        let y = if x == 800 { 900 } else { 470 };
        let start = if connected {
            graph["edges"][edge][0].as_u64().unwrap() as usize
        } else {
            end + 1
        };
        mesh["points"]
            .as_array_mut()
            .unwrap()
            .push(json!([x, y, 100]));
        if !connected {
            mesh["points"]
                .as_array_mut()
                .unwrap()
                .push(json!([x, y - 15, 100]));
        }
        mesh["hidden"] = json!([mesh["edges"].as_array().unwrap().len()]);
        mesh["edges"]
            .as_array_mut()
            .unwrap()
            .push(json!([start, end]));
        let mut doc = Document::default();
        let before = doc.export_fm();
        let reply = send(&mut doc, "apply", json!([base, slide(edge, 100.)]));
        assert_eq!(
            reply["ok"], ok_move,
            "connected={connected} x={x} {}",
            reply["error"]
        );
        if !ok_move {
            assert_eq!(reply["error"]["step"], 1);
            assert_eq!(reply["events"], json!([]));
            assert_eq!(doc.export_fm(), before);
        }
    }
}

#[test]
fn reject_a_reversal_a_crossing_an_outer_exit_and_a_neighboring_hole() {
    let ops = pair_of_holes(false);
    let mesh = snapshot(&ops);
    let p = |x, y| skin(false, false, x, y);
    let tri = locate(&mesh, p(0.5, 0.5), p(1.8, 0.5));
    let left = locate(&mesh, p(2.2, 0.6), p(2.2, 2.7));
    let corner = locate(&mesh, p(3.1, 1.4), p(3.1, 2.7));
    for step in [
        slide(tri, -1700.),
        slide(tri, -2000.),
        slide(tri, 500.),
        slide(left, 650.),
        slide(corner, -900.),
        slide(corner, 1900.),
    ] {
        let mut doc = Document::default();
        let before = doc.export_fm();
        let mut batch = ops.clone();
        batch.push(step);
        for action in ["preview", "apply"] {
            let failed = send(&mut doc, action, json!(batch));
            assert_eq!(failed["ok"], false, "{batch:?}");
            assert_eq!(failed["events"], json!([]));
            assert_eq!(doc.export_fm(), before);
        }
    }
}

#[test]
fn scaling_keeps_both_rim_controls_or_rejects_the_batch() {
    let mut doc = Document::default();
    let empty = doc.export_fm();
    let mut ops = pair_of_holes(true);
    let graph = snapshot(&ops);
    let side = locate(
        &graph,
        skin(true, false, 0.5, 0.5),
        skin(true, false, 1.8, 0.5),
    );
    let scale = |f| json!({"op":"scale","target":{"ref":"line"},"factors":f,"anchor":[0,0,0]});
    ops.push(scale([1, 2, 1]));
    let failed = send(&mut doc, "apply", json!(ops));
    assert_eq!(
        failed["error"]["code"], "opening_controls",
        "{}",
        failed["error"]
    );
    assert_eq!(empty, doc.export_fm());
    *ops.last_mut().unwrap() = scale([2, 1, 1]);
    ops.push(slide(side, 100.));
    ok(&mut doc, "apply", json!(ops));
}
