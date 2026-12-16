// SPDX-License-Identifier: GPL-3.0-or-later
//! Offline calibration with the same command types and two manifest strategies.
use super::*;
use std::{io::Write, time::Instant};

#[test]
#[ignore = "requires release WASMs of the same Inspector with dynamic and prebuilt declarations"]
fn compare_inspector_manifests() {
    assert!(!std::hint::black_box(cfg!(debug_assertions)));
    let mut config = Config::default();
    config.consume_fuel(true);
    let packet = encode_call(Call::Describe).unwrap();
    let mut log =
        std::fs::File::create_new(std::env::var_os("FORMO_MANIFEST_LOG").unwrap()).unwrap();
    let mut expected = None;
    for (label, key) in [
        ("dynamic", "FORMO_DYNAMIC_INSPECTOR"),
        ("prebuilt", "FORMO_INSPECTOR_WASM"),
    ] {
        let wasm = std::fs::read(std::env::var_os(key).unwrap()).unwrap();
        // Lazy translation spends fuel on first use. Never prime the module
        // used by a trial, even with a rejected request.
        let fresh = || Module::new(&Engine::new(&config), &wasm[..]).unwrap();
        let production = exchange(&fresh(), &packet, CALL_FUEL);
        let status = production.err().map(|err| err.code);
        if label == "prebuilt" {
            assert_eq!(status, None);
        }
        // Calibration only. The deployed host must refuse an over-budget
        // Describe, even if it would produce a correct manifest here.
        let mut samples = Vec::new();
        let mut first = None;
        for i in 0..10 {
            let module = fresh();
            let at = Instant::now();
            let value = exchange(&module, &packet, CALL_FUEL * 2).unwrap();
            let ns = at.elapsed().as_nanos();
            let bytes = value.raw;
            assert_eq!(
                status.as_deref(),
                (value.fuel > CALL_FUEL).then_some("plugin_budget")
            );
            assert_eq!(&bytes, expected.get_or_insert_with(|| bytes.clone()));
            let Response::Manifest { manifest } = value.response else {
                panic!()
            };
            let metrics = json!({"commands":manifest.commands.len(),"response_bytes":bytes.len(),
                "linear_memory":value.memory,"fuel":value.fuel,"wasm_bytes":wasm.len(),
                "normal_error":status,"normal_limit":CALL_FUEL,"test_limit":CALL_FUEL*2});
            if i == 0 {
                first = Some(metrics);
            } else {
                samples.push(
                    json!({"ns":ns,"stable":first.as_ref()==Some(&metrics),"fuel":value.fuel}),
                );
            }
        }
        writeln!(
            log,
            "{}",
            json!({"case":format!("describe.{label}"),"calls":1,"values":first,"samples":samples})
        )
        .unwrap();
    }
}
