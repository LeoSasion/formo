//! Random-access viewport data. WebGL 2 has vertex textures but no storage buffers.
use super::wgpu;

const TEXEL_BYTES: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Records {
    Buffer(wgpu::Buffer),
    Texture {
        texture: wgpu::Texture,
        view: wgpu::TextureView,
    },
}

impl Records {
    pub fn new(device: &wgpu::Device, label: &str, size: usize) -> Self {
        if device.limits().max_storage_buffers_per_shader_stage > 0 {
            return Self::Buffer(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        let texels = size.div_ceil(TEXEL_BYTES) as u32;
        let width = texels.min(device.limits().max_texture_dimension_2d);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width,
                height: texels.div_ceil(width),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        Self::Texture { texture, view }
    }

    pub fn shader(&self) -> &'static str {
        match self {
            Self::Buffer(_) => include_str!("viewport_records_storage.wgsl"),
            Self::Texture { .. } => include_str!("viewport_records_texture.wgsl"),
        }
    }

    pub fn layout(&self, binding: u32) -> wgpu::BindGroupLayoutEntry {
        let ty = match self {
            Self::Buffer(_) => wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            Self::Texture { .. } => wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Uint,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
        };
        wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX,
            ty,
            count: None,
        }
    }

    pub fn binding(&self) -> wgpu::BindingResource<'_> {
        match self {
            Self::Buffer(buffer) => buffer.as_entire_binding(),
            Self::Texture { view, .. } => wgpu::BindingResource::TextureView(view),
        }
    }

    pub fn size(&self) -> usize {
        match self {
            Self::Buffer(buffer) => buffer.size() as usize,
            Self::Texture { texture, .. } => {
                texture.width() as usize * texture.height() as usize * TEXEL_BYTES
            }
        }
    }

    pub fn write(&self, queue: &wgpu::Queue, offset: usize, bytes: &[u8]) {
        let texture = match self {
            Self::Buffer(buffer) => {
                queue.write_buffer(buffer, offset as u64, bytes);
                return;
            }
            Self::Texture { texture, .. } => texture,
        };
        debug_assert_eq!(offset % TEXEL_BYTES, 0);
        debug_assert_eq!(bytes.len() % TEXEL_BYTES, 0);
        let stride = texture.width() as usize;
        let mut texel = offset / TEXEL_BYTES;
        let mut remaining = bytes;
        while !remaining.is_empty() {
            let x = texel % stride;
            let y = texel / stride;
            let available = remaining.len() / TEXEL_BYTES;
            let (width, height) = if x == 0 && available >= stride {
                (stride, available / stride)
            } else {
                (available.min(stride - x), 1)
            };
            let count = width * height;
            let (data, rest) = remaining.split_at(count * TEXEL_BYTES);
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: x as u32,
                        y: y as u32,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some((width * TEXEL_BYTES) as u32),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: width as u32,
                    height: height as u32,
                    depth_or_array_layers: 1,
                },
            );
            remaining = rest;
            texel += count;
        }
    }
}
