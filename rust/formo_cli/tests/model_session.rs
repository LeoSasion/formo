// SPDX-License-Identifier: GPL-3.0-or-later
//! Exercise the shipping command and transport without Python, Qt or an MCP client.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdout, Command, Stdio};

static CLIENT: std::sync::Mutex<()> = std::sync::Mutex::new(());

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

    fn model_call(&mut self, recipe: Value) -> Value {
        self.rpc(
            "tools/call",
            json!({"name":"formo_model","arguments":recipe}),
        )["result"]
            .take()
    }

    fn model(&mut self, recipe: Value) -> Value {
        let result = self.model_call(recipe);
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
fn oversized_frames_are_rejected_as_a_whole_and_the_next_request_survives() {
    let _serial = CLIENT.lock().unwrap();
    let query = json!({"version":1,"action":"query","steps":[{"op":"list"}]});
    for mcp in [false, true] {
        let mut client = if mcp {
            Client::new(&["mcp", "--allow-modeling"])
        } else {
            Client::new(&["stdio"])
        };
        let frame = |id: u32, req: Value| {
            let value = if mcp {
                json!({"jsonrpc":"2.0","method":"tools/call","id":id,
                "params":{"name":"formo_model","arguments":req}})
            } else {
                req
            };
            let mut line = serde_json::to_vec(&value).unwrap();
            line.resize(formo_api::MAX_REQUEST_BYTES, b' ');
            line
        };
        let extract = |mut value: Value| {
            if mcp {
                value["result"]["structuredContent"].take()
            } else {
                value
            }
        };
        client.send(&frame(1, query.clone()));
        let before = extract(client.read());
        assert_eq!(before["ok"], true);
        let mut invalid = frame(
            2,
            json!({"version":1,"action":"apply","base":before["revision"],
            "steps":[{"op":"box","size":[1,2,3]}]}),
        );
        invalid.extend_from_slice(b"\r\rtrailing");
        client.send(&invalid);
        let error = client.read();
        if mcp {
            assert_eq!(error["error"]["code"], -32700);
        } else {
            assert_eq!(error["error"]["code"], "limit");
        }
        client.send(&frame(3, query.clone()));
        assert_eq!(extract(client.read()), before);
    }
}

#[test]
fn stdio_and_mcp_are_scoped_and_transactional() {
    let _serial = CLIENT.lock().unwrap();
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
        let missing = ro.rpc("tools/call", json!({"name":"formo_model"}));
        assert_eq!(missing["result"]["isError"], true);
        assert_eq!(missing["result"], ro.model_call(Value::Null));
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
    let render = cli.model_call(json!({"version":1,"action":"query","steps":[
        {"op":"render","target":{"id":id},"size":128}
    ]}));
    let blocks = render["content"].as_array().unwrap();
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0]["type"], "text");
    assert_eq!(blocks[0]["text"], render["structuredContent"].to_string());
    assert_eq!(render["structuredContent"]["results"][0]["id"], *id);
    assert_eq!(render["structuredContent"]["results"][0]["png_base64"], "");
    assert_eq!(blocks[1]["type"], "image");
    assert_eq!(blocks[1]["mimeType"], "image/png");
    assert!(blocks[1]["data"].as_str().unwrap().starts_with("iVBOR"));
    assert_eq!(cli.model(apply)["error"]["code"], "conflict");
    let before = cli.model(q.clone());
    let undo = cli.model(json!({"version":1,"action":"undo","base":before["revision"]}));
    assert_eq!(undo["events"][0]["changes"]["removed"][0], *id);
    let empty = cli.model(q.clone());
    assert_eq!(empty["results"], initial["results"]);
    // The input reader can cancel a queued edit while the owner is still
    // serving discovery. A subsequent request is an ordered barrier. No
    // cancellation response, change notice, or undo slot should appear.
    let resource = json!({"uri": "formo://model/revision"});
    assert_eq!(
        cli.rpc("resources/subscribe", resource.clone())["result"],
        json!({})
    );
    let burst = json!({"version":1,"unit":"mm","action":"apply","base":empty["revision"],
        "steps":[{"op":"box","size":[100,100,200],"as":"post"},
                 {"op":"make_component","target":{"ref":"post"}},
                 {"op":"place_instances","target":{"ref":"post"},
                  "grid":{"origin":[300,0,0],"counts":[8191,1,1],"spacing":[300,0,0]}}]});
    let frames = [
        json!({"jsonrpc":"2.0","method":"tools/list","id":"directory"}),
        json!({"jsonrpc":"2.0","method":"tools/call","id":"grid",
               "params":{"name":"formo_model","arguments":burst}}),
        json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":"grid"}}),
        json!({"jsonrpc":"2.0","method":"ping","id":"barrier"}),
    ];
    cli.send(frames.map(|m| m.to_string()).join("\n").as_bytes());
    assert_eq!(cli.read()["id"], "directory");
    assert_eq!(cli.read()["id"], "barrier");
    assert_eq!(cli.model(q.clone()), empty);
    assert_eq!(
        cli.rpc("resources/unsubscribe", resource)["result"],
        json!({})
    );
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

#[test]
fn building_dimensions_match_over_stdio_and_mcp_and_follow_the_selected_post() {
    let _serial = CLIENT.lock().unwrap();
    let recipe: Value = serde_json::from_str(include_str!(
        "../../../examples/model/standalone-building.json"
    ))
    .unwrap();
    let query = json!({"version":1,"action":"query","steps":[{"op":"list_dimensions","limit":8}]});
    {
        let mut readonly = Client::new(&["mcp"]);
        let initial = readonly.model(query.clone());
        let mut request = recipe.clone();
        request["base"] = initial["revision"].clone();
        assert_eq!(readonly.model(request)["error"]["code"], "permission");
        assert_eq!(readonly.model(query.clone()), initial);
    }
    let mut baseline = None;
    for mcp in [false, true] {
        let mut client = Client::new(if mcp {
            &["mcp", "--allow-modeling"]
        } else {
            &["stdio"]
        });
        let mut call = |body: Value| {
            if mcp {
                client.model(body)
            } else {
                client.send(&serde_json::to_vec(&body).unwrap());
                client.read()
            }
        };
        let blank = call(query.clone());
        let mut request = recipe.clone();
        request["base"] = blank["revision"].clone();
        let made = call(request);
        assert_eq!(made["ok"], true, "{}", made["error"]);
        let ids = made["events"][0]["changes"]["created"].as_array().unwrap();
        assert_eq!(ids.len(), 8);
        let table = call(query.clone());
        let rows = table["results"][0]["items"].as_array().unwrap();
        assert_eq!(rows.len(), 3);
        for (row, index) in rows.iter().zip([0, 0, 6]) {
            assert_eq!(row["paths"], json!([[ids[index]], [ids[index]]]));
        }
        let observed: Vec<_> = rows
            .iter()
            .map(|r| json!([r["anchors_m"], r["offset_m"], r["length_m"], r["layer"]]))
            .collect();
        if let Some(compare) = &baseline {
            assert_eq!(compare, &observed);
        } else {
            baseline = Some(observed);
        }
        let target = json!({"id":ids[6]});
        let mut edit = json!({"version":1,"unit":"mm","action":"apply","base":made["revision"],"steps":[
            {"op":"make_unique","target":target},
            {"op":"set_component_height","target":target,"expected":1,"height":-1}
        ]});
        assert_eq!(call(edit.clone())["ok"], false);
        assert_eq!(call(query.clone()), table);
        edit["steps"][1]["height"] = json!(3600);
        let changed = call(edit.clone());
        assert_eq!(changed["ok"], true);
        assert_eq!(call(edit)["error"]["code"], "conflict");
        let taller = call(query.clone());
        let dim = &taller["results"][0]["items"][2];
        assert!((dim["length_m"].as_f64().unwrap() - 3.6).abs() < 1e-6);
        assert_eq!(dim["paths"], json!([[ids[6]], [ids[6]]]));
        let undo = call(json!({"version":1,"action":"undo","base":changed["revision"]}));
        assert_eq!(call(query.clone())["results"], table["results"]);
        let redo = call(json!({"version":1,"action":"redo","base":undo["revision"]}));
        assert_eq!(redo["ok"], true);
        assert_eq!(call(query.clone())["results"], taller["results"]);
        let columns = json!({"version":1,"action":"query","steps":[{"op":"list","limit":16},{"op":"list_dimensions","limit":8}]});
        let previous = call(columns.clone());
        assert_eq!(previous["ok"], true, "{previous}");
        let mut copy = json!({"version":1,"unit":"mm","action":"apply","base":redo["revision"],"steps":[
            {"op":"duplicate","target":target,"as":"fourth","name":"柱 4"},
            {"op":"edit_objects","targets":[{"ref":"fourth"}],"edit":{"op":"translate","delta":[0,1500,0]}},
            {"op":"edit_objects","targets":[{"ref":"fourth"}],"edit":{"op":"rotate","axis":"z","degrees":45}}
        ]});
        let mut oblique = copy.clone();
        oblique["action"] = json!("preview");
        oblique["steps"]
            .as_array_mut()
            .unwrap()
            .push(json!({"op":"get","target":{"ref":"fourth"}}));
        let dry = call(oblique);
        assert_eq!(dry["ok"], true, "{dry}");
        assert_eq!(dry["events"], json!([]));
        let frame = &dry["results"][3]["object"]["frame"];
        assert!((frame[0][0].as_f64().unwrap() - 0.5_f64.sqrt()).abs() < 1e-14);
        assert_eq!(call(columns.clone()), previous);
        copy["steps"][2]["edit"]["degrees"] = json!(2_147_483_648_i64);
        let bad = call(copy.clone());
        assert_eq!(bad["error"]["code"], "rotation", "{bad}");
        assert_eq!(call(columns.clone()), previous);
        copy["steps"][2]["edit"]["degrees"] = json!(90);
        let placed = call(copy);
        assert_eq!(placed["ok"], true, "{placed}");
        assert_eq!(placed["events"].as_array().unwrap().len(), 1);
        let updated = call(columns.clone());
        assert_eq!(updated["ok"], true, "{updated}");
        assert_eq!(updated["results"][1], previous["results"][1]);
        let root = &updated["results"][0]["items"][8];
        assert_eq!(
            root["id"], placed["events"][0]["changes"]["created"][0],
            "{}",
            updated["results"][0]
        );
        assert_eq!(root["prototype_id"], ids[6]);
        assert_eq!(root["layer"], "结构");
        assert_eq!(root["material"], "混凝土");
        assert_eq!(root["rotation_z"], 90);
        assert!((root["translation"][1].as_f64().unwrap() - 4.35).abs() < 1e-6);
        let undo = call(json!({"version":1,"action":"undo","base":placed["revision"]}));
        assert_eq!(call(columns.clone())["results"], previous["results"]);
        let redo = call(json!({"version":1,"action":"redo","base":undo["revision"]}));
        assert_eq!(redo["ok"], true);
        assert_eq!(call(columns)["results"], updated["results"]);
    }
}
