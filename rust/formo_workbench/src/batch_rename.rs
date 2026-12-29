use eframe::egui::{self, Align, Layout, RichText, Ui, Vec2};
use serde_json::json;

use super::Workbench;
use crate::{api::OutlinerGroup, chrome};

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
enum Mode {
    Numbered,
    Replace,
    Affix,
}

impl Mode {
    const ALL: [Self; 3] = [Self::Numbered, Self::Replace, Self::Affix];

    fn properties(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Numbered => ("layers_order", "Name and number", "名称与编号"),
            Self::Replace => ("layers_to_active", "Find and replace", "查找替换"),
            Self::Affix => ("layers_rename", "Prefix and suffix", "前缀与后缀"),
        }
    }
}

pub(super) struct BatchRename {
    rows: Vec<(String, String)>,
    mode: Mode,
    base: String,
    start: usize,
    digits: usize,
    find: String,
    replacement: String,
    match_case: bool,
    prefix: String,
    suffix: String,
}

impl BatchRename {
    pub(super) fn new<'a>(groups: impl Iterator<Item = &'a OutlinerGroup>) -> Self {
        let rows: Vec<_> = groups
            .map(|group| (group.id.clone(), group.name.clone()))
            .collect();
        let mut base = rows
            .first()
            .map(|(_, name)| name.clone())
            .unwrap_or_default();
        for (_, name) in &rows {
            while !name.starts_with(&base) {
                base.pop();
            }
        }
        let base = base
            .trim_end_matches(|ch: char| ch.is_ascii_digit() || " _-#.".contains(ch))
            .trim();
        Self {
            rows,
            mode: Mode::Numbered,
            base: if base.is_empty() { "W" } else { base }.into(),
            start: 1,
            digits: 2,
            find: String::new(),
            replacement: String::new(),
            match_case: false,
            prefix: String::new(),
            suffix: String::new(),
        }
    }

    fn names(&self) -> Vec<String> {
        let folded: String = self.find.chars().flat_map(casefold).collect();
        self.rows
            .iter()
            .enumerate()
            .map(|(index, (_, name))| {
                let proposed = match self.mode {
                    Mode::Numbered => {
                        let number = self.start + index;
                        format!("{}{number:0width$}", self.base, width = self.digits)
                    }
                    Mode::Replace if self.find.is_empty() => return name.clone(),
                    Mode::Replace if self.match_case => name.replace(&self.find, &self.replacement),
                    Mode::Replace => replace_insensitive(name, &folded, &self.replacement),
                    Mode::Affix => format!("{}{name}{}", self.prefix, self.suffix),
                };
                if &proposed == name {
                    proposed
                } else {
                    proposed.trim().to_owned()
                }
            })
            .collect()
    }
}

fn casefold(ch: char) -> std::char::ToLowercase {
    // Greek final sigma is the same letter as an uppercase or medial sigma.
    (if ch == 'ς' { 'σ' } else { ch }).to_lowercase()
}

fn replace_insensitive(mut text: &str, folded: &str, replacement: &str) -> String {
    fn prefix_len(text: &str, folded: &str) -> Option<usize> {
        let mut needle = folded.chars().peekable();
        let mut bytes = 0;
        for ch in text.chars() {
            if !casefold(ch).all(|lower| needle.next() == Some(lower)) {
                return None;
            }
            bytes += ch.len_utf8();
            if needle.peek().is_none() {
                return Some(bytes);
            }
        }
        None
    }

    let mut result = String::with_capacity(text.len());
    while let Some(ch) = text.chars().next() {
        let consumed = if let Some(bytes) = prefix_len(text, folded) {
            result.push_str(replacement);
            bytes
        } else {
            result.push(ch);
            ch.len_utf8()
        };
        text = &text[consumed..];
    }
    result
}

impl Workbench {
    pub(super) fn rename_rows(&self) -> impl Iterator<Item = &OutlinerGroup> {
        self.tree_order.ordered(&self.outliner_groups).filter(|group| {
            if !self.selected.contains(&group.id) && !self.hidden_selection.contains(&group.id) {
                return false;
            }
            self.objects.iter().any(|obj| {
                obj.id == group.id
                    && obj.kind == "group"
                    && (obj.editable
                        || obj.hidden
                            && !obj.locked
                            && !self
                                .layers
                                .iter()
                                .any(|layer| layer.name == obj.layer && layer.locked))
            })
        })
    }

    pub(super) fn batch_rename_form(&mut self, ui: &mut Ui, draft: &mut BatchRename) -> bool {
        let width = chrome::dialog_width(ui.ctx(), 586.0);
        ui.set_width(width);
        let mut close = false;
        ui.horizontal(|ui| {
            ui.heading(self.t("Rename selection", "批量改名"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close = self
                    .icon_button(ui, "window_close", self.t("Close", "关闭"), true)
                    .clicked();
            });
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            for mode in Mode::ALL {
                let (icon, en, zh) = mode.properties();
                let label = self.t(en, zh);
                let selected = draft.mode == mode;
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::splat(42.0), egui::Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, label)
                });
                ui.painter().add(chrome::horizontal_control_background(&response, rect, selected));
                if let Some(image) = self.icons.image(icon, 21.0) {
                    image.paint_at(
                        ui,
                        egui::Rect::from_center_size(rect.center(), Vec2::splat(21.0)),
                    );
                }
                if chrome::sidebar_hint(response, label, true).clicked() {
                    draft.mode = mode;
                }
            }
        });
        let spacing = ui.spacing().item_spacing.x;
        ui.push_id(draft.mode, |ui| match draft.mode {
            Mode::Numbered => {
                let quarter = (width - 2.0 * spacing) / 4.0;
                ui.horizontal_top(|ui| {
                    rename_field(
                        ui,
                        2.0 * quarter,
                        self.t("Base name", "基础名称"),
                        |ui| {
                            ui.add(name_input(&mut draft.base));
                        },
                    );
                    rename_field(ui, quarter, self.t("Start", "起始编号"), |ui| {
                        ui.add_sized(
                            [quarter, 36.0],
                            egui::DragValue::new(&mut draft.start).range(0..=99999),
                        );
                    });
                    rename_field(ui, quarter, self.t("Digits", "位数"), |ui| {
                        ui.add_sized(
                            [quarter, 36.0],
                            egui::DragValue::new(&mut draft.digits).range(1..=6),
                        );
                    });
                });
            }
            Mode::Replace | Mode::Affix => {
                let half = (width - spacing) * 0.5;
                let (labels, values) = if draft.mode == Mode::Replace {
                    (
                        [self.t("Find", "查找"), self.t("Replace with", "替换为")],
                        [&mut draft.find, &mut draft.replacement],
                    )
                } else {
                    (
                        [self.t("Prefix", "前缀"), self.t("Suffix", "后缀")],
                        [&mut draft.prefix, &mut draft.suffix],
                    )
                };
                ui.horizontal_top(|ui| {
                    for (label, value) in labels.into_iter().zip(values) {
                        rename_field(ui, half, label, |ui| {
                            ui.add(name_input(value));
                        });
                    }
                });
                if draft.mode == Mode::Replace {
                    ui.checkbox(&mut draft.match_case, self.t("Match case", "区分大小写"));
                }
            }
        });
        ui.separator();
        preview_row(
            ui,
            width,
            RichText::new(self.t("Current name", "当前名称")).color(chrome::colors(ui).muted),
            RichText::new(self.t("New name", "新名称")).color(chrome::colors(ui).muted),
        );
        ui.separator();
        let names = draft.names();
        let available_height = (ui.ctx().content_rect().height() - 405.0).clamp(80.0, 270.0);
        egui::ScrollArea::vertical()
            .max_height(available_height)
            .show(ui, |ui| {
                for ((_, old), new) in draft.rows.iter().zip(&names) {
                    let changed = old != new;
                    let value = RichText::new(new);
                    preview_row(
                        ui,
                        width,
                        RichText::new(old),
                        if changed { value.strong() } else { value },
                    );
                    ui.separator();
                }
            });
        let limit = if self.is_native() { 120 } else { 240 };
        let invalid = draft.rows.iter().zip(&names).any(|((_,old),name)| {
            old != name && (name.trim().is_empty() || name.chars().count() > limit
                || name.chars().any(char::is_control))
        });
        let changed = draft
            .rows
            .iter()
            .zip(&names)
            .any(|((_, name), new)| name != new);
        if invalid && changed {
            ui.colored_label(
                chrome::colors(ui).marker,
                if self.chinese {
                    format!("每个新名称须包含 1 至 {limit} 个可打印字符。")
                } else {
                    format!("Use 1 to {limit} printable characters per new name.")
                },
            );
        } else {
            ui.label(
                RichText::new(self.t(
                    "Names follow the order in the outliner. The preview updates as you type.",
                    "按结构树顺序改名。输入时会即时更新预览。",
                ))
                .color(chrome::colors(ui).muted)
                .size(14.0),
            );
        }
        let (rename, cancel) = chrome::dialog_footer(ui, |ui| {
            let rename = ui
                .add_enabled(
                    changed && !invalid && !self.busy,
                    chrome::dialog_primary(self.t("Rename", "改名")),
                );
            #[cfg(any(test, feature = "qa-benchmark"))]
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-rename-apply"), rename.rect.center()));
            let rename = rename.clicked();
            let cancel = ui
                .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                .clicked();
            (rename, cancel)
        });
        if rename {
            let names: serde_json::Map<String, serde_json::Value> = draft
                .rows
                .iter()
                .zip(names)
                .filter(|((_, old), name)| old != name)
                .map(|((id, _), name)| (id.clone(), name.into()))
                .collect();
            self.edit(ui.ctx(), json!({"op":"object_batch_rename", "names":names}));
        }
        rename || cancel || close
    }
}

fn name_input(text: &mut String) -> egui::TextEdit<'_> {
    chrome::dialog_input(egui::TextEdit::singleline(text).char_limit(240))
}

fn rename_field(ui: &mut Ui, width: f32, label: &str, field: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(Vec2::new(width, 0.0), Layout::top_down(Align::Min), |ui| {
        ui.set_width(width);
        ui.label(RichText::new(label).color(chrome::colors(ui).muted).size(14.0));
        field(ui);
    });
}

fn preview_row(ui: &mut Ui, width: f32, before: RichText, after: RichText) {
    let half = (width - ui.spacing().item_spacing.x) * 0.5;
    ui.horizontal(|ui| {
        for value in [before, after] {
            let tooltip = value.text().to_owned();
            ui.add_sized([half, 20.0], egui::Label::new(value).truncate())
                .on_hover_text(tooltip);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_rename_preview_uses_tree_order_and_preserves_unicode_replacements() {
        let groups = [
            serde_json::from_value(json!({
                "id": "3", "name": "Muro 02", "parent": null, "depth": 0, "hidden": false,
                "locked": false, "component": false, "layer": "Layer 0", "material": null
            }))
            .unwrap(),
            serde_json::from_value(json!({
                "id": "1", "name": "Muro 01", "parent": null, "depth": 0, "hidden": false,
                "locked": false, "component": false, "layer": "Layer 0", "material": null
            }))
            .unwrap(),
        ];
        let mut draft = BatchRename::new(groups.iter());
        draft.start = 9;
        draft.digits = 3;
        assert_eq!(draft.rows[0].0, "3");
        assert_eq!(draft.names(), ["Muro009", "Muro010"]);

        draft.mode = Mode::Replace;
        draft.find = "MURO".into();
        draft.replacement = "墙".into();
        assert_eq!(draft.names(), ["墙 02", "墙 01"]);
        draft.match_case = true;
        assert_eq!(draft.names(), ["Muro 02", "Muro 01"]);
        assert_eq!(replace_insensitive("ÀÀ 环 à", "à", "$"), "$$ 环 $");
        assert_eq!(replace_insensitive("ΟΣ Ος", "οσ", "x"), "x x");

        draft.mode = Mode::Affix;
        draft.prefix = "A-".into();
        draft.suffix = "-新".into();
        assert_eq!(draft.names(), ["A-Muro 02-新", "A-Muro 01-新"]);
    }
}
