// SPDX-License-Identifier: GPL-3.0-or-later
//! Exercise the shipping command and transport without Python, Qt or an MCP client.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdout, Command, Stdio};

struct Client {
    child: Child,
    reader: BufReader<ChildStdout>,
    seq: u32,
}

impl Client {
    fn new(args: &[&str]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_formo"))
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let reader = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            reader,
            seq: 0,
        }
    }

    fn send(&mut self, bytes: &[u8]) {
        let pipe = self.child.stdin.as_mut().unwrap();
        pipe.write_all(bytes).unwrap();
        pipe.write_all(b"\r\n").unwrap();
        pipe.flush().unwrap();
    }

    fn read(&mut self) -> Value {
        let mut line = String::new();
        assert!(self.reader.read_line(&mut line).unwrap() > 0);
        serde_json::from_str(&line).unwrap()
    }

    fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.seq += 1;
        self.send(
            &serde_json::to_vec(
                &json!({"jsonrpc":"2.0","method":method,"id":self.seq,"params":params}),
            )
            .unwrap(),
        );
        let message = self.read();
        assert_eq!(message["id"], self.seq);
        message
    }

    fn model(&mut self, recipe: Value) -> Value {
        let reply = self.rpc(
            "tools/call",
            json!({"name":"formo_model","arguments":recipe}),
        );
        let result = &reply["result"];
        let text: Value =
            serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(result["structuredContent"], text);
        assert_eq!(result["isError"], text["ok"] == false);
        text
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        if std::thread::panicking() {
            let _ = self.child.wait();
        } else {
            assert!(self.child.wait().unwrap().success());
        }
    }
}

// Keep a single process at a time, including when cargo runs tests concurrently.
#[test]
fn stdio_and_mcp_are_scoped_and_transactional() {
    let q = json!({"version":1,"action":"query","steps":[{"op":"list"},{"op":"materials"}]});
    let recipe = json!([
        {"op":"box","size":[3000,500,2000],"as":"w","name":"外墙"},
        {"op":"define_material","name":"砖","rgb":[180,40,10]},
        {"op":"paint","target":{"ref":"w"},"material":"砖"},
        {"op":"inspect","target":{"ref":"w"}}
    ]);
    {
        let mut plain = Client::new(&["stdio"]);
        plain.send(&vec![b' '; formo_api::MAX_REQUEST_BYTES + 100]);
        assert_eq!(plain.read()["error"]["code"], "limit");
        plain.send(q.to_string().as_bytes());
        let initial = plain.read();
        plain.send(
            json!({"version":1,"action":"apply","steps":recipe})
                .to_string()
                .as_bytes(),
        );
        let denied = plain.read();
        assert_eq!(denied["error"]["code"], "base_required");
        assert_eq!(initial["revision"], denied["revision"]);
    }
    {
        let mut ro = Client::new(&["mcp"]);
        assert_eq!(
            ro.rpc("tools/list", json!({}))["result"]["tools"][0]["name"],
            "formo_model"
        );
        let denial = ro.rpc("tools/call", json!({"name":"save_document","arguments":{}}));
        assert_eq!(
            denial["result"]["structuredContent"]["error"]["code"],
            "permission"
        );
        let initial = ro.model(q.clone());
        let preview = ro.model(json!({"version":1,"unit":"mm","action":"preview","steps":recipe}));
        assert_eq!(preview["results"][3]["topology"]["volume_m3"], 3.0);
        assert!(preview["events"].as_array().unwrap().is_empty());
        let denied=ro.model(json!({"version":1,"unit":"mm","action":"apply","steps":recipe,"base":initial["revision"]}));
        assert_eq!(denied["error"]["code"], "permission");
        assert_eq!(initial, ro.model(q.clone()));
    }
    let mut cli = Client::new(&["mcp", "--allow-modeling"]);
    cli.send(b"{bad json");
    assert_eq!(cli.read()["error"]["code"], -32700);
    let initial = cli.model(q.clone());
    let apply =
        json!({"version":1,"unit":"mm","action":"apply","steps":recipe,"base":initial["revision"]});
    cli.send(json!({"jsonrpc":"2.0","method":"tools/call","params":{"name":"formo_model","arguments":apply}}).to_string().as_bytes());
    assert_eq!(
        cli.model(q.clone()),
        initial,
        "notifications cannot mutate or reply"
    );
    let made = cli.model(apply.clone());
    assert_eq!(made["events"].as_array().unwrap().len(), 1);
    let id = &made["events"][0]["changes"]["created"][0];
    assert!(id.as_str().is_some_and(|s| s.len() == 32));
    assert_eq!(id, &made["results"][3]["id"]);
    assert_eq!(cli.model(apply)["error"]["code"], "conflict");
    let before = cli.model(q.clone());
    let undo = cli.model(json!({"version":1,"action":"undo","base":before["revision"]}));
    assert_eq!(undo["events"][0]["changes"]["removed"][0], *id);
    let empty = cli.model(q.clone());
    assert_eq!(empty["results"], initial["results"]);
    let err = cli.model(
        json!({"version":1,"action":"apply","base":empty["revision"],
        "steps":[{"op":"box","size":[3,1,2]}, {"op":"define_material","name":"测试","rgb":[1,2,3]},
                 {"op":"translate","target":{"id":id},"delta":[1,0,0]}]}),
    );
    assert_eq!(err["error"]["step"], 2);
    assert_eq!(err["results"], json!([]));
    assert_eq!(err["events"], json!([]));
    assert_eq!(cli.model(q.clone()), empty);
    let redo = cli.model(json!({"version":1,"action":"redo","base":empty["revision"]}));
    assert_eq!(redo["events"][0]["changes"]["created"][0], *id);
    assert_eq!(cli.model(q.clone())["results"], before["results"]);
    drop(cli);

    let directory = tempfile::tempdir().unwrap();
    let dest = directory.path().join("model.fm");
    let mut host = Client::new(&[
        "mcp",
        "--allow-modeling",
        "--allow-save",
        "--output",
        dest.to_str().unwrap(),
    ]);
    let base = host.model(q.clone())["revision"].clone();
    let state =
        host.model(json!({"version":1,"unit":"mm","action":"apply","steps":recipe,"base":base}));
    let save = |rev: &Value| json!({"name":"save_document","arguments":{"base":rev}});
    let stale = host.rpc("tools/call", save(&base));
    assert_eq!(
        stale["result"]["structuredContent"]["error"]["code"],
        "conflict"
    );
    assert!(!dest.exists());
    let receipt = host.rpc("tools/call", save(&state["revision"]));
    let data = &receipt["result"]["structuredContent"];
    assert_eq!(data["revision"], state["revision"]);
    let bytes = std::fs::read(&dest).unwrap();
    assert_eq!(data["bytes"], bytes.len());
    let undo = host.model(json!({"version":1,"action":"undo","base":state["revision"]}));
    assert_eq!(
        undo["events"][0]["changes"]["removed"],
        state["events"][0]["changes"]["created"]
    );
    let duplicate = host.rpc("tools/call", save(&undo["revision"]));
    assert_eq!(
        duplicate["result"]["structuredContent"]["error"]["code"],
        "already_saved"
    );
    assert_eq!(std::fs::read(&dest).unwrap(), bytes);
    drop(host);
    let mut reopened = Client::new(&["mcp", "--open", dest.to_str().unwrap()]);
    let check = reopened.model(q);
    assert_eq!(
        check["results"][0]["items"][0]["id"],
        state["events"][0]["changes"]["created"][0]
    );
    assert_ne!(check["document_id"], state["document_id"]);
}
