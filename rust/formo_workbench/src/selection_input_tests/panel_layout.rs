// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

fn draw(t: &mut InputTest, width: f32, panel: Panel, events: Vec<Input>) -> egui::FullOutput {
    t.time += 0.18;
    t.ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width + 18., 650.),
            )),
            time: Some(t.time),
            events,
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default()
                // Both libraries sit inside the inspector's side margins.
                .frame(egui::Frame::new().inner_margin(egui::Margin {
                    right: 18,
                    ..Default::default()
                }))
                .show(ctx, |ui| match panel {
                    Panel::Components => t.app.component_library(ui),
                    Panel::Display => t.app.appearance_panel(ui),
                    Panel::Styles => t.app.styles_panel(ui),
                    _ => unreachable!(),
                });
        },
    )
}

fn center(frame: &egui::FullOutput, label: &str) -> egui::Pos2 {
    frame
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == label => Some(t.pos + t.galley.size() * 0.5),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing {label}"))
}

fn click_right(t: &mut InputTest, width: f32, panel: Panel, label: &str) {
    draw(t, width, panel, vec![]);
    let frame = draw(t, width, panel, vec![]);
    let pos = egui::pos2(width - 3., center(&frame, label).y);
    let events = InputTest::modified_block_events(pos, pos, Modifiers::NONE);
    draw(t, width, panel, events);
}

#[test]
fn panel_layout_component_search_tabs_and_actions_fit_both_widths() {
    for chinese in [false, true] {
        for width in [265., 353.] {
            let (mut t, _, _) = tree_instance_fixture();
            t.app.chinese = chinese;
            t.app.run(&t.ctx, Action::ShowPanel(Panel::Components));
            let before = t.saved_scene();
            draw(&mut t, width, Panel::Components, vec![]);
            let frame = draw(&mut t, width, Panel::Components, vec![]);
            let at = |name: &str| {
                t.ctx
                    .data(|d| d.get_temp::<egui::Pos2>(egui::Id::new(name)))
                    .unwrap()
            };
            let search = at("qa-library-search");
            let tab = at("qa-library-tab-document");
            let insert = at("qa-library-insert");
            let select = at("qa-library-select");
            let gap = tab.y - search.y - 36.;
            assert!((gap - 16.).abs() <= 1., "{tab:?} {search:?}");
            for action in [insert, select] {
                assert!(action.x > 0. && action.x < width && action.y + 20. <= 650.);
            }
            let title = if chinese { "本文件" } else { "In This File" };
            let copies = frame
                .shapes
                .iter()
                .filter(|s| {
                    matches!(&s.shape,
                        egui::Shape::Text(text) if text.galley.text() == title
                    )
                })
                .count();
            assert_eq!(copies, 1, "the tab already names the source");
            assert_eq!(t.saved_scene(), before);
        }
    }
}

#[test]
fn panel_layout_display_and_style_choices_use_the_right_edge() {
    for chinese in [false, true] {
        for width in [265., 353.] {
            let mut t = InputTest::new();
            t.app.chinese = chinese;
            t.app.run(&t.ctx, Action::ShowPanel(Panel::Display));
            let before = t.saved_scene();
            click_right(
                &mut t,
                width,
                Panel::Display,
                if chinese {
                    "样式库…"
                } else {
                    "Style Library…"
                },
            );
            assert!(t.app.panel == Panel::Styles);
            click_right(
                &mut t,
                width,
                Panel::Styles,
                if chinese {
                    "轮廓线帽"
                } else {
                    "Profile cap"
                },
            );
            let options = draw(&mut t, width, Panel::Styles, vec![]);
            center(
                &options,
                if chinese {
                    "延长方头"
                } else {
                    "Square extended"
                },
            );
            assert_eq!(t.saved_scene(), before);
        }
    }
}

fn run_command_query(t: &mut InputTest, query: &str) {
    t.app.run(&t.ctx, Action::Search);
    for events in [
        vec![],
        vec![Input::Text(query.into())],
        vec![Input::Key {
            key: Key::Enter,
            pressed: true,
            physical_key: Some(Key::Enter),
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    ] {
        let _ = t.ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| t.app.search_commands(ctx),
        );
    }
}

#[test]
fn command_search_prefers_the_actual_key_to_an_unrelated_substring() {
    for chinese in [false, true] {
        for (key, tool) in [("M", Tool::Move), ("p", Tool::Extrude), (" L ", Tool::Line)] {
            let mut t = InputTest::new();
            t.app.chinese = chinese;
            let before = t.saved_scene();
            run_command_query(&mut t, key);
            assert_eq!(t.app.tool, tool, "{key}, chinese = {chinese}");
            assert!(!t.app.tools_open);
            assert_eq!(t.saved_scene(), before);
        }
    }
}

#[test]
fn push_pull_is_found_by_both_names_without_changing_the_binding() {
    for (chinese, query) in [
        (false, "推拉"),
        (true, "Push/Pull"),
        (false, "拉伸"),
        (true, "extrude"),
        (true, "push pull"),
        (false, "pushpull"),
    ] {
        let mut t = InputTest::new();
        t.app.chinese = chinese;
        let before = t.saved_scene();
        let tool = Action::Tool(Tool::Extrude);
        assert_eq!(
            tool.label(&t.app),
            if chinese { "推拉" } else { "Push/Pull" }
        );
        run_command_query(&mut t, query);
        assert!(!t.app.tools_open && t.app.tool == Tool::Extrude, "{query}");
        t.key(Key::Space);
        t.key(Key::P);
        assert_eq!(t.app.tool, Tool::Extrude);
        assert_eq!(t.saved_scene(), before);
    }
}

#[test]
fn command_search_finds_the_section_panel_under_both_chinese_names() {
    for chinese in [false, true] {
        for term in ["剖面与标注", "截面与标注", "Section & Annotations"] {
            let mut t = InputTest::new();
            t.app.chinese = chinese;
            let before = t.saved_scene();
            run_command_query(&mut t, term);
            assert!(
                !t.app.tools_open && t.app.panel == Panel::Annotations,
                "{term}"
            );
            assert_eq!(t.saved_scene(), before);
        }
    }
}

#[test]
fn command_search_disabled_binding_never_invokes_a_name_match() {
    let mut t = InputTest::new();
    let before = t.saved_scene();
    t.app.busy = true;
    assert!(!t.app.enabled(Action::Tool(Tool::Move), &t.ctx));
    assert!(t.app.enabled(Action::About, &t.ctx));
    run_command_query(&mut t, "m");
    assert!(
        t.app.tools_open,
        "M must not open About FORMO during a pending edit"
    );
    assert_eq!(t.app.command_search, "m");
    // After Enter on an unavailable tool, continue with another suggestion.
    let _ = t.ctx.run(
        egui::RawInput {
            events: vec![Input::Key {
                key: Key::ArrowDown,
                pressed: true,
                physical_key: None,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        },
        |ctx| t.app.search_commands(ctx),
    );
    assert_eq!(t.app.command_choice, 1);
    t.app.busy = false;
    assert_eq!(t.saved_scene(), before);
}
