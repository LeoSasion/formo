//! Temporary compass tool, sharing the workbench's existing construction input.
use super::{Tool, Workbench};
use crate::viewport::{ViewportResponse, ViewportTool};
use eframe::egui::{Context, Ui};
use glam::Vec3;
use serde_json::json;

#[derive(Default)]
pub(super) struct North {
    pub(super) active: bool,
    pub(super) center: Option<Vec3>,
    pub(super) degrees: f64,
    pending: Option<f64>,
}

impl North {
    pub(super) fn cancel(&mut self) {
        self.active = false;
        self.center = None;
        self.pending = None;
    }

    pub(super) fn viewport_tool(&self) -> Option<ViewportTool<'static>> {
        self.active.then_some(ViewportTool::North(self.center))
    }
}

impl Workbench {
    pub(super) fn start_north(&mut self) {
        self.set_tool(Tool::GuidePoint);
        self.north.active = true;
    }

    pub(super) fn paint_north(&mut self, ui: &Ui, response: &ViewportResponse) {
        if !self.north.active || self.busy {
            return;
        }
        self.north.pending = None;
        if let Some(point) = response.point
            && let Some(pointer) = ui.input(|input| input.pointer.latest_pos())
        {
            self.north.pending = self.viewport.north_compass(
                ui.painter(),
                self.north.center,
                point.position.into(),
                pointer,
                response.exact_point,
                self.north.degrees,
            );
        }
    }

    pub(super) fn accept_north(&mut self, ctx: &Context, response: &ViewportResponse) {
        if !response.clicked || self.busy {
            return;
        }
        if self.north.center.is_none() {
            self.north.center = response.point.map(|p| p.position.into());
        } else if let Some(angle) = self.north.pending {
            self.commit_north(ctx, angle);
        }
    }

    pub(super) fn apply_north_value(&mut self, ctx: &Context, text: &str) -> bool {
        let input = text.trim();
        let number = input
            .strip_suffix('°')
            .unwrap_or(input)
            .trim()
            .replace(',', ".");
        let Ok(degrees) = number.parse::<f64>() else {
            return false;
        };
        if !degrees.is_finite() {
            return false;
        }
        self.commit_north(ctx, degrees);
        true
    }

    fn commit_north(&mut self, ctx: &Context, degrees: f64) {
        self.north.center = None;
        self.north.pending = None;
        self.value_text.clear();
        self.value_invalid = false;
        self.error = None;
        let delta = (degrees - self.north.degrees).rem_euclid(360.0);
        if delta > 1e-9 && delta < 360.0 - 1e-9 {
            self.edit(ctx, json!({"op":"set_north", "degrees":degrees}));
        }
    }

    pub(super) fn north_hint(&self) -> String {
        let hint = if self.north.center.is_some() {
            self.t(
                "Aim north or enter degrees. Esc resets the center.",
                "指向正北或输入角度。Esc 重置圆心。",
            )
        } else {
            self.t(
                "Pick a center or enter degrees clockwise from +Y.",
                "单击放置圆心，或输入从 +Y 轴顺时针旋转的角度。",
            )
        };
        format!(
            "{} {:.1}°  ·  {hint}",
            self.t("North", "北向"),
            self.north.degrees
        )
    }
}
