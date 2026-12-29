use super::*;
use serde_json::json;
use std::time::Instant;

#[test]
#[ignore = "offscreen wgpu adapter"]
fn mixed_edge_does_not_show_an_owner_contour_in_either_display_mode() {
    use crate::native::{Job, Projects};
    let host = Projects::default();
    let doc = host.run(Job::New).unwrap();
    let request = serde_json::from_value(json!({
        "version":1,"action":"apply","unit":"mm","base":doc.revision,
        "steps":[
            {"op":"rectangle","size":[800,1000]},
            {"op":"rectangle","size":[800,1000],"origin":[1200,0,0],"as":"p"},
            {"op":"make_component","target":{"ref":"p"}}
        ]
    }))
    .unwrap();
    let scene = host
        .run(Job::Command {
            session: doc.session,
            request,
        })
        .unwrap()
        .mesh
        .unwrap();
    let mut harness = Harness::new([600, 400]);
    let rect = harness.rect();
    let mut viewport = Viewport::empty_in(1, rect);
    viewport.set_scene(scene);
    viewport.camera.look_at(CubeFace::Top);
    viewport.camera.target = Vec3::new(1., 0.5, 0.);
    viewport.camera.keep_height(2.);
    viewport.display.grid = false;
    viewport.display.axes = false;
    let frame = viewport.camera.frame(rect, viewport.geometry.bounds);
    let at = |x| CursorProjection {
        frame,
        rect,
        pointer: frame.screen(rect, Vec3::new(x, 0.5, 0.)).unwrap(),
    };
    let Some(BoundaryPick::Selected(edge)) = viewport.geometry.part_pick(at(0.), None, 0., 0.3, 5.)
    else {
        panic!("edge")
    };
    let closed = viewport.geometry.pick(at(1.6).ray()).unwrap().to_owned();
    let Some(BoundaryPick::Selected(selection)) = viewport.geometry.combine_hits(
        Some(&edge),
        &edge.ids(),
        None,
        &[closed],
        egui::Modifiers::CTRL,
    ) else {
        panic!("mixed pick")
    };
    for mode in [
        SelectionOutline::VisibleContours,
        SelectionOutline::ThroughGeometry,
    ] {
        viewport.selection_outline = mode;
        let plain = harness.frame(&mut viewport, &[], true).1.unwrap();
        let mixed = harness
            .frame_parts(&mut viewport, &selection.ids(), true, Some(&selection))
            .1
            .unwrap();
        let changed = |x: usize| {
            (180..220).any(|y| {
                ((x - 3)..=x + 3).any(|i| {
                    let n = (y * 600 + i) * 4;
                    plain[n..n + 3] != mixed[n..n + 3]
                })
            })
        };
        assert_eq!(
            [100, 180, 260, 340, 420, 500].map(changed),
            [true, false, false, true, true, true],
            "{mode:?}"
        );
    }
}

const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

impl Viewport {
    /// Read the playback callback and the exported PNG on the same adapter.
    pub(crate) fn test_playback_and_png(
        &self,
        sources: &[CaptureSource],
    ) -> Vec<(Vec<u8>, Vec<u8>)> {
        let size = [320, 240];
        let mut harness = Harness::new(size);
        let mut target = CaptureTarget::new(harness.device.clone(), harness.queue.clone());
        sources
            .iter()
            .map(|source| {
                let playback = harness
                    .render_frame(true, |ui| self.show_capture_source(ui, source))
                    .1
                    .unwrap();
                let (tx, rx) = std::sync::mpsc::channel();
                target.render(source, size, size, false, move |frame| {
                    tx.send(frame).unwrap()
                });
                let frame = rx
                    .recv_timeout(std::time::Duration::from_secs(10))
                    .unwrap()
                    .unwrap();
                let (dimensions, pixels) = decode_surface_png(&frame.png().unwrap()).unwrap();
                assert_eq!(dimensions, size);
                (playback, pixels)
            })
            .collect()
    }
}

struct Harness {
    adapter: wgpu::AdapterInfo,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: egui_wgpu::Renderer,
    ctx: egui::Context,
    extent: wgpu::Extent3d,
    color: wgpu::Texture,
    color_view: wgpu::TextureView,
    depth: wgpu::TextureView,
}

impl Harness {
    fn new(size: [u32; 2]) -> Self {
        let software = std::env::var_os("FORMO_CONTOUR_SOFTWARE").is_some();
        let (adapter, device, queue) = crate::viewport::capture::test_device(software);
        eprintln!("FORMO contour renderer {:?}", adapter.get_info());
        let mut renderer = egui_wgpu::Renderer::new(
            &device,
            COLOR,
            egui_wgpu::RendererOptions {
                depth_stencil_format: Some(DEPTH_FORMAT),
                ..Default::default()
            },
        );
        let adapter = adapter.get_info();
        renderer.callback_resources.insert(ViewportGpus {
            format: COLOR,
            allow_equal_strokes: edges::equal_strokes_allowed(&adapter),
            panes: std::array::from_fn(|_| None),
            shared_faces: shared_faces::DeviceFaces::default(),
        });
        let extent = wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        };
        let color = texture(
            &device,
            "FORMO contour QA color",
            size,
            COLOR,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        let color_view = color.create_view(&Default::default());
        let depth = texture(
            &device,
            "FORMO contour QA depth",
            size,
            DEPTH_FORMAT,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        )
        .create_view(&Default::default());
        Self {
            adapter,
            device,
            queue,
            renderer,
            ctx: Default::default(),
            extent,
            color,
            color_view,
            depth,
        }
    }

    fn rect(&self) -> Rect {
        Rect::from_min_size(
            Pos2::ZERO,
            Vec2::new(self.extent.width as f32, self.extent.height as f32),
        )
    }

    fn frame(
        &mut self,
        viewport: &mut Viewport,
        selection: &[String],
        read_color: bool,
    ) -> ([f64; 2], Option<Vec<u8>>) {
        self.frame_parts(viewport, selection, read_color, None)
    }

    fn frame_parts(
        &mut self,
        viewport: &mut Viewport,
        selection: &[String],
        read_color: bool,
        part: Option<&Arc<PartSelection>>,
    ) -> ([f64; 2], Option<Vec<u8>>) {
        self.render_frame(read_color, |ui| {
            viewport.show_parts(
                ui,
                selection,
                ViewportTool::Select,
                true,
                false,
                &mut None,
                false,
                &Default::default(),
                part,
                None,
                SectionDisplay::default(),
            );
        })
    }

    fn render_frame(
        &mut self,
        read_color: bool,
        mut paint: impl FnMut(&mut egui::Ui),
    ) -> ([f64; 2], Option<Vec<u8>>) {
        let rect = self.rect();
        let start = Instant::now();
        let output = self.ctx.run(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::new())
                    .show(ctx, &mut paint);
            },
        );
        let shapes = self.ctx.tessellate(output.shapes, output.pixels_per_point);
        for (id, delta) in output.textures_delta.set {
            self.renderer
                .update_texture(&self.device, &self.queue, id, &delta);
        }
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.extent.width, self.extent.height],
            pixels_per_point: 1.0,
        };
        let commands =
            self.renderer
                .update_buffers(&self.device, &self.queue, &mut encoder, &shapes, &screen);
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            self.renderer
                .render(&mut pass.forget_lifetime(), &shapes, &screen);
        }
        let row = self.extent.width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let stride = row.div_ceil(align) * align;
        let readback = read_color.then(|| {
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: u64::from(stride) * u64::from(self.extent.height),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            encoder.copy_texture_to_buffer(
                self.color.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(stride),
                        rows_per_image: Some(self.extent.height),
                    },
                },
                self.extent,
            );
            let (tx, rx) = std::sync::mpsc::channel();
            (buffer, tx, rx)
        });
        let submission = self
            .queue
            .submit(commands.into_iter().chain([encoder.finish()]));
        let cpu_ms = start.elapsed().as_secs_f64() * 1000.0;
        let readback = readback.map(|(buffer, tx, rx)| {
            buffer
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
            (buffer, rx)
        });
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: None,
            })
            .expect("completed contour frame");
        let completed_ms = start.elapsed().as_secs_f64() * 1000.0;
        for id in output.textures_delta.free {
            self.renderer.free_texture(&id);
        }
        let bytes = readback.map(|(buffer, rx)| {
            rx.recv().unwrap().unwrap();
            let data = buffer.slice(..).get_mapped_range();
            data.chunks_exact(stride as usize)
                .flat_map(|padded| padded[..row as usize].iter().copied())
                .collect()
        });
        ([cpu_ms, completed_ms], bytes)
    }
}

#[test]
#[ignore = "requires a real WGPU adapter and color readback"]
fn perspective_paint_on_the_opposite_side_never_leaks_into_visible_pixels() {
    use crate::native::{Job, Projects};
    let original = Projects::default()
        .run(Job::Open {
            name: "双天井.fm".into(),
            bytes: include_bytes!("../../../tests/data/standalone/painted-profile.fm").to_vec(),
        })
        .unwrap()
        .mesh
        .unwrap()
        .triangles;
    assert!(!original.is_empty());
    let mut harness = Harness::new([704, 480]);
    let mut viewport = Viewport::empty(1);
    viewport.display = DisplayOptions {
        axes: false,
        grid: false,
        edges: false,
        ..Default::default()
    };
    // Use the actual triangulated FM. Change the paint of each side
    // independently. Only the side facing the camera can affect pixels.
    for perspective in [true, false] {
        for pitch in [0.2, -0.2] {
            let mut render = |change_front: Option<bool>| {
                let mut scene = RenderScene {
                    triangles: original.clone(),
                    ..Default::default()
                };
                for tri in &mut scene.triangles {
                    if let Some(front) = change_front {
                        let (rgb, rgba) = if front {
                            (&mut tri.color, &mut tri.material_rgba)
                        } else if let Some(BackMaterial::Paint {
                            color,
                            material_rgba,
                            ..
                        }) = &mut tri.back
                        {
                            (color, material_rgba)
                        } else {
                            panic!("missing back color");
                        };
                        *rgb = [240, 40, 20, 255];
                        *rgba = None;
                    }
                }
                viewport.set_scene(scene);
                viewport.camera.orthographic = !perspective;
                viewport.camera.pitch = pitch;
                viewport.fit();
                harness.frame(&mut viewport, &[], true).1.unwrap()
            };
            let reference = render(None);
            let changed = |bytes: Vec<u8>| {
                reference
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(bytes.as_chunks::<4>().0)
                    .filter(|(a, b)| a != b)
                    .count()
            };
            let visible = changed(render(Some(pitch > 0.)));
            let hidden = changed(render(Some(pitch < 0.)));
            eprintln!("perspective={perspective} pitch={pitch} visible={visible} hidden={hidden}");
            assert!(visible > 1_000, "the selected side is not visible");
            assert_eq!(hidden, 0, "opposite paint bled into the visible side");
        }
    }
}

#[test]
#[ignore = "requires a real WGPU adapter and color readback"]
fn depth_occludes_selected_groups_and_preserves_same_owner_material() {
    let size = [512, 384];
    let mut harness = Harness::new(size);
    let mut scene = RenderScene::default();
    let mut quad = |owner: &str, [x1, y1, x2, y2]: [f32; 4], z, color| {
        let points = [[x1, y1, z], [x2, y1, z], [x2, y2, z], [x1, y2, z]];
        for tri in [[0, 1, 2], [0, 2, 3]] {
            scene.triangles.push(Triangle {
                points: tri.map(|i| points[i]),
                object: Some(owner.to_owned()),
                color,
                ..Default::default()
            });
        }
    };
    // Two adjoining panels, with a differently colored strip in the left
    // owner. An unselected panel sits in front of part of their junction.
    quad("left", [-2.0, -1.0, -0.6, 1.0], 0.0, [40, 110, 170, 255]);
    quad("left", [-0.6, -1.0, 0.0, 1.0], 0.0, [60, 130, 190, 255]);
    quad("right", [0.0, -1.0, 2.0, 1.0], 0.0, [20, 150, 100, 255]);
    quad(
        "cover",
        [-0.35, -0.35, 0.35, 0.35],
        0.5,
        [150, 150, 150, 255],
    );
    scene.groups = vec!["left".to_owned(), "right".to_owned(), "cover".to_owned()];
    let mut viewport = Viewport::empty(1);
    viewport.set_scene(scene);
    viewport.display = DisplayOptions {
        axes: false,
        grid: false,
        edges: false,
        ..Default::default()
    };
    viewport.camera.look_at(CubeFace::Top);
    viewport.fit();
    let groups = ["left".to_owned(), "right".to_owned()];
    for perspective in [false, true] {
        viewport.camera.orthographic = !perspective;
        let rect = harness.rect();
        let frame = viewport.camera.frame(rect, viewport.geometry.bounds);
        viewport.selection_outline = SelectionOutline::VisibleContours;
        let mut contour = |theme| {
            harness.ctx.set_theme(theme);
            let ink = crate::chrome::context_colors(&harness.ctx)
                .marker
                .to_array();
            let plain = harness.frame(&mut viewport, &[], true).1.unwrap();
            let selected = harness.frame(&mut viewport, &groups, true).1.unwrap();
            let mut mask = Vec::with_capacity(plain.len() / 4);
            for (index, (a, b)) in plain
                .chunks_exact(4)
                .zip(selected.chunks_exact(4))
                .enumerate()
            {
                if a != b {
                    // The Rgba8Unorm harness uses fs_contours_gamma. Check
                    // the actual 92% overlay to within one code value.
                    let expected = [0, 1, 2]
                        .map(|i| (0.92 * f32::from(ink[i]) + 0.08 * f32::from(a[i])).round() as u8);
                    assert!(
                        (0..3).all(|i| b[i].abs_diff(expected[i]) <= 1) && b[3] == 255,
                        "{theme:?} perspective={perspective} pixel={index}: {a:?} -> {b:?}, expected {expected:?}"
                    );
                }
                mask.push(a != b);
            }
            mask
        };
        let mask = contour(egui::Theme::Light);
        assert!(
            mask == contour(egui::Theme::Dark),
            "theme changed the contour footprint"
        );
        let changed = mask.iter().filter(|pixel| **pixel).count();
        let same = mask.len() - changed;
        assert!(
            changed > 300 && changed < same / 12,
            "contour pixels: {changed}"
        );
        let differs_near = |point: Vec3| {
            let pos = frame.screen(rect, point).unwrap().round();
            let x = pos.x as i32;
            let y = pos.y as i32;
            (-2..=2).any(|dy| {
                (-2..=2).any(|dx| mask[(y + dy) as usize * size[0] as usize + (x + dx) as usize])
            })
        };
        assert!(differs_near(Vec3::new(0.0, 0.7, 0.0)), "group junction");
        assert!(
            !differs_near(Vec3::new(0.0, 0.0, 0.5)),
            "unselected occluder"
        );
        assert!(
            !differs_near(Vec3::new(-0.6, -0.7, 0.0)),
            "same owner material seam"
        );
    }
}

#[test]
#[ignore = "requires a real WGPU adapter and color readback"]
fn coplanar_faces_keep_priority_but_do_not_show_through_a_nearer_cover() {
    let size = [512, 384];
    let mut harness = Harness::new(size);
    let mut scene = RenderScene::default();
    // Deliberately draw the host last. A plain LessEqual test loses the inset.
    for (id, half, z, color) in [
        ("cover", 0.25, 0.001, [20, 220, 20, 255]),
        ("inset", 0.8, 0.0, [220, 20, 20, 255]),
        ("host", 1.2, 0.0, [20, 20, 220, 255]),
    ] {
        let points = [[-half, -half, z], [half, -half, z], [half, half, z], [-half, half, z]];
        for tri in [[0, 1, 2], [0, 2, 3]] {
            scene.triangles.push(Triangle {
                points: tri.map(|i| points[i]),
                object: Some(id.to_owned()),
                color,
                ..Default::default()
            });
        }
        if id == "inset" {
            scene.face_outlines.push(FaceOutline {
                object: id.to_owned(),
                loops: vec![points.to_vec()],
            });
        } else {
            scene.groups.push(id.to_owned());
        }
    }
    let mut view = Viewport::empty(1);
    view.set_scene(scene);
    view.display = DisplayOptions {
        axes: false,
        grid: false,
        edges: false,
        ..Default::default()
    };
    view.camera = Camera {
        pitch: 1.1,
        home_distance: Some(16.0),
        ..Default::default()
    };
    for orthographic in [false, true] {
        view.camera.orthographic = orthographic;
        let rect = harness.rect();
        let frame = view.camera.frame(rect, view.geometry.bounds);
        for (selection, channel) in [
            (vec![], 0),
            (vec!["inset".to_owned()], 0),
            (vec!["host".to_owned()], 2),
        ] {
            let pixels = harness.frame(&mut view, &selection, true).1.unwrap();
            for (x, expected) in [(0.0, 1), (0.55, channel), (1.0, 2)] {
                let p = frame.screen(rect, Vec3::new(x, 0.0, 0.0)).unwrap().round();
                for dy in -3..=3 {
                    for dx in -3..=3 {
                        let i = ((p.y as i32 + dy) * size[0] as i32 + p.x as i32 + dx) as usize * 4;
                        let rgb = &pixels[i..i + 3];
                        assert!(rgb[expected] > 120 && rgb[expected] == *rgb.iter().max().unwrap(),
                            "x={x}, orthographic={orthographic}, selected={selection:?}, rgb={rgb:?}");
                    }
                }
            }
        }
    }
}

#[derive(Deserialize)]
struct Fixture {
    mesh: RenderScene,
    objects: Vec<FixtureObject>,
}

#[derive(Deserialize)]
struct FixtureObject {
    id: String,
    name: String,
}

#[test]
#[ignore = "exclusive GPU benchmark, set FORMO_CONTOUR_FIXTURE and FORMO_CONTOUR_RESULTS"]
fn measure_pavilion_completed_frames() {
    let fixture = std::env::var_os("FORMO_CONTOUR_FIXTURE").expect("model snapshot JSON path");
    let folder = std::path::PathBuf::from(
        std::env::var_os("FORMO_CONTOUR_RESULTS").expect("results directory"),
    );
    let model: Fixture = serde_json::from_slice(&std::fs::read(fixture).unwrap()).unwrap();
    let ids: Vec<_> = ["Walls", "Glazing", "Canopy"]
        .map(|name| {
            model
                .objects
                .iter()
                .find(|item| item.name == name)
                .unwrap()
                .id
                .to_owned()
        })
        .into();
    let size = [1007, 659];
    let mut harness = Harness::new(size);
    let mut viewport = Viewport::empty(1);
    viewport.set_scene(model.mesh);
    let home = viewport.camera_pose();
    assert!(
        home.perspective,
        "sample should start in the IGZ's Perspective"
    );
    for (mode, name) in [
        (SelectionOutline::ThroughGeometry, "through"),
        (SelectionOutline::VisibleContours, "visible"),
    ] {
        viewport.selection_outline = mode;
        let (_, bytes) = harness.frame(&mut viewport, &ids, true);
        let image = CaptureFrame {
            size,
            rgba: bytes.unwrap(),
        }
        .png()
        .unwrap();
        std::fs::write(folder.join(format!("native-offscreen-{name}.png")), image).unwrap();
    }
    const WARMUP: usize = 24;
    const FRAMES: usize = 96;
    const ROUNDS: usize = 4;
    let mut samples = Vec::new();
    for round in 0..ROUNDS {
        let [first, second] = [
            SelectionOutline::ThroughGeometry,
            SelectionOutline::VisibleContours,
        ];
        for mode in if round % 2 == 0 {
            [first, second]
        } else {
            [second, first]
        } {
            viewport.selection_outline = mode;
            let mut timings = Vec::with_capacity(FRAMES);
            for i in 0..WARMUP + FRAMES {
                let phase = std::f32::consts::TAU * (i as f32 - WARMUP as f32) / FRAMES as f32;
                let mut pose = home;
                pose.orbit_for_benchmark(phase);
                viewport.apply_pose(&pose);
                let (timing, _) = harness.frame(&mut viewport, &ids, false);
                if i >= WARMUP {
                    timings.push(timing);
                }
            }
            samples.push(json!({ "round": round + 1, "mode": mode, "samples_ms": timings }));
        }
    }
    let adapter = &harness.adapter;
    let result = json!({
        "adapter": adapter.name, "backend": format!("{:?}", adapter.backend),
        "device_type": format!("{:?}", adapter.device_type),
        "driver": adapter.driver, "driver_info": adapter.driver_info, "canvas_px": size,
        "samples_per_round": FRAMES, "warmup_per_mode_per_round": WARMUP,
        "columns": ["cpu_submit_ms", "completed_frame_ms"],
        "comment": "Offscreen egui render, wgpu submit and wait for completion, no VSync and no readback in samples",
        "rounds": samples,
    });
    std::fs::write(
        folder.join("native-offscreen-frames.json"),
        serde_json::to_vec_pretty(&result).unwrap(),
    )
    .unwrap();
}
