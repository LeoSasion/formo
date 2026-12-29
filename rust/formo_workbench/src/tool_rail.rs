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

    pub(super) fn rail_editor(&mut self, ui: &mut Ui, editor: &mut Editor) -> bool {
        ui.set_width(chrome::dialog_width(ui.ctx(), 410.));
        chrome::dialog_title(ui, self.t("Customize Toolbar", "自定义工具栏"));
        ui.label(self.t(
            "Choose tools for the left side. Other tools stay in the menus.",
            "选择在左侧显示的工具。隐藏的工具仍可从菜单打开。",
        ));
        let mut rows = editor.tools.clone();
        for tool in self.available_rail_tools() {
            if !rows.contains(&tool) {
                rows.push(tool);
            }
        }
        let count = editor.tools.len();
        let mut change = None;
        egui::ScrollArea::vertical()
            .max_height((ui.ctx().content_rect().height() - 260.).clamp(110., 440.))
            .show(ui, |ui| {
                for (i, tool) in rows.into_iter().enumerate() {
                    if i == count {
                        ui.separator();
                    }
                    ui.push_id(tool.label(false), |ui| {
                        ui.horizontal(|ui| {
                            let mut checked = i < count;
                            if ui
                                .add_enabled(
                                    !checked || count > 1,
                                    egui::Checkbox::new(&mut checked, tool.label(self.chinese)),
                                )
                                .changed()
                            {
                                change = Some((tool, i, None));
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if i < count {
                                        if ui
                                            .add_enabled(
                                                i + 1 < count,
                                                egui::Button::new(self.t("Down", "下移")),
                                            )
                                            .clicked()
                                        {
                                            change = Some((tool, i, Some(i + 1)));
                                        }
                                        if ui
                                            .add_enabled(
                                                i > 0,
                                                egui::Button::new(self.t("Up", "上移")),
                                            )
                                            .clicked()
                                        {
                                            change = Some((tool, i, Some(i.saturating_sub(1))));
                                        }
                                    }
                                    ui.weak(self.shortcuts.label(Action::Tool(tool), ui.ctx()));
                                },
                            );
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
            ui.colored_label(chrome::colors(ui).marker, error);
        }
        let mut finished = false;
        chrome::dialog_actions(ui, |ui| {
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
