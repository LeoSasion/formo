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
