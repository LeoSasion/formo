// SPDX-License-Identifier: GPL-3.0-or-later
//! Keep the standalone tool order outside the document and its undo history.
use super::{Action, Tool, Workbench, actions};
use crate::{api, chrome};
use eframe::egui::{self, Ui};

const FILE: &str = "standalone-rail-v1.json";

pub(super) struct Editor {
    tools: Vec<Tool>,
    error: Option<String>,
}

impl Editor {
    pub(super) fn new(tools: &[Tool]) -> Self {
        Self {
            tools: tools.to_vec(),
            error: None,
        }
    }

    fn save(&self) -> std::io::Result<()> {
        let data = super::project_store::data_folder()?;
        std::fs::create_dir_all(&data)?;
        api::write_model(&data.join(FILE), &serde_json::to_vec(&self.tools)?)
    }
}

impl Workbench {
    fn available_rail_tools(&self) -> Vec<Tool> {
        actions::actions()
            .filter_map(|a| match a {
                Action::Tool(tool) if a.visible(self) => Some(tool),
                _ => None,
            })
            .collect()
    }

    pub(super) fn restore_tool_rail(&mut self, bytes: &[u8]) {
        let Ok(tools) = serde_json::from_slice::<Vec<Tool>>(bytes) else {
            return;
        };
        let allowed = self.available_rail_tools();
        if !tools.is_empty()
            && tools.len() <= allowed.len()
            && tools
                .iter()
                .enumerate()
                .all(|(i, t)| allowed.contains(t) && !tools[..i].contains(t))
        {
            self.rail_tools = tools;
        }
    }

    pub(super) fn load_tool_rail(&mut self) {
        use std::io::Read;
        if let Ok(dir) = super::project_store::data_folder()
            && let Ok(file) = std::fs::File::open(dir.join(FILE))
        {
            let mut bytes = Vec::new();
            if file.take(4097).read_to_end(&mut bytes).is_ok() && bytes.len() <= 4096 {
                self.restore_tool_rail(&bytes);
            }
        }
    }

    fn rail_order_controls(
        &self,
        ui: &mut Ui,
        name: &str,
        shortcut: String,
        index: usize,
        count: usize,
    ) -> Option<usize> {
        let mut target = None;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.spacing_mut().button_padding.x = 4.0;
            let size = egui::Vec2::splat(34.0);
            for (icon, fallback, destination, en, zh) in [
                (
                    "chevron_down",
                    "↓",
                    (index + 1 < count).then_some(index + 1),
                    "down",
                    "下移",
                ),
                ("chevron_up", "↑", index.checked_sub(1), "up", "上移"),
            ] {
                if index >= count {
                    // Menu-only tools keep the same shortcut column without extra tab stops.
                    ui.allocate_space(size);
                    continue;
                }
                let hint = if self.chinese {
                    format!("{zh}「{name}」")
                } else {
                    format!("Move {name} {en}")
                };
                let button = match self.icons.image(icon, 18.0) {
                    Some(image) => egui::Button::image(image.alt_text(&hint)),
                    None => egui::Button::new(fallback),
                };
                let response = ui.add_enabled(
                    destination.is_some(),
                    button.min_size(size).frame_when_inactive(false),
                );
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), &hint)
                });
                if chrome::sidebar_hint(response, hint, true).clicked() {
                    target = destination;
                }
            }
            ui.add_space(10.);
            ui.add(egui::Label::new(egui::RichText::new(shortcut).weak()).truncate());
        });
        target
    }

    pub(super) fn rail_editor(&mut self, ui: &mut Ui, editor: &mut Editor) -> bool {
        ui.set_width(chrome::dialog_width(ui.ctx(), 472.));
        // Avoid inheriting the previous modal's height. The list and footer
        // share the workbench's dialog height budget.
        ui.set_max_height(ui.ctx().content_rect().height());
        chrome::dialog_title(ui, self.t("Customize Toolbar", "自定义工具栏"));
        let top = ui.next_widget_position().y;
        ui.colored_label(
            chrome::colors(ui).muted,
            self.t(
                "Choose tools for the left side. Other tools stay in the menus.",
                "选择在左侧显示的工具。隐藏的工具仍可从菜单打开。",
            ),
        );
        let mut rows = editor.tools.clone();
        for tool in self.available_rail_tools() {
            if !rows.contains(&tool) {
                rows.push(tool);
            }
        }
        let count = editor.tools.len();
        let mut change = None;
        ui.add_space(14.);
        // Keep whole rows visible on opening, including the boundary
        // between toolbar tools and those available only in the menus.
        const GAP: f32 = 10.;
        const GROUP_SPACE: f32 = 16.;
        let pitch = ui.spacing().interact_size.y + GAP;
        // The shared budget already accounts for the title and footer.
        let intro = ui.next_widget_position().y - top;
        let warning = if editor.error.is_some() { 50. } else { 0. };
        let available = chrome::dialog_body_height(ui.ctx()) - intro - warning;
        let visible = ((available - GROUP_SPACE + GAP) / pitch)
            .floor()
            .clamp(2., 10.);
        let divider = if (count as f32) < visible {
            GROUP_SPACE
        } else {
            0.
        };
        ui.spacing_mut().scroll.floating_allocated_width = 14.;
        egui::ScrollArea::vertical()
            .min_scrolled_height(0.)
            .max_height(visible * pitch - GAP + divider)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = GAP;
                for (i, tool) in rows.into_iter().enumerate() {
                    if i == count {
                        ui.add_space(GROUP_SPACE);
                        ui.painter().hline(
                            ui.max_rect().x_range(),
                            ui.next_widget_position().y - (GAP + GROUP_SPACE) * 0.5,
                            (1.0_f32, chrome::colors(ui).line),
                        );
                    }
                    ui.push_id(tool.label(false), |ui| {
                        ui.horizontal(|ui| {
                            let mut checked = i < count;
                            let name = tool.label(self.chinese);
                            ui.add_enabled_ui(!checked || count > 1, |ui| {
                                super::document_preferences::preference_checkbox(
                                    ui,
                                    &mut checked,
                                    name,
                                );
                            });
                            if checked != (i < count) {
                                change = Some((tool, i, None));
                            }
                            let keys = self.shortcuts.label(Action::Tool(tool), ui.ctx());
                            if let Some(to) = self.rail_order_controls(ui, name, keys, i, count) {
                                change = Some((tool, i, Some(to)));
                            }
                        });
                    });
                }
            });
        if let Some((tool, i, to)) = change {
            if let Some(to) = to {
                editor.tools.swap(i, to);
            } else if i < count {
                editor.tools.remove(i);
            } else {
                editor.tools.push(tool);
            }
        }
        if let Some(error) = &editor.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        let mut finished = false;
        chrome::dialog_footer(ui, |ui| {
            if ui
                .add(chrome::dialog_primary(self.t("Apply", "应用")))
                .clicked()
            {
                match editor.save() {
                    Ok(()) => {
                        self.rail_tools.clone_from(&editor.tools);
                        finished = true;
                    }
                    Err(error) => {
                        editor.error = Some(format!(
                            "{} {error}",
                            self.t("Cannot save toolbar.", "无法保存工具栏。")
                        ))
                    }
                }
            }
            finished |= ui
                .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                .clicked();
            if ui
                .add(chrome::dialog_secondary(self.t("Reset", "恢复默认")))
                .clicked()
            {
                editor.tools = Tool::RAIL.to_vec();
            }
        });
        finished
    }
}

#[test]
fn rail_editor_opens_on_complete_rows_in_both_languages() {
    let ctx = egui::Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    let mut app = Workbench::build(&cc, "native:".into()).unwrap();
    let desktop = egui::vec2(1280., 720.) / 0.875;
    let compact = egui::vec2(700., 500.);
    for (size, chinese, visible) in [
        (desktop, false, 10),
        (desktop, true, 10),
        (compact, false, 5),
        (compact, true, 5),
    ] {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        app.chinese = chinese;
        let mut editor = Editor::new(&Tool::RAIL);
        let mut names = Tool::RAIL.to_vec();
        names.extend(
            app.available_rail_tools()
                .into_iter()
                .filter(|t| !Tool::RAIL.contains(t)),
        );
        let mut frame = egui::FullOutput::default();
        for _ in 0..3 {
            frame = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    chrome::modal(ctx, "rail-test", |ui| app.rail_editor(ui, &mut editor));
                },
            );
        }
        let labels = names.into_iter().take(visible).map(|tool| tool.label(chinese));
        for label in labels.chain([
            app.t(
                "Choose tools for the left side. Other tools stay in the menus.",
                "选择在左侧显示的工具。隐藏的工具仍可从菜单打开。",
            ),
            app.t("Apply", "应用"),
        ]) {
            assert!(frame.shapes.iter().any(|s| {
                matches!(&s.shape, egui::Shape::Text(text)
                    if text.galley.text() == label && !text.galley.elided
                    && text.galley.rows.len() == 1
                    && screen.intersect(s.clip_rect).contains_rect(egui::Rect::from_min_size(text.pos, text.galley.size())))
            }), "missing, wrapped or clipped {label} at {size:?}");
        }
        assert_eq!(editor.tools, Tool::RAIL);
    }
}

#[test]
fn rail_order_arrows_move_only_visible_tools_and_keep_shortcuts_aligned() {
    let ctx = egui::Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    let app = Workbench::build(&cc, String::new()).unwrap();
    let render = |events| {
        let mut change = None;
        let output = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.set_width(410.);
                    for (i, key) in ["M", "Shift+L", "Z"].into_iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label("Tool");
                            if let Some(to) = app.rail_order_controls(ui, "Tool", key.into(), i, 2)
                            {
                                change = Some((i, to));
                            }
                        });
                    }
                });
            },
        );
        (output, change)
    };
    let (out, _) = render(vec![]);
    let column: Vec<_> = out
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) if matches!(t.galley.text(), "M" | "Shift+L" | "Z") => {
                // RTL labels anchor at the right. Measure the translated layout bounds.
                Some(t.pos.x + t.galley.rect.right())
            }
            _ => None,
        })
        .collect();
    assert_eq!(column.len(), 3);
    assert!(
        column.iter().all(|x| (x - column[0]).abs() <= 1.0),
        "shortcut right edges: {column:?}"
    );
    for (icon, targets) in [
        ("chevron_up", [None, Some((1, 0))]),
        ("chevron_down", [Some((0, 1)), None]),
    ] {
        let image = app.icons.image(icon, 18.).unwrap();
        let egui::ImageSource::Texture(texture) = image.source(&ctx) else {
            panic!()
        };
        let arrows: Vec<_> = out
            .shapes
            .iter()
            .filter(|s| s.shape.texture_id() == texture.id)
            .map(|s| s.shape.visual_bounding_rect().center())
            .collect();
        assert_eq!(arrows.len(), 2);
        for (pos, expected) in arrows.into_iter().zip(targets) {
            let press = |pressed| egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: egui::Modifiers::NONE,
            };
            render(vec![egui::Event::PointerMoved(pos), press(true)]);
            assert_eq!(render(vec![press(false)]).1, expected);
        }
    }
}
