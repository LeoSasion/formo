use super::{Tool, Workbench, inspector::field_row};
use crate::api::Object;
use crate::chrome::{self, INK, LINE, MARKER, MUTED, PANEL};
use crate::viewport::{ModelAxis, ScalePivotPick, ViewportResponse, ViewportTool};
use eframe::egui::{self, Align, Context, FontId, RichText, Stroke, Ui, Vec2};
use serde_json::json;

pub(super) struct PreciseScale {
    target: String,
    current: [f32; 3],
    factors: [String; 3],
    linked: bool,
    picking: Option<ScalePivotPick>,
    pivot: Option<(ScalePivotPick, [f32; 3])>,
    invalid: bool,
    pub(super) field_focused: bool,
}

impl PreciseScale {
    fn new(object: &Object) -> Self {
        let current = object.scale.unwrap_or([1.0; 3]);
        Self {
            target: object.id.clone(),
            current,
            factors: current.map(format_factor),
            linked: false,
            picking: None,
            pivot: None,
            invalid: false,
            field_focused: false,
        }
    }

    fn refresh(&mut self, current: [f32; 3]) {
        if current != self.current {
            self.current = current;
            self.factors = current.map(format_factor);
            self.invalid = false;
        }
    }

    fn typed(&self) -> Option<[f32; 3]> {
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
}

fn parse_factor(text: &str) -> Option<f32> {
    let value: f32 = text.trim().replace(',', ".").parse().ok()?;
    valid_factor(value).then_some(value)
}

fn valid_factor(value: f32) -> bool {
    value > 1e-9 && value <= 1e7
}

fn format_factor(value: f32) -> String {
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
            pivot: state.pivot.map(|(_, point)| point),
        })
    }

    pub(super) fn precise_scale_viewport(&mut self, response: &ViewportResponse) -> bool {
        let Some(state) = self.precise_scale.as_mut() else {
            return false;
        };
        if let (Some(pick), Some(point)) = (state.picking, response.scale_pivot)
            && response.clicked
        {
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
                    .fill(PANEL)
                    .inner_margin(egui::Margin::symmetric(16, 10)),
            )
            .show_inside(ui, |ui| {
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    let button = if let Some(icon) = self.icons.image("window_close", 16.0) {
                        egui::Button::image_and_text(icon, t("Close", "关闭"))
                    } else {
                        egui::Button::new(t("Close", "关闭"))
                    };
                    close = ui.add(button.min_size(Vec2::new(82.0, 36.0))).clicked();
                });
            });
        egui::ScrollArea::vertical()
            .id_salt("precise_scale_fields")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin::same(20))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 7.0;
                        ui.label(
                            RichText::new(t("Precise scale", "精确缩放"))
                                .size(22.0)
                                .color(INK),
                        );
                        ui.label(RichText::new(name).color(MUTED));
                        ui.add_space(5.0);
                        ui.label(RichText::new(t("Axis factors", "各轴倍率")).size(17.0));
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
                                    submit |= response.lost_focus();
                                    if axis == 0 && state.linked && response.changed() {
                                        state.factors[1] = state.factors[0].clone();
                                        state.factors[2] = state.factors[0].clone();
                                    }
                                    ui.label("×");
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
                                .color(MARKER),
                            );
                        }
                        ui.add_space(9.0);
                        ui.separator();
                        ui.label(RichText::new(t("Scale pivot", "变换基点")).size(17.0));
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
                                    egui::Button::new(t(en, zh)).min_size(Vec2::new(0.0, 35.0)),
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
                            state.picking = None;
                        }
                        ui.add_space(9.0);
                        ui.separator();
                        ui.label(RichText::new(t("Scale", "缩放")).size(17.0));
                        if ui
                            .add_enabled(
                                !self.busy && state.picking.is_none(),
                                egui::Button::new(t("Reset scale", "重置缩放")),
                            )
                            .clicked()
                        {
                            reset = true;
                        }
                    });
            });
        if !self.busy && (submit || reset) {
            let target = if reset { Some([1.0; 3]) } else { state.typed() };
            state.invalid = target.is_none();
            if let Some(factors) = target {
                state.factors = factors.map(format_factor);
                if factors
                    .iter()
                    .zip(state.current)
                    .any(|(target, current)| (*target / current - 1.0).abs() >= 1e-6)
                {
                    self.edit_gesture(
                        ui.ctx(),
                        json!({"op":"scale_exact", "id":state.target, "factor":factors,
                               "pivot":state.pivot.map(|(_, point)| point)}),
                        super::Gesture::Idle,
                    );
                }
            }
        }
        if !close {
            self.precise_scale = Some(state);
        }
    }

    pub(super) fn can_flip_selection(&self) -> bool {
        !self.selected.is_empty()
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
            .hline(area.x_range(), area.bottom(), Stroke::new(1.0_f32, LINE));
    }
    ui.painter().text(
        area.left_center() + Vec2::new(10.0, 0.0),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(15.0),
        INK,
    );
}
