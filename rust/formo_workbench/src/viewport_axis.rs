use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ModelAxis {
    X,
    Y,
    Z,
}

impl ModelAxis {
    pub(crate) fn direction(self) -> Vec3 {
        match self {
            Self::X => Vec3::X,
            Self::Y => Vec3::Y,
            Self::Z => Vec3::Z,
        }
    }
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::X => "X",
            Self::Y => "Y",
            Self::Z => "Z",
        }
    }
    pub(super) fn color(self) -> Color32 {
        match self {
            Self::X => Color32::from_rgb(176, 55, 48),
            Self::Y => Color32::from_rgb(51, 127, 68),
            Self::Z => Color32::from_rgb(61, 101, 172),
        }
    }
}

// Parameter on the edge's infinite line where it meets the locked axis.
// The perpendicular component rejects both parallel and skew lines.
pub(super) fn crossing(origin: Vec3, axis: Vec3, a: Vec3, b: Vec3) -> Option<f32> {
    let edge = b - a;
    let perp = edge - axis * edge.dot(axis);
    let t = (origin - a).dot(perp) / perp.length_squared();
    let offset = a + t * edge - origin;
    (t.is_finite() && (offset - axis * offset.dot(axis)).length_squared() <= 1e-6).then_some(t)
}

impl Geometry {
    #[cfg(test)]
    pub(super) fn locked_point(
        &self,
        cursor: CursorProjection,
        start: ConstructionPoint,
        close: Option<[f32; 3]>,
        axis: ModelAxis,
    ) -> ConstructionHit<'_> {
        self.locked_point_with(cursor, start, close, axis, InferenceOptions::default())
    }

    pub(super) fn locked_point_with(
        &self,
        cursor: CursorProjection,
        start: ConstructionPoint,
        close: Option<[f32; 3]>,
        axis: ModelAxis,
        options: InferenceOptions,
    ) -> ConstructionHit<'_> {
        self.direction_point_with(cursor, start, close, axis.direction(), options)
    }

    /// Constrain to a world direction, including a non-axial edge normal.
    /// Only give a cardinal label to an actual world-axis constraint.
    pub(super) fn direction_point_with(
        &self,
        cursor: CursorProjection,
        start: ConstructionPoint,
        close: Option<[f32; 3]>,
        dir: Vec3,
        options: InferenceOptions,
    ) -> ConstructionHit<'_> {
        let origin = Vec3::from_array(start.position);
        let foot = |v: Vec3| origin + dir * (v - origin).dot(dir);
        let distance = |v| {
            cursor
                .frame
                .screen(cursor.rect, v)
                .map_or(f32::INFINITY, |p| p.distance(cursor.pointer))
        };
        let make = |v: Vec3, inference| ConstructionHit {
            source: Default::default(),
            region: None,
            point: ConstructionPoint {
                position: foot(v).to_array(),
                ..start
            },
            inference,
            edge: None,
            object: None,
        };
        if let Some(p) = close.map(Vec3::from_array)
            && p.distance_squared(foot(p)) < 1e-8
            && distance(p) <= ENDPOINT_PICK_RADIUS
        {
            return make(p, Some(Inference::Close));
        }
        let mut candidates = Vec::new();
        let mut reference = |p: Vec3, endpoint: bool| {
            let projection = foot(p);
            let on_axis = projection.distance_squared(p) < 1e-8;
            let d = distance(p);
            if on_axis && endpoint && d <= ENDPOINT_PICK_RADIUS {
                candidates.push((0u8, d, p, p, Inference::Endpoint));
            } else if !on_axis {
                let d = d.min(distance(projection));
                if d <= ENDPOINT_PICK_RADIUS {
                    candidates.push((2, d, p, projection, Inference::FromPoint(p)));
                }
            }
        };
        if options.origin {
            reference(Vec3::ZERO, false);
        }
        for edge in self
            .line_segments
            .iter()
            .filter(|e| !e.outside && !e.decorative && !e.soft)
        {
            let [a, b] = edge.points.map(Vec3::from_array);
            if options.endpoint {
                for p in [a, b] {
                    reference(p, true);
                }
            }
            if options.midpoint {
                reference(a.midpoint(b), false);
            }
        }
        for edge in self
            .line_segments
            .iter()
            .filter(|e| options.intersection && !e.outside && !e.decorative && !e.soft)
        {
            let [a, b] = edge.points.map(Vec3::from_array);
            if let Some(t) = crossing(origin, dir, a, b).filter(|t| (0.0..=1.0).contains(t)) {
                let p = a.lerp(b, t);
                let d = distance(p);
                if d <= ENDPOINT_PICK_RADIUS {
                    candidates.push((1, d, p, p, Inference::Intersection));
                }
            }
        }
        if options.intersection {
            for p in self.circle_axis_intersections(origin, dir) {
                let d = distance(p);
                if d <= ENDPOINT_PICK_RADIUS {
                    candidates.push((1, d, p, p, Inference::Intersection));
                }
            }
        }
        candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
        for (_, _, reference, target, inference) in candidates {
            if cursor
                .frame
                .screen(cursor.rect, reference)
                .is_some_and(|pixel| self.visible_at(cursor, reference, pixel))
            {
                return make(target, Some(inference));
            }
        }
        if let Some(hit) = self.edge_at(cursor, EdgePick::Construction(None, options)) {
            let [a, b] = hit.edge.points.map(Vec3::from_array);
            if options.intersection
                && let Some(t) = crossing(origin, dir, a, b)
            {
                return make(a.lerp(b, t), Some(Inference::Intersection));
            }
            return make(hit.point, Some(Inference::FromPoint(hit.point)));
        }
        if let Some(surface) = self.surface(cursor.ray()) {
            let normal = Vec3::from_array(surface.point.normal);
            let denominator = dir.dot(normal);
            if denominator.abs() > 1e-5 {
                let t =
                    (Vec3::from_array(surface.point.position) - origin).dot(normal) / denominator;
                if cursor.frame.screen(cursor.rect, origin + dir * t).is_some() {
                    return make(origin + dir * t, Some(Inference::Face));
                }
            }
        }
        // In perspective, first drop the pointer onto the projected axis:
        // moving sideways across the same screen station must not change length.
        let step = (origin.distance(cursor.frame.eye_position) * 0.25).max(0.001);
        let screen = |p| cursor.frame.screen(cursor.rect, p);
        let pixel = screen(origin)
            .zip(screen(origin + dir * step))
            .and_then(|(a, b)| {
                let ab = b - a;
                (ab.length_sq() > 1.0)
                    .then(|| a + ab * ((cursor.pointer - a).dot(ab) / ab.length_sq()))
            })
            .unwrap_or(cursor.pointer);
        let ray = cursor.frame.ray(cursor.rect, pixel);
        let t = ray
            .axis_distance(origin, dir)
            .unwrap_or_else(|| (ray.origin - origin).dot(dir));
        let axis = [ModelAxis::X, ModelAxis::Y, ModelAxis::Z]
            .into_iter()
            .find(|a| dir.abs() == a.direction());
        make(origin + dir * t, axis.map(Inference::Axis))
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_prefers_real_points_then_crossings_and_projected_references() {
        let scene: RenderScene = serde_json::from_value(serde_json::json!({
          "edges":[{"points":[[-2,0,0],[-2,2,0]]},{"points":[[1,-1,0],[1,2,0]]},{"points":[[3,2,0],[4,2,0]]}],
          "triangles":[]
        })).unwrap();
        let geometry = Geometry::new(scene);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(900., 600.));
        let mut camera = Camera::default();
        camera.look_at(CubeFace::Top);
        let frame = camera.frame(rect, geometry.bounds);
        let start = ConstructionPoint {
            position: [0.; 3],
            normal: Vec3::Z.to_array(),
        };
        let snap = |x, y, close| {
            let pointer = frame.screen(rect, Vec3::new(x, y, 0.)).unwrap();
            geometry.locked_point(
                CursorProjection {
                    frame,
                    rect,
                    pointer,
                },
                start,
                close,
                ModelAxis::X,
            )
        };
        let endpoint = snap(-2., 0., None);
        assert!(matches!(endpoint.inference, Some(Inference::Endpoint)));
        assert_eq!(endpoint.point.position, [-2., 0., 0.]);
        assert!(matches!(
            snap(-2., 0., Some([-2., 0., 0.])).inference,
            Some(Inference::Close)
        ));
        let crossing = snap(1., 0., None);
        assert!(matches!(crossing.inference, Some(Inference::Intersection)));
        assert_eq!(crossing.point.position, [1., 0., 0.]);
        let projected = snap(3.5, 2., Some([3.5, 2., 0.]));
        assert!(matches!(projected.inference, Some(Inference::FromPoint(_))));
        assert_eq!(projected.point.position, [3.5, 0., 0.]);
    }
}
