//! Local XY path drawing. Keep uncommitted nodes and node drags out of the model.
use super::*;
use crate::app::Tool;
use crate::viewport::{CubeFace, HomeCamera, View, ViewportResponse};
use glam::Vec3;

#[derive(Default)]
pub(super) struct Trace {
    active: bool,
    nodes: Vec<Vec3>,
    hover: Option<Vec3>,
    grab: Option<(usize, usize)>,
    plan: Option<HomeCamera>,
    checked_plan: bool,
}

impl Trace {
    pub(super) fn cancel_grab(&mut self) {
        self.grab = None;
    }

    pub(super) fn moving(&self, index: usize) -> bool {
        self.grab.is_some_and(|(path, _)| path == index)
    }

    fn append(&mut self, p: Vec3) -> bool {
        if !p.is_finite()
            || p.abs().max_element() > 1e8
            || self.nodes.len() >= 1000
            || self
                .nodes
                .last()
                .is_some_and(|last| last.distance(p) < 1e-6)
        {
            return false;
        }
        self.nodes.push(p);
        self.hover = Some(p);
        true
    }

    fn extend(&mut self, values: &[f32]) -> bool {
        let Some(&a) = self.nodes.last() else {
            return false;
        };
        let delta = match values {
            [length] if *length > 0.0 => {
                let Some(dir) = self.hover.and_then(|p| (p - a).try_normalize()) else {
                    return false;
                };
                dir * *length
            }
            [x, y, _] => Vec3::new(*x, *y, 0.0),
            _ => return false,
        };
        self.append(a + delta)
    }
}

impl Workbench {
    pub(in crate::app) fn tracing_path(&self) -> bool {
        self.site.trace.active
    }
    pub(in crate::app) fn path_started(&self) -> bool {
        !self.site.trace.nodes.is_empty()
    }
    pub(in crate::app) fn interrupt_trace(&mut self) {
        self.site.trace.cancel_grab();
        self.site.trace.hover = None;
    }

    pub(in crate::app) fn trace_readout(&self) -> String {
        let trace = &self.site.trace;
        trace.nodes.last().zip(trace.hover)
            .map(|(start, end)| self.units.length(start.distance(end)))
            .unwrap_or_default()
    }

    pub(in crate::app) fn trace_length(&mut self, values: &[f32]) -> bool {
        self.site.trace.extend(values)
    }

    pub(in crate::app) fn start_tracing(&mut self) {
        self.set_tool(Tool::GuidePoint);
        self.site.show = true;
        self.site.trace.active = true;
        if self.site.overlays.is_none() {
            self.site.overlay_revision = None;
        }
    }

    pub(in crate::app) fn stop_tracing(&mut self) {
        if let Some(pose) = std::mem::take(&mut self.site.trace).plan {
            self.viewport.restore_path_view(pose);
        }
    }

    pub(in crate::app) fn trace_hint(&self) -> &'static str {
        if self.site.trace.grab.is_some() {
            self.t(
                "Drop the node or press Esc to cancel.",
                "放置节点，Esc 取消移动。",
            )
        } else if self.path_started() {
            self.t(
                "Click or enter a length. Enter ends the path. Click the start to close.",
                "单击或输入长度，回车结束，单击起点闭合。",
            )
        } else {
            self.t(
                "Click to trace a path. Drag a node to reposition it.",
                "单击开始绘制路径，拖动已有节点调整位置。",
            )
        }
    }

    pub(super) fn trace_controls(&mut self, ui: &mut Ui) {
        if self.tracing_path() {
            if ui
                .add_enabled(
                    self.site.trace.nodes.len() >= 2,
                    egui::Button::new(self.t("Finish path", "完成路径")),
                )
                .clicked()
            {
                self.finish_trace(ui.ctx(), false);
            }
            if ui.button(self.t("Exit tracing", "退出绘制")).clicked() {
                self.set_tool(Tool::Select);
            }
        } else if ui
            .button(self.t("Trace in view", "在视口绘制路径"))
            .clicked()
        {
            self.start_tracing();
        }
    }

    pub(in crate::app) fn trace_keyboard(&mut self, ctx: &Context) -> bool {
        let key = |k| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
        if key(egui::Key::Escape) {
            self.viewport.cancel_model_press();
            if self.site.trace.grab.take().is_none() && !self.path_started() {
                self.set_tool(Tool::Select);
            } else {
                self.site.trace.nodes.clear();
                self.value_text.clear();
                self.error = None;
            }
            true
        } else if self.value_text.is_empty() && key(egui::Key::Enter) {
            self.finish_trace(ctx, false);
            true
        } else {
            false
        }
    }

    fn finish_trace(&mut self, ctx: &Context, closed: bool) {
        let nodes = &mut self.site.trace.nodes;
        if nodes.len() < if closed { 3 } else { 2 } {
            return;
        }
        let points = nodes
            .iter()
            .map(|p| json!({"mode":"local", "values":p.to_array()}))
            .collect::<Vec<_>>();
        nodes.clear();
        self.value_text.clear();
        self.edit(
            ctx,
            json!({"op":"site_path", "points":points, "closed":closed}),
        );
    }

    pub(in crate::app) fn trace_pointer(&mut self, ui: &Ui, response: &ViewportResponse) {
        let Some(overlays) = self
            .site
            .overlays
            .as_ref()
            .filter(|_| self.site.overlay_revision.as_deref() == self.modeling.revision())
        else {
            return;
        };
        let trace = &mut self.site.trace;
        if !trace.checked_plan {
            trace.checked_plan = true;
            if !overlays.elevations.is_empty() && !self.viewport.locked {
                trace.plan = Some(self.viewport.camera_pose());
                self.viewport.set_projection(false);
                self.viewport.set_view(View::Standard(CubeFace::Top));
                ui.ctx().request_repaint();
                return;
            }
        }
        let Some(view) = response.context.as_ref() else {
            return;
        };
        let Some(pointer) = &response.path_pointer else {
            if ui.input(|i| i.pointer.primary_released()) {
                trace.cancel_grab();
            }
            return;
        };
        let pixel = pointer.pixel;
        let pick = |pixel: Pos2| {
            let mut nearest = None;
            let mut radius = 9.0;
            for (i, path) in overlays.paths.iter().enumerate() {
                for (j, p) in path.points.iter().enumerate() {
                    if let Some(at) = self.viewport.path_pixel((*p).into()) {
                        let d = pixel.distance(at);
                        if d < radius {
                            nearest = Some((i, j));
                            radius = d;
                        }
                    }
                }
            }
            nearest
        };
        let p = ui.painter();
        let colors = chrome::colors(ui);
        if trace.nodes.is_empty() && trace.grab.is_none() {
            let source = pointer.drag_from.unwrap_or(pixel);
            if let Some((i, j)) = pick(source) {
                if let Some(at) = self.viewport.path_pixel(overlays.paths[i].points[j].into()) {
                    p.circle_stroke(at, 6.5, Stroke::new(2.0_f32, colors.marker));
                }
                if response.clicked || pointer.drag_from.is_some() {
                    trace.grab = Some((i, j));
                    trace.hover = Some(overlays.paths[i].points[j].into());
                    if pointer.drag_from.is_none() {
                        return;
                    }
                }
            }
        }
        if let Some((path, node)) = trace.grab {
            // The kernel moves XY only. Project onto the node's original
            // elevation so the preview and the committed point stay together.
            let z = overlays.paths[path].points[node][2];
            let Some(point) = self.viewport.path_point(pixel, z) else {
                if pointer.dropped || response.clicked {
                    trace.cancel_grab();
                }
                return;
            };
            trace.hover = Some(point);
            if response.clicked || pointer.dropped {
                trace.grab = None;
                self.edit(ui.ctx(), json!({"op":"site_path_move", "id":self.site.snapshot.path_ids.get(path), "path":path, "node":node, "xy":[point.x,point.y]}));
            }
            return;
        }
        let Some(mut point) = self.viewport.path_point(pixel, 0.) else {
            return;
        };
        let close = trace.nodes.len() >= 3
            && self
                .viewport
                .path_pixel(trace.nodes[0])
                .is_some_and(|at| at.distance(pixel) <= 10.0);
        if close {
            point = trace.nodes[0];
        }
        trace.hover = Some(point);
        let finish = response.clicked && view.double_clicked_by(egui::PointerButton::Primary)
            && trace.nodes.len() >= 2
            && trace
                .nodes
                .last()
                .and_then(|&p| self.viewport.path_pixel(p))
                .is_some_and(|at| at.distance(pixel) < 9.0);
        if response.clicked || finish {
            if close || finish {
                self.finish_trace(ui.ctx(), close);
            } else if !trace.append(point) && trace.nodes.len() >= 1000 {
                self.error = Some(
                    self.t(
                        "Finish this path before adding more points.",
                        "请先完成当前路径，再添加更多点。",
                    )
                    .into(),
                );
            }
            return;
        }
        let mut label = Vec::new();
        let mut anchor = pixel;
        let elevation = |p| self.viewport.path_elevation(p, &overlays.elevations);
        let z = elevation(point);
        if let Some(&a) = trace.nodes.last() {
            let run = a.distance(point);
            label.push(self.units.length(run));
            if let Some(z) = z {
                label.push(self.units.length(z));
                if run > 1e-6
                    && let Some(z0) = elevation(a)
                {
                    label.push(format!(
                        "{} ({:+.1}%)",
                        self.units.length(z - z0),
                        (z - z0) * 100.0 / run
                    ));
                }
            }
            if let Some(at) = self.viewport.path_pixel(point) {
                if let Some(last) = self.viewport.path_pixel(a) {
                    p.line_segment([last, at], Stroke::new(1.75_f32, colors.marker));
                    anchor = last.lerp(at, 0.5);
                }
                if close {
                    p.circle_stroke(at, 7.0, Stroke::new(2.0_f32, colors.marker));
                    label.push(self.t("Close", "闭合").to_owned());
                }
            }
        } else if let Some(z) = z {
            label.push(self.units.length(z));
        }
        if !label.is_empty() {
            let galley =
                p.layout_no_wrap(label.join("  ·  "), FontId::proportional(14.0), colors.ink);
            let size = galley.size() + Vec2::new(12.0, 6.0);
            let available = p.clip_rect().shrink2(size * 0.5 + Vec2::splat(4.0));
            if available.is_positive() {
                let mut at = available.clamp(anchor - Vec2::new(0.0, 40.0));
                if at.distance(pixel) < 32.0 {
                    at = available.clamp(pixel + Vec2::new(0.0, 40.0));
                }
                let area = Rect::from_center_size(at, size);
                p.rect_filled(area, 2, colors.panel);
                p.galley(area.min + Vec2::new(6.0, 3.0), galley, colors.ink);
            }
        }
    }

    pub(super) fn draw_trace(&self, ui: &Ui, overlays: &Overlays) {
        let trace = &self.site.trace;
        let mut points = trace.nodes.iter().map(|p| p.to_array()).collect::<Vec<_>>();
        let mut closed = false;
        if let Some((i, j)) = trace.grab
            && let Some(path) = overlays.paths.get(i)
        {
            points = path.points.clone();
            closed = path.closed;
            if let Some(target) = points.get_mut(j)
                && let Some(hover) = trace.hover
            {
                *target = hover.to_array();
            }
        }
        if !points.is_empty() {
            self.viewport.draw_site_marks(
                ui.painter(),
                [(points.as_slice(), closed, "", None)],
                None,
                Some(chrome::colors(ui).marker),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typed_trace_lengths_are_in_plan_and_do_not_duplicate_nodes() {
        let mut trace = Trace::default();
        assert!(trace.append(Vec3::ZERO));
        assert!(!trace.extend(&[1.0]));
        trace.hover = Some(Vec3::Y);
        assert!(trace.extend(&[2.0]));
        assert!(trace.extend(&[3.0, 1.0, 20.0]));
        assert_eq!(trace.nodes.last().copied(), Some(Vec3::new(3.0, 3.0, 0.0)));
    }
}
