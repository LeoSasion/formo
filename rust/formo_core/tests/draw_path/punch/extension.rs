// SPDX-License-Identifier: GPL-3.0-or-later
//! Continue a sweep from the authored geometry only. All of the vertices,
//! side faces and unrelated elements must survive an intermediate edit.
use super::*;

fn topology() -> Value {
    json!({"op":"inspect","target":{"ref":"line"}})
}
fn graph() -> Value {
    read(&json!({"ref":"line"}))
}
fn mesh(snapshot: &Value) -> &Value {
    &snapshot["definitions"][0]
}

#[test]
fn raised_and_recessed_caps_resize_on_the_existing_sides() {
    for tilted in [true, false] {
        for depth in [-75., 125.] {
            for shape in [&TRIANGLE[..], &CONCAVE[..]] {
                let mut doc = Document::default();
                let mut ops = steps(tilted);
                ops[2] = hole(1, tilted, shape);
                let factor = if tilted { 1.25_f64.sqrt() } else { 1. };
                let area = if shape.len() == 3 { 1.105 } else { 2.93 };
                let base = 20. * thickness(tilted) * factor / 1000.;
                ops.extend([
                    lift(6, depth),
                    graph(),
                    lift(6, 40.),
                    graph(),
                    topology(),
                    lift(6, -25.),
                    graph(),
                    topology(),
                    stop(6),
                ]);
                let rows = ok(&mut doc, "apply", json!(ops));
                let rows = &rows["results"];
                let m = mesh(&rows[4]);
                for (i, new_depth) in [(6, depth + 40.), (9, depth + 15.)] {
                    let after = mesh(&rows[i]);
                    assert_eq!(after["edges"], m["edges"]);
                    assert_eq!(after["faces"], m["faces"]);
                    let n = m["points"].as_array().unwrap().len();
                    let pts = after["points"].as_array().unwrap();
                    assert_eq!(pts.len(), n);
                    assert_eq!(
                        pts.iter()
                            .enumerate()
                            .filter(|(j, p)| **p != m["points"][j])
                            .count(),
                        shape.len()
                    );
                    let report = &rows[i + 1]["topology"];
                    assert_eq!(report["watertight"], true, "{report}");
                    assert_eq!(report["consistent_winding"], true, "{report}");
                    let vol = report["volume_m3"].as_f64().unwrap();
                    assert!(
                        (vol - base - new_depth * area * factor / 1000.).abs() < 1e-5,
                        "{report}"
                    );
                }
                let hint = &rows[11]["stop"];
                if depth < 0. {
                    let remaining = hint["depth_m"].as_f64().unwrap();
                    assert!((remaining * 1000. - thickness(tilted) - depth - 15.).abs() < 0.0005);
                } else {
                    assert!(hint.is_null());
                }
            }
        }
    }
}

#[test]
fn finish_after_reopening_from_less_than_a_millimetre_short() {
    for outline in [&TRIANGLE[..], &CONCAVE[..]] {
        let mut doc = Document::default();
        let mut ops = steps(true);
        ops[2] = hole(1, true, outline);
        let mut direct = ops.clone();
        direct.extend([lift(6, -thickness(true)), graph()]);
        let a = ok(&mut doc, "preview", json!(direct));
        ops.extend([lift(6, -223.), graph()]);
        let saved = ok(&mut doc, "apply", json!(ops));
        let h = &saved["results"][4]["instances"][0]["handle"];
        let target = json!({"id":h["path"][0]});
        let initial = doc.export_fm();
        let mut reopened = Document::from_fm(&initial).unwrap();
        let ask = json!({"op":"pull_target","face":6,"target":target,"expected":h});
        let current = ok(&mut reopened, "query", json!([ask]));
        let remaining = current["results"][0]["stop"]["depth_m"].as_f64().unwrap();
        assert!((remaining * 1000. - thickness(true) + 223.).abs() < 0.0005);
        let mut through = lift(6, -remaining * 1000.);
        through["target"] = target.clone();
        through["expected"] = h.clone();
        let b = ok(&mut reopened, "apply", json!([through, read(&target)]));
        assert_eq!(b["events"].as_array().unwrap().len(), 1);
        assert_eq!(mesh(&a["results"][4]), mesh(&b["results"][1]));
        let result = reopened.export_fm();
        ok(&mut reopened, "undo", json!([]));
        assert_eq!(reopened.export_fm(), initial);
        ok(&mut reopened, "redo", json!([]));
        assert_eq!(reopened.export_fm(), result);
    }
}

#[test]
fn cannot_invert_or_shorten_the_walls_to_a_weld_or_keep_a_second_cap() {
    for (depth, delta, code) in [
        (60., -90., "pull_depth"),
        (-60., 59.95, "pull_depth"),
        (-60., 60., "pull_depth"),
        (-75., -125.2, "pull_contact"),
    ] {
        let mut ops = steps(false);
        ops.extend([lift(6, depth), lift(6, delta)]);
        reject(ops, code);
    }
    let mut ops = steps(false);
    let mut command = lift(6, 15.);
    command["edit"]["keep_base"] = json!(true);
    ops.extend([lift(6, -60.), command]);
    reject(ops, "pull_scope");
}

fn authored_cap(level: f64) -> Value {
    let mut ops = steps(false);
    ops.extend([lift(6, level), graph()]);
    let rows = ok(&mut Document::default(), "preview", json!(ops));
    let old = mesh(&rows["results"][4]);
    let points = old["points"]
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
    json!({"op":"build_mesh","as":"line","mesh":{"points":points,"edges":old["edges"],"faces":old["faces"]}})
}

#[test]
fn check_the_moving_cap_and_only_the_retained_sides() {
    for (level, height, delta) in [(-75., 145., 40.), (125., 300., -60.)] {
        let mut raw = authored_cap(level);
        let data = &mut raw["mesh"];
        let start = data["points"].as_array().unwrap().len();
        data["points"]
            .as_array_mut()
            .unwrap()
            .extend([json!([950, 900, height]), json!([1050, 900, height])]);
        data["hidden"] = json!([data["edges"].as_array().unwrap().len()]);
        data["edges"]
            .as_array_mut()
            .unwrap()
            .push(json!([start, start + 1]));
        reject(vec![raw.clone(), lift(6, delta)], "pull_contact");
        // With the cap travelling away from the loose wire, neither the
        // face nor the retained walls touch it.
        ok(
            &mut Document::default(),
            "apply",
            json!([raw, lift(6, -delta)]),
        );
    }
}

#[test]
fn allow_valid_per_axis_rounding_even_if_dot_product_misses_the_interval() {
    let plate = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,1026000,1026000],[5000,1026000,1026000],[5000,1035000,1032000],[0,1035000,1032000]],
        "faces":[[[0,1,2,3]]]
    }});
    let path = change(json!({"kind":"inset_loop","face":0,
        "points":[[1000,1029000,1028000],[4000,1029000,1028000],[2000,1032000,1030000]]}));
    let unit = 13_f64.sqrt() * 1000. / 8192.;
    let rows = ok(
        &mut Document::default(),
        "apply",
        json!([
            plate,
            path,
            lift(1, 1024.2 * unit),
            graph(),
            lift(1, 1024. * unit),
            graph()
        ]),
    );
    let a = mesh(&rows["results"][3]);
    let b = mesh(&rows["results"][5]);
    for i in a["faces"][1][0].as_array().unwrap() {
        let id = i.as_u64().unwrap() as usize;
        for (j, n) in [0., -0.25, 0.375].iter().enumerate() {
            assert!(
                (b["points"][id][j].as_f64().unwrap() - a["points"][id][j].as_f64().unwrap() - n)
                    .abs()
                    < 1e-8
            );
        }
    }
}

#[test]
fn do_not_drag_free_edges_or_move_unseen_sides() {
    let mut loaded = authored_cap(-75.);
    let old = &mut loaded["mesh"];
    let vertex = old["faces"][6][0][0].as_u64().unwrap() as usize;
    let mut tip = old["points"][vertex].clone();
    tip[2] = json!(tip[2].as_f64().unwrap() - 30.);
    let i = old["points"].as_array().unwrap().len();
    old["edges"]
        .as_array_mut()
        .unwrap()
        .push(json!([vertex, i]));
    old["points"].as_array_mut().unwrap().push(tip);
    // This loose wire is *behind* the requested final position. A test
    // of the new bounding box alone would miss the attached endpoint.
    reject(vec![loaded, lift(6, 40.)], "pull_scope");
    let mut hidden = steps(false);
    hidden.extend([
        lift(6, -75.),
        change(json!({"kind":"set_attributes",
        "attributes":{"faces":[{"face":8,"hidden":true}]}})),
        stop(6),
    ]);
    let dry = ok(&mut Document::default(), "preview", json!(hidden));
    assert!(dry["results"][5]["stop"].is_null());
    hidden.push(lift(6, 40.));
    reject(hidden, "hidden");
    let mut inverted = steps(false);
    inverted.extend([
        lift(6, -75.),
        change(json!({"kind":"reverse_faces","faces":[8]})),
        lift(6, -10.),
    ]);
    reject(inverted, "pull_scope");
}

#[test]
fn span_cannot_disable_a_pull_on_the_other_end_of_a_split_wall() {
    let mut doc = Document::default();
    let shape = &[
        [500, 500],
        [1200, 500],
        [1800, 500],
        [1800, 2200],
        [500, 2200],
    ];
    let mut ops = vec![
        plate(false),
        lift(0, 200.),
        hole(1, false, shape),
        lift(6, -100.),
    ];
    let mut inspect = ops.clone();
    inspect.extend([graph(), stop(6)]);
    let initial = ok(&mut doc, "preview", json!(inspect));
    assert!(initial["results"][5]["stop"]["depth_m"].as_f64().is_some());
    let g = mesh(&initial["results"][4]);
    let y = |v: &Value| {
        g["points"][v.as_u64().unwrap() as usize][1]
            .as_f64()
            .unwrap()
    };
    let x = |v: &Value| {
        g["points"][v.as_u64().unwrap() as usize][0]
            .as_f64()
            .unwrap()
    };
    let edge = |a: f64| {
        g["edges"]
            .as_array()
            .unwrap()
            .iter()
            .position(|e| {
                e.as_array()
                    .unwrap()
                    .iter()
                    .all(|v| y(v) == 0.5 && (x(v) - a).abs() < 1e-6)
            })
            .unwrap()
    };
    let wall = |a: f64| {
        g["faces"]
            .as_array()
            .unwrap()
            .iter()
            .position(|f| {
                let corners = f[0].as_array().unwrap();
                corners.iter().all(|v| y(v) == 0.5)
                    && corners.iter().any(|v| (x(v) - a).abs() < 1e-6)
            })
            .unwrap()
    };
    let edit = json!({"kind":"cut_across","faces":[wall(0.5),wall(1.8)],"ends":[
        {"edge":edge(0.5),"parameter":0.5},{"edge":edge(1.8),"parameter":0.5}]});
    ops.extend([change(edit), stop(6)]);
    let denied = send(&mut doc, "apply", json!(ops));
    assert_eq!(
        denied["error"]["code"],
        "opening_controls",
        "{:?} stop {:?}",
        denied.get("error"),
        denied["results"].get(5)
    );
    assert_eq!(denied["error"]["step"], 4);
    assert_eq!(denied["events"], json!([]));
}
