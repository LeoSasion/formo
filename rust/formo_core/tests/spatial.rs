// SPDX-License-Identifier: GPL-3.0-or-later
//! Both surface operations use the same local triangulation and committed history.
use formo_api::{Outcome, Reply};
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

fn send(doc: &mut Document, action: &str, steps: Value) -> Reply {
    let body =
        json!({"version":1,"action":action,"steps":steps,"unit":"mm","base":doc.status().revision});
    doc.execute_json(Access::OWNER, &serde_json::to_vec(&body).unwrap())
}
fn ok(doc: &mut Document, action: &str, steps: Value) -> Value {
    let reply = send(doc, action, steps);
    assert!(reply.ok, "{:?}", reply.error);
    serde_json::to_value(reply).unwrap()
}
fn cube() -> Value {
    json!({"op":"box","size":[1000,1000,1000],"as":"cube"})
}
fn ray() -> Value {
    json!({"origin":[500,500,2000],"direction":[0,0,-10]})
}

#[test]
fn coincident_and_triangulated_faces_keep_order_and_untruncated_counts() {
    let mut doc = Document::default();
    let t = json!([{"ref":"second"},{"ref":"cube"}]);
    let made = ok(
        &mut doc,
        "apply",
        json!([
            cube(),{"op":"make_component","target":{"ref":"cube"}},
            {"op":"instance","target":{"ref":"cube"},"as":"second","origin":[0,0,0]},
            {"op":"trace_rays","targets":t,"rays":[ray()],"limit":3,"with_handles":true},
            {"op":"read_meshes","targets":t},
            {"op":"nearest_surfaces","targets":t,"points":[[500,500,1500],[500,500,500],[1000,1000,1000],[500,1000,1000]],"with_handles":true},
            {"op":"cast_rays","targets":t,"rays":[ray()]}
        ]),
    );
    let rows = &made["results"];
    let trace = &rows[3];
    let handles = &trace["targets"];
    assert_eq!(handles, &rows[5]["targets"]);
    assert_eq!(handles[0]["owner"], handles[1]["owner"]);
    for i in 0..2 {
        assert_eq!(handles[i], rows[4]["instances"][i]["handle"]);
    }
    let stack = &trace["items"][0];
    assert_eq!(stack["total"], 4);
    let hits = stack["hits"].as_array().unwrap();
    assert_eq!(hits.len(), 3);
    for (i, hit) in hits.iter().enumerate() {
        assert_eq!(hit["target"], i % 2);
        assert_eq!(hit["distance_m"], if i < 2 { 1. } else { 2. });
        assert_eq!(hit["front"], i < 2);
    }
    for key in ["face", "point", "normal", "distance_m", "front"] {
        assert_eq!(hits[0][key], rows[6]["items"][0][key]);
    }
    let closest = &rows[5]["items"];
    for (i, ties) in [2, 12, 6, 4].iter().enumerate() {
        assert_eq!(closest[i]["ties"], *ties);
        assert_eq!(closest[i]["hit"]["target"], 0);
        assert!(closest[i]["hit"].get("front").is_none());
    }
    assert_eq!(closest[0]["hit"]["point"], json!([0.5, 0.5, 1.0]));
    assert_eq!(closest[0]["hit"]["distance_m"], 0.5);
    assert_eq!(closest[2]["hit"]["distance_m"], 0.);
}

#[test]
fn holes_are_empty_and_distances_are_inclusive_in_request_units() {
    let mut doc = Document::default();
    let source: Value =
        serde_json::from_str(include_str!("../../../examples/model/cast-rays.json")).unwrap();
    let mut steps = source["steps"].as_array().unwrap().clone();
    let old = steps.last().unwrap().clone();
    steps.push(json!({"op":"trace_rays","targets":old["targets"],"rays":old["rays"]}));
    for d in [1000., 999., 0.] {
        steps.push(json!({"op":"nearest_surfaces","targets":[{"ref":"slab"}],
            "max_distance":d,"points":[[3000,2000,3125],[1000,2000,3250],[2000,2000,3125]]}));
    }
    let rows = ok(&mut doc, "preview", Value::Array(steps))["results"].clone();
    let stacks = &rows[4]["items"];
    assert!(rows[4]["targets"][0].get("stamp").is_none());
    for (i, n) in [3, 1, 0, 2].iter().enumerate() {
        assert_eq!(stacks[i]["total"], *n);
        if *n > 0 {
            for key in ["face", "point", "normal", "distance_m", "front"] {
                assert_eq!(stacks[i]["hits"][0][key], rows[3]["items"][i][key]);
            }
        }
    }
    assert_eq!(rows[5]["items"][0]["ties"], 4);
    assert_eq!(rows[5]["items"][0]["hit"]["distance_m"], 1.0);
    assert_eq!(rows[6]["items"][0], Value::Null);
    assert_eq!(rows[7]["items"][1]["hit"]["distance_m"], 0.);
    assert_eq!(rows[7]["items"][2]["hit"]["distance_m"], 0.);
}

#[test]
fn staged_geometry_references_and_failure_restore_the_same_answers() {
    let mut doc = Document::default();
    let created = ok(
        &mut doc,
        "apply",
        json!([{"op":"rectangle","size":[1000,1000]}]),
    );
    let t = json!({"id":created["events"][0]["changes"]["created"][0]});
    let probe = json!({"op":"trace_rays","targets":[t],"rays":[ray()],"with_handles":true});
    let near = json!({"op":"nearest_surfaces","targets":[t],"points":[[500,500,2000]],"with_handles":true});
    let change = json!({"op":"extrude","target":t,"height":1000});
    let before = ok(&mut doc, "query", json!([probe, near]));
    let bad = send(
        &mut doc,
        "apply",
        json!([probe,change,probe,near,{"op":"nearest_surfaces","targets":[t],"points":[[2e12,0,0]]}]),
    );
    assert_eq!(bad.revision, before["revision"]);
    assert!(bad.events.is_empty() && bad.results.is_empty());
    let error = bad.error.unwrap();
    assert_eq!(
        (error.code.as_str(), error.step, error.item),
        ("range", Some(4), Some(0))
    );
    assert_eq!(ok(&mut doc, "query", json!([probe, near])), before);
    let edit = ok(&mut doc, "apply", json!([probe, change, probe, near]));
    assert_eq!(edit["events"].as_array().unwrap().len(), 1);
    let rows = &edit["results"];
    assert_ne!(
        rows[0]["targets"][0]["stamp"],
        rows[2]["targets"][0]["stamp"]
    );
    assert_eq!(rows[0]["items"][0]["hits"][0]["distance_m"], 2.);
    assert_eq!(rows[2]["items"][0]["hits"][0]["distance_m"], 1.);
    assert_eq!(rows[3]["items"][0]["hit"]["distance_m"], 1.);
    let after = send(&mut doc, "query", json!([probe, near]));
    let Outcome::RayStacks { targets, .. } = &after.results[0] else {
        panic!()
    };
    let handle = targets[0].mesh_handle().unwrap();
    assert_eq!(serde_json::to_value(handle).unwrap(), rows[2]["targets"][0]);
    ok(&mut doc, "undo", json!([]));
    assert_eq!(
        ok(&mut doc, "query", json!([probe, near]))["results"],
        before["results"]
    );
    ok(&mut doc, "redo", json!([]));
    assert_eq!(
        send(&mut doc, "query", json!([probe, near])).results,
        after.results
    );
}
