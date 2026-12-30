//! Opt-in offscreen measurement of the real egui viewport and WGPU render pass.
#[path = "viewport_scale_perf.rs"]
mod scale;

use super::*;
use serde_json::json;
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};

pub(super) static GEOMETRY_BYTES: AtomicU64 = AtomicU64::new(0);
pub(super) static PLACEMENT_BYTES: AtomicU64 = AtomicU64::new(0);
pub(super) static UNIFORM_BYTES: AtomicU64 = AtomicU64::new(0);
pub(super) static PREPARE_NS: AtomicU64 = AtomicU64::new(0);
pub(super) fn count_geometry(bytes: usize) {
    GEOMETRY_BYTES.fetch_add(bytes as u64, Ordering::Relaxed);
}

fn scene(count: usize, edit: usize) -> RenderScene {
    let mut scene = RenderScene::default();
    let cols = (count as f32).sqrt().ceil() as usize;
    for i in 0..count {
        let x = (i % cols) as f32;
        let y = (i / cols) as f32;
        let z = if edit == 2 || (edit == 1 && i == count / 2) {
            0.1
        } else {
            0.0
        };
        let p = [
            [x, y, z],
            [x + 0.8, y, z],
            [x + 0.8, y + 0.8, z],
            [x, y + 0.8, z],
        ];
        let id = Some(format!("tile-{i}"));
        for tri in [[0, 1, 2], [0, 2, 3]] {
            scene.triangles.push(Triangle {
                points: tri.map(|j| p[j]),
                color: [165, 150, 142, 255],
                object: id.clone(),
                ..Default::default()
            });
        }
        for i in 0..4 {
            scene.edges.push(Edge {
                points: [p[i], p[(i + 1) % 4]],
                object: id.clone(),
                ..Default::default()
            });
        }
        scene.groups.push(id.unwrap());
    }
    scene
}

fn percentiles(mut v: Vec<f64>) -> [f64; 2] {
    v.sort_unstable_by(f64::total_cmp);
    [v[v.len() / 2], v[(v.len() * 95 / 100).min(v.len() - 1)]]
}

#[test]
#[ignore = "run separately for comparable CPU timings"]
fn measure_group_patch_cpu() {
    let count = 4096;
    let mut viewport = Viewport::empty(1);
    viewport.set_scene(scene(count, 0));
    let triangle = count / 2 * 2;
    let edge = count / 2 * 4;
    let spans = [crate::api::GroupSplice {
        triangles: [triangle, 2, 2],
        edges: [edge, 4, 4],
    }];
    let mut timings: [Vec<f64>; 3] = Default::default();
    for round in 0..16 {
        // Alternate order so the cached path does not always run second.
        for cached in [round % 2 == 0, round % 2 != 0] {
            let mut input = scene(count, 1);
            if cached {
                input.triangles = input.triangles.drain(triangle..triangle + 2).collect();
                input.edges = input.edges.drain(edge..edge + 4).collect();
                input.groups.clear();
                let start = Instant::now();
                viewport.complete_group_patch(&mut input, &spans).unwrap();
                timings[2].push(start.elapsed().as_secs_f64() * 1000.);
            }
            let start = Instant::now();
            let cache = cached.then_some((viewport.geometry.as_ref(), spans.as_slice()));
            let rebuilt = Geometry::with_cache(input, cache);
            timings[usize::from(cached)].push(start.elapsed().as_secs_f64() * 1000.);
            std::hint::black_box(rebuilt);
        }
    }
    let [full, cached, splice] = timings.map(percentiles);
    println!(
        "FORMO_PATCH_CPU {}",
        json!({"objects":count,"samples":16,
        "full_build_ms_p50_p95":full, "cached_build_ms_p50_p95":cached,
        "merge_wire_slices_ms_p50_p95":splice})
    );
}

#[test]
#[ignore = "requires exclusive WGPU adapter access"]
fn measure_interaction_resources() {
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let features = adapter.features() & wgpu::Features::TIMESTAMP_QUERY;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: features,
        ..Default::default()
    }))
    .unwrap();
    let fmt = wgpu::TextureFormat::Rgba8Unorm;
    let size = [800, 500];
    let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(size[0] as f32, size[1] as f32));
    let extent = wgpu::Extent3d {
        width: size[0],
        height: size[1],
        depth_or_array_layers: 1,
    };
    let target = |format| {
        device
            .create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default())
    };
    let color = target(fmt);
    let depth = target(wgpu::TextureFormat::Depth24Plus);
    let timestamp = features.contains(wgpu::Features::TIMESTAMP_QUERY).then(|| {
        let queries = device.create_query_set(&wgpu::QuerySetDescriptor {
            label: None,
            ty: wgpu::QueryType::Timestamp,
            count: 2,
        });
        let buf = |usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: 16,
                usage,
                mapped_at_creation: false,
            })
        };
        (
            queries,
            buf(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC),
            buf(wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ),
        )
    });
    let mut results = vec![];
    for count in [16usize, 4096] {
        let mut viewport = Viewport::empty(1);
        let ctx = egui::Context::default();
        let mut renderer = egui_wgpu::Renderer::new(
            &device,
            fmt,
            egui_wgpu::RendererOptions {
                depth_stencil_format: Some(wgpu::TextureFormat::Depth24Plus),
                ..Default::default()
            },
        );
        renderer.callback_resources.insert(ViewportGpus {
            format: fmt,
            allow_equal_strokes: false,
            panes: std::array::from_fn(|_| None),
            shared_faces: shared_faces::DeviceFaces::default(),
        });
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: size,
            pixels_per_point: 1.0,
        };
        let id = format!("tile-{}", count / 2);
        let selected = vec![id];
        let mut frame = |viewport: &mut Viewport, events, tool: ViewportTool| {
            GEOMETRY_BYTES.store(0, Ordering::Relaxed);
            UNIFORM_BYTES.store(0, Ordering::Relaxed);
            PREPARE_NS.store(0, Ordering::Relaxed);
            let start = Instant::now();
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(canvas),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new())
                        .show(ctx, |ui| {
                            viewport.show_selection(ui, &selected, tool);
                        });
                },
            );
            let shapes = ctx.tessellate(output.shapes, output.pixels_per_point);
            for (id, texture) in output.textures_delta.set {
                renderer.update_texture(&device, &queue, id, &texture);
            }
            let mut encoder = device.create_command_encoder(&Default::default());
            let commands = renderer.update_buffers(&device, &queue, &mut encoder, &shapes, &screen);
            {
                let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("bench viewport"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &color,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &depth,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.),
                            store: wgpu::StoreOp::Discard,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: timestamp.as_ref().map(|(q, _, _)| {
                        wgpu::RenderPassTimestampWrites {
                            query_set: q,
                            beginning_of_pass_write_index: Some(0),
                            end_of_pass_write_index: Some(1),
                        }
                    }),
                    ..Default::default()
                });
                renderer.render(&mut pass.forget_lifetime(), &shapes, &screen);
            }
            if let Some((q, res, read)) = &timestamp {
                encoder.resolve_query_set(q, 0..2, res, 0);
                encoder.copy_buffer_to_buffer(res, 0, read, 0, 16);
            }
            let _submission = queue.submit(commands.into_iter().chain([encoder.finish()]));
            let cpu = start.elapsed().as_secs_f64() * 1000.;
            let gpu = timestamp.as_ref().map(|(_, _, read)| {
                let (tx, rx) = std::sync::mpsc::channel();
                read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                    tx.send(r).unwrap();
                });
                device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                rx.recv().unwrap().unwrap();
                let bytes = read.slice(..).get_mapped_range();
                let stamps: &[u64] = bytemuck::cast_slice(&bytes);
                let ms =
                    (stamps[1] - stamps[0]) as f64 * queue.get_timestamp_period() as f64 * 1e-6;
                drop(bytes);
                read.unmap();
                ms
            });
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            let completed = start.elapsed().as_secs_f64() * 1000.;
            for id in output.textures_delta.free {
                renderer.free_texture(&id);
            }
            (
                cpu,
                completed,
                gpu,
                GEOMETRY_BYTES.load(Ordering::Relaxed),
                UNIFORM_BYTES.load(Ordering::Relaxed),
                PREPARE_NS.load(Ordering::Relaxed) as f64 * 1e-6,
            )
        };
        // Warm pipelines, font atlas and one empty draw before measuring geometry.
        frame(&mut viewport, vec![], ViewportTool::Select);
        for (operation, edit) in [("load", 0), ("edit_one", 1), ("edit_all", 2)] {
            let input = scene(count, edit);
            let build = Instant::now();
            viewport.set_scene(input);
            let build_ms = build.elapsed().as_secs_f64() * 1000.;
            let (cpu, complete, gpu, bytes, uniform, prep) =
                frame(&mut viewport, vec![], ViewportTool::Select);
            results.push(json!({"objects":count,"operation":operation,"geometry_ms":build_ms,"cpu_submit_ms":cpu,"completed_ms":complete,"gpu_pass_ms":gpu,"geometry_bytes":bytes,"uniform_bytes":uniform,"prepare_ms":prep}));
        }
        let geometry = &viewport.geometry;
        let (cage, axes) = geometry.scale_bounds(&selected).unwrap();
        let grip = edit::grips(cage, axes)
            .into_iter()
            .find(|h| h.mask() == [true, false, false])
            .unwrap();
        let projection = viewport.camera.frame(canvas, geometry.bounds);
        let start = projection
            .screen(canvas, Vec3::from_array(grip.handle))
            .unwrap();
        let mut cpu = vec![];
        let mut complete = vec![];
        let mut gpu = vec![];
        let mut prep = vec![];
        let mut total_bytes = 0;
        let mut uniform_bytes = 0;
        let mut hits = 0;
        for i in 0..100 {
            let events = vec![egui::Event::PointerMoved(
                start + Vec2::new(0.25 * i as f32, 0.125 * i as f32),
            )];
            let (c, f, g, b, u, p) = frame(
                &mut viewport,
                events,
                ViewportTool::Scale {
                    grip: Some(grip),
                    about_center: false,
                    uniform: false,
                },
            );
            cpu.push(c);
            complete.push(f);
            gpu.extend(g);
            prep.push(p);
            total_bytes += b;
            uniform_bytes += u;
            hits += u32::from(b == 0);
        }
        results.push(json!({"objects":count,"operation":"scale_100","cpu_submit_ms_p50_p95":percentiles(cpu),"input_to_gpu_completion_ms_p50_p95":percentiles(complete),"gpu_pass_ms_p50_p95":(!gpu.is_empty()).then(||percentiles(gpu)),"geometry_bytes":total_bytes,"frames_without_geometry_upload":hits,"uniform_bytes":uniform_bytes,"prepare_ms_p50_p95":percentiles(prep)}));
    }
    let output = json!({"adapter":adapter.get_info().name,"backend":format!("{:?}",adapter.get_info().backend),"results":results});
    println!("FORMO_RENDER_METRICS {}", output);
}

#[test]
#[ignore = "exclusive CPU benchmark on dense geometry"]
fn measure_dense_transform_snap() {
    use std::hash::{Hash, Hasher};
    let geometry = Geometry::new(scene(4096, 0));
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800., 500.));
    let mut camera = Camera::default();
    camera.target = geometry.bounds.center();
    let frame = camera.frame(rect, geometry.bounds);
    let start = ConstructionPoint {
        position: [0.; 3],
        normal: [0., 0., 1.],
    };
    let mut output = vec![];
    for (name, tool) in [
        ("move", ViewportTool::Move(Some(start))),
        (
            "rotate",
            ViewportTool::Rotate {
                center: Some(start.into()),
                arm: Some([1., 0., 0.]),
            },
        ),
    ] {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        let mut timings = vec![];
        for i in 0..100 {
            let p = Vec3::new(10.23 + i as f32 * 0.32, 20.48 + i as f32 * 0.16, 0.);
            let pointer = frame.screen(rect, p).unwrap();
            let cursor = CursorProjection {
                frame,
                rect,
                pointer,
            };
            let begin = Instant::now();
            let result = std::hint::black_box(geometry.construction(cursor, tool)).unwrap();
            timings.push(begin.elapsed().as_secs_f64() * 1000.);
            result.point.position.map(f32::to_bits).hash(&mut hash);
            result.point.normal.map(f32::to_bits).hash(&mut hash);
            result
                .inference
                .as_ref()
                .map(std::mem::discriminant)
                .hash(&mut hash);
            result
                .edge
                .map(|e| e.map(|p| p.map(f32::to_bits)))
                .hash(&mut hash);
            result.object.hash(&mut hash);
        }
        let total = timings.iter().sum::<f64>();
        output.push(json!({"tool":name,"samples":100,"ms_p50_p95":percentiles(timings),"total_ms":total,"snap_signature":format!("{:016x}",hash.finish())}));
    }
    println!(
        "FORMO_DENSE_SNAP {}",
        serde_json::to_string(&output).unwrap()
    );
}

#[test]
fn box_select_keeps_order_and_distinguishes_crossing_from_containment() {
    let rect = Rect::from_center_size(Pos2::ZERO, Vec2::splat(2.));
    let area = Rect::from_center_size(Pos2::ZERO, Vec2::splat(1.));
    let mut frame = Camera::default().frame(rect, Bounds::default());
    frame.transform = Mat4::IDENTITY; // Use clip coordinates, with z between 0 and 1.
    let center = [0., 0., 0.5];
    let clipped = [0.1, 0.1, -0.1];
    let left = [-0.8, 0., 0.5];
    let right = [0.8, 0., 0.5];
    let edge = |id: &str, points| Edge {
        object: Some(id.into()),
        points,
        ..Default::default()
    };
    let mut g = Geometry::default();
    g.triangles.push(Triangle {
        object: Some("partial".into()),
        points: [clipped, left, center],
        ..Default::default()
    });
    g.line_segments = vec![
        edge("inside", [center, [0.2, 0., 0.5]]),
        edge("clipped", [center, clipped]),
        edge("mixed", [center, [0., 0.2, 0.5]]),
        edge("mixed", [right, [0.9, 0., 0.5]]),
        edge("across", [left, right]),
        edge("across", [right, [0.9, 0., 0.5]]),
    ];
    for _ in 0..2 {
        assert_eq!(g.box_select(frame, rect, area, false), ["inside"]);
        assert_eq!(
            g.box_select(frame, rect, area, true),
            ["across", "inside", "mixed", "partial"]
        );
        g.line_segments.reverse();
    }
}

#[test]
fn picking_blocks_match_full_scan_in_perspective_and_elevation() {
    let make = || {
        let mut raw = scene(1_100, 0);
        // Overlapping projections force visibility checks against an intervening face.
        for (idx, tri) in raw.triangles.iter_mut().enumerate() {
            for p in &mut tri.points {
                p[2] = (idx / 2 % 4) as f32 * 0.25;
            }
        }
        for (idx, edge) in raw.edges.iter_mut().enumerate() {
            for p in &mut edge.points {
                p[2] = (idx / 4 % 4) as f32 * 0.25;
            }
        }
        Geometry::new(raw)
    };
    let accelerated = make();
    let full = make();
    assert!(full.edge_pick_blocks.set(vec![]).is_ok());
    assert!(full.face_pick_index.set(face_pick::FacePickIndex::Blocks(vec![])).is_ok());
    let rect = Rect::from_min_size(Pos2::new(20., 31.), Vec2::new(480., 320.));
    for side in [None, Some(CubeFace::Top), Some(CubeFace::Front)] {
        let mut camera = Camera::default();
        camera.target = accelerated.bounds.center();
        if let Some(side) = side {
            camera.look_at(side);
        }
        let frame = camera.frame(rect, accelerated.bounds);
        for ix in 0..18 {
            for iy in 0..12 {
                let pointer = Pos2::new(14.0 + ix as f32 * 28.1, 25.0 + iy as f32 * 27.3);
                let cursor = CursorProjection {
                    frame,
                    rect,
                    pointer,
                };
                for mode in [EdgePick::Erase, EdgePick::Snap(None)] {
                    let hit = |g: &Geometry| {
                        g.edge_at(cursor, mode).map(|h| {
                            (
                                h.edge.object.clone(),
                                h.point,
                                h.distance.to_bits(),
                                h.endpoint,
                            )
                        })
                    };
                    assert_eq!(hit(&accelerated), hit(&full));
                }
                let pick = |g: &Geometry| {
                    g.first_hit(cursor.ray())
                        .map(|(depth, t)| (t.object.clone(), depth.to_bits()))
                };
                assert_eq!(pick(&accelerated), pick(&full));
            }
        }
    }
}

#[test]
#[ignore = "requires an exclusive WGPU adapter"]
fn empty_storage_is_shared_until_first_payload() {
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    let mut gpu = Gpu::new(&device, wgpu::TextureFormat::Rgba8Unorm, false);
    assert_eq!(gpu.member_records, gpu.placements.records);
    let mut initial = Geometry::new(scene(2, 0));
    initial
        .instance_placements
        .insert("tile-0".into(), Mat4::IDENTITY);
    let mut moved = Geometry::new(scene(2, 0));
    moved.draw_epoch = Arc::clone(&initial.draw_epoch);
    moved
        .instance_placements
        .insert("tile-0".into(), Mat4::from_translation(Vec3::X));
    let initial = Arc::new(initial);
    let moved = Arc::new(moved);
    let selection = TransformPreview {
        ids: ["tile-0".into(), "tile-1".into()].into(),
        matrix: Mat4::from_scale(Vec3::new(-1., 1., 1.)),
        copy: false,
    };
    let mut uniform = Uniform::zeroed();
    uniform.transform = Mat4::IDENTITY.to_cols_array_2d();
    uniform.edge_view = [800., 500., 1., 0.];
    let prepare = |gpu: &mut Gpu, geometry: &Arc<Geometry>, preview: Option<&TransformPreview>| {
        gpu.prepare(
            &device,
            &queue,
            geometry,
            &uniform,
            DisplayOptions::default(),
            preview,
        );
    };
    prepare(&mut gpu, &initial, Some(&selection));
    assert!(gpu.member_records.size() < gpu.empty_records.size());
    assert_ne!(gpu.member_records, gpu.empty_records);
    assert_eq!(gpu.placements.records, gpu.empty_records);
    prepare(&mut gpu, &moved, None);
    assert_eq!(gpu.member_records, gpu.empty_records);
    assert_eq!(gpu.placements.records.size(), gpu.empty_records.size());
    assert_ne!(gpu.placements.records, gpu.empty_records);
    prepare(&mut gpu, &moved, Some(&selection));
    assert_ne!(gpu.member_records, gpu.placements.records);
    prepare(&mut gpu, &initial, None);
    assert_eq!(gpu.member_records, gpu.empty_records);
    assert_eq!(gpu.placements.records, gpu.empty_records);
    queue.submit([]);
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
}

#[test]
#[ignore = "requires an exclusive GPU for repeated component placement measurements"]
fn measure_component_commits() {
    let path = std::env::var("FORMO_INSTANCE_FIXTURE").unwrap();
    let fixture: Vec<serde_json::Value> =
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    let display = DisplayOptions {
        axes: false,
        grid: false,
        ..Default::default()
    };
    let mut uniform = Uniform::zeroed();
    uniform.transform = Mat4::IDENTITY.to_cols_array_2d();
    uniform.edge_view = [800., 500., 1., 0.];
    let mut rows = Vec::new();
    for round in 0..8 {
        let mut v = Viewport::empty(1);
        let mut gpu = Gpu::new(&device, wgpu::TextureFormat::Rgba8Unorm, false);
        for ack in &fixture {
            let mut mesh: RenderScene = serde_json::from_value(ack["mesh"].clone()).unwrap();
            let full = ack["name"] == "baseline";
            let poses = &ack["poses"];
            if full {
                mesh.instance_placements = serde_json::from_value(poses.clone()).unwrap();
                v.set_scene(mesh);
            } else {
                mesh.triangles.clear();
                mesh.edges.clear();
                let ids: Vec<String> = serde_json::from_value(ack["ids"].clone()).unwrap();
                mesh.instance_placements = ids
                    .iter()
                    .map(|id| {
                        (
                            id.clone(),
                            serde_json::from_value(poses[id].clone()).unwrap(),
                        )
                    })
                    .collect();
                let objects =
                    serde_json::from_value::<Vec<crate::api::Object>>(ack["objects"].clone())
                        .unwrap();
                v.complete_placement_patch(&mut mesh, &objects).unwrap();
                v.set_scene_update(mesh, None, false);
            }
            GEOMETRY_BYTES.store(0, Ordering::Relaxed);
            PREPARE_NS.store(0, Ordering::Relaxed);
            PLACEMENT_BYTES.store(0, Ordering::Relaxed);
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            let started = Instant::now();
            gpu.prepare(&device, &queue, &v.geometry, &uniform, display, None);
            queue.submit([]);
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            if !full {
                assert_eq!(
                    GEOMETRY_BYTES.load(Ordering::Relaxed),
                    0,
                    "static instance geometry uploaded for {}",
                    ack["name"]
                );
            }
            rows.push(json!({"round":round,"op":ack["name"],"placement_bytes":PLACEMENT_BYTES.load(Ordering::Relaxed),"prepare_through_fence_ms":started.elapsed().as_secs_f64()*1000.,"geometry_bytes":GEOMETRY_BYTES.load(Ordering::Relaxed),"prepare_ms":PREPARE_NS.load(Ordering::Relaxed) as f64/1e6}));
        }
    }
    println!(
        "FORMO_COMPONENT_COMMITS {}",
        json!({"adapter":adapter.get_info().name,"backend":format!("{:?}",adapter.get_info().backend),"results":rows})
    );
}

#[test]
#[ignore = "requires exclusive WGPU adapter and queue access"]
fn measure_gpu_upload_fence() {
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    let mut gpu = Gpu::new(&device, wgpu::TextureFormat::Rgba8Unorm, false);
    let display = DisplayOptions::default();
    let mut uniform = Uniform::zeroed();
    uniform.transform = Mat4::IDENTITY.to_cols_array_2d();
    uniform.edge_view = [800., 500., 1., 0.];
    let positions = [0, 1, 2].map(|state| Arc::new(Geometry::new(scene(4096, state))));
    let mut rows = Vec::new();
    for round in 0..12 {
        for (name, index) in [("reset", 0), ("idle", 0), ("edit_one", 1), ("edit_all", 2)] {
            queue.submit([]);
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            GEOMETRY_BYTES.store(0, Ordering::Relaxed);
            let start = Instant::now();
            gpu.prepare(&device, &queue, &positions[index], &uniform, display, None);
            let prepared = start.elapsed().as_secs_f64() * 1000.;
            queue.submit([]);
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            rows.push(json!({"round":round,"op":name,"prepare_ms":prepared, "prepare_through_fence_ms":start.elapsed().as_secs_f64()*1000., "geometry_bytes":GEOMETRY_BYTES.load(Ordering::Relaxed)}));
        }
    }
    println!(
        "FORMO_UPLOAD_FENCE {}",
        json!({"adapter":adapter.get_info().name,"backend":format!("{:?}",adapter.get_info().backend),"results":rows})
    );
}
