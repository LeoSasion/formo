// SPDX-License-Identifier: GPL-3.0-or-later
//! Release-only lab measurement. The larger ceiling below is never used by a host.
use super::*;
use formo_plugin_api::{Context, Snapshot};
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Instant;

/// Compare the same reports in both compiled guests. The model has already
/// produced both snapshots. Use the actual initial Resume allowance for each.
#[test]
#[ignore = "release lab with paired property snapshots and both versions of the guest"]
fn transfer_properties() {
    assert!(!std::hint::black_box(cfg!(debug_assertions)));
    let [old, new] = ["FORMO_PAST_SOLIDS", "FORMO_SOLIDS_WASM"].map(|name| {
        let registry = Registry::load(&[PathBuf::from(std::env::var_os(name).unwrap())]).unwrap();
        registry.guests[0].module().unwrap()
    });
    let file = std::fs::read(std::env::var_os("FORMO_PROPERTY_INPUT").unwrap()).unwrap();
    let pairs: Vec<(usize, [Snapshot; 2])> = serde_json::from_slice(&file).unwrap();
    let mut log =
        std::fs::File::create_new(std::env::var_os("FORMO_TRANSFER_LOG").unwrap()).unwrap();
    assert_eq!(pairs.len(), 3);
    for (faces, pair) in pairs {
        assert_eq!(pair[0].revision, pair[1].revision);
        assert_eq!(pair[0].document_id, pair[1].document_id);
        let mut expected = None;
        for which in [0, 1, 1, 0] {
            let module = [&old, &new][which];
            let snapshot = &pair[which];
            let budget = extension::resume_fuel(snapshot, extension::MAX_READS as u64 * CALL_FUEL);
            let mut samples = Vec::new();
            for i in 0..=9 {
                let call = Call::Resume {
                    command: "attributes".into(),
                    context: Context {
                        entry: Entry::Mcp,
                        action: Action::Query,
                    },
                    state: Value::Null,
                    snapshot: Snapshot {
                        document_id: snapshot.document_id.clone(),
                        revision: snapshot.revision.clone(),
                        results: snapshot.results.clone(),
                    },
                };
                let start = Instant::now();
                let bytes = encode_call(call).unwrap();
                let encode_ns = start.elapsed().as_nanos();
                let run = Instant::now();
                let packet = exchange(module, &bytes, budget).unwrap();
                let guest_ns = run.elapsed().as_nanos();
                let ns = start.elapsed().as_nanos();
                let Response::Finish { recipe, output } = packet.response else {
                    panic!("missing report")
                };
                assert!(recipe.steps.is_empty());
                assert_eq!(output["instances"].as_array().unwrap().len(), 64);
                assert_eq!(output["definitions"].as_array().unwrap().len(), 1);
                assert_eq!(expected.get_or_insert_with(|| output.clone()), &output);
                if i > 0 {
                    samples.push(json!({"ns":ns,"encode_ns":encode_ns,"guest_ns":guest_ns,
                        "stable":true,"bytes":bytes.len(),"fuel":packet.fuel,"memory":packet.memory}));
                }
            }
            writeln!(log,"{}",json!({"case":format!("properties.{faces}.{}",["before","native"][which]),
                "calls":1, "samples":samples,"values":{"placements":64,"faces":faces,"budget":budget}})).unwrap();
        }
    }
}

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

fn fixture(segments: usize, operation: &str) -> Snapshot {
    let body = json!({"action":"preview","unit":"mm","version":1,"steps":[
        {"op":"cylinder","as":"part","radius":800,"height":2500,"segments":segments},
        {"op":operation,"targets":[{"ref":"part"}]}
    ]});
    preview(body)
}

fn preview(body: Value) -> Snapshot {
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
    let module = &registry.guests[0].module().unwrap();
    let mut log =
        std::fs::File::create_new(std::env::var_os("FORMO_TRANSFER_LOG").unwrap()).unwrap();
    let version = std::env::var("FORMO_AUDIT_LABEL").unwrap();
    // The "unknown" command decodes and drops the entire snapshot but never
    // invokes the algorithm. "inspect" consumes the real compact query
    // response. The native incidence pass runs outside this transfer timer.
    for n in [16, 64, 128, 256, 512, 768, 1024, 2048] {
        for command in ["unknown", "inspect"] {
            let sample = fixture(
                n,
                if command == "inspect" {
                    "inspect_skin"
                } else {
                    "read_meshes"
                },
            );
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

fn sheet(n: usize) -> (Snapshot, Vec<usize>) {
    let points: Vec<_> = (0..=n)
        .flat_map(|y| (0..=n).map(move |x| [250 * x, 250 * y, 0]))
        .collect();
    let mut faces = Vec::new();
    let mut flip = Vec::new();
    for y in 0..n {
        for x in 0..n {
            let a = y * (n + 1) + x;
            let mut ring = [a, a + 1, a + n + 2, a + n + 1];
            if (x + y) % 2 == 1 {
                ring[1..].reverse();
                flip.push(faces.len());
            }
            faces.push([ring]);
        }
    }
    let sample = preview(json!({"action":"preview","version":1,"unit":"mm","steps":[
        {"op":"build_mesh","as":"panel","mesh":{"points":points,"faces":faces}},
        {"op":"read_meshes","targets":[{"ref":"panel"}]}
    ]}));
    (sample, flip)
}

/// Measure one real Resume round separately from production MCP timings.
/// The lab ceiling lets us observe how far a refused operation exceeded fuel.
#[test]
#[ignore = "release lab with FORMO_CLI, FORMO_SOLIDS_WASM and FORMO_TRANSFER_LOG"]
fn transfer_alignment() {
    assert!(!std::hint::black_box(cfg!(debug_assertions)));
    let plugin = PathBuf::from(std::env::var_os("FORMO_SOLIDS_WASM").unwrap());
    let registry = Registry::load(&[plugin]).unwrap();
    let module = &registry.guests[0].module().unwrap();
    let mut out =
        std::fs::File::create_new(std::env::var_os("FORMO_TRANSFER_LOG").unwrap()).unwrap();
    let version = std::env::var("FORMO_AUDIT_LABEL").unwrap();
    for n in [8, 32, 56] {
        let (sample, flip) = sheet(n);
        let formo_api::Outcome::Meshes { instances, .. } = &sample.results[0] else {
            panic!()
        };
        let state = json!({"seeds":[{"face":0,"handle":instances[0].handle}]});
        for cmd in ["unknown", "align"] {
            let mut rows = Vec::new();
            for i in 0..=9 {
                let call = Call::Resume {
                    command: cmd.into(),
                    context: Context {
                        entry: Entry::Mcp,
                        action: Action::Apply,
                    },
                    state: state.clone(),
                    snapshot: Snapshot {
                        document_id: sample.document_id.clone(),
                        revision: sample.revision.clone(),
                        results: sample.results.clone(),
                    },
                };
                let start = Instant::now();
                let bytes = encode_call(call).unwrap();
                let encode = start.elapsed().as_nanos();
                let run = Instant::now();
                let packet = exchange(module, &bytes, 300_000_000).unwrap();
                let guest = run.elapsed().as_nanos();
                let ns = start.elapsed().as_nanos();
                match packet.response {
                    Response::Error { error } if cmd == "unknown" => {
                        assert_eq!(error.code, "plugin_command")
                    }
                    Response::Finish { recipe, output } if cmd == "align" => {
                        assert_eq!(output["patches"][0]["connected"], n * n);
                        assert_eq!(output["patches"][0]["reverse"], json!(flip));
                        assert!(
                            matches!(recipe.steps.as_slice(),[formo_api::Step::EditTopology{
                            target:formo_api::Target::Id{id},
                            expected:Some(handle),scope:None,edit:formo_api::TopologyEdit::ReverseFaces{faces}}
                            ] if faces==&flip && handle==&instances[0].handle && id==&instances[0].object.id)
                        );
                    }
                    _ => panic!("Unexpected alignment response"),
                }
                if i != 0 {
                    rows.push(
                        json!({"ns":ns,"encode_ns":encode,"exchange_ns":guest,"stable":true,
                        "fuel":packet.fuel,"memory":packet.memory,"bytes":bytes.len()}),
                    );
                }
            }
            writeln!(out,"{}",json!({"case":format!("sheet.{cmd}.{n}"),"calls":1,
                "samples":rows,"values":{"checked":cmd,"faces":n*n,"flips":flip.len()},"version":version})).unwrap();
        }
    }
}

#[test]
#[ignore = "release lab with FORMO_INFO_WASM and FORMO_TRANSFER_LOG"]
fn transfer_events() {
    use formo_api::{Changes, Event, EventOrigin, EventTopic};
    use formo_plugin_api::observer::EventPage;
    assert!(!std::hint::black_box(cfg!(debug_assertions)));
    let plugin = std::env::var_os("FORMO_INFO_WASM").unwrap();
    let registry = Registry::load(&[PathBuf::from(plugin)]).unwrap();
    let module = registry.guests[0].module().unwrap();
    let mut log =
        std::fs::File::create_new(std::env::var_os("FORMO_TRANSFER_LOG").unwrap()).unwrap();
    for n in [1usize, 256, 1000, 5000, 10_000, 16_384] {
        let event = Event {
            origin: EventOrigin::Model,
            source: Default::default(),
            replay_of: None,
            action: Action::Apply,
            revision: "b".repeat(34),
            changes: Changes {
                topics: vec![EventTopic::Objects, EventTopic::Placements],
                created: (0..n).map(|i| format!("{i:032x}")).collect(),
                ..Default::default()
            }
            .into(),
        };
        let mut observations = vec![];
        let mut expected = None;
        for i in 0..=9 {
            let start = Instant::now();
            let input = encode_call(Call::Observe {
                command: "activity".into(),
                entry: Entry::Workbench,
                page: EventPage {
                    document_id: "a".repeat(32),
                    revision: event.revision.clone(),
                    since: "a".repeat(34),
                    next: event.revision.clone(),
                    more: false,
                    items: vec![event.clone()],
                },
            })
            .unwrap();
            let encoded = start.elapsed().as_nanos();
            let guest = Instant::now();
            // Diagnostic only. Production budgets are enforced in observer.rs.
            let trial = exchange(&module, &input, 400_000_000);
            let guest_ns = guest.elapsed().as_nanos();
            let ns = start.elapsed().as_nanos();
            let (values, fuel, memory) = match trial {
                Ok(Exchange {
                    response: Response::Notification { output },
                    fuel,
                    memory,
                    ..
                }) => {
                    assert_eq!(output["objects"], n);
                    assert_eq!(output["net_objects"], n);
                    assert_eq!(output["transactions"], 1);
                    (output, fuel, memory)
                }
                Ok(_) => panic!("invalid response"),
                Err(error) => (json!({"error":error.code}), 0, 0),
            };
            if i == 0 {
                expected = Some(values);
            } else {
                observations.push(json!({"ns":ns,"encode_ns":encoded,"exchange_ns":guest_ns,
                    "stable":Some(&values)==expected.as_ref(),"memory":memory,"fuel":fuel,"bytes":input.len()}));
            }
        }
        writeln!(
            log,
            "{}",
            json!({"case":format!("transfer.{n}"),"samples":observations,
            "calls":1,"values":expected})
        )
        .unwrap();
    }
}
