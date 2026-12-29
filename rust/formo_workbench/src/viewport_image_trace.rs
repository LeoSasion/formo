//! A scan is a construction aid. Do not expose it to model picking or erasing.
use super::*;

// Keep the canonical upright plane in the shared scene. Each pane resolves
// its own camera for drawing, rectangular selection and ray tests.
fn facing_quad(corners: [[f32; 3]; 4], foot: f32, eye: Option<Vec3>, parallel: Vec3) -> [[f32; 3]; 4] {
    let [a, b, _, d] = corners.map(Vec3::from_array);
    let base = a + (b - a) * 0.5;
    let toward = eye.map_or(parallel, |eye| eye - base);
    let right = Vec3::Z.cross(toward).try_normalize().unwrap_or(Vec3::Y);
    let width = right * a.distance(b);
    let height = Vec3::Z * a.distance(d);
    let start = base - width * foot;
    [start, start + width, start + width + height, start + height].map(|v| v.to_array())
}

impl material::ReferenceImage {
    fn oriented(&self, corners: [[f32; 3]; 4], eye: Option<Vec3>, parallel: Vec3) -> Option<[[f32; 3]; 4]> {
        let Some(foot) = self.foot else { return Some(corners) };
        let quad = facing_quad(corners, foot, eye, parallel);
        #[cfg(not(target_arch = "wasm32"))]
        if self.cuts.as_ref().is_some_and(|cuts| quad.iter().any(|p| !cuts.contains(*p))) {
            return None;
        }
        Some(quad)
    }

    pub(super) fn displayed(&self, frame: Frame, corners: [[f32; 3]; 4]) -> Option<[[f32; 3]; 4]> {
        self.oriented(corners, frame.perspective.then_some(frame.eye_position), frame.eye)
    }
}

impl Viewport {
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn draw_figure_frame(&self, painter: &egui::Painter, origin: Vec3, size: [f32; 2], foot: f32, texture: Option<egui::TextureId>) {
        let frame = self.camera.frame(self.last_rect, self.geometry.bounds);
        let width = Vec3::X * size[0];
        let height = Vec3::Z * size[1];
        let a = origin - 0.5 * width;
        let plane = [a, a + width, a + width + height, a + height].map(|p| p.to_array());
        let [o, b, _, d] = facing_quad(plane, foot, frame.perspective.then_some(frame.eye_position), frame.eye).map(Vec3::from_array);
        if let Some(id) = texture
            && let [Some(a),Some(b),Some(c),Some(d)] = [o,b,b+d-o,d].map(|p| frame.screen(self.last_rect,p))
        {
            let mut mesh = egui::Mesh::with_texture(id);
            let tint = egui::Color32::from_white_alpha(200);
            for (point, (u,v)) in [a,b,c,d].into_iter().zip([(0.,1.),(1.,1.),(1.,0.),(0.,0.)]) {
                mesh.vertices.push(egui::epaint::Vertex {pos:point,uv:egui::pos2(u,v),color:tint});
            }
            mesh.indices.extend([0,1,2,0,2,3]);
            painter.with_clip_rect(self.last_rect).add(egui::Shape::mesh(mesh));
        }
        self.draw_reference_image_frame(painter, [o, b - o, d - o]);
    }
}

impl Geometry {
    pub(super) fn facing_preview(&self, frame: Frame, mut preview: Option<ImagePreview>) -> Option<ImagePreview> {
        if !self.has_figures { return preview; }
        for (i, image) in self.reference_images.iter().enumerate().filter(|(_, im)| im.foot.is_some()) {
            let rows = Arc::make_mut(preview.get_or_insert_with(Default::default));
            let plane = rows.get(&i).copied().unwrap_or(image.corners);
            // A section-cut figure has no triangles, including in drag previews.
            rows.insert(i, image.displayed(frame, plane).unwrap_or([[0.; 3]; 4]));
        }
        preview
    }

    pub(super) fn collect_image_borders(&mut self) {
        for image in self.reference_images.iter().filter(|im| im.snap) {
            for i in 0..4 {
                self.image_borders.push(Edge {
                    points: [image.corners[i], image.corners[(i + 1) % 4]],
                    ..Default::default()
                });
            }
        }
    }

    pub(super) fn image_hit(
        &self, ray: Ray, accept: impl Fn(&material::ReferenceImage) -> bool,
    ) -> Option<(f32, &material::ReferenceImage)> {
        // Match Qt's tie break: the last image drawn wins at equal depths.
        let mut closest = ray.limit;
        let mut hit = None;
        for image in self.reference_images.iter().filter(|im| accept(im)) {
            let Some(quad) = image.oriented(image.corners, ray.eye_position, -ray.direction) else { continue };
            let [a, b, c, d] = quad.map(Vec3::from_array);
            // Test the upright rectangle as one plane. Adjacent triangle tests
            // can both miss a pointer exactly on the internal diagonal.
            let depth = if image.foot.is_some() {
                let (u, v) = (b - a, d - a);
                let Some(hit) = ray.plane(a, u.cross(v).normalize_or_zero()) else { continue };
                let delta = hit - a;
                if [u, v].iter().any(|axis| {
                    let distance = delta.dot(axis.normalize_or_zero());
                    distance < -1e-6 || distance > axis.length() + 1e-6
                }) { continue; }
                Some((hit - ray.origin).dot(ray.direction))
            } else {
                ray.triangle([a, b, c]).or_else(|| ray.triangle([a, c, d]))
            };
            let Some(depth) = depth else {
                continue;
            };
            if depth <= closest {
                closest = depth;
                hit = Some((depth, image));
            }
        }
        hit
    }

    pub(super) fn front_image(
        &self, ray: Ray, face: Option<f32>, selectable_only: bool,
    ) -> Option<(f32, &material::ReferenceImage)> {
        // Coplanar faces take precedence over the underlay (Qt image_in_front_of).
        // Filter before choosing the nearest hit. A locked scan can also
        // cover another editable scan, while tracing still needs its plane.
        self.image_hit(ray, |_image| {
            #[cfg(not(target_arch = "wasm32"))]
            if selectable_only && _image.owner.is_none() && _image.source.as_ref().is_none_or(|r| r.locked) {
                return false;
            }
            #[cfg(target_arch = "wasm32")]
            let _ = selectable_only;
            true
        }).filter(|(depth, _)| {
            face.is_none_or(|d| *depth < d - 1e-4_f32.max(1e-5 * d.abs()))
        })
    }

    pub(super) fn picture_owner(&self, ray: Ray) -> Option<&str> {
        if !self.reference_images.iter().any(|image| image.owner.is_some()) { return None; }
        self.front_image(ray, self.first_hit(ray).map(|hit| hit.0), true)?.1.owner.as_deref()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn reference_under(&self, cursor: CursorProjection) -> Option<&material::ReferenceImage> {
        let ray = cursor.ray();
        let (depth, image) = self.front_image(ray, self.first_hit(ray).map(|hit| hit.0), true)?;
        image.source.as_ref()?;
        // A visible tracing edge takes precedence for either button and for
        // direct transforms. Compare at the snapped point on a tilted scan.
        if let Some(hit) = self.linked_hit(cursor, InferenceOptions::default())
            && hit.edge.is_some()
            && hit.object.is_some_and(|id| self.editable_sources.contains_key(id))
        {
            let [a, b, _, d] = image.corners.map(Vec3::from_array);
            let normal = (b - a).cross(d - a).normalize_or_zero();
            let offset = (Vec3::from_array(hit.point.position) - a).dot(normal);
            if offset * normal.dot(ray.direction).signum() <= 1e-4_f32.max(1e-5 * depth.abs()) {
                return None;
            }
        }
        Some(image)
    }

    pub(super) fn trace_surface(&self, ray: Ray) -> Option<ConstructionHit<'_>> {
        let face = self.surface_depth(ray);
        let Some((depth, image)) = self.front_image(ray, face.as_ref().map(|p| p.0), false) else {
            return face.map(|(_, hit)| hit);
        };
        if image.foot.is_some() { return face.map(|(_, hit)| hit); }
        let [a, b, _, d] = image.corners.map(Vec3::from_array);
        Some(ConstructionHit {
            source: Default::default(),
            region: None,
            point: ConstructionPoint {
                position: (ray.origin + ray.direction * depth).to_array(),
                normal: (b - a).cross(d - a).normalize_or_zero().to_array(),
            },
            inference: None,
            object: None,
            edge: None,
        })
    }
}

#[test]
fn face_me_per_view_preview_and_hit_keep_off_center_feet() {
    let mut scene: RenderScene = serde_json::from_str(
        r#"{"triangles":[],"edges":[],"reference_images":[{"texture":"t","opacity":1,
        "corners":[[-1,0,0],[1,0,0],[1,0,1],[-1,0,1]]}]}"#,
    ).unwrap();
    scene.reference_images[0].foot = Some(0.25);
    scene.reference_images[0].owner = Some("figure".into());
    let geometry = Geometry::new(scene);
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800., 500.));
    let mut camera = Camera::default();
    camera.target = Vec3::new(0.5, 0.5, 0.5);
    camera.home_distance = Some(6.);
    for parallel in [true,false] {
        camera.orthographic = parallel;
        for yaw in [-1.52, 0., 1.52, 3.1] {
            camera.yaw = yaw;
            let frame = camera.frame(rect, geometry.bounds);
            let vertices = geometry.facing_preview(frame, None).unwrap()[&0];
            let [a,b,c,d] = vertices.map(Vec3::from_array);
            assert!(a.lerp(b,0.25).length() < 1e-6);
            assert!((d-a-Vec3::Z).length() < 1e-6);
            let toward = if parallel { frame.eye } else { frame.eye_position };
            assert!((b-a).dot(toward).abs() < 1e-5);
            let hit = frame.screen(rect,a.lerp(c,0.68)).unwrap();
            assert_eq!(geometry.picture_owner(frame.ray(rect,hit)),Some("figure"),"parallel={parallel} yaw={yaw} hit={hit:?}");
            let ray = frame.ray(rect, hit);
            let center = a.lerp(c, 0.68);
            assert!(geometry.visible_along(ray, center - ray.direction * 0.1));
            assert!(!geometry.visible_along(ray, center + ray.direction * 0.1));
            let area = [a,b,c,d].into_iter().map(|p| frame.screen(rect,p).unwrap())
                .fold(Rect::NOTHING, |mut area, p| { area.extend_with(p); area }).expand(0.5);
            assert_eq!(geometry.box_select(frame, rect, area, false),["figure"]);
        }
    }
}

#[test]
fn scan_plane_is_traceable_but_image_edges_do_not_become_edit_targets() {
    let scene: RenderScene = serde_json::from_str(
        r#"{"triangles":[],"edges":[],"reference_images":[{"texture":"t","opacity":1,
        "snap":true,"corners":[[-2,-2,1],[2,-2,1],[2,2,1],[-2,2,1]]}]}"#,
    )
    .unwrap();
    let mut geometry = Geometry::new(scene);
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800., 500.));
    let mut camera = Camera::default();
    camera.look_at(CubeFace::Top);
    let frame = camera.frame(rect, Bounds::default());
    let cursor = |p| CursorProjection {
        frame,
        rect,
        pointer: frame.screen(rect, p).unwrap(),
    };
    let inside = cursor(Vec3::new(0.5, 0.5, 1.));
    let tool = ViewportTool::Rectangle(None);
    assert!((geometry.construction(inside, tool).unwrap().point.position[2] - 1.).abs() < 1e-4);
    assert!(geometry.surface(inside.ray()).is_none());
    assert_eq!(geometry.image_borders.len(), 4);
    let edge = cursor(Vec3::new(2., 0.6, 1.));
    assert!(matches!(
        geometry.construction(edge, tool).unwrap().inference,
        Some(Inference::Edge)
    ));
    assert!(geometry.edge_at(edge, EdgePick::Snap(None)).is_none());
    assert!(geometry.erase_target(edge).is_none());
    geometry.image_borders.clear();
    geometry.reference_images[0].snap = false;
    geometry.collect_image_borders();
    assert!(geometry.image_borders.is_empty());
    assert!(geometry.trace_surface(inside.ray()).is_some());
}
