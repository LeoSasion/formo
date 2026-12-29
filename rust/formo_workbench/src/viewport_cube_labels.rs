//! Orientation labels are only a few pixels wide at oblique angles. Rasterize
//! the projected curves in device pixels instead of minifying a glyph atlas.
use super::{CubeFace, Frame, OrientationCube, cube_axes, cube_faces, cube_project};
use ab_glyph::{Font, FontRef, OutlineCurve, Point, point};
use ab_glyph_rasterizer::Rasterizer;
use eframe::egui::{self, Color32, Mesh, Pos2, Rect, Vec2};
use glam::Vec3;
use std::sync::{Arc, OnceLock};

struct Word {
    curves: Vec<(f32, OutlineCurve)>,
    bounds: Rect,
}

impl Word {
    fn new(font: &FontRef<'_>, text: &str) -> Self {
        let mut x = 0.0;
        let mut curves = Vec::new();
        let mut bounds = Rect::NOTHING;
        for c in text.chars() {
            let id = font.glyph_id(c);
            if let Some(outline) = font.outline(id) {
                for p in [outline.bounds.min, outline.bounds.max] {
                    bounds.extend_with(Pos2::new(p.x + x, p.y));
                }
                curves.extend(outline.curves.into_iter().map(|curve| (x, curve)));
            }
            x += font.h_advance_unscaled(id);
        }
        Self { curves, bounds }
    }
}

fn word(side: CubeFace, chinese: bool) -> &'static Word {
    static LATIN: OnceLock<[Word; 6]> = OnceLock::new();
    static HAN: OnceLock<[Word; 6]> = OnceLock::new();
    let (cache, bytes) = if chinese {
        (&HAN, crate::chrome::HAN_MEDIUM)
    } else {
        (&LATIN, crate::chrome::INTER_MEDIUM)
    };
    let words = cache.get_or_init(|| {
        let font = FontRef::try_from_slice(bytes).expect("bundled UI font");
        CubeFace::ALL.map(|face| {
            let (_, en, zh, _) = face.properties();
            Word::new(&font, if chinese { zh } else { en })
        })
    });
    &words[side as usize]
}

#[derive(PartialEq)]
struct Pose {
    center: Pos2,
    scale: f32,
    pixels: f32,
    eye: Vec3,
    right: Vec3,
    perspective: bool,
    chinese: bool,
    ink: Color32,
}

#[derive(Default)]
pub(super) struct Labels {
    last: Option<(Pose, Arc<Mesh>)>,
}

impl Labels {
    pub(super) fn paint(
        &mut self,
        painter: &egui::Painter,
        frame: Frame,
        cube: OrientationCube,
        chinese: bool,
        ink: Color32,
    ) {
        let pose = Pose {
            center: cube.center,
            scale: cube.scale,
            pixels: painter.pixels_per_point(),
            eye: frame.eye,
            right: frame.right,
            perspective: frame.perspective,
            chinese,
            ink,
        };
        if let Some((last, mesh)) = &self.last
            && *last == pose
        {
            painter.add(egui::Shape::Mesh(Arc::clone(mesh)));
            return;
        }
        let mut mesh = Mesh::default();
        mesh.reserve_vertices(1280);
        mesh.reserve_triangles(640);
        for (side, facing, _) in cube_faces(frame, cube.center) {
            if facing >= 0.30 {
                paint_face(&mut mesh, frame, &pose, side);
            }
        }
        let mesh = Arc::new(mesh);
        painter.add(egui::Shape::Mesh(Arc::clone(&mesh)));
        self.last = Some((pose, mesh));
    }
}

fn paint_face(mesh: &mut Mesh, frame: Frame, pose: &Pose, side: CubeFace) {
    let text = word(side, pose.chinese);
    let normal = side.properties().0;
    let (a, b) = cube_axes(normal);
    let center = text.bounds.center();
    // A foreshortened side needs more of its available width. Compensate
    // continuously in the face plane, never rotate the word toward the eye.
    let stretch = (1.0 - frame.eye.dot(a).powi(2)).max(0.51).sqrt().recip();
    let max_width = 1.64 / text.bounds.width();
    let scale = max_width.min(0.47 / text.bounds.height());
    let width_scale = (scale * stretch).min(max_width);
    let project = |x: f32, y: f32| {
        let p = normal + a * ((x - center.x) * width_scale) + b * ((y - center.y) * scale);
        pose.center
            .lerp(cube_project(frame, pose.center, p), pose.scale)
            * pose.pixels
    };
    let mut area = Rect::NOTHING;
    for x in [text.bounds.left(), text.bounds.right()] {
        for y in [text.bounds.top(), text.bounds.bottom()] {
            area.extend_with(project(x, y));
        }
    }
    let origin = area.min.floor() - Vec2::splat(1.0);
    let size = area.max.ceil() - origin + Vec2::splat(1.0);
    let (w, h) = (size.x as usize, size.y as usize);
    let mut raster = Rasterizer::new(w, h);
    for &(x, ref curve) in &text.curves {
        let at = |p: Point| {
            let d = project(x + p.x, p.y) - origin;
            point(d.x, d.y)
        };
        match *curve {
            OutlineCurve::Line(p, q) => raster.draw_line(at(p), at(q)),
            OutlineCurve::Quad(p, q, r) => raster.draw_quad(at(p), at(q), at(r)),
            OutlineCurve::Cubic(p, q, r, s) => raster.draw_cubic(at(p), at(q), at(r), at(s)),
        }
    }
    let [r, g, b, _] = pose.ink.to_array();
    raster.for_each_pixel(|i, alpha| {
        if alpha < 0.003 {
            return;
        }
        let coverage = (alpha * (1.28 - 0.28 * alpha) * 255. + 0.5) as u8;
        let pixel = origin + Vec2::new((i % w) as f32, (i / w) as f32);
        let rect = Rect::from_min_size(pixel / pose.pixels, Vec2::splat(1.0 / pose.pixels));
        mesh.add_colored_rect(rect, Color32::from_rgba_unmultiplied(r, g, b, coverage));
    });
}

#[cfg(test)]
mod tests {
    use super::super::{Bounds, Camera, cube_hit, draw_orientation};
    use super::*;

    #[test]
    fn projected_ink_is_antialiased_and_stays_on_its_face() {
        for (i, face) in CubeFace::ALL.into_iter().enumerate() {
            assert_eq!(face as usize, i);
            for chinese in [false, true] {
                assert!(word(face, chinese).bounds.is_positive());
            }
        }
        for (width, pixels) in [(760., 0.9), (1500., 1.), (760., 1.25), (1500., 2.)] {
            let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 640.));
            let cube = OrientationCube::in_rect(rect).unwrap();
            for (yaw, pitch) in [(-1.04, 0.20), (-0.95, 0.56), (2.35, -0.56)] {
                for orthographic in [false, true] {
                    let camera = Camera {
                        yaw,
                        pitch,
                        orthographic,
                        ..Camera::default()
                    };
                    let frame = camera.frame(rect, Bounds::default());
                    for chinese in [false, true] {
                        let pose = Pose {
                            center: cube.center,
                            scale: cube.scale,
                            pixels,
                            eye: frame.eye,
                            right: frame.right,
                            perspective: frame.perspective,
                            chinese,
                            ink: Color32::from_gray(24),
                        };
                        for (face, facing, _) in cube_faces(frame, cube.center) {
                            if facing < 0.30 {
                                continue;
                            }
                            let mut mesh = Mesh::default();
                            paint_face(&mut mesh, frame, &pose, face);
                            assert!(
                                mesh.vertices
                                    .iter()
                                    .any(|v| (1..255).contains(&v.color.a()))
                            );
                            for quad in mesh.vertices.chunks_exact(4) {
                                let middle = Rect::from_points(&[
                                    quad[0].pos,
                                    quad[1].pos,
                                    quad[2].pos,
                                    quad[3].pos,
                                ])
                                .center();
                                let p = cube.center + (middle - cube.center) / cube.scale;
                                assert_eq!(cube_hit(frame, cube.center, p), Some(face));
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn cache_reuses_stationary_ink_and_invalidates_on_projection_or_language_change() {
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1500., 880.));
        let cube = OrientationCube::in_rect(rect).unwrap();
        let mut labels = Labels::default();
        let mut draw = |camera: Camera, chinese| {
            let frame = camera.frame(rect, Bounds::default());
            let _ = ctx.run(Default::default(), |ctx| {
                draw_orientation(&ctx.debug_painter(), frame, cube, chinese, &mut labels)
            });
            labels.last.as_ref().unwrap().1.clone()
        };
        let first = draw(Camera::default(), false);
        assert!(Arc::ptr_eq(&first, &draw(Camera::default(), false)));
        let zh = draw(Camera::default(), true);
        assert!(!Arc::ptr_eq(&first, &zh));
        let parallel = draw(
            Camera {
                orthographic: true,
                ..Camera::default()
            },
            true,
        );
        assert!(!Arc::ptr_eq(&zh, &parallel));
        let rotated = draw(
            Camera {
                orthographic: true,
                yaw: 2.,
                ..Camera::default()
            },
            true,
        );
        assert!(!Arc::ptr_eq(&parallel, &rotated));
    }

    #[test]
    fn cube_theme_switch_recolors_stationary_faces_edges_and_cached_ink() {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(2.0);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1500., 880.));
        let cube = OrientationCube::in_rect(rect).unwrap();
        let frame = Camera::default().frame(rect, Bounds::default());
        let mut labels = Labels::default();
        let mut draw = |theme: egui::Theme| {
            ctx.set_theme(theme);
            let output = ctx.run(Default::default(), |ctx| {
                draw_orientation(&ctx.debug_painter(), frame, cube, true, &mut labels);
            });
            let mut faces = Vec::new();
            let mut edges = Vec::new();
            for shape in output.shapes {
                match shape.shape {
                    egui::Shape::Path(path) => faces.push(path.fill),
                    egui::Shape::LineSegment { stroke, .. } => edges.push(stroke.color),
                    _ => {}
                }
            }
            assert_eq!(faces.len(), 3);
            assert_eq!(edges.len(), 12);
            let mesh = labels.last.as_ref().unwrap().1.clone();
            let palette = crate::chrome::context_colors(&ctx);
            let (edge, ink) = if theme == egui::Theme::Dark {
                assert!(faces.iter().all(|c| c.r() < 100));
                assert!(faces[0].r() < faces[1].r() && faces[1].r() < faces[2].r());
                (palette.muted, palette.ink)
            } else {
                assert_eq!(faces, [222, 238, 249].map(Color32::from_gray));
                (Color32::from_gray(66), Color32::from_gray(24))
            };
            assert!(edges.iter().all(|c| *c == edge));
            assert!(mesh.vertices.iter().any(|v| v.color == ink));
            mesh
        };
        let light = draw(egui::Theme::Light);
        let dark = draw(egui::Theme::Dark);
        assert!(!Arc::ptr_eq(&light, &dark));
        assert!(Arc::ptr_eq(&dark, &draw(egui::Theme::Dark)));
        assert_eq!(light.vertices, draw(egui::Theme::Light).vertices);
    }
}
