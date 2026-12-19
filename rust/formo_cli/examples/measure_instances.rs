// SPDX-License-Identifier: GPL-3.0-or-later
//! Release costs for a shared 768-segment column on ten floors.
#[path = "../../../benchmarks/reuse/common.rs"]
mod common;
use common::sample;
use formo_api::{Action, Outcome, Reply, Request, Step, Target, Unit};
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

const N: usize = 5000;

fn origin(i: usize) -> [f64; 3] {
    [
        (i % 25 * 4000) as f64,
        (i / 25 % 20 * 4000) as f64,
        (i / 500 * 3000) as f64,
    ]
}

fn apply(doc: &mut Document, action: Action, steps: Vec<Step>) -> Reply {
    let mut req = Request::new(action);
    req.steps = steps;
    req.unit = Unit::Mm;
    req.base = Some(doc.status().revision);
    doc.execute(Access::OWNER, req)
}

fn columns() -> (Document, String, String) {
    let mut doc = Document::default();
    let mut owner = String::new();
    let mut last = String::new();
    for start in (0..N).step_by(250) {
        let target = if start == 0 {
            Target::Ref {
                alias: "column".into(),
            }
        } else {
            Target::Id { id: owner.clone() }
        };
        let mut steps = Vec::with_capacity(251);
        for i in start..start + 250 {
            let name = Some(format!("Column {i}"));
            if i == 0 {
                steps.push(Step::Cylinder {
                    alias: Some("column".into()),
                    name,
                    origin: origin(i),
                    radius: 200.,
                    height: 3000.,
                    segments: 768,
                });
                steps.push(Step::MakeComponent {
                    target: target.clone(),
                });
            } else {
                steps.push(Step::Instance {
                    target: target.clone(),
                    alias: None,
                    name,
                    origin: origin(i),
                });
            }
        }
        let r = apply(&mut doc, Action::Apply, steps);
        assert!(r.ok, "{:?}", r.error);
        let ids = &r.events[0].changes.created;
        assert_eq!(ids.len(), 250);
        if start == 0 {
            owner = ids[0].clone();
        }
        last = ids[249].clone();
    }
    (doc, owner, last)
}

fn check(data: &[u8]) -> Value {
    let root: Value = serde_json::from_slice(data).unwrap();
    let scene = &root["scene"];
    let groups = scene["groups"].as_array().unwrap();
    assert_eq!(scene["protos"].as_array().unwrap().len(), 1);
    assert_eq!(scene["protos"][0]["faces"].as_array().unwrap().len(), 770);
    assert_eq!(groups.len(), N);
    let mut ids = std::collections::HashSet::new();
    for (i, g) in groups.iter().enumerate() {
        assert!(ids.insert(g["uid"].as_str().unwrap()));
        assert_eq!(g["component"], true);
        assert_eq!(g["proto"], 0);
        assert_eq!(g["name"], format!("Column {i}"));
        for (axis, x) in origin(i).iter().enumerate() {
            assert_eq!(g["xform"][12 + axis], x / 1000.);
        }
    }
    json!({"placements":N,"prototypes":1,"faces":770,"bytes":data.len()})
}

fn main() {
    sample("shared.create", 1, columns, |(doc, _, _)| {
        check(&doc.export_fm())
    });
    let (mut doc, owner, last) = columns();
    let bytes = doc.export_fm();
    sample(
        "shared.encode",
        1,
        || doc.export_fm(),
        |file| {
            assert_eq!(file.len(), bytes.len());
            assert!(file == &bytes);
            check(file)
        },
    );
    sample(
        "shared.reopen",
        1,
        || Document::from_fm(&bytes).unwrap(),
        |loaded| {
            assert!(loaded.export_fm() == bytes);
            json!({"exact":true,"bytes":bytes.len()})
        },
    );
    let target = json!({"id":last});
    let find =
        json!({"op":"find_objects","filter":{"instances_of":target},"offset":4999,"limit":1});
    let measure = json!({"op":"measure","target":target});
    let move_one = json!({"op":"translate","target":target,"delta":[1000,0,0]});
    for (name, steps) in [
        ("shared.find", json!([find])),
        ("shared.local", json!([move_one, measure])),
        (
            "shared.rollback",
            json!([move_one,{"op":"rename","target":{"ref":"missing"},"name":"x"}]),
        ),
        (
            "shared.inspect",
            json!([{"op":"inspect","target":target},
            {"op":"inspect","target":{"id":owner}}, {"op":"measure","target":target}]),
        ),
    ] {
        let ops: Vec<Step> = serde_json::from_value(steps).unwrap();
        let action = if ops.iter().any(Step::writes) {
            Action::Apply
        } else {
            Action::Query
        };
        sample(
            name,
            1,
            || {
                let r = apply(&mut doc, action, ops.clone());
                if action == Action::Apply && r.ok {
                    assert!(apply(&mut doc, Action::Undo, vec![]).ok);
                }
                r
            },
            |r| {
                if name == "shared.rollback" {
                    assert!(!r.ok && r.events.is_empty());
                    let error = r.error.as_ref().unwrap();
                    assert_eq!(error.code, "unknown_ref");
                    return json!({"code":error.code,"step":error.step});
                }
                assert!(r.ok, "{:?}", r.error);
                match &r.results[r.results.len() - 1] {
                    Outcome::Objects { total, items } => {
                        assert_eq!(*total, N);
                        assert_eq!(items.len(), 1);
                        assert_eq!(items[0].id, last);
                        assert_eq!(items[0].prototype_id.as_deref(), Some(owner.as_str()));
                        json!({"total":total,"name":items[0].name})
                    }
                    Outcome::Measurement { id, geometry } => {
                        assert_eq!(id, &last);
                        assert_eq!(geometry.faces, 770);
                        if name == "shared.inspect" {
                            assert_eq!(
                                json!(r.results[0])["topology"],
                                json!(r.results[1])["topology"]
                            );
                        }
                        json!(geometry)
                    }
                    _ => panic!("unverified result"),
                }
            },
        );
        assert!(doc.export_fm() == bytes);
    }
}
