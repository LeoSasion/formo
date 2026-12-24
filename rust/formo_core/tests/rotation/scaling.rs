// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

fn edit(target: &Value, factors: [f64; 3], anchor: [f64; 3]) -> Value {
    json!({"op":"scale", "target":target,"factors":factors,"anchor":anchor})
}

#[test]
fn scale_about_an_external_world_point_keeps_rotated_local_axes() {
    let mut d = Document::default();
    let made = ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","size":[2000,1000],"origin":[1000,2000,0],"as":"r"},
            {"op":"rotate","target":{"ref":"r"},"axis":"z","degrees":90}
        ]),
    );
    let target = json!({"id":made["events"][0]["changes"]["created"][0]});
    let steps = json!([
        {"op":"scale_about","target":target,"pivot":[3000,1000,0],"factors":[2,3,1]},
        {"op":"measure","target":target}
    ]);
    let before = d.export_fm();
    let mut invalid = steps.clone();
    invalid[0]["pivot"] = json!([4096010, 0, 0]);
    let failed = send(&mut d, "apply", invalid);
    assert_eq!(failed["error"]["code"], "precision");
    assert_eq!(failed["events"], json!([]));
    assert_eq!(before, d.export_fm());
    let preview = ok(&mut d, "preview", steps.clone());
    assert_eq!(before, d.export_fm());
    let changed = ok(&mut d, "apply", steps);
    assert_eq!(changed["events"].as_array().unwrap().len(), 1);
    for reply in [&preview, &changed] {
        bounds(&reply["results"][1], [[-6., 3., 0.], [-3., 7., 0.]]);
    }
    let after = d.export_fm();
    ok(&mut d, "undo", json!([]));
    assert_eq!(before, d.export_fm());
    ok(&mut d, "redo", json!([]));
    assert_eq!(after, d.export_fm());
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
}

#[test]
fn a_sloped_plate_scales_about_the_fixed_local_corner_and_mid_depth() {
    let recipe: Value = serde_json::from_str(include_str!(
        "../../../../examples/model/scaled-profile.json"
    ))
    .unwrap();
    let mut doc = Document::default();
    let original = doc.export_fm();
    let preview = ok(&mut doc, "preview", recipe["steps"].clone());
    assert_eq!(doc.export_fm(), original);
    assert_eq!(preview["events"], json!([]));
    let done = ok(&mut doc, "apply", recipe["steps"].clone());
    assert_eq!(done["events"].as_array().unwrap().len(), 1);
    for reply in [&done, &preview] {
        let rows = &reply["results"];
        bounds(&rows[3], [[1., 2.775, 0.9], [6., 5.475, 3.1]]);
        let instance = &rows[4]["instances"][0];
        let origin = &instance["object"]["translation"];
        for (i, expected) in [1., 3.075, 0.9].into_iter().enumerate() {
            near(&origin[i], expected);
        }
        near(&instance["axes"][2][1], 0.6);
    }
    let saved = doc.export_fm();
    let mut reopened = Document::from_fm(&saved).unwrap();
    assert_eq!(saved, reopened.export_fm());
    let id = &done["events"][0]["changes"]["created"][0];
    let query = ok(
        &mut reopened,
        "apply",
        json!([
            {"op":"set_height","target":{"id":id},"height":750},
            {"op":"measure","target":{"id":id}}
        ]),
    );
    bounds(&query["results"][1], [[1., 2.625, 0.9], [6., 5.475, 3.3]]);
    ok(&mut doc, "undo", json!([]));
    assert_eq!(original, doc.export_fm());
    ok(&mut doc, "redo", json!([]));
    assert_eq!(saved, doc.export_fm());
}

#[test]
fn through_cut_retains_its_graph_and_moves_again_after_reopening() {
    let mut doc = Document::default();
    let opening: Value =
        serde_json::from_str(include_str!("../../../../examples/model/free-window.json")).unwrap();
    let start = ok(
        &mut doc,
        "apply",
        json!(opening["steps"].as_array().unwrap()[..4]),
    );
    let target = json!({"id":start["events"][0]["changes"]["created"][0]});
    let read = json!({"op":"read_meshes","targets":[target],"with_attributes":true});
    let handle = |r: &Value| r["instances"][0]["handle"].clone();
    let previous = ok(&mut doc, "query", json!([read]));
    let old = handle(&previous["results"][0]);
    let check = json!({"op":"resolve_elements","target":target,"from":old,"elements":[
        {"kind":"face","index":6},{"kind":"edge","index":13},{"kind":"vertex","index":2}
    ]});
    let inspect = json!({"op":"inspect","target":target});
    let before = doc.export_fm();
    let changed = ok(
        &mut doc,
        "apply",
        json!([
            edit(&target, [1.25, 1., 1.5], [0.5, 0., 0.]),
            read,
            check,
            inspect
        ]),
    );
    let current = handle(&changed["results"][1]);
    assert_ne!(old["stamp"], current["stamp"]);
    near(&changed["results"][3]["topology"]["volume_m3"], 3.825);
    let after = doc.export_fm();
    ok(&mut doc, "undo", json!([]));
    assert_eq!(before, doc.export_fm());
    ok(&mut doc, "redo", json!([]));
    assert_eq!(after, doc.export_fm());
    let mut doc = Document::from_fm(&after).unwrap();
    assert_eq!(after, doc.export_fm());
    let result = ok(&mut doc, "query", json!([check, read]));
    assert_eq!(
        result["results"][0]["matches"],
        changed["results"][2]["matches"]
    );
    for (i, index) in [6, 13, 2].into_iter().enumerate() {
        assert_eq!(
            result["results"][0]["matches"][i]["targets"],
            json!([index])
        );
    }
    let moved = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"edit_topology","target":target,"expected":handle(&result["results"][1]),"edit":opening["steps"][4]["edit"]},inspect
        ]),
    );
    near(&moved["results"][1]["topology"]["volume_m3"], 3.69);
}

#[test]
fn scaled_profile_holes_cylinder_and_wire_keep_their_edit_semantics() {
    let mut doc = Document::default();
    let p = json!({"ref":"p"});
    let new = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"polygon","as":"p","vertices":[[0,0],[4000,0],[4000,4000],[0,4000]],"holes":[[[1000,1000],[2000,1000],[2000,2000],[1000,2000]]]},
            edit(&p,[0.5,2.,1.],[0.5;3]),
            {"op":"extrude","target":p,"height":500},
            edit(&p,[2.,0.5,1.5],[0.;3]),
            {"op":"inspect","target":p},
            {"op":"cylinder","as":"c","segments":48,"radius":400,"height":2000},
            edit(&json!({"ref":"c"}),[1.5,1.5,0.5],[0.5;3]),
            {"op":"linework","as":"w","points":[[100,100,100],[100,200,100],[250,200,100]]},
            edit(&json!({"ref":"w"}),[2.,1.5,2.],[1.,1.,0.]),
            {"op":"measure","target":{"ref":"w"}}
        ]),
    );
    near(&new["results"][4]["topology"]["volume_m3"], 11.25);
    bounds(&new["results"][9], [[-0.05, 0.05, 0.1], [0.25, 0.2, 0.1]]);
    let saved = doc.export_fm();
    let mut doc = Document::from_fm(&saved).unwrap();
    assert_eq!(saved, doc.export_fm());
    let cylinder = json!({"id":new["events"][0]["changes"]["created"][1]});
    let invalid = send(
        &mut doc,
        "apply",
        json!([edit(&cylinder, [1.2, 1., 1.], [0.; 3])]),
    );
    assert_eq!(invalid["error"]["code"], "curve");
    assert_eq!(saved, doc.export_fm());
}

#[test]
fn rejected_factors_or_protected_leaves_publish_nothing() {
    for (seed, factors, anchor, code) in [
        (triangle(), [0., 1., 1.], [0.; 3], "scale"),
        (triangle(), [2., -1., 1.], [0.; 3], "scale"),
        (triangle(), [1.1, 1., 1.], [1.001, 0., 0.], "scale"),
        (triangle(), [1., 1., 2.], [0.; 3], "unchanged"),
        (
            json!({"op":"rectangle","as":"p","size":[1,300]}),
            [0.05, 1., 1.],
            [0.; 3],
            "size",
        ),
        (
            json!({"op":"rectangle","as":"p","size":[2048000,300]}),
            [1.00000004, 1., 1.],
            [0.; 3],
            "precision",
        ),
    ] {
        let mut doc = Document::default();
        let before = doc.export_fm();
        let steps = json!([seed, edit(&json!({"ref":"p"}), factors, anchor)]);
        let failed = send(&mut doc, "apply", steps);
        assert_eq!(failed["error"]["code"], code, "{failed}");
        assert_eq!(failed["events"], json!([]));
        assert_eq!(doc.export_fm(), before);
    }
    for (op, reason) in [
        (
            json!({"op":"make_component","target":{"ref":"p"}}),
            "shared_geometry",
        ),
        (
            json!({"op":"edit_objects","targets":[{"ref":"p"}],"edit":{"op":"set_locked","locked":true}}),
            "locked",
        ),
    ] {
        let mut doc = Document::default();
        let failed = send(
            &mut doc,
            "apply",
            json!([triangle(), op, edit(&json!({"ref":"p"}), [2.; 3], [0.; 3])]),
        );
        assert_eq!(failed["error"]["code"], reason, "{failed}");
        assert_eq!(failed["events"], json!([]));
    }
}

#[test]
fn scaling_then_extruding_keeps_existing_dimension_anchors_on_the_base() {
    for seed in [
        json!({"op":"polygon","as":"p","vertices":[[0,0],[2000,0],[0,1000]]}),
        json!({"op":"rectangle","as":"p","size":[2000,1000]}),
        json!({"op":"linework","as":"p","points":[[0,0,0],[2000,0,0],[0,1000,0]],"edges":[[1,2],[0,2],[0,1]]}),
    ] {
        let mut doc = Document::default();
        let out = ok(
            &mut doc,
            "apply",
            json!([seed, {"op":"add_dimension","target":{"ref":"p"},"binding":{"kind":"span","axis":"y"},"offset":[300,0,0]}]),
        );
        let target = json!({"id":out["events"][0]["changes"]["created"][0]});
        let original = doc.export_fm();
        let dims = json!({"op":"list_dimensions","limit":10});
        let initial = ok(&mut doc, "query", json!([dims]))["results"][0]["items"][0].clone();
        for reverse in [false, true] {
            let mut doc = Document::from_fm(&original).unwrap();
            let mut steps = vec![edit(&target, [2., 1., 1.], [0.; 3])];
            if seed["op"] == "linework" {
                steps.push(json!({"op":"fill_profile","target":target}));
            }
            steps.push(json!({"op":"extrude","target":target,"reverse":reverse,"height":500}));
            ok(&mut doc, "apply", json!(steps));
            let saved = doc.export_fm();
            let check = |doc: &mut Document| {
                let reply = ok(doc, "query", json!([dims]));
                let row = &reply["results"][0]["items"][0];
                for key in 0..2 {
                    let mut expected = initial["anchors_m"][key].clone();
                    expected[0] = json!(expected[0].as_f64().unwrap() * 2.);
                    assert_eq!(row["anchors_m"][key], expected, "{seed} {reverse} {key}");
                }
            };
            check(&mut doc);
            check(&mut Document::from_fm(&saved).unwrap());
            ok(&mut doc, "undo", json!([]));
            assert_eq!(original, doc.export_fm());
            ok(&mut doc, "redo", json!([]));
            assert_eq!(saved, doc.export_fm());
        }
    }
}

#[test]
fn unsorted_directed_boundary_order_survives_scaling_and_raising() {
    let recipe: Value =
        serde_json::from_str(include_str!("../../../../examples/model/fill-profile.json")).unwrap();
    let mut doc = Document::default();
    let target = json!({"ref":"slab"});
    let read = json!({"op":"read_meshes","targets":[target]});
    let r = ok(
        &mut doc,
        "apply",
        json!([
            recipe["steps"][0],
            recipe["steps"][1],
            read,
            edit(&target, [2., 1., 1.], [0.; 3]),
            read,
            recipe["steps"][3],
            edit(&target, [0.5, 1., 2.], [0.; 3]),
            recipe["steps"][4]
        ]),
    );
    for key in ["edges", "faces"] {
        assert_eq!(
            r["results"][2]["definitions"][0][key],
            r["results"][4]["definitions"][0][key]
        );
    }
    near(&r["results"][7]["topology"]["volume_m3"], 10.);
    let saved = doc.export_fm();
    assert_eq!(saved, Document::from_fm(&saved).unwrap().export_fm());
}

fn expect_precision(seed: Value, anchor_x: f64) {
    let mut doc = Document::default();
    let saved = doc.export_fm();
    let rejected = send(
        &mut doc,
        "apply",
        json!([
            seed,
            edit(&json!({"ref":"p"}), [0.625, 1., 1.], [anchor_x, 0., 0.])
        ]),
    );
    assert_eq!(
        rejected["error"]["code"], "precision",
        "{}",
        rejected["error"]
    );
    assert_eq!(rejected["events"], json!([]));
    assert_eq!(doc.export_fm(), saved);
}

// Exact 12th, 15th and 17th f32 steps above 900 m, expressed in mm.
// The two edge increments reverse order after the local multiplication.
const STEP_MM: f64 = 1000. / 16384.;
const XA: f64 = 900_000. + 12. * STEP_MM;
const XB: f64 = 900_000. + 15. * STEP_MM;
const XC: f64 = 900_000. + 17. * STEP_MM;

#[test]
fn rounding_must_not_reverse_a_thin_face() {
    expect_precision(
        json!({"op":"build_mesh","as":"p","mesh":{"points":[[XA,0,0],[XB,1000,0],[XC,2000,0]],"faces":[[[0,1,2]]]}}),
        0.2,
    );
}

#[test]
fn rounding_must_not_reverse_a_closed_component_even_among_other_shells() {
    let mut mesh = json!({"points":[[XA,0,0],[XB,1000,0],[XC,1000,1000],[XB,0,1000]],"faces":[[[0,2,1]],[[0,1,3]],[[1,2,3]],[[2,0,3]]]});
    for multi in [false, true] {
        if multi {
            mesh["points"].as_array_mut().unwrap().extend([
                json!([XA, 4000, 0]),
                json!([XC, 4000, 0]),
                json!([XA, 8000, 0]),
                json!([XA, 4000, 4000]),
            ]);
            mesh["faces"].as_array_mut().unwrap().extend([
                json!([[4, 6, 5]]),
                json!([[4, 5, 7]]),
                json!([[5, 6, 7]]),
                json!([[6, 4, 7]]),
            ]);
        }
        expect_precision(json!({"op":"build_mesh","as":"p","mesh":mesh}), 0.2);
    }
}

#[test]
fn distinct_planes_must_not_collapse_in_a_wire() {
    for interior in [false, true] {
        let mut points = vec![[1800000.732421875, 0., 0.], [1800000.8544921875, 1000., 0.]];
        if interior {
            points.extend([[1799000., 2000., 0.], [1801000., 3000., 0.]]);
        }
        expect_precision(
            json!({"op":"linework","as":"p","origin":[-1000000,0,0],"points":points}),
            0.5,
        );
    }
}

#[test]
fn first_scale_retains_explicit_lineage_but_never_guesses_a_compact_handle() {
    for (seed, explicit) in [
        (triangle(), true),
        (json!({"op":"rectangle","as":"p","size":[2000,1000]}), false),
    ] {
        let mut doc = Document::default();
        let initial = ok(
            &mut doc,
            "apply",
            json!([seed,{"op":"read_meshes","targets":[{"ref":"p"}]}]),
        );
        let old = &initial["results"][1]["instances"][0]["handle"];
        let target = json!({"id":initial["events"][0]["changes"]["created"][0]});
        let read = json!({"op":"resolve_elements","target":target,"from":old,
            "elements":[{"kind":"vertex","index":2},{"kind":"edge","index":1},{"kind":"face","index":0}]});
        let base = doc.export_fm();
        ok(
            &mut doc,
            "apply",
            json!([edit(&target, [1.5, 2., 1.], [0.5; 3])]),
        );
        let saved = doc.export_fm();
        let check = |doc: &mut Document, known| {
            let reply = ok(doc, "query", json!([read]));
            let rows = reply["results"][0]["matches"].as_array().unwrap();
            assert_eq!(rows.len(), 3);
            for (row, index) in rows.iter().zip([2, 1, 0]) {
                assert_eq!(row["state"], if known { "unique" } else { "stale" });
                assert_eq!(
                    row["targets"],
                    if known { json!([index]) } else { json!([]) }
                );
            }
        };
        check(&mut doc, explicit);
        check(&mut Document::from_fm(&saved).unwrap(), explicit);
        ok(&mut doc, "undo", json!([]));
        assert_eq!(base, doc.export_fm());
        check(&mut doc, true);
        ok(&mut doc, "redo", json!([]));
        assert_eq!(saved, doc.export_fm());
        check(&mut doc, explicit);
    }
}
