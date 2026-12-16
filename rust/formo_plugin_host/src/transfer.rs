// SPDX-License-Identifier: GPL-3.0-or-later
//! Release-only lab measurement. The larger ceiling below is never used by a host.
use super::*;
use formo_plugin_api::{Context, Snapshot};
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Instant;

#[test]
fn untrusted_state_cannot_expand_the_host_packet() {
    let mut packet = Packet(Vec::new());
    packet.write_all(&vec![1; MAX_REQUEST_BYTES]).unwrap();
    assert!(packet.write(&[1]).is_err());
    assert_eq!(packet.0.len(), MAX_REQUEST_BYTES);
    let call = Call::Plan {
        command: "test".into(),
        arguments: json!({"state":"x".repeat(MAX_REQUEST_BYTES)}),
    };
    assert_eq!(encode_call(call).unwrap_err().code, "limit");
}

fn fixture(segments: usize) -> Snapshot {
    let body = json!({"action":"preview","unit":"mm","version":1,"steps":[
        {"op":"cylinder","as":"part","radius":800,"height":2500,"segments":segments},
        {"op":"read_meshes","targets":[{"ref":"part"}]}
    ]});
    let mut proc = Command::new(std::env::var_os("FORMO_CLI").unwrap())
        .arg("run")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    proc.stdin
        .take()
        .unwrap()
        .write_all(&serde_json::to_vec(&body).unwrap())
        .unwrap();
    let output = proc.wait_with_output().unwrap();
    assert!(output.status.success());
    let mut reply: formo_api::Reply = serde_json::from_slice(&output.stdout).unwrap();
    assert!(reply.ok);
    // Keep the same lengths and bytes throughout the series.
    Snapshot {
        document_id: "a".repeat(32),
        revision: "b".repeat(34),
        results: vec![reply.results.pop().unwrap()],
    }
}

#[test]
#[ignore = "release lab with FORMO_CLI, FORMO_SOLIDS_WASM and FORMO_TRANSFER_LOG"]
fn transfer_cylinders() {
    assert!(!std::hint::black_box(cfg!(debug_assertions)));
    let plugin = std::env::var_os("FORMO_SOLIDS_WASM").unwrap();
    let registry = Registry::load(&[PathBuf::from(plugin)]).unwrap();
    let module = &registry.guests[0].module;
    let mut log =
        std::fs::File::create_new(std::env::var_os("FORMO_TRANSFER_LOG").unwrap()).unwrap();
    let version = std::env::var("FORMO_AUDIT_LABEL").unwrap();
    // The "unknown" command decodes and drops the entire snapshot but never
    // invokes the algorithm. "inspect" includes decoding and real diagnosis.
    for n in [16, 64, 128, 256, 512, 768, 1024] {
        for command in ["unknown", "inspect"] {
            let sample = fixture(n);
            let make_call = || Call::Resume {
                command: command.to_owned(),
                context: Context {
                    entry: Entry::Mcp,
                    action: Action::Query,
                },
                state: Value::Null,
                snapshot: Snapshot {
                    document_id: sample.document_id.clone(),
                    revision: sample.revision.clone(),
                    results: sample.results.clone(),
                },
            };
            let mut observations = vec![];
            let mut expected = None;
            for i in 0..=9 {
                let call = make_call();
                let start = Instant::now();
                let bytes = if version == "json" {
                    let mut buf = Packet(Vec::with_capacity(256));
                    serde_json::to_writer(&mut buf, &call).unwrap();
                    buf.0
                } else {
                    encode_call(call).unwrap()
                };
                let encode = start.elapsed().as_nanos();
                let guest = Instant::now();
                let trial = exchange(module, &bytes, 300_000_000);
                let run = guest.elapsed().as_nanos();
                let ns = start.elapsed().as_nanos();
                let result = match trial {
                    Ok(packet) => {
                        let answer = match packet.response {
                            Response::Finish { output, recipe } if command == "inspect" => {
                                assert!(recipe.steps.is_empty());
                                let d = &output["definitions"][0];
                                assert_eq!(d["faces"], n + 2);
                                assert_eq!(d["edges"], 3 * n);
                                for field in ["loose", "boundary", "non_manifold", "same_direction"]
                                {
                                    assert_eq!(d[field], json!([]));
                                }
                                output
                            }
                            Response::Error { error } if command == "unknown" => {
                                assert_eq!(error.code, "plugin_command");
                                json!({"decoded":true})
                            }
                            _ => panic!("unexpected reply"),
                        };
                        json!({"answer":answer,"bytes":bytes.len(),"fuel":packet.fuel,"memory":packet.memory})
                    }
                    Err(failure) => json!({"error":failure.code}),
                };
                if i == 0 {
                    expected = Some(result);
                } else {
                    let same = expected.as_ref().unwrap()["answer"] == result["answer"]
                        && result.get("error").is_none();
                    observations
                        .push(json!({"ns":ns,"encode_ns":encode,"exchange_ns":run,"stable":same,"fuel":result["fuel"],"memory":result["memory"],"bytes":result["bytes"]}));
                    assert!(same, "{result}");
                }
            }
            let metrics = expected.unwrap();
            writeln!(
                log,
                "{}",
                json!({"case":format!("{}.{}",command,n),"calls":1,
                "samples":observations,"values":metrics["answer"], "transfer":metrics,
                "version":version})
            )
            .unwrap();
            assert!(metrics.get("error").is_none(), "{metrics}");
        }
    }
}
