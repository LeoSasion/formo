use std::{collections::HashMap, sync::mpsc};

use eframe::egui::{self, Context, Key, Rect, RichText, Stroke, Ui, Vec2};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Workbench, inspector::field_row};
use crate::{
    api::{self, Layer, PickedFile, Update},
    chrome::{self, INK, LINE, MUTED, PAPER},
};

#[cfg(not(target_arch = "wasm32"))]
#[path = "brick_editor.rs"]
mod brick_editor;
#[cfg(not(target_arch = "wasm32"))]
#[path = "drafting/layer_swatch.rs"]
mod layer_swatch;

const MAX_PATTERN_FILE: u32 = 4 * 1024 * 1024;
const QUICK_HATCHES: [Option<&str>; 4] =
    [None, Some("diagonal"), Some("crosshatch"), Some("brick")];

#[derive(Clone, Deserialize)]
#[serde(default)]
pub(crate) struct LayerDrafting {
    linetype: String,
    #[serde(skip)]
    line_color: Option<[f64; 3]>,
    pub(crate) lineweight: Option<f64>,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub(crate) cut_weight: Option<f64>,
    hatch: Option<String>,
    hatch_angle: f64,
    hatch_scale: f64,
    hatch_preview: Vec<[f32; 4]>,
    #[serde(skip)]
    native_hatch: Option<formo_api::LayerHatch>,
}

impl Default for LayerDrafting {
    fn default() -> Self {
        Self {
            linetype: "continuous".into(),
            line_color: None,
            lineweight: None,
            #[cfg(not(target_arch = "wasm32"))]
            cut_weight: None,
            hatch: None,
            hatch_angle: 0.0,
            hatch_scale: 1.0,
            hatch_preview: Vec::new(),
            native_hatch: None,
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl LayerDrafting {
    pub(crate) fn native(layer: &formo_api::Layer, line_color: Option<[f64; 3]>) -> Self {
        let linetype = layer.lin.as_deref()
            .map(|name| format!("lin:{name}"))
            .unwrap_or_else(|| json!(layer.linetype).as_str().unwrap().to_owned());
        let settings = Self {
            linetype,
            line_color,
            lineweight: layer.lineweight,
            cut_weight: layer.cut_weight,
            ..Self::default()
        };
        let Some(h) = layer.hatch else {
            return settings;
        };
        Self {
            hatch: layer.pat.as_deref().map(|name| format!("pat:{name}")).or_else(|| {
                serde_json::to_value(h.pattern)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_owned))
            }),
            hatch_angle: h.angle,
            hatch_scale: h.scale,
            native_hatch: Some(h),
            ..settings
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn millimetres(text: &str) -> Option<f64> {
    text.trim().parse().ok().or_else(|| {
        crate::native::measurement("length", text, 0.001, false).map(|m| m * 1000.)
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn hatch_offsets(
    ui: &mut Ui,
    hatch: &mut formo_api::LayerHatch,
    chinese: bool,
) -> Result<(), String> {
    if !hatch.pattern.can_offset() {
        return Ok(());
    }
    let mut pair = hatch.offset_mm.unwrap_or_default();
    let mut invalid = false;
    field_row(
        ui,
        if chinese {
            "偏移 (mm)"
        } else {
            "Offset (mm)"
        },
        |ui| {
            let width = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
            for (axis, field) in ["hatch_x", "hatch_y"].into_iter().enumerate() {
                ui.allocate_ui_with_layout(
                    Vec2::new(width, 32.),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.label(RichText::new(["X", "Y"][axis]).color(chrome::colors(ui).muted));
                        if let Some(text) =
                            committed_field(ui, field, pair[axis].to_string(), "0", "")
                        {
                            let mm = millimetres(&text);
                            if let Some(v) = mm.filter(|x| x.abs() <= 10000.) {
                                pair[axis] = v;
                            } else {
                                invalid = true;
                            }
                        }
                    },
                );
            }
        },
    );
    if invalid {
        return Err(if chinese {
            "每个方向的偏移须在 −10000 至 10000 mm 之间。"
        } else {
            "Enter each offset between −10000 and 10000 mm."
        }
        .into());
    }
    hatch.offset_mm = (pair != [0.; 2]).then_some(pair);
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn hatch_color_field(
    ui: &mut Ui,
    label: &str,
    color: &mut Option<formo_api::HatchColor>,
    preview: [f64; 3],
    auto: &str,
    chinese: bool,
) {
    use formo_api::HatchColor;
    let mut rgb = preview.map(|c| (c * 255.).round_ties_even() as u8);
    ui.push_id(label, |ui| {
        field_row(ui, label, |ui| {
            let labels = [
                auto,
                if chinese { "随图层" } else { "By layer" },
                if chinese { "自定义" } else { "Custom" },
            ];
            let mode = match color {
                None => 0,
                Some(HatchColor::Layer) => 1,
                Some(HatchColor::Rgb(_)) => 2,
            };
            let mut next = mode;
            let picker = chrome::combo_box("source")
                .width((ui.available_width() - 112.).max(65.))
                .truncate()
                .selected_text(labels[mode])
                .show_ui(ui, |ui| {
                    for (i, text) in labels.into_iter().enumerate() {
                        let option = chrome::combo_option(ui, &mut next, i, text);
                        #[cfg(feature = "qa-benchmark")]
                        if ui.is_rect_visible(option.rect) {
                            ui.ctx().data_mut(|d| {
                                d.insert_temp(
                                    egui::Id::new(format!("qa-source-{label}-{i}")),
                                    option.rect.center(),
                                )
                            });
                        }
                        if option.clicked() {
                            ui.close();
                        }
                    }
                });
            #[cfg(feature = "qa-benchmark")]
            if ui.is_rect_visible(picker.response.rect) {
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        egui::Id::new(format!("qa-source-{label}")),
                        picker.response.rect.center(),
                    )
                });
            }
            #[cfg(not(feature = "qa-benchmark"))]
            let _ = picker;
            if chrome::color_edit(ui, &mut rgb, None, label, chinese).changed() {
                *color = Some(HatchColor::Rgb(rgb.map(|c| f64::from(c) / 255.)));
            } else if mode != next {
                *color = match next {
                    0 => None,
                    1 => Some(HatchColor::Layer),
                    _ => Some(HatchColor::Rgb(preview)),
                };
            }
        });
    });
}

fn section_library() -> &'static Library {
    static BUILTINS: std::sync::LazyLock<Library> = std::sync::LazyLock::new(|| {
        let hatches = [
            ("brick", "Brick", "砖纹"),
            ("brick_header", "Header bond", "丁砖"),
            ("brick_on_edge", "Brick on edge", "侧砌"),
            ("brick_rowlock", "Rowlock", "侧砌丁砖"),
            ("brick_auto", "Bond by wall thickness", "按墙厚自动组砌"),
            ("brick_bond", "English bond", "英式组砌"),
            ("brick_one_half", "One and a half bricks", "一砖半墙"),
            ("brick_cross", "English cross bond", "英式十字组砌"),
            ("brick_flemish", "Flemish bond", "弗莱明式组砌"),
            ("brick_dutch", "Dutch bond", "荷兰式组砌"),
            ("brick_honeycomb", "Honeycomb bond", "透空花砌"),
            ("block", "Hollow concrete block", "混凝土空心砌块"),
            ("aac_block", "Aerated concrete block", "加气混凝土砌块"),
            ("hollow_brick", "Hollow brick", "空心砖"),
            ("perforated_block", "Load-bearing ceramic block", "承重多孔砌块"),
            ("concrete_brick", "Precast concrete brick", "预制混凝土砖"),
            ("solid", "Solid", "实心"),
            ("diagonal", "Diagonal", "斜线"),
            ("double_diagonal", "Double diagonal", "双斜线"),
            ("dashed_diagonal", "Dashed diagonal", "斜虚线"),
            ("crosshatch", "Crosshatch", "交叉线"),
            ("grid", "Grid", "方格"),
            ("dots", "Dots", "点阵"),
            ("plus", "Crosses", "十字"),
            ("steel", "Steel", "钢材"),
            ("aluminium", "Aluminium", "铝材"),
            ("bronze", "Bronze", "青铜"),
            ("lead", "Lead", "铅"),
            ("glass", "Glass", "玻璃"),
            ("plastic", "Plastic", "塑料"),
            ("mesh", "Expanded metal", "金属网"),
            ("fire_brick", "Fire brick", "耐火砖"),
            ("tile", "Tile", "瓷砖"),
            ("rigid_insulation", "Rigid insulation", "硬质保温板"),
            ("parquet", "Parquet", "拼花地板"),
            ("hexagon", "Hexagons", "六边形"),
            ("crops", "Crops", "作物"),
            ("water", "Water", "水面"),
            ("earth", "Earth", "土壤"),
            ("clay", "Clay", "黏土"),
            ("waterproofing", "Waterproofing", "防水层"),
            ("plywood", "Plywood", "胶合板"),
            ("clt", "Cross-laminated timber", "正交胶合木"),
            ("concrete", "Concrete", "混凝土"),
            ("reinforced", "Reinforced concrete", "钢筋混凝土"),
            ("lean_concrete", "Lean concrete", "素混凝土垫层"),
            ("sand", "Sand", "砂"),
            ("fill", "Made ground", "回填土"),
            ("gravel", "Gravel", "砾石"),
            ("rammed_earth", "Rammed earth", "夯土"),
            ("plaster", "Plaster", "抹灰"),
            ("asphalt", "Asphalt", "沥青"),
            ("stone", "Stone", "石材"),
            ("rock", "Bedrock", "基岩"),
            ("rubble", "Rubble masonry", "毛石砌体"),
            ("cobblestone", "Cobblestones", "卵石铺面"),
            ("osb", "Oriented strand board", "定向刨花板"),
            ("shrubs", "Shrubs", "灌木"),
            ("grass", "Grass", "草地"),
            ("wetland", "Wetland", "湿地"),
            ("wood_boards", "Timber boards", "木板"),
            ("wood_grain", "Wood grain", "自然木纹"),
            ("wood_open", "Open grain", "疏木纹"),
            ("wood_flame", "Flame grain", "火焰木纹"),
            ("acoustic", "Acoustic panel", "吸音板"),
            ("tactile", "Tactile paving", "盲道砖"),
            ("canopy", "Tree canopy", "树冠"),
            ("wood_end", "End grain", "木材年轮"),
            ("chequer_plate", "Chequer plate", "花纹钢板"),
            ("roof_tile", "Roof tiles", "屋面瓦"),
            ("wood", "Wood", "木材"),
            ("wood_diagonal", "Diagonal wood", "斜木纹"),
            ("herringbone", "Herringbone paving", "人字铺装"),
            ("wood_herringbone", "Herringbone flooring", "人字木地板"),
            ("insulation", "Batt insulation", "保温棉"),
            ("insulation_zigzag", "Zigzag insulation", "折线保温层"),
            ("wood_cross", "Timber cross section", "木材横截面"),
            ("ashlar", "Ashlar", "料石砌体"),
        ]
        .into_iter()
        .map(|(key, en, zh)| Pattern {
            key: key.into(),
            label: en.into(),
            chinese: Some(zh.into()),
            pattern: vec![],
            pieces: None,
            lettering: None,
        })
        .collect();
        let diagonal: Vec<_> = (-4..7)
            .map(|i| {
                let x = i as f32 * 3.;
                [x, 12., x + 12., 0.]
            })
            .collect();
        let mut cross = diagonal.clone();
        cross.extend(diagonal.iter().map(|&[x, _, xx, _]| [x, 0., xx, 12.]));
        let mut brick = Vec::new();
        for i in 0..4 {
            let y = i as f32 * 3.;
            brick.push([0., y, 20., y]);
            for j in 0..3 {
                let x = j as f32 * 9. + (i % 2) as f32 * 4.5;
                brick.push([x, y, x, y + 3.]);
            }
        }
        use formo_api::LineType::*;
        let lines = [
            (Continuous, "Continuous", "实线"),
            (Dashed, "Dashed", "虚线"),
            (DashedShort, "Short dash", "短虚线"),
            (DashedLong, "Long dash", "长虚线"),
            (Dotted, "Dotted", "点线"),
            (Dashdot, "Dash dot", "点划线"),
            (Dashdotdot, "Dash double dot", "双点划线"),
            (Center, "Center", "中心线"),
            (Phantom, "Phantom", "假想线"),
            (Border, "Border", "边界线"),
        ].into_iter().map(|(kind, label, chinese)| Pattern {
            key: json!(kind).as_str().unwrap().to_owned(),
            label: label.into(),
            chinese: Some(chinese.into()),
            pattern: kind.pattern().to_vec(),
            pieces: None,
            lettering: None,
        }).collect();
        Library {
            lines,
            hatches,
            #[cfg(not(target_arch = "wasm32"))]
            bricks: Default::default(),
            swatches: HashMap::from([
                ("diagonal".into(), diagonal),
                ("crosshatch".into(), cross),
                ("brick".into(), brick),
            ]),
        }
    });
    &BUILTINS
}

#[derive(Default, Deserialize)]
pub(crate) struct Library {
    lines: Vec<Pattern>,
    hatches: Vec<Pattern>,
    // Keep the project defaults once, separate from each layer's stored override.
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    bricks: formo_api::BrickLibrary,
    swatches: HashMap<String, Vec<[f32; 4]>>,
}

#[derive(Deserialize)]
struct Pattern {
    key: String,
    label: String,
    chinese: Option<String>,
    #[serde(default)]
    pattern: Vec<f32>,
    pieces: Option<Vec<f64>>,
    #[serde(skip)]
    lettering: Option<formo_api::LineLettering>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Library {
    pub(crate) fn native(
        patterns: &formo_core::model::pat::Library,
        lines: &formo_core::model::lin::Library,
        bricks: &formo_api::BrickLibrary,
    ) -> Self {
        Self {
            bricks: *bricks,
            lines: lines
                .iter()
                .map(|(key, line)| Pattern {
                    key: format!("lin:{key}"),
                    label: if key == &line.label {
                        key.clone()
                    } else {
                        format!("{key} · {}", line.label)
                    },
                    chinese: None,
                    pattern: formo_core::model::lin::drawn_dashes(&line.pattern),
                    pieces: Some(line.pattern.clone()),
                    lettering: line.lettering(),
                })
                .collect(),
            hatches: patterns
                .iter()
                .map(|(name, pat)| Pattern {
                    key: format!("pat:{name}"),
                    label: if name == &pat.label {
                        name.clone()
                    } else {
                        format!("{name} · {}", pat.label)
                    },
                    chinese: None,
                    pattern: vec![],
                    pieces: None,
                    lettering: None,
                })
                .collect(),
            ..Default::default()
        }
    }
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
    pub(crate) kind: String,
    pub(crate) count: usize,
    pub(crate) skipped: Vec<String>,
}

#[derive(Default)]
pub(super) struct Drafting {
    library: Library,
    editor: Option<LineEditor>,
    #[cfg(not(target_arch = "wasm32"))]
    brick: Option<brick_editor::BrickEditor>,
    picker: Option<PatternReceiver>,
    #[cfg(not(target_arch = "wasm32"))]
    export: Option<mpsc::Receiver<Result<Option<std::path::PathBuf>, String>>>,
    binding: Option<(String, String)>,
    imported: Option<ImportSummary>,
}

type PatternReceiver = mpsc::Receiver<(&'static str, Result<Option<PickedFile>, String>)>;

struct LineEditor {
    #[cfg(not(target_arch = "wasm32"))]
    confirm_remove: bool,
    #[cfg(not(target_arch = "wasm32"))]
    original: Option<String>,
    layer: String,
    name: String,
    pieces: String,
    word: String,
    size: String,
    gap: Option<usize>,
}

impl Drafting {
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn brick_library_changed(&self, next: &Library) -> bool {
        self.library.bricks != next.bricks
    }

    pub(super) fn brick_overlay(
        &self, _session: Option<&str>, _revision: Option<&str>,
    ) -> Option<&crate::viewport::SectionOverlay> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(editor) = &self.brick {
            return editor.overlay(_session?, _revision?);
        }
        None
    }

    pub(super) fn modal(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if self.brick.is_some() {
            return true;
        }
        self.editor.is_some()
    }

    pub(super) fn apply(
        &mut self,
        library: Library,
        imported: Option<ImportSummary>,
        replaced: bool,
    ) {
        self.library = library;
        if replaced {
            self.editor = None;
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.brick = None;
            }
            self.imported = None;
        }
        if imported.is_some() {
            self.imported = imported;
        }
    }
}

impl Workbench {
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn layer_legend_swatch(&self, ui: &mut Ui, layer: &crate::api::Layer) {
        layer_swatch::paint(self, ui, layer);
    }

    pub(super) fn layer_drafting(&mut self, ui: &mut Ui, layer: &Layer) {
        let native = self.is_native();
        let library = if native {
            section_library()
        } else {
            &self.drafting.library
        };
        let hatches = self
            .drafting
            .library
            .hatches
            .iter()
            .filter(|_| native)
            .chain(library.hatches.iter());
        let drafting = &layer.drafting;
        let mut line_key = drafting.linetype.as_str();
        let mut line_color = drafting.line_color;
        let mut hatch_key = drafting.hatch.as_deref();
        #[allow(unused_mut)]
        let mut hatch_settings = drafting.native_hatch;
        let mut update = json!({"op":"layer_drafting", "layer":layer.name});
        let lines = self
            .drafting
            .library
            .lines
            .iter()
            .filter(|_| native)
            .chain(library.lines.iter());
        let current_line = lines.clone().find(|line| line.key == drafting.linetype);
        #[cfg(not(target_arch = "wasm32"))]
        let mut brick_editor = None;
        #[cfg(not(target_arch = "wasm32"))]
        let mut display_lines = None;
        let mut edit_line = false;
        let mut editor_line = current_line;
        let mut import = None;
        #[cfg(not(target_arch = "wasm32"))]
        let mut export = None;
        let mut error = None;
        ui.push_id((&layer.name, "layer-drafting"), |ui| {
            ui.add_space(22.);
            let title = RichText::new(self.t("Layer drafting", "图层表达")).font(chrome::medium(19.));
            if !native {
                ui.label(title.clone());
                ui.label(RichText::new(&layer.name).color(chrome::colors(ui).muted));
            }
            #[cfg(not(target_arch = "wasm32"))]
            if native {
                let compact = ui.available_width() < 300.;
                ui.horizontal(|ui| {
                    ui.label(title);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let mut visible = self.viewport.modeling_aids().model_linetypes;
                        let line_types = self.t("Line types in model", "模型中的线型");
                        let label = if compact && !self.chinese { "Model line types" } else { line_types };
                        let toggle = ui.add_enabled(!self.busy, egui::Checkbox::new(&mut visible, label))
                            .on_hover_text(line_types);
                        #[cfg(feature = "qa-benchmark")]
                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-model-linetypes"), toggle.rect.center()));
                        if toggle.changed() { display_lines = Some(visible); }
                    });
                });
                // Keep both actions next to their format, even on a compact English panel.
                let action_height = 30.;
                let action_width = (ui.available_width() * 0.25).max(68.);
                for (kind, format, open, save) in [
                    ("lin", "LIN", self.t("Import LIN…", "导入 LIN…"), self.t("Export LIN…", "导出 LIN…")),
                    ("pat", "PAT", self.t("Import PAT…", "导入 PAT…"), self.t("Export PAT…", "导出 PAT…")),
                ] {
                    ui.add_space(8.);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.;
                        ui.spacing_mut().interact_size.y = action_height;
                        let label_width = ui.available_width() - 2. * (action_width + 4.);
                        ui.allocate_ui_with_layout(Vec2::new(label_width, action_height), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.set_min_width(label_width);
                            ui.label(RichText::new(format).font(chrome::medium(14.)));
                            if kind == "lin" {
                                let full = self.t("Edit line type…", "编辑线型…");
                                let label = if compact && !self.chinese { "Edit…" } else { full };
                                let editor = ui.add_enabled(!self.busy && layer.visible && !layer.locked,
                                    egui::Button::new(label).frame_when_inactive(false)).on_hover_text(full);
                                #[cfg(feature = "qa-benchmark")]
                                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-edit-lin"),editor.rect.center()));
                                edit_line = editor.clicked();
                            }
                        });
                        let button = |ui: &mut Ui, label, hint: &str, enabled| {
                            let response = ui.add_enabled(enabled, egui::Button::new(label)
                                .frame_when_inactive(false).min_size(Vec2::new(action_width, action_height)));
                            response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), hint));
                            response.on_hover_text(hint).on_disabled_hover_text(hint)
                        };
                        let available = kind == "pat" || !self.drafting.library.lines.is_empty();
                        let load = button(ui, self.t("Import…", "导入…"), open, !self.busy);
                        let write = button(ui, self.t("Export…", "导出…"), save, !self.busy && available);
                        #[cfg(feature = "qa-benchmark")]
                        ui.ctx().data_mut(|d| {
                            for (action, button) in [("import", &load), ("export", &write)] {
                                d.insert_temp(egui::Id::new(format!("qa-{action}-{kind}")), button.rect.center());
                            }
                        });
                        if load.clicked() { import = Some(kind); }
                        if write.clicked() { export = Some(kind); }
                    });
                }
                if let Some(summary) = self.drafting.imported.as_ref().filter(|s|s.kind=="lin") {
                    let count=summary.count;
                    let skipped=summary.skipped.len();
                    let notice=if self.chinese {
                        format!("导入 {count} 个线型，跳过 {skipped} 个")
                    } else {
                        format!("Imported {count} line types, skipped {skipped}")
                    };
                    let response=ui.weak(notice);
                    if skipped>0 {
                        response.on_hover_text(summary.skipped.iter().take(12).cloned().collect::<Vec<_>>().join(", "));
                    }
                }
            }
            ui.add_space(11.);
            if !native {
                ui.label(RichText::new(self.t("Line type and width", "线型与线宽")).strong());
            }
            ui.add_enabled_ui(!self.busy && (!native || layer.visible && !layer.locked), |ui| {
                let line_picker = |ui: &mut Ui, width: f32| {
                    let name = current_line.map_or(drafting.linetype.as_str(), |line| line.label(self.chinese));
                    let picker = chrome::combo_box("line-type");
                    let picker = if native { picker.height(chrome::menu_list_height(380.)) } else { picker };
                    let picker = picker.width(width)
                        .truncate()
                        .selected_text(name)
                        .show_ui(ui, |ui| {
                            for line in lines {
                                let clicked = chrome::combo_option(ui, &mut line_key, line.key.as_str(), line.label(self.chinese));
                                #[cfg(feature = "qa-benchmark")]
                                ui.ctx().data_mut(|d| {
                                    let id = egui::Id::new(format!("qa-line-{}", line.key));
                                    if ui.clip_rect().contains(clicked.rect.center()) {
                                        d.insert_temp(id, clicked.rect.center());
                                    } else {
                                        d.remove::<egui::Pos2>(id);
                                    }
                                });
                                if clicked.clicked() {
                                    ui.close();
                                } else if native && line.key.starts_with("lin:") {
                                    if clicked.secondary_clicked() {
                                        editor_line = Some(line);
                                        edit_line = true;
                                        ui.close();
                                    }
                                    clicked.on_hover_text(line.label(self.chinese))
                                        .on_hover_text(self.t("Right-click to edit or delete this line type",
                                            "右键编辑或删除该线型"));
                                }
                            }
                        });
                    #[cfg(feature = "qa-benchmark")]
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-line-type"), picker.response.rect.center()));
                    if native && drafting.linetype.starts_with("lin:") {
                        picker.response.on_hover_text(name).on_disabled_hover_text(name);
                    }
                };
                if native {
                    let mut color_controls = |ui: &mut Ui| {
                        let label = self.t("Line type color", "线型颜色");
                        let [r,g,b,_] = layer.rgba.unwrap_or([0,0,0,255]);
                        let automatic = if self.viewport.modeling_aids().color_by_layer {
                            [r,g,b]
                        } else {
                            self.viewport.rendered_style().map_or([0.39,0.37,0.34], |s|s.edge_color)
                                .map(|v|(v*255.).round_ties_even() as u8)
                        };
                        let mut rgb = line_color.map(|v| v.map(|x| (x*255.).round_ties_even() as u8))
                            .unwrap_or(automatic);
                        // The same swatch moves to a second row on narrow panels.
                        let id = ("line-color", &self.session, self.modeling.revision(), &layer.name, &drafting.linetype);
                        let swatch = ui.scope_builder(egui::UiBuilder::new().id(id), |ui| {
                            chrome::color_edit(ui, &mut rgb, None, label, self.chinese)
                        });
                        if swatch.inner.changed() {
                            line_color = Some(rgb.map(|c| f64::from(c)/255.));
                        }
                        ui.add_space(6.);
                        let reset = ui.add_enabled(line_color.is_some(),
                            egui::Button::new(self.t("Auto", "自动")).small())
                            .on_hover_text(self.t("Reset the color for all layers using this line type",
                                "恢复所有使用此线型的图层的默认线色"));
                        #[cfg(feature = "qa-benchmark")]
                        ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new("qa-line-auto"),reset.rect.center()));
                        if reset.clicked() { line_color = None; }
                    };
                    let width = ui.available_width();
                    let kind = self.t("Line type", "线型");
                    if width < 300. {
                        field_row(ui, kind, |ui| line_picker(ui, ui.available_width()));
                        field_row(ui, self.t("Line color", "线色"), color_controls);
                    } else {
                        // Set the row height before egui centers its first label.
                        ui.spacing_mut().interact_size.y = 33.;
                        ui.horizontal(|ui| {
                            let short = !self.chinese && width < 340.;
                            ui.label(if short { "Line" } else { kind }).on_hover_text(kind);
                            ui.add_space(8.);
                            // ComboBox::width is a minimum. Limit its layout too, so a long
                            // LIN name cannot push the swatch and Auto out of the panel.
                            let width = (ui.available_width() - 162.).max(100.);
                            ui.allocate_ui(Vec2::new(width, ui.spacing().interact_size.y), |ui| {
                                line_picker(ui, width);
                            });
                            ui.add_space(6.);
                            color_controls(ui);
                        });
                    }
                    ui.add_space(14.);
                    return;
                }
                field_row(ui, self.t("Line type", "线型"), |ui| {
                    line_picker(ui, ui.available_width());
                });
                // The service uses layer_drafting. Native widths live together
                // under Layer properties and commit through SetLayerPen.
                line_swatch(ui, current_line.map_or(&[], |line| line.pattern.as_slice()), drafting.lineweight.map(|v| v as f32));
                field_row(ui, self.t("Paper line width", "纸面线宽"), |ui| {
                    if let Some(text) = committed_field(ui, "line-weight", drafting.lineweight.map(|width| width.to_string()).unwrap_or_default(), self.t("From sheet", "随图纸"), "mm") {
                        if text.is_empty() {
                            update["lineweight"] = Value::Null;
                        } else if let Ok(value) = text.parse::<f64>() && (0.05..=5.0).contains(&value) {
                            update["lineweight"] = json!(value);
                        } else {
                            error = Some(self.t("Enter a line width between 0.05 and 5 mm.", "请输入 0.05 至 5 mm 的线宽。").into());
                        }
                    }
                });
                edit_line = ui.button(self.t("Edit line type…", "编辑线型…")).clicked();
                ui.add_space(8.0);
                ui.separator();
            });
            ui.add_enabled_ui(!self.busy && (!native || layer.visible && !layer.locked),|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(self.t("Section hatch", "剖面填充")).strong())
                        .on_hover_text(self.t("Choose By Layer for the section or section box fill.", "在剖面或剖切盒的填充中选择“按图层”即可显示。"));
                    #[cfg(not(target_arch = "wasm32"))]
                    if native {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            brick_editor = self.brick_button(ui, layer);
                        });
                    }
                });
                if native { ui.add_space(5.0); }
                let tile_width = ((ui.available_width() - 3.0 * ui.spacing().item_spacing.x) / 4.0).max(36.0);
                ui.horizontal(|ui| {
                    for (key, label) in QUICK_HATCHES.into_iter().zip([
                        self.t("None", "无"), self.t("Diagonal", "斜线"),
                        self.t("Cross", "交叉"), self.t("Brick", "砖纹"),
                    ]) {
                        let swatch = key.and_then(|value| library.swatches.get(value));
                        let tile=hatch_tile(ui, label, swatch.map_or(&[], Vec::as_slice), key == hatch_key, tile_width);
                        #[cfg(feature = "qa-benchmark")]
                        if ui.is_rect_visible(tile.rect) {
                            ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(format!("qa-layer-{}",key.unwrap_or("clear"))),tile.rect.center()));
                        }
                        if tile.clicked() {
                            hatch_key = key;
                        }
                    }
                });
                field_row(ui, self.t("Hatch pattern", "填充图案"), |ui| {
                    let selected = hatches.clone().find(|hatch| Some(hatch.key.as_str()) == hatch_key);
                    let picker = chrome::combo_box("hatch-type");
                    let picker = if native {picker.height(chrome::menu_list_height(456.))} else {picker};
                    let picker = picker.width(ui.available_width())
                        .truncate()
                        .selected_text(selected.map_or(self.t("From section", "随剖面"), |hatch| hatch.label(self.chinese)))
                        .show_ui(ui, |ui| {
                            if chrome::combo_option(ui, &mut hatch_key, None, self.t("From section", "随剖面")).clicked() {
                                ui.close();
                            }
                            #[cfg(any(test, feature = "qa-benchmark"))]
                            let mut visible_rows = egui::Rect::NOTHING;
                            for hatch in hatches {
                                let option = chrome::combo_option(ui, &mut hatch_key, Some(hatch.key.as_str()), hatch.label(self.chinese));
                                #[cfg(any(test, feature = "qa-benchmark"))]
                                ui.ctx().data_mut(|d| {
                                    let id=egui::Id::new(format!("qa-hatch-{}",hatch.key));
                                    d.insert_temp(egui::Id::new(format!("qa-hatch-row-{}",hatch.key)),option.rect.center());
                                    if ui.clip_rect().contains(option.rect.center()) {
                                        visible_rows.extend_with(option.rect.center());
                                        d.insert_temp(id,option.rect.center());
                                    } else {
                                        d.remove::<egui::Pos2>(id);
                                    }
                                });
                                if option.clicked() {
                                    ui.close();
                                }
                            }
                            #[cfg(any(test, feature = "qa-benchmark"))]
                            ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new("qa-hatch-menu"),visible_rows.center()));
                        });
                    #[cfg(any(test, feature = "qa-benchmark"))]
                    ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new("qa-hatch-type"),picker.response.rect.center()));
                    #[cfg(not(any(test, feature = "qa-benchmark")))]
                    let _ = picker;
                });
                if !native && let Some(hatch) = &drafting.hatch {
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 54.0), egui::Sense::hover());
                    hatch_sample(ui, rect, &drafting.hatch_preview, hatch == "solid");
                }
                let fitted = native && matches!(hatch_key, Some("insulation" | "insulation_zigzag" | "wood_cross"));
                if fitted {
                    let note = if hatch_key == Some("wood_cross") {
                        self.t("Diagonals fit each section.", "对角线自动贴合各截面。")
                    } else {
                        self.t("Follows each section. Scale changes the spacing.", "沿各截面自动定向，比例调整间距。")
                    };
                    ui.weak(note);
                }
                ui.add_enabled_ui(hatch_key.is_some(), |ui| {
                    for (field, label, value, decimals, suffix, bounds) in [
                        ("hatch_angle", self.t("Angle", "角度"), drafting.hatch_angle, 1, "°", -360.0..=360.0),
                        ("hatch_scale", self.t("Scale", "比例"), drafting.hatch_scale, 2, "×", 0.05..=20.0),
                    ] {
                        if fitted && (field == "hatch_angle" || hatch_key == Some("wood_cross")) {
                            continue;
                        }
                        field_row(ui, label, |ui| {
                            if let Some(text) = committed_field(ui, field, format!("{value:.decimals$}"), "", suffix) {
                                if let Ok(value) = text.parse::<f64>() && bounds.contains(&value) {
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
                if native {
                    #[cfg(not(target_arch="wasm32"))]
                    if let (Some(h),Some([r,g,b,_]))=(hatch_settings.as_mut(),layer.rgba){
                        if !fitted && !h.pattern.coursed() && h.pattern != formo_api::HatchPattern::Solid {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 14.0;
                                let mut model = h.on_paper == Some(false);
                                let sizing = ui.checkbox(&mut model, self.t("Model size", "按实尺"));
                                if sizing.changed() {
                                    h.on_paper = Some(!model);
                                }
                                #[cfg(feature = "qa-benchmark")]
                                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-hatch-model"), sizing.rect.center()));
                                sizing.on_hover_text(self.t("Use material dimensions, or 1:100 for generic patterns. Clear for 1:50 paper spacing.", "采用材料尺寸，通用图案按 1∶100。取消后采用 1∶50 纸面间距。"));
                                if h.pattern.timber() {
                                    let cross = ui.checkbox(&mut h.cross, self.t("Cross on end cuts", "横切自动画叉"));
                                    #[cfg(feature = "qa-benchmark")]
                                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-hatch-cross"), cross.rect.center()));
                                    cross.on_hover_text(self.t("Show diagonals when the timber extends farther through the cut than along it.", "木材沿剖面法线的深度达到截面长边时，改画对角线。"));
                                }
                            });
                        }
                        if let Err(reason)=hatch_offsets(ui,h,self.chinese){error=Some(reason);}
                        let rgb=[r,g,b].map(|v|f64::from(v)/255.);
                        let section=self.layer_cut_ink();
                        let (ink,ground)=formo_core::model::cuts::hatch_colors(*h,rgb,section);
                        hatch_color_field(ui,self.t("Hatch ink","排线颜色"),&mut h.ink,ink,self.t("Section","随剖面"),self.chinese);
                        if h.pattern!=formo_api::HatchPattern::Solid {
                            hatch_color_field(ui,self.t("Hatch ground","排线底色"),&mut h.ground,ground,self.t("Auto","自动"),self.chinese);
                        }
                    }
                    let count = self.drafting.library.hatches.len();
                    if count > 0 {
                        ui.weak(if self.chinese {
                            format!("项目中有 {count} 个自定义图案")
                        } else {
                            format!("Custom patterns in project · {count}")
                        });
                    }
                    return;
                }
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
                    }).color(chrome::colors(ui).muted));
                    if !summary.skipped.is_empty() {
                        ui.label(format!("{} {}", self.t("Skipped", "已跳过"), summary.skipped.join(", ")));
                    }
                }
            });
        });
        let editor = if edit_line {
            let current_line = editor_line;
            let name =
                current_line
                    .filter(|line| line.pieces.is_some())
                    .map_or(String::new(), |line| {
                        if native {
                            line.key
                                .strip_prefix("lin:")
                                .unwrap_or(&line.label)
                                .to_owned()
                        } else {
                            line.label.clone()
                        }
                    });
            let pieces = current_line
                .map(|line| {
                    line.pieces.clone().unwrap_or_else(|| {
                        line.pattern
                            .iter()
                            .enumerate()
                            .map(|(i, value)| f64::from(if i % 2 == 0 { *value } else { -*value }))
                            .collect()
                    })
                })
                .unwrap_or_default();
            let lettering = current_line.and_then(|line| line.lettering.as_ref());
            Some(LineEditor {
                #[cfg(not(target_arch = "wasm32"))]
                confirm_remove: false,
                #[cfg(not(target_arch = "wasm32"))]
                original: current_line.and_then(|l| l.key.strip_prefix("lin:")).map(str::to_owned),
                word: lettering.map_or_else(String::new, |s| s.text.clone()),
                size: lettering.map_or_else(|| "2.5".to_owned(), |s| s.size.to_string()),
                gap: lettering.map(|s| s.at),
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
        if editor.is_some() {
            self.drafting.editor = editor;
            self.drafting.binding = self
                .session
                .clone()
                .zip(self.modeling.revision().map(str::to_owned));
        }
        if native {
            if error.is_some() {
                self.error = error;
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(visible) = display_lines {
                self.edit(ui.ctx(), json!({"op":"modeling_aids","aids":{"model_linetypes":visible}}));
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(kind) = import {
                self.pick_drafting(ui.ctx(), kind);
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(kind) = export {
                self.export_patterns(ui.ctx(), kind);
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            if brick_editor.is_some() {
                self.drafting.brick = brick_editor;
            }
            if line_color != drafting.line_color {
                self.edit(
                    ui.ctx(),
                    json!({"op":"line_type_color","layer":layer.name,"rgb":line_color}),
                );
                return;
            }
            if line_key != drafting.linetype {
                self.edit_layer_rows(
                    ui.ctx(),
                    json!({"op":"layer_linetype","layer":layer.name,"linetype":line_key}),
                );
                return;
            }
            if hatch_key != drafting.hatch.as_deref()
                || hatch_settings != drafting.native_hatch
                || update.get("hatch_scale").is_some()
                || update.get("hatch_angle").is_some()
            {
                // A different bond may use the same piece. A block must never
                // inherit a previous brick's *layer* override (Qt piece_kind).
                #[cfg(not(target_arch = "wasm32"))]
                if hatch_key != drafting.hatch.as_deref()
                    && let Some(h) = hatch_settings.as_mut()
                    && h.brick_mm.is_some()
                    && !hatch_key
                        .and_then(|key| serde_json::from_value(json!(key)).ok())
                        .is_some_and(|pattern| h.pattern.same_brick_kind(pattern))
                {
                    h.brick_mm = None;
                }
                let hatch = match hatch_key {
                    None => json!({"pattern":"from_section"}),
                    Some(pattern) => json!({"pattern":pattern,
                        "on_paper":hatch_settings.and_then(|h|h.on_paper),
                        "cross":hatch_settings.is_some_and(|h|h.cross),
                        "offset_mm":hatch_settings.and_then(|h|h.offset_mm),
                        "brick_mm":hatch_settings.and_then(|h|h.brick_mm),
                        "joints":hatch_settings.and_then(|h|h.joints),
                        "mortar":hatch_settings.is_some_and(|h|h.mortar),
                        "ink":hatch_settings.and_then(|h|h.ink),"ground":hatch_settings.and_then(|h|h.ground),
                        "angle":update["hatch_angle"].as_f64().unwrap_or(drafting.hatch_angle),
                        "scale":update["hatch_scale"].as_f64().unwrap_or(drafting.hatch_scale)}),
                };
                self.edit(
                    ui.ctx(),
                    json!({"op":"layer_hatch","layer":layer.name,"hatch":hatch}),
                );
            }
            return;
        }
        if line_key != drafting.linetype {
            update["linetype"] = json!(line_key);
        }
        if hatch_key != drafting.hatch.as_deref() {
            update["hatch"] = json!(hatch_key);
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

    pub(super) fn pick_drafting(&mut self, ctx: &Context, kind: &'static str) {
        if self.busy || self.session.is_none() {
            return;
        }
        self.begin();
        self.drafting.imported = None;
        self.drafting.binding = self
            .session
            .clone()
            .zip(self.modeling.revision().map(str::to_owned));
        let (sender, receiver) = mpsc::channel();
        self.drafting.picker = Some(receiver);
        #[cfg(feature = "qa-benchmark")]
        if let Some(bytes) =
            ctx.data_mut(|d| d.remove_temp::<Vec<u8>>(egui::Id::new(format!("qa-{kind}-file"))))
        {
            let file = PickedFile {
                name: format!("sample.{kind}"),
                bytes,
                path: None,
            };
            let _ = sender.send((kind, Ok(Some(file))));
            ctx.request_repaint();
            return;
        }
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

    #[cfg(not(target_arch = "wasm32"))]
    fn export_patterns(&mut self, ctx: &Context, kind: &'static str) {
        if self.busy {
            return;
        }
        let (Some(host), Some(session), Some(revision)) = (
            &self.native,
            self.session.as_deref(),
            self.modeling.revision(),
        ) else {
            return;
        };
        let text = match host.export_patterns(session, revision, kind) {
            Ok(text) => text,
            Err(error) => {
                self.error = Some(error);
                return;
            }
        };
        let protected = self.export_protected_paths();
        #[cfg(feature = "qa-benchmark")]
        let path = ctx.data_mut(|d| d.remove_temp(egui::Id::new(format!("qa-{kind}-destination"))));
        #[cfg(not(feature = "qa-benchmark"))]
        let path = None;
        self.begin();
        let (tx, rx) = mpsc::channel();
        self.drafting.export = Some(rx);
        let ctx = ctx.clone();
        api::save_patterns(kind, path, text, protected, move |result| {
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }

    pub(super) fn poll_drafting(&mut self, ctx: &Context) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(rx) = &self.drafting.export {
            let result = match rx.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => Err("Pattern export interrupted.".into()),
            };
            self.drafting.export = None;
            self.busy = false;
            match result {
                Ok(Some(_)) => {
                    self.command_notice = Some((
                        ctx.input(|i| i.time) + 3.,
                        self.t("Pattern file exported.", "已导出图案或线型文件。").into(),
                    ))
                }
                Ok(None) => {}
                Err(error) => self.error = Some(error),
            }
            return;
        }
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
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            let binding = self
                .session
                .clone()
                .zip(self.modeling.revision().map(str::to_owned));
            if binding.is_none() || binding != self.drafting.binding.take() {
                self.error = Some(
                    self.t(
                        "Project changed. Choose the file again.",
                        "项目已变化，请重新选择文件。",
                    )
                    .into(),
                );
                return;
            }
            match formo_core::model::pat::decode(&file.bytes) {
                Ok(text) => self.edit(ctx, json!({"op":format!("import_{kind}"),"text":text})),
                Err(e) => self.error = Some(e.message),
            }
            return;
        }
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

    #[cfg(not(target_arch = "wasm32"))]
    fn can_remove_line(&self, editor: &LineEditor) -> bool {
        self.is_native()
            && self.python_console.edit_ids.is_empty()
            && editor.original.as_ref() == Some(&editor.name)
            && self.drafting.library.lines.iter().any(|line| {
                line.key.strip_prefix("lin:") == Some(editor.name.as_str())
            })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn confirm_line_removal(&mut self, ctx: &Context, mut editor: LineEditor) {
        let Some((session, base)) = self.drafting.binding.clone() else {
            return;
        };
        if self.session.as_ref() != Some(&session)
            || self.modeling.revision() != Some(base.as_str())
            || !self.can_remove_line(&editor)
        {
            self.error = Some(
                self.t(
                    "Project changed. Reopen the line type editor.",
                    "项目已变化，请重新打开线型编辑器。",
                )
                .into(),
            );
            return;
        }
        let key = format!("lin:{}", editor.name);
        let layers: Vec<_> = self
            .layers
            .iter()
            .filter(|l| l.drafting.linetype == key)
            .collect();
        let writable = layers.iter().all(|l| l.visible && !l.locked);
        let mut confirm = false;
        let mut cancel = false;
        let modal = chrome::modal(ctx, "remove-line", |ui| {
            ui.set_width(chrome::dialog_width(ctx, 400.));
            chrome::dialog_title(ui, self.t("Delete line type?", "确认删除线型？"));
            ui.strong(&editor.name);
            if layers.is_empty() {
                ui.label(self.t("No layers use this line type.", "当前没有图层使用此线型。"));
            } else {
                ui.label(self.t(
                    "These layers will switch to Continuous. Their geometry will stay in place.",
                    "以下图层将改用连续实线，图层中的几何保持不变。",
                ));
            }
            egui::ScrollArea::vertical()
                .max_height(160.)
                .show(ui, |ui| {
                    for layer in &layers {
                        ui.label(&layer.name);
                    }
                });
            if !writable {
                ui.label(self.t(
                    "Show and unlock these layers first.",
                    "请先显示并解锁这些图层。",
                ));
            }
            chrome::dialog_actions(ui, |ui| {
                let remove = ui.add_enabled(
                    writable && !self.busy,
                    chrome::dialog_primary(self.t("Delete line type", "删除线型")),
                );
                let back = ui.add(chrome::dialog_secondary(self.t("Cancel", "取消")));
                #[cfg(feature = "qa-benchmark")]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        egui::Id::new("qa-confirm-line-removal"),
                        remove.rect.center(),
                    );
                    d.insert_temp(egui::Id::new("qa-cancel-line-removal"), back.rect.center());
                });
                confirm = remove.clicked();
                cancel = back.clicked();
            });
        });
        if confirm {
            let layers = layers.into_iter().map(|l| l.name.clone()).collect();
            self.drafting.binding = None;
            self.native_snapshot(
                ctx,
                crate::native::Job::ConfirmedLineRemoval {
                    session,
                    base,
                    name: editor.name,
                    layers,
                },
                Update::Edited {
                    select_result: false,
                    line: false,
                },
            );
        } else {
            editor.confirm_remove = !(cancel || modal.should_close());
            self.drafting.editor = Some(editor);
        }
    }

    pub(super) fn drafting_dialog(&mut self, ctx: &Context) {
        #[cfg(not(target_arch = "wasm32"))]
        self.brick_dialog(ctx);
        let Some(mut editor) = self.drafting.editor.take() else {
            return;
        };
        #[cfg(not(target_arch = "wasm32"))]
        if editor.confirm_remove {
            self.confirm_line_removal(ctx, editor);
            return;
        }
        let mut cancel = false;
        let mut submit = None;
        let modal = chrome::modal(ctx, "line-type-editor", |ui| {
            ui.set_width(chrome::dialog_width(ctx, 420.0));
            chrome::dialog_title(ui, self.t("Edit line type", "编辑线型"));
            if self.is_native() {
                ui.weak(if self.chinese {
                    format!("应用到图层「{}」", editor.layer)
                } else {
                    format!("Apply to layer “{}”", editor.layer)
                });
            }
            ui.label(self.t("Name", "名称"));
            let _name = ui.add(
                chrome::dialog_input(egui::TextEdit::singleline(&mut editor.name)).char_limit(64),
            );
            ui.label(self.t("Paper dash sequence (mm)", "纸面线段序列 (mm)"));
            let _pieces = ui.add(
                chrome::dialog_input(egui::TextEdit::singleline(&mut editor.pieces))
                    .hint_text("12, -1.5, 2, -1.5"),
            );
            ui.label(
                RichText::new(self.t(
                    "Positive dash · negative gap · zero dot",
                    "正数绘线 · 负数留白 · 零绘点",
                ))
                .color(chrome::colors(ui).muted),
            );
            let pattern = dash_pieces(&editor.pieces);
            if let Some(pattern) = &pattern {
                line_swatch(ui, &formo_api::line_types::drawn_dashes(pattern), None);
            } else {
                ui.weak(self.t("Enter up to 32 lengths with ink and a gap. Total at least 0.05 mm, each at most 1000 mm.", "最多 32 段，须有绘线或点及间隙。总长至少 0.05 mm，单段不超过 1000 mm。"));
            }
            let mut lettering = None;
            if self.is_native() {
                field_row(ui, self.t("Text", "文字"), |ui| {
                    let _word = ui.add(
                        chrome::dialog_input(egui::TextEdit::singleline(&mut editor.word))
                            .hint_text(self.t("Optional", "可选"))
                            .char_limit(24),
                    );
                    #[cfg(feature = "qa-benchmark")]
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(egui::Id::new("qa-lin-text"), _word.rect.center())
                    });
                });
                if !editor.word.trim().is_empty()
                    && let Some(pieces) = &pattern
                {
                    let gaps = pieces.iter().enumerate().filter(|(_, x)| **x < 0.);
                    let gap = editor
                        .gap
                        .filter(|&i| pieces.get(i).is_some_and(|x| *x < 0.))
                        .or_else(|| {
                            gaps.clone()
                                .min_by(|a, b| a.1.total_cmp(b.1))
                                .map(|(i, _)| i)
                        });
                    editor.gap = gap;
                    field_row(ui, self.t("Gap", "文字间隙"), |ui| {
                        let label = |i: usize| format!("{} · {} mm", i + 1, -pieces[i]);
                        chrome::combo_box("word-gap")
                            .selected_text(gap.map(label).unwrap_or_default())
                            .show_ui(ui, |ui| {
                                for (i, _) in gaps {
                                    if chrome::combo_option(ui, &mut editor.gap, Some(i), label(i))
                                        .clicked()
                                    {
                                        ui.close();
                                    }
                                }
                            });
                    });
                    field_row(ui, self.t("Height (mm)", "字高 (mm)"), |ui| {
                        ui.add(
                            chrome::dialog_input(egui::TextEdit::singleline(&mut editor.size))
                                .char_limit(16),
                        );
                    });
                    if let Some(at) = editor.gap
                        && let Ok(size) = editor.size.trim().parse::<f64>()
                        && (0.5..=20.).contains(&size)
                        && !editor.word.contains([',', '"', '[', ']'])
                        && !editor.word.contains(";;")
                    {
                        lettering = Some(formo_api::LineLettering {
                            text: editor.word.trim().to_owned(),
                            size,
                            at,
                        });
                    } else {
                        ui.weak(self.t(
                            "Use 0.5–20 mm and plain text without commas, quotes or brackets.",
                            "字高范围 0.5–20 mm。文字不能含英文逗号、双引号或方括号。",
                        ));
                    }
                }
            }
            chrome::dialog_actions(ui, |ui| {
                let apply = ui.add_enabled(
                    pattern.is_some()
                        && (editor.word.trim().is_empty() || lettering.is_some())
                        && !editor.name.trim().is_empty()
                        && !editor.name.contains(',')
                        && !editor.name.contains(";;")
                        && !self.busy,
                    chrome::dialog_primary(self.t("Apply", "应用")),
                );
                #[cfg(feature = "qa-benchmark")]
                ui.ctx().data_mut(|d| {
                    for (id, r) in [
                        ("qa-lin-name", &_name),
                        ("qa-lin-pieces", &_pieces),
                        ("qa-lin-apply", &apply),
                    ] {
                        d.insert_temp(egui::Id::new(id), r.rect.center());
                    }
                });
                if apply.clicked() {
                    submit = pattern.map(|pieces| (pieces, lettering));
                }
                cancel = ui
                    .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                    .clicked();
                #[cfg(not(target_arch = "wasm32"))]
                if self.can_remove_line(&editor) {
                    let remove = ui.add_enabled(!self.busy,
                        chrome::dialog_secondary(self.t("Delete line type…", "删除线型…")));
                    #[cfg(feature = "qa-benchmark")]
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-remove-line"), remove.rect.center()));
                    editor.confirm_remove = remove.clicked();
                }
            });
        });
        if let Some((pieces, lettering)) = submit {
            if self.is_native() {
                let binding = self
                    .session
                    .clone()
                    .zip(self.modeling.revision().map(str::to_owned));
                if binding.is_none() || binding != self.drafting.binding.take() {
                    self.error = Some(
                        self.t(
                            "Project changed. Reopen the line type editor.",
                            "项目已变化，请重新打开线型编辑器。",
                        )
                        .into(),
                    );
                    return;
                }
            }
            let mut def = json!({"name":editor.name.trim(),"pieces":pieces});
            if self.is_native() {
                def["lettering"] = json!(lettering);
            }
            self.edit(
                ctx,
                json!({"op":"layer_drafting","layer":editor.layer,"line_definition":def}),
            );
        } else if !cancel && !modal.should_close() {
            self.drafting.editor = Some(editor);
        }
    }

}

// egui may surrender focus on Escape before the workbench handles shortcuts.
// Keep that keystroke with the field so losing focus cannot apply its draft.
pub(super) fn cancelling_field(ctx: &Context) -> bool {
    ctx.input(|i| i.key_pressed(Key::Escape))
        && ctx
            .data(|d| d.get_temp::<egui::Id>(egui::Id::new("formo-draft-field")))
            .is_some_and(|id| ctx.memory(|m| m.had_focus_last_frame(id)))
}

pub(super) fn committed_field(
    ui: &mut Ui,
    source: impl std::hash::Hash,
    value: String,
    hint: &str,
    suffix: &str,
) -> Option<String> {
    committed_input(ui, source, value, hint, suffix, 18).map(|s| s.replace(',', "."))
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn committed_name(
    ui: &mut Ui,
    source: impl std::hash::Hash,
    value: String,
) -> Option<String> {
    committed_input(ui, source, value, "", "", 120).filter(|s| !s.is_empty())
}

fn committed_input(
    ui: &mut Ui,
    source: impl std::hash::Hash,
    value: String,
    hint: &str,
    suffix: &str,
    limit: usize,
) -> Option<String> {
    let id = ui.make_persistent_id(source);
    let draft_id = id.with("draft");
    let draft = ui.data(|memory| memory.get_temp::<String>(draft_id));
    let escape = ui.memory(|memory| memory.has_focus(id) || memory.had_focus_last_frame(id))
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
        .layout_no_wrap(suffix.into(), egui::TextStyle::Body.resolve(ui.style()), chrome::colors(ui).muted)
        .size()
        .x;
    let input = ui.add_sized(
        [
            (ui.available_width() - suffix_width - ui.spacing().item_spacing.x).max(24.0),
            ui.spacing().interact_size.y,
        ],
        egui::TextEdit::singleline(&mut text)
            .id(id)
            .hint_text(hint)
            .vertical_align(egui::Align::Center)
            .char_limit(limit)
            .frame(false),
    );
    #[cfg(feature = "qa-benchmark")]
    for field in ["hatch_angle", "hatch_scale", "hatch_x", "hatch_y"] {
        if id == ui.make_persistent_id(field) && ui.is_rect_visible(input.rect) {
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::new(field), input.rect.center()));
        }
    }
    ui.label(RichText::new(suffix).color(chrome::colors(ui).muted));
    if input.has_focus() {
        ui.data_mut(|memory| {
            memory.insert_temp(egui::Id::new("formo-draft-field"), id);
            memory.insert_temp(draft_id, text);
        });
    } else if draft.is_some() && !escape {
        ui.data_mut(|memory| memory.remove::<String>(draft_id));
        if (input.lost_focus() || input.changed()) && input.enabled() && value != text.trim() {
            return Some(text.trim().to_owned());
        }
    }
    None
}

fn dash_pieces(text: &str) -> Option<Vec<f64>> {
    let fields = text.split([',', ';']);
    if fields.clone().any(|s| s.trim().is_empty()) {
        return None;
    }
    let values = fields
        .flat_map(str::split_whitespace)
        .take(formo_api::line_types::MAX_PIECES + 1)
        .map(str::parse::<f64>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    formo_api::line_types::valid_pieces(&values).then_some(values)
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
    paint_dashes(painter, sample, dashes, pen, 2.6);
}

fn paint_dashes(painter: &egui::Painter, sample: Rect, dashes: &[f32], pen: Stroke, scale: f32) {
    if dashes.is_empty() {
        painter.hline(sample.x_range(), sample.center().y, pen);
        return;
    }
    let mut x = sample.left();
    for (index, length) in dashes.iter().cycle().take(960).enumerate() {
        let draw = index % dashes.len() % 2 == 0;
        let next = (x + (length * scale).max(if draw { 1.0 } else { 0.5 })).min(sample.right());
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
        chrome::colors(ui).ink,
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
    paint_hatch(ui, rect, segments, MUTED, if solid { INK } else { PAPER });
}

fn paint_hatch(
    ui: &Ui,
    rect: Rect,
    segments: &[[f32; 4]],
    ink: egui::Color32,
    ground: egui::Color32,
) {
    let painter = ui.painter().with_clip_rect(rect.shrink(1.0));
    painter.rect_filled(rect, 0.0, ground);
    let point = |x: f32, y: f32| {
        rect.left_top() + Vec2::new(rect.width() * x / 20.0, rect.height() * y / 12.0)
    };
    for &[x, y, a, b] in segments {
        painter.line_segment([point(x, y), point(a, b)], Stroke::new(0.8_f32, ink));
    }
    ui.painter().rect_stroke(
        rect,
        0.0,
        Stroke::new(1.0_f32, LINE),
        egui::StrokeKind::Inside,
    );
}
