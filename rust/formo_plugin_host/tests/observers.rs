// SPDX-License-Identifier: GPL-3.0-or-later
//! Rust SDK observer tests with a real import-free WASM guest.
use formo_api::{Action, Changes, Event, EventOrigin, EventTopic, Failure, Outcome, Reply, Step};
use formo_plugin_host::{Entry, EventQuery, Registry};
use serde_json::json;

const NAME: &str = "formo.info.activity";
fn load() -> Registry {
    Registry::load(&[std::env::var_os("FORMO_INFO_WASM")
        .expect("build formo_model_info")
        .into()])
    .unwrap()
}
fn query() -> EventQuery {
    serde_json::from_value(json!({"since":"r0","limit":1,"filter":{"topics":["geometry"]}}))
        .unwrap()
}
fn page(next: &str, matches: bool) -> Reply {
    let mut r = Reply::empty("doc", "r2");
    let items = if matches {
        vec![Event {
            origin: EventOrigin::Menu,
            source: formo_api::EventSource {
                entry: formo_api::EventEntry::Workbench,
                plugin_command: None,
            },
            replay_of: Some("r0".into()),
            action: Action::Undo,
            revision: next.into(),
            changes: Changes {
                topics: vec![EventTopic::Geometry],
                removed: vec!["item".into()],
                ..Default::default()
            }
            .into(),
        }]
    } else {
        Vec::new()
    };
    r.results.push(Outcome::Changes {
        items,
        next: next.into(),
        more: next != "r2",
    });
    r
}

fn supports_reparentings(reg: &Registry) -> bool {
    let tool = reg.tool(Entry::Workbench, true, NAME).unwrap();
    let args = &tool["inputSchema"]["properties"]["arguments"];
    if let Some(version) = args.get("x-formo-event-page") {
        assert_eq!(version, &json!(2));
        return true;
    }
    false
}

fn parent_events() -> [Event; 2] {
    let lift = |id: &str, members: &[&str]| formo_api::ParentChange {
        path: Vec::new(),
        extracted: Vec::new(),
        joined: Vec::new(),
        members: members.iter().map(|s| s.to_string()).collect(),
        before: Some(id.into()),
        after: None,
    };
    let commit = |revision: &str, changes: Changes| Event {
        origin: EventOrigin::Menu,
        source: formo_api::EventSource {
            entry: formo_api::EventEntry::Workbench,
            plugin_command: None,
        },
        action: Action::Apply,
        replay_of: None,
        revision: revision.into(),
        changes: changes.into(),
    };
    let single = Changes {
        updated: vec!["a".into()],
        removed: vec!["old".into()],
        reparented: Some(lift("old", &[])),
        ..Default::default()
    };
    let many = Changes {
        updated: vec!["b".into(), "c".into(), "d".into()],
        removed: vec!["g1".into(), "g2".into()],
        reparentings: vec![lift("g1", &["b"]), lift("g2", &["c", "d"])],
        ..Default::default()
    };
    [commit("r1", single), commit("r2", many)]
}

fn parent_page(head: &str, items: Vec<Event>) -> Reply {
    let mut reply = Reply::empty("doc", head);
    let next = items.last().unwrap().revision.clone();
    reply.results.push(Outcome::Changes {
        more: next != head,
        next,
        items,
    });
    reply
}

#[test]
#[ignore = "requires FORMO_INFO_WASM"]
fn parent_changes_only_deliver_multiple_parents_to_an_opted_in_guest() {
    let reg = load();
    let mut q = query();
    q.filter = None;
    let mut sub = reg.subscribe(Entry::Workbench, NAME, "doc", q).unwrap();
    let [single, many] = parent_events();
    let first = sub
        .poll("doc", "r2", true, |_| Ok(parent_page("r2", vec![single])))
        .unwrap();
    assert_eq!(first.notification.unwrap().data["net_objects"], 0);
    assert_eq!(sub.since(), "r1");
    let second = sub.poll("doc", "r2", true, |_| Ok(parent_page("r2", vec![many])));
    if supports_reparentings(&reg) {
        let data = second.unwrap().notification.unwrap().data;
        assert_eq!(data["transactions"], 1);
        assert_eq!(data["objects"], 5);
        assert_eq!(data["net_objects"], 1);
        assert_eq!(sub.since(), "r2");
    } else {
        assert_eq!(second.err().unwrap().code, "resync_required");
        assert_eq!(sub.since(), "r1");
    }
}

#[test]
#[ignore = "requires FORMO_INFO_WASM"]
fn parent_changes_acknowledge_the_whole_mixed_page_or_none_of_it() {
    let reg = load();
    let mut q = query();
    q.filter = None;
    q.limit = 2;
    let mut sub = reg.subscribe(Entry::Workbench, NAME, "doc", q).unwrap();
    let result = sub.poll("doc", "r2", true, |request| {
        let [Step::ChangesSince {
            since,
            limit,
            filter,
        }] = request.steps.as_slice()
        else {
            panic!()
        };
        assert_eq!(since, "r0");
        assert_eq!(*limit, 2);
        assert!(filter.is_none());
        Ok(parent_page("r2", parent_events().into()))
    });
    if supports_reparentings(&reg) {
        let notice = result.unwrap();
        assert_eq!(notice.matched, 2);
        assert!(!notice.more);
        let data = notice.notification.unwrap().data;
        assert_eq!(data["transactions"], 2);
        assert_eq!(data["objects"], 7);
        assert_eq!(data["net_objects"], 1);
        assert_eq!(sub.since(), "r2");
    } else {
        assert_eq!(result.err().unwrap().code, "resync_required");
        assert_eq!(sub.since(), "r0");
    }
}

#[test]
#[ignore = "requires FORMO_INFO_WASM"]
fn parent_changes_replay_multi_parent_undo_and_redo_with_signed_counts() {
    let reg = load();
    let [_, many] = parent_events();
    for (action, since, head, net) in [
        (Action::Undo, "r2", "r3", -1),
        (Action::Redo, "r3", "r4", 1),
    ] {
        // A legacy guest may have refreshed its snapshot before either replay.
        let mut q = query();
        q.filter = None;
        q.since = since.into();
        let mut sub = reg.subscribe(Entry::Workbench, NAME, "doc", q).unwrap();
        let mut event = many.clone();
        event.action = action;
        event.replay_of = Some(many.revision.clone());
        event.revision = head.into();
        if action == Action::Undo {
            event.changes = many.changes.inverse().into();
        }
        let result = sub.poll("doc", head, true, |_| Ok(parent_page(head, vec![event])));
        if supports_reparentings(&reg) {
            let data = result.unwrap().notification.unwrap().data;
            assert_eq!(data["transactions"], 1);
            assert_eq!(data["objects"], 5);
            assert_eq!(data["undos"], usize::from(action == Action::Undo));
            assert_eq!(data["redos"], usize::from(action == Action::Redo));
            assert_eq!(data["net_objects"], net);
            assert_eq!(sub.since(), head);
        } else {
            assert_eq!(result.err().unwrap().code, "resync_required");
            assert_eq!(sub.since(), since);
        }
    }
}

#[test]
#[ignore = "requires FORMO_INFO_WASM"]
fn only_acknowledged_windows_advance() {
    let reg = load();
    for entry in [Entry::Workbench, Entry::Cli, Entry::Mcp] {
        let tool = reg.tool(entry, true, NAME).unwrap();
        assert_eq!(tool["_meta"]["formo/execution"], "observer");
        assert_eq!(
            tool["inputSchema"]["properties"]["action"]["enum"],
            json!(["query"])
        );
        for action in ["validate", "preview", "apply", "undo", "redo"] {
            let denied = reg.prepare(
                entry,
                true,
                NAME,
                json!({"action":action,"arguments":query()}),
            );
            assert_eq!(denied.err().unwrap().code, "permission");
        }
        let mut sub = reg.subscribe(entry, NAME, "doc", query()).unwrap();
        let mut first = true;
        let mut send = |request: formo_api::Request| {
            let [Step::ChangesSince {
                since,
                limit,
                filter,
            }] = request.steps.as_slice()
            else {
                panic!()
            };
            assert_eq!(request.action, Action::Query);
            assert_eq!(request.base.as_deref(), Some("r2"));
            assert_eq!(filter, &query().filter);
            assert_eq!(*limit, 1);
            if first {
                first = false;
                assert_eq!(since, "r0");
                Ok(page("r1", false))
            } else {
                assert_eq!(since, "r1");
                Ok(page("r2", true))
            }
        };
        let skipped = sub.poll("doc", "r2", true, &mut send).unwrap();
        assert!(skipped.more && skipped.matched == 0 && skipped.notification.is_none());
        assert_eq!(skipped.next, "r1");
        assert_eq!(sub.since(), "r1");
        for code in ["conflict", "resync_required"] {
            let rejected = sub.poll("doc", "r2", true, |_| {
                Ok(Reply::empty("doc", "r3").failed(Failure::new(code, "Try again.")))
            });
            assert_eq!(rejected.err().unwrap().code, code);
            assert_eq!(sub.since(), "r1");
        }
        for bad in [
            page("r1", true),
            Reply::empty("doc", "r2"),
            page("r0", false),
        ] {
            let invalid = sub.poll("doc", "r3", true, |_| Ok(bad));
            assert!(invalid.is_err());
            assert_eq!(sub.since(), "r1");
        }
        let seen = sub.poll("doc", "r2", true, &mut send).unwrap();
        assert!(!seen.more && seen.matched == 1);
        let info = seen.notification.unwrap();
        assert_eq!(info.command, NAME);
        assert_eq!(info.source_revision, "r2");
        assert_eq!(
            info.data,
            json!({"transactions":1,"undos":1,"redos":0,"net_objects":-1,"objects":1,"topics":["geometry"]})
        );
        assert_eq!(sub.since(), "r2");
        assert!(sub
            .poll("doc", "r2", true, |_| Ok(page("r2", true)))
            .is_err());
        assert_eq!(sub.since(), "r2");
    }
}

#[test]
#[ignore = "requires FORMO_INFO_WASM"]
fn cancellation_and_rebinding_never_publish_a_pending_page() {
    let reg = load();
    let begin = || {
        reg.subscribe(Entry::Workbench, NAME, "doc", query())
            .unwrap()
    };
    for (doc, read) in [("other", true), ("doc", false)] {
        let mut sub = begin();
        let denied = sub.poll(doc, "r2", read, |_| panic!());
        assert_eq!(denied.err().unwrap().code, "permission");
        assert_eq!(sub.since(), "r0");
        assert!(sub.poll("doc", "r2", true, |_| panic!()).is_err());
    }
    let mut sub = begin();
    let stop = sub.cancellation();
    let interrupted = sub.poll("doc", "r2", true, |_| {
        stop.cancel();
        Ok(page("r1", true))
    });
    assert_eq!(interrupted.err().unwrap().code, "cancelled");
    assert_eq!(sub.since(), "r0");
    let mut sub = begin();
    assert!(sub
        .poll("doc", "r2", true, |_| {
            let mut reply = page("r1", true);
            reply.document_id = "other".into();
            Ok(reply)
        })
        .is_err());
    assert_eq!(sub.since(), "r0");
    let mut sub = begin();
    assert!(sub
        .poll("doc", "r2", true, |_| {
            reg.unload("formo.info").unwrap();
            Ok(page("r1", true))
        })
        .is_err());
    assert_eq!(sub.since(), "r0");
    assert!(reg
        .subscribe(Entry::Workbench, NAME, "doc", query())
        .is_err());
    assert!(sub.poll("doc", "r2", true, |_| panic!()).is_err());
}

#[test]
#[ignore = "requires FORMO_INFO_WASM"]
fn long_observer_calls_stop_in_the_guest_and_resume_from_the_last_committed_page() {
    use formo_plugin_host::Plan;
    use std::cell::Cell;
    let reg = load();
    let mut input = page("r2", true);
    let Outcome::Changes { items, .. } = &mut input.results[0] else {
        panic!()
    };
    items[0].changes = Changes {
        removed: (0..formo_api::MAX_EVENT_REFERENCES)
            .map(|i| format!("{i:032x}"))
            .collect(),
        ..Default::default()
    }
    .into();
    for mode in ["cancel", "complete", "unload"] {
        let Plan::Extension(command) = reg
            .prepare(
                Entry::Mcp,
                false,
                NAME,
                json!({"action":"query","arguments":query()}),
            )
            .unwrap()
        else {
            panic!()
        };
        let read = Cell::new(false);
        let checks = Cell::new(0);
        let check = || {
            if read.get() {
                checks.set(checks.get() + 1);
                if checks.get() == 12 {
                    if mode == "cancel" {
                        return Err(Failure::new("cancelled", "Host cancelled the call."));
                    }
                    if mode == "unload" {
                        reg.unload("formo.info").unwrap();
                    }
                }
            }
            Ok(())
        };
        let res = command.run_checked(None, &check, |request| {
            assert!(!read.replace(true));
            assert_eq!(request.action, Action::Query);
            Ok(input.clone())
        });
        match mode {
            "cancel" | "unload" => {
                assert_eq!(checks.get(), 12);
                let code = if mode == "cancel" {
                    "cancelled"
                } else {
                    "plugin_unloaded"
                };
                assert_eq!(res.err().unwrap().code, code);
            }
            _ => {
                assert!(checks.get() > 12);
                let reply = res.unwrap();
                assert_eq!(reply.results, input.results);
                assert_eq!(
                    reply.plugin.unwrap().data["objects"],
                    formo_api::MAX_EVENT_REFERENCES
                );
                assert!(reply.events.is_empty());
            }
        }
    }
}

#[test]
#[ignore = "requires FORMO_INFO_WASM"]
fn full_journal_page_and_rejected_responses_preserve_the_frame() {
    let reg = load();
    let mut sub = reg
        .subscribe(
            Entry::Workbench,
            NAME,
            "doc",
            EventQuery {
                since: "r0".into(),
                limit: 64,
                filter: None,
            },
        )
        .unwrap();
    let bulk = |n| {
        let mut reply = page("r2", true);
        let Outcome::Changes { items, .. } = &mut reply.results[0] else {
            panic!()
        };
        items[0].changes = Changes {
            removed: (0..n).map(|i| format!("{i:032x}")).collect(),
            ..Default::default()
        }
        .into();
        reply
    };
    let n = formo_api::MAX_EVENT_REFERENCES;
    let mut duplicate = page("r2", true);
    let Outcome::Changes { items, .. } = &mut duplicate.results[0] else {
        panic!()
    };
    items.push(items[0].clone());
    let mut polluted = page("r2", true);
    polluted.ok = false;
    polluted.error = Some(Failure::new("conflict", "unsuccessful read"));
    let mut stale = page("r2", true);
    let Outcome::Changes { items, .. } = &mut stale.results[0] else {
        panic!()
    };
    items[0].revision = "r0".into();
    let mut overflow = page("r2", true);
    let Outcome::Changes { items, .. } = &mut overflow.results[0] else {
        panic!()
    };
    items[0].changes = Changes {
        definitions: (0..=formo_api::MAX_EVENT_DEFINITIONS)
            .map(|i| formo_api::DefinitionChange {
                prototype_id: format!("{i:032x}"),
                membership: true,
                geometry: false,
                placement: false,
            })
            .collect(),
        ..Default::default()
    }
    .into();
    for bad in [bulk(n + 1), overflow, duplicate, polluted, stale] {
        let e = sub.poll("doc", "r2", true, |_| Ok(bad)).err().unwrap();
        assert_eq!(e.code, "plugin");
        assert_eq!(sub.since(), "r0");
    }
    let mut too_large = bulk(n);
    let Outcome::Changes { items, .. } = &mut too_large.results[0] else {
        panic!()
    };
    items[0].changes = Changes {
        removed: (0..n).map(|i| format!("{i:080x}")).collect(),
        ..Default::default()
    }
    .into();
    let e = sub
        .poll("doc", "r2", true, |_| Ok(too_large))
        .err()
        .unwrap();
    assert_eq!(e.code, "limit");
    assert_eq!(sub.since(), "r0");
    let ok = sub.poll("doc", "r2", true, |_| Ok(bulk(n))).unwrap();
    assert_eq!(ok.notification.unwrap().data["net_objects"], -(n as i64));
    assert_eq!(sub.since(), "r2");
}
