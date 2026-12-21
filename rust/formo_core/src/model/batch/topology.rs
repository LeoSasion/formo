// SPDX-License-Identifier: GPL-3.0-or-later
use super::{fail, Batch, Host, Object, Orientation, Outcome, Result, Target};
use crate::model::{attributes, topology};
use formo_api::{
    CutPlane, Element, MeshHandle, MeshInstance, MeshTopology, PreviewTargets, MAX_ANALYSES,
};
use std::collections::HashMap;

impl<H: Host> Batch<'_, H> {
    // A pending definition always wins over a stored projection. An
    // unmodified fork still borrows its source until the batch commits.
    fn graph_source<'b>(&'b self, owner: &'b str) -> (&'b str, Option<&'b crate::model::Mesh>) {
        let source = self
            .patch
            .forks
            .sources
            .get(owner)
            .map_or(owner, String::as_str);
        (
            source,
            self.patch
                .definitions
                .get(owner)
                .or_else(|| self.pending_mesh(source)),
        )
    }

    fn path(target: &Target) -> Option<Vec<String>> {
        if let Target::Member { root_id, path } = target {
            Some(std::iter::once(root_id).chain(path).cloned().collect())
        } else {
            None
        }
    }

    fn reserve_leaf<'o>(&mut self, object: &'o Object) -> Result<&'o str> {
        self.analysis.reserve_object()?;
        if object.child_count != 0 {
            return fail("placement", "Read a leaf placement without children.");
        }
        Ok(object.prototype_id.as_deref().unwrap_or(&object.id))
    }

    pub(super) fn surface_stamp(&mut self, owner: &str) -> Result<String> {
        // A staged edit may retain the same ID and even the same shape but
        // have a new lineage. Only reuse the unedited source of a placement.
        let (source, staged) = self.graph_source(owner);
        if staged.is_some() {
            return Ok(self.read_definition(owner)?.stamp());
        }
        if let Some((stamp, cost)) = self.analysis.surface_stamps.get(source) {
            self.topology_left = self
                .topology_left
                .checked_sub(*cost)
                .ok_or_else(topology::topology_limit)?;
            return Ok(stamp.clone());
        }
        let mesh = match self.member_meshes.get(source) {
            Some(mesh) => topology::Snapshot::new(mesh)?,
            None => self.host.surface_topology(source)?,
        };
        let source = source.to_owned();
        let before = self.topology_left;
        topology::charge(&mesh.graph, &mut self.topology_left)?;
        let stamp = mesh.stamp();
        self.analysis
            .surface_stamps
            .insert(source, (stamp.clone(), before - self.topology_left));
        Ok(stamp)
    }

    fn read_definition(&mut self, owner: &str) -> Result<topology::Snapshot> {
        let (source, staged) = self.graph_source(owner);
        let mesh = match staged.or_else(|| self.member_meshes.get(source)) {
            Some(mesh) => topology::Snapshot::new(mesh)?,
            None => self.host.topology(source, None)?,
        };
        topology::charge(&mesh.graph, &mut self.topology_left)?;
        Ok(mesh)
    }

    fn read_leaf(&mut self, target: Target) -> Result<(MeshHandle, topology::Snapshot, Object)> {
        let path = Self::path(&target);
        let object = self.query_leaf(target)?;
        let owner = self.reserve_leaf(&object)?;
        let mesh = self.read_definition(owner)?;
        let handle = topology::handle(&self.host.context().namespace, &object, path, mesh.stamp());
        // A nested occurrence's opaque public owner is not the internal
        // definition key. Keep the same scope for geometry and attributes.
        Ok((handle, mesh, object))
    }

    fn read_properties(
        &mut self,
        owner: &str,
        graph: &MeshTopology,
        scope: Option<&attributes::Selection>,
    ) -> Result<formo_api::MeshAttributes> {
        let (source, staged) = self.graph_source(owner);
        let table = if let Some(mesh) = staged.or_else(|| self.member_meshes.get(source)) {
            attributes::project(mesh.attributes(), scope)
        } else {
            self.host.mesh_attributes(source, scope)?
        };
        let cost = attributes::cost(&table, graph.edges.len(), graph.faces.len())?;
        attributes::charge(&mut self.attribute_bytes, cost)?;
        Ok(table)
    }

    pub(super) fn pull_target(
        &mut self,
        target: Target,
        face: usize,
        expected: Option<MeshHandle>,
        axis_only: bool,
    ) -> Result<Outcome> {
        let (handle, mesh, object) = self.read_leaf(target)?;
        if expected.as_ref().is_some_and(|value| value != &handle) {
            return fail(
                "stale",
                "Resolve the face on the current occurrence before pulling.",
            );
        }
        if face >= mesh.graph.faces.len() {
            return fail("face", "Choose an existing face.");
        }
        let probe = topology::pull_target(&mesh.graph, face, axis_only)?;
        let axis = Orientation::from(&object).apply(probe.axis);
        let mut stop = None;
        let mut levels = Vec::new();
        if probe.stop.is_some() || !probe.levels.is_empty() {
            let mut faces = probe.walls;
            let owner = object.prototype_id.as_ref().unwrap_or(&object.id);
            faces.push(face);
            faces.extend(probe.stop.map(|end| end.opposite));
            faces.sort_unstable();
            faces.dedup();
            let scope = attributes::Selection {
                faces,
                edges: Vec::new(),
            };
            // A topology command checks the original definition's layers,
            // including edge-only assignments. Stay sparse in unblocked documents.
            let restricted = !self.host.context().blocked_layers.is_empty()
                || self
                    .patch
                    .layer_changes
                    .values()
                    .any(|c| !c.after.writable());
            let props =
                self.read_properties(owner, &mesh.graph, (!restricted).then_some(&scope))?;
            let allowed = |id: &usize| {
                let row = props
                    .faces
                    .binary_search_by_key(id, |a| a.face)
                    .ok()
                    .map(|i| &props.faces[i]);
                !row.is_some_and(|a| a.hidden)
            };
            if object.editable
                && !object.hidden
                && !object.locked
                && self.can_edit_layer(object.layer.as_deref())
                && scope.faces.iter().all(allowed)
                && (!restricted
                    || self
                        .check_mesh_layers(&props, || {
                            mesh.graph.faces.len() + mesh.graph.edges.len()
                        })
                        .is_ok())
            {
                stop = probe.stop;
                levels = probe.levels;
            }
        }
        Ok(Outcome::PullTarget {
            handle,
            face,
            axis,
            stop,
            levels,
        })
    }

    pub(super) fn adjacency(
        &mut self,
        target: Target,
        expected: Option<MeshHandle>,
        elements: Vec<Element>,
        with_attributes: bool,
        with_placement: bool,
    ) -> Result<Outcome> {
        if !(1..=256).contains(&elements.len()) {
            return fail("limit", "Request neighborhoods of 1 to 256 elements.");
        }
        let (handle, mesh, object) = self.read_leaf(target)?;
        if expected.as_ref().is_some_and(|h| h != &handle) {
            return fail(
                "stale",
                "Resolve elements on this occurrence before reading its current neighborhood.",
            );
        }
        let items = topology::neighborhoods(&mesh.graph, elements, &mut self.adjacency_left)?;
        let attributes = if with_attributes {
            let scope = attributes::Selection::neighborhood(&items);
            let owner = object.prototype_id.as_ref().unwrap_or(&object.id);
            Some(self.read_properties(owner, &mesh.graph, Some(&scope))?)
        } else {
            None
        };
        // Reuse the resolved leaf. The client needs no second lookup or
        // copy of its whole definition to place a stroke in local coordinates.
        let placement = if with_placement {
            object.translation.map(|origin| formo_api::Placement {
                origin,
                frame: Orientation::from(&object).rows(),
            })
        } else {
            None
        };
        Ok(Outcome::Adjacency {
            handle,
            placement,
            items,
            attributes,
        })
    }

    pub(super) fn resolve_elements(
        &mut self,
        target: Target,
        from: MeshHandle,
        elements: Vec<Element>,
    ) -> Result<Outcome> {
        if !(1..=256).contains(&elements.len()) {
            return fail("limit", "Resolve 1 to 256 elements.");
        }
        let (handle, mesh, _) = self.read_leaf(target)?;
        let matches = topology::resolve(&handle, &mesh, &from, elements)?;
        Ok(Outcome::Elements { handle, matches })
    }

    pub(super) fn map_occurrences<T>(
        &mut self,
        targets: PreviewTargets,
        duplicate: &str,
        mut project: impl FnMut(&mut Self, Object, Option<Vec<String>>) -> Result<T>,
    ) -> Result<Vec<T>> {
        // Full paths preserve the nesting context. The model still requires
        // unique placement IDs, even for instances of a shared definition.
        let paths: Vec<_> = match &targets {
            PreviewTargets::Items(items) => items.iter().map(Self::path).collect(),
            _ => Vec::new(),
        };
        let mut paths = paths.into_iter();
        self.map_selection(targets, duplicate, |batch, object| {
            project(batch, object, paths.next().flatten())
        })
    }

    pub(super) fn intersect_elements(
        &mut self,
        targets: Option<PreviewTargets>,
        expected: Option<Vec<MeshHandle>>,
        pairs: Vec<[formo_api::IntersectionOperand; 2]>,
    ) -> Result<Outcome> {
        self.intersections.reserve(pairs.len())?;
        let (instances, definitions) = match targets {
            Some(t) => self.read_graphs(t, None)?,
            None => (Vec::new(), Vec::new()),
        };
        if expected
            .as_ref()
            .is_some_and(|v| v.iter().ne(instances.iter().map(|i| &i.handle)))
        {
            return fail(
                "stale",
                "Resolve the original elements on the current placements before intersecting.",
            );
        }
        let items = self
            .intersections
            .run(&instances, &definitions, pairs, self.unit)?;
        Ok(Outcome::ElementIntersections {
            targets: instances.into_iter().map(|i| i.handle).collect(),
            items,
        })
    }

    pub(super) fn intersect_planes(
        &mut self,
        targets: PreviewTargets,
        planes: Vec<CutPlane>,
        tolerance: Option<f64>,
        output: formo_api::PlaneOutput,
    ) -> Result<Outcome> {
        let tolerance_m = tolerance.map_or(1e-9, |v| v * self.scale);
        self.sections
            .reserve(targets.requested_count(), planes.len(), tolerance_m)?;
        let (instances, definitions) = self.read_graphs(targets, None)?;
        let items = self
            .sections
            .cut(&instances, &definitions, planes, self.scale, tolerance_m)?;
        let targets = instances.into_iter().map(|i| i.handle).collect();
        Ok(match output {
            formo_api::PlaneOutput::Graph => Outcome::PlaneSections {
                targets,
                tolerance_m,
                items,
            },
            formo_api::PlaneOutput::Measures => Outcome::PlaneMeasures {
                targets,
                tolerance_m,
                items: items.into_iter().map(Into::into).collect(),
            },
        })
    }

    pub(super) fn read_meshes(
        &mut self,
        targets: PreviewTargets,
        with_attributes: bool,
    ) -> Result<Outcome> {
        let mut attributes = Vec::new();
        let (instances, definitions) =
            self.read_graphs(targets, with_attributes.then_some(&mut attributes))?;
        Ok(Outcome::Meshes {
            instances,
            definitions,
            attributes,
        })
    }

    pub(super) fn read_graphs(
        &mut self,
        targets: PreviewTargets,
        mut properties: Option<&mut Vec<formo_api::MeshAttributes>>,
    ) -> Result<(Vec<MeshInstance>, Vec<MeshTopology>)> {
        self.project_graphs(targets, |batch, owner| {
            let mesh = batch.read_definition(owner)?;
            if let Some(tables) = properties.as_mut() {
                tables.push(batch.read_properties(owner, &mesh.graph, None)?);
            }
            Ok((mesh.stamp(), mesh.graph))
        })
    }

    pub(super) fn read_mesh_attributes(&mut self, targets: PreviewTargets) -> Result<Outcome> {
        let (instances, definitions) = self.project_graphs(targets, |batch, owner| {
            // Check the original graph, budget and lineage before releasing
            // its vertices and rings. Keep flags even on unpainted edges.
            let mesh = batch.read_definition(owner)?;
            let attributes = batch.read_properties(owner, &mesh.graph, None)?;
            Ok((
                mesh.stamp(),
                formo_api::MeshProperties {
                    edge_count: mesh.graph.edges.len(),
                    face_count: mesh.graph.faces.len(),
                    soft: mesh.graph.soft,
                    hidden: mesh.graph.hidden,
                    curved: mesh.graph.curved,
                    attributes,
                },
            ))
        })?;
        Ok(Outcome::MeshProperties {
            instances,
            definitions,
        })
    }

    pub(super) fn inspect_skin(&mut self, targets: PreviewTargets) -> Result<Outcome> {
        let (instances, definitions) = self.project_graphs(targets, |batch, owner| {
            let (source, staged) = batch.graph_source(owner);
            let mut remaining = batch.topology_left;
            let result = match staged {
                Some(mesh) => {
                    topology::diagnose(topology::Snapshot::new(mesh)?, Vec::new(), &mut remaining)?
                }
                None => batch.host.inspect_skin(
                    source,
                    batch.member_meshes.get(source),
                    &mut remaining,
                )?,
            };
            batch.topology_left = remaining;
            Ok(result)
        })?;
        Ok(Outcome::Skin {
            instances,
            definitions,
        })
    }

    // Scope and stamp instances exactly as for read_meshes. A compact
    // projection can release each graph before requesting the next one.
    fn project_graphs<T>(
        &mut self,
        targets: PreviewTargets,
        mut project: impl FnMut(&mut Self, &str) -> Result<(String, T)>,
    ) -> Result<(Vec<MeshInstance>, Vec<T>)> {
        if !(1..=MAX_ANALYSES).contains(&targets.requested_count()) {
            return fail("limit", "Read 1 to 64 leaf placements.");
        }
        let mut definitions = Vec::new();
        let mut indices = HashMap::<String, (usize, String)>::new();
        let instances = self.map_occurrences(
            targets,
            "Select each mesh placement once.",
            |batch, mut object: Object, path| {
                let owner = batch.reserve_leaf(&object)?;
                let (definition, stamp) = if let Some(row) = indices.get(owner) {
                    row.clone()
                } else {
                    let (stamp, value) = project(batch, owner)?;
                    let row = (definitions.len(), stamp);
                    indices.insert(owner.to_owned(), row.clone());
                    definitions.push(value);
                    row
                };
                let nested = path.is_some();
                let handle =
                    topology::handle(&batch.host.context().namespace, &object, path, stamp);
                // Embedded member handles are private to this batch. They must
                // never be presented as editable top-level prototype IDs.
                if nested {
                    object.prototype_id = None;
                }
                Ok(MeshInstance {
                    handle,
                    definition,
                    axes: Orientation::from(&object).rows(),
                    object,
                })
            },
        )?;
        Ok((instances, definitions))
    }
}
