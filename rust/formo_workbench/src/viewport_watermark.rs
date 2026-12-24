use std::sync::Weak;

use base64::{Engine, engine::general_purpose::STANDARD};

use super::*;

pub(crate) use formo_api::{WatermarkLayer, WatermarkPlacement};

#[derive(Clone, Deserialize, PartialEq)]
#[serde(default)]
pub(super) struct Watermark {
    #[serde(deserialize_with = "deserialize_image")]
    image: Arc<String>,
    visible: bool,
    layer: WatermarkLayer,
    placement: WatermarkPlacement,
    anchor: u8,
    scale: u8,
    opacity: u8,
    keep_aspect: bool,
    create_mask: bool,
}

fn deserialize_image<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Arc<String>, D::Error> {
    String::deserialize(d).map(Arc::new)
}

impl Default for Watermark {
    fn default() -> Self {
        Self {
            image: Arc::default(),
            visible: true,
            layer: WatermarkLayer::Foreground,
            placement: WatermarkPlacement::Positioned,
            anchor: 8,
            scale: 25,
            opacity: 100,
            keep_aspect: true,
            create_mask: false,
        }
    }
}

impl Watermark {
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn native(m: &formo_api::Watermark, image: Arc<String>) -> Self {
        Self {
            image,
            visible: m.visible,
            layer: m.layer,
            placement: m.placement,
            anchor: m.anchor,
            scale: m.scale,
            opacity: m.opacity,
            keep_aspect: m.keep_aspect,
            create_mask: m.create_mask,
        }
    }

    fn visible(&self) -> bool {
        self.visible && self.opacity != 0 && !self.image.is_empty()
    }
}

pub(crate) trait WatermarkLayout {
    fn layout(
        self,
        scale: u8,
        anchor: u8,
        keep_aspect: bool,
        canvas: [f32; 2],
        image: [f32; 2],
    ) -> ([f32; 4], [f32; 2]);
}
impl WatermarkLayout for WatermarkPlacement {
    fn layout(
        self,
        scale: u8,
        anchor: u8,
        keep_aspect: bool,
        [width, height]: [f32; 2],
        [iw, ih]: [f32; 2],
    ) -> ([f32; 4], [f32; 2]) {
        if self == Self::Stretched {
            if keep_aspect {
                let factor = (width / iw).max(height / ih);
                let (w, h) = (iw * factor, ih * factor);
                return ([(width - w) * 0.5, (height - h) * 0.5, w, h], [1.0; 2]);
            }
            return ([0.0, 0.0, width, height], [1.0; 2]);
        }
        let w = width * f32::from(scale.clamp(1, 200)) / 100.0;
        let h = w * ih / iw;
        if self == Self::Tiled {
            return ([0.0, 0.0, width, height], [width / w, height / h]);
        }
        let margin = width.min(height) * 0.02;
        let anchor = usize::from(anchor.min(8));
        let x = [margin, (width - w) * 0.5, width - w - margin][anchor % 3];
        let y = [margin, (height - h) * 0.5, height - h - margin][anchor / 3];
        ([x, y, w, h], [1.0; 2])
    }
}

#[derive(Default, PartialEq)]
pub(super) struct WatermarkSet {
    pub marks: Vec<Watermark>,
    pub background: [f32; 3],
}

impl WatermarkSet {
    fn has(&self, layer: WatermarkLayer) -> bool {
        self.marks
            .iter()
            .any(|mark| mark.layer == layer && mark.visible())
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ImageVertex {
    clip: [f32; 2],
    uv: [f32; 2],
    background_and_opacity: [f32; 4],
    mask: f32,
}

impl ImageVertex {
    fn quad(
        mark: &Watermark,
        canvas: [f32; 2],
        image: [f32; 2],
        background: [f32; 3],
    ) -> [Self; 6] {
        let ([left, top, width, height], [u, v]) =
            mark.placement
                .layout(mark.scale, mark.anchor, mark.keep_aspect, canvas, image);
        let opacity = f32::from(mark.opacity.min(100)) / 100.0;
        let background =
            background.map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round_ties_even() / 255.0);
        [
            [0.0, 0.0],
            [1.0, 0.0],
            [0.0, 1.0],
            [0.0, 1.0],
            [1.0, 0.0],
            [1.0, 1.0],
        ]
        .map(|[x, y]| Self {
            clip: [
                (left + x * width) * 2.0 / canvas[0] - 1.0,
                1.0 - (top + y * height) * 2.0 / canvas[1],
            ],
            uv: [x * u, y * v],
            background_and_opacity: rgb_with(background, opacity),
            mask: f32::from(u8::from(mark.create_mask)),
        })
    }
}

#[derive(Clone)]
struct Image {
    bind: wgpu::BindGroup,
    size: [f32; 2],
}

struct Draw {
    bind: wgpu::BindGroup,
    repeat: usize,
    start: u32,
}

pub(super) struct WatermarkFrame {
    vertices: wgpu::Buffer,
    background: Vec<Draw>,
    foreground: Vec<Draw>,
}

impl WatermarkFrame {
    pub fn has(&self, layer: WatermarkLayer) -> bool {
        !self.draws(layer).is_empty()
    }

    fn draws(&self, layer: WatermarkLayer) -> &[Draw] {
        match layer {
            WatermarkLayer::Background => &self.background,
            WatermarkLayer::Foreground => &self.foreground,
        }
    }
}

struct WatermarkGpu {
    pipeline: wgpu::RenderPipeline,
    image_layout: wgpu::BindGroupLayout,
    samplers: [wgpu::BindGroup; 2],
}

pub(super) struct WatermarkDraws {
    format: wgpu::TextureFormat,
    gpu: Option<WatermarkGpu>,
    source: Weak<WatermarkSet>,
    images: HashMap<Arc<String>, Option<Image>>,
    ordered: Vec<Option<Image>>,
    frame: Option<([f32; 2], Option<Arc<WatermarkFrame>>)>,
    callback_frames: Vec<(Weak<()>, Arc<WatermarkFrame>)>,
}

impl WatermarkGpu {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let bind_layout = |ty| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("FORMO watermark"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty,
                    count: None,
                }],
            })
        };
        let image_layout = bind_layout(wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        });
        let sampler_layout = bind_layout(wgpu::BindingType::Sampler(
            wgpu::SamplerBindingType::Filtering,
        ));
        let samplers =
            [wgpu::AddressMode::ClampToEdge, wgpu::AddressMode::Repeat].map(|address_mode| {
                let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                    address_mode_u: address_mode,
                    address_mode_v: address_mode,
                    min_filter: wgpu::FilterMode::Linear,
                    mag_filter: wgpu::FilterMode::Linear,
                    ..Default::default()
                });
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("FORMO watermark sampler"),
                    layout: &sampler_layout,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Sampler(&sampler),
                    }],
                })
            });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("FORMO watermark"),
            bind_group_layouts: &[&image_layout, &sampler_layout],
            push_constant_ranges: &[],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("FORMO watermark"),
            source: wgpu::ShaderSource::Wgsl(include_str!("viewport_watermark.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("FORMO watermark"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_image"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<ImageVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Float32],
                }],
            },
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth24Plus,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::Always,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(if format.is_srgb() { "fs_linear" } else { "fs_gamma" }),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview: None,
            cache: None,
        });
        Self {
            pipeline,
            image_layout,
            samplers,
        }
    }
}

impl WatermarkDraws {
    pub fn new(format: wgpu::TextureFormat) -> Self {
        Self {
            format,
            gpu: None,
            source: Weak::new(),
            images: HashMap::new(),
            ordered: Vec::new(),
            frame: None,
            callback_frames: Vec::new(),
        }
    }

    fn upload(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        data: &str,
    ) -> Option<Image> {
        let png = STANDARD.decode(data).ok()?;
        let limit = device.limits().max_texture_dimension_2d.min(4096);
        let ([width, height], mut pixels) =
            material::decode_display_png(&png, limit, 4096 * 4096 * 4).ok()?;
        for pixel in pixels.chunks_exact_mut(4) {
            let alpha = u16::from(pixel[3]);
            for channel in &mut pixel[..3] {
                *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
            }
        }
        let texture = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("FORMO watermark image"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &pixels,
        );
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("FORMO watermark image"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(
                    &texture.create_view(&Default::default()),
                ),
            }],
        });
        Some(Image {
            bind,
            size: [width as f32, height as f32],
        })
    }

    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        set: &Arc<WatermarkSet>,
        size: [f32; 2],
    ) -> Option<Arc<WatermarkFrame>> {
        if self.gpu.is_none() && set.marks.iter().any(Watermark::visible) {
            self.gpu = Some(WatermarkGpu::new(device, self.format));
        }
        let gpu = self.gpu.as_ref()?;
        let source = Arc::downgrade(set);
        if !Weak::ptr_eq(&self.source, &source) {
            self.source = source;
            self.frame = None;
            let active: HashSet<_> = set
                .marks
                .iter()
                .filter(|mark| mark.visible())
                .map(|mark| mark.image.as_str())
                .collect();
            self.images.retain(|key, _| active.contains(key.as_str()));
            self.ordered = set
                .marks
                .iter()
                .map(|mark| {
                    if !mark.visible() {
                        return None;
                    }
                    self.images
                        .entry(mark.image.clone())
                        .or_insert_with(|| {
                            Self::upload(device, queue, &gpu.image_layout, &mark.image)
                        })
                        .clone()
                })
                .collect();
        }
        if let Some((previous_size, frame)) = &self.frame
            && *previous_size == size
        {
            return frame.clone();
        }
        let mut vertices = Vec::new();
        let mut background = Vec::new();
        let mut foreground = Vec::new();
        if size
            .into_iter()
            .all(|dimension| dimension.is_finite() && dimension > 0.0)
        {
            // In each layer the topmost entry comes first in the style.
            for (mark, image) in set.marks.iter().zip(&self.ordered).rev() {
                let Some(image) = image else { continue };
                let layer = match mark.layer {
                    WatermarkLayer::Background => &mut background,
                    WatermarkLayer::Foreground => &mut foreground,
                };
                layer.push(Draw {
                    bind: image.bind.clone(),
                    repeat: usize::from(mark.placement == WatermarkPlacement::Tiled),
                    start: vertices.len() as u32,
                });
                vertices.extend(ImageVertex::quad(mark, size, image.size, set.background));
            }
        }
        let frame = (!vertices.is_empty()).then(|| {
            Arc::new(WatermarkFrame {
                vertices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("FORMO watermark layout"),
                    contents: bytemuck::cast_slice(&vertices),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
                background,
                foreground,
            })
        });
        self.frame = Some((size, frame.clone()));
        frame
    }

    pub fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        frame: Option<&WatermarkFrame>,
        layer: WatermarkLayer,
    ) {
        let Some(frame) = frame.filter(|frame| frame.has(layer)) else {
            return;
        };
        let gpu = self.gpu.as_ref().expect("prepared watermark pipeline");
        pass.set_pipeline(&gpu.pipeline);
        pass.set_vertex_buffer(0, frame.vertices.slice(..));
        for draw in frame.draws(layer) {
            pass.set_bind_group(0, &draw.bind, &[]);
            pass.set_bind_group(1, &gpu.samplers[draw.repeat], &[]);
            pass.draw(draw.start..draw.start + 6, 0..1);
        }
    }

    pub fn clear(&mut self) {
        self.source = Weak::new();
        self.images.clear();
        self.ordered.clear();
        self.frame = None;
        self.callback_frames
            .retain(|(callback, _)| callback.strong_count() > 0);
    }
}

pub(super) struct WatermarkPaint {
    set: Arc<WatermarkSet>,
    size: [f32; 2],
    owner: Arc<()>,
}

impl WatermarkPaint {
    pub fn new(set: &Arc<WatermarkSet>, rect: Rect) -> Self {
        Self {
            set: Arc::clone(set),
            size: [rect.width(), rect.height()],
            owner: Arc::new(()),
        }
    }

    pub fn prepare(&self, device: &wgpu::Device, queue: &wgpu::Queue, draws: &mut WatermarkDraws) {
        // The renderer prepares all visible callbacks before painting any.
        // Retain each callback's layout and keep GPU handles in renderer
        // resources, since browser buffers cannot be shared across threads.
        let owner = Arc::downgrade(&self.owner);
        draws
            .callback_frames
            .retain(|(callback, _)| callback.strong_count() > 0 && !Weak::ptr_eq(callback, &owner));
        if let Some(frame) = draws.prepare(device, queue, &self.set, self.size) {
            draws.callback_frames.push((owner, frame));
        }
    }

    pub fn frame<'a>(&self, draws: &'a WatermarkDraws) -> Option<&'a WatermarkFrame> {
        let owner = Arc::downgrade(&self.owner);
        draws
            .callback_frames
            .iter()
            .find(|(callback, _)| Weak::ptr_eq(callback, &owner))
            .map(|(_, frame)| frame.as_ref())
    }

    pub fn add_layer(
        painter: &egui::Painter,
        set: &Arc<WatermarkSet>,
        canvas: Rect,
        layer: WatermarkLayer,
    ) {
        if set.has(layer) {
            painter.add(egui_wgpu::Callback::new_paint_callback(
                canvas,
                LayerPaint(Self::new(set, canvas), layer),
            ));
        }
    }
}

struct LayerPaint(WatermarkPaint, WatermarkLayer);

impl egui_wgpu::CallbackTrait for LayerPaint {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &egui_wgpu::ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let gpu: &mut Gpu = resources.get_mut().expect("FORMO viewport resources");
        self.0.prepare(device, queue, &mut gpu.watermarks);
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render: &mut wgpu::RenderPass<'static>,
        resources: &egui_wgpu::CallbackResources,
    ) {
        let gpu: &Gpu = resources.get().expect("FORMO viewport resources");
        gpu.watermarks
            .draw(render, self.0.frame(&gpu.watermarks), self.1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watermark_layout_uses_viewport_percentage_cover_and_nine_anchors() {
        let canvas = [200.0, 100.0];
        let image = [2.0, 1.0];
        for row in 0..3 {
            for col in 0..3 {
                assert_eq!(
                    WatermarkPlacement::Positioned.layout(25, row * 3 + col, true, canvas, image),
                    (
                        [
                            [2.0, 75.0, 148.0][usize::from(col)],
                            [2.0, 37.5, 73.0][usize::from(row)],
                            50.0,
                            25.0,
                        ],
                        [1.0, 1.0]
                    ),
                );
            }
        }
        assert_eq!(
            WatermarkPlacement::Tiled.layout(25, 8, true, canvas, image),
            ([0.0, 0.0, 200.0, 100.0], [4.0, 4.0])
        );
        assert_eq!(
            WatermarkPlacement::Stretched.layout(25, 8, true, canvas, [1.0, 1.0]),
            ([0.0, -50.0, 200.0, 200.0], [1.0, 1.0])
        );
        assert_eq!(
            WatermarkPlacement::Stretched.layout(25, 8, false, canvas, [1.0, 1.0]),
            ([0.0, 0.0, 200.0, 100.0], [1.0, 1.0])
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "requires a WGPU adapter"]
    fn watermark_capture_composites_layers_masks_and_transparent_pixels() {
        let (adapter, device, queue) = crate::viewport::capture::test_device(false);
        let info = adapter.get_info();
        eprintln!(
            "watermark offscreen {:?} {:?} {}",
            info.backend, info.device_type, info.name
        );
        let mut capture = CaptureTarget::new(device, queue);
        let size = [80, 60];
        let pose = HomeCamera {
            target: [0.0; 3],
            distance: 6.0,
            yaw: 0.0,
            pitch: std::f32::consts::FRAC_PI_2,
            fov_deg: 37.0,
            perspective: false,
            roll_deg: 0.0,
            frame_aspect: None,
            lens: Default::default(),
        };
        let display = DisplayOptions {
            grid: false,
            ..Default::default()
        };
        let mut render = |scene, transparent| {
            let source = CaptureSource::saved(scene, pose, display);
            let (send, receive) = std::sync::mpsc::channel();
            capture.render(&source, size, size, transparent, move |frame| {
                send.send(frame).unwrap()
            });
            receive
                .recv_timeout(std::time::Duration::from_secs(20))
                .unwrap()
                .unwrap()
        };
        let image = |rgba| {
            let png = CaptureFrame {
                size: [1, 1],
                rgba: Vec::from(rgba),
            }
            .png()
            .unwrap();
            Arc::new(STANDARD.encode(png))
        };
        let pixel = |frame: &CaptureFrame, x, y| -> [u8; 4] {
            let index = (y * size[0] as usize + x) * 4;
            frame.rgba[index..index + 4].try_into().unwrap()
        };
        let triangles = vec![
            [[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [1.0, 1.0, 0.0]],
            [[-1.0, -1.0, 0.0], [1.0, 1.0, 0.0], [-1.0, 1.0, 0.0]],
        ]
        .into_iter()
        .map(|points| Triangle {
            points,
            color: [0, 255, 0, 255],
            ..Default::default()
        })
        .collect();
        let frame = render(
            RenderScene {
                triangles,
                watermarks: vec![
                    Watermark {
                        image: image([0, 0, 0, 255]),
                        create_mask: true,
                        opacity: 50,
                        ..Default::default()
                    },
                    Watermark {
                        image: image([255, 255, 0, 255]),
                        ..Default::default()
                    },
                    Watermark {
                        image: image([255, 0, 0, 255]),
                        placement: WatermarkPlacement::Stretched,
                        layer: WatermarkLayer::Background,
                        ..Default::default()
                    },
                ],
                watermark_background: Some([0.0, 0.0, 1.0]),
                ..Default::default()
            },
            false,
        );
        assert_eq!(pixel(&frame, 4, 4), [255, 0, 0, 255]);
        let center = pixel(&frame, 40, 30);
        assert!(
            center[1] > 128 && center[0] == 0 && center[2] == 0,
            "{center:?}"
        );
        let foreground = pixel(&frame, 72, 52);
        assert!(
            foreground[..3].iter().all(|value| value.abs_diff(128) <= 1) && foreground[3] == 255,
            "{foreground:?}"
        );

        // Send the same alpha sample through the native pane conversion. A
        // hidden stack must clear the prior frame even if its pixels survive.
        let mut bundle = formo_api::WatermarkBundle {
            images: [("pixel".into(), image([255, 0, 0, 128]))].into(),
            stack: formo_api::WatermarkStack {
                visible: true,
                marks: vec![formo_api::Watermark {
                    id: "layer".into(),
                    name: "Logo".into(),
                    image_key: "pixel".into(),
                    visible: true,
                    opacity: 50,
                    layer: WatermarkLayer::Foreground,
                    placement: WatermarkPlacement::Positioned,
                    anchor: 8,
                    scale: 25,
                    keep_aspect: true,
                    create_mask: false,
                }],
            }
            .into(),
        };
        let native = |bundle: &formo_api::WatermarkBundle| {
            let pane = PaneWatermarks::native(bundle, [0.; 3]);
            RenderScene {
                watermarks: pane.watermarks,
                watermark_background: pane.watermark_background,
                ..Default::default()
            }
        };
        let transparent = render(native(&bundle), true);
        assert_eq!(pixel(&transparent, 4, 4), [0, 0, 0, 0]);
        assert_eq!(pixel(&transparent, 72, 52), [255, 0, 0, 64]);

        Arc::make_mut(&mut bundle.stack).visible = false;
        let hidden = render(native(&bundle), true);
        assert_eq!(pixel(&hidden, 72, 52), [0; 4]);

        let striped = CaptureFrame {
            size: [2, 1],
            rgba: vec![255, 0, 0, 255, 0, 0, 255, 255],
        };
        let tiled = render(
            RenderScene {
                watermarks: vec![Watermark {
                    image: Arc::new(STANDARD.encode(striped.png().unwrap())),
                    placement: WatermarkPlacement::Tiled,
                    ..Default::default()
                }],
                ..Default::default()
            },
            false,
        );
        let first = pixel(&tiled, 4, 4);
        let second = pixel(&tiled, 14, 4);
        assert!(first[0] > 240 && second[2] > 240, "{first:?}, {second:?}");
        assert_eq!(first, pixel(&tiled, 24, 14));
        assert_eq!(second, pixel(&tiled, 34, 24));
    }
}
