// SPDX-License-Identifier: GPL-3.0-or-later
//! Keyboard and viewport routes must describe the same selection.
use super::*;
use std::sync::Arc;

fn state(t: &InputTest) -> serde_json::Value {
    json!([
        t.app.modeling.revision(),
        t.app.can_undo,
        t.app.can_redo,
        t.app.dirty,
        t.app.python_console.edit_ids,
        t.saved_scene()
    ])
}

fn blocked(t: &mut InputTest, key: Key) {
    let before = state(t);
    let selected = t.app.selected.clone();
    let rows = t.app.part_selection.clone().unwrap();
    let copy = key == Key::C;
    let action = if copy { Action::Copy } else { Action::Cut };
    assert!(!t.app.enabled(action, &t.ctx));
    t.app.command_notice = None;
    t.clipboard_key(key);
    assert_eq!(state(t), before);
    assert_eq!(t.app.selected, selected);
    assert!(Arc::ptr_eq(t.app.part_selection.as_ref().unwrap(), &rows));
    assert!(t.app.dialog.is_none() && t.app.pending_cut.is_none() && t.app.confirm.is_none());
    assert!(!t.app.paste_pending);
    let (expires, notice) = t
        .app
        .command_notice
        .as_ref()
        .expect("explain rejected shortcut");
    assert!(*expires > t.time);
    let (reason, effect) = match (t.app.chinese, copy) {
        (false, true) => ("vertex", "clipboard was cleared"),
        (false, false) => ("vertices", "clipboard is unchanged"),
        (true, true) => ("顶点", "已清空内部几何剪贴板"),
        (true, false) => ("顶点", "内部几何剪贴板内容未变"),
    };
    assert!(
        notice.contains(reason) && notice.contains(effect),
        "{notice}"
    );
}

#[test]
fn selection_feedback_unrelated_vertex_explains_clearing_a_previous_copy() {
    for chinese in [false, true] {
        let mut t = InputTest::new();
        t.app.chinese = chinese;
        t.click(2.5, 0.5);
        t.clipboard_key(Key::C);
        assert!(t.app.current_clip().is_some());
        t.time += 0.8;
        t.click(0.5, 0.5);
        t.modified(2., 1., Modifiers::CTRL);
        assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [1, 0, 1]);
        blocked(&mut t, Key::C);
        assert!(t.app.clip.is_none() && !t.app.enabled(Action::Paste, &t.ctx));
        t.clipboard_key(Key::V);
        assert!(!t.app.paste_pending);
    }
}

#[test]
fn selection_feedback_covered_corner_copies_and_cancelled_cut_keeps_the_frozen_clip() {
    for face in [false, true] {
        let mut t = endpoint_copy_pick(face, true);
        t.app.chinese = face;
        assert!(t.app.enabled(Action::Copy, &t.ctx));
        t.clipboard_key(Key::C);
        let saved = t.app.current_clip().unwrap().frozen.clone().unwrap();
        let before = state(&t);
        let rows = t.app.part_selection.clone().unwrap();
        assert!(t.app.enabled(Action::Cut, &t.ctx));
        t.clipboard_key(Key::X);
        assert!(matches!(t.app.dialog, Some(actions::Dialog::Remove(_))));
        t.dialog_key(Key::Escape, None);
        t.step(vec![]);
        assert_eq!(state(&t), before);
        assert!(t.app.pending_cut.is_none());
        assert!(Arc::ptr_eq(t.app.part_selection.as_ref().unwrap(), &rows));
        assert!(Arc::ptr_eq(
            &saved,
            t.app.current_clip().unwrap().frozen.as_ref().unwrap()
        ));
        t.clipboard_key(Key::V);
        assert!(t.app.paste_pending);
        t.key(Key::Escape);
        assert!(!t.app.paste_pending);
        assert_eq!(state(&t), before);

        let mut unrelated = endpoint_copy_pick(face, false);
        unrelated.app.chinese = face;
        blocked(&mut unrelated, Key::X);
    }
}

fn context_clear(t: &mut InputTest, point: [f32; 3]) {
    let id = egui::Id::new("qa-context-clear-selection");
    t.ctx.data_mut(|d| d.remove::<egui::Pos2>(id));
    let pos = t.app.viewport.replay_position(point).unwrap();
    t.step(vec![Input::PointerMoved(pos)]);
    t.step(
        [true, false]
            .map(|pressed| Input::PointerButton {
                pos,
                pressed,
                button: PointerButton::Secondary,
                modifiers: Modifiers::NONE,
            })
            .to_vec(),
    );
    t.step(vec![]);
    t.step(vec![]);
    let target = t
        .ctx
        .data(|d| d.get_temp::<egui::Pos2>(id))
        .expect("clear selection in the viewport menu");
    t.step(vec![Input::PointerMoved(target)]);
    for pressed in [true, false] {
        t.step(vec![Input::PointerButton {
            pos: target,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        }]);
    }
    t.step(vec![]);
}

fn cleared(t: &InputTest) {
    assert!(t.app.selected.is_empty() && t.app.hidden_selection.is_empty());
    assert!(t.app.part_selection.is_none() && t.app.focused_object.is_none());
    assert!(t.app.command_notice.is_none() && t.app.array_seed.is_none());
    assert!(!t.app.enabled(Action::SelectNone, &t.ctx));
    assert!(t.app.dialog.is_none() && t.app.confirm.is_none());
}

#[test]
fn selection_feedback_context_and_ctrl_t_clear_mixed_rows_inside_the_same_group() {
    let mut t = open_mixed_group(false);
    assert_eq!(t.app.python_console.edit_ids.len(), 1);
    let before = state(&t);
    for menu in [false, true] {
        t.time += 0.8;
        t.click(1., 0.5);
        t.modified(2.5, 0.5, Modifiers::CTRL);
        assert_eq!(t.app.selected.len(), 2);
        let pick = t.app.part_selection.as_ref().unwrap();
        assert_eq!(pick.counts(), [0, 1, 0]);
        assert!(pick.parts().any(|p| p.closed()));
        if menu {
            context_clear(&mut t, [1., 0., 0.]);
        } else {
            regroup_shortcut(&mut t, Key::T, false);
        }
        cleared(&t);
        assert_eq!(state(&t), before);
    }
}

#[test]
fn selection_feedback_group_edge_and_unrelated_corner_keep_the_scope_and_clip_on_cut() {
    let mut t = open_mixed_group(false);
    assert_eq!(t.app.python_console.edit_ids.len(), 1);
    t.time += 0.8;
    t.click(0.5, 0.5);
    t.clipboard_key(Key::C);
    let old = t.app.current_clip().unwrap().frozen.clone().unwrap();
    t.time += 0.8;
    t.click(1., 0.5);
    t.modified(0., 1., Modifiers::CTRL);
    assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [1, 1, 0]);
    let before = state(&t);
    blocked(&mut t, Key::X);
    assert!(Arc::ptr_eq(
        &old,
        t.app.current_clip().unwrap().frozen.as_ref().unwrap()
    ));
    blocked(&mut t, Key::C);
    assert!(t.app.clip.is_none());
    regroup_shortcut(&mut t, Key::T, false);
    cleared(&t);
    assert_eq!(state(&t), before);
}

#[test]
fn selection_feedback_context_clears_a_face_and_the_blocked_copy_notice() {
    for chinese in [true, false] {
        let mut t = endpoint_copy_pick(true, false);
        t.app.chinese = chinese;
        let before = state(&t);
        blocked(&mut t, Key::C);
        context_clear(&mut t, [0.5, 0.5, 0.]);
        cleared(&t);
        assert_eq!(state(&t), before);
    }
}

#[test]
fn selection_feedback_ctrl_t_retires_the_array_seed_without_consuming_a_history_entry() {
    let mut t = InputTest::new();
    t.click(0.5, 0.5);
    t.copy_move("0,6m,0");
    let first = t.saved_scene();
    t.enter("3x");
    let array = t.saved_scene();
    assert_eq!(t.app.selected.len(), 3);
    assert!(t.app.array_seed.is_some());
    let before = state(&t);
    regroup_shortcut(&mut t, Key::T, false);
    cleared(&t);
    assert_eq!(state(&t), before);
    regroup_shortcut(&mut t, Key::Z, false);
    assert_eq!(t.saved_scene(), first);
    regroup_shortcut(&mut t, Key::Y, false);
    assert_eq!(t.saved_scene(), array);
}

#[test]
fn selection_release_ctrl_clicks_expand_only_the_connected_set_and_keep_the_wire() {
    let mut t = InputTest::new();
    t.click(2.5, 0.5);
    for (edges, faces) in [(2, 0), (2, 1), (8, 2)] {
        // Ctrl went up after the mouse, before the next repaint.
        let events = t.pointer_events([2., 0.5, 0.], Modifiers::CTRL);
        t.with_modifiers(events, false, Modifiers::NONE);
        assert_eq!(
            t.app.part_selection.as_ref().unwrap().counts(),
            [0, edges, faces]
        );
    }
    // Pressing Shift after releasing a plain click must not toggle this edge.
    let events = t.pointer_events([1., 0.5, 0.], Modifiers::NONE);
    t.with_modifiers(events, false, Modifiers::SHIFT);
    assert_eq!(t.app.part_selection.as_ref().unwrap().edges, [0]);
}

#[test]
fn selection_release_drag_uses_mouse_up_for_window_and_crossing() {
    let mut t = InputTest::new();
    t.click(2.5, 0.5);
    let [a, b] =
        [[0.95, -0.05, 0.], [1.05, 1.05, 0.]].map(|p| t.app.viewport.replay_position(p).unwrap());
    // Begin unmodified, press Ctrl during the drag, let go before repaint.
    let mut events = InputTest::modified_block_events(a, b, Modifiers::NONE);
    let mut release = events.pop().unwrap();
    if let Input::PointerButton { modifiers, .. } = &mut release {
        *modifiers = Modifiers::CTRL;
    }
    t.step(events);
    t.with_modifiers(vec![release], false, Modifiers::NONE);
    assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [0, 2, 0]);
    let events = InputTest::modified_block_events(b, a, Modifiers::CTRL | Modifiers::SHIFT);
    t.with_modifiers(events, false, Modifiers::NONE);
    assert_eq!(t.app.part_selection.as_ref().unwrap().edges, [1]);
}

#[test]
fn selection_release_guide_and_seam_move_together_after_ctrl_click() {
    let mut t = mixed_drawing();
    let before = t.saved_scene();
    let mut expected = t.edges();
    t.click(1., 0.5);
    let events = t.pointer_events([0.25, 0.25, 0.], Modifiers::CTRL);
    t.with_modifiers(events, false, Modifiers::NONE);
    assert_eq!(t.app.selected_guides.len(), 1);
    assert_eq!(t.app.part_selection.as_ref().unwrap().edges, [0]);
    t.key(Key::M);
    t.enter("125mm,0,0");
    for point in expected.iter_mut().flatten().filter(|p| p[0] == 1.) {
        point[0] += 0.125;
    }
    assert_eq!(t.edges(), expected);
    assert_eq!(t.saved_guides()[0]["point"][0], 0.375);
    t.app.undo(&t.ctx);
    t.step(vec![]);
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn selection_release_keeps_geometry_when_adding_dimensions_and_labels() {
    let mut t = annotated_square();
    let before = state(&t);
    let dim = t.app.viewport.replay_position([1., 0.5, 0.]).unwrap();
    let label = t.text_block(0);
    t.click(1., 1.);
    let face = t.app.selected.clone();
    assert_eq!(face.len(), 1);
    for modifiers in [Modifiers::CTRL, Modifiers::CTRL | Modifiers::SHIFT] {
        for point in [dim, label] {
            let events = InputTest::modified_block_events(point, point, modifiers);
            t.with_modifiers(events, false, Modifiers::NONE);
            assert_eq!(t.app.selected, face);
            assert_eq!(t.app.part_selection.as_ref().unwrap().counts(), [0, 0, 1]);
        }
        assert_eq!(
            t.app.annotations.selected_dimensions.is_empty(),
            modifiers.shift
        );
        assert_eq!(
            t.app.annotations.selected_labels.is_empty(),
            modifiers.shift
        );
    }
    assert_eq!(state(&t), before);
}

#[test]
fn selection_release_annotation_double_click_restarts_after_refocus() {
    for label in [false, true] {
        let mut t = annotated_square();
        let before = state(&t);
        let point = if label {
            t.text_block(0)
        } else {
            t.app.viewport.replay_position([1., 0.5, 0.]).unwrap()
        };
        t.block_click(point);
        t.step(vec![
            Input::WindowFocused(false),
            Input::WindowFocused(true),
        ]);
        t.block_click(point);
        assert!(!t.app.annotation_modal());
        let mut events = InputTest::modified_block_events(point, point, Modifiers::NONE);
        events.push(Input::PointerMoved(point + egui::vec2(45., 0.)));
        t.with_modifiers(events, false, Modifiers::SHIFT);
        assert!(t.app.annotation_modal());
        assert_eq!(state(&t), before);
    }
}

#[test]
fn selection_release_section_cut_requires_two_nearby_uninterrupted_clicks() {
    for refocus in [false, true] {
        let mut t = section_motion_fixture();
        let before = state(&t);
        let a = [1., 0.7, 1.];
        let b = if refocus { a } else { [1., 1.3, 1.] };
        t.point(a);
        if refocus {
            t.step(vec![
                Input::WindowFocused(false),
                Input::WindowFocused(true),
            ]);
        }
        let mut events = t.pointer_events(b, Modifiers::NONE);
        events.push(Input::PointerMoved(
            t.app.viewport.replay_position(a).unwrap(),
        ));
        t.step(events);
        assert_eq!(t.app.annotations.selected_plane, Some(1));
        assert_eq!(state(&t), before);
        t.point(b);
        assert_eq!(t.saved_scene()["sections"][0]["active"], false);
    }
}

#[test]
fn selection_release_first_click_does_not_borrow_the_next_click_or_its_modifiers() {
    let mut t = InputTest::new();
    t.click(2.5, 0.5);
    let mut events = t.pointer_events([1., 0.5, 0.], Modifiers::CTRL);
    events.extend(t.pointer_events([0.5, 0.5, 0.], Modifiers::NONE));
    t.with_modifiers(events, false, Modifiers::NONE);
    let part = t.app.part_selection.as_ref().unwrap();
    assert_eq!(part.counts(), [0, 2, 0]);
    assert!(part.edges.contains(&0) && part.edges.contains(&1));
}

#[test]
fn entity_info_separates_mixed_selection_from_layer_at_both_workspace_sizes() {
    let mut t = mixed_closed_selection(true, true, 0.5);
    t.app.inspector_open = Some(true);
    t.app.run(&t.ctx, Action::ShowPanel(Panel::Structure));
    let before = t.saved_scene();
    for pixels in [Vec2::new(1280., 720.), Vec2::new(1920., 1080.)] {
        for chinese in [true, false] {
            t.app.chinese = chinese;
            let mut render = || {
                t.ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            pixels / t.ctx.zoom_factor(),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        chrome::fit_workspace(ctx);
                        t.app.inspector(ctx);
                    },
                )
            };
            for _ in 0..3 {
                render();
            }
            let frame = render();
            let screen = t.ctx.content_rect();
            let text = |label: &str| {
                frame
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == label => {
                            let bounds = s.shape.visual_bounding_rect();
                            assert!(
                                s.clip_rect.intersect(screen).contains_rect(bounds),
                                "{label}"
                            );
                            Some(bounds)
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            let detail = text(&t.app.selection_hint_text().unwrap())[0];
            let title = text(if chinese {
                "实体信息"
            } else {
                "Entity info"
            })[0];
            let layer = text(if chinese { "图层" } else { "Layer" });
            let layer = layer.last().unwrap();
            assert!(detail.top() - title.bottom() >= 10., "{title:?} {detail:?}");
            assert!(layer.top() - detail.bottom() >= 14., "{detail:?} {layer:?}");
            assert_eq!(
                text(if chinese {
                    "已选 2 项"
                } else {
                    "2 selected"
                })
                .len(),
                1
            );
            let heading = *text(if chinese { "材质" } else { "Materials" })
                .last()
                .unwrap();
            let empty = text(if chinese {
                "暂无材质"
            } else {
                "No materials yet"
            })[0];
            let library = text(if chinese {
                "材质库…"
            } else {
                "Material Library…"
            })[0];
            // Extra height belongs below the section, not inside its first row.
            let gap = empty.center().y - heading.center().y;
            assert!((32.0..=52.0).contains(&gap), "materials row gap {gap}");
            assert!((empty.center().y - library.center().y).abs() <= 3.);
            assert!(empty.right() + 8. < library.left());
        }
    }
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn entity_info_single_component_keeps_dimension_spacing_and_material_library_access() {
    for (pixels, zoom) in [
        (Vec2::new(1024., 640.), 0.875),
        (Vec2::new(1280., 720.), 0.875),
        (Vec2::new(1920., 1080.), 1.125),
    ] {
        for chinese in [true, false] {
            check_component_rows(pixels, zoom, chinese);
        }
    }
}

fn check_component_rows(pixels: Vec2, zoom: f32, chinese: bool) {
    use eframe::App;
    let mut t = InputTest::drawing(json!([
        {"op":"rectangle","as":"panel","size":[2,1]},
        {"op":"make_component","target":{"ref":"panel"}},
        {"op":"rectangle","size":[1,1],"origin":[3,0,0]}
    ]));
    t.click(1., 0.5);
    t.app.inspector_open = Some(true);
    t.app.run(&t.ctx, Action::ShowPanel(Panel::Structure));
    t.app.imports.navigation.sidebar_labels = true;
    let before = t.saved_scene();
    let mut frame = eframe::Frame::_new_kittest();
    t.app.chinese = chinese;
    let mut render = |t: &mut InputTest, events| {
        t.time += 0.1;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                pixels / t.ctx.zoom_factor(),
            )),
            time: Some(t.time),
            events,
            ..Default::default()
        };
        t.ctx.run(input, |ctx| t.app.update(ctx, &mut frame))
    };
    for _ in 0..3 {
        render(&mut t, vec![]);
    }
    let mut out = render(&mut t, vec![]);
    assert_eq!(t.ctx.zoom_factor(), zoom);
    let screen = t.ctx.content_rect();
    let visible = |out: &egui::FullOutput, label: &str| {
        out.shapes.iter().rev().find_map(|s| {
            let egui::Shape::Text(text) = &s.shape else {
                return None;
            };
            let rect = Rect::from_min_size(text.pos, text.galley.size());
            (text.galley.text() == label
                && !text.galley.elided
                && s.clip_rect.intersect(screen).contains_rect(rect))
            .then_some(rect)
        })
    };
    let labels = if chinese {
        ["名称", "宽度", "深度", "高度"]
    } else {
        ["Name", "Width", "Depth", "Height"]
    };
    let title = visible(&out, t.app.t("Entity info", "实体信息")).unwrap();
    let first = visible(&out, labels[0]).unwrap();
    // Half the heading, its breathing space and half the first property row.
    let pitch = first.center().y - title.center().y;
    assert!(
        (pitch - 45.5).abs() < 1.5,
        "title to name {pitch} at {zoom}"
    );
    let library = Action::MaterialLibrary.label(&t.app);
    // A short window may need scrolling. Don't compress the fields to fit the library.
    let needs_scroll = visible(&out, library).is_none();
    if pixels.y == 640. {
        assert!(needs_scroll, "the short fixture must exercise scrolling");
    }
    if needs_scroll {
        let over = first.center();
        render(&mut t, vec![Input::PointerMoved(over)]);
        render(
            &mut t,
            vec![Input::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0., -480.),
                modifiers: Modifiers::NONE,
            }],
        );
        for _ in 0..10 {
            out = render(&mut t, vec![]);
        }
    }
    let rows = labels.map(|name| {
        visible(&out, name).unwrap_or_else(|| panic!("missing or clipped {name} at {zoom}"))
    });
    for pair in rows.windows(2) {
        let pitch = pair[1].center().y - pair[0].center().y;
        assert!(
            (pitch - 41.).abs() < 1.5,
            "dimension pitch {pitch} at {zoom}"
        );
    }
    let edge = chrome::context_colors(&t.ctx).field_edge;
    let dimensions = [2., 1., 0.].map(|length| t.app.units.length(length));
    for (i, (name, row)) in labels.into_iter().zip(rows).enumerate() {
        let value = out
            .shapes
            .iter()
            .find_map(|s| {
                let egui::Shape::Text(text) = &s.shape else {
                    return None;
                };
                let bounds = Rect::from_min_size(text.pos, text.galley.size());
                ((i == 0 || text.galley.text() == dimensions[i - 1])
                    && bounds.left() > row.right()
                    && (bounds.center().y - row.center().y).abs() < 1.5
                    && !text.galley.elided
                    && s.clip_rect.intersect(screen).contains_rect(bounds))
                .then_some(s.clip_rect)
            })
            .unwrap_or_else(|| panic!("missing value for {name} at {zoom}"));
        // row_label clips a read-only value to exactly its cell, in logical points.
        assert!(
            (value.height() - 41.).abs() < 0.5,
            "{name} cell {value:?} at {zoom}"
        );
        assert!(
            out.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::LineSegment { points: [a, b], stroke }
                if stroke.color == edge && stroke.width == 1.
                    && (a.y - row.center().y - 20.).abs() < 1.5 && a.y == b.y
                    && (a.x - value.left()).abs() < 1. && (b.x - value.right()).abs() < 1.
                    && s.clip_rect.contains(*a) && s.clip_rect.contains(*b)
            )),
            "missing value underline for {name} at {zoom}"
        );
    }
    let target = visible(&out, library)
        .expect("cannot reach material library")
        .center();
    render(
        &mut t,
        InputTest::modified_block_events(target, target, Modifiers::NONE),
    );
    assert!(
        t.app.materials_modal(),
        "material library click at {target:?}"
    );
    assert_eq!(t.saved_scene(), before);
}
