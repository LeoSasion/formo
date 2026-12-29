//! Screen-space model strokes shared by the viewport and image capture.

use glam::Vec4;

use super::*;
use crate::app::appearance::{EndpointType, ProfileCap};

const BOUNDARY: u32 = 1;
const SOFT: u32 = 2;
const OUTSIDE: u32 = 4;
const START: u32 = 8;
const END: u32 = 16;
const PAINT: u32 = 32;
const LOOSE: u32 = 64;

// Alternating boundaries in quarter millimetres, then the period. A
// zero-width interval cannot draw. All ten built-ins are exact at this scale.
fn dash_intervals(kind: formo_api::LineType) -> [u32; 2] {
    let mut row = [0u8; 8];
    let mut end = 0;
    for (i, &piece) in kind.pattern().iter().enumerate() {
        end += (4. * piece) as u8;
        row[i] = end;
    }
    row[6] = end;
    [
        u32::from_le_bytes([row[0], row[1], row[2], row[3]]),
        u32::from_le_bytes([row[4], row[5], row[6], 0]),
    ]
}

pub(super) fn regular_edges(display: DisplayOptions) -> bool {
    display.edges
        || display
            .appearance
            .is_some_and(|style| style.face_mode == FaceMode::Wireframe)
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(super) struct ModelEdge {
    pub(super) points: [[f32; 3]; 2],
    normals: [[f32; 3]; 2],
    object: f32,
    flags: u32,
    dash: [u32; 2],
}

impl ModelEdge {
    const ATTRIBUTES: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![
        0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32x3,
        4 => Float32, 5 => Uint32, 6 => Uint32x2
    ];

    pub(super) fn new(edge: &Edge, object: f32) -> Self {
        let [start, end] = edge.caps.unwrap_or([true; 2]);
        let flag = |value, mask| if value { mask } else { 0 };
        // Only outside geometry uses the fade byte. Reuse the high three
        // bytes for paint on in-scope model edges and their endpoint markers.
        let color = match edge.material_color {
            Some([r, g, b]) if !edge.outside || edge.outside_fade == Some(0) => {
                PAINT | u32::from_le_bytes([0, r, g, b])
            }
            _ => u32::from(edge.outside_fade.unwrap_or(191)) << 8,
        };
        Self {
            points: edge.points,
            normals: edge.normals,
            dash: if edge.custom_dash[1] != 0 {
                edge.custom_dash
            } else {
                dash_intervals(edge.linetype)
            },
            object,
            flags: flag(edge.boundary, BOUNDARY)
                | flag(edge.loose, LOOSE)
                | flag(edge.soft, SOFT)
                | flag(edge.outside, OUTSIDE)
                | flag(start, START)
                | flag(end, END)
                | color,
        }
    }
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct Marker {
    point: [f32; 3],
    slope: [f32; 2],
    object: f32,
    flags: u32,
}

impl Marker {
    const ATTRIBUTES: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
        0 => Float32x3, 1 => Float32x2, 2 => Float32, 3 => Uint32
    ];
}

#[derive(Clone, Copy, PartialEq)]
struct MarkerKey {
    transform: [[f32; 4]; 4],
    regular: bool,
    profiles: bool,
}

struct StrokePipelines {
    shader: wgpu::ShaderModule,
    layout: wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
}

impl StrokePipelines {
    fn create(
        &self,
        device: &wgpu::Device,
        vertex: &str,
        fragments: [&str; 2],
        array_stride: u64,
        attributes: &[wgpu::VertexAttribute],
    ) -> wgpu::RenderPipeline {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("FORMO model strokes"),
            layout: Some(&self.layout),
            vertex: wgpu::VertexState {
                module: &self.shader,
                entry_point: Some(vertex),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride,
                    attributes,
                    step_mode: wgpu::VertexStepMode::Instance,
                }],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth24Plus,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &self.shader,
                entry_point: Some(fragments[usize::from(self.format.is_srgb())]),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: self.format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview: None,
            cache: None,
        })
    }
}

pub(super) struct ModelEdges {
    pipelines: StrokePipelines,
    strokes: wgpu::RenderPipeline,
    equal_strokes: Option<wgpu::RenderPipeline>,
    allow_equal_strokes: bool,
    pub(super) equal_strokes_active: bool,
    #[cfg(test)]
    pub(super) equal_test: Option<bool>,
    markers: Option<wgpu::RenderPipeline>,
    stroke_buffer: Option<DrawBuffer>,
    marker_buffer: Option<wgpu::Buffer>,
    stroke_count: u32,
    marker_count: u32,
    marker_key: Option<MarkerKey>,
    draw_strokes: bool,
    draw_markers: bool,
}

fn equal_strokes_supported(adapter: &wgpu::AdapterInfo, linux: bool) -> bool {
    linux
        && adapter.backend == wgpu::Backend::Vulkan
        && adapter.device_type == wgpu::DeviceType::Cpu
        && adapter.name.starts_with("llvmpipe")
}

pub(super) fn equal_strokes_allowed(adapter: &wgpu::AdapterInfo) -> bool {
    // The diagnostic flag can opt out on a supported adapter.
    equal_strokes_supported(adapter, cfg!(target_os = "linux"))
        && std::env::var_os("FORMO_EQUAL_STROKE").is_none_or(|value| value == "1")
}

impl ModelEdges {
    pub(super) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        camera: &wgpu::BindGroupLayout,
        shader: &wgpu::ShaderModule,
        allow_equal_strokes: bool,
    ) -> Self {
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("FORMO model strokes"),
            bind_group_layouts: &[camera],
            push_constant_ranges: &[],
        });
        let pipelines = StrokePipelines { shader: shader.clone(), layout, format };
        let strokes = pipelines.create(
            device,
            "vs_stroke",
            ["fs_stroke_gamma", "fs_stroke_linear"],
            std::mem::size_of::<ModelEdge>() as u64,
            &ModelEdge::ATTRIBUTES,
        );
        Self {
            pipelines,
            strokes,
            equal_strokes: None,
            allow_equal_strokes,
            equal_strokes_active: false,
            #[cfg(test)]
            equal_test: None,
            markers: None,
            stroke_buffer: None,
            marker_buffer: None,
            stroke_count: 0,
            marker_count: 0,
            marker_key: None,
            draw_strokes: false,
            draw_markers: false,
        }
    }

    pub(super) fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        previous: &[ModelEdge],
        edges: &[ModelEdge],
    ) {
        DrawBuffer::update(&mut self.stroke_buffer, device, queue, previous, edges);
        self.stroke_count = edges.len() as u32;
        self.marker_key = None;
    }

    pub(super) fn invalidate_markers(&mut self) {
        self.marker_key = None;
    }

    pub(super) fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        geometry: &Geometry,
        display: DisplayOptions,
        uniform: &mut Uniform,
    ) {
        let style = display.appearance;
        let regular = regular_edges(display);
        let profiles = style.is_some_and(|s| s.profiles);
        let marker = style.filter(|s| s.endpoints && s.endpoint_type != EndpointType::Default);
        self.equal_strokes_active = false;
        self.draw_strokes = self.stroke_count > 0 && (regular || profiles);
        self.draw_markers = self.draw_strokes && marker.is_some();
        if !self.draw_strokes {
            return;
        }

        let matrix = Mat4::from_cols_array_2d(&uniform.transform);
        let plane_matrix = matrix.inverse().transpose();
        uniform.plane_to_clip = plane_matrix.to_cols_array_2d();
        let eye = Vec4::from_array(uniform.eye_and_fog_start).truncate();
        let forward = Vec4::from_array(uniform.forward_and_fog_end).truncate();
        let (near, range) = style
            .filter(|s| s.depth_cue)
            .and(geometry.edge_bounds)
            .map_or((0.0, 1.0), |bounds| depth_range(bounds, eye, forward));
        uniform.edge_style = [
            style
                .filter(|s| s.profiles)
                .map_or(0.0, |s| f32::from(s.profile_width)),
            style
                .filter(|s| s.depth_cue)
                .map_or(1.0, |s| f32::from(s.depth_cue_width)),
            style
                .filter(|s| s.extensions)
                .map_or(0.0, |s| f32::from(s.extension_length)),
            style
                .filter(|s| s.endpoints && s.endpoint_type == EndpointType::Default)
                .map_or(0.0, |s| f32::from(s.endpoint_length)),
        ];
        let cap = style.map_or(0.0, |s| match s.profile_cap {
            ProfileCap::Butt => 0.0,
            ProfileCap::Round => 1.0,
            ProfileCap::Square => 2.0,
            ProfileCap::RoundExtended => 3.0,
        });
        uniform.edge_depth = [near, range, f32::from(u8::from(regular)), cap];
        let equal_requested = self.allow_equal_strokes;
        #[cfg(test)]
        let equal_requested = self.equal_test.unwrap_or(equal_requested);
        self.equal_strokes_active = equal_requested && uniform.fog[3] == 0.0
            && style.is_none_or(|s| !s.xray)
            && uniform.edge_view[2].is_finite() && uniform.edge_view[2] > 0.0
            && uniform.edge_style[0] <= 1.0 && uniform.edge_style[1] == 1.0
            && uniform.edge_style[2] == 0.0 && uniform.edge_style[3] == 0.0
            && cap == 0.0
            && style.is_none_or(|s| !(s.depth_cue || s.extensions || s.endpoints));
        if self.equal_strokes_active {
            self.equal_strokes.get_or_insert_with(|| {
                self.pipelines.create(
                    device,
                    "vs_stroke_equal",
                    ["fs_stroke_equal_gamma", "fs_stroke_equal_linear"],
                    std::mem::size_of::<ModelEdge>() as u64,
                    &ModelEdge::ATTRIBUTES,
                )
            });
        }
        if let Some(style) = marker {
            let shape = match style.endpoint_type {
                EndpointType::Default => 0.0,
                EndpointType::Round => 1.0,
                EndpointType::Square => 2.0,
                EndpointType::Triangle => 3.0,
            };
            uniform.edge_marker = [f32::from(style.endpoint_size), shape, 0.0, 0.0];
        }
        let key = MarkerKey {
            transform: uniform.transform,
            regular,
            profiles,
        };
        if self.draw_markers && self.marker_key != Some(key) {
            let markers = endpoint_markers(
                &geometry.edges,
                matrix,
                plane_matrix,
                if uniform.edge_view[3] > 0.5 {
                    eye.extend(1.0)
                } else {
                    (-forward).extend(0.0)
                },
                key,
            );
            self.marker_count = markers.len() as u32;
            self.marker_key = Some(key);
            if !markers.is_empty() {
                self.markers.get_or_insert_with(|| {
                    self.pipelines.create(
                        device,
                        "vs_marker",
                        ["fs_marker_gamma", "fs_marker_linear"],
                        std::mem::size_of::<Marker>() as u64,
                        &Marker::ATTRIBUTES,
                    )
                });
                let bytes = bytemuck::cast_slice(&markers);
                if self
                    .marker_buffer
                    .as_ref()
                    .is_none_or(|buffer| buffer.size() < bytes.len() as u64)
                {
                    self.marker_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("FORMO endpoint marker instances"),
                        size: bytes.len().next_power_of_two() as u64,
                        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    }));
                }
                queue.write_buffer(self.marker_buffer.as_ref().unwrap(), 0, bytes);
            }
        }
    }

    pub(super) fn draw(
        &self,
        render: &mut wgpu::RenderPass<'_>,
        camera: &wgpu::BindGroup,
        copies: u32,
    ) {
        if self.draw_strokes
            && let Some(buffer) = &self.stroke_buffer
        {
            let strokes = if self.equal_strokes_active {
                self.equal_strokes.as_ref().expect("prepared equal stroke pipeline")
            } else {
                &self.strokes
            };
            render.set_pipeline(strokes);
            render.set_bind_group(0, camera, CAMERA_OFFSETS);
            render.set_vertex_buffer(0, buffer.buffer.slice(..));
            render.draw(0..if copies == 2 { 10 } else { 4 }, 0..self.stroke_count);
        }
        if self.draw_markers
            && self.marker_count > 0
            && let Some(buffer) = &self.marker_buffer
        {
            render.set_pipeline(
                self.markers.as_ref().expect("prepared endpoint marker pipeline"),
            );
            render.set_vertex_buffer(0, buffer.slice(..));
            render.draw(0..if copies == 2 { 10 } else { 4 }, 0..self.marker_count);
        }
    }
}

fn depth_range(bounds: Bounds, eye: Vec3, forward: Vec3) -> (f32, f32) {
    let depth = (bounds.center() - eye).dot(forward);
    let projected_radius = ((bounds.max - bounds.min) * 0.5).dot(forward.abs());
    let near = (depth - projected_radius).max(0.0);
    (near, (depth + projected_radius - near).max(0.0001))
}

fn endpoint_markers(
    edges: &[ModelEdge],
    transform: Mat4,
    plane_matrix: Mat4,
    view: Vec4,
    key: MarkerKey,
) -> Vec<Marker> {
    let mut vertices = HashMap::<[u32; 3], usize>::new();
    let mut markers = Vec::<Marker>::new();
    for edge in edges {
        let [a, b] = edge.points.map(Vec3::from_array);
        let [normal0, normal1] = edge.normals.map(Vec3::from_array);
        let toward = view.truncate() - a.midpoint(b) * view.w;
        let profile = key.profiles
            && (edge.flags & BOUNDARY != 0 || normal0.dot(toward) * normal1.dot(toward) < 0.0);
        if !profile && (!key.regular || edge.flags & SOFT != 0) {
            continue;
        }
        let [clip_a, clip_b] = [a, b].map(|p| transform * p.extend(1.0));
        if !projects_to_stroke(clip_a, clip_b) {
            continue;
        }
        let slope = [normal0, normal1]
            .into_iter()
            .fold(glam::Vec2::ZERO, |acc, normal| {
                let plane = plane_matrix * normal.extend(-normal.dot(a));
                if plane.z.abs() > 1e-8 {
                    acc.max((plane.truncate().truncate() / plane.z).abs())
                } else {
                    acc
                }
            })
            .to_array();
        for (i, clip) in [clip_a, clip_b].into_iter().enumerate() {
            if edge.flags & (START << i) == 0 || clip.w <= 1e-7 || clip.z < 0.0 {
                continue;
            }
            let point = edge.points[i];
            let vertex = point.map(|v| if v == 0.0 { 0 } else { v.to_bits() });
            let index = vertices.entry(vertex).or_insert_with(|| {
                let index = markers.len();
                markers.push(Marker {
                    point,
                    slope,
                    object: edge.object,
                    flags: edge.flags,
                });
                index
            });
            let marker = &mut markers[*index];
            marker.slope = std::array::from_fn(|i| marker.slope[i].max(slope[i]));
            if marker.flags & OUTSIDE != 0 && edge.flags & OUTSIDE == 0 {
                marker.flags = edge.flags;
                marker.object = edge.object;
            }
        }
    }
    markers
}

fn projects_to_stroke(mut a: Vec4, mut b: Vec4) -> bool {
    if a.z < 0.0 && b.z < 0.0 {
        return false;
    }
    if a.z < 0.0 {
        a = a.lerp(b, a.z / (a.z - b.z));
    } else if b.z < 0.0 {
        b = b.lerp(a, b.z / (b.z - a.z));
    }
    if a.w <= 1e-7 || b.w <= 1e-7 {
        return false;
    }
    let xy = |point: Vec4| point.truncate().truncate() / point.w;
    xy(a).distance_squared(xy(b)) > 1e-14
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn edge_material_uses_spare_bits_and_cannot_consume_outside_fade() {
        let mut edge = Edge {
            material_color: Some([0x01, 0x80, 0xfd]),
            outside_fade: Some(42),
            caps: Some([false, true]),
            soft: true,
            ..Default::default()
        };
        let packed = ModelEdge::new(&edge, 1.0);
        assert_eq!(packed.flags, 0xfd80_0100 | PAINT | SOFT | END);
        edge.outside = true;
        let faded = ModelEdge::new(&edge, 1.0);
        assert_eq!(faded.flags, (42 << 8) | OUTSIDE | SOFT | END);
        edge.outside_fade = Some(0);
        assert_eq!(ModelEdge::new(&edge, 1.0).flags, packed.flags | OUTSIDE);
    }

    #[test]
    #[ignore = "requires an exclusive WGPU adapter"]
    fn painted_model_edges_obey_visibility_softness_and_selection() {
        let adapter =
            pollster::block_on(wgpu::Instance::default().request_adapter(&Default::default()))
                .unwrap();
        eprintln!("FORMO_PAINT_ADAPTER {:?}", adapter.get_info());
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let mut capture = CaptureTarget::new(device, queue);
        let pose = HomeCamera {
            target: [0.; 3],
            distance: 6.,
            yaw: -std::f32::consts::FRAC_PI_2,
            pitch: 0.,
            fov_deg: 37.,
            perspective: false,
            roll_deg: 0.,
            frame_aspect: None,
            lens: Default::default(),
        };
        use formo_api::LineType;
        let mut render = |material_color, soft, edges, selected, linetype, custom: bool| {
            let mut patterns = Vec::new();
            if custom {
                let mut row = [0.; 32];
                // Four intervals, repeating exactly the built-in dashed stroke.
                row[..8].copy_from_slice(&[12., 18., 30., 36., 48., 54., 66., 72.]);
                patterns.push(row);
            }
            let edge = Edge {
                points: [[-1.5, 0., 0.], [1.5, 0., 0.]],
                object: Some("wall".into()),
                normals: [[0., -1., 0.]; 2],
                material_color,
                linetype,
                custom_dash: if custom {
                    [72f32.to_bits(), 0x8000_0000]
                } else {
                    [0; 2]
                },
                soft,
                ..Default::default()
            };
            let mut source = CaptureSource::saved(
                RenderScene {
                    edges: vec![edge],
                    line_patterns: patterns,
                    ..Default::default()
                },
                pose,
                DisplayOptions { grid: false, edges, ..Default::default() },
            );
            capture.selected_owner = if selected { source.test_geometry().ids["wall"] } else { 0. };
            let (tx, rx) = std::sync::mpsc::channel();
            capture.render(&source, [192, 144], [192, 144], true, move |frame| {
                tx.send(frame).unwrap();
            });
            rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap().unwrap().rgba
        };
        let red = Some([255, 0, 0]);
        let mut draw = |color, soft, visible, selected| {
            render(color, soft, visible, selected, LineType::Continuous, false)
        };
        let painted = draw(red, false, true, false);
        let selected = draw(red, false, true, true);
        let hidden = draw(red, false, false, false);
        let red_pixels = painted.as_chunks::<4>().0.iter()
            .filter(|p| p[0] > 100 && p[1] < 10 && p[2] < 10 && p[3] > 0).count();
        assert!(red_pixels > 30, "red pixels: {red_pixels}");
        assert_ne!(painted, selected);
        assert_ne!(painted, hidden);
        assert_eq!(selected, draw(None, false, true, true));
        assert_eq!(hidden, draw(None, false, false, false));
        assert_eq!(hidden, draw(red, true, true, false));
        let dashed = render(red, false, true, false, LineType::Dashed, false);
        let ink = |frame: &[u8]| {
            frame
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[0] > 100 && p[1] < 10 && p[2] < 10 && p[3] > 0)
                .count()
        };
        assert_eq!(
            ink(&render(red, false, true, false, LineType::Continuous, true)),
            ink(&dashed)
        );
        let dashes = ink(&dashed);
        assert!(
            dashes * 10 > red_pixels * 5 && dashes * 10 < red_pixels * 8,
            "{dashes} of {red_pixels} painted"
        );
        assert_eq!(
            render(red, true, true, false, LineType::Dotted, false),
            hidden
        );
        assert_eq!(
            render(red, false, false, false, LineType::Center, false),
            hidden
        );
        eprintln!("FORMO_PAINT_CAPTURE red_pixels={red_pixels} dashed={dashes}");
    }

    #[test]
    fn equal_strokes_require_linux_vulkan_llvmpipe() {
        let software = wgpu::AdapterInfo {
            name: "llvmpipe (LLVM 20.1.8, 256 bits)".to_owned(),
            vendor: 0,
            device: 0,
            device_type: wgpu::DeviceType::Cpu,
            driver: "llvmpipe".to_owned(),
            driver_info: String::new(),
            backend: wgpu::Backend::Vulkan,
        };
        assert!(equal_strokes_supported(&software, true));
        assert!(!equal_strokes_supported(&software, false));
        assert!(!equal_strokes_supported(
            &wgpu::AdapterInfo { backend: wgpu::Backend::Dx12, ..software.clone() },
            true,
        ));
        assert!(!equal_strokes_supported(
            &wgpu::AdapterInfo { device_type: wgpu::DeviceType::DiscreteGpu, ..software.clone() },
            true,
        ));
        assert!(!equal_strokes_supported(
            &wgpu::AdapterInfo { name: "SwiftShader Device".to_owned(), ..software },
            true,
        ));
    }

    #[test]
    #[ignore = "requires an exclusive WGPU adapter"]
    fn equal_strokes_preserve_scale_profile_and_occlusion() {
        let adapter = pollster::block_on(wgpu::Instance::default().request_adapter(&Default::default())).unwrap();
        eprintln!("FORMO_EQUAL_ADAPTER {:?}", adapter.get_info());
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let unsupported = super::super::Gpu::new(&device, wgpu::TextureFormat::Rgba8Unorm, false);
        assert!(!unsupported.edges.allow_equal_strokes);
        assert!(unsupported.edges.equal_strokes.is_none());
        let size = [192,144];
        let canvas = Rect::from_min_size(Pos2::ZERO,Vec2::new(192.,144.));
        let pose = HomeCamera {
            target:[0.;3], distance:6., yaw:-std::f32::consts::FRAC_PI_2, pitch:0.,
            fov_deg:37., perspective:false, roll_deg:0., frame_aspect:None, lens:Default::default()
        };
        let style: AppearanceRender = serde_json::from_str(
            r#"{
            "face_mode":"textures", "edges":true, "profiles":true, "edge_color":[0,0,0],
            "front_color":[1,1,1], "back_color":[1,1,1], "background":[1,1,1],
            "ground_grid":false, "axes":false, "sky":false, "sky_color":[1,1,1],
            "ground":false, "ground_color":[1,1,1], "xray":false, "xray_opacity":60,
            "material_transparency":true, "fog_enabled":false, "fog_start":0,
            "fog_end":1, "fog_color":[1,1,1], "shadow_darkness":0
        }"#,
        )
        .unwrap();

        let style = AppearanceRender { profile_width: 1, profile_cap: ProfileCap::Butt, ..style };
        let soft = Edge {
            points: [[-0.93,0.4,-0.22],[1.17,0.33,0.53]],
            normals: [[1.,-1.,0.],[1.,1.,0.]],
            soft: true, ..Default::default()
        };
        let hard = Edge {points:[[-1.2,-0.02,-0.71],[0.91,0.27,-0.51]], ..Default::default()};
        let face = |points| Triangle {points,color:[255;4],..Default::default()};
        let [a,b,c,d] = [[-1.,0.,0.10],[1.,0.,0.18],[1.,-0.9,0.06],[-1.,-0.9,-0.02]];
        let eave = Edge {points:[a,b],..Default::default()};
        let near_edge = Edge {
            points: [[0.05,-6.2,0.02],[0.55,0.35,-0.28]], boundary:true, ..Default::default()
        };
        let scene = |appearance, pose, edges, triangles| CaptureSource::saved(
            RenderScene {appearance:Some(appearance),edges,triangles,..Default::default()},
            pose,DisplayOptions::default());
        let near_points = near_edge.points;
        let near_pose = HomeCamera {perspective:true,..pose};
        let mut near = scene(style,near_pose,vec![near_edge],vec![]);
        let mut camera = Camera::default();
        camera.apply_home(&near_pose);
        let m = camera.frame(canvas,near.test_geometry().bounds).transform;
        let z = near_points.map(|p| (m*Vec3::from_array(p).extend(1.)).z);
        assert!(z[0]<0. && z[1]>0., "fixture must cross clip z=0: {z:?}");
        let showing = scene(style,pose,vec![hard.clone(),soft.clone()],vec![]);
        let hidden_pose = HomeCamera {yaw:0.,..pose};
        let hiding = scene(style,hidden_pose,vec![hard.clone(),soft],vec![]);
        let hard_show = scene(style,pose,vec![hard.clone()],vec![]);
        let hard_hide = scene(style,hidden_pose,vec![hard],vec![]);
        let grazing = scene(style,pose,vec![eave.clone()],vec![face([a,b,c]),face([a,c,d])]);
        let roof = scene(style,pose,vec![],vec![face([a,b,c]),face([a,c,d])]);
        let thick = scene(AppearanceRender{profile_width:5,..style},pose,
            vec![Edge{boundary:true,..eave.clone()}],vec![]);
        let thin = scene(style,pose,vec![Edge{boundary:true,..eave.clone()}],vec![]);
        let fog = scene(AppearanceRender{fog_enabled:true,fog_start:0.,fog_end:1.,..style},pose,
            vec![Edge{boundary:true,..eave}],vec![]);
        let diff = |a:&[u8], b:&[u8]| a.chunks_exact(4).zip(b.chunks_exact(4)).filter(|(a,b)| a!=b).count();
        for format in [wgpu::TextureFormat::Rgba8Unorm,wgpu::TextureFormat::Rgba8UnormSrgb] {
            let draw_at_scale =
                |capture: &mut CaptureTarget, source: &CaptureSource, scale, requested, want_active| {
                    capture.equal_test = Some((format, scale, requested));
                    let (tx, rx) = std::sync::mpsc::channel();
                    capture.render(source, size, size, true, move |frame| tx.send(frame).unwrap());
                    let image = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap().unwrap();
                    assert_eq!(capture.test_model_edges().equal_strokes_active, want_active);
                    image.rgba
                };

            let mut capture = CaptureTarget::new(device.clone(), queue.clone());
            draw_at_scale(&mut capture, &thick, 1.0, None, false);
            let edges = capture.test_model_edges();
            assert!(edges.equal_strokes.is_none(), "ineligible first frame must skip the equal pipeline");
            let standard = edges.strokes.clone();

            let first = draw_at_scale(&mut capture, &showing, 1.0, None, true);
            let equal = capture.test_model_edges().equal_strokes.clone().unwrap();

            let mut legacy_first = CaptureTarget::new(device.clone(), queue.clone());
            let legacy = draw_at_scale(&mut legacy_first, &showing, 1.0, Some(false), false);
            assert!(legacy_first.test_model_edges().equal_strokes.is_none());
            assert_eq!(first, legacy);

            draw_at_scale(&mut capture, &thick, 1.0, None, false);
            let restored = draw_at_scale(&mut capture, &showing, 1.0, None, true);
            let edges = capture.test_model_edges();
            assert_eq!(edges.strokes, standard);
            assert_eq!(edges.equal_strokes.as_ref(), Some(&equal));
            assert_eq!(first, restored);

            for scale in [1.0,1.25,1.5] {
                let mut draw = |source: &CaptureSource, requested, want_active| {
                    draw_at_scale(&mut capture, source, scale, requested, want_active)
                };
                let mut pair = |name, source, active| {
                    let reference = draw(source,Some(false),false);
                    // The capture enables the experiment while retaining style eligibility checks.
                    let candidate = draw(source,None,active);
                    let differing = diff(&reference,&candidate);
                    assert_eq!(differing,0,"{format:?} {scale} {name}");
                    reference
                };
                let show = pair("soft silhouette", &showing,true);
                let hide = pair("hidden soft edge", &hiding,true);
                let eave_image = pair("grazing eave", &grazing,true);
                let near_image = pair("near plane", &near,true);
                let fallback = pair("wide fallback",&thick,false);
                let fog_image = pair("fog fallback",&fog,false);
                let thin_image = pair("restored after fallback",&thin,true);
                let show_diff = diff(&show,&draw(&hard_show,Some(false),false));
                assert!(show_diff>25, "soft silhouette not visible: {show_diff}");
                assert_eq!(diff(&hide,&draw(&hard_hide,Some(false),false)),0,"soft edge should be hidden");
                let grazing_diff = diff(&eave_image,&draw(&roof,Some(false),false));
                let near_visible = near_image.chunks_exact(4).filter(|p|p[3]>0).count();
                let style_diff = diff(&fallback,&thin_image);
                let fog_diff = diff(&fog_image,&thin_image);
                assert!(grazing_diff>25 && near_visible>25 && style_diff>25 && fog_diff>25);
                eprintln!("FORMO_EQUAL_DEFAULT_MATCH {format:?} scale={scale} pairs=7 active=5 soft={show_diff} hidden=0 grazing={grazing_diff} near={near_visible} wide={style_diff} fog={fog_diff} clip_z={z:?}");
            }
        }
    }

    #[test]
    #[ignore = "requires a WGPU adapter"]
    fn styled_edges_capture_profiles_depth_extensions_endpoints_and_occlusion() {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let mut capture = CaptureTarget::new(device, queue);
        let size = [192, 144];
        let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(size[0] as f32, size[1] as f32));
        let pose = HomeCamera {
            target: [0.0; 3],
            distance: 6.0,
            yaw: -std::f32::consts::FRAC_PI_2,
            pitch: 0.0,
            fov_deg: 37.0,
            perspective: false,
            roll_deg: 0.0,
            frame_aspect: None,
            lens: Default::default(),
        };
        let style: AppearanceRender = serde_json::from_str(
            r#"{
            "face_mode":"textures", "edges":true, "profiles":false, "edge_color":[0,0,0],
            "front_color":[1,1,1], "back_color":[1,1,1], "background":[1,1,1],
            "ground_grid":false, "axes":false, "sky":false, "sky_color":[1,1,1],
            "ground":false, "ground_color":[1,1,1], "xray":false, "xray_opacity":60,
            "material_transparency":true, "fog_enabled":false, "fog_start":0,
            "fog_end":1, "fog_color":[1,1,1], "shadow_darkness":0
        }"#,
        )
        .unwrap();
        let mut render = |appearance, edges, triangles| {
            let source = CaptureSource::saved(
                RenderScene {
                    appearance: Some(appearance),
                    edges,
                    triangles,
                    ..Default::default()
                },
                pose,
                DisplayOptions::default(),
            );
            let (tx, rx) = std::sync::mpsc::channel();
            capture.render(&source, size, size, true, move |frame| {
                tx.send(frame).unwrap()
            });
            rx.recv_timeout(std::time::Duration::from_secs(10))
                .unwrap()
                .unwrap()
        };
        let screen = |point| {
            let mut camera = Camera::default();
            camera.apply_home(&pose);
            let p = camera
                .frame(canvas, Bounds::default())
                .screen(canvas, point)
                .unwrap();
            [p.x.floor() as i32, p.y.floor() as i32]
        };
        let pixel = |image: &CaptureFrame, [x, y]: [i32; 2], dx: i32, dy: i32| {
            let i = ((y + dy) as usize * size[0] as usize + (x + dx) as usize) * 4;
            <[u8; 4]>::try_from(&image.rgba[i..i + 4]).unwrap()
        };
        let width = |image, point| {
            let p = screen(point);
            (-16..=16)
                .filter(|dy| pixel(image, p, 0, *dy)[3] > 100)
                .count()
        };
        let line = |y, z| Edge {
            points: [[-1.0, y, z], [1.0, y, z]],
            ..Default::default()
        };

        let silhouette = Edge {
            normals: [[0.0, -1.0, 0.0], [0.0, 1.0, 1.0]],
            soft: true,
            ..line(0.0, 1.0)
        };
        let same_side = Edge {
            normals: [[0.0, -1.0, 0.0], [0.0, -1.0, 1.0]],
            soft: true,
            ..line(0.0, -1.0)
        };
        let boundary = Edge {
            boundary: true,
            ..line(0.0, 0.0)
        };
        let profile = AppearanceRender {
            edges: false,
            profiles: true,
            profile_width: 8,
            ..style
        };
        let frame = render(profile, vec![silhouette, same_side, boundary], vec![]);
        assert!(width(&frame, Vec3::Z) >= 8);
        assert_eq!(width(&frame, Vec3::NEG_Z), 0);
        assert!(width(&frame, Vec3::ZERO) >= 8);

        let cue = AppearanceRender {
            depth_cue: true,
            depth_cue_width: 12,
            ..style
        };
        let frame = render(cue, vec![line(-1.0, 0.8), line(1.0, -0.8)], vec![]);
        assert!(width(&frame, Vec3::new(0.0, -1.0, 0.8)) >= 10);
        assert!(width(&frame, Vec3::new(0.0, 1.0, -0.8)) <= 2);

        let extension = AppearanceRender {
            extensions: true,
            extension_length: 10,
            ..style
        };
        let clipped = Edge {
            caps: Some([false, true]),
            ..line(0.0, 0.0)
        };
        let left = screen(Vec3::NEG_X);
        let right = screen(Vec3::X);
        let frame = render(extension, vec![clipped], vec![]);
        assert_eq!(pixel(&frame, left, -6, 0)[3], 0);
        assert!(pixel(&frame, right, 6, 0)[3] > 100);
        let frame = render(
            AppearanceRender {
                extension_length: -10,
                ..extension
            },
            vec![line(0.0, 0.0)],
            vec![],
        );
        assert_eq!(pixel(&frame, right, -5, 0)[3], 0);
        assert!(pixel(&frame, right, -13, 0)[3] > 100);

        let marked = AppearanceRender {
            endpoints: true,
            endpoint_size: 16,
            ..style
        };
        let frame = render(
            AppearanceRender {
                endpoint_type: EndpointType::Square,
                ..marked
            },
            vec![line(0.0, 0.0)],
            vec![],
        );
        assert!(pixel(&frame, right, 6, 6)[3] > 100);
        let frame = render(
            AppearanceRender {
                endpoint_type: EndpointType::Round,
                ..marked
            },
            vec![line(0.0, 0.0)],
            vec![],
        );
        assert_eq!(pixel(&frame, right, 6, 6)[3], 0);
        assert!(pixel(&frame, right, 0, 6)[3] > 100);
        let frame = render(
            AppearanceRender {
                endpoint_type: EndpointType::Triangle,
                ..marked
            },
            vec![line(0.0, 0.0)],
            vec![],
        );
        assert!(pixel(&frame, right, 4, 5)[3] > 100);
        assert_eq!(pixel(&frame, right, 4, -5)[3], 0);
        let frame = render(
            AppearanceRender {
                endpoint_length: 9,
                ..marked
            },
            vec![line(0.0, 0.0)],
            vec![],
        );
        assert!(pixel(&frame, right, -7, 1)[3] > pixel(&frame, right, -12, 1)[3]);

        let point = |x, z| [x, -0.5, z];
        let face = |points| Triangle {
            points,
            color: [255; 4],
            ..Default::default()
        };
        // A one-pixel eave on a grazing roof must cover every column, even
        // where the pixel center is on the roof rather than on the edge.
        let left_eave = Vec3::new(-1.0, 0.0, 0.10);
        let right_eave = Vec3::new(1.0, 0.0, 0.18);
        let toward_eye = Vec3::new(0.0, -0.9, -0.12);
        let [a, b, c, d] = [
            left_eave,
            right_eave,
            right_eave + toward_eye,
            left_eave + toward_eye,
        ]
        .map(|point| point.to_array());
        let frame = render(
            style,
            vec![Edge {
                points: [a, b],
                ..Default::default()
            }],
            vec![face([a, b, c]), face([a, c, d])],
        );
        let left = screen(left_eave);
        let right = screen(right_eave);
        for x in left[0] + 2..right[0] - 1 {
            let t = (x - left[0]) as f32 / (right[0] - left[0]) as f32;
            let p = screen(left_eave.lerp(right_eave, t));
            assert!(
                (-2..=2).any(|dy| {
                    let rgba = pixel(&frame, [x, p[1]], 0, dy);
                    rgba[3] > 50 && rgba[0] < 180
                }),
                "missing eave at x={x}"
            );
        }
        let floating = render(
            style,
            vec![Edge {
                points: [a, b],
                ..Default::default()
            }],
            vec![],
        );
        assert!(
            floating
                .rgba
                .chunks_exact(4)
                .any(|rgba| (40..210).contains(&rgba[3]))
        );
        let a = point(-0.4, -1.0);
        let b = point(0.4, -1.0);
        let c = point(0.4, 1.0);
        let d = point(-0.4, 1.0);
        let frame = render(
            profile,
            vec![Edge {
                boundary: true,
                ..line(0.0, 0.0)
            }],
            vec![face([a, b, c]), face([a, c, d])],
        );
        assert!(pixel(&frame, screen(Vec3::ZERO), 0, 0)[0] > 150);
        assert!(pixel(&frame, screen(Vec3::X * 0.65), 0, 0)[0] < 64);
    }
}
