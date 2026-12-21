use super::*;
use crate::api::GroupSplice;

pub(super) type PrototypesByObject = HashMap<String, Arc<shared_geometry::Prototype>>;

#[derive(Default)]
pub(super) struct PlacementSources {
    pub(super) bases: HashMap<String, Arc<PlacementBasis>>,
    pub(super) prototypes: Arc<PrototypesByObject>,
    pub(super) draw_epoch: Option<Arc<()>>,
    pub(super) spans: Vec<GroupSplice>,
}

pub(super) struct PlacementBasis {
    absolute: Mat4,
    rows: BasisRows,
}

enum BasisRows {
    World {
        triangles: Vec<Triangle>,
        edges: Vec<Edge>,
    },
    Prototype {
        shape: Arc<shared_geometry::Prototype>,
        offset: [f32; 3],
    },
}

impl BasisRows {
    fn source(&self) -> (&[Triangle], &[Edge], Option<[f32; 3]>) {
        match self {
            Self::World { triangles, edges } => (triangles, edges, None),
            Self::Prototype { shape, offset } => (&shape.triangles, &shape.edges, Some(*offset)),
        }
    }
}

struct Change<'basis> {
    triangles: &'basis [Triangle],
    edges: &'basis [Edge],
    offset: Option<[f32; 3]>,
    delta: Option<Mat4>,
    normal: Mat3,
    mirrored: bool,
    triangle: usize,
    edge: usize,
}

// The full compact snapshot already validated the original translation for
// every source row. Skip zero components to keep signed-zero behavior.
#[inline(always)]
fn restore_anchor<const N: usize>(points: &mut [[f32; 3]; N], [dx, dy, dz]: [f32; 3]) {
    if dx != 0.0 {
        for [x, _, _] in points.iter_mut() {
            *x += dx;
        }
    }
    if dy != 0.0 {
        for [_, y, _] in points.iter_mut() {
            *y += dy;
        }
    }
    if dz != 0.0 {
        for [_, _, z] in points.iter_mut() {
            *z += dz;
        }
    }
}

fn valid(matrix: Mat4) -> bool {
    matrix.is_finite()
        && matrix.x_axis.w == 0.0
        && matrix.y_axis.w == 0.0
        && matrix.z_axis.w == 0.0
        && matrix.w_axis.w == 1.0
        && matrix.determinant() != 0.0
        && matrix.inverse().is_finite()
}

fn changed_runs<T>(rows: &[T], mut changed: impl FnMut(&T) -> bool) -> Vec<[usize; 3]> {
    let mut result = Vec::new();
    let mut start = None;
    for (index, row) in rows.iter().enumerate() {
        if changed(row) {
            start.get_or_insert(index);
        } else if let Some(begin) = start.take() {
            result.push([begin, index - begin, index - begin]);
        }
    }
    if let Some(begin) = start {
        result.push([begin, rows.len() - begin, rows.len() - begin]);
    }
    result
}

impl Viewport {
    pub(super) fn retain_instance_state(&self, mesh: &mut RenderScene) {
        // A regular splice contains fresh authoritative rows for the named
        // components. All other components retain their last canonical basis.
        let prototypes_replaced = !Arc::ptr_eq(
            &self.geometry.shared_prototypes,
            &mesh.placement_sources.prototypes,
        );
        mesh.placement_sources.bases = self
            .geometry
            .placement_bases
            .iter()
            .filter(|(id, _)| {
                !mesh.instance_placements.contains_key(*id)
                    && (!prototypes_replaced
                        || !self.geometry.shared_prototypes.contains_key(*id)
                        || mesh.placement_sources.prototypes.contains_key(*id))
            })
            .map(|(id, base)| (id.clone(), Arc::clone(base)))
            .collect();
        for (id, absolute) in &self.geometry.instance_placements {
            mesh.instance_placements
                .entry(id.clone())
                .or_insert(absolute.to_cols_array());
        }
    }

    pub(crate) fn complete_placement_patch(
        &self,
        mesh: &mut RenderScene,
        objects: &[crate::api::Object],
    ) -> Result<(), String> {
        let cached = &self.geometry;
        let bad = || "Instance placement does not match the current model geometry.".to_owned();
        let affected = &mesh.instance_placements;
        if affected.is_empty()
            || affected.len() != objects.len()
            || !mesh.triangles.is_empty()
            || !mesh.edges.is_empty()
            || !mesh.placement_sources.prototypes.is_empty()
            || !objects.iter().all(|obj| {
                obj.editable && !obj.hidden && obj.kind == "group" && affected.contains_key(&obj.id)
            })
            || objects.iter().map(|o| &o.id).collect::<HashSet<_>>().len() != objects.len()
        {
            return Err(bad());
        }
        let mut bases = cached.placement_bases.clone();
        let mut fresh = HashMap::new();
        for (id, new) in affected {
            let old = *cached.instance_placements.get(id).ok_or_else(bad)?;
            if !cached.instance_groups.contains(id)
                || !mesh
                    .frames
                    .get(id)
                    .is_some_and(|axes| axes.iter().flatten().all(|v| v.is_finite()))
                || !valid(old)
                || !valid(Mat4::from_cols_array(new))
            {
                return Err(bad());
            }
            if !bases.contains_key(id) {
                if let (Some(shape), Some(offset)) = (
                    cached.shared_prototypes.get(id),
                    shared_geometry::translation(&old.to_cols_array()),
                ) {
                    bases.insert(
                        id.clone(),
                        Arc::new(PlacementBasis {
                            absolute: old,
                            rows: BasisRows::Prototype {
                                shape: Arc::clone(shape),
                                offset,
                            },
                        }),
                    );
                } else {
                    fresh.insert(
                        id.clone(),
                        PlacementBasis {
                            absolute: old,
                            rows: BasisRows::World {
                                triangles: Vec::new(),
                                edges: Vec::new(),
                            },
                        },
                    );
                }
            }
        }
        if !fresh.is_empty() {
            for row in &cached.triangles {
                if let Some(base) = row.object.as_ref().and_then(|id| fresh.get_mut(id))
                    && let BasisRows::World { triangles, .. } = &mut base.rows
                {
                    triangles.push(row.clone());
                }
            }
            for row in &cached.line_segments {
                if let Some(base) = row.object.as_ref().and_then(|id| fresh.get_mut(id))
                    && let BasisRows::World { edges, .. } = &mut base.rows
                {
                    edges.push(row.clone());
                }
            }
            bases.extend(fresh.into_iter().map(|(id, base)| (id, Arc::new(base))));
        }
        let mut changes = HashMap::new();
        for (id, new) in affected {
            let basis = &bases[id];
            let (triangles, edges, offset) = basis.rows.source();
            let absolute = Mat4::from_cols_array(new);
            let delta = (absolute != basis.absolute).then(|| absolute * basis.absolute.inverse());
            let transform = delta.unwrap_or(Mat4::IDENTITY);
            let normal = Mat3::from_mat4(transform).inverse().transpose();
            if !transform.is_finite() || !normal.is_finite() {
                return Err(bad());
            }
            changes.insert(
                id.as_str(),
                Change {
                    triangles,
                    edges,
                    offset,
                    delta,
                    normal,
                    mirrored: transform.determinant() < 0.0,
                    triangle: 0,
                    edge: 0,
                },
            );
        }
        let tri_runs = changed_runs(&cached.triangles, |r| {
            r.object
                .as_ref()
                .is_some_and(|id| affected.contains_key(id))
        });
        let edge_runs = changed_runs(&cached.line_segments, |r| {
            r.object
                .as_ref()
                .is_some_and(|id| affected.contains_key(id))
        });
        mesh.placement_sources.spans = (0..tri_runs.len().max(edge_runs.len()))
            .map(|i| GroupSplice {
                triangles: tri_runs
                    .get(i)
                    .copied()
                    .unwrap_or([cached.triangles.len(), 0, 0]),
                edges: edge_runs
                    .get(i)
                    .copied()
                    .unwrap_or([cached.line_segments.len(), 0, 0]),
            })
            .collect();
        mesh.triangles = cached.triangles.clone();
        for row in &mut mesh.triangles {
            let Some(change) = row.object.as_deref().and_then(|id| changes.get_mut(id)) else {
                continue;
            };
            let source = change.triangles.get(change.triangle).ok_or_else(bad)?;
            if let Some(offset) = change.offset {
                let owner = row.object.take();
                row.clone_from(source);
                row.object = owner;
                restore_anchor(&mut row.points, offset);
            } else {
                row.clone_from(source);
            }
            change.triangle += 1;
            if let Some(matrix) = change.delta {
                row.points = row
                    .points
                    .map(|p| matrix.transform_point3(Vec3::from_array(p)).to_array());
                if row.points.iter().flatten().any(|x| !x.is_finite()) {
                    return Err(bad());
                }
            }
            if change.mirrored {
                row.points.swap(1, 2);
                row.uv.swap(1, 2);
                if let Some(BackMaterial::Paint { uv, .. }) = &mut row.back {
                    uv.swap(1, 2);
                }
            }
        }
        mesh.edges = cached.line_segments.clone();
        for row in &mut mesh.edges {
            let Some(change) = row.object.as_deref().and_then(|id| changes.get_mut(id)) else {
                continue;
            };
            let source = change.edges.get(change.edge).ok_or_else(bad)?;
            if let Some(offset) = change.offset {
                let owner = row.object.take();
                row.clone_from(source);
                row.object = owner;
                restore_anchor(&mut row.points, offset);
            } else {
                row.clone_from(source);
            }
            change.edge += 1;
            if let Some(matrix) = change.delta {
                row.points = row
                    .points
                    .map(|p| matrix.transform_point3(Vec3::from_array(p)).to_array());
                row.normals = row
                    .normals
                    .map(|n| (change.normal * Vec3::from_array(n)).to_array());
                if row
                    .points
                    .iter()
                    .chain(row.normals.iter())
                    .flatten()
                    .any(|x| !x.is_finite())
                {
                    return Err(bad());
                }
            }
        }
        if changes.values().any(|change| {
            change.triangle != change.triangles.len() || change.edge != change.edges.len()
        }) {
            return Err(bad());
        }
        self.retain_group_metadata(mesh);
        mesh.placement_sources.bases = bases;
        mesh.placement_sources.prototypes = Arc::clone(&cached.shared_prototypes);
        mesh.placement_sources.draw_epoch = Some(Arc::clone(&cached.draw_epoch));
        for (id, absolute) in &cached.instance_placements {
            mesh.instance_placements
                .entry(id.clone())
                .or_insert(absolute.to_cols_array());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn initial() -> RenderScene {
        serde_json::from_value(json!({
            "triangles":[{"object":"bench","color":[127,64,32,255],
                "points":[[0,0,0],[1,0,0],[0,1,0]],"uv":[[0,0],[1,0],[0,1]],
                "back":{"color":[80,90,100,255],"uv":[[1,1],[0,1],[1,0]]}},
                {"object":"other","color":[50,30,0,255],"points":[[4,0,0],[5,0,0],[4,1,0]]}],
            "edges":[{"object":"bench","points":[[0,0,0],[1,0,0]],"normals":[[0,1,0],[0,0,1]]}],
            "groups":["bench","other"],"instance_groups":["bench"],
            "instance_placements":{"bench":Mat4::IDENTITY.to_cols_array()}
        }))
        .unwrap()
    }

    #[test]
    fn instance_ack_uses_authoritative_basis_for_mirror_undo_redo_and_all_panes() {
        let mut viewport = Viewport::empty(1);
        viewport.set_scene(initial());
        let base = viewport.geometry.clone();
        let mut pane = Viewport::empty(2);
        let objects:Vec<crate::api::Object>=serde_json::from_value(json!([{
            "id":"bench","name":"Bench","kind":"group","layer":"Default","hidden":false,"locked":false,"editable":true
        }])).unwrap();
        let matrix = Mat4::from_translation(Vec3::new(2.0, -3.0, 1.0))
            * Mat4::from_scale(Vec3::new(-1.0, 2.0, 0.5));
        let patch = |matrix: Mat4| {
            serde_json::from_value::<RenderScene>(json!({
                "triangles":[],"edges":[],"frames":{"bench":[[1,0,0],[0,1,0],[0,0,1]]},"instance_placements":{"bench":matrix.to_cols_array()}
            }))
            .unwrap()
        };
        for absolute in [matrix, Mat4::IDENTITY, matrix] {
            let mut mesh = patch(absolute);
            viewport
                .complete_placement_patch(&mut mesh, &objects)
                .unwrap();
            viewport.set_scene_update(mesh, None, false);
            let geometry = &viewport.geometry;
            assert!(Arc::ptr_eq(&base.draw_epoch, &geometry.draw_epoch));
            assert_eq!(geometry.triangles[1].points, base.triangles[1].points);
            if absolute != Mat4::IDENTITY {
                assert_eq!(
                    geometry.triangles[0].points,
                    [[2.0, -3.0, 1.0], [2.0, -1.0, 1.0], [1.0, -3.0, 1.0]]
                );
                assert_eq!(
                    geometry.triangles[0].uv,
                    [[0.0, 0.0], [0.0, 1.0], [1.0, 0.0]]
                );
                let Some(BackMaterial::Paint { uv, .. }) = &geometry.triangles[0].back else {
                    panic!()
                };
                assert_eq!(*uv, [[1.0, 1.0], [1.0, 0.0], [0.0, 1.0]]);
                assert_eq!(
                    geometry.line_segments[0].normals,
                    [[0.0, 0.5, 0.0], [0.0, 0.0, 2.0]]
                );
            } else {
                assert_eq!(
                    bytemuck::cast_slice::<Vertex, u8>(&geometry.faces),
                    bytemuck::cast_slice::<Vertex, u8>(&base.faces)
                );
            }
            pane.sync_geometry(&viewport);
            assert!(Arc::ptr_eq(&pane.geometry, geometry));
        }
        assert!(
            viewport
                .complete_placement_patch(&mut patch(Mat4::ZERO), &objects)
                .is_err()
        );
        let current = viewport.geometry.clone();
        viewport.set_scene(initial());
        assert!(!Arc::ptr_eq(
            &current.draw_epoch,
            &viewport.geometry.draw_epoch
        ));
    }
}
