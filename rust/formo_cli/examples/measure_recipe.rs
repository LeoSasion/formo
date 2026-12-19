// SPDX-License-Identifier: GPL-3.0-or-later
//! Release measurements through the public Rust document. No Python, GUI,
//! network or second geometry implementation. See benchmarks/reuse/README.md.
#[path = "../../../benchmarks/reuse/common.rs"]
mod common;
use common::{prepared, sample};
use formo_api::{Action, Reply, Request};
use formo_core::model::{self, Access, Document};
use serde_json::{json, Value};

fn walls(n: usize) -> Value {
    let mut steps = vec![];
    for i in 0..n {
        let name = format!("w{i}");
        steps.extend([
            json!({"op":"rectangle","as":name,"name":"Wall","origin":[5000*i,0,0],"size":[4000,200]}),
            json!({"op":"extrude","target":{"ref":name},"height":3000}),
            json!({"op":"measure","target":{"ref":name}}),
        ]);
    }
    json!(steps)
}
fn request(doc: &Document, steps: &Value, action: Action) -> Request {
    serde_json::from_value(
        json!({"version":1,"unit":"mm","base":doc.status().revision,"action":action,"steps":steps}),
    )
    .unwrap()
}
fn summary(reply: &Reply) -> Value {
    json!({"ok":reply.ok,"error":reply.error,"steps":reply.results.len(),
        "created":reply.events.first().map(|e|e.changes.created.len())})
}
fn recipe(tag: &str, steps: Value, action: Action) {
    let bytes = serde_json::to_vec(&request(&Document::default(), &steps, action)).unwrap();
    sample(
        &format!("decode.{tag}"),
        1,
        || model::decode(&bytes).unwrap(),
        |r| json!({"steps":r.steps.len(),"bytes":bytes.len()}),
    );
    prepared(
        &format!("apply_typed.{tag}"),
        1,
        || {
            let d = Document::default();
            let req = request(&d, &steps, action);
            (d, Some(req))
        },
        |(d, req)| d.execute(Access::OWNER, req.take().unwrap()),
        summary,
    );
    prepared(
        &format!("json_roundtrip.{tag}"),
        1,
        || {
            let d = Document::default();
            let bytes = serde_json::to_vec(&request(&d, &steps, action)).unwrap();
            (d, bytes)
        },
        |(d, b)| serde_json::to_vec(&d.execute_json(Access::OWNER, b)).unwrap(),
        |bytes| {
            let mut data = summary(&serde_json::from_slice(bytes).unwrap());
            data["bytes"] = json!(bytes.len());
            data
        },
    );
}
fn large_document() -> Document {
    let mut d = Document::default();
    for i in 0..20 {
        let steps = (0..250)
            .map(|k| {
                json!({"op":"box","name":"Wall",
          "origin":[(k%25)*5000, (k/25)*5000, i*3000],"size":[4000,200,3000]})
            })
            .collect();
        let reply = d.execute(Access::OWNER, request(&d, &steps, Action::Apply));
        assert!(reply.ok);
    }
    d
}

fn main() {
    for n in [1, 8, 32] {
        recipe(&format!("walls.{n}"), walls(n), Action::Apply);
    }
    let mut bad = walls(32);
    bad.as_array_mut()
        .unwrap()
        .push(json!({"op":"rename","target":{"ref":"missing"},"name":"x"}));
    recipe("rollback.32", bad, Action::Apply);
    recipe("preview.32", walls(32), Action::Preview);
    let c = json!({"op":"cylinder","radius":1000,"height":2000,"segments":768,"as":"a"});
    let a = json!({"ref":"a"});
    recipe(
        "inspection",
        json!([c,{"op":"inspect","target":a},{"op":"features","target":a},
        {"op":"section","target":a,"z":1000},{"op":"select_faces","target":a,"by":"top"}]),
        Action::Apply,
    );
    recipe(
        "step",
        json!([c,{"op":"export_step","target":a,"representation":"analytic_cylinder"}]),
        Action::Apply,
    );
    let mut render = walls(1);
    render
        .as_array_mut()
        .unwrap()
        .push(json!({"op":"render","target":{"ref":"w0"},"size":256}));
    recipe("render", render, Action::Apply);
    sample(
        "document.5000",
        1,
        large_document,
        |_| json!({"batches":20,"boxes":5000}),
    );
    let mut d = large_document();
    let q = d.execute(
        Access::READ,
        request(
            &d,
            &json!([{"op":"list","offset":4999,"limit":1}]),
            Action::Query,
        ),
    );
    let id = json!(q)["results"][0]["items"][0]["id"].clone();
    assert!(id.is_string());
    let edit = json!([{"op":"translate","target":{"id":id},"delta":[0,1000,0]},
                    {"op":"measure","target":{"id":id}}]);
    let miss = json!([edit[0],{"op":"rename","target":{"ref":"missing"},"name":"x"}]);
    for (name, ops, ok) in [
        ("edit_undo.5000", edit, true),
        ("rollback.5000", miss, false),
    ] {
        let mut req = request(&d, &ops, Action::Apply);
        let mut undo = Request::new(Action::Undo);
        sample(
            name,
            1,
            || {
                req.base = Some(d.status().revision);
                let result = d.execute(Access::OWNER, req.clone());
                if ok {
                    undo.base = Some(result.revision.clone());
                    let u = d.execute(Access::OWNER, undo.clone());
                    assert!(u.ok);
                }
                result
            },
            |r| {
                assert_eq!(r.ok, ok);
                summary(r)
            },
        )
    }
    sample(
        "save.5000",
        1,
        || d.export_fm(),
        |file| json!({"bytes":file.len()}),
    );
}
