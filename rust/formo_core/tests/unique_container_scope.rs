// SPDX-License-Identifier: GPL-3.0-or-later
//! A readable nested occurrence is not an ordinary group editing scope.
use formo_api::{Action, ComponentScope, MeshHandle, Outcome, Reply, Request, Step, TopologyEdit};
use formo_core::model::{Access, CopiedSelection, Document};
use serde_json::{json, Value};

const ROOTS: [&str; 2] = [
    "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
    "cccccccccccccccccccccccccccccccc",
];
const LEAVES: [&str; 2] = [
    "dddddddddddddddddddddddddddddddd",
    "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee",
];

// Keep the Qt v1 root UIDs (including the saved Plan mask), poses and rectangle.
// Both empty root definitions use proto 0. Their direct leaves share proto 1.
fn legacy_pair() -> Document {
    let mut file: Value = serde_json::from_slice(include_bytes!("fixtures/qt-scenes.fm")).unwrap();
    let scene = &mut file["scene"];
    scene["protos"]
        .as_array_mut()
        .unwrap()
        .insert(0, json!({"edges":[],"faces":[]}));
    for (i, root) in scene["groups"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        assert_eq!(root["uid"], ROOTS[i]);
        root["layer"] = json!("Roof");
        root["children"] = json!([{
            "uid":LEAVES[i], "name":"Panel", "component":true, "proto":1,
            "xform":[1,0,0,0,0,1,0,0,0,0,1,0,0.,0.,2.,1]
        }]);
    }
    let doc = Document::from_fm(&serde_json::to_vec(&file).unwrap()).unwrap();
    let bytes = doc.export_fm();
    let saved: Value = serde_json::from_slice(&bytes).unwrap();
    for i in 0..2 {
        let root = &saved["scene"]["groups"][i];
        assert_eq!(root["uid"], ROOTS[i]);
        assert_eq!(root["component"], true);
        assert_eq!(root["proto"], 0);
        assert_eq!(root["layer"], "Roof");
        let child = &root["children"][0];
        assert_eq!(child["uid"], LEAVES[i]);
        assert_eq!(child["component"], true);
        assert_eq!(child["proto"], 1);
    }
    assert_eq!(saved["scene"]["protos"], file["scene"]["protos"]);
    let reopened = Document::from_fm(&bytes).unwrap();
    assert_eq!(reopened.export_fm(), bytes);
    reopened
}

fn run(doc: &mut Document, action: &str, steps: Value) -> Reply {
    let body = json!({"version":1,"action":action,"base":doc.status().revision,"steps":steps});
    let reply = doc.execute_json(Access::OWNER, &serde_json::to_vec(&body).unwrap());
    assert!(reply.ok, "{reply:?}");
    reply
}

fn handles(doc: &mut Document) -> [MeshHandle; 2] {
    let targets = [0usize, 1].map(|i| json!({"root_id":ROOTS[i],"path":[LEAVES[i]]}));
    let reply = run(
        doc,
        "query",
        json!([{"op":"read_meshes","targets":targets}]),
    );
    let [Outcome::Meshes {
        instances,
        definitions,
        ..
    }] = reply.results.as_slice()
    else {
        panic!("{reply:?}");
    };
    assert_eq!(definitions.len(), 1);
    assert_eq!(instances.len(), 2);
    [0usize, 1].map(|i| {
        let row = &instances[i];
        assert_eq!(row.handle.path, [ROOTS[i], LEAVES[i]]);
        assert_eq!(row.definition, 0);
        assert_eq!(row.object.translation, Some([6. * i as f64, 0., 2.]));
        row.handle.clone()
    })
}

fn rejected(reply: Reply, code: &str) {
    assert!(
        !reply.ok && reply.results.is_empty() && reply.events.is_empty(),
        "{reply:?}"
    );
    assert_eq!(reply.error.unwrap().code, code);
}

#[test]
fn unique_container_scope_keeps_shared_children_readable_but_not_individually_writable() {
    let mut doc = legacy_pair();
    let prior = handles(&mut doc);
    let original = doc.export_fm();
    for locked in [false, true] {
        if locked {
            run(
                &mut doc,
                "apply",
                json!([{"op":"set_layer_state","name":"Roof","locked":true}]),
            );
        }
        let observed = handles(&mut doc);
        assert_eq!(observed, prior);
        let status = doc.status();
        let before = doc.export_fm();
        for (i, handle) in observed.iter().enumerate() {
            let request = |step| {
                let mut req = Request::new(Action::Apply);
                req.base = Some(status.revision.clone());
                req.steps.push(step);
                req
            };
            let make = request(Step::MakeUniqueMember {
                path: vec![ROOTS[i].into()],
                id: LEAVES[i].into(),
                name: None,
                expected: handle.clone(),
            });
            let pick = CopiedSelection {
                whole: vec![LEAVES[i].into()],
                parts: Default::default(),
            };
            rejected(
                doc.execute_make_unique_member_gesture(make.clone(), pick),
                if locked { "locked" } else { "scope" },
            );
            // The prebound single-step path cannot bypass the ancestor guard.
            rejected(doc.execute_gesture(make), "shared_geometry");
            let split = |scope| {
                request(Step::EditTopology {
                    target: handle.target().unwrap(),
                    expected: Some(handle.clone()),
                    scope,
                    edit: TopologyEdit::SplitEdge {
                        edge: 0,
                        parameter: 0.5,
                    },
                })
            };
            for scope in [None, Some(ComponentScope::Instance)] {
                rejected(doc.execute_gesture(split(scope)), "shared_geometry");
            }
            let family = split(Some(ComponentScope::Definition { expected: 2 }));
            rejected(
                doc.execute_family_gesture(Access::OWNER, &handle.path, family),
                if locked {
                    "locked"
                } else {
                    "definition_conflict"
                },
            );
            assert_eq!(doc.status(), status);
            assert_eq!(doc.export_fm(), before);
            assert_eq!(handles(&mut doc), prior);
        }
        if locked {
            run(&mut doc, "undo", json!([]));
            assert_eq!(doc.export_fm(), original);
            run(&mut doc, "redo", json!([]));
            assert_eq!(doc.export_fm(), before);
            let mut reopened = Document::from_fm(&before).unwrap();
            assert_eq!(handles(&mut reopened), prior);
        }
    }
}

fn top_unique(doc: &mut Document, ids: &[&str]) -> Reply {
    let mut req = Request::new(Action::Apply);
    req.base = Some(doc.status().revision);
    req.steps.extend(ids.iter().map(|&id| Step::MakeUnique {
        target: formo_api::Target::Id { id: id.into() },
    }));
    doc.execute_gesture(req)
}

#[test]
fn unique_container_scope_detaches_the_entire_qt_tree_for_either_root() {
    // Qt Group.make_unique keeps placements and UIDs but gives each descendant
    // a private mesh. FM writes prototype slots in depth-first placement order.
    for id in [ROOTS[1], ROOTS[0]] {
        let mut doc = legacy_pair();
        let shared = handles(&mut doc);
        let before = doc.export_fm();
        let mut expected: Value = serde_json::from_slice(&before).unwrap();
        let scene = &mut expected["scene"];
        let protos = scene["protos"].as_array_mut().unwrap();
        protos.extend_from_within(..);
        scene["groups"][1]["proto"] = json!(2);
        scene["groups"][1]["children"][0]["proto"] = json!(3);

        let check_event = |reply: &Reply| {
            assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
            let changes = &reply.events[0].changes;
            assert!(changes.created.is_empty() && changes.removed.is_empty());
            use formo_api::EventTopic::*;
            assert!(changes.topics.contains(&Definitions));
            assert!(changes.topics.contains(&Placements));
            assert!(!changes
                .topics
                .iter()
                .any(|topic| matches!(topic, Geometry | Topology)));
            assert_eq!(changes.definitions.len(), 2);
            assert!(changes.definitions.iter().all(|d| {
                ROOTS.contains(&d.prototype_id.as_str()) && d.membership && !d.geometry
            }));
            assert_eq!(changes.members.as_ref().unwrap().path, [id]);
        };
        let check_split = |doc: &mut Document| {
            assert_eq!(
                serde_json::from_slice::<Value>(&doc.export_fm()).unwrap(),
                expected
            );
            let targets = [0usize, 1].map(|i| json!({"root_id":ROOTS[i],"path":[LEAVES[i]]}));
            let reply = run(
                doc,
                "query",
                json!([{"op":"read_meshes","targets":targets}]),
            );
            let [Outcome::Meshes {
                instances,
                definitions,
                ..
            }] = reply.results.as_slice()
            else {
                panic!("{reply:?}");
            };
            assert_eq!(definitions.len(), 2);
            assert_eq!(instances.len(), 2);
            assert_ne!(instances[0].definition, instances[1].definition);
            for (i, row) in instances.iter().enumerate() {
                assert_eq!(row.handle.path, shared[i].path);
                assert_eq!(row.object.translation, Some([6. * i as f64, 0., 2.]));
            }
        };
        check_event(&top_unique(&mut doc, &[id]));
        check_split(&mut doc);
        let after = doc.export_fm();
        check_event(&run(&mut doc, "undo", json!([])));
        assert_eq!(doc.export_fm(), before);
        assert_eq!(handles(&mut doc), shared);
        check_event(&run(&mut doc, "redo", json!([])));
        assert_eq!(doc.export_fm(), after);
        check_split(&mut doc);
        check_split(&mut Document::from_fm(&after).unwrap());
    }
}

const THIRD: &str = "ffffffffffffffffffffffffffffffff";

// Two distinct leaf definitions with equal geometry, one per column.
fn three_trees() -> Value {
    let mut file: Value = serde_json::from_slice(&legacy_pair().export_fm()).unwrap();
    let scene = &mut file["scene"];
    scene["layers"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"Glass"}));
    scene["protos"]
        .as_array_mut()
        .unwrap()
        .extend_from_within(1..2);
    let roots = scene["groups"].as_array_mut().unwrap();
    roots.extend_from_within(1..2);
    roots[2]["uid"] = json!(THIRD);
    roots[2]["xform"][12] = json!(12.);
    roots[2]["children"][0]["uid"] = json!("11111111111111111111111111111111");
    for (i, root) in roots.iter_mut().enumerate() {
        let mut second = root["children"][0].clone();
        second["uid"] = json!((i + 2).to_string().repeat(32));
        second["name"] = json!("Glazing");
        second["proto"] = json!(2);
        second["layer"] = json!("Glass");
        second["xform"][14] = json!(3.);
        root["children"].as_array_mut().unwrap().push(second);
    }
    file
}

#[test]
fn unique_container_scope_leaves_both_columns_shared_between_the_remaining_roots() {
    let bytes = serde_json::to_vec(&three_trees()).unwrap();
    // Depth-first FM order: detaching the first root gives the two remaining
    // occurrences new slots; detaching a copy leaves the first slots shared.
    for (id, bases) in [
        (ROOTS[0], [0, 3, 3]),
        (ROOTS[1], [0, 3, 0]),
        (THIRD, [0, 0, 3]),
    ] {
        let mut doc = Document::from_fm(&bytes).unwrap();
        let before = doc.export_fm();
        let mut expected: Value = serde_json::from_slice(&before).unwrap();
        let scene = &mut expected["scene"];
        scene["protos"]
            .as_array_mut()
            .unwrap()
            .extend_from_within(..);
        for (i, base) in bases.into_iter().enumerate() {
            let root = &mut scene["groups"][i];
            root["proto"] = json!(base);
            root["children"][0]["proto"] = json!(base + 1);
            root["children"][1]["proto"] = json!(base + 2);
        }
        let reply = top_unique(&mut doc, &[id]);
        assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
        let after = doc.export_fm();
        assert_eq!(serde_json::from_slice::<Value>(&after).unwrap(), expected);
        let reopened = Document::from_fm(&after).unwrap();
        assert_eq!(reopened.export_fm(), after);
        run(&mut doc, "undo", json!([]));
        assert_eq!(doc.export_fm(), before);
        run(&mut doc, "redo", json!([]));
        assert_eq!(doc.export_fm(), after);
    }
}

#[test]
fn unique_container_scope_can_detach_the_promoted_holder_and_reverse_both_steps() {
    let mut doc = Document::from_fm(&serde_json::to_vec(&three_trees()).unwrap()).unwrap();
    let before = doc.export_fm();
    for (index, id) in ROOTS.iter().enumerate() {
        let choices = doc.unique_container_candidates();
        assert_eq!(choices.len(), 3 - index);
        let reply = top_unique(&mut doc, &[*id]);
        assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
        let rows = doc
            .make_unique_rows_with_annotations(&reply.events[0], &[])
            .unwrap();
        assert_eq!(rows.0.whole, [*id]);
        assert!(!doc.unique_container_candidates().contains(*id));
        assert!(Document::from_fm(&doc.export_fm()).unwrap().export_fm() == doc.export_fm());
    }
    let after = doc.export_fm();
    assert!(doc.unique_container_candidates().is_empty());
    assert!(!top_unique(&mut doc, &[THIRD]).ok);
    assert_eq!(doc.export_fm(), after);
    for _ in 0..2 {
        run(&mut doc, "undo", json!([]));
    }
    assert_eq!(doc.export_fm(), before);
    for _ in 0..2 {
        run(&mut doc, "redo", json!([]));
    }
    assert_eq!(doc.export_fm(), after);
}

#[test]
fn unique_container_scope_limits_the_owner_without_disabling_its_copies() {
    // 33 * (248 + 1) exceeds the edit budget only for the first holder.
    let mut file: Value = serde_json::from_slice(&legacy_pair().export_fm()).unwrap();
    let scene = &mut file["scene"];
    let owner = scene["groups"][0].clone();
    let shape = scene["protos"][1].clone();
    let mut protos = vec![scene["protos"][0].clone()];
    protos.extend(vec![shape; 248]);
    scene["protos"] = Value::Array(protos);
    // Keep the original root UIDs and the Qt saved-view bindings.
    let keys: Vec<String> = ROOTS
        .iter()
        .map(|id| id.to_string())
        .chain((2..33usize).map(|i| format!("{:032x}", i + 1)))
        .collect();
    scene["groups"] = Value::Array(
        keys.iter()
            .enumerate()
            .map(|(i, key)| {
                let mut root = owner.clone();
                root["uid"] = json!(key);
                root["xform"][12] = json!(6 * i);
                root["children"] = Value::Array(
                    (0..248usize)
                        .map(|j| {
                            let mut child = owner["children"][0].clone();
                            child["uid"] = json!(format!("{:032x}", 100 + 248 * i + j));
                            child["proto"] = json!(j + 1);
                            child["xform"][14] = json!(2 + j);
                            child
                        })
                        .collect(),
                );
                root
            })
            .collect(),
    );
    let mut doc = Document::from_fm(&serde_json::to_vec(&file).unwrap()).unwrap();
    let ids = doc.unique_container_candidates();
    assert_eq!(ids.len(), keys.len() - 1);
    assert!(!ids.contains(&keys[0]) && ids.contains(&keys[1]));
    let before = doc.export_fm();
    let reply = top_unique(&mut doc, &[&keys[0]]);
    assert_eq!(reply.error.unwrap().code, "limit");
    assert!(reply.events.is_empty() && reply.results.is_empty());
    assert_eq!(doc.export_fm(), before);
    let reply = top_unique(&mut doc, &[&keys[1]]);
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    run(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), before);
}

#[test]
fn unique_container_scope_accepts_only_a_current_single_desktop_gesture() {
    let mut doc = legacy_pair();
    let before = doc.export_fm();
    let mut req = Request::new(Action::Apply);
    req.base = Some(doc.status().revision);
    req.steps.push(Step::MakeUnique {
        target: formo_api::Target::Id {
            id: ROOTS[1].into(),
        },
    });
    let cli = doc.execute(Access::OWNER, req.clone());
    assert!(!cli.ok && cli.events.is_empty());
    let mut unbound = req.clone();
    unbound.base = None;
    let refused = doc.execute_gesture(unbound);
    assert!(!refused.ok && refused.events.is_empty());
    assert_eq!(doc.export_fm(), before);
    let accepted = doc.execute_gesture(req.clone());
    assert!(accepted.ok && accepted.events.len() == 1);
    run(&mut doc, "undo", json!([]));
    let reply = doc.execute_gesture(req);
    assert!(!reply.ok && reply.events.is_empty());
    assert_eq!(doc.export_fm(), before);
}

#[test]
fn unique_container_scope_checks_unselected_peers_records_and_the_entire_request() {
    let file = three_trees();
    let deny = |doc: &mut Document, ids: &[&str]| {
        let before = (doc.status(), doc.export_fm());
        let reply = top_unique(doc, ids);
        assert!(
            !reply.ok && reply.events.is_empty() && reply.results.is_empty(),
            "{reply:?}"
        );
        assert_eq!((doc.status(), doc.export_fm()), before);
    };
    let open = |data: &Value| Document::from_fm(&serde_json::to_vec(data).unwrap()).unwrap();
    for name in ["Roof", "Glass"] {
        for mut step in [json!({"locked":true}), json!({"visible":false})] {
            let mut doc = open(&file);
            step["op"] = json!("set_layer_state");
            step["name"] = json!(name);
            run(&mut doc, "apply", json!([step]));
            deny(&mut doc, &ROOTS[..1]);
        }
    }
    let third_leaf = &file["scene"]["groups"][2]["children"][1];
    for link in [
        json!({"id":THIRD}),
        json!({"root_id":THIRD,"path":[third_leaf["uid"]]}),
    ] {
        let mut doc = open(&file);
        run(
            &mut doc,
            "apply",
            json!([{"op":"set_document_data","plugin":"fixture","value":{"tag":"Keep"},
            "schema":{"to":{"version":1,"objects":[link]}}}]),
        );
        deny(&mut doc, &ROOTS[1..]);
    }
    for flag in ["locked", "hidden"] {
        for root in [true, false] {
            let mut guarded = file.clone();
            let peer = &mut guarded["scene"]["groups"][2];
            let row = if root { peer } else { &mut peer["children"][1] };
            row[flag] = json!(true);
            deny(&mut open(&guarded), &ROOTS[..1]);
        }
    }
    let mut missing = file.clone();
    missing["scene"]["groups"][2]["children"]
        .as_array_mut()
        .unwrap()
        .truncate(1);
    deny(&mut open(&missing), &ROOTS[1..]);
    deny(&mut open(&file), &ROOTS);
    // A fourth placement of the second column outside the tree family.
    let mut external = third_leaf.clone();
    external["uid"] = json!("55555555555555555555555555555555");
    external["xform"][12] = json!(18.);
    let mut outside = file;
    outside["scene"]["groups"]
        .as_array_mut()
        .unwrap()
        .push(external);
    deny(&mut open(&outside), &ROOTS[..1]);
}

fn explode_shell(doc: &mut Document, id: &str) -> Reply {
    let mut req = Request::new(Action::Apply);
    req.base = Some(doc.status().revision);
    req.steps.push(Step::Ungroup { id: id.into() });
    doc.execute_gesture(req)
}

fn shell_family() -> Document {
    let mut file = three_trees();
    // Plan hides Roof and explicitly masks the first root only. Keeping the
    // same layer on the released leaves preserves their visibility in Plan.
    let plan = &file["scene"]["named_scenes"]["views"][0];
    assert_eq!(plan["hidden_objects"], json!([ROOTS[0]]));
    assert_eq!(plan["hidden_layers"], json!(["Roof"]));
    for root in file["scene"]["groups"].as_array_mut().unwrap() {
        for child in root["children"].as_array_mut().unwrap() {
            child["layer"] = json!("Roof");
        }
    }
    Document::from_fm(&serde_json::to_vec(&file).unwrap()).unwrap()
}

#[test]
fn unique_container_scope_explodes_only_the_private_shell_and_preserves_its_peers() {
    let mut doc = shell_family();
    let before = doc.export_fm();
    let peer = ROOTS[1];
    let detached = top_unique(&mut doc, &[peer]);
    assert!(detached.ok && detached.events.len() == 1, "{detached:?}");
    let private = doc.export_fm();
    let mut expected: Value = serde_json::from_slice(&private).unwrap();
    let scene = &mut expected["scene"];
    // The private empty prototype retires. Its two leaves replace the shell
    // in document order, retaining their definitions, IDs and world poses.
    scene["protos"].as_array_mut().unwrap().remove(3);
    let roots = scene["groups"].as_array_mut().unwrap();
    let mut shell = roots.remove(1);
    assert_eq!(shell["uid"], peer);
    assert_eq!(shell["proto"], 3);
    let children = shell["children"].as_array_mut().unwrap();
    let ids: Vec<_> = children
        .iter()
        .map(|c| c["uid"].as_str().unwrap().to_owned())
        .collect();
    for (i, child) in children.iter_mut().enumerate() {
        child["proto"] = json!(3 + i);
        child["xform"][12] = json!(6.);
    }
    roots.splice(1..1, children.drain(..));

    let reply = explode_shell(&mut doc, peer);
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    let event = &reply.events[0];
    let changes = &event.changes;
    assert_eq!(changes.removed, [peer]);
    assert!(changes.created.is_empty());
    assert!(changes
        .definitions
        .iter()
        .any(|d| d.prototype_id == peer && d.membership));
    let change = changes.reparented.as_ref().unwrap();
    assert_eq!(change.before.as_deref(), Some(peer));
    assert!(change.after.is_none() && change.joined.is_empty());
    assert_eq!(change.moved(&changes.updated), ids);
    let picked = doc.regroup_selection(event, &[]).unwrap();
    assert_eq!(picked.whole, ids);
    assert!(picked.parts.is_empty());
    let after = doc.export_fm();
    assert_eq!(serde_json::from_slice::<Value>(&after).unwrap(), expected);
    let reopened = Document::from_fm(&after).unwrap();
    assert_eq!(reopened.export_fm(), after);
    let peers = reopened.unique_container_candidates();
    assert!(peers.len() == 2 && peers.contains(ROOTS[0]) && peers.contains(THIRD));
    for (action, snapshot) in [
        ("undo", &private),
        ("undo", &before),
        ("redo", &private),
        ("redo", &after),
    ] {
        let reply = run(&mut doc, action, json!([]));
        assert_eq!(reply.events.len(), 1);
        assert_eq!(&doc.export_fm(), snapshot);
    }
}

fn deny_shell(doc: &mut Document, id: &str) {
    let before = (doc.status(), doc.export_fm());
    let reply = explode_shell(doc, id);
    assert!(
        !reply.ok && reply.events.is_empty() && reply.results.is_empty(),
        "{reply:?}"
    );
    assert_eq!((doc.status(), doc.export_fm()), before);
}

#[test]
fn unique_container_scope_explode_guards_sharing_and_saved_visibility() {
    let mut doc = shell_family();
    deny_shell(&mut doc, ROOTS[0]);
    assert!(top_unique(&mut doc, &ROOTS[..1]).ok);
    deny_shell(&mut doc, ROOTS[0]); // Explicit Plan object mask.

    let mut doc = legacy_pair();
    assert!(top_unique(&mut doc, &ROOTS[1..]).ok);
    deny_shell(&mut doc, ROOTS[1]); // A Layer 0 leaf would become visible in Plan.

    // Separate just the parent or just the leaf. The other shared definition
    // must independently block release, even with matched layer visibility.
    for slot in [0, 1] {
        let mut file: Value = serde_json::from_slice(&legacy_pair().export_fm()).unwrap();
        let scene = &mut file["scene"];
        scene["protos"]
            .as_array_mut()
            .unwrap()
            .extend_from_within(slot..=slot);
        for root in scene["groups"].as_array_mut().unwrap() {
            root["children"][0]["layer"] = json!("Roof");
        }
        let peer = &mut scene["groups"][1];
        let node = if slot == 0 {
            peer
        } else {
            &mut peer["children"][0]
        };
        node["proto"] = json!(2);
        let mut doc = Document::from_fm(&serde_json::to_vec(&file).unwrap()).unwrap();
        deny_shell(&mut doc, ROOTS[1]);
    }
}

#[test]
fn unique_container_scope_shared_copy_releases_both_columns_in_either_order() {
    fn membership(reply: &Reply, peer: &str) {
        assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
        let changes = &reply.events[0].changes;
        assert!(changes
            .definitions
            .iter()
            .any(|d| d.prototype_id == ROOTS[0] && d.membership));
        assert!(!changes.definitions.iter().any(|d| d.prototype_id == peer));
    }
    let mut file: Value = serde_json::from_slice(&shell_family().export_fm()).unwrap();
    let scene = &mut file["scene"];
    scene["materials"] = json!([{"name":"Oak","color":[0.25,0.5,0.75]}]);
    scene["groups"][1]["material"] = json!({"mat":"Oak","color":[0.25,0.5,0.75]});
    let bytes = serde_json::to_vec(&file).unwrap();
    for order in [[THIRD, ROOTS[1]], [ROOTS[1], THIRD]] {
        let mut doc = Document::from_fm(&bytes).unwrap();
        let mut snapshots = vec![doc.export_fm()];
        let mut expected: Value = serde_json::from_slice(&snapshots[0]).unwrap();
        let (unique, release) = doc.container_edit_candidates();
        assert!(order
            .iter()
            .all(|&id| unique.contains(id) && release.contains(id)));
        assert!(!release.contains(ROOTS[0]));
        for (i, peer) in order.into_iter().enumerate() {
            let roots = expected["scene"]["groups"].as_array_mut().unwrap();
            let index = roots.iter().position(|r| r["uid"] == peer).unwrap();
            let mut shell = roots.remove(index);
            let material = shell["material"].clone();
            let x = shell["xform"][12].clone();
            let children = shell["children"].as_array_mut().unwrap();
            let ids: Vec<_> = children
                .iter()
                .map(|c| c["uid"].as_str().unwrap().to_owned())
                .collect();
            for child in children.iter_mut() {
                child["xform"][12] = x.clone();
                if !material.is_null() {
                    child["material"] = material.clone();
                }
            }
            roots.splice(index..index, children.drain(..));

            let result = explode_shell(&mut doc, peer);
            membership(&result, peer);
            let event = &result.events[0];
            assert_eq!(event.changes.removed, [peer]);
            assert!(event.changes.created.is_empty());
            assert_eq!(doc.regroup_selection(event, &[]).unwrap().whole, ids);
            let after = doc.export_fm();
            assert_eq!(serde_json::from_slice::<Value>(&after).unwrap(), expected);
            let mut reopened = Document::from_fm(&after).unwrap();
            assert_eq!(reopened.export_fm(), after);
            if i == 0 {
                let (unique, release) = reopened.container_edit_candidates();
                assert!(unique.is_empty());
                assert!(release.len() == 1 && release.contains(order[1]));
                membership(&explode_shell(&mut reopened, order[1]), order[1]);
                assert!(reopened.container_edit_candidates().1.is_empty());
            } else {
                deny_shell(&mut reopened, ROOTS[0]);
            }
            snapshots.push(after);
        }
        for (action, row, snapshot) in [
            ("undo", 1, 1),
            ("undo", 0, 0),
            ("redo", 0, 1),
            ("redo", 1, 2),
        ] {
            membership(&run(&mut doc, action, json!([])), order[row]);
            assert_eq!(doc.export_fm(), snapshots[snapshot]);
        }
    }
}

#[test]
fn unique_container_scope_last_shell_releases_only_after_both_copies() {
    for order in [[THIRD, ROOTS[1]], [ROOTS[1], THIRD]] {
        let mut doc = shell_family();
        for peer in order {
            deny_shell(&mut doc, ROOTS[0]);
            assert!(explode_shell(&mut doc, peer).ok);
        }
        // The original Plan masks the shell itself. A saved mask on a
        // surviving top-level peer instead must remain valid after lift.
        deny_shell(&mut doc, ROOTS[0]);
        let mut file: Value = serde_json::from_slice(&doc.export_fm()).unwrap();
        file["scene"]["named_scenes"]["views"][0]["hidden_objects"] = json!([LEAVES[1]]);
        let before = serde_json::to_vec(&file).unwrap();
        let mut doc = Document::from_fm(&before).unwrap();
        let before = doc.export_fm();
        let (unique, release, wrap) = doc.container_action_candidates();
        assert!(unique.is_empty() && wrap.is_empty());
        assert!(release.len() == 1 && release.contains(ROOTS[0]));
        assert!(!top_unique(&mut doc, &ROOTS[..1]).ok);
        assert_eq!(doc.export_fm(), before);

        let mut expected: Value = serde_json::from_slice(&before).unwrap();
        let scene = &mut expected["scene"];
        // Retire the empty shell only. Its two former children must become
        // the first visible owners without splitting the other four peers.
        scene["protos"].as_array_mut().unwrap().remove(0);
        let roots = scene["groups"].as_array_mut().unwrap();
        let mut shell = roots.remove(0);
        let children = shell["children"].as_array_mut().unwrap();
        let ids: Vec<_> = children
            .iter()
            .map(|c| c["uid"].as_str().unwrap().to_owned())
            .collect();
        roots.splice(0..0, children.drain(..));
        for (i, leaf) in roots.iter_mut().enumerate() {
            assert_eq!(leaf["proto"], 1 + i % 2);
            leaf["proto"] = json!(i % 2);
        }
        let reply = explode_shell(&mut doc, ROOTS[0]);
        assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
        let event = &reply.events[0];
        let changes = &event.changes;
        assert_eq!(changes.removed, [ROOTS[0]]);
        assert!(changes.created.is_empty());
        assert!(changes
            .definitions
            .iter()
            .any(|d| d.prototype_id == ROOTS[0] && d.membership));
        let change = changes.reparented.as_ref().unwrap();
        assert!(change.joined.is_empty() && change.after.is_none());
        assert_eq!(change.moved(&changes.updated), ids);
        assert_eq!(doc.regroup_selection(event, &[]).unwrap().whole, ids);
        let after = doc.export_fm();
        assert_eq!(serde_json::from_slice::<Value>(&after).unwrap(), expected);
        assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
        for (action, snapshot) in [("undo", &before), ("redo", &after)] {
            let reply = run(&mut doc, action, json!([]));
            assert_eq!(reply.events.len(), 1);
            assert_eq!(&doc.export_fm(), snapshot);
        }
        let mut linked = Document::from_fm(&before).unwrap();
        run(
            &mut linked,
            "apply",
            json!([{"op":"set_document_data","plugin":"fixture",
            "value":{"tag":"Keep"},"schema":{"to":{"version":1,"objects":[{"id":LEAVES[1]}]}}}]),
        );
        deny_shell(&mut linked, ROOTS[0]);
        file["scene"]["groups"][1]["locked"] = json!(true);
        let mut locked = Document::from_fm(&serde_json::to_vec(&file).unwrap()).unwrap();
        deny_shell(&mut locked, ROOTS[0]);
    }
}

#[test]
fn unique_container_scope_shared_copy_protects_other_placements() {
    let mut doc = shell_family();
    assert!(explode_shell(&mut doc, ROOTS[1]).ok);
    let snapshot = doc.export_fm();
    for link in [
        json!({"id":LEAVES[1]}),
        json!({"root_id":ROOTS[0],"path":[LEAVES[0]]}),
    ] {
        let mut doc = Document::from_fm(&snapshot).unwrap();
        run(
            &mut doc,
            "apply",
            json!([{"op":"set_document_data","plugin":"fixture",
            "value":{"tag":"Keep"},"schema":{"to":{"version":1,"objects":[link]}}}]),
        );
        assert!(!doc.container_edit_candidates().1.contains(THIRD));
        deny_shell(&mut doc, THIRD);
    }
    let mut file: Value = serde_json::from_slice(&snapshot).unwrap();
    assert_eq!(file["scene"]["groups"][1]["uid"], LEAVES[1]);
    file["scene"]["groups"][1]["locked"] = json!(true);
    let mut doc = Document::from_fm(&serde_json::to_vec(&file).unwrap()).unwrap();
    assert!(!doc.container_edit_candidates().1.contains(THIRD));
    deny_shell(&mut doc, THIRD);
}

#[test]
fn unique_container_scope_explode_protects_references_to_the_shell_and_its_children() {
    for link in [
        json!({"id":ROOTS[1]}),
        json!({"root_id":ROOTS[1],"path":[LEAVES[1]]}),
    ] {
        let mut doc = shell_family();
        assert!(top_unique(&mut doc, &ROOTS[1..]).ok);
        run(
            &mut doc,
            "apply",
            json!([{"op":"set_document_data","plugin":"fixture",
            "value":{"tag":"Keep"},"schema":{"to":{"version":1,"objects":[link]}}}]),
        );
        deny_shell(&mut doc, ROOTS[1]);
    }
}

// The last two rows are adjacent in document order, so an identity wrapper
// can be released after reopening without even changing FM prototype order.
fn companion_sheet(doc: &mut Document) -> String {
    let made = run(
        doc,
        "apply",
        json!([
            {"op":"define_material","name":"Front","rgb":[255,0,0]},
            {"op":"define_material","name":"Back","rgb":[0,0,255]},
            {"op":"build_mesh","mesh":{
                "points":[[20,0,0],[21,0,0],[21,1,0],[20,1,0]],
                "edges":[[0,1],[1,2],[2,3],[3,0],[0,2]],"faces":[[[0,1,2]],[[0,2,3]]]},
                "attributes":{"faces":[{"face":0,"material":"Front","back_material":"Back"}]}}
        ]),
    );
    made.events[0].changes.created[0].clone()
}

fn wrap_third(doc: &mut Document, sheet: &str, face_only: bool) -> Reply {
    let steps = if face_only {
        let read = run(
            doc,
            "query",
            json!([{"op":"read_meshes","targets":[{"id":sheet}]}]),
        );
        let [Outcome::Meshes { instances, .. }] = read.results.as_slice() else {
            panic!("{read:?}");
        };
        let handle = &instances[0].handle;
        let part = json!([{"kind":"face","index":0}]);
        json!([
            {"op":"group_elements","name":"Outer","whole":[THIRD],
             "selections":[{"id":sheet,"expected":handle,"elements":part}]},
            {"op":"edit_topology","target":{"id":sheet},"expected":handle,
             "edit":{"kind":"erase_elements","elements":part,"keep_shared":true}}
        ])
    } else {
        json!([{"op":"group_objects","name":"Outer","ids":[THIRD,sheet]}])
    };
    let body = json!({"version":1,"action":"apply","base":doc.status().revision,"steps":steps});
    doc.execute_gesture(serde_json::from_value(body).unwrap())
}

#[test]
fn unique_container_scope_wraps_a_private_shell_and_releases_one_level_after_reopening() {
    let mut doc = shell_family();
    assert!(top_unique(&mut doc, &[THIRD]).ok);
    let sheet = companion_sheet(&mut doc);
    let before = doc.export_fm();
    let made = wrap_third(&mut doc, &sheet, false);
    assert!(made.ok && made.events.len() == 1, "{made:?}");
    let event = &made.events[0];
    let outer = &event.changes.created[0];
    assert_eq!(
        doc.regroup_selection(event, &[]).unwrap().whole,
        [outer.clone()]
    );
    let wrapped = doc.export_fm();
    let file: Value = serde_json::from_slice(&wrapped).unwrap();
    let wrapper = &file["scene"]["groups"][2];
    assert_eq!(wrapper["uid"], *outer);
    assert_eq!(wrapper["component"], false);
    assert_eq!(wrapper["children"][1]["uid"], sheet);
    let shell = &wrapper["children"][0];
    assert_eq!(shell["uid"], THIRD);
    assert_eq!(shell["component"], true);
    assert_eq!(shell["xform"][12], 12.);
    let leaves = shell["children"].as_array().unwrap();
    assert_eq!(leaves.len(), 2);
    assert!(leaves.iter().all(|c| c["component"] == true));
    assert_ne!(leaves[0]["proto"], leaves[1]["proto"]);
    run(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), before);
    run(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), wrapped);

    let mut doc = Document::from_fm(&wrapped).unwrap();
    let released = explode_shell(&mut doc, outer);
    assert!(released.ok && released.events.len() == 1, "{released:?}");
    let changes = &released.events[0].changes;
    assert_eq!(changes.removed, [outer.clone()]);
    let parent = changes.reparented.as_ref().unwrap();
    assert_eq!(parent.moved(&changes.updated), &[THIRD.to_owned(), sheet]);
    assert!(parent.joined.is_empty());
    assert_eq!(doc.export_fm(), before);
    let (shared, private) = doc.container_edit_candidates();
    assert!(shared.len() == 2 && ROOTS.iter().all(|id| shared.contains(*id)));
    assert!(private.len() == 2 && private.contains(THIRD) && private.contains(ROOTS[1]));
    let inner = explode_shell(&mut doc, THIRD);
    assert!(inner.ok && inner.events.len() == 1, "{inner:?}");
    let after = doc.export_fm();
    let final_file: Value = serde_json::from_slice(&after).unwrap();
    for (i, leaf) in leaves.iter().enumerate() {
        let row = &final_file["scene"]["groups"][2 + i];
        assert_eq!(row["uid"], leaf["uid"]);
        assert_eq!(row["component"], true);
        assert_eq!(row["xform"][12], 12.);
        assert_eq!(row["xform"][14], leaf["xform"][14]);
    }
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    for (action, saved) in [
        ("undo", &before),
        ("undo", &wrapped),
        ("redo", &before),
        ("redo", &after),
    ] {
        assert_eq!(run(&mut doc, action, json!([])).events.len(), 1);
        assert_eq!(&doc.export_fm(), saved);
    }
}

#[test]
fn unique_container_scope_wraps_only_one_face_beside_the_private_shell() {
    let mut doc = shell_family();
    assert!(top_unique(&mut doc, &[THIRD]).ok);
    let sheet = companion_sheet(&mut doc);
    let before = doc.export_fm();
    let made = wrap_third(&mut doc, &sheet, true);
    assert!(made.ok && made.events.len() == 1, "{made:?}");
    let bytes = doc.export_fm();
    let file: Value = serde_json::from_slice(&bytes).unwrap();
    let scene = &file["scene"];
    let children = &scene["groups"][2]["children"];
    assert_eq!(children[0]["uid"], THIRD);
    assert_eq!(scene["groups"][3]["uid"], sheet);
    let original: Value = serde_json::from_slice(&before).unwrap();
    let src = &original["scene"];
    let proto = &src["protos"][src["groups"][3]["proto"].as_u64().unwrap() as usize];
    let inside = &scene["protos"][children[1]["proto"].as_u64().unwrap() as usize];
    let outside = &scene["protos"][scene["groups"][3]["proto"].as_u64().unwrap() as usize];
    assert_eq!(inside["faces"], json!([proto["faces"][0]]));
    assert_eq!(outside["faces"], json!([proto["faces"][1]]));
    assert_eq!(outside["edges"], proto["edges"]);
    assert_eq!(Document::from_fm(&bytes).unwrap().export_fm(), bytes);
    let undo = run(&mut doc, "undo", json!([]));
    let pick = doc.regroup_selection(&undo.events[0], &[]).unwrap();
    assert_eq!(pick.whole, [THIRD]);
    assert_eq!(
        json!(pick.parts[&sheet]),
        json!([{"kind":"face","index":0}])
    );
    assert_eq!(doc.export_fm(), before);
}

#[test]
fn unique_container_scope_wrap_rejects_shared_or_referenced_shell_without_extracting_anything() {
    let mut doc = shell_family();
    let sheet = companion_sheet(&mut doc);
    for referenced in [false, true] {
        if referenced {
            assert!(top_unique(&mut doc, &[THIRD]).ok);
            run(
                &mut doc,
                "apply",
                json!([{"op":"set_document_data","plugin":"fixture",
                "value":{"tag":"Keep"},"schema":{"to":{"version":1,"objects":[
                    {"root_id":THIRD,"path":["11111111111111111111111111111111"]}
                ]}}}]),
            );
        }
        let before = (doc.status(), doc.export_fm());
        for face_only in [false, true] {
            let reply = wrap_third(&mut doc, &sheet, face_only);
            assert!(
                !reply.ok && reply.events.is_empty() && reply.results.is_empty(),
                "{reply:?}"
            );
            assert_eq!((doc.status(), doc.export_fm()), before);
        }
    }
}

#[test]
fn unique_container_scope_wrap_respects_the_source_uid_hidden_in_a_saved_view() {
    let mut doc = shell_family();
    assert!(top_unique(&mut doc, &[THIRD]).ok);
    let sheet = companion_sheet(&mut doc);
    let mut original: Value = serde_json::from_slice(&doc.export_fm()).unwrap();
    let plan = &mut original["scene"]["named_scenes"]["views"][0];
    let mut hidden = [ROOTS[0], sheet.as_str()];
    hidden.sort_unstable();
    plan["hidden_objects"] = json!(hidden);
    let mut doc = Document::from_fm(&serde_json::to_vec(&original).unwrap()).unwrap();

    // A face gets a fresh UID, which cannot inherit the source-only mask.
    let before = (doc.status(), doc.export_fm());
    let denied = wrap_third(&mut doc, &sheet, true);
    assert!(!denied.ok && denied.events.is_empty() && denied.results.is_empty());
    assert_eq!((doc.status(), doc.export_fm()), before);

    // The whole sheet stays hidden by its original UID at the new depth.
    let placed = wrap_third(&mut doc, &sheet, false);
    assert!(placed.ok && placed.events.len() == 1, "{placed:?}");
    let after = doc.export_fm();
    let restored = Document::from_fm(&after).unwrap();
    assert_eq!(restored.export_fm(), after);
    let saved: Value = serde_json::from_slice(&after).unwrap();
    assert_eq!(
        saved["scene"]["named_scenes"],
        original["scene"]["named_scenes"]
    );
}

#[test]
fn unique_container_scope_wrap_explode_rejects_different_scene_masks_across_the_seam() {
    let mut source = shell_family();
    assert!(top_unique(&mut source, &[THIRD]).ok);
    let outside = companion_sheet(&mut source);
    let made = wrap_third(&mut source, &outside, true);
    assert!(made.ok && made.events.len() == 1, "{made:?}");
    let outer = &made.events[0].changes.created[0];
    let file: Value = serde_json::from_slice(&source.export_fm()).unwrap();
    let roots = &file["scene"]["groups"];
    assert_eq!(roots[2]["uid"], *outer);
    assert_eq!(roots[2]["children"][0]["uid"], THIRD);
    assert_eq!(roots[3]["uid"], outside);
    let inside = roots[2]["children"][1]["uid"].as_str().unwrap();
    assert_ne!(inside, outside);

    // Plan already masks the unrelated first shell. Neither triangle is on
    // Roof. Hiding just one of them cannot be represented by the welded UID.
    for hidden in [None, Some(outside.as_str()), Some(inside)] {
        let mut input = file.clone();
        let mut mask = vec![ROOTS[0]];
        mask.extend(hidden);
        mask.sort_unstable();
        input["scene"]["named_scenes"]["views"][0]["hidden_objects"] = json!(mask);
        let mut doc = Document::from_fm(&serde_json::to_vec(&input).unwrap()).unwrap();
        let before = doc.export_fm();
        let saved: Value = serde_json::from_slice(&before).unwrap();
        assert_eq!(
            saved["scene"]["named_scenes"]["views"][0]["hidden_objects"],
            json!(mask)
        );
        if hidden.is_some() {
            let history = doc.history_state();
            deny_shell(&mut doc, outer);
            assert_eq!(doc.history_state(), history);
            continue;
        }

        // Control from the identical file: prove the two placements actually
        // become one mesh with two triangles and a single common edge.
        let reply = explode_shell(&mut doc, outer);
        assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
        let after = doc.export_fm();
        let flat: Value = serde_json::from_slice(&after).unwrap();
        let scene = &flat["scene"];
        let rows: Vec<_> = scene["groups"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["uid"] == inside || row["uid"] == outside)
            .collect();
        assert_eq!(rows.len(), 1);
        let mesh = &scene["protos"][rows[0]["proto"].as_u64().unwrap() as usize];
        assert_eq!(mesh["faces"].as_array().unwrap().len(), 2);
        assert_eq!(mesh["edges"].as_array().unwrap().len(), 5);
        assert_eq!(scene["named_scenes"], saved["scene"]["named_scenes"]);
        assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
        run(&mut doc, "undo", json!([]));
        assert_eq!(doc.export_fm(), before);
    }
}

#[test]
fn unique_container_scope_measured_companion_keeps_its_uid_and_anchors_on_outer_release() {
    let mut doc = shell_family();
    assert!(top_unique(&mut doc, &[THIRD]).ok);
    let sheet = companion_sheet(&mut doc);
    // The positive offset chooses the upper edge on the triangle that stays
    // outside the wrapper. Lifting the other face leaves all five edges here.
    run(
        &mut doc,
        "apply",
        json!([{"op":"add_dimension","target":{"id":sheet},
        "binding":{"kind":"span","axis":"x"},"offset":[0,0.25,0]}]),
    );
    let original: Value = serde_json::from_slice(&doc.export_fm()).unwrap();
    let query = |d: &mut Document| {
        json!(run(d, "query", json!([{"op":"list_dimensions","limit":1}])).results)
    };
    let expected = query(&mut doc);
    assert_eq!(expected[0]["items"][0]["paths"], json!([[sheet], [sheet]]));
    let made = wrap_third(&mut doc, &sheet, true);
    assert!(made.ok && made.events.len() == 1, "{made:?}");
    let outer = &made.events[0].changes.created[0];
    let grouped = doc.export_fm();
    let file: Value = serde_json::from_slice(&grouped).unwrap();
    let lifted = &file["scene"]["groups"][2]["children"][1]["uid"];
    assert_ne!(lifted, &json!(sheet));

    let mut doc = Document::from_fm(&grouped).unwrap();
    assert_eq!(query(&mut doc), expected);
    let released = explode_shell(&mut doc, outer);
    assert!(released.ok && released.events.len() == 1, "{released:?}");
    let event = &released.events[0];
    let parent = event.changes.reparented.as_ref().unwrap();
    assert_eq!(json!(parent.joined), json!([[lifted, sheet]]));
    let pick = doc.regroup_selection(event, &[]).unwrap();
    assert_eq!(pick.whole, [THIRD]);
    assert_eq!(pick.parts.len(), 1);
    let faces: Vec<_> = pick.parts[&sheet]
        .iter()
        .filter_map(|e| (e.kind == formo_api::ElementKind::Face).then_some(e.index))
        .collect();
    assert_eq!(faces, [1]);
    assert_eq!(query(&mut doc), expected);
    let after = doc.export_fm();
    let flat: Value = serde_json::from_slice(&after).unwrap();
    let scene = &flat["scene"];
    assert_eq!(scene["groups"][3]["uid"], sheet);
    assert_eq!(scene["dimensions"], original["scene"]["dimensions"]);
    let slot = scene["groups"][3]["proto"].as_u64().unwrap() as usize;
    let prior = original["scene"]["groups"][3]["proto"].as_u64().unwrap() as usize;
    let old = &original["scene"]["protos"][prior]["faces"];
    assert_eq!(scene["protos"][slot]["faces"], json!([old[1], old[0]]));
    let mut reopened = Document::from_fm(&after).unwrap();
    assert_eq!(reopened.export_fm(), after);
    assert_eq!(query(&mut reopened), expected);

    let undo = run(&mut doc, "undo", json!([]));
    let previous = doc.regroup_selection(&undo.events[0], &[]).unwrap();
    assert_eq!(previous.whole, [outer.clone()]);
    assert!(previous.parts.is_empty());
    assert_eq!(doc.export_fm(), grouped);
    let redo = run(&mut doc, "redo", json!([]));
    let again = doc.regroup_selection(&redo.events[0], &[]).unwrap();
    assert_eq!(again.whole, pick.whole);
    assert_eq!(again.parts, pick.parts);
    assert_eq!(doc.export_fm(), after);

    // Keeping the stationary UID cannot authorize changing a plugin-linked
    // graph. Reject the weld without disturbing the wrapper or its history.
    let mut guarded = Document::from_fm(&grouped).unwrap();
    run(
        &mut guarded,
        "apply",
        json!([{"op":"set_document_data","plugin":"fixture","value":{"tag":"Keep"},
            "schema":{"to":{"version":1,"objects":[{"id":sheet}]}}}]),
    );
    let before = (guarded.status(), guarded.export_fm());
    let refused = explode_shell(&mut guarded, outer);
    rejected(refused, "object_in_use");
    assert_eq!((guarded.status(), guarded.export_fm()), before);
    assert_eq!(query(&mut guarded), expected);
    run(&mut guarded, "undo", json!([]));
    assert_eq!(guarded.export_fm(), grouped);
}
