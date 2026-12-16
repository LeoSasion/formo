// SPDX-License-Identifier: GPL-3.0-or-later
//! The frame submitted for this pane. No recentering or off-screen camera.
use super::{Camera, DisplayOptions, Frame, Mat4, Rect};
use formo_api::viewport::{CameraFrame, Layout, Projection, Rect as Area, ViewKey};
use formo_plugin_host::view::Environment;
use std::sync::atomic::{AtomicU64, Ordering};

fn area(rect: Rect) -> Area {
    Area {
        origin: [f64::from(rect.min.x), f64::from(rect.min.y)],
        size: [
            f64::from(rect.max.x) - f64::from(rect.min.x),
            f64::from(rect.max.y) - f64::from(rect.min.y),
        ],
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ObservedFrame {
    pub viewport: u64,
    pub version: u64,
    pub camera: CameraFrame,
    pub environment: Environment,
}

impl ObservedFrame {
    pub(crate) fn key(&self, document: &str, session: u64, revision: &str) -> ViewKey {
        ViewKey {
            document: document.into(),
            session,
            revision: revision.into(),
            viewport: self.viewport,
            view_version: self.version,
        }
    }
}

/// A pane can move between grid slots without changing its identity.
/// A new pane in the same slot gets a new identity.
pub(super) struct Recorder {
    id: u64,
    version: u64,
    last: Option<ObservedFrame>,
    pass: Option<u64>,
}

impl Default for Recorder {
    fn default() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            version: 0,
            last: None,
            pass: None,
        }
    }
}

pub(super) struct Regions {
    pub pass: u64,
    pub display: DisplayOptions,
    pub pane: Rect,
    pub viewport: Rect,
    pub frame: Rect,
    pub clip: Rect,
    pub dpi: f32,
    pub window_origin: [f32; 2],
}

impl Recorder {
    pub(super) fn record(
        &mut self,
        camera: &Camera,
        frame: Frame,
        (view, projection, far): (Mat4, Mat4, f32),
        regions: Regions,
    ) {
        let camera = CameraFrame {
            kind: if camera.level_view() {
                Projection::TwoPoint
            } else if frame.perspective {
                Projection::Perspective
            } else {
                Projection::Orthographic
            },
            view: view.to_cols_array(),
            projection: projection.to_cols_array(),
            world_to_clip: frame.transform.to_cols_array(),
            near_m: frame.near,
            far_m: far,
            fov_y_radians: camera.fov,
            lens_shift: [camera.lens.shift_x, camera.lens.shift_y],
            pan_shift: [camera.lens.pan_shift_x, camera.lens.pan_shift_y],
            sensor_mm: camera.lens.sensor,
            layout: Layout {
                window_origin: regions.window_origin.map(f64::from),
                pixels_per_point: f64::from(regions.dpi),
                pane: area(regions.pane),
                projection: area(regions.viewport),
                frame: area(regions.frame),
                clip: area(regions.clip),
            },
        };
        self.pass = Some(regions.pass);
        let display = regions.display;
        let appearance = display.appearance;
        let environment = Environment {
            edges: display.edges,
            grid: display.grid,
            axes: display.axes,
            monochrome: display.monochrome,
            sky: appearance.map(|a| a.sky),
            ground: appearance.map(|a| a.ground),
            fog: appearance.map(|a| a.fog_enabled),
            shadow_vector: appearance.and_then(|a| a.shadow_vector),
            shadow_darkness: appearance.map(|a| a.shadow_darkness),
        };
        if let Some(last) = self.last.as_mut()
            && last.camera == camera
        {
            last.environment = environment;
            return;
        }
        self.version = self.version.saturating_add(1);
        self.last = camera.valid().then_some(ObservedFrame {
            viewport: self.id,
            version: self.version,
            camera,
            environment,
        });
    }
}

impl super::Viewport {
    /// A hidden pane or playback surface cannot publish the last model pass.
    pub(crate) fn current_frame(&self, pass: u64) -> Option<ObservedFrame> {
        self.observed_frame()
            .filter(|_| self.recording.pass == Some(pass))
    }
    pub(crate) fn observed_frame(&self) -> Option<ObservedFrame> {
        self.recording.last
    }
}

#[cfg(test)]
#[path = "viewport_stream_tests.rs"]
mod stream_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewport::{Bounds, PhotoBackdrop, Viewport, ViewportTool};
    use eframe::egui::{self, Pos2, Vec2};
    use formo_api::viewport::{
        Alpha, ColorSpace, ImageBuffer, ImageHandle, ImageRegion, PixelFormat,
    };
    use std::sync::Arc;

    pub(super) fn draw(
        ctx: &egui::Context,
        view: &mut Viewport,
        canvas: Rect,
        dpi: f32,
    ) -> ObservedFrame {
        let mut input = egui::RawInput {
            screen_rect: Some(canvas),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(dpi);
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::new())
                .show(ctx, |ui| {
                    view.show_pane(
                        ui,
                        &[],
                        ViewportTool::Select,
                        false,
                        false,
                        &mut None,
                        false,
                    );
                });
        });
        view.observed_frame().unwrap()
    }

    #[test]
    fn actual_panes_keep_projection_and_markers_at_all_pixel_scales() {
        let mut worst = [0.0_f64; 4];
        let mut count = 0;
        for dpi in [1., 1.25, 1.5, 2.] {
            let ctx = egui::Context::default();
            let canvas = Rect::from_min_size(Pos2::new(77., 39.), Vec2::new(960., 640.));
            let mut viewport = Viewport::empty_in(1, canvas);
            for mode in 0..4 {
                let camera = &mut viewport.camera;
                camera.orthographic = mode == 1;
                camera.lens.two_point = mode == 2;
                camera.lens.shift_x = 0.08;
                camera.lens.shift_y = -0.025;
                camera.lens.pan_shift_x = 0.025;
                camera.lens.pan_shift_y = 0.04;
                camera.frame_aspect = Some(16. / 9.);
                if mode == 3 {
                    let image = egui::ColorImage::filled([4, 3], egui::Color32::BLUE);
                    viewport.photo = Some(PhotoBackdrop {
                        texture: ctx.load_texture("fixture", image.clone(), Default::default()),
                        image: Arc::new(image),
                        aspect: 4. / 3.,
                        front: false,
                        opacity: 1.,
                        show_model: true,
                    });
                }
                let shot = draw(&ctx, &mut viewport, canvas, dpi);
                let camera = shot.camera;
                let layout = camera.layout;
                assert_eq!(layout.pixels_per_point, f64::from(dpi));
                assert_eq!(layout.window_origin, [77., 39.]);
                assert_eq!(
                    camera.kind,
                    [
                        Projection::Perspective,
                        Projection::Orthographic,
                        Projection::TwoPoint,
                        Projection::Perspective
                    ][mode]
                );
                assert_eq!(
                    camera.world_to_clip,
                    (Mat4::from_cols_array(&camera.projection)
                        * Mat4::from_cols_array(&camera.view))
                    .to_cols_array()
                );
                assert_eq!(shot, draw(&ctx, &mut viewport, canvas, dpi));
                let v = viewport.last_rect;
                assert_eq!(layout.projection, area(v));
                let f = if mode == 3 {
                    assert!(v.width() < canvas.width());
                    v
                } else {
                    super::super::camera_frame_rect(v, 16. / 9.).unwrap()
                };
                assert_eq!(layout.frame, area(f));
                let frame = viewport.camera.frame(v, Bounds::default());
                let resolutions = if mode == 3 {
                    &[[1600, 1200], [2048, 1536]][..]
                } else {
                    &[[1920, 1080]][..]
                };
                for &[w, h] in resolutions {
                    let image = ImageBuffer {
                        handle: ImageHandle {
                            slot: 1,
                            generation: 1,
                        },
                        dimensions: [w + 20, h + 10],
                        stride_bytes: u64::from(w + 20) * 4,
                        format: PixelFormat::Rgba8,
                        color_space: ColorSpace::Srgb,
                        alpha: Alpha::Opaque,
                    };
                    let region = ImageRegion {
                        origin: [10, 5],
                        size: [w, h],
                        source: Area::UNIT,
                    };
                    let map = region.mapping(layout, &image).unwrap();
                    let mut markers = vec![0u8; ((w + 20) * (h + 10)) as usize];
                    for (i, [u, vv]) in [
                        [0.02, 0.02],
                        [0.98, 0.02],
                        [0.5, 0.5],
                        [0.02, 0.98],
                        [0.98, 0.98],
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let screen = f.min + Vec2::new(u * f.width(), vv * f.height());
                        let ray = frame.ray(v, screen);
                        let p = ray.origin + ray.direction * 3.0;
                        let actual = frame.screen(v, p).unwrap();
                        let expected = layout.physical([f64::from(actual.x), f64::from(actual.y)]);
                        let projected = camera.project(p.to_array()).unwrap();
                        let q = map.to_image(projected);
                        assert!(map.visible.contains(projected) && map.image.contains(q));
                        let shown = map.window_pixel(q).unwrap().map(|i| f64::from(i) + 0.5);
                        let pixel = q.map(|x| x.floor() + 0.5);
                        let back = map.to_window(pixel);
                        let index =
                            |p: [f64; 2]| (p[1] as usize) * (w + 20) as usize + p[0] as usize;
                        markers[index(pixel)] = (i + 1) as u8;
                        assert_eq!(markers[index(map.to_image(back))], (i + 1) as u8);
                        for j in 0..2 {
                            worst[0] = worst[0].max((projected[j] - expected[j]).abs());
                            worst[1] = worst[1].max((shown[j] - expected[j]).abs());
                            let sampled = (back[j] - expected[j]).abs();
                            let bound = map.source_half_pixel()[j];
                            assert!((back[j] - projected[j]).abs() <= bound + 1e-9);
                            let k = if bound > 0.5 { 3 } else { 2 };
                            worst[k] = worst[k].max(sampled);
                        }
                        count += 1;
                    }
                    assert_eq!(markers.iter().filter(|x| **x != 0).count(), 5);
                }
                assert!(
                    camera
                        .project((frame.eye_position + frame.eye).to_array())
                        .is_none()
                );
            }
        }
        println!(
            "markers={count} continuous_px={} display_px={} prequantized_px={} prequantized_low_resolution_px={}",
            worst[0], worst[1], worst[2], worst[3]
        );
        assert_eq!(count, 100);
        assert!(
            worst[0] < 0.001 && worst[1] <= 0.5 && worst[2] <= 0.5,
            "{worst:?}"
        );
        assert!(worst[3] > 0.5, "prequantization failure fixture missing");
    }

    #[test]
    fn same_slot_replacement_and_new_view_are_distinct() {
        let ctx = egui::Context::default();
        let pane = Rect::from_min_size(Pos2::ZERO, Vec2::new(720., 500.));
        let mut view = Viewport::empty_in(2, pane);
        let a = draw(&ctx, &mut view, pane, 1.);
        view.camera.yaw += 0.01;
        let b = draw(&ctx, &mut view, pane, 1.);
        assert_eq!(a.viewport, b.viewport);
        assert!(b.version > a.version);
        view.camera.yaw -= 0.01;
        let c = draw(&ctx, &mut view, pane, 1.);
        assert!(c.version > b.version);
        let other = draw(&ctx, &mut Viewport::empty_in(2, pane), pane, 1.);
        assert_ne!(other.viewport, c.viewport);
    }
}
