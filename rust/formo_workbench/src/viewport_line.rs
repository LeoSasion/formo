// SPDX-License-Identifier: GPL-3.0-or-later
//! Transient reference points for Line and Rectangle.
use super::*;
use formo_core::model::display::SnapLine;
use glam::DVec3;

const DWELL: f64 = 0.250;

pub(super) struct Alignment {
    pub(super) position: DVec3,
    pub(super) mark: Inference,
    direction: Option<Vec3>,
}

#[derive(Default)]
pub(super) struct References {
    pending: Option<(Vec3, f64)>,
    points: [Option<Vec3>; 2],
    corner: Option<Vec3>,
    face: Option<(Vec3, DVec3)>,
    drawing: bool,
    rectangle: bool,
    options: InferenceOptions,
    anchor: Option<[f32; 3]>,
    spans: Vec<[DVec3; 2]>,
}

fn near(a: Vec3, b: Vec3) -> bool {
    a.distance_squared(b) < 1e-12
}

fn visible(scene: &Geometry, cursor: CursorProjection, p: Vec3) -> Option<Pos2> {
    let pixel = cursor.frame.screen(cursor.rect, p)?;
    (cursor.rect.contains(pixel) && scene.visible_at(cursor, p, pixel)).then_some(pixel)
}

impl References {
    pub(super) fn update<'a>(
        &mut self,
        scene: &'a Geometry,
        painter: &egui::Painter,
        cursor: Option<CursorProjection>,
        tool: ViewportTool<'_>,
        options: InferenceOptions,
        axis: Option<ModelAxis>,
        locks: &mut axis::LineLocks,
        hit: Option<&mut ConstructionHit<'a>>,
    ) -> Option<Alignment> {
        let rectangle = matches!(tool, ViewportTool::Rectangle(None));
        let start = match tool {
            ViewportTool::Line { start, .. } => start,
            _ => None,
        };
        let free = axis.is_none() && locks.direction().is_none();
        self.observe(
            painter.ctx(),
            start.is_some(),
            rectangle,
            options,
            hit.as_deref().copied().filter(|_| free),
        );
        let cursor = cursor?;
        self.paint(painter, cursor, scene);
        let hit = hit?;
        let alignment = if free {
            if start.is_some() && !matches!(hit.inference, Some(Inference::Edge)) {
                return None;
            }
            let aligned = self.align(scene, cursor, *hit, rectangle, start)?;
            if !rectangle
                && start.is_none()
                && let Some(dir) = aligned.direction
            {
                locks.inferred = Some(axis::LineLock::Held(dir, aligned.mark));
            }
            aligned
        } else if !rectangle && start.is_none() && axis.is_none() {
            self.locked_start(scene, cursor, *locks, hit)?
        } else {
            return None;
        };
        hit.point.position = alignment.position.as_vec3().to_array();
        if hit.inference.is_none() {
            hit.inference = Some(alignment.mark);
        }
        Some(alignment)
    }

    fn observe(
        &mut self,
        ctx: &egui::Context,
        drawing: bool,
        rectangle: bool,
        options: InferenceOptions,
        hit: Option<ConstructionHit<'_>>,
    ) {
        if self.drawing && !drawing || self.options != options || self.rectangle != rectangle {
            *self = Self {
                options,
                rectangle,
                ..Default::default()
            };
        }
        self.drawing = drawing;
        let Some(hit) = hit.filter(|h| {
            matches!(
                h.inference,
                Some(
                    Inference::Endpoint
                        | Inference::Midpoint
                        | Inference::Origin
                        | Inference::Close
                        | Inference::FaceCenter
                        | Inference::CircleCenter
                        | Inference::Intersection
                        | Inference::LinearCrossing(_)
                        | Inference::GuidePoint
                )
            )
        }) else {
            self.pending = None;
            return;
        };
        let point = Vec3::from(hit.point.position);
        if drawing && matches!(hit.inference, Some(Inference::Endpoint)) {
            self.corner = Some(point);
        }
        let now = ctx.input(|i| i.time);
        let since = match self.pending {
            Some((p, since)) if near(p, point) => since,
            _ => {
                self.pending = Some((point, now));
                now
            }
        };
        let left = DWELL - (now - since);
        if left > 0. {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        } else {
            self.corner = Some(point);
            if !self.points[0].is_some_and(|p| near(p, point)) {
                self.points = [Some(point), self.points[0]];
            }
        }
    }

    fn paint(&self, painter: &egui::Painter, cursor: CursorProjection, scene: &Geometry) {
        for p in self.points.iter().flatten() {
            if let Some(at) = visible(scene, cursor, *p) {
                painter.circle_stroke(at, 5., Stroke::new(1.5_f32, axis::RELATIVE_INK));
            }
        }
    }

    // Keep the actual hit kind and source for border, face and cut binding.
    // The guide changes only the proposed position and the overlay.
    fn align(
        &self,
        scene: &Geometry,
        cursor: CursorProjection,
        hit: ConstructionHit<'_>,
        rectangle: bool,
        start: Option<ConstructionPoint>,
    ) -> Option<Alignment> {
        if !matches!(
            hit.inference,
            None | Some(Inference::Face | Inference::Edge)
        ) {
            return None;
        }
        let from = if start.is_some() {
            self.corner.or(self.points[0])
        } else {
            self.points[0]
        }?;
        if visible(scene, cursor, from)?.distance(cursor.pointer) <= ENDPOINT_PICK_RADIUS
            || start.is_some_and(|s| near(from, s.position.into()))
        {
            return None;
        }
        let a = from.as_dvec3();
        let axes =
            [ModelAxis::X, ModelAxis::Y, ModelAxis::Z].map(|axis| scene.drawing_direction(axis));
        let error = |p: DVec3| {
            let d = visible(scene, cursor, p.as_vec3())?.distance(cursor.pointer);
            (d <= EDGE_PICK_RADIUS).then_some(d)
        };
        let direct = axes
            .into_iter()
            .filter_map(|dir| {
                let guide = SnapLine::Guide {
                    point: a.to_array(),
                    direction: dir.to_array(),
                };
                let foot = || {
                    cursor
                        .ray()
                        .axis_distance(from, dir.as_vec3())
                        .map(|d| a + dir * f64::from(d))
                };
                let p = match hit.inference {
                    Some(Inference::Edge) => {
                        let edge = hit.source.edge?;
                        if !self.options.intersection
                            || edge.curve.is_some()
                            || edge.section_cut
                            || edge.outside
                        {
                            return None;
                        }
                        let q = guide.crossing(scene.snap_edge(edge))?;
                        if !Geometry::within_clip(edge, q)
                            || !plane_matches(DVec3::from(q).as_vec3(), start)
                        {
                            return None;
                        }
                        DVec3::from(q)
                    }
                    Some(Inference::Face) => {
                        let tri = hit.source.face?;
                        let [origin, normal] = scene.pick_plane(tri)?;
                        let n = DVec3::from(normal);
                        if n.dot(dir).abs() < 1e-9 {
                            if (a - DVec3::from(origin)).dot(n).abs() > 1e-6 {
                                return None;
                            }
                            scene.confirm_face(cursor, foot()?, tri)?
                        } else {
                            if !self.options.intersection {
                                return None;
                            }
                            scene.support_crossing(cursor, guide, tri)?
                        }
                    }
                    None if rectangle => {
                        let n = Vec3::from(hit.point.normal).as_dvec3();
                        let q = Vec3::from(hit.point.position).as_dvec3();
                        if dir.dot(n).abs() > 1e-9 || (a - q).dot(n).abs() > 1e-6 {
                            return None;
                        }
                        a + dir * (q - a).dot(dir)
                    }
                    None => foot()?,
                    _ => return None,
                };
                Some((
                    error(p)?,
                    Alignment {
                        position: p,
                        mark: Inference::FromPoint(from),
                        direction: Some(dir.as_vec3()),
                    },
                ))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, aligned)) = direct {
            return Some(aligned);
        }
        // A second wall need not contain any axis line through the
        // reference. Intersect the plane of constant height (or X/Y)
        // with that wall, then project the pick onto their common line.
        if !matches!(hit.inference, Some(Inference::Face)) {
            return None;
        }
        let face = hit.source.face?;
        let [_, normal] = scene.pick_plane(face)?;
        let n = DVec3::from(normal).try_normalize()?;
        let q = DVec3::from(scene.resolve_pick(hit).position);
        axes.into_iter()
            .filter_map(|axis| {
                let along = axis.cross(n);
                if along.length_squared() < 1e-10 {
                    return None;
                }
                let along = along.normalize();
                let across = SnapLine::Guide {
                    point: q.to_array(),
                    direction: n.cross(along).to_array(),
                };
                let p = DVec3::from(across.plane_crossing(a.to_array(), axis.to_array())?);
                scene.confirm_face(cursor, p, face)?;
                let elbow = p + along * along.dot(a - p);
                Some((
                    error(p)?,
                    Alignment {
                        position: p,
                        mark: Inference::Aligned(from, elbow.as_vec3()),
                        direction: None,
                    },
                ))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, aligned)| aligned)
    }

    fn locked_start<'a>(
        &self,
        scene: &'a Geometry,
        cursor: CursorProjection,
        locks: axis::LineLocks,
        hit: &mut ConstructionHit<'a>,
    ) -> Option<Alignment> {
        let from = self.points[0]?;
        visible(scene, cursor, from)?;
        let Inference::FromPoint(previous) = locks.mark()? else {
            return None;
        };
        if !near(previous, from) {
            return None;
        }
        let dir = locks.direction()?;
        let anchor = ConstructionPoint {
            position: from.to_array(),
            normal: hit.point.normal,
        };
        let locked = scene.direction_point_with(
            cursor,
            anchor,
            None,
            dir,
            self.options,
            MovingGuides::default(),
        );
        let p = Vec3::from(locked.point.position);
        // The pointer can be well away from the constrained position.
        // Reacquire ownership there. A nearby but different snap must
        // never lend its edit rights to the projected point.
        if !near(p, hit.point.position.into()) {
            let resolved = visible(scene, cursor, p).and_then(|pointer| {
                scene.construction_with(
                    CursorProjection { pointer, ..cursor },
                    ViewportTool::Line {
                        start: None,
                        divide: None,
                        outline: &[],
                        close: None,
                    },
                    self.options,
                )
            });
            *hit = resolved
                .filter(|h| near(p, h.point.position.into()) && h.object.is_some())
                .unwrap_or(locked);
        }
        Some(Alignment {
            position: p.as_dvec3(),
            mark: Inference::FromPoint(from),
            direction: Some(dir),
        })
    }

    pub(super) fn face_direction(
        &mut self,
        scene: &Geometry,
        cursor: CursorProjection,
    ) -> Option<DVec3> {
        if let Some(hit) = scene.surface(cursor.ray())
            && let Some([_, normal]) = hit.source.face.and_then(|t| scene.pick_plane(t))
            && let Some(dir) = DVec3::from(normal).try_normalize()
        {
            self.face = Some((Vec3::from(hit.point.position), dir));
        }
        let (p, dir) = self.face?;
        visible(scene, cursor, p).map(|_| dir)
    }

    pub(super) fn snap(
        &self,
        scene: &Geometry,
        cursor: CursorProjection,
        start: ConstructionPoint,
        raw: ConstructionPoint,
        hit: &mut ConstructionHit<'_>,
        inferred: &mut Option<axis::LineLock>,
    ) {
        let origin = Vec3::from(start.position);
        let a = origin.as_dvec3();
        let normal = Vec3::from(start.normal).as_dvec3().normalize_or_zero();
        let valid = |p: &Vec3| {
            !near(*p, origin)
                && plane_matches(*p, Some(start))
                && visible(scene, cursor, *p).is_some()
        };
        let points = self.points.map(|p| p.filter(valid));
        let corner = self.corner.filter(valid).or(points[0]);
        if corner.is_none() && points[1].is_none() {
            return;
        }
        let delta = Vec3::from(raw.position).as_dvec3() - a;
        let Some(pixel) = cursor.frame.screen(cursor.rect, origin) else {
            return;
        };
        if pixel.distance(cursor.pointer) <= ENDPOINT_PICK_RADIUS {
            return;
        }
        let axes =
            [ModelAxis::X, ModelAxis::Y, ModelAxis::Z].map(|axis| scene.drawing_direction(axis));
        let guide = |point: Vec3, direction: DVec3| SnapLine::Guide {
            point: point.as_dvec3().to_array(),
            direction: direction.to_array(),
        };
        let crossing = |one: Vec3, two: Vec3, dir: DVec3, other: DVec3| {
            if dir.dot(normal).abs() > 1e-7 || other.dot(normal).abs() > 1e-7 {
                return None;
            }
            let p = DVec3::from(guide(one, dir).crossing(guide(two, other))?).as_vec3();
            if near(p, one) || near(p, two) || !plane_matches(p, Some(start)) {
                return None;
            }
            let distance = visible(scene, cursor, p)?.distance(cursor.pointer);
            (distance <= ENDPOINT_PICK_RADIUS).then_some((distance, p))
        };
        // Two paused points can fix both coordinates. A single point can
        // fix the length of an otherwise free, axis-aligned line.
        if let [Some(p), Some(q)] = points
            && let Some((_, end)) = (0..3)
                .flat_map(|i| (0..3).filter(move |&j| i != j).map(move |j| (i, j)))
                .filter_map(|(i, j)| crossing(p, q, axes[i], axes[j]))
                .min_by(|a, b| a.0.total_cmp(&b.0))
        {
            hit.point.position = end.to_array();
            hit.inference = Some(Inference::FromPair(p, q));
            *inferred = None;
            return;
        }
        if let Some(Inference::Axis(axis)) = hit.inference {
            let dir = scene.drawing_direction(axis);
            if let Some((_, end, from)) = corner
                .into_iter()
                .chain(points.into_iter().flatten())
                .flat_map(|p| axes.map(|d| (p, d)))
                .filter(|(_, d)| dir.dot(*d).abs() < 1e-7)
                .filter_map(|(p, d)| {
                    crossing(origin, p, dir, d).map(|(error, end)| (error, end, p))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
            {
                hit.point.position = end.to_array();
                hit.inference = Some(Inference::FromPoint(from));
                return;
            }
        }
        if let Some(p) = corner
            && let Some(dir) = (p.as_dvec3() - a).try_normalize()
            && dir.dot(normal).abs() <= 1e-7
            && dir.dot(delta.normalize_or_zero()).abs() >= 3_f64.to_radians().cos()
            && axes.iter().all(|d| dir.dot(*d).abs() < 1. - 1e-10)
        {
            let end = (a + dir * dir.dot(delta)).as_vec3();
            if visible(scene, cursor, end).is_some() {
                let mark = Inference::Through(p);
                hit.point.position = end.to_array();
                hit.inference = Some(mark);
                *inferred = Some(axis::LineLock::Held(dir.as_vec3().normalize(), mark));
            }
        }
    }
}

impl Geometry {
    // Only continue a straight edge containing the actual start. The
    // projected proximity of a different edge cannot establish incidence.
    fn continuations(&self, cursor: CursorProjection, first: ConstructionPoint) -> Vec<[DVec3; 2]> {
        let p = Vec3::from(first.position);
        let Some(pointer) = visible(self, cursor, p) else {
            return Vec::new();
        };
        let mut spans = Vec::new();
        for edge in self.pick_edges(CursorProjection { pointer, ..cursor }, EdgePick::Snap(None)) {
            if edge.curve.is_some() || edge.section_cut {
                continue;
            }
            let [a, b] = self.pick_edge(edge);
            let v = b - a;
            let along = (p.as_dvec3() - a).dot(v) / v.length_squared();
            if !along.is_finite()
                || !near((a + v * along.clamp(0., 1.)).as_vec3(), p)
                || !Self::within_clip(edge, p.as_dvec3().to_array())
            {
                continue;
            }
            let caps = edge.caps.unwrap_or([true; 2]);
            for (i, pair) in [[b, a], [a, b]].into_iter().enumerate() {
                if caps[i] {
                    if spans.len() == 2 * MAX_CROSSING_CANDIDATES {
                        // No order-dependent selection at a crowded junction.
                        return Vec::new();
                    }
                    spans.push(pair);
                }
            }
        }
        spans
    }

    fn support_crossing(
        &self,
        cursor: CursorProjection,
        line: SnapLine,
        face: &Triangle,
    ) -> Option<DVec3> {
        let [origin, normal] = self.pick_plane(face)?;
        let p = DVec3::from(line.plane_crossing(origin, normal)?);
        self.confirm_face(cursor, p, face)
    }

    fn confirm_face(&self, cursor: CursorProjection, p: DVec3, face: &Triangle) -> Option<DVec3> {
        let pixel = cursor.frame.screen(cursor.rect, p.as_vec3())?;
        if pixel.distance(cursor.pointer) > EDGE_PICK_RADIUS {
            return None;
        }
        let ray = cursor.frame.ray(cursor.rect, pixel);
        let (depth, at) = self.first_hit(ray)?;
        if at.source_face? != face.source_face?
            || at.object.as_ref()? != face.object.as_ref()?
            || (depth - (p.as_vec3() - ray.origin).dot(ray.direction)).abs() > 0.00005
        {
            return None;
        }
        Some(p)
    }

    pub(super) fn extend_line(
        &self,
        cursor: CursorProjection,
        first: ConstructionPoint,
        options: InferenceOptions,
        refs: &mut References,
        hit: &mut ConstructionHit<'_>,
        inferred: &mut Option<axis::LineLock>,
    ) {
        let p = Vec3::from(first.position);
        if !options.edge
            || !matches!(
                hit.inference,
                None | Some(
                    Inference::Edge
                        | Inference::Axis(_)
                        | Inference::Parallel
                        | Inference::Perpendicular
                )
            )
        {
            return;
        }
        if refs.anchor != Some(first.position) {
            refs.anchor = Some(first.position);
            refs.spans = self.continuations(cursor, first);
        }
        if refs.spans.is_empty() {
            return;
        }
        let Some(start) = visible(self, cursor, p) else {
            return;
        };
        let stroke = cursor.pointer - start;
        if stroke.length() <= ENDPOINT_PICK_RADIUS {
            return;
        }
        let mut surface = None;
        let mut nearby = None;
        let best = refs
            .spans
            .iter()
            .filter_map(|&[a, b]| {
                let v = b - a;
                let dir = v.try_normalize()?;
                let end = visible(self, cursor, b.as_vec3())?;
                let projected = end - cursor.frame.screen(cursor.rect, a.as_vec3())?;
                if projected.length() < 4.
                    || projected.normalized().dot(stroke.normalized()) < 0.966
                    || (cursor.pointer - end)
                        .dot(projected.normalized().rot90())
                        .abs()
                        > EDGE_PICK_RADIUS
                {
                    return None;
                }
                let line = SnapLine::Guide {
                    point: a.to_array(),
                    direction: v.to_array(),
                };
                let other = nearby.get_or_insert_with(|| {
                    if !options.intersection {
                        return None;
                    }
                    self.edge_at(cursor, EdgePick::Snap(None)).map(|h| h.edge)
                });
                let cross = other.and_then(|edge| {
                    let q = line.crossing(self.snap_edge(edge))?;
                    Self::within_clip(edge, q).then_some(DVec3::from(q))
                });
                let (point, kind) = if let Some(q) = cross {
                    (q, Inference::LinearCrossing(q.to_array()))
                } else {
                    if matches!(hit.inference, Some(Inference::Edge)) {
                        return None;
                    }
                    let face = surface.get_or_insert_with(|| {
                        if !options.intersection {
                            return None;
                        }
                        self.surface(cursor.ray()).and_then(|h| h.source.face)
                    });
                    let on_face = face.and_then(|tri| self.support_crossing(cursor, line, tri));
                    if let Some(q) = on_face {
                        (q, Inference::LinearCrossing(q.to_array()))
                    } else {
                        let distance = f64::from(cursor.ray().axis_distance(p, dir.as_vec3())?);
                        if distance.abs() > 5. * p.distance(Vec3::from(hit.point.position)) as f64 {
                            return None;
                        }
                        (
                            p.as_dvec3() + dir * distance,
                            Inference::Extension(b.as_vec3()),
                        )
                    }
                };
                if (point - b).dot(dir) <= 1e-6 {
                    return None;
                }
                let d = visible(self, cursor, point.as_vec3())?.distance(cursor.pointer);
                (d <= EDGE_PICK_RADIUS).then_some((d, point, kind, dir))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, q, kind, dir)) = best {
            hit.point.position = q.as_vec3().to_array();
            hit.inference = Some(kind);
            hit.source = Default::default();
            hit.edge = None;
            hit.object = None;
            hit.region = None;
            *inferred = Some(axis::LineLock::Held(
                dir.as_vec3().normalize(),
                Inference::Extension(p),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_extension_rejects_hidden_sources_chords_clips_and_false_depth_crossings() {
        let mut camera = Camera::default();
        camera.look_at(CubeFace::Top);
        camera.zoom = 2.;
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(900., 600.));
        let infer = |soft, curve, clipped, obscured, depth: Option<f32>| {
            let mut scene = RenderScene::default();
            scene.edges.push(Edge {
                points: [[-1., -0.5, 0.], [0., 0., 0.]],
                soft,
                curve: if curve { Some("arc".into()) } else { None },
                caps: if clipped { Some([true, false]) } else { None },
                ..Default::default()
            });
            if let Some(z) = depth {
                scene.edges.push(Edge {
                    points: [[1., -1., z], [1., 2., z]],
                    ..Default::default()
                });
            }
            if obscured {
                scene.triangles.push(Triangle {
                    points: [[-0.3, -0.3, 1.], [0.3, -0.3, 1.], [0., 0.3, 1.]],
                    ..Default::default()
                });
            }
            let scene = Geometry::new(scene);
            let frame = camera.frame(rect, scene.bounds);
            let end = Vec3::new(1., 0.5, 0.);
            let pointer = frame.screen(rect, end).unwrap();
            assert!(rect.contains(pointer), "{pointer:?}");
            let cursor = CursorProjection {
                frame,
                rect,
                pointer,
            };
            let first = ConstructionPoint {
                position: [0.; 3],
                normal: [0., 0., 1.],
            };
            let mut hit = ConstructionHit {
                point: ConstructionPoint {
                    position: end.to_array(),
                    ..first
                },
                inference: None,
                edge: None,
                region: None,
                object: None,
                source: Default::default(),
            };
            scene.extend_line(
                cursor,
                first,
                InferenceOptions::default(),
                &mut References::default(),
                &mut hit,
                &mut None,
            );
            hit.inference
        };
        assert!(matches!(
            infer(false, false, false, false, None),
            Some(Inference::Extension(_))
        ));
        assert!(matches!(
            infer(false, false, false, false, Some(0.)),
            Some(Inference::LinearCrossing(_))
        ));
        assert!(!matches!(
            infer(false, false, false, false, Some(0.00001)),
            Some(Inference::LinearCrossing(_))
        ));
        assert!(infer(true, false, false, false, None).is_none());
        assert!(infer(false, true, false, false, None).is_none());
        assert!(infer(false, false, true, false, None).is_none());
        assert!(infer(false, false, false, true, None).is_none());
    }
}
