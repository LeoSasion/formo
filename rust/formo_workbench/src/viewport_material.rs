use std::{
    collections::{BTreeMap, HashMap},
    io::Cursor,
    ops::Range,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use png::{ColorType, Decoder, Transformations};

use std::sync::Arc;
use super::{BackMaterial, FaceBuffers, Geometry, Mat4, SurfaceAlpha, Vec3, Vertex, shared_faces::SharedFaceDraw, wgpu};

#[derive(Clone, serde::Deserialize)]
pub(super) struct SurfaceAsset {
    png: String,
    alpha: bool,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub(super) tile: Option<Arc<formo_core::model::textures::Tile>>,
}

#[derive(Clone, serde::Deserialize)]
pub(super) struct ReferenceImage {
    // Only loose images can be addressed by material. Instances use the
    // editable owner in the current context, exactly like closed geometry.
    #[serde(skip)]
    pub(super) owner: Option<String>,
    #[serde(skip)]
    pub(super) foot: Option<f32>,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub(super) cuts: Option<Arc<formo_core::model::display::SectionVolume>>,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub(super) source: Option<formo_core::model::textures::Reference>,
    pub(super) texture: String,
    pub(super) corners: [[f32; 3]; 4],
    #[serde(default)]
    pub(super) snap: bool,
    pub(super) opacity: f32,
}

#[cfg(not(target_arch = "wasm32"))]
impl SurfaceAsset {
    pub(super) fn from_tile(tile: Arc<formo_core::model::textures::Tile>) -> Self {
        Self {
            png: String::new(),
            alpha: tile.alpha,
            tile: Some(tile),
        }
    }
}

impl ReferenceImage {
    fn vertices(&self) -> [Vertex; 6] {
        let uv = [[0., 1.], [1., 1.], [1., 0.], [0., 0.]];
        [0, 1, 2, 0, 2, 3].map(|i| Vertex {
            point: self.corners[i],
            uv: uv[i],
            opacity: self.opacity.clamp(0.0, 1.0),
            face_flags: Vertex::TEXTURED,
            side: 4.0,
            ..Vertex::default()
        })
    }
}

#[test]
fn reference_image_fits_view_and_has_upright_uvs_without_editable_faces() {
    let geometry = Geometry::new(super::RenderScene {
        reference_images: vec![ReferenceImage {
            #[cfg(not(target_arch = "wasm32"))]
            source: None,
            owner: None,
            foot: None,
            #[cfg(not(target_arch = "wasm32"))]
            cuts: None,
            texture: "asset".into(),
            snap: true,
            corners: [[1., 2., 3.], [5., 2., 3.], [5., 2., 5.], [1., 2., 5.]],
            opacity: 0.6,
        }],
        ..Default::default()
    });
    assert!(geometry.triangles.is_empty() && geometry.edges.is_empty());
    assert_eq!(geometry.bounds.min, Vec3::new(1., 2., 3.));
    assert_eq!(geometry.bounds.max, Vec3::new(5., 2., 5.));
    let vertices = geometry.reference_images[0].vertices();
    assert_eq!(vertices[0].uv, [0., 1.]);
    assert_eq!(vertices[2].uv, [1., 0.]);
    assert_eq!(vertices[5].uv, [0., 0.]);
    assert!(vertices.iter().all(|v| v.object == 0. && v.opacity == 0.6));
}

pub(crate) fn decode_surface_png(bytes: &[u8]) -> Result<([u32; 2], Vec<u8>), String> {
    decode_display_png(bytes, u32::MAX, 2048 * 2048 * 4)
}

pub(super) fn decode_display_png(
    bytes: &[u8],
    max_side: u32,
    max_bytes: usize,
) -> Result<([u32; 2], Vec<u8>), String> {
    let mut decoder = Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|error| error.to_string())?;
    let info = reader.info();
    if info.width > max_side || info.height > max_side {
        return Err("Texture is too large to display.".to_owned());
    }
    let size = reader
        .output_buffer_size()
        .filter(|&size| size <= max_bytes)
        .ok_or_else(|| "Texture is too large to display.".to_owned())?;
    let mut data = vec![0; size];
    let info = reader
        .next_frame(&mut data)
        .map_err(|error| error.to_string())?;
    data.truncate(info.buffer_size());
    let rgba = match info.color_type {
        ColorType::Rgba => data,
        ColorType::Rgb => data
            .chunks_exact(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        ColorType::Grayscale => data.into_iter().flat_map(|g| [g, g, g, 255]).collect(),
        ColorType::GrayscaleAlpha => data
            .chunks_exact(2)
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        ColorType::Indexed => return Err("Could not expand the PNG palette.".to_owned()),
    };
    Ok(([info.width, info.height], rgba))
}

#[derive(Default)]
struct Batches {
    buffer: FaceBuffers,
    ranges: Vec<(Option<String>, Range<u32>)>,
    vertices: Vec<Vertex>,
}

impl Batches {
    fn upload<'a>(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        vertices: impl IntoIterator<Item = (Option<&'a str>, &'a [Vertex])>,
    ) {
        let mut all = Vec::new();
        self.ranges.clear();
        for (texture, vertices) in vertices {
            let start = all.len() as u32;
            all.extend_from_slice(vertices);
            let end = all.len() as u32;
            if let Some((last, range)) = self.ranges.last_mut()
                && last.as_deref() == texture
            {
                range.end = end;
            } else {
                self.ranges.push((texture.map(str::to_owned), start..end));
            }
        }
        self.buffer.set(device, queue, &self.vertices, &all);
        self.vertices = all;
    }

    fn draw(&self, render: &mut wgpu::RenderPass<'_>, materials: &SurfaceDraws, copies: u32) {
        if !self.buffer.is_empty() {
            let mut bound_page = None;
            for (texture, range) in &self.ranges {
                let bind = texture
                    .as_ref()
                    .and_then(|id| materials.textures.get(id))
                    .or(materials.white.as_ref())
                    .expect("default texture uploaded");
                render.set_bind_group(1, bind, &[]);
                self.buffer
                    .draw_range(render, range.clone(), 0..copies, &mut bound_page);
            }
        }
    }
}

struct TranslucentTriangle {
    texture: Option<String>,
    vertices: [Vertex; 3],
    center: Vec3,
}

pub(super) struct SurfaceDraws {
    pub layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    white: Option<wgpu::BindGroup>,
    textures: HashMap<String, wgpu::BindGroup>,
    opaque: Batches,
    images: Batches,
    image_preview: Option<super::ImagePreview>,
    direct_opaque: bool,
    shared_opaque: Option<Arc<SharedFaceDraw>>,
    translucent: Batches,
    transparent_faces: Vec<TranslucentTriangle>,
    last_transform: Option<[[f32; 4]; 4]>,
    depth_order: Vec<(f32, usize)>,
    uploaded_order: Vec<usize>,
    preview_ranges: Vec<(Option<String>, Range<u32>, u32)>,
    last_placed_order: Option<(u64, [[f32; 4]; 4])>,
}

impl SurfaceDraws {
    pub fn new(device: &wgpu::Device) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("FORMO surface texture"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("FORMO repeating surface sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            layout,
            sampler,
            white: None,
            textures: HashMap::new(),
            opaque: Batches::default(),
            images: Batches::default(),
            image_preview: None,
            direct_opaque: false,
            shared_opaque: None,
            translucent: Batches::default(),
            transparent_faces: Vec::new(),
            last_transform: None,
            depth_order: Vec::new(),
            uploaded_order: Vec::new(),
            preview_ranges: Vec::new(),
            last_placed_order: None,
        }
    }

    fn bind_image(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        [width, height]: [u32; 2],
        rgba: &[u8],
    ) -> wgpu::BindGroup {
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("FORMO surface image"),
            size,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            mip_level_count: 1,
            sample_count: 1,
            view_formats: &[],
        });
        queue.write_texture(
            texture.as_image_copy(),
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            size,
        );
        let view = texture.create_view(&Default::default());
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("FORMO surface image"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }

    pub fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        geometry: &Geometry,
        previous: Option<&Geometry>,
        alpha: SurfaceAlpha,
        shared: Option<Arc<SharedFaceDraw>>,
    ) {
        if self.white.is_none() {
            self.white = Some(self.bind_image(device, queue, [1, 1], &[255; 4]));
        }
        self.textures
            .retain(|key, _| geometry.textures.contains_key(key));
        for (key, asset) in &geometry.textures {
            if self.textures.contains_key(key) {
                continue;
            }
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(tile) = &asset.tile {
                let bind = self.bind_image(device, queue, tile.pixels, &tile.rgba);
                self.textures.insert(key.clone(), bind);
                continue;
            }
            if let Ok(png) = STANDARD.decode(&asset.png)
                && let Ok((size, pixels)) = decode_surface_png(&png)
            {
                let bind = self.bind_image(device, queue, size, &pixels);
                self.textures.insert(key.clone(), bind);
            }
        }
        if !geometry.reference_images.is_empty() || self.has_images() {
            self.upload_images(device, queue, geometry, None);
        }
        self.last_placed_order = None;
        self.transparent_faces.clear();
        self.last_transform = None;
        self.uploaded_order.clear();
        self.translucent.ranges.clear();
        self.shared_opaque = shared;
        if geometry.simple_opaque && alpha != SurfaceAlpha::Xray {
            if self.shared_opaque.is_some() {
                self.opaque.buffer = FaceBuffers::default();
            } else {
                // These vertices are already in draw order; the confirmed Geometry
                // owns the comparison data and no extra CPU batch is needed.
                let old = previous
                    .filter(|_| self.direct_opaque)
                    .map_or(&[][..], |g| g.faces.as_slice());
                self.opaque.buffer.set(device, queue, old, &geometry.faces);
            }
            if !self.direct_opaque {
                self.translucent = Batches::default();
                self.transparent_faces = Vec::new();
                self.depth_order = Vec::new();
                self.uploaded_order = Vec::new();
                self.preview_ranges = Vec::new();
                self.opaque.vertices = Vec::new();
            }
            self.opaque.ranges.clear();
            self.opaque
                .ranges
                .push((None, 0..geometry.faces.len() as u32));
            self.direct_opaque = true;
            return;
        }
        self.direct_opaque = false;
        let mut opaque = BTreeMap::<Option<&str>, Vec<_>>::new();
        for (triangle, vertices) in geometry
            .triangles
            .iter()
            .zip(geometry.faces.chunks_exact(3))
        {
            let front: [Vertex; 3] = vertices.try_into().unwrap();
            let back = match &triangle.back {
                Some(BackMaterial::Paint {
                    color,
                    material_rgba,
                    uv,
                    texture,
                }) => {
                    let (color_and_shade, opacity) =
                        super::matte_color(*color, *material_rgba, front[0].color_and_shade[3]);
                    let mut vertices = front;
                    for (v, uv) in vertices.iter_mut().zip(uv) {
                        v.color_and_shade = color_and_shade;
                        v.opacity = opacity;
                        v.uv = *uv;
                        v.face_flags &= !Vertex::DEFAULT_FRONT;
                        v.side = 3.0;
                    }
                    Some((texture.as_deref(), vertices))
                }
                _ => None,
            };
            for (texture, mut vertices) in
                std::iter::once((triangle.texture.as_deref(), front)).chain(back)
            {
                let texture = texture.filter(|id| self.textures.contains_key(*id));
                if texture.is_some() {
                    for vertex in &mut vertices {
                        vertex.face_flags |= Vertex::TEXTURED;
                    }
                }
                let translucent = match alpha {
                    SurfaceAlpha::Opaque => false,
                    SurfaceAlpha::Xray => true,
                    SurfaceAlpha::Material => {
                        vertices[0].opacity < 1.0
                            || texture.is_some_and(|id| geometry.textures[id].alpha)
                    }
                };
                if translucent {
                    let [a, b, c] = triangle.points.map(Vec3::from_array);
                    self.transparent_faces.push(TranslucentTriangle {
                        texture: texture.map(str::to_owned),
                        vertices,
                        center: (a + b + c) / 3.0,
                    });
                } else {
                    opaque
                        .entry(texture)
                        .or_default()
                        .extend_from_slice(&vertices);
                }
            }
        }
        self.opaque.upload(
            device,
            queue,
            opaque
                .iter()
                .map(|(texture, data)| (*texture, data.as_slice())),
        );
    }

    pub fn order_translucent(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        transform: [[f32; 4]; 4],
        preview: Option<&super::TransformPreview>,
        members: &super::preview::PreviewMembers,
        placements: &super::placements::Placements,
    ) {
        let key = (preview.is_none() && placements.count() > 0)
            .then_some((placements.version, transform));
        if key.is_some() && self.last_placed_order == key {
            return;
        }
        self.last_placed_order = key;
        self.preview_ranges.clear();
        if self.transparent_faces.is_empty() {
            return;
        }
        if preview.is_some() || placements.count() > 0 {
            // Vertex storage stays fixed throughout a gesture. Change draw ranges
            // to blend the moving surfaces and their copies in camera-depth order.
            if self.uploaded_order.is_empty() {
                self.order_static_translucent(device, queue, transform);
            }
            let copy = preview.is_some_and(|p| p.copy);
            let preview_matrix = preview.map_or(Mat4::IDENTITY, |p| p.matrix);
            let placed_point =
                |matrix: Option<Mat4>, p| matrix.map_or(p, |m| m.transform_point3(p));
            let matrix = Mat4::from_cols_array_2d(&transform);
            let mut order = Vec::with_capacity(self.uploaded_order.len());
            for (slot, &index) in self.uploaded_order.iter().enumerate() {
                let face = &self.transparent_faces[index];
                let id = face.vertices[0].object;
                let pose = placements.matrix(id);
                let center = placed_point(pose, face.center);
                let owner = if preview.is_some() {
                    members.owner(id)
                } else {
                    2
                };
                if copy {
                    order.push((matrix.project_point3(center).z, slot, 0));
                    if owner & 1 != 1 {
                        continue;
                    }
                }
                let center = if owner & 1 == 1 {
                    preview_matrix.transform_point3(center)
                } else if owner == 2 || members.point_count == 0 {
                    center
                } else {
                    face.vertices
                        .iter()
                        .map(|v| {
                            let p = placed_point(pose, Vec3::from_array(v.point));
                            if members.moves(owner, p.to_array()) {
                                preview_matrix.transform_point3(p)
                            } else {
                                p
                            }
                        })
                        .sum::<Vec3>()
                        / 3.0
                };
                order.push((matrix.project_point3(center).z, slot, u32::from(copy)));
            }
            order.sort_unstable_by(|a, b| {
                b.0.total_cmp(&a.0)
                    .then_with(|| (a.1, a.2).cmp(&(b.1, b.2)))
            });
            for (_, slot, instance) in order {
                let texture = &self.transparent_faces[self.uploaded_order[slot]].texture;
                let start = slot as u32 * 3;
                if let Some((last, r, pass)) = self.preview_ranges.last_mut()
                    && last == texture
                    && r.end == start
                    && *pass == instance
                {
                    r.end += 3;
                } else {
                    self.preview_ranges
                        .push((texture.clone(), start..start + 3, instance));
                }
            }
            return;
        }
        self.order_static_translucent(device, queue, transform);
    }

    fn order_static_translucent(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        transform: [[f32; 4]; 4],
    ) {
        if self.last_transform == Some(transform) {
            return;
        }
        self.last_transform = Some(transform);
        let matrix = Mat4::from_cols_array_2d(&transform);
        self.depth_order.clear();
        self.depth_order.extend(
            self.transparent_faces
                .iter()
                .enumerate()
                .map(|(index, face)| (matrix.project_point3(face.center).z, index)),
        );
        self.depth_order
            .sort_unstable_by(|(a, i), (b, j)| b.total_cmp(a).then_with(|| i.cmp(j)));
        let order = self.depth_order.iter().map(|&(_, index)| index);
        if self.uploaded_order.iter().copied().eq(order.clone()) {
            return;
        }
        self.uploaded_order.clear();
        self.uploaded_order.extend(order);
        self.translucent.upload(
            device,
            queue,
            self.uploaded_order.iter().map(|&index| {
                let face = &self.transparent_faces[index];
                (face.texture.as_deref(), face.vertices.as_slice())
            }),
        );
    }

    pub(super) fn preview_images(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, geometry: &Geometry, preview: Option<super::ImagePreview>) {
        if self.image_preview != preview {
            self.upload_images(device, queue, geometry, preview);
        }
    }

    fn upload_images(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, geometry: &Geometry, preview: Option<super::ImagePreview>) {
        let images: Vec<_> = geometry.reference_images.iter().enumerate()
            .filter(|(_, image)| self.textures.contains_key(&image.texture))
            .map(|(index, image)| {
                let vertices = if let Some(&corners) = preview.as_ref().and_then(|drafts| drafts.get(&index)) {
                    ReferenceImage { corners, ..image.clone() }.vertices()
                } else {
                    image.vertices()
                };
                (image.texture.as_str(), vertices)
            }).collect();
        self.images.upload(device, queue, images.iter().map(|(id, vertices)| (Some(*id), vertices.as_slice())));
        self.image_preview = preview;
    }

    pub fn clear_texture(&self, render: &mut wgpu::RenderPass<'_>) {
        render.set_bind_group(
            1,
            self.white.as_ref().expect("default texture uploaded"),
            &[],
        );
    }

    pub fn has_shared_faces(&self) -> bool {
        self.shared_opaque.is_some()
    }

    pub fn has_images(&self) -> bool {
        !self.images.ranges.is_empty()
    }

    pub fn draw_images(&self, render: &mut wgpu::RenderPass<'_>) {
        self.images.draw(render, self, 1);
    }

    pub fn has_opaque_batches(&self) -> bool {
        self.has_shared_faces() || (!self.opaque.buffer.is_empty() && !self.opaque.ranges.is_empty())
    }

    #[cfg(test)]
    pub(super) fn shared_draw_for_test(&self) -> Option<&Arc<SharedFaceDraw>> {
        self.shared_opaque.as_ref()
    }

    pub fn draw_opaque(&self, render: &mut wgpu::RenderPass<'_>, copies: u32) {
        if let Some(shared) = &self.shared_opaque {
            self.clear_texture(render);
            shared.draw(render, copies);
        } else {
            self.opaque.draw(render, self, copies);
        }
    }

    pub fn has_translucent_batches(&self) -> bool {
        !self.translucent.buffer.is_empty()
            && (!self.translucent.ranges.is_empty() || !self.preview_ranges.is_empty())
    }

    pub fn draw_translucent(&self, render: &mut wgpu::RenderPass<'_>, copies: u32) {
        if self.preview_ranges.is_empty() {
            self.translucent.draw(render, self, copies);
        } else if !self.translucent.buffer.is_empty() {
            let mut bound_page = None;
            for (texture, range, instance) in &self.preview_ranges {
                let bind = texture
                    .as_ref()
                    .and_then(|id| self.textures.get(id))
                    .or(self.white.as_ref())
                    .unwrap();
                render.set_bind_group(1, bind, &[]);
                self.translucent.buffer.draw_range(
                    render,
                    range.clone(),
                    *instance..*instance + 1,
                    &mut bound_page,
                );
            }
        }
    }
}
