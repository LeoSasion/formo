use std::{collections::HashMap, sync::mpsc};

use eframe::egui::{self, Context, Key, Rect, RichText, Stroke, Ui, Vec2};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Workbench, inspector::field_row};
use crate::{
    api::{self, Layer, PickedFile, Update},
    chrome::{self, INK, LINE, MUTED, PAPER},
};

const MAX_PATTERN_FILE: u32 = 4 * 1024 * 1024;
const QUICK_HATCHES: [Option<&str>; 4] =
    [None, Some("diagonal"), Some("crosshatch"), Some("brick")];

#[derive(Clone, Deserialize)]
#[serde(default)]
pub(crate) struct LayerDrafting {
    linetype: String,
    lineweight: Option<f32>,
    hatch: Option<String>,
    hatch_angle: f32,
    hatch_scale: f32,
    hatch_preview: Vec<[f32; 4]>,
}

impl Default for LayerDrafting {
    fn default() -> Self {
        Self {
            linetype: "continuous".into(),
            lineweight: None,
            hatch: None,
            hatch_angle: 0.0,
            hatch_scale: 1.0,
            hatch_preview: Vec::new(),
        }
    }
}

#[derive(Default, Deserialize)]
pub(crate) struct Library {
    lines: Vec<Pattern>,
    hatches: Vec<Pattern>,
    swatches: HashMap<String, Vec<[f32; 4]>>,
}

#[derive(Deserialize)]
struct Pattern {
    key: String,
    label: String,
    chinese: Option<String>,
    #[serde(default)]
    pattern: Vec<f32>,
    pieces: Option<Vec<f32>>,
}

impl Pattern {
    fn label(&self, chinese: bool) -> &str {
        if chinese {
            self.chinese.as_deref().unwrap_or(&self.label)
        } else {
            &self.label
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct ImportSummary {
    kind: String,
    count: usize,
    skipped: Vec<String>,
}

#[derive(Default)]
pub(super) struct Drafting {
    library: Library,
    editor: Option<LineEditor>,
    picker: Option<PatternReceiver>,
    imported: Option<ImportSummary>,
}

type PatternReceiver = mpsc::Receiver<(&'static str, Result<Option<PickedFile>, String>)>;

struct LineEditor {
    layer: String,
    name: String,
    pieces: String,
}

impl Drafting {
    pub(super) fn apply(
        &mut self,
        library: Library,
        imported: Option<ImportSummary>,
        replaced: bool,
    ) {
        self.library = library;
        if replaced {
            self.editor = None;
            self.imported = None;
        }
        if imported.is_some() {
            self.imported = imported;
        }
    }
}

impl Workbench {
    pub(super) fn layer_drafting(&mut self, ui: &mut Ui, layer: &Layer) {
        let drafting = &layer.drafting;
        let mut line_key = drafting.linetype.as_str();
        let mut hatch_key = drafting.hatch.as_deref();
        let mut update = json!({"op":"layer_drafting", "layer":layer.name});
        let current_line = self
            .drafting
            .library
            .lines
            .iter()
            .find(|line| line.key == drafting.linetype);
        let mut edit_line = false;
        let mut import = None;
        let mut error = None;
        ui.push_id((&layer.name, "layer-drafting"), |ui| {
            ui.add_space(10.0);
            ui.separator();
            ui.label(RichText::new(self.t("Layer drafting", "图层表达")).size(19.0).strong());
            ui.label(RichText::new(&layer.name).color(MUTED));
            ui.add_space(5.0);
            ui.label(RichText::new(self.t("Line type and width", "线型与线宽")).strong());
            ui.add_enabled_ui(!self.busy, |ui| {
                field_row(ui, self.t("Line type", "线型"), |ui| {
                    chrome::combo_box("line-type")
                        .width(ui.available_width())
                        .truncate()
                        .selected_text(current_line.map_or(drafting.linetype.as_str(), |line| line.label(self.chinese)))
                        .show_ui(ui, |ui| {
                            for line in &self.drafting.library.lines {
                                let clicked = chrome::combo_option(ui, &mut line_key, line.key.as_str(), line.label(self.chinese));
                                if clicked.clicked() {
                                    ui.close();
                                }
                            }
                        });
                });
                line_swatch(ui, current_line.map_or(&[], |line| line.pattern.as_slice()), drafting.lineweight);
                field_row(ui, self.t("Paper line width", "纸面线宽"), |ui| {
                    if let Some(text) = committed_field(ui, "line-weight", drafting.lineweight.map(|width| format!("{width:.2}")).unwrap_or_default(), self.t("From sheet", "随图纸"), "mm") {
                        if text.is_empty() {
                            update["lineweight"] = Value::Null;
                        } else if let Ok(value) = text.parse::<f32>() && (0.05..=5.0).contains(&value) {
                            update["lineweight"] = json!(value);
                        } else {
                            error = Some(self.t("Enter a line width between 0.05 and 5 mm.", "请输入 0.05 至 5 mm 的线宽。").into());
                        }
                    }
                });
                edit_line = ui.button(self.t("Edit line type…", "编辑线型…")).clicked();
                ui.add_space(8.0);
                ui.separator();
                ui.label(RichText::new(self.t("Section hatch", "剖面填充")).strong());
                let tile_width = ((ui.available_width() - 3.0 * ui.spacing().item_spacing.x) / 4.0).max(36.0);
                ui.horizontal(|ui| {
                    for (key, label) in QUICK_HATCHES.into_iter().zip([
                        self.t("None", "无"), self.t("Diagonal", "斜线"),
                        self.t("Cross", "交叉"), self.t("Brick", "砖纹"),
                    ]) {
                        let swatch = key.and_then(|value| self.drafting.library.swatches.get(value));
                        if hatch_tile(ui, label, swatch.map_or(&[], Vec::as_slice), key == hatch_key, tile_width).clicked() {
                            hatch_key = key;
                        }
                    }
                });
                field_row(ui, self.t("Hatch pattern", "填充图案"), |ui| {
                    let selected = self.drafting.library.hatches.iter().find(|hatch| Some(hatch.key.as_str()) == hatch_key);
                    chrome::combo_box("hatch-type")
                        .width(ui.available_width())
                        .truncate()
                        .selected_text(selected.map_or(self.t("From section", "随剖面"), |hatch| hatch.label(self.chinese)))
                        .show_ui(ui, |ui| {
                            if chrome::combo_option(ui, &mut hatch_key, None, self.t("From section", "随剖面")).clicked() {
                                ui.close();
                            }
                            for hatch in &self.drafting.library.hatches {
                                if chrome::combo_option(ui, &mut hatch_key, Some(hatch.key.as_str()), hatch.label(self.chinese)).clicked() {
                                    ui.close();
                                }
                            }
                        });
                });
                if let Some(hatch) = &drafting.hatch {
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 54.0), egui::Sense::hover());
                    hatch_sample(ui, rect, &drafting.hatch_preview, hatch == "solid");
                }
                ui.add_enabled_ui(hatch_key.is_some(), |ui| {
                    for (field, label, value, decimals, suffix, bounds) in [
                        ("hatch_angle", self.t("Angle", "角度"), drafting.hatch_angle, 1, "°", -360.0..=360.0),
                        ("hatch_scale", self.t("Scale", "比例"), drafting.hatch_scale, 2, "×", 0.05..=20.0),
                    ] {
                        field_row(ui, label, |ui| {
                            if let Some(text) = committed_field(ui, field, format!("{value:.decimals$}"), "", suffix) {
                                if let Ok(value) = text.parse::<f32>() && bounds.contains(&value) {
                                    update[field] = json!(value);
                                } else {
                                    error = Some(self.t("Enter an angle from −360° to 360° and a scale from 0.05 to 20.", "请输入 −360° 至 360° 的角度和 0.05 至 20 的比例。").into());
                                }
                            }
                        });
                    }
                });
                ui.add_space(8.0);
                ui.separator();
                ui.label(RichText::new(self.t("Pattern files", "图案文件")).strong());
                ui.horizontal_wrapped(|ui| {
                    if ui.button(self.t("Import PAT…", "导入 PAT…")).clicked() {
                        import = Some("pat");
                    }
                    if ui.button(self.t("Import LIN…", "导入 LIN…")).clicked() {
                        import = Some("lin");
                    }
                });
                if let Some(summary) = &self.drafting.imported {
                    let kind = summary.kind.to_uppercase();
                    let count = summary.count;
                    ui.label(RichText::new(if self.chinese {
                        format!("已导入 {count} 个 {kind} 图案。")
                    } else {
                        format!("Imported {count} {kind} patterns.")
                    }).color(MUTED));
                    if !summary.skipped.is_empty() {
                        ui.label(format!("{} {}", self.t("Skipped", "已跳过"), summary.skipped.join(", ")));
                    }
                }
            });
        });
        let editor = if edit_line {
            let name = current_line
                .filter(|line| line.pieces.is_some())
                .map_or(String::new(), |line| line.label.clone());
            let pieces = current_line
                .map(|line| {
                    line.pieces.clone().unwrap_or_else(|| {
                        line.pattern
                            .iter()
                            .enumerate()
                            .map(|(i, value)| if i % 2 == 0 { *value } else { -*value })
                            .collect()
                    })
                })
                .unwrap_or_default();
            Some(LineEditor {
                layer: layer.name.clone(),
                name,
                pieces: pieces
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
            })
        } else {
            None
        };
        if line_key != drafting.linetype {
            update["linetype"] = json!(line_key);
        }
        if hatch_key != drafting.hatch.as_deref() {
            update["hatch"] = json!(hatch_key);
        }
        if editor.is_some() {
            self.drafting.editor = editor;
        }
        if update.as_object().is_some_and(|fields| fields.len() > 2) {
            self.edit(ui.ctx(), update);
        } else if let Some(kind) = import {
            self.pick_drafting(ui.ctx(), kind);
        }
        if error.is_some() {
            self.error = error;
        }
    }

    fn pick_drafting(&mut self, ctx: &Context, kind: &'static str) {
        if self.busy || self.session.is_none() {
            return;
        }
        self.begin();
        self.drafting.imported = None;
        let (sender, receiver) = mpsc::channel();
        self.drafting.picker = Some(receiver);
        let ctx = ctx.clone();
        let (title, extensions): (_, &[_]) = if kind == "lin" {
            ("LIN line types", &["lin"])
        } else {
            ("PAT hatch patterns", &["pat"])
        };
        api::pick_assets(
            title,
            extensions,
            false,
            Some(MAX_PATTERN_FILE),
            move |result| {
                let _ = sender.send((kind, result.map(|files| files.into_iter().next())));
                ctx.request_repaint();
            },
        );
    }

    pub(super) fn poll_drafting(&mut self, ctx: &Context) {
        let Some(result) =
            self.drafting
                .picker
                .as_ref()
                .and_then(|picker| match picker.try_recv() {
                    Ok(result) => Some(result),
                    Err(mpsc::TryRecvError::Empty) => None,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        Some(("", Err("Pattern picker closed.".into())))
                    }
                })
        else {
            return;
        };
        self.drafting.picker = None;
        self.busy = false;
        let (kind, result) = result;
        let file = match result {
            Ok(Some(file)) => file,
            Ok(None) => return,
            Err(error) => {
                self.error = Some(error);
                return;
            }
        };
        let mut operation = format!("layer-pattern-import?kind={kind}");
        if let Some(revision) = self.modeling.revision() {
            operation.push_str("&base=");
            operation.push_str(&urlencoding::encode(revision));
        }
        if let Some(url) = self.session_url(&operation) {
            self.begin();
            self.modeling.snapshot(
                api::Request::upload(url, file.bytes),
                Update::Edited {
                    select_result: false,
                    line: false,
                },
                self.client.0.clone(),
                ctx.clone(),
            );
        }
    }

    pub(super) fn drafting_dialog(&mut self, ctx: &Context) {
        let Some(mut editor) = self.drafting.editor.take() else {
            return;
        };
        let mut cancel = false;
        let mut submit = None;
        let modal = chrome::modal(ctx, "line-type-editor", |ui| {
            ui.set_width(chrome::dialog_width(ctx, 420.0));
            chrome::dialog_title(ui, self.t("Edit line type", "编辑线型"));
            ui.label(self.t("Name", "名称"));
            ui.add(
                chrome::dialog_input(egui::TextEdit::singleline(&mut editor.name)).char_limit(64),
            );
            ui.label(self.t("Paper dash sequence (mm)", "纸面线段序列 (mm)"));
            ui.add(
                chrome::dialog_input(egui::TextEdit::singleline(&mut editor.pieces))
                    .hint_text("12, -1.5, 2, -1.5"),
            );
            ui.label(
                RichText::new(self.t(
                    "Positive dash · negative gap · zero dot",
                    "正数绘线 · 负数留白 · 零绘点",
                ))
                .color(MUTED),
            );
            let pattern = dash_pieces(&editor.pieces);
            if let Some(pattern) = &pattern {
                line_swatch(ui, &drawn_dashes(pattern), None);
            }
            chrome::dialog_actions(ui, |ui| {
                if ui
                    .add_enabled(
                        pattern.is_some() && !editor.name.trim().is_empty() && !self.busy,
                        chrome::dialog_primary(self.t("Apply", "应用")),
                    )
                    .clicked()
                {
                    submit = pattern;
                }
                cancel = ui
                    .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                    .clicked();
            });
        });
        if let Some(pieces) = submit {
            self.edit(
                ctx,
                json!({"op":"layer_drafting", "layer":editor.layer,
                "line_definition":{"name":editor.name, "pieces":pieces}}),
            );
        } else if !cancel && !modal.should_close() {
            self.drafting.editor = Some(editor);
        }
    }
}

pub(super) fn committed_field(
    ui: &mut Ui,
    source: impl std::hash::Hash,
    value: String,
    hint: &str,
    suffix: &str,
) -> Option<String> {
    let id = ui.make_persistent_id(source);
    let draft_id = id.with("draft");
    let draft = ui.data(|memory| memory.get_temp::<String>(draft_id));
    let escape = ui.memory(|memory| memory.has_focus(id))
        && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape));
    let mut text = draft
        .clone()
        .filter(|_| !escape)
        .unwrap_or_else(|| value.clone());
    if escape {
        ui.memory_mut(|memory| memory.surrender_focus(id));
        ui.data_mut(|memory| memory.remove::<String>(draft_id));
    }
    let suffix_width = ui
        .painter()
        .layout_no_wrap(suffix.into(), egui::FontId::proportional(13.0), MUTED)
        .size()
        .x;
    let input = ui.add_sized(
        [
            (ui.available_width() - suffix_width - 6.0).max(24.0),
            ui.spacing().interact_size.y,
        ],
        egui::TextEdit::singleline(&mut text)
            .id(id)
            .hint_text(hint)
            .char_limit(18)
            .frame(false),
    );
    ui.label(RichText::new(suffix).color(MUTED));
    if input.has_focus() {
        ui.data_mut(|memory| memory.insert_temp(draft_id, text));
    } else if draft.is_some() && !escape {
        ui.data_mut(|memory| memory.remove::<String>(draft_id));
        if (input.lost_focus() || input.changed()) && input.enabled() && value != text.trim() {
            return Some(text.trim().replace(',', "."));
        }
    }
    None
}

fn dash_pieces(text: &str) -> Option<Vec<f32>> {
    let values = text
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter(|piece| !piece.is_empty())
        .map(str::parse::<f32>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    (values.len() <= 32
        && values.iter().all(|v| v.is_finite() && v.abs() <= 1000.0)
        && values.iter().any(|v| *v < 0.0)
        && values.iter().any(|v| *v >= 0.0)
        && values.iter().map(|v| v.abs()).sum::<f32>() >= 0.05)
        .then_some(values)
}

fn drawn_dashes(pieces: &[f32]) -> Vec<f32> {
    let split = pieces.iter().position(|v| *v >= 0.0).unwrap_or(0);
    let mut pattern = Vec::new();
    let mut drawing = false;
    for value in pieces[split..].iter().chain(&pieces[..split]) {
        let dash = *value >= 0.0;
        if dash == drawing
            && let Some(last) = pattern.last_mut()
        {
            *last += value.abs();
        } else {
            pattern.push(value.abs());
            drawing = dash;
        }
    }
    pattern
}

fn line_swatch(ui: &mut Ui, dashes: &[f32], width: Option<f32>) {
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 42.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect(
        rect,
        1.0,
        PAPER,
        Stroke::new(1.0_f32, LINE),
        egui::StrokeKind::Inside,
    );
    let sample = rect.shrink2(Vec2::new(19.0, 0.0));
    let pen = Stroke::new((width.unwrap_or(0.25) * 4.0).clamp(1.0, 6.0), INK);
    if dashes.is_empty() {
        painter.hline(sample.x_range(), sample.center().y, pen);
        return;
    }
    let mut x = sample.left();
    for (index, length) in dashes.iter().cycle().take(960).enumerate() {
        let draw = index % dashes.len() % 2 == 0;
        let next = (x + (length * 2.6).max(if draw { 1.0 } else { 0.5 })).min(sample.right());
        if draw {
            painter.hline(x..=next, sample.center().y, pen);
        }
        x = next;
        if x >= sample.right() {
            break;
        }
    }
}

fn hatch_tile(
    ui: &mut Ui,
    label: &str,
    lines: &[[f32; 4]],
    selected: bool,
    width: f32,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 69.0), egui::Sense::click());
    let mut swatch = rect;
    swatch.max.y -= 26.0;
    hatch_sample(ui, swatch, lines, false);
    let label_rect = Rect::from_min_max(
        rect.left_bottom() - Vec2::new(0.0, 23.0),
        rect.right_bottom(),
    );
    chrome::paint_control(ui, &response, label_rect, selected);
    ui.painter().text(
        label_rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(13.0),
        INK,
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            label,
        )
    });
    response
}

fn hatch_sample(ui: &Ui, rect: Rect, segments: &[[f32; 4]], solid: bool) {
    let painter = ui.painter().with_clip_rect(rect.shrink(1.0));
    painter.rect_filled(rect, 0.0, if solid { INK } else { PAPER });
    let point = |x: f32, y: f32| {
        rect.left_top() + Vec2::new(rect.width() * x / 20.0, rect.height() * y / 12.0)
    };
    for &[x, y, a, b] in segments {
        painter.line_segment([point(x, y), point(a, b)], Stroke::new(0.8_f32, MUTED));
    }
    ui.painter().rect_stroke(
        rect,
        0.0,
        Stroke::new(1.0_f32, LINE),
        egui::StrokeKind::Inside,
    );
}
