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

#[test]
#[ignore = "offline release fuel calibration for a real inspector command"]
fn intersection_plan_cost() {
    assert!(!std::hint::black_box(cfg!(debug_assertions)));
    let mut config = Config::default();
    config.consume_fuel(true);
    let wasm = std::fs::read(std::env::var_os("FORMO_INSPECTOR_WASM").unwrap()).unwrap();
    let mut log = std::fs::File::create_new(std::env::var_os("FORMO_PLAN_LOG").unwrap()).unwrap();
    for count in [1, 64, 128, 256] {
        for guides in [false, true] {
            let mut pairs = Vec::new();
            for i in 0..count {
                let (x, y) = (3000 * (i % 2) + 312, 27 + (i * 31) % 250);
                let vertical = json!({"kind":"line","points":[[x,y,-100],[x,y,2100]]});
                pairs.push(if guides {
                    json!([vertical,{"kind":"line","points":[[0,y,0],[1,y,0]]}])
                } else {
                    json!([{"kind":"face","target":i%2,"index":0},vertical])
                });
            }
            let mut args = json!({"pairs":pairs});
            if !guides {
                args["targets"] = json!([{"id":"11111111-1111-4111-8111-111111111111"},{"id":"22222222-2222-4222-8222-222222222222"}]);
            }
            let packet = encode_call(Call::Plan {
                command: "intersections".into(),
                arguments: args.clone(),
            })
            .unwrap();
            let fresh = || Module::new(&Engine::new(&config), &wasm[..]).unwrap();
            let status = exchange(&fresh(), &packet, CALL_FUEL).err().map(|e| e.code);
            let mut metrics = None;
            let mut samples = Vec::new();
            for i in 0..10 {
                let module = fresh();
                let at = Instant::now();
                // Offline calibration only. Always verify with the unmodified
                // production limit on another cold module first.
                let value = exchange(&module, &packet, 4 * CALL_FUEL).unwrap();
                let ns = at.elapsed().as_nanos();
                assert_eq!(
                    status.as_deref(),
                    (value.fuel > CALL_FUEL).then_some("plugin_budget")
                );
                let Response::Recipe { recipe } = value.response else {
                    panic!("expected a recipe")
                };
                assert_eq!(recipe.unit, formo_api::Unit::Mm);
                assert_eq!(recipe.steps.len(), 1);
                let step = serde_json::to_value(&recipe.steps[0]).unwrap();
                assert_eq!(step["op"], "intersect_elements");
                let decoded: Vec<[formo_api::IntersectionOperand; 2]> =
                    serde_json::from_value(args["pairs"].clone()).unwrap();
                assert_eq!(step["pairs"], serde_json::to_value(decoded).unwrap());
                assert_eq!(step["targets"], args["targets"]);
                let row = json!({"pairs":count,"wasm_bytes":wasm.len(),"input_bytes":packet.len(),
                    "reply_bytes":value.raw.len(),"fuel":value.fuel,"linear_memory":value.memory,
                    "normal_error":status,"normal_limit":CALL_FUEL,"test_limit":4*CALL_FUEL});
                if i == 0 {
                    metrics = Some(row);
                } else {
                    samples.push(
                        json!({"ns":ns,"stable":metrics.as_ref()==Some(&row),"fuel":value.fuel}),
                    );
                }
            }
            let name = if guides { "guides" } else { "pierce" };
            writeln!(
                log,
                "{}",
                json!({"case":format!("plan.{name}{count}"),"calls":1,
                "values":metrics,"samples":samples})
            )
            .unwrap();
        }
    }
}
