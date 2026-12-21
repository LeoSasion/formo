// SPDX-License-Identifier: GPL-3.0-or-later
//! A stroke crosses original seams. Every child stays in its own face's
//! lineage, even when the two material sides or edge directions differ.
use super::*;

#[path = "span/junction.rs"]
mod junction;

fn sheet() -> Value {
    let mut example: Value =
        serde_json::from_str(include_str!("../../../../examples/model/span-panels.json")).unwrap();
    example["steps"][0].take()
}

fn span() -> Value {
    json!({"kind":"cut_across","faces":[0,1,2],"ends":[
        {"edge":7,"parameter":0.5},{"edge":3,"parameter":0.5}],
        "join_crossings":true})
}

fn length(a: &Value) -> usize {
    a.as_array().unwrap().len()
}

fn size(g: &Value) -> [usize; 3] {
    ["points", "edges", "faces"].map(|name| length(&g[name]))
}

fn check_crossing(g: &Value, p: [f64; 3]) {
    let at: Vec<_> = g["points"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .filter(|(_, q)| (0..3).all(|i| (q[i].as_f64().unwrap() - p[i]).abs() < 1e-6))
        .map(|(i, _)| json!(i))
        .collect();
    assert_eq!(at.len(), 1, "{p:?}");
    let uses = |items: &Value| items.as_array().unwrap().contains(&at[0]);
    assert_eq!(
        g["edges"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| uses(e))
            .count(),
        4
    );
    assert_eq!(
        g["faces"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| uses(&f[0]))
            .count(),
        4
    );
}

#[test]
fn a_collinear_wire_is_shared_even_when_partition_interpolation_is_inexact() {
    let mut doc = Document::default();
    let mut panel = sheet();
    for i in 4..8 {
        panel["mesh"]["points"][i][1] = json!(4000);
        panel["mesh"]["points"][i][2] = json!(0);
    }
    panel["mesh"]["points"]
        .as_array_mut()
        .unwrap()
        .extend([json!([750, 1125, 0]), json!([1500, 1250, 0])]);
    panel["mesh"]["edges"]
        .as_array_mut()
        .unwrap()
        .push(json!([8, 9]));
    let mut stroke = span();
    stroke["ends"][0]["parameter"] = json!(0.75);
    let mut strict = stroke.clone();
    strict["join_crossings"] = json!(false);
    let denied = send(&mut doc, "preview", json!([panel, change(strict)]));
    assert_eq!(denied["error"]["code"], "crossing");
    let reply = ok(
        &mut doc,
        "apply",
        json!([panel, change(stroke), read(&json!({"ref":"line"}))]),
    );
    let g = &reply["results"][2]["definitions"][0];
    assert_eq!(size(g), [14, 19, 6]);
    let wire = g["edges"][10].as_array().unwrap();
    assert_eq!(
        g["faces"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| wire.iter().all(|i| f[0].as_array().unwrap().contains(i)))
            .count(),
        2
    );
}

#[test]
fn rounding_cannot_transfer_an_intact_hole_to_the_other_side() {
    let mut doc = Document::default();
    let u = 1. / 16384.;
    let mut panel = sheet();
    for i in 0..8 {
        panel["mesh"]["points"][i][1] = json!(if i < 4 { 511000 } else { 513000 });
        panel["mesh"]["points"][i][2] = json!(0);
    }
    for (x, k) in [(2375., 5.), (3375., 7.), (2937.5, 6.)] {
        panel["mesh"]["points"]
            .as_array_mut()
            .unwrap()
            .push(json!([x, 1000. * (512. + k * u), 0]));
    }
    panel["mesh"]["faces"][1]
        .as_array_mut()
        .unwrap()
        .push(json!([8, 9, 10]));
    let mut stroke = span();
    let d = 0.000024;
    stroke["ends"][0]["parameter"] = json!((1. - d) * 0.5);
    stroke["ends"][1]["parameter"] = json!((1. + 12. * u + d) * 0.5);
    let rejected = send(&mut doc, "apply", json!([panel, change(stroke)]));
    assert_eq!(
        rejected["error"]["code"],
        "precision",
        "{:?}",
        rejected.get("error")
    );
    assert_eq!(rejected["error"]["step"], 1);
    assert_eq!(rejected["events"], json!([]));
}

#[test]
fn corner_identity_is_independent_of_which_incident_edge_represents_it() {
    let mut doc = Document::default();
    let mut plate = sheet();
    plate["mesh"]["hidden"] = json!([0]);
    for (edge, t) in [(0, 0.), (7, 1.)] {
        let mut stroke = span();
        stroke["ends"][0] = json!({"edge":edge,"parameter":t});
        let made = ok(
            &mut doc,
            "preview",
            json!([plate, change(stroke), read(&json!({"ref":"line"}))]),
        );
        assert_eq!(size(&made["results"][2]["definitions"][0]), [11, 16, 6]);
    }
    plate["mesh"]["hidden"] = json!([0, 7]);
    let mut stroke = span();
    stroke["ends"][0] = json!({"edge":0,"parameter":0.});
    assert_eq!(
        send(&mut doc, "apply", json!([plate, change(stroke)]))["ok"],
        false
    );
}

#[test]
fn a_boundary_pick_is_not_a_second_crossing() {
    let mut doc = Document::default();
    let source = json!({"op":"build_mesh","as":"line","mesh":{
        "points":[[0,0,0],[2000,0,0],[4000,2000,0],[2000,4000,0],[0,4000,0],[6000,0,0],[6000,4000,0]],
        "edges":[[0,1],[1,2],[2,3],[3,4],[4,0],[1,5],[5,6],[6,3]],
        "faces":[[[0,1,2,3,4]],[[1,5,6,3,2]]] }});
    let stroke = json!({"kind":"cut_across","faces":[0,1],"ends":[
        {"edge":1,"parameter":0.5},{"edge":7,"parameter":0.75}]});
    let result = ok(
        &mut doc,
        "apply",
        json!([source, change(stroke), read(&json!({"ref":"line"}))]),
    );
    let g = &result["results"][2]["definitions"][0];
    assert_eq!(size(g), [10, 13, 4]);
    check_crossing(g, [3., 3., 0.]);
}

#[test]
fn one_stroke_crosses_two_oppositely_ordered_seams_and_replays_as_one() {
    for reverse in [false, true] {
        let mut doc = Document::default();
        let start = ok(&mut doc, "apply", json!([sheet()]));
        let id = &start["events"][0]["changes"]["created"][0];
        let target = json!({"id":id});
        let before = doc.export_fm();
        let query = ok(&mut doc, "query", json!([read(&target)]));
        let handle = &query["results"][0]["instances"][0]["handle"];
        let mut stroke = span();
        if reverse {
            stroke["faces"].as_array_mut().unwrap().reverse();
            stroke["ends"].as_array_mut().unwrap().reverse();
        }
        let cut = json!({"op":"edit_topology","target":target,"expected":handle,"edit":stroke});
        let rebind = json!({"op":"resolve_elements","target":target,"from":handle,"elements":[
            {"kind":"face","index":0},{"kind":"face","index":1},{"kind":"face","index":2},
            {"kind":"edge","index":8},{"kind":"edge","index":9},{"kind":"edge","index":0}]});
        let steps = json!([cut,read(&target),rebind,{"op":"inspect","target":target}]);
        let dry = ok(&mut doc, "preview", steps.clone());
        assert_eq!(dry["events"], json!([]));
        let stale = send(&mut doc, "apply", json!([cut, cut]));
        assert_eq!(stale["error"]["code"], "conflict");
        assert_eq!(stale["error"]["step"], 1);
        assert_eq!(stale["events"], json!([]));
        assert_eq!(doc.export_fm(), before);
        let done = ok(&mut doc, "apply", steps);
        assert_eq!(done["results"], dry["results"]);
        assert_eq!(length(&done["events"]), 1);
        assert_eq!(done["events"][0]["changes"]["updated"], json!([id]));
        let g = &done["results"][1]["definitions"][0];
        assert_eq!(size(g), [12, 17, 6]);
        for x in [2., 4.] {
            check_crossing(g, [x, 1.5, 0.75]);
        }
        let found = &done["results"][2]["matches"];
        for i in 0..5 {
            assert_eq!(found[i]["state"], "ambiguous");
            assert_eq!(length(&found[i]["targets"]), 2);
            assert_eq!(found[i]["targets"][0], [0, 1, 2, 8, 9][i]);
        }
        assert_eq!(found[5]["state"], "unique");
        assert_eq!(found[5]["targets"], json!([0]));
        let area = done["results"][3]["topology"]["area_m2"].as_f64().unwrap();
        assert!((area - 18. * 1.25_f64.sqrt()).abs() < 1e-6);
        let saved = doc.export_fm();
        ok(&mut doc, "undo", json!([]));
        assert_eq!(doc.export_fm(), before);
        ok(&mut doc, "redo", json!([]));
        assert_eq!(doc.export_fm(), saved);
        let mut opened = Document::from_fm(&saved).unwrap();
        let verified = ok(&mut opened, "query", json!([read(&target), rebind]));
        assert_eq!(verified["results"][0], done["results"][1]);
        assert_eq!(verified["results"][1], done["results"][2]);
    }
}

#[test]
fn rejects_skips_gaps_repeats_hidden_seams_and_folds_before_commit() {
    let mut doc = Document::default();
    let before = doc.export_fm();
    let mut folded = sheet();
    for i in [3, 4] {
        let p = &mut folded["mesh"]["points"][i][2];
        *p = json!(p.as_i64().unwrap() + 500);
    }
    let mut hidden = sheet();
    hidden["mesh"]["hidden"] = json!([9]);
    let mut gap = sheet();
    gap["mesh"]["faces"].as_array_mut().unwrap().remove(1);
    let mut cases = vec![
        (hidden, span()),
        (folded, span()),
        (gap, span()),
        (sheet(), joining(cut(0, (7, 0.5), (3, 0.5)))),
    ];
    for faces in [
        json!([0, 1, 0, 1, 2]),
        json!([]),
        json!([0, 2]),
        json!([0, 1, 99]),
        json!([0, 1, 2, 0]),
        json!([0]),
    ] {
        let mut stroke = span();
        stroke["faces"] = faces;
        cases.push((sheet(), stroke));
    }
    for (mesh, stroke) in cases {
        let input = json!([mesh, change(stroke)]);
        for action in ["preview", "apply"] {
            let failure = send(&mut doc, action, input.clone());
            assert_eq!(failure["ok"], false, "{input}");
            assert_eq!(failure["error"]["step"], 1, "{failure}");
            assert_eq!(failure["events"], json!([]));
            assert_eq!(doc.export_fm(), before);
        }
    }
}

#[test]
fn crosses_a_free_wire_without_welding_a_parallel_off_plane_copy() {
    let mut doc = Document::default();
    let mut mesh = sheet();
    mesh["mesh"]["points"].as_array_mut().unwrap().extend([
        json!([3000, 500, 250]),
        json!([3000, 2500, 1250]),
        json!([3300, 500, 250.02]),
        json!([3300, 2500, 1250.02]),
    ]);
    mesh["mesh"]["edges"]
        .as_array_mut()
        .unwrap()
        .extend([json!([8, 9]), json!([10, 11])]);
    let mut strict = span();
    strict["join_crossings"] = json!(false);
    let failure = send(&mut doc, "apply", json!([mesh, change(strict)]));
    assert_eq!(failure["error"]["code"], "crossing");
    let created = ok(
        &mut doc,
        "apply",
        json!([mesh, change(span()), read(&json!({"ref":"line"}))]),
    );
    let g = &created["results"][2]["definitions"][0];
    assert_eq!(size(g), [17, 21, 6]);
    for x in [2., 4.] {
        check_crossing(g, [x, 1.5, 0.75]);
    }
    let points = g["points"].as_array().unwrap();
    let at = points
        .iter()
        .position(|p| *p == json!([3., 1.5, 0.75]))
        .unwrap();
    assert_eq!(
        g["edges"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e.as_array().unwrap().contains(&json!(at)))
            .count(),
        4
    );
    assert_eq!(
        g["faces"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f[0].as_array().unwrap().contains(&json!(at)))
            .count(),
        2
    );
}

#[test]
fn exact_loose_wire_crossing_survives_inexact_partition_interpolation() {
    let mut doc = Document::default();
    let mut panel = sheet();
    for i in 4..8 {
        panel["mesh"]["points"][i][1] = json!(4000);
        panel["mesh"]["points"][i][2] = json!(3000);
    }
    panel["mesh"]["points"]
        .as_array_mut()
        .unwrap()
        .extend([json!([1500, 500, 375]), json!([1500, 2500, 1875])]);
    panel["mesh"]["edges"]
        .as_array_mut()
        .unwrap()
        .push(json!([8, 9]));
    let mut stroke = span();
    stroke["ends"][0]["parameter"] = json!(0.75);
    let mut strict = stroke.clone();
    strict["join_crossings"] = json!(false);
    let denied = send(&mut doc, "preview", json!([panel, change(strict)]));
    let reply = send(
        &mut doc,
        "apply",
        json!([panel, change(stroke), read(&json!({"ref":"line"}))]),
    );
    let g = &reply["results"][2]["definitions"][0];
    assert_eq!(
        denied["error"]["code"],
        "crossing",
        "joined {:?}, strict {:?}",
        reply.get("error"),
        denied["ok"]
    );
    assert_eq!(reply["ok"], true, "{:?}", reply.get("error"));
    assert_eq!(size(g), [15, 20, 6]);
    let v = g["points"]
        .as_array()
        .unwrap()
        .iter()
        .position(|p| *p == json!([1.5, 1.25, 0.9375]))
        .unwrap();
    assert_eq!(
        g["edges"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e.as_array().unwrap().contains(&json!(v)))
            .count(),
        4
    );
}

#[test]
fn intact_holes_stay_with_their_child_on_oblique_and_vertical_sheets() {
    for vertical in [true, false] {
        let mut plate = sheet();
        for [x, y] in [
            [2250, 500],
            [2750, 500],
            [2750, 1000],
            [3000, 2250],
            [3750, 2000],
            [3250, 2500],
        ] {
            plate["mesh"]["points"]
                .as_array_mut()
                .unwrap()
                .push(json!([x, y, y / 2]));
        }
        plate["mesh"]["faces"][1] = json!([[5, 6, 1, 2], [8, 10, 9], [11, 13, 12]]);
        // Same local edit with a different dominant projection and loop origin.
        for p in plate["mesh"]["points"].as_array_mut().unwrap() {
            let x = p[0].as_i64().unwrap();
            let y = p[1].as_i64().unwrap();
            *p = if vertical {
                json!([x, 250, y])
            } else {
                json!([x + y / 2, y - x / 2, x + y / 2 - y])
            };
        }
        let mut doc = Document::default();
        let made = ok(
            &mut doc,
            "apply",
            json!([plate, change(span()), read(&json!({"ref":"line"}))]),
        );
        let expected = &made["results"][2]["definitions"][0];
        assert_eq!(size(expected), [18, 23, 6]);
        // The compact FM snapshot can permute vertices after a split.
        let locate = |original: usize| {
            let q = &plate["mesh"]["points"][original];
            expected["points"]
                .as_array()
                .unwrap()
                .iter()
                .position(|p| {
                    (0..3).all(|i| p[i].as_f64().unwrap() == q[i].as_f64().unwrap() / 1000.)
                })
                .unwrap()
        };
        for (hole, outer) in [(locate(8), locate(1)), (locate(11), locate(5))] {
            let children = expected["faces"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|rings| {
                    length(rings) == 2 && rings[1].as_array().unwrap().contains(&json!(hole))
                })
                .collect::<Vec<_>>();
            assert_eq!(children.len(), 1, "{vertical} {hole} {expected}");
            assert!(children[0][0].as_array().unwrap().contains(&json!(outer)));
        }
        let mut reopened = Document::from_fm(&doc.export_fm()).unwrap();
        let target = json!({"id":made["events"][0]["changes"]["created"][0]});
        let after = ok(&mut reopened, "query", json!([read(&target)]));
        assert_eq!(&after["results"][0]["definitions"][0], expected);
    }
}

#[test]
fn a_full_sixty_four_face_stroke_is_one_change_and_one_more_never_partially_applies() {
    for n in [64_usize, 65] {
        let mut doc = Document::default();
        let points: Vec<_> = (0..=n)
            .flat_map(|i| [[i * 250, 0, 0], [i * 250, 1000, 750]])
            .collect();
        let faces: Vec<_> = (0..n)
            .map(|i| [[2 * i, 2 * i + 2, 2 * i + 3, 2 * i + 1]])
            .collect();
        let sheet = json!({"op":"build_mesh","as":"line","mesh":{"points":points,"faces":faces,"edges":[[0,1],[2*n,2*n+1]]}});
        let split = json!({"kind":"cut_across","faces":(0..n).collect::<Vec<_>>(),
            "ends":[{"edge":0,"parameter":0.5},{"edge":1,"parameter":0.5}]});
        let before = doc.export_fm();
        let res = send(
            &mut doc,
            "apply",
            json!([sheet, change(split), read(&json!({"ref":"line"}))]),
        );
        if n == 64 {
            assert_eq!(res["ok"], true, "{}", res["error"]);
            assert_eq!(length(&res["events"]), 1);
            assert_eq!(
                size(&res["results"][2]["definitions"][0]),
                [3 * (n + 1), 5 * n + 2, 2 * n]
            );
        } else {
            assert_eq!(res["error"]["code"], "limit");
            assert_eq!(res["events"], json!([]));
            assert_eq!(doc.export_fm(), before);
        }
    }
}
