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
            {"op":"cast_rays","targets":t,"rays":[ray()]},
            {"op":"cast_rays","targets":t,"rays":[ray()],"with_handles":true}
        ]),
    );
    let rows = &made["results"];
    let trace = &rows[3];
    let handles = &trace["targets"];
    assert!(rows[6].get("targets").is_none());
    assert!(rows[6]["items"][0].get("target").is_none());
    assert_eq!(handles, &rows[7]["targets"]);
    let picked = &rows[7]["items"][0];
    assert_eq!(picked["target"], 0);
    assert_eq!(picked["id"], handles[0]["path"][0]);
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
        assert_eq!(hits[0][key], picked[key]);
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

#[test]
#[ignore = "isolated release bench with FORMO_SPATIAL_LOG"]
fn surface_latency() {
    use std::io::Write;
    use std::time::Instant;
    assert!(!std::hint::black_box(cfg!(debug_assertions)));
    let mut log =
        std::fs::File::create_new(std::env::var_os("FORMO_SPATIAL_LOG").unwrap()).unwrap();
    for (label, n, first) in [
        ("first", 16, true),
        ("nearest", 16, false),
        ("one", 1, false),
        ("nearest64", 64, false),
        ("after64", 16, false),
    ] {
        let mut doc = Document::default();
        let mut baseline = None;
        let mut make = |doc: &mut Document, probes: usize| {
            if first {
                *doc = Document::default();
                baseline = None;
            }
            let targets = baseline.get_or_insert_with(|| {
                let added = ok(
                    doc,
                    "apply",
                    json!([
                        {"op":"cylinder","as":"body","radius":1000,"height":2000,"segments":768},
                        {"op":"make_component","target":{"ref":"body"}},
                        {"op":"instance","target":{"ref":"body"},"origin":[3000,0,0]}
                    ]),
                );
                let ids = &added["events"][0]["changes"]["created"];
                json!([{"id":ids[0]},{"id":ids[1]}])
            });
            let points: Vec<_> = (0..probes)
                .map(|i| {
                    let x = i % 2 * 3000;
                    let y = 41 + i * 13 % 450;
                    if i % 4 < 2 {
                        [x + 145, y, 8000]
                    } else {
                        [x + 1400, y, 1000]
                    }
                })
                .collect();
            serde_json::from_value(
                json!({"version":1,"unit":"mm","action":"query","base":doc.status().revision,
                "steps":[{"op":"nearest_surfaces","targets":targets,"points":points}]}),
            )
            .unwrap()
        };
        if label == "after64" {
            let warm = make(&mut doc, 64);
            assert!(doc.execute(Access::OWNER, warm).ok);
        }
        let mut expected = None;
        let mut samples = vec![];
        for run in 0..10 {
            let request = make(&mut doc, n);
            let at = Instant::now();
            let reply = doc.execute(Access::OWNER, std::hint::black_box(request));
            let ns = at.elapsed().as_nanos();
            assert!(reply.ok && reply.events.is_empty(), "{:?}", reply.error);
            let Outcome::NearestSurfaces { targets, items } = &reply.results[0] else {
                panic!()
            };
            assert_eq!(targets.len(), 2);
            assert_eq!(items.len(), n);
            for (i, item) in items.iter().enumerate() {
                let hit = &item.as_ref().unwrap().hit;
                assert_eq!(hit.target, i % 2);
                if i % 4 < 2 {
                    assert!((hit.distance_m - 6.).abs() < 1e-12);
                } else {
                    assert!((0.399..0.5).contains(&hit.distance_m));
                }
            }
            if run == 0 {
                expected = Some(items.clone());
            } else {
                samples.push(json!({"ns":ns,"stable":Some(items)==expected.as_ref()}));
            }
        }
        writeln!(log,"{}",json!({"case":format!("typed.direct.{label}"),"calls":1,"values":{"count":n,"items":expected},"samples":samples})).unwrap();
    }
}

#[test]
fn nearest_presentations_of_a_shared_rim_agree_with_and_without_bvh() {
    let mut doc = Document::default();
    let point = json!([5030, 70, 5000]);
    let make = |targets: Value, n| json!({"op":"nearest_surfaces","targets":targets,"points":vec![point.clone();n]});
    let staged = make(json!([{"ref":"column"}]), 1);
    let result = ok(
        &mut doc,
        "apply",
        json!([
        {"op":"cylinder","as":"column","radius":800,"height":3200,"segments":768,
            "origin":[2500,0,100]},staged]),
    );
    let target = json!([{"id":result["events"][0]["changes"]["created"][0]}]);
    let expected = &result["results"][1]["items"][0];
    assert_eq!(expected["ties"], 2);
    assert_eq!(expected["hit"]["face"], 1);
    assert_eq!(expected["hit"]["normal"], json!([0., 0., 1.]));
    for n in [1, 96, 1] {
        let results = ok(&mut doc, "query", json!([make(target.clone(), n)]));
        let items = results["results"][0]["items"].as_array().unwrap();
        assert_eq!(items.len(), n);
        assert!(items.iter().all(|row| row == expected));
    }
}
