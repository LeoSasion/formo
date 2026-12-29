use super::*;

#[cfg(all(test, not(target_arch = "wasm32")))]
pub(super) fn test_device(software: bool) -> (wgpu::Adapter, wgpu::Device, wgpu::Queue) {
    #[cfg(windows)]
    {
        let required = std::env::var("FORMO_TRACE_NATIVE_ADAPTER").ok();
        if !software {
            let gpu = crate::windows_gpu::open(&Default::default(), required.as_deref())
                .expect("available DX12 device");
            return (gpu.adapter, gpu.device, gpu.queue);
        }
        assert!(required.is_none(), "cannot require both hardware and software");
    }
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        force_fallback_adapter: software,
        ..Default::default()
    }))
    .expect("available GPU adapter");
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default()))
        .expect("available GPU device");
    (adapter, device, queue)
}

pub(crate) struct CaptureFrame {
    pub size: [u32; 2],
    pub rgba: Vec<u8>,
}

impl CaptureFrame {
    pub fn png(&self) -> Result<Vec<u8>, String> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, self.size[0], self.size[1]);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header().map_err(|error| error.to_string())?;
        writer
            .write_image_data(&self.rgba)
            .map_err(|error| error.to_string())?;
        writer.finish().map_err(|error| error.to_string())?;
        Ok(bytes)
    }
}

#[derive(Clone)]
pub(crate) struct CaptureSource {
    geometry: Arc<Geometry>,
    watermarks: Arc<WatermarkSet>,
    photo: Option<PhotoBackdrop>,
    pub pose: HomeCamera,
    pub display: DisplayOptions,
}

impl CaptureSource {
    /// The saved style may enable a construction grid. A transparent
    /// animation frame needs only the model and its saved appearance.
    pub(crate) fn hide_construction_grid(&mut self) {
        self.display.grid = false;
        self.display.axes = false;
    }

    pub(crate) fn shows_model(&self) -> bool {
        self.photo.as_ref().is_none_or(|photo| photo.show_model)
    }

    #[cfg(windows)]
    pub(crate) fn with_photo(mut self, photo: PhotoBackdrop) -> Self {
        self.photo = Some(photo);
        self
    }

    pub fn saved(scene: RenderScene, pose: HomeCamera, display: DisplayOptions) -> Self {
        let display = if scene.appearance.is_some() {
            display.with_appearance(scene.appearance)
        } else {
            display
        };
        let geometry = Arc::new(Geometry::new(scene));
        Self {
            watermarks: Arc::clone(&geometry.watermarks),
            geometry,
            photo: None,
            pose,
            display,
        }
    }

    pub fn frame_selection(&self, ids: &[String]) -> Option<Self> {
        let ids: HashSet<_> = ids.iter().map(String::as_str).collect();
        let chosen = |id: Option<&str>| id.is_some_and(|id| ids.contains(id));
        let scene = RenderScene {
            textures: self.geometry.textures.clone(),
            appearance: self.geometry.appearance,
            // Selected edges keep their original custom dash and lettering slots.
            line_patterns: self.geometry.line_patterns.clone(),
            #[cfg(not(target_arch = "wasm32"))]
            line_words: self.geometry.line_words.clone(),
            triangles: self
                .geometry
                .triangles
                .iter()
                .filter(|triangle| chosen(triangle.object.as_deref()))
                .cloned()
                .collect(),
            edges: self
                .geometry
                .line_segments
                .iter()
                .filter(|edge| chosen(edge.object.as_deref()) || chosen(edge.id.as_deref()))
                .cloned()
                .collect(),
            ..Default::default()
        };
        if scene.triangles.is_empty() {
            return None;
        }
        let geometry = Arc::new(Geometry::new(scene));
        let mut camera = Camera::default();
        camera.apply_home(&self.pose);
        camera.home_distance = None;
        let mut pose = self.pose;
        camera.target = geometry.bounds.center();
        pose.target = camera.target.to_array();
        pose.distance = camera.distance(16.0 / 9.0, geometry.bounds);
        Some(Self {
            geometry,
            watermarks: Arc::clone(&self.watermarks),
            photo: None,
            pose,
            display: self.display,
        })
    }

    pub fn update_display(&mut self, display: DisplayOptions) {
        self.display = if self.geometry.appearance.is_some() {
            display.with_appearance(self.geometry.appearance)
        } else {
            display
        };
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn framing_selection_preserves_custom_line_slots() {
    let definition = Arc::new(formo_core::model::lin::Definition {
        label: "Pipe".into(),
        pattern: vec![6., -8., 2., -4.],
        color: None,
        text: Some("GAS".into()),
        text_size: Some(2.5),
        text_at: Some(1),
    });
    let id = "roof".to_owned();
    let slot = 0x8000_0000;
    let scene = RenderScene {
        triangles: vec![Triangle {
            points: [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
            object: Some(id.clone()),
            ..Default::default()
        }],
        edges: vec![Edge {
            points: [[0., 0., 0.], [1., 0., 0.]],
            object: Some(id.clone()),
            custom_dash: [20_f32.to_bits(), slot],
            ..Default::default()
        }],
        line_patterns: vec![[20.; 32]],
        line_words: HashMap::from([(slot, definition)]),
        ..Default::default()
    };
    let pose = HomeCamera {
        target: [0.; 3], distance: 4., yaw: 0., pitch: 0.5, fov_deg: 40.,
        perspective: true, roll_deg: 0., frame_aspect: None, lens: Default::default(),
    };
    let source = CaptureSource::saved(scene, pose, DisplayOptions::default());
    let selection = source.frame_selection(&[id]).unwrap();
    assert_eq!(selection.geometry.line_patterns, source.geometry.line_patterns);
    assert_eq!(selection.geometry.line_words, source.geometry.line_words);
    assert_eq!(selection.geometry.words.len(), 1);
}

impl Viewport {
    pub(crate) fn clear_capture_scene(&mut self) {
        if let Some(capture) = &mut self.capture {
            capture.gpu = None;
            capture.overlay = None;
        }
    }

    pub(crate) fn capture_source(&self) -> CaptureSource {
        CaptureSource {
            geometry: Arc::clone(&self.geometry),
            watermarks: Arc::clone(self.watermarks()),
            photo: self.photo.clone(),
            pose: self.camera_pose(),
            display: self.display,
        }
    }

    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub(crate) fn attach_test_capture(&mut self) {
        let (adapter, device, queue) = test_device(false);
        let info = adapter.get_info();
        eprintln!(
            "scene preview {:?} {:?} {}",
            info.backend, info.device_type, info.name
        );
        self.capture = Some(CaptureTarget::new(device, queue));
    }

    pub(crate) fn can_capture(&self) -> bool {
        self.capture.is_some()
    }

    pub(crate) fn capture_target(&mut self) -> &mut CaptureTarget {
        self.capture
            .as_mut()
            .expect("Capture needs the workbench renderer")
    }

    pub(crate) fn show_capture_source(&self, ui: &mut egui::Ui, source: &CaptureSource) {
        let (canvas, _) = ui.allocate_exact_size(
            ui.available_size().max(Vec2::splat(1.0)),
            egui::Sense::hover(),
        );
        let photo = source.photo.as_ref();
        let rect = photo.map_or(canvas, |photo| photo.rect(canvas));
        let mut camera = Camera::default();
        camera.apply_home(&source.pose);
        let frame = camera.frame(rect, source.geometry.bounds);
        let painter = ui.painter().with_clip_rect(rect);
        ui.painter().rect_filled(canvas, 0, CANVAS);
        let display = capture_display(source.display, photo.is_some());
        paint_scene(
            self.slot,
            #[cfg(any(debug_assertions, feature = "qa-benchmark"))]
            None,
            ui.painter(),
            canvas,
            rect,
            &source.geometry,
            &source.watermarks,
            Uniform::view(frame, display, 0.0, photo.is_some()),
            display,
            photo,
            None,
            None,
            source.geometry.facing_preview(frame, None),
            Vec::new(),
        );
        if photo.is_none_or(|photo| photo.show_model) {
            source.geometry.draw_annotations(&painter, frame, rect);
        }
    }
}

pub(crate) struct CaptureTarget {
    device: wgpu::Device,
    queue: wgpu::Queue,
    gpu: Option<Gpu>,
    allow_equal_strokes: bool,
    #[cfg(test)]
    pub(super) preview: Option<TransformPreview>,
    #[cfg(test)]
    pub(super) selected_owner: f32,
    #[cfg(test)]
    pub(super) dark_workspace: bool,
    #[cfg(test)]
    pub(super) selected_part: Option<Arc<PartSelection>>,
    #[cfg(test)]
    pub(super) equal_test: Option<(wgpu::TextureFormat, f32, Option<bool>)>,
    #[cfg(test)]
    pub(super) shared_faces: Option<shared_faces::DeviceFaces>,
    #[cfg(windows)]
    separate_overlay_device: bool,
    overlay: Option<AnnotationOverlay>,
}

impl CaptureTarget {
    pub fn new(device: wgpu::Device, queue: wgpu::Queue) -> Self {
        Self {
            device,
            queue,
            gpu: None,
            allow_equal_strokes: false,
            #[cfg(test)]
            preview: None,
            #[cfg(test)]
            selected_owner: 0.0,
            #[cfg(test)]
            dark_workspace: false,
            #[cfg(test)]
            selected_part: None,
            #[cfg(test)]
            equal_test: None,
            #[cfg(test)]
            shared_faces: None,
            #[cfg(windows)]
            separate_overlay_device: false,
            overlay: None,
        }
    }

    pub(super) fn for_window(
        device: wgpu::Device,
        queue: wgpu::Queue,
        info: &wgpu::AdapterInfo,
    ) -> Self {
        let mut target = Self::new(device, queue);
        target.allow_equal_strokes = edges::equal_strokes_allowed(info);
        #[cfg(windows)]
        {
            target.separate_overlay_device = info.backend == wgpu::Backend::Dx12
                && info.device_type == wgpu::DeviceType::Cpu;
        }
        target
    }

    // On WARP, creating a second egui renderer on the window device can
    // redirect the window's screen-size uniform to the thumbnail's buffer.
    // Isolate the capture on first overlay use. Geometry is CPU-backed and
    // can be uploaded again. Never submit cached resources to another device.
    #[cfg(windows)]
    fn isolate_overlay(&mut self) -> Result<(), String> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12,
            ..Default::default()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            force_fallback_adapter: true,
            ..Default::default()
        })).map_err(|e| format!("DX12 software capture adapter: {e}"))?;
        if adapter.get_info().device_type != wgpu::DeviceType::Cpu {
            return Err("DX12 software capture requires a software adapter.".into());
        }
        let config = egui_wgpu::WgpuSetupCreateNew::default();
        let descriptor = (config.device_descriptor)(&adapter);
        let (device, queue) = pollster::block_on(adapter.request_device(&descriptor))
            .map_err(|e| format!("DX12 software capture device: {e}"))?;
        debug_assert!(self.overlay.is_none());
        #[cfg(test)]
        {
            self.shared_faces = None;
        }
        self.gpu = None;
        self.device = device;
        self.queue = queue;
        self.separate_overlay_device = false;
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn shared_faces_used(&self) -> bool {
        self.gpu.as_ref().is_some_and(|gpu| gpu.surfaces.has_shared_faces())
    }

    #[cfg(test)]
    pub(super) fn test_model_edges(&self) -> &edges::ModelEdges {
        &self.gpu.as_ref().expect("rendered capture").edges
    }

    pub fn render(
        &mut self,
        source: &CaptureSource,
        size: [u32; 2],
        framing: [u32; 2],
        transparent: bool,
        receive: impl FnOnce(Result<CaptureFrame, String>) + Send + 'static,
    ) {
        #[cfg(windows)]
        if self.separate_overlay_device
            && (source.photo.is_some() || source.geometry.has_annotations())
            && let Err(error) = self.isolate_overlay()
        {
            receive(Err(error));
            return;
        }
        let [width, height] = size;
        let limit = self.device.limits().max_texture_dimension_2d.min(4096);
        if !(1..=limit).contains(&width) || !(1..=limit).contains(&height) {
            receive(Err(format!(
                "Image dimensions must be between 1 and {limit} pixels."
            )));
            return;
        }
        let canvas =
            Rect::from_min_size(Pos2::ZERO, Vec2::new(framing[0] as f32, framing[1] as f32));
        let photo = source.photo.as_ref();
        let rect = photo.map_or(canvas, |photo| photo.rect(canvas));
        let show_model = source.shows_model();
        let mut camera = Camera::default();
        camera.apply_home(&source.pose);
        let frame = camera.frame(rect, source.geometry.bounds);
        let display = capture_display(source.display, photo.is_some());
        #[cfg(not(test))]
        let selected_owner = 0.0;
        #[cfg(test)]
        let selected_owner = self.selected_owner;
        let (format, scale) = (wgpu::TextureFormat::Rgba8Unorm, 1.0);
        #[cfg(test)]
        let (format, scale) = self.equal_test.map_or((format, scale), |(format, scale, _)| (format, scale));
        let uniform = Uniform::view(frame, display, selected_owner, transparent || photo.is_some())
            .with_edge_view(
                rect.width() * width as f32 / canvas.width(),
                rect.height() * height as f32 / canvas.height(),
                scale,
            );
        #[cfg(test)]
        let uniform = {
            let mut view = uniform;
            if self.dark_workspace {
                view.apply_dark_workspace(display);
            }
            view
        };
        let allow_equal_strokes = self.allow_equal_strokes;
        #[cfg(test)]
        let allow_equal_strokes = self.equal_test.is_some() || allow_equal_strokes;
        let gpu = self
            .gpu
            .get_or_insert_with(|| Gpu::new(&self.device, format, allow_equal_strokes));
        #[cfg(test)]
        { gpu.edges.equal_test = self.equal_test.and_then(|(_, _, active)| active); }
        #[cfg(not(test))]
        gpu.prepare(
            &self.device, &self.queue, &source.geometry, &uniform, display, None,
        );
        #[cfg(test)]
        gpu.prepare_model(
            &self.device, &self.queue, &source.geometry, &uniform, display,
            self.preview.as_ref(), self.shared_faces.as_mut(), self.selected_part.as_ref(),
        );
        gpu.surfaces.preview_images(
            &self.device, &self.queue, &source.geometry, source.geometry.facing_preview(frame, None),
        );
        let watermarks = gpu.watermarks.prepare(
            &self.device,
            &self.queue,
            &source.watermarks,
            size.map(|side| side as f32),
        );
        let has_foreground = watermarks
            .as_ref()
            .is_some_and(|watermarks| watermarks.has(WatermarkLayer::Foreground));
        let extent = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = |format, usage| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("FORMO export"),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let color = texture(
            format,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        let depth = texture(
            wgpu::TextureFormat::Depth24Plus,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let color_view = color.create_view(&Default::default());
        let depth_view = depth.create_view(&Default::default());
        let row = width * 4;
        let alignment = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let stride = row.div_ceil(alignment) * alignment;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("FORMO export readback"),
            size: u64::from(stride) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let clear = if transparent {
            wgpu::Color::TRANSPARENT
        } else {
            let [r, g, b, a] = CANVAS.to_normalized_gamma_f32().map(f64::from);
            wgpu::Color { r, g, b, a }
        };
        let behind = photo.filter(|photo| !photo.front || !photo.show_model);
        let mut free = if let Some(photo) = behind {
            self.overlay
                .get_or_insert_with(|| AnnotationOverlay::new(&self.device))
                .draw(
                    &self.device,
                    &self.queue,
                    &mut encoder,
                    &color_view,
                    &source.geometry,
                    frame,
                    rect,
                    canvas,
                    size,
                    Some(photo),
                    false,
                    Some(clear),
                )
        } else {
            Vec::new()
        };
        let front = photo.filter(|photo| photo.front && show_model);
        if show_model || watermarks.is_some() {
            let load = if behind.is_some() {
                wgpu::LoadOp::Load
            } else {
                wgpu::LoadOp::Clear(clear)
            };
            let mut pass = capture_scene_pass(&mut encoder, &color_view, &depth_view, load);
            gpu.paint_backdrop(&mut pass);
            gpu.watermarks
                .draw(&mut pass, watermarks.as_deref(), WatermarkLayer::Background);
            if show_model {
                if photo.is_some() {
                    let sx = width as f32 / canvas.width();
                    let sy = height as f32 / canvas.height();
                    pass.set_viewport(
                        rect.left() * sx,
                        rect.top() * sy,
                        rect.width() * sx,
                        rect.height() * sy,
                        0.0,
                        1.0,
                    );
                }
                gpu.paint_model(&mut pass, display);
            }
            if has_foreground && front.is_none() {
                pass.set_viewport(0.0, 0.0, width as f32, height as f32, 0.0, 1.0);
                gpu.watermarks
                    .draw(&mut pass, watermarks.as_deref(), WatermarkLayer::Foreground);
            }
        }
        // A foreground photograph covers the model and sits below style
        // watermarks. Annotations stay legible above both.
        let front = if has_foreground && let Some(photo) = front {
            free.extend(
                self.overlay
                    .get_or_insert_with(|| AnnotationOverlay::new(&self.device))
                    .draw(
                        &self.device,
                        &self.queue,
                        &mut encoder,
                        &color_view,
                        &source.geometry,
                        frame,
                        rect,
                        canvas,
                        size,
                        Some(photo),
                        false,
                        None,
                    ),
            );
            let mut pass =
                capture_scene_pass(&mut encoder, &color_view, &depth_view, wgpu::LoadOp::Load);
            gpu.watermarks
                .draw(&mut pass, watermarks.as_deref(), WatermarkLayer::Foreground);
            None
        } else {
            front
        };
        let annotations = show_model && source.geometry.has_annotations();
        // One egui renderer owns the screen-size uniform for every capture
        // pass. Submit a prior photo draw before reusing its vertex buffers
        // for annotations. A front photo drawn with them needs only one pass.
        if annotations && photo.is_some() && front.is_none() {
            self.queue.submit([encoder.finish()]);
            encoder = self.device.create_command_encoder(&Default::default());
        }
        if annotations || front.is_some() {
            free.extend(self.overlay
                .get_or_insert_with(|| AnnotationOverlay::new(&self.device))
                .draw(
                    &self.device,
                    &self.queue,
                    &mut encoder,
                    &color_view,
                    &source.geometry,
                    frame,
                    rect,
                    canvas,
                    size,
                    front,
                    annotations,
                    None,
                ));
        }
        encoder.copy_texture_to_buffer(
            color.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(height),
                },
            },
            extent,
        );
        let submission = self.queue.submit([encoder.finish()]);
        if let Some(overlay) = &mut self.overlay {
            for id in free {
                overlay.renderer.free_texture(&id);
            }
        }
        let mapped = buffer.clone();
        #[cfg(target_arch = "wasm32")]
        let (mapped_tx, mapped_rx) = futures_channel::oneshot::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                receive(result.map_err(|error| error.to_string()).map(|()| {
                    let bytes = mapped.slice(..).get_mapped_range();
                    let mut rgba = Vec::with_capacity((row * height) as usize);
                    for padded in bytes.chunks_exact(stride as usize) {
                        rgba.extend_from_slice(&padded[..row as usize]);
                    }
                    if transparent {
                        for pixel in rgba.chunks_exact_mut(4) {
                            let alpha = u16::from(pixel[3]);
                            if alpha != 0 && alpha != 255 {
                                for channel in &mut pixel[..3] {
                                    *channel = ((u16::from(*channel) * 255 + alpha / 2) / alpha)
                                        .min(255)
                                        as u8;
                                }
                            }
                        }
                    }
                    drop(bytes);
                    mapped.unmap();
                    CaptureFrame { size, rgba }
                }));
                #[cfg(target_arch = "wasm32")]
                let _ = mapped_tx.send(());
            });
        #[cfg(not(target_arch = "wasm32"))]
        {
            let device = self.device.clone();
            std::thread::spawn(move || {
                let _ = device.poll(wgpu::PollType::Wait {
                    submission_index: Some(submission),
                    timeout: None,
                });
            });
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = submission;
            if self.device.limits().max_storage_buffers_per_shader_stage == 0 {
                poll_webgl_readback(self.device.clone(), mapped_rx);
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn poll_webgl_readback(device: wgpu::Device, mut mapped: futures_channel::oneshot::Receiver<()>) {
    let Some(window) = web_sys::window() else { return };
    wasm_bindgen_futures::spawn_local(async move {
        // Native browser WebGPU maps asynchronously. The WebGL backend needs a poll,
        // including when the user has closed the preview and the workbench is idle.
        while matches!(mapped.try_recv(), Ok(None)) {
            if device.poll(wgpu::PollType::Poll).is_err() {
                break;
            }
            if matches!(mapped.try_recv(), Ok(None)) {
                let tick = js_sys::Promise::new(&mut |resolve, reject| {
                    if let Err(error) = window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 16) {
                        let _ = reject.call1(&wasm_bindgen::JsValue::UNDEFINED, &error);
                    }
                });
                if wasm_bindgen_futures::JsFuture::from(tick).await.is_err() {
                    break;
                }
            } else {
                break;
            }
        }
    });
}

fn capture_scene_pass<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    depth: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("FORMO export scene"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: depth,
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(1.0),
                store: wgpu::StoreOp::Discard,
            }),
            stencil_ops: None,
        }),
        ..Default::default()
    })
}

struct AnnotationOverlay {
    context: egui::Context,
    renderer: egui_wgpu::Renderer,
    photo: Option<(Arc<egui::ColorImage>, egui::TextureHandle)>,
}

impl AnnotationOverlay {
    fn new(device: &wgpu::Device) -> Self {
        let context = egui::Context::default();
        crate::chrome::setup(&context);
        Self {
            context,
            renderer: egui_wgpu::Renderer::new(
                device,
                wgpu::TextureFormat::Rgba8Unorm,
                egui_wgpu::RendererOptions::PREDICTABLE,
            ),
            photo: None,
        }
    }

    fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        geometry: &Geometry,
        frame: Frame,
        rect: Rect,
        canvas: Rect,
        size: [u32; 2],
        photo: Option<&PhotoBackdrop>,
        annotations: bool,
        clear: Option<wgpu::Color>,
    ) -> Vec<egui::TextureId> {
        let photo_id = photo.map(|photo| {
            if self
                .photo
                .as_ref()
                .is_none_or(|(image, _)| !Arc::ptr_eq(image, &photo.image))
            {
                let handle = self.context.load_texture(
                    "Matched photograph",
                    (*photo.image).clone(),
                    egui::TextureOptions::LINEAR,
                );
                self.photo = Some((Arc::clone(&photo.image), handle));
            }
            self.photo.as_ref().unwrap().1.id()
        });
        let pixels_per_point = size[0] as f32 / canvas.width();
        let mut input = egui::RawInput {
            screen_rect: Some(canvas),
            ..Default::default()
        };
        if let Some(viewport) = input.viewports.get_mut(&egui::ViewportId::ROOT) {
            viewport.native_pixels_per_point = Some(pixels_per_point);
        }
        let output = self.context.run(input, |ctx| {
            let painter = ctx
                .layer_painter(egui::LayerId::background())
                .with_clip_rect(rect);
            if let Some((photo, id)) = photo.zip(photo_id) {
                photo.paint_image(&painter, rect, id);
            }
            if annotations {
                geometry.draw_annotations(&painter, frame, rect);
            }
        });
        let shapes = self
            .context
            .tessellate(output.shapes, output.pixels_per_point);
        for (id, texture) in output.textures_delta.set {
            self.renderer.update_texture(device, queue, id, &texture);
        }
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: size,
            pixels_per_point: output.pixels_per_point,
        };
        let commands = self
            .renderer
            .update_buffers(device, queue, encoder, &shapes, &screen);
        debug_assert!(commands.is_empty(), "annotation draw uses only egui shapes");
        let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("FORMO annotation overlay"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: clear.map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        self.renderer
            .render(&mut pass.forget_lifetime(), &shapes, &screen);
        output.textures_delta.free
    }
}

fn capture_display(display: DisplayOptions, photo: bool) -> DisplayOptions {
    if photo {
        DisplayOptions {
            grid: false,
            axes: false,
            ..display
        }
    } else {
        display
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
impl CaptureSource {
    pub(super) fn test_geometry(&mut self) -> &mut Geometry {
        Arc::get_mut(&mut self.geometry).unwrap()
    }
}
