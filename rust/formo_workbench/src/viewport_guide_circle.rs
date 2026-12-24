//! Analytic construction points from Qt's core/snap.py. Only the display
//! rim is tessellated. Snaps use the saved centre, plane and radius.
use super::*;

#[derive(Clone, Copy)]
struct Circle {
    c: Vec3,
    n: Vec3,
    r: f32,
}

impl Circle {
    fn from_guide(g: &Guide) -> Option<Self> {
        if !matches!(g.kind, GuideKind::Circle) {
            return None;
        }
        let r = g.radius.filter(|r| r.is_finite() && *r > 0.0)?;
        Some(Self {
            c: g.position.into(),
            n: g.direction()?,
            r,
        })
    }

    fn project(self, v: Vec3) -> Vec3 {
        v - self.n * v.dot(self.n)
    }

    fn quadrants(self, frame: Option<[[f32; 3]; 4]>) -> [Vec3; 4] {
        let (x, y) = frame.map_or((Vec3::X, Vec3::Y), |[_, x, y, _]| (x.into(), y.into()));
        let mut u = self.project(x);
        if u.length_squared() < 0.01 {
            u = self.project(y);
        }
        let u = u.normalize_or_zero() * self.r;
        let v = self.n.cross(u);
        [self.c + u, self.c - u, self.c + v, self.c - v]
    }

    // The middle of a chord and its in-plane unit direction determine
    // both ends. The repeated end of a zero-length chord is a tangency.
    fn chord(self, middle: Vec3, direction: Vec3) -> Option<[Vec3; 2]> {
        let h2 = self.r * self.r - middle.distance_squared(self.c);
        if h2 < -1e-6 * self.r * self.r {
            return None;
        }
        let span = direction * h2.max(0.0).sqrt();
        Some([middle + span, middle - span])
    }

    fn tangents(self, start: Vec3) -> Option<[Vec3; 2]> {
        let delta = self.project(start - self.c);
        let d = delta.length();
        if d < self.r {
            return None;
        }
        let u = delta / d;
        self.chord(self.c + u * (self.r * self.r / d), self.n.cross(u))
    }

    fn crossing(self, other: Self) -> Option<[Vec3; 2]> {
        let delta = other.c - self.c;
        let d = delta.length();
        if self.n.dot(other.n).abs() < 1.0 - 1e-6
            || d < 1e-12
            || self.n.dot(delta).abs() > 1e-6 * d.max(1.0)
        {
            return None;
        }
        let u = delta / d;
        let a = (d * d + self.r * self.r - other.r * other.r) / (2.0 * d);
        self.chord(self.c + u * a, self.n.cross(u))
    }

    fn line(self, origin: Vec3, dir: Vec3) -> Option<[Vec3; 2]> {
        let dir = dir.try_normalize()?;
        let delta = self.c - origin;
        let height = delta.dot(self.n);
        let slope = dir.dot(self.n);
        if slope.abs() > 1e-6 {
            // A non-coplanar line touches the rim only if its one plane
            // crossing is at exactly the correct distance from the centre.
            let p = origin + dir * (height / slope);
            return ((p.distance(self.c) - self.r).abs() <= 1e-6).then_some([p; 2]);
        }
        if height.abs() > 1e-6 {
            return None;
        }
        self.chord(origin + dir * delta.dot(dir), dir)
    }
}

impl Geometry {
    pub(super) fn circle_axis_intersections(
        &self,
        origin: Vec3,
        dir: Vec3,
        excluded: MovingGuides<'_>,
    ) -> impl Iterator<Item = Vec3> {
        self.guides
            .iter()
            .filter(move |g| !excluded.contains(g))
            .filter_map(Circle::from_guide)
            .filter_map(move |circle| circle.line(origin, dir))
            .flatten()
    }

    // Consider intersections with straight guides and guide circles in
    // the same distance/priority order, using the cursor's existing edge set.
    pub(super) fn guide_snap(
        &self,
        cursor: CursorProjection,
        plane: Option<ConstructionPoint>,
        tool: ViewportTool<'_>,
        options: InferenceOptions,
        edge: Option<&EdgeHit<'_>>,
        excluded: MovingGuides<'_>,
        segments: &[&Edge],
    ) -> Option<(Vec3, Inference)> {
        // Named points precede the sliding rim. Crossings beat midpoints,
        // and only a line drawn from a fixed point offers a tangent.
        let rank = |kind| match kind {
            Inference::Quadrant => 0,
            Inference::Intersection | Inference::LinearCrossing(_) => 1,
            Inference::Midpoint => 2,
            Inference::Tangent => 3,
            _ => 4,
        };
        let mut limit = edge.map_or((5, f32::INFINITY), |e| (rank(e.inference), e.distance));
        let mut best = None;
        let mut offer = |point, kind| {
            if !plane_matches(point, plane) {
                return;
            }
            let Some(pixel) = cursor.frame.screen(cursor.rect, point) else {
                return;
            };
            let d = pixel.distance(cursor.pointer);
            let radius = if matches!(kind, Inference::Intersection | Inference::LinearCrossing(_)) {
                EDGE_PICK_RADIUS
            } else {
                ENDPOINT_PICK_RADIUS
            };
            if d <= radius && (rank(kind), d) < limit && self.visible_at(cursor, point, pixel) {
                best = Some((point, kind));
                limit = (rank(kind), d);
            }
        };
        #[cfg(target_arch = "wasm32")]
        let _ = segments;
        #[cfg(not(target_arch = "wasm32"))]
        let mut lines = Vec::new();
        let mut near = Vec::new();
        for g in self.guides.iter().filter(|g| !excluded.contains(g)) {
            #[cfg(not(target_arch = "wasm32"))]
            if options.intersection
                && matches!(g.kind, GuideKind::Line)
                && let Some(direction) = g.direction
                && let Some(hit) = g.hit(cursor, self.bounds)
            {
                let line = formo_core::model::display::SnapLine::Guide {
                    point: g.position.map(f64::from),
                    direction: direction.map(f64::from),
                };
                lines.push((hit.distance, line));
                continue;
            }
            let Some(circle) = Circle::from_guide(g) else {
                continue;
            };
            if options.circle_center {
                for p in circle.quadrants(self.display_frame()) {
                    offer(p, Inference::Quadrant);
                }
                if let ViewportTool::Line { start: Some(a), .. } = tool
                    && let Some(points) = circle.tangents(a.position.into())
                {
                    for p in points {
                        offer(p, Inference::Tangent);
                    }
                }
            }
            if options.intersection && g.hit(cursor, self.bounds).is_some() {
                near.push(circle);
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if options.intersection {
            // Test original edges, then clip before offering a location.
            lines.sort_by(|a, b| a.0.total_cmp(&b.0));
            lines.truncate(super::MAX_CROSSING_CANDIDATES);
            let mut submit = |hit: [f64; 3]| {
                offer(
                    glam::DVec3::from(hit).as_vec3(),
                    Inference::LinearCrossing(hit),
                )
            };
            for (i, &(_, line)) in lines.iter().enumerate() {
                for &(_, other) in &lines[..i] {
                    if let Some(hit) = line.crossing(other) {
                        submit(hit);
                    }
                }
                for &edge in segments {
                    if let Some(hit) = line.crossing(self.snap_edge(edge))
                        && Self::within_clip(edge, hit)
                    {
                        submit(hit);
                    }
                }
            }
        }
        if near.is_empty() {
            return best;
        }
        for (i, circle) in near.iter().enumerate() {
            for other in &near[..i] {
                if let Some(points) = circle.crossing(*other) {
                    for p in points {
                        offer(p, Inference::Intersection);
                    }
                }
            }
        }
        let mut intersect = |a: Vec3, dir: Vec3, finite: bool| {
            for circle in &near {
                if let Some(points) = circle.line(a, dir) {
                    for p in points {
                        if !finite || (0.0..=dir.length_squared()).contains(&(p - a).dot(dir)) {
                            offer(p, Inference::Intersection);
                        }
                    }
                }
            }
        };
        for g in self.guides.iter().filter(|g| !excluded.contains(g)) {
            if matches!(g.kind, GuideKind::Line)
                && let Some(dir) = g.direction()
            {
                intersect(g.position.into(), dir, false);
            }
        }
        for edge in self.pick_edges(cursor, EdgePick::Construction(plane, options)) {
            let [a, b] = edge.points.map(Vec3::from_array);
            intersect(a, b - a, true);
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cursor(point: Vec3) -> CursorProjection {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000., 800.));
        let mut camera = Camera::default();
        camera.look_at(CubeFace::Top);
        let frame = camera.frame(rect, Bounds::default());
        let pointer = frame.screen(rect, point).unwrap() + Vec2::new(1.0, -1.0);
        CursorProjection {
            frame,
            rect,
            pointer,
        }
    }

    fn start(p: Vec3) -> ConstructionPoint {
        ConstructionPoint {
            position: p.to_array(),
            normal: Vec3::Z.to_array(),
        }
    }

    fn geometry(extra: &str, edges: &str) -> Geometry {
        Geometry::new(
            serde_json::from_str(&format!(
                r#"{{"triangles":[],"guides":[
            {{"kind":"circle","position":[0,0,0],"direction":[0,0,1],"radius":2}}{extra}
            ],"edges":[{edges}]}}"#
            ))
            .unwrap(),
        )
    }

    #[test]
    fn straight_guide_crossing_beats_sliding_and_excludes_a_moving_guide() {
        let p = Vec3::new(1., 1., 0.);
        let tool = ViewportTool::Circle(None);
        let a = r#",{"kind":"line","position":[1,8,0],"direction":[0,1,0]}"#;
        let b = r#",{"kind":"line","position":[20,1,0],"direction":[1,0,0]}"#;
        for (guides, edges, expected) in [
            (format!("{a}{b}"), "", true),
            (format!("{b}{a}"), "", true),
            (a.to_string(), r#"{"points":[[-2,1,0],[3,1,0]]}"#, true),
            (a.to_string(), r#"{"points":[[2,1,0],[3,1,0]]}"#, false),
            (
                a.to_string(),
                r#"{"points":[[-2,1,0.00001],[3,1,0.00001]]}"#,
                false,
            ),
            (
                format!(r#"{a},{{"kind":"line","position":[2,1,0.001],"direction":[1,0,0]}}"#),
                "",
                false,
            ),
        ] {
            let mut scene = geometry(&guides, edges);
            let query = |scene: &Geometry, options, excluded| {
                scene
                    .construction_excluding(cursor(p), tool, options, excluded, None)
                    .and_then(|h| h.inference)
                    .and_then(|kind| {
                        if let Inference::LinearCrossing(world) = kind {
                            Some(world)
                        } else {
                            None
                        }
                    })
            };
            let position = query(&scene, Default::default(), Default::default());
            assert_eq!(
                position,
                expected.then_some([1., 1., 0.]),
                "{guides} {edges}"
            );
            assert_eq!(
                query(
                    &scene,
                    InferenceOptions {
                        intersection: false,
                        ..Default::default()
                    },
                    Default::default()
                ),
                None
            );
            scene.guides[1].native_index = Some(7);
            assert_eq!(
                query(
                    &scene,
                    Default::default(),
                    MovingGuides {
                        direct: Some(7),
                        selected: None
                    }
                ),
                None
            );
        }
    }

    #[test]
    fn an_edge_endpoint_on_a_rim_beats_the_sliding_rim() {
        let scene = geometry("", r#"{"points":[[2,0,0],[3,0,0]]}"#);
        let hit = scene
            .construction(cursor(Vec3::X * 2.), ViewportTool::Circle(None))
            .unwrap();
        assert!(matches!(hit.inference, Some(Inference::Endpoint)));
        assert_eq!(hit.point.position, [2., 0., 0.]);
    }

    #[test]
    fn quadrants_and_tangents_respect_tool_and_inference_settings() {
        let scene = geometry("", "");
        let q = Vec3::X * 2.;
        let tool = ViewportTool::Line {
            outline: &[],
            divide: None,
            start: Some(start(Vec3::X * 5.)),
            close: None,
        };
        let hit = scene.construction(cursor(q), tool).unwrap();
        assert!(matches!(hit.inference, Some(Inference::Quadrant)));
        assert_eq!(Vec3::from(hit.point.position), q);
        let opts = InferenceOptions {
            circle_center: false,
            ..Default::default()
        };
        let hit = scene.construction_with(cursor(q), tool, opts).unwrap();
        assert!(matches!(hit.inference, Some(Inference::GuideLine)));
        for y in [-1., 1.] {
            let p = Vec3::new(0.8, y * 2. * 0.84_f32.sqrt(), 0.);
            let hit = scene.construction(cursor(p), tool).unwrap();
            assert!(matches!(hit.inference, Some(Inference::Tangent)));
            assert!(Vec3::from(hit.point.position).distance(p) < 1e-5);
            let rect = ViewportTool::Rectangle(Some(start(Vec3::X * 5.).into()));
            let hit = scene.construction(cursor(p), rect).unwrap();
            assert!(matches!(hit.inference, Some(Inference::GuideLine)));
        }
    }

    #[test]
    fn crossing_of_two_circles_beats_the_rim_and_survives_an_axis_lock() {
        let scene = geometry(
            r#",{"kind":"circle","position":[2,0,0],"direction":[0,0,-1],"radius":2}"#,
            "",
        );
        let a = Vec3::new(1., 3_f32.sqrt(), 0.);
        let b = Vec3::new(1., -3_f32.sqrt(), 0.);
        let tool = ViewportTool::Line {
            outline: &[],
            divide: None,
            start: Some(start(a)),
            close: None,
        };
        let hit = scene.construction(cursor(b), tool).unwrap();
        assert!(matches!(hit.inference, Some(Inference::Intersection)));
        assert!(Vec3::from(hit.point.position).distance(b) < 1e-5);
        let hit = scene.locked_point(cursor(b), start(a), None, ModelAxis::Y);
        assert!(matches!(hit.inference, Some(Inference::Intersection)));
        assert!(Vec3::from(hit.point.position).distance(b) < 1e-5);
        let opts = InferenceOptions {
            intersection: false,
            ..Default::default()
        };
        let hit = scene.construction_with(cursor(b), tool, opts).unwrap();
        assert!(matches!(hit.inference, Some(Inference::GuideLine)));
    }

    #[test]
    fn guide_lines_are_infinite_but_edges_and_offset_planes_do_not_extend() {
        let p = Vec3::new(1., 3_f32.sqrt(), 0.);
        for (guides, edges, expect) in [
            (
                r#",{"kind":"line","position":[1,8,0],"direction":[0,1,0]}"#,
                "",
                true,
            ),
            ("", r#"{"points":[[1,-3,0],[1,3,0]]}"#, true),
            ("", r#"{"points":[[1,-3,0],[1,0,0]]}"#, false),
            ("", r#"{"points":[[1,-3,1],[1,3,1]]}"#, false),
            (
                r#",{"kind":"circle","position":[2,0,1],"direction":[0,0,1],"radius":2}"#,
                "",
                false,
            ),
        ] {
            let scene = geometry(guides, edges);
            let hit = scene
                .construction(cursor(p), ViewportTool::Circle(None))
                .unwrap();
            assert_eq!(
                matches!(hit.inference, Some(Inference::Intersection)),
                expect
            );
            if expect {
                assert!(Vec3::from(hit.point.position).distance(p) < 1e-5);
            }
        }
    }
}
