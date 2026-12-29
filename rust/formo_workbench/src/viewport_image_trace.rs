//! A scan is a construction aid. Do not expose it to model picking or erasing.
use super::*;

impl Geometry {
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
            let [a, b, c, d] = image.corners.map(Vec3::from_array);
            let Some(depth) = ray.triangle([a, b, c]).or_else(|| ray.triangle([a, c, d])) else {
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
