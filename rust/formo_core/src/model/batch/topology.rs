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

    fn selected_mesh(
        &mut self,
        target: Target,
        expected: Option<MeshHandle>,
        elements: &[Element],
        into_component: bool,
    ) -> Result<(Object, super::Mesh, bool, Vec<u8>)> {
        let Some(expected) = expected else {
            return fail("conflict", "Supply the original mesh handle.");
        };
        let object = self.writable(target)?;
        if object.child_count != 0 || object.prototype_id.is_some() || object.translation.is_none()
        {
            return fail("placement", "Copy from an independent editable leaf.");
        }
        let Some(mesh) = self
            .host
            .copy_leaf_mesh(&object, self.staged_mesh(&object.id))?
        else {
            return fail("placement", "Use an independent leaf.");
        };
        if into_component && !mesh.is_explicit() {
            // A full selection bypasses the usual partial erase below.
            topology::check_source(
                &formo_api::TopologyEdit::EraseElements {
                    elements: Vec::new(),
                    keep_shared: true,
                },
                false,
                &topology::Snapshot::new(&mesh)?.graph,
                false,
            )?;
        }
        let all = mesh.local();
        let (subset, slots) = self
            .selection_subset(&object, mesh, None, &expected, elements)?
            .ok_or_else(|| formo_api::Failure::new("selection", "Missing selection."))?;
        // The filter has already rejected duplicates and invalid indices.
        // A selected face alone does not imply selection of its perimeter.
        let whole = elements
            .iter()
            .filter(|e| e.kind == formo_api::ElementKind::Edge)
            .count()
            == all.edges
            && elements
                .iter()
                .filter(|e| e.kind == formo_api::ElementKind::Face)
                .count()
                == all.faces;
        Ok((object, subset, whole, slots))
    }

    // A complete nested member can move intact. A single face without
    // its explicitly selected boundary must leave those edges behind.
    pub(super) fn selection_subset(
        &mut self,
        object: &Object,
        mesh: super::Mesh,
        path: Option<Vec<String>>,
        expected: &MeshHandle,
        elements: &[Element],
    ) -> Result<Option<(super::Mesh, Vec<u8>)>> {
        self.filter_selection(
            mesh,
            elements,
            path.is_some(),
            Some((object, path, expected)),
        )
    }

    // The desktop already checked its immutable source revision and resolved
    // the leaf in that document. Recipes additionally bind a public handle.
    pub(in crate::model) fn filter_selection(
        &mut self,
        mesh: super::Mesh,
        elements: &[Element],
        retain_member: bool,
        binding: Option<(&Object, Option<Vec<String>>, &MeshHandle)>,
    ) -> Result<Option<(super::Mesh, Vec<u8>)>> {
        use crate::model::Mesh;
        self.check_mesh_labels(&mesh)?;
        let mut snapshot = topology::Snapshot::new(&mesh)?;
        topology::charge(&snapshot.graph, &mut self.topology_left)?;
        if binding.is_some_and(|(object, path, expected)| {
            topology::handle(
                &self.host.context().namespace,
                object,
                path,
                snapshot.stamp(),
            ) != *expected
        }) {
            return fail("conflict", "Select elements again on the current mesh.");
        }
        let mut attrs = mesh.attributes().cloned().unwrap_or_default();
        let removed = topology::subset::filter(
            &mut snapshot.graph,
            &mut attrs,
            elements,
            topology::subset::Mode::Copy,
        )?;
        if retain_member
            && removed.is_empty()
            && elements
                .iter()
                .filter(|e| e.kind == formo_api::ElementKind::Edge)
                .count()
                == snapshot.graph.edges.len()
        {
            return Ok(None);
        }
        // A complete compact source retains its analytic authoring record.
        // Explicit meshes can also yield whole ordered runs and face loops.
        let mut slots = Vec::new();
        let mut subset = if mesh.has_rims() && removed.is_empty() {
            slots.extend(1..=mesh.curve_count());
            mesh
        } else if let Some(radial) = mesh.radial().filter(|r| {
            r.height == 0.
                && r.smooth
                && snapshot.graph.faces.is_empty()
                && snapshot.graph.edges.len() == r.sides as usize
        }) {
            // A selected circumference is a closed wire, never a filled copy.
            slots.push(1);
            topology::copied_circle(snapshot.graph, radial)?
        } else if let Some(roles) = mesh.wire_roles() {
            topology::copied_wire(snapshot.graph, roles, &removed, Some(&mesh), &mut slots)?
        } else if mesh.has_rims() {
            return fail("curve", "Copy the complete curve and any incident faces.");
        } else {
            Mesh::explicit(snapshot.graph, 1., &mut Vec::new())?
        };
        let local = subset.local();
        self.charge_copies(&local, 1)?;
        // Filtering only compacts original rows. Coordinates and local texture axes are unchanged.
        let cost = attributes::check_mapped(&attrs, local.edges, local.faces)?;
        attributes::charge(&mut self.attribute_bytes, cost)?;
        self.patch
            .attribute_topics
            .include(attributes::Topics::between(None, &attrs));
        subset.set_attributes(attrs);
        Ok(Some((subset, slots)))
    }

    pub(in crate::model) fn piece_graph(&mut self, mesh: &super::Mesh) -> Result<MeshTopology> {
        self.check_mesh_labels(mesh)?;
        let graph = topology::local(mesh)?;
        topology::charge(&graph, &mut self.topology_left)?;
        Ok(graph)
    }

    pub(in crate::model) fn extract_piece(
        &mut self,
        mesh: &super::Mesh,
        graph: &MeshTopology,
        part: &[Element],
    ) -> Result<(super::Mesh, Vec<u8>)> {
        if mesh.has_rims() || !graph.curved.is_empty() {
            return self
                .filter_selection(mesh.clone(), part, false, None)?
                .ok_or_else(crate::model::hierarchy::missing);
        }
        let (rows, attrs) = topology::pieces::gather(graph, mesh.attributes(), part)?;
        topology::charge(&rows, &mut self.topology_left)?;
        let cost = attributes::check_mapped(&attrs, rows.edges.len(), rows.faces.len())?;
        attributes::charge(&mut self.attribute_bytes, cost)?;
        let mut piece = super::Mesh::explicit(rows, 1., &mut Vec::new())?;
        self.patch
            .attribute_topics
            .include(attributes::Topics::between(None, &attrs));
        piece.set_attributes(attrs);
        Ok((piece, Vec::new()))
    }

    pub(in crate::model) fn join_skins(
        &mut self,
        root: &Object,
        parts: Vec<(Object, super::Mesh)>,
    ) -> Result<super::Mesh> {
        let library = self
            .host
            .textures()
            .ok_or_else(|| formo_api::Failure::new("scope", "Use the native document."))?;
        let mesh = topology::join::component(
            root,
            None,
            parts,
            library,
            &self.host.context().namespace,
            (&mut self.topology_left, &mut self.attribute_bytes),
            self.control,
        )?;
        if let Some(attrs) = mesh.attributes() {
            self.patch
                .attribute_topics
                .include(attributes::Topics::between(None, attrs));
        }
        Ok(mesh)
    }

    fn remember_root_parts(&mut self, id: String, elements: Vec<Element>) {
        std::sync::Arc::make_mut(self.patch.regroup_parts.get_or_insert_with(Default::default))
            .insert(id, elements);
    }

    pub(super) fn copy_elements(
        &mut self,
        target: Target,
        expected: Option<MeshHandle>,
        elements: Vec<Element>,
        alias: Option<String>,
    ) -> Result<Outcome> {
        let (mut object, mesh, _, _) = self.selected_mesh(target, expected, &elements, false)?;
        let id = self.new_root_id(alias)?;
        if self.remember_component_parts {
            if let Some(book) = self.host.scenes() {
                self.patch.scenes = book.component_visibility(&[&object.id], &id, self.control)?;
            }
            self.remember_root_parts(object.id, elements);
        }
        object.id = id;
        Ok(self.insert_placement(object, Some(mesh))?.outcome())
    }

    pub(super) fn component_elements(
        &mut self,
        label: String,
        selections: Vec<formo_api::ElementSelection>,
    ) -> Result<Outcome> {
        use crate::model::geometry::{placed, precise_point};
        use formo_api::{Step, TopologyEdit};
        if !(2..=formo_api::MAX_GROUP_MEMBERS).contains(&selections.len()) {
            return fail(
                "selection",
                "Pick geometry in two or more independent meshes.",
            );
        }
        let mut seen = std::collections::HashSet::new();
        let mut whole = Vec::new();
        let mut parts = Vec::with_capacity(selections.len());
        let mut corner = [f64::INFINITY; 3];
        for part in selections {
            self.control.check()?;
            if !seen.insert(part.id.clone()) {
                return fail("selection", "Select each source only once.");
            }
            let target = Target::Id {
                id: part.id.clone(),
            };
            let (object, mesh, complete, _) =
                self.selected_mesh(target.clone(), part.expected.clone(), &part.elements, true)?;
            if mesh.has_rims() || object.drawing_axes.is_some() || object.scale_factors.is_some() {
                return fail(
                    "protected",
                    "Keep curve sources and custom placement controls in separate groups.",
                );
            }
            let bounds = placed(
                mesh.extent(),
                object.translation.unwrap(),
                Orientation::from(&object),
            )?
            .bounds;
            for i in 0..3 {
                corner[i] = corner[i].min(bounds[0][i]);
            }
            // Even an absorbed root was picked as rows. Undo must not
            // promote it to an object selection or add implicit face edges.
            if complete {
                if self.remember_component_parts {
                    self.remember_root_parts(part.id.clone(), part.elements);
                }
                whole.push(part.id);
            } else {
                if self.remember_component_parts {
                    self.remember_root_parts(part.id, part.elements.clone());
                }
                self.step(
                    Step::EditTopology {
                        target,
                        expected: part.expected,
                        scope: None,
                        edit: TopologyEdit::EraseElements {
                            elements: part.elements,
                            keep_shared: true,
                        },
                    },
                    None,
                )?;
            }
            parts.push((object, mesh));
        }
        let alias = "component".to_owned();
        let id = self.new_root_id(Some(alias.clone()))?;
        if let Some(book) = self.host.scenes() {
            let sources = parts.iter().map(|(o, _)| o.id.as_str()).collect::<Vec<_>>();
            self.patch.scenes = book.component_visibility(&sources, &id, self.control)?;
        }
        let mut root = self.placement_record(id, Some(label), [0.; 3], "", None)?;
        root.translation = Some(precise_point(
            corner,
            "Move the component closer to the origin.",
        )?);
        root.layer.clone_from(&parts[0].0.layer);
        root.mirrored = parts[0].0.mirrored;
        if parts.iter().any(|(o, _)| o.layer != root.layer) {
            return fail(
                "layer",
                "Keep objects on different placement layers in separate groups.",
            );
        }
        let library = self
            .host
            .textures()
            .ok_or_else(|| formo_api::Failure::new("scope", "Use the native document."))?;
        let mesh = topology::join::component(
            &root,
            None,
            parts,
            library,
            &self.host.context().namespace,
            (&mut self.topology_left, &mut self.attribute_bytes),
            self.control,
        )?;
        if !whole.is_empty() {
            let absorbed = self
                .host
                .plan_removal(whole, None, None, |m| self.check_mesh_labels(m))?;
            self.patch.attribute_topics.include(absorbed.topics);
            self.patch.joined = Some(Box::new(absorbed));
        }
        self.insert_placement(root, Some(mesh))?;
        self.step(
            Step::MakeComponent {
                target: Target::Ref { alias },
            },
            None,
        )
    }

    pub(super) fn group_elements(
        &mut self,
        name: String,
        whole: Vec<String>,
        selections: Vec<formo_api::ElementSelection>,
    ) -> Result<Outcome> {
        use crate::model::{geometry::placed, hierarchy::Container, Creation};

        let mut children = Vec::with_capacity(selections.len());
        for part in selections {
            self.control.check()?;
            let (mut object, mesh, _, slots) = self.selected_mesh(
                Target::Id { id: part.id },
                part.expected,
                &part.elements,
                false,
            )?;
            if self.regroup_containers {
                // The extracted member gets a new UID. A scene that masks the
                // original object would otherwise reveal just the moved part.
                if self.host.scenes().is_some_and(|book| {
                    book.views.iter().any(|view| view.hidden(&object))
                }) {
                    return fail("placement", "Keep the original object hidden in its saved scenes.");
                }
                self.remember_root_parts(object.id.clone(), part.elements);
            }
            let child = self.child_id()?;
            if H::CURVE_BINDINGS && !slots.is_empty() {
                self.patch
                    .curve_groups
                    .push((object.id, child.clone(), slots));
            }
            object.id = child;
            placed(mesh.extent(), object.translation.unwrap(), (&object).into())?;
            children.push(Creation {
                object,
                mesh: Some(mesh),
                container: None,
            });
        }
        if !whole.is_empty() {
            return self.group_with_parts(whole, name, children);
        }
        let id = self.new_root_id(None)?;
        let mut root = self.placement_record(id, Some(name), [0.; 3], "", None)?;
        root.child_count = children.len();
        Ok(self
            .add_root(Creation {
                object: root,
                mesh: None,
                container: Some(Box::new(Container {
                    terrain: None,
                    text: None,
                    source: None,
                    children,
                })),
            })
            .outcome())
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
        // On an explicit segmented arc, use the same original supports
        // to recover the pull axis as the transaction. The handle above
        // still covers the complete, unmodified definition.
        let mut mesh = mesh;
        if mesh.segmented {
            mesh.graph.curved.clear();
        }
        let probe = topology::pull_target(&mesh.graph, face, axis_only)?;
        let (axis,travel) = Orientation::from(&object).linear().axis_travel(probe.axis);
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
        if let Some(end) = &mut stop {
            end.depth_m *= travel;
            end.through_only |= mesh.circular_panel == Some(face);
        }
        for level in &mut levels { level.distance_m*=travel; }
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
                frame: Orientation::from(&object).linear(),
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
                    axes: Orientation::from(&object).linear(),
                    object,
                })
            },
        )?;
        Ok((instances, definitions))
    }
}
