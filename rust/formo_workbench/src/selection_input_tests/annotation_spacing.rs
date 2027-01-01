// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn annotation_spacing_keeps_actions_swatches_and_dimension_fields_aligned() {
    for chinese in [false, true] {
        let mut t = InputTest::new();
        t.app.chinese = chinese;
        t.app.panel = Panel::Annotations;
        let before = t.saved_scene();
        for (width, height) in [(265., 720.), (317., 823.), (353., 960.)] {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, height));
            let mut frame = egui::FullOutput::default();
            for _ in 0..2 {
                let input = egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                frame = t.ctx.run(input, |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new())
                        .show(ctx, |ui| {
                            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                            t.app.annotations_panel(ui);
                        });
                });
            }
            let locate = |en: &str, zh: &str| {
                let label = if chinese { zh } else { en };
                frame
                    .shapes
                    .iter()
                    .find_map(|item| match &item.shape {
                        egui::Shape::Text(text) if text.galley.text().trim() == label => {
                            let bounds = egui::Rect::from_min_size(text.pos, text.galley.size());
                            assert!(
                                !text.galley.elided && text.galley.rows.len() == 1,
                                "{label}"
                            );
                            assert!(
                                item.clip_rect
                                    .intersect(screen)
                                    .expand(1.)
                                    .contains_rect(bounds),
                                "{label} at {bounds:?}, width {width}"
                            );
                            Some(bounds)
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("missing {label} at {width}"))
            };
            let plane = locate("Section Plane", "剖面");
            let new_box = locate("New Section Box", "新建剖切盒");
            let dimension = locate("Dimension", "尺寸");
            let leader = locate("Leader Text", "文字标注");
            for (left, right) in [(plane, new_box), (dimension, leader)] {
                assert!((left.center().y - right.center().y).abs() < 2.);
                assert!(left.right() + 12. <= right.left());
            }
            assert!((plane.center().x - dimension.center().x).abs() < 2.);
            assert!((new_box.center().x - leader.center().x).abs() < 2.);
            let toggle = locate("Show section fills", "显示剖切填充");
            let default = locate("Default", "默认色");
            let title = locate("Dimension Style", "尺寸样式");
            let unit = locate("Unit", "单位");
            assert!(toggle.bottom() + 8. <= default.top());
            assert!(default.bottom() + 12. <= title.top() && title.bottom() + 8. <= unit.top());
            let x = locate("Metres (m)", "米 (m)").left();
            for (caption, value) in [
                (locate("Precision", "精度"), locate("2", "2")),
                (locate("Ends", "端点"), locate("Arrow", "箭头")),
                (locate("Text size", "文字大小"), locate("9", "9")),
                (locate("Baseline spacing", "基线行距"), locate("8", "8")),
            ] {
                assert!(caption.right() + 8. <= value.left());
                assert!(
                    (value.left() - x).abs() <= 3.,
                    "{value:?} at {width}, expected {x}"
                );
                assert!((caption.center().y - value.center().y).abs() <= 3.);
            }
            let colors: Vec<_> = frame
                .shapes
                .iter()
                .filter_map(|item| match &item.shape {
                    egui::Shape::Text(text) if text.galley.text().trim().starts_with('#') => {
                        Some(text.pos)
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(colors.len(), 2);
            assert!((colors[0].x - colors[1].x).abs() <= 1.);
            assert!(locate("mm", "mm").bottom() < 586.);
        }
        assert_eq!(t.saved_scene(), before);
    }
}

fn section_panel_frame(t: &mut InputTest, width: f32, events: Vec<Input>) -> egui::FullOutput {
    // Exercise the whole inspector body without tying assertions to a scroll offset.
    let panel = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 1600.));
    t.time += 0.06;
    let input = egui::RawInput {
        screen_rect: Some(panel),
        time: Some(t.time),
        events,
        ..Default::default()
    };
    t.ctx.run(input, |ctx| {
        egui::CentralPanel::default()
            .frame(egui::Frame::new())
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                t.app.annotations_panel(ui);
            });
    })
}

fn section_panel_text(t: &mut InputTest, width: f32) -> Vec<(String, egui::Rect, bool)> {
    section_panel_frame(t, width, vec![]);
    let output = section_panel_frame(t, width, vec![]);
    let panel = t.ctx.content_rect();
    output
        .shapes
        .iter()
        .filter_map(|item| {
            let egui::Shape::Text(text) = &item.shape else {
                return None;
            };
            let caption = text.galley.text().trim();
            if caption.is_empty() {
                return None;
            }
            let rect = egui::Rect::from_min_size(text.pos, text.galley.size());
            assert!(
                panel.expand(1.).contains_rect(rect),
                "{caption} {rect:?} at {width}"
            );
            assert_eq!(text.galley.rows.len(), 1, "wrapped {caption} at {width}");
            Some((caption.to_owned(), rect, text.galley.elided))
        })
        .collect()
}

#[test]
fn annotation_spacing_selected_plane_preserves_long_name_and_property_columns() {
    for chinese in [false, true] {
        let mut t = section_motion_fixture();
        t.app.chinese = chinese;
        let name = if chinese {
            "教学楼北区连廊沿主楼梯间平台至中庭东侧休息室的纵剖面与南入口落地窗详图"
        } else {
            "North atrium section through the main staircase and the south entrance gallery"
        };
        let rgb = [82u8, 87, 96];
        for edit in [
            json!({"op":"section_rename","id":1,"name":name,"symbol":"A1"}),
            json!({"op":"section_appearance","id":1,"color":rgb,"spacing":0.12}),
        ] {
            t.app.edit(&t.ctx, edit);
            t.step(vec![]);
        }
        t.app.panel = Panel::Annotations;
        t.app.select_section_plane(1);
        let (_, layer) = t.app.selected_section_layer().unwrap();
        let zero = t.app.units.length(0.);
        let default = t.app.viewport.modeling_aids().section_fill_color;
        let default = crate::chrome::color_hex(default.map(|c| (c * 255.).round() as u8));
        let color = crate::chrome::color_hex(rgb);
        assert_ne!(default, color);
        let before = t.saved_scene();
        let revision = t.app.modeling.revision().unwrap().to_owned();
        for width in [265., 317., 353.] {
            let text = section_panel_text(&mut t, width);
            let at = |en: &str, zh: &str| {
                let label = if chinese { zh } else { en };
                let (_, rect, elided) = text
                    .iter()
                    .find(|(s, _, _)| s == label)
                    .unwrap_or_else(|| panic!("missing {label} at {width}"));
                assert_eq!(
                    *elided,
                    label == name,
                    "unexpected truncation for {label} at {width}"
                );
                *rect
            };
            let title = at(name, name);
            let column = at("Metres (m)", "米 (m)").left();
            let layer_label = at("Layer", "图层");
            let offset = at("Offset", "沿法线偏移");
            let fill = at("Fill", "填充");
            let ink = at("Color", "颜色");
            assert!(title.bottom() + 6. <= layer_label.top());
            assert!(layer_label.bottom() + 8. <= offset.top() && fill.bottom() + 8. <= ink.top());
            for (label, value) in [
                (layer_label, at(&layer, &layer)),
                (offset, at(&zero, &zero)),
                (fill, at("Hatch", "排线")),
                (ink, at(&color, &color)),
                (at("Default", "默认色"), at(&default, &default)),
            ] {
                assert!((label.left() - layer_label.left()).abs() <= 1.);
                assert!(label.right() + 8. <= value.left());
                assert!(
                    (label.center().y - value.center().y).abs() <= 3.,
                    "{label:?} {value:?}"
                );
                if label == ink || label == at("Default", "默认色") {
                    assert!((value.left() - at(&default, &default).left()).abs() <= 2.);
                } else {
                    assert!(
                        (value.left() - column).abs() <= 4.,
                        "{value:?} vs {column} at {width}"
                    );
                }
            }
            let inline = text
                .iter()
                .any(|(s, _, _)| s == t.app.t("Spacing…", "线距…"));
            assert!(inline || width < 317., "unnecessary extra row at {width}");
            if inline {
                let spacing = at("Spacing…", "线距…");
                assert!(at(&color, &color).right() + 8. <= spacing.left());
                assert!((spacing.center().y - ink.center().y).abs() <= 3.);
            } else {
                let spacing = at("Color and spacing…", "颜色与线距…");
                assert!(spacing.top() >= ink.bottom() + 6.);
            }
            let first = at("Section Plane", "剖面");
            let second = at("New Section Box", "新建剖切盒");
            for (left, right) in [
                (at("Reverse", "反向"), at("Align View", "对齐视图")),
                (at("Rename", "重命名"), at("Delete", "删除")),
            ] {
                assert!(left.right() + 12. <= right.left());
                assert!((left.center().y - right.center().y).abs() <= 2.);
                assert!((left.center().x - first.center().x).abs() <= 2.);
                assert!((right.center().x - second.center().x).abs() <= 2.);
            }
        }
        assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
        assert_eq!(t.app.annotations.selected_plane_info().unwrap().0, name);
        // Both the inline link and the separate one open the same editor.
        let width = if chinese { 317. } else { 265. };
        let fields = section_panel_text(&mut t, width);
        let label = t.app.t("Color and spacing…", "线距…");
        let at = fields.iter().find(|r| r.0 == label).unwrap().1.center();
        let events = InputTest::modified_block_events(at, at, Modifiers::NONE);
        section_panel_frame(&mut t, width, events);
        assert!(t.app.annotation_modal());
        let mut dialog = |events| {
            t.time += 0.12;
            t.ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280., 720.),
                    )),
                    time: Some(t.time),
                    events,
                    ..Default::default()
                },
                |ctx| t.app.annotation_dialog(ctx),
            )
        };
        dialog(vec![]);
        dialog(vec![]);
        let frame = dialog(vec![]);
        let center = |en: &str, zh: &str| {
            let label = if chinese { zh } else { en };
            frame
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == label && !t.galley.elided => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {label}"))
        };
        let cancel = center("Cancel", "取消");
        assert!(center("Hatch spacing", "填充线距").y < cancel.y);
        dialog(InputTest::modified_block_events(
            cancel,
            cancel,
            Modifiers::NONE,
        ));
        assert!(!t.app.annotation_modal());
        assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
        assert_eq!(t.saved_scene(), before);
    }
}

#[test]
fn annotation_spacing_expanded_box_keeps_all_six_signed_limits_and_camera() {
    // All six coordinates differ, so swapping axes or swapping low/high must fail.
    let mut t = InputTest::drawing(json!([
        {"op":"box","origin":[1,4,8],"size":[1.5,2,2.5]}
    ]));
    t.app.run(&t.ctx, Action::SectionBox);
    t.step(vec![]);
    t.app.select_section_box(1);
    let before = t.saved_scene();
    let shape = &before["sections"][0]["shape"];
    let camera = t.app.viewport.camera_pose();
    let revision = t.app.modeling.revision().unwrap().to_owned();
    for chinese in [false, true] {
        t.app.chinese = chinese;
        for width in [265., 353.] {
            let text = section_panel_text(&mut t, width);
            let at = |label: &str| {
                let (_, rect, elided) = text
                    .iter()
                    .find(|(s, _, _)| s == label)
                    .unwrap_or_else(|| panic!("missing {label} at {width}"));
                assert!(!elided, "clipped {label} at {width}");
                *rect
            };
            for (range, signs) in [("lo", ["X−", "Y−", "Z−"]), ("hi", ["X+", "Y+", "Z+"])] {
                let mut previous: Option<egui::Rect> = None;
                for (axis, sign) in signs.into_iter().enumerate() {
                    let n = shape[range][axis].as_f64().unwrap() as f32;
                    let label = at(sign);
                    let value = at(&t.app.units.length(n));
                    assert!(
                        label.right() + 4. <= value.left(),
                        "{sign} {label:?} {value:?}"
                    );
                    assert!((label.center().y - value.center().y).abs() <= 3.);
                    if let Some(above) = previous {
                        assert!(above.bottom() + 6. <= value.top());
                        assert!((above.left() - value.left()).abs() <= 2.);
                    }
                    previous = Some(value);
                }
            }
        }
    }
    assert_eq!(t.app.viewport.camera_pose(), camera);
    assert_eq!(t.app.modeling.revision(), Some(revision.as_str()));
    assert_eq!(t.saved_scene(), before);
}
