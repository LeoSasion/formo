use super::{Bounds, FaceBuffers, Geometry, Mat4, TransformPreview, Uniform, Vec3, Vertex, wgpu};
use std::sync::Arc;

const SIZE: u32 = 1024;

pub(super) struct Shadows {
    pub layout: wgpu::BindGroupLayout,
    pub surface: wgpu::BindGroup,
    map: wgpu::TextureView,
    pipeline: Option<wgpu::RenderPipeline>,
    camera_layout: wgpu::BindGroupLayout,
    shader: wgpu::ShaderModule,
    prepared: Option<(
        Arc<Geometry>,
        [f32; 3],
        Option<TransformPreview>,
        [[f32; 4]; 4],
        [f32; 4],
    )>,
    caster_buffer: FaceBuffers,
    caster_vertices: Vec<Vertex>,
}

impl Shadows {
    pub fn new(
        device: &wgpu::Device,
        camera: &wgpu::BindGroupLayout,
        shader: &wgpu::ShaderModule,
    ) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("FORMO shadow sampling"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });
        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("FORMO shadow depth map"),
            size: wgpu::Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let map = depth.create_view(&Default::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("FORMO shadow comparison"),
            compare: Some(wgpu::CompareFunction::LessEqual),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let surface = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("FORMO shadow sampling"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&map),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        Self {
            layout,
            surface,
            map,
            pipeline: None,
            camera_layout: camera.clone(),
            shader: shader.clone(),
            prepared: None,
            caster_buffer: FaceBuffers::default(),
            caster_vertices: Vec::new(),
        }
    }

    fn caster_pipeline(
        device: &wgpu::Device,
        camera: &wgpu::BindGroupLayout,
        shader: &wgpu::ShaderModule,
    ) -> wgpu::RenderPipeline {
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("FORMO shadow casters"),
            bind_group_layouts: &[camera],
            push_constant_ranges: &[],
        });
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("FORMO shadow casters"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some("vs_shadow_caster"),
                compilation_options: Default::default(),
                buffers: &[Vertex::layout()],
            },
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: Default::default(),
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 1.2,
                    clamp: 0.0,
                },
            }),
            fragment: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        })
    }

    pub fn clear_geometry(&mut self) {
        self.prepared = None;
        self.caster_buffer = FaceBuffers::default();
        self.caster_vertices = Vec::new();
    }

    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        geometry: &Arc<Geometry>,
        draw_base: &Arc<Geometry>,
        direction: [f32; 3],
        preview: Option<&TransformPreview>,
        camera: &mut Uniform,
        uniform_buffer: &wgpu::Buffer,
        bind: &wgpu::BindGroup,
    ) -> Option<()> {
        let same_geometry = self
            .prepared
            .as_ref()
            .is_some_and(|(old, ..)| Arc::ptr_eq(old, geometry));
        if let Some((_, sun, previous, matrix, ground)) = &self.prepared
            && same_geometry
            && *sun == direction
            && previous.as_ref() == preview
        {
            camera.light_transform = *matrix;
            camera.shadow_ground = *ground;
            return (!self.caster_buffer.is_empty()).then_some(());
        }
        let sun = Vec3::from_array(direction)
            .try_normalize()
            .filter(|sun| sun.z > 0.005)?;
        let mut bounds = geometry.bounds;
        if let Some(preview) = preview {
            for p in geometry.bounds.corners() {
                let p = preview.matrix.transform_point3(p);
                bounds.min = bounds.min.min(p);
                bounds.max = bounds.max.max(p);
            }
        }
        let (transform, ground) = shadow_volume(bounds, sun);
        camera.light_transform = transform.to_cols_array_2d();
        camera.shadow_ground = [ground.min.x, ground.min.y, ground.max.x, ground.max.y];
        if self
            .prepared
            .as_ref()
            .is_none_or(|(old, ..)| !Arc::ptr_eq(&old.draw_epoch, &draw_base.draw_epoch))
        {
            let vertices: Vec<_> = draw_base
                .faces
                .chunks_exact(3)
                // Match the desktop's 70% caster threshold after resolving
                // the face material, colour alpha and independent layer opacity.
                .filter(|f| f[0].opacity >= 0.7)
                .flatten()
                .copied()
                .collect();
            self.caster_buffer.set(
                device,
                queue,
                &self.caster_vertices,
                &vertices,
            );
            self.caster_vertices = vertices;
        }
        self.prepared = Some((
            Arc::clone(geometry),
            direction,
            preview.cloned(),
            camera.light_transform,
            camera.shadow_ground,
        ));
        let casters = (!self.caster_buffer.is_empty()).then_some(&self.caster_buffer)?;
        let pipeline = self
            .pipeline
            .get_or_insert_with(|| Self::caster_pipeline(device, &self.camera_layout, &self.shader));
        queue.write_buffer(uniform_buffer, 0, bytemuck::bytes_of(camera));
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("FORMO sun shadow pass"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("FORMO sun shadow pass"),
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.map,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bind, super::CAMERA_OFFSETS);
            casters.draw_range(
                &mut pass,
                0..casters.len,
                0..if preview.is_some_and(|p| p.copy) {
                    2
                } else {
                    1
                },
                &mut None,
            );
        }
        queue.submit([encoder.finish()]);
        Some(())
    }
}

fn shadow_volume(bounds: Bounds, sun: Vec3) -> (Mat4, Bounds) {
    let center = bounds.center();
    let radius = bounds.radius().max(0.5);
    let up = if sun.z > 0.95 { Vec3::Y } else { Vec3::Z };
    let view = Mat4::look_at_rh(center + sun * radius * 12.0, center, up);
    let corners = bounds.corners();
    let ground = corners.map(|point| {
        let distance = (point.z.max(0.0) / sun.z).min(radius * 8.0);
        (point - sun * distance).with_z(0.0)
    });
    let ground = super::edit::bounds_of(ground.into_iter()).unwrap_or(bounds);
    let shadow_bounds = super::edit::bounds_of(
        corners
            .into_iter()
            .chain(ground.corners())
            .map(|point| view.transform_point3(point)),
    )
    .unwrap_or(bounds);
    let margin = radius * 0.12;
    let projection = Mat4::orthographic_rh(
        shadow_bounds.min.x - margin,
        shadow_bounds.max.x + margin,
        shadow_bounds.min.y - margin,
        shadow_bounds.max.y + margin,
        (-shadow_bounds.max.z - margin).max(0.01),
        -shadow_bounds.min.z + margin,
    );
    let ground = Bounds {
        min: ground.min - Vec3::new(margin, margin, 0.0),
        max: ground.max + Vec3::new(margin, margin, 0.0),
    };
    (projection * view, ground)
}
