// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

fn panel_key(key: Key) -> [Input; 2] {
    [true, false].map(|pressed| Input::Key {
        key,
        physical_key: Some(key),
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    })
}

#[test]
fn review_new_document_warns_once_on_missing_custom_figure_and_preserves_preferences() {
    for chinese in [true, false] {
        let mut t = InputTest::drawing(json!([]));
        t.app.chinese = chinese;
        let host = t.app.native.clone().unwrap();
        let mut defaults = host.figure();
        defaults.enabled = true;
        defaults.pick = "custom".into();
        host.set_figure(defaults.clone());
        t.app.connect(&t.ctx);
        t.wait_for_model();
        assert!(t.app.error.is_none(), "{:?}", t.app.error);
        assert_eq!(t.saved_scene()["groups"][0]["name"], "Engineer");
        let notice = t
            .app
            .command_notice
            .clone()
            .expect("custom figure fallback notice");
        assert!(
            notice
                .1
                .contains(if chinese { "工程师" } else { "Engineer" })
        );
        t.step(vec![]);
        assert_eq!(t.app.command_notice.as_ref(), Some(&notice));
        assert_eq!(host.figure(), defaults);
        let refresh = host
            .run(Job::Refresh(t.app.session.clone().unwrap()))
            .unwrap();
        assert!(!refresh.scale_figure_fallback);
    }
}

#[test]
fn review_folder_commit_key_on_either_side_does_not_submit_and_escape_only_cancels_preedit() {
    use egui::ImeEvent::{Commit, Disabled, Enabled, Preedit};
    let mut t = InputTest::drawing(json!([]));
    t.app.chinese = false;
    t.app.inspector_open = Some(true);
    t.app.run(&t.ctx, Action::ShowPanel(Panel::Layers));
    click_tree_control(&mut t, egui::Id::new("qa-folder-new"), Modifiers::NONE);
    tree_frame(&mut t, vec![], Modifiers::NONE);
    modified_tree_key(&mut t, Key::A, Modifiers::CTRL | Modifiers::COMMAND);
    let mut events = vec![Input::Text("Ax".into())];
    events.extend(panel_key(Key::Backspace));
    events.extend([Input::Ime(Enabled), Input::Ime(Preedit("bei".into()))]);
    events.extend(panel_key(Key::Enter));
    events.extend([Input::Ime(Commit("北".into())), Input::Ime(Disabled)]);
    tree_frame(&mut t, events, Modifiers::NONE);
    assert!(t.app.layer_folders.is_empty());
    let mut events = vec![
        Input::Ime(Enabled),
        Input::Ime(Preedit("qiang".into())),
        Input::Ime(Commit("墙".into())),
        Input::Ime(Disabled),
    ];
    events.extend(panel_key(Key::Enter));
    tree_frame(&mut t, events, Modifiers::NONE);
    assert!(t.app.layer_folders.is_empty());
    tree_frame(
        &mut t,
        vec![Input::Ime(Enabled), Input::Ime(Preedit("nan".into()))],
        Modifiers::NONE,
    );
    modified_tree_key(&mut t, Key::Escape, Modifiers::NONE);
    tree_frame(&mut t, vec![Input::Ime(Disabled)], Modifiers::NONE);
    assert!(t.app.layer_folders.is_empty());
    modified_tree_key(&mut t, Key::Enter, Modifiers::NONE);
    assert_eq!(t.app.layer_folders.len(), 1, "{:?}", t.app.error);
    assert_eq!(t.app.layer_folders[0].name, "A北墙");
    t.reopen();
    assert_eq!(t.app.layer_folders[0].name, "A北墙");
}

#[test]
fn review_leader_keep_only_first_commit_when_next_preedit_is_cancelled() {
    let mut t = InputTest::drawing(json!([{"op":"rectangle","size":[4,4]}]));
    t.key(Key::X);
    t.point([0.5, 0.5, 0.]);
    t.point([1., 3., 0.]);
    t.step(vec![]);
    assert!(t.app.annotation_modal());
    let original = t.saved_scene();
    t.step(
        [true, false]
            .map(|pressed| Input::Key {
                key: Key::A,
                physical_key: Some(Key::A),
                pressed,
                repeat: false,
                modifiers: Modifiers::COMMAND,
            })
            .to_vec(),
    );
    t.step(vec![Input::Text("Wall ".into())]);
    t.step(vec![
        Input::Ime(egui::ImeEvent::Enabled),
        Input::Ime(egui::ImeEvent::Preedit("bei".into())),
    ]);
    // A repaint can contain both the completed composition and the start of the next one.
    t.step(vec![
        Input::Ime(egui::ImeEvent::Commit("北".into())),
        Input::Ime(egui::ImeEvent::Disabled),
        Input::Ime(egui::ImeEvent::Enabled),
        Input::Ime(egui::ImeEvent::Preedit("qiang".into())),
    ]);
    t.step(vec![Input::Ime(egui::ImeEvent::Disabled)]);
    assert_eq!(t.saved_scene(), original);
    t.submit_text(None);
    assert_eq!(t.saved_scene()["text_labels"][0]["text"], "Wall 北");
}

#[test]
fn scene_visibility_follows_layer_names_and_native_history() {
    let mut app = InputTest::drawing(json!([])).app;
    let projects = app.native.take().unwrap();
    let session = app.session.clone().unwrap();
    let mut recall = |layers: &[(&str, bool)], native: bool| {
        app.native = native.then(|| projects.clone());
        let mut snapshot = projects.run(Job::Refresh(session.clone())).unwrap();
        for &(name, visible) in layers {
            let mut layer = snapshot.layers[0].clone();
            layer.name = name.into();
            layer.visible = visible;
            snapshot.layers.push(layer);
        }
        let old = app.document_edits.current.local;
        app.apply_snapshot(snapshot, Update::SceneShown, None);
        app.document_edits.current.local - old
    };
    assert_eq!(recall(&[("A", true), ("B", false)], false), 0);
    assert_eq!(recall(&[("B", false), ("A", true)], false), 0);
    assert_eq!(recall(&[("A", true), ("C", true)], false), 0);
    assert_eq!(recall(&[("C", false), ("A", true)], false), 1);
    assert_eq!(recall(&[("C", true), ("A", true)], true), 0);
}

#[test]
fn review_layer_folder_cancelled_preedit_is_not_saved() {
    let mut t = InputTest::drawing(json!([{"op":"rectangle","size":[4,4]}]));
    t.app.chinese = false;
    t.app.inspector_open = Some(true);
    t.app.run(&t.ctx, Action::ShowPanel(Panel::Layers));
    click_tree_control(&mut t, egui::Id::new("qa-folder-new"), Modifiers::NONE);
    tree_frame(&mut t, vec![], Modifiers::NONE);
    modified_tree_key(&mut t, Key::A, Modifiers::CTRL | Modifiers::COMMAND);
    tree_frame(&mut t, vec![Input::Text("Floor".into())], Modifiers::NONE);
    tree_frame(
        &mut t,
        vec![
            Input::Ime(egui::ImeEvent::Enabled),
            Input::Ime(egui::ImeEvent::Preedit("bei".into())),
        ],
        Modifiers::NONE,
    );
    tree_frame(
        &mut t,
        vec![Input::Ime(egui::ImeEvent::Disabled)],
        Modifiers::NONE,
    );
    assert!(t.app.layer_folders.is_empty());
    click_layer_control(&mut t, "Save", PointerButton::Primary);
    assert!(t.app.error.is_none(), "{:?}", t.app.error);
    assert_eq!(t.app.layer_folders.len(), 1);
    assert_eq!(t.app.layer_folders[0].name, "Floor");
}

#[test]
fn review_eye_after_anchor_undo_targets_drawing_layer_not_namesake_folder() {
    check_namesake_layer(false);
}

#[test]
fn review_lock_after_anchor_undo_targets_drawing_layer_not_namesake_folder() {
    check_namesake_layer(true);
}

fn check_namesake_layer(lock: bool) {
    let mut t = InputTest::drawing(json!([
        {"op":"define_layer","name":"A"},
        {"op":"define_layer","name":"Z"}
    ]));
    for command in [
        json!({"op":"edit_layer_folder","edit":{"kind":"create","name":"A"}}),
        json!({"op":"edit_layer_folder","edit":{"kind":"move","parent":"A","layers":["Z"]}}),
        json!({"op":"layer_active","layer":"A"}),
        json!({"op":"layer_add","name":"B"}),
    ] {
        t.app.edit(&t.ctx, command);
        t.step(vec![]);
    }
    t.app.inspector_open = Some(true);
    t.app.run(&t.ctx, Action::ShowPanel(Panel::Layers));
    click_tree_control(&mut t, egui::Id::new("qa-folder-row-A"), Modifiers::NONE);
    click_tree_control(&mut t, egui::Id::new("qa-layer-row-B"), Modifiers::CTRL);
    assert!(t.app.layer_rows.names.contains("B"));
    t.app.undo(&t.ctx);
    t.wait_for_model();
    assert_eq!(t.app.active_layer, "A");
    assert!(!t.app.layers.iter().any(|l| l.name == "B"));
    let flags = |t: &InputTest| {
        ["A", "Z"].map(|n| {
            let layer = t.app.layers.iter().find(|l| l.name == n).unwrap();
            (layer.visible, layer.locked)
        })
    };
    let initial = [(true, false); 2];
    let expected = [(lock, lock), (true, false)];
    assert_eq!(flags(&t), initial);
    let id = if lock {
        "qa-layer-lock-A"
    } else {
        "qa-layer-eye-A"
    };
    click_tree_control(&mut t, egui::Id::new(id), Modifiers::NONE);
    assert!(t.app.error.is_none(), "{:?}", t.app.error);
    assert_eq!(flags(&t), expected);
    t.app.undo(&t.ctx);
    t.wait_for_model();
    assert_eq!(flags(&t), initial);
    t.app.run(&t.ctx, Action::Redo);
    t.wait_for_model();
    assert_eq!(flags(&t), expected);
    t.reopen();
    assert_eq!(flags(&t), expected);
}

#[test]
fn review_short_group_context_menu_reaches_both_ends() {
    check_short_menu(false, 750.);
    check_short_menu(true, 640.);
}

fn check_short_menu(chinese: bool, height: f32) {
    let mut t = InputTest::drawing(json!([{"op":"rectangle", "size":[1,1]}]));
    t.app.chinese = chinese;
    t.click(0.5, 0.5);
    t.click(0.5, 0.5);
    regroup_shortcut(&mut t, Key::G, false);
    assert!(t.app.enabled(Action::Explode, &t.ctx));
    t.reopen();
    t.view(crate::viewport::CubeFace::Top);
    let before = t.saved_scene();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1500., height));
    let frame = |t: &mut InputTest, events: Vec<Input>| {
        t.time += 0.06;
        t.ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                events,
                time: Some(t.time),
                ..Default::default()
            },
            |ctx| {
                chrome::fit_workspace(ctx);
                t.app.keyboard(ctx);
                t.app.status(ctx);
                egui::CentralPanel::default()
                    .frame(egui::Frame::new())
                    .show(ctx, |ui| {
                        t.app.model_panes(ui, None, None);
                    });
            },
        )
    };
    for _ in 0..3 {
        frame(&mut t, vec![]);
    }
    let pos = t.app.viewport.replay_position([0.5, 0.5, 0.]).unwrap();
    frame(&mut t, vec![Input::PointerMoved(pos)]);
    frame(
        &mut t,
        [true, false]
            .map(|pressed| Input::PointerButton {
                pos,
                pressed,
                button: PointerButton::Secondary,
                modifiers: Modifiers::NONE,
            })
            .into(),
    );
    assert!(t.app.enabled(Action::EnterGroup, &t.ctx));
    assert!(t.app.can_flip_selection());
    let texts = |output: &egui::FullOutput| {
        output
            .shapes
            .iter()
            .filter_map(|s| {
                let egui::Shape::Text(text) = &s.shape else {
                    return None;
                };
                let bounds = s.shape.visual_bounding_rect();
                let visible = s.clip_rect.intersect(screen).contains_rect(bounds);
                Some((text.galley.text().to_owned(), bounds, visible))
            })
            .collect::<Vec<_>>()
    };
    for _ in 0..3 {
        frame(&mut t, vec![]);
    }
    let initial = texts(&frame(&mut t, vec![]));
    let over = initial
        .iter()
        .filter(|(_, _, visible)| *visible)
        .find(|(text, _, _)| {
            text == Action::Hide.label(&t.app) || text == Action::Copy.label(&t.app)
        })
        .unwrap_or_else(|| panic!("no visible menu body: {initial:?}"))
        .1
        .center();
    frame(&mut t, vec![Input::PointerMoved(over)]);
    let mut missing = Vec::new();
    for (dy, label) in [
        (500., Action::EnterGroup.label(&t.app)),
        (-500., t.app.t("Flip Along", "沿轴翻转")),
    ] {
        frame(
            &mut t,
            vec![Input::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0., dy),
                modifiers: Modifiers::NONE,
            }],
        );
        for _ in 0..10 {
            frame(&mut t, vec![]);
        }
        let after = texts(&frame(&mut t, vec![]));
        if !after
            .iter()
            .any(|(name, _, visible)| name == label && *visible)
        {
            missing.push((label, after));
        }
    }
    assert!(
        missing.is_empty(),
        "unreachable group menu items at {screen:?}: {missing:?}"
    );
    frame(&mut t, panel_key(Key::Escape).into());
    for _ in 0..3 {
        frame(&mut t, vec![]);
    }
    assert!(!egui::Popup::is_any_open(&t.ctx));
    frame(&mut t, vec![Input::PointerMoved(pos)]);
    frame(
        &mut t,
        [true, false]
            .map(|pressed| Input::PointerButton {
                pos,
                pressed,
                button: PointerButton::Secondary,
                modifiers: Modifiers::NONE,
            })
            .into(),
    );
    for _ in 0..3 {
        frame(&mut t, vec![]);
    }
    let reopened = texts(&frame(&mut t, vec![]));
    assert!(
        reopened
            .iter()
            .any(|(name, _, visible)| *visible && name == Action::EnterGroup.label(&t.app)),
        "fresh menu retained scroll offset: {reopened:?}"
    );
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn review_folder_refocus_and_cancel_same_frame_preedit_keeps_saved_name() {
    use egui::ImeEvent::{Disabled, Enabled, Preedit};
    let mut t = InputTest::drawing(json!([]));
    t.app.chinese = false;
    t.app.inspector_open = Some(true);
    t.app.run(&t.ctx, Action::ShowPanel(Panel::Layers));
    click_tree_control(&mut t, egui::Id::new("qa-folder-new"), Modifiers::NONE);
    tree_frame(&mut t, vec![], Modifiers::NONE);
    modified_tree_key(&mut t, Key::A, Modifiers::CTRL | Modifiers::COMMAND);
    tree_frame(&mut t, vec![Input::Text("Floor".into())], Modifiers::NONE);
    let folder = t.ctx.memory(|m| m.focused()).expect("folder editor");

    // Move focus through the real search field, then click back into the editor.
    click_tree_control(&mut t, egui::Id::new("qa-layer-search"), Modifiers::NONE);
    let search = egui::Id::new(("layer-search", &t.app.session));
    assert_ne!(folder, search);
    let pos = t
        .ctx
        .data(|d| d.get_temp(egui::Id::new("qa-folder-input")))
        .unwrap();
    tree_frame(&mut t, vec![Input::PointerMoved(pos)], Modifiers::NONE);
    assert!(t.ctx.memory(|m| m.has_focus(search)));
    let mut events = [true, false]
        .map(|pressed| Input::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        })
        .to_vec();
    events.extend([Input::Ime(Enabled), Input::Ime(Preedit("bei".into()))]);
    tree_frame(&mut t, events, Modifiers::NONE);
    assert!(t.ctx.memory(|m| m.has_focus(folder)));
    tree_frame(&mut t, vec![Input::Ime(Disabled)], Modifiers::NONE);
    assert!(t.app.layer_search.is_empty());
    assert!(t.app.layer_folders.is_empty());
    click_layer_control(&mut t, "Save", PointerButton::Primary);
    assert!(t.app.error.is_none(), "{:?}", t.app.error);
    assert_eq!(t.app.layer_folders.len(), 1);
    assert_eq!(t.app.layer_folders[0].name, "Floor");
}
