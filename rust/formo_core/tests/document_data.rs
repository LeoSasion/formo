// SPDX-License-Identifier: GPL-3.0-or-later
use formo_api::{Reply, MAX_DOCUMENT_DATA_BYTES, MAX_DOCUMENT_DATA_PLUGINS};
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

fn request(doc: &mut Document, access: Access, action: &str, steps: Value) -> Reply {
    let body = json!({"version":1, "action":action, "base":doc.status().revision, "steps":steps});
    doc.execute_json(access, &serde_json::to_vec(&body).unwrap())
}

fn run(doc: &mut Document, action: &str, steps: Value) -> Reply {
    let r = request(doc, Access::OWNER, action, steps);
    assert!(r.ok, "{:?}", r.error);
    r
}

fn put(plugin: &str, value: Value) -> Value {
    json!({"op":"set_document_data", "plugin": plugin, "value":value})
}
fn get(plugin: &str) -> Value {
    json!({"op":"get_document_data", "plugin":plugin})
}

#[test]
fn staged_updates_replay_one_history_entry_and_one_event_without_values() {
    let mut doc = Document::default();
    let empty = doc.export_fm();
    let origin = doc.status().revision;
    let k = "org.levels";
    let payload = json!({"levels":[{"name":"图纸 α / 1","elevation_mm":-0.125}],
        "bool":false,"tags":[null,2,9007199254740991_i64],"edges":[[1,2]],"_njb":0});
    let steps = json!([
        get(k), put(k,json!("intermediate")), get(k),
        {"op":"box","size":[0.3,0.6,2.8]}, put(k,payload.clone()), get(k),
        put("org.levels.foo",json!(true)), get("org.levels.foo")
    ]);
    let preview = request(&mut doc, Access::READ, "preview", steps.clone());
    assert!(preview.ok && preview.events.is_empty());
    assert_eq!(doc.export_fm(), empty);
    assert!(run(&mut doc, "validate", steps.clone()).results.is_empty());
    let reply = run(&mut doc, "apply", steps);
    assert_eq!(reply.events.len(), 1);
    let changes = &reply.events[0].changes;
    assert_eq!(changes.document_data, [k, "org.levels.foo"]);
    assert_eq!(changes.created.len(), 1);
    assert_eq!(json!(reply.results[0])["value"], Value::Null);
    assert_eq!(json!(reply.results[2])["value"], "intermediate");
    assert_eq!(json!(reply.results[5])["value"], payload);
    assert_eq!(json!(reply.results[7])["value"], true);
    assert_eq!(preview.results[5], reply.results[5]);
    let applied = doc.export_fm();
    let mut restored = Document::from_fm(&applied).unwrap();
    assert_eq!(restored.export_fm(), applied);
    let result = request(&mut restored, Access::READ, "query", json!([get(k)]));
    assert_eq!(json!(result.results[0])["value"], payload);
    assert!(!request(&mut restored, Access::OWNER, "undo", json!([])).ok);
    for _ in 0..3 {
        let u = run(&mut doc, "undo", json!([]));
        assert_eq!(u.events[0].changes.document_data, changes.document_data);
        assert_eq!(doc.export_fm(), empty);
        assert_eq!(run(&mut doc, "redo", json!([])).events[0].changes, *changes);
        assert_eq!(doc.export_fm(), applied);
    }
    let events = run(
        &mut doc,
        "query",
        json!([{"op":"changes_since","since":origin}]),
    );
    assert_eq!(
        json!(events.results[0])["items"].as_array().unwrap().len(),
        7
    );
    assert!(!serde_json::to_string(&events.results)
        .unwrap()
        .contains("图纸"));
}

#[test]
fn overwrite_and_later_failure_preserve_original_payload_and_redo() {
    let mut doc = Document::default();
    let k = "xyz";
    run(&mut doc, "apply", json!([put(k, json!({"a":1}))]));
    let before = doc.export_fm();
    run(
        &mut doc,
        "apply",
        json!([put(k, json!([true])), put(k, json!([3, 2]))]),
    );
    let changed = doc.export_fm();
    run(&mut doc, "undo", json!([]));
    let rev = doc.status().revision;
    let failure = request(
        &mut doc,
        Access::OWNER,
        "apply",
        json!([
            put(k,json!(2)),{"op":"define_layer","name":"临时"},{"op":"get","target":{"id":"missing"}}
        ]),
    );
    assert!(!failure.ok && failure.events.is_empty() && failure.results.is_empty());
    assert_eq!(failure.revision, rev);
    assert_eq!(failure.error.unwrap().step, Some(2));
    assert_eq!(doc.export_fm(), before);
    run(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), changed);
    let mut reopened = Document::from_fm(&changed).unwrap();
    assert_eq!(
        json!(run(&mut reopened, "query", json!([get(k)])).results[0])["value"],
        json!([3, 2])
    );
}

#[test]
fn opaque_record_quotas_and_access_are_checked_before_publication() {
    let mut doc = Document::default();
    let original = doc.export_fm();
    let no_data = Access {
        resources: false,
        ..Access::OWNER
    };
    let single = json!([put("tests", json!(1))]);
    for (access, action, code) in [
        (no_data, "apply", "permission"),
        (Access::READ, "apply", "permission"),
        (Access::OWNER, "query", "read_only"),
    ] {
        let reply = request(&mut doc, access, action, single.clone());
        assert_eq!(reply.error.unwrap().code, code);
    }
    for owner in ["", "org..x", "a/b", "a:b", "a.b.", "一", &"x".repeat(49)] {
        for step in [get(owner), put(owner, json!(1))] {
            let reply = request(&mut doc, Access::OWNER, "preview", json!([step]));
            assert_eq!(reply.error.unwrap().code, "plugin_id");
        }
    }
    let mut deep = json!(true);
    for _ in 0..17 {
        deep = json!([deep]);
    }
    for v in [
        json!(null),
        json!(-9007199254740992_i64),
        json!(1.23e99),
        deep,
    ] {
        let reply = request(&mut doc, Access::OWNER, "apply", json!([put("a", v)]));
        assert_eq!(reply.error.unwrap().code, "document_data");
    }
    let too_big = "a".repeat(MAX_DOCUMENT_DATA_BYTES - 1);
    let reply = request(
        &mut doc,
        Access::OWNER,
        "apply",
        json!([put("x", json!(too_big))]),
    );
    assert_eq!(reply.error.unwrap().code, "limit");
    assert_eq!(doc.export_fm(), original);
    let value = "a".repeat(MAX_DOCUMENT_DATA_BYTES - 2);
    let stored = run(&mut doc, "apply", json!([put("x", json!(value))]));
    assert_eq!(json!(stored.results[0])["bytes"], MAX_DOCUMENT_DATA_BYTES);
    let mut calls = vec![get("x"); 16];
    assert_eq!(run(&mut doc, "query", json!(calls)).results.len(), 16);
    calls.push(get("x"));
    let reply = request(&mut doc, Access::READ, "query", json!(calls));
    assert!(reply.results.is_empty());
    let err = reply.error.unwrap();
    assert_eq!((err.code.as_str(), err.step), ("limit", Some(16)));
}

#[test]
fn bounded_new_owners_ignore_repeated_writes_and_existing_slots() {
    let mut doc = Document::default();
    let names: Vec<_> = (0..MAX_DOCUMENT_DATA_PLUGINS)
        .map(|i| format!("sample.{i}"))
        .collect();
    let mut batch: Vec<_> = names.iter().map(|k| put(k, json!(1))).collect();
    batch.push(put(&names[0], json!(2)));
    let reply = run(&mut doc, "apply", json!(batch));
    assert_eq!(reply.events[0].changes.document_data.len(), names.len());
    let full = doc.export_fm();
    let mut doc = Document::from_fm(&full).unwrap();
    let rejected = request(
        &mut doc,
        Access::OWNER,
        "apply",
        json!([put(&names[0], json!(4)), put("overflow", json!(5))]),
    );
    assert_eq!(rejected.error.unwrap().code, "limit");
    assert_eq!(doc.export_fm(), full);
    run(&mut doc, "apply", json!([put(&names[0], json!(5))]));
    run(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), full);
}

#[test]
fn native_open_never_absorbs_unversioned_or_invalid_records() {
    let mut doc = Document::default();
    run(&mut doc, "apply", json!([put("test", json!({"ok":true}))]));
    let text = String::from_utf8(doc.export_fm()).unwrap();
    for bad in [
        text.replace("formo.plugin.v1/test", "old_plugin"),
        text.replace("formo.plugin.v1/test", "formo.plugin.v1/a..b"),
        text.replace("{\"ok\":true}", "null"),
    ] {
        assert_ne!(bad, text);
        assert!(Document::from_fm(bad.as_bytes()).is_err());
    }
}
