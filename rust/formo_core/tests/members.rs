// SPDX-License-Identifier: GPL-3.0-or-later
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

fn run(doc: &mut Document, action: &str, steps: Value) -> Value {
    let body =
        json!({"version":1,"unit":"mm","action":action,"base":doc.status().revision,"steps":steps});
    json!(doc.execute_json(Access::OWNER, &serde_json::to_vec(&body).unwrap()))
}

fn fixture() -> (Document, Value) {
    let doc = Document::from_fm(include_bytes!("../../../examples/model/assembly.fm")).unwrap();
    let example: Value =
        serde_json::from_str(include_str!("../../../examples/model/query-members.json")).unwrap();
    (doc, example["steps"].clone())
}

#[test]
fn motion_retype_weld_recovers_the_original_neighbor_once() {
    use formo_core::model::ProfileValue::{Move, Turn};
    for (nested, rotate) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut doc = Document::default();
        let make = |x| json!({"op":"rectangle","origin":[x,0,0],"size":[1000,1000]});
        let init = run(
            &mut doc,
            "apply",
            json!([
                {"op":"define_material","name":"Brick","rgb":[160,70,30]},
                {"op":"define_material","name":"Plaster","rgb":[210,200,190]},
                {"op":"define_layer","name":"Panels"},
                make(0),
                {"op":"build_mesh","attributes":{"faces":[{"face":0,"layer":"Panels","material":"Brick","back_material":"Plaster"}]},
                "mesh":{"points":[[2000,0,0],[3000,0,0],[3000,1000,0],[2000,1000,0]],"faces":[[[0,1,2,3]]]}},
                make(-2000)
            ]),
        );
        assert_eq!(init["ok"], true, "{init}");
        if nested {
            let ids = &init["events"][0]["changes"]["created"];
            let group = run(
                &mut doc,
                "apply",
                json!([{"op":"group_objects","ids":ids,"name":"Room"}]),
            );
            assert_eq!(group["ok"], true, "{group}");
        }
        doc.set_undo_limit(1);
        let before = doc.export_fm();
        let fm: Value = serde_json::from_slice(&before).unwrap();
        let groups = &fm["scene"]["groups"];
        let parent: Vec<String> = if nested {
            vec![groups[0]["uid"].as_str().unwrap().into()]
        } else {
            vec![]
        };
        let rows = if nested {
            &groups[0]["children"]
        } else {
            groups
        };
        let id = |i: usize| rows[i]["uid"].as_str().unwrap().to_string();
        let target = if nested {
            json!({"root_id":parent[0],"path":[id(0)]})
        } else {
            json!({"id":id(0)})
        };
        let info = run(
            &mut doc,
            "query",
            json!([{"op":"read_meshes","targets":[target]}]),
        );
        let h = &info["results"][0]["instances"][0]["handle"];
        let neighbor = if nested {
            json!({"root_id":parent[0],"path":[id(1)]})
        } else {
            json!({"id":id(1)})
        };
        let attributes = |doc: &mut Document| {
            let info = run(
                doc,
                "query",
                json!([{"op":"read_meshes","targets":[neighbor],"with_attributes":true}]),
            );
            info["results"][0]["attributes"][0].clone()
        };
        let paint = attributes(&mut doc);
        assert_eq!(paint["faces"][0]["back_material"], "Plaster");
        let elements = json!([{"kind":"face","index":0}]);
        let edit = if rotate {
            json!({"kind":"rotate_elements","elements":elements,"pivot":[1,0,0],"axis":"z","degrees":-90})
        } else {
            json!({"kind":"move_elements","elements":elements,"delta":[1,0,0]})
        };
        let request = serde_json::from_value(json!({
            "version":1,"action":"apply","unit":"m","base":doc.status().revision,
            "steps":[{"op":"edit_topology","target":target,"expected":h,"edit":edit}]
        }))
        .unwrap();
        let first = doc.execute_gesture(request);
        assert!(first.ok, "{:?}", first.error);
        let joined = doc.export_fm();
        assert!(doc.can_revise_motion(), "{:?}", first.events[0].changes);
        let value = |i, distance| Move {
            id: id(i),
            distance,
        };
        for invalid in [
            doc.revise_profile(&first.revision, &parent, value(1, 0.5)),
            doc.revise_profile(&first.revision, &[id(2)], value(0, 0.5)),
            doc.revise_profile(&first.revision, &parent, value(0, -1.)),
            doc.revise_profile(&first.revision, &parent, value(0, 1.25)),
        ] {
            assert!(!invalid.ok && invalid.events.is_empty(), "{invalid:?}");
            assert_eq!(invalid.revision, first.revision);
        }
        assert_eq!(joined, doc.export_fm());
        let second = if rotate {
            // At -180° the same two faces still meet at the corner.
            let corner = doc.revise_profile(
                &first.revision,
                &parent,
                Turn {
                    id: id(0),
                    angle: 180.,
                },
            );
            assert!(corner.ok, "{:?}", corner.error);
            assert_eq!(corner.events.len(), 1);
            let diff = &corner.events[0].changes;
            assert!(diff.created.is_empty() && diff.removed.is_empty());
            if nested {
                let m = diff.members.as_ref().unwrap();
                assert!(m.created.is_empty() && m.removed.is_empty());
                assert_eq!(m.updated, [id(0)]);
            }
            doc.revise_profile(
                &corner.revision,
                &parent,
                Turn {
                    id: id(0),
                    angle: 270.,
                },
            )
        } else {
            doc.revise_profile(&first.revision, &parent, value(0, 0.5))
        };
        assert!(second.ok, "{:?}", second.error);
        assert_eq!(second.events.len(), 1);
        let e = &second.events[0].changes;
        let (created, updated, removed) = if nested {
            let m = e.members.as_ref().unwrap();
            assert_eq!(m.path, parent);
            (&m.created, &m.updated, &m.removed)
        } else {
            (&e.created, &e.updated, &e.removed)
        };
        assert_eq!(created, &[id(1)]);
        assert_eq!(updated, &[id(0)]);
        assert!(removed.is_empty());
        assert!(
            !doc.revise_profile(&first.revision, &parent, value(0, 0.7))
                .ok
        );
        let after = doc.export_fm();
        assert_ne!(after, joined);
        let mut reopened = Document::from_fm(&after).unwrap();
        assert_eq!(reopened.export_fm(), after);
        assert_eq!(attributes(&mut reopened), paint);
        for (action, expected) in [("undo", before), ("redo", after)] {
            let result = run(&mut doc, action, json!([]));
            assert_eq!(result["ok"], true);
            assert_eq!(result["events"].as_array().unwrap().len(), 1);
            assert_eq!(doc.export_fm(), expected);
        }
    }
}

#[test]
fn motion_retype_weld_two_meshes_preserves_both_receipts() {
    use formo_core::model::ProfileValue::{MoveSelection, TurnSelection};
    for (rotate, guide, instance) in (0..8).map(|i| (i & 1 != 0, i & 2 != 0, i & 4 != 0)) {
        let mut doc = Document::default();
        let make = |x, y| json!({"op":"rectangle","origin":[x,y,0],"size":[1000,1000]});
        let neighbor = if rotate {
            make(5000, 0)
        } else {
            make(2000, 3500)
        };
        let init = run(
            &mut doc,
            "apply",
            json!([
                {"op":"define_material","name":"Brick","rgb":[160,70,30]},
                {"op":"define_material","name":"Plaster","rgb":[210,200,190]},
                {"op":"define_layer","name":"Panels"},
                make(0,0), make(0,3000),
                {"op":"build_mesh","attributes":{"faces":[{"face":0,"layer":"Panels","material":"Brick","back_material":"Plaster"}]},
                 "mesh":{"points":[[2000,0,0],[3000,0,0],[3000,1000,0],[2000,1000,0]],"faces":[[[0,1,2,3]]]}},
                neighbor, make(-2000,0),
                {"op":"add_guide","point":[250,250,0]},
                {"op":"add_guide","point":[750,250,0]}
            ]),
        );
        assert_eq!(init["ok"], true, "{init}");
        let id = |i: usize| {
            init["events"][0]["changes"]["created"][i]
                .as_str()
                .unwrap()
                .to_owned()
        };
        let mut ids = vec![id(0), id(1)];
        if instance {
            let made = run(
                &mut doc,
                "apply",
                json!([
                    {"op":"rectangle","origin":[0,7000,0],"size":[1000,1000],"as":"leaf"},
                    {"op":"make_component","target":{"ref":"leaf"}},
                    {"op":"instance","target":{"ref":"leaf"},"origin":[4000,7000,0]},
                    {"op":"add_dimension","target":{"ref":"leaf"},"binding":{"kind":"span","axis":"x"},"offset":[125,250,0]}
                ]),
            );
            assert_eq!(made["ok"], true, "{made}");
            ids.push(
                made["events"][0]["changes"]["created"][0]
                    .as_str()
                    .unwrap()
                    .into(),
            );
        }
        let placement = ids.last().unwrap().clone();
        ids.sort();
        let before = doc.export_fm();
        doc.set_undo_limit(1);
        let mut steps = Vec::new();
        for i in [1, 0] {
            let target = json!({"id":id(i)});
            let info = run(
                &mut doc,
                "query",
                json!([{"op":"read_meshes","targets":[target]}]),
            );
            let h = &info["results"][0]["instances"][0]["handle"];
            let elements = json!([{"kind":"face","index":0}]);
            let edit = if rotate {
                json!({"kind":"rotate_elements","elements":elements,"pivot":[1,0,0],"axis":"z","degrees":-90})
            } else {
                json!({"kind":"move_elements","elements":elements,"delta":[1,0,0]})
            };
            steps.push(json!({"op":"edit_topology","target":target,"expected":h,"edit":edit}));
        }
        if instance {
            let edit = if rotate {
                json!({"op":"rotate","pivot":[1,0,0],"axis":"z","degrees":-90})
            } else {
                json!({"op":"translate","delta":[1,0,0]})
            };
            steps.push(json!({"op":"edit_objects","targets":[{"id":placement}],"edit":edit}));
        }
        if guide {
            steps.push(if rotate {
                json!({"op":"rotate_guide","index":0,"axis":"z","pivot":[1,0,0],"degrees":-90})
            } else {
                json!({"op":"translate_guide","index":0,"delta":[1,0,0]})
            });
        }
        let first = doc.execute_gesture(
            serde_json::from_value(json!({
                "version":1,"action":"apply","unit":"m","base":doc.status().revision,"steps":steps
            }))
            .unwrap(),
        );
        assert!(first.ok, "{first:?}");
        let original = &first.events[0].changes;
        assert_eq!(original.removed.len(), 2);
        assert!(doc.can_revise_motion(), "{original:?}");
        let joined = doc.export_fm();
        let value = |ids| {
            if rotate {
                TurnSelection { ids, angle: 45. }
            } else {
                MoveSelection { ids, distance: 0.5 }
            }
        };
        let base = &first.revision;
        let mut bad = vec![
            doc.revise_profile(base, &[], value(vec![id(0), id(2)])),
            doc.revise_profile(base, &[id(0)], value(ids.clone())),
        ];
        // The left neighbour is touched along an edge at -1 m and at
        // one corner at 270 degrees. Neither contact was in the first edit.
        let other = if rotate {
            TurnSelection {
                ids: ids.clone(),
                angle: 270.,
            }
        } else {
            MoveSelection {
                ids: ids.clone(),
                distance: -1.,
            }
        };
        let contact = doc.revise_profile(base, &[], other);
        assert_eq!(contact.error.as_ref().unwrap().code, "contact");
        bad.push(contact);
        for reply in bad {
            assert!(!reply.ok && reply.events.is_empty(), "{reply:?}");
            assert_eq!(reply.revision, *base);
        }
        assert_eq!(doc.export_fm(), joined);
        let revision = if rotate {
            base.clone()
        } else {
            let partial = doc.revise_profile(
                base,
                &[],
                formo_core::model::ProfileValue::MoveVector {
                    ids: ids.clone(),
                    delta: [1., -0.75, 0.],
                },
            );
            assert!(partial.ok, "{partial:?}");
            assert_eq!(partial.events.len(), 1);
            let diff = &partial.events[0].changes;
            assert_eq!(diff.created, [id(3)]);
            assert_eq!(diff.updated, original.updated);
            assert!(diff.removed.is_empty() && doc.can_revise_motion());
            partial.revision
        };
        let corrected = doc.revise_profile(&revision, &[], value(ids.clone()));
        assert!(corrected.ok, "{corrected:?}");
        assert_eq!(corrected.events.len(), 1);
        let net = &corrected.events[0].changes;
        let mut restored = if rotate {
            vec![id(2), id(3)]
        } else {
            vec![id(2)]
        };
        restored.sort();
        assert_eq!(net.created, restored);
        assert_eq!(net.updated, original.updated);
        assert_eq!(net.guides_changed, guide);
        assert_eq!(net.definitions, original.definitions);
        assert_eq!(net.definitions.len(), usize::from(instance));
        assert!(net
            .definitions
            .iter()
            .all(|d| d.placement && !d.geometry && !d.membership));
        assert!(net.removed.is_empty());
        assert!(!doc.revise_profile(base, &[], value(ids)).ok);
        let after = doc.export_fm();
        let mut reopened = Document::from_fm(&after).unwrap();
        assert_eq!(reopened.export_fm(), after);
        let saved: Value = serde_json::from_slice(&after).unwrap();
        if instance {
            let start: Value = serde_json::from_slice(&before).unwrap();
            let (a, b) = (&start["scene"], &saved["scene"]);
            assert_eq!(
                &a["protos"].as_array().unwrap()[2..],
                &b["protos"].as_array().unwrap()[2..]
            );
            assert_eq!(a["groups"][6], b["groups"][6]);
            assert_eq!(b["groups"][5]["uid"], placement);
            assert_ne!(a["groups"][5], b["groups"][5]);
            assert_eq!(b["dimensions"].as_array().unwrap().len(), 1);
        }
        let guides = &saved["scene"]["guides"];
        assert_eq!(guides[1]["point"], json!([0.75, 0.25, 0.]));
        let expected = match (rotate, guide) {
            (_, false) => [0.25, 0.25],
            (false, true) => [0.75, 0.25],
            (true, true) => [1. - 0.5 / 2_f64.sqrt(), 1. / 2_f64.sqrt()],
        };
        for (axis, value) in expected.into_iter().enumerate() {
            assert!((guides[0]["point"][axis].as_f64().unwrap() - value).abs() < 1e-6);
        }
        let info = run(
            &mut reopened,
            "query",
            json!([
                {"op":"read_meshes","targets":[{"id":id(2)}],"with_attributes":true}
            ]),
        );
        let face = &info["results"][0]["attributes"][0]["faces"][0];
        assert_eq!(face["layer"], "Panels");
        assert_eq!(face["material"], "Brick");
        assert_eq!(face["back_material"], "Plaster");
        for (action, expected) in [("undo", before), ("redo", after)] {
            let reply = run(&mut doc, action, json!([]));
            assert_eq!(reply["events"].as_array().unwrap().len(), 1);
            assert_eq!(doc.export_fm(), expected);
        }
    }
}

#[test]
fn motion_retype_two_local_frames_keep_paint_anchors_and_atomic_failure() {
    use formo_api::{Action, Element, ElementKind, Request, Step, TopologyEdit};
    use formo_core::model::ProfileValue::{MoveSelection, MoveVector, TurnSelection};
    let mut doc = Document::default();
    let make = |name| {
        json!({"op":"build_mesh","as":name,
        "attributes":{"faces":[{"face":0,"layer":"Panels","material":"Brick","back_material":"Plaster"}]},
        "mesh":{"points":[[0,0,0],[2000,0,0],[2000,1000,0],[0,1000,0]],"faces":[[[0,1,2,3]]]}})
    };
    let init = run(
        &mut doc,
        "apply",
        json!([
            {"op":"define_material","name":"Brick","rgb":[160,70,30]},
            {"op":"define_material","name":"Plaster","rgb":[210,200,190]},
            {"op":"define_layer","name":"Panels"}, make("a"), make("b"),
            {"op":"rotate","target":{"ref":"b"},"axis":"z","degrees":90},
            {"op":"translate","target":{"ref":"b"},"delta":[6000,0,0]}
        ]),
    );
    assert_eq!(init["ok"], true, "{init}");
    let scene = |doc: &Document| {
        serde_json::from_slice::<Value>(&doc.export_fm()).unwrap()["scene"].clone()
    };
    let initial = scene(&doc);
    let id = |i: usize| initial["groups"][i]["uid"].as_str().unwrap().to_owned();
    let handle = |doc: &mut Document, i| -> formo_api::MeshHandle {
        let info = run(
            doc,
            "query",
            json!([{"op":"read_meshes","targets":[{"id":id(i)}]}]),
        );
        serde_json::from_value(info["results"][0]["instances"][0]["handle"].clone()).unwrap()
    };
    let a = handle(&mut doc, 0);
    let dim = run(
        &mut doc,
        "apply",
        json!([{"op":"add_dimension","target":{"id":id(0)},
        "binding":{"kind":"vertices","expected":a,"vertices":[0,1]},"offset":[0,-200,0]}]),
    );
    assert_eq!(dim["ok"], true, "{dim}");
    doc.set_undo_limit(1);
    let before = scene(&doc);
    let mut request = Request::new(Action::Apply);
    request.base = Some(doc.status().revision);
    for (i, index, delta) in [(0, 1, [0.125, 0., 0.]), (1, 0, [0., -0.125, 0.])] {
        let h = handle(&mut doc, i);
        request.steps.push(Step::EditTopology {
            target: h.target().unwrap(),
            expected: Some(h),
            scope: None,
            edit: TopologyEdit::MoveElements {
                elements: vec![Element {
                    kind: ElementKind::Edge,
                    index,
                }],
                delta,
            },
        });
    }
    let first = doc.execute_gesture(request);
    assert!(first.ok, "{:?}", first.error);
    let snapshot = doc.export_fm();
    let mut ids = vec![id(0), id(1)];
    ids.sort();
    let value = |distance| MoveSelection {
        ids: ids.clone(),
        distance,
    };
    let base = &first.revision;
    let vector = |delta| MoveVector { ids: ids.clone(), delta };
    // At -1 m the first panel still has width but the second collapses.
    for bad in [
        doc.revise_profile(base, &[], vector([-1., 0., 0.])),
        doc.revise_profile(base, &[], vector([0.; 3])),
        doc.revise_profile(base, &[], vector([f64::INFINITY, 0., 0.])),
        doc.revise_profile(base, &[], MoveVector { ids: vec![id(0)], delta: [0.5, 0., 0.] }),
        doc.revise_profile(base, &[], value(-1.)),
        doc.revise_profile(base, &[id(1)], value(0.25)),
        doc.revise_profile(
            base,
            &[],
            MoveSelection {
                ids: vec![id(0)],
                distance: 0.25,
            },
        ),
        doc.revise_profile(
            base,
            &[],
            TurnSelection {
                ids: ids.clone(),
                angle: 90.,
            },
        ),
    ] {
        assert!(!bad.ok && bad.events.is_empty());
        assert_eq!(doc.export_fm(), snapshot);
    }
    let typed = doc.revise_profile(base, &[], vector([0.375, 0., 0.]));
    assert!(typed.ok, "{:?}", typed.error);
    assert_eq!(typed.events.len(), 1);
    let intermediate = scene(&doc);
    assert_eq!(intermediate["dimensions"][0]["b"][0], 2.375);
    assert_eq!(intermediate["protos"][1]["edges"][0]["a"][1], -0.375);
    assert!(!doc.revise_profile(base, &[], vector([0.25, 0., 0.])).ok);
    let revised = doc.revise_profile(&typed.revision, &[], value(0.5));
    assert!(revised.ok, "{:?}", revised.error);
    assert_eq!(revised.events.len(), 1);
    assert_eq!(first.events[0].changes, revised.events[0].changes);
    assert!(!doc.revise_profile(base, &[], value(0.25)).ok);
    let after = scene(&doc);
    assert_eq!(after["dimensions"][0]["b"][0], 2.5);
    for end in ["a", "b"] {
        for field in ["path", "edge", "end", "proto"] {
            assert_eq!(
                after["dimensions"][0]["anchors"][end][field],
                before["dimensions"][0]["anchors"][end][field]
            );
        }
    }
    for field in ["materials", "layers"] {
        assert_eq!(after[field], before[field]);
    }
    for i in 0..2 {
        let face = &after["protos"][i]["faces"][0];
        assert_eq!(face["layer"], "Panels");
        assert_eq!(face["mat"], "Brick");
        assert!(face["back"].is_object());
        assert_eq!(face["back"], before["protos"][i]["faces"][0]["back"]);
        let data = run(&mut doc, "query", json!([{
            "op":"read_meshes","targets":[{"id":id(i)}],"with_attributes":true
        }]));
        let attrs = &data["results"][0]["attributes"][0]["faces"][0];
        assert_eq!(attrs["back_material"], "Plaster");
    }
    assert_eq!(after["protos"][1]["edges"][0]["a"][1], -0.5);
    assert_eq!(run(&mut doc, "undo", json!([]))["ok"], true);
    assert_eq!(scene(&doc), before);
    assert_eq!(run(&mut doc, "redo", json!([]))["ok"], true);
    assert_eq!(scene(&Document::from_fm(&doc.export_fm()).unwrap()), after);
}

#[test]
fn motion_retype_only_repositions_the_original_closed_child() {
    check_closed_child_motion(false);
    check_closed_child_motion(true);
}

fn check_closed_child_motion(oblique: bool) {
    use formo_core::model::ProfileValue::{Move, MoveVector};
    let mut doc = Document::default();
    let init = run(
        &mut doc,
        "apply",
        json!([
            {"op":"rectangle","as":"leaf","size":[1000,1000]},
            {"op":"make_component","target":{"ref":"leaf"}},
            {"op":"place_assembly","name":"Room","children":[
                {"op":"instance","target":{"ref":"leaf"},"origin":[2000,0,0]},
                {"op":"instance","target":{"ref":"leaf"},"origin":[4000,0,0]}
            ]}
        ]),
    );
    assert_eq!(init["ok"], true);
    let scene = |doc: &Document| {
        serde_json::from_slice::<Value>(&doc.export_fm()).unwrap()["scene"].clone()
    };
    if oblique {
        let root = scene(&doc)["groups"][1]["uid"].clone();
        let rotate = run(
            &mut doc,
            "apply",
            json!([
                {"op":"rotate","target":{"id":root},"axis":"z","pivot":[0,0,0],"degrees":30}
            ]),
        );
        assert_eq!(rotate["ok"], true, "{rotate}");
    }
    let delta = if oblique { [0., 0., 0.1] } else { [0., 1., 0.] };
    let before = scene(&doc);
    let parent = &before["groups"][1];
    let path = vec![parent["uid"].as_str().unwrap().to_owned()];
    let id = |i: usize| parent["children"][i]["uid"].as_str().unwrap().to_owned();
    let motion=doc.execute_gesture(serde_json::from_value(json!({
        "version":1,"action":"apply","unit":"m","base":doc.status().revision,"steps":[
        {"op":"edit_objects","targets":[{"root_id":path[0],"path":[id(1)]}],"edit":{"op":"translate","delta":delta}}]
    })).unwrap());
    assert!(motion.ok, "{:?}", motion.error);
    assert!(doc.can_revise_motion(), "{:?}", motion.events[0].changes);
    let first = doc.export_fm();
    let value = |i, distance| Move {
        id: id(i),
        distance,
    };
    for bad in [
        doc.revise_profile(&motion.revision, &[], value(1, 2.)),
        doc.revise_profile(&motion.revision, &[id(0)], value(1, 2.)),
        doc.revise_profile(&motion.revision, &path, value(0, 2.)),
        doc.revise_profile(&motion.revision, &path, value(1, 1e30)),
    ] {
        assert!(!bad.ok && bad.events.is_empty());
    }
    if oblique {
        let refused = doc.revise_profile(
            &motion.revision,
            &path,
            MoveVector {
                ids: vec![id(1)],
                delta: [0.125, 0., 0.],
            },
        );
        assert_eq!(refused.error.as_ref().unwrap().code, "precision");
        assert!(refused.events.is_empty());
        assert_eq!(refused.revision, motion.revision);
    }
    assert_eq!(doc.export_fm(), first);
    let revised = doc.revise_profile(&motion.revision, &path, value(1, 2.));
    assert!(revised.ok, "{:?}", revised.error);
    assert_eq!(revised.events.len(), 1);
    assert_eq!(revised.events[0].changes, motion.events[0].changes);
    let mut expected = before.clone();
    expected["groups"][1]["children"][1]["xform"][if oblique { 14 } else { 13 }] = json!(2.0);
    assert_eq!(scene(&doc), expected);
    assert_eq!(run(&mut doc, "undo", json!([]))["ok"], true);
    assert_eq!(scene(&doc), before);
    assert_eq!(run(&mut doc, "redo", json!([]))["ok"], true);
    assert_eq!(
        scene(&Document::from_fm(&doc.export_fm()).unwrap()),
        expected
    );
}

#[test]
fn motion_retype_binds_the_exact_nested_occurrence_revision_and_definition() {
    use formo_api::{Action, ComponentScope, Element, ElementKind, Request, Step, TopologyEdit};
    use formo_core::model::ProfileValue::{Move, Turn};
    let mut doc = Document::default();
    let made = run(
        &mut doc,
        "apply",
        json!([
            {"op":"define_material","name":"Brick","rgb":[160,70,30]},
            {"op":"define_material","name":"Plaster","rgb":[210,200,190]},
            {"op":"define_layer","name":"Finish"},
            {"op":"build_mesh","as":"panel","attributes":{"faces":[{"face":0,"layer":"Finish","material":"Brick","back_material":"Plaster"}]},
                "mesh":{"points":[[0,0,0],[2000,0,0],[2000,2000,0],[0,2000,0]],"faces":[[[0,1,2,3]]]}},
            {"op":"make_component","target":{"ref":"panel"}},
            {"op":"place_assembly","name":"Room","children":[
                {"op":"instance","target":{"ref":"panel"},"origin":[3000,0,0]},
                {"op":"instance","target":{"ref":"panel"},"origin":[6000,0,0]}
            ]}
        ]),
    );
    assert_eq!(made["ok"], true);
    let scene = |doc: &Document| {
        serde_json::from_slice::<Value>(&doc.export_fm()).unwrap()["scene"].clone()
    };
    let room = &scene(&doc)["groups"][1];
    let child = |i: usize| json!({"root_id":room["uid"],"path":[room["children"][i]["uid"]]});
    let handle = |doc: &mut Document, i| {
        run(
            doc,
            "query",
            json!([{"op":"read_meshes","targets":[child(i)]}]),
        )["results"][0]["instances"][0]["handle"]
            .clone()
    };
    let other = handle(&mut doc, 0);
    let dim = run(
        &mut doc,
        "apply",
        json!([{"op":"add_dimension","target":child(0),"binding":{"kind":"vertices",
        "expected":other,"vertices":[0,1]},"offset":[0,100,0]}]),
    );
    assert_eq!(dim["ok"], true);
    doc.set_undo_limit(1);
    let before = doc.export_fm();
    let old = scene(&doc);
    let seen: formo_api::MeshHandle = serde_json::from_value(handle(&mut doc, 1)).unwrap();
    let path = seen.path.clone();
    let id = path.last().unwrap().clone();
    let mut req = Request::new(Action::Apply);
    req.base = Some(doc.status().revision);
    req.steps.push(Step::EditTopology {
        target: serde_json::from_value(child(1)).unwrap(),
        expected: Some(seen),
        scope: Some(ComponentScope::Definition { expected: 3 }),
        edit: TopologyEdit::MoveElement {
            element: Element {
                kind: ElementKind::Edge,
                index: 1,
            },
            delta: [0.125, 0., 0.],
        },
    });
    let first = doc.execute_family_gesture(Access::OWNER, &path, req);
    assert!(first.ok, "{:?}", first.error);
    assert!(doc.can_revise_motion());
    let initial = doc.export_fm();
    let value = |distance| Move {
        id: id.clone(),
        distance,
    };
    let base = &first.revision;
    let sibling: Vec<String> = serde_json::from_value(other["path"].clone()).unwrap();
    for invalid in [
        doc.revise_profile(base, &path, value(0.5)),
        doc.revise_family_profile(base, &sibling, 3, value(0.5)),
        doc.revise_family_profile(base, &path, 2, value(0.5)),
        doc.revise_family_profile(
            base,
            &path,
            3,
            Move {
                id: path[0].clone(),
                distance: 0.5,
            },
        ),
        doc.revise_family_profile(
            base,
            &path,
            3,
            Turn {
                id: id.clone(),
                angle: 30.,
            },
        ),
        doc.revise_family_profile(base, &path, 3, value(-2.)),
    ] {
        assert!(!invalid.ok && invalid.events.is_empty());
    }
    assert_eq!(doc.export_fm(), initial);
    let a = doc.revise_family_profile(base, &path, 3, value(-0.25));
    assert!(a.ok, "{:?}", a.error);
    assert!(!doc.revise_family_profile(base, &path, 3, value(0.75)).ok);
    let b = doc.revise_family_profile(&a.revision, &path, 3, value(0.5));
    assert!(b.ok, "{:?}", b.error);
    for reply in [a, b] {
        assert_eq!(reply.events.len(), 1);
        assert_eq!(reply.events[0].changes, first.events[0].changes);
    }
    let final_scene = scene(&doc);
    for key in ["layers", "materials"] {
        assert_eq!(old[key], final_scene[key]);
    }
    let d = &final_scene["dimensions"][0];
    for end in ["a", "b"] {
        for key in ["path", "edge", "end", "proto"] {
            assert_eq!(
                d["anchors"][end][key],
                old["dimensions"][0]["anchors"][end][key]
            );
        }
    }
    assert_eq!(d["anchors"]["b"]["local"][0], 2.5);
    assert_eq!(d["a"][0], 3.0);
    assert_eq!(d["b"][0], 5.5);
    let result = run(
        &mut doc,
        "query",
        json!([{"op":"read_meshes","targets":[child(0),child(1)],"with_attributes":true}]),
    );
    let attr = &result["results"][0]["attributes"][0]["faces"][0];
    assert_eq!(attr["material"], "Brick");
    assert_eq!(attr["back_material"], "Plaster");
    assert_eq!(attr["layer"], "Finish");
    let after = doc.export_fm();
    for (action, expected) in [("undo", &before), ("redo", &after)] {
        let reply = run(&mut doc, action, json!([]));
        assert_eq!(reply["ok"], true);
        assert_eq!(doc.export_fm(), *expected);
        assert!(!doc.can_revise_motion());
    }
    let reopened = Document::from_fm(&after).unwrap();
    assert!(!reopened.can_revise_motion());
    assert_eq!(reopened.export_fm(), after);
}

#[test]
fn division_retype_rechecks_the_nested_occurrence_count_scope_and_anchors() {
    use formo_api::{Action, ComponentScope, Request, SnapFeature::Edge, Step, Target};
    use formo_core::model::ProfileValue::Division;
    for embedded_only in [false, true] {
        let mut doc = Document::default();
        let created = run(
            &mut doc,
            "apply",
            json!([
                {"op":"define_material","name":"Brick","rgb":[160,70,30]},
                {"op":"define_material","name":"Plaster","rgb":[210,200,190]},
                {"op":"define_layer","name":"Finish"},
                {"op":"build_mesh","as":"panel","attributes":{"faces":[{"face":0,"layer":"Finish","material":"Brick","back_material":"Plaster"}]},
                 "mesh":{"points":[[0,0,0],[2000,0,0],[2000,2000,0],[0,2000,0]],"faces":[[[0,1,2,3]]]}},
                {"op":"make_component","target":{"ref":"panel"}},
                {"op":"place_assembly","name":"Room","children":[
                    {"op":"instance","target":{"ref":"panel"},"origin":[3000,0,0]},
                    {"op":"instance","target":{"ref":"panel"},"origin":[6000,0,0]}
                ]}
            ]),
        );
        assert_eq!(created["ok"], true, "{created}");
        let scene = |raw: &[u8]| serde_json::from_slice::<Value>(raw).unwrap()["scene"].clone();
        let groups = &scene(&doc.export_fm())["groups"];
        if embedded_only {
            let reply = run(
                &mut doc,
                "apply",
                json!([{"op":"make_unique","target":{"id":groups[0]["uid"]}}]),
            );
            assert_eq!(reply["ok"], true, "{reply}");
        }
        let child =
            |i: usize| json!({"root_id":groups[1]["uid"],"path":[groups[1]["children"][i]["uid"]]});
        let other = run(
            &mut doc,
            "query",
            json!([{"op":"read_meshes","targets":[child(0)]}]),
        );
        let observed = &other["results"][0]["instances"][0]["handle"];
        let dim = run(
            &mut doc,
            "apply",
            json!([{"op":"add_dimension","target":child(0),"binding":{"kind":"vertices",
            "expected":observed,"vertices":[0,1]},"offset":[0,100,0]}]),
        );
        assert_eq!(dim["ok"], true, "{dim}");
        doc.set_undo_limit(1);
        let before = doc.export_fm();
        let count = if embedded_only { 2 } else { 3 };
        let base = doc.status().revision;
        let target: Target = serde_json::from_value(child(1)).unwrap();
        let ends = |x, y| [([7., 0., 0.], Edge), ([x, y, 0.], Edge)];
        let (handle, edit) = doc
            .resolve_division(&base, target.clone(), &[0], ends(7., 2.))
            .unwrap();
        let path = handle.path.clone();
        let mut cut = Request::new(Action::Apply);
        cut.base = Some(base.clone());
        cut.steps.push(Step::EditTopology {
            target,
            scope: Some(ComponentScope::Definition { expected: count }),
            expected: Some(handle),
            edit,
        });
        let denied = doc.execute_family_gesture(Access::READ, &path, cut.clone());
        assert!(!denied.ok && denied.events.is_empty());
        assert_eq!(doc.export_fm(), before);
        let first = doc.execute_family_gesture(Access::OWNER, &path, cut);
        assert!(first.ok, "{:?}", first.error);
        let initial = doc.export_fm();
        let other_path: Vec<String> = serde_json::from_value(observed["path"].clone()).unwrap();
        let value = |x, y| Division {
            faces: vec![0],
            ends: ends(x, y),
        };
        for failed in [
            doc.revise_profile(&first.revision, &path, value(7.5, 2.)),
            doc.revise_family_division(&base, &path, count, value(7.5, 2.)),
            doc.revise_family_division(&first.revision, &path, count - 1, value(7.5, 2.)),
            doc.revise_family_division(&first.revision, &other_path, count, value(7.5, 2.)),
            doc.revise_family_division(&first.revision, &path, count, value(7.5, 1.)),
        ] {
            assert!(!failed.ok && failed.events.is_empty());
        }
        assert_eq!(doc.export_fm(), initial);
        assert_eq!(doc.status().revision, first.revision);
        let mut base = first.revision;
        for x in [7.5, 6.75] {
            let revised = doc.revise_family_division(&base, &path, count, value(x, 2.));
            assert!(revised.ok, "{:?}", revised.error);
            assert_eq!(revised.events.len(), 1);
            assert_eq!(revised.events[0].changes, first.events[0].changes);
            base = revised.revision;
        }
        let after = doc.export_fm();
        assert_ne!(after, initial);
        let a = scene(&before);
        let b = scene(&after);
        for key in ["layers", "materials"] {
            assert_eq!(a[key], b[key]);
        }
        for key in ["a", "b"] {
            assert_eq!(a["dimensions"][0][key], b["dimensions"][0][key]);
            assert_eq!(b["dimensions"][0]["anchors"][key]["path"], observed["path"]);
        }
        let read = run(
            &mut doc,
            "query",
            json!([{"op":"read_meshes","targets":[child(0),child(1)],"with_attributes":true}]),
        );
        assert_eq!(read["ok"], true, "{read}");
        let attrs = read["results"][0]["attributes"].as_array().unwrap();
        assert!(!attrs.is_empty());
        for table in attrs {
            let faces = table["faces"].as_array().unwrap();
            assert_eq!(faces.len(), 2);
            for face in faces {
                assert_eq!(face["layer"], "Finish");
                assert_eq!(face["material"], "Brick");
                assert_eq!(face["back_material"], "Plaster");
            }
        }
        assert_eq!(run(&mut doc, "undo", json!([]))["ok"], true);
        assert_eq!(doc.export_fm(), before);
        assert_eq!(run(&mut doc, "redo", json!([]))["ok"], true);
        assert_eq!(doc.export_fm(), after);
        assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    }
}

#[test]
fn member_paint_tracks_occurrences_without_geometry_or_motion() {
    use formo_api::EventTopic::{Materials, Objects};
    let mut doc = Document::default();
    let init = run(
        &mut doc,
        "apply",
        json!([
            {"op":"define_material","name":"Brick","rgb":[160,70,30]},
            {"op":"define_material","name":"Plaster","rgb":[210,200,190]},
            {"op":"define_material","name":"Blue","rgb":[26,43,200]},
            {"op":"define_layer","name":"Panels"},
            {"op":"build_mesh","as":"a","attributes":{"faces":[{"face":0,"layer":"Panels","material":"Brick","back_material":"Plaster"}]},
            "mesh":{"points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0]],"faces":[[[0,1,2,3]]]}},
            {"op":"make_component","target":{"ref":"a"}},
            {"op":"place_assembly","name":"Room","children":[
                {"op":"instance","target":{"ref":"a"},"origin":[2000,0,0]},
                {"op":"instance","target":{"ref":"a"},"origin":[4000,0,0]}
            ]}
        ]),
    );
    assert_eq!(init["ok"], true, "{init}");
    let scene = |doc: &Document| {
        serde_json::from_slice::<Value>(&doc.export_fm()).unwrap()["scene"].clone()
    };
    let groups = &scene(&doc)["groups"];
    let parent = &groups[1]["uid"];
    let child = |i: usize| json!({"root_id":parent,"path":[groups[1]["children"][i]["uid"]]});
    let read = run(
        &mut doc,
        "query",
        json!([{"op":"read_meshes","targets":[child(0)]}]),
    );
    let handle = &read["results"][0]["instances"][0]["handle"];
    let dim = run(
        &mut doc,
        "apply",
        json!([{"op":"add_dimension","target":child(0),"binding":{"kind":"vertices","expected":handle,"vertices":[0,1]},"offset":[0,100,0]}]),
    );
    assert_eq!(dim["ok"], true, "{dim}");
    let before = scene(&doc);
    let request = |doc: &Document, edit: Value| {
        serde_json::from_value(
            json!({"version":1,"action":"apply","base":doc.status().revision,"steps":[
                {"op":"edit_objects","targets":[child(0),child(1)],"edit":edit}
            ]}),
        )
        .unwrap()
    };
    let paint = json!({"op":"paint","material":"Blue"});
    let stale = request(&doc, paint.clone());
    let reply = doc.execute_gesture(request(&doc, paint.clone()));
    assert_eq!(reply.events.len(), 1, "{:?}", reply.error);
    let changes = &reply.events[0].changes;
    assert_eq!(changes.topics, [Objects, Materials]);
    assert_eq!(json!(changes.updated), json!([parent]));
    let members = changes.members.as_ref().unwrap();
    assert_eq!(json!(members.path), json!([parent]));
    assert_eq!(members.updated.len(), 2);
    assert_eq!(changes.definitions.len(), 1);
    let def = &changes.definitions[0];
    assert!(def.placement && !def.geometry && !def.membership);
    let painted = scene(&doc);
    assert_ne!(before, painted);
    for k in ["protos", "layers", "dimensions", "materials"] {
        assert_eq!(before[k], painted[k]);
    }
    assert_eq!(before["groups"][0], painted["groups"][0]);
    assert!(doc.execute_gesture(stale).events.is_empty());
    assert_eq!(scene(&doc), painted);
    for (action, expected) in [("undo", &before), ("redo", &painted)] {
        let r = run(&mut doc, action, json!([]));
        assert_eq!(r["events"].as_array().unwrap().len(), 1);
        assert_eq!(&scene(&doc), expected);
    }
    let mut doc = Document::from_fm(&doc.export_fm()).unwrap();
    let rename = json!({"op":"rename","names":["Panel B","Panel A"]});
    for invalid in [
        json!({"op":"rename","names":["Panel A"]}),
        json!({"op":"rename","names":["Panel A"," "]}),
        json!({"op":"rename","names":["Panel A","W".repeat(121)]}),
        json!({"op":"set_locked","locked":false}),
    ] {
        let prior = doc.status().revision;
        let reply = doc.execute_gesture(request(&doc, invalid));
        assert!(reply.error.is_some() && reply.events.is_empty());
        assert_eq!(doc.status().revision, prior);
        assert_eq!(scene(&doc), painted);
    }
    let mut reversed: formo_api::Request = request(&doc, rename.clone());
    let formo_api::Step::EditObjects {
        targets: formo_api::EditTargets::Items(items),
        ..
    } = &mut reversed.steps[0]
    else {
        unreachable!()
    };
    items.reverse();
    let reply = doc.execute_gesture(reversed);
    assert_eq!(reply.events.len(), 1, "{:?}", reply.error);
    assert_eq!(reply.events[0].changes.topics, [Objects]);
    let renamed = scene(&doc);
    assert_eq!(renamed["groups"][1]["children"][0]["name"], "Panel A");
    assert_eq!(renamed["groups"][1]["children"][1]["name"], "Panel B");
    let lock = json!({"op":"set_locked","locked":true});
    let unlock = json!({"op":"set_locked","locked":false});
    let reply = doc.execute_gesture(request(&doc, lock.clone()));
    assert_eq!(reply.events.len(), 1, "{:?}", reply.error);
    assert_eq!(
        reply.events[0].changes.topics,
        [
            Objects,
            formo_api::EventTopic::Placements,
            formo_api::EventTopic::Dimensions
        ]
    );
    let locked = scene(&doc);
    for key in ["dimensions", "protos", "materials", "layers"] {
        assert_eq!(locked[key], painted[key]);
    }
    assert_eq!(locked["groups"][0], painted["groups"][0]);
    let mut reopened = Document::from_fm(&doc.export_fm()).unwrap();
    for edit in [rename, paint.clone(), lock] {
        let reply = reopened.execute_gesture(request(&reopened, edit));
        assert!(reply.error.is_some() && reply.events.is_empty());
        assert_eq!(scene(&reopened), locked);
    }
    let reply = reopened.execute_gesture(request(&reopened, unlock));
    assert_eq!(reply.events.len(), 1, "{:?}", reply.error);
    assert_eq!(scene(&reopened), renamed);
    for expected in [&renamed, &painted] {
        let r = run(&mut doc, "undo", json!([]));
        assert_eq!(r["events"].as_array().unwrap().len(), 1);
        assert_eq!(&scene(&doc), expected);
    }
    let layer = json!({"op":"assign_layer","layer":"Panels"});
    let mut wrong: formo_api::Request = request(&doc, layer.clone());
    wrong.steps.insert(
        0,
        formo_api::Step::DefineLayer {
            name: "Other".into(),
        },
    );
    assert!(doc.execute_gesture(wrong).events.is_empty());
    assert_eq!(scene(&doc), painted);
    let reply = doc.execute_gesture(request(&doc, layer.clone()));
    assert_eq!(reply.events.len(), 1, "{:?}", reply.error);
    let changed = &reply.events[0].changes;
    // A layer assignment also invalidates visibility of anchored dimensions.
    assert_eq!(
        changed.topics,
        [
            Objects,
            formo_api::EventTopic::Layers,
            formo_api::EventTopic::Dimensions
        ]
    );
    assert_eq!(changed.members.as_ref().unwrap().updated.len(), 2);
    assert_eq!(changed.definitions.len(), 1);
    let layered = scene(&doc);
    for k in ["protos", "materials", "dimensions", "layers"] {
        assert_eq!(layered[k], painted[k]);
    }
    assert_eq!(layered["groups"][0], painted["groups"][0]);
    assert_ne!(layered, painted);
    for (action, expected) in [("undo", &painted), ("redo", &layered), ("undo", &painted)] {
        let r = run(&mut doc, action, json!([]));
        assert_eq!(r["events"].as_array().unwrap().len(), 1);
        assert_eq!(&scene(&doc), expected);
    }
    for protection in [json!({"visible":false}), json!({"locked":true})] {
        let mut flag = protection;
        flag["op"] = json!("set_layer_state");
        flag["name"] = json!("Panels");
        let r = run(&mut doc, "apply", json!([flag]));
        assert_eq!(r["ok"], true, "{r}");
        let prior = scene(&doc);
        let reply = doc.execute_gesture(request(&doc, layer.clone()));
        assert!(reply.events.is_empty() && reply.error.is_some());
        assert_eq!(scene(&doc), prior);
        run(&mut doc, "undo", json!([]));
        assert_eq!(scene(&doc), painted);
    }
    let clear = doc.execute_gesture(request(&doc, json!({"op":"clear_paint"})));
    assert_eq!(clear.events.len(), 1);
    assert_eq!(scene(&doc), before);
    for op in ["set_locked", "set_hidden"] {
        let edit = if op == "set_locked" {
            json!({"op":op,"locked":true})
        } else {
            json!({"op":op,"hidden":true})
        };
        let a = run(
            &mut doc,
            "apply",
            json!([{"op":"edit_objects","targets":[{"id":parent}],"edit":edit}]),
        );
        assert_eq!(a["ok"], true, "{a}");
        let protected = scene(&doc);
        let reply = doc.execute_gesture(request(&doc, paint.clone()));
        assert!(reply.events.is_empty() && reply.error.is_some());
        assert_eq!(scene(&doc), protected);
        run(&mut doc, "undo", json!([]));
        assert_eq!(scene(&doc), before);
    }
}

#[test]
fn confirmed_nested_family_checks_every_path_and_history() {
    for embedded_only in [false, true] {
        let mut doc = Document::default();
        let created = run(
            &mut doc,
            "apply",
            json!([
                {"op":"rectangle","as":"a","size":[1000,1000]},
                {"op":"make_component","target":{"ref":"a"}},
                {"op":"place_assembly","name":"Room","children":[
                    {"op":"instance","target":{"ref":"a"},"origin":[2000,0,0]},
                    {"op":"instance","target":{"ref":"a"},"origin":[4000,0,0]}
                ]}
            ]),
        );
        assert_eq!(created["ok"], true, "{created}");
        let file: Value = serde_json::from_slice(&doc.export_fm()).unwrap();
        let groups = &file["scene"]["groups"];
        let owner = json!({"id":groups[0]["uid"]});
        if embedded_only {
            let reply = run(
                &mut doc,
                "apply",
                json!([{"op":"make_unique","target":owner}]),
            );
            assert_eq!(reply["ok"], true, "{reply}");
        }
        let count = if embedded_only { 2 } else { 3 };
        let child =
            |i: usize| json!({"root_id":groups[1]["uid"],"path":[groups[1]["children"][i]["uid"]]});
        let target = child(1);
        let other = run(
            &mut doc,
            "query",
            json!([{"op":"read_meshes","targets":[child(0)]}]),
        );
        let observed = &other["results"][0]["instances"][0]["handle"];
        let a = run(
            &mut doc,
            "apply",
            json!([{"op":"add_dimension","target":child(0),"binding":{"kind":"vertices","expected":observed,"vertices":[0,1]},"offset":[0,100,0]}]),
        );
        assert_eq!(a["ok"], true, "{a}");
        let original = doc.export_fm();
        let base = doc.status().revision;
        let read = json!({"op":"read_meshes","targets":[target]});
        let query = run(&mut doc, "query", json!([read]));
        let handle = &query["results"][0]["instances"][0]["handle"];
        let path: Vec<String> = serde_json::from_value(handle["path"].clone()).unwrap();
        let step = json!({"op":"edit_topology","target":target,"expected":handle,
            "scope":{"kind":"definition","expected":count},
            "edit":{"kind":"split_edge","edge":0,"parameter":0.5}});
        let request = |s: Value| {
            serde_json::from_value(
                json!({"version":1,"unit":"mm","action":"apply","base":base,"steps":[s]}),
            )
            .unwrap()
        };
        assert_eq!(run(&mut doc, "apply", json!([step]))["ok"], false);
        for bad in 0..3 {
            let mut change = step.clone();
            let mut ids = path.clone();
            match bad {
                0 => change["scope"]["expected"] = json!(count - 1),
                1 => change["target"] = child(0),
                _ => ids.pop().map(|_| ()).unwrap(),
            }
            let r = doc.execute_family_gesture(Access::OWNER, &ids, request(change));
            assert!(!r.ok && r.events.is_empty());
            assert_eq!(doc.status().revision, base);
            assert_eq!(doc.export_fm(), original);
        }
        for lock in [true, false] {
            let mut frozen = Document::from_fm(&original).unwrap();
            let guard = if lock {
                json!({"op":"set_locked","locked":true})
            } else {
                json!({"op":"set_hidden","hidden":true})
            };
            let r = run(
                &mut frozen,
                "apply",
                json!([{"op":"edit_objects","targets":[{"id":groups[1]["uid"]}],"edit":guard}]),
            );
            assert_eq!(r["ok"], true, "{r}");
            let before = frozen.export_fm();
            let q = run(&mut frozen, "query", json!([read]));
            let mut req = request(step.clone());
            req.base = Some(frozen.status().revision);
            let mut raw = json!(req);
            raw["steps"][0]["expected"] = q["results"][0]["instances"][0]["handle"].clone();
            let refused = frozen.execute_family_gesture(
                Access::OWNER,
                &path,
                serde_json::from_value(raw).unwrap(),
            );
            assert_eq!(refused.error.unwrap().code, "locked");
            assert_eq!(frozen.export_fm(), before);
        }
        let mut erase = step.clone();
        erase["edit"] = json!({"kind":"erase_elements","elements":[{"kind":"vertex","index":0}],"keep_shared":false});
        for remove in [false, true] {
            let denied = doc.execute_family_gesture(
                Access {
                    remove,
                    ..Access::OWNER
                },
                &path,
                request(erase.clone()),
            );
            assert!(!denied.ok && denied.events.is_empty(), "{:?}", denied.error);
            if remove {
                assert_eq!(denied.error.unwrap().code, "protected_mesh");
            }
            assert_eq!(doc.export_fm(), original);
        }
        let reply = doc.execute_family_gesture(Access::OWNER, &path, request(step.clone()));
        assert!(reply.ok, "{:?}", reply.error);
        assert_eq!(reply.events.len(), 1);
        let changes = &reply.events[0].changes;
        assert_eq!(changes.updated.len(), count - 1);
        assert_eq!(changes.definitions.len(), usize::from(!embedded_only));
        if !embedded_only {
            assert!(changes.definitions[0].geometry && !changes.definitions[0].membership);
        }
        let saved = doc.export_fm();
        let stale = doc.execute_family_gesture(Access::OWNER, &path, request(step.clone()));
        assert!(!stale.ok && stale.events.is_empty());
        assert_eq!(doc.export_fm(), saved);
        assert_eq!(run(&mut doc, "undo", json!([]))["ok"], true);
        assert_eq!(doc.export_fm(), original);
        assert_eq!(run(&mut doc, "redo", json!([]))["ok"], true);
        assert_eq!(doc.export_fm(), saved);
        let mut reopened = Document::from_fm(&saved).unwrap();
        assert_eq!(reopened.export_fm(), saved);
        for (i, to) in [owner, child(0), child(1)].iter().enumerate() {
            let q = run(
                &mut reopened,
                "query",
                json!([{"op":"measure","target":to}]),
            );
            assert_eq!(
                q["results"][0]["geometry"]["edges"],
                if embedded_only && i == 0 { 4 } else { 5 }
            );
        }
    }
}

#[test]
fn paths_read_local_meshes_in_the_current_world_frame() {
    let (mut doc, steps) = fixture();
    let original = doc.export_fm();
    let result = run(&mut doc, "query", steps.clone());
    assert_eq!(result["ok"], true, "{:?}", result["error"]);
    let rows = &result["results"];
    assert_eq!(rows[0]["geometry"]["faces"], 18);
    assert_eq!(rows[0]["id"], "0200000000000002");
    let tip = &rows[1]["object"];
    assert_eq!(tip["editable"], false);
    assert_eq!(tip["translation"], json!([11., 15., 6.5]));
    assert_eq!(rows[2]["geometry"]["faces"], 6);
    assert_eq!(rows[2]["geometry"]["bounds"][1], json!([11., 15.5, 6.75]));
    assert_eq!(rows[4]["total"], 12);
    assert_eq!(rows[5]["sources"], 1);
    assert_eq!(rows[5]["solids"], 2);
    assert_eq!(doc.export_fm(), original);
    let edit = json!({"op":"translate","target":{"id":"0100000000000001"},"delta":[1000,0,0]});
    let moved = run(
        &mut doc,
        "apply",
        json!([steps[1], edit, steps[1], steps[2], steps[3]]),
    );
    assert_eq!(moved["results"][0], rows[1]);
    assert_eq!(
        moved["results"][2]["object"]["translation"],
        json!([12., 15., 6.5])
    );
    assert_eq!(
        moved["results"][3]["geometry"]["bounds"][1],
        json!([12., 15.5, 6.75])
    );
    assert_eq!(moved["results"][4], rows[3]);
    let saved = doc.export_fm();
    let mut reopened = Document::from_fm(&saved).unwrap();
    assert_eq!(
        run(&mut reopened, "query", steps.clone())["results"][1],
        moved["results"][2]
    );
    assert_eq!(run(&mut doc, "undo", json!([]))["ok"], true);
    assert_eq!(doc.export_fm(), original);
    assert_eq!(run(&mut doc, "query", steps)["results"], *rows);
}

#[test]
fn paths_cannot_change_owners_or_escape_the_parent() {
    let (mut doc, steps) = fixture();
    let target = steps[1]["target"].clone();
    let root = json!({"id":target["root_id"]});
    let edit = json!({"op":"rename","target":root,"name":"pending"});
    let original = doc.export_fm();
    for (invalid, code) in [
        (json!({"op":"make_component","target":target}), "read_only"),
        (
            json!({"op":"instance","target":target,"origin":[0,0,0]}),
            "read_only",
        ),
        (
            json!({"op":"edit_objects","targets":[target],"edit":{"op":"set_locked","locked":false}}),
            "read_only",
        ),
        (
            json!({"op":"rename","target":{"id":"0302000000000003"},"name":"hidden"}),
            "not_found",
        ),
        (
            json!({"op":"get","target":{"root_id":target["root_id"],"path":[]}}),
            "limit",
        ),
        (
            json!({"op":"inspect","target":steps[0]["target"]}),
            "placement",
        ),
        (
            json!({"op":"measure","target":{"root_id":target["root_id"],"path":["0200000000000001","0302000000000003"]}}),
            "not_found",
        ),
        (
            json!({"op":"get","target":{"root_id":target["root_id"],"path":["preview:child:2"]}}),
            "id",
        ),
        (
            json!({"op":"summarize_objects","targets":[target,target]}),
            "duplicate_target",
        ),
    ] {
        let reply = run(&mut doc, "apply", json!([edit, steps[3], invalid]));
        assert_eq!(reply["error"]["code"], code, "{reply:?}");
        assert_eq!(reply["error"]["step"], 2);
        assert_eq!(reply["events"], json!([]));
        assert_eq!(reply["results"], json!([]));
        assert_eq!(doc.export_fm(), original);
    }
}

#[test]
fn nested_leaf_split_checks_the_handle_and_replays_with_the_same_file_data() {
    let mut file: Value =
        serde_json::from_slice(include_bytes!("../../../examples/model/assembly.fm")).unwrap();
    let outer = &mut file["scene"]["groups"][0];
    outer["children"].as_array_mut().unwrap().truncate(1);
    let floor = &mut outer["children"][0];
    floor["component"] = json!(false);
    floor["children"].as_array_mut().unwrap().truncate(1);
    floor["children"][0]["component"] = json!(false);
    let mut doc = Document::from_fm(&serde_json::to_vec(&file).unwrap()).unwrap();
    let original = doc.export_fm();
    let target = json!({"root_id":"0100000000000001",
        "path":["0200000000000001","0301000000000001"]});
    let read = json!({"op":"read_meshes","targets":[target]});
    let before = run(&mut doc, "query", json!([read]));
    let handle = &before["results"][0]["instances"][0]["handle"];
    let split = json!({"op":"edit_topology","target":target,"expected":handle,
        "edit":{"kind":"split_edge","edge":0,"parameter":0.5}});
    let invalid = run(&mut doc, "apply", json!([split, read, split]));
    assert_eq!(invalid["error"]["code"], "conflict", "{invalid:?}");
    assert_eq!(invalid["error"]["step"], 2);
    assert_eq!(invalid["events"], json!([]));
    assert_eq!(doc.export_fm(), original);
    let applied = run(
        &mut doc,
        "apply",
        json!([split, read, {"op":"measure","target":target}]),
    );
    assert_eq!(applied["ok"], true, "{:?}", applied["error"]);
    let after = &applied["results"][1];
    assert_eq!(
        after["definitions"][0]["points"].as_array().unwrap().len(),
        9
    );
    assert_eq!(
        after["instances"][0]["handle"],
        applied["results"][0]["handle"]
    );
    assert_eq!(applied["results"][2]["geometry"]["edges"], 13);
    assert_eq!(
        applied["events"][0]["changes"]["updated"],
        json!([target["root_id"]])
    );
    let saved = doc.export_fm();
    let mut reopened = Document::from_fm(&saved).unwrap();
    assert_eq!(
        run(&mut reopened, "query", json!([read]))["results"][0],
        *after
    );
    assert_eq!(run(&mut doc, "undo", json!([]))["ok"], true);
    assert_eq!(doc.export_fm(), original);
    assert_eq!(run(&mut doc, "redo", json!([]))["ok"], true);
    assert_eq!(doc.export_fm(), saved);
}

#[test]
fn successive_private_edits_promote_the_first_remaining_member_reversibly() {
    let mut file: Value =
        serde_json::from_slice(include_bytes!("../../../examples/model/assembly.fm")).unwrap();
    let outer = &mut file["scene"]["groups"][0];
    outer["children"].as_array_mut().unwrap().truncate(1);
    outer["children"][0]["component"] = json!(false);
    // The example hides the second column. All three are edit targets here.
    outer["children"][0]["children"][1]
        .as_object_mut()
        .unwrap()
        .remove("hidden");
    let targets: Vec<_> = (1..=3)
        .map(|i| {
            json!({"root_id":outer["uid"],
        "path":[outer["children"][0]["uid"], format!("0301{i:012x}")]})
        })
        .collect();
    let read = json!({"op":"read_meshes","targets":targets});
    let mut doc = Document::from_fm(&serde_json::to_vec(&file).unwrap()).unwrap();
    let mut images = vec![doc.export_fm()];
    for (i, definitions) in [(0, 2), (1, 3), (0, 3), (2, 3)] {
        let old = run(&mut doc, "query", json!([read]));
        let before = &old["results"][0]["instances"];
        let step = json!({"op":"edit_topology","target":targets[i],"expected":before[i]["handle"],
            "scope":{"kind":"instance"},"edit":{"kind":"split_edge","edge":0,"parameter":0.5}});
        let made = run(&mut doc, "apply", json!([step, read]));
        assert_eq!(made["ok"], true, "{:?}", made["error"]);
        let after = &made["results"][1];
        assert_eq!(after["definitions"].as_array().unwrap().len(), definitions);
        for j in 0..targets.len() {
            assert_eq!(
                after["instances"][j]["handle"] == before[j]["handle"],
                i != j
            );
        }
        let saved = doc.export_fm();
        let mut reopened = Document::from_fm(&saved).unwrap();
        assert_eq!(
            run(&mut reopened, "query", json!([read]))["results"][0],
            *after
        );
        assert_eq!(run(&mut doc, "query", json!([read]))["results"][0], *after);
        images.push(saved);
    }
    for image in images.iter().rev().skip(1) {
        assert_eq!(run(&mut doc, "undo", json!([]))["ok"], true);
        assert_eq!(&doc.export_fm(), image);
    }
    for image in images.iter().skip(1) {
        assert_eq!(run(&mut doc, "redo", json!([]))["ok"], true);
        assert_eq!(&doc.export_fm(), image);
    }
}

#[test]
fn a_subtree_summary_matches_explicit_addresses_and_preserves_the_file() {
    let (mut doc, _) = fixture();
    let before = doc.export_fm();
    let plan: Value = serde_json::from_str(include_str!(
        "../../../examples/model/summarize-assembly.json"
    ))
    .unwrap();
    let reply = run(&mut doc, "query", plan["steps"].clone());
    assert_eq!(reply["ok"], true, "{reply:?}");
    let floors = 1..=2;
    let targets: Vec<_> = floors
        .flat_map(|i| {
            (1..=3).map(move |j| {
                json!({
                    "root_id":"0100000000000001",
                    "path":[format!("02{i:014x}"),format!("03{i:02x}{j:012x}")]
                })
            })
        })
        .collect();
    let explicit = run(
        &mut doc,
        "query",
        json!([
            {"op":"summarize_objects","targets":targets},
            {"op":"summarize_objects","targets":&targets[3..]}
        ]),
    );
    assert_eq!(reply, explicit);
    assert_eq!(reply["results"][0]["placements"], 6);
    assert_eq!(reply["results"][1]["solids"], 3);
    assert_eq!(doc.export_fm(), before);
}

#[test]
fn summarize_unpublished_tree_in_preview_and_after_reopening() {
    let mut doc = Document::default();
    let empty = doc.export_fm();
    let mut plan: Value =
        serde_json::from_str(include_str!("../../../examples/model/place-assembly.json")).unwrap();
    plan["steps"].as_array_mut().unwrap().push(json!({
        "op":"summarize_assembly","target":{"ref":"building"}
    }));
    let dry = run(&mut doc, "preview", plan["steps"].clone());
    assert_eq!(dry["ok"], true, "{dry:?}");
    assert_eq!(doc.export_fm(), empty);
    let applied = run(&mut doc, "apply", plan["steps"].clone());
    let summary = &applied["results"][10];
    assert_eq!(*summary, dry["results"][10]);
    assert_eq!(summary["geometry"], applied["results"][9]["geometry"]);
    assert_eq!(summary["placements"], 3);
    assert_eq!(summary["area_m2"], 66.);
    assert_eq!(summary["volume_m3"], 18.);
    let final_file = doc.export_fm();
    let mut reopened = Document::from_fm(&final_file).unwrap();
    let id = &applied["results"][5]["object"]["id"];
    let read = json!({"op":"summarize_assembly","target":{"id":id}});
    assert_eq!(
        run(&mut reopened, "query", json!([read]))["results"][0],
        *summary
    );
    assert_eq!(run(&mut doc, "undo", json!([]))["ok"], true);
    assert_eq!(doc.export_fm(), empty);
    assert_eq!(run(&mut doc, "redo", json!([]))["ok"], true);
    assert_eq!(doc.export_fm(), final_file);
}
