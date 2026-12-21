// SPDX-License-Identifier: GPL-3.0-or-later
//! Batch edits retain input order, one history slot and the single-object semantics.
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
fn filtered_edit_is_staged_across_resource_changes_and_roundtrips() {
    let mut doc = Document::default();
    let make = run(
        &mut doc,
        "mm",
        "apply",
        json!([
            {"op":"box","size":[400,600,2800],"as":"seed"},
            {"op":"make_component","target":{"ref":"seed"}},
            {"op":"place_instances","target":{"ref":"seed"},"grid":{
              "origin":[4000,0,0],"counts":[25,20,10],"spacing":[4000,-4000,3000]}}
        ]),
    );
    let all = &make.events[0].changes.created;
    let original = doc.export_fm();
    let floor = json!({"filter":{"instances_of":{"id":all[0]},"origin":{
        "min":[4,-76,6],"max":[100,0,6]}},"expected":500});
    let chosen = json!({"filter":{"layer":"三层"},"expected":500});
    let recipe = json!([
        {"op":"define_layer","name":"三层"},
        {"op":"define_material","name":"黄","rgb":[125,89,5]},
        {"op":"edit_objects","targets":floor,"edit":{"op":"assign_layer","layer":"三层"}},
        {"op":"edit_objects","targets":chosen,"edit":{"op":"paint","material":"黄"}},
        {"op":"edit_objects","targets":chosen,"edit":{"op":"translate","delta":[0,0,0.5]}},
        {"op":"find_objects","filter":floor["filter"]},
        {"op":"find_objects","filter":{"origin":[56,-20,6.5],"layer":"三层","material":"黄"},"as":"mid"},
        {"op":"edit_objects","targets":[{"ref":"mid"},{"id":all[1001]}],
         "edit":{"op":"rename","names":["中心","起点"]}},
        {"op":"get","target":{"ref":"mid"}}
    ]);
    let plan = run(&mut doc, "m", "preview", recipe.clone());
    assert_eq!(doc.export_fm(), original);
    assert!(run(&mut doc, "m", "validate", recipe.clone())
        .results
        .is_empty());
    let result = run(&mut doc, "m", "apply", recipe);
    assert_eq!(plan.results, result.results);
    let c = &result.events[0].changes;
    assert_eq!(c.updated, all[1001..1501]);
    assert!(c.created.is_empty());
    assert_eq!(c.layers_added, ["三层"]);
    assert_eq!(c.materials_added, ["黄"]);
    assert_eq!(
        json!(result.results[2]),
        json!({"kind":"edited","count":500,"first_id":all[1001],"last_id":all[1500]})
    );
    assert_eq!(
        json!(result.results[7]),
        json!({"kind":"edited","count":2,"first_id":all[1139],"last_id":all[1001]})
    );
    assert!(ids(&result.results[5], 0).is_empty());
    assert_eq!(ids(&result.results[6], 1), [&all[1139]]);
    assert_eq!(json!(result.results[8])["object"]["name"], "中心");
    let after = doc.export_fm();
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    run(&mut doc, "mm", "undo", json!([]));
    assert_eq!(doc.export_fm(), original);
    run(&mut doc, "mm", "redo", json!([]));
    assert_eq!(doc.export_fm(), after);
}

#[test]
fn bulk_matches_individual_commands_on_new_and_existing_groups() {
    let mut doc = Document::default();
    let seed = run(
        &mut doc,
        "cm",
        "apply",
        json!([{"op":"box","size":[12,23,34],"origin":[20,30,40]}]),
    );
    let id = &seed.events[0].changes.created[0];
    let saved = doc.export_fm();
    let mut control = Document::from_fm(&saved).unwrap();
    let targets = json!([{"id":id},{"ref":"new"}]);
    let mut single = vec![json!({"op":"box","as":"new","size":[10,10,10]})];
    let mut steps = single.clone();
    for change in [
        json!({"op":"rotate_z","degrees":-90,"pivot":[2,7]}),
        json!({"op":"translate","delta":[11,12,13]}),
        json!({"op":"assign_layer","layer":"Layer 0"}),
    ] {
        steps.push(json!({"op":"edit_objects","targets":targets,"edit":change}));
        for item in targets.as_array().unwrap() {
            let mut op = change.clone();
            op["target"] = item.clone();
            single.push(op);
        }
    }
    for item in targets.as_array().unwrap() {
        let measure = json!({"op":"measure","target":item});
        single.push(measure.clone());
        steps.push(measure);
    }
    let expected = run(&mut control, "cm", "preview", json!(single));
    let actual = run(&mut doc, "cm", "preview", json!(steps));
    assert_eq!(expected.results[7..], actual.results[4..]);
    let done = run(&mut doc, "cm", "apply", json!(steps));
    assert_eq!(done.events[0].changes.updated, std::slice::from_ref(id));
    assert_eq!(done.events[0].changes.created.len(), 1);
    run(&mut doc, "cm", "undo", json!([]));
    assert_eq!(doc.export_fm(), saved);
}

#[test]
fn failures_keep_layers_revision_and_existing_redo_intact() {
    let mut doc = Document::default();
    let seed = run(
        &mut doc,
        "mm",
        "apply",
        json!([{"op":"box","size":[100,120,900],"name":"a"}]),
    );
    let id = &seed.events[0].changes.created[0];
    let t = json!({"id":id});
    let a = json!({"ref":"same"});
    let b = json!({"ref":"b"});
    let move_all = json!({"op":"translate","delta":[1,2,3]});
    let all = json!([t, b]);
    let before = doc.export_fm();
    run(
        &mut doc,
        "m",
        "apply",
        json!([{"op":"rename","target":t,"name":"retry"}]),
    );
    let after = doc.export_fm();
    let start = run(&mut doc, "m", "undo", json!([]));
    for (targets, edit, code, item) in [
        (json!([t, a]), move_all.clone(), "duplicate_target", Some(1)),
        (
            json!([b,{"ref":"wrong"}]),
            move_all.clone(),
            "unknown_ref",
            Some(1),
        ),
        (
            json!([t,{"id":"missing"}]),
            move_all.clone(),
            "not_found",
            Some(1),
        ),
        (json!([{"id":"preview:1"}]), move_all.clone(), "id", Some(0)),
        (json!([]), move_all.clone(), "limit", None),
        (
            json!({"filter":{"name":"a"},"expected":1}),
            move_all.clone(),
            "count_mismatch",
            None,
        ),
        (
            json!({"filter":{"name":"x"},"expected":1}),
            move_all.clone(),
            "count_mismatch",
            None,
        ),
        (
            json!({"filter":{},"expected":2}),
            move_all.clone(),
            "invalid_filter",
            None,
        ),
        (
            all.clone(),
            json!({"op":"paint","material":"bad"}),
            "missing_material",
            Some(0),
        ),
        (
            all.clone(),
            json!({"op":"assign_layer","layer":"bad"}),
            "missing_layer",
            Some(0),
        ),
        (
            all.clone(),
            json!({"op":"rotate_z","degrees":2147483648_f64}),
            "rotation",
            Some(0),
        ),
        (
            all.clone(),
            json!({"op":"rename","names":["a"]}),
            "names",
            None,
        ),
        (
            all.clone(),
            json!({"op":"rename","names":["changed",""]}),
            "name",
            Some(1),
        ),
    ] {
        let response = request(
            &mut doc,
            "mm",
            "apply",
            json!([
              {"op":"define_layer","name":"transient"},
              {"op":"find_objects","filter":{"name":"a"},"as":"same"},
              {"op":"box","size":[2,3,4],"as":"b","name":"a"},
              {"op":"edit_objects","targets":targets,"edit":edit}
            ]),
        );
        let err = response.error.unwrap();
        assert_eq!(err.code, code);
        assert_eq!(err.step, Some(3));
        assert_eq!(err.item, item);
        assert_eq!(response.revision, start.revision);
        assert!(response.results.is_empty() && response.events.is_empty());
        assert_eq!(doc.export_fm(), before);
    }
    run(&mut doc, "mm", "redo", json!([]));
    assert_eq!(doc.export_fm(), after);
}

#[test]
fn refuse_over_budget_duplicate_or_ill_formed_bulk_edits() {
    let mut doc = Document::default();
    let edit = json!({"op":"translate","delta":[1,0,0]});
    let row = json!({"op":"edit_objects","edit":edit,"targets":{"filter":{"name":"none"},"expected":8193}});
    assert_eq!(
        request(&mut doc, "mm", "apply", json!([row]))
            .error
            .unwrap()
            .code,
        "limit"
    );
    assert_eq!(
        request(&mut doc, "mm", "query", json!([row]))
            .error
            .unwrap()
            .code,
        "read_only"
    );
    for target in [
        json!({"filter":{"name":"x"}}),
        json!({"filter":{"name":"x"},"expected":1,"offset":0}),
        json!({"filter":{"name":"x"},"expected":1,"ids":["x"]}),
    ] {
        let r = request(
            &mut doc,
            "mm",
            "apply",
            json!([{"op":"edit_objects","edit":edit,"targets":target}]),
        );
        assert_eq!(r.error.unwrap().code, "invalid_request");
    }
}

#[test]
fn indexed_and_short_batches_resolve_early_and_late_creations_in_the_same_order() {
    for count in [1, 31, 32, 33, 512] {
        let mut doc = Document::default();
        let seed = run(
            &mut doc,
            "mm",
            "apply",
            json!([
                {"op":"box","as":"s","size":[100,100,100]},
                {"op":"make_component","target":{"ref":"s"}}
            ]),
        );
        let original = doc.export_fm();
        let source = &seed.events[0].changes.created[0];
        let steps = json!([
            {"op":"rename","target":{"id":source},"name":"base"},
            {"op":"place_instances","target":{"id":source},"grid":{
                "origin":[0,0,1000],"counts":[count,1,1],"spacing":[1000,0,0]},"last_as":"tail"},
            {"op":"edit_objects","targets":{"filter":{"name":"base"},"expected":count+1},
                "edit":{"op":"translate","delta":[0,1500,0]}},
            {"op":"instance","target":{"ref":"tail"},"as":"after","origin":[0,0,3000]},
            {"op":"edit_objects","targets":[{"ref":"tail"},{"id":source},{"ref":"after"}],
                "edit":{"op":"rename","names":["end","origin","new"]}},
            {"op":"make_unique","target":{"id":source}},
            {"op":"find_objects","filter":{"instances_of":{"ref":"tail"}},"offset":count,"limit":1},
            {"op":"get","target":{"id":source}},
            {"op":"find_objects","filter":{"name":"end"},"as":"end"},
            {"op":"get","target":{"ref":"after"}}
        ]);
        let preview = run(&mut doc, "mm", "preview", steps.clone());
        assert_eq!(doc.export_fm(), original);
        let applied = run(&mut doc, "mm", "apply", steps);
        for response in [&preview, &applied] {
            let rows = json!(response.results);
            assert_eq!(rows[6]["total"], count + 1);
            assert_eq!(rows[6]["items"][0], rows[9]["object"]);
            assert_eq!(rows[7]["object"]["name"], "origin");
            assert_eq!(rows[7]["object"]["translation"], json!([0., 1.5, 0.]));
            assert_eq!(rows[8]["items"][0]["name"], "end");
            assert_eq!(
                rows[8]["items"][0]["translation"],
                json!([f64::from(count - 1), 1.5, 1.])
            );
            assert_eq!(rows[9]["object"]["name"], "new");
        }
        assert_eq!(
            applied.events[0].changes.updated,
            std::slice::from_ref(source)
        );
        let final_bytes = doc.export_fm();
        assert_eq!(
            Document::from_fm(&final_bytes).unwrap().export_fm(),
            final_bytes
        );
        run(&mut doc, "mm", "undo", json!([]));
        assert_eq!(doc.export_fm(), original);
        run(&mut doc, "mm", "redo", json!([]));
        assert_eq!(doc.export_fm(), final_bytes);
    }
}

#[test]
fn cumulative_bulk_budget_aborts_even_when_each_edit_is_small_enough() {
    let mut doc = Document::default();
    let original = doc.export_fm();
    let operation = json!({"op":"edit_objects","targets":{"filter":{"name":"part"},"expected":4096},
        "edit":{"op":"translate","delta":[0,500,0]}});
    let mut steps = vec![
        json!({"op":"box","name":"part","as":"s","size":[100,100,100]}),
        json!({"op":"make_component","target":{"ref":"s"}}),
        json!({"op":"place_instances","target":{"ref":"s"},"grid":{"origin":[300,0,0],"counts":[4095,1,1],"spacing":[300,0,0]}}),
        operation.clone(),
        operation,
    ];
    assert!(run(&mut doc, "mm", "validate", json!(steps))
        .events
        .is_empty());
    steps.push(
        json!({"op":"edit_objects","targets":[{"ref":"s"}],"edit":{"op":"rotate_z","degrees":90}}),
    );
    let bad = request(&mut doc, "mm", "apply", json!(steps));
    assert_eq!(bad.error.unwrap().code, "limit");
    assert_eq!(doc.export_fm(), original);
    assert!(!request(&mut doc, "mm", "undo", json!([])).ok);
}
