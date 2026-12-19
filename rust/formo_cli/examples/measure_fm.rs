// SPDX-License-Identifier: GPL-3.0-or-later
//! Matched in-memory exports. With "emit", write the exact same document to stdout.
#[path = "../../../benchmarks/reuse/common.rs"]
mod common;
use formo_api::{Action, Request};
use formo_core::model::{Access, Document};
use serde_json::{json, Value};
use std::io::Write;

fn apply(doc: &mut Document, steps: Value) {
    let mut r = Request::new(Action::Apply);
    r.base = Some(doc.status().revision);
    r.steps = serde_json::from_value(steps).unwrap();
    assert!(doc.execute(Access::OWNER, r).ok);
}

fn build(name: &str) -> Document {
    let mut doc = Document::default();
    match name {
        "empty" => (),
        "mixed" => {
            let steps = json!([
               {"op":"rectangle","as":"r","size":[1,2],"origin":[-20,-30,0]},
               {"op":"rectangle","as":"b","size":[4,0.2],"origin":[1,2,3]},
               {"op":"extrude","target":{"ref":"b"},"height":3},
               {"op":"define_material","name":"立面 01","rgb":[215,17,33]},
               {"op":"define_material","name":"镀铬","rgb":[99,0,255]},
               {"op":"paint","target":{"ref":"b"},"material":"立面 01"},
               {"op":"cylinder","as":"c","origin":[0,-3,-1],"radius":0.57,"height":2.31,"segments":7},
               {"op":"rename","target":{"ref":"c"},"name":"圆柱\"<7>\\测试"},
               {"op":"paint","target":{"ref":"c"},"material":"镀铬"},
               {"op":"cylinder","radius":2,"height":2.31,"segments":3}
            ]);
            apply(&mut doc, steps);
        }
        "round" => {
            for level in 0..2 {
                apply(
                    &mut doc,
                    Value::Array(
                        (0..10)
                            .map(|i| {
                                json!({
                                    "op":"cylinder","segments":768,"origin":[3*i,0,3*level],
                                    "radius":1,"height":2.31
                                })
                            })
                            .collect(),
                    ),
                );
            }
        }
        "one" | "regular" | "unique" => {
            for level in 0..if name == "one" { 1 } else { 20 } {
                let range = if name == "one" { 1 } else { 250 };
                let items = (0..range).map(|i| {
                    let delta = if name == "unique" {
                        f64::from(level * 250 + i) / 10000.
                    } else {
                        0.
                    };
                    json!({"op":"box","name":"Wall","origin":[(i%25)*5, (i/25)*5, level*3],
                        "size":[4.+delta,0.2,3]})
                });
                apply(&mut doc, Value::Array(items.collect()));
            }
        }
        _ => panic!("unknown fixture"),
    }
    doc
}

fn main() {
    let mut args = std::env::args().skip(1);
    let name = args
        .next()
        .expect("empty, one, mixed, regular, unique or round");
    let doc = build(&name);
    if args.next().as_deref() == Some("emit") {
        std::io::stdout().write_all(&doc.export_fm()).unwrap();
    } else {
        common::sample(
            &format!("save.{name}"),
            1,
            || doc.export_fm(),
            |file| json!({"bytes":file.len()}),
        );
    }
}
