use eframe::egui::{self, Context, Key, Modifiers, RichText, Sense, Ui, Vec2};
use glam::Vec3;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Gesture, Workbench};
use crate::{
    chrome::{self, INK, MUTED},
    viewport::{ViewportResponse, ViewportTool},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum AnnotationTool {
    Section,
    Dimension,
    Text,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub(crate) struct AnnotationSnapshot {
    sections: Vec<Section>,
    dimensions: Vec<Dimension>,
    labels: Vec<Label>,
    style: Style,
}

#[derive(Clone, Deserialize)]
struct Section {
    uid: u64,
    name: String,
    symbol: String,
    point: [f32; 3],
    normal: [f32; 3],
    active: bool,
    frame: bool,
    editable: bool,
    fill_pattern: String,
}

#[derive(Clone, Deserialize)]
struct Dimension {
    id: String,
    label: String,
    text: String,
    editable: bool,
}

#[derive(Clone, Deserialize)]
struct Label {
    id: String,
    text: String,
    editable: bool,
}

#[derive(Clone, Deserialize)]
#[serde(default)]
struct Style {
    ends: String,
    length: String,
    precision: u8,
    show_unit: bool,
    units: Vec<String>,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            ends: "arrow".into(),
            length: "m".into(),
            precision: 2,
            show_unit: true,
            units: vec!["m".into()],
        }
    }
}

#[derive(Default)]
pub(super) struct Annotations {
    snapshot: AnnotationSnapshot,
    section: Option<u64>,
    draft: Option<Draft>,
    dialog: Option<Dialog>,
}

#[derive(Clone, Copy)]
enum Draft {
    Section {
        axis: Option<[f32; 3]>,
    },
    Dimension {
        a: Option<[f32; 3]>,
        b: Option<[f32; 3]>,
    },
    Text {
        anchor: Option<[f32; 3]>,
    },
}

enum Dialog {
    RenameSection {
        id: u64,
        name: String,
        symbol: String,
    },
    Text {
        update: Value,
        text: String,
        dimension: bool,
    },
}

impl Annotations {
    pub(super) fn apply(&mut self, next: AnnotationSnapshot) -> bool {
        let active = |snapshot: &AnnotationSnapshot| {
            snapshot
                .sections
                .iter()
                .filter(|section| section.active)
                .map(|section| (section.uid, section.normal))
                .collect::<Vec<_>>()
        };
        let cuts_changed = active(&self.snapshot) != active(&next);
        if let Some(active) = next.sections.iter().find(|section| section.active)
            && !self
                .snapshot
                .sections
                .iter()
                .any(|section| section.active && section.uid == active.uid)
        {
            self.section = Some(active.uid);
        } else if !next
            .sections
            .iter()
            .any(|section| Some(section.uid) == self.section)
        {
            self.section = next.sections.first().map(|section| section.uid);
        }
        self.snapshot = next;
        cuts_changed
    }
}

impl Workbench {
    pub(super) fn start_annotation(&mut self, tool: AnnotationTool, _ctx: &Context) {
        self.cancel_component_placement();
        self.paste_pending = false;
        self.gesture = Gesture::Idle;
        self.error = None;
        self.annotations.dialog = None;
        self.annotations.draft = Some(match tool {
            AnnotationTool::Section => Draft::Section { axis: None },
            AnnotationTool::Dimension => Draft::Dimension { a: None, b: None },
            AnnotationTool::Text => Draft::Text { anchor: None },
        });
    }

    pub(super) fn cancel_annotation(&mut self) -> bool {
        let placing = self.annotations.draft.take().is_some();
        let editing = self.annotations.dialog.take().is_some();
        placing || editing
    }

    pub(super) fn annotation_viewport_tool(&self) -> Option<ViewportTool<'static>> {
        self.annotations.draft.map(|draft| match draft {
            Draft::Section { axis } => ViewportTool::Section { axis },
            Draft::Dimension { a, b } => ViewportTool::Dimension { a, b },
            Draft::Text { anchor } => ViewportTool::TextLabel { anchor },
        })
    }

    pub(super) fn annotation_hint(&self) -> Option<&'static str> {
        Some(match self.annotations.draft? {
            Draft::Section { .. } => self.t(
                "Click to place a section plane. Arrow keys orient it.",
                "单击放置剖面。方向键调整剖面方向。",
            ),
            Draft::Dimension { a: None, .. } => self.t(
                "Click the first endpoint or an edge.",
                "单击第一个端点或边线。",
            ),
            Draft::Dimension { b: None, .. } => {
                self.t("Click the second endpoint.", "单击第二个端点。")
            }
            Draft::Dimension { .. } => {
                self.t("Click to set the dimension line.", "单击放置尺寸线。")
            }
            Draft::Text { anchor: None } => {
                self.t("Click the anchor for the leader.", "单击标注的引线锚点。")
            }
            Draft::Text { .. } => self.t("Click where the text should appear.", "单击放置文字。"),
        })
    }

    pub(super) fn accept_annotation_placement(
        &mut self,
        ctx: &Context,
        response: &ViewportResponse,
    ) -> bool {
        if self.annotations.dialog.is_some() {
            return true;
        }
        let Some(draft) = self.annotations.draft else {
            return false;
        };
        let Some(point) = response.point.filter(|_| response.clicked) else {
            return true;
        };
        let picked = point.position;
        match draft {
            Draft::Section { axis } => {
                let mut normal = Vec3::from_array(axis.unwrap_or(point.normal));
                if normal.dot(Vec3::from_array(response.eye) - Vec3::from_array(picked)) < 0.0 {
                    normal = -normal;
                }
                self.annotations.draft = None;
                self.edit(
                    ctx,
                    json!({"op":"section_place", "point":picked, "normal":normal.to_array()}),
                );
            }
            Draft::Dimension { a: None, .. } => {
                self.annotations.draft = Some(if let Some([a, b]) = response.annotation_edge {
                    Draft::Dimension {
                        a: Some(a),
                        b: Some(b),
                    }
                } else {
                    Draft::Dimension {
                        a: Some(picked),
                        b: None,
                    }
                });
            }
            Draft::Dimension {
                a: Some(a),
                b: None,
            } => {
                if Vec3::from_array(a).distance(Vec3::from_array(picked)) > 1e-6 {
                    self.annotations.draft = Some(Draft::Dimension {
                        a: Some(a),
                        b: Some(picked),
                    });
                }
            }
            Draft::Dimension {
                a: Some(a),
                b: Some(b),
            } => {
                self.annotations.draft = Some(Draft::Dimension { a: None, b: None });
                self.edit(
                    ctx,
                    json!({"op":"dimension_add", "a":a, "b":b, "at":picked}),
                );
            }
            Draft::Text { anchor: None } => {
                self.annotations.draft = Some(Draft::Text {
                    anchor: Some(picked),
                });
            }
            Draft::Text {
                anchor: Some(anchor),
            } => {
                self.annotations.draft = None;
                self.annotations.dialog = Some(Dialog::Text {
                    update: json!({"op":"label_add", "anchor":anchor, "at":picked}),
                    text: String::new(),
                    dimension: false,
                });
            }
        }
        true
    }

    pub(super) fn annotation_dialog(&mut self, ctx: &Context) {
        if let Some(Draft::Section { axis }) = &mut self.annotations.draft {
            ctx.input_mut(|input| {
                for (key, direction) in [
                    (Key::ArrowUp, Some(Vec3::Z)),
                    (Key::ArrowRight, Some(Vec3::X)),
                    (Key::ArrowLeft, Some(Vec3::Y)),
                    (Key::ArrowDown, None),
                ] {
                    if input.consume_key(Modifiers::NONE, key) {
                        *axis = direction.map(|normal| normal.to_array());
                    }
                }
            });
        }
        let Some(mut dialog) = self.annotations.dialog.take() else {
            return;
        };
        let mut cancel = false;
        let mut submit = false;
        let response = chrome::modal(ctx, "annotation-edit", |ui| {
            ui.set_width(chrome::dialog_width(ctx, 396.0));
            match &mut dialog {
                Dialog::RenameSection { name, symbol, .. } => {
                    chrome::dialog_title(ui, self.t("Rename section", "重命名剖面"));
                    ui.label(self.t("Name", "名称"));
                    ui.add(chrome::dialog_input(egui::TextEdit::singleline(name)));
                    ui.label(self.t("Symbol", "符号"));
                    ui.add(chrome::dialog_input(egui::TextEdit::singleline(symbol)));
                }
                Dialog::Text {
                    text, dimension, ..
                } => {
                    chrome::dialog_title(
                        ui,
                        if *dimension {
                            self.t("Dimension text", "尺寸文字")
                        } else {
                            self.t("Leader text", "引线文字")
                        },
                    );
                    ui.add(chrome::dialog_input(
                        egui::TextEdit::multiline(text).desired_rows(3),
                    ));
                    if *dimension {
                        ui.label(
                            self.t("Leave blank for the measured value.", "留空时显示实测值。"),
                        );
                    }
                }
            }
            chrome::dialog_actions(ui, |ui| {
                let valid = match &dialog {
                    Dialog::RenameSection { name, symbol, .. } => {
                        !name.trim().is_empty() && !symbol.trim().is_empty()
                    }
                    Dialog::Text {
                        text, dimension, ..
                    } => *dimension || !text.trim().is_empty(),
                };
                submit = ui
                    .add_enabled(valid, chrome::dialog_primary(self.t("Apply", "应用")))
                    .clicked();
                cancel = ui
                    .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                    .clicked();
            });
        });
        if submit {
            let update = match dialog {
                Dialog::RenameSection { id, name, symbol } => {
                    json!({"op":"section_rename", "id":id, "name":name, "symbol":symbol})
                }
                Dialog::Text {
                    mut update, text, ..
                } => {
                    update["text"] = text.into();
                    update
                }
            };
            self.edit(ctx, update);
        } else if !cancel && !response.should_close() {
            self.annotations.dialog = Some(dialog);
        }
    }

    pub(super) fn annotations_panel(&mut self, ui: &mut Ui) {
        ui.add_space(12.0);
        ui.label(
            RichText::new(self.t("Section & Annotations", "剖面与标注"))
                .strong()
                .size(17.0),
        );
        ui.add_space(8.0);
        ui.add_enabled_ui(self.session.is_some() && !self.busy, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (tool, label) in [
                    (AnnotationTool::Section, self.t("Section Plane", "剖面")),
                    (AnnotationTool::Dimension, self.t("Dimension", "尺寸")),
                    (AnnotationTool::Text, self.t("Leader Text", "文字标注")),
                ] {
                    if ui.button(label).clicked() {
                        self.start_annotation(tool, ui.ctx());
                    }
                }
            });
            ui.add_space(8.0);
            for section in &self.annotations.snapshot.sections {
                let selected = self.annotations.section == Some(section.uid);
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 29.0), Sense::click());
                if selected {
                    chrome::accent(ui.painter(), rect);
                }
                let text = if section.name.is_empty() {
                    &section.symbol
                } else {
                    &section.name
                };
                ui.painter().text(
                    rect.left_center() + Vec2::new(10.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    text,
                    egui::FontId::proportional(14.0),
                    INK,
                );
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::SelectableLabel,
                        true,
                        selected,
                        text,
                    )
                });
                if response.clicked() {
                    self.annotations.section = Some(section.uid);
                }
            }
            if let Some(section) = self
                .annotations
                .snapshot
                .sections
                .iter()
                .find(|section| Some(section.uid) == self.annotations.section)
                .cloned()
            {
                self.section_properties(ui, &section);
            }
            ui.add_space(12.0);
            ui.separator();
            self.annotation_style(ui);
            self.annotation_rows(ui);
        });
    }

    fn section_properties(&mut self, ui: &mut Ui, section: &Section) {
        let mut enabled = section.active;
        let mut frame = section.frame;
        ui.add_space(7.0);
        ui.add_enabled_ui(section.editable, |ui| {
            if ui
                .checkbox(&mut enabled, self.t("Enabled", "已启用"))
                .changed()
            {
                self.edit(
                    ui.ctx(),
                    json!({"op":"section_enable", "id":section.uid, "enabled":enabled}),
                );
            }
            if ui
                .checkbox(&mut frame, self.t("Show plane", "显示剖面框"))
                .changed()
            {
                self.edit(
                    ui.ctx(),
                    json!({"op":"section_frame", "id":section.uid, "shown":frame}),
                );
            }
            ui.horizontal(|ui| {
                if ui.button(self.t("Reverse", "反向")).clicked() {
                    self.edit(ui.ctx(), json!({"op":"section_reverse", "id":section.uid}));
                }
                if ui.button(self.t("Align View", "对齐视图")).clicked() {
                    self.viewport.align_section(section.point, section.normal);
                    self.current_view = None;
                }
            });
            let mut pattern = section.fill_pattern.as_str();
            chrome::combo_box("section-fill")
                .selected_text(self.fill_name(pattern))
                .show_ui(ui, |ui| {
                    for option in ["hatch", "cross", "solid", "layers", "none"] {
                        chrome::combo_option(ui, &mut pattern, option, self.fill_name(option));
                    }
                });
            if pattern != section.fill_pattern {
                self.edit(
                    ui.ctx(),
                    json!({"op":"section_fill", "id":section.uid, "pattern":pattern}),
                );
            }
            ui.horizontal(|ui| {
                if ui.button(self.t("Rename", "重命名")).clicked() {
                    self.annotations.dialog = Some(Dialog::RenameSection {
                        id: section.uid,
                        name: section.name.clone(),
                        symbol: section.symbol.clone(),
                    });
                }
                if ui.button(self.t("Delete", "删除")).clicked() {
                    self.edit(ui.ctx(), json!({"op":"section_delete", "id":section.uid}));
                }
            });
        });
    }

    fn fill_name(&self, pattern: &str) -> &'static str {
        match pattern {
            "hatch" => self.t("Hatch", "排线"),
            "cross" => self.t("Cross Hatch", "交叉排线"),
            "solid" => self.t("Solid", "实填"),
            "layers" => self.t("By Layer", "按图层"),
            _ => self.t("No Fill", "无填充"),
        }
    }

    fn annotation_style(&mut self, ui: &mut Ui) {
        ui.add_space(8.0);
        ui.label(RichText::new(self.t("Dimension Style", "尺寸样式")).strong());
        let style = self.annotations.snapshot.style.clone();
        let mut length = style.length.as_str();
        let mut precision = style.precision;
        let mut ends = style.ends.as_str();
        let mut show_unit = style.show_unit;
        egui::Grid::new("dimension-style")
            .num_columns(2)
            .spacing([12.0, 5.0])
            .show(ui, |ui| {
                ui.label(self.t("Unit", "单位"));
                chrome::combo_box("dimension-length")
                    .selected_text(self.dimension_unit(length))
                    .show_ui(ui, |ui| {
                        for option in &style.units {
                            chrome::combo_option(
                                ui,
                                &mut length,
                                option.as_str(),
                                self.dimension_unit(option),
                            );
                        }
                    });
                ui.end_row();
                ui.label(self.t("Precision", "精度"));
                chrome::combo_box("dimension-precision")
                    .selected_text(precision.to_string())
                    .show_ui(ui, |ui| {
                        for value in 0..=6 {
                            chrome::combo_option(ui, &mut precision, value, value.to_string());
                        }
                    });
                ui.end_row();
                ui.label(self.t("Ends", "端点"));
                chrome::combo_box("dimension-ends")
                    .selected_text(self.end_name(ends))
                    .show_ui(ui, |ui| {
                        for value in ["arrow", "tick", "none"] {
                            chrome::combo_option(ui, &mut ends, value, self.end_name(value));
                        }
                    });
                ui.end_row();
                ui.checkbox(&mut show_unit, self.t("Show unit", "显示单位"));
                ui.end_row();
            });
        let mut update = json!({"op":"annotation_style"});
        if length != style.length {
            update["length"] = length.into();
        }
        if precision != style.precision {
            update["precision"] = precision.into();
        }
        if ends != style.ends {
            update["ends"] = ends.into();
        }
        if show_unit != style.show_unit {
            update["show_unit"] = show_unit.into();
        }
        if update.as_object().is_some_and(|fields| fields.len() > 1) {
            self.edit(ui.ctx(), update);
        }
    }

    fn dimension_unit<'a>(&self, unit: &'a str) -> &'a str {
        match unit {
            "mm" => self.t("Millimetres (mm)", "毫米 (mm)"),
            "cm" => self.t("Centimetres (cm)", "厘米 (cm)"),
            "m" => self.t("Metres (m)", "米 (m)"),
            "in" => self.t("Inches (in)", "英寸 (in)"),
            "ft" => self.t("Feet (ft)", "英尺 (ft)"),
            _ => unit,
        }
    }

    fn end_name(&self, ends: &str) -> &'static str {
        match ends {
            "tick" => self.t("Oblique tick", "斜线"),
            "none" => self.t("None", "无"),
            _ => self.t("Arrow", "箭头"),
        }
    }

    fn annotation_rows(&mut self, ui: &mut Ui) {
        let snapshot = self.annotations.snapshot.clone();
        if snapshot.dimensions.is_empty() && snapshot.labels.is_empty() {
            return;
        }
        ui.add_space(10.0);
        ui.separator();
        for dim in snapshot.dimensions {
            self.annotation_row(ui, "dimension", &dim.id, &dim.label, dim.text, dim.editable);
        }
        for label in snapshot.labels {
            let summary = label.text.lines().next().unwrap_or_default().to_owned();
            self.annotation_row(ui, "label", &label.id, &summary, label.text, label.editable);
        }
    }

    fn annotation_row(
        &mut self,
        ui: &mut Ui,
        kind: &str,
        id: &str,
        summary: &str,
        text: String,
        editable: bool,
    ) {
        ui.push_id(id, |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(RichText::new(summary).color(INK)).truncate());
                if ui
                    .add_enabled(editable, egui::Button::new(self.t("Edit", "编辑")))
                    .clicked()
                {
                    self.annotations.dialog = Some(Dialog::Text {
                        update: json!({"op":format!("{kind}_edit"), "id":id}),
                        text,
                        dimension: kind == "dimension",
                    });
                }
                if ui
                    .add_enabled(
                        editable,
                        egui::Button::new(RichText::new(self.t("Delete", "删除")).color(MUTED)),
                    )
                    .clicked()
                {
                    self.edit(ui.ctx(), json!({"op":format!("{kind}_delete"), "id":id}));
                }
            });
        });
    }
}
