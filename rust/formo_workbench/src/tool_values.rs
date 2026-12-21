use eframe::egui::{self, Context, Key, RichText, Ui, Vec2};
use glam::Vec3;
use serde_json::json;

use super::{Gesture, TapeMode, Tool, Workbench};
use crate::app::units::ValueTarget;
use crate::{chrome::MUTED, viewport::ConstructionPoint};

type ValueField = (&'static str, String);

impl Workbench {
    pub(in crate::app) fn value_label(&self) -> Option<ValueField> {
        if self.reference_image.sizing() {
            return Some((self.t("Width", "宽度"), self.units.length(1.0)));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.tracing_path() && self.path_started() {
            return Some((self.t("Length", "长度"), self.units.length(1.0)));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.terrain_viewport_tool().is_some() {
            return self.sculpt_value();
        }
        if self.north.active {
            return Some((self.t("Angle", "角度"), format!("{:.1}°", self.north.degrees)));
        }
        Some(match (&self.tool, &self.gesture) {
            (Tool::Extrude, _) => (self.t("Distance", "距离"), self.units.length(1.0)),
            (Tool::Line, Gesture::Line { .. } | Gesture::Inset { .. }) => (self.t("Length", "长度"), self.units.length(1.0)),
            (Tool::Move, Gesture::MoveLinked { .. }) => (
                self.t("Displacement", "位移"), self.units.length(1.0),
            ),
            (Tool::Move, Gesture::Move { .. } | Gesture::MoveBoundary { .. }) => {
                (self.t("Distance", "距离"), self.units.length(1.0))
            }
            (Tool::Rectangle, Gesture::Drawing(..))
                if self.plane.rectangle == crate::viewport::RectangleLock::Square =>
                    (self.t("Side", "边长"), self.units.length(1.0)),
            (Tool::Rectangle, Gesture::Drawing(..)) => (
                self.t("Size", "尺寸"),
                format!("{} × {}", self.units.length(1.0), self.units.length(0.6)),
            ),
            (Tool::Circle | Tool::Polygon, Gesture::Drawing(..)) => {
                (self.t("Radius", "半径"), self.units.length(0.5))
            }
            (Tool::Circle | Tool::Polygon, _) => (self.t("Sides", "边数"), "24s".into()),
            (Tool::Rotate, Gesture::Rotate { center, arm: Some(arm), .. }) => {
                let angle = self.value_point.map_or_else(
                    || self.units.angle_hint().to_owned(),
                    |p| center.angle_label(*arm, p.position),
                );
                (self.t("Angle", "角度"), angle)
            }
            (Tool::CenterArc | Tool::Pie | Tool::Protractor, Gesture::Sketch { start, second: Some(arm) }) => {
                let angle = self.value_point.map_or_else(
                    || self.units.angle_hint().to_owned(),
                    |p| start.angle_label(*arm, p.display().position),
                );
                (self.t("Angle", "角度"), angle)
            }
            (Tool::TwoPointArc, Gesture::Sketch { second: Some(_), .. }) =>
                (self.t("Bulge", "拱高"), self.units.length(0.5)),
            (Tool::RotatedRectangle, Gesture::Sketch { second: Some(_), .. }) =>
                (self.t("Width", "宽度"), self.units.length(1.0)),
            (Tool::RotatedRectangle, Gesture::Sketch { second: None, .. }) =>
                (self.t("Length", "长度"), self.units.length(1.0)),
            (Tool::Arc | Tool::TwoPointArc | Tool::CenterArc | Tool::Pie, _) =>
                (self.t("Segments", "段数"), format!("{}s", self.arc_segments)),
            (Tool::Scale, Gesture::Scale { .. }) => (self.t("Factor", "比例"), "1.5".into()),
            (Tool::Offset, Gesture::Offset { .. }) => {
                (self.t("Offset", "偏移"), self.units.length(0.1))
            }
            _ => return None,
        })
    }

    pub(in crate::app) fn value_control(&mut self, ui: &mut Ui, label: &str, placeholder: &str) {
        let apply_text = self.t("Apply", "应用");
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            let label =
                ui.add(egui::Label::new(RichText::new(label).size(16.0).color(MUTED)).truncate());
            let response = ui
                .add_enabled_ui(!self.busy, |ui| {
                    ui.add_sized(
                        [130.0, 34.0],
                        egui::TextEdit::singleline(&mut self.value_text)
                            .hint_text(placeholder)
                            .margin(Vec2::new(8.0, 7.0)),
                    )
                })
                .inner
                .labelled_by(label.id);
            if response.changed() && self.value_invalid {
                self.value_invalid = false;
                self.error = None;
            }
            if self.value_invalid {
                ui.painter().rect_stroke(
                    response.rect,
                    2,
                    (1.0_f32, crate::chrome::MARKER),
                    egui::StrokeKind::Inside,
                );
            }
            let apply = ui.add_enabled(
                !self.busy && !self.value_text.trim().is_empty(),
                egui::Button::new(apply_text).min_size(Vec2::new(55.0, 34.0)),
            );
            if std::mem::take(&mut self.value_focus) {
                response.request_focus();
            }
            if response.lost_focus()
                && ui.input(|i| i.key_pressed(Key::Escape))
                && (self.north.active || matches!(self.tool, Tool::Line | Tool::Move))
            {
                self.value_text.clear();
            }
            let enter = response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            if (apply.clicked() || enter) && !self.busy && !self.value_text.trim().is_empty() {
                let text = std::mem::take(&mut self.value_text);
                self.error = None;
                self.value_invalid = false;
                if !self.apply_value(ui.ctx(), &text) {
                    self.value_text = text;
                    self.value_invalid = true;
                    response.request_focus();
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

    fn linear_target(&mut self, start: ConstructionPoint, length: f32) -> Option<ConstructionPoint> {
        let delta = if let Some(axis) = self.viewport.axis_lock {
            let dir = axis.direction();
            let origin = Vec3::from_array(start.position);
            let negative = self
                .value_point
                .is_some_and(|p| (Vec3::from_array(p.display().position) - origin).dot(dir) < 0.0);
            dir * if negative { -length } else { length }
        } else {
            distance_delta(start, self.value_point.map(|p| p.display()), length)
        };
        self.typed_endpoint(start, delta, false)
    }

    fn typed_endpoint(&mut self, start: ConstructionPoint, delta: Vec3, centered: bool) -> Option<ConstructionPoint> {
        if !input_fits(self.is_native(), start, delta, centered) {
            self.error = Some(self.t(
                "Use a nearer origin to keep the entered length within 0.1 mm.",
                "此位置无法保证输入长度的 0.1 毫米精度。请使用较近的局部原点。",
            ).to_owned());
            return None;
        }
        Some(offset_point(start, delta))
    }
    fn apply_value(&mut self, ctx: &Context, text: &str) -> bool {
        if self.reference_image.sizing() {
            if let Some((w, h)) = measure_pair(text) {
                self.parse_measurements(ctx, ValueTarget::Tool, "length", text.to_owned(), &[w,h]);
            } else {
                self.parse_measurements(ctx, ValueTarget::Tool, "length", text.to_owned(), &[text]);
            }
            return true;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.tracing_path() || matches!(self.gesture, Gesture::MoveLinked { .. }) {
            let mut parts = text.split([';', '；']).collect::<Vec<_>>();
            if parts.len() == 1 && text.matches(',').count() == 2 {
                parts = text.split(',').collect();
            }
            if !matches!(parts.len(), 1 | 3) { return false; }
            self.parse_measurements(ctx, ValueTarget::Tool, "length", text.into(), &parts);
            return true;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.sculpt_value().is_some() {
            if let Some((a,b)) = measure_pair(text) {
                self.parse_measurements(ctx, ValueTarget::Tool, "length", text.to_owned(), &[a,b]);
            } else {
                self.parse_measurements(ctx, ValueTarget::Tool, "length", text.to_owned(), &[text]);
            }
            return true;
        }
        if self.north.active {
            return self.apply_north_value(ctx, text);
        }
        let text = text.trim();
        let arc = matches!(self.tool, Tool::Arc | Tool::TwoPointArc | Tool::CenterArc | Tool::Pie);
        if arc || matches!(self.tool, Tool::Circle | Tool::Polygon) {
            let segments = text.strip_suffix(['s', 'S']).or_else(|| {
                (self.tool == Tool::Arc || matches!(self.gesture, Gesture::Idle)).then_some(text)
            });
            if let Some(segments) = segments {
                let minimum = if arc { 2 } else { 3 };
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
        if let (Tool::Scale, Gesture::Scale { grip, .. }) = (&self.tool, &self.gesture) {
            let values: Option<Vec<_>> = text.split([',', '×', 'x', '，']).map(number).collect();
            let Some(values) = values else {
                return false;
            };
            let factor = match values.as_slice() {
                [value] => grip.factors(*value, self.scale_uniform),
                [x, y, z] => [*x, *y, *z],
                _ => return false,
            };
            if !self.is_native() && factor.iter().any(|v| v.abs() < 1e-4) {
                return false;
            }
            self.apply_scale(ctx, *grip, factor);
            return true;
        }
        match (&self.tool, &self.gesture) {
            (Tool::Rectangle, Gesture::Drawing(..)) => {
                let square = self.plane.rectangle == crate::viewport::RectangleLock::Square;
                let Some((width, depth)) = measure_pair(text).or_else(|| square.then_some((text, text))) else {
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
            (Tool::Rotate, Gesture::Rotate { arm: Some(_), .. })
            | (Tool::CenterArc | Tool::Pie | Tool::Protractor, Gesture::Sketch { second: Some(_), .. }) => {
                self.parse_measurements(ctx, ValueTarget::Tool, "angle", text.to_owned(), &[text]);
            }
            (Tool::Extrude, _)
            | (Tool::Line, Gesture::Line { .. } | Gesture::Inset { .. })
            | (Tool::RotatedRectangle, Gesture::Sketch { .. })
            | (Tool::TwoPointArc, Gesture::Sketch { second: Some(_), .. })
            | (Tool::Circle | Tool::Polygon, Gesture::Drawing(..))
            | (Tool::Move, Gesture::Move { .. } | Gesture::MoveBoundary { .. })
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
        values: &[f64],
    ) -> bool {
        let Some(&entered) = values.first() else { return false };
        if values.iter().any(|&v| !(v as f32).is_finite()) {
            return false;
        }
        // Only viewport construction and overlays use single precision.
        let viewport_values = || values.iter().map(|&x| x as f32).collect::<Vec<_>>();
        if self.reference_image.sizing() {
            return self.finish_reference_image(ctx, &viewport_values());
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.tracing_path() { return self.trace_length(&viewport_values()); }
        let value = entered as f32;
        #[cfg(not(target_arch = "wasm32"))]
        if self.sculpt_value().is_some() {
            return self.finish_sculpt_value(ctx, &viewport_values());
        }
        match (&self.tool, &self.gesture) {
            (Tool::Extrude, gesture) => {
                let mut height = entered;
                if height.abs() < 0.0001 {
                    return false;
                }
                let id = match gesture {
                    Gesture::Extrude { id, .. } => id.clone(),
                    _ => match self.selected.last().filter(|id| {
                        self.objects
                            .iter()
                            .any(|object| &object.id == *id && object.can_extrude())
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
            (Tool::Line, Gesture::Line { points, .. } | Gesture::Inset { points, .. }) => {
                if value.abs() < 0.0001 {
                    return false;
                }
                let start = *points.last().expect("a line gesture has a start");
                let Some(point) = self.linear_target(start, value) else { return false; };
                if matches!(self.gesture, Gesture::Inset { .. }) {
                    #[cfg(not(target_arch = "wasm32"))]
                    if let Gesture::Inset { source, .. } = &self.gesture
                        && !self.viewport.visible_stroke_point(&source.id, source.index, point.position)
                    {
                        self.error = Some(self.t(
                            "The endpoint must be visible inside the original face.",
                            "请让输入长度的终点落在原面的可见区域内。",
                        ).into());
                        return false;
                    }
                    self.stroke_point(ctx, point);
                } else {
                    self.line_click(ctx, point, self.value_eye);
                }
            }
            (Tool::Rectangle, Gesture::Drawing(start, _)) => {
                let &[w, h] = values else {
                    return false;
                };
                if !(w > 0. && h > 0. && w.is_finite() && h.is_finite()) {
                    return false;
                }
                #[cfg(not(target_arch = "wasm32"))]
                if self.is_native() {
                    let cursor = self.value_point.map_or(start.position, |p| p.position);
                    self.native_rectangle(ctx, cursor, Some([w, h]));
                    return true;
                }
                let (w, h) = (w as f32, h as f32);
                let start = start.display();
                let [u, v] = crate::viewport::rectangle_axes(start.normal);
                let origin = Vec3::from_array(start.position);
                let offset = self.value_point.map_or(Vec3::ZERO, |point| {
                    Vec3::from_array(point.display().position) - origin
                });
                let sx = if offset.dot(u) < 0.0 { -w } else { w };
                let sy = if offset.dot(v) < 0.0 { -h } else { h };
                let delta = (u * sx + v * sy) * if self.alternate_mode { 0.5 } else { 1.0 };
                let Some(point) = self.typed_endpoint(start, delta, self.alternate_mode) else { return false; };
                self.shape_click(ctx, point);
            }
            (Tool::Circle | Tool::Polygon, Gesture::Drawing(start, _)) => {
                if value <= 0.0 {
                    return false;
                }
                self.shape_click(ctx, at_distance(start.display(), self.value_point.map(|p| p.display()), value));
            }
            (Tool::Move, Gesture::MoveLinked { grip, .. }) => {
                let delta = match values {
                    [x,y,z] => [*x,*y,*z],
                    [distance] => {
                        let axis = if let Some(axis) = self.viewport.axis_lock {
                            axis.direction().as_dvec3()
                        } else {
                            let Some(p) = self.value_point else { return false };
                            (glam::DVec3::from(p.position) - glam::DVec3::from(grip.anchor.position)).normalize_or_zero()
                        };
                        (axis * *distance).to_array()
                    }
                    _ => return false,
                };
                if glam::DVec3::from(delta).length() <= 0.0001 { return false; }
                self.move_linked(ctx, delta);
            }
            (Tool::Move, Gesture::MoveBoundary { .. }) => {
                if entered.abs() < 0.0001 {
                    return false;
                }
                self.move_boundary(ctx, entered);
            }
            (Tool::Move, Gesture::Move { anchor, .. }) => {
                if value.abs() < 0.0001 {
                    return false;
                }
                let Some(point) = self.linear_target(*anchor, value) else { return false; };
                self.transform_click(ctx, None, point.into(), None);
            }
            (
                Tool::Rotate,
                Gesture::Rotate {
                    ids,
                    center,
                    arm: Some(_),
                },
            ) => {
                let angle_deg = entered.to_degrees();
                if angle_deg == 0.0 || !angle_deg.is_finite() {
                    return false;
                }
                crate::viewport::TransformPreview::set(
                    &mut self.transform_preview,
                    ids,
                    crate::viewport::TransformPreview::rotation(*center, angle_deg),
                    self.alternate_mode,
                );
                let command = json!({ "op":"rotate", "ids":ids, "center":center.position,
                                     "axis":center.normal, "angle_deg":angle_deg, "copy":self.alternate_mode });
                self.edit_gesture(ctx, command, Gesture::Idle);
            }
            (Tool::Offset, Gesture::Offset { id, .. }) => {
                let mut distance = entered;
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
            (Tool::CenterArc | Tool::Pie | Tool::Protractor, Gesture::Sketch { start, second: Some(base) }) => {
                if value.abs() < 0.00001 || value.abs() > std::f32::consts::PI {
                    return false;
                }
                let origin = Vec3::from_array(start.position);
                let radial = Vec3::from_array(*base) - origin;
                let point = origin + glam::Quat::from_axis_angle(Vec3::from_array(start.normal), value) * radial;
                self.sketch_click(ctx, ConstructionPoint { position: point.to_array(), ..*start });
            }
            (Tool::RotatedRectangle, Gesture::Sketch { start, second: None }) => {
                if value.abs() < 0.0001 {
                    return false;
                }
                self.sketch_click(ctx, at_distance(*start, self.value_point.map(|p| p.display()), value));
            }
            (Tool::RotatedRectangle | Tool::TwoPointArc, Gesture::Sketch { start, second: Some(base) }) => {
                if value.abs() < 0.0001 {
                    return false;
                }
                let origin = Vec3::from_array(start.position);
                let base = Vec3::from_array(*base);
                let axis = (base - origin).normalize_or_zero();
                let midpoint = origin.midpoint(base);
                let normal = Vec3::from_array(start.normal);
                let default = normal.cross(axis).normalize_or_zero();
                let mut direction = self.value_point.map_or(default, |contact| {
                    let offset = Vec3::from_array(contact.display().position) - midpoint;
                    if self.tool == Tool::TwoPointArc {
                        if offset.dot(default) < 0.0 { -default } else { default }
                    } else {
                        (offset - axis * offset.dot(axis)).normalize_or(default)
                    }
                });
                if text.starts_with('+') {
                    direction = default;
                }
                if direction.length_squared() < 0.5 {
                    return false;
                }
                self.sketch_click(ctx, ConstructionPoint {
                    position: (midpoint + direction * value).to_array(),
                    ..*start
                });
            }
            _ => return false,
        }
        true
    }
}

fn number(text: &str) -> Option<f64> {
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}

fn measure_pair(text: &str) -> Option<(&str, &str)> {
    text.split_once(['x', 'X', '×', ';', '；'])
        .or_else(|| text.split_once([',', '，']))
}

// Check the requested displacement before adding it to large f32 world
// coordinates. A centered rectangle must preserve both opposite corners.
#[cfg(not(target_arch = "wasm32"))]
fn input_fits(native: bool, start: ConstructionPoint, delta: Vec3, centered: bool) -> bool {
    use formo_core::model::display::placement_fits;
    !native || start.position.into_iter().zip(delta.to_array()).all(|(base, offset)| {
        placement_fits(base.into(), offset.into())
            && (!centered || placement_fits(base.into(), -f64::from(offset)))
    })
}

#[cfg(target_arch = "wasm32")]
fn input_fits(_: bool, _: ConstructionPoint, _: Vec3, _: bool) -> bool { true }

fn offset_point(start: ConstructionPoint, delta: Vec3) -> ConstructionPoint {
    ConstructionPoint {
        position: (Vec3::from_array(start.position) + delta).to_array(),
        ..start
    }
}

fn distance_delta(
    start: ConstructionPoint,
    toward: Option<ConstructionPoint>,
    length: f32,
) -> Vec3 {
    let origin = Vec3::from_array(start.position);
    let direction = toward.map_or(Vec3::ZERO, |end| Vec3::from_array(end.position) - origin);
    direction.normalize_or(crate::viewport::rectangle_axes(start.normal)[0]) * length
}

fn at_distance(
    start: ConstructionPoint,
    toward: Option<ConstructionPoint>,
    length: f32,
) -> ConstructionPoint {
    offset_point(start, distance_delta(start, toward, length))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn typed_offsets_are_checked_before_adding_the_model_origin() {
        let start = ConstructionPoint {position: [8192., 0., 0.], normal: [0., 0., 1.]};
        assert!(!input_fits(true, start, Vec3::new(0.2, 3., 0.), false));
        assert!(!input_fits(true, start, Vec3::new(0.1, 1.5, 0.), true));
        assert!(!input_fits(true, start, distance_delta(start, None, 0.2), false));
        assert!(input_fits(true, start, Vec3::new(0.25, 3., 0.), false));
        assert!(input_fits(true, start, Vec3::new(0.125, 1.5, 0.), true));
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn centered_input_uses_the_validated_half_extents_on_both_sides() {
        let center = ConstructionPoint { position: [1024., 0., 0.], normal: [0., 0., 1.] };
        let half = Vec3::new(-2.00017, 3., 0.) * 0.5;
        assert!(input_fits(true, center, half, true));
        let end = offset_point(center, half);
        let opposite = offset_point(center, -half);
        let error = |corner: ConstructionPoint| {
            (f64::from(corner.position[0]) - f64::from(end.position[0]) - 2.00017).abs()
        };
        assert!(error(center.rectangle_start(end.position, true)) > 0.0001);
        assert!(error(opposite) < 0.0001);
    }

    #[test]
    fn measure_pairs_prefer_an_explicit_separator_over_decimal_commas() {
        assert_eq!(measure_pair("1,25 × 2,50"), Some(("1,25 ", " 2,50")));
        assert_eq!(measure_pair("2ft;3ft"), Some(("2ft", "3ft")));
        assert_eq!(measure_pair("100,600"), Some(("100", "600")));
    }
}
