// SPDX-License-Identifier: GPL-3.0-or-later
//! Oblique instances retain their definition, world measurements and
//! orientation after file operations and further changes in the same batch.
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

#[path = "rotation/direction.rs"]
mod direction;
#[path = "rotation/plane.rs"]
mod plane;
#[path = "rotation/scaling.rs"]
mod scaling;

fn send(doc: &mut Document, action: &str, steps: Value) -> Value {
    let req =
        json!({"version":1,"action":action,"unit":"mm","base":doc.status().revision,"steps":steps});
    json!(doc.execute_json(Access::OWNER, &serde_json::to_vec(&req).unwrap()))
}
fn ok(doc: &mut Document, action: &str, steps: Value) -> Value {
    let r = send(doc, action, steps);
    assert_eq!(r["ok"], true, "{}", r["error"]);
    r
}
fn triangle() -> Value {
    json!({"op":"build_mesh","as":"p","mesh":{"points":[[0,0,0],[2000,0,0],[0,1000,0]],"faces":[[[0,1,2]]]}})
}
fn near(actual: &Value, expected: f64) {
    assert!(
        (actual.as_f64().unwrap() - expected).abs() < 1e-6,
        "{actual} != {expected}"
    );
}
fn bounds(row: &Value, expected: [[f64; 3]; 2]) {
    for (i, c) in expected.into_iter().enumerate() {
        for (j, v) in c.into_iter().enumerate() {
            near(&row["geometry"]["bounds"][i][j], v);
        }
    }
}
#[test]
fn neither_two_nor_eight_rotated_box_corners_measure_a_triangle() {
    let mut doc = Document::default();
    let p = json!({"ref":"p"});
    let s = 0.5f64.sqrt();
    for (seed, w, h) in [
        (json!({"op":"box","as":"p","size":[1000,1000,250]}), s, 0.25),
        (triangle(), 2. * s, 0.),
    ] {
        let steps = json!([seed,{"op":"rotate","target":p,"axis":"z","degrees":45.},
         {"op":"measure","target":p},
         {"op":"read_meshes","targets":[p]}]);
        let initial = doc.export_fm();
        let r = ok(&mut doc, "preview", steps.clone());
        bounds(&r["results"][2], [[-s, 0., 0.], [w, 2. * s, h]]);
        assert_eq!(r["events"], json!([]));
        assert_eq!(initial, doc.export_fm());
        let r = ok(&mut doc, "apply", steps);
        assert_eq!(r["events"].as_array().unwrap().len(), 1);
        bounds(&r["results"][2], [[-s, 0., 0.], [w, 2. * s, h]]);
        let instance = &r["results"][3]["instances"][0];
        near(&instance["axes"][0][1], -s);
        let saved = doc.export_fm();
        let mut reopened = Document::from_fm(&saved).unwrap();
        assert_eq!(saved, reopened.export_fm());
        let q = ok(
            &mut reopened,
            "query",
            json!([{"op":"measure","target":{"id":instance["handle"]["path"][0]}}]),
        );
        bounds(&q["results"][0], [[-s, 0., 0.], [w, 2. * s, h]]);
        ok(&mut doc, "undo", json!([]));
        assert_eq!(initial, doc.export_fm());
        ok(&mut doc, "redo", json!([]));
        assert_eq!(saved, doc.export_fm());
    }
}

#[test]
fn a_nested_offset_at_forty_five_degrees_can_cancel_in_one_axis() {
    let mut doc = Document::default();
    let r = ok(
        &mut doc,
        "apply",
        json!([
            triangle(),{"op":"make_component","target":{"ref":"p"}},
            {"op":"place_assembly","as":"a","name":"frame","origin":[100000,0,0],
             "children":[{"op":"instance","target":{"ref":"p"},"origin":[1000,1000,0]}]},
            {"op":"rotate","target":{"ref":"a"},"axis":"z","degrees":45.},
            {"op":"measure","target":{"ref":"a"}}
        ]),
    );
    let s = 0.5f64.sqrt();
    bounds(
        &r["results"][4],
        [
            [f64::from((100. - s) as f32), 2. * s, 0.],
            [f64::from((100. + 2. * s) as f32), 4. * s, 0.],
        ],
    );
    let data = doc.export_fm();
    assert_eq!(data, Document::from_fm(&data).unwrap().export_fm());
}

#[test]
fn queries_in_any_order_keep_the_analytic_rim_and_original_vertex_positions() {
    let mut doc = Document::default();
    let (p, c) = (json!({"ref":"p"}), json!({"ref":"c"}));
    for axis in ["x", "z"] {
        for mirror in [false, true] {
            for turn_first in [true, false] {
                let mut steps = vec![
                    json!({"op":"cylinder","radius":270,"height":1200,"segments":16,"as":"p"}),
                    json!({"op":"make_component","target":p}),
                    json!({"op":"instance","target":p,"as":"c","origin":[1000,2000,1000]}),
                    json!({"op":"rotate","axis":axis,"degrees":30.,"target":c}),
                ];
                if mirror {
                    steps.push(json!({"op":"mirror","target":c,"axis":"y"}));
                }
                let (inspect, export) = if turn_first { (&c, &p) } else { (&p, &c) };
                steps.extend([
                    json!({"op":"inspect","target":inspect}),
                    json!({"op":"inspect","target":export}),
                    json!({"op":"export_step","target":export,"representation":"analytic_cylinder"})
                ]);
                let r = ok(&mut doc, "preview", json!(steps));
                let out = r["results"].as_array().unwrap().last().unwrap();
                assert_eq!(out["faces"], 3);
                near(&out["volume_m3"], std::f64::consts::PI * 0.27 * 0.27 * 1.2);
            }
        }
    }
}

#[test]
fn bounds_follow_height_replacement_after_projection_and_across_history() {
    let mut doc = Document::default();
    let r = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"cylinder","radius":500,"height":1200,"segments":16,"as":"p"},
            {"op":"rotate","axis":"x","degrees":30.,"target":{"ref":"p"}}
        ]),
    );
    let target = json!({"id":r["results"][0]["object"]["id"]});
    let measure = json!({"op":"measure","target":target});
    let before = doc.export_fm();
    let low = ok(&mut doc, "query", json!([measure]));
    let test = |row: &Value, h: f64| {
        let c = 30_f64.to_radians().cos();
        bounds(
            row,
            [
                [-0.5, -0.5 * c - 0.5 * h, -0.25],
                [0.5, 0.5 * c, 0.25 + h * c],
            ],
        );
    };
    test(&low["results"][0], 1.2);
    let edited = ok(
        &mut doc,
        "apply",
        json!([
        measure,{"op":"set_height","target":target,"height":3000},measure,
        {"op":"find_objects","filter":{"bounds":{"relation":"intersects",
            "min":[-1000,-3000,2500],"max":[1000,1000,3500]}}}]),
    );
    test(&edited["results"][0], 1.2);
    test(&edited["results"][2], 3.);
    assert_eq!(edited["results"][3]["total"], 1);
    let after = doc.export_fm();
    ok(&mut doc, "undo", json!([]));
    assert_eq!(before, doc.export_fm());
    test(&ok(&mut doc, "query", json!([measure]))["results"][0], 1.2);
    ok(&mut doc, "redo", json!([]));
    assert_eq!(after, doc.export_fm());
    test(&ok(&mut doc, "query", json!([measure]))["results"][0], 3.);
}

#[test]
fn near_axis_angles_are_not_snapped_and_pivots_are_not_prerounded() {
    let mut doc = Document::default();
    let p = json!({"ref":"p"});
    let r = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"box","as":"p","size":[1000,1000,1000]},
            {"op":"rotate","target":p,"axis":"z","degrees":89.999999},
            {"op":"rotate","target":p,"axis":"x","degrees":-13.25},
            {"op":"mirror","target":p,"axis":"z"},
            {"op":"get","target":p}
        ]),
    );
    let object = &r["results"][4]["object"];
    assert_eq!(object["mirrored"], true);
    let tiny = object["frame"][0][0].as_f64().unwrap();
    assert!(tiny > 1e-8 && tiny < 2e-8);
    let before = doc.export_fm();
    assert_eq!(Document::from_fm(&before).unwrap().export_fm(), before);
    let mut bad: Value = serde_json::from_slice(&before).unwrap();
    for edit in [(0, 0.1), (5, 2.), (11, 1e-12)] {
        let slot = &mut bad["scene"]["groups"][0]["xform"][edit.0 as usize];
        let prior = slot.clone();
        *slot = json!(prior.as_f64().unwrap() + edit.1);
        assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
        bad["scene"]["groups"][0]["xform"][edit.0 as usize] = prior;
    }
    let steps = json!([
        {"op":"box","as":"p","origin":[1024000,0,0],"size":[1000,1000,1000]},
        {"op":"rotate","target":p,"axis":"z","degrees":150.,"pivot":[1024000.04,0.,0.]}
    ]);
    let trial = send(&mut doc, "preview", steps);
    if trial["ok"] == true {
        let origin = &trial["results"][1]["object"]["translation"];
        let error =
            (origin[0].as_f64().unwrap() - (1024. + 0.00004 * (1. + 0.75_f64.sqrt()))).abs();
        assert!(error < 0.00005);
        near(&origin[1], -0.00002);
    } else {
        assert_eq!(trial["error"]["code"], "precision");
    }
    assert_eq!(before, doc.export_fm());
    assert_eq!(trial["events"], json!([]));
}

#[test]
fn diagonal_line_and_repeated_turns_do_not_invent_an_extent() {
    for (seed, axis, turns, want) in [
        (
            json!({"op":"build_mesh","as":"p","origin":[100000,0,0],
            "mesh":{"points":[[0,0,0],[1000,1000,0]],"edges":[[0,1]]}}),
            "z",
            1,
            [[100., 0., 0.], [100., 2_f64.sqrt(), 0.]],
        ),
        (
            json!({"op":"rectangle","as":"p","origin":[0,1000,0],"size":[1000,1000]}),
            "x",
            2,
            [[0., 1., 0.], [1., 1., 1.]],
        ),
    ] {
        let mut doc = Document::default();
        let mut steps = vec![seed];
        steps.extend(vec![
            json!({"op":"rotate","axis":axis,"degrees":45.,"target":{"ref":"p"}});
            turns
        ]);
        steps.push(json!({"op":"measure","target":{"ref":"p"}}));
        let r = ok(&mut doc, "apply", json!(steps));
        bounds(&r["results"][turns + 1], want);
        let saved = doc.export_fm();
        assert_eq!(saved, Document::from_fm(&saved).unwrap().export_fm());
    }
}

fn reject_uncertain(steps: Value) {
    let mut doc = Document::default();
    let before = doc.export_fm();
    for action in ["validate", "preview", "apply"] {
        let r = send(&mut doc, action, steps.clone());
        assert_eq!(r["error"]["code"], "precision", "{r}");
        assert_eq!(r["events"], json!([]));
        assert_eq!(before, doc.export_fm());
    }
}

#[test]
fn a_real_short_projection_still_cannot_collapse() {
    reject_uncertain(json!([
        {"op":"rectangle","as":"p","origin":[0,1000,0],"size":[1000,1000]},
        {"op":"rotate","axis":"x","degrees":89.999999,"target":{"ref":"p"}}
    ]));
}

#[test]
fn an_interior_vertex_must_not_drift_even_if_all_extrema_are_exact() {
    reject_uncertain(json!([
        {"op":"build_mesh","as":"p","origin":[1024000,0,0],
         "mesh":{"points":[[0,0,0],[1000,0,0],[0.12,0,1000]],"faces":[[[0,1,2]]]}},
        {"op":"rotate","axis":"z","degrees":60.,"target":{"ref":"p"}}
    ]));
}

#[test]
fn account_for_both_pivot_and_world_rounding() {
    reject_uncertain(json!([
        {"op":"box","as":"p","origin":[600000,0,0],"size":[1000.06,1000,1000]},
        {"op":"rotate","axis":"z","degrees":60.,"target":{"ref":"p"},"pivot":[600000.06,0,0]}
    ]));
}

#[test]
fn oblique_parent_cannot_collapse_two_distinct_children_in_a_headless_document() {
    let (p, a) = (json!({"ref":"p"}), json!({"ref":"a"}));
    reject_uncertain(json!([
        {"op":"box","as":"p","size":[1000,1000,1000]},
        {"op":"rotate","axis":"z","degrees":-45.,"target":p},
        {"op":"make_component","target":p},
        {"op":"place_assembly","as":"a","name":"frame","origin":[0,0,0],"children":[
            {"op":"instance","target":p,"origin":[1000,0,0]},
            {"op":"instance","target":p,"origin":[1007.8125,0,0]}]},
        {"op":"rotate","target":a,"axis":"z","degrees":45.},
        {"op":"translate","target":a,"delta":[65536000,65536000,0]}
    ]));
}

#[test]
fn a_default_frame_obeys_the_same_requested_position_as_an_explicit_one() {
    for size in [json!([1000, 1000]), json!([1000, 1000, 3000])] {
        let op = if size.as_array().unwrap().len() == 2 {
            "rectangle"
        } else {
            "box"
        };
        reject_uncertain(json!([{"op":op,"origin":[4096010,0,0],"size":size}]));
        ok(
            &mut Document::default(),
            "apply",
            json!([{"op":op,"origin":[4096000,0,0],"size":size}]),
        );
    }
}

#[test]
fn local_lengths_cannot_drop_the_request_before_projection() {
    let seed = json!({"op":"box","as":"p","size":[1000,1000,2000]});
    reject_uncertain(json!([seed,{"op":"set_height","target":{"ref":"p"},"height":4096010}]));
    reject_uncertain(json!([seed,{"op":"make_component","target":{"ref":"p"}},
        {"op":"set_component_height","target":{"ref":"p"},"expected":1,"height":4096010}]));
    reject_uncertain(json!([{"op":"rectangle","as":"p","size":[1000,1000]},
        {"op":"extrude","target":{"ref":"p"},"height":4096010}]));
}

#[test]
fn large_local_placement_cannot_change_a_small_world_delta() {
    for (base, move_mm) in [(8192000_i64, 0.6), (10000000000_i64, 600.)] {
        let seed = json!({"op":"linework","as":"p","origin":[base,0,0],
            "points":[[-base,0,0],[4000-base,0,0]]});
        reject_uncertain(
            json!([seed,{"op":"translate","target":{"ref":"p"},"delta":[move_mm,0,0]}]),
        );
        ok(
            &mut Document::default(),
            "apply",
            json!([seed,{"op":"translate","target":{"ref":"p"},"delta":[1000,0,0]}]),
        );
    }
}
