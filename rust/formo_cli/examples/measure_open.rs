// SPDX-License-Identifier: GPL-3.0-or-later
//! Native read, including all canonical validation. The file is read again
//! for each run of the second series. No file cache flush is implied.
#[path = "../../../benchmarks/reuse/common.rs"]
mod common;
use formo_api::{Action, Request};
use formo_core::model::{Access, Document};
use serde_json::json;
use std::path::PathBuf;

fn main() {
    let mut args = std::env::args_os().skip(1);
    let path = PathBuf::from(args.next().expect("a native .fm snapshot"));
    let name = path.file_stem().unwrap().to_str().unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let list = || {
        let mut r = Request::new(Action::Query);
        r.steps =
            serde_json::from_value(json!([{"op":"list","limit":1},{"op":"materials"}])).unwrap();
        r
    };
    let verify = |doc: &Document| {
        let recovered = doc.export_fm();
        assert_eq!(bytes.len(), recovered.len());
        assert!(bytes == recovered);
        json!({"bytes":bytes.len(),"exact":true})
    };
    common::sample(
        &format!("{name}.open"),
        1,
        || Document::from_fm(&bytes).unwrap(),
        verify,
    );
    common::prepared(
        &format!("{name}.file_query"),
        1,
        list,
        |r| {
            let mut doc = Document::from_fm(&std::fs::read(&path).unwrap()).unwrap();
            let result = doc.execute(Access::READ, r.clone());
            assert!(result.ok);
            (doc, serde_json::to_vec(&result).unwrap())
        },
        |(doc, encoded)| {
            let mut proof = verify(doc);
            let response: serde_json::Value = serde_json::from_slice(encoded).unwrap();
            proof["objects"] = response["results"][0]["total"].clone();
            proof["materials"] = response["results"][1]["total"].clone();
            proof
        },
    );
}
