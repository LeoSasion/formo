// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn layer_layout_drafting_keeps_file_types_and_actions_in_one_visible_grid() {
    for chinese in [false, true] {
        let mut t = InputTest::new();
        t.app.chinese = chinese;
        let layer = t.app.layers[0].clone();
        let before = t.saved_scene();
        for width in [265., 317., 353.] {
            let frame = t.ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 400.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new())
                        .show(ctx, |ui| {
                            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                            t.app.layer_drafting(ui, &layer);
                        });
                },
            );
            let labels = |name: &str| {
                frame
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(text) if text.galley.text() == name => {
                            let rect = egui::Rect::from_min_size(text.pos, text.galley.size());
                            assert!(!text.galley.elided && text.galley.rows.len() == 1);
                            assert!(
                                rect.left() >= -1.
                                    && rect.right() <= width + 1.
                                    && rect.bottom() <= 132.,
                                "{name} {width} {rect:?}"
                            );
                            Some(rect)
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            let formats = [labels("LIN")[0], labels("PAT")[0]];
            let imports = labels(if chinese { "导入…" } else { "Import…" });
            let exports = labels(if chinese { "导出…" } else { "Export…" });
            assert_eq!((imports.len(), exports.len()), (2, 2));
            for row in 0..2 {
                let y = formats[row].center().y;
                assert!((y - imports[row].center().y).abs() < 2.);
                assert!((y - exports[row].center().y).abs() < 2.);
                assert!(formats[row].right() < imports[row].left());
                assert!(imports[row].right() + 8. <= exports[row].left());
            }
            let title = labels(if chinese {
                "图层表达"
            } else {
                "Layer drafting"
            })[0];
            let first = formats[0].center().y;
            let second = formats[1].center().y;
            assert!(title.top() >= 20., "{title:?}");
            assert!(
                (34.0..=43.0).contains(&(first - title.center().y)),
                "{title:?} {formats:?}"
            );
            assert!((37.0..=39.0).contains(&(second - first)), "{formats:?}");
            assert!((imports[0].center().x - imports[1].center().x).abs() <= 1.);
        }
        assert_eq!(t.saved_scene(), before);
    }
}

#[test]
fn layer_layout_long_lin_name_keeps_swatch_and_auto_clickable() {
    for chinese in [false, true] {
        let mut t = InputTest::new();
        t.app.chinese = chinese;
        let name = if chinese {
            "教学楼屋顶至南入口楼梯间的消防给水干管中心线"
        } else {
            "North atrium fire protection water supply centre line"
        };
        t.app.edit(
            &t.ctx,
            json!({
                "op":"layer_drafting", "layer":"Layer 0",
                "line_definition":{"name":name, "pieces":[3., -1.5, 0., -1.]}
            }),
        );
        t.step(vec![]);
        let automatic = t.saved_scene();
        t.app.edit(
            &t.ctx,
            json!({
                "op":"line_type_color", "layer":"Layer 0", "rgb":[0.75, 0.25, 0.125]
            }),
        );
        t.step(vec![]);
        let colored = t.saved_scene();
        assert_ne!(automatic, colored);
        t.app.inspector_open = Some(true);
        t.app.run(&t.ctx, Action::ShowPanel(Panel::Layers));
        for width in [1463., 1707.] {
            let draw = |t: &mut InputTest, events| {
                t.time += 0.1;
                let out = t.ctx.run(
                    egui::RawInput {
                        time: Some(t.time),
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            Vec2::new(width, 1250.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| t.app.inspector(ctx),
                );
                t.wait_for_model();
                out
            };
            draw(&mut t, vec![]);
            let frame = draw(&mut t, vec![]);
            let field = |label: &str| {
                frame
                    .shapes
                    .iter()
                    .rev()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(text) if text.galley.text() == label => {
                            let rect = Rect::from_min_size(text.pos, text.galley.size());
                            assert_eq!(text.galley.elided, label == name);
                            assert!(
                                s.clip_rect.contains_rect(rect) && rect.right() <= width - 23.,
                                "{label} at {width} in {rect:?}"
                            );
                            Some(rect)
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("missing {label} at {width}"))
            };
            let line = field(name);
            let swatch = field("#BF4020");
            let reset = field(t.app.t("Auto", "自动"));
            assert!(line.right() < swatch.left() && swatch.right() < reset.left());
            assert!((line.center().y - reset.center().y).abs() <= 2.);
            let click = |pos| InputTest::modified_block_events(pos, pos, Modifiers::NONE);
            draw(&mut t, click(swatch.center()));
            draw(&mut t, vec![]);
            let modal = draw(&mut t, vec![]);
            let cancel = modal
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(text) if text.galley.text() == t.app.t("Cancel", "取消") => {
                        Some(text.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .expect("line color editor did not open");
            draw(&mut t, click(cancel));
            draw(&mut t, vec![]);
            assert_eq!(t.saved_scene(), colored);
            draw(&mut t, click(reset.center()));
            assert_eq!(t.saved_scene(), automatic);
            t.app.undo(&t.ctx);
            t.step(vec![]);
            assert_eq!(t.saved_scene(), colored);
        }
    }
}

#[test]
fn layer_layout_hatch_captions_use_the_current_theme_ink() {
    let mut t = InputTest::new();
    t.app.inspector_open = Some(true);
    t.app.run(&t.ctx, Action::ShowPanel(Panel::Layers));
    let before = t.saved_scene();
    for theme in [chrome::InterfaceTheme::Light, chrome::InterfaceTheme::Dark] {
        theme.apply(&t.ctx);
        for chinese in [false, true] {
            t.app.chinese = chinese;
            let mut draw = || {
                t.ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            Vec2::new(1707., 960.),
                        )),
                        ..Default::default()
                    },
                    |ctx| t.app.inspector(ctx),
                )
            };
            draw();
            let frame = draw();
            let ink = chrome::context_colors(&t.ctx).ink;
            for label in if chinese {
                ["无", "斜线", "交叉", "砖纹"]
            } else {
                ["None", "Diagonal", "Cross", "Brick"]
            } {
                let text = frame
                    .shapes
                    .iter()
                    .find_map(|shape| match &shape.shape {
                        egui::Shape::Text(t) if t.galley.text() == label => Some(t),
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("missing hatch label {label}"));
                assert_eq!(text.galley.job.sections[0].format.color, ink, "{label}");
            }
        }
    }
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn layer_layout_print_settings_leave_the_same_margin_as_the_heading() {
    let mut t = InputTest::new();
    t.app.inspector_open = Some(true);
    t.app.run(&t.ctx, Action::ShowPanel(Panel::Layers));
    for chinese in [false, true] {
        t.app.chinese = chinese;
        for (width, margin) in [(1463., 24.), (1707., 24.), (1170., 18.)] {
            let mut frame = || {
                t.ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            Vec2::new(width, 823.),
                        )),
                        ..Default::default()
                    },
                    |ctx| t.app.inspector(ctx),
                )
            };
            frame();
            let out = frame();
            let center = |key: &str| {
                t.ctx
                    .data(|d| d.get_temp::<egui::Pos2>(egui::Id::new(key)))
                    .unwrap()
            };
            let search = center("qa-layer-search");
            let filter = center("qa-layer-filter");
            let eye = center("qa-layer-all-eye");
            let add = center("qa-layer-new");
            assert!((search.y - filter.y).abs() <= 1. && filter.x - search.x > 125.);
            assert!(
                (eye.y - add.y).abs() <= 1. && eye.y - filter.y >= 36.,
                "search and layer actions at {width}: {search:?}, {filter:?}, {eye:?}, {add:?}"
            );
            let mut seen = 0;
            for shape in &out.shapes {
                if let egui::Shape::Text(text) = &shape.shape
                    && matches!(
                        text.galley.text(),
                        "Print"
                            | "Printable"
                            | "打印"
                            | "可打印"
                            | "Line types in model"
                            | "Model line types"
                            | "模型中的线型"
                    )
                {
                    let rect = Rect::from_min_size(text.pos, text.galley.size());
                    assert!(
                        rect.right() <= width - margin + 1.
                            && !text.galley.elided
                            && text.galley.rows.len() == 1,
                        "{} at {width} in {rect:?}",
                        text.galley.text()
                    );
                    seen += 1;
                }
            }
            assert_eq!(seen, 2);
            let line_text = |filter: fn(&str) -> bool| {
                out.shapes
                    .iter()
                    .rev()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if filter(t.galley.text().trim()) => {
                            Some(Rect::from_min_size(t.pos, t.galley.size()))
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("line controls missing at {width}"))
            };
            let reset = line_text(|s| matches!(s, "Auto" | "自动"));
            let swatch = line_text(|s| s.starts_with('#') && s.len() == 7);
            assert!(
                (swatch.center().y - reset.center().y).abs() <= 2.,
                "orphaned reset at {width}, chinese={chinese}, {swatch:?} {reset:?}"
            );
            assert!(swatch.right() < reset.left() && reset.right() <= width - margin + 1.);
            if width >= 1463. {
                let kind = line_text(|s| matches!(s, "Line" | "Line type" | "线型"));
                assert!(
                    (kind.center().y - reset.center().y).abs() <= 2.,
                    "type and reset not aligned: {width} chinese={chinese}, {kind:?} {swatch:?} {reset:?}"
                );
            }
        }
    }
}

#[test]
fn entity_info_visibility_stays_in_place_during_a_pending_material_edit() {
    let mut t = InputTest::drawing(json!([
        {"op":"define_material","name":"Ink","rgb":[60,65,70]},
        {"op":"rectangle","size":[1,1]},
        {"op":"rectangle","size":[1,1],"origin":[3,0,0]}
    ]));
    t.app.chinese = false;
    let ids: Vec<_> = t
        .app
        .objects
        .iter()
        .map(|object| object.id.clone())
        .collect();
    t.app.select(ids, Modifiers::NONE);
    t.app.inspector_open = Some(true);
    t.app.run(&t.ctx, Action::ShowPanel(Panel::Structure));
    let before = t.saved_scene();
    let mut center = |busy| {
        t.app.busy = busy;
        let out = t.ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(1463., 823.),
                )),
                ..Default::default()
            },
            |ctx| t.app.inspector(ctx),
        );
        out.shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "Visibility" => Some(text.pos.y),
                _ => None,
            })
            .unwrap()
    };
    center(false);
    let resting = center(false);
    assert_eq!(resting, center(true));
    assert_eq!(resting, center(false));
    assert_eq!(t.saved_scene(), before);
}

#[test]
fn layer_layout_line_color_draft_follows_resize_until_cancel() {
    let mut t = InputTest::new();
    t.app.chinese = false;
    t.app.edit(
        &t.ctx,
        json!({
            "op":"layer_drafting", "layer":"Layer 0",
            "line_definition":{"name":"Water main", "pieces":[3., -1.5, 0., -1.]}
        }),
    );
    t.step(vec![]);
    t.app.inspector_open = Some(true);
    t.app.run(&t.ctx, Action::ShowPanel(Panel::Layers));
    let original = t.saved_scene();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    let draw = |t: &mut InputTest, width, events| {
        t.time += 0.1;
        t.ctx.run(
            egui::RawInput {
                time: Some(t.time),
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(width, 1250.),
                )),
                events,
                ..Default::default()
            },
            |ctx| t.app.inspector(ctx),
        )
    };
    let text = |out: &egui::FullOutput, label: &str| {
        out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == label => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
    };
    let click = |pos| InputTest::modified_block_events(pos, pos, Modifiers::NONE);
    let probe = |t: &InputTest, key: &str| {
        t.ctx
            .data(|d| d.get_temp::<egui::Pos2>(egui::Id::new(key)))
            .unwrap()
    };
    let (wide, narrow) = (1707., 1170.);
    draw(&mut t, wide, vec![]);
    draw(&mut t, wide, vec![]);
    let swatch = probe(&t, "qa-swatch-Line type color");
    draw(&mut t, wide, click(swatch));
    draw(&mut t, wide, vec![]);
    draw(&mut t, wide, vec![]);
    let hex = probe(&t, "qa-color-hex");
    draw(&mut t, wide, click(hex));
    let mut edit = [true, false]
        .map(|pressed| Input::Key {
            key: Key::A,
            physical_key: Some(Key::A),
            pressed,
            repeat: false,
            modifiers: Modifiers::CTRL | Modifiers::COMMAND,
        })
        .to_vec();
    edit.push(Input::Text("#1265AB".into()));
    draw(&mut t, wide, edit);
    for width in [wide, narrow] {
        draw(&mut t, width, vec![]);
        let out = draw(&mut t, width, vec![]);
        assert!(text(&out, "#1265AB").is_some(), "lost draft at {width}");
        if width == narrow {
            let cancel = text(&out, "Cancel").expect("line color editor");
            draw(&mut t, width, click(cancel));
        }
    }
    for width in [narrow, wide, narrow] {
        let out = draw(&mut t, width, vec![]);
        assert!(text(&out, "Cancel").is_none() && text(&out, "#1265AB").is_none());
    }
    t.wait_for_model();
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    assert_eq!(t.saved_scene(), original);
}

#[test]
fn layer_layout_entity_picker_exposes_the_full_layer_name_on_hover() {
    for partial in [false, true] {
        let name = "Cabinetry - north elevation - tall doors - upper";
        let other = "Cabinetry - north elevation - tall doors - lower";
        let mut t = InputTest::drawing(json!([
            {"op":"define_layer","name":name},
            {"op":"define_layer","name":other},
            {"op":"rectangle","size":[2,2]},
            {"op":"rectangle","size":[1,1],"origin":[4,0,0]}
        ]));
        t.app.chinese = false;
        t.app.edit(
            &t.ctx,
            json!({"op":"layer_lock","layer":other,"locked":true}),
        );
        t.step(vec![]);
        if partial {
            t.click(1., 1.);
        } else {
            t.app.run(&t.ctx, Action::SelectAll);
        }
        t.app.inspector_open = Some(true);
        t.app.run(&t.ctx, Action::ShowPanel(Panel::Structure));
        t.ctx.style_mut(|s| {
            s.interaction.tooltip_delay = 0.;
            s.interaction.show_tooltips_only_when_still = false;
        });
        click_layer_control(&mut t, formo_api::DEFAULT_LAYER, PointerButton::Primary);
        click_layer_control(&mut t, name, PointerButton::Primary);
        t.step(vec![]);
        let before = t.saved_scene();
        let hover =
            |t: &mut InputTest, label| {
                let frame = tree_frame(t, vec![], Modifiers::NONE);
                let pos = frame
                    .shapes
                    .iter()
                    .rev()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(text)
                            if text.galley.text() == label && text.galley.elided =>
                        {
                            Some(text.pos + text.galley.size() * 0.5)
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("expected a truncated {label}"));
                let mut out = frame;
                for _ in 0..5 {
                    out = tree_frame(t, vec![Input::PointerMoved(pos)], Modifiers::NONE);
                }
                assert!(out.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Text(text) if text.galley.text() == label && !text.galley.elided
            )), "missing full name {label}");
            };
        hover(&mut t, name);
        tree_frame(
            &mut t,
            vec![Input::PointerMoved(egui::Pos2::ZERO)],
            Modifiers::NONE,
        );
        click_layer_control(&mut t, name, PointerButton::Primary);
        hover(&mut t, other);
        assert_eq!(t.saved_scene(), before);
    }
}
