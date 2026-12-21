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

    pub(super) fn image_plane(&self, ray: Ray) -> Option<ConstructionHit<'static>> {
        // Match Qt's tie break: the last image drawn wins at equal depths.
        let mut closest = ray.limit;
        let mut hit = None;
        for image in &self.reference_images {
            let [a, b, c, d] = image.corners.map(Vec3::from_array);
            let Some(depth) = ray.triangle([a, b, c]).or_else(|| ray.triangle([a, c, d])) else {
                continue;
            };
            if depth <= closest {
                closest = depth;
                hit = Some(ConstructionHit {
                    source: Default::default(),
                    region: None,
                    point: ConstructionPoint {
                        position: (ray.origin + ray.direction * depth).to_array(),
                        normal: (b - a).cross(d - a).normalize_or_zero().to_array(),
                    },
                    inference: None,
                    object: None,
                    edge: None,
                });
            }
        }
        hit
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
    assert!(geometry.image_plane(inside.ray()).is_some());
}
