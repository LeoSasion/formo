//! Opt-in scale measurements of the current model renderer and picking.
use super::*;
use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    io::{self, Write},
    mem::size_of,
};

const TARGET: [u32; 2] = [800, 500];
const PICK_SAMPLES: usize = 128;
const FRAME_SAMPLES: usize = 32;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

#[derive(Clone, Copy, PartialEq)]
enum Layout {
    Small,
    FewLarge,
    Repeated,
    Storeys,
}

impl Layout {
    fn parse(s: &str) -> Self {
        match s {
            "small" => Self::Small,
            "few-large" => Self::FewLarge,
            "repeated" => Self::Repeated,
            "storeys" => Self::Storeys,
            _ => panic!("unknown scale fixture {s}"),
        }
    }

    fn dimension(self, id: usize) -> usize {
        if self == Self::FewLarge && id.is_multiple_of(127) && id / 127 < 8 {
            32
        } else {
            1
        }
    }
}

struct Fixture {
    scene: RenderScene,
    centers: Vec<Vec3>,
    edit_id: String,
    edit_origin: Vec3,
    edit_span: crate::api::GroupSplice,
}

fn add_quad(scene: &mut RenderScene, object: &str, origin: Vec3, size: f32) {
    let points = [
        origin,
        origin + Vec3::X * size,
        origin + (Vec3::X + Vec3::Y) * size,
        origin + Vec3::Y * size,
    ];
    let points = points.map(|position| position.to_array());
    for winding in [[0, 1, 2], [0, 2, 3]] {
        scene.triangles.push(Triangle {
            points: winding.map(|i| points[i]),
            object: Some(object.to_owned()),
            color: [179, 172, 157, 255],
            ..Default::default()
        });
    }
    for i in 0..4 {
        scene.edges.push(Edge {
            points: [points[i], points[(i + 1) % 4]],
            object: Some(object.to_owned()),
            ..Default::default()
        });
    }
}

fn fixture(count: usize, layout: Layout) -> Fixture {
    let columns = count.isqrt().max(1);
    let mut scene = RenderScene::default();
    let mut centers = Vec::with_capacity(count);
    let mut selected = None;
    for i in 0..count {
        let (x, y, z) = match layout {
            Layout::Storeys => (i / 10 % columns, i / 10 / columns, i % 10),
            _ => (i % columns, i / columns, 0),
        };
        let origin = Vec3::new(x as f32 * 2., y as f32 * 2., z as f32 * 3.);
        let object = format!("object-{i}");
        let dimension = layout.dimension(i);
        let start = [scene.triangles.len(), scene.edges.len()];
        let tile = 0.8 / dimension as f32;
        for row in 0..dimension {
            for column in 0..dimension {
                let offset = Vec3::new(column as f32 * tile, row as f32 * tile, 0.);
                add_quad(&mut scene, &object, origin + offset, tile);
            }
        }
        centers.push(origin + Vec3::new(tile * 0.27, tile * 0.43, 0.));
        if layout == Layout::Repeated {
            // The existing wire represents each placed copy with world vertices.
            scene.instance_groups.push(object.clone());
            scene.instance_placements.insert(
                object.clone(),
                Mat4::from_translation(origin).to_cols_array(),
            );
        }
        if i == count / 2 {
            scene
                .frames
                .insert(object.clone(), Mat3::IDENTITY.to_cols_array_2d());
            let triangles = scene.triangles.len() - start[0];
            let edges = scene.edges.len() - start[1];
            selected = Some((
                object.clone(),
                origin,
                crate::api::GroupSplice {
                    triangles: [start[0], triangles, triangles],
                    edges: [start[1], edges, edges],
                },
            ));
        }
        scene.groups.push(object);
    }
    let (edit_id, edit_origin, edit_span) = selected.unwrap();
    Fixture {
        scene,
        centers,
        edit_id,
        edit_origin,
        edit_span,
    }
}

fn timings(mut ms: Vec<f64>) -> serde_json::Value {
    ms.sort_unstable_by(f64::total_cmp);
    let n = ms.len();
    if n == 0 {
        return serde_json::Value::Null;
    }
    json!({"n": n, "p50": (ms[(n - 1) / 2] + ms[n / 2]) / 2.,
           "p95": ms[(n * 95).div_ceil(100) - 1], "sum": ms.iter().sum::<f64>(),
           "min": ms[0], "max": ms[n - 1], "ordered_ms": ms})
}

struct Surface {
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    time: Option<(wgpu::QuerySet, wgpu::Buffer, wgpu::Buffer)>,
}

#[derive(Default)]
struct Frames {
    cpu: Vec<f64>,
    wait: Vec<f64>,
    gpu: Vec<f64>,
    prepare: Vec<f64>,
    geometry_bytes: u64,
    pose_bytes: u64,
    uniform_bytes: u64,
    static_hits: u32,
    no_geometry_write_frames: u32,
}

impl Frames {
    fn json(self) -> serde_json::Value {
        json!({
            "cpu_submit_ms": timings(self.cpu), "cpu_prepare_ms": timings(self.prepare),
            "submit_and_fence_ms": timings(self.wait), "gpu_model_pass_ms": timings(self.gpu),
            "model_buffer_upload_bytes":self.geometry_bytes, "pose_upload_bytes":self.pose_bytes,
            "uniform_upload_bytes":self.uniform_bytes, "static_draw_epoch_hits":self.static_hits,
            "no_geometry_write_frames":self.no_geometry_write_frames,
        })
    }
}

impl Surface {
    fn new(device: &wgpu::Device) -> Self {
        let target = |format| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("FORMO scale target"),
                    size: wgpu::Extent3d {
                        width: TARGET[0],
                        height: TARGET[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let time = device
            .features()
            .contains(wgpu::Features::TIMESTAMP_QUERY)
            .then(|| {
                let query = device.create_query_set(&wgpu::QuerySetDescriptor {
                    label: Some("FORMO scale pass timestamps"),
                    ty: wgpu::QueryType::Timestamp,
                    count: 2,
                });
                let buf = |usage| {
                    device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("FORMO scale timestamps"),
                        size: 16,
                        usage,
                        mapped_at_creation: false,
                    })
                };
                (
                    query,
                    buf(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC),
                    buf(wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ),
                )
            });
        Self {
            color: target(FORMAT),
            depth: target(wgpu::TextureFormat::Depth24Plus),
            time,
        }
    }

    fn frame(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        gpu: &mut Gpu,
        viewport: &Viewport,
        display: DisplayOptions,
        preview: Option<&TransformPreview>,
        frames: &mut Frames,
    ) {
        for counter in [
            &GEOMETRY_BYTES,
            &PLACEMENT_BYTES,
            &UNIFORM_BYTES,
            &PREPARE_NS,
        ] {
            counter.store(0, Ordering::Relaxed);
        }
        frames.static_hits += u32::from(
            gpu.draw_base
                .as_ref()
                .is_some_and(|old| Arc::ptr_eq(&old.draw_epoch, &viewport.geometry.draw_epoch)),
        );
        let started = Instant::now();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(TARGET[0] as f32, TARGET[1] as f32));
        let camera = viewport.camera.frame(rect, viewport.geometry.bounds);
        let selected = preview
            .and_then(|preview| preview.ids.first())
            .and_then(|id| viewport.geometry.ids.get(id))
            .copied()
            .unwrap_or(0.);
        let uniform = Uniform::view(camera, display, selected, false).with_edge_view(
            TARGET[0] as f32,
            TARGET[1] as f32,
            1.,
        );
        gpu.prepare(
            device,
            queue,
            &viewport.geometry,
            &uniform,
            display,
            preview,
        );
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("FORMO scale model pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.color,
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
                        load: wgpu::LoadOp::Clear(1.),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: self.time.as_ref().map(|(query_set, _, _)| {
                    wgpu::RenderPassTimestampWrites {
                        query_set,
                        beginning_of_pass_write_index: Some(0),
                        end_of_pass_write_index: Some(1),
                    }
                }),
                ..Default::default()
            });
            gpu.paint_backdrop(&mut pass);
            gpu.paint_model(&mut pass, display);
        }
        if let Some((query, resolve, read)) = &self.time {
            encoder.resolve_query_set(query, 0..2, resolve, 0);
            encoder.copy_buffer_to_buffer(resolve, 0, read, 0, 16);
        }
        queue.submit([encoder.finish()]);
        frames.cpu.push(started.elapsed().as_secs_f64() * 1000.);
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        frames.wait.push(started.elapsed().as_secs_f64() * 1000.);
        if let Some((_, _, read)) = &self.time {
            let (send, receive) = std::sync::mpsc::channel();
            read.slice(..)
                .map_async(wgpu::MapMode::Read, move |result| {
                    send.send(result).unwrap();
                });
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            receive.recv().unwrap().unwrap();
            let mapped = read.slice(..).get_mapped_range();
            let stamps: &[u64] = bytemuck::cast_slice(&mapped);
            frames.gpu.push(
                stamps[1].saturating_sub(stamps[0]) as f64
                    * queue.get_timestamp_period() as f64
                    * 1e-6,
            );
            drop(mapped);
            read.unmap();
        }
        let bytes = GEOMETRY_BYTES.load(Ordering::Relaxed);
        frames.no_geometry_write_frames += u32::from(bytes == 0);
        frames.geometry_bytes += bytes;
        frames.pose_bytes += PLACEMENT_BYTES.load(Ordering::Relaxed);
        frames.uniform_bytes += UNIFORM_BYTES.load(Ordering::Relaxed);
        frames
            .prepare
            .push(PREPARE_NS.load(Ordering::Relaxed) as f64 * 1e-6);
    }
}

fn container_bytes<T>(data: &Vec<T>) -> usize {
    data.capacity() * size_of::<T>()
}

fn cpu_geometry_bytes(geometry: &Geometry) -> usize {
    container_bytes(&geometry.triangles)
        + container_bytes(&geometry.line_segments)
        + container_bytes(&geometry.faces)
        + container_bytes(&geometry.edges)
        + container_bytes(&geometry.technical_lines)
        + container_bytes(&geometry.grid)
        + container_bytes(&geometry.axes)
        + geometry
            .face_pick_index
            .get()
            .map_or(0, face_pick::FacePickIndex::allocation_bytes)
        + geometry.edge_pick_blocks.get().map_or(0, container_bytes)
}

fn residency(stage: &str, device: &wgpu::Device, geometry: Option<&Geometry>) -> serde_json::Value {
    let allocator = device.generate_allocator_report().map(|report| json!({
        "allocated_bytes": report.total_allocated_bytes, "reserved_bytes": report.total_reserved_bytes,
        "allocations": report.allocations.len(), "blocks": report.blocks.len(),
    }));
    let result = json!({"stage":stage, "known_cpu_geometry_capacity_bytes":geometry.map(cpu_geometry_bytes),
        "wgpu_allocator":allocator});
    if std::env::var_os("FORMO_SCALE_READ_RESIDENCY").is_some() {
        println!("FORMO_SCALE_RESIDENCY {result}");
        io::stdout().flush().unwrap();
        let mut ack = String::new();
        assert_ne!(
            io::stdin().read_line(&mut ack).unwrap(),
            0,
            "missing residency acknowledgement"
        );
    }
    result
}

fn ray(center: Vec3) -> Ray {
    Ray {
        eye_position: None,
        origin: center + 0.9 * Vec3::Z,
        direction: -Vec3::Z,
        limit: 1.,
    }
}

fn measure_picking(geometry: &Geometry, centers: &[Vec3], scan_empty: bool) -> serde_json::Value {
    let before = Instant::now();
    let first = geometry.pick(ray(centers[0]));
    let first_pick_ms = before.elapsed().as_secs_f64() * 1000.;
    assert_eq!(first.as_deref(), Some("object-0"));
    let mut hits = Vec::with_capacity(PICK_SAMPLES);
    let mut misses = Vec::with_capacity(PICK_SAMPLES);
    let mut signature = DefaultHasher::new();
    for j in 0..PICK_SAMPLES {
        let i = j * 7919 % centers.len();
        let center = centers[i];
        let before = Instant::now();
        let hit = geometry.pick(ray(center));
        hits.push(before.elapsed().as_secs_f64() * 1000.);
        assert_eq!(hit.as_deref(), Some(format!("object-{i}").as_str()));
        hit.hash(&mut signature);
        let p = geometry.surface_at(ray(center)).unwrap();
        assert!(p.distance(center) < 0.001);
        for coordinate in p.to_array() {
            coordinate.to_bits().hash(&mut signature);
        }
        if scan_empty {
            let outside = center - Vec3::new(1.0, 0., 0.);
            let before = Instant::now();
            let hit = geometry.pick(ray(outside));
            misses.push(before.elapsed().as_secs_f64() * 1000.);
            assert!(hit.is_none());
        }
    }
    json!({"first_with_lazy_pick_bounds_ms":first_pick_ms,"hit_ms":timings(hits),
           "miss_ms":timings(misses), "hit_signature": format!("{:016x}", signature.finish())})
}

fn commit(
    viewport: &mut Viewport,
    layout: Layout,
    id: &str,
    origin: Vec3,
    span: crate::api::GroupSplice,
) {
    let delta = Vec3::new(0., 0., 0.125);
    if layout == Layout::Repeated {
        let mut patch = RenderScene::default();
        patch.instance_placements.insert(
            id.to_owned(),
            Mat4::from_translation(origin + delta).to_cols_array(),
        );
        patch
            .frames
            .insert(id.to_owned(), Mat3::IDENTITY.to_cols_array_2d());
        let object = crate::api::Object {
            profile_axis: None,
            #[cfg(not(target_arch = "wasm32"))]
            placement: None,
            #[cfg(not(target_arch = "wasm32"))]
            local_height_mm: None,
            #[cfg(not(target_arch = "wasm32"))]
            wall: None,
            id: id.to_owned(),
            name: id.to_owned(),
            kind: "group".into(),
            material: None,
            bounds: None,
            scale: None,
            texture_sides: [false; 2],
            depth: 0,
            layer: String::new(),
            hidden: false,
            locked: false,
            editable: true,
        };
        viewport
            .complete_placement_patch(&mut patch, &[object])
            .unwrap();
        viewport.set_scene_update(patch, None, false);
    } else {
        let translate = |p| (Vec3::from_array(p) + delta).to_array();
        let [tri_start, tri_len, _] = span.triangles;
        let [edge_start, edge_len, _] = span.edges;
        let mut patch = RenderScene {
            triangles: viewport.geometry.triangles[tri_start..tri_start + tri_len]
                .iter()
                .cloned()
                .map(|mut tri| {
                    tri.points = tri.points.map(translate);
                    tri
                })
                .collect(),
            edges: viewport.geometry.line_segments[edge_start..edge_start + edge_len]
                .iter()
                .cloned()
                .map(|mut edge| {
                    edge.points = edge.points.map(translate);
                    edge
                })
                .collect(),
            ..Default::default()
        };
        let spans = [span];
        viewport.complete_group_patch(&mut patch, &spans).unwrap();
        viewport.set_scene_update(patch, Some(&spans), false);
    }
}

#[cfg(windows)]
fn dxgi_luid(adapter: &wgpu::Adapter) -> Option<String> {
    // This borrows the selected adapter for a read-only description query.
    let raw = unsafe { adapter.as_hal::<wgpu::hal::api::Dx12>() }?;
    let desc = unsafe { raw.raw_adapter().GetDesc1() }.ok()?;
    Some(format!(
        "{:08X}_{:08X}",
        desc.AdapterLuid.HighPart as u32, desc.AdapterLuid.LowPart
    ))
}

#[cfg(not(windows))]
fn dxgi_luid(_: &wgpu::Adapter) -> Option<String> {
    None
}

#[test]
#[ignore = "exclusive native GPU and process residency scale measurement"]
fn measure_scene_scale() {
    let count: usize = std::env::var("FORMO_SCALE_OBJECTS")
        .unwrap()
        .parse()
        .unwrap();
    assert!(matches!(count, 1_000 | 10_000 | 100_000));
    let name = std::env::var("FORMO_SCALE_LAYOUT").unwrap();
    let layout = Layout::parse(&name);
    let instance = wgpu::Instance::default();
    let wanted = std::env::var("FORMO_TRACE_NATIVE_ADAPTER").ok();
    let wanted_luid = std::env::var("FORMO_TRACE_GPU_LUID").ok();
    let adapters = instance.enumerate_adapters(wgpu::Backends::PRIMARY);
    let available: Vec<_> = adapters
        .iter()
        .map(|adapter| (adapter.get_info(), dxgi_luid(adapter)))
        .collect();
    let adapter = adapters
        .into_iter()
        .find(|adapter| {
            let info = adapter.get_info();
            wanted
                .as_ref()
                .map_or(info.device_type == wgpu::DeviceType::DiscreteGpu, |name| {
                    &info.name == name
                })
                && wanted_luid
                    .as_ref()
                    .is_none_or(|luid| dxgi_luid(adapter).as_ref() == Some(luid))
        })
        .unwrap_or_else(|| panic!("no requested hardware adapter; available: {available:?}"));
    let info = adapter.get_info();
    let features = adapter.features() & wgpu::Features::TIMESTAMP_QUERY;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: features,
        ..Default::default()
    }))
    .unwrap();
    let surface = Surface::new(&device);
    let display = DisplayOptions {
        grid: false,
        ..Default::default()
    };
    let mut viewport = Viewport::empty(1);
    let mut gpu = Gpu::new(&device, FORMAT, false);
    surface.frame(
        &device,
        &queue,
        &mut gpu,
        &viewport,
        display,
        None,
        &mut Frames::default(),
    );
    let empty = residency("empty", &device, None);

    let Fixture {
        scene,
        mut centers,
        edit_id,
        edit_origin,
        edit_span,
    } = fixture(count, layout);
    let primitive_counts = [scene.triangles.len(), scene.edges.len()];
    let started = Instant::now();
    viewport.set_scene(scene);
    let cpu_build = started.elapsed().as_secs_f64() * 1000.;
    let mut load = Frames::default();
    surface.frame(
        &device, &queue, &mut gpu, &viewport, display, None, &mut load,
    );
    let pick = measure_picking(&viewport.geometry, &centers, true);
    let loaded = residency("loaded", &device, Some(&viewport.geometry));

    let mut preview = Frames::default();
    let mut selection = TransformPreview {
        ids: vec![edit_id.clone()].into(),
        matrix: Mat4::IDENTITY,
        copy: false,
    };
    for step in 1..=FRAME_SAMPLES {
        viewport.camera.yaw += 0.003;
        selection.matrix = Mat4::from_translation(Vec3::Z * step as f32 * 0.004);
        surface.frame(
            &device,
            &queue,
            &mut gpu,
            &viewport,
            display,
            Some(&selection),
            &mut preview,
        );
    }
    assert_eq!(preview.static_hits as usize, FRAME_SAMPLES);
    assert_eq!(preview.geometry_bytes, 0);
    let started = Instant::now();
    commit(&mut viewport, layout, &edit_id, edit_origin, edit_span);
    let cpu_commit = started.elapsed().as_secs_f64() * 1000.;
    let mut committed = Frames::default();
    surface.frame(
        &device,
        &queue,
        &mut gpu,
        &viewport,
        display,
        None,
        &mut committed,
    );
    if layout == Layout::Repeated {
        assert!(committed.pose_bytes > 0);
        assert_eq!(committed.static_hits, 1);
    }
    centers[count / 2].z += 0.125;
    let pick_after = measure_picking(&viewport.geometry, &centers, false);
    let edited = residency("edited", &device, Some(&viewport.geometry));
    drop((gpu, viewport));
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let dropped = residency("dropped", &device, None);
    println!(
        "FORMO_SCENE_SCALE {}",
        json!({
            "layout":name, "objects":count, "triangles":primitive_counts[0], "edges":primitive_counts[1],
        "target_px":TARGET, "adapter":info.name, "adapter_luid":dxgi_luid(&adapter),
        "vendor":info.vendor, "device_id":info.device,
            "backend":format!("{:?}",info.backend), "driver":info.driver, "driver_info":info.driver_info,
            "build_cpu_ms":cpu_build,"confirmed_edit_cpu_ms":cpu_commit,
            "load":load.json(), "orbit_and_transform_preview":preview.json(), "confirmed_edit":committed.json(),
            "picking":pick,"picking_after_edit":pick_after, "residency":[empty,loaded,edited,dropped],
        })
    );
}
