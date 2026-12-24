// SPDX-License-Identifier: GPL-3.0-or-later
//! A draft is bound to the layer and revision that opened it.
use super::{Context, Layer, MUTED, RichText, Ui, Workbench, chrome, egui, field_row, json};
use formo_api::{BrickSize, HatchPattern, JointStyle, LayerHatch};

struct JointPreview {
    scale: u16,
    shown: u16,
    hatch: LayerHatch,
    overlay: Option<crate::viewport::SectionOverlay>,
    issue: Option<String>,
}

pub(super) struct BrickEditor {
    session: String,
    preview: Option<JointPreview>,
    layer: String,
    revision: String,
    hatch: LayerHatch,
    fields: [String; 5],
    automatic: bool,
    joints: Option<JointStyle>,
    mortar: bool,
}

fn mark(_response: &egui::Response, _name: &str) {
    #[cfg(feature = "qa-benchmark")]
    if _response.rect.is_positive() {
        _response
            .ctx
            .data_mut(|d| d.insert_temp(egui::Id::new(_name), _response.rect.center()));
    }
}

impl BrickEditor {
    pub(super) fn overlay(
        &self,
        session: &str,
        revision: &str,
    ) -> Option<&crate::viewport::SectionOverlay> {
        if session != self.session || revision != self.revision {
            return None;
        }
        self.preview.as_ref()?.overlay.as_ref()
    }

    fn size(&self) -> Option<BrickSize> {
        let mut dims = [0.; 5];
        for (v, text) in dims.iter_mut().zip(&self.fields) {
            *v = super::millimetres(text)?;
        }
        BrickSize::checked(dims)
    }
    fn reset(&mut self, size: Option<BrickSize>) {
        self.fields = size
            .unwrap_or_else(|| self.hatch.pattern.default_brick_size())
            .dimensions()
            .map(|x| x.to_string());
        self.automatic = size.is_none();
    }
}

impl Workbench {
    pub(super) fn brick_button(&self, ui: &mut Ui, layer: &Layer) -> Option<BrickEditor> {
        let hatch = layer
            .drafting
            .native_hatch
            .filter(|h| h.pattern.is_brick())?;
        let revision = self.modeling.revision()?;
        let session = self.session.as_ref()?;
        let response = ui.button(self.t("Brick size…", "砖块尺寸…"));
        mark(&response, "brick-edit");
        response.clicked().then(|| BrickEditor {
            session: session.clone(),
            preview: None,
            layer: layer.name.clone(),
            revision: revision.to_owned(),
            hatch,
            fields: hatch
                .brick_mm
                .unwrap_or_else(|| hatch.pattern.default_brick_size())
                .dimensions()
                .map(|x| x.to_string()),
            automatic: hatch.brick_mm.is_none(),
            joints: hatch.joints,
            mortar: hatch.mortar,
        })
    }

    fn preview_bricks(&self, ctx: &Context, editor: &mut BrickEditor) {
        let Some(preview) = &mut editor.preview else {
            return;
        };
        let mut back = false;
        let modal = chrome::preview_bar(ctx, "brick-paper-preview", |ui| {
            ui.set_max_width((ctx.content_rect().width() - 56.).max(1.));
            ui.horizontal_wrapped(|ui| {
                ui.strong(self.t("Joint preview", "灰缝预览"));
                let label = if preview.issue.is_some() {
                    self.t("Unavailable", "不可用")
                } else if preview.hatch.pattern == HatchPattern::Diagonal {
                    self.t("45° hatch", "45° 斜线")
                } else {
                    match preview.hatch.joints {
                        Some(JointStyle::Double) => self.t("Double line", "双线"),
                        Some(JointStyle::None) => self.t("No joints", "隐藏灰缝"),
                        _ => self.t("Single line", "单线"),
                    }
                };
                for n in [10, 15, 20, 50, 75, 100] {
                    let option = ui.selectable_value(&mut preview.scale, n, format!("1∶{n}"));
                    mark(&option, &format!("brick-preview-{n}"));
                }
                ui.label(label);
                let close = ui.add(chrome::dialog_secondary(self.t("Back", "返回")));
                mark(&close, "brick-back");
                back = close.clicked();
            });
            if let Some(message) = &preview.issue {
                ui.label(message);
            }
        });
        if back || modal.should_close() {
            editor.preview = None;
            ctx.request_repaint();
        }
    }

    fn refresh_bricks(&self, ctx: &Context, editor: &mut BrickEditor) {
        let mut draft = editor.hatch;
        draft.brick_mm = editor.size().filter(|_| !editor.automatic);
        draft.joints = editor.joints;
        draft.mortar = editor.mortar;
        let Some(p) = &mut editor.preview else { return };
        if p.shown == p.scale {
            return;
        }
        p.shown = p.scale;
        p.overlay = None;
        p.issue = None;
        let Some(host) = &self.native else { return };
        match host.brick_preview(
            &editor.session,
            &editor.revision,
            &editor.layer,
            draft,
            p.scale,
        ) {
            Ok(Some((scene, hatch))) => {
                p.hatch = hatch;
                p.overlay = Some(self.viewport.section_overlay(scene));
            }
            Ok(None) => {
                p.issue = Some(
                    self.t(
                        "Cut this layer and set the section fill to By Layer to preview joints.",
                        "请先剖切此图层并将剖面填充设为“按图层”。",
                    )
                    .into(),
                )
            }
            Err(e) => p.issue = Some(e),
        }
        ctx.request_repaint();
    }

    pub(super) fn brick_dialog(&mut self, ctx: &Context) {
        let Some(mut editor) = self.drafting.brick.take() else {
            return;
        };
        if self.session.as_ref() != Some(&editor.session)
            || self.modeling.revision() != Some(editor.revision.as_str())
            || !self.layers.iter().any(|l| {
                l.name == editor.layer
                    && l.visible
                    && !l.locked
                    && l.drafting.native_hatch == Some(editor.hatch)
            })
        {
            self.error = Some(
                self.t(
                    "The layer changed. Open Brick size again.",
                    "图层已变化，请重新打开砖块尺寸。",
                )
                .into(),
            );
            return;
        }
        if editor.preview.is_some() {
            self.preview_bricks(ctx, &mut editor);
            self.refresh_bricks(ctx, &mut editor);
            self.drafting.brick = Some(editor);
            return;
        }
        let mut apply = false;
        let mut cancel = false;
        let modal = chrome::modal(ctx, "layer-brick-size", |ui| {
            ui.set_width(chrome::dialog_width(ctx, 400.));
            chrome::dialog_title(ui, self.t("Brick size", "砖块尺寸"));
            ui.label(RichText::new(&editor.layer).color(MUTED).strong());
            ui.add_space(6.);
            let pattern = editor.hatch.pattern;
            let default = match pattern {
                HatchPattern::Block => self.t("Default (Block 15)", "默认（空心砌块 15）"),
                HatchPattern::AacBlock => self.t("Default (Aerated 15)", "默认（加气砌块 15）"),
                HatchPattern::HollowBrick => self.t("Default (Ticholo 12)", "默认（空心砖 12）"),
                HatchPattern::PerforatedBlock => {
                    self.t("Default (Load-bearing 12)", "默认（承重砌块 12）")
                }
                HatchPattern::ConcreteBrick => {
                    self.t("Default (Concrete brick 12)", "默认（混凝土砖 12）")
                }
                _ => self.t("Default (metric)", "默认（公制）"),
            };
            let presets: &[(&str, BrickSize)] = match pattern {
                HatchPattern::HollowBrick => &[
                    (
                        self.t("Ticholo 12", "空心砖 12"),
                        pattern.default_brick_size(),
                    ),
                    (
                        self.t("Ticholo 8", "空心砖 8"),
                        BrickSize::Common([250., 80., 170., 10.]),
                    ),
                    (
                        self.t("Hollow brick 12", "长空心砖 12"),
                        BrickSize::Common([330., 120., 180., 10.]),
                    ),
                    (
                        self.t("Hollow brick 18", "长空心砖 18"),
                        BrickSize::Common([330., 180., 180., 10.]),
                    ),
                ],
                HatchPattern::PerforatedBlock => &[
                    (
                        self.t("Load-bearing 12", "承重砌块 12"),
                        pattern.default_brick_size(),
                    ),
                    (
                        self.t("Load-bearing 18", "承重砌块 18"),
                        BrickSize::Common([330., 180., 190., 10.]),
                    ),
                    (
                        self.t("Rejillón", "多孔砖"),
                        BrickSize::Common([250., 120., 100., 10.]),
                    ),
                ],
                HatchPattern::ConcreteBrick => &[
                    (
                        self.t("Concrete brick 12", "混凝土砖 12"),
                        pattern.default_brick_size(),
                    ),
                    (
                        self.t("Concrete brick 14", "混凝土砖 14"),
                        BrickSize::Common([290., 140., 90., 10.]),
                    ),
                ],
                HatchPattern::Block => &[
                    (
                        self.t("Block 15", "空心砌块 15"),
                        pattern.default_brick_size(),
                    ),
                    (
                        self.t("Block 10", "空心砌块 10"),
                        BrickSize::Common([390., 90., 190., 10.]),
                    ),
                    (
                        self.t("Block 20", "空心砌块 20"),
                        BrickSize::Common([390., 190., 190., 10.]),
                    ),
                ],
                HatchPattern::AacBlock => &[
                    (
                        self.t("Aerated 15", "加气砌块 15"),
                        pattern.default_brick_size(),
                    ),
                    (
                        self.t("Aerated 10", "加气砌块 10"),
                        BrickSize::Common([600., 100., 200., 3.]),
                    ),
                    (
                        self.t("Aerated 20", "加气砌块 20"),
                        BrickSize::Common([600., 200., 200., 3.]),
                    ),
                    (
                        self.t("Aerated 25", "加气砌块 25"),
                        BrickSize::Common([600., 250., 200., 3.]),
                    ),
                ],
                _ => &[
                    (self.t("Metric", "公制"), BrickSize::default()),
                    (
                        self.t("Spain", "西班牙"),
                        BrickSize::Common([240., 115., 50., 10.]),
                    ),
                    (
                        self.t("Chile", "智利"),
                        BrickSize::Common([290., 140., 71., 10.]),
                    ),
                    (
                        self.t("Argentina", "阿根廷"),
                        BrickSize::Common([260., 125., 55., 10.]),
                    ),
                    (
                        self.t("Mexico", "墨西哥"),
                        BrickSize::Common([280., 140., 70., 10.]),
                    ),
                    (
                        self.t("Uruguay", "乌拉圭"),
                        BrickSize::Common([250., 120., 55., 10.]),
                    ),
                ],
            };
            let current = editor.size();
            let label = if editor.automatic {
                default
            } else {
                presets
                    .iter()
                    .find(|(_, size)| Some(*size) == current)
                    .map_or(self.t("Custom", "自定义"), |p| p.0)
            };
            field_row(ui, self.t("Preset", "规格"), |ui| {
                let combo = chrome::combo_box("brick-presets")
                    .width(ui.available_width())
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        let mut selected = current.filter(|_| !editor.automatic);
                        if chrome::combo_option(ui, &mut selected, None, default).clicked() {
                            editor.reset(None);
                            ui.close();
                        }
                        for (i, (name, size)) in presets.iter().copied().enumerate() {
                            let option = chrome::combo_option(ui, &mut selected, Some(size), name);
                            mark(&option, &format!("brick-preset-{i}"));
                            if option.clicked() {
                                editor.reset(Some(size));
                                ui.close();
                            }
                        }
                    });
                mark(&combo.response, "brick-presets");
            });
            for (text, (name, label)) in editor.fields.iter_mut().zip([
                ("brick-l", self.t("Length", "砖长")),
                ("brick-w", self.t("Width", "砖宽")),
                ("brick-h", self.t("Height", "砖高")),
                ("brick-bed", self.t("Bed joint", "水平灰缝")),
                ("brick-head", self.t("Head joint", "竖向灰缝")),
            ]) {
                field_row(ui, label, |ui| {
                    let input = ui.add_sized(
                        [ui.available_width() - 48., 32.],
                        egui::TextEdit::singleline(text).char_limit(48).frame(false),
                    );
                    mark(&input, name);
                    if input.changed() {
                        editor.automatic = false;
                    }
                    if input.lost_focus()
                        && let Some(value) = super::millimetres(text).filter(|v| v.is_finite())
                    {
                        *text = value.to_string();
                    }
                    if text.trim().parse::<f64>().is_ok() {
                        ui.label(RichText::new("mm").color(MUTED));
                    }
                });
            }
            ui.add_space(8.);
            let size = editor.size();
            if let Some(size) = size {
                let [length, width, height, bed, head] =
                    editor.hatch.pattern.brick_axes(size).expect("brick editor");
                let detail = match editor.hatch.pattern {
                    HatchPattern::BrickAuto => self
                        .t(
                            "The bond follows each cut wall.",
                            "按每个剖切区域的墙厚选择排法。",
                        )
                        .to_owned(),
                    HatchPattern::BrickHoneycomb => format!(
                        "{}  {} × {} mm",
                        self.t("Repeat / course", "排砖周期 / 皮高"),
                        (length + head) * 1.5,
                        height + bed
                    ),
                    k if k.mixed_courses() => format!(
                        "{}  {} / {} × {} mm",
                        self.t("Stretcher / header", "顺砖 / 丁砖"),
                        length + head,
                        width + head,
                        height + bed
                    ),
                    _ => format!(
                        "{}  {} × {} mm",
                        self.t("Face module", "立面模数"),
                        length + head,
                        height + bed
                    ),
                };
                ui.label(RichText::new(detail).color(MUTED));
            } else {
                ui.colored_label(ui.visuals().error_fg_color,self.t(
                    "Length 60–600, width 30–400 (up to length), height 20–400 and joints 0–40 mm.",
                    "长 60–600、宽 30–400 且不超过砖长、高 20–400、灰缝 0–40 mm。"));
            }
            ui.add_space(6.);
            field_row(ui, self.t("Joints", "灰缝显示"), |ui| {
                let choices = [
                    (None, self.t("Auto (1∶50)", "自动（1∶50）")),
                    (Some(JointStyle::Single), self.t("Single line", "单线")),
                    (Some(JointStyle::Double), self.t("Double line", "双线")),
                    (Some(JointStyle::None), self.t("Hide joints", "隐藏灰缝")),
                ];
                let label = choices
                    .iter()
                    .find(|(style, _)| *style == editor.joints)
                    .unwrap()
                    .1;
                let combo = chrome::combo_box("brick-joints")
                    .width(ui.available_width())
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        for (i, (style, name)) in choices.into_iter().enumerate() {
                            let option = chrome::combo_option(ui, &mut editor.joints, style, name);
                            mark(&option, &format!("brick-joints-{i}"));
                            if option.clicked() {
                                ui.close();
                            }
                        }
                    });
                mark(&combo.response, "brick-joints");
            });
            ui.add_enabled_ui(editor.joints == Some(JointStyle::Double), |ui| {
                let option = ui.checkbox(
                    &mut editor.mortar,
                    self.t("Fill joints with grey mortar", "用浅灰色填充双线间的砂浆"),
                );
                mark(&option, "brick-mortar");
            });
            chrome::dialog_footer(ui, |ui| {
                let ok = ui.add_enabled(
                    size.is_some() && !self.busy,
                    chrome::dialog_primary(self.t("Apply", "应用")),
                );
                mark(&ok, "brick-apply");
                apply = ok.clicked();
                let close = ui.add(chrome::dialog_secondary(self.t("Cancel", "取消")));
                mark(&close, "brick-cancel");
                cancel = close.clicked();
                let preview = ui.add_enabled(
                    size.is_some() && !self.busy && self.edit_path.is_empty(),
                    chrome::dialog_secondary(self.t("Preview scale", "比例预览")),
                );
                mark(&preview, "brick-preview");
                if preview.clicked() {
                    editor.preview = Some(JointPreview {
                        scale: 50,
                        shown: 0,
                        hatch: editor.hatch,
                        overlay: None,
                        issue: None,
                    });
                }
            });
        });
        if apply {
            let next = editor.size().filter(|_| !editor.automatic);
            if next != editor.hatch.brick_mm
                || editor.joints != editor.hatch.joints
                || editor.mortar != editor.hatch.mortar
            {
                editor.hatch.brick_mm = next;
                editor.hatch.joints = editor.joints;
                editor.hatch.mortar = editor.mortar;
                self.edit(
                    ctx,
                    json!({"op":"layer_hatch","layer":editor.layer,"hatch":editor.hatch}),
                );
            }
        } else if !cancel && !modal.should_close() {
            self.refresh_bricks(ctx, &mut editor);
            self.drafting.brick = Some(editor);
        }
    }
}
