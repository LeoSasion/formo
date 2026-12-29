use super::*;

// Each record below object_count describes an object. Remaining records hold
// sorted world-space coordinates of selected loose vertices. Adjacent loose
// faces share these coordinates, while independent placements keep their IDs.
#[derive(Default)]
pub(super) struct PreviewMembers {
    ids: Option<Arc<[String]>>,
    part: Option<Arc<PartSelection>>,
    pub(super) edge_start: u32,
    copy: bool,
    // The high bit marks instances whose mirrored placement reverses winding
    // on the server. A single selected group needs no GPU membership upload.
    pub(super) single_group: u32,
    pub(super) object_count: u32,
    pub(super) point_count: u32,
    records: Vec<[u32; 4]>,
}

fn point_key(point: [f32; 3]) -> [u32; 3] {
    point.map(|v| if v == 0.0 { 0 } else { v.to_bits() })
}

fn segment_key(points: [[f32; 3]; 2]) -> [[u32; 3]; 2] {
    let mut pair = points.map(point_key);
    pair.sort_unstable();
    pair
}

impl PreviewMembers {
    pub(super) fn prepare(&mut self, geometry: &Geometry, ids: &Arc<[String]>, copy: bool) -> bool {
        if self.ids.as_deref() == Some(ids.as_ref()) && self.copy == copy {
            return false;
        }
        self.ids = Some(Arc::clone(ids));
        self.part = None;
        self.copy = copy;
        self.records.clear();
        self.single_group = if ids.len() == 1 && geometry.groups.contains(&ids[0]) {
            (geometry.ids.get(&ids[0]).copied().unwrap_or(0.0) as u32)
                | (u32::from(geometry.instance_groups.contains(&ids[0])) << 31)
        } else {
            0
        };
        self.object_count = 0;
        self.point_count = 0;
        if self.single_group > 0 {
            return false;
        }
        let selected: HashSet<&str> = ids.iter().map(String::as_str).collect();
        self.object_count = geometry.ids.len() as u32 + 1;
        self.records.resize(self.object_count as usize, [0; 4]);
        for (name, &index) in &geometry.ids {
            self.records[index as usize][0] = if selected.contains(name.as_str()) {
                if geometry.instance_groups.contains(name) {
                    3
                } else {
                    1
                }
            } else if geometry.groups.contains(name) {
                2
            } else {
                0
            };
        }
        if selected.iter().any(|id| !geometry.groups.contains(*id)) {
            let mut points = Vec::new();
            let mut strokes = Vec::new();
            if copy {
                // Translate shared vertices on an ordinary move. A copy stamps
                // only selected edges and boundaries of selected faces.
                let mut boundaries = HashSet::new();
                for loops in selected
                    .iter()
                    .filter_map(|id| geometry.face_outlines.get(*id))
                {
                    for ring in loops {
                        for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                            boundaries.insert(segment_key([a.to_array(), b.to_array()]));
                        }
                    }
                }
                strokes.resize(geometry.edges.len().div_ceil(128), [0u32; 4]);
                let selected_id = |id: &str| selected.contains(id);
                for (index, edge) in geometry
                    .line_segments
                    .iter()
                    .filter(|e| e.ink.is_none())
                    .enumerate()
                {
                    let loose = !edge.outside
                        && edge
                            .object
                            .as_ref()
                            .is_none_or(|id| !geometry.groups.contains(id));
                    let copied = edge.object.as_deref().is_some_and(selected_id)
                        || (loose
                            && (edge.id.as_deref().is_some_and(selected_id)
                                || edge
                                    .copy_faces
                                    .as_deref()
                                    .is_some_and(|ids| ids.iter().any(|id| selected_id(id)))
                                || ((edge.object.is_some() || edge.id.is_some())
                                    && boundaries.contains(&segment_key(edge.points)))));
                    if copied {
                        strokes[index / 128][index / 32 % 4] |= 1 << (index % 32);
                        if loose {
                            points.extend(edge.points.map(point_key));
                        }
                    }
                }
            } else {
                for face in &geometry.triangles {
                    if face
                        .object
                        .as_deref()
                        .is_some_and(|id| selected.contains(id) && !geometry.groups.contains(id))
                    {
                        points.extend(face.points.map(point_key));
                    }
                }
                for edge in &geometry.line_segments {
                    if edge.id.as_deref().is_some_and(|id| selected.contains(id)) {
                        points.extend(edge.points.map(point_key));
                    }
                }
            }
            points.sort_unstable();
            points.dedup();
            self.point_count = points.len() as u32;
            self.records
                .extend(points.into_iter().map(|[x, y, z]| [x, y, z, 0]));
            self.records.extend(strokes);
        }
        true
    }

    // Flags match preview_owner in WGSL: loose=0, selected=1, independent
    // group=2, selected instance=3.
    pub(super) fn owner(&self, id: f32) -> u32 {
        if id <= 0.0 {
            return 2;
        }
        if self.single_group != 0 {
            return if id as u32 == self.single_group & 0x7fff_ffff {
                1 + 2 * (self.single_group >> 31)
            } else {
                2
            };
        }
        self.records[id as usize][0]
    }

    pub(super) fn moves(&self, owner: u32, point: [f32; 3]) -> bool {
        let [x, y, z] = point_key(point);
        owner & 1 == 1
            || (owner == 0
                && self.records
                    [self.object_count as usize..(self.object_count + self.point_count) as usize]
                    .binary_search(&[x, y, z, 0])
                    .is_ok())
    }

    /// One bit per original face, followed by one bit per rendered stroke.
    /// Faces can be sorted into material batches, strokes keep instance order.
    /// Both paths use the same depth tests as the ordinary scene.
    pub(super) fn select_parts(&mut self, geometry: &Geometry, part: &Arc<PartSelection>) -> bool {
        if self.part.as_ref().is_some_and(|old| Arc::ptr_eq(old, part)) {
            return false;
        }
        self.ids = None;
        self.part = Some(Arc::clone(part));
        self.records.clear();
        // Different meshes reuse the same face ordinals. Each selected
        // owner has its own range, followed by the shared stroke mask.
        let multi = !part.others.is_empty();
        if multi {
            self.records.resize(geometry.ids.len() + 1, [0; 4])
        }
        for p in part.parts() {
            let first = self.records.len();
            let rows = p.faces.last().map_or(1, |i| i / 128 + 1);
            if multi {
                let Some(&slot) = geometry.ids.get(&p.id) else {
                    continue;
                };
                self.records[slot as usize] = [first as u32, rows as u32, u32::from(p.closed()), 0];
            }
            self.records.resize(first + rows, [0; 4]);
            for &i in &p.faces {
                self.records[first + i / 128][i / 32 % 4] |= 1 << (i % 32);
            }
        }
        let start = self.records.len();
        self.edge_start = start as u32;
        self.records
            .resize(start + geometry.edges.len().div_ceil(128), [0; 4]);
        #[cfg(not(target_arch = "wasm32"))]
        if part.parts().any(|p| !p.edges.is_empty()) {
            let selected: std::collections::HashMap<_, _> =
                part.parts().map(|p| (&p.id, &p.edges)).collect();
            for (i, e) in geometry
                .line_segments
                .iter()
                .filter(|e| e.ink.is_none())
                .enumerate()
            {
                if let Some(edges) = e.object.as_ref().and_then(|id| selected.get(id))
                    && e.source_edge
                        .is_some_and(|n| edges.binary_search(&usize::from(n)).is_ok())
                {
                    self.records[start + i / 128][i / 32 % 4] |= 1 << (i % 32);
                }
            }
        }
        true
    }

    pub(super) fn invalidate(&mut self) {
        self.part = None;
        self.ids = None;
        self.records = Vec::new();
    }

    pub(super) fn bytes(&self) -> &[u8] {
        bytemuck::cast_slice(&self.records)
    }
}

pub(super) fn bind_camera(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniform: &wgpu::Buffer,
    members: &gpu_records::Records,
    placements: &gpu_records::Records,
    lines: &gpu_records::Records,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("FORMO camera and preview membership"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: members.binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: placements.binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: lines.binding(),
            },
        ],
    })
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires an exclusive WGPU adapter"]
    fn face_pages_preserve_capture_bytes() {
        use crate::viewport::{
            TEST_FACE_DRAW_COUNTS, TEST_FACE_PAGE_BYTES, TEST_USED_FACE_PAGES, Vertex,
        };
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        println!("FORMO_FACE_PAGE_ADAPTER {:?}", adapter.get_info());
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let pose = HomeCamera {
            target: [0.; 3],
            distance: 6.,
            yaw: -std::f32::consts::FRAC_PI_2,
            pitch: 0.5,
            fov_deg: 37.,
            perspective: false,
            roll_deg: 0.,
            frame_aspect: None,
            lens: Default::default(),
        };
        let style: AppearanceRender = serde_json::from_str(
            r#"{
            "face_mode":"textures","edges":true,"profiles":false,"edge_color":[0,0,0],
            "front_color":[1,1,1],"back_color":[1,1,1],"background":[1,1,1],
            "ground_grid":false,"axes":false,"sky":false,"sky_color":[1,1,1],
            "ground":false,"ground_color":[1,1,1],"xray":false,"xray_opacity":60,
            "material_transparency":true,"fog_enabled":false,"fog_start":0,"fog_end":1,
            "fog_color":[1,1,1],"shadow_vector":[0.6,0.5,0.7],"shadow_darkness":0.35
            }"#,
        )
        .unwrap();
        let mut saved = Vec::new();
        for (case, xray, shadow, copy) in [
            ("opaque_and_translucent", false, false, false),
            ("xray", true, false, false),
            ("shadow", false, true, false),
            ("copy_preview_and_shadow", false, true, true),
            ("xray_copy_preview", true, false, true),
        ] {
            let mut scene = model();
            scene.appearance = Some(AppearanceRender {
                xray,
                shadow_vector: style.shadow_vector.filter(|_| shadow),
                ..style
            });
            let source = CaptureSource::saved(scene, pose, Default::default());
            let frame = |limit| {
                TEST_FACE_PAGE_BYTES.set(limit);
                TEST_USED_FACE_PAGES.set(0);
                TEST_FACE_DRAW_COUNTS.set((0, 0));
                let mut target = CaptureTarget::new(device.clone(), queue.clone());
                if copy {
                    target.preview = Some(TransformPreview {
                        ids: vec!["panel".to_owned(), "glass".to_owned()].into(),
                        matrix: Mat4::from_translation(Vec3::new(-0.6, 0.2, 0.20)),
                        copy: true,
                    });
                }
                let (tx, rx) = std::sync::mpsc::channel();
                let size = [256, 192];
                target.render(&source, size, size, true, move |f| tx.send(f).unwrap());
                let image = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap().unwrap();
                (
                    image.rgba,
                    TEST_USED_FACE_PAGES.get(),
                    TEST_FACE_DRAW_COUNTS.get(),
                )
            };
            let (reference, normal_pages, (normal_ranges, normal_bindings)) = frame(u64::MAX);
            let (paged, forced_pages, (forced_ranges, forced_bindings)) =
                frame((3 * std::mem::size_of::<Vertex>()) as u64);
            TEST_FACE_PAGE_BYTES.set(u64::MAX);
            assert_eq!(normal_pages, 1);
            assert!(forced_pages >= 2, "{case}: paging was not used");
            assert!(reference.chunks_exact(4).filter(|p| p[3] != 0).count() > 100);
            let difference = reference.chunks_exact(4).zip(paged.chunks_exact(4))
                .filter(|(normal, paged)| normal != paged).count();
            println!("FORMO_FACE_PAGE_PIXELS case={case} paged={forced_pages} changed={difference}");
            assert_eq!(difference, 0, "{case}");
            if xray && copy {
                assert!(normal_ranges > 1, "the copy must draw multiple sorted ranges");
                assert_eq!(normal_bindings, 1, "same-page ranges must reuse the binding");
                assert_eq!(forced_ranges, normal_ranges);
                assert!(forced_bindings > 1, "the paged copy must switch pages");
                println!(
                    "FORMO_FACE_PAGE_BINDINGS ranges={normal_ranges} single={normal_bindings} paged={forced_bindings}"
                );
            }
            saved.push(reference);
        }
        assert_ne!(saved[0], saved[1], "X-ray must change the capture");
        assert_ne!(saved[0], saved[2], "shadows must change the capture");
        assert_ne!(saved[2], saved[3], "copy preview must change the capture");
    }

    fn model() -> RenderScene {
        let mut scene = RenderScene::default();
        for (id, x, color) in [
            ("panel", -0.9, [242, 160, 48, 255]),
            ("glass", 0.4, [32, 140, 230, 140]),
        ] {
            let corners = [
                [x, 0., -0.5],
                [x + 0.7, 0., -0.5],
                [x + 0.7, 0., 0.6],
                [x, 0., 0.6],
            ];
            for tri in [[0, 1, 2], [0, 2, 3]] {
                scene.triangles.push(Triangle {
                    points: tri.map(|i| corners[i]),
                    object: Some(id.into()),
                    color,
                    ..Default::default()
                });
            }
            for i in 0..4 {
                scene.edges.push(Edge {
                    points: [corners[i], corners[(i + 1) % 4]],
                    object: Some(id.into()),
                    id: Some(format!("{id}-{i}")),
                    ..Default::default()
                });
            }
            scene.groups.push(id.into());
        }
        use base64::Engine;
        let mut bytes = Vec::new();
        let mut enc = png::Encoder::new(&mut bytes, 2, 2);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut png = enc.write_header().unwrap();
        png.write_image_data(&[
            180, 45, 10, 255, 30, 200, 90, 255, 204, 120, 15, 255, 130, 55, 200, 255,
        ])
        .unwrap();
        drop(png);
        let asset: SurfaceAsset = serde_json::from_value(serde_json::json!({
            "png":base64::engine::general_purpose::STANDARD.encode(bytes),"alpha":false
        }))
        .unwrap();
        scene.textures.insert("paint".into(), asset);
        for face in scene
            .triangles
            .iter_mut()
            .filter(|t| t.object.as_deref() == Some("panel"))
        {
            face.texture = Some("paint".into());
            face.uv = face.points.map(|[x, _, z]| [x + 0.9, z + 0.5]);
        }
        scene
    }

    fn confirmed(
        mut scene: RenderScene,
        ids: &[String],
        moved: &[Vec3],
        matrix: Mat4,
        copy: bool,
    ) -> RenderScene {
        let wanted = |id: &Option<String>| id.as_ref().is_some_and(|id| ids.contains(id));
        let vertex = |p: [f32; 3], selected| {
            let p = Vec3::from_array(p);
            if selected || moved.contains(&p) {
                matrix.transform_point3(p).to_array()
            } else {
                p.to_array()
            }
        };
        let mut faces = Vec::new();
        for t in &mut scene.triangles {
            let mut next = t.clone();
            next.points = t.points.map(|p| vertex(p, wanted(&t.object)));
            if matrix.determinant() < 0.
                && wanted(&t.object)
                && t.object
                    .as_ref()
                    .is_some_and(|id| scene.instance_groups.contains(id))
            {
                next.points.swap(1, 2);
                next.uv.swap(1, 2);
            }
            if !copy {
                *t = next;
            } else if wanted(&t.object) {
                faces.push(next);
            }
        }
        scene.triangles.extend(faces);
        let mut edges = Vec::new();
        for e in &mut scene.edges {
            let mut next = e.clone();
            next.points = e.points.map(|p| vertex(p, wanted(&e.object)));
            if !copy {
                *e = next;
            } else if wanted(&e.object) || wanted(&e.id) {
                edges.push(next);
            }
        }
        scene.edges.extend(edges);
        scene
    }

    #[test]
    #[ignore = "requires an exclusive WGPU adapter"]
    fn confirmed_component_matrices_match_rebuilt_geometry_and_local_preview() {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        println!("FORMO_COMPONENT_PREVIEW_ADAPTER {:?}", adapter.get_info());
        check_confirmed_component_matrices(&adapter, wgpu::Limits::default());
        check_confirmed_component_matrices(&adapter, wgpu::Limits::downlevel_webgl2_defaults());
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires the Windows DX12 software adapter"]
    fn software_dx12_keeps_capture_camera_and_preview_separate() {
        let adapter = wgpu::Instance::default()
            .enumerate_adapters(wgpu::Backends::DX12)
            .into_iter()
            .find(|adapter| adapter.get_info().device_type == wgpu::DeviceType::Cpu)
            .expect("requires the Windows DX12 software adapter");
        check_confirmed_component_matrices(&adapter, wgpu::Limits::default());
    }

    #[test]
    #[ignore = "requires an exclusive WGPU adapter"]
    fn replacing_geometry_releases_capture_while_readback_finishes() {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let mut viewport = Viewport::empty(1);
        viewport.capture = Some(CaptureTarget::new(device, queue));
        viewport.set_scene(model());
        let old_geometry = Arc::downgrade(&viewport.geometry);
        let source = viewport.capture_source();
        let (send, receive) = std::sync::mpsc::channel();
        let size = [128, 96];
        viewport
            .capture_target()
            .render(&source, size, size, true, move |frame| {
                send.send(frame).unwrap();
            });
        drop(source);
        assert!(old_geometry.upgrade().is_some());
        viewport.set_scene(RenderScene::default());
        assert!(old_geometry.upgrade().is_none());
        let frame = receive
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap()
            .unwrap();
        assert_eq!(frame.size, size);
        assert_eq!(frame.rgba.len(), (size[0] * size[1] * 4) as usize);
    }

    fn check_confirmed_component_matrices(adapter: &wgpu::Adapter, required_limits: wgpu::Limits) {
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits,
            ..Default::default()
        }))
        .unwrap();
        let mut view = CaptureTarget::new(device.clone(), queue.clone());
        let mut reference = CaptureTarget::new(device, queue);
        let pose = HomeCamera {
            target: [0.; 3],
            distance: 6.,
            yaw: -std::f32::consts::FRAC_PI_2,
            pitch: 0.23,
            fov_deg: 37.,
            perspective: false,
            roll_deg: 0.,
            frame_aspect: None,
            lens: Default::default(),
        };
        let style: AppearanceRender = serde_json::from_str(
            r#"{
            "face_mode":"textures","edges":true,"profiles":true,"edge_color":[0,0,0],
            "front_color":[1,1,1],"back_color":[1,1,1],"background":[1,1,1],
            "ground_grid":false,"axes":false,"sky":false,"sky_color":[1,1,1],
            "ground":false,"ground_color":[1,1,1],"xray":false,"xray_opacity":60,
            "endpoints":true,"endpoint_type":"square","endpoint_size":4,
            "material_transparency":true,"fog_enabled":false,"fog_start":0,"fog_end":1,
            "fog_color":[1,1,1], "shadow_vector":[0.6,0.5,0.7],"shadow_darkness":0.35
        }"#,
        )
        .unwrap();
        let make = |a: Mat4, b: Mat4, epoch: Arc<()>| {
            let mut scene = model();
            scene.instance_groups = vec!["panel".into(), "glass".into()];
            scene.appearance = Some(style);
            for (id, matrix) in [("panel", a), ("glass", b)] {
                scene = confirmed(scene, &[id.to_owned()], &[], matrix, false);
            }
            let mut source = CaptureSource::saved(scene, pose, DisplayOptions::default());
            let geometry = source.test_geometry();
            geometry.draw_epoch = epoch;
            geometry.instance_placements =
                HashMap::from([("panel".into(), a), ("glass".into(), b)]);
            source
        };
        let render = |target: &mut CaptureTarget,
                      source: &CaptureSource,
                      local: Option<TransformPreview>| {
            target.preview = local;
            let (tx, rx) = std::sync::mpsc::channel();
            target.render(source, [256, 192], [256, 192], true, move |f| {
                tx.send(f).unwrap()
            });
            rx.recv_timeout(std::time::Duration::from_secs(10))
                .unwrap()
                .unwrap()
                .rgba
        };
        let baseline = Arc::new(());
        let a = Mat4::from_translation(Vec3::new(0.36, 0.15, 0.18)) * Mat4::from_rotation_z(0.46);
        let b = Mat4::from_scale(Vec3::new(-0.8, 1.2, 0.85));
        let lift = Mat4::from_translation(Vec3::new(0.12, -0.25, 0.3));
        let initial = make(Mat4::IDENTITY, Mat4::IDENTITY, Arc::clone(&baseline));
        let first = render(&mut view, &initial, None);
        for (world_a, world_b, local) in [
            (a, Mat4::IDENTITY, false),
            (a, b, false),
            (a, b, true),
            (a, Mat4::IDENTITY, false),
            (Mat4::IDENTITY, Mat4::IDENTITY, false),
            (a, b, false),
        ] {
            let current = make(world_a, world_b, Arc::clone(&baseline));
            let local = local.then(|| TransformPreview {
                ids: ["panel".to_owned()].into(),
                matrix: lift,
                copy: false,
            });
            let oracle = make(
                if local.is_some() {
                    lift * world_a
                } else {
                    world_a
                },
                world_b,
                Arc::new(()),
            );
            let actual = render(&mut view, &current, local);
            let expected = render(&mut reference, &oracle, None);
            let differs = actual
                .chunks_exact(4)
                .zip(expected.chunks_exact(4))
                .filter(|(x, y)| x.iter().zip(*y).any(|(x, y)| x.abs_diff(*y) > 8))
                .count();
            assert!(
                differs < 110,
                "{differs} pixels differ after committed placement"
            );
            if world_a == Mat4::IDENTITY && world_b == Mat4::IDENTITY {
                assert_eq!(first, actual);
            }
        }
        let reset = make(Mat4::IDENTITY, b, Arc::new(()));
        assert_eq!(
            render(&mut view, &reset, None),
            render(&mut reference, &reset, None),
            "full snapshot resets the pane's draw base"
        );
    }

    #[test]
    fn loose_copy_uses_selected_edges_and_face_boundaries() {
        let mut scene = model();
        scene.groups.retain(|id| id != "panel");
        let ring: Vec<_> = scene.edges[..4].iter().map(|e| e.points[0]).collect();
        scene.face_outlines.push(FaceOutline {
            object: "second-face".into(),
            loops: vec![vec![ring[0], ring[1], [-1.1, 0., -0.9]]],
        });
        scene.edges[2].copy_faces = Some(vec!["nonplanar-second".into()].into());
        let geometry = Geometry::new(scene);
        let mut members = PreviewMembers::default();
        let ids: Arc<[String]> = ["panel-0".into(), "panel-2".into()].into();
        assert!(members.prepare(&geometry, &ids, true));
        let stroke_bits =
            |m: &PreviewMembers| m.records[(m.object_count + m.point_count) as usize][0];
        assert_eq!(
            stroke_bits(&members),
            0b0101,
            "both ends of the bridge are selected"
        );
        assert_eq!(
            members.owner(geometry.ids["panel"]),
            0,
            "no face was selected"
        );
        assert!(members.prepare(&geometry, &ids, false));
        assert!(
            ring.iter().all(|p| members.moves(0, *p)),
            "ordinary moves deform shared geometry"
        );
        let owners: Arc<[String]> = ["second-face".into(), "nonplanar-second".into()].into();
        assert!(members.prepare(&geometry, &owners, true));
        assert_eq!(
            stroke_bits(&members),
            0b0101,
            "secondary adjacent faces own these boundaries"
        );
    }

    #[test]
    #[ignore = "requires an exclusive WGPU adapter"]
    fn rendered_preview_matches_confirmed_faces_edges_copy_and_cancel() {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        println!("FORMO_COPY_PREVIEW_ADAPTER {:?}", adapter.get_info());
        for required_limits in [wgpu::Limits::default(), wgpu::Limits::downlevel_webgl2_defaults()] {
            let (device, queue) =
                pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                    required_limits,
                    ..Default::default()
                }))
                .unwrap();
            check_rendered_preview(device, queue);
        }
    }

    fn check_rendered_preview(device: wgpu::Device, queue: wgpu::Queue) {
        let mut target = CaptureTarget::new(device, queue);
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
        let display = DisplayOptions {
            axes: false,
            grid: false,
            ..Default::default()
        };
        let mut frame = |source: &CaptureSource, preview| {
            target.preview = preview;
            let (tx, rx) = std::sync::mpsc::channel();
            target.render(source, [256, 192], [256, 192], true, move |f| {
                tx.send(f).unwrap()
            });
            rx.recv_timeout(std::time::Duration::from_secs(10))
                .unwrap()
                .unwrap()
                .rgba
        };
        for (ids, matrix, copy, instance) in [
            (
                vec!["panel"],
                Mat4::from_translation(Vec3::new(0.3, -0.2, 0.4)),
                false,
                false,
            ),
            (
                vec!["panel", "glass"],
                Mat4::from_rotation_y(0.45),
                false,
                false,
            ),
            (
                vec!["panel"],
                Mat4::from_scale(Vec3::new(-0.65, 1.0, 1.3)),
                false,
                false,
            ),
            (
                vec!["panel"],
                Mat4::from_scale(Vec3::new(-0.65, 1.0, 1.3)),
                false,
                true,
            ),
            (
                vec!["glass"],
                Mat4::from_translation(Vec3::new(-0.65, -0.2, 0.25)),
                true,
                false,
            ),
            (
                vec!["panel-1"],
                Mat4::from_translation(Vec3::new(0.4, -0.1, 0.25)),
                false,
                false,
            ),
            (
                vec!["panel-0", "panel-2"],
                Mat4::from_translation(Vec3::new(0.05, -0.1, -0.85)),
                true,
                false,
            ),
        ] {
            let ids: Vec<String> = ids.into_iter().map(str::to_string).collect();
            let mut scene = model();
            if instance {
                scene.instance_groups.push("panel".to_owned());
            }
            let moved = if ids[0].starts_with("panel-") {
                scene.groups.retain(|id| id != "panel");
                scene
                    .edges
                    .iter()
                    .filter(|edge| edge.id.as_ref().is_some_and(|id| ids.contains(id)))
                    .flat_map(|edge| edge.points.map(Vec3::from_array))
                    .collect()
            } else {
                vec![]
            };
            let expected =
                CaptureSource::saved(confirmed(scene, &ids, &moved, matrix, copy), pose, display);
            let mut raw = model();
            if instance {
                raw.instance_groups.push("panel".to_owned());
            }
            if !moved.is_empty() {
                raw.groups.retain(|id| id != "panel");
            }
            let source = CaptureSource::saved(raw, pose, display);
            let original = frame(&source, None);
            let preview = frame(
                &source,
                Some(TransformPreview {
                    ids: ids.clone().into(),
                    matrix,
                    copy,
                }),
            );
            assert_ne!(preview, original, "preview must move visible pixels");
            let reverted = frame(&source, None);
            assert_eq!(
                reverted, original,
                "cancelling must restore the original frame"
            );
            let baked = frame(&expected, None);
            let differing = preview
                .chunks_exact(4)
                .zip(baked.chunks_exact(4))
                .filter(|(l, r)| l.iter().zip(r.iter()).any(|(&a, &b)| a.abs_diff(b) > 5))
                .count();
            assert!(
                differing < 80,
                "{ids:?} copy={copy} differing pixels {differing}/49152"
            );
        }
        let style: AppearanceRender = serde_json::from_str(
            r#"{
            "face_mode":"textures","edges":true,"profiles":false,"edge_color":[0,0,0],
            "front_color":[1,1,1],"back_color":[1,1,1],"background":[1,1,1],
            "ground_grid":false,"axes":false,"sky":false,"sky_color":[1,1,1],
            "ground":false,"ground_color":[1,1,1],"xray":false,"xray_opacity":60,
            "material_transparency":true,"fog_enabled":false,"fog_start":0,"fog_end":1,
            "fog_color":[1,1,1],"shadow_vector":[0.6,0.5,0.7],"shadow_darkness":0.35
        }"#,
        )
        .unwrap();
        let posed = HomeCamera { pitch: 0.5, ..pose };
        let moved = Mat4::from_translation(Vec3::new(1.0, 0.0, 0.45));
        let ids = vec!["panel".to_owned()];
        let source = |mut s: RenderScene, appearance| {
            s.appearance = Some(appearance);
            CaptureSource::saved(s, posed, display)
        };
        let baked = frame(
            &source(confirmed(model(), &ids, &[], moved, false), style),
            None,
        );
        let unshadowed = frame(
            &source(
                confirmed(model(), &ids, &[], moved, false),
                AppearanceRender {
                    shadow_vector: None,
                    ..style
                },
            ),
            None,
        );
        let preview = frame(
            &source(model(), style),
            Some(TransformPreview {
                ids: ids.into(),
                matrix: moved,
                copy: false,
            }),
        );
        // Only compare fully shaded ground pixels well inside the cast shadow;
        // the two dynamic light volumes can quantize the 1024px map differently.
        let shadow_only = baked
            .chunks_exact(4)
            .zip(unshadowed.chunks_exact(4))
            .zip(preview.chunks_exact(4))
            .filter(|((shaded, plain), _)| plain[3] == 0 && shaded[3] > 150)
            .collect::<Vec<_>>();
        assert!(shadow_only.len() > 40);
        let matched = shadow_only
            .iter()
            .filter(|(_, actual)| actual[3] > 100)
            .count();
        assert!(
            matched * 100 / shadow_only.len() >= 95,
            "cast shadow misses moved model: {matched}/{}",
            shadow_only.len()
        );
    }
}
