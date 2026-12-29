// SPDX-License-Identifier: GPL-3.0-or-later
use formo_core::model::{Access, Document};
use serde_json::{json, Value};
const GRANT: Access = Access {
    remove: true,
    ..Access::OWNER
};
fn call(d: &mut Document, permission: Access, action: &str, steps: Value) -> formo_api::Reply {
    let req =
        json!({"version":1,"base":d.status().revision,"unit":"mm","action":action,"steps":steps});
    d.execute_json(permission, &serde_json::to_vec(&req).unwrap())
}
fn ok(d: &mut Document, action: &str, steps: Value) -> Value {
    let reply = call(d, GRANT, action, steps);
    assert!(reply.ok, "{action} {:?}", reply.error);
    json!(reply)
}
fn reject(d: &mut Document, grant: Access, action: &str, steps: Value, code: &str) {
    let before = d.export_fm();
    let status = d.status();
    let reply = call(d, grant, action, steps);
    assert!(!reply.ok && reply.events.is_empty(), "{reply:?}");
    assert_eq!(reply.error.unwrap().code, code);
    assert_eq!(d.status(), status);
    assert_eq!(d.export_fm(), before);
}
fn group(d: &mut Document, id: Value) -> Value {
    ok(
        d,
        "apply",
        json!([{"op":"group_objects","ids":[id],"name":"Solid"}]),
    )["events"][0]["changes"]["created"][0]
        .clone()
}
fn fixture(d: &mut Document, dimension: bool) -> Vec<Value> {
    let mut steps = vec![
        json!({"op":"rectangle","as":"a","size":[2000,2000]}),
        json!({"op":"extrude","target":{"ref":"a"},"height":2000}),
        json!({"op":"rectangle","origin":[1000,1000,1000],"as":"b","size":[2000,2000]}),
        json!({"op":"extrude","target":{"ref":"b"},"height":2000}),
        json!({"op":"rectangle","origin":[8000,0,0],"size":[1000,1000]}),
    ];
    if dimension {
        steps.push(json!({"op":"add_dimension","target":{"ref":"a"},"binding":{"kind":"span","axis":"x"},"offset":[0,200,0]}));
    }
    let reply = ok(d, "apply", json!(steps));
    let ids = &reply["events"][0]["changes"]["created"];
    vec![group(d, ids[0].clone()), group(d, ids[1].clone())]
}
fn solid(op: &str, ids: &[Value]) -> Value {
    json!([{"op":"solid_tools","operation":op,"ids":ids}])
}
#[test]
fn a_closed_glyph_cannot_be_consumed_as_an_ordinary_solid() {
    let mut d = Document::default();
    let ids = fixture(&mut d, false);
    // Same closed box as the second group in fixture, but with a text record.
    let request = serde_json::from_value(json!({
        "version":1,"base":d.status().revision,"unit":"mm","action":"apply",
        "steps":[{"op":"solid_text","origin":[2000,3000,1000],
            "settings":{"text":"I","font":"Sample","height":2000,"thickness":2000,
                        "bold":false,"italic":false},
            "glyphs":[{"character":0,"contours":[[[0,0],[2,0],[2,2],[0,2]]]}]}]
    }))
    .unwrap();
    let created = d.execute_from(
        Access::OWNER,
        request,
        &Default::default(),
        &formo_api::EventSource {
            entry: formo_api::EventEntry::Workbench,
            ..Default::default()
        },
    );
    assert!(created.ok, "{created:?}");
    let sign = json!(created)["events"][0]["changes"]["created"][0].clone();
    let mut d = Document::from_fm(&d.export_fm()).unwrap();
    let id = sign.as_str().unwrap();
    assert!(d.text_settings(id).is_some());
    assert!(d.solid_candidate(ids[1].as_str().unwrap()));
    assert!(!d.solid_candidate(id));
    for (action, operation) in [("preview", "union"), ("apply", "trim")] {
        reject(
            &mut d,
            GRANT,
            action,
            solid(operation, &[ids[0].clone(), sign.clone()]),
            "solid",
        );
    }
}

#[test]
fn all_six_operations_require_exact_permission_and_undo_once() {
    for op in [
        "union",
        "outer_shell",
        "subtract",
        "trim",
        "intersect",
        "split",
    ] {
        let mut d = Document::default();
        let ids = fixture(&mut d, false);
        let steps = solid(op, &ids);
        let before = d.export_fm();
        reject(&mut d, Access::OWNER, "apply", steps.clone(), "permission");
        ok(&mut d, "preview", steps.clone());
        assert_eq!(d.export_fm(), before);
        let reply = ok(&mut d, "apply", steps);
        assert_eq!(reply["events"].as_array().unwrap().len(), 1);
        let change = &reply["events"][0]["changes"];
        assert_eq!(
            change["removed"],
            if op == "trim" {
                json!([ids[1]])
            } else {
                json!(ids)
            }
        );
        assert_eq!(
            change["created"].as_array().unwrap().len(),
            if op == "split" { 3 } else { 1 }
        );
        let after = d.export_fm();
        ok(&mut d, "undo", json!([]));
        assert_eq!(before, d.export_fm());
        reject(&mut d, Access::OWNER, "redo", json!([]), "permission");
        ok(&mut d, "redo", json!([]));
        assert_eq!(after, d.export_fm());
        let mut reopened = Document::from_fm(&after).unwrap();
        assert_eq!(reopened.export_fm(), after);
        ok(
            &mut reopened,
            "apply",
            json!([{"op":"ungroup","id":change["created"][0]}]),
        );
    }
}
#[test]
fn multiple_group_members_and_repeated_unions_stay_editable() {
    let mut d = Document::default();
    let boxes = (0..5)
        .map(|i| json!({"op":"box","size":[2000,2000,2000],"origin":[i*1500,0,0]}))
        .collect::<Vec<_>>();
    let r = ok(&mut d, "apply", json!(boxes));
    let ids = &r["events"][0]["changes"]["created"];
    let rows = ok(
        &mut d,
        "apply",
        json!([{"op":"group_objects","ids":[ids[0],ids[2]],"name":"pair"}]),
    );
    let pair = rows["events"][0]["changes"]["created"][0].clone();
    let other = group(&mut d, ids[1].clone());
    let next = group(&mut d, ids[3].clone());
    let last = group(&mut d, ids[4].clone());
    let before = d.export_fm();
    let made = ok(&mut d, "apply", solid("union", &[pair, other, next]));
    let united = made["results"][0]["created"][0].clone();
    ok(&mut d, "undo", json!([]));
    assert_eq!(d.export_fm(), before);
    ok(&mut d, "redo", json!([]));
    let mut d = Document::from_fm(&d.export_fm()).unwrap();
    assert!(d.solid_candidate(united.as_str().unwrap()));
    ok(&mut d, "apply", solid("union", &[last, united]));
    let mut cache = Default::default();
    let drawing = d.drawing(&mut cache).unwrap();
    assert_eq!(drawing.definitions.len(), 1);
    assert_eq!(drawing.definitions[0].face_count(), 6);
    assert_eq!(drawing.definitions[0].edges().len(), 12);
}

#[test]
fn retain_shared_owner_and_reject_stale_or_invalid_operands() {
    let mut d = Document::default();
    let r = ok(
        &mut d,
        "apply",
        json!([
            {"op":"box","as":"a","origin":[6000,0,0],"size":[2000,2000,2000]},
            {"op":"make_component","target":{"ref":"a"}},
            {"op":"instance","target":{"ref":"a"},"origin":[0,0,0]},
            {"op":"box","origin":[1000,0,0],"size":[2000,2000,2000]},
            {"op":"rectangle","size":[2000,2000]}
        ]),
    );
    let ids = &r["events"][0]["changes"]["created"];
    let target = group(&mut d, ids[2].clone());
    let open = group(&mut d, ids[3].clone());
    assert!(!d.solid_candidate(open.as_str().unwrap()));
    assert!(d.solid_candidate(ids[1].as_str().unwrap()));
    reject(
        &mut d,
        GRANT,
        "apply",
        solid("union", &[open, target.clone()]),
        "solid",
    );
    reject(
        &mut d,
        GRANT,
        "apply",
        solid("union", &[ids[0].clone(), target.clone()]),
        "definition_conflict",
    );
    let rev = d.status().revision;
    let steps = solid("union", &[ids[1].clone(), target]);
    let result = ok(&mut d, "apply", steps.clone());
    assert_eq!(
        result["events"][0]["changes"]["definitions"][0]["prototype_id"],
        ids[0]
    );
    let after = d.export_fm();
    let payload = json!({"version":1,"action":"apply","base":rev,"steps":steps});
    assert_eq!(
        d.execute_json(GRANT, &serde_json::to_vec(&payload).unwrap())
            .error
            .unwrap()
            .code,
        "conflict"
    );
    assert_eq!(after, d.export_fm());
    let mut reopened = Document::from_fm(&after).unwrap();
    let items = ok(&mut reopened, "query", json!([{"op":"list"}]));
    let owner = &items["results"][0]["items"][0];
    assert_eq!(owner["id"], ids[0]);
    assert_eq!(owner["prototype_id"], ids[0]);
    ok(
        &mut reopened,
        "apply",
        json!([{"op":"instance","target":{"id":ids[0]},"origin":[12000,0,0]}]),
    );
}

#[test]
fn a_cavity_swaps_physical_paint_and_keeps_marks_and_layer_locks() {
    let mut d = Document::default();
    let mut paint = (0..6)
        .map(|face| json!({"face":face,"material":"A","back_material":"B","layer":"Finish"}))
        .collect::<Vec<_>>();
    paint[0] = json!({"face":0,"material":"A","layer":"Finish"});
    paint[1] = json!({"face":1,"layer":"Finish"});
    let r = ok(
        &mut d,
        "apply",
        json!([
            {"op":"define_material","name":"A","rgb":[120,0,0]},
            {"op":"define_material","name":"B","rgb":[20,0,200]},
            {"op":"define_layer","name":"Finish"},
            {"op":"build_mesh","as":"cutter","attributes":{"faces":paint,"edges":[{"edge":0,"material":"A"}]},
            "mesh":{"points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0],[0,0,1000],[1000,0,1000],[1000,1000,1000],[0,1000,1000]],
              "edges":[[0,1],[1,2],[2,3]],"soft":[1],"hidden":[2],
              "faces":[[[0,3,2,1]],[[4,5,6,7]],[[0,1,5,4]],[[1,2,6,5]],[[2,3,7,6]],[[3,0,4,7]]]}},
            {"op":"paint","target":{"ref":"cutter"},"material":"B"},
            {"op":"box","size":[3000,3000,3000],"origin":[-1000,-1000,-1000]}
        ]),
    );
    let ids = &r["events"][0]["changes"]["created"];
    let a = group(&mut d, ids[0].clone());
    let b = group(&mut d, ids[1].clone());
    let steps = solid("subtract", &[a, b]);
    ok(
        &mut d,
        "apply",
        json!([{"op":"set_layer_state","name":"Finish","locked":true}]),
    );
    reject(&mut d, GRANT, "apply", steps.clone(), "layer");
    ok(&mut d, "undo", json!([]));
    let r = ok(&mut d, "apply", steps);
    let topics = r["events"][0]["changes"]["topics"].as_array().unwrap();
    assert!(
        topics.contains(&json!("materials"))
            && topics.contains(&json!("layers"))
            && topics.contains(&json!("geometry"))
    );
    let mut d = Document::from_fm(&d.export_fm()).unwrap();
    let mut cache = Default::default();
    let drawing = d.drawing(&mut cache).unwrap();
    let m = &drawing.definitions[0];
    let table = m.attributes.unwrap();
    assert_eq!(table.faces.len(), 6);
    let mut finishes = Vec::new();
    for row in &table.faces {
        finishes.push(row.paints(None).map(|paint| paint.map(String::as_str)));
        assert_eq!(row.layer.as_deref(), Some("Finish"));
    }
    finishes.sort_unstable();
    assert_eq!(finishes[0], [None, Some("A")]);
    assert_eq!(finishes[1..5], [[Some("B"), Some("A")]; 4]);
    assert_eq!(finishes[5], [Some("B"), Some("B")]);
    assert_eq!(table.edges.len(), 1);
    let id = &r["events"][0]["changes"]["created"][0];
    let lifted = ok(&mut d, "apply", json!([{"op":"ungroup","id":id}]));
    let leaf = &lifted["results"][0]["ids"][0];
    let read = ok(
        &mut d,
        "query",
        json!([{"op":"read_meshes","targets":[{"id":leaf}]}]),
    );
    for style in ["soft", "hidden"] {
        assert_eq!(
            read["results"][0]["definitions"][0][style]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }
}

#[test]
fn selection_and_dimension_are_protected_even_after_grouping() {
    let mut d = Document::default();
    let ids = fixture(&mut d, true);
    reject(
        &mut d,
        GRANT,
        "apply",
        solid("union", &ids),
        "object_in_use",
    );
    reject(
        &mut d,
        GRANT,
        "apply",
        solid("trim", &[ids[0].clone(), ids[0].clone()]),
        "duplicate_target",
    );
    let mixed = json!([solid("trim",&ids)[0],{"op":"set_north","degrees":5}]);
    reject(&mut d, GRANT, "apply", mixed, "invalid_request");
    ok(&mut d, "apply", solid("trim", &ids));
    let after = d.export_fm();
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
}
