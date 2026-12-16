// SPDX-License-Identifier: GPL-3.0-or-later
//! Native read with complete input validation. For workbench JSON the
//! harness supplies an independently checked re-encoding. The file is read again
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
    let expected = match args.next().as_deref().and_then(|s| s.to_str()) {
        Some("--emit") => {
            use std::io::Write;
            std::io::stdout()
                .write_all(&Document::from_fm(&bytes).unwrap().export_fm())
                .unwrap();
            return;
        }
        Some("--reference") => Some(std::fs::read(args.next().expect("checked .fm")).unwrap()),
        None => None,
        _ => panic!("Use --emit or --reference <checked .fm>"),
    };
    if args.next().as_deref().and_then(|s| s.to_str()) == Some("--save") {
        let loaded = Document::from_fm(&bytes).unwrap();
        let reference = expected.as_deref().unwrap_or(&bytes);
        common::sample(
            &format!("{name}.save"),
            1,
            || loaded.export_fm(),
            |file| {
                assert_eq!(file.len(), reference.len());
                assert!(file == reference);
                json!({"bytes":bytes.len(),"encoded":file.len(),"exact_reference":true})
            },
        );
    }
    let list = || {
        let mut r = Request::new(Action::Query);
        r.steps =
            serde_json::from_value(json!([{"op":"list","limit":1},{"op":"materials"}])).unwrap();
        r
    };
    let verify = |doc: &Document| {
        let recovered = doc.export_fm();
        let reference = expected.as_deref().unwrap_or(&bytes);
        assert_eq!(reference.len(), recovered.len());
        assert!(reference == recovered);
        if expected.is_some() {
            json!({"bytes":bytes.len(),"encoded":recovered.len(),"exact_reference":true})
        } else {
            json!({"bytes":bytes.len(),"exact":true})
        }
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
