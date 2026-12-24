// SPDX-License-Identifier: GPL-3.0-or-later
//! Two-point arc references belong only to the snapshot on which the start
//! was picked. Validate the full path separately before binding a partition.
use super::*;
use crate::sketch::ArcChord;

pub(super) const TANGENT: Color32 = Color32::from_rgb(28, 135, 155);
pub(super) const CORNER: Color32 = Color32::from_rgb(204, 51, 158);

#[derive(Clone)]
pub(crate) struct ArcStart {
    snapshot: std::sync::Weak<Geometry>,
    key: rotation::PickKey,
    surface: Option<String>,
    position: [f64; 3],
    tangent: DVec3,
    pub(super) normal: Option<[f64; 3]>,
    pub(crate) equal: bool,
    rounded: Option<Arc<[formo_core::model::display::ArcCorner]>>,
}

#[derive(Clone)]
pub(crate) struct Corner {
    pub id: String,
    pub source: formo_core::model::display::ArcCorner,
    pub distance: Option<f64>,
    snapshot: std::sync::Weak<Geometry>,
    click: (Pos2, f64),
}

impl Corner {
    pub(crate) fn current(&self, viewport: &Viewport) -> bool {
        self.snapshot.ptr_eq(&Arc::downgrade(&viewport.geometry))
    }

    pub(crate) fn radius(&self) -> Option<f64> {
        self.source
            .sample(self.distance?, 2)
            .map(|(_, radius)| radius)
    }

    pub(crate) fn double(&self, viewport: &Viewport, ctx: &egui::Context) -> bool {
        let (delay, threshold) = ctx.options(|o| {
            (
                o.input_options.max_double_click_delay,
                o.input_options.max_click_dist,
            )
        });
        self.current(viewport)
            && ctx.input(|i| {
                (0.0..=delay).contains(&(i.time - self.click.1))
                    && i.pointer
                        .latest_pos()
                        .is_some_and(|p| p.distance(self.click.0) <= threshold)
            })
    }

    pub(super) fn pick(
        viewport: &Viewport,
        tool: ViewportTool<'_>,
        hit: ConstructionHit<'_>,
        preview: Option<&Preview>,
        ctx: &egui::Context,
    ) -> Option<Self> {
        let ViewportTool::Sketch {
            mode: SketchMode::TwoPointArc,
            start,
            second: None,
            ..
        } = tool
        else {
            return None;
        };
        let geometry = &viewport.geometry;
        let (id, source, distance) = if start.is_none() {
            if !matches!(hit.inference, Some(Inference::Endpoint)) {
                return None;
            }
            let edge = hit.source.edge?;
            if edge.outside || edge.decorative || edge.soft {
                return None;
            }
            let end = edge.points.iter().position(|p| *p == hit.point.position)?;
            let id = hit.object?;
            let (source, index) = edge.pick_key.source(geometry)?;
            if !std::ptr::eq(
                source,
                geometry
                    .pick_sources
                    .get(*geometry.editable_sources.get(id)?)?,
            ) {
                return None;
            }
            (id.to_owned(), source.corner_at_endpoint(index, end)?, None)
        } else {
            let start = viewport.arc_start.as_ref()?;
            let id = start.surface(viewport).ok()??;
            let (source, first) = start.key.source(geometry)?;
            let next = preview?.next?;
            let corner = start
                .rounded_at(next)
                .cloned()
                .or_else(|| source.arc_corner([first, next]))?;
            let distance = corner.setback(start.position);
            (id, corner, Some(distance))
        };
        Some(Self {
            id,
            source,
            distance,
            snapshot: Arc::downgrade(geometry),
            click: ctx.input(|i| i.pointer.latest_pos().map(|p| (p, i.time)))?,
        })
    }
}

pub(super) struct Preview {
    next: Option<usize>,
    chord: ArcChord,
    height: f64,
    segments: usize,
    pub(super) equal: bool,
}

impl Preview {
    pub(super) fn paint(&self, painter: &egui::Painter, frame: Frame, rect: Rect) {
        let ink = if self.equal { CORNER } else { TANGENT };
        let points = self.chord.points(self.height, self.segments);
        draw_path(
            painter,
            frame,
            rect,
            points.into_iter().map(|p| DVec3::from(p).as_vec3()),
            false,
            Stroke::new(1.5_f32, ink),
        );
    }
}

impl Geometry {
    // A boundary hit may land just outside its face. Probe both sides of
    // the projected edge and accept only a visible incident plane on the
    // same occurrence. A crease with two different planes stays ambiguous.
    pub(super) fn arc_support<'a>(
        &'a self,
        cursor: CursorProjection,
        hit: &mut ConstructionHit<'a>,
    ) {
        let Some(edge) = hit.source.edge else { return };
        if !matches!(hit.inference, Some(Inference::Edge | Inference::Midpoint)) {
            return;
        }
        let Some((source, index)) = edge.pick_key.source(self) else {
            return;
        };
        let incident = |tri: &Triangle| {
            tri.pick_key.source(self).is_some_and(|(other, triangle)| {
                std::ptr::eq(source, other) && source.triangle_at_edge(triangle, index)
            })
        };
        if hit.source.face.is_some_and(incident) {
            return;
        }
        let project = |p| cursor.frame.screen(cursor.rect, Vec3::from_array(p));
        let [Some(a), Some(b)] = edge.points.map(project) else {
            return;
        };
        let Some(pixel) = project(hit.point.position) else {
            return;
        };
        if a.distance(b) < 2. {
            return;
        }
        let step = (b - a).normalized().rot90();
        let mut found = None;
        for sample in [pixel + step, pixel - step] {
            if !cursor.rect.contains(sample) {
                continue;
            }
            let Some((_, tri)) = self.first_hit(cursor.frame.ray(cursor.rect, sample)) else {
                continue;
            };
            if !incident(tri) {
                continue;
            }
            let Some([_, normal]) = self.pick_plane(tri) else {
                continue;
            };
            if let Some((_, n)) = found
                && DVec3::from(normal).dot(n).abs() < 1. - 1e-9
            {
                return;
            }
            found = Some((tri, DVec3::from(normal)));
        }
        if let Some((face, _)) = found {
            hit.source.face = Some(face);
        }
    }
}

impl Viewport {
    pub(crate) fn visible_arc(&self, id: &str, points: &[[f64; 3]], revising: bool) -> bool {
        // A denser replacement can touch the previous seam at every
        // other vertex. Use its two visible children as one support, just
        // as for retained fillets. The gesture still validates every new
        // chord on the original face and tests occlusion along its length.
        let children = revising
            .then(|| self.geometry.editable_sources.get(id))
            .flatten()
            .and_then(|&i| self.geometry.pick_sources[i].appended_arc_faces())
            .filter(|faces| faces.len() >= 2);
        self.visible_arc_on(id, points, children.as_deref())
    }

    pub(crate) fn visible_fillet(
        &self,
        corner: &Corner,
        points: &[[f64; 3]],
        keep_stubs: bool,
    ) -> bool {
        let Some(&index) = self.geometry.editable_sources.get(&corner.id) else {
            return false;
        };
        let source = &self.geometry.pick_sources[index];
        let Some(faces) = source.appended_arc_faces() else {
            return false;
        };
        faces.len() == if keep_stubs { 2 } else { 1 }
            && faces.contains(&corner.source.face)
            && self.visible_arc_on(&corner.id, points, Some(&faces))
    }

    fn visible_arc_on(
        &self,
        id: &str,
        points: &[[f64; 3]],
        original_faces: Option<&[usize]>,
    ) -> bool {
        let rect = self.last_rect;
        if !rect.is_positive()
            || !rect.is_finite()
            || !self.geometry.editable_sources.contains_key(id)
        {
            return false;
        }
        let frame = self.camera.frame(rect, self.geometry.bounds);
        let cursor = CursorProjection {
            frame,
            rect,
            pointer: rect.center(),
        };
        points.windows(2).all(|p| {
            let [a, b] = [p[0], p[1]].map(|q| DVec3::from(q).as_vec3());
            if ![a, b]
                .into_iter()
                .all(|v| frame.screen(rect, v).is_some_and(|q| rect.contains(q)))
            {
                return false;
            }
            let Some(path) = self
                .geometry
                .stroke_on_support(cursor, id, a, b, original_faces)
            else {
                return false;
            };
            // The whole chord must be visible. The transaction verifies
            // the continuous sheet and each crossing on original loops.
            !path.is_empty()
        })
    }
}

impl ArcStart {
    pub(crate) fn surface(&self, viewport: &Viewport) -> Result<Option<String>, ()> {
        if self.surface.is_some() && !self.snapshot.ptr_eq(&Arc::downgrade(&viewport.geometry)) {
            return Err(());
        }
        Ok(self.surface.clone())
    }

    pub(super) fn pick(scene: &Arc<Geometry>, hit: ConstructionHit<'_>) -> Option<Self> {
        let edge = hit.source.edge?;
        if edge.outside || edge.soft || edge.decorative || edge.caps.is_some() {
            return None;
        }
        let (source, index) = edge.pick_key.source(scene)?;
        let endpoint = match hit.inference? {
            Inference::Endpoint => Some(edge.points.iter().position(|p| *p == hit.point.position)?),
            Inference::Edge | Inference::Midpoint => None,
            _ => return None,
        };
        let position = scene.resolve_pick(hit).position;
        let support = source.arc_support(index, endpoint)?;
        Some(Self {
            snapshot: Arc::downgrade(scene),
            key: edge.pick_key,
            surface: hit
                .object
                .filter(|id| {
                    scene
                        .editable_sources
                        .get(*id)
                        .and_then(|&i| scene.pick_sources.get(i))
                        .is_some_and(|other| std::ptr::eq(source, other))
                        && !source.faces_at_edges(&[index], true).is_empty()
                })
                .map(str::to_owned),
            position,
            tangent: DVec3::from(support.tangent),
            normal: support.normal,
            equal: false,
            rounded: None,
        })
    }

    pub(super) fn bind_corners(mut self, geometry: &Geometry) -> Self {
        if self.surface.is_some()
            && let Some((source, first)) = self.key.source(geometry)
        {
            let corners = source.rounded_arc_corners(first);
            if !corners.is_empty() {
                self.rounded = Some(corners.into());
            }
        }
        self
    }

    fn rounded_at(&self, next: usize) -> Option<&formo_core::model::display::ArcCorner> {
        self.rounded.as_deref()?.iter().find(|c| c.edges[1] == next)
    }

    fn equal_leg(
        &self,
        geometry: &Geometry,
        cursor: CursorProjection,
        start: ConstructionPoint,
        hit: ConstructionHit<'_>,
    ) -> Option<(Vec3, usize)> {
        if self.normal.is_some()
            || !matches!(
                hit.inference,
                None | Some(
                    Inference::Face | Inference::Edge | Inference::Axis(_) | Inference::Midpoint
                )
            )
        {
            return None;
        }
        let (source, first) = self.key.source(geometry)?;
        let mut best: Option<(f32, (Vec3, usize))> = None;
        let mode = EdgePick::Reference(Some(start), InferenceOptions::default());
        for edge in geometry.pick_edges(cursor, mode) {
            if edge.outside {
                continue;
            }
            let Some((other, next)) = edge.pick_key.source(geometry) else {
                continue;
            };
            if !std::ptr::eq(source, other) {
                continue;
            }
            if matches!(hit.inference, Some(Inference::Edge | Inference::Midpoint))
                && !hit
                    .source
                    .edge
                    .is_some_and(|selected| std::ptr::eq(selected, edge))
            {
                continue;
            }
            let target = if let Some(corner) = self.rounded_at(next) {
                corner.equal_leg(self.position)
            } else {
                source.equal_arc_leg(first, self.position, next)
            };
            let Some(target) = target else {
                continue;
            };
            let p = DVec3::from(target).as_vec3();
            if !Geometry::within_clip(edge, target)
                || !plane_matches(p, Some(start))
                || matches!(hit.inference, Some(Inference::Midpoint))
                    && p.distance(hit.point.position.into()) > 1e-5
            {
                continue;
            }
            let Some(pixel) = cursor.frame.screen(cursor.rect, p) else {
                continue;
            };
            let distance = pixel.distance(cursor.pointer);
            if distance <= 10.
                && cursor.rect.contains(pixel)
                && geometry.visible_at(cursor, p, pixel)
                && best.is_none_or(|(d, _)| distance < d)
            {
                best = Some((distance, (p, next)));
            }
        }
        best.map(|(_, point)| point)
    }

    pub(super) fn infer(
        &self,
        geometry: &Arc<Geometry>,
        cursor: CursorProjection,
        tool: ViewportTool<'_>,
        hit: &mut ConstructionHit<'_>,
        snap_edges: bool,
    ) -> Option<Preview> {
        let ViewportTool::Sketch {
            mode: SketchMode::TwoPointArc,
            start: Some(start),
            second,
            segments,
        } = tool
        else {
            return None;
        };
        if !self.snapshot.ptr_eq(&Arc::downgrade(geometry)) {
            return None;
        }
        let candidate = if second.is_none() && snap_edges {
            self.equal_leg(geometry, cursor, start, *hit)
        } else {
            None
        };
        let end = second
            .map(Vec3::from)
            .or(candidate.map(|c| c.0))
            .unwrap_or_else(|| hit.point.position.into());
        let chord = ArcChord::new(start, end.as_dvec3());
        let height = chord.tangent_bulge(self.tangent, self.normal.is_some())?;
        if second.is_none() {
            if let Some((point, _)) = candidate {
                hit.point.position = point.to_array();
                hit.inference = Some(Inference::ArcCorner);
                hit.source = Default::default();
                hit.edge = None;
                hit.region = None;
                hit.object = None;
            } else if matches!(hit.inference, None | Some(Inference::Face)) {
                hit.inference = Some(Inference::ArcTangent);
            }
            return Some(Preview {
                chord,
                height,
                segments,
                equal: candidate.is_some(),
                next: candidate.map(|c| c.1),
            });
        }
        if matches!(hit.inference, None | Some(Inference::Face)) && chord.half() >= 0.0001 {
            let point = Vec3::from(hit.point.position);
            let (target, baseline) = chord.bulge_handle(point, height);
            let pixel = cursor.frame.screen(cursor.rect, target)?;
            let base = cursor.frame.screen(cursor.rect, baseline)?;
            if height * chord.bulge(point.to_array()) > 0.
                && pixel.distance(cursor.pointer) <= 8.
                && pixel.distance(base) > 2.
                && cursor.rect.contains(pixel)
                && geometry.visible_at(cursor, target, pixel)
            {
                hit.point.position = target.to_array();
                hit.inference = Some(if self.equal {
                    Inference::ArcCorner
                } else {
                    Inference::ArcTangent
                });
                hit.source = Default::default();
                hit.edge = None;
                hit.region = None;
                hit.object = None;
            }
        }
        None
    }
}
