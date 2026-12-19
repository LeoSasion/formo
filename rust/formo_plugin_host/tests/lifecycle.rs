// SPDX-License-Identifier: GPL-3.0-or-later
//! Run the public lifecycle contract through the actual installed wasm module.
use formo_plugin_host::{lifecycle::*, Entry, Registry};
use serde_json::json;

const NAME: &str = "formo.info.document";
const ALL: [Phase; 5] = [
    Phase::Attached,
    Phase::Switched,
    Phase::Closed,
    Phase::Replaced,
    Phase::LeftRoot,
];

fn registry() -> Registry {
    Registry::load(&[std::env::var_os("FORMO_INFO_WASM").unwrap().into()]).unwrap()
}
fn key() -> DocumentKey {
    DocumentKey {
        document: "building".into(),
        session: 1758,
        revision: "r0".into(),
    }
}
fn filter() -> DocumentFilter {
    DocumentFilter {
        version: VERSION,
        phases: ALL.to_vec(),
    }
}
fn start(reg: &Registry) -> DocumentSubscription<'_> {
    reg.subscribe_document(Entry::Workbench, NAME, &key(), filter(), &ALL)
        .unwrap()
}

#[test]
#[ignore = "requires FORMO_INFO_WASM"]
fn desktop_only_and_separate_from_model_reads_and_live_view_fields() {
    let reg = registry();
    for entry in [Entry::Workbench, Entry::Cli, Entry::Mcp] {
        assert!(reg.tool(entry, true, NAME).is_none());
        assert!(!reg.tools(entry, false).any(|r| r["name"] == NAME));
        assert!(!reg.view_observers(entry).any(|r| r["name"] == NAME));
        let bad = json!({"action":"query","arguments":filter()});
        assert_eq!(
            reg.prepare(entry, true, NAME, bad).err().unwrap().code,
            "plugin_command"
        );
        let list = reg.document_observers(entry).collect::<Vec<_>>();
        if entry == Entry::Workbench {
            assert_eq!(list.len(), 1);
            assert_eq!(list[0]["name"], NAME);
            assert_eq!(list[0]["_meta"]["formo/execution"], "document_observer");
            assert_eq!(list[0]["_meta"]["formo/lifecycle"], VERSION);
            assert_eq!(
                list[0]["_meta"]["formo/permissions"],
                json!(["document_lifecycle"])
            );
            assert_eq!(list[0]["inputSchema"], DocumentFilter::schema());
        } else {
            assert!(list.is_empty());
            assert!(reg
                .subscribe_document(entry, NAME, &key(), filter(), &ALL)
                .is_err());
        }
    }
    for wrong in ["formo.info.view", "formo.info.activity", "missing"] {
        assert!(reg
            .subscribe_document(Entry::Workbench, wrong, &key(), filter(), &ALL)
            .is_err());
    }
    let sub = |key: DocumentKey, f: DocumentFilter, g: &[Phase]| {
        reg.subscribe_document(Entry::Workbench, NAME, &key, f, g)
            .err()
            .unwrap()
            .code
    };
    assert_eq!(sub(key(), filter(), &ALL[1..]), "permission");
    for (version, phases) in [
        (0, ALL.to_vec()),
        (VERSION, vec![]),
        (VERSION, vec![Phase::Closed; 2]),
    ] {
        assert_eq!(
            sub(key(), DocumentFilter { version, phases }, &ALL),
            "plugin_arguments"
        );
    }
    for k in [
        DocumentKey {
            session: 0,
            ..key()
        },
        DocumentKey {
            document: String::new(),
            ..key()
        },
        DocumentKey {
            revision: "x".repeat(257),
            ..key()
        },
    ] {
        assert_eq!(sub(k, filter(), &ALL), "plugin_arguments");
    }
}

#[test]
#[ignore = "requires FORMO_INFO_WASM"]
fn observers_see_a_single_binding_even_when_revision_changes() {
    let reg = registry();
    for &end in &ALL[1..] {
        let mut sub = start(&reg);
        for phase in [Phase::Attached, end] {
            let mut k = key();
            if phase != Phase::Attached {
                k.revision = "r4".into();
            }
            let note = sub.notify(k.clone(), phase, &ALL).unwrap().unwrap();
            assert_eq!(note.phase, phase);
            assert_eq!(note.key, k);
            assert_eq!(
                note.output,
                json!({"phase":phase,"active":phase==Phase::Attached})
            );
        }
        assert_eq!(sub.notify(key(), end, &ALL).unwrap_err().code, "cancelled");
    }
    let release = DocumentFilter {
        version: VERSION,
        phases: vec![Phase::Closed],
    };
    for &end in &ALL[1..] {
        let mut sub = reg
            .subscribe_document(
                Entry::Workbench,
                NAME,
                &key(),
                release.clone(),
                &[Phase::Closed],
            )
            .unwrap();
        assert!(sub.notify(key(), Phase::Attached, &ALL).unwrap().is_none());
        assert_eq!(
            sub.notify(key(), end, &ALL).unwrap().is_some(),
            end == Phase::Closed
        );
        assert_eq!(
            sub.notify(key(), Phase::Attached, &ALL).unwrap_err().code,
            "cancelled"
        );
    }
}

#[test]
#[ignore = "requires FORMO_INFO_WASM"]
fn no_callbacks_after_scope_loss_bad_sequence_revocation_or_unload() {
    let reg = registry();
    for fault in 0..7 {
        let mut sub = start(&reg);
        let mut k = key();
        let mut grant = &ALL[..];
        let mut phase = Phase::Closed;
        if fault != 0 {
            sub.notify(k.clone(), Phase::Attached, grant).unwrap();
        }
        match fault {
            0 => (),
            1 => phase = Phase::Attached,
            2 => k.session += 1,
            3 => k.document = "other".into(),
            4 => grant = &ALL[1..],
            5 => sub.cancellation().cancel(),
            _ => reg.unload("formo.info").unwrap(),
        }
        let code = sub.notify(k, phase, grant).unwrap_err().code;
        match fault {
            2..=4 => assert_eq!(code, "permission"),
            5 => assert_eq!(code, "cancelled"),
            6 => assert_eq!(code, "plugin_unloaded"),
            _ => assert_eq!(code, "plugin"),
        }
        assert_eq!(
            sub.notify(key(), Phase::Closed, &ALL).unwrap_err().code,
            "cancelled"
        );
    }
}

/// Measures one real subscription through its final callback. Includes
/// instantiation, both calls and drop. Never combine substage minima.
#[test]
#[ignore = "release only, requires FORMO_INFO_WASM and FORMO_LIFECYCLE_LOG"]
fn measure_document_observers() {
    use std::{io::Write, time::Instant};
    if cfg!(debug_assertions) {
        return;
    }
    let Some(path) = std::env::var_os("FORMO_LIFECYCLE_LOG") else {
        return;
    };
    let mut log = std::fs::File::create_new(path).unwrap();
    for trial in 0..=9 {
        let start_time = Instant::now();
        let reg = registry();
        let load_ns = start_time.elapsed().as_nanos();
        for &phase in &ALL[1..] {
            let before = key();
            let end = DocumentKey {
                revision: "r560".into(),
                ..key()
            };
            let watch = Instant::now();
            let mut sub = start(&reg);
            let a = sub
                .notify(before.clone(), Phase::Attached, &ALL)
                .unwrap()
                .unwrap();
            let b = sub.notify(end.clone(), phase, &ALL).unwrap().unwrap();
            drop(sub);
            let ns = watch.elapsed().as_nanos();
            assert_eq!(a.key, before);
            assert_eq!(b.key, end);
            assert_eq!(a.output, json!({"phase":"attached","active":true}));
            assert_eq!(b.output, json!({"phase":phase,"active":false}));
            writeln!(log,"{}",json!({"trial":trial,"warmup":trial==0,"end":phase,"load_ns":load_ns,"pair_ns":ns,"notifications":2,"stable":true})).unwrap();
        }
    }
}
