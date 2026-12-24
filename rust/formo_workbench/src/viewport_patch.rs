use super::{
    Arc, Bounds, FaceOutline, Geometry, RenderScene, Viewport, ground_grid, matte_color,
    triangle_matte, world_axes,
};
use crate::api::{GroupSplice, GroupTranslation, Object};
use glam::Vec3;
use std::collections::HashSet;

// Map each primitive in the merged scene to its previous draw data. The
// wire spans have already been checked by complete_group_patch.
pub(super) fn previous_indices(
    previous_len: usize,
    spans: impl Iterator<Item = [usize; 3]>,
) -> impl Iterator<Item = Option<usize>> {
    let mut previous_end = 0;
    spans
        .chain(std::iter::once([previous_len, 0, 0]))
        .flat_map(move |[start, removed, added]| {
            let unchanged = previous_end..start;
            previous_end = start + removed;
            unchanged.map(Some).chain(std::iter::repeat_n(None, added))
        })
}

// Spans use offsets in the confirmed scene. Replacements arrive in span order.
fn splice<T: Clone>(
    cached: &[T],
    updates: Vec<T>,
    spans: impl Iterator<Item = [usize; 3]>,
) -> Result<Vec<T>, String> {
    let mut merged = Vec::with_capacity(cached.len());
    let mut old = 0;
    let mut updates = updates.into_iter();
    for [start, removed, added] in spans {
        if start < old
            || start > cached.len()
            || removed > cached.len() - start
            || added > updates.len()
        {
            return Err("The model update does not match the cached geometry.".into());
        }
        merged.extend_from_slice(&cached[old..start]);
        merged.extend(updates.by_ref().take(added));
        old = start + removed;
    }
    if updates.len() != 0 {
        return Err("The model update contains unreferenced geometry.".into());
    }
    merged.extend_from_slice(&cached[old..]);
    Ok(merged)
}

fn old_rows<T>(rows: &[T], [start, removed, _]: [usize; 3]) -> &[T] {
    // Invalid ranges are rejected by splice before the patch is applied.
    rows.get(start..start.saturating_add(removed))
        .unwrap_or_default()
}

fn retain_prototypes(
    geometry: &Geometry,
    mesh: &RenderScene,
    spans: &[GroupSplice],
) -> Arc<super::placement::PrototypesByObject> {
    let current = &geometry.shared_prototypes;
    if current.is_empty() {
        return Arc::clone(current);
    }
    let changed_triangles = spans
        .iter()
        .flat_map(|span| old_rows(&geometry.triangles, span.triangles))
        .chain(&mesh.triangles)
        .filter_map(|row| row.object.as_deref());
    let changed_edges = spans
        .iter()
        .flat_map(|span| old_rows(&geometry.line_segments, span.edges))
        .chain(&mesh.edges)
        .filter_map(|row| row.object.as_deref());
    let removed: HashSet<_> = changed_triangles
        .chain(changed_edges)
        .filter(|id| current.contains_key(*id))
        .collect();
    if removed.is_empty() {
        return Arc::clone(current);
    }
    Arc::new(
        current
            .iter()
            .filter(|(id, _)| !removed.contains(id.as_str()))
            .map(|(id, shape)| (id.clone(), Arc::clone(shape)))
            .collect(),
    )
}

impl Viewport {
    /// A confirmed flat-group move changes world positions but preserves the received
    /// primitive order, materials and group axes. Use the same f32 addition as Qt
    /// for each successive edit; adding accumulated offsets to a base can drift.
    pub(crate) fn apply_group_translation(
        &mut self,
        shift: &GroupTranslation,
        objects: &mut [Object],
    ) -> Result<(), String> {
        let cached = &self.geometry;
        let delta = Vec3::from_array(shift.delta);
        let targets: HashSet<_> = shift.ids.iter().collect();
        let valid_object = |obj: &Object| {
            obj.kind == "group"
                && obj.editable
                && !obj.hidden
                && !obj.locked
                && targets.contains(&obj.id)
                && obj.bounds.is_none_or(|bounds| {
                    bounds
                        .into_iter()
                        .all(|p| (Vec3::from_array(p) + delta).is_finite())
                })
        };
        if cached.native_scale()
            || !delta.is_finite()
            || targets.len() < 2
            || targets.len() != shift.ids.len()
            || targets.len() != objects.len()
            || targets.len() != cached.groups.len()
            || !targets.iter().all(|id| cached.groups.contains(*id))
            || !objects.iter().all(valid_object)
            || !cached.instance_groups.is_empty()
            || !cached.instance_placements.is_empty()
            || cached.drawing_frame.is_some()
            || !cached.face_outlines.is_empty()
            || !cached.guides.is_empty()
            || !cached.dimensions.is_empty()
            || !cached.section_frames.is_empty()
            || !cached.text_labels.is_empty()
            || !cached.textures.is_empty()
            || !cached.technical_lines.is_empty()
            || !cached.ids.keys().all(|id| targets.contains(id))
            || cached.triangles.iter().any(|row| row.object.is_none())
            || cached.line_segments.iter().any(|row| row.object.is_none())
        {
            return Err("Group translation does not match the cached scene.".into());
        }
        let translated = |p: [f32; 3]| (Vec3::from_array(p) + delta).to_array();
        let shift_bounds = |b: Bounds| Bounds {
            min: b.min + delta,
            max: b.max + delta,
        };
        let mut next = Geometry {
            bounds: if cached.faces.is_empty() && cached.edges.is_empty() {
                cached.bounds
            } else {
                shift_bounds(cached.bounds)
            },
            edge_bounds: cached.edge_bounds.map(shift_bounds),
            triangles: cached.triangles.clone(),
            line_segments: cached.line_segments.clone(),
            faces: cached.faces.clone(),
            edges: cached.edges.clone(),
            line_patterns: cached.line_patterns.clone(),
            #[cfg(not(target_arch = "wasm32"))]
            line_words: cached.line_words.clone(),
            ids: cached.ids.clone(),
            groups: cached.groups.clone(),
            frames: cached.frames.clone(),
            simple_opaque: cached.simple_opaque,
            appearance: cached.appearance,
            watermarks: cached.watermarks.clone(),
            camera_home: cached.camera_home,
            dimension_ends: cached.dimension_ends,
            dimension_ink: cached.dimension_ink,
            ..Default::default()
        };
        let light = Vec3::new(0.35, 0.25, 1.0).normalize();
        for (triangle, vertices) in next
            .triangles
            .iter_mut()
            .zip(next.faces.chunks_exact_mut(3))
        {
            triangle.points = triangle.points.map(translated);
            // The topology is fixed, but f32 rounding at the new world position
            // may change a surface normal. Match the full scene's baked shading.
            let matte = triangle_matte(triangle.points, light);
            if matte != vertices[0].color_and_shade[3] {
                let (color, _) = matte_color(triangle.color, triangle.material_rgba, matte);
                for v in vertices.iter_mut() {
                    v.color_and_shade = color;
                }
            }
            for (v, p) in vertices.iter_mut().zip(triangle.points) {
                v.point = p;
            }
        }
        for (edge, draw) in next.line_segments.iter_mut().zip(&mut next.edges) {
            edge.points = edge.points.map(translated);
            draw.points = edge.points;
        }
        next.grid = ground_grid(next.bounds);
        next.axes = world_axes(next.bounds, next.drawing_frame);
        self.replace_geometry(next, false);
        for obj in objects {
            obj.bounds = obj.bounds.map(|b| b.map(translated));
        }
        Ok(())
    }

    pub(crate) fn complete_group_patch(
        &self,
        mesh: &mut RenderScene,
        spans: &[GroupSplice],
    ) -> Result<(), String> {
        let cached = &self.geometry;
        if !mesh.placement_sources.prototypes.is_empty() {
            return Err("Shared geometry requires a full document snapshot.".into());
        }
        mesh.placement_sources.prototypes = retain_prototypes(cached, mesh, spans);
        mesh.triangles = splice(
            &cached.triangles,
            std::mem::take(&mut mesh.triangles),
            spans.iter().map(|s| s.triangles),
        )?;
        mesh.edges = splice(
            &cached.line_segments,
            std::mem::take(&mut mesh.edges),
            spans.iter().map(|s| s.edges),
        )?;
        self.retain_group_metadata(mesh);
        self.retain_instance_state(mesh);
        Ok(())
    }

    pub(super) fn retain_group_metadata(&self, mesh: &mut RenderScene) {
        let cached = &self.geometry;
        mesh.line_patterns.clone_from(&cached.line_patterns);
        #[cfg(not(target_arch = "wasm32"))]
        mesh.line_words.clone_from(&cached.line_words);
        // Group transforms preserve membership and all loose-face boundaries.
        mesh.groups = cached.groups.iter().cloned().collect();
        mesh.closed_owners = cached.closed_owners.clone();
        mesh.instance_groups = cached.instance_groups.iter().cloned().collect();
        mesh.watermarks = cached.watermarks.marks.clone();
        mesh.reference_images = cached.reference_images.clone();
        mesh.watermark_background = Some(cached.watermarks.background);
        mesh.face_outlines = cached
            .face_outlines
            .iter()
            .map(|(object, loops)| FaceOutline {
                object: object.clone(),
                loops: loops
                    .iter()
                    .map(|points| points.iter().map(|p| p.to_array()).collect())
                    .collect(),
            })
            .collect();
        for (id, axes) in &cached.frames {
            mesh.frames.entry(id.clone()).or_insert(*axes);
        }
        for (id, texture) in &cached.textures {
            mesh.textures
                .entry(id.clone())
                .or_insert_with(|| texture.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewport::{Geometry, Vertex, edges::ModelEdge};
    use serde_json::json;

    #[test]
    fn cached_draw_vertices_match_full_shading_and_bounds() {
        let scene = |middle_z| {
            let mut triangles = vec![];
            let mut edges = vec![];
            for (i, z) in [0.0, middle_z, 2.0].into_iter().enumerate() {
                let id = format!("object-{i}");
                let x = i as f32 * 4.0;
                let points = [[x, 0.0, 0.0], [x + 1.0, 0.0, 0.0], [x, 1.0, z]];
                triangles.push(json!({"points":points, "object":id, "color":[80, 130, 140, 239]}));
                edges.push(json!({"points":[points[0], points[2]], "object":id, "boundary":true}));
            }
            serde_json::from_value::<RenderScene>(json!({"triangles":triangles,"edges":edges}))
                .unwrap()
        };
        let old = Geometry::new(scene(0.5));
        let spans = [GroupSplice {
            triangles: [1, 1, 1],
            edges: [1, 1, 1],
        }];
        let updated = Geometry::with_cache(scene(-4.0), Some((&old, &spans)));
        let full = Geometry::new(scene(-4.0));
        assert_eq!(
            bytemuck::cast_slice::<Vertex, u8>(&updated.faces),
            bytemuck::cast_slice::<Vertex, u8>(&full.faces)
        );
        assert_eq!(
            bytemuck::cast_slice::<ModelEdge, u8>(&updated.edges),
            bytemuck::cast_slice::<ModelEdge, u8>(&full.edges)
        );
        assert_eq!(updated.bounds.min, full.bounds.min);
        assert_eq!(updated.bounds.max, full.bounds.max);
        assert_eq!(updated.ids, full.ids);
        assert_eq!(updated.simple_opaque, full.simple_opaque);
    }

    #[test]
    fn confirmed_translation_preserves_draw_order_and_replays_each_float_step_for_all_panes() {
        let make = |x: f32| -> RenderScene {
            serde_json::from_value(json!({
                "triangles":[{"object":"west","color":[10,50,90,255],"points":[[x,0,0],[x,1,0],[x,0,1]]},
                             {"object":"east","color":[80,30,40,255],"points":[[x,1,0],[x,1,1],[x,2,1]]}],
                "edges":[{"object":"west","points":[[x,0,0],[x,1,0]],"boundary":true},
                         {"object":"east","points":[[x,1,0],[x,1,1]]}],
                "groups":["west","east"],
                "frames":{"west":[[1,0,0],[0,1,0],[0,0,1]],"east":[[1,0,0],[0,1,0],[0,0,1]]}
            })).unwrap()
        };
        let mut x = 1048576.0f32;
        let mut view = Viewport::empty(1);
        view.set_scene(make(x));
        let mut other = Viewport::empty(2);
        other.sync_geometry(&view);
        let mut objects: Vec<Object> = serde_json::from_value(json!([
            {"id":"west","name":"West","kind":"group","bounds":[[x,0,0],[x,1,1]],"layer":"Default","hidden":false,"locked":false,"editable":true},
            {"id":"east","name":"East","kind":"group","bounds":[[x,1,0],[x,2,1]],"layer":"Default","hidden":false,"locked":false,"editable":true}
        ])).unwrap();
        let original = view.geometry.clone();
        let malformed = GroupTranslation {
            ids: vec!["west".into(), "west".into()],
            delta: [1.0, 0.0, 0.0],
        };
        assert!(
            view.apply_group_translation(&malformed, &mut objects)
                .is_err()
        );
        assert!(std::sync::Arc::ptr_eq(&original, &view.geometry));
        assert_eq!(objects[0].bounds.unwrap()[0][0], x);
        // Two half-ULP moves must round on each command, just like QVector3D.
        for dx in [0.0625, 0.0625, -0.25, 0.125, 0.125] {
            let shift = GroupTranslation {
                ids: vec!["east".into(), "west".into()],
                delta: [dx, 0.0, 0.0],
            };
            view.apply_group_translation(&shift, &mut objects).unwrap();
            other.sync_geometry(&view);
            x += dx;
            let full = Geometry::new(make(x));
            assert!(std::sync::Arc::ptr_eq(&other.geometry, &view.geometry));
            for target in [&view, &other] {
                let current = &target.geometry;
                assert_eq!(current.triangles[0].points, full.triangles[0].points);
                assert_eq!(
                    current.line_segments[1].points,
                    full.line_segments[1].points
                );
                assert_eq!(current.bounds.min, full.bounds.min);
                assert_eq!(current.bounds.max, full.bounds.max);
                assert_eq!(current.frames, full.frames);
                assert_eq!(
                    bytemuck::cast_slice::<Vertex, u8>(&current.faces),
                    bytemuck::cast_slice::<Vertex, u8>(&full.faces)
                );
                assert_eq!(
                    bytemuck::cast_slice::<ModelEdge, u8>(&current.edges),
                    bytemuck::cast_slice::<ModelEdge, u8>(&full.edges)
                );
            }
            assert_eq!(objects[0].bounds.unwrap(), [[x, 0., 0.], [x, 1., 1.]]);
        }
    }

    #[test]
    fn replaces_disjoint_group_runs_in_original_draw_order() {
        let cached = [0, 1, 2, 3, 4, 5, 6];
        let updated = splice(
            &cached,
            vec![10, 11, 12],
            [[1, 2, 1], [5, 0, 2]].into_iter(),
        )
        .unwrap();
        assert_eq!(updated, [0, 10, 3, 4, 11, 12, 5, 6]);
        for spans in [
            vec![[3, 2, 0], [4, 1, 0]],
            vec![[1, usize::MAX, 0]],
            vec![[usize::MAX, 0, 0]],
            vec![[0, 0, 1]],
        ] {
            assert!(splice(&cached, vec![], spans.into_iter()).is_err());
        }
        assert!(splice(&cached, vec![8], [].into_iter()).is_err());
    }
}
