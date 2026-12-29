// SPDX-License-Identifier: GPL-3.0-or-later
use formo_api::{EventEntry, EventSource};
use formo_core::model::{Access, Document, RequestControl};
use serde_json::{json, Value};

fn run(d: &mut Document, action: &str, steps: Value, remove: bool, ok: bool) {
    let data = d.export_fm();
    let status = d.status();
    let req = serde_json::from_value(
        json!({"version":1,"action":action,"unit":"mm","base":status.revision,"steps":steps}),
    )
    .unwrap();
    let reply = d.execute_from(
        Access {
            remove,
            ..Access::OWNER
        },
        req,
        &RequestControl::default(),
        &EventSource {
            entry: EventEntry::Workbench,
            ..Default::default()
        },
    );
    assert_eq!(reply.ok, ok, "{reply:?}");
    if !ok || action == "preview" {
        assert_eq!(status, d.status());
        assert_eq!(data, d.export_fm());
        assert!(reply.events.is_empty());
    } else {
        assert_eq!(reply.events.len(), 1);
        if steps
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["op"] == "edit_leader")
        {
            assert!(reply.events[0].changes.labels_changed);
        }
    }
}
fn label(text: &str) -> Value {
    json!([{"op":"edit_leader","edit":{"kind":"place","anchor":[500,1000,1000],"at":[1000,1000,2000],"text":text}}])
}
#[test]
fn layer_rename_changes_leader_reference_without_editing_text() {
    let mut d = Document::default();
    run(
        &mut d,
        "apply",
        json!([
            {"op":"define_layer","name":"Notes"},
            {"op":"activate_layer","name":"Notes"}
        ]),
        false,
        true,
    );
    run(&mut d, "apply", label("Notes"), false, true);
    let old = d.export_fm();
    run(
        &mut d,
        "apply",
        json!([
            {"op":"rename_layer","name":"Notes","new_name":"文字"}
        ]),
        false,
        true,
    );
    let new = d.export_fm();
    let saved = Document::from_fm(&new).unwrap();
    assert_eq!(saved.labels()[0].layer.as_deref(), Some("文字"));
    assert_eq!(saved.labels()[0].text, "Notes");
    run(&mut d, "undo", json!([]), false, true);
    assert_eq!(d.export_fm(), old);
    run(&mut d, "redo", json!([]), false, true);
    assert_eq!(d.export_fm(), new);
}

#[test]
fn leader_rows_move_offsets_only_and_reopen_with_one_step_undo() {
    let mut d = Document::default();
    run(
        &mut d,
        "apply",
        json!([{"op":"box","size":[2000,2000,1000]}, {"op":"define_layer","name":"标注"},{"op":"activate_layer","name":"标注"}]),
        false,
        true,
    );
    run(&mut d, "preview", label("Line 1\n二层"), false, true);
    run(&mut d, "apply", label("Line 1\n二层"), false, true);
    run(&mut d, "apply", label("B"), false, true);
    let before = d.export_fm();
    run(
        &mut d,
        "apply",
        json!([{"op":"edit_leader","edit":{"kind":"move","index":0,"delta":[-500,250,1000]}}]),
        false,
        true,
    );
    assert_eq!(d.labels()[0].anchor, [0.5, 1., 1.]);
    assert_eq!(d.labels()[0].position(), [0.5, 1.25, 3.]);
    assert_eq!(d.labels()[0].layer.as_deref(), Some("标注"));
    let moved = d.export_fm();
    run(&mut d, "undo", json!([]), false, true);
    assert_eq!(before, d.export_fm());
    run(&mut d, "redo", json!([]), false, true);
    assert_eq!(moved, d.export_fm());
    let mut loaded = Document::from_fm(&moved).unwrap();
    assert_eq!(loaded.labels(), d.labels());
    let edit = json!([{"op":"edit_leader","edit":{"kind":"text","index":0,"text":"改名"}}]);
    run(&mut loaded, "apply", edit.clone(), false, true);
    let edited = loaded.export_fm();
    let remove = json!([{"op":"edit_leader","edit":{"kind":"remove","index":0}}]);
    run(&mut loaded, "apply", remove.clone(), false, false);
    run(&mut loaded, "apply", remove.clone(), true, true);
    assert_eq!(loaded.labels()[0].text, "B");
    run(&mut loaded, "undo", json!([]), false, true);
    assert_eq!(loaded.export_fm(), edited);
    run(&mut loaded, "redo", json!([]), false, false);
    run(&mut loaded, "redo", json!([]), true, true);
    run(
        &mut loaded,
        "apply",
        json!([{"op":"set_layer_state","name":"标注","locked":true}]),
        false,
        true,
    );
    run(&mut loaded, "apply", edit, false, false);
    run(&mut loaded, "apply", remove, true, false);
}

#[test]
fn many_leaders_validate_every_target_and_reverse_in_one_step() {
    let mut d = Document::default();
    run(&mut d, "apply", label("A"), false, true);
    run(&mut d, "apply", label("B"), false, true);
    run(
        &mut d,
        "apply",
        json!([{"op":"define_layer","name":"Notes"},{"op":"activate_layer","name":"Notes"}]),
        false,
        true,
    );
    run(&mut d, "apply", label("C"), false, true);
    let shift = |indices: Value| json!([{"op":"edit_leader","edit":{"kind":"move_many","indices":indices,"delta":[250,-500,1000]}}]);
    let remove = |indices: Value| json!([{"op":"edit_leader","edit":{"kind":"remove_many","indices":indices}}]);
    for bad in [json!([]), json!([0, 0]), json!([0, 3])] {
        run(&mut d, "apply", shift(bad.clone()), false, false);
        run(&mut d, "apply", remove(bad), true, false);
    }
    let both = json!([2, 0]);
    let before = d.export_fm();
    run(&mut d, "preview", shift(both.clone()), false, true);
    run(&mut d, "apply", shift(both.clone()), false, true);
    for i in [0, 2] {
        assert_eq!(d.labels()[i].anchor, [0.5, 1., 1.]);
        assert_eq!(d.labels()[i].position(), [1.25, 0.5, 3.]);
    }
    assert_eq!(d.labels()[1].position(), [1., 1., 2.]);
    let moved = d.export_fm();
    run(&mut d, "undo", json!([]), false, true);
    assert_eq!(before, d.export_fm());
    run(&mut d, "redo", json!([]), false, true);
    assert_eq!(moved, d.export_fm());
    let mut d = Document::from_fm(&moved).unwrap();
    run(&mut d, "apply", remove(both.clone()), false, false);
    run(&mut d, "apply", remove(both.clone()), true, true);
    assert_eq!(d.labels().len(), 1);
    assert_eq!(d.labels()[0].text, "B");
    run(&mut d, "undo", json!([]), false, true);
    assert_eq!(moved, d.export_fm());
    run(&mut d, "redo", json!([]), false, false);
    run(&mut d, "redo", json!([]), true, true);
    run(&mut d, "undo", json!([]), false, true);
    assert_eq!(moved, d.export_fm());
    for state in [
        json!({"locked":true}),
        json!({"locked":false,"visible":false}),
    ] {
        let mut layer = state;
        layer["op"] = "set_layer_state".into();
        layer["name"] = "Notes".into();
        run(&mut d, "apply", json!([layer]), false, true);
        run(&mut d, "apply", shift(both.clone()), false, false);
        run(&mut d, "apply", remove(both.clone()), true, false);
    }
}

#[test]
fn mixed_leaders_are_one_exact_workbench_gesture() {
    let mut d = Document::default();
    run(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","size":[2000,2000]},
            {"op":"add_guide","point":[200,300,0]},
            {"op":"define_layer","name":"Notes"},
            {"op":"activate_layer","name":"Notes"}
        ]),
        false,
        true,
    );
    run(&mut d, "apply", label("North"), false, true);
    let scene: Value = serde_json::from_slice(&d.export_fm()).unwrap();
    let id = &scene["scene"]["groups"][0]["uid"];
    let object = json!({"op":"edit_objects","targets":[{"id":id}],"edit":{"op":"translate","delta":[500,0,0]}});
    let guide = json!({"op":"translate_guide","index":0,"copy":false,"delta":[500,0,0]});
    let shift =
        json!({"op":"edit_leader","edit":{"kind":"move_many","indices":[0],"delta":[500,0,0]}});
    let delete = json!([{"op":"remove_objects","ids":[id]},{"op":"remove_guides","indices":[0]},
        {"op":"edit_leader","edit":{"kind":"remove_many","indices":[0]}}]);
    let move_all = json!([object, guide, shift]);
    for steps in [move_all.clone(), delete.clone()] {
        let req = formo_api::Request::new(formo_api::Action::Apply);
        let req = formo_api::Request {
            base: Some(d.status().revision),
            steps: serde_json::from_value(steps).unwrap(),
            ..req
        };
        let before = d.export_fm();
        let access = Access {
            remove: true,
            ..Access::OWNER
        };
        assert!(!d.execute(access, req.clone()).ok);
        assert!(
            !d.execute_from(
                access,
                req,
                &RequestControl::default(),
                &EventSource {
                    entry: EventEntry::Workbench,
                    plugin_command: Some("sample.tool".into())
                }
            )
            .ok
        );
        assert_eq!(d.export_fm(), before);
    }
    let mut mismatch = guide.clone();
    mismatch["delta"][1] = json!(10);
    let mut copy = guide.clone();
    copy["copy"] = json!(true);
    for bad in [
        json!([object, shift, guide]),
        json!([guide, guide, shift]),
        json!([mismatch, shift]),
        json!([copy, shift]),
        json!([shift, shift]),
        json!([object, label("B")[0]]),
        json!([delete[2], delete[0]]),
        json!([delete[0], shift]),
        json!([guide, delete[2]]),
        json!([delete[0], delete[2], delete[2]]),
    ] {
        run(&mut d, "apply", bad, true, false);
    }
    let before = d.export_fm();
    run(&mut d, "preview", move_all.clone(), false, true);
    run(&mut d, "apply", move_all.clone(), false, true);
    assert_eq!(d.labels()[0].anchor, [0.5, 1., 1.]);
    assert_eq!(d.labels()[0].position(), [1.5, 1., 2.]);
    let moved = d.export_fm();
    run(&mut d, "undo", json!([]), false, true);
    assert_eq!(before, d.export_fm());
    run(&mut d, "redo", json!([]), false, true);
    assert_eq!(moved, d.export_fm());
    let mut d = Document::from_fm(&moved).unwrap();
    run(&mut d, "apply", delete.clone(), false, false);
    run(&mut d, "apply", delete.clone(), true, true);
    assert!(d.labels().is_empty());
    let gone = d.export_fm();
    run(&mut d, "undo", json!([]), false, true);
    assert_eq!(moved, d.export_fm());
    run(&mut d, "redo", json!([]), false, false);
    run(&mut d, "redo", json!([]), true, true);
    assert_eq!(gone, d.export_fm());
    run(&mut d, "undo", json!([]), false, true);
    run(
        &mut d,
        "apply",
        json!([{"op":"set_layer_state","name":"Notes","locked":true}]),
        false,
        true,
    );
    run(&mut d, "apply", move_all, false, false);
    run(&mut d, "apply", delete, true, false);
}

#[test]
fn no_blank_lossy_or_untrusted_labels() {
    let mut d = Document::default();
    run(&mut d, "apply", label("   \n"), false, false);
    run(&mut d, "apply", label(&"字".repeat(2049)), false, false);
    let mut bad = label("远");
    bad[0]["edit"]["anchor"] = json!([30000001, 1, 2]);
    run(&mut d, "apply", bad, false, false);
    let req = json!({"version":1,"action":"apply","unit":"mm","base":d.status().revision,"steps":label("A")});
    assert!(
        !d.execute(Access::OWNER, serde_json::from_value(req).unwrap())
            .ok
    );
    run(
        &mut d,
        "apply",
        json!([label("A")[0], label("B")[0]]),
        false,
        false,
    );
    assert!(d.labels().is_empty());
}

fn leader_motion_scene() -> (Document, Value) {
    let mut d = Document::default();
    run(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","size":[1000,1000]},
            {"op":"rectangle","origin":[4000,0,0],"size":[1000,1000],"as":"rotated"},
            {"op":"edit_objects","targets":[{"ref":"rotated"}],"edit":{
                "op":"rotate","axis":[0,0,1],"degrees":90,"pivot":[4000,0,0]}},
            {"op":"rectangle","origin":[6000,0,0],"size":[1000,1000],"as":"panel"},
            {"op":"make_component","target":{"ref":"panel"}},
            {"op":"instance","target":{"ref":"panel"},"origin":[9000,0,0]},
            {"op":"add_guide","point":[250,250,0]},
            {"op":"add_fixed_dimension","points":[[0,2000,0],[2000,2000,0]],"offset":[0,250,0]}
        ]),
        false,
        true,
    );
    let file: Value = serde_json::from_slice(&d.export_fm()).unwrap();
    let target = |i: usize| json!({"id":file["scene"]["groups"][i]["uid"]});
    run(
        &mut d,
        "apply",
        json!([{"op":"make_unique","target":target(3)}]),
        false,
        true,
    );
    run(&mut d, "apply", label("North"), false, true);
    let read = d.execute(Access::READ,serde_json::from_value(json!({
        "version":1,"action":"query","base":d.status().revision,"unit":"mm","steps":[{"op":"read_meshes","targets":[target(0),target(1)]}]
    })).unwrap());
    assert!(read.ok, "{read:?}");
    let query = json!(read);
    let instances = &query["results"][0]["instances"];
    let local = |i: usize, kind: &str, delta: [i32; 3]| {
        json!({"op":"edit_topology","target":target(i),
        "expected":instances[i]["handle"],"edit":{"kind":kind,"elements":[{"kind":"vertex","index":0}],"delta":delta}})
    };
    let delta = [250, 0, 0];
    let steps = json!([
        local(0,"move_elements",delta),
        local(1,"move_with_folds",[0,-250,0]),
        {"op":"edit_objects","targets":[target(3)],"edit":{"op":"translate","delta":delta}},
        {"op":"translate_guide","index":0,"copy":false,"delta":delta},
        {"op":"edit_dimension","edit":{"kind":"move","indices":[0],"delta":delta}},
        {"op":"edit_leader","edit":{"kind":"move_many","indices":[0],"delta":delta}}
    ]);
    (d, steps)
}

#[test]
fn mixed_leaders_move_loose_vertices_and_unique_component_in_one_world_gesture() {
    for many in [false, true] {
        let (mut d, steps) = leader_motion_scene();
        let before = d.export_fm();
        let old: Value = serde_json::from_slice(&before).unwrap();
        let chosen = if many {
            steps
        } else {
            json!([steps[0], steps[2], steps[5]])
        };
        run(&mut d, "preview", chosen.clone(), false, true);
        let motion = serde_json::from_value(
            json!({"version":1,"action":"apply","base":d.status().revision,
            "unit":"mm","steps":chosen}),
        )
        .unwrap();
        let moved = d.execute_gesture(motion);
        assert!(moved.ok && moved.events.len() == 1, "{moved:?}");
        assert!(moved.events[0].changes.labels_changed);
        assert_eq!(moved.events[0].changes.guides_changed, many);
        assert_eq!(d.labels()[0].anchor, [0.5, 1., 1.]);
        assert_eq!(d.labels()[0].position(), [1.25, 1., 2.]);
        let after = d.export_fm();
        let file: Value = serde_json::from_slice(&after).unwrap();
        let (scene, prior) = (&file["scene"], &old["scene"]);
        assert_ne!(scene["protos"][0], prior["protos"][0]);
        assert_eq!(scene["protos"][1] != prior["protos"][1], many);
        assert_eq!(scene["groups"][2], prior["groups"][2]);
        assert_ne!(scene["groups"][3], prior["groups"][3]);
        assert_eq!(scene["protos"][3], prior["protos"][3]);
        let dx = if many { 0.25 } else { 0. };
        assert_eq!(scene["guides"][0]["point"], json!([0.25 + dx, 0.25, 0.]));
        assert_eq!(scene["dimensions"][0]["a"], json!([dx, 2., 0.]));
        run(&mut d, "undo", json!([]), false, true);
        assert_eq!(d.export_fm(), before);
        run(&mut d, "redo", json!([]), false, true);
        assert_eq!(d.export_fm(), after);
        assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    }
}

#[test]
fn mixed_leaders_reject_conflicting_local_and_world_motion_or_untrusted_sources() {
    let (mut d, s) = leader_motion_scene();
    let status = d.status();
    let before = d.export_fm();
    let req: formo_api::Request = serde_json::from_value(json!({"version":1,"action":"apply",
        "base":status.revision,"unit":"mm","steps":s}))
    .unwrap();
    let workbench = |plugin_command| EventSource {
        entry: EventEntry::Workbench,
        plugin_command,
    };
    for reply in [
        d.execute(Access::OWNER, req.clone()),
        d.execute_from(
            Access::READ,
            req.clone(),
            &RequestControl::default(),
            &workbench(None),
        ),
        d.execute_from(
            Access::OWNER,
            req,
            &RequestControl::default(),
            &workbench(Some("sample.tool".into())),
        ),
    ] {
        assert!(!reply.ok && reply.events.is_empty(), "{reply:?}");
        assert_eq!(d.status(), status);
        assert_eq!(d.export_fm(), before);
    }
    for i in [0usize, 1, 2, 4, 5] {
        let mut bad = s.clone();
        // In the rotated placement even the correct world vector is wrong locally.
        bad[i]["edit"]["delta"] = if i == 1 {
            json!([250, 0, 0])
        } else {
            json!([251, 0, 0])
        };
        run(&mut d, "apply", bad, false, false);
    }
    for bad in [
        json!([s[0], s[0], s[2], s[5]]),
        json!([s[0], s[2], s[2], s[5]]),
        json!([s[2], s[0], s[5]]),
        json!([s[0], s[3], s[2], s[5]]),
        json!([s[0], s[2], s[5], s[4]]),
    ] {
        run(&mut d, "apply", bad, false, false);
    }
    for (path, bad_value) in [
        ("/0/expected", Value::Null),
        ("/0/expected", s[1]["expected"].clone()),
        ("/2/targets", json!([s[0]["target"]])),
        (
            "/2/targets",
            json!([s[2]["targets"][0], s[2]["targets"][0]]),
        ),
        ("/2/targets", json!([{"id":"missing"}])),
        ("/3/delta", json!([251, 0, 0])),
        ("/3/copy", json!(true)),
    ] {
        let mut bad = s.clone();
        *bad.pointer_mut(path).unwrap() = bad_value;
        run(&mut d, "apply", bad, false, false);
    }
}
