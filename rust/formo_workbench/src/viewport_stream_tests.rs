// SPDX-License-Identifier: GPL-3.0-or-later
//! Replay actual workbench projection changes into the offline host contract.
//! Uses synthetic marker pixels only. No GPU, scene reader or image service.
use super::tests::draw;
use crate::viewport::{Bounds, Viewport};
use eframe::egui::{Context, Pos2, Rect, Vec2};
use formo_api::viewport::{
    self, Alpha, ColorSpace, ImageBuffer, ImageHandle, ImageRegion, ImageResult, PixelFormat,
    SceneVersions, ViewState,
};
use formo_plugin_host::{
    presentation::{ImageLease, ImageRole},
    stream::{self, Current, Quality, SceneSync, StreamFrame, ViewStream, offline_capabilities},
};

#[test]
fn navigation_reuses_one_stream_and_aligns_each_marker() {
    let ctx = Context::default();
    let canvas = Rect::from_min_size(Pos2::new(31., 41.), Vec2::new(1000., 638.));
    let mut pane = Viewport::empty_in(1, canvas);
    let mut stream = None::<ViewStream<Vec<u8>>>;
    let mut max_error = [0_f64; 2];
    let mut count = 0;
    let mut previous_version = 0;
    let mut ids = std::collections::HashSet::new();
    let mut first_stream = None;
    let bounds = Bounds::default();
    for i in 0..96 {
        let moving = i % 8 != 7;
        let dpi = [1., 1.25, 1.5, 2.][i / 24];
        let v = if i == 0 { canvas } else { pane.last_rect };
        let camera = &mut pane.camera;
        let before = camera.frame(v, bounds);
        let pivot = camera.target;
        let drag = Vec2::new(7.3, 1.7);
        let wide = (i / 8) % 2 == 0;
        camera.frame_aspect = Some(if wide { 16. / 9. } else { 4. / 3. });
        camera.orthographic = (i / 8) % 3 == 1;
        camera.lens.two_point = (i / 8) % 3 == 2;
        camera.lens.shift_x = 0.025;
        if moving {
            match i % 3 {
                0 => camera.orbit(v, bounds, before, drag, pivot),
                1 => camera.pan(v, bounds, before, drag, pivot),
                _ => camera.zoom_about(v, bounds, 0.98, Some(pivot)),
            }
        }
        let observed = draw(&ctx, &mut pane, canvas, dpi);
        assert_eq!(observed.camera.layout.pixels_per_point, f64::from(dpi));
        if moving {
            assert!(observed.version > previous_version)
        } else {
            assert_eq!(observed.version, previous_version)
        }
        previous_version = observed.version;
        let view = ViewState {
            key: observed.key("doc", 1, "unchanged"),
            scene: SceneVersions::default(),
            camera: observed.camera,
        };
        let quality = if moving {
            Quality::Interactive
        } else {
            Quality::Progressive
        };
        let live = Current {
            view: &view,
            producer: "synthetic.marks",
            variant: 0,
            grant: 71,
            read_scene: true,
            present: true,
            max_dimension: 4096,
            max_bytes: 32 << 20,
            quality,
        };
        let session = stream.get_or_insert_with(|| {
            ViewStream::begin(&offline_capabilities(4096, 32 << 20), &live).unwrap()
        });
        let id = first_stream.get_or_insert(session.id());
        assert_eq!(*id, session.id());
        let work = session.take_latest(&live, None).unwrap().unwrap();
        assert!(session.visible(&live).unwrap().is_none());
        let plan = work.plan();
        assert_eq!(plan.quality, quality);
        assert_eq!(plan.first_sequence, if moving { 1 } else { 2 });
        assert_eq!(
            plan.scene,
            if i == 0 {
                SceneSync::Snapshot
            } else {
                SceneSync::Reuse
            }
        );
        assert!(ids.insert(plan.snapshot.id.request));
        let layout = observed.camera.layout;
        let [w, h] = match (moving, wide) {
            (true, true) => [640, 360],
            (true, false) => [640, 480],
            (false, true) => [1920, 1080],
            (false, false) => [1920, 1440],
        };
        let image = ImageBuffer {
            handle: ImageHandle {
                slot: 1,
                generation: i as u64 + 1,
            },
            dimensions: [w, h],
            stride_bytes: 3 * u64::from(w),
            format: PixelFormat::Rgb8,
            color_space: ColorSpace::Srgb,
            alpha: Alpha::Opaque,
        };
        let region = ImageRegion {
            origin: [0; 2],
            size: [w, h],
            source: viewport::Rect::UNIT,
        };
        let mut pixels = vec![0; image.required_bytes().unwrap() as usize];
        let v = pane.last_rect;
        let original = pane.camera.frame(v, bounds);
        let reference = pane.camera_pose();
        let mut coordinates = Vec::new();
        let index = |q: [f64; 2]| (q[1] as usize * w as usize + q[0] as usize) * 3;
        let pixel_map = region.mapping(layout, &image).unwrap();
        for (j, uv) in [
            [0.04, 0.05],
            [0.95, 0.06],
            [0.41, 0.55],
            [0.06, 0.94],
            [0.96, 0.93],
        ]
        .into_iter()
        .enumerate()
        {
            let [x, y] = layout.frame.at(uv);
            let pick = original.ray(v, Pos2::new(x as f32, y as f32));
            let world = pick.origin + pick.direction * 4.;
            let point = original.screen(v, world).unwrap();
            let expected = layout.physical([point.x.into(), point.y.into()]);
            let projected = plan.snapshot.view.camera.project(world.to_array()).unwrap();
            let q = pixel_map.to_image(projected);
            pixels[index(q)] = (j + 1) as u8;
            coordinates.push((q, expected, projected, point, pick));
        }
        let result = StreamFrame {
            version: stream::VERSION,
            stream: plan.stream,
            image: ImageResult {
                version: viewport::VERSION,
                id: plan.snapshot.id.clone(),
                key: view.key.clone(),
                sequence: plan.first_sequence,
                progress: 1.,
                complete: true,
                image,
                region,
            },
        };
        let lease = ImageLease {
            key: view.key.clone(),
            request: plan.snapshot.id.clone(),
            image,
            role: ImageRole::Output,
            allocation_bytes: pixels.len() as u64,
            resource: pixels,
        };
        session.receive(&live, result, lease).unwrap();
        let presented = session.visible(&live).unwrap().unwrap();
        assert!(pane.camera_pose().same_framing(&reference));
        let after = pane.camera.frame(v, bounds);
        for (j, (q, expected, projected, point, pick)) in coordinates.into_iter().enumerate() {
            assert_eq!(presented.resource[index(q)], (j + 1) as u8);
            let shown = presented
                .mapping
                .window_pixel(q)
                .unwrap()
                .map(|n| f64::from(n) + 0.5);
            for axis in 0..2 {
                max_error[0] = max_error[0].max((projected[axis] - expected[axis]).abs());
                max_error[1] = max_error[1].max((shown[axis] - expected[axis]).abs());
            }
            let ray = after.ray(v, point);
            assert!(
                (ray.origin - pick.origin).length() < 0.001
                    && (ray.direction - pick.direction).length() < 0.001
            );
            count += 1;
        }
    }
    println!(
        "continuous_requests={} markers={count} scene_snapshots=1 reused={} continuous_px={} display_px={}",
        ids.len(),
        ids.len() - 1,
        max_error[0],
        max_error[1]
    );
    assert_eq!(count, 480);
    assert_eq!(ids.len(), 96);
    assert!(max_error[0] < 0.001 && max_error[1] <= 0.5, "{max_error:?}");
}
