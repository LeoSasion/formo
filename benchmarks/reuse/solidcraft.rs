// SPDX-License-Identifier: GPL-3.0-or-later
//! Actual SolidCraft engine, MCP client and WASM runtime. The TCP control
//! responder is this harness in a separate process using a headless backend.
//! No SolidCraft UI, user control server or persistent plugin installation.
mod common;
use common::prepared;
use craft_plugin::{CommandSchema, Effect, FileGrant, HostError, PluginHost, Result as HostResult};
use serde_json::{Value, json};
use solidcraft_engine::Session;
use solidcraft_mcp::{Backend, Headless, Remote, Server};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::process::{Child, Command, Stdio};

fn headless() -> Headless {
    Headless::new(solidcraft_engine_app::session())
}
fn command(i: usize) -> Value {
    json!({"command":"solid.box","params":{"length":4000,"width":200,"height":3000,
           "corner":[5000*i,0,0],"body_name":format!("wall {i}")}})
}
fn batch(n: usize) -> Value {
    json!({"commands":(0..n).map(command).collect::<Vec<_>>(),"rollback":true})
}
fn call(s: &mut Server, name: &str, p: Value) -> Value {
    let q = json!({"jsonrpc":"2.0","id":145,"method":"tools/call","params":{"name":name,"arguments":p}});
    let r: Value = serde_json::from_str(&s.handle_line(&q.to_string()).unwrap()).unwrap();
    let text = r["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_default();
    let failed = r["result"]["isError"] == true || r.get("error").is_some();
    let data = serde_json::from_str::<Value>(text).unwrap_or_default();
    json!({"error":failed,"data":data})
}

fn respond() {
    let mut secret = String::new();
    std::io::stdin().read_line(&mut secret).unwrap();
    assert!(!secret.trim().is_empty());
    let mut session = headless();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    println!("{}", listener.local_addr().unwrap());
    std::io::stdout().flush().unwrap();
    // The official client reconnects before non-retryable engine.batch.
    // Preserve one engine across connections until the parent closes stdin.
    let addr = listener.local_addr().unwrap();
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let done = Arc::new(AtomicBool::new(false));
    let mark = done.clone();
    let shutdown = std::thread::spawn(move || {
        let _ = std::io::stdin().read_line(&mut String::new());
        mark.store(true, Ordering::Release);
        let _ = std::net::TcpStream::connect(addr);
    });
    for result in listener.incoming() {
        let mut out = result.unwrap();
        if done.load(Ordering::Acquire) {
            break;
        }
        out.set_read_timeout(Some(std::time::Duration::from_secs(30)))
            .unwrap();
        out.set_nodelay(true).unwrap();
        for line in BufReader::new(out.try_clone().unwrap()).lines() {
            let Ok(line) = line else { break };
            let Ok(mut r) = serde_json::from_str::<Value>(&line) else {
                break;
            };
            if r["token"] != secret.trim() {
                break;
            }
            let params = r["params"].take();
            let mut reply = match session.call(r["method"].as_str().unwrap_or(""), params) {
                Ok(value) => json!({"ok":true,"result":value}),
                Err(err) => json!({"ok":false,"error":err}),
            };
            reply["id"] = r["id"].take();
            if writeln!(out, "{reply}").is_err() {
                break;
            }
        }
    }
    shutdown.join().unwrap();
    println!("{}", common::memory());
}

/// Keep the entire control reply path in the timing. Session creation, port
/// negotiation, and child shutdown are all outside it.
struct App {
    server: Option<Server>,
    child: Option<Child>,
}
impl App {
    fn open(remote: bool) -> Self {
        if !remote {
            return Self {
                server: Some(Server::new(Box::new(headless()))),
                child: None,
            };
        }
        let mut spawn = Command::new(std::env::current_exe().unwrap());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            spawn.creation_flags(0x08000000);
        }
        let mut child = spawn
            .arg("--control")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let secret = solidcraft_control::server::new_token().unwrap();
        writeln!(child.stdin.as_mut().unwrap(), "{secret}").unwrap();
        let mut address = String::new();
        BufReader::new(child.stdout.as_mut().unwrap())
            .read_line(&mut address)
            .unwrap();
        assert!(address.starts_with("127.0.0.1:"));
        let bridge = Remote::connect_with_token(address.trim(), Some(&secret)).unwrap();
        Self {
            server: Some(Server::new(Box::new(bridge))),
            child: Some(child),
        }
    }
}
impl Drop for App {
    fn drop(&mut self) {
        drop(self.server.take());
        if let Some(mut child) = self.child.take() {
            drop(child.stdin.take());
            let output = child.wait_with_output().unwrap();
            assert!(output.status.success());
            let rss: Value = serde_json::from_slice(&output.stdout).unwrap();
            eprintln!("{rss}");
        }
    }
}

struct GuestHost {
    session: Session,
    checkpoint: Option<u64>,
    commands: usize,
    commits: usize,
    rollbacks: usize,
}
impl GuestHost {
    fn new() -> Self {
        Self {
            session: solidcraft_engine_app::session(),
            checkpoint: None,
            commands: 0,
            commits: 0,
            rollbacks: 0,
        }
    }
}
impl PluginHost for GuestHost {
    fn command_catalog(&self) -> Vec<CommandSchema> {
        vec![CommandSchema {
            name: "solid.box".into(),
            input_schema: json!({"type":"object"}),
            output_schema: json!({"type":"object"}),
            effect: Effect::Edit,
            group: None,
        }]
    }
    fn run_command(&mut self, name: &str, args: &Value) -> HostResult<Value> {
        assert_eq!(name, "solid.box");
        self.commands += 1;
        self.session
            .execute(name, args)
            .map_err(|e| HostError::Trap {
                reason: e.to_string(),
            })
    }
    fn begin_transaction(&mut self) -> HostResult<()> {
        self.checkpoint = Some(self.session.checkpoint());
        Ok(())
    }
    fn commit_transaction(&mut self) -> HostResult<()> {
        self.session
            .drop_checkpoint(self.checkpoint.take().unwrap());
        self.commits += 1;
        Ok(())
    }
    fn rollback_transaction(&mut self) -> HostResult<()> {
        self.session
            .restore_checkpoint(self.checkpoint.take().unwrap())
            .unwrap();
        self.rollbacks += 1;
        Ok(())
    }
    fn granted_folders(&self) -> Vec<FileGrant> {
        vec![]
    }
    fn log(&mut self, _: &str) {}
    fn progress(&mut self, _: f32, _: &str) {}
}

fn plugin() {
    let (package, version) = craft_plugin::API.split_once('@').unwrap();
    let source = std::fs::read_to_string("src/solidcraft/crates/craft-plugin-wasm/src/fixture.wat")
        .unwrap()
        .replace("\r\n", "\n")
        .replace("__PACKAGE__", package)
        .replace("__VERSION__", version)
        .replace("app.write", "solid.box");
    let manifest = craft_plugin::parse_manifest(
        json!({"id":"sample","name":"Sample","version":"1",
        "capabilities":["commands@0.1"],"runtime":{"module":"plugin.wasm",
        "entries":[{"name":"make","effect":"edit","input_schema":{"type":"object"}}],
        "commands":["solid.box"],"limits":{"fuel":100000,"memory_mib":1,"deadline_ms":5000}}})
        .to_string()
        .as_bytes(),
        "sample",
    )
    .unwrap();
    for (name, code) in [
        ("commit", source.clone()),
        (
            "trap",
            source.replace("call $box\n      call $box", "call $box\n      unreachable"),
        ),
    ] {
        let bytes = wat::parse_str(code).unwrap();
        prepared(
            &format!("wasm.host.{name}"),
            1,
            || Some(GuestHost::new()),
            |ctx| {
                let (h, res) = craft_plugin_wasm::run(
                    ctx.take().unwrap(),
                    &manifest,
                    &bytes,
                    "make",
                    &json!({}),
                );
                (std::cell::RefCell::new(h), res.is_ok())
            },
            |(h, ok)| {
                let mut host = h.borrow_mut();
                let m = host.session.execute("inspect.measure", &json!({})).unwrap();
                json!({"ok":ok,"commands":host.commands,"rollback":host.rollbacks,"commit":host.commits,
                  "bodies":m["body_count"],"total_mm3":m["total"]["volume_mm3"]})
            },
        );
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--control") {
        return respond();
    }
    for n in [1, 8, 32] {
        let request = batch(n);
        prepared(
            &format!("engine.{n}"),
            1,
            solidcraft_engine_app::session,
            |s| {
                let ok = request["commands"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|c| s.execute("solid.box", &c["params"]).is_ok());
                (ok, s.execute("inspect.measure", &json!({})).unwrap())
            },
            |(ok, m)| json!({"error":!ok,"count":m["body_count"],"total_mm3":m["total"]["volume_mm3"]}),
        );
        for (remote, route) in [(false, "headless"), (true, "remote")] {
            prepared(
                &format!("mcp.{route}.{n}"),
                1,
                || App::open(remote),
                |app| {
                    let s = app.server.as_mut().unwrap();
                    let edit = call(s, "batch", request.clone());
                    let result = call(s, "measure", json!({}));
                    (edit, result)
                },
                |(edit, result)| {
                    json!({"error":edit["error"],"completed":edit["data"]["completed"],
                "count":result["data"]["body_count"],"total_mm3":result["data"]["total"]["volume_mm3"]})
                },
            );
        }
    }
    for (name, params) in [
        (
            "failure",
            json!({"commands":[command(0),{"command":"solid.extrude","params":{"distance":"bogus +"}}],"rollback":true}),
        ),
        (
            "preview",
            json!({"commands":[command(0),command(1)],"dry_run":true}),
        ),
        ("undo", batch(2)),
    ] {
        prepared(
            &format!("mcp.{name}"),
            1,
            || Server::new(Box::new(headless())),
            |s| {
                let edit = call(s, "batch", params.clone());
                let before = call(s, "measure", json!({}));
                let summary = call(s, "inspect_design", json!({"measure":false}));
                let undo = if name == "undo" {
                    call(s, "undo", json!({}))
                } else {
                    Value::Null
                };
                let after = call(s, "measure", json!({}));
                json!({"edit_error":edit["error"],"completed":edit["data"]["completed"],
               "undone":edit["data"]["undone"],"before":before["data"]["body_count"],
               "undo_size":summary["data"]["undo"],"undo_error":undo["error"],
               "after":after["data"]["body_count"]})
            },
            Clone::clone,
        )
    }
    plugin();
}
