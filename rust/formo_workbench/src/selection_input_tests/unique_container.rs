// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

// Native FM can open component containers that the editor cannot yet fork.
// Keep a separate shared leaf pair next to one such container.
fn container_and_leaves() -> InputTest {
    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","as":"p","name":"Leaf","size":[1,1]},
        {"op":"make_component","target":{"ref":"p"}},
        {"op":"instance","target":{"ref":"p"},"origin":[2,0,0],"name":"Peer"},
        {"op":"rectangle","origin":[4,0,0],"size":[1,1]}
    ]));
    for _ in 0..3 {
        t.click(4.5, 0.5);
    }
    regroup_shortcut(&mut t, Key::G, false);
    let id = t.app.selected[0].clone();
    let host = t.app.native.as_ref().unwrap();
    let session = t.app.session.as_deref().unwrap();
    let bytes = host
        .save(session, t.app.modeling.revision().unwrap(), None)
        .unwrap();
    let mut file: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let root = file["scene"]["groups"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["uid"] == id)
        .unwrap();
    assert_eq!(root["children"].as_array().unwrap().len(), 1);
    root["component"] = json!(true);
    let opened = host
        .run(Job::Open {
            name: "container.fm".into(),
            bytes: serde_json::to_vec(&file).unwrap(),
        })
        .unwrap();
    t.app.apply_snapshot(opened, Update::Opened, None);
    t.step(vec![]);
    t.view(crate::viewport::CubeFace::Top);
    t.time += 0.8;
    t.app.chinese = false;
    let rows = &t.app.outliner_groups;
    assert!(rows.iter().any(|row| row.id == id && row.component));
    assert!(rows.iter().any(|row| row.parent.as_ref() == Some(&id)));
    t
}

#[test]
fn unique_container_never_forks_only_the_leaf_in_a_mixed_pick() {
    let mut t = container_and_leaves();
    let before = t.saved_scene();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    for (first, second) in [(4.5, None), (4.5, Some(2.5)), (2.5, Some(4.5))] {
        t.time += 0.8;
        t.click(first, 0.5);
        if let Some(x) = second {
            t.modified(x, 0.5, Modifiers::CTRL);
        }
        let ids = t.app.selected.clone();
        assert_eq!(ids.len(), 1 + usize::from(second.is_some()));
        assert_eq!(t.app.component_targets().len(), ids.len());
        assert!(!t.app.enabled(Action::MakeUnique, &t.ctx));
        t.app.run(&t.ctx, Action::MakeUnique);
        assert!(!t.app.busy);
        assert_eq!(t.app.selected, ids);
        assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
        assert_eq!(t.saved_scene(), before);
    }
    t.time += 0.8;
    t.click(2.5, 0.5);
    assert!(t.app.enabled(Action::MakeUnique, &t.ctx));
    t.app.run(&t.ctx, Action::MakeUnique);
    t.step(vec![]);
    assert_ne!(t.saved_scene(), before);
    regroup_shortcut(&mut t, Key::Z, false);
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn unique_container_menu_tree_and_search_explain_the_same_block() {
    let mut t = container_and_leaves();
    t.click(4.5, 0.5);
    let root = t.app.selected[0].clone();
    t.modified(2.5, 0.5, Modifiers::CTRL);
    let ids = t.app.selected.clone();
    let before = t.saved_scene();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    let take_hint = |t: &InputTest| {
        let key = egui::Id::new("qa-unique-disabled");
        t.ctx.data_mut(|d| {
            let (_, text) = d.get_temp::<(egui::Pos2, String)>(key).unwrap();
            d.remove::<(egui::Pos2, String)>(key);
            text
        })
    };
    let secondary = |pos, pressed| Input::PointerButton {
        pos,
        pressed,
        button: PointerButton::Secondary,
        modifiers: Modifiers::NONE,
    };
    // Right-clicking the eligible leaf must keep the ineligible parent in the pick.
    let pos = t.app.viewport.replay_position([2.5, 0.5, 0.]).unwrap();
    t.step(vec![Input::PointerMoved(pos)]);
    t.step(vec![secondary(pos, true), secondary(pos, false)]);
    t.step(vec![]);
    t.step(vec![]);
    let hint = take_hint(&t);
    assert!(hint.contains("with children"), "{hint}");
    assert_eq!(t.app.selected, ids);
    assert!(!t.app.enabled(Action::MakeUnique, &t.ctx));
    egui::Popup::close_all(&t.ctx);

    displayed_tree_objects(&mut t);
    let row = egui::Id::new(format!("qa-tree-row-{root}"));
    let pos = t.ctx.data(|d| d.get_temp(row)).unwrap();
    tree_frame(&mut t, vec![Input::PointerMoved(pos)], Modifiers::NONE);
    for pressed in [true, false] {
        tree_frame(&mut t, vec![secondary(pos, pressed)], Modifiers::NONE);
    }
    tree_frame(&mut t, vec![], Modifiers::NONE);
    assert_eq!(take_hint(&t), hint);
    assert_eq!(t.app.selected, ids);
    egui::Popup::close_all(&t.ctx);

    t.app.chinese = true;
    t.app.run(&t.ctx, Action::Search);
    for events in [
        vec![],
        vec![Input::Text("Make Unique".into())],
        vec![Input::Key {
            key: Key::Enter,
            physical_key: Some(Key::Enter),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    ] {
        t.time += 0.06;
        let _ = t.ctx.run(
            egui::RawInput {
                events,
                time: Some(t.time),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(920., 650.),
                )),
                ..Default::default()
            },
            |ctx| t.app.search_commands(ctx),
        );
    }
    assert!(take_hint(&t).contains("子件"));
    assert!(t.app.tools_open && !t.app.busy);
    assert_eq!(t.app.selected, ids);
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    assert_eq!(t.saved_scene(), before);
}
