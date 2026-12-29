use super::{Tool, Workbench, inspector::field_row};
use crate::api::Object;
use crate::chrome;
use crate::viewport::{ModelAxis, ScalePivotPick, ViewportResponse, ViewportTool};
use eframe::egui::{self, Align, Context, FontId, RichText, Stroke, Ui, Vec2};
use serde_json::json;

pub(super) struct PreciseScale {
    target: String,
    current: [f64; 3],
    anchor: [f64; 3],
    factors: [String; 3],
    linked: bool,
    picking: Option<ScalePivotPick>,
    pivot: Option<(ScalePivotPick, [f64; 3])>,
    invalid: bool,
    pub(super) field_focused: bool,
}

impl PreciseScale {
    fn new(object: &Object) -> Self {
        let current = object.scale.unwrap_or([1.0; 3]);
        Self {
            target: object.id.clone(),
            current,
            anchor: [0.5; 3],
            factors: current.map(format_factor),
            linked: false,
            picking: None,
            pivot: None,
            invalid: false,
            field_focused: false,
        }
    }

    fn refresh(&mut self, current: [f64; 3]) {
        if current != self.current {
            self.current = current;
            self.factors = current.map(format_factor);
            self.invalid = false;
        }
    }

    fn typed(&self) -> Option<[f64; 3]> {
        if self.linked && self.factors[0] != format_factor(self.current[0]) {
            return parse_factor(&self.factors[0]).map(|factor| [factor; 3]);
        }
        let mut values = self.current;
        for ((text, previous), value) in self.factors.iter().zip(self.current).zip(&mut values) {
            if text != &format_factor(previous) {
                *value = parse_factor(text)?;
            }
        }
        values.into_iter().all(valid_factor).then_some(values)
    }

    fn submission(&mut self, reset: bool, native: bool) -> Option<[f64; 3]> {
        let target = if reset { Some([1.0; 3]) } else { self.typed() };
        self.invalid = target.is_none();
        let factors = target?;
        self.factors = factors.map(format_factor);
        // typed() retains untouched axes at full precision. Even a small
        // relative change can be a significant distance on a long model.
        let changed = if native {
            factors != self.current
        } else {
            factors
                .iter()
                .zip(self.current)
                .any(|(target, current)| (*target / current - 1.0).abs() >= 1e-6)
        };
        changed.then_some(factors)
    }
}

#[test]
fn native_precise_scale_submits_small_edits_without_rounding_untouched_axes() {
    let object = serde_json::from_value(json!({
        "id":"a", "name":"Wall", "kind":"group", "layer":"Default",
        "hidden":false, "locked":false, "editable":true,
        "scale":[1., 1.234567891, 1.]
    }))
    .unwrap();
    let mut state = PreciseScale::new(&object);
    assert_eq!(state.submission(false, true), None);
    state.factors[0] = "1.000001".into();
    assert_eq!(
        state.submission(false, true),
        Some([1.000001, 1.234567891, 1.])
    );
    state.refresh([1.0000001, 1., 1.]);
    assert_eq!(state.submission(true, true), Some([1.; 3]));
}

fn parse_factor(text: &str) -> Option<f64> {
    let value: f64 = text.trim().replace(',', ".").parse().ok()?;
    valid_factor(value).then_some(value)
}

fn valid_factor(value: f64) -> bool {
    value > 1e-9 && value <= 1e7
}

fn format_factor(value: f64) -> String {
    if !(0.00001..1_000_000.0).contains(&value) {
        return format!("{value:.5e}");
    }
    let displayed = format!("{value:.6}");
    let before_decimal = displayed.find('.').unwrap_or(displayed.len());
    let length = displayed
        .trim_end_matches('0')
        .len()
        .max(before_decimal + 3);
    displayed[..length].to_owned()
}

impl Workbench {
    pub(super) fn precise_scale_target(&self) -> Option<&Object> {
        let [id] = self.selected.as_slice() else {
            return None;
        };
        if self.local_selection()
            || !self.hidden_selection.is_empty()
            || self.is_native()
                && (!self.edit_path.is_empty()
                    || self.viewport.scale_source(&self.selected).is_none())
        {
            return None;
        }
        self.objects
            .iter()
            .find(|obj| &obj.id == id && obj.kind == "group" && obj.editable)
    }

    pub(super) fn open_precise_scale(&mut self) {
        if let Some(state) = self.precise_scale_target().map(PreciseScale::new) {
            self.set_tool(Tool::Select);
            self.camera_open = false;
            self.inspector_open = Some(true);
            self.precise_scale = Some(state);
        }
    }

    pub(super) fn precise_scale_viewport_tool(&self) -> Option<ViewportTool<'static>> {
        let state = self.precise_scale.as_ref()?;
        Some(ViewportTool::PreciseScale {
            pick: state.picking,
            pivot: state.pivot.map(|(_, point)| point.map(|v| v as f32)),
        })
    }

    pub(super) fn precise_scale_viewport(&mut self, response: &ViewportResponse) -> bool {
        let Some(state) = self.precise_scale.as_mut() else {
            return false;
        };
        if let (Some(pick), Some(point)) = (state.picking, response.scale_pivot)
            && response.clicked
        {
            if let Some(anchor) = response.scale_fraction {
                state.anchor = anchor;
            }
            state.pivot = Some((pick, point));
            state.picking = None;
        }
        true
    }

    pub(super) fn cancel_precise_scale(&mut self) -> bool {
        let Some(state) = self.precise_scale.as_mut() else {
            return false;
        };
        if state.picking.take().is_none() {
            self.precise_scale = None;
        }
        true
    }

    pub(super) fn precise_scale_hint(&self) -> Option<&str> {
        Some(match self.precise_scale.as_ref()?.picking {
            Some(ScalePivotPick::Box) => self.t(
                "Click a bounding box grip. Esc cancels the pick.",
                "单击包围盒控制柄。按 Esc 取消拾取。",
            ),
            Some(ScalePivotPick::Inference) => self.t(
                "Click an inferred point. Esc cancels the pick.",
                "单击推断点。按 Esc 取消拾取。",
            ),
            None => self.t(
                "Pick a pivot in the model, or enter each axis factor.",
                "从模型拾取基点，也可直接输入各轴倍率。",
            ),
        })
    }

    pub(super) fn precise_scale_panel(&mut self, ui: &mut Ui) {
        let Some(mut state) = self.precise_scale.take() else {
            return;
        };
        let Some(object) = self
            .precise_scale_target()
            .filter(|obj| obj.id == state.target)
        else {
            return;
        };
        let native = self.is_native();
        let name = object.name.clone();
        state.refresh(object.scale.unwrap_or([1.0; 3]));
        let chinese = self.chinese;
        let t = |en, zh| if chinese { zh } else { en };
        let mut close = false;
        let mut submit = false;
        let mut reset = false;
        state.field_focused = false;
        egui::TopBottomPanel::bottom("precise_scale_footer")
            .frame(
                egui::Frame::new()
                    .fill(chrome::colors(ui).panel)
                    .inner_margin(super::inspector::panel_margin(ui, 16)),
            )
            .show_inside(ui, |ui| {
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    let button = if let Some(icon) = self.icons.image("window_close", 16.0) {
                        egui::Button::image_and_text(icon, t("Close", "关闭"))
                    } else {
                        egui::Button::new(t("Close", "关闭"))
                    };
                    close = ui
                        .add(
                            button
                                .frame_when_inactive(false)
                                .min_size(Vec2::new(82.0, 36.0)),
                        )
                        .clicked();
                });
            });
        egui::ScrollArea::vertical()
            .id_salt("precise_scale_fields")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(super::inspector::panel_margin(ui, 20))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 7.0;
                        ui.label(
                            RichText::new(t("Precise scale", "精确缩放"))
                                .font(chrome::medium(19.0))
                                .color(chrome::colors(ui).ink),
                        );
                        ui.label(RichText::new(name).color(chrome::colors(ui).muted));
                        if self.geometry_and_guides() {
                            ui.colored_label(
                                chrome::colors(ui).muted,
                                t("Guides stay in place.", "辅助对象保留在原位。"),
                            );
                        }
                        ui.add_space(5.0);
                        let title = if native {
                            t("Absolute axis factors", "各轴绝对倍率")
                        } else {
                            t("Axis factors", "各轴倍率")
                        };
                        ui.label(RichText::new(title).font(chrome::medium(16.0)));
                        ui.add_enabled_ui(!self.busy && state.picking.is_none(), |ui| {
                            for (axis, label) in ["X", "Y", "Z"].into_iter().enumerate() {
                                field_row(ui, label, |ui| {
                                    let width = (ui.available_width() - 16.0).max(28.0);
                                    let response = ui.add_enabled(
                                        axis == 0 || !state.linked,
                                        egui::TextEdit::singleline(&mut state.factors[axis])
                                            .id_salt(("precise_scale", axis))
                                            .desired_width(width)
                                            .frame(false),
                                    );
                                    state.field_focused |= response.has_focus();
                                    submit |= response.lost_focus()
                                        && (!native
                                            || ui.input(|i| i.key_pressed(egui::Key::Enter)));
                                    if axis == 0 && state.linked && response.changed() {
                                        state.factors[1] = state.factors[0].clone();
                                        state.factors[2] = state.factors[0].clone();
                                    }
                                    ui.colored_label(chrome::colors(ui).muted, "×");
                                });
                            }
                            ui.checkbox(&mut state.linked, t("Link all axes", "联动三个轴"));
                        });
                        if state.invalid {
                            ui.label(
                                RichText::new(t(
                                    "Enter a positive number for each axis.",
                                    "各轴倍率须为正数。",
                                ))
                                .color(ui.visuals().error_fg_color),
                            );
                        }
                        ui.add_space(9.0);
                        ui.separator();
                        ui.label(
                            RichText::new(t("Scale pivot", "变换基点")).font(chrome::medium(16.0)),
                        );
                        let choice = match state.picking {
                            Some(ScalePivotPick::Box) => {
                                t("Pick a bounding box grip", "拾取包围盒控制柄")
                            }
                            Some(ScalePivotPick::Inference) => {
                                t("Pick an inferred point", "拾取推断点")
                            }
                            None => match state.pivot {
                                Some((ScalePivotPick::Box, _)) => {
                                    t("Bounding-box point", "包围盒点")
                                }
                                Some((ScalePivotPick::Inference, _)) => {
                                    t("Inference point", "推断点")
                                }
                                None if native
                                    && self
                                        .outliner_groups
                                        .iter()
                                        .any(|g| g.id == state.target && g.component) =>
                                {
                                    t("Component origin", "组件原点")
                                }
                                None if native => t("Box center", "包围盒中心"),
                                None => t("Object default", "对象默认基点"),
                            },
                        };
                        pivot_row(ui, choice, state.pivot.is_some() || state.picking.is_some());
                        for (pick, en, zh) in [
                            (ScalePivotPick::Box, "Pick a box point", "拾取包围盒点"),
                            (
                                ScalePivotPick::Inference,
                                "Pick an inference point",
                                "拾取推断点",
                            ),
                        ] {
                            if ui
                                .add_enabled(
                                    !self.busy,
                                    egui::Button::new(t(en, zh))
                                        .selected(state.picking == Some(pick))
                                        .min_size(Vec2::new(0.0, 35.0)),
                                )
                                .clicked()
                            {
                                state.picking = Some(pick);
                            }
                        }
                        if ui
                            .add_enabled(
                                state.pivot.is_some() || state.picking.is_some(),
                                egui::Button::new(t("Reset pivot", "重置基点"))
                                    .frame_when_inactive(false),
                            )
                            .clicked()
                        {
                            state.pivot = None;
                            state.anchor = [0.5; 3];
                            state.picking = None;
                        }
                        ui.add_space(9.0);
                        ui.separator();
                        ui.label(RichText::new(t("Scale", "缩放")).font(chrome::medium(16.0)));
                        if native {
                            submit |= ui
                                .add_enabled(
                                    !self.busy && state.picking.is_none(),
                                    chrome::dialog_primary(t("Apply scale", "应用缩放"))
                                        .min_size(Vec2::new(0.0, ui.spacing().interact_size.y)),
                                )
                                .clicked();
                        }
                        if ui
                            .add_enabled(
                                !self.busy && state.picking.is_none(),
                                egui::Button::new(t("Reset scale", "重置缩放"))
                                    .frame_when_inactive(false),
                            )
                            .clicked()
                        {
                            reset = true;
                        }
                    });
            });
        if !self.busy
            && (submit || reset)
            && !close
            && state.picking.is_none()
            && let Some(factors) = state.submission(reset, native)
        {
            if native {
                self.apply_absolute_scale(ui.ctx(), &state, factors);
            } else {
                self.edit_gesture(
                    ui.ctx(),
                    json!({"op":"scale_exact", "id":state.target, "factor":factors,
                           "pivot":state.pivot.map(|(_, point)| point)}),
                    super::Gesture::Idle,
                );
            }
        }
        if !close {
            self.precise_scale = Some(state);
        }
    }

    #[cfg(all(
        test,
        not(target_arch = "wasm32"),
        feature = "standalone",
        feature = "qa-benchmark"
    ))]
    pub(super) fn test_scale_pick(&mut self, pick: ScalePivotPick) {
        self.precise_scale.as_mut().unwrap().picking = Some(pick);
    }

    #[cfg(all(
        test,
        not(target_arch = "wasm32"),
        feature = "standalone",
        feature = "qa-benchmark"
    ))]
    pub(super) fn test_scale_submit(&mut self, ctx: &Context, values: [&str; 3]) {
        let mut state = self.precise_scale.take().unwrap();
        assert!(state.picking.is_none());
        state.factors = values.map(String::from);
        if let Some(factors) = state.submission(false, true) {
            self.apply_absolute_scale(ctx, &state, factors);
        }
        self.precise_scale = Some(state);
    }

    fn apply_absolute_scale(&mut self, ctx: &Context, state: &PreciseScale, factors: [f64; 3]) {
        if self
            .precise_scale_target()
            .is_some_and(|o| o.id == state.target)
        {
            let command = if let Some((ScalePivotPick::Inference, pivot)) = state.pivot {
                json!({"op":"scale_exact","id":state.target,"factors":factors,"pivot":pivot})
            } else if state.pivot.is_some() {
                json!({"op":"scale_exact","id":state.target,"factors":factors,"anchor":state.anchor})
            } else {
                json!({"op":"scale_exact","id":state.target,"factors":factors})
            };
            self.edit_gesture(ctx, command, super::Gesture::ScaleCommitted);
        }
    }

    pub(super) fn can_flip_selection(&self) -> bool {
        !self.local_selection()
            && self.hidden_selection.is_empty()
            && !self.selected.is_empty()
            && self.selected.iter().all(|id| {
                self.editable_edges.contains(id)
                    || self.objects.iter().any(|obj| {
                        obj.id == *id
                            && obj.editable
                            && matches!(obj.kind.as_str(), "group" | "face")
                    })
            })
    }

    pub(super) fn flip_selection(&mut self, ctx: &Context, axis: ModelAxis, copy: bool) {
        if self.can_flip_selection() {
            self.alternate_mode = false;
            if self.is_native() {
                let Some(center) = self.viewport.flip_center(&self.selected) else {
                    return;
                };
                self.edit_gesture(ctx,json!({"op":"flip","ids":self.selected,"axis":axis.name().to_lowercase(),"center":center,"copy":copy}),super::Gesture::Idle);
                return;
            }
            self.edit_gesture(
                ctx,
                json!({"op":"flip", "ids":self.selected, "axis":axis.name(), "copy":copy}),
                super::Gesture::Idle,
            );
        }
    }
}

fn pivot_row(ui: &mut Ui, label: &str, selected: bool) {
    let (_, area) = ui.allocate_space(Vec2::new(ui.available_width(), 33.0));
    if selected {
        chrome::accent(ui.painter(), area);
    } else {
        ui.painter()
            .hline(area.x_range(), area.bottom(), Stroke::new(1.0_f32, chrome::colors(ui).line));
    }
    ui.painter().text(
        area.left_center() + Vec2::new(10.0, 0.0),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(15.0),
        chrome::colors(ui).ink,
    );
}
