// SPDX-License-Identifier: GPL-3.0-or-later
//! Synthetic captures. No GPU, renderer, environment credentials or AI service.
use formo_api::viewport::*;
use formo_plugin_host::presentation::*;
use std::sync::Arc;

#[path = "presentation/stream.rs"]
mod continuous;

fn rect([x, y, w, h]: [f64; 4]) -> Rect {
    Rect {
        origin: [x, y],
        size: [w, h],
    }
}
fn snapshot() -> ViewSnapshot {
    let unit = [
        1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
    ];
    let pane = rect([40., 20., 1840., 1100.]);
    ViewSnapshot {
        version: VERSION,
        id: RequestId {
            snapshot: 15,
            request: 32,
            producer: "studio.imager".into(),
            variant: 1,
        },
        view: ViewState {
            key: ViewKey {
                document: "project".into(),
                session: 19,
                viewport: 2,
                revision: "rev-10".into(),
                view_version: 8,
            },
            scene: SceneVersions::default(),
            camera: CameraFrame {
                kind: Projection::Orthographic,
                view: unit,
                projection: unit,
                world_to_clip: unit,
                near_m: 0.01,
                far_m: 125.,
                fov_y_radians: 1.,
                lens_shift: [0.; 2],
                pan_shift: [0.; 2],
                sensor_mm: None,
                layout: Layout {
                    window_origin: [0.; 2],
                    pixels_per_point: 1.,
                    pane,
                    projection: pane,
                    frame: rect([160., 90., 1600., 900.]),
                    clip: pane,
                },
            },
        },
    }
}
fn current(s: &ViewSnapshot) -> ActiveView<'_> {
    ActiveView {
        view: &s.view,
        request: &s.id,
        capture: true,
        present: true,
        max_dimension: 8192,
        max_bytes: 64 << 20,
    }
}
fn image() -> ImageBuffer {
    ImageBuffer {
        handle: ImageHandle {
            slot: 3,
            generation: 20,
        },
        dimensions: [3240, 1820],
        stride_bytes: 3240 * 4,
        format: PixelFormat::Rgba8,
        color_space: ColorSpace::Srgb,
        alpha: Alpha::Straight,
    }
}
fn region() -> ImageRegion {
    ImageRegion {
        origin: [20, 10],
        size: [3200, 1800],
        source: Rect::UNIT,
    }
}
fn lease<T>(s: &ViewSnapshot, role: ImageRole, resource: T) -> ImageLease<T> {
    ImageLease {
        key: s.view.key.clone(),
        request: s.id.clone(),
        role,
        image: image(),
        allocation_bytes: image().required_bytes().unwrap(),
        resource,
    }
}
fn frame(s: &ViewSnapshot, sequence: u64, progress: f32) -> ImageResult {
    ImageResult {
        version: VERSION,
        id: s.id.clone(),
        key: s.view.key.clone(),
        sequence,
        progress,
        complete: progress == 1.,
        image: image(),
        region: region(),
    }
}
fn close(a: [f64; 2], b: [f64; 2]) {
    for (x, y) in a.into_iter().zip(b) {
        assert!((x - y).abs() < 1e-9, "{a:?} != {b:?}");
    }
}

#[test]
fn padded_and_partial_output_retain_the_original_composition() {
    let mut layout = snapshot().view.camera.layout;
    let m = region().mapping(layout, &image()).unwrap();
    close(m.to_image([960., 540.]), [1620., 910.]);
    close(m.to_window([20.5, 10.5]), [160.25, 90.25]);
    assert_eq!(m.visible, layout.frame);
    assert!(m.visible.contains([160., 90.]));
    assert!(!m.visible.contains([1760., 990.]));
    let tile = ImageRegion {
        source: rect([0.25, 0.25, 0.5, 0.5]),
        size: [1600, 900],
        ..region()
    };
    let a = tile.mapping(layout, &image()).unwrap();
    assert_eq!(a.window, rect([560., 315., 800., 450.]));
    layout.clip = rect([960., 315., 400., 450.]);
    let b = tile.mapping(layout, &image()).unwrap();
    assert_eq!(b.visible, layout.clip);
    for mark in [[20.5, 10.5], [900.5, 99.5], [1619.5, 909.5]] {
        close(a.to_window(mark), b.to_window(mark));
        close(b.to_image(b.to_window(mark)), mark);
    }
    for (w, h) in [(1600, 900), (1639, 922), (800, 450)] {
        let scaled = ImageRegion {
            size: [w, h],
            ..region()
        }
        .mapping(layout, &image())
        .unwrap();
        close(
            scaled.to_window([20. + f64::from(w) / 2., 10. + f64::from(h) / 2.]),
            [960., 540.],
        );
    }
}

#[test]
fn malformed_buffers_and_ambiguous_mappings_are_rejected_before_presentation() {
    let sample = snapshot();
    let valid = sample.view.camera.layout;
    let img = image();
    for bad in [
        ImageBuffer {
            dimensions: [0, 12],
            ..img
        },
        ImageBuffer {
            stride_bytes: u64::MAX,
            ..img
        },
        ImageBuffer {
            stride_bytes: 1024,
            ..img
        },
        ImageBuffer {
            format: PixelFormat::Rgb8,
            ..img
        },
        ImageBuffer {
            format: PixelFormat::Rgba16Float,
            ..img
        },
        ImageBuffer {
            handle: ImageHandle {
                slot: 0,
                generation: 0,
            },
            ..img
        },
    ] {
        assert!(region().mapping(valid, &bad).is_none());
    }
    for bad in [
        ImageRegion {
            origin: [u32::MAX, 0],
            ..region()
        },
        ImageRegion {
            size: [1600, 1600],
            ..region()
        },
        ImageRegion {
            source: rect([0., 0., 0.6, 1.]),
            ..region()
        },
        ImageRegion {
            source: rect([-0.1, 0., 1., 1.]),
            ..region()
        },
        ImageRegion {
            source: rect([0., 0., f64::NAN, 1.]),
            ..region()
        },
    ] {
        assert!(bad.mapping(valid, &img).is_none());
    }
    for bad in [
        Layout {
            pixels_per_point: 0.,
            ..valid
        },
        Layout {
            window_origin: [0., f64::INFINITY],
            ..valid
        },
        Layout {
            frame: rect([0., 0., 1600., 900.]),
            ..valid
        },
        Layout {
            clip: rect([4., 0., 4., 4.]),
            ..valid
        },
    ] {
        assert!(region().mapping(bad, &img).is_none());
    }
    for bad in [
        [0., 0., 0., 0.],
        [0., 0., 0., -1.],
        [0., 0., 1.1, 1.],
        [0., 0., -0.2, 1.],
        [0., f64::NAN, 0., 1.],
    ] {
        assert!(valid.project_clip(bad).is_none());
    }
    let mut json = serde_json::to_value(frame(&sample, 1, 1.)).unwrap();
    json["image"]["pixels"] = serde_json::json!([1, 2, 3]);
    assert!(serde_json::from_value::<ImageResult>(json).is_err());
    let bytes = serde_json::to_vec(&sample).unwrap();
    assert!(bytes.len() < 2048);
    assert_eq!(
        serde_json::from_slice::<ViewSnapshot>(&bytes).unwrap(),
        sample
    );
}

#[test]
fn capture_authority_cannot_present_images_and_output_cannot_feed_capture() {
    let s = snapshot();
    let mut a = current(&s);
    a.present = false;
    assert!(matches!(
        ViewPresentation::<()>::begin(s.clone(), &a),
        Err(Reason::Permission)
    ));
    let clean = lease(&s, ImageRole::CleanColor, ());
    let output = lease(&s, ImageRole::Output, ());
    let capture = a.capture(&s, &clean, region()).unwrap();
    assert_eq!(capture.key, s.view.key);
    assert_eq!(a.capture(&s, &output, region()), Err(Reason::Resource));
    assert_eq!(
        a.capture(
            &s,
            &clean,
            ImageRegion {
                source: rect([0., 0., 0.5, 0.5]),
                ..region()
            }
        ),
        Err(Reason::Mapping)
    );
    a.present = true;
    a.capture = false;
    assert_eq!(a.capture(&s, &clean, region()), Err(Reason::Permission));
    let mut binding = ViewPresentation::begin(s.clone(), &a).unwrap();
    assert_eq!(
        binding.receive(&a, frame(&s, 1, 0.2), clean),
        Err(Reason::Resource)
    );
    for i in 0..5 {
        let mut rejected = lease(&s, ImageRole::Output, ());
        match i {
            0 => rejected.allocation_bytes -= 1,
            1 => rejected.image.handle.generation += 1,
            2 => rejected.request.producer = "someone.else".into(),
            3 => rejected.key.viewport += 1,
            _ => rejected.allocation_bytes = a.max_bytes + 1,
        }
        assert_eq!(
            binding.receive(&a, frame(&s, 1, 0.2), rejected),
            Err(Reason::Resource)
        );
    }
    binding.receive(&a, frame(&s, 1, 1.), output).unwrap();
    a.max_bytes = 1;
    assert!(matches!(binding.visible(&a), Err(Reason::Resource)));
}

#[test]
fn stale_progress_wrong_requests_and_hidden_results_do_not_steal_the_view() {
    let s = snapshot();
    let a = current(&s);
    let mut binding = ViewPresentation::begin(s.clone(), &a).unwrap();
    let witness = Arc::new(());
    let resource = || lease(&s, ImageRole::Output, witness.clone());
    binding.receive(&a, frame(&s, 2, 0.3), resource()).unwrap();
    for (sequence, p) in [(1, 0.4), (2, 0.4), (3, 0.1), (3, f32::NAN)] {
        assert_eq!(
            binding.receive(&a, frame(&s, sequence, p), resource()),
            Err(Reason::Sequence)
        );
    }
    for i in 0..7 {
        let mut result = frame(&s, 3, 1.);
        match i {
            0 => result.version += 1,
            1 => result.id.request += 1,
            2 => result.id.snapshot += 1,
            3 => result.id.variant += 1,
            4 => result.id.producer = "other.plugin".into(),
            5 => result.key.viewport += 1,
            _ => result.key.revision.push('1'),
        }
        assert_eq!(binding.receive(&a, result, resource()), Err(Reason::Stale));
    }
    assert_eq!(binding.visible(&a).unwrap().unwrap().result.sequence, 2);
    binding.hide();
    binding.receive(&a, frame(&s, 3, 1.), resource()).unwrap();
    assert!(binding.visible(&a).unwrap().is_none());
    assert_eq!(Arc::strong_count(&witness), 2);
    binding.restore(&a).unwrap();
    assert!(binding.visible(&a).unwrap().unwrap().result.complete);
    assert_eq!(
        binding.receive(&a, frame(&s, 4, 1.), resource()),
        Err(Reason::Sequence)
    );
    binding.close();
    assert_eq!(Arc::strong_count(&witness), 1);
    assert_eq!(
        binding.receive(&a, frame(&s, 5, 1.), resource()),
        Err(Reason::Closed)
    );
}

#[test]
fn navigating_replacing_a_pane_or_revoking_access_is_terminal() {
    let s = snapshot();
    let a = current(&s);
    for index in 0..15 {
        let mut changed = s.clone();
        let mut binding = ViewPresentation::begin(s.clone(), &a).unwrap();
        let witness = Arc::new(());
        binding
            .receive(
                &a,
                frame(&s, 1, 0.5),
                lease(&s, ImageRole::Output, witness.clone()),
            )
            .unwrap();
        let view = &mut changed.view;
        match index {
            0 => view.key.document.push('1'),
            1 => view.key.session += 1,
            2 => view.key.revision.push('1'),
            3 => view.key.view_version += 1,
            4 => view.key.viewport += 1,
            5 => view.scene.appearance += 1,
            6 => view.scene.sunlight += 1,
            7 => view.scene.visibility += 1,
            8 => view.scene.section += 1,
            9 => view.scene.environment += 1,
            10 => view.camera.layout.pixels_per_point = 1.5,
            11 => view.camera.lens_shift[0] = 0.1,
            12 => view.camera.layout.frame.origin[0] += 1.,
            13 => changed.id.request += 1,
            _ => {}
        }
        let mut active = current(&changed);
        active.present = index != 14;
        let err = if index == 14 {
            Reason::Permission
        } else {
            Reason::Stale
        };
        assert_eq!(binding.visible(&active).err(), Some(err));
        assert_eq!(binding.restore(&a), Err(Reason::Closed));
        assert_eq!(Arc::strong_count(&witness), 1);
    }
}
