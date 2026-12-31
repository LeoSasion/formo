// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

fn frame(t: &mut InputTest, size: Vec2, events: Vec<Input>) -> egui::FullOutput {
    t.time += 0.06;
    let output = t.ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                size / t.ctx.zoom_factor(),
            )),
            time: Some(t.time),
            events,
            ..Default::default()
        },
        |ctx| {
            chrome::fit_workspace(ctx);
            t.app.keyboard(ctx);
            t.app.status(ctx);
            t.app.rail(ctx);
        },
    );
    t.wait_for_model();
    output
}

fn label_bounds(output: &egui::FullOutput, label: &str) -> Rect {
    output
        .shapes
        .iter()
        .find_map(|s| {
            let egui::Shape::Text(text) = &s.shape else {
                return None;
            };
            if text.galley.text() != label {
                return None;
            }
            let bounds = Rect::from_min_size(text.pos, text.galley.size());
            assert!(
                s.clip_rect.expand(1.).contains_rect(bounds),
                "{label}: {bounds:?} in {:?}",
                s.clip_rect
            );
            Some(bounds)
        })
        .unwrap_or_else(|| panic!("missing {label}"))
}

fn click(pos: egui::Pos2) -> Vec<Input> {
    let mut events = vec![Input::PointerMoved(pos)];
    events.extend([true, false].map(|pressed| Input::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    }));
    events
}

#[test]
fn status_layout_selection_uses_the_current_move_key_or_tool_name() {
    let mut t = InputTest::drawing(json!([]));
    let action = Action::Tool(Tool::Move);
    t.app
        .shortcuts
        .test_bindings(action, &["Ctrl+K", "Shift+U"]);
    for chinese in [false, true] {
        t.app.chinese = chinese;
        let hint = t.app.tool_hint(&t.ctx, true);
        assert!(
            hint.ends_with(t.app.t("Ctrl+K moves.", "按 Ctrl+K 移动。")),
            "{hint}"
        );
        let output = frame(&mut t, Vec2::new(1024., 720.), vec![]);
        label_bounds(&output, &hint);
    }
    // The status-only frame above does not draw a viewport. Use an active pane for picks.
    let mut t = mixed_drawing();
    for (x, y) in [(0., 0.), (1., 0.5), (0.5, 0.5), (0.25, 0.25)] {
        t.click(x, y);
        assert!(
            t.app.part_selection.is_some() || !t.app.selected_guides.is_empty(),
            "pick {x}, {y}"
        );
        for chinese in [false, true] {
            t.app.chinese = chinese;
            t.app.shortcuts.test_bindings(action, &["Ctrl+K"]);
            let hint = t.app.tool_hint(&t.ctx, false);
            assert!(
                hint.contains(t.app.t("Press Ctrl+K to move.", "按 Ctrl+K ")),
                "{hint}"
            );
            t.app.shortcuts.test_bindings(action, &[]);
            let unbound = t.app.tool_hint(&t.ctx, false);
            assert!(
                unbound.contains(t.app.t("Use the Move tool.", "使用移动工具。")),
                "{unbound}"
            );
        }
    }
}

#[test]
fn status_layout_selected_images_show_the_current_transform_keys() {
    let mut t = reference_set_fixture();
    t.click(0.5, 1.);
    t.modified(1.75, 1., Modifiers::CTRL);
    assert_eq!(t.app.reference_selection().len(), 2);
    let keys = [
        (Tool::Move, "Ctrl+K"),
        (Tool::Rotate, "F6"),
        (Tool::Scale, "Shift+U"),
    ];
    for chinese in [false, true] {
        t.app.chinese = chinese;
        for (tool, key) in keys {
            t.app.shortcuts.test_bindings(Action::Tool(tool), &[key]);
        }
        let hint = t.app.tool_hint(&t.ctx, false);
        assert!(
            hint.contains(t.app.t(
                "Ctrl+K moves, F6 rotates, Shift+U scales.",
                "Ctrl+K 移动，F6 旋转，Shift+U 缩放，Esc 取消选择。",
            )),
            "{hint}"
        );
        for (tool, _) in keys {
            t.app.shortcuts.test_bindings(Action::Tool(tool), &[]);
        }
        let unbound = t.app.tool_hint(&t.ctx, false);
        assert!(
            unbound.contains(t.app.t("Move, Rotate, Scale.", "移动，旋转，缩放，")),
            "{unbound}"
        );
    }
}

#[test]
fn status_layout_keeps_the_field_and_apply_anchored_across_hints_and_languages() {
    let mut t = InputTest::drawing(json!([]));
    t.key(Key::L);
    t.click(0., 0.);
    t.hover([0.75, 0., 0.]);
    for (w, h) in [(1024., 720.), (1280., 720.), (1920., 1080.)] {
        let size = Vec2::new(w, h);
        let mut prior = None;
        for chinese in [false, true] {
            t.app.chinese = chinese;
            for labels in [true, false] {
                t.app.imports.navigation.sidebar_labels = labels;
                frame(&mut t, size, vec![]);
                frame(&mut t, size, vec![]);
                for error in [None, Some("Check the measured distance. ".repeat(18))] {
                    t.app.error = error;
                    let out = frame(&mut t, size, vec![]);
                    let field = t
                        .ctx
                        .read_response(Workbench::value_field_id())
                        .unwrap()
                        .rect;
                    let apply = label_bounds(&out, if chinese { "应用" } else { "Apply" });
                    let screen = t.ctx.content_rect();
                    assert!(field.width() > 190., "{field:?}");
                    assert!(field.right() < apply.left());
                    assert!(
                        (screen.right() - apply.center().x - 45.5).abs() < 4.,
                        "{apply:?} on {screen:?}"
                    );
                    if let Some((x, button)) = prior {
                        assert!(f32::abs(field.left() - x) < 2.);
                        assert!(f32::abs(apply.center().x - button) < 2.);
                    }
                    prior = Some((field.left(), apply.center().x));
                    if t.app.error.is_some() {
                        assert!(out.shapes.iter().any(|s| matches!(&s.shape,
                            egui::Shape::Text(text) if text.galley.text().starts_with("Check the measured")
                                && text.galley.elided && text.pos.x + text.galley.size().x < field.left())));
                    }
                    t.app.error = None;
                }
            }
        }
    }
    assert!(t.edges().is_empty());
}

#[test]
fn status_layout_shows_two_dimensions_and_applies_once_with_the_mouse() {
    let mut t = InputTest::drawing(json!([]));
    t.app.chinese = false;
    t.key(Key::R);
    t.click(0., 0.);
    t.hover([0.8, 0.6, 0.]);
    let size = Vec2::new(1024., 720.);
    for _ in 0..3 {
        frame(&mut t, size, vec![]);
    }
    let text = "12500mm;9600mm";
    let out = frame(&mut t, size, vec![Input::Text(text.into())]);
    let apply = label_bounds(&out, "Apply").center();
    let readout = label_bounds(&out, text);
    assert!(readout.right() < apply.x);
    assert!(t.ctx.memory(|m| m.has_focus(Workbench::value_field_id())));
    assert!(t.edges().is_empty());
    frame(&mut t, size, click(apply));
    frame(&mut t, size, vec![]);
    assert_eq!(t.edges().len(), 4, "{:?}", t.app.error);
    assert!(t.edges().iter().flatten().any(|p| *p == [12.5, 9.6, 0.]));
    t.history(vec![]);
}

#[test]
fn status_layout_tape_mode_stays_clickable_beside_a_long_notice() {
    let mut t = InputTest::drawing(json!([]));
    t.app.chinese = false;
    t.key(Key::T);
    let size = Vec2::new(1024., 720.);
    for _ in 0..3 {
        frame(&mut t, size, vec![]);
    }
    t.app.command_notice = Some((t.time + 10., "Measure a guide. ".repeat(20)));
    let out = frame(&mut t, size, vec![]);
    let mode = label_bounds(&out, "Guide lines");
    assert!(mode.left() > t.ctx.content_rect().right() - 160.);
    frame(&mut t, size, click(mode.center()));
    assert!(t.app.tape_mode == TapeMode::Points);
    assert!(t.edges().is_empty());
}
