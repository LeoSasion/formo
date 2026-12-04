use eframe::egui::{self, Context, Key, RichText, Ui, Vec2};
use glam::Vec3;
use serde_json::json;

use super::{Gesture, TapeMode, Tool, Workbench};
use crate::app::units::ValueTarget;
use crate::{chrome::MUTED, viewport::ConstructionPoint};

type ValueField = (&'static str, String);

impl Workbench {
    pub(in crate::app) fn value_label(&self) -> Option<ValueField> {
        Some(match (&self.tool, &self.gesture) {
            (Tool::Extrude, _) => (self.t("Distance", "距离"), self.units.length(1.0)),
            (Tool::Line, Gesture::Line(_)) | (Tool::Move, Gesture::Move { .. }) => {
                (self.t("Length", "长度"), self.units.length(1.0))
            }
            (Tool::Rectangle, Gesture::Drawing(_)) => (
                self.t("Size", "尺寸"),
                format!("{} × {}", self.units.length(1.0), self.units.length(0.6)),
            ),
            (Tool::Circle | Tool::Polygon, Gesture::Drawing(_)) => {
                (self.t("Radius", "半径"), self.units.length(0.5))
            }
            (Tool::Circle | Tool::Polygon, _) => (self.t("Sides", "边数"), "24s".into()),
            (Tool::Arc, _) => (self.t("Segments", "段数"), "16s".into()),
            (Tool::Rotate, Gesture::Rotate { arm: Some(_), .. }) => {
                (self.t("Angle", "角度"), self.units.angle_hint().to_owned())
            }
            (Tool::Scale, Gesture::Scale(_)) => (self.t("Factor", "比例"), "1.5".into()),
            (Tool::Offset, Gesture::Offset { .. }) => {
                (self.t("Offset", "偏移"), self.units.length(0.1))
            }
            _ => return None,
        })
    }

    pub(in crate::app) fn value_control(&mut self, ui: &mut Ui, label: &str, placeholder: &str) {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let apply = ui.add_enabled(
                !self.busy && !self.value_text.trim().is_empty(),
                egui::Button::new(self.t("Apply", "应用")).min_size(Vec2::new(55.0, 34.0)),
            );
            let response = ui
                .add_enabled_ui(!self.busy, |ui| {
                    ui.add_sized(
                        [130.0, 34.0],
                        egui::TextEdit::singleline(&mut self.value_text)
                            .hint_text(placeholder)
                            .margin(Vec2::new(8.0, 7.0)),
                    )
                })
                .inner;
            if std::mem::take(&mut self.value_focus) {
                response.request_focus();
            }
            ui.label(RichText::new(label).size(16.0).color(MUTED));
            if response.lost_focus()
                && ui.input(|i| i.key_pressed(Key::Escape))
                && matches!(self.tool, Tool::Line | Tool::Move)
            {
                self.value_text.clear();
            }
            let enter = response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            if (apply.clicked() || enter) && !self.busy && !self.value_text.trim().is_empty() {
                let text = std::mem::take(&mut self.value_text);
                self.error = None;
                if !self.apply_value(ui.ctx(), &text) {
                    self.value_text = text;
                    self.error = Some(
                        self.t("Check the value and try again.", "请检查输入数值后重试。")
                            .to_owned(),
                    );
                }
            }
        });
    }

    pub(in crate::app) fn tape_mode_control(&mut self, ui: &mut Ui) {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mode = match self.tape_mode {
                TapeMode::Lines => self.t("Guide lines", "辅助线"),
                TapeMode::Points => self.t("Guide points", "辅助点"),
                TapeMode::Distance => self.t("Measure only", "仅测量"),
            };
            let response = ui
                .add_enabled(
                    !self.busy,
                    egui::Button::new(mode)
                        .min_size(Vec2::new(118.0, 34.0))
                        .frame_when_inactive(false),
                )
                .on_hover_text(self.t(
                    "Switch between guide lines, guide points and measuring (Ctrl).",
                    "切换辅助线、辅助点和仅测量（Ctrl）。",
                ));
            if response.clicked() {
                self.change_tape_mode();
            }
        });
    }

    fn linear_target(&self, start: ConstructionPoint, length: f32) -> ConstructionPoint {
        if let Some(axis) = self.viewport.axis_lock {
            let dir = axis.direction();
            let origin = Vec3::from_array(start.position);
            let negative = self
                .value_point
                .is_some_and(|p| (Vec3::from_array(p.position) - origin).dot(dir) < 0.0);
            return ConstructionPoint {
                position: (origin + dir * if negative { -length } else { length }).to_array(),
                ..start
            };
        }
        at_distance(start, self.value_point, length)
    }
    fn apply_value(&mut self, ctx: &Context, text: &str) -> bool {
        let text = text.trim();
        if matches!(self.tool, Tool::Circle | Tool::Polygon | Tool::Arc) {
            let segments = text.strip_suffix(['s', 'S']).or_else(|| {
                (self.tool == Tool::Arc || matches!(self.gesture, Gesture::Idle)).then_some(text)
            });
            if let Some(segments) = segments {
                let minimum = if self.tool == Tool::Arc { 2 } else { 3 };
                let Some(sides) = segments
                    .trim()
                    .parse::<usize>()
                    .ok()
                    .filter(|n| (minimum..=720).contains(n))
                else {
                    return false;
                };
                match self.tool {
                    Tool::Circle => self.circle_sides = sides,
                    Tool::Polygon => self.polygon_sides = sides,
                    _ => self.arc_segments = sides,
                }
                return true;
            }
        }
        if let (Tool::Scale, Gesture::Scale(grip)) = (&self.tool, &self.gesture) {
            let values: Option<Vec<_>> = text.split([',', '×', 'x', '，']).map(number).collect();
            let Some(values) = values else {
                return false;
            };
            let factor = match values.as_slice() {
                [value] => grip.factors(*value, self.scale_uniform),
                [x, y, z] => [*x, *y, *z],
                _ => return false,
            };
            if factor.iter().any(|v| v.abs() < 1e-4) {
                return false;
            }
            self.apply_scale(ctx, *grip, factor);
            return true;
        }
        match (&self.tool, &self.gesture) {
            (Tool::Rectangle, Gesture::Drawing(_)) => {
                let Some((width, depth)) = measure_pair(text) else {
                    return false;
                };
                self.parse_measurements(
                    ctx,
                    ValueTarget::Tool,
                    "length",
                    text.to_owned(),
                    &[width, depth],
                );
            }
            (Tool::Rotate, Gesture::Rotate { arm: Some(_), .. }) => {
                self.parse_measurements(ctx, ValueTarget::Tool, "angle", text.to_owned(), &[text]);
            }
            (Tool::Extrude, _)
            | (Tool::Line, Gesture::Line(_))
            | (Tool::Circle | Tool::Polygon, Gesture::Drawing(_))
            | (Tool::Move, Gesture::Move { .. })
            | (Tool::Offset, Gesture::Offset { .. }) => {
                self.parse_measurements(ctx, ValueTarget::Tool, "length", text.to_owned(), &[text]);
            }
            _ => return false,
        }
        true
    }

    pub(in crate::app) fn finish_tool_value(
        &mut self,
        ctx: &Context,
        text: &str,
        values: &[f32],
    ) -> bool {
        let Some(value) = values.first().copied().filter(|value| value.is_finite()) else {
            return false;
        };
        match (&self.tool, &self.gesture) {
            (Tool::Extrude, gesture) => {
                let mut height = value;
                if height.abs() < 0.0001 {
                    return false;
                }
                let id = match gesture {
                    Gesture::Extrude { id, .. } => id.clone(),
                    _ => match self.selected.last().filter(|id| {
                        self.objects
                            .iter()
                            .any(|object| &object.id == *id && object.kind == "face")
                    }) {
                        Some(id) => id.clone(),
                        None => return false,
                    },
                };
                if matches!(gesture, Gesture::Extrude { .. })
                    && height > 0.0
                    && self.value_extrusion < 0.0
                    && !text.starts_with('+')
                {
                    height = -height;
                }
                self.push_pull(ctx, id, height);
            }
            (Tool::Line, Gesture::Line(points)) => {
                if value.abs() < 0.0001 {
                    return false;
                }
                let start = *points.last().expect("a line gesture has a start");
                let point = self.linear_target(start, value);
                self.line_click(ctx, point, self.value_eye);
            }
            (Tool::Rectangle, Gesture::Drawing(start)) => {
                let &[w, h] = values else {
                    return false;
                };
                if !h.is_finite() || w <= 0.0 || h <= 0.0 {
                    return false;
                }
                let [u, v] = axes(start.normal);
                let origin = Vec3::from_array(start.position);
                let offset = self.value_point.map_or(Vec3::ZERO, |point| {
                    Vec3::from_array(point.position) - origin
                });
                let sx = if offset.dot(u) < 0.0 { -w } else { w };
                let sy = if offset.dot(v) < 0.0 { -h } else { h };
                let point = ConstructionPoint {
                    position: (origin + u * sx + v * sy).to_array(),
                    ..*start
                };
                self.shape_click(ctx, point);
            }
            (Tool::Circle | Tool::Polygon, Gesture::Drawing(start)) => {
                if value <= 0.0 {
                    return false;
                }
                self.shape_click(ctx, at_distance(*start, self.value_point, value));
            }
            (Tool::Move, Gesture::Move { anchor, .. }) => {
                if value.abs() < 0.0001 {
                    return false;
                }
                self.transform_click(ctx, None, self.linear_target(*anchor, value));
            }
            (
                Tool::Rotate,
                Gesture::Rotate {
                    ids,
                    center,
                    arm: Some(_),
                },
            ) => {
                let angle_deg = value.to_degrees();
                if angle_deg == 0.0 || !angle_deg.is_finite() {
                    return false;
                }
                crate::viewport::TransformPreview::set(
                    &mut self.transform_preview,
                    ids,
                    crate::viewport::TransformPreview::rotation(*center, value),
                    false,
                );
                let command = json!({ "op":"rotate", "ids":ids, "center":center.position,
                                     "axis":center.normal, "angle_deg":angle_deg });
                self.edit_gesture(ctx, command, Gesture::Idle);
            }
            (Tool::Offset, Gesture::Offset { id, .. }) => {
                let mut distance = value;
                if distance.abs() < 0.0001 {
                    return false;
                }
                if distance.is_sign_positive() && self.value_offset < 0.0 && !text.starts_with('+')
                {
                    distance = -distance;
                }
                let command = json!({ "op":"offset", "id":id, "distance":distance });
                self.edit_gesture(ctx, command, Gesture::Idle);
            }
            _ => return false,
        }
        true
    }
}

fn number(text: &str) -> Option<f32> {
    text.trim()
        .parse::<f32>()
        .ok()
        .filter(|value| value.is_finite())
}

fn measure_pair(text: &str) -> Option<(&str, &str)> {
    text.split_once(['x', 'X', '×', ';', '；'])
        .or_else(|| text.split_once([',', '，']))
}

fn axes(normal: [f32; 3]) -> [Vec3; 2] {
    let n = Vec3::from_array(normal).normalize_or(Vec3::Z);
    let x = Vec3::X - n * n.x;
    let u = if x.length_squared() >= 0.01 {
        x.normalize()
    } else {
        (Vec3::Y - n * n.y).normalize()
    };
    [u, n.cross(u)]
}

fn at_distance(
    start: ConstructionPoint,
    toward: Option<ConstructionPoint>,
    length: f32,
) -> ConstructionPoint {
    let origin = Vec3::from_array(start.position);
    let direction = toward.map_or(Vec3::ZERO, |end| Vec3::from_array(end.position) - origin);
    let direction = direction.normalize_or(axes(start.normal)[0]);
    ConstructionPoint {
        position: (origin + direction * length).to_array(),
        ..start
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measure_pairs_prefer_an_explicit_separator_over_decimal_commas() {
        assert_eq!(measure_pair("1,25 × 2,50"), Some(("1,25 ", " 2,50")));
        assert_eq!(measure_pair("2ft;3ft"), Some(("2ft", "3ft")));
        assert_eq!(measure_pair("100,600"), Some(("100", "600")));
    }
}
