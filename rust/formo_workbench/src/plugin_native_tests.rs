// SPDX-License-Identifier: GPL-3.0-or-later
//! Exercise the same worker routes used by the desktop, without a service.
use super::{Endpoint, live_tests::caller};
use crate::native::{Job, Projects};
use serde_json::{Value, json};

fn native(projects: &Projects, job: Job) -> (String, Endpoint) {
    let snapshot = projects.run(job).unwrap();
    assert_eq!(snapshot.document_id.as_ref(), Some(&snapshot.session));
    (
        snapshot.revision.unwrap(),
        Endpoint::Native {
            projects: projects.clone(),
            session: snapshot.session,
        },
    )
}

fn one_box() -> Value {
    json!({"version":1,"action":"apply","steps":[{"op":"box","size":[2,3,4]}]})
}

#[test]
fn commands_share_the_displayed_history_and_cannot_retarget_a_reopened_file() {
    let projects = Projects::default();
    let (base, endpoint) = native(&projects, Job::New);
    let call = caller(endpoint.clone());
    let blank = projects.save(endpoint.key(), &base, None).unwrap();
    let mut fake = one_box();
    fake["source"] = json!({"entry":"mcp","plugin_command":"example.forged"});
    assert_eq!(call(fake, &base)["error"]["code"], "invalid_request");
    let mut fail = one_box();
    fail["steps"]
        .as_array_mut()
        .unwrap()
        .push(json!({"op":"get","target":{"id":"gone"}}));
    let result = call(fail, &base);
    assert_eq!(result["ok"], false);
    assert_eq!(result["revision"], base);
    assert_eq!(result["events"], json!([]));
    assert_eq!(projects.save(endpoint.key(), &base, None).unwrap(), blank);
    let made = call(one_box(), &base);
    let rev = made["revision"].as_str().unwrap();
    assert_eq!(made["events"][0]["source"], json!({"entry":"workbench"}));
    let id = &made["events"][0]["changes"]["created"][0];
    assert_eq!(call(one_box(), &base)["error"]["code"], "conflict");
    let refresh = || projects.run(Job::Refresh(endpoint.key().into())).unwrap();
    let snapshot = refresh();
    assert!(snapshot.can_undo && !snapshot.can_redo);
    assert_eq!(snapshot.objects.unwrap()[0].id, id.as_str().unwrap());
    let bytes = projects.save(endpoint.key(), rev, None).unwrap();
    let back = projects
        .run(Job::Command {
            session: endpoint.key().into(),
            request: serde_json::from_value(json!({"action":"undo","version":1,"base":rev}))
                .unwrap(),
        })
        .unwrap();
    assert!(!back.can_undo && back.can_redo && back.objects.unwrap().is_empty());
    let again = call(
        json!({"version":1,"action":"redo"}),
        back.revision.as_deref().unwrap(),
    );
    assert_eq!(again["events"][0]["replay_of"], rev);
    let last = again["revision"].as_str().unwrap();
    assert_eq!(projects.save(endpoint.key(), last, None).unwrap(), bytes);
    projects.close(endpoint.key());
    let (new, current) = native(
        &projects,
        Job::Open {
            name: "reopen.fm".into(),
            bytes: bytes.clone(),
        },
    );
    assert_ne!(current.key(), endpoint.key());
    for base in [last, new.as_str()] {
        assert_eq!(call(one_box(), base)["error"]["code"], "closed");
    }
    assert_eq!(projects.save(current.key(), &new, None).unwrap(), bytes);
    let reopened = projects.run(Job::Refresh(current.key().into())).unwrap();
    assert!(!reopened.can_undo && !reopened.can_redo);
    assert_eq!(reopened.objects.unwrap()[0].id, id.as_str().unwrap());
}

#[test]
#[ignore = "requires formo_solids.wasm"]
fn native_resize_opening() {
    let projects = Projects::default();
    let (blank, endpoint) = native(&projects, Job::New);
    let call = caller(endpoint.clone());
    let mut recipe: Value =
        serde_json::from_str(include_str!("../../../examples/model/free-window.json")).unwrap();
    let steps = recipe["steps"].as_array_mut().unwrap();
    let mut direct = steps[4].clone();
    steps.truncate(4);
    steps.push(json!({"op":"read_meshes","targets":[{"ref":"block"}]}));
    let seed = call(recipe, &blank);
    let base = seed["revision"].as_str().unwrap();
    let handle = &seed["results"][4]["instances"][0]["handle"];
    let uid = handle["path"][0].as_str().unwrap();
    let before = projects.save(endpoint.key(), base, None).unwrap();
    let mut resize = json!({"plugin":"formo.solid.resize_opening","action":"preview",
        "arguments":{"handle":handle,"point_mm":[2600,0,1650],"distance_mm":300}});
    let preview = call(resize.clone(), base);
    assert_eq!(preview["ok"], true, "{:?}", preview["error"]);
    assert_eq!(preview["events"], json!([]));
    assert_eq!(preview["plugin"]["data"]["hit"]["edge"], 13);
    assert_eq!(projects.save(endpoint.key(), base, None).unwrap(), before);
    resize["action"] = json!("apply");
    resize["base"] = json!(base);
    let made = call(resize.clone(), base);
    let next = made["revision"].as_str().unwrap();
    assert_eq!(made["results"], preview["results"]);
    assert_eq!(made["events"].as_array().unwrap().len(), 1);
    assert_eq!(made["events"][0]["changes"]["updated"], json!([uid]));
    let after = projects.save(endpoint.key(), next, None).unwrap();
    assert_ne!(before, after);
    resize["base"] = json!(next);
    // A stale handle takes precedence, whether or not the old pick
    // still happens to lie on an edge after the edit.
    for x in [2900, 2600] {
        resize["arguments"]["point_mm"][0] = json!(x);
        let stale = call(resize.clone(), next);
        assert_eq!(stale["error"]["code"], "conflict");
        assert_eq!(stale["events"], json!([]));
    }
    let fresh = call(
        json!({"version":1,"action":"query","steps":[
            {"op":"read_meshes","targets":[{"id":uid}]}
        ]}),
        next,
    );
    assert_eq!(fresh["ok"], true);
    resize["arguments"]["handle"] = fresh["results"][0]["instances"][0]["handle"].clone();
    let missed = call(resize, next);
    assert_eq!(missed["error"]["code"], "snap");
    assert_eq!(missed["events"], json!([]));
    assert_eq!(projects.save(endpoint.key(), next, None).unwrap(), after);
    let undo = call(json!({"version":1,"action":"undo"}), next);
    let back = undo["revision"].as_str().unwrap();
    assert_eq!(projects.save(endpoint.key(), back, None).unwrap(), before);
    let redo = call(json!({"version":1,"action":"redo"}), back);
    assert_eq!(
        projects
            .save(endpoint.key(), redo["revision"].as_str().unwrap(), None)
            .unwrap(),
        after
    );
    projects.close(endpoint.key());

    // The public plugin and a native command on the same FM must produce
    // exactly the same saved topology and references.
    let (base, endpoint) = native(
        &projects,
        Job::Open {
            name: "洞边.fm".into(),
            bytes: before,
        },
    );
    direct["target"] = json!({"id":uid});
    direct["expected"] = handle.clone();
    let expected = caller(endpoint.clone())(
        json!({"version":1,"action":"apply","unit":"mm","steps":[direct]}),
        &base,
    );
    assert_eq!(expected["ok"], true, "{:?}", expected["error"]);
    assert_eq!(expected["results"], made["results"]);
    assert_eq!(
        projects
            .save(endpoint.key(), expected["revision"].as_str().unwrap(), None)
            .unwrap(),
        after
    );
    projects.close(endpoint.key());
}

#[test]
#[ignore = "requires formo_solids.wasm"]
fn native_move_partition() {
    let projects = Projects::default();
    let (blank, endpoint) = native(&projects, Job::New);
    let call = caller(endpoint.clone());
    let mut build: Value =
        serde_json::from_str(include_str!("../../../examples/model/inclined-grid.json")).unwrap();
    build["steps"]
        .as_array_mut()
        .unwrap()
        .push(json!({"op":"read_meshes","targets":[{"ref":"grid"}]}));
    let seed = call(build, &blank);
    let base = seed["revision"].as_str().unwrap();
    let h = &seed["results"][1]["instances"][0]["handle"];
    let before = projects.save(endpoint.key(), base, None).unwrap();
    let mut guest = json!({"plugin":"formo.solid.move_partition","action":"preview","arguments":{
        "handle":h,"point_mm":[2500,1500,750],"distance_mm":350}});
    let preview = call(guest.clone(), base);
    assert_eq!(preview["ok"], true, "{:?}", preview["error"]);
    assert_eq!(preview["events"], json!([]));
    let edge = &preview["plugin"]["data"]["hit"]["edge"];
    let direct = json!({"version":1,"action":"preview","unit":"mm","steps":[{
        "op":"edit_topology","target":{"id":h["path"][0]},"expected":h,
        "edit":{"kind":"move_partition_edge","edge":edge,"distance":350}}]});
    assert_eq!(call(direct, base)["results"], preview["results"]);
    assert_eq!(projects.save(endpoint.key(), base, None).unwrap(), before);
    guest["action"] = json!("apply");
    guest["base"] = json!(base);
    let made = call(guest.clone(), base);
    assert_eq!(made["results"], preview["results"]);
    assert_eq!(made["events"].as_array().unwrap().len(), 1);
    let next = made["revision"].as_str().unwrap();
    guest["base"] = json!(next);
    assert_eq!(call(guest, next)["error"]["code"], "conflict");
    let moved = projects.save(endpoint.key(), next, None).unwrap();
    assert_ne!(before, moved);
    let undo = call(json!({"version":1,"action":"undo"}), next);
    let back = undo["revision"].as_str().unwrap();
    assert_eq!(projects.save(endpoint.key(), back, None).unwrap(), before);
    let redo = call(json!({"version":1,"action":"redo"}), back);
    assert_eq!(
        projects
            .save(endpoint.key(), redo["revision"].as_str().unwrap(), None)
            .unwrap(),
        moved
    );
    projects.close(endpoint.key());
}

#[test]
#[ignore = "requires formo_solids.wasm"]
fn native_align_scopes() {
    for scope in [
        "group",
        "instance",
        "definition",
        "nested",
        "nested_instance",
    ] {
        eprintln!("checking alignment scope {scope}");
        let projects = Projects::default();
        let (base, endpoint) = native(&projects, Job::New);
        let mut steps = vec![json!({"op":"build_mesh","as":"panel","mesh":{
            "points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0]],
            "faces":[[[0,1,2]],[[0,3,2]]],"soft":[2],"hidden":[0]}})];
        if !matches!(scope, "group" | "nested") {
            steps.extend([
                json!({"op":"make_component","target":{"ref":"panel"}}),
                json!({"op":"define_layer","name":"二层"}),
                json!({"op":"activate_layer","name":"二层"}),
                json!({"op":"place_instances","target":{"ref":"panel"},"origins":[[10000,0,0],[0,20000,0]],"first_as":"peer","last_as":"end"}),
                json!({"op":"define_material","name":"砖红","rgb":[188,73,52]}),
                json!({"op":"paint","target":{"ref":"peer"},"material":"砖红"}),
                json!({"op":"rotate","target":{"ref":"peer"},"axis":"y","degrees":90}),
                json!({"op":"mirror","target":{"ref":"end"},"axis":"x"}),
                json!({"op":"rename","target":{"ref":"end"},"name":"镜像"}),
            ]);
        }
        let make = caller(endpoint.clone())(
            json!({"version":1,"action":"apply","unit":"mm","steps":steps}),
            &base,
        );
        assert_eq!(make["ok"], true, "{scope}: {:?}", make["error"]);
        let bytes = projects
            .save(endpoint.key(), make["revision"].as_str().unwrap(), None)
            .unwrap();
        projects.close(endpoint.key());
        // Wrap the same leaves in an empty parent in a workbench file.
        // A rewritten JSON object is not a byte-exact native snapshot.
        let bytes = if scope.starts_with("nested") {
            let mut file: Value = serde_json::from_slice(&bytes).unwrap();
            file["app_version"] = json!("0.6.3.2");
            file["layout"] = json!("plain-json");
            let scene = &mut file["scene"];
            scene["dimension_style"] = json!({"decimals":2,"units":"m","font_size":9,
                "color":[45,55,75],"norma":"iso","base_step_mm":8.0,"ends":"tick","show_unit":true});
            scene["units"] = json!({"length":"mm","precision":1,"decimal":"."});
            let mut children = scene["groups"].take();
            for child in children.as_array_mut().unwrap() {
                assert_eq!(child["proto"], 0);
                child["proto"] = json!(1);
            }
            let definitions = scene["protos"].as_array_mut().unwrap();
            definitions.insert(0, json!({"edges":[],"faces":[]}));
            scene["groups"] = json!([{"uid":"0123456789abcdef","name":"Patch","component":false,"proto":0,
                "xform":[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1],"children":children}]);
            serde_json::to_vec(&file).unwrap()
        } else {
            bytes
        };
        let (revision, endpoint) = native(
            &projects,
            Job::Open {
                name: format!("{scope}.fm"),
                bytes,
            },
        );
        super::live_tests::check_alignment(revision, caller(endpoint.clone()), scope.to_owned());
        let current = projects
            .run(Job::Refresh(endpoint.key().to_string()))
            .unwrap();
        let bytes = projects
            .save(endpoint.key(), current.revision.as_deref().unwrap(), None)
            .unwrap();
        projects.close(endpoint.key());
        let (base, again) = native(
            &projects,
            Job::Open {
                name: "again.fm".into(),
                bytes: bytes.clone(),
            },
        );
        assert_eq!(
            projects.save(again.key(), &base, None).unwrap(),
            bytes,
            "{scope}"
        );
    }
}

#[test]
#[ignore = "requires formo_solids.wasm"]
fn native_repair_checks_each_target_and_rolls_back_the_whole_batch() {
    for locked in [true, false] {
        let projects = Projects::default();
        let (blank, endpoint) = native(&projects, Job::New);
        let call = caller(endpoint.clone());
        // Both graphs are cycles. Only the kernel can reject the crossing
        // after staging the first repair, or enforce the second layer's lock.
        let second = if locked {
            json!([[2,0,0],[3,0,0],[3,1,0],[2,1,0],[2,0,0]])
        } else {
            json!([[2,0,0],[3,1,0],[3,0,0],[2,1,0],[2,0,0]])
        };
        let seed = call(
            json!({"version":1,"action":"apply","unit":"m","steps":[
                {"op":"linework","points":[[0,0,0],[1,0,0],[1,1,0],[0,1,0],[0,0,0]]},
                {"op":"define_layer","name":"Survey"},
                {"op":"activate_layer","name":"Survey"},
                {"op":"linework","points":second},
                {"op":"activate_layer","name":"Layer 0"},
                {"op":"set_layer_state","name":"Survey","locked":locked}
            ]}),
            &blank,
        );
        assert_eq!(seed["ok"], true, "{seed}");
        let base = seed["revision"].as_str().unwrap();
        let ids = seed["events"][0]["changes"]["created"].as_array().unwrap();
        assert_eq!(ids.len(), 2);
        let before = projects.save(endpoint.key(), base, None).unwrap();
        for start in [1, 0] {
            let result = call(
                json!({"plugin":"formo.solid.fill","action":"apply","base":base,
                       "arguments":{"ids":&ids[start..]}}),
                base,
            );
            let code = if locked { "locked" } else { "polygon" };
            assert_eq!(result["error"]["code"], code, "{result}");
            assert_eq!(result["error"]["step"], 1 - start);
            assert_eq!(result["revision"], base);
            assert_eq!(result["events"], json!([]));
            assert_eq!(projects.save(endpoint.key(), base, None).unwrap(), before);
        }
        let undo = call(json!({"version":1,"action":"undo"}), base);
        let empty = projects.run(Job::Refresh(endpoint.key().into())).unwrap();
        assert!(empty.objects.unwrap().is_empty() && !empty.can_undo && empty.can_redo);
        let redo = call(json!({"version":1,"action":"redo"}), undo["revision"].as_str().unwrap());
        assert_eq!(projects.save(endpoint.key(), redo["revision"].as_str().unwrap(), None).unwrap(), before);
    }
}

#[test]
#[ignore = "requires formo_solids.wasm and formo_inspector.wasm"]
fn native_guest_authority_and_interleaved_edit() {
    use formo_api::Action;
    let projects = Projects::default();
    let (blank, endpoint) = native(&projects, Job::New);
    let call = caller(endpoint.clone());
    let wire = call(
        json!({"version":1,"action":"apply","unit":"mm","steps":[
            {"op":"linework","points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0],[0,0,0]]}
        ]}),
        &blank,
    );
    let base = wire["revision"].as_str().unwrap();
    let id = &wire["events"][0]["changes"]["created"][0];
    let name = "formo.solid.fill";
    let fill = json!({"plugin":name,"action":"apply","base":base,"arguments":{"ids":[id]}});
    let inspect = json!({"plugin":"formo.solid.inspect","action":"query","arguments":{"targets":[{"id":id}]}});
    let before = call(inspect.clone(), base);
    assert_eq!(
        before["plugin"]["data"]["definitions"][0]["loose"],
        json!([0, 1, 2, 3])
    );
    let reg = super::settings().unwrap();
    let submit = |name: &str, input: Value| {
        let mut req: formo_api::Request = serde_json::from_value(input).unwrap();
        req.base = Some(base.into());
        endpoint
            .guest(reg, name, &[], req, &Default::default())
            .unwrap()
            .error
            .unwrap()
            .code
    };
    // Test the native grant independently of the earlier guest schema check.
    assert_eq!(submit("formo.inspect.solids", one_box()), "permission");
    assert_eq!(
        submit(name, json!({"version":1,"action":"undo"})),
        "invalid_source"
    );
    assert_eq!(
        submit(
            name,
            json!({"version":1,"action":"apply","steps":[
        {"op":"define_layer","name":"private"}]})
        ),
        "permission"
    );
    let super::Plan::Extension(cmd) = reg.plan(fill.clone()).unwrap() else {
        panic!()
    };
    let mut current = String::new();
    let mut calls = Vec::new();
    let reply = cmd
        .run_checked(None, &|| reg.check_access(Action::Apply), |req| {
            calls.push(req.action);
            let result = endpoint.guest(reg, name, &[], req, &Default::default())?;
            if calls.len() == 1 {
                // A real independent commit between Read and Resume. The guest
                // keeps the old revision instead of adopting this newer head.
                let concurrent = call(one_box(), base);
                current = concurrent["revision"].as_str().unwrap().to_string();
            }
            Ok(result)
        })
        .unwrap();
    assert_eq!(calls, [Action::Query, Action::Apply]);
    assert_eq!(reply.error.unwrap().code, "conflict");
    assert!(reply.events.is_empty());
    assert_eq!(
        call(inspect.clone(), &current)["plugin"]["data"],
        before["plugin"]["data"]
    );
    let mut retry = fill;
    retry["base"] = json!(current);
    let made = call(retry, &current);
    let next = made["revision"].as_str().unwrap();
    let events = &made["events"];
    assert_eq!(events.as_array().unwrap().len(), 1);
    assert_eq!(
        events[0]["source"],
        json!({"entry":"workbench","plugin_command":name})
    );
    assert_eq!(events[0]["changes"]["updated"], json!([id]));
    let page = call(
        json!({"version":1,"action":"query","steps":[
            {"op":"changes_since","since":blank,"filter":{"plugin_commands":[name]}}
        ]}),
        next,
    );
    assert_eq!(page["ok"], true, "{:?}", page["error"]);
    assert_eq!(page["results"][0]["items"], *events);
    let bytes = projects.save(endpoint.key(), next, None).unwrap();
    let back = call(json!({"version":1,"action":"undo"}), next);
    assert_eq!(back["events"][0]["source"], json!({"entry":"workbench"}));
    assert_eq!(back["events"][0]["replay_of"], next);
    let rev = back["revision"].as_str().unwrap();
    assert_eq!(
        call(inspect.clone(), rev)["plugin"]["data"],
        before["plugin"]["data"]
    );
    let again = call(json!({"version":1,"action":"redo"}), rev);
    assert_eq!(
        projects
            .save(endpoint.key(), again["revision"].as_str().unwrap(), None)
            .unwrap(),
        bytes
    );
    projects.close(endpoint.key());
    let (base, active) = native(
        &projects,
        Job::Open {
            name: "filled.fm".into(),
            bytes,
        },
    );
    assert_eq!(
        caller(active)(inspect, &base)["plugin"]["data"]["definitions"][0]["boundary"],
        json!([0, 1, 2, 3])
    );
}

#[test]
#[ignore = "requires formo_wall.wasm and an isolated grant"]
fn native_queued_confirmation() {
    use formo_core::model::RequestControl;
    use std::{
        sync::{Arc, mpsc},
        time::Duration,
    };
    let projects = Projects::default();
    let (base, endpoint) = native(&projects, Job::New);
    let before = projects.save(endpoint.key(), &base, None).unwrap();
    let name = "formo.example.wall";
    let reg = super::settings().unwrap();
    let super::Plan::Model(request) = reg
        .plan(json!({
            "plugin":name,"action":"apply","base":base,
            "arguments":{"length_mm":4000,"height_mm":3000,"thickness_mm":200}
        }))
        .unwrap()
    else {
        panic!("expected wall recipe")
    };
    for expected in ["cancelled", "permission"] {
        let (tx, rx) = mpsc::channel();
        let control = Arc::new(RequestControl::default());
        projects.while_busy(|| {
            super::confirm(
                endpoint.clone(),
                name.into(),
                vec![],
                request.clone(),
                control.clone(),
                move |result| tx.send(result).unwrap(),
            );
            assert!(matches!(
                rx.recv_timeout(Duration::from_millis(50)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ));
            // While a save holds the document, neither a grant nor the
            // right to publish can be reserved by a queued confirmation.
            if expected == "cancelled" {
                assert!(control.cancel());
            } else {
                *reg.writable.try_write().expect("grant held while queued") = false;
            }
        });
        let result = rx.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
        let super::Response::Model(reply) = result else {
            panic!("missing wall reply")
        };
        assert_eq!(reply.error.unwrap().code, expected);
        assert!(reply.events.is_empty());
        assert_eq!(projects.save(endpoint.key(), &base, None).unwrap(), before);
        let snap = projects.run(Job::Refresh(endpoint.key().into())).unwrap();
        assert!(!snap.can_undo && !snap.can_redo && snap.objects.unwrap().is_empty());
    }
}

#[test]
#[ignore = "requires formo_wall.wasm and a disposable local transport"]
fn service_receipt_lost_after_commit() {
    use formo_core::model::{Access, Document};
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        sync::mpsc,
        time::{Duration, Instant},
    };
    for confirmation in [false, true] {
        // This test server owns an actual model, publishes exactly once,
        // then either disconnects or sends an incomplete JSON response.
        let mut doc = Document::default();
        let before = doc.status();
        let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        server.set_nonblocking(true).unwrap();
        let endpoint = Endpoint::Service(format!("http://{}/model", server.local_addr().unwrap()));
        let name = "formo.example.wall";
        let key = "19375c8c3d69417c9fd1bbeacaab5575";
        let input = json!({"plugin":name,"base":before.revision,"operation_id":key,"action":"apply",
            "arguments":{"length_mm":4000,"height_mm":3000,"thickness_mm":200}});
        let (tx, rx) = mpsc::channel();
        let finish = move |result| tx.send(result).unwrap();
        if confirmation {
            let super::Plan::Model(request) = super::settings().unwrap().plan(input).unwrap()
            else {
                panic!()
            };
            super::confirm(
                endpoint,
                name.into(),
                vec![],
                request,
                Default::default(),
                finish,
            );
        } else {
            super::dispatch(endpoint, input, finish);
        }
        let start = Instant::now();
        let mut stream = loop {
            match server.accept() {
                Ok((stream, _)) => break stream,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        && start.elapsed() < Duration::from_secs(10) =>
                {
                    std::thread::sleep(Duration::from_millis(5))
                }
                Err(e) => panic!("missing desktop write {e}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut reader = BufReader::new(&stream);
        let mut size = None;
        for line in reader.by_ref().lines() {
            let line = line.unwrap();
            if line.is_empty() {
                break;
            }
            if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                size = Some(n.trim().parse::<usize>().unwrap());
            }
        }
        let mut request = vec![0; size.unwrap()];
        reader.read_exact(&mut request).unwrap();
        let made = doc.execute_json(Access::OWNER, &request);
        assert!(made.ok && made.events.len() == 1 && doc.history_state().can_undo);
        if confirmation {
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nConnection: close\r\n\r\n{")
                .unwrap();
        }
        drop(stream);
        // The UI treats transport failure as unknown and resynchronizes.
        // A regular failure response would leave it clean and out of date.
        assert!(rx.recv_timeout(Duration::from_secs(10)).unwrap().is_err());
        assert!(server.accept().is_err(), "must not retry a write");
        let probe = doc.execute_json(
            Access::OWNER,
            &serde_json::to_vec(&json!({
                "version":1,"action":"query","operation_id":key
            }))
            .unwrap(),
        );
        assert_eq!(probe.operation_revision.as_ref(), Some(&made.revision));
        assert_eq!(doc.status().revision, made.revision);
        let undo = doc.execute_json(
            Access::OWNER,
            &serde_json::to_vec(&json!({
                "version":1,"action":"undo","base":made.revision
            }))
            .unwrap(),
        );
        assert!(undo.ok && !doc.history_state().can_undo && doc.history_state().can_redo);
    }
}

/// Each child has its own registry. Revocation or unloading in one
/// scenario must never be undone to allow another test to run.
#[test]
#[ignore = "requires the seven compiled Rust SDK examples"]
fn native_plugin_suite() {
    use std::{env, path::PathBuf, process::Command};
    let exe = env::current_exe().unwrap();
    let examples = env::var_os("FORMO_NATIVE_GUEST_DIR").map(PathBuf::from);
    let wasm = |name: &str| {
        let path = if let Some(dir) = &examples {
            let file = if name == "INFO" {
                "model_info".to_owned()
            } else {
                name.to_ascii_lowercase()
            };
            dir.join(format!("formo_{file}.wasm"))
        } else {
            PathBuf::from(
                env::var_os(format!("FORMO_{name}_WASM")).expect("set FORMO_NATIVE_GUEST_DIR"),
            )
        };
        assert!(path.is_absolute() && path.is_file(), "missing guest {name}");
        path
    };
    let run = |case: &str, guests: &[&str]| {
        let full = format!("app::python_console::{case}");
        let output = Command::new(&exe)
            .args(["--ignored", "--test-threads=1", "--exact", &full])
            .env("FORMO_TEST_NATIVE", "1")
            .env("FORMO_WASM_ALLOW_MODELING", "1")
            .env(
                "FORMO_WASM_PLUGINS",
                env::join_paths(guests.iter().map(|name| wasm(name))).unwrap(),
            )
            .env_remove("FORMO_TEST_LOOPBACK_PORT")
            .env_remove("FORMO_TEST_SESSION")
            .env_remove("FORMO_TEST_REVISION")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed; 0 failed"),
            "{case}: {stdout} {}",
            String::from_utf8_lossy(&output.stderr)
        );
        println!("passed {case}");
    };
    run("plugins::live_tests::live_desktop_extension", &["SOLIDS"]);
    run(
        "plugins::live_tests::live_desktop_wasm_round_trip",
        &["WALL", "INSPECTOR"],
    );
    run("plugins::live_tests::live_desktop_levels", &["LEVELS"]);
    run("plugins::native_tests::native_align_scopes", &["SOLIDS"]);
    run("plugins::native_tests::native_resize_opening", &["SOLIDS"]);
    run("plugins::native_tests::native_move_partition", &["SOLIDS"]);
    run(
        "plugins::native_tests::native_repair_checks_each_target_and_rolls_back_the_whole_batch",
        &["SOLIDS"],
    );
    run(
        "plugins::native_tests::service_receipt_lost_after_commit",
        &["WALL"],
    );
    run(
        "plugins::native_tests::native_queued_confirmation",
        &["WALL"],
    );
    run(
        "plugins::native_tests::native_guest_authority_and_interleaved_edit",
        &["SOLIDS", "INSPECTOR"],
    );
    run("tools::tests::live_desktop_tool", &["WALL_TOOL"]);
    run("tools::tests::live_desktop_grid", &["WALL_TOOL", "SURVEY"]);
    run("events::tests::live_desktop_observer", &["INFO"]);
    run("events::views::tests::live_view_observer", &["INFO"]);
    run(
        "events::lifecycle::tests::live_document_observer",
        &["INFO"],
    );
}
