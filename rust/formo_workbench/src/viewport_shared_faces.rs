//! The direct-opaque face path can reuse one verified local vertex block.

use std::{
    mem::size_of,
    sync::{Arc, Weak},
};

use super::{DrawBuffer, Geometry, Pod, Vertex, Zeroable, shared_geometry, wgpu};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct FaceInstance {
    translation: [f32; 3],
    owner: f32,
    copy_step: u32,
    matte: f32,
}

impl FaceInstance {
    const ATTRIBUTES: [wgpu::VertexAttribute; 4] =
        wgpu::vertex_attr_array![7 => Float32x3, 8 => Float32, 9 => Uint32, 10 => Float32];

    pub(super) fn layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &Self::ATTRIBUTES,
        }
    }
}

// Vertex is 13 tightly packed 32-bit words. Compare the old upload's words without
// copying a complete temporary Vertex per expanded corner.
#[inline]
fn matches_vertex(
    local: &Vertex,
    actual: &Vertex,
    offset: [f32; 3],
    owner: u32,
    matte: u32,
) -> bool {
    let prototype: &[u32; 13] = bytemuck::cast_ref(local);
    let expanded: &[u32; 13] = bytemuck::cast_ref(actual);
    let moved = |axis: usize| {
        let value = local.point[axis];
        if offset[axis] != 0.0 {
            (value + offset[axis]).to_bits()
        } else {
            value.to_bits()
        }
    };
    expanded[0] == moved(0)
        && expanded[1] == moved(1)
        && expanded[2] == moved(2)
        && expanded[3..6] == prototype[3..6]
        && expanded[6] == if matte == 0 { prototype[6] } else { matte }
        && expanded[7] == owner
        && expanded[8..] == prototype[8..]
}

struct FacePlan {
    prototype: Arc<shared_geometry::Prototype>,
    vertices: Vec<Vertex>,
    instances: Vec<FaceInstance>,
    base_count: u32,
}

impl FacePlan {
    fn from_geometry(geometry: &Geometry, max_buffer_size: u64) -> Option<Self> {
        if !geometry.simple_opaque || geometry.shared_prototypes.is_empty() {
            return None;
        }
        let owner = geometry.triangles.first()?.object.as_ref()?;
        let prototype = Arc::clone(geometry.shared_prototypes.get(owner)?);
        let faces = prototype.triangles.len();
        let vertices_per_instance = faces.checked_mul(3)?;
        if faces == 0
            || geometry.triangles.len() % faces != 0
            || geometry.faces.len() != geometry.triangles.len().checked_mul(3)?
        {
            return None;
        }
        let count = geometry.triangles.len() / faces;
        if count < 2 {
            return None;
        }
        let capacity = count.checked_mul(2)?;
        u32::try_from(capacity).ok()?;
        // These streams each need one device buffer. An ineligible plan
        // leaves the expanded faces to the existing triangle-page uploader.
        if vertices_per_instance as u64 > max_buffer_size / size_of::<Vertex>() as u64
            || capacity as u64 > max_buffer_size / size_of::<FaceInstance>() as u64
        {
            return None;
        }
        let mut vertices = geometry.faces[..vertices_per_instance].to_vec();
        for (vertex, point) in vertices.iter_mut().zip(
            prototype
                .triangles
                .iter()
                .flat_map(|triangle| triangle.points),
        ) {
            vertex.point = point;
            vertex.object = 0.0;
        }

        let first_matte = vertices[0].color_and_shade[3];
        let uniform_matte = vertices
            .iter()
            .all(|vertex| vertex.color_and_shade[3].to_bits() == first_matte.to_bits());
        // Geometry assigns dense positive indices and preserves them when it
        // reuses old face slots. Track those indices rather than hashing IDs again.
        let mut owners = vec![0_u64; geometry.ids.len() / 64 + 1];
        let mut instances = Vec::new();
        instances.try_reserve_exact(capacity).ok()?;
        for (triangles, actual_vertices) in geometry
            .triangles
            .chunks_exact(faces)
            .zip(geometry.faces.chunks_exact(vertices_per_instance))
        {
            let name = triangles.first()?.object.as_ref()?;
            if !Arc::ptr_eq(&prototype, geometry.shared_prototypes.get(name)?) {
                return None;
            }
            let pose = geometry.instance_placements.get(name)?.to_cols_array();
            let translation = shared_geometry::translation(&pose)?;
            // The first face's baked owner is Geometry.ids[name]. Each other
            // corner below must have identical owner words, proving the whole block.
            let owner = actual_vertices[0].object;
            let index = owner as usize;
            if index == 0 || index > geometry.ids.len() || owner != index as f32 {
                return None;
            }
            let word = &mut owners[index / 64];
            let bit = 1_u64 << (index % 64);
            if *word & bit != 0 {
                return None;
            }
            *word |= bit;
            // The existing matte is calculated from translated f32 coordinates.
            // A uniform prototype (for example a planar tile) can retain each
            // placement's exact matte in its instance row. For other prototypes
            // require an exact match to the canonical per-vertex attributes.
            let matte = if uniform_matte {
                actual_vertices[0].color_and_shade[3]
            } else {
                0.0
            };
            let matte_bits = if matte == 0.0 { 0 } else { matte.to_bits() };
            let owner_bits = owner.to_bits();
            if vertices.iter().zip(actual_vertices).any(|(local, actual)| {
                !matches_vertex(local, actual, translation, owner_bits, matte_bits)
            }) {
                return None;
            }
            instances.push(FaceInstance {
                translation,
                owner,
                copy_step: 0,
                matte,
            });
        }
        // A direct opaque draw used to emit the entire base stream, then its
        // copy stream. Keeping separate logical copy indices avoids confusing
        // the hardware placement index with the tool's copy flag.
        for index in 0..count {
            let mut copy = instances[index];
            copy.copy_step = 1;
            instances.push(copy);
        }
        Some(Self {
            prototype,
            vertices,
            instances,
            base_count: count as u32,
        })
    }
}

struct LocalFaces {
    source: Weak<shared_geometry::Prototype>,
    vertices: Vec<Vertex>,
    buffer: DrawBuffer,
}

pub(super) struct SharedFaceDraw {
    local: Arc<LocalFaces>,
    instances: DrawBuffer,
    base_count: u32,
}

impl SharedFaceDraw {
    pub(super) fn draw(&self, render: &mut wgpu::RenderPass<'_>, copies: u32) {
        render.set_vertex_buffer(0, self.local.buffer.buffer.slice(..));
        render.set_vertex_buffer(1, self.instances.buffer.slice(..));
        let end = if copies == 2 {
            self.instances.len
        } else {
            self.base_count
        };
        render.draw(0..self.local.buffer.len, 0..end);
    }
}

#[derive(Default)]
pub(super) struct DeviceFaces {
    prototypes: Vec<Weak<LocalFaces>>,
    batches: Vec<(Weak<Geometry>, Option<Weak<SharedFaceDraw>>)>,
}

impl DeviceFaces {
    pub(super) fn prune(&mut self) {
        self.prototypes
            .retain(|resource| resource.strong_count() != 0);
        self.batches.retain(|(base, draw)| {
            base.strong_count() != 0 && draw.as_ref().is_none_or(|draw| draw.strong_count() != 0)
        });
    }

    pub(super) fn acquire(
        &mut self,
        device: &wgpu::Device,
        geometry: &Arc<Geometry>,
    ) -> Option<Arc<SharedFaceDraw>> {
        if geometry.shared_prototypes.is_empty() {
            return None;
        }
        self.batches.retain(|(base, _)| base.strong_count() != 0);
        let target = Arc::downgrade(geometry);
        if let Some((_, cached)) = self.batches.iter().find(|(base, _)| base.ptr_eq(&target)) {
            if let Some(found) = cached.as_ref()?.upgrade() {
                return Some(found);
            }
        }
        self.batches.retain(|(base, _)| !base.ptr_eq(&target));
        let current = FacePlan::from_geometry(geometry, device.limits().max_buffer_size)
            .and_then(|plan| self.upload(device, plan));
        self.batches
            .push((target, current.as_ref().map(Arc::downgrade)));
        current
    }

    fn upload(&mut self, device: &wgpu::Device, plan: FacePlan) -> Option<Arc<SharedFaceDraw>> {
        self.prototypes
            .retain(|resource| resource.strong_count() != 0);
        let source = Arc::downgrade(&plan.prototype);
        let local = self
            .prototypes
            .iter()
            .filter_map(Weak::upgrade)
            .find(|resource| {
                resource.source.ptr_eq(&source)
                    && bytemuck::cast_slice::<Vertex, u8>(&resource.vertices)
                        == bytemuck::cast_slice::<Vertex, u8>(&plan.vertices)
            });
        let local = if let Some(local) = local {
            local
        } else {
            let buffer = DrawBuffer::new(device, &plan.vertices)?;
            let local = Arc::new(LocalFaces {
                source,
                vertices: plan.vertices,
                buffer,
            });
            self.prototypes.push(Arc::downgrade(&local));
            local
        };
        Some(Arc::new(SharedFaceDraw {
            local,
            instances: DrawBuffer::new(device, &plan.instances)?,
            base_count: plan.base_count,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::de::IntoDeserializer;
    use serde_json::{Value, json};

    fn scene() -> Value {
        json!({
            "triangles": [], "edges": [],
            "geometry_prototypes":[{"triangles":[{"points":[[0,0,0],[1,0,0],[0,1,1]],
                                                   "color":[160,110,80,255]}],"edges":[]}],
            "prototype_placements":[
                {"object":"z","prototype":0,"triangles_at":0,"edges_at":0},
                {"object":"a","prototype":0,"triangles_at":0,"edges_at":0}
            ],
            "groups":["z","a"],"instance_groups":["z","a"],
            "instance_placements":{
                "z":[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1],
                "a":[1,0,0,0,0,1,0,0,0,0,1,0,2,0,0,1]
            }
        })
    }

    fn geometry(wire: Value) -> Geometry {
        Geometry::new(
            shared_geometry::deserialize(wire.into_deserializer())
                .unwrap()
                .unwrap(),
        )
    }

    fn size_fixture(triangles: usize, count: usize) -> Geometry {
        let mut wire = scene();
        let triangle = wire["geometry_prototypes"][0]["triangles"][0].clone();
        wire["geometry_prototypes"][0]["triangles"] = json!(vec![triangle; triangles]);
        let mut groups = Vec::with_capacity(count);
        let mut placements = Vec::with_capacity(count);
        let mut poses = serde_json::Map::new();
        for index in 0..count {
            let name = format!("tile-{index}");
            groups.push(name.clone());
            placements.push(json!({
                "object": name, "prototype": 0, "triangles_at": 0, "edges_at": 0
            }));
            poses.insert(
                name,
                json!([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]),
            );
        }
        wire["groups"] = json!(groups);
        wire["instance_groups"] = json!(groups);
        wire["prototype_placements"] = json!(placements);
        wire["instance_placements"] = Value::Object(poses);
        geometry(wire)
    }

    #[test]
    fn shared_plan_keeps_world_order_base_owner_and_logical_copy_step() {
        let geometry = geometry(scene());
        let plan = FacePlan::from_geometry(&geometry, u64::MAX).unwrap();
        assert_eq!(plan.vertices.len(), 3);
        assert_eq!(plan.base_count, 2);
        assert_eq!(plan.instances.len(), 4);
        assert_eq!(plan.instances[0].owner, geometry.ids["z"]);
        assert_eq!(plan.instances[1].owner, geometry.ids["a"]);
        assert_eq!(plan.instances[1].translation, [2.0, 0.0, 0.0]);
        assert_eq!(plan.instances[2].owner, geometry.ids["z"]);
        assert_eq!(plan.instances[3].owner, geometry.ids["a"]);
        assert_eq!(
            plan.instances
                .iter()
                .map(|p| p.copy_step)
                .collect::<Vec<_>>(),
            [0, 0, 1, 1]
        );
    }

    #[test]
    fn shared_plan_checks_each_buffer_limit_including_copy_rows() {
        let prototype_limited = size_fixture(1, 2);
        let vertex_bytes = (3 * size_of::<Vertex>()) as u64;
        assert!(FacePlan::from_geometry(&prototype_limited, vertex_bytes - 1).is_none());
        assert!(FacePlan::from_geometry(&prototype_limited, vertex_bytes).is_some());

        let instance_limited = size_fixture(1, 4);
        let instance_bytes = (8 * size_of::<FaceInstance>()) as u64;
        assert!(FacePlan::from_geometry(&instance_limited, instance_bytes - 1).is_none());
        assert!(FacePlan::from_geometry(&instance_limited, instance_bytes).is_some());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "requires an exclusive WGPU adapter"]
    fn oversized_shared_faces_use_the_device_triangle_pages() {
        use super::super::{SurfaceAlpha, TEST_USED_FACE_PAGES, material::SurfaceDraws};

        const LIMIT: u64 = 65_536;
        let adapter =
            pollster::block_on(wgpu::Instance::default().request_adapter(&Default::default()))
                .unwrap();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits {
                max_buffer_size: LIMIT,
                ..Default::default()
            },
            ..Default::default()
        }))
        .unwrap();
        assert_eq!(device.limits().max_buffer_size, LIMIT);

        let triangle_limit = LIMIT as usize / (3 * size_of::<Vertex>());
        let instance_limit = LIMIT as usize / (2 * size_of::<FaceInstance>());
        for (triangles, count) in [(triangle_limit + 1, 2), (1, instance_limit + 1)] {
            let geometry = Arc::new(size_fixture(triangles, count));
            assert!(FacePlan::from_geometry(&geometry, u64::MAX).is_some());
            device.push_error_scope(wgpu::ErrorFilter::Validation);
            let mut cache = DeviceFaces::default();
            let shared = cache.acquire(&device, &geometry);
            assert!(shared.is_none() && cache.prototypes.is_empty());

            TEST_USED_FACE_PAGES.set(0);
            let mut surfaces = SurfaceDraws::new(&device);
            surfaces.upload(
                &device,
                &queue,
                &geometry,
                None,
                SurfaceAlpha::Material,
                shared,
            );
            assert!(!surfaces.has_shared_faces());
            assert!(TEST_USED_FACE_PAGES.get() > 1);
            assert!(pollster::block_on(device.pop_error_scope()).is_none());
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "requires an exclusive WGPU adapter"]
    fn shared_face_draw_matches_flat_selection_and_copy_and_reuses_pane_buffers() {
        use super::super::{
            Camera, CaptureSource, CaptureTarget, DisplayOptions, HomeCamera, Mat4, Pos2, Rect,
            TransformPreview, Uniform, Vec2, Vec3, ViewportGpus,
        };
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let mut wire = scene();
        // Coincident, differently selected owners exercise the old equal-depth ordering.
        wire["instance_placements"]["a"][12] = json!(0);
        let model = || {
            shared_geometry::deserialize(wire.clone().into_deserializer())
                .unwrap()
                .unwrap()
        };
        let geometry = Arc::new(Geometry::new(model()));
        let display = DisplayOptions {
            axes: false,
            grid: false,
            ..Default::default()
        };
        let pose = HomeCamera {
            target: [0.75, 0.3, 0.4],
            distance: 5.,
            yaw: -std::f32::consts::FRAC_PI_2,
            pitch: 0.3,
            fov_deg: 37.,
            perspective: false,
            roll_deg: 0.,
            frame_aspect: None,
            lens: Default::default(),
        };
        let source = CaptureSource::saved(model(), pose, display);
        let mut legacy = CaptureTarget::new(device.clone(), queue.clone());
        let mut shared = CaptureTarget::new(device.clone(), queue.clone());
        shared.shared_faces = Some(DeviceFaces::default());
        let capture = |target: &mut CaptureTarget, owner, preview| {
            target.selected_owner = owner;
            target.preview = preview;
            let (tx, rx) = std::sync::mpsc::channel();
            target.render(&source, [256, 192], [256, 192], true, move |result| {
                tx.send(result).unwrap();
            });
            rx.recv_timeout(std::time::Duration::from_secs(10))
                .unwrap()
                .unwrap()
                .rgba
        };
        let owner = geometry.ids["a"];
        let plain = capture(&mut legacy, 0.0, None);
        let selected = capture(&mut legacy, owner, None);
        assert_ne!(plain, selected, "the visible owner must be selected");
        assert_eq!(selected, capture(&mut shared, owner, None));
        let copy = TransformPreview {
            ids: vec!["a".to_owned()].into(),
            matrix: Mat4::from_translation(Vec3::new(1.5, 0.2, 0.)),
            copy: true,
        };
        let legacy_copy = capture(&mut legacy, owner, Some(copy.clone()));
        assert_ne!(legacy_copy, selected, "the copy must add visible pixels");
        assert_eq!(legacy_copy, capture(&mut shared, owner, Some(copy)));
        let mirror = TransformPreview {
            ids: vec!["z".to_owned(), "a".to_owned()].into(),
            matrix: Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0)),
            copy: false,
        };
        let legacy_mirror = capture(&mut legacy, owner, Some(mirror.clone()));
        assert_ne!(legacy_mirror, selected, "the mirror must change the image");
        assert_eq!(legacy_mirror, capture(&mut shared, owner, Some(mirror)));
        assert!(shared.shared_faces_used());
        assert!(!legacy.shared_faces_used());

        let mut views = ViewportGpus {
            format: wgpu::TextureFormat::Rgba8Unorm,
            allow_equal_strokes: false,
            panes: std::array::from_fn(|_| None),
            shared_faces: DeviceFaces::default(),
        };
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(256., 192.));
        let mut camera = Camera::default();
        camera.apply_home(&pose);
        let uniform = Uniform::view(camera.frame(rect, geometry.bounds), display, owner, true)
            .with_edge_view(256., 192., 1.);
        for slot in [0, 2] {
            let (gpu, cache) = views.pane(slot, &device);
            gpu.prepare_model(
                &device,
                &queue,
                &geometry,
                &uniform,
                display,
                None,
                Some(cache),
                None,
            );
            assert!(gpu.shared_face_pipeline.is_some());
            assert!(gpu.face_pipeline.is_none());
        }
        let batch = |slot: usize| {
            views.panes[slot]
                .as_ref()
                .unwrap()
                .surfaces
                .shared_draw_for_test()
                .unwrap()
        };
        assert!(Arc::ptr_eq(batch(0), batch(2)));
        let batch = Arc::downgrade(batch(0));
        let resource = Arc::downgrade(&batch.upgrade().unwrap().local);
        views.retain_panes([false, false, true, false]);
        assert!(batch.upgrade().is_some());
        views.retain_panes([false; 4]);
        assert!(batch.upgrade().is_none());
        assert!(resource.upgrade().is_none());
        assert!(views.shared_faces.batches.is_empty());
        assert!(views.shared_faces.prototypes.is_empty());
    }

    #[test]
    fn word_validation_rejects_changes_in_every_uploaded_vertex_field() {
        let mut geometry = geometry(scene());
        // Alter the last corner, independently of the owner's reference matte.
        let corner = geometry.faces.len() - 1;
        let original = geometry.faces[corner];
        for word in 0..13 {
            let bytes: &mut [u32; 13] = bytemuck::cast_mut(&mut geometry.faces[corner]);
            bytes[word] ^= 1;
            assert!(
                FacePlan::from_geometry(&geometry, u64::MAX).is_none(),
                "word {word}"
            );
            geometry.faces[corner] = original;
        }
        assert!(FacePlan::from_geometry(&geometry, u64::MAX).is_some());
    }

    #[test]
    fn shared_plan_rejects_mixed_faces_and_non_translation_base_poses() {
        let mut mixed = scene();
        mixed["triangles"] = json!([{"points":[[0,0,0],[1,0,0],[0,1,0]],"color":[0,50,100,255]}]);
        assert!(FacePlan::from_geometry(&geometry(mixed), u64::MAX).is_none());

        let mut changed = geometry(scene());
        changed
            .instance_placements
            .insert("a".into(), super::super::Mat4::from_rotation_z(0.1));
        assert!(FacePlan::from_geometry(&changed, u64::MAX).is_none());
    }
}
