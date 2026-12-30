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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum LineInference {
    #[default]
    All,
    Off,
    Relative,
}

impl LineInference {
    pub(crate) fn next(self) -> Self {
        match self {
            Self::All => Self::Off,
            Self::Off => Self::Relative,
            Self::Relative => Self::All,
        }
    }
}

// A locked edge supplies a world direction, never an editable edge handle.
// Down is resolved against this frame's hit. Shift freezes the inference
// shown immediately before the key press, even if the pointer has moved.
#[derive(Clone, Copy)]
pub(super) enum LineLock {
    Parallel(Vec3),
    Perpendicular(Vec3),
    Held(Vec3, Inference),
}

impl LineLock {
    fn direction(self) -> Vec3 {
        match self {
            Self::Parallel(dir) | Self::Perpendicular(dir) | Self::Held(dir, _) => dir,
        }
    }

    fn mark(self) -> Inference {
        match self {
            Self::Parallel(_) => Inference::Parallel,
            Self::Perpendicular(_) => Inference::Perpendicular,
            Self::Held(_, mark) => mark,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct LineLocks {
    active: Option<LineLock>,
    pub(super) inferred: Option<LineLock>,
    shift: bool,
    capture: bool,
}

impl LineLocks {
    pub(crate) fn direction(self) -> Option<Vec3> {
        self.active.map(LineLock::direction)
    }

    pub(crate) fn has_start_reference(self) -> bool {
        matches!(
            self.active.or(self.inferred),
            Some(LineLock::Held(_, Inference::FromPoint(_)))
        )
    }

    pub(super) fn mark(self) -> Option<Inference> {
        self.active.map(LineLock::mark)
    }

    pub(crate) fn label(self, chinese: bool) -> Option<&'static str> {
        Some(match (self.active?, chinese) {
            (LineLock::Parallel(_), true) => "已锁平行。↓ 改锁垂直，Esc 解锁。",
            (LineLock::Parallel(_), false) => {
                "Parallel locked. Down for perpendicular. Esc unlocks."
            }
            (LineLock::Perpendicular(_), true) => "已锁垂直。↓ 或 Esc 解锁。",
            (LineLock::Perpendicular(_), false) => "Perpendicular locked. Down or Esc unlocks.",
            (LineLock::Held(..), true) => "方向已锁定。松开 Shift 解锁。",
            (LineLock::Held(..), false) => "Direction locked. Release Shift to unlock.",
        })
    }

    pub(crate) fn release(&mut self) -> bool {
        self.inferred = None;
        self.capture = false;
        self.active.take().is_some()
    }

    pub(crate) fn release_held(&mut self) {
        self.inferred = None;
        self.capture = false;
        if matches!(self.active, Some(LineLock::Held(..))) {
            self.active = None;
        }
    }

    pub(crate) fn begin_frame(&mut self, shift: bool, enabled: bool) {
        if enabled && shift && !self.shift && self.active.is_none() {
            self.active = self.inferred;
        }
        if !shift || !enabled {
            self.release_held();
        }
        self.shift = shift;
        self.inferred = None;
        self.capture = false;
    }

    pub(crate) fn down(&mut self, normal: [f32; 3]) {
        match self.active {
            Some(LineLock::Parallel(edge)) => {
                self.active = Vec3::from(normal)
                    .cross(edge)
                    .try_normalize()
                    .map(LineLock::Perpendicular);
            }
            Some(LineLock::Perpendicular(_)) => self.active = None,
            _ => self.capture = true,
        }
    }

    pub(super) fn capture_edge(
        &mut self,
        scene: &Geometry,
        hit: ConstructionHit<'_>,
        normal: Vec3,
        planar: bool,
    ) {
        if !std::mem::take(&mut self.capture) {
            return;
        }
        if let Some(edge) = hit.source.edge
            && matches!(hit.inference, Some(Inference::Edge | Inference::Midpoint))
        {
            let [a, b] = scene.pick_edge(edge);
            if let Some(dir) = (b - a).try_normalize()
                && (!planar || normal.as_dvec3().dot(dir).abs() <= 1e-7)
            {
                self.active = Some(LineLock::Parallel(dir.as_vec3().normalize()));
            }
        }
    }
}

pub(super) const RELATIVE_INK: Color32 = Color32::from_rgb(176, 54, 154);

// Use a vertical plane through the grabbed point except near the poles.
// Only free movement uses this fallback. A 3D point snap keeps its depth.
pub(super) fn move_plane(frame: Frame, start: ConstructionPoint) -> ConstructionPoint {
    let heading = frame.eye * Vec3::new(1., 1., 0.);
    let normal = if heading.length() >= 15_f32.to_radians().sin() {
        heading.normalize()
    } else {
        Vec3::Z
    };
    ConstructionPoint {
        normal: normal.to_array(),
        ..start
    }
}

// Score in screen space so a foreshortened direction still follows the
// pointer. The angular tolerance keeps long, nearly aligned strokes usable.
fn magnet_error(
    cursor: CursorProjection,
    start: Pos2,
    a: glam::DVec3,
    delta: glam::DVec3,
    dir: glam::DVec3,
    degrees: f64,
) -> Option<f32> {
    let screen = cursor
        .frame
        .screen(cursor.rect, (a + dir * delta.length().max(0.01)).as_vec3())?;
    let line = screen - start;
    if line.length_sq() <= 1. {
        return None;
    }
    let pixels = (cursor.pointer - start)
        .dot(line.normalized().rot90())
        .abs();
    (pixels <= ENDPOINT_PICK_RADIUS
        || delta.normalize_or_zero().dot(dir).abs() >= degrees.to_radians().cos())
    .then_some(pixels)
}

fn projected_magnet(
    cursor: CursorProjection,
    start: Pos2,
    a: glam::DVec3,
    delta: glam::DVec3,
    dir: glam::DVec3,
    in_plane: bool,
    degrees: f64,
) -> Option<(f32, glam::DVec3)> {
    let error = magnet_error(cursor, start, a, delta, dir, degrees)?;
    let distance = if in_plane {
        dir.dot(delta)
    } else {
        f64::from(cursor.ray().axis_distance(a.as_vec3(), dir.as_vec3())?)
    };
    // An almost end-on axis can put the end far behind the scene.
    let end = a + dir * distance;
    (distance.abs() <= 5. * delta.length()
        && cursor.frame.screen(cursor.rect, end.as_vec3()).is_some())
    .then_some((error, end))
}

#[derive(Clone, Copy)]
pub(super) enum AxisMagnet {
    Move,
    #[cfg(not(target_arch = "wasm32"))]
    Tape,
    #[cfg(not(target_arch = "wasm32"))]
    Shape,
}

impl Geometry {
    // Only the visible portion of a rendered axis is a possible source.
    // This supplies a location and (for Tape) a direction, never a model edge.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn axis_source(
        &self,
        cursor: CursorProjection,
        tool: ViewportTool<'_>,
        hit: &mut ConstructionHit<'_>,
    ) {
        let tape = matches!(
            tool,
            ViewportTool::Tape { start: None, .. } | ViewportTool::Tape { end: Some(_), .. }
        );
        if !tape
            && !matches!(
                tool,
                ViewportTool::Line {
                    start: None,
                    divide: None,
                    ..
                } | ViewportTool::Rectangle(None)
                    | ViewportTool::Circle(None)
                    | ViewportTool::GuideCircle(None)
                    | ViewportTool::Polygon { center: None, .. }
                    | ViewportTool::Arc { start: None, .. }
                    | ViewportTool::Sketch {
                        mode: SketchMode::TwoPointArc | SketchMode::CenterArc | SketchMode::Pie,
                        start: None,
                        ..
                    }
            )
        {
            return;
        }
        if hit.inference.is_some() && !(tape && matches!(hit.inference, Some(Inference::Face))) {
            return;
        }
        let nearest = [ModelAxis::X, ModelAxis::Y, ModelAxis::Z]
            .into_iter()
            .zip(self.axes.chunks_exact(2))
            .filter_map(|(axis, vertices)| {
                let points = [vertices[0].point, vertices[1].point];
                let segment = points.map(Vec3::from);
                let (point, pixel) = cursor.nearest_on_segment(segment)?;
                let error = pixel.distance(cursor.pointer);
                if error > EDGE_PICK_RADIUS || !cursor.rect.contains(pixel) {
                    return None;
                }
                let dir = (segment[1] - segment[0]).try_normalize()?;
                let project = |p| cursor.frame.screen(cursor.rect, p);
                if project(point - 0.25 * dir)?.distance(project(point + 0.25 * dir)?) < 0.5
                    || !self.visible_at(cursor, point, pixel)
                {
                    return None;
                }
                Some((error, axis, point, points))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, axis, p, points)) = nearest {
            hit.point.position = p.to_array();
            hit.inference = Some(Inference::OnAxis(axis));
            hit.source = Default::default();
            hit.region = None;
            hit.object = None;
            hit.edge = tape.then_some(points);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn tape_end(
        &self,
        cursor: CursorProjection,
        start: [f32; 3],
        hit: &mut ConstructionHit<'_>,
        magnet: bool,
    ) {
        if !matches!(hit.inference, None | Some(Inference::Face)) {
            return;
        }
        let origin = Vec3::from(start);
        let normal = Vec3::from(hit.point.normal);
        let face = hit.inference.is_some();
        // Keep a real face hit on its support. In empty space the fallback
        // plane follows the first point, including in elevation views.
        if face {
            if !plane_matches(origin, Some(hit.point)) {
                return;
            }
        } else if let Some(p) = cursor.ray().plane(origin, normal) {
            hit.point.position = p.to_array();
        }
        if !magnet {
            return;
        }
        let mut candidate = *hit;
        candidate.inference = None;
        self.axis_end(
            cursor,
            ConstructionPoint {
                position: start,
                normal: hit.point.normal,
            },
            &mut candidate,
            AxisMagnet::Tape,
        );
        if candidate.inference.is_none() {
            return;
        }
        let end = Vec3::from(candidate.point.position);
        if face && !plane_matches(end, Some(hit.point)) {
            return;
        }
        if cursor
            .frame
            .screen(cursor.rect, end)
            .is_some_and(|pixel| self.visible_at(cursor, end, pixel))
        {
            *hit = candidate;
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn shape_end(
        &self,
        cursor: CursorProjection,
        tool: ViewportTool<'_>,
        hit: &mut ConstructionHit<'_>,
    ) {
        if let ViewportTool::Sketch {
            mode: SketchMode::TwoPointArc,
            start: Some(start),
            second: Some(end),
            ..
        } = tool
        {
            // Keep explicit point and edge picks. Measure the correction in
            // screen space so zoom and foreshortening don't widen the band.
            if !matches!(hit.inference, None | Some(Inference::Face)) {
                return;
            }
            let point = Vec3::from(hit.point.position);
            let chord = crate::sketch::ArcChord::new(start, Vec3::from(end).as_dvec3());
            let Some((target, baseline)) = chord.half_circle_handle(point) else {
                return;
            };
            let project = |p| cursor.frame.screen(cursor.rect, p);
            let (Some(pixel), Some(base)) = (project(target), project(baseline)) else {
                return;
            };
            const SNAP: f32 = 8.;
            if pixel.distance(cursor.pointer) <= SNAP
                && pixel.distance(base) > SNAP * 2.
                && cursor.rect.contains(pixel)
                && self.visible_at(cursor, target, pixel)
            {
                hit.point.position = target.to_array();
                hit.inference = Some(Inference::HalfCircle);
                hit.source = Default::default();
                hit.region = None;
                hit.object = None;
                hit.edge = None;
            }
            return;
        }
        let start = match tool {
            ViewportTool::Circle(Some(start))
            | ViewportTool::GuideCircle(Some(start))
            | ViewportTool::Polygon {
                center: Some(start),
                ..
            }
            | ViewportTool::Arc {
                start: Some(start), ..
            }
            | ViewportTool::Sketch {
                mode: SketchMode::CenterArc | SketchMode::Pie,
                start: Some(start),
                ..
            } => start,
            // Bulge and width are measured across the base. Snapping
            // those handles back onto the base can erase a shallow shape.
            ViewportTool::Sketch {
                mode: SketchMode::TwoPointArc | SketchMode::RotatedRectangle,
                start: Some(start),
                second: None,
                ..
            } => {
                if matches!(
                    tool,
                    ViewportTool::Sketch {
                        mode: SketchMode::RotatedRectangle,
                        ..
                    }
                ) && dial::near_ticks(cursor, start.position.into())
                {
                    return;
                }
                start
            }
            _ => return,
        };
        if hit.inference.is_some() {
            return;
        }
        let mut candidate = *hit;
        self.axis_end(cursor, start, &mut candidate, AxisMagnet::Shape);
        if candidate.inference.is_none() {
            return;
        }
        let end = Vec3::from(candidate.point.position);
        if !plane_matches(end, Some(start)) {
            return;
        }
        // Keep the side picked by the cursor. A collinear third point
        // loses the through arc or makes a sweep's sign ambiguous.
        if let ViewportTool::Arc {
            through: Some(arm), ..
        }
        | ViewportTool::Sketch {
            second: Some(arm), ..
        } = tool
        {
            let a = Vec3::from(start.position);
            let side = Vec3::from(start.normal).cross(Vec3::from(arm) - a);
            let raw = side.dot(Vec3::from(hit.point.position) - a);
            if raw * side.dot(end - a) <= 0. {
                return;
            }
        }
        if cursor
            .frame
            .screen(cursor.rect, end)
            .is_some_and(|pixel| cursor.rect.contains(pixel) && self.visible_at(cursor, end, pixel))
        {
            *hit = candidate;
        }
    }

    // Compare candidates on the same projected axes as Line. End-on
    // and runaway directions are skipped.
    pub(super) fn axis_end(
        &self,
        cursor: CursorProjection,
        plane: ConstructionPoint,
        hit: &mut ConstructionHit<'_>,
        mode: AxisMagnet,
    ) {
        let degrees = if matches!(mode, AxisMagnet::Move) {
            15.
        } else {
            3.
        };
        if hit.inference.is_some() {
            return;
        }
        let a = Vec3::from(plane.position).as_dvec3();
        let Some(start) = cursor.frame.screen(cursor.rect, a.as_vec3()) else {
            return;
        };
        if start.distance(cursor.pointer) <= ENDPOINT_PICK_RADIUS {
            return;
        }
        let delta = Vec3::from(hit.point.position).as_dvec3() - a;
        let normal = Vec3::from(plane.normal).as_dvec3();
        let selected = [ModelAxis::X, ModelAxis::Y, ModelAxis::Z]
            .into_iter()
            .filter_map(|axis| {
                let dir = self.drawing_direction(axis);
                #[cfg(not(target_arch = "wasm32"))]
                let dir = if matches!(mode, AxisMagnet::Shape) {
                    let normal = normal.try_normalize()?;
                    let height = dir.dot(normal);
                    if height.abs() > 1e-7 {
                        return None;
                    }
                    (dir - normal * height).try_normalize()?
                } else {
                    dir
                };
                let (error, end) = projected_magnet(
                    cursor,
                    start,
                    a,
                    delta,
                    dir,
                    dir.dot(normal).abs() <= 1e-7,
                    degrees,
                )?;
                Some((error, axis, end))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, axis, end)) = selected {
            hit.point.position = end.as_vec3().to_array();
            hit.inference = Some(Inference::Axis(axis));
        }
    }

    pub(super) fn line_end(
        &self,
        cursor: CursorProjection,
        first: ConstructionPoint,
        planar: bool,
        mode: LineInference,
        reference: &mut Option<glam::DVec3>,
        face_direction: Option<glam::DVec3>,
        hit: &mut ConstructionHit<'_>,
    ) -> Option<LineLock> {
        if let Some(edge) = hit.source.edge
            && matches!(hit.inference, Some(Inference::Edge | Inference::Midpoint))
        {
            let [a, b] = self.pick_edge(edge);
            *reference = (b - a).try_normalize();
        }
        if mode == LineInference::Off || hit.inference.is_some() {
            return None;
        }
        let a = Vec3::from(first.position).as_dvec3();
        let start = cursor.frame.screen(cursor.rect, a.as_vec3())?;
        if start.distance(cursor.pointer) <= ENDPOINT_PICK_RADIUS {
            return None;
        }
        let delta = Vec3::from(hit.point.position).as_dvec3() - a;
        let normal = Vec3::from(first.normal).as_dvec3().normalize_or_zero();
        let axes = [ModelAxis::X, ModelAxis::Y, ModelAxis::Z]
            .into_iter()
            .filter(|_| mode == LineInference::All)
            .map(|axis| (Inference::Axis(axis), self.drawing_direction(axis)));
        let relative = reference.iter().flat_map(|&dir| {
            std::iter::once((Inference::Parallel, dir)).chain(
                normal
                    .cross(dir)
                    .try_normalize()
                    .map(|perp| (Inference::Perpendicular, perp)),
            )
        });
        let best = axes
            .chain(relative)
            .chain(face_direction.map(|dir| (Inference::FaceNormal, dir)))
            .filter_map(|(kind, dir)| {
                let in_plane = dir.dot(normal).abs() <= 1e-7;
                if planar && !in_plane {
                    return None;
                }
                let (error, end) = projected_magnet(cursor, start, a, delta, dir, in_plane, 3.)?;
                Some((error, kind, end, dir))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let (_, kind, end, dir) = best?;
        hit.point.position = end.as_vec3().to_array();
        hit.inference = Some(kind);
        Some(LineLock::Held(dir.as_vec3().normalize(), kind))
    }

    // Only a fixed dimension projects a snapped endpoint to the principal
    // view plane. Leaders share its magnet, preserving explicit snap depth.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn annotation_end(
        &self,
        cursor: CursorProjection,
        tool: ViewportTool<'_>,
        end: &mut PlaneAnchor,
        hit: &mut ConstructionHit<'_>,
        magnet: bool,
    ) {
        use glam::DVec3;
        let (first, fixed) = match tool {
            ViewportTool::Dimension {
                fixed_start: Some(first),
                b: None,
                ..
            } => (first, true),
            ViewportTool::TextLabel {
                anchor: Some(first),
            } => (first, false),
            _ => return,
        };
        let a = DVec3::from(first);
        let p = DVec3::from(end.position);
        let axes = [ModelAxis::X, ModelAxis::Y, ModelAxis::Z];
        let view = cursor
            .frame
            .right
            .cross(cursor.frame.up)
            .normalize_or_zero()
            .as_dvec3();
        let front = axes
            .into_iter()
            .find(|&axis| self.drawing_direction(axis).dot(view).abs() >= 0.97);
        let project = |point: DVec3| match front {
            Some(axis) => {
                let n = self.drawing_direction(axis);
                point - n * n.dot(point - a)
            }
            None => point,
        };
        let mut target = if fixed { project(p) } else { p };
        // Prefer a visible geometric snap over the magnetic axis. Free
        // points and faces can instead use the nearest projected axis.
        if magnet
            && matches!(hit.inference, None | Some(Inference::Face))
            && let Some(start) = cursor.frame.screen(cursor.rect, a.as_vec3())
            && start.distance(cursor.pointer) > ENDPOINT_PICK_RADIUS
        {
            let delta = target - a;
            let along = |axis| {
                let dir = self.drawing_direction(axis);
                magnet_error(cursor, start, a, delta, dir, 3.).map(|pixels| (pixels, axis, dir))
            };
            if let Some((_, axis, dir)) = axes
                .into_iter()
                .filter(|axis| Some(*axis) != front)
                .filter_map(along)
                .min_by(|a, b| a.0.total_cmp(&b.0))
            {
                let on_axis = if front.is_some() {
                    a + dir * dir.dot(delta)
                } else {
                    let t = cursor.ray().axis_distance(a.as_vec3(), dir.as_vec3());
                    a + dir * t.map_or_else(|| dir.dot(delta), f64::from)
                };
                target = on_axis;
                hit.inference = Some(Inference::Axis(axis));
            }
        }
        if target != p && !matches!(hit.inference, Some(Inference::Axis(_))) {
            hit.inference = Some(Inference::FromPoint(p.as_vec3()));
        }
        end.position = target.to_array();
        hit.point.position = end.display().position;
    }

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

    pub(super) fn drawing_direction(&self, axis: ModelAxis) -> glam::DVec3 {
        self.drawing_frame.map_or_else(
            || axis.direction().as_dvec3(),
            |[_, x, y, z]| {
                glam::DVec3::from(match axis {
                    ModelAxis::X => x,
                    ModelAxis::Y => y,
                    ModelAxis::Z => z,
                })
            },
        )
    }

    pub(super) fn locked_point_with(
        &self,
        cursor: CursorProjection,
        start: ConstructionPoint,
        close: Option<[f32; 3]>,
        axis: ModelAxis,
        options: InferenceOptions,
    ) -> ConstructionHit<'_> {
        self.direction_point_with(
            cursor,
            start,
            close,
            self.drawing_direction(axis).as_vec3(),
            options,
            MovingGuides::default(),
        )
    }

    /// Constrain to a world direction, including a non-axial edge normal.
    /// Label only directions aligned with a drawing axis.
    pub(super) fn direction_point_with(
        &self,
        cursor: CursorProjection,
        start: ConstructionPoint,
        close: Option<[f32; 3]>,
        dir: Vec3,
        options: InferenceOptions,
        excluded: MovingGuides<'_>,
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
        let reference = |candidates: &mut Vec<_>, p: Vec3, endpoint: bool| {
            let projection = foot(p);
            let on_axis = projection.distance_squared(p) < 1e-8;
            if on_axis && !endpoint {
                return;
            }
            let d = distance(p);
            if on_axis && d <= ENDPOINT_PICK_RADIUS {
                candidates.push((0u8, d, p, p, Inference::Endpoint));
            } else if !on_axis {
                let d = d.min(distance(projection));
                if d <= ENDPOINT_PICK_RADIUS {
                    candidates.push((2, d, p, projection, Inference::FromPoint(p)));
                }
            }
        };
        if options.origin {
            reference(&mut candidates, self.drawing_origin(), false);
        }
        let references = options.endpoint || options.midpoint;
        // Crossings have their own rank. Collecting them in the same pass
        // preserves wire order within each rank for the stable sort below.
        if references || options.intersection {
            for edge in self
                .line_segments
                .iter()
                .filter(|e| !e.decorative && !e.soft)
            {
                if references {
                    let snaps = self.edge_snap_points(edge, options.endpoint, options.midpoint);
                    for (point, kind) in snaps.into_iter().flatten() {
                        reference(&mut candidates, point, matches!(kind, Inference::Endpoint));
                    }
                }
                if options.intersection {
                    let [a, b] = edge.points.map(Vec3::from_array);
                    if let Some(t) = crossing(origin, dir, a, b).filter(|t| (0.0..=1.0).contains(t))
                    {
                        let p = a.lerp(b, t);
                        let d = distance(p);
                        if d <= ENDPOINT_PICK_RADIUS {
                            candidates.push((1, d, p, p, Inference::Intersection));
                        }
                    }
                }
            }
        }
        if options.intersection {
            for p in self.circle_axis_intersections(origin, dir, excluded) {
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
        if (references || options.intersection || options.edge)
            && let Some(hit) = self.edge_at(cursor, EdgePick::Reference(None, options))
        {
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
        self.project_to_direction(cursor, start, dir)
    }

    /// The starting support often remains under the pointer when dragging a
    /// vertex above a solid. Its intersection at the grip must not trap M.
    pub(super) fn move_axis_point(
        &self,
        cursor: CursorProjection,
        start: ConstructionPoint,
        axis: ModelAxis,
        options: InferenceOptions,
        excluded: MovingGuides<'_>,
    ) -> ConstructionHit<'_> {
        let dir = self.drawing_direction(axis).as_vec3();
        let snapped = self.direction_point_with(cursor, start, None, dir, options, excluded);
        let origin = Vec3::from_array(start.position);
        if matches!(snapped.inference, Some(Inference::Face | Inference::FromPoint(_) | Inference::Intersection))
            && origin.distance_squared(Vec3::from_array(snapped.point.position)) < 1e-8
            && cursor.ray().axis_distance(origin, dir).is_some()
            && let Some(base) = cursor.frame.screen(cursor.rect, origin)
            && base.distance(cursor.pointer) > ENDPOINT_PICK_RADIUS
        {
            let free = self.project_to_direction(cursor, start, dir);
            if cursor.frame.screen(cursor.rect, Vec3::from_array(free.point.position))
                .is_some_and(|p| p.distance(base) > ENDPOINT_PICK_RADIUS)
            {
                return free;
            }
        }
        snapped
    }

    fn project_to_direction(
        &self,
        cursor: CursorProjection,
        start: ConstructionPoint,
        dir: Vec3,
    ) -> ConstructionHit<'_> {
        let origin = Vec3::from_array(start.position);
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
            .find(|a| dir.dot(self.drawing_direction(*a).as_vec3()).abs() > 0.999999);
        ConstructionHit {
            source: Default::default(),
            region: None,
            point: ConstructionPoint {
                position: (origin + dir * t).to_array(),
                ..start
            },
            inference: axis.map(Inference::Axis),
            edge: None,
            object: None,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_magnet_preserves_a_sloped_inset_and_custom_axes() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(900., 600.));
        let mut camera = Camera::default();
        camera.look_at(CubeFace::Top);
        let mut geometry = Geometry::new(RenderScene::default());
        let frame = camera.frame(rect, geometry.bounds);
        let p = Vec3::new(2., 0.04, 2.);
        let cursor = CursorProjection {
            frame,
            rect,
            pointer: frame.screen(rect, p).unwrap(),
        };
        let x = glam::DVec3::new(1., 0., 1.).normalize();
        let y = glam::DVec3::Y;
        let z = x.cross(y);
        let first = ConstructionPoint {
            position: [0.; 3],
            normal: z.as_vec3().to_array(),
        };
        let mut hit = ConstructionHit {
            source: Default::default(),
            region: None,
            object: None,
            edge: None,
            inference: None,
            point: ConstructionPoint {
                position: p.to_array(),
                ..first
            },
        };
        let _ = geometry.line_end(
            cursor,
            first,
            true,
            LineInference::All,
            &mut None,
            None,
            &mut hit,
        );
        assert!(hit.inference.is_none());
        assert_eq!(hit.point.position, p.to_array());
        geometry.drawing_frame = Some([[0.; 3], x.to_array(), y.to_array(), z.to_array()]);
        let _ = geometry.line_end(
            cursor,
            first,
            true,
            LineInference::All,
            &mut None,
            None,
            &mut hit,
        );
        assert!(matches!(hit.inference, Some(Inference::Axis(ModelAxis::X))));
        assert_eq!(hit.point.position, [2., 0., 2.]);
    }

    #[test]
    fn segment_crossing_rechecks_plane_depth_visibility_and_soft_edges() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(900., 600.));
        let mut camera = Camera::default();
        camera.look_at(CubeFace::Top);
        let snap = |z: f32, cover: bool, ground: f32, soft: bool| {
            let mut scene = RenderScene::default();
            scene.edges = vec![
                Edge {
                    points: [[-1., 0., -1.], [3., 0., 3.]],
                    ..Default::default()
                },
                Edge {
                    points: [[0., -1., z], [0., 2., z]],
                    soft,
                    ..Default::default()
                },
            ];
            if cover {
                scene.triangles.push(Triangle {
                    points: [[-1., -1., 1.], [1., -1., 1.], [0., 1., 1.]],
                    ..Default::default()
                });
            }
            let geometry = Geometry::new(scene);
            let frame = camera.frame(rect, geometry.bounds);
            let pointer = frame.screen(rect, Vec3::ZERO).unwrap() + Vec2::new(2., 1.);
            let cursor = CursorProjection {
                frame,
                rect,
                pointer,
            };
            let plane = ConstructionPoint {
                position: [0., 0., ground],
                normal: Vec3::Z.to_array(),
            };
            geometry
                .edge_at(
                    cursor,
                    EdgePick::Construction(Some(plane), InferenceOptions::default()),
                )
                .is_some_and(|hit| matches!(hit.inference, Inference::LinearCrossing(_)))
        };
        assert!(snap(0., false, 0., false));
        assert!(!snap(0., true, 0., false));
        assert!(!snap(0., false, 0.01, false));
        assert!(!snap(0., false, 0., true));
        assert!(!snap(0.00001, false, 0., false));
    }

    #[test]
    fn segment_crossing_is_independent_of_length_order_and_direction() {
        let x = [[-1., 0., 0.], [3., 0., 0.]];
        let y = [[0., -1., 0.], [0., 2., 0.]];
        for pair in [[x, y], [y, x]] {
            for reverse in [false, true] {
                let mut segments = pair;
                if reverse {
                    segments[0].reverse();
                    segments[1].reverse();
                }
                let scene: RenderScene = serde_json::from_value(serde_json::json!({
                    "edges":segments.map(|points|serde_json::json!({"points":points})),
                    "triangles":[]
                }))
                .unwrap();
                let geometry = Geometry::new(scene);
                let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(900., 600.));
                let mut camera = Camera::default();
                camera.look_at(CubeFace::Top);
                let frame = camera.frame(rect, geometry.bounds);
                let hit = |p: Vec3, options| {
                    let pointer = frame.screen(rect, p).unwrap() + Vec2::new(1., 2.);
                    geometry
                        .edge_at(
                            CursorProjection {
                                frame,
                                rect,
                                pointer,
                            },
                            EdgePick::Construction(None, options),
                        )
                        .unwrap()
                };
                let point = hit(Vec3::ZERO, InferenceOptions::default());
                assert!(
                    matches!(point.inference, Inference::LinearCrossing(_)),
                    "{segments:?} {:?}",
                    point.point
                );
                assert!(point.point.length() < 1e-6);
                let off = InferenceOptions {
                    intersection: false,
                    ..Default::default()
                };
                assert!(matches!(hit(Vec3::ZERO, off).inference, Inference::Edge));
                assert!(matches!(
                    hit(Vec3::from(x[0]), Default::default()).inference,
                    Inference::Endpoint
                ));
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn lock_uses_original_edge_points_and_custom_origin_after_clipping() {
        use crate::native::{Job, Projects};
        use serde_json::json;

        let host = Projects::default();
        let doc = host.run(Job::New).unwrap();
        let request = serde_json::from_value(json!({
            "version":1,"action":"apply","unit":"m","base":doc.revision,
            "steps":[{"op":"build_mesh","mesh":{
                "points":[[0,1,0],[4,1,0]],"edges":[[0,1]],"faces":[]
            }}]
        }))
        .unwrap();
        let mut scene = host.run(Job::Command { session: doc.session, request }).unwrap().mesh.unwrap();
        scene.edges[0].points[0] = [1., 1., 0.];
        scene.edges[0].caps = Some([false, true]);
        scene.drawing_frame = Some([
            [3., 1., 0.],
            [1., 0., 0.],
            [0., 1., 0.],
            [0., 0., 1.],
        ]);
        let geometry = Geometry::new(scene);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(900., 600.));
        let mut camera = Camera::default();
        camera.look_at(CubeFace::Top);
        let frame = camera.frame(rect, geometry.bounds);
        let start = ConstructionPoint {
            position: [0., -1., 0.],
            normal: Vec3::Z.to_array(),
        };
        let snap = |x| {
            let pointer = frame.screen(rect, Vec3::new(x, -1., 0.)).unwrap();
            geometry.locked_point(CursorProjection { frame, rect, pointer }, start, None, ModelAxis::X)
        };
        // World origin, cut endpoint, and midpoint of the displayed segment.
        for x in [0., 1., 2.5] {
            assert!(matches!(snap(x).inference, Some(Inference::Axis(ModelAxis::X))), "x={x}");
        }
        // Original midpoint, drawing origin, and retained endpoint.
        for x in [2., 3., 4.] {
            let hit = snap(x + 0.01);
            assert!(matches!(hit.inference, Some(Inference::FromPoint(_))), "x={x}");
            assert_eq!(hit.point.position, [x, -1., 0.]);
        }
    }

    #[test]
    fn locked_direction_keeps_priority_and_visible_reference_order() {
        let mut scene = RenderScene::default();
        // The first crossing, the later endpoint and three midpoints all
        // project to x=1. The first midpoint is hidden by the triangle.
        for points in [
            [[1., -1., 0.], [1., 2., 0.]],
            [[1., 0., 0.], [1., 4., 0.]],
            [[1., 2., 0.], [1., 4., 0.]],
        ] {
            scene.edges.push(Edge {
                points,
                ..Default::default()
            });
        }
        scene.triangles.push(Triangle {
            points: [[0.8, 0.3, 1.], [1.2, 0.3, 1.], [1., 0.7, 1.]],
            ..Default::default()
        });
        let g = Geometry::new(scene);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(900., 600.));
        let mut camera = Camera::default();
        camera.look_at(CubeFace::Top);
        let frame = camera.frame(rect, g.bounds);
        let cursor = |point| CursorProjection {
            frame,
            rect,
            pointer: frame.screen(rect, point).unwrap(),
        };
        let start = ConstructionPoint {
            position: [0.; 3],
            normal: Vec3::Z.to_array(),
        };
        let pick = |options| {
            g.locked_point_with(cursor(Vec3::X), start, None, ModelAxis::X, options)
                .inference
                .unwrap()
        };
        let mut options = InferenceOptions::default();
        assert!(matches!(pick(options), Inference::Endpoint));
        options.endpoint = false;
        assert!(matches!(pick(options), Inference::Intersection));
        options.intersection = false;
        assert!(matches!(pick(options), Inference::FromPoint(p) if p == Vec3::new(1., 2., 0.)));
        options.midpoint = false;
        options.origin = false;
        options.circle_center = false;
        assert!(matches!(pick(options), Inference::FromPoint(_)));
        options.edge = false;
        assert!(matches!(pick(options), Inference::Axis(ModelAxis::X)));

        // Turning off wire references must leave a face under the pointer usable.
        let point = Vec3::new(1., 0.5, 1.);
        let grip = ConstructionPoint {
            position: [1., 0.5, 0.],
            ..start
        };
        let hit = g.locked_point_with(cursor(point), grip, None, ModelAxis::Z, options);
        assert!(matches!(hit.inference, Some(Inference::Face)));
        assert_eq!(hit.point.position, point.to_array());
        options.intersection = true;
        assert!(matches!(pick(options), Inference::Intersection));
    }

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
