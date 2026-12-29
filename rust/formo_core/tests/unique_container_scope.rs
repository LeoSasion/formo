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
