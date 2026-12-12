//! Draw the boundaries between pixels with different visible group owners.
use std::sync::Weak;

use super::*;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "viewport_contour_tests.rs"]
mod tests;

const OWNER_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;

struct Attachment {
    size: [u32; 2],
    owners: wgpu::TextureView,
    depth: wgpu::TextureView,
    composite: wgpu::BindGroup,
}

struct Membership {
    texture: wgpu::Texture,
    bind: wgpu::BindGroup,
}

pub(super) struct VisibleContours {
    member_layout: wgpu::BindGroupLayout,
    composite_layout: wgpu::BindGroupLayout,
    face: wgpu::RenderPipeline,
    face_shared: Option<wgpu::RenderPipeline>,
    wire: Option<wgpu::RenderPipeline>,
    mask_layout: wgpu::PipelineLayout,
    composite: wgpu::RenderPipeline,
    ink_buffer: wgpu::Buffer,
    ink: [f32; 4],
    membership: Option<Membership>,
    attachment: Option<Attachment>,
    selection: Vec<u32>,
    draw_base: Weak<Geometry>,
    rendered: Weak<Geometry>,
    camera: Option<Uniform>,
    wires: Option<DrawBuffer>,
}

fn texture_layout(
    device: &wgpu::Device,
    visibility: wgpu::ShaderStages,
    sample_type: wgpu::TextureSampleType,
) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("FORMO contour texture"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility,
            ty: wgpu::BindingType::Texture {
                sample_type,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }],
    })
}

fn texture(
    device: &wgpu::Device,
    label: &'static str,
    [width, height]: [u32; 2],
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

fn bind_texture(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    view: &wgpu::TextureView,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("FORMO contour texture"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::TextureView(view),
        }],
    })
}

fn depth_state(write: bool) -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: DEPTH_FORMAT,
        depth_write_enabled: write,
        depth_compare: if write {
            wgpu::CompareFunction::LessEqual
        } else {
            wgpu::CompareFunction::Always
        },
        stencil: Default::default(),
        bias: Default::default(),
    }
}

fn owner_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    vertex: &str,
) -> wgpu::RenderPipeline {
    let vertex_layout = [Vertex::layout(), shared_faces::FaceInstance::layout()];
    let wire = vertex == "vs_contour_wire";
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("FORMO contour owner"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(vertex),
            compilation_options: Default::default(),
            buffers: if vertex == "vs_contour_owner_shared" {
                &vertex_layout
            } else {
                &vertex_layout[..1]
            },
        },
        primitive: wgpu::PrimitiveState {
            topology: if wire {
                wgpu::PrimitiveTopology::LineList
            } else {
                wgpu::PrimitiveTopology::TriangleList
            },
            ..Default::default()
        },
        depth_stencil: Some(depth_state(true)),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(if wire {
                "fs_contour_wire"
            } else {
                "fs_contour_owner"
            }),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: OWNER_FORMAT,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview: None,
        cache: None,
    })
}

fn composite_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("FORMO contour display"),
        bind_group_layouts: &[layout],
        push_constant_ranges: &[],
    });
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("FORMO contour display"),
        source: wgpu::ShaderSource::Wgsl(include_str!("viewport_contour_composite.wgsl").into()),
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("FORMO contour display"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_contours"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: Some(depth_state(false)),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some(if format.is_srgb() {
                "fs_contours_linear"
            } else {
                "fs_contours_gamma"
            }),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview: None,
        cache: None,
    })
}

impl VisibleContours {
    pub(super) fn new(device: &wgpu::Device, gpu: &Gpu) -> Self {
        let member_layout = texture_layout(
            device,
            wgpu::ShaderStages::VERTEX,
            wgpu::TextureSampleType::Uint,
        );
        let composite_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("FORMO contour display bindings"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let ink = [0.0; 4];
        let ink_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("FORMO contour ink"),
            contents: bytemuck::bytes_of(&ink),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let mask_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("FORMO contour owners"),
            bind_group_layouts: &[
                &gpu.bind_layout,
                &gpu.surfaces.layout,
                &gpu.shadows.layout,
                &member_layout,
            ],
            push_constant_ranges: &[],
        });
        Self {
            face: owner_pipeline(
                device,
                &mask_layout,
                &gpu.model_pipelines.shader,
                "vs_contour_owner",
            ),
            composite: composite_pipeline(device, &composite_layout, gpu.model_pipelines.format),
            ink_buffer,
            ink,
            member_layout,
            composite_layout,
            mask_layout,
            face_shared: None,
            wire: None,
            attachment: None,
            membership: None,
            selection: Vec::new(),
            draw_base: Weak::new(),
            rendered: Weak::new(),
            camera: None,
            wires: None,
        }
    }

    fn upload_selection(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, ids: &[u32]) {
        let count = ids.iter().copied().max().unwrap_or(0) / 8 + 1;
        let limit = device.limits().max_texture_dimension_2d;
        let member = match self.membership.as_ref() {
            Some(member) if member.texture.width() * member.texture.height() >= count => member,
            _ => {
                let width = count.min(limit);
                let tex = texture(
                    device,
                    "FORMO contour selection",
                    [width, count.div_ceil(width)],
                    wgpu::TextureFormat::R8Uint,
                    wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                );
                let bind = bind_texture(
                    device,
                    &self.member_layout,
                    &tex.create_view(&Default::default()),
                );
                self.membership.insert(Membership { texture: tex, bind })
            }
        };
        let extent = member.texture.size();
        let mut values = vec![0; extent.width as usize * extent.height as usize];
        for &id in ids {
            values[id as usize / 8] |= 1 << (id % 8);
        }
        queue.write_texture(
            member.texture.as_image_copy(),
            &values,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(extent.width),
                rows_per_image: None,
            },
            extent,
        );
        self.selection.clear();
        self.selection.extend_from_slice(ids);
    }

    fn prepare_attachments(&mut self, device: &wgpu::Device, size: [u32; 2]) {
        let owners = texture(
            device,
            "FORMO visible group owners",
            size,
            OWNER_FORMAT,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        )
        .create_view(&Default::default());
        let depth = texture(
            device,
            "FORMO contour depth",
            size,
            DEPTH_FORMAT,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        )
        .create_view(&Default::default());
        let composite = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("FORMO contour display bindings"),
            layout: &self.composite_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&owners) },
                wgpu::BindGroupEntry { binding: 1, resource: self.ink_buffer.as_entire_binding() },
            ],
        });
        self.attachment = Some(Attachment {
            size,
            owners,
            depth,
            composite,
        });
    }

    fn prepare_wires(
        &mut self,
        device: &wgpu::Device,
        gpu: &Gpu,
        geometry: &Geometry,
        ids: &[u32],
    ) {
        let mut wires: HashSet<_> = ids.iter().copied().collect();
        for face in geometry.faces.chunks_exact(3) {
            wires.remove(&(face[0].object as u32));
            if wires.is_empty() {
                break;
            }
        }
        let mut vertices = Vec::new();
        if !wires.is_empty() {
            for edge in geometry.line_segments.iter().filter(|edge| !edge.soft) {
                if let Some(id) = edge.object.as_ref().and_then(|id| geometry.ids.get(id))
                    && wires.contains(&(*id as u32))
                {
                    vertices.extend(edge.points.map(|point| Vertex {
                        point,
                        object: *id,
                        ..Default::default()
                    }));
                }
            }
        }
        self.wires = DrawBuffer::new(device, &vertices);
        if self.wires.is_some() && self.wire.is_none() {
            self.wire = Some(owner_pipeline(
                device,
                &self.mask_layout,
                &gpu.model_pipelines.shader,
                "vs_contour_wire",
            ));
        }
    }

    pub(super) fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        gpu: &Gpu,
        size: [u32; 2],
        ids: &[u32],
    ) {
        let size = size.map(|n| n.clamp(1, device.limits().max_texture_dimension_2d));
        let selection_changed = self.selection != ids;
        if selection_changed {
            self.upload_selection(device, queue, ids);
        }
        let draw_base = gpu.draw_base.as_ref().expect("prepared model");
        let base_key = Arc::downgrade(draw_base);
        if selection_changed || !self.draw_base.ptr_eq(&base_key) {
            self.prepare_wires(device, gpu, draw_base, ids);
            self.draw_base = base_key;
        }
        let size_changed = self
            .attachment
            .as_ref()
            .is_none_or(|target| target.size != size);
        if size_changed {
            self.prepare_attachments(device, size);
        }
        let geometry = gpu.uploaded.as_ref().expect("prepared model");
        let geometry_key = Arc::downgrade(geometry);
        let camera = gpu.last_camera.expect("prepared camera");
        let ink = rgb_with(camera.model_selection, camera.model_selection_enabled);
        if self.ink != ink {
            queue.write_buffer(&self.ink_buffer, 0, bytemuck::bytes_of(&ink));
            self.ink = ink;
        }
        if !size_changed
            && !selection_changed
            && self.rendered.ptr_eq(&geometry_key)
            && self.camera.as_ref().map(bytemuck::bytes_of) == Some(bytemuck::bytes_of(&camera))
        {
            return;
        }
        self.camera = Some(camera);
        self.rendered = geometry_key;
        let use_shared = gpu.surfaces.has_shared_faces();
        if use_shared && self.face_shared.is_none() {
            self.face_shared = Some(owner_pipeline(
                device,
                &self.mask_layout,
                &gpu.model_pipelines.shader,
                "vs_contour_owner_shared",
            ));
        }
        let target = self
            .attachment
            .as_ref()
            .expect("prepared contour attachments");
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("FORMO nearest visible owners"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.owners,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &target.depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_pipeline(if use_shared {
            self.face_shared
                .as_ref()
                .expect("prepared shared contour pipeline")
        } else {
            &self.face
        });
        gpu.bind_scene(&mut pass);
        pass.set_bind_group(
            3,
            &self
                .membership
                .as_ref()
                .expect("prepared contour groups")
                .bind,
            &[],
        );
        gpu.surfaces.draw_opaque(&mut pass, gpu.copies);
        if gpu.surfaces.has_translucent_batches() {
            pass.set_pipeline(&self.face);
            gpu.surfaces.draw_translucent(&mut pass, gpu.copies);
        }
        if let Some(wires) = &self.wires {
            pass.set_pipeline(self.wire.as_ref().expect("prepared wire contours"));
            wires.draw_range(&mut pass, 0..wires.len, gpu.copies);
        }
    }

    pub(super) fn paint(&self, pass: &mut wgpu::RenderPass<'_>) {
        let target = self
            .attachment
            .as_ref()
            .expect("prepared contour attachments");
        pass.set_pipeline(&self.composite);
        pass.set_bind_group(0, &target.composite, &[]);
        pass.draw(0..3, 0..1);
    }
}
