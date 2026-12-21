// SPDX-License-Identifier: GPL-3.0-or-later
//! Local punches through an existing connected surface. No wall presets,
//! fixed face counts, axis assumptions or projection-only targets.
use super::*;

#[path = "punch/extension.rs"]
mod extension;
#[path = "punch/slide.rs"]
mod slide;

fn plate(tilt: bool) -> Value {
    let z = if tilt { 2000 } else { 0 };
    json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,0],[5000,0,0],[5000,4000,z],[0,4000,z]],
        "faces":[[[0,1,2,3]]]
    }})
}

fn lift(face: usize, distance: f64) -> Value {
    change(json!({"kind":"pull_face","face":face,"distance":distance}))
}

fn probe(points: &[[i32; 2]]) -> Value {
    let rays = points
        .iter()
        .map(|[x, y]| json!({"origin":[x,y,6000],"direction":[0,0,-1],"max_distance":9000}))
        .collect::<Vec<_>>();
    json!({"op":"trace_rays","targets":[{"ref":"line"}],"rays":rays,"limit":8})
}

fn hole(face: usize, slope: bool, outline: &[[i32; 2]]) -> Value {
    // Height 100*sqrt(5) gives (0,-100,+200) in the sloped case.
    let points = outline
        .iter()
        .map(|&[x, y]| {
            [
                x,
                y - if slope { 100 } else { 0 },
                200 + if slope { y / 2 } else { 0 },
            ]
        })
        .collect::<Vec<_>>();
    change(json!({"kind":"inset_loop","face":face,"points":points}))
}

const TRIANGLE: [[i32; 2]; 3] = [[500, 500], [1800, 500], [1000, 2200]];
const CONCAVE: [[i32; 2]; 6] = [
    [2200, 600],
    [4400, 600],
    [4400, 1400],
    [3100, 1400],
    [3100, 2700],
    [2200, 2700],
];

fn thickness(tilted: bool) -> f64 {
    if tilted {
        100. * 5_f64.sqrt()
    } else {
        200.
    }
}

fn steps(slope: bool) -> Vec<Value> {
    let t = thickness(slope);
    vec![plate(slope), lift(0, t), hole(1, slope, &TRIANGLE)]
}

#[test]
fn successive_triangle_and_concave_through_cuts_with_both_windings_and_an_incline() {
    for tilt in [false, true] {
        for reverse in [false, true] {
            let mut doc = Document::default();
            let before = doc.export_fm();
            let t = thickness(tilt);
            let mut ops = steps(tilt);
            if reverse {
                ops[2]["edit"]["points"].as_array_mut().unwrap().reverse();
            }
            let target = json!({"ref":"line"});
            let inspect = json!({"op":"inspect","target":target});
            ops.extend([
                lift(6, -t),
                inspect.clone(),
                hole(1, tilt, &CONCAVE),
                lift(9, -t),
                inspect,
                read(&target),
                probe(&[
                    [1000, 900],
                    [2500, 1800],
                    [3900, 1100],
                    [4000, 2200],
                    [2900, 3500],
                ]),
            ]);
            ok(&mut doc, "preview", json!(ops));
            assert_eq!(doc.export_fm(), before);
            let output = ok(&mut doc, "apply", json!(ops));
            let rows = &output["results"];
            assert_eq!(output["events"].as_array().unwrap().len(), 1);
            let removed_a = 1.30 * 1.70 / 2.;
            let removed_b = 2.20 * 0.80 + 0.90 * 1.30;
            let scale = (if tilt { 1.25_f64.sqrt() } else { 1. }) * t / 1000.;
            for (idx, area) in [(4, 20. - removed_a), (7, 20. - removed_a - removed_b)] {
                let report = &rows[idx]["topology"];
                assert_eq!(report["watertight"], true, "{report}");
                assert_eq!(report["consistent_winding"], true, "{report}");
                assert!(
                    (report["volume_m3"].as_f64().unwrap() - scale * area).abs() < 1e-5,
                    "{report}"
                );
            }
            let mesh = &rows[8]["definitions"][0];
            assert_eq!(mesh["faces"].as_array().unwrap().len(), 15);
            for f in [0, 1] {
                assert_eq!(mesh["faces"][f].as_array().unwrap().len(), 3);
            }
            for (n, expected) in [0, 0, 0, 2, 2].into_iter().enumerate() {
                assert_eq!(rows[9]["items"][n]["total"], expected, "{n}");
            }
            let after = doc.export_fm();
            assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
            ok(&mut doc, "undo", json!([]));
            assert_eq!(before, doc.export_fm());
            ok(&mut doc, "redo", json!([]));
            assert_eq!(after, doc.export_fm());
        }
    }
}

fn stop(face: usize) -> Value {
    json!({"op":"pull_target","target":{"ref":"line"},"face":face})
}

#[test]
fn target_is_read_only_even_in_a_batch_and_has_no_stale_depth_after_history() {
    let mut doc = Document::default();
    let mut build = steps(true);
    build.extend([stop(6), stop(1)]);
    let reply = ok(&mut doc, "apply", json!(build));
    let target = &reply["results"][3];
    let h = &target["handle"];
    let gap = target["stop"]["depth_m"].as_f64().unwrap();
    assert!((gap * 1000. - thickness(true)).abs() < 0.00005);
    assert_eq!(target["stop"]["opposite"], 0);
    assert_eq!(target["stop"]["through_only"], false);
    assert_eq!(target["face"], 6);
    assert!(reply["results"][4]["stop"].is_null());
    let target = json!({"id":h["path"][0]});
    let req = json!({"op":"pull_target","target":target,"face":6,"expected":h});
    let bytes = doc.export_fm();
    let depth = ok(&mut doc, "query", json!([req]));
    assert_eq!(depth["events"], json!([]));
    assert_eq!(depth["results"][0], reply["results"][3]);
    assert_eq!(bytes, doc.export_fm());
    let mut pull = lift(6, -gap * 1000.);
    pull["expected"] = h.clone();
    pull["target"] = target.clone();
    let reprobe = json!({"op":"pull_target","target":target,"face":6});
    let after = ok(&mut doc, "apply", json!([pull, reprobe]));
    assert!(after["results"][1]["stop"].is_null());
    let old = send(&mut doc, "query", json!([req]));
    assert_eq!(old["error"]["code"], "stale");
    ok(&mut doc, "undo", json!([]));
    assert_eq!(
        ok(&mut doc, "query", json!([req]))["results"],
        depth["results"]
    );
    ok(&mut doc, "redo", json!([]));
    assert_eq!(
        send(&mut doc, "query", json!([req]))["error"]["code"],
        "stale"
    );
}

#[test]
fn hints_need_a_visible_connected_back_and_clear_sweep() {
    let sheet = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,0],[5000,0,0],[5000,4000,0],[0,4000,0],
                  [0,0,200],[5000,0,200],[5000,4000,200],[0,4000,200]],
        "faces":[[[3,2,1,0]],[[4,5,6,7]]]}});
    let mut doc = Document::default();
    let sheet = ok(
        &mut doc,
        "preview",
        json!([sheet, hole(1, false, &TRIANGLE), stop(2)]),
    );
    assert!(sheet["results"][2]["stop"].is_null());
    let mut ops = steps(false);
    ops.extend([
        stop(6),
        change(json!({"kind":"set_attributes","attributes":{"faces":[{"face":0,"hidden":true}]}})),
        stop(6),
    ]);
    let hidden = ok(&mut doc, "preview", json!(ops));
    assert_eq!(hidden["results"][3]["stop"]["opposite"], 0);
    assert!(hidden["results"][5]["stop"].is_null());
    let rect = [[500, 500], [1800, 500], [1800, 1500], [500, 1500]];
    let ready = ok(
        &mut doc,
        "preview",
        json!([
            plate(false),
            lift(0, 200.),
            hole(1, false, &rect),
            stop(6),
            lift(6, -120.),
            stop(6)
        ]),
    );
    for (i, depth) in [(3, 0.20), (5, 0.08)] {
        let s = &ready["results"][i]["stop"];
        assert_eq!(s["opposite"], 0);
        assert!((s["depth_m"].as_f64().unwrap() - depth).abs() < 0.000001);
    }
    let mut blocked = steps(false);
    blocked.push(change(
        json!({"kind":"inset_loop","face":0,"points":[[850,900,0],[1200,900,0],[1000,1350,0]]}),
    ));
    blocked.push(stop(6));
    assert!(ok(&mut doc, "preview", json!(blocked))["results"][4]["stop"].is_null());
}

fn reject(ops: Vec<Value>, code: &str) {
    let mut doc = Document::default();
    let before = doc.export_fm();
    for action in ["preview", "apply"] {
        let result = send(&mut doc, action, json!(ops));
        assert_eq!(result["error"]["code"], code, "{result}");
        assert_eq!(result["results"], json!([]));
        assert_eq!(result["events"], json!([]));
        assert_eq!(doc.export_fm(), before);
    }
}

#[test]
fn a_disconnected_sheet_cannot_become_a_target_even_at_the_exact_depth() {
    let build = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,0],[5000,0,0],[5000,4000,0],[0,4000,0],
                  [0,0,200],[5000,0,200],[5000,4000,200],[0,4000,200]],
        "faces":[[[3,2,1,0]],[[4,5,6,7]]]}});
    reject(
        vec![build, hole(1, false, &TRIANGLE), lift(2, -200.)],
        "pull_contact",
    );
}

#[test]
fn do_not_forge_a_target_from_an_overrun_a_hole_or_a_pending_subdivision() {
    let mut base = steps(false);
    let panel = lift(6, -200.);
    for action in [
        lift(6, -201.),
        lift(6, -199.91),
        change(json!({"kind":"pull_face","face":6,"distance":-200,"keep_base":true})),
    ] {
        let mut ops = base.clone();
        ops.push(action);
        reject(ops, "pull_contact");
    }
    for points in [
        [[850, 900, 0], [1200, 900, 0], [1000, 1350, 0]],
        [[300, 1200, 0], [1800, 1200, 0], [1000, 1700, 0]],
    ] {
        let mut ops = base.clone();
        ops.push(change(
            json!({"kind":"inset_loop","face":0,"points":points}),
        ));
        ops.push(panel.clone());
        reject(ops, "pull_contact");
    }
    base.push(change(
        json!({"kind":"set_attributes","attributes":{"faces":[{"face":0,"hidden":true}]}}),
    ));
    base.push(panel);
    reject(base, "hidden");
}

#[test]
fn punching_requires_a_consistently_oriented_host_and_opposite_face() {
    let rect = [[500, 500], [1800, 500], [1800, 1500], [500, 1500]];
    for outline in [&TRIANGLE[..], &rect[..]] {
        let bad = change(json!({"kind":"reverse_faces","faces":[2]}));
        let ops = vec![
            plate(false),
            lift(0, 200.),
            bad,
            hole(1, false, outline),
            lift(6, -200.),
        ];
        reject(ops, "pull_contact");
    }
}

#[test]
fn a_third_floor_face_with_an_opposite_partner_can_share_the_back_edge() {
    let build = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,0],[5000,0,0],[5000,4000,0],[0,4000,0],
                  [0,0,200],[5000,0,200],[5000,4000,200],[0,4000,200],[2500,-1000,0]],
        "faces":[[[3,2,1,0]],[[4,5,6,7]],[[0,1,5,4]],[[1,2,6,5]],[[2,3,7,6]],[[3,0,4,7]],[[0,1,8]]]}});
    let mut doc = Document::default();
    let target = json!({"ref":"line"});
    let value = ok(
        &mut doc,
        "apply",
        json!([
            build,
            hole(1, false, &TRIANGLE),
            lift(7, -200.),
            read(&target),
            probe(&[[1000, 900], [2500, -500]])
        ]),
    );
    let graph = &value["results"][3]["definitions"][0];
    assert_eq!(graph["faces"].as_array().unwrap().len(), 10);
    assert_eq!(value["results"][4]["items"][0]["total"], 0);
    assert_eq!(value["results"][4]["items"][1]["total"], 1);
}

#[test]
fn short_contour_on_an_elevated_incline_uses_the_supporting_planes() {
    let panel = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,32000],[5000,0,32000],[5000,4000,34000],[0,4000,34000],
                  [0,0,32250],[5000,0,32250],[5000,4000,34250],[0,4000,34250]],
        "faces":[[[3,2,1,0]],[[4,5,6,7]],[[0,1,5,4]],[[1,2,6,5]],[[2,3,7,6]],[[3,0,4,7]]] }});
    let inset = change(
        json!({"kind":"inset_loop","face":1,"points":[[500,1750,33125],[1800,1750,33125],[1000,1840,33170]]}),
    );
    let mut doc = Document::default();
    let query = json!({"op":"inspect","target":{"ref":"line"}});
    let result = ok(
        &mut doc,
        "apply",
        json!([panel, inset, lift(6, -thickness(true)), query]),
    );
    assert_eq!(result["results"][3]["topology"]["watertight"], true);
    assert_eq!(result["results"][3]["topology"]["consistent_winding"], true);
    let bytes = doc.export_fm();
    assert_eq!(Document::from_fm(&bytes).unwrap().export_fm(), bytes);
}

#[test]
fn target_precision_does_not_depend_on_the_first_corner_of_a_warped_loop() {
    let outline = [[4500, 100], [4900, 100], [4800, 300]];
    let mut back = vec![1, 0, 3, 2];
    for _ in 0..4 {
        back.rotate_left(1);
        let panel = json!({"op":"build_mesh","as":"line","mesh":{
            "points":[[0,0,0],[5000,0,0.048],[5000,4000,0],[0,4000,0.048],
                      [0,0,200],[5000,0,200],[5000,4000,200],[0,4000,200]],
            "faces":[[back],[[4,5,6,7]],[[0,1,5,4]],[[1,2,6,5]],[[2,3,7,6]],[[3,0,4,7]]] }});
        let inset = hole(1, false, &outline);
        reject(
            vec![panel.clone(), inset.clone(), lift(6, -200.04)],
            "pull_contact",
        );
        let mut doc = Document::default();
        let r = ok(
            &mut doc,
            "apply",
            json!([
                panel,
                inset,
                lift(6, -199.976),
                read(&json!({"ref":"line"}))
            ]),
        );
        let mesh = &r["results"][3]["definitions"][0];
        for idx in mesh["faces"][0][1].as_array().unwrap() {
            let value = mesh["points"][idx.as_u64().unwrap() as usize][2]
                .as_f64()
                .unwrap();
            assert!((value - 0.000024).abs() < 1e-8, "{value}");
        }
    }
}
