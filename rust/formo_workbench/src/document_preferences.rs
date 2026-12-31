use eframe::egui::{self, Align, Color32, Layout, RichText, Stroke, Ui, Vec2};
use serde::{Deserialize, Serialize};

use super::Workbench;
use crate::{
    chrome,
    viewport::{NavigationPreferences, SelectionOutline},
};

#[path = "preference_colors.rs"]
mod preference_colors;

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub(super) struct SavePreferences {
    pub auto_recovery: bool,
    pub recovery_minutes: u8,
    pub backup_previous: bool,
    pub undo_steps: u16,
}

#[cfg(not(target_arch = "wasm32"))]
impl SavePreferences {
    pub(super) fn valid(self) -> bool {
        (1..=60).contains(&self.recovery_minutes) && self.undo_steps <= 5000
    }
}

impl Default for SavePreferences {
    fn default() -> Self {
        Self {
            auto_recovery: true,
            recovery_minutes: 5,
            backup_previous: true,
            undo_steps: 200,
        }
    }
}

#[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum GroupMode {
    Normal,
    #[default]
    Fade,
    Hide,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct GroupPreferences {
    mode: GroupMode,
    fade_strength: u8,
    hide_similar: bool,
}

#[cfg(not(target_arch = "wasm32"))]
impl GroupPreferences {
    pub(crate) fn valid(self) -> bool {
        self.fade_strength <= 100
    }

    pub(crate) fn hides(self, peer: bool) -> bool {
        self.mode == GroupMode::Hide || (self.hide_similar && peer)
    }

    pub(crate) fn fade(self) -> u8 {
        if self.mode == GroupMode::Fade {
            (f64::from(self.fade_strength) / 100. * 255.).round_ties_even() as u8
        } else {
            0
        }
    }
}

impl Default for GroupPreferences {
    fn default() -> Self {
        Self {
            mode: GroupMode::Fade,
            fade_strength: 75,
            hide_similar: false,
        }
    }
}

fn preference_row(ui: &mut Ui, label: &str, widgets: impl FnOnce(&mut Ui, egui::Id)) {
    let width = ui.available_width();
    if width < 488.0 {
        let caption = ui.label(label).id;
        ui.horizontal(|ui| widgets(ui, caption));
        return;
    }
    ui.horizontal(|ui| {
        // Share the field edge from page to page, including “Outside the open group”.
        let indent = 192.0 - ui.spacing().item_spacing.x;
        let caption = ui.allocate_ui_with_layout(
            Vec2::new(indent, 38.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_min_width(indent);
                ui.label(label).id
            },
        ).inner;
        widgets(ui, caption);
    });
}

fn choice(ui: &mut Ui, id: &str, label: &str, value: &str, options: impl FnOnce(&mut Ui)) {
    preference_row(ui, label, |ui, caption| {
        let field = ui.available_width();
        let inactive = &mut ui.visuals_mut().widgets.inactive;
        inactive.weak_bg_fill = Color32::TRANSPARENT;
        inactive.bg_stroke = Stroke::NONE;
        ui.spacing_mut().button_padding = Vec2::new(8.0, 4.0);
        ui.spacing_mut().interact_size.y = 38.0;
        let response = chrome::combo_box(id)
            .width(field)
            .selected_text(value)
            .show_ui(ui, |ui| {
                ui.set_min_width(220.0);
                ui.spacing_mut().icon_spacing = 0.0;
                options(ui);
            })
            .response;
        ui.painter().hline(
            response.rect.x_range(),
            response.rect.bottom(),
            (1.0, chrome::colors(ui).field_edge),
        );
        response.labelled_by(caption);
    });
}

pub(super) fn preference_checkbox(ui: &mut Ui, checked: &mut bool, label: &str) -> egui::Rect {
    ui.scope(|ui| {
        ui.spacing_mut().icon_width = 15.0;
        ui.spacing_mut().icon_width_inner = 9.0;
        ui.spacing_mut().icon_spacing = 13.0;
        let colors = chrome::colors(ui);
        let visuals = &mut ui.visuals_mut().widgets.inactive;
        visuals.corner_radius = 0.into();
        visuals.bg_stroke = Stroke::new(1.0_f32, colors.ink);
        visuals.bg_fill = if *checked { colors.ink } else { colors.paper };
        visuals.fg_stroke = Stroke::new(1.5_f32, colors.paper);
        ui.checkbox(checked, RichText::new(label).color(chrome::colors(ui).ink))
            .rect
    })
    .inner
}

impl Workbench {
    pub(super) fn general_preferences_panel(&self, ui: &mut Ui, draft: &mut NavigationPreferences) {
        ui.spacing_mut().item_spacing.y = 9.0;
        ui.spacing_mut().interact_size.y = 38.0;
        self.appearance_preferences(ui, draft);
        ui.add_space(19.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(self.t("Interface and navigation", "界面与导航"))
                    .font(chrome::medium(19.0)),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let more = self.icon_button(
                    ui,
                    "panel_options",
                    self.t("More navigation options", "更多导航选项"),
                    true,
                );
                chrome::menu(&more).width(280.0).show(|ui| {
                    ui.checkbox(
                        &mut draft.invert_orbit_y,
                        self.t("Invert vertical orbit", "反转垂直环绕"),
                    );
                    if chrome::menu_row(
                        ui,
                        self.t("Restore navigation defaults", "恢复导航默认值"),
                        "",
                        false,
                        true,
                    )
                    .clicked()
                    {
                        draft.invert_wheel = false;
                        draft.invert_orbit_y = false;
                        draft.middle_drag_pans = false;
                        ui.close();
                    }
                });
            });
        });
        choice(
            ui,
            "preferences-language",
            self.t("Language", "界面语言"),
            if draft.chinese {
                "简体中文"
            } else {
                "English"
            },
            |ui| {
                chrome::combo_option(ui, &mut draft.chinese, false, "English");
                chrome::combo_option(ui, &mut draft.chinese, true, "简体中文");
            },
        );
        let outline_name = |mode| match mode {
            SelectionOutline::ThroughGeometry => self.t("Include occluded edges", "包含遮挡边"),
            SelectionOutline::VisibleContours => self.t("Visible contours", "仅可见轮廓"),
        };
        let mut outline = draft.selection_outline.unwrap_or_default();
        choice(
            ui,
            "selection-outline",
            self.t("Selection outline", "多选轮廓"),
            outline_name(outline),
            |ui| {
                for mode in [
                    SelectionOutline::ThroughGeometry,
                    SelectionOutline::VisibleContours,
                ] {
                    if chrome::combo_option(ui, &mut outline, mode, outline_name(mode)).clicked() {
                        draft.selection_outline = Some(mode);
                        ui.close();
                    }
                }
            },
        );
        ui.add_space(8.0);
        ui.spacing_mut().interact_size.y = 34.0;
        preference_checkbox(
            ui,
            &mut draft.sidebar_labels,
            self.t("Show toolbar labels", "显示工具栏文字"),
        );
        preference_checkbox(
            ui,
            &mut draft.middle_drag_pans,
            self.t(
                "Middle-drag pans, Shift + middle-drag orbits",
                "中键拖动平移，Shift + 中键环绕",
            ),
        );
        preference_checkbox(
            ui,
            &mut draft.invert_wheel,
            self.t("Reverse scroll zoom", "反转滚轮缩放方向"),
        );
    }

    pub(super) fn save_preferences_panel(&self, ui: &mut Ui, save: &mut SavePreferences) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            ui.label(
                RichText::new(self.t("Automatic Recovery", "自动保存")).font(chrome::medium(19.0)),
            );
            let _auto = preference_checkbox(
                ui,
                &mut save.auto_recovery,
                self.t("Automatically save recovery copies", "自动保存恢复副本"),
            );
            ui.add_enabled_ui(save.auto_recovery, |ui| {
                preference_row(ui, self.t("Save interval", "保存间隔"), |ui, caption| {
                    ui.spacing_mut().interact_size = Vec2::new(100.0, 38.0);
                    let _minutes = ui
                        .add(
                            egui::DragValue::new(&mut save.recovery_minutes)
                                .range(1..=60)
                                .suffix(" min")
                                .update_while_editing(false),
                        )
                        .labelled_by(caption);
                    #[cfg(feature = "qa-benchmark")]
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(egui::Id::new("qa-recovery-minutes"), _minutes.rect.center())
                    });
                });
            });
            let _previous = preference_checkbox(
                ui,
                &mut save.backup_previous,
                self.t(
                    "Keep the previous file as a .bak backup",
                    "保存时保留上一版 .bak 备份",
                ),
            );
            #[cfg(feature = "qa-benchmark")]
            ui.ctx().data_mut(|data| {
                data.insert_temp(egui::Id::new("qa-recovery"), _auto.center());
                data.insert_temp(egui::Id::new("qa-previous-file"), _previous.center());
            });
            ui.add_space(20.0);
        }
        ui.label(
            RichText::new(self.t("File and History", "文件与历史")).font(chrome::medium(19.0)),
        );
        preference_row(ui, self.t("Undo steps", "撤销步数"), |ui, caption| {
            ui.spacing_mut().interact_size = Vec2::new(100.0, 38.0);
            let _undo = ui
                .add(
                    egui::DragValue::new(&mut save.undo_steps)
                        .range(0..=5000)
                        .update_while_editing(false),
                )
                .labelled_by(caption);
            #[cfg(feature = "qa-benchmark")]
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::new("qa-undo-depth"), _undo.rect.center()));
        });
        ui.label(
            RichText::new(self.t(
                "Set 0 for unlimited undo history. Lowering the limit discards older undo steps in open projects when you save this setting.",
                "0 表示不限步数。调低上限并保存设置后，已打开项目中超出上限的较早步骤将无法撤销。",
            ))
            .color(chrome::colors(ui).muted),
        );
    }

    pub(super) fn group_preferences_panel(&self, ui: &mut Ui, edit: &mut GroupPreferences) {
        ui.label(RichText::new(self.t("Group Editing", "组编辑")).font(chrome::medium(19.0)));
        let mode_name = |mode| match mode {
            GroupMode::Normal => self.t("Normal", "正常显示"),
            GroupMode::Fade => self.t("Fade", "淡化"),
            GroupMode::Hide => self.t("Hide", "隐藏"),
        };
        choice(
            ui,
            "edit-rest-mode",
            self.t("Outside the open group", "组外几何"),
            mode_name(edit.mode),
            |ui| {
                for mode in [GroupMode::Normal, GroupMode::Fade, GroupMode::Hide] {
                    if chrome::combo_option(ui, &mut edit.mode, mode, mode_name(mode)).clicked() {
                        ui.close();
                    }
                }
            },
        );
        ui.add_enabled_ui(edit.mode == GroupMode::Fade, |ui| {
            preference_row(ui, self.t("Fade intensity", "淡化强度"), |ui, caption| {
                ui.add(egui::Slider::new(&mut edit.fade_strength, 0..=100).suffix(" %"))
                    .labelled_by(caption);
            });
        });
        ui.add_space(8.0);
        let _peers = preference_checkbox(
            ui,
            &mut edit.hide_similar,
            self.t(
                "Hide other instances of the edited component",
                "隐藏正在编辑的组件的其他实例",
            ),
        );
        #[cfg(feature = "qa-benchmark")]
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new("qa-hide-peers"), _peers.center()));
    }
}
