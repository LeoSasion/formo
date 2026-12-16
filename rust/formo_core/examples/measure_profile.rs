// SPDX-License-Identifier: GPL-3.0-or-later
//! Absolute costs with distinct postconditions. Feed profiles.py --fixtures on stdin.
#[path = "../../../benchmarks/reuse/common.rs"]
mod common;
use common::{prepared, sample};
use formo_api::{Outcome, Reply, Request};
use formo_core::model::{Access, Document};
use sculta_core::{curves::make_extrude_2d_with_holes, MeshInvariants};
use serde_json::{json, Value};
use std::collections::BTreeMap;

type Point = (f64, f64);
fn metres(ring: &Value) -> Vec<Point> {
    ring.as_array()
        .unwrap()
        .iter()
        .map(|v| {
            (
                f64::from((v[0].as_f64().unwrap() * 0.001) as f32),
                f64::from((v[1].as_f64().unwrap() * 0.001) as f32),
            )
        })
        .collect()
}

fn area(points: &[Point]) -> f64 {
    points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .map(|(&(x, y), &(u, v))| x * v - u * y)
        .sum::<f64>()
        .abs()
        * 0.5
}

fn main() {
    let cases: BTreeMap<String, Vec<Value>> = serde_json::from_reader(std::io::stdin()).unwrap();
    assert!(!cases.is_empty());
    for (label, steps) in cases {
        let outer = metres(&steps[0]["vertices"]);
        let holes = steps[0]["holes"]
            .as_array()
            .into_iter()
            .flatten()
            .map(metres)
            .collect::<Vec<_>>();
        let corners = outer.len() + holes.iter().map(Vec::len).sum::<usize>();
        let h = steps[1]["height"].as_f64().unwrap() * 0.001;
        let expected = (area(&outer) - holes.iter().map(|p| area(p)).sum::<f64>()) * h;
        sample(
            &format!("sculta.extrude.{label}"),
            1,
            || make_extrude_2d_with_holes(&outer, &holes, 0., h, 1),
            |result| match result {
                Ok(mesh) => {
                    let inv = MeshInvariants::compute(mesh);
                    json!({"verts":mesh.verts.len(),"faces":mesh.faces.len(),
                           "valid":inv.is_valid_solid(),"watertight":inv.watertight,
                           "boundaries":inv.boundary_edges,"degenerate":inv.degenerate_faces,
                           "non_manifold":inv.non_manifold_edges,"volume":inv.volume,
                           "abs_error_m3":(inv.volume-expected).abs()})
                }
                Err(reason) => json!({"rejected":reason}),
            },
        );

        let request = |d: &Document| -> Request {
            serde_json::from_value(json!({"version":1,"action":"apply","unit":"mm",
                "base":d.status().revision,"steps":steps[..3]}))
            .unwrap()
        };
        let check = |reply: &Reply| {
            assert!(reply.ok, "{:?}", reply.error);
            let Outcome::Measurement { geometry, .. } = &reply.results[2] else {
                panic!()
            };
            assert_eq!(geometry.faces, corners + 2);
            assert_eq!(geometry.edges, corners * 3);
            assert_eq!(geometry.vertices, corners * 2);
            json!(geometry)
        };
        prepared(
            &format!("formo.apply.{label}"),
            1,
            || {
                let d = Document::default();
                let q = request(&d);
                (d, Some(q))
            },
            |(d, q)| d.execute(Access::OWNER, q.take().unwrap()),
            check,
        );
        prepared(
            &format!("formo.json.{label}"),
            1,
            || {
                let d = Document::default();
                let q = serde_json::to_vec(&request(&d)).unwrap();
                (d, q)
            },
            |(d, q)| serde_json::to_vec(&d.execute_json(Access::OWNER, q)).unwrap(),
            |bytes| check(&serde_json::from_slice(bytes).unwrap()),
        );
        let mut d = Document::default();
        let mut req = request(&d);
        req.steps.push(
            serde_json::from_value(json!({"op":"inspect","target":{"ref":"floor"}})).unwrap(),
        );
        let reply = d.execute(Access::OWNER, req);
        let Outcome::Inspection { topology, .. } = &reply.results[3] else {
            panic!()
        };
        assert!(topology.watertight && (topology.volume_m3.unwrap() - expected).abs() < 1e-7);
    }
}
