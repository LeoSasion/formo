// SPDX-License-Identifier: GPL-3.0-or-later
//! Ctrl+Enter must never discard an ineligible companion to find another target.
use super::*;

fn blocked(t: &mut InputTest) {
    let path = t.app.python_console.edit_ids.clone();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    let history = (t.app.can_undo, t.app.can_redo);
    let ids = t.app.selected.clone();
    let hidden = t.app.hidden_selection.clone();
    let parts = t.app.part_selection.clone();
    let before = t.saved_scene();
    assert!(!t.app.enabled(Action::EnterGroup, &t.ctx));
    regroup_shortcut(t, Key::Enter, false);
    assert_eq!(t.app.python_console.edit_ids, path);
    assert_eq!(t.app.selected, ids);
    assert_eq!(t.app.hidden_selection, hidden);
    if let Some(parts) = parts {
        assert!(std::sync::Arc::ptr_eq(
            &parts,
            t.app.part_selection.as_ref().unwrap()
        ));
    }
    let host = t.app.native.as_ref().unwrap();
    let snapshot = host
        .run(Job::Refresh(t.app.session.clone().unwrap()))
        .unwrap();
    assert_eq!(snapshot.edit_ids, path);
    assert_eq!(snapshot.revision.as_deref(), Some(revision.as_str()));
    assert_eq!((snapshot.can_undo, snapshot.can_redo), history);
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn member_enter_mixed_two_closed_targets_never_choose_the_first_or_skip_a_locked_one() {
    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","size":[1,1]},
        {"op":"rectangle","as":"a","origin":[2,0,0],"size":[1,1]},
        {"op":"make_component","target":{"ref":"a"}},
        {"op":"rectangle","as":"b","origin":[4,0,0],"size":[1,1]},
        {"op":"make_component","target":{"ref":"b"}}
    ]));
    t.click(2.5, 0.5);
    t.modified(0.5, 0.5, Modifiers::CTRL);
    assert!(t.app.enabled(Action::EnterGroup, &t.ctx));
    t.modified(4.5, 0.5, Modifiers::CTRL);
    let pick = t.app.part_selection.clone().unwrap();
    assert_eq!(pick.parts().filter(|p| p.closed()).count(), 2);
    assert_eq!(pick.counts(), [0, 0, 1]);
    let ids = t.app.selected.clone();
    blocked(&mut t);

    t.time += 0.8;
    t.click(4.5, 0.5);
    let locked = t.app.selected[0].clone();
    t.app.run(&t.ctx, Action::Lock);
    t.step(vec![]);
    assert!(t.app.objects.iter().any(|o| o.id == locked && o.locked));
    // A stale menu still has both hits. Dropping the locked one would
    // incorrectly enter the other, independent component.
    t.app.selected = ids;
    t.app.part_selection = Some(pick);
    blocked(&mut t);
}

#[test]
fn member_enter_mixed_rejects_explicit_vertices_and_annotation_rows() {
    let mut t = regroup_mixed_fixture(true, 1.);
    assert!(t.app.enabled(Action::EnterGroup, &t.ctx));
    t.modified(1., 1., Modifiers::CTRL);
    assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [1, 1, 0]);
    blocked(&mut t);

    // A retained annotation index can arrive after leaving its document.
    let mut t = mixed_closed_selection(false, false, 0.5);
    assert!(t.app.enabled(Action::EnterGroup, &t.ctx));
    t.app.annotations.selected_dimensions.push(0);
    blocked(&mut t);
    assert_eq!(t.app.annotations.selected_dimensions, [0]);
}

#[test]
fn member_enter_mixed_picture_component_is_not_a_geometry_scope() {
    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","as":"a","size":[1,1]},
        {"op":"make_component","target":{"ref":"a"}}
    ]));
    let real = t.app.objects[0].id.clone();
    let request = serde_json::from_value(json!({"version":1,"action":"apply","unit":"m",
        "steps":[{"op":"place_reference_image","name":"Survey","origin":[2,0,0],
            "u":[1,0,0],"v":[0,0.5,0],
            "image":{"pixels":[2,1],"metres":[1,0.5],"rgba":"/wAA/wAA//8="}}]}))
    .unwrap();
    t.app.submit_native(
        &t.ctx,
        request,
        Update::Edited {
            select_result: false,
            line: false,
        },
    );
    t.step(vec![]);
    t.app.viewport.fit();
    t.step(vec![]);
    t.click(2.25, 0.25);
    t.key(Key::G);
    t.dialog_key(Key::Enter, Some("Facade"));
    t.step(vec![]);
    let picture = t.app.selected[0].clone();
    assert!(t.app.viewport.contains_picture(&picture));
    blocked(&mut t);
    t.time += 0.8;
    t.click(0.5, 0.5);
    assert_eq!(t.app.selected, [real.clone()]);
    assert!(t.app.enabled(Action::EnterGroup, &t.ctx));
    t.modified(2.25, 0.25, Modifiers::CTRL);
    assert_eq!(t.app.selected.len(), 2);
    assert!(t.app.selected.contains(&picture) && t.app.selected.contains(&real));
    blocked(&mut t);
    // The native host must reject the picture even when called without the
    // menu predicate. The ordinary component beside it stays editable.
    let enter = |id| {
        t.app.native.as_ref().unwrap().run(Job::ChangeScope {
            session: t.app.session.clone().unwrap(),
            base: t.app.modeling.revision().unwrap().to_owned(),
            from: Vec::new(),
            to: vec![id],
        })
    };
    assert!(enter(picture).is_err());
    let opened = enter(real.clone()).unwrap();
    assert_eq!(opened.edit_ids, [real]);
    assert_eq!(opened.edit_instances, Some(1));
}

#[test]
fn member_enter_mixed_old_child_pick_cannot_cross_parent_or_redirect_to_peer() {
    let mut t = regroup_mixed_fixture(true, 0.5);
    assert!(t.app.enabled(Action::EnterGroup, &t.ctx));
    let parent = t.app.python_console.edit_ids.clone();
    let pick = t.app.part_selection.clone().unwrap();
    let child = pick.parts().find(|p| p.closed()).unwrap().id.clone();
    let ids = t.app.selected.clone();
    let mut nested = parent.clone();
    nested.push(child.clone());
    let original = t.saved_scene();
    // Prove that this exact child path works under the correct parent.
    regroup_shortcut(&mut t, Key::Enter, false);
    assert_eq!(t.app.python_console.edit_ids, nested);
    assert_eq!(t.app.edit_instances, Some(2));
    t.app.run(&t.ctx, Action::LeaveGroup);
    t.step(vec![]);
    assert_eq!(t.app.python_console.edit_ids, parent);
    t.app.run(&t.ctx, Action::LeaveGroup);
    t.step(vec![]);
    assert!(t.app.python_console.edit_ids.is_empty());
    assert!(t.app.objects.iter().any(|o| !ids.contains(&o.id)));
    let host = t.app.native.as_ref().unwrap();
    for (from, to) in [(parent, nested), (Vec::new(), vec![child])] {
        assert!(
            host.run(Job::ChangeScope {
                session: t.app.session.clone().unwrap(),
                base: t.app.modeling.revision().unwrap().to_owned(),
                from,
                to,
            })
            .is_err()
        );
    }
    t.app.selected = ids;
    t.app.part_selection = Some(pick);
    blocked(&mut t);
    assert_eq!(t.saved_scene(), original);
}

#[test]
fn member_enter_mixed_rechecks_live_revision_target_and_definition_before_switching() {
    for lock_peer in [false, true] {
        let mut t = regroup_mixed_fixture(false, 1.);
        let target = t.app.objects[1].id.clone();
        let peer = t.app.objects[2].id.clone();
        assert!(t.app.selected.contains(&target) && !t.app.selected.contains(&peer));
        assert!(t.app.enabled(Action::EnterGroup, &t.ctx));
        let host = t.app.native.clone().unwrap();
        let session = t.app.session.clone().unwrap();
        let base = t.app.modeling.revision().unwrap().to_owned();
        let enter = |revision: &str| {
            host.run(Job::ChangeScope {
                session: session.clone(),
                base: revision.to_owned(),
                from: Vec::new(),
                to: vec![target.clone()],
            })
        };
        let command = |revision: &str, step: serde_json::Value| {
            host.run(Job::Command {
                session: session.clone(),
                request: serde_json::from_value(json!({
                    "version":1,"action":"apply","base":revision,"steps":[step]
                }))
                .unwrap(),
            })
            .unwrap()
        };
        // First invalidate only the revision, while the target is still editable.
        let changed = command(&base, json!({"op":"define_layer","name":"Later"}));
        assert!(enter(&base).is_err());
        // The UI still has the old snapshot. Its real shortcut must not
        // silently retry the pick using the new revision.
        let selected = t.app.selected.clone();
        let modifiers = Modifiers::CTRL | Modifiers::COMMAND;
        let input = [true, false].map(|pressed| Input::Key {
            key: Key::Enter,
            physical_key: Some(Key::Enter),
            pressed,
            repeat: false,
            modifiers,
        });
        t.with_modifiers(input.into(), false, modifiers);
        assert!(t.app.error.is_some());
        assert!(t.app.python_console.edit_ids.is_empty());
        assert_eq!(t.app.selected, selected);
        let id = if lock_peer { &peer } else { &target };
        let locked = command(
            changed.revision.as_deref().unwrap(),
            json!({
                "op":"edit_objects","targets":[{"id":id}],"edit":{"op":"set_locked","locked":true}
            }),
        );
        let current = locked.revision.as_deref().unwrap();
        let before = host.save(&session, current, None).unwrap();
        assert!(enter(current).is_err());
        let snapshot = host.run(Job::Refresh(session.clone())).unwrap();
        assert!(snapshot.edit_ids.is_empty());
        assert_eq!(snapshot.revision.as_deref(), Some(current));
        assert_eq!(host.save(&session, current, None).unwrap(), before);
    }
}
