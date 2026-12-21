//! Accepts self-contained prototype tables from a full document snapshot.
use super::{Edge, RenderScene, Triangle};
use serde::{Deserialize, Deserializer, de};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

pub(crate) const FORMAT: &str = "prototypes-v1";

#[derive(Deserialize)]
pub(super) struct Prototype {
    pub(super) triangles: Vec<Triangle>,
    pub(super) edges: Vec<Edge>,
}

#[derive(Deserialize)]
pub(super) struct Placement {
    object: String,
    prototype: usize,
    triangles_at: usize,
    edges_at: usize,
}

pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<RenderScene>, D::Error> {
    let mut mesh = Option::<RenderScene>::deserialize(deserializer)?;
    if let Some(mesh) = &mut mesh {
        expand(mesh).map_err(de::Error::custom)?;
    }
    Ok(mesh)
}

pub(super) fn translation(matrix: &[f32; 16]) -> Option<[f32; 3]> {
    let [x, y, z] = [matrix[12], matrix[13], matrix[14]];
    (matrix[..12] == [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0.]
        && matrix[15] == 1.
        && [x, y, z].iter().all(|axis| axis.is_finite()))
    .then_some([x, y, z])
}

fn translate<const N: usize>(points: &mut [[f32; 3]; N], delta: [f32; 3]) -> bool {
    for point in points {
        for (axis, offset) in point.iter_mut().zip(delta) {
            if offset != 0. {
                *axis += offset;
            }
            if !axis.is_finite() {
                return false;
            }
        }
    }
    true
}

fn expand(mesh: &mut RenderScene) -> Result<(), &'static str> {
    if mesh.geometry_prototypes.is_empty() && mesh.prototype_placements.is_empty() {
        return Ok(());
    }
    let invalid = "Shared geometry does not match the document snapshot.";
    let over_capacity = "Shared geometry is too large.";
    let mut triangles = mesh.triangles.len();
    let mut edges = mesh.edges.len();
    let mut last = [0, 0];
    let mut seen = HashSet::with_capacity(mesh.prototype_placements.len());
    let groups: HashSet<_> = mesh.instance_groups.iter().map(String::as_str).collect();
    let mut translations = Vec::with_capacity(mesh.prototype_placements.len());
    for placement in &mesh.prototype_placements {
        let object = placement.object.as_str();
        let offsets = [placement.triangles_at, placement.edges_at];
        if !groups.contains(object)
            || !seen.insert(object)
            || !(last[0]..=mesh.triangles.len()).contains(&offsets[0])
            || !(last[1]..=mesh.edges.len()).contains(&offsets[1])
        {
            return Err(invalid);
        }
        let delta = mesh
            .instance_placements
            .get(object)
            .and_then(translation)
            .ok_or(invalid)?;
        let prototype = mesh
            .geometry_prototypes
            .get(placement.prototype)
            .ok_or(invalid)?;
        triangles = triangles
            .checked_add(prototype.triangles.len())
            .ok_or(over_capacity)?;
        edges = edges
            .checked_add(prototype.edges.len())
            .ok_or(over_capacity)?;
        translations.push(delta);
        last = offsets;
    }
    if mesh.prototype_placements.is_empty()
        || mesh.geometry_prototypes.iter().any(|prototype| {
            prototype.triangles.iter().any(|face| face.object.is_some())
                || prototype.edges.iter().any(|edge| {
                    edge.object.is_some() || edge.id.is_some() || edge.copy_faces.is_some()
                })
        })
        || mesh
            .triangles
            .iter()
            .any(|row| row.object.as_deref().is_some_and(|id| seen.contains(id)))
        || mesh
            .edges
            .iter()
            .any(|row| row.object.as_deref().is_some_and(|id| seen.contains(id)))
    {
        return Err(invalid);
    }

    let mut expanded_triangles = Vec::new();
    let mut expanded_edges = Vec::new();
    expanded_triangles
        .try_reserve_exact(triangles)
        .map_err(|_| over_capacity)?;
    expanded_edges
        .try_reserve_exact(edges)
        .map_err(|_| over_capacity)?;

    let prototypes: Vec<_> = std::mem::take(&mut mesh.geometry_prototypes)
        .into_iter()
        .map(Arc::new)
        .collect();
    let mut by_object = HashMap::new();
    by_object
        .try_reserve(mesh.prototype_placements.len())
        .map_err(|_| over_capacity)?;
    let mut inline_triangles = std::mem::take(&mut mesh.triangles).into_iter();
    let mut inline_edges = std::mem::take(&mut mesh.edges).into_iter();
    let mut last = [0, 0];
    for (placement, delta) in std::mem::take(&mut mesh.prototype_placements)
        .into_iter()
        .zip(translations)
    {
        expanded_triangles.extend(
            inline_triangles
                .by_ref()
                .take(placement.triangles_at - last[0]),
        );
        expanded_edges.extend(inline_edges.by_ref().take(placement.edges_at - last[1]));
        let prototype = &prototypes[placement.prototype];
        for face in &prototype.triangles {
            let mut face = face.clone();
            face.object = Some(placement.object.clone());
            if !translate(&mut face.points, delta) {
                return Err(invalid);
            }
            expanded_triangles.push(face);
        }
        for edge in &prototype.edges {
            let mut edge = edge.clone();
            edge.object = Some(placement.object.clone());
            if !translate(&mut edge.points, delta) {
                return Err(invalid);
            }
            expanded_edges.push(edge);
        }
        last = [placement.triangles_at, placement.edges_at];
        by_object.insert(placement.object, Arc::clone(prototype));
    }
    expanded_triangles.extend(inline_triangles);
    expanded_edges.extend(inline_edges);
    mesh.triangles = expanded_triangles;
    mesh.edges = expanded_edges;
    mesh.placement_sources.prototypes = Arc::new(by_object);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Mat4, Vec3};
    use serde_json::{Value, json};

    fn compact() -> Value {
        let face = json!({
            "points":[[0,0,0],[1,0,0],[0,1,0]],"color":[17,18,19,255],
            "texture":"front", "uv":[[0,0],[1,0],[0,1]],
            "back":{"color":[80,81,82,255],"texture":"back","uv":[[0,1],[0,0],[1,1]]}
        });
        let edge = json!({"points":[[0,0,0],[1,0,0]],"normals":[[0,0,1],[0,1,0]]});
        let mut inline_face = face.clone();
        inline_face["object"] = json!("old");
        let mut inline_edge = edge.clone();
        inline_edge["object"] = json!("old");
        json!({
            "triangles":[inline_face], "edges":[inline_edge],"instance_groups":["a","b","c"],
            "instance_placements":{
                "a":Mat4::from_translation(Vec3::X).to_cols_array(),
                "b":Mat4::from_translation(Vec3::Y).to_cols_array(),
                "c":Mat4::from_translation(Vec3::Z).to_cols_array(),
            },
            "geometry_prototypes":[{"triangles":[face],"edges":[edge]}],
            "prototype_placements":[
                {"object":"a","prototype":0,"triangles_at":0,"edges_at":0},
                {"object":"b","prototype":0,"triangles_at":0,"edges_at":0},
                {"object":"c","prototype":0,"triangles_at":1,"edges_at":1}
            ]
        })
    }

    #[test]
    fn prototype_expansion_preserves_wire_order_and_corner_data() {
        let mut mesh: RenderScene = serde_json::from_value(compact()).unwrap();
        expand(&mut mesh).unwrap();
        let face_order: Vec<_> = mesh
            .triangles
            .iter()
            .map(|r| r.object.as_deref().unwrap())
            .collect();
        let edge_order: Vec<_> = mesh
            .edges
            .iter()
            .map(|r| r.object.as_deref().unwrap())
            .collect();
        assert_eq!(face_order, ["a", "b", "old", "c"]);
        assert_eq!(edge_order, face_order);
        assert_eq!(mesh.triangles[1].points[0], [0., 1., 0.]);
        assert_eq!(mesh.triangles[3].points[0], [0., 0., 1.]);
        assert_eq!(mesh.triangles[0].texture.as_deref(), Some("front"));
        assert_eq!(mesh.triangles[0].uv[2], [0., 1.]);
        assert!(
            matches!(&mesh.triangles[0].back, Some(crate::viewport::BackMaterial::Paint { texture, uv, .. })
            if texture.as_deref() == Some("back") && uv[2] == [1., 1.])
        );
        assert_eq!(mesh.edges[3].normals, [[0., 0., 1.], [0., 1., 0.]]);
        assert!(mesh.geometry_prototypes.is_empty() && mesh.prototype_placements.is_empty());
    }

    fn materialized_scene(wire: Value) -> RenderScene {
        let mut mesh = serde_json::from_value(wire).unwrap();
        expand(&mut mesh).unwrap();
        mesh
    }

    fn placement_ack(view: &mut crate::viewport::Viewport, id: &str, pose: Mat4) {
        let mut patch: RenderScene = serde_json::from_value(json!({
            "triangles":[], "edges":[], "frames":{id:[[1,0,0],[0,1,0],[0,0,1]]},
            "instance_placements":{id:pose.to_cols_array()},
        }))
        .unwrap();
        let object = serde_json::from_value(json!({
            "id":id, "name":id, "kind":"group", "layer":"Default",
            "editable":true,"hidden":false,"locked":false,
        }))
        .unwrap();
        view.complete_placement_patch(&mut patch, &[object])
            .unwrap();
        view.set_scene_update(patch, None, false);
    }

    fn back(triangle: &Triangle) -> Option<([u8; 4], Option<&str>, [[f32; 2]; 3])> {
        match &triangle.back {
            Some(crate::viewport::BackMaterial::Paint {
                color, texture, uv, ..
            }) => Some((*color, texture.as_deref(), *uv)),
            _ => None,
        }
    }

    #[test]
    fn shared_ack_preserves_the_existing_affine_basis_order_and_corner_data() {
        use crate::viewport::{Vertex, Viewport, edges::ModelEdge};

        let mut shared = Viewport::empty(1);
        shared.set_scene(materialized_scene(compact()));
        let mut world = Viewport::empty(1);
        let mut legacy = materialized_scene(compact());
        legacy.placement_sources.prototypes = Arc::default();
        world.set_scene(legacy);
        let resources = Arc::clone(&shared.geometry.shared_prototypes);
        let original_epoch = Arc::clone(&shared.geometry.draw_epoch);
        let mut pane = Viewport::empty(2);
        let anchor = Mat4::from_translation(Vec3::X);
        let rotate_mirror = Mat4::from_translation(Vec3::new(2.3, -3.1, 1.15))
            * Mat4::from_rotation_z(0.35)
            * Mat4::from_scale(Vec3::new(-1.0, 2.0, 0.75));
        for (id, pose) in [
            ("a", rotate_mirror),
            ("b", Mat4::from_translation(Vec3::new(1.75, 0.4, 0.33))),
            ("a", anchor),
            ("a", rotate_mirror),
        ] {
            placement_ack(&mut shared, id, pose);
            placement_ack(&mut world, id, pose);
            let current = &shared.geometry;
            let expected = &world.geometry;
            assert!(Arc::ptr_eq(&original_epoch, &current.draw_epoch));
            assert!(Arc::ptr_eq(&resources, &current.shared_prototypes));
            assert!(Arc::ptr_eq(&resources["a"], &resources["b"]));
            for (a, b) in current.triangles.iter().zip(&expected.triangles) {
                assert_eq!(
                    (a.points, a.uv, &a.object, &a.texture),
                    (b.points, b.uv, &b.object, &b.texture)
                );
                assert_eq!(back(a), back(b));
            }
            for (a, b) in current.line_segments.iter().zip(&expected.line_segments) {
                assert_eq!(
                    (a.points, a.normals, &a.object),
                    (b.points, b.normals, &b.object)
                );
            }
            assert_eq!(
                bytemuck::cast_slice::<Vertex, u8>(&current.faces),
                bytemuck::cast_slice::<Vertex, u8>(&expected.faces)
            );
            assert_eq!(
                bytemuck::cast_slice::<ModelEdge, u8>(&current.edges),
                bytemuck::cast_slice::<ModelEdge, u8>(&expected.edges)
            );
            pane.sync_geometry(&shared);
            assert!(Arc::ptr_eq(&pane.geometry, current));
        }
        // One shape Arc per original object and two confirmed basis references.
        assert_eq!(Arc::strong_count(&resources["a"]), 5);
    }

    #[test]
    fn ordinary_splice_preserves_unaffected_prototypes_and_drops_changed_bases() {
        use crate::{api::GroupSplice, viewport::Viewport};

        let mut view = Viewport::empty(1);
        view.set_scene(materialized_scene(compact()));
        placement_ack(&mut view, "b", Mat4::from_translation([0., 2., 0.].into()));
        assert!(view.geometry.placement_bases.contains_key("b"));
        let original = Arc::clone(&view.geometry.shared_prototypes);
        for (id, index, x) in [("old", 2, 3.0), ("b", 1, 9.0)] {
            let mut patch: RenderScene = serde_json::from_value(json!({
                "triangles":[{"object":id, "color":[22,23,24,255],
                    "points":[[x,0,0],[x+1.,0,0],[x,1,0]]}],
                "edges":[{"object":id, "points":[[x,0,0],[x+1.,0,0]]}],
            }))
            .unwrap();
            let spans = [GroupSplice {
                triangles: [index, 1, 1],
                edges: [index, 1, 1],
            }];
            view.complete_group_patch(&mut patch, &spans).unwrap();
            view.set_scene_update(patch, Some(&spans), false);
            if id == "old" {
                assert!(Arc::ptr_eq(&original, &view.geometry.shared_prototypes));
            }
        }
        let current = &view.geometry.shared_prototypes;
        assert!(!current.contains_key("b"));
        assert!(!view.geometry.placement_bases.contains_key("b"));
        for id in ["a", "c"] {
            assert!(Arc::ptr_eq(&original[id], &current[id]));
        }
        placement_ack(&mut view, "b", Mat4::from_translation([0., 3., 0.].into()));
        assert_eq!(view.geometry.triangles[1].points[0], [9., 1., 0.]);
    }

    #[test]
    fn replacement_and_deleting_all_instances_release_after_last_viewport() {
        use crate::viewport::Viewport;

        let mut view = Viewport::empty(1);
        view.set_scene(materialized_scene(compact()));
        let mut pane = Viewport::empty(2);
        pane.sync_geometry(&view);
        let shape = Arc::downgrade(&view.geometry.shared_prototypes["a"]);
        let mut new = compact();
        let unique = json!({"triangles":[{"points":[[0,0,0],[2,0,0],[0,2,0]],"color":[1,2,3,255]}],
                            "edges":[{"points":[[0,0,0],[2,0,0]]}]});
        new["geometry_prototypes"]
            .as_array_mut()
            .unwrap()
            .push(unique);
        new["prototype_placements"][0]["prototype"] = json!(1);
        view.set_scene(materialized_scene(new));
        assert!(!Arc::ptr_eq(
            &view.geometry.shared_prototypes["a"],
            &view.geometry.shared_prototypes["b"]
        ));
        assert!(Arc::ptr_eq(
            &view.geometry.shared_prototypes["b"],
            &view.geometry.shared_prototypes["c"]
        ));
        assert_eq!(view.geometry.triangles[0].points[1], [3., 0., 0.]);
        assert!(shape.upgrade().is_some());
        pane.sync_geometry(&view);
        assert!(shape.upgrade().is_none());
        let unique = Arc::downgrade(&view.geometry.shared_prototypes["a"]);
        view.set_scene(RenderScene::default());
        assert!(view.geometry.shared_prototypes.is_empty());
        assert!(unique.upgrade().is_some());
        pane.sync_geometry(&view);
        assert!(unique.upgrade().is_none());
    }

    #[test]
    fn shared_geometry_rejects_invalid_insertions_and_poses() {
        let mut wire = compact();
        wire["prototype_placements"][1]["triangles_at"] = json!(usize::MAX);
        let mut mesh: RenderScene = serde_json::from_value(wire).unwrap();
        assert!(expand(&mut mesh).is_err());

        let mut wire = compact();
        wire["instance_placements"]["a"][0] = json!(-1.);
        let mut mesh: RenderScene = serde_json::from_value(wire).unwrap();
        assert!(expand(&mut mesh).is_err());
    }
}
