// SPDX-License-Identifier: GPL-3.0-or-later
//! Filters never change transaction boundaries, cursor validity or model access.
use formo_api::{EventTopic::*, Outcome, Reply};
use formo_core::model::{Access, Document, RequestControl};
use serde_json::{json, Value};

fn send(doc: &mut Document, action: &str, steps: Value) -> Reply {
    let req =
        json!({"version":1,"action":action,"unit":"mm","base":doc.status().revision,"steps":steps});
    doc.execute_json(Access::OWNER, &serde_json::to_vec(&req).unwrap())
}
fn checked(doc: &mut Document, action: &str, steps: Value) -> Reply {
    let result = send(doc, action, steps);
    assert!(result.ok, "{:?}", result.error);
    result
}
fn page(doc: &mut Document, rev: &str, limit: usize, filter: Value) -> Value {
    let answer = checked(
        doc,
        "query",
        json!([{"op":"changes_since","since":rev,"limit":limit,"filter":filter}]),
    );
    assert!(answer.events.is_empty());
    serde_json::to_value(&answer.results[0]).unwrap()
}

#[test]
fn cancellation_and_publication_are_exclusive_across_edits_and_history() {
    let mut doc = Document::default();
    let start = doc.status().revision;
    let request = |base: &str, action: &str| {
        let steps = if action == "apply" {
            json!([{"op":"box","size":[1,2,3]},{"op":"define_layer","name":"wall"}])
        } else {
            json!([])
        };
        let op = match action {
            "apply" => 1,
            "undo" => 2,
            "redo" => 3,
            _ => unreachable!(),
        };
        serde_json::from_value(
            json!({"version":1,"base":base,"action":action,"steps":steps,
            "operation_id":format!("{op:032x}")}),
        )
        .unwrap()
    };
    let mut expected = vec![];
    for action in ["apply", "undo", "redo"] {
        let before = doc.status();
        let snapshot = doc.export_fm();
        let stop = RequestControl::default();
        assert!(stop.cancel());
        assert!(stop.begin_commit().is_err());
        let aborted =
            doc.execute_controlled(Access::OWNER, request(&before.revision, action), &stop);
        assert_eq!(aborted.error.unwrap().code, "cancelled");
        assert!(aborted.results.is_empty() && aborted.events.is_empty());
        assert_eq!(doc.status(), before);
        assert_eq!(doc.export_fm(), snapshot);
        let commit = RequestControl::default();
        let result =
            doc.execute_controlled(Access::OWNER, request(&before.revision, action), &commit);
        assert!(result.ok && result.events.len() == 1);
        assert!(!commit.cancel());
        assert!(commit.begin_commit().is_err());
        // Cancellation and an uncommitted attempt never consume an ID.
        // A lost successful reply can be identified after the base changed.
        let retry = doc.execute(Access::OWNER, request(&before.revision, action));
        assert_eq!(retry.error.unwrap().code, "operation_used");
        assert_eq!(retry.operation_revision.as_ref(), Some(&result.revision));
        assert_eq!(retry.revision, result.revision);
        assert!(retry.events.is_empty() && retry.results.is_empty());
        expected.push(result.events[0].clone());
        assert_eq!(
            page(&mut doc, &start, 16, json!({}))["items"],
            json!(expected)
        );
    }
}

#[test]
fn operation_receipts_do_not_grant_reads_writes_or_history_control() {
    let mut doc = Document::default();
    let id = "a1".repeat(16);
    let submit = |doc: &mut Document, access: Access, action: &str, steps: Value| {
        let body = json!({"version":1,"base":doc.status().revision,"action":action,
            "steps":steps, "operation_id":id});
        doc.execute_json(access, &serde_json::to_vec(&body).unwrap())
    };
    let edit = json!([{"op":"define_layer","name":"structure"}]);
    let original = submit(&mut doc, Access::OWNER, "apply", edit.clone());
    assert!(original.ok);
    let snapshot = doc.export_fm();
    for (grant, action, steps) in [
        (Access::READ, "query", json!([])),
        (
            Access {
                read: false,
                ..Access::OWNER
            },
            "query",
            json!([]),
        ),
        (
            Access {
                history: false,
                ..Access::OWNER
            },
            "undo",
            json!([]),
        ),
        (
            Access {
                resources: false,
                ..Access::OWNER
            },
            "apply",
            edit,
        ),
    ] {
        let no = submit(&mut doc, grant, action, steps);
        assert_eq!(no.error.unwrap().code, "permission");
        assert!(no.operation_revision.is_none());
    }
    let back = checked(&mut doc, "undo", json!([]));
    let known = submit(&mut doc, Access::OWNER, "query", json!([]));
    assert_eq!(known.error.unwrap().code, "operation_used");
    assert_eq!(known.operation_revision, Some(original.revision));
    assert_eq!(known.revision, back.revision);
    checked(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), snapshot);
    let mut fresh = Document::from_fm(&snapshot).unwrap();
    assert!(submit(&mut fresh, Access::OWNER, "query", json!([])).ok);
}

#[test]
fn filtered_page_tracks_the_last_examined_revision_even_without_matches() {
    let mut doc = Document::default();
    let start = doc.status().revision;
    let a = checked(
        &mut doc,
        "apply",
        json!([{"op":"box","size":[200,400,500]}]),
    );
    let uid = &a.events[0].changes.created[0];
    assert_eq!(
        a.events[0].changes.topics,
        [Objects, Geometry, Topology, Placements]
    );
    let b = checked(
        &mut doc,
        "apply",
        json!([{"op":"define_material","name":"Red","rgb":[200,0,0]},
        {"op":"paint","target":{"id":uid},"material":"Red"}]),
    );
    let c = checked(
        &mut doc,
        "apply",
        json!([{"op":"translate","target":{"id":uid},"delta":[1,2,3]}]),
    );
    assert_eq!(b.events[0].changes.topics, [Objects, Materials]);
    assert_eq!(c.events[0].changes.topics, [Objects, Placements]);
    let undo = checked(&mut doc, "undo", json!([]));
    let redo = checked(&mut doc, "redo", json!([]));
    assert_eq!(undo.events[0].changes.topics, c.events[0].changes.topics);
    let filter =
        json!({"topics":["placements"],"origins":["model"],"actions":["undo","redo"],"ids":[uid]});
    let quiet = page(&mut doc, &start, 3, filter.clone());
    assert_eq!(
        quiet,
        json!({"kind":"changes","items":[],"next":c.revision,"more":true})
    );
    let rest = page(&mut doc, quiet["next"].as_str().unwrap(), 3, filter);
    assert_eq!(
        rest,
        json!({"kind":"changes","items":[undo.events[0],redo.events[0]],"next":redo.revision,"more":false})
    );
    for miss in [
        json!({"origins":["menu"]}),
        json!({"ids":["unrelated"]}),
        json!({"topics":["definitions"]}),
    ] {
        assert_eq!(
            page(&mut doc, &start, 64, miss),
            json!({"kind":"changes","items":[],"more":false,"next":redo.revision})
        );
    }
    assert_eq!(
        page(&mut doc, &start, 64, json!({"topics":["materials"]}))["items"],
        json!(b.events)
    );
    assert_eq!(doc.status().revision, redo.revision);
}

#[test]
fn private_geometry_shared_topology_and_metadata_keep_complete_scoped_events() {
    let mut doc = Document::default();
    let first = checked(
        &mut doc,
        "apply",
        json!([{"op":"rectangle","as":"p","size":[2000,4000]},
        {"op":"make_component","target":{"ref":"p"}},
        {"op":"instance","target":{"ref":"p"},"origin":[3000,0,0],"as":"copy"},
        {"op":"read_meshes","targets":[{"ref":"p"}]}]),
    );
    let ch = &first.events[0].changes;
    assert_eq!(
        ch.topics,
        [Objects, Geometry, Topology, Definitions, Placements]
    );
    let Outcome::Meshes { instances, .. } = &first.results[3] else {
        panic!()
    };
    let steps = json!([{"op":"edit_topology","target":{"id":ch.created[0]},"expected":instances[0].handle,
                   "scope":{"kind":"definition","expected":2},
                   "edit":{"kind":"split_face","face":0,"vertices":[0,2]}},
                   {"op":"define_layer","name":"外墙"},
                   {"op":"set_document_data","plugin":"demo.watcher","value":{"project":"private"}}]);
    let dry = checked(&mut doc, "preview", steps.clone());
    assert!(dry.events.is_empty());
    let mut failed = steps.clone();
    failed
        .as_array_mut()
        .unwrap()
        .push(json!({"op":"get","target":{"id":"missing"}}));
    assert!(!send(&mut doc, "apply", failed).ok);
    assert_eq!(
        page(&mut doc, &first.revision, 16, json!({}))["items"],
        json!([])
    );
    let result = checked(&mut doc, "apply", steps);
    assert_eq!(
        result.events[0].changes.topics,
        [
            Objects,
            Geometry,
            Topology,
            Definitions,
            Layers,
            DocumentData
        ]
    );
    let view = page(
        &mut doc,
        &first.revision,
        1,
        json!({"ids":[ch.created[1]],"topics":["topology","layers"]}),
    );
    assert_eq!(view["items"], json!(result.events));
    assert_eq!(view["items"][0]["changes"]["updated"], json!(ch.created));
    assert!(!view.to_string().contains("private"));
}

#[test]
fn explicit_plugin_and_active_layer_keys_filter_whole_transactions() {
    let mut doc = Document::default();
    let from = doc.status().revision;
    let initial = checked(
        &mut doc,
        "apply",
        json!([
            {"op":"define_layer","name":"Joinery"},
            {"op":"set_document_data","plugin":"org.tools.other","value":{"old":true}}
        ]),
    );
    let record = checked(
        &mut doc,
        "apply",
        json!([
            {"op":"set_document_data","plugin":"org.tools","value":{"new":true}}
        ]),
    );
    let library = checked(
        &mut doc,
        "apply",
        json!([
            {"op":"put_resources","plugin":"org.tools","items":[
            {"ref":{"type_key":"org.tools:panel","resource_id":"oak"},"data_base64":"AAE="}]}
        ]),
    );
    let mixed = checked(
        &mut doc,
        "apply",
        json!([
            {"op":"set_document_data","plugin":"org.tools","value":{"new":false}},
            {"op":"activate_layer","name":"Joinery"},
            {"op":"box","size":[10,20,40]}
        ]),
    );
    let undo = checked(&mut doc, "undo", json!([]));
    let redo = checked(&mut doc, "redo", json!([]));
    let data = json!({"document_data":["org.tools"]});
    let assets = json!({"resource_libraries":["org.tools"]});
    let active = json!({"active_layer":true});
    let first = page(&mut doc, &from, 1, json!({"affected":data}));
    assert_eq!(
        first,
        json!({"kind":"changes","items":[],"next":initial.revision,"more":true})
    );
    let rows = |doc: &mut Document, affected: Value| {
        page(doc, &from, 64, json!({"affected":affected}))["items"].clone()
    };
    assert_eq!(rows(&mut doc, assets), json!(library.events));
    assert_eq!(
        rows(&mut doc, data),
        json!([
            record.events[0],
            mixed.events[0],
            undo.events[0],
            redo.events[0]
        ])
    );
    assert_eq!(
        rows(&mut doc, active),
        json!([mixed.events[0], undo.events[0], redo.events[0]])
    );
    assert_eq!(
        rows(&mut doc, json!({"layers":["Joinery"]})),
        json!(initial.events)
    );
    let union = json!({"affected":{"active_layer":true,"document_data":["org.tools"],"resource_libraries":["org.tools"]},"actions":["apply"]});
    assert_eq!(
        page(&mut doc, &from, 64, union)["items"],
        json!([record.events[0], library.events[0], mixed.events[0]])
    );
    let exact: Vec<_> = (0..256).map(|v| format!("ns{v}")).collect();
    assert_eq!(rows(&mut doc, json!({"document_data":exact})), json!([]));
    let too_many: Vec<_> = (0..257).map(|v| format!("ns{v}")).collect();
    for kind in ["document_data", "resource_libraries"] {
        let reply = send(
            &mut doc,
            "query",
            json!([{"op":"changes_since","since":from,"filter":{"affected":{(kind):too_many}}}]),
        );
        assert_eq!(reply.error.unwrap().code, "limit");
    }
    assert_eq!(doc.status().revision, redo.revision);
}

#[test]
fn validate_filters_even_on_empty_pages_and_never_mask_gaps() {
    let mut doc = Document::default();
    let start = doc.status().revision;
    for filter in [
        json!({"actions":["apply","apply"]}),
        json!({"topics":["layers","layers"]}),
        json!({"origins":["model","model"]}),
        json!({"entries":["cli","cli"]}),
        json!({"plugin_commands":["x.y","x.y"]}),
        json!({"plugin_commands":["unqualified"]}),
        json!({"plugin_commands":["a..b"]}),
        json!({"plugin_commands":["a/b.command"]}),
        json!({"affected":{"active_layer":false}}),
        json!({"affected":{"document_data":["org.*"]}}),
        json!({"affected":{"document_data":["org.tools","org.tools"]}}),
        json!({"affected":{"resource_libraries":["org.tools:resources"]}}),
        json!({"affected":{"resource_libraries":["a".repeat(49)]}}),
        json!({"ids":[""]}),
        json!({"ids":["a","a"]}),
    ] {
        let reply = send(
            &mut doc,
            "query",
            json!([{"op":"changes_since","since":start,"filter":filter}]),
        );
        assert_eq!(reply.error.unwrap().code, "invalid_filter");
    }
    for bad in [
        json!({"actions":["preview"]}),
        json!({"origins":["plugin"]}),
        json!({"entries":["remote"]}),
        json!({"topics":["pointer"]}),
        json!({"all":true}),
    ] {
        let reply = send(
            &mut doc,
            "query",
            json!([{"op":"changes_since","since":start,"filter":bad}]),
        );
        assert_eq!(reply.error.unwrap().code, "invalid_request");
    }
    for i in 0..65 {
        checked(
            &mut doc,
            "apply",
            json!([{"op":"define_layer","name":format!("L{i}")}]),
        );
    }
    let reply = send(
        &mut doc,
        "query",
        json!([{"op":"changes_since","since":start,"filter":{"topics":["materials"]}}]),
    );
    assert_eq!(reply.error.unwrap().code, "resync_required");
}

#[test]
fn replay_keeps_the_applied_revision_after_the_journal_evicts_it() {
    let mut doc = Document::default();
    let first = checked(&mut doc, "apply", json!([{"op":"box","size":[1,2,3]}]));
    assert_eq!(first.events[0].source.entry, formo_api::EventEntry::Native);
    for _ in 0..34 {
        let undo = checked(&mut doc, "undo", json!([]));
        let redo = checked(&mut doc, "redo", json!([]));
        for next in [undo, redo] {
            assert_eq!(next.events[0].replay_of.as_ref(), Some(&first.revision));
        }
    }
    let lost = send(
        &mut doc,
        "query",
        json!([{"op":"changes_since","since":first.revision}]),
    );
    assert_eq!(lost.error.unwrap().code, "resync_required");
}

#[test]
fn only_native_registry_hosts_can_attribute_plugin_edits_and_never_history() {
    use formo_api::{Action, EventEntry, EventSource, Request};
    let mut doc = Document::default();
    let original = doc.status();
    let req: Request = serde_json::from_value(
        json!({"version":1,"action":"apply","base":original.revision,
        "steps":[{"op":"box","size":[1,2,3]}]}),
    )
    .unwrap();
    let execute = |doc: &mut Document, request: Request, entry, name: &str| {
        let source = EventSource {
            entry,
            plugin_command: Some(name.into()),
        };
        doc.execute_from(Access::OWNER, request, &RequestControl::default(), &source)
    };
    let name = "formo.tools.wall";
    for (entry, cmd) in [
        (EventEntry::Native, name),
        (EventEntry::Bridge, name),
        (EventEntry::Workbench, "invalid"),
    ] {
        let bad = execute(&mut doc, req.clone(), entry, cmd);
        assert_eq!(bad.error.unwrap().code, "invalid_source");
        assert_eq!(doc.status(), original);
    }
    let reply = execute(&mut doc, req, EventEntry::Workbench, name);
    assert!(reply.ok);
    let events = page(
        &mut doc,
        &original.revision,
        8,
        json!({"entries":["workbench"],"plugin_commands":[name]}),
    );
    assert_eq!(events["items"], json!(reply.events));
    assert_eq!(
        events["items"][0]["source"],
        json!({"entry":"workbench","plugin_command":name})
    );
    let mut undo = Request::new(Action::Undo);
    undo.base = Some(reply.revision.clone());
    let denied = execute(&mut doc, undo, EventEntry::Workbench, name);
    assert_eq!(denied.error.unwrap().code, "invalid_source");
    assert_eq!(doc.status().revision, reply.revision);
}
