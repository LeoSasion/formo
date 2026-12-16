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

#[test]
fn bundle_shares_geometry_history_without_sharing_the_document_record() {
    let mut doc = Document::default();
    let empty = doc.export_fm();
    let owner = "org.levels";
    let root = json!({"type_key":"org.levels:plan","resource_id":"甲"});
    let mat = json!({"type_key":"org.levels:mat","resource_id":"stone","version":"1"});
    let layer = json!({"type_key":"org.levels:layer","resource_id":"A","version":"2026"});
    let wall = json!({"type_key":"org.levels:plan","resource_id":"甲","version":"原版"});
    let install = json!({"op":"put_resources","plugin":owner,"items":[
        {"ref":wall,"data_base64":"AP9h","dependencies":[layer,mat]},
        {"ref":mat,"data_base64":"YQ=="},
        {"ref":{"type_key":"org.levels:other","resource_id":"unrelated"},"data_base64":""},
        {"ref":layer,"data_base64":"AAE=","dependencies":[mat]}
    ]});
    let export = json!({"op":"export_resource_bundle","plugin":owner,"root":root});
    let page = json!({"op":"list_resources","plugin":owner,"type_key":"org.levels:plan","limit":1});
    let read = json!({"op":"get_resource","plugin":owner,"ref":root});
    let steps = json!([put(owner,json!("retained")), install,page,read,get(owner),export,
        {"op":"box","size":[1,1,1]}]);
    let limited = Access {
        resources: false,
        ..Access::OWNER
    };
    let reply = request(&mut doc, limited, "apply", json!([install]));
    assert_eq!(reply.error.unwrap().code, "permission");
    let preview = request(&mut doc, Access::READ, "preview", steps.clone());
    assert!(preview.ok, "{:?}", preview.error);
    assert!(run(&mut doc, "validate", steps.clone()).results.is_empty());
    assert_eq!(doc.export_fm(), empty);
    let applied = run(&mut doc, "apply", steps);
    assert_eq!(preview.results[..6], applied.results[..6]);
    let change = &applied.events[0].changes;
    assert_eq!(change.created.len(), 1);
    assert_eq!(change.resource_libraries, [owner]);
    assert_eq!(change.document_data, [owner]);
    let data = json!(applied.results);
    assert_eq!(data[2]["total"], 1);
    assert_eq!(data[2]["items"][0]["bytes"], 3);
    assert!(data[2]["items"][0].get("data_base64").is_none());
    assert_eq!(data[3]["item"]["data_base64"], "AP9h");
    assert_eq!(data[4]["value"], "retained");
    assert_eq!(data[5]["entries"], 3);
    let b64 = &data[5]["data_base64"];
    let inspect = json!({"op":"inspect_resource_bundle","data_base64":b64});
    let load = json!({"op":"import_resource_bundle","data_base64":b64,"plugin":owner});
    let saved = doc.export_fm();
    let mut other = Document::from_fm(&saved).unwrap();
    assert_eq!(other.export_fm(), saved);
    let read_back = run(
        &mut other,
        "query",
        json!([page, read, get(owner), export, inspect]),
    );
    assert_eq!(read_back.results[..4], applied.results[2..6]);
    let meta = json!(read_back.results[4]);
    assert_eq!(meta["root"], root);
    assert_eq!(meta["items"][0]["ref"], mat);
    assert_eq!(meta["items"][1]["ref"], layer);
    assert_eq!(meta["items"][2]["ref"], wall);
    assert_eq!(meta["external"], json!([]));
    assert_eq!(
        *run(&mut doc, "undo", json!([])).events[0].changes,
        change.inverse()
    );
    assert_eq!(doc.export_fm(), empty);
    let staged = json!([load,read,export,{"op":"get","target":{"id":"missing"}}]);
    let rejected = request(&mut doc, Access::OWNER, "apply", staged);
    assert!(rejected.results.is_empty() && rejected.events.is_empty());
    assert_eq!(rejected.error.unwrap().step, Some(3));
    assert_eq!(doc.export_fm(), empty);
    assert_eq!(&run(&mut doc, "redo", json!([])).events[0].changes, change);
    assert_eq!(doc.export_fm(), saved);
    let mut target = Document::default();
    let imported = run(&mut target, "apply", json!([load, read, export]));
    assert_eq!(
        json!(imported.results[0])["imported"],
        json!([mat, layer, wall])
    );
    assert_eq!(imported.results[1], applied.results[3]);
    assert_eq!(imported.results[2], applied.results[5]);
    run(&mut target, "apply", json!([put(owner, json!(42))]));
    run(&mut target, "undo", json!([]));
    let before = target.status();
    let again = run(&mut target, "apply", json!([load]));
    assert_eq!(
        json!(again.results[0])["skipped"],
        json!([mat, layer, wall])
    );
    assert_eq!(again.revision, before.revision);
    assert!(again.events.is_empty());
    assert_eq!(target.status(), before);
    run(&mut target, "redo", json!([]));
    assert_eq!(
        json!(run(&mut target, "query", json!([get(owner)])).results[0])["value"],
        42
    );
}

#[test]
fn bundle_merge_rechecks_reverse_dependencies_and_rejects_damaged_records() {
    let mut doc = Document::default();
    let new = |items: Value| json!({"op":"put_resources","plugin":"demo","items":items,"conflict":"replace"});
    let a = json!({"type_key":"demo:t","resource_id":"a","version":"1"});
    let b = json!({"type_key":"demo:t","resource_id":"b","version":"1"});
    let b2 = json!({"type_key":"demo:t","resource_id":"b","version":"2"});
    let first = json!({"ref":a,"dependencies":[b],"data_base64":"AQ=="});
    let second = json!({"ref":b,"data_base64":"Ag=="});
    let replaced = json!({"ref":b2,"data_base64":"Aw=="});
    run(&mut doc, "apply", json!([new(json!([first, second]))]));
    let original = doc.export_fm();
    let rev = doc.status();
    for (step, code) in [
        (new(json!([replaced])), "resource_version"),
        (new(json!([first, first])), "resource_duplicate"),
        (
            new(json!([{"ref":a,"dependencies":[a],"data_base64":"YQ=="}])),
            "resource_cycle",
        ),
        (
            new(json!([{"ref":b,"data_base64":"not encoded"}])),
            "resource_payload",
        ),
        (
            new(json!([{"ref":{"type_key":"demo:t","resource_id":" "},"data_base64":""}])),
            "resource_key",
        ),
        (
            new(json!([{"ref":{"type_key":"other:t","resource_id":"x"},"data_base64":""}])),
            "resource_owner",
        ),
        (get("demo:resources"), "plugin_id"),
        (put("demo:resources", json!(1)), "plugin_id"),
        (
            json!({"op":"get_resource","plugin":"demo","ref":b2}),
            "resource_version",
        ),
        (
            json!({"op":"inspect_resource_bundle","data_base64":"AA=="}),
            "bundle",
        ),
    ] {
        let r = request(
            &mut doc,
            Access::OWNER,
            "apply",
            json!([put("demo", json!("never")), step]),
        );
        assert_eq!(r.error.unwrap().code, code);
        assert_eq!(doc.status(), rev);
        assert_eq!(doc.export_fm(), original);
    }
    let mut corrupt: Value = serde_json::from_slice(&original).unwrap();
    corrupt["scene"]["plugin_data"]["formo.plugin.v1/demo:resources"][1]["data_base64"] =
        json!("?");
    assert!(Document::from_fm(&serde_json::to_vec(&corrupt).unwrap()).is_err());
    let mut updated = first;
    updated["ref"]["version"] = json!("2");
    updated["dependencies"] = json!([b2]);
    run(&mut doc, "apply", json!([new(json!([updated, replaced]))]));
    assert_ne!(doc.export_fm(), original);
    run(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), original);
}

fn record(owner: &str, value: Value, from: Option<u32>, to: u32) -> Value {
    let mut data = put(owner, value);
    data["schema"] = json!({"from":from,"to":{"version":to}});
    data
}

#[test]
fn schema_chain_is_checked_against_the_staged_revision_and_replays_as_one() {
    let owner = "org.levels";
    let mut doc = Document::default();
    let saved = json!({"anchor":[0.25,55.125],"f":[null,42,true,{"text":"二层"}]});
    let legacy = put(owner, saved.clone());
    run(&mut doc, "apply", json!([legacy]));
    let before = doc.export_fm();
    let one = record(owner, saved.clone(), Some(0), 1);
    let two = record(owner, json!({"schedule":saved}), Some(1), 2);
    let steps = json!([one, get(owner), two, get(owner)]);
    let preview = run(&mut doc, "preview", steps.clone());
    assert_eq!(json!(preview.results[1])["schema"], json!({"version":1}));
    assert_eq!(json!(preview.results[3])["schema"], json!({"version":2}));
    assert!(run(&mut doc, "validate", steps.clone()).results.is_empty());
    assert_eq!(before, doc.export_fm());
    let upgraded = run(&mut doc, "apply", steps.clone());
    assert_eq!(preview.results, upgraded.results);
    assert_eq!(upgraded.events[0].changes.document_data, [owner]);
    let after = doc.export_fm();
    assert_ne!(before, after);
    let mut other = Document::from_fm(&after).unwrap();
    assert_eq!(
        run(&mut other, "query", json!([get(owner)])).results[0],
        upgraded.results[3]
    );
    for (edit, code) in [
        (legacy.clone(), "schema_required"),
        (record(owner, json!("new"), None, 2), "schema_conflict"),
        (record(owner, json!("new"), Some(0), 1), "schema_conflict"),
        (record(owner, json!("new"), Some(2), 4), "schema_step"),
        (record(owner, json!("new"), Some(2), 1), "schema_step"),
        (record(owner, json!("new"), Some(2), 0), "schema_step"),
    ] {
        let reply = request(&mut doc, Access::OWNER, "apply", json!([edit]));
        assert_eq!(reply.error.unwrap().code, code);
        assert_eq!(doc.export_fm(), after);
    }
    run(&mut doc, "undo", json!([]));
    assert_eq!(before, doc.export_fm());
    let failure = request(
        &mut doc,
        Access::OWNER,
        "apply",
        json!([
            one,{"op":"box","size":[1,1,1]},record(owner,json!(123),Some(0),1)
        ]),
    );
    assert_eq!(failure.error.unwrap().step, Some(2));
    assert!(failure.events.is_empty() && failure.results.is_empty());
    assert_eq!(before, doc.export_fm());
    run(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), after);
    run(
        &mut doc,
        "apply",
        json!([record(owner, json!("edit"), Some(2), 2)]),
    );
    run(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), after);
}

#[test]
fn linked_records_check_the_final_resource_versions_and_resolve_batch_aliases() {
    let mut doc = Document::default();
    let empty = doc.export_fm();
    let owner = "example";
    let icon =
        |version: &str| json!({"type_key":"example:icon","resource_id":"图","version":version});
    let library = |v: &str| {
        json!({"op":"put_resources","plugin":owner,"conflict":"replace",
        "items":[{"ref":icon(v),"data_base64":"AAEC"}]})
    };
    let mut data = record(owner, json!({"preserve":[4.75,null]}), None, 7);
    data["schema"]["to"]["objects"] = json!([{"ref":"part"}]);
    data["schema"]["to"]["resources"] = json!([icon("1")]);
    let make = json!({"op":"box","size":[1.25,3,3.5],"as":"part"});
    for action in ["apply", "preview", "validate"] {
        let reply = request(&mut doc, Access::OWNER, action, json!([make, data]));
        assert_eq!(reply.error.unwrap().code, "resource_missing");
        assert_eq!(doc.export_fm(), empty);
    }
    let steps = json!([make, data, library("1"), get(owner)]);
    let dry = run(&mut doc, "preview", steps.clone());
    assert_eq!(doc.export_fm(), empty);
    assert!(json!(dry.results[3])["schema"]["objects"][0]["id"]
        .as_str()
        .unwrap()
        .starts_with("preview:"));
    let done = run(&mut doc, "apply", steps);
    let changes = &done.events[0].changes;
    let id = &changes.created[0];
    assert_eq!(changes.document_data, [owner]);
    assert_eq!(changes.resource_libraries, [owner]);
    let schema = json!(done.results[3])["schema"].clone();
    assert_eq!(schema["objects"], json!([{"id":id}]));
    assert_eq!(schema["resources"], json!([icon("1")]));
    let saved = doc.export_fm();
    let mut restored = Document::from_fm(&saved).unwrap();
    let get_schema = |doc: &mut Document| {
        json!(run(doc, "query", json!([get(owner)])).results[0])["schema"].clone()
    };
    assert_eq!(get_schema(&mut restored), schema);
    let mut update = record(owner, json!("new"), Some(7), 8);
    update["schema"]["to"]["objects"] = schema["objects"].clone();
    update["schema"]["to"]["resources"] = json!([icon("2")]);
    let mut missing = update.clone();
    missing["schema"]["to"]["objects"] = json!([{"id":"missing"}]);
    let mut foreign = update.clone();
    foreign["schema"]["to"]["resources"][0]["type_key"] = json!("other:icon");
    for (steps, code) in [
        (json!([library("2")]), "resource_version"),
        (json!([library("2"), missing]), "not_found"),
        (json!([library("2"), foreign]), "resource_owner"),
        (json!([update]), "resource_version"),
    ] {
        let r = request(&mut doc, Access::OWNER, "apply", steps);
        assert_eq!(r.error.unwrap().code, code);
        assert_eq!(doc.export_fm(), saved);
    }
    let together = run(&mut doc, "apply", json!([library("2"), update]));
    let upgraded = doc.export_fm();
    assert_eq!(together.events.len(), 1);
    assert_eq!(get_schema(&mut doc)["version"], 8);
    run(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), saved);
    run(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), empty);
    run(&mut doc, "redo", json!([]));
    run(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), upgraded);
}

#[test]
fn versioned_links_preserve_full_instance_paths_and_count_one_record_per_owner() {
    let mut doc = Document::from_fm(include_bytes!("../../../examples/model/assembly.fm")).unwrap();
    let query: Value =
        serde_json::from_str(include_str!("../../../examples/model/query-members.json")).unwrap();
    let path = &query["steps"][1]["target"];
    let mut write = record("demo", json!({"marker":"label"}), None, 1);
    write["schema"]["to"]["objects"] = json!([path]);
    let mut edits = vec![write.clone()];
    for i in 1..MAX_DOCUMENT_DATA_PLUGINS {
        edits.push(record(&format!("org.plugin{i}"), json!(false), None, 900));
    }
    run(&mut doc, "apply", json!(edits));
    let bytes = doc.export_fm();
    let mut doc = Document::from_fm(&bytes).unwrap();
    let got = run(&mut doc, "query", json!([get("demo")]));
    assert_eq!(json!(got.results[0])["schema"]["objects"][0], *path);
    let err = request(
        &mut doc,
        Access::OWNER,
        "apply",
        json!([record("extra", json!(1), None, 1)]),
    );
    assert_eq!(err.error.unwrap().code, "limit");
    write["schema"]["from"] = json!(1);
    write["schema"]["to"]["objects"][0]["path"][0] = json!("wrong_parent");
    let err = request(&mut doc, Access::OWNER, "apply", json!([write]));
    assert_eq!(err.error.unwrap().item, Some(0));
    assert_eq!(doc.export_fm(), bytes);
    // Test invalid storage outside the model API, including unbound aliases.
    let mut file: Value = serde_json::from_slice(&bytes).unwrap();
    for bad in [
        json!({"version":1,"objects":[{"ref":"alias"}]}),
        json!({"version":0}),
        json!({"version":1,"objects":[{"id":"missing"}]}),
        json!({"version":1,"resources":[{"type_key":"demo:icon","resource_id":"missing"}]}),
    ] {
        file["scene"]["plugin_data"]["formo.plugin.v1/demo:schema"] = bad;
        assert!(Document::from_fm(&serde_json::to_vec(&file).unwrap()).is_err());
    }
}
