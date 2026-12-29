// SPDX-License-Identifier: GPL-3.0-or-later
//! A draft is bound to the layer and revision that opened it.
use super::{Context, Layer, RichText, Ui, Workbench, chrome, egui, field_row, json};
use formo_api::{BrickSize, HatchPattern, JointStyle, LayerHatch};

struct JointPreview {
    scale: u16,
    shown: u16,
    hatch: LayerHatch,
    overlay: Option<crate::viewport::SectionOverlay>,
    issue: Option<String>,
}

struct ProjectBrick {
    size: BrickSize,
    layers: usize,
    overrides: usize,
    blocked: Option<String>,
    armed: bool,
}

pub(super) struct BrickEditor {
    session: String,
    document: String,
    opened: u64,
    project: Option<ProjectBrick>,
    preview: Option<JointPreview>,
    layer: String,
    revision: String,
    hatch: LayerHatch,
    project_size: Option<BrickSize>,
    fields: [String; 5],
    automatic: bool,
    joints: Option<JointStyle>,
    mortar: bool,
}

fn mark(_response: &egui::Response, _name: &str) {
    #[cfg(any(test, feature = "qa-benchmark"))]
    if _response.rect.is_positive() {
        _response
            .ctx
            .data_mut(|d| d.insert_temp(egui::Id::new(_name), _response.rect.center()));
        if matches!(_name, "brick-preset-2" | "brick-preset-0" | "brick-joints-2") {
            let hit = (
                _response.interact_rect,
                _response.enabled(),
                _response.contains_pointer(),
                _response.rect.height(),
            );
            _response.ctx.data_mut(|d| d.insert_temp(egui::Id::new(("brick-hit", _name)), hit));
        }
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
            .or(self.project_size)
            .unwrap_or_else(|| self.hatch.pattern.default_brick_size())
            .dimensions()
            .map(|x| x.to_string());
        // Explicitly picking the project's current preset returns to inheritance.
        // Merely opening a layer with a stored, equal-sized override leaves it alone.
        self.automatic = size.is_none() || size == Some(self.project_size
            .unwrap_or_else(|| self.hatch.pattern.default_brick_size()));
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
        let document = self.modeling.document_id()?;
        let project_size = self.drafting.library.bricks.get(hatch.pattern);
        let response = ui.button(self.t("Brick size…", "砖块尺寸…")).on_hover_text(
            if hatch.brick_mm.is_some() {
                self.t("This layer uses its own size.", "此图层使用自定义尺寸。")
            } else if project_size.is_some() {
                self.t("This layer follows the project size.", "此图层跟随项目尺寸。")
            } else {
                self.t("This layer uses the built-in size.", "此图层使用内置尺寸。")
            },
        );
        mark(&response, "brick-edit");
        response.clicked().then(|| BrickEditor {
            session: session.clone(),
            document: document.to_owned(),
            opened: ui.ctx().cumulative_frame_nr(),
            project: None,
            preview: None,
            layer: layer.name.clone(),
            revision: revision.to_owned(),
            hatch,
            project_size,
            fields: hatch
                .brick_mm
                .or(project_size)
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
            editor.opened = ctx.cumulative_frame_nr();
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

    fn project_brick_editable(&self) -> bool {
        self.is_native()
            && !self.busy
            && self.edit_path.is_empty()
            && self.edit_instances.is_none()
            && self.python_console.edit_ids.is_empty()
            && !self.layer_isolation.active
            && self.layer_isolation.pending.is_none()
            && !self.object_isolation.active()
            && self.object_isolation.pending.is_none()
    }

    fn review_project_brick(&self, editor: &BrickEditor, size: BrickSize) -> ProjectBrick {
        let mut review = ProjectBrick {
            size,
            layers: 0,
            overrides: 0,
            blocked: None,
            armed: false,
        };
        let pattern = editor.hatch.pattern;
        let current = editor.project_size.unwrap_or_else(|| pattern.default_brick_size());
        for layer in &self.layers {
            let Some(h) = layer.drafting.native_hatch.filter(|h| pattern.same_brick_kind(h.pattern)) else {
                continue;
            };
            review.layers += 1;
            review.overrides += usize::from(h.brick_mm.is_some());
            if (h.brick_mm.is_some() || current.dimensions() != size.dimensions())
                && (!layer.visible || layer.locked) && review.blocked.is_none()
            {
                review.blocked = Some(layer.name.clone());
            }
        }
        review
    }

    fn project_brick_dialog(&mut self, ctx: &Context, mut editor: BrickEditor, mut review: ProjectBrick) {
        let pattern = editor.hatch.pattern;
        let reset = review.size.dimensions() == pattern.default_brick_size().dimensions();
        let kind = match pattern {
            HatchPattern::Block => self.t("Hollow concrete block", "混凝土空心砌块"),
            HatchPattern::AacBlock => self.t("Aerated concrete block", "加气混凝土砌块"),
            HatchPattern::HollowBrick => self.t("Hollow brick", "空心砖"),
            HatchPattern::PerforatedBlock => self.t("Load-bearing ceramic block", "承重多孔砌块"),
            HatchPattern::ConcreteBrick => self.t("Precast concrete brick", "预制混凝土砖"),
            _ => self.t("Brick", "砖"),
        };
        let mut submit = false;
        let mut back = false;
        let modal = chrome::modal(ctx, "project-brick-size", |ui| {
            ui.set_width(chrome::dialog_width(ctx, 430.));
            chrome::dialog_title(ui, if reset {
                self.t("Restore the built-in size?", "恢复本类内置尺寸？")
            } else {
                self.t("Apply to the entire project?", "应用到整个项目？")
            });
            let [length, width, height, bed, head] = review.size.dimensions();
            ui.strong(format!("{kind} · {length} × {width} × {height} mm"));
            ui.label(if self.chinese {
                format!("水平灰缝 {bed} mm，竖向灰缝 {head} mm")
            } else {
                format!("Bed joint {bed} mm · Head joint {head} mm")
            });
            ui.add_space(6.);
            let (layers, overrides) = (review.layers, review.overrides);
            ui.label(if self.chinese {
                format!("本项目中全部 {layers} 个同类图层将跟随此尺寸，其中 {overrides} 个图层的自定义尺寸将被清除。")
            } else {
                format!("All layers of this kind ({layers}) will follow this size. Custom sizes will be cleared on {overrides} layers.")
            });
            ui.weak(self.t(
                "Only dimensions are applied. Other kinds, joint display and mortar fill stay unchanged.",
                "仅应用尺寸。其他类别、灰缝显示和砂浆填充均不变。",
            ));
            if let Some(layer) = &review.blocked {
                ui.colored_label(ui.visuals().error_fg_color, if self.chinese {
                    format!("请先显示并解锁受影响的图层“{layer}”。")
                } else {
                    format!("Show and unlock the affected layer “{layer}” first.")
                });
            }
            let ready = review.armed && review.blocked.is_none() && self.project_brick_editable();
            chrome::dialog_footer(ui, |ui| {
                let ok = ui.add_enabled(ready, chrome::dialog_primary(if reset {
                    self.t("Restore size", "恢复内置尺寸")
                } else {
                    self.t("Apply to project", "应用到项目")
                }));
                mark(&ok, "brick-project-confirm");
                let cancel = ui.add(chrome::dialog_secondary(self.t("Cancel", "取消")));
                mark(&cancel, "brick-project-cancel");
                #[cfg(any(test, feature = "qa-benchmark"))]
                ctx.data_mut(|d| {
                    d.insert_temp(egui::Id::new("brick-project-impact"), (layers, overrides));
                    d.insert_temp(egui::Id::new("brick-project-ready"), ready);
                    d.insert_temp(egui::Id::new("brick-project-reset"), reset);
                });
                back = cancel.clicked();
                submit = ready && ok.clicked_by(egui::PointerButton::Primary)
                    && ui.input(|i| i.pointer.button_released(egui::PointerButton::Primary)
                        && !i.key_pressed(egui::Key::Enter));
            });
        });
        if back || modal.should_close() || !self.project_brick_editable() {
            editor.opened = ctx.cumulative_frame_nr();
            ctx.request_repaint();
        } else if submit {
            // The caller rechecked the original session, revision, layer and hatch
            // this frame. The worker binds that revision under the document lock.
            self.edit(ctx, json!({"op":"set_project_brick","layer":editor.layer,"size":review.size}));
            return;
        } else {
            if !review.armed && !ctx.input(|i| i.pointer.any_down()) {
                review.armed = true;
                ctx.request_repaint();
            }
            editor.project = Some(review);
        }
        self.drafting.brick = Some(editor);
    }

    pub(super) fn brick_dialog(&mut self, ctx: &Context) {
        let Some(mut editor) = self.drafting.brick.take() else {
            return;
        };
        if self.session.as_ref() != Some(&editor.session)
            || self.modeling.document_id() != Some(editor.document.as_str())
            || self.modeling.revision() != Some(editor.revision.as_str())
            || self.drafting.library.bricks.get(editor.hatch.pattern) != editor.project_size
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
        if let Some(review) = editor.project.take() {
            self.project_brick_dialog(ctx, editor, review);
            return;
        }
        if editor.preview.is_some() {
            self.preview_bricks(ctx, &mut editor);
            self.refresh_bricks(ctx, &mut editor);
            self.drafting.brick = Some(editor);
            return;
        }
        let mut apply = false;
        let mut project = false;
        let mut cancel = false;
        let mut choosing = false;
        let modal = chrome::modal(ctx, "layer-brick-size", |ui| {
            ui.set_width(chrome::dialog_width(ctx, 400.));
            chrome::dialog_title(ui, self.t("Brick size", "砖块尺寸"));
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let enabled = self.project_brick_editable() && editor.size().is_some()
                        && !egui::Popup::is_any_open(ctx)
                        && editor.opened != ctx.cumulative_frame_nr();
                    let button = ui.add_enabled(enabled, egui::Button::new(
                        self.t("Apply to entire project…", "应用到整个项目…"),
                    )).on_hover_text(self.t(
                        "Review all layers of this kind before changing their sizes.",
                        "先核对同类图层，再统一尺寸。",
                    )).on_disabled_hover_text(self.t(
                        "Check the dimensions and exit group editing and isolation.",
                        "请检查尺寸，并退出组编辑和隔离模式。",
                    ));
                    mark(&button, "brick-project");
                    #[cfg(any(test, feature = "qa-benchmark"))]
                    ctx.data_mut(|d| d.insert_temp(egui::Id::new("brick-project-enabled"), enabled));
                    project = button.clicked();
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(&editor.layer).color(chrome::colors(ui).muted).strong()).truncate())
                            .on_hover_text(&editor.layer);
                    });
                });
            });
            ui.add_space(6.);
            let pattern = editor.hatch.pattern;
            let default = match pattern {
                _ if editor.project_size.is_some() => self.t("Follow project", "跟随项目"),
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
                    (self.t("Metric", "公制"), pattern.default_brick_size()),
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
                // egui remembers popup size and scroll state by ID. A three-row
                // concrete list must not clip the fourth row of a longer list.
                let combo = chrome::combo_box(("brick-presets", presets.len()))
                    .width(ui.available_width())
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        let mut selected = current.filter(|_| !editor.automatic);
                        let follow = chrome::combo_option(ui, &mut selected, None, default);
                        mark(&follow, "brick-preset-default");
                        if follow.clicked() {
                            editor.reset(None);
                            ui.close();
                        }
                        for (i, (name, size)) in presets.iter().copied().enumerate() {
                            let builtin;
                            let label = if i == 0 && editor.project_size.is_some() {
                                builtin = format!("{} · {name}", self.t("Built-in", "内置"));
                                builtin.as_str()
                            } else {
                                name
                            };
                            let option = chrome::combo_option(ui, &mut selected, Some(size), label);
                            mark(&option, &format!("brick-preset-{i}"));
                            if option.clicked() {
                                editor.reset(Some(size));
                                ui.close();
                            }
                        }
                    });
                choosing |= combo.inner.is_some();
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
                        ui.label(RichText::new("mm").color(chrome::colors(ui).muted));
                    }
                });
            }
            ui.add_space(8.);
            let size = editor.size();
            #[cfg(any(test, feature = "qa-benchmark"))]
            ctx.data_mut(|data| {
                let dims = egui::Id::new("brick-editor-dimensions");
                if let Some(size) = size {
                    data.insert_temp(dims, size.dimensions());
                } else {
                    data.remove::<[f64; 5]>(dims);
                }
                data.insert_temp(egui::Id::new("brick-editor-automatic"), editor.automatic);
                data.insert_temp(egui::Id::new("brick-editor-project"), editor.project_size.is_some());
            });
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
                ui.label(RichText::new(detail).color(chrome::colors(ui).muted));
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
                choosing |= combo.inner.is_some();
                mark(&combo.response, "brick-joints");
            });
            ui.add_enabled_ui(editor.joints == Some(JointStyle::Double), |ui| {
                let option = ui.checkbox(
                    &mut editor.mortar,
                    self.t("Fill joints with grey mortar", "用浅灰色填充双线间的砂浆"),
                );
                mark(&option, "brick-mortar");
                #[cfg(feature = "qa-benchmark")]
                ctx.data_mut(|d| {
                    d.insert_temp(egui::Id::new("brick-double-joints"), option.enabled());
                    d.insert_temp(egui::Id::new("brick-mortar-checked"), editor.mortar);
                });
            });
            chrome::dialog_footer(ui, |ui| {
                let ready = size.is_some() && !self.busy && !choosing
                    && editor.opened != ctx.cumulative_frame_nr();
                let ok = ui.add_enabled(
                    ready,
                    chrome::dialog_primary(self.t("Apply", "应用")),
                );
                mark(&ok, "brick-apply");
                apply = ok.clicked();
                let close = ui.add(chrome::dialog_secondary(self.t("Cancel", "取消")));
                mark(&close, "brick-cancel");
                cancel = close.clicked();
                let preview = ui.add_enabled(
                    ready && self.edit_path.is_empty(),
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
        if cancel || modal.should_close() {
            return;
        }
        if project && !choosing && !egui::Popup::is_any_open(ctx)
            && self.project_brick_editable() && let Some(size) = editor.size()
        {
            editor.project = Some(self.review_project_brick(&editor, size));
            self.drafting.brick = Some(editor);
            ctx.request_repaint();
        } else if apply && !egui::Popup::is_any_open(ctx) {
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
        } else {
            self.refresh_bricks(ctx, &mut editor);
            self.drafting.brick = Some(editor);
        }
    }
}
