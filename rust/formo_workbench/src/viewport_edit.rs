use super::{Bounds, CursorProjection, Frame, Geometry, Mat3, ModelAxis, Ray, ScaleGrip, Vec3, clip_segment};
use crate::chrome::{MARKER, context_colors};
use eframe::egui::{self, Color32, Rect, Stroke, StrokeKind, Vec2};
use std::collections::{BTreeMap, HashSet};

pub(super) fn bounds_of(points: impl Iterator<Item = Vec3>) -> Option<Bounds> {
    let (min, max) = points.fold(
        (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
        |(min, max), p| (min.min(p), max.max(p)),
    );
    (min.is_finite() && max.is_finite()).then_some(Bounds { min, max })
}

pub(super) fn screen_bounds(frame: Frame, viewport: Rect, bounds: Bounds) -> Option<Rect> {
    let mut projected = bounds
        .corners()
        .into_iter()
        .filter_map(|p| frame.screen(viewport, p));
    let first = projected.next()?;
    Some(projected.fold(Rect::from_min_max(first, first), |area, p| {
        area.union(Rect::from_min_max(p, p))
    }))
}

// The dashed outline matches the hit region for click-outside-to-exit.
// Clip before dashing so a close zoom can't generate offscreen segments.
pub(super) fn draw_scope(painter: &egui::Painter, viewport: Rect, area: Rect) {
    let corners = [
        area.left_top(),
        area.right_top(),
        area.right_bottom(),
        area.left_bottom(),
        area.left_top(),
    ];
    let colors = context_colors(painter.ctx());
    let stroke = Stroke::new(1.0_f32, colors.muted.gamma_multiply(0.8));
    let dark = super::dark_workspace(painter.ctx());
    for pair in corners.windows(2) {
        if let Some(segment) = clip_segment(viewport, pair[0], pair[1]) {
            if dark {
                let backing = Stroke::new(2.75_f32, Color32::from_black_alpha(184));
                painter.extend(egui::Shape::dashed_line(&segment, backing, 4.0, 4.0));
            }
            painter.extend(egui::Shape::dashed_line(&segment, stroke, 4.0, 4.0));
        }
    }
}

pub(super) fn draw_box(painter: &egui::Painter, area: Rect, crossing: bool, marker: Color32) {
    let fill = if marker == MARKER {
        Color32::from_rgba_unmultiplied(213, 95, 40, 22)
    } else {
        Color32::from_rgba_unmultiplied(marker.r(), marker.g(), marker.b(), 22)
    };
    painter.rect_filled(area, 0, fill);
    let stroke = Stroke::new(1.0_f32, marker);
    if crossing {
        painter.extend(egui::Shape::dashed_line(
            &[
                area.left_top(),
                area.right_top(),
                area.right_bottom(),
                area.left_bottom(),
                area.left_top(),
            ],
            stroke,
            4.0,
            3.0,
        ));
    } else {
        painter.rect_stroke(area, 0, stroke, StrokeKind::Inside);
    }
}

impl Geometry {
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn box_references(
        &self, frame: Frame, viewport: Rect, area: Rect, crossing: bool,
    ) -> Vec<formo_core::model::textures::Reference> {
        self.reference_images.iter().filter_map(|image| {
            let row = image.source.as_ref().filter(|row| !row.locked)?;
            let points = image.corners.map(Vec3::from_array);
            let projected = points.map(|p| frame.screen(viewport, p));
            let hit = if crossing {
                // A small crossing window can be completely inside the raster.
                let [a, b, c, d] = points;
                let ray = frame.ray(viewport, area.center());
                ray.triangle([a, b, c]).or_else(|| ray.triangle([a, c, d])).is_some()
                    || (0..4).any(|i| matches!((projected[i], projected[(i+1)%4]),
                        (Some(a), Some(b)) if clip_segment(area, a, b).is_some()))
            } else {
                projected.iter().all(|p| p.is_some_and(|p| area.contains(p)))
            };
            hit.then(|| row.clone())
        }).collect()
    }

    pub(super) fn box_select(
        &self,
        frame: Frame,
        viewport: Rect,
        area: Rect,
        crossing: bool,
    ) -> Vec<String> {
        let mut hits = BTreeMap::<&str, (bool, bool)>::new();
        let mut visit = |id, points: &[[f32; 3]], segment: bool| {
            let status = hits.entry(id).or_insert((true, false));
            let mut projected = points
                .iter()
                .map(|p| frame.screen(viewport, Vec3::from_array(*p)));
            if segment {
                let endpoints = [projected.next().flatten(), projected.next().flatten()];
                status.0 &= endpoints
                    .iter()
                    .all(|p| p.is_some_and(|p| area.contains(p)));
                status.1 |=
                    matches!(endpoints, [Some(a), Some(b)] if clip_segment(area,a,b).is_some());
            } else {
                for point in projected {
                    let inside = point.is_some_and(|p| area.contains(p));
                    status.0 &= inside;
                    status.1 |= inside;
                }
            }
        };
        for triangle in &self.triangles {
            if let Some(id) = triangle.object.as_deref() {
                // Clipping can create triangle corners in the middle of a
                // face. Crossing editable geometry requires an original
                // visible edge, just as in box_parts.
                #[cfg(not(target_arch = "wasm32"))]
                if crossing && self.editable_sources.contains_key(id) {
                    continue;
                }
                visit(id, &triangle.points, false);
            }
        }
        for edge in self.line_segments.iter().filter(|edge| !edge.soft) {
            if let Some(id) = edge.id.as_deref() {
                visit(id, &edge.points, true);
            }
            if let Some(id) = edge.object.as_deref() {
                visit(id, &edge.points, true);
            }
        }
        for image in &self.reference_images {
            if let Some(id) = image.owner.as_deref() {
                let Some(quad) = image.displayed(frame, image.corners) else { continue };
                for i in 0..4 {
                    visit(id, &[quad[i], quad[(i + 1) % 4]], true);
                }
            }
        }
        for (id, loops) in &self.face_outlines {
            // Native drawing already supplied the clipped segments. Its
            // full loops are for modeling and may extend beyond the cut.
            #[cfg(not(target_arch = "wasm32"))]
            if !self.pick_sources.is_empty() {
                continue;
            }
            if let Some(outline) = loops.first() {
                for (a, b) in outline.iter().zip(outline.iter().cycle().skip(1)) {
                    visit(id.as_str(), &[a.to_array(), b.to_array()], true);
                }
            }
        }
        hits.into_iter()
            .filter(|(_, (inside, touches))| if crossing { *touches } else { *inside })
            .map(|(id, _)| id.to_owned())
            .collect()
    }

    pub(super) fn native_scale(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        return !self.pick_sources.is_empty();
        #[cfg(target_arch = "wasm32")]
        false
    }

    pub(super) fn scale_handles(&self, cage: Bounds, axes: Mat3, frame: Frame) -> Vec<ScaleGrip> {
        let mut handles = grips(cage, axes);
        if self.native_scale() && !frame.perspective {
            // In a principal view the near and far grips overlap another control.
            let visible = [axes.x_axis, axes.y_axis, axes.z_axis]
                .map(|axis| axis.cross(frame.eye).length_squared() > 1e-10);
            handles.retain(|g| (0..3).all(|i| visible[i] || g.direction[i] == 0));
        }
        handles
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn native_scale_box(&self, id: &str) -> Option<(&formo_api::Placement, [[f64; 3]; 2])> {
        if let Some(b) = self.scale_boxes.get(id).filter(|b| b.scale_grips) {
            return Some((&b.frame, b.limits));
        }
        Some(
            self.pick_sources
                .get(*self.editable_sources.get(id)?)?
                .local_box(),
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn picture_bounds(row: &formo_core::model::textures::Reference) -> (Bounds, Mat3) {
        let [o, u, v] = [row.origin, row.u, row.v].map(glam::DVec3::from);
        let x = u.normalize();
        let z = u.cross(v).normalize();
        let basis = glam::DMat3::from_cols(x, z.cross(x), z);
        let start = basis.transpose() * o;
        let end = start + glam::DVec3::new(u.length(), v.length(), 0.);
        (Bounds { min: start.as_vec3(), max: end.as_vec3() }, basis.as_mat3())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn picture_box_scale_at(
        bounds: formo_core::model::textures::ReferenceBox, grip: ScaleGrip, cursor: CursorProjection,
        about_center: bool, uniform: bool,
    ) -> Option<[f32; 3]> {
        let fixed = glam::DVec3::from(bounds.pivot(grip.fractions(about_center)));
        let arm = glam::DVec3::from(bounds.spans()) * glam::DVec3::from(grip.direction.map(f64::from))
            * if about_center { 0.5 } else { 1. };
        relative_scale(grip, cursor, fixed, arm, about_center, uniform)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn picture_scale_at(
        row: &formo_core::model::textures::Reference, grip: ScaleGrip, cursor: CursorProjection,
        about_center: bool, uniform: bool,
    ) -> Option<[f32; 3]> {
        let [o, u, v] = [row.origin, row.u, row.v].map(glam::DVec3::from);
        let [x, y, _] = grip.fractions(about_center);
        let fixed = o + u * x + v * y;
        let [a,b,_] = grip.direction.map(f64::from);
        let arm = (u * a + v * b) * if about_center { 0.5 } else { 1. };
        relative_scale(grip, cursor, fixed, arm, about_center, uniform)
    }

    pub(super) fn scale_bounds(&self, selection: &[String]) -> Option<(Bounds, Mat3)> {
        #[cfg(not(target_arch = "wasm32"))]
        if self.native_scale() {
            let [id] = selection else { return None };
            let (pose, limits) = self.native_scale_box(id)?;
            let axes = pose.frame.transposed();
            let offset = axes.apply(pose.origin);
            let [min, max] = limits.map(|p| Vec3::from_array(
                std::array::from_fn(|i| (offset[i] + p[i]) as f32)
            ));
            let columns = axes.0.map(|col| col.map(|v| v as f32));
            return Some((Bounds { min, max }, Mat3::from_cols_array_2d(&columns)));
        }
        if selection.is_empty() {
            return None;
        }
        let axes = if selection.len() == 1 {
            self.frames.get(&selection[0]).copied()
        } else {
            None
        }
        .or_else(|| self.display_frame().map(|[_, x, y, z]| [x, y, z]))
        .map_or(Mat3::IDENTITY, |axes| {
            let [x, y, z] = axes.map(Vec3::from_array);
            Mat3::from_cols(x, y, z)
        });
        self.selection_bounds(selection, axes).map(|bounds| (bounds, axes))
    }

    pub(super) fn scale_at(
        &self, selection: &[String], grip: ScaleGrip, cursor: CursorProjection,
        about_center: bool, uniform: bool,
    ) -> Option<[f32; 3]> {
        #[cfg(not(target_arch = "wasm32"))]
        if self.native_scale() {
            let [id] = selection else { return None };
            let (pose, [lo, hi]) = self.native_scale_box(id)?;
            let anchor = grip.fractions(about_center);
            let extent: [f64; 3] = std::array::from_fn(|i| hi[i] - lo[i]);
            let fixed = pose.transform_point(std::array::from_fn(|i| lo[i] + anchor[i] * extent[i]));
            let arm = pose.frame.apply(std::array::from_fn(|i| {
                f64::from(grip.direction[i]) * extent[i] * if about_center { 0.5 } else { 1. }
            }));
            return relative_scale(grip, cursor, fixed.into(), arm.into(), about_center, uniform);
        }
        #[cfg(target_arch = "wasm32")]
        let _ = selection;
        scale_factors(grip, cursor.ray(), about_center, uniform)
    }

    pub(super) fn selection_bounds(&self, selection: &[String], axes: Mat3) -> Option<Bounds> {
        let inverse = axes.transpose();
        let selected: HashSet<&str> = selection.iter().map(String::as_str).collect();
        let wanted = |id: Option<&str>| id.is_some_and(|id| selected.contains(id));
        let points = self
            .triangles
            .iter()
            .filter(|t| wanted(t.object.as_deref()))
            .flat_map(|t| t.points)
            .chain(
                self.line_segments
                    .iter()
                    .filter(|e| !e.soft && (wanted(e.id.as_deref()) || wanted(e.object.as_deref())))
                    .flat_map(|e| e.points),
            );
        let pictures = self.reference_images.iter()
            .filter(|image| wanted(image.owner.as_deref()))
            .flat_map(|image| image.corners);
        bounds_of(points.chain(pictures).map(|p| inverse * Vec3::from_array(p)))
    }
}

pub(super) fn flip_planes(
    painter: &egui::Painter,
    frame: Frame,
    rect: Rect,
    bounds: Bounds,
    axes: [Vec3; 3],
    cursor: Option<CursorProjection>,
    locked: Option<ModelAxis>,
) -> Option<ModelAxis> {
    let center = bounds.center();
    let half = (bounds.max - bounds.min) * 0.5;
    let planes = [ModelAxis::X, ModelAxis::Y, ModelAxis::Z].map(|axis| {
        let (normal, u, v) = match axis {
            ModelAxis::X => (axes[0], axes[1], axes[2]),
            ModelAxis::Y => (axes[1], axes[0], axes[2]),
            ModelAxis::Z => (axes[2], axes[0], axes[1]),
        };
        let hu = (half.dot(u.abs())).max(0.3) * 1.15;
        let hv = (half.dot(v.abs())).max(0.3) * 1.15;
        (axis, normal, u, v, hu, hv)
    });
    let hovered = locked.or_else(|| {
        let ray = cursor?.ray();
        planes
            .iter()
            .filter_map(|(axis, n, u, v, hu, hv)| {
                let hit = ray.plane(center, *n)? - center;
                (hit.dot(*u).abs() <= *hu && hit.dot(*v).abs() <= *hv)
                    .then_some((*axis, (center + hit).distance_squared(ray.origin)))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(axis, _)| axis)
    });
    for (axis, _, u, v, hu, hv) in planes.iter().filter(|p| Some(p.0) != hovered)
        .chain(planes.iter().filter(|p| Some(p.0) == hovered))
    {
        let x = *u * *hu;
        let y = *v * *hv;
        let points: Option<Vec<_>> = [center - x - y, center + x - y, center + x + y, center - x + y]
            .into_iter().map(|p| frame.screen(rect, p)).collect();
        if let Some(points) = points {
            let active = Some(*axis) == hovered;
            let color = axis.color();
            let fill = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), if active { 90 } else { 36 });
            painter.add(egui::Shape::convex_polygon(points, fill, Stroke::new(if active { 2.0_f32 } else { 1.0_f32 }, color)));
        }
    }
    hovered
}

#[cfg(not(target_arch = "wasm32"))]
impl super::Viewport {
    /// Use the stored local frame, never the projected f32 cage.
    pub(crate) fn native_scale_spans(&self, selection: &[String]) -> Option<[f64; 3]> {
        let [id] = selection else { return None };
        let (_, [lo, hi]) = self.geometry.native_scale_box(id)?;
        Some(std::array::from_fn(|i| hi[i] - lo[i]))
    }
}

pub(super) fn grips(bounds: Bounds, axes: Mat3) -> Vec<ScaleGrip> {
    let extent = bounds.max - bounds.min;
    let active = extent.to_array().map(|size| size > 1e-5);
    let mid = bounds.center();
    let mut handles = Vec::with_capacity(26);
    for x in [-1, 0, 1] {
        for y in [-1, 0, 1] {
            for z in [-1, 0, 1] {
                let params = [x, y, z];
                let mask = params.map(|v| v != 0);
                if !mask.contains(&true) || (0..3).any(|i| mask[i] && !active[i]) {
                    continue;
                }
                let offset = Vec3::from_array(params.map(|v| v as f32)) * extent * 0.5;
                handles.push(ScaleGrip {
                    fixed: (axes * (mid - offset)).to_array(),
                    handle: (axes * (mid + offset)).to_array(),
                    center: (axes * mid).to_array(),
                    axes: [
                        axes.x_axis.to_array(),
                        axes.y_axis.to_array(),
                        axes.z_axis.to_array(),
                    ],
                    direction: params,
                    corner: active == mask && active.iter().filter(|&&v| v).count() > 1,
                });
            }
        }
    }
    handles
}

pub(super) fn nearest_handle(cursor: CursorProjection, handles: &[ScaleGrip]) -> Option<ScaleGrip> {
    handles
        .iter()
        .filter_map(|grip| {
            let point = Vec3::from_array(grip.handle);
            let distance = cursor
                .frame
                .screen(cursor.rect, point)?
                .distance(cursor.pointer);
            (distance <= 9.0).then_some((distance, point.dot(cursor.frame.eye), *grip))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0).then(b.1.total_cmp(&a.1)))
        .map(|(_, _, grip)| grip)
}

// Subtract the true pivot before narrowing to the viewport basis. Never
// infer a short arm by subtracting two rounded world-space handles.
#[cfg(not(target_arch = "wasm32"))]
fn relative_scale(
    grip: ScaleGrip, cursor: CursorProjection, fixed: glam::DVec3, arm: glam::DVec3,
    about_center: bool, uniform: bool,
) -> Option<[f32; 3]> {
    let mut frame = cursor.frame;
    frame.eye_position = (frame.eye_position.as_dvec3() - fixed).as_vec3();
    let relative = ScaleGrip {
        center: [0.; 3],
        fixed: [0.; 3],
        handle: arm.as_vec3().to_array(),
        ..grip
    };
    scale_factors(relative, frame.ray(cursor.rect, cursor.pointer), about_center, uniform)
}

pub(super) fn scale_factors(
    grip: ScaleGrip,
    ray: Ray,
    about_center: bool,
    uniform: bool,
) -> Option<[f32; 3]> {
    let anchor = Vec3::from_array(grip.anchor(about_center));
    let diagonal = Vec3::from_array(grip.handle) - anchor;
    let axes = grip.axes.map(Vec3::from_array);
    let mask = grip.mask();
    if uniform || grip.corner || mask.iter().filter(|&&v| v).count() == 1 {
        let distance = ray.axis_distance(anchor, diagonal.try_normalize()?)?;
        let uniform = uniform || grip.corner;
        return Some(grip.factors(distance / diagonal.length(), uniform));
    }
    let inactive = mask.iter().position(|&active| !active)?;
    let target = ray.plane(anchor, axes[inactive])? - anchor;
    Some(std::array::from_fn(|i| {
        if mask[i] {
            target.dot(axes[i]) / diagonal.dot(axes[i])
        } else {
            1.0
        }
    }))
}

pub(super) fn scale_cage(
    painter: &egui::Painter,
    frame: Frame,
    rect: Rect,
    bounds: Bounds,
    axes: Mat3,
    handles: &[ScaleGrip],
    hovered: Option<ScaleGrip>,
    preview: Option<([f32; 3], [f32; 3])>,
    marker: Color32,
) {
    let transform = |p: Vec3| {
        if let Some((origin, factors)) = preview {
            let origin = Vec3::from_array(origin);
            origin + axes * (axes.transpose() * (p - origin) * Vec3::from_array(factors))
        } else {
            p
        }
    };
    let vertices = bounds.corners().map(|p| transform(axes * p));
    let colors = context_colors(painter.ctx());
    let dark = super::dark_workspace(painter.ctx());
    for i in 0..8 {
        for bit in [1, 2, 4] {
            let j = i ^ bit;
            if j > i
                && let (Some(a), Some(b)) = (
                    frame.screen(rect, vertices[i]),
                    frame.screen(rect, vertices[j]),
                )
            {
                if dark {
                    painter.line_segment(
                        [a, b],
                        Stroke::new(2.75_f32, Color32::from_black_alpha(184)),
                    );
                }
                painter.line_segment([a, b], Stroke::new(1.0_f32, marker));
            }
        }
    }
    for handle in handles {
        if let Some(pos) = frame.screen(rect, transform(Vec3::from_array(handle.handle))) {
            let grip = Rect::from_center_size(pos, Vec2::splat(9.0));
            let active = hovered.is_some_and(|hover| hover.handle == handle.handle);
            let edge = if active && dark {
                colors.panel
            } else {
                colors.ink
            };
            painter.rect_filled(grip, 0, if active { marker } else { colors.panel });
            painter.rect_stroke(grip, 0, Stroke::new(1.0_f32, edge), StrokeKind::Inside);
        }
    }
}
