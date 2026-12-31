// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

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
