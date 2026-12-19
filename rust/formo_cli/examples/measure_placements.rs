// SPDX-License-Identifier: GPL-3.0-or-later
//! One 5,000-placement request. Keep parsing, execution and reply encoding
//! separate. Command time is directly observed, never the sum of stages.
#[path = "../../../benchmarks/reuse/common.rs"]
mod common;
use common::{prepared, sample};
use formo_api::{Action, Outcome, Reply, Request, Step, Target, Unit};
use formo_core::model::{decode, Access, Document};
use serde_json::{json, Value};

const N: usize = 5000;
const EXAMPLE: &[u8] = include_bytes!("../../../examples/model/column-grid.json");

fn origin(i: usize) -> [f64; 3] {
    [
        (4000 * (1 + i % 25)) as f64,
        (-4000 * (i / 25 % 20) as i32) as f64,
        (3000 * (i / 500)) as f64,
    ]
}

fn setup(explicit: bool) -> (Document, Request) {
    let mut doc = Document::default();
    let mut setup = decode(EXAMPLE).unwrap();
    setup.base = Some(doc.status().revision);
    let mut rest = setup.steps.split_off(4);
    let ready = doc.execute(Access::OWNER, setup);
    assert!(ready.ok);
    let id = ready.events[0].changes.created[0].clone();
    let Step::PlaceInstances { grid, .. } = rest.remove(0) else {
        unreachable!()
    };
    let mut request = Request::new(Action::Apply);
    request.base = Some(ready.revision);
    request.unit = Unit::Mm;
    request.steps.push(Step::PlaceInstances {
        target: Target::Id { id },
        origins: explicit.then(|| (0..N).map(origin).collect()),
        grid: if explicit { None } else { grid },
        names: None,
        first_as: None,
        last_as: None,
    });
    (doc, request)
}

fn verify(doc: &Document, r: &Reply) -> Value {
    assert!(r.ok, "{:?}", r.error);
    let ids = &r.events[0].changes.created;
    let Outcome::Placements {
        start,
        count,
        first_id,
        last_id,
        prototype_id,
    } = &r.results[0]
    else {
        panic!("missing range");
    };
    assert_eq!((*start, *count, ids.len()), (0, N, N));
    assert_eq!(first_id, &ids[0]);
    assert_eq!(last_id, &ids[N - 1]);
    let file = doc.export_fm();
    let root: Value = serde_json::from_slice(&file).unwrap();
    let scene = &root["scene"];
    assert_eq!(scene["protos"].as_array().unwrap().len(), 1);
    assert_eq!(scene["protos"][0]["faces"].as_array().unwrap().len(), 770);
    let groups = scene["groups"].as_array().unwrap();
    assert_eq!(groups.len(), N + 1);
    assert_eq!(groups[0]["uid"], *prototype_id);
    let mut unique = std::collections::HashSet::new();
    for (i, item) in groups[1..].iter().enumerate() {
        assert!(unique.insert(&ids[i]) && ids[i] != *prototype_id);
        assert_eq!(item["uid"], ids[i]);
        assert_eq!(item["proto"], 0);
        assert_eq!(item["layer"], "东区");
        for (axis, x) in origin(i).iter().enumerate() {
            assert_eq!(item["xform"][12 + axis], x / 1000.);
        }
    }
    json!({"copies":N,"faces":770,"prototypes":1,"bytes":file.len()})
}

fn main() {
    for (name, explicit) in [("grid", false), ("explicit", true)] {
        let (mut scene, req) = setup(explicit);
        let wire = serde_json::to_vec(&req).unwrap();
        let reply = scene.execute(Access::OWNER, req);
        let expected = verify(&scene, &reply);
        let output = serde_json::to_vec(&reply).unwrap();
        sample(
            &format!("{name}.decode"),
            1,
            || decode(&wire).unwrap(),
            |request| {
                assert_eq!(serde_json::to_vec(request).unwrap(), wire);
                json!({"request_bytes":wire.len(),"copies":N})
            },
        );
        sample(
            &format!("{name}.encode"),
            1,
            || serde_json::to_vec(&reply).unwrap(),
            |bytes| {
                assert_eq!(bytes, &output);
                json!({"reply_bytes":bytes.len(),"copies":N})
            },
        );
        prepared(
            &format!("{name}.typed"),
            1,
            || Some(setup(explicit)),
            |s| {
                let (mut doc, req) = s.take().unwrap();
                let result = doc.execute(Access::OWNER, req);
                (doc, result)
            },
            |(doc, result)| {
                let values = verify(doc, result);
                assert_eq!(values, expected);
                values
            },
        );
        prepared(
            &format!("{name}.command"),
            1,
            || {
                let (doc, req) = setup(explicit);
                Some((doc, serde_json::to_vec(&req).unwrap()))
            },
            |s| {
                let (mut doc, wire) = s.take().unwrap();
                let result = doc.execute_json(Access::OWNER, &wire);
                let bytes = serde_json::to_vec(&result).unwrap();
                (doc, result, bytes)
            },
            |(doc, result, bytes)| {
                let values = verify(doc, result);
                assert_eq!(values, expected);
                assert_eq!(*bytes, serde_json::to_vec(result).unwrap());
                assert_eq!(bytes.len(), output.len());
                values
            },
        );
    }
}
