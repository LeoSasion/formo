// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn a_closed_concave_profile_on_a_slope_is_one_panel_in_either_direction() {
    let sample: Value = serde_json::from_str(include_str!(
        "../../../../examples/model/raised-profile.json"
    ))
    .unwrap();
    for reverse in [false, true] {
        let mut doc = Document::default();
        let before = doc.export_fm();
        let mut steps = sample["steps"].clone();
        if reverse {
            steps[1]["edit"]["points"].as_array_mut().unwrap().reverse();
        }
        let result = ok(&mut doc, "apply", steps);
        let state = &result["results"];
        let panel = &state[2]["definitions"][0];
        assert_eq!(
            [
                panel["points"].as_array().unwrap().len(),
                panel["edges"].as_array().unwrap().len()
            ],
            [10, 10]
        );
        assert_eq!(panel["faces"][0].as_array().unwrap().len(), 2);
        let inner = panel["faces"][1][0].as_array().unwrap();
        let hole = panel["faces"][0][1].as_array().unwrap();
        assert_eq!(inner.len(), 6);
        assert!(inner.iter().rev().eq(hole.iter()));
        let measured = &state[4]["geometry"];
        assert_eq!(measured["vertices"], 16);
        assert_eq!(measured["edges"], 22);
        assert_eq!(measured["faces"], 8);
        // Original inclined area plus the six sides of the raised panel.
        let scale = 1.25_f64.sqrt();
        let area = 20. * scale + 0.3 * (6. + 5. * scale);
        assert!((state[5]["topology"]["area_m2"].as_f64().unwrap() - area).abs() < 1e-5);
        assert_eq!(result["events"].as_array().unwrap().len(), 1);
        let after = doc.export_fm();
        assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
        ok(&mut doc, "undo", json!([]));
        assert_eq!(doc.export_fm(), before);
        ok(&mut doc, "redo", json!([]));
        assert_eq!(doc.export_fm(), after);
    }
}

#[test]
fn a_partition_preserves_user_splits_and_moves_only_enclosed_holes() {
    let mut doc = Document::default();
    let t = json!({"ref":"line"});
    let setup = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,0],[2000,0,0],[6000,0,0],[6000,5000,0],[0,5000,0],
            [1000,1000,0],[1000,1500,0],[1500,1500,0],[1500,1000,0],
            [4500,1000,0],[4500,1500,0],[5000,1500,0],[5000,1000,0]],
        "faces":[[[0,1,2,3,4],[5,6,7,8],[9,10,11,12]]] }});
    let outline = change(json!({"kind":"inset_loop","face":0,
        "points":[[500,500,0],[500,3500,0],[2500,3500,0],[3000,2000,0],[3000,500,0],[2200,500,0]]}));
    let result = ok(
        &mut doc,
        "apply",
        json!([setup,outline,read(&t),{"op":"inspect","target":t}]),
    );
    let r = &result["results"];
    let mesh = &r[2]["definitions"][0];
    let faces = mesh["faces"].as_array().unwrap();
    assert_eq!(faces.len(), 2);
    assert_eq!(faces[0].as_array().unwrap().len(), 3);
    assert_eq!(faces[0][0].as_array().unwrap().len(), 5);
    assert_eq!(faces[1].as_array().unwrap().len(), 2);
    assert_eq!(faces[1][0].as_array().unwrap().len(), 6);
    let min_x = |ring: &Value| {
        ring.as_array()
            .unwrap()
            .iter()
            .map(|v| {
                mesh["points"][v.as_u64().unwrap() as usize][0]
                    .as_f64()
                    .unwrap()
            })
            .fold(f64::INFINITY, f64::min)
    };
    assert_eq!(min_x(&faces[1][1]), 1.);
    assert_eq!(min_x(&faces[0][1]), 4.5);
    assert_eq!(r[3]["topology"]["area_m2"], 29.5);
}

#[test]
fn a_failed_partition_keeps_the_document_and_redo_history_intact() {
    let mut doc = Document::default();
    let before = doc.export_fm();
    ok(
        &mut doc,
        "apply",
        json!([start(json!([[0, 0, 0], [2000, 0, 0]]))]),
    );
    let stored = doc.export_fm();
    ok(&mut doc, "undo", json!([]));
    let rev = doc.status().revision;
    let source = json!({"op":"rectangle","as":"line","size":[4000,3000]});
    for points in [
        json!([[500, 500, 0], [500, 1500, 0]]),
        json!([[0, 500, 0], [1500, 500, 0], [500, 1500, 0]]),
        json!([[500, 500, 0], [1500, 500, 0], [500, 1500, 0.1]]),
        json!([
            [500, 500, 0],
            [1500, 500, 0],
            [500, 1500, 0],
            [1500, 1500, 0]
        ]),
        json!([[500, 500, 0], [1500, 500, 0], [500, 1500, 0], [500, 500, 0]]),
        json!([[500, 500, 0], [1500, 500, 0], [500, 3500, 0]]),
        json!([[500, 500, 0], [500.095, 500, 0], [500, 1500, 0]]),
    ] {
        let edit = change(json!({"kind":"inset_loop","face":0,"points":points}));
        for action in ["preview", "apply"] {
            let failed = send(&mut doc, action, json!([source, edit]));
            assert_eq!(failed["error"]["step"], 1, "{failed} {points}");
            assert_eq!(failed["revision"], rev);
            assert_eq!(failed["events"], json!([]));
            assert_eq!(doc.export_fm(), before);
        }
    }
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), stored);
}

#[test]
fn tilted_boundaries_check_the_plane_gap_in_local_metres() {
    let mut doc = Document::default();
    let sheet = |flip: bool| {
        let outer = if flip { [0, 3, 2, 1] } else { [0, 1, 2, 3] };
        json!({"op":"build_mesh","as":"line","mesh":{
            "points":[[0,0,0],[4000,0,2000],[4000,4000,4000],[0,4000,2000]],
            "faces":[[outer]]}})
    };
    let partition = |dz: f64| {
        change(json!({"kind":"inset_loop","face":0,
        "points":[[500,500,500.+dz],[3000,500,1750],[3000,3000,3000],[1000,3000,2000]]}))
    };
    for flip in [false, true] {
        let bad = send(&mut doc, "preview", json!([sheet(flip), partition(0.08)]));
        assert_eq!(bad["error"]["code"], "plane");
        let inside = ok(
            &mut doc,
            "preview",
            json!([
                sheet(flip),
                partition(0.),
                change(json!({"kind":"pull_face","face":1,"distance":250})),
                read(&json!({"ref":"line"}))
            ]),
        );
        let graph = &inside["results"][3]["definitions"][0];
        let cap = &graph["faces"][1][0];
        let corner = cap[0].as_u64().unwrap() as usize;
        let p = &graph["points"][corner];
        let signed = (p[2].as_f64().unwrap()
            - 0.5 * (p[0].as_f64().unwrap() + p[1].as_f64().unwrap()))
            / 1.5_f64.sqrt();
        assert!((signed - if flip { -0.25 } else { 0.25 }).abs() < 1e-6);
    }
}

#[test]
fn a_closed_partition_splits_one_loose_wire_twice_in_source_order() {
    for reversed in [false, true] {
        let mut doc = Document::default();
        let mut source = sheet_with_edge([250., 1000., 0.], [3750., 1000., 0.]);
        if reversed {
            source["mesh"]["edges"][4] = json!([5, 4]);
        }
        let t = json!({"ref":"line"});
        let edit = change(joining(json!({"kind":"inset_loop","face":0,
            "points":[[1000,500,0],[3000,500,0],[3000,1500,0],[1000,1500,0]]})));
        let outcome = ok(&mut doc, "apply", json!([source, edit, read(&t)]));
        let out = &outcome["results"];
        let g = &out[2]["definitions"][0];
        assert_eq!(g["points"].as_array().unwrap().len(), 12);
        assert_eq!(g["edges"].as_array().unwrap().len(), 13);
        assert_eq!(g["faces"][1][0].as_array().unwrap().len(), 6);
        let branches = out[1]["change"]["relations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["source"] == json!({"kind":"edge","index":4}))
            .unwrap();
        let next = branches["targets"].as_array().unwrap();
        assert_eq!(next.len(), 3);
        let xs: Vec<_> = next
            .iter()
            .map(|e| {
                let pair = &g["edges"][e.as_u64().unwrap() as usize];
                [0usize, 1].map(|i| {
                    g["points"][pair[i].as_u64().unwrap() as usize][0]
                        .as_f64()
                        .unwrap()
                })
            })
            .collect();
        assert_eq!(
            xs,
            if reversed {
                vec![[3.75, 3.], [3., 1.], [1., 0.25]]
            } else {
                vec![[0.25, 1.], [1., 3.], [3., 3.75]]
            }
        );
        let file = doc.export_fm();
        assert_eq!(Document::from_fm(&file).unwrap().export_fm(), file);
    }
}

#[test]
fn interior_partition_checks_attached_edges_holes_and_crossing_limits() {
    let mut doc = Document::default();
    let rectangle = json!([
        [1000, 500, 0],
        [3000, 500, 0],
        [3000, 1500, 0],
        [1000, 1500, 0]
    ]);
    let draw = |points: &Value, join| {
        change(json!({"kind":"inset_loop","face":0,"points":points,"join_crossings":join}))
    };
    let wire = sheet_with_edge([250., 1000., 0.], [3750., 1000., 0.]);
    let mut hidden = wire.clone();
    hidden["mesh"]["hidden"] = json!([4]);
    let mut folded = wire.clone();
    folded["mesh"]["points"]
        .as_array_mut()
        .unwrap()
        .extend([json!([3750, 1000, 600]), json!([250, 1000, 600])]);
    folded["mesh"]["faces"]
        .as_array_mut()
        .unwrap()
        .push(json!([[4, 5, 6, 7]]));
    let mut pierced = sheet_with_edge([1250., 900., 0.], [2750., 900., 0.]);
    pierced["mesh"]["points"]
        .as_array_mut()
        .unwrap()
        .extend([json!([2750, 1100, 0]), json!([1250, 1100, 0])]);
    pierced["mesh"]["faces"][0]
        .as_array_mut()
        .unwrap()
        .push(json!([4, 7, 6, 5]));
    let four = json!([
        [500, 500, 0],
        [3500, 500, 0],
        [3500, 1500, 0],
        [2750, 1500, 0],
        [2750, 750, 0],
        [1250, 750, 0],
        [1250, 1500, 0],
        [500, 1500, 0]
    ]);
    let mut too_many = Vec::new();
    for i in 0..257 {
        too_many.push([i, 500, 0]);
    }
    for (source, edit, code) in [
        (&wire, draw(&rectangle, false), "crossing"),
        (&hidden, draw(&rectangle, true), "crossing"),
        (&folded, draw(&rectangle, true), "crossing"),
        (&wire, draw(&four, true), "limit"),
        (&wire, draw(&json!(too_many), true), "limit"),
        (
            &pierced,
            draw(
                &json!([
                    [1100, 500, 0],
                    [3100, 500, 0],
                    [3100, 1000, 0],
                    [1100, 1000, 0]
                ]),
                true,
            ),
            "polygon",
        ),
        (
            &pierced,
            draw(
                &json!([[1300, 950, 0], [1500, 950, 0], [1500, 1050, 0]]),
                true,
            ),
            "polygon",
        ),
    ] {
        let before = doc.export_fm();
        let failed = send(&mut doc, "apply", json!([source, edit]));
        assert_eq!(failed["error"]["code"], code, "{failed}");
        assert_eq!(failed["error"]["step"], 1);
        assert_eq!(failed["events"], json!([]));
        assert_eq!(doc.export_fm(), before);
    }
}

#[test]
fn a_closed_stroke_keeps_existing_t_joints_and_the_reused_segment() {
    let mut doc = Document::default();
    let sheet = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,0],[4000,0,0],[4000,2000,0],[0,2000,0],
              [1600,500,0],[2600,500,0],[1000,1000,0],[250,1000,0],[1000,1200,0.02],[3400,1200,0.02]],
        "edges":[[0,1],[1,2],[2,3],[3,0],[5,4],[6,7],[8,9]],
        "faces":[[[0,1,2,3]]] }});
    let edit = change(joining(json!({"kind":"inset_loop","face":0,
         "points":[[1000,500,0],[3000,500,0],[3000,1500,0],[1000,1500,0]]})));
    let t = json!({"ref":"line"});
    let outcome = ok(&mut doc, "apply", json!([sheet, edit, read(&t)]));
    let g = &outcome["results"][2]["definitions"][0];
    assert_eq!(g["points"].as_array().unwrap().len(), 14);
    assert_eq!(g["edges"].as_array().unwrap().len(), 13);
    assert_eq!(g["faces"][1][0].as_array().unwrap().len(), 7);
    for v in g["edges"][4].as_array().unwrap() {
        assert!(g["faces"][1][0].as_array().unwrap().contains(v));
    }
    assert_eq!(
        outcome["results"][1]["change"]["relations"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let original = doc.export_fm();
    assert_eq!(Document::from_fm(&original).unwrap().export_fm(), original);
}

#[test]
fn a_hidden_face_cannot_emit_visible_partition_edges() {
    let mut doc = Document::default();
    let sheet = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,0],[4000,0,0],[4000,2000,0],[0,2000,0]],"faces":[[[0,1,2,3]]]},
        "attributes":{"faces":[{"face":0,"hidden":true}]}});
    let edit = change(joining(json!({"kind":"inset_loop","face":0,
        "points":[[1000,500,0],[2000,500,0],[1500,1500,0]]})));
    let before = doc.export_fm();
    for action in ["preview", "apply"] {
        let out = send(&mut doc, action, json!([sheet, edit]));
        assert_eq!(out["error"]["code"], "hidden", "{out}");
        assert_eq!(out["events"], json!([]));
        assert_eq!(doc.export_fm(), before);
    }
}

#[test]
fn a_short_skew_wire_does_not_become_part_of_a_planar_seam() {
    let mut doc = Document::default();
    let before = doc.export_fm();
    for pitch in [0.06103515625, 0.030517578125] {
        let a = [999.8779296875, 1000., -pitch];
        let b = [1000.1220703125, 1000., pitch];
        for sheet in [sheet_with_edge(a, b), sheet_with_edge(b, a)] {
            let outline = json!({"kind":"inset_loop","face":0,
                "points":[[1000,500,0],[3000,500,0],[3000,1500,0],[1000,1500,0]]});
            for op in [outline, cut(0, (0, 0.25), (2, 0.75))] {
                for action in ["preview", "apply"] {
                    let out = send(
                        &mut doc,
                        action,
                        json!([sheet, change(joining(op.clone()))]),
                    );
                    assert_eq!(out["error"]["code"], "crossing", "{out}");
                    assert_eq!(out["events"], json!([]));
                    assert_eq!(doc.export_fm(), before);
                }
            }
        }
    }
}
