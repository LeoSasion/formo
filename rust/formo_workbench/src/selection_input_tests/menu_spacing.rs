// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

fn text_rect(frame: &egui::FullOutput, label: &str) -> egui::Rect {
    frame
        .shapes
        .iter()
        .find_map(|shape| {
            let egui::Shape::Text(text) = &shape.shape else {
                return None;
            };
            if text.galley.text() != label {
                return None;
            }
            assert!(!text.galley.elided, "truncated {label}");
            let rect = text.visual_bounding_rect();
            assert!(shape.clip_rect.contains_rect(rect), "clipped {label}");
            Some(rect)
        })
        .unwrap_or_else(|| panic!("missing {label}"))
}

fn check_columns(t: &InputTest, frame: &egui::FullOutput, action: Action) {
    let left = text_rect(frame, action.label(&t.app));
    let right = text_rect(frame, &t.app.shortcuts.label(action, &t.ctx));
    assert!((left.center().y - right.center().y).abs() < 5.);
    assert!(right.left() - left.right() >= 12., "{left:?} {right:?}");
}

#[test]
fn menu_spacing_toolbox_and_viewport_keep_both_columns_visible() {
    for chinese in [false, true] {
        let mut t = InputTest::drawing(json!([]));
        t.app.chinese = chinese;
        let before = t.saved_scene();
        let at = egui::pos2(460., 325.);
        t.process_input(vec![Input::PointerMoved(at)]);
        for pressed in [true, false] {
            t.process_input(vec![Input::PointerButton {
                pos: at,
                pressed,
                button: PointerButton::Secondary,
                modifiers: Modifiers::NONE,
            }]);
        }
        t.process_input(vec![]);
        let frame = t.process_input(vec![]);
        check_columns(&t, &frame, Action::PasteInPlace);
        t.key(Key::Escape);

        let toolbox = |t: &mut InputTest, events| {
            t.time += 0.06;
            t.ctx.run(
                egui::RawInput {
                    events,
                    time: Some(t.time),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new())
                        .show(ctx, |ui| {
                            t.app.tools_menu(ui, 56.);
                        });
                },
            )
        };
        let at = egui::pos2(28., 23.);
        toolbox(&mut t, vec![Input::PointerMoved(at)]);
        toolbox(
            &mut t,
            InputTest::modified_block_events(at, at, Modifiers::NONE),
        );
        toolbox(&mut t, vec![]);
        let frame = toolbox(&mut t, vec![]);
        for command in [Action::MoveElement, Action::FillLoops] {
            check_columns(&t, &frame, command);
        }
        assert_eq!(t.saved_scene(), before);
    }
}

#[test]
fn menu_spacing_panel_options_shows_the_last_command_in_a_short_window() {
    for chinese in [false, true] {
        let mut t = InputTest::drawing(json!([]));
        t.app.chinese = chinese;
        t.app.inspector_open = Some(true);
        t.app.imports.navigation.sidebar_labels = true;
        t.app.panel = Panel::Structure;
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1463., 823.));
        let mut draw = |events| {
            t.time += 0.06;
            t.ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    time: Some(t.time),
                    ..Default::default()
                },
                |ctx| {
                    egui::TopBottomPanel::top("header")
                        .exact_height(126.)
                        .show(ctx, |_| {});
                    t.app.inspector(ctx);
                },
            )
        };
        let at = egui::pos2(screen.right() - 14., 150.);
        draw(vec![]);
        draw(vec![Input::PointerMoved(at)]);
        draw(InputTest::modified_block_events(at, at, Modifiers::NONE));
        draw(vec![]);
        let frame = draw(vec![]);
        check_columns(&t, &frame, Action::Delete);
        let last = text_rect(&frame, Action::TogglePanel.label(&t.app));
        assert!(screen.shrink(14.).contains_rect(last));
    }
}

#[test]
fn menu_spacing_search_separates_the_field_and_first_result() {
    for chinese in [false, true] {
        let mut t = InputTest::new();
        t.app.chinese = chinese;
        t.app.run(&t.ctx, Action::Search);
        let mut draw = |events| {
            t.ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    t.app.search_commands(ctx);
                },
            )
        };
        draw(vec![]);
        draw(vec![Input::Text("m".into())]);
        let frame = draw(vec![]);
        let action = Action::Tool(Tool::Move);
        check_columns(&t, &frame, action);
        let clear = text_rect(&frame, "×");
        let first = text_rect(&frame, action.label(&t.app));
        let pitch = first.center().y - clear.center().y;
        assert!((pitch - 53.).abs() <= 4., "{clear:?} {first:?}");
    }
}

#[test]
fn menu_spacing_view_layout_keeps_two_aligned_columns_and_a_clear_footer() {
    for chinese in [false, true] {
        let mut t = InputTest::new();
        t.app.chinese = chinese;
        let mut draw = |events| {
            t.time += 0.06;
            t.ctx.run(
                egui::RawInput {
                    events,
                    time: Some(t.time),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new())
                        .show(ctx, |ui| {
                            t.app.view_layout_button(ui, 68.);
                        });
                },
            )
        };
        let at = egui::pos2(32., 23.);
        draw(vec![Input::PointerMoved(at)]);
        draw(InputTest::modified_block_events(at, at, Modifiers::NONE));
        draw(vec![]);
        let out = draw(vec![]);
        let rect = |en, cn| text_rect(&out, t.app.t(en, cn));
        let left = rect("Side by side", "左右双视");
        let right = rect("Three left", "左大三视");
        let first = rect("Single", "单视图");
        let last = rect("Wide left", "左宽双视");
        let footer = text_rect(&out, Action::ExpandView.label(&t.app));
        assert!((left.left() - first.left()).abs() < 2.0);
        assert!((left.center().y - right.center().y).abs() < 3.);
        assert!(right.left() - left.right() >= 62.);
        assert!(left.center().y - first.center().y >= 48.);
        assert!(footer.top() - last.bottom() >= 30.);
        assert!((footer.left() - rect("View layout", "视口布局").left()).abs() < 3.);
    }
}

#[test]
fn menu_spacing_about_keeps_actions_visible_and_has_no_single_tab() {
    for chinese in [false, true] {
        let mut t = InputTest::new();
        t.app.chinese = chinese;
        t.app.run(&t.ctx, Action::About);
        for size in [egui::vec2(1280., 720.), egui::vec2(640., 460.)] {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
            let mut out = egui::FullOutput::default();
            for _ in 0..4 {
                out = t.ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ctx| t.app.about_dialog(ctx),
                );
            }
            let rect = |en, cn| text_rect(&out, t.app.t(en, cn));
            let title = rect("About FORMO", "关于 FORMO");
            let copy = rect("Copy diagnostics", "复制诊断信息");
            let close = rect("Close", "关闭");
            assert!(screen.shrink(14.).contains_rect(title));
            assert!(copy.right() < close.left() && screen.shrink(14.).contains_rect(close));
            if size.y >= 720. {
                let version = t.app.t("Version", "版本");
                assert!(out.shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == version)).count() <= 1);
                assert!(
                    rect("Graphics adapter", "图形适配器").bottom()
                        < rect("Resources", "资源").top() - 22.
                );
            }
        }
    }
}

fn hover_menu(
    ctx: &Context,
    at: egui::Pos2,
    mut draw: impl FnMut(&mut egui::Ui),
) -> egui::FullOutput {
    ctx.style_mut(|style| {
        style.interaction.tooltip_delay = 0.;
        style.interaction.show_tooltips_only_when_still = false;
    });
    let mut out = egui::FullOutput::default();
    for _ in 0..5 {
        out = ctx.run(
            egui::RawInput {
                events: vec![Input::PointerMoved(at)],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::new())
                    .show(ctx, |ui| {
                        chrome::menu_style(ui.style_mut());
                        ui.scope(|ui| draw(ui));
                    });
            },
        );
    }
    out
}

#[test]
fn menu_spacing_custom_shortcuts_preserve_the_command_and_disabled_reason() {
    let ctx = Context::default();
    chrome::setup(&ctx);
    let keys = "Ctrl+4 / Ctrl+Shift+F4";
    for (label, width) in [("Isometric", 183.), ("等轴测", 155.)] {
        for enabled in [true, false] {
            let frame = hover_menu(&ctx, egui::pos2(56., 19.), |ui| {
                ui.set_width(width);
                let row = chrome::menu_row(ui, label, keys, false, enabled);
                assert!(row.rect.width() <= width + 1.);
                row.on_disabled_hover_text("No selection");
                ui.set_width(376.);
                chrome::menu_row(ui, label, keys, false, true);
            });
            let name = text_rect(&frame, label);
            let primary = text_rect(&frame, "Ctrl+4");
            assert!(primary.left() - name.right() >= 12.);
            assert!(text_rect(&frame, keys).top() > name.bottom());
            text_rect(&frame, &format!("{label}\n{keys}"));
            if !enabled {
                text_rect(&frame, "No selection");
            }
        }
    }
}

#[test]
fn menu_spacing_same_name_open_projects_show_their_own_paths() {
    let mut t = InputTest::drawing(json!([]));
    let name = "Apartment roof study.fm";
    let first = format!("west/{name}");
    let second = format!("east/{name}");
    t.app.document_name = name.into();
    t.app.document_path = Some(first.clone().into());
    let scene = t.app.native.as_ref().unwrap().run(Job::New).unwrap();
    t.app.before_project_snapshot(&scene, &Update::Opened);
    t.app.apply_snapshot(scene, Update::Opened, None);
    t.app.document_name = name.into();
    t.app.document_path = Some(second.clone().into());
    let mut frame = |at| hover_menu(&t.ctx, at, |ui| t.app.project_menu(ui));
    let initial = frame(egui::pos2(400., 20.));
    let rows: Vec<_> = initial
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(text) if text.galley.text() == name => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .collect();
    assert!(rows.len() >= 2);
    text_rect(&frame(rows[0]), &second);
    text_rect(&frame(rows[1]), &first);
}
