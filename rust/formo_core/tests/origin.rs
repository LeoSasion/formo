// SPDX-License-Identifier: GPL-3.0-or-later
//! Selection is by supported placement, in model precision, never by centroid.
use formo_api::{Outcome, Reply};
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

fn request(doc: &mut Document, unit: &str, action: &str, steps: Value) -> Reply {
    let body =
        json!({"version":1,"unit":unit,"action":action,"base":doc.status().revision,"steps":steps});
    doc.execute_json(Access::OWNER, &serde_json::to_vec(&body).unwrap())
}

fn run(doc: &mut Document, unit: &str, action: &str, steps: Value) -> Reply {
    let r = request(doc, unit, action, steps);
    assert!(r.ok, "{:?}", r.error);
    r
}

fn ids(result: &Outcome, expected: usize) -> Vec<&str> {
    let Outcome::Objects { total, items } = result else {
        panic!("unexpected result")
    };
    assert_eq!(*total, expected);
    items.iter().map(|item| item.id.as_str()).collect()
}

#[test]
fn origin_selection_observes_batch_changes_and_survives_reopen() {
    let mut doc = Document::default();
    let grid = json!([
        {"op":"box","as":"master","name":"支座","size":[1000,1000,500]},
        {"op":"make_component","target":{"ref":"master"}},
        {"op":"place_instances","target":{"ref":"master"},"grid":{
           "origin":[1000,0,0],"spacing":[1000,-2000,3000],"counts":[25,20,10]}},
        {"op":"find_objects","filter":{"origin":[14000,-10000,6000],"instances_of":{"ref":"master"}},"as":"inside"},
        {"op":"rename","target":{"ref":"inside"},"name":"洞口边"},
        {"op":"translate","target":{"ref":"inside"},"delta":[0,500,0]},
        {"op":"find_objects","filter":{"origin":[14000,-10000,6000]}},
        {"op":"find_objects","filter":{"origin":{"min":[14000,-10000,6000],"max":[14000,-9500,6000]},"name":"洞口边"}}
    ]);
    let preview = run(&mut doc, "mm", "preview", grid.clone());
    assert!(preview.events.is_empty());
    let added = run(&mut doc, "mm", "apply", grid);
    let refs = &added.events[0].changes.created;
    assert_eq!(refs.len(), 5001);
    let inside = &refs[1 + 13 + 5 * 25 + 2 * 500];
    assert_eq!(ids(&added.results[3], 1), [inside]);
    assert!(ids(&added.results[6], 0).is_empty());
    assert_eq!(ids(&added.results[7], 1), [inside]);

    let saved = doc.export_fm();
    let mut open = Document::from_fm(&saved).unwrap();
    let query = json!([
        {"op":"find_objects","filter":{"origin":[14,-9.5,6]},"as":"at"},
        {"op":"find_objects","filter":{"instances_of":{"ref":"at"},"origin":{"min":[1,-38,6],"max":[25,0,6]}},"offset":137,"limit":2},
        {"op":"find_objects","filter":{"origin":[14.5,-9,6.25]}}
    ]);
    let a = run(&mut doc, "m", "query", query.clone());
    let b = run(&mut open, "m", "query", query);
    assert_eq!(a.results, b.results);
    assert_eq!(ids(&a.results[0], 1), [inside]);
    assert_eq!(ids(&a.results[1], 500), [&refs[1138], inside]);
    assert!(ids(&a.results[2], 0).is_empty());

    let moved = run(
        &mut open,
        "cm",
        "apply",
        json!([
          {"op":"find_objects","filter":{"origin":[1400,-950,600]},"as":"a"},
          {"op":"rotate_z","target":{"ref":"a"},"degrees":90,"pivot":[0,0]},
          {"op":"find_objects","filter":{"origin":[950,1400,600]},"as":"b"},
          {"op":"find_objects","filter":{"origin":[1400,-950,600]}}
        ]),
    );
    assert_eq!(ids(&moved.results[2], 1), [inside]);
    assert!(ids(&moved.results[3], 0).is_empty());
    assert_eq!(
        moved.events[0].changes.updated,
        std::slice::from_ref(inside)
    );
    let after = open.export_fm();
    run(&mut open, "m", "undo", json!([]));
    assert_eq!(open.export_fm(), saved);
    run(&mut open, "m", "redo", json!([]));
    assert_eq!(open.export_fm(), after);
}

#[test]
fn point_is_exact_in_model_units_and_ambiguity_aborts_the_batch() {
    let mut doc = Document::default();
    let r = run(
        &mut doc,
        "in",
        "apply",
        json!([
            {"op":"box","size":[2,4,6],"origin":[48,12,-24]},
            {"op":"box","size":[2,4,6],"origin":[48.01,12,-24]}
        ]),
    );
    let first = &r.events[0].changes.created[0];
    for (unit, xyz) in [
        ("mm", [1219.2, 304.8, -609.6]),
        ("cm", [121.92, 30.48, -60.96]),
        ("m", [1.2192, 0.3048, -0.6096]),
        ("ft", [4., 1., -2.]),
        ("in", [48., 12., -24.]),
    ] {
        let item = run(
            &mut doc,
            unit,
            "query",
            json!([{"op":"find_objects","filter":{"origin":xyz},"as":"hit"}]),
        );
        assert_eq!(ids(&item.results[0], 1), [first]);
    }
    let bytes = doc.export_fm();
    let rev = doc.status().revision;
    for (p, code) in [
        (json!([48, 12, -24]), "ambiguous"),
        (json!([49, 12, -24]), "not_found"),
        (json!([1e14, 0, 0]), "range"),
        (
            json!({"min":[48.000000001,12,-24],"max":[48,12,-24]}),
            "invalid_filter",
        ),
    ] {
        let result = request(
            &mut doc,
            "in",
            "apply",
            json!([
               {"op":"define_layer","name":"extra"},
               {"op":"box","origin":[48,12,-24],"size":[1,1,1]},
               {"op":"find_objects","filter":{"origin":p},"limit":1,"as":"single"}
            ]),
        );
        let fault = result.error.unwrap();
        assert_eq!(fault.code, code);
        assert_eq!(fault.step, Some(2));
        assert_eq!(rev, result.revision);
        assert!(result.events.is_empty() && result.results.is_empty());
        assert_eq!(doc.export_fm(), bytes);
    }
    for p in [
        json!([1, 2]),
        json!({"min":[1,2,3]}),
        json!({"min":[0,0,0],"max":[1,2,3],"extra":true}),
    ] {
        assert!(
            !request(
                &mut doc,
                "m",
                "query",
                json!([{"op":"find_objects","filter":{"origin":p}}])
            )
            .ok
        );
    }
}

#[test]
fn closed_world_bounds_filter_uses_current_measurement_not_origin_or_solid_membership() {
    let mut doc = Document::default();
    let seed = run(
        &mut doc,
        "mm",
        "apply",
        json!([
            {"op":"box","as":"column","size":[250,500,6400],"origin":[2000,0,0]},
            {"op":"make_component","target":{"ref":"column"}},
            {"op":"instance","target":{"ref":"column"},"origin":[7000,0,0],"as":"peer"},
            {"op":"rotate_z","target":{"ref":"peer"},"degrees":90},
            {"op":"polygon","as":"slab","vertices":[[0,0],[10000,0],[10000,8000],[0,8000]],
             "holes":[[[4000,2000],[4000,4000],[6000,4000],[6000,2000]]]}
        ]),
    );
    let ids0 = &seed.events[0].changes.created;
    let world = json!([
        {"op":"find_objects","filter":{"bounds":{"relation":"intersects",
           "min":[0,-1,320],"max":[1000,200,320]}},"limit":1,"offset":1},
        {"op":"find_objects","filter":{"bounds":{"relation":"inside",
           "min":[650,0,0],"max":[700,25,640]}},"as":"rotated"},
        {"op":"find_objects","filter":{"bounds":{"relation":"contains",
           "min":[650,0,640],"max":[650,0,640]},"instances_of":{"ref":"rotated"}}},
        {"op":"find_objects","filter":{"bounds":{"relation":"contains",
           "min":[450,225,0],"max":[550,375,0]}}},
        {"op":"find_objects","filter":{"origin":[700,0,0],"bounds":{"relation":"intersects",
           "min":[650,0,0],"max":[650,0,1]}}},
        {"op":"find_objects","filter":{"origin":[200,0,0],"bounds":{"relation":"intersects",
           "min":[650,0,0],"max":[650,0,1]}}}
    ]);
    let q = run(&mut doc, "cm", "query", world.clone());
    for (i, hit) in [1, 1, 1, 2, 1].into_iter().enumerate() {
        assert_eq!(ids(&q.results[i], if i == 0 { 2 } else { 1 }), [&ids0[hit]]);
    }
    assert!(ids(&q.results[5], 0).is_empty());
    let mut opened = Document::from_fm(&doc.export_fm()).unwrap();
    assert_eq!(q.results, run(&mut opened, "cm", "query", world).results);
}

#[test]
fn extents_follow_staged_promotion_extrusion_forks_and_edits() {
    let mut doc = Document::default();
    let seed = run(
        &mut doc,
        "m",
        "apply",
        json!([
            {"op":"rectangle","size":[1,2],"origin":[3,0,0]}
        ]),
    );
    let old = doc.export_fm();
    let first = &seed.events[0].changes.created[0];
    let floor = json!({"bounds":{"relation":"intersects","min":[0,-1,2],"max":[10,10,2]}});
    let steps = json!([
        {"op":"find_objects","filter":floor},
        {"op":"extrude","target":{"id":first},"height":4},
        {"op":"find_objects","filter":floor,"as":"main"},
        {"op":"make_component","target":{"ref":"main"}},
        {"op":"place_instances","target":{"ref":"main"},"origins":[[6,1,0],[9,1,0]]},
        {"op":"make_unique","target":{"ref":"main"}},
        {"op":"find_objects","filter":floor},
        {"op":"edit_objects","targets":{"filter":floor,"expected":3},
         "edit":{"op":"translate","delta":[0,0,3]}},
        {"op":"find_objects","filter":floor},
        {"op":"find_objects","filter":{"bounds":{"relation":"contains","min":[6,1,4],"max":[7,3,6]}}}
    ]);
    let p = run(&mut doc, "m", "preview", steps.clone());
    assert!(ids(&p.results[0], 0).is_empty());
    assert_eq!(doc.export_fm(), old);
    let made = run(&mut doc, "m", "apply", steps);
    let added = &made.events[0].changes.created;
    assert_eq!(ids(&made.results[2], 1), [first]);
    assert_eq!(ids(&made.results[6], 3), [first, &added[0], &added[1]]);
    assert!(ids(&made.results[8], 0).is_empty());
    assert_eq!(ids(&made.results[9], 1), [&added[0]]);
    let now = doc.export_fm();
    run(&mut doc, "m", "undo", json!([]));
    assert_eq!(doc.export_fm(), old);
    run(&mut doc, "m", "redo", json!([]));
    assert_eq!(doc.export_fm(), now);
}

#[test]
fn invalid_bounds_and_count_mismatches_preserve_document_and_redo() {
    let mut doc = Document::default();
    let added = run(&mut doc, "m", "apply", json!([{"op":"box","size":[1,2,3]}]));
    let id = &added.events[0].changes.created[0];
    run(
        &mut doc,
        "m",
        "apply",
        json!([{"op":"translate","target":{"id":id},"delta":[0,0,1]}]),
    );
    let saved = doc.export_fm();
    run(&mut doc, "m", "undo", json!([]));
    let rev = doc.status().revision;
    let before = doc.export_fm();
    for (min, max, code) in [
        (1.000000001, 1.0, "invalid_filter"),
        (-1e13, 1.0, "range"),
        (1., 2., "count_mismatch"),
    ] {
        let bad = request(
            &mut doc,
            "m",
            "apply",
            json!([
                {"op":"rename","target":{"id":id},"name":"changed"},
                {"op":"edit_objects","targets":{"expected":2,"filter":{"bounds":{"relation":"intersects",
                    "min":[min,0,0],"max":[max,0,0]}}},"edit":{"op":"translate","delta":[1,0,0]}}
            ]),
        );
        assert_eq!(bad.error.unwrap().code, code);
        assert!(bad.events.is_empty() && bad.results.is_empty());
        assert_eq!(bad.revision, rev);
        assert_eq!(doc.export_fm(), before);
    }
    run(&mut doc, "m", "redo", json!([]));
    assert_eq!(doc.export_fm(), saved);
}
