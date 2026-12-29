// SPDX-License-Identifier: GPL-3.0-or-later
use super::super::{Patch, Receipt};
use super::*;
use formo_api::{EventDependencies, EventEntry, EventOrigin, EventSource, ParentChange};
use serde_json::json;
use std::sync::Arc;

fn lift(parent: &str, members: &[&str]) -> ParentChange {
    ParentChange {
        path: vec![],
        extracted: vec![],
        joined: vec![],
        members: members.iter().map(|s| s.to_string()).collect(),
        before: Some(parent.into()),
        after: None,
    }
}

fn released() -> Changes {
    Changes {
        updated: vec!["a".into(), "b".into(), "c".into()],
        removed: vec!["g1".into(), "g2".into()],
        reparentings: vec![lift("g1", &["a"]), lift("g2", &["b", "c"])],
        ..Changes::default()
    }
}

#[test]
fn parent_changes_keep_single_parent_wire_shape_and_implicit_members() {
    let c = Changes {
        updated: vec!["a".into(), "b".into()],
        removed: vec!["g".into()],
        reparented: Some(lift("g", &[])),
        ..Changes::default()
    };
    let wire = json!(c);
    assert_eq!(wire["reparented"], json!({"before":"g","after":null}));
    assert!(wire.get("reparentings").is_none());
    assert_eq!(serde_json::from_value::<Changes>(wire).unwrap(), c);
    assert_eq!(c.parent_changes().count(), 1);
    assert_eq!(c.top_level_delta(), 1);
    assert_eq!(c.inverse().top_level_delta(), -1);
    assert_eq!(c.reference_count(), 4);
}

#[test]
fn parent_changes_keep_disjoint_ids_and_grants_across_history() {
    let mut c = released();
    // An unrelated update must never become a released member.
    c.updated.push("other".into());
    let wire = json!(c);
    assert!(wire.get("reparented").is_none());
    assert_eq!(
        wire["reparentings"],
        json!([
            {"before":"g1","after":null,"members":["a"]},
            {"before":"g2","after":null,"members":["b","c"]}
        ])
    );
    assert_eq!(serde_json::from_value::<Changes>(wire).unwrap(), c);
    assert_eq!(c.reference_count(), 11);
    assert_eq!(c.top_level_delta(), 1);
    let original = Arc::new(c);
    for grant in [false, true] {
        let mut receipt = Receipt::new(&original, "r1".into(), grant);
        let (back, rev) = receipt.undo();
        assert_eq!(rev, "r1");
        assert_eq!(back.top_level_delta(), -1);
        assert_eq!(back.reference_count(), original.reference_count());
        assert_eq!(back.created, original.removed);
        assert!(back.removed.is_empty());
        assert_eq!(back.updated, original.updated);
        assert_eq!(back.parent_changes().count(), 2);
        for (a, b) in original.parent_changes().zip(back.parent_changes()) {
            assert_eq!(b.before, a.after);
            assert_eq!(b.after, a.before);
            assert_eq!(b.moved(&back.updated), a.members);
        }
        assert_eq!(back.inverse(), *original);
        assert_eq!(receipt.redo(), (original.clone(), "r1".into()));
        assert_eq!(receipt.writes_resources, grant);
    }
}

#[test]
fn parent_changes_require_explicit_members_for_each_group() {
    let mut wire = json!(released());
    wire["reparentings"][1]
        .as_object_mut()
        .unwrap()
        .remove("members");
    assert!(serde_json::from_value::<Changes>(wire).is_err());
    let mut wire = json!(released());
    wire["reparentings"][0]["members"] = json!([]);
    assert!(serde_json::from_value::<Changes>(wire).is_err());
    let mut wire = json!(released());
    wire["reparentings"].as_array_mut().unwrap().pop();
    assert!(serde_json::from_value::<Changes>(wire).is_err());
}

fn committed(c: Changes, revision: &str) -> Event {
    Event {
        origin: EventOrigin::Model,
        source: EventSource {
            entry: EventEntry::Workbench,
            plugin_command: None,
        },
        replay_of: None,
        action: Action::Apply,
        revision: revision.into(),
        changes: Arc::new(c),
    }
}

#[test]
fn parent_changes_filter_the_complete_transaction_even_when_only_the_second_group_matches() {
    let mut c = released();
    c.topics = Patch::default().topics(&c, false);
    assert_eq!(c.topics, [EventTopic::Objects, EventTopic::Placements]);
    let event = committed(c, "r1");
    let mut journal = Journal::default();
    journal.record("r0".into(), event.clone(), None);
    for (id, root, count) in [
        ("c", "g2", 1),
        ("g1", "b", 1),
        ("other", "g1", 0),
        ("a", "other", 0),
    ] {
        let filter = EventFilter {
            ids: vec![id.into()],
            affected: Some(EventDependencies {
                roots: vec![root.into()],
                ..Default::default()
            }),
            topics: vec![EventTopic::Placements],
            ..Default::default()
        };
        let Outcome::Changes { items, next, more } = journal
            .since("r0".into(), "r1".into(), 1, Some(&filter))
            .unwrap()
        else {
            panic!("expected event page")
        };
        assert_eq!((next.as_str(), more), ("r1", false));
        assert_eq!(items.len(), count);
        if count != 0 {
            assert_eq!(items, [event.clone()]);
        }
    }
}

#[test]
fn parent_changes_account_for_each_parent_and_evict_only_whole_transactions() {
    let mut c = released();
    c.updated
        .extend((0..MAX_EVENT_REFERENCES - c.reference_count()).map(|i| format!("row{i}")));
    assert_eq!(c.reference_count(), MAX_EVENT_REFERENCES);
    let mut journal = Journal::default();
    journal.record("r0".into(), committed(c.clone(), "r1"), None);
    assert!(journal.since("r0".into(), "r1".into(), 1, None).is_ok());
    c.updated.push("extra".into());
    journal.record("r1".into(), committed(c, "r2"), Some("operation".into()));
    for since in ["r0", "r1"] {
        let err = journal
            .since(since.into(), "r2".into(), 1, None)
            .unwrap_err();
        assert_eq!(err.code, "resync_required");
    }
    assert_eq!(journal.operation_revision("operation"), Some("r2"));
}

#[test]
fn parent_changes_geometry_topic_observes_a_join_in_the_second_receipt() {
    let mut c = released();
    c.reparentings[1].joined.push(["c".into(), "b".into()]);
    c.updated.pop();
    c.removed.push("c".into());
    assert!(Patch::default()
        .topics(&c, false)
        .contains(&EventTopic::Geometry));
    assert_eq!(c.reference_count(), 12);
    assert_eq!(c.top_level_delta(), 0);
    assert_eq!(c.inverse().inverse(), c);
}
