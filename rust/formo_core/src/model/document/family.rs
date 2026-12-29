// SPDX-License-Identifier: GPL-3.0-or-later
//! The desktop can confirm a complete set of occurrences, including nested
//! ones. Ordinary definition commands still count only top-level objects.
use super::{fail, Creation, Document, Host, Patch, Result};
use crate::model::{hierarchy::Pose, Access, GestureMode, Mesh, RequestControl};
use formo_api::{
    Action, ComponentScope, EventEntry, EventOrigin, EventSource, Failure, Object, Reply, Request,
    Step, Target, DEFAULT_LAYER,
};

/// Store stable IDs for history and anchor transfer, never draw indices.
#[derive(Clone, Debug)]
pub(in crate::model) struct FamilyLink {
    pub visible: Option<String>,
    pub embedded: String,
    anchor: Vec<String>,
    pub members: Vec<String>,
}

impl FamilyLink {
    pub fn key(&self) -> &str {
        self.visible.as_deref().unwrap_or(&self.embedded)
    }
}

pub(in crate::model) struct Family {
    pub link: FamilyLink,
    pub picked: Object,
    pub path: Vec<String>,
    pub mesh: Mesh,
    pub roots: Vec<String>,
    pub poses: Vec<Pose>,
    pub has_owner_paint: bool,
    max_depth: usize,
}

fn conflict() -> Failure {
    Failure::new(
        "definition_conflict",
        "Reopen the component and check all its occurrences.",
    )
}

impl Document {
    pub(super) fn family_mode(&self, steps: &[Step]) -> GestureMode<'static> {
        if let [Step::EditTopology {
            target,
            scope: Some(ComponentScope::Definition { .. }),
            ..
        }] = steps
        {
            let nested = match target {
                Target::Member { .. } => true,
                Target::Id { id } => self
                    .index
                    .get(id)
                    .and_then(|&i| self.objects[i].source_id())
                    .is_some_and(|owner| self.shared.contains_key(owner)),
                _ => false,
            };
            if nested {
                return GestureMode::Family;
            }
        }
        GestureMode::Normal
    }

    /// One native edit inside the indicated open occurrence. The expected
    /// count here includes every occurrence, not only addressable roots.
    pub fn execute_family_gesture(
        &mut self,
        access: Access,
        path: &[String],
        request: Request,
    ) -> Reply {
        if request.action != Action::Apply
            || path.is_empty()
            || !matches!(request.steps.as_slice(),[Step::EditTopology{
                scope:Some(ComponentScope::Definition{expected:1..=8192}),
                expected:Some(h),..
            }] if h.path==path)
        {
            return self.ctx.reply().failed(conflict());
        }
        let drawing = super::redraw::family_profile(&request);
        let mode = self.family_mode(&request.steps);
        let series = super::array::sources(&request.steps);
        let reply = crate::model::dispatch_with(
            self,
            access,
            request,
            EventOrigin::Model,
            &RequestControl::default(),
            &EventSource {
                entry: EventEntry::Workbench,
                plugin_command: None,
            },
            mode,
            |_, _, _| Ok(false),
        )
        .unwrap_or_else(|e| self.ctx.reply().failed(e));
        if !reply.events.is_empty() {
            if let Some(step) = drawing {
                self.undo.back_mut().expect("committed definition edit").drawing = Some(step);
            }
            if let Some(series) = series {
                self.remember_copies(series);
            }
        }
        reply
    }

    /// Freeze the selected parts in this occurrence's world frame, even
    /// when all instances live in independent groups.
    pub fn capture_family_geometry(
        &self,
        base: &str,
        path: &[String],
        expected: usize,
        elements: &[formo_api::Element],
    ) -> Result<super::clipboard::GeometryClip> {
        if base != self.ctx.revision() {
            return fail("conflict", "Select geometry in the current revision.");
        }
        if elements.is_empty() || !(1..=8192).contains(&expected) {
            return Err(conflict());
        }
        let target = match path {
            [id] => {
                let row = self.root_group(id)?;
                if !row
                    .source_id()
                    .is_some_and(|owner| self.shared.contains_key(owner))
                {
                    return self.capture_component_geometry(base, id, expected, elements);
                }
                Target::Id { id: id.clone() }
            }
            [id, tail @ ..] => Target::Member {
                root_id: id.clone(),
                path: tail.to_vec(),
            },
            [] => return Err(conflict()),
        };
        let family = self.resolve_family(&target, expected)?;
        let control = RequestControl::default();
        let mut batch = crate::model::batch::Batch::new(self, formo_api::Unit::M, true, &control);
        let row = batch.capture_family_parts(family.picked, family.mesh, elements)?;
        self.freeze_geometry(vec![row])
    }

    /// Read-only preflight of a local group inside a shared leaf.
    /// Success proves a mesh split only. It does not authorize an edit or
    /// convert leaf occurrences into independently editable containers.
    pub fn check_family_group(
        &self,
        base: &str,
        path: &[String],
        expected: usize,
        handle: &formo_api::MeshHandle,
        elements: &[formo_api::Element],
    ) -> Result<()> {
        use crate::model::{batch::Batch, data, hierarchy::MAX_DEPTH};
        if base != self.ctx.revision() || path != handle.path || path.is_empty() {
            return fail("conflict", "Read the selected component again.");
        }
        if elements.is_empty() || !(1..=8192).contains(&expected) {
            return Err(conflict());
        }
        let target = handle.target()?;
        let control = RequestControl::default();
        let mut batch = Batch::new(self, formo_api::Unit::M, true, &control);
        let picked = self.root_group(&path[0])?;
        let mut nested_members = Vec::new();
        let (object, mesh, roots, poses, painted) = if path.len() == 1
            && !picked
                .source_id()
                .is_some_and(|id| self.shared.contains_key(id))
        {
            let members = batch.writable_family(target, expected)?;
            let mesh = self.local_mesh(&members[0].id)?.clone();
            let painted = members.iter().any(|m| m.material.is_some());
            let mut roots = Vec::with_capacity(expected);
            let mut poses = Vec::with_capacity(expected);
            for item in members {
                poses.push(self.root_group(&item.id)?.pose());
                roots.push(item.id);
            }
            (picked.object.clone(), mesh, roots, poses, painted)
        } else {
            let family = self.resolve_family(&target, expected)?;
            // A new group plus its content must fit under the deepest
            // occurrence, even when the user picked a top-level peer.
            if family.max_depth + 2 > MAX_DEPTH {
                return fail("limit", "Reduce the group nesting depth.");
            }
            nested_members = family.link.members;
            (
                family.picked,
                family.mesh,
                family.roots,
                family.poses,
                family.has_owner_paint,
            )
        };
        if !self.plugin_data.is_empty() || !self.dimensions.is_empty() {
            let mut affected = roots.iter().map(String::as_str).collect();
            data::check_relocation(self, &self.plugin_data, &affected)?;
            if !self.dimensions.is_empty() {
                // Each dimension endpoint identifies one mesh. Keep the
                // affected roots and all nested peers, including families
                // with no top-level instance. A sibling can share a parent
                // path while binding a different mesh. visit_family has
                // already ruled out ancestors with geometry of their own.
                affected.extend(nested_members.iter().map(String::as_str));
                if self
                    .dimensions
                    .iter()
                    .flat_map(|d| d.anchor_leaf_ids())
                    .any(|id| affected.contains(id))
                {
                    return fail(
                        "dimension_in_use",
                        "Keep dimensioned component geometry in place.",
                    );
                }
            }
        }
        batch
            .split_family_group(&object, mesh, &poses, painted, handle, elements)
            .map(drop)
    }

    pub(super) fn resolve_family(&self, target: &Target, expected: usize) -> Result<Family> {
        let (root, tail) = match target {
            Target::Id { id } => (id, &[][..]),
            Target::Member { root_id, path }
                if !path.is_empty() && path.len() <= crate::model::hierarchy::MAX_DEPTH =>
            {
                (root_id, path.as_slice())
            }
            _ => return Err(conflict()),
        };
        let mut item = self.root_group(root)?;
        for id in tail {
            item = item
                .children()
                .iter()
                .find(|r| &r.object.id == id)
                .ok_or_else(conflict)?;
        }
        let source = item.source_id().ok_or_else(conflict)?;
        let embedded = if tail.is_empty() {
            self.shared.get(source).ok_or_else(conflict)?.id.as_str()
        } else {
            source
        };
        let mut plan = self.inspect_family(item, embedded, Some(expected), &mut 65_536)?;
        plan.path = std::iter::once(root.clone())
            .chain(tail.iter().cloned())
            .collect();
        Ok(plan)
    }

    pub(super) fn embedded_copy_link(
        &self,
        id: &str,
        left: &std::cell::Cell<usize>,
    ) -> Result<Option<crate::model::hierarchy::CopyLink>> {
        use crate::model::hierarchy::{walk, CopyLink, Embedded};
        if self.index.contains_key(id) {
            return Ok(None);
        }
        // The first nested placement can change when pasting into an earlier
        // parent. Follow the captured placement, never a saved draw index.
        let mut budget = left.get();
        for row in walk(&self.objects) {
            budget = budget
                .checked_sub(1)
                .ok_or_else(|| Failure::new("limit", "Reduce the number of placements."))?;
            if row.object.id != id {
                continue;
            }
            let source = row.source_id().ok_or_else(conflict)?;
            let plan = self.inspect_family(row, source, None, &mut budget)?;
            left.set(budget);
            return Ok(Some(CopyLink {
                anchor: Embedded {
                    id: source.into(),
                    root: plan.link.anchor[0].clone(),
                    original: source.into(),
                },
                visible: plan.link.visible,
                source: row.object.clone(),
                mesh: plan.mesh,
            }));
        }
        Err(conflict())
    }

    /// A whole nested occurrence can change pose or gain an identity
    /// wrapper without modifying its definition. Recheck every peer once
    /// per immutable transaction input, including other roots and ancestors.
    pub(super) fn check_occurrence(
        &self,
        row: &Creation,
        world: Pose,
        checked: &mut std::collections::HashSet<String>,
        remaining: &mut usize,
    ) -> Result<&Mesh> {
        let source = row.source_id().ok_or_else(conflict)?;
        if checked.insert(source.to_owned()) {
            self.inspect_family(row, source, None, remaining)?;
        }
        self.check_occurrence_pose(row, world)
    }

    // The caller must also inspect the family on the original tree. A batch
    // of root lifts shares that check across all selected parents.
    pub(super) fn check_occurrence_pose(&self, row: &Creation, world: Pose) -> Result<&Mesh> {
        let source = row.source_id().ok_or_else(conflict)?;
        let stored = self.nested.get(source).ok_or_else(conflict)?;
        if !self.editable_leaf(&row.object, &stored.mesh) {
            return fail(
                "locked",
                "Keep hidden and locked instance geometry in place.",
            );
        }
        world.placed(stored.mesh.extent())?;
        if stored.mesh.radial().is_some() {
            stored.mesh.verify_radial(world.origin, world.orientation)?;
        }
        Ok(&stored.mesh)
    }

    pub(super) fn inspect_family(
        &self,
        item: &Creation,
        embedded: &str,
        expected: Option<usize>,
        left: &mut usize,
    ) -> Result<Family> {
        let stored = self.nested.get(embedded).ok_or_else(conflict)?;
        if let Some(owner) = &stored.visible {
            if self
                .shared
                .get(owner)
                .is_none_or(|link| link.id != embedded)
                || !stored.mesh.same_snapshot(self.local_mesh(owner)?)
            {
                return Err(conflict());
            }
        }
        let mut plan = Family {
            link: FamilyLink {
                visible: stored.visible.clone(),
                embedded: embedded.into(),
                anchor: Vec::new(),
                members: Vec::new(),
            },
            picked: item.object.clone(),
            path: Vec::new(),
            mesh: stored.mesh.clone(),
            roots: Vec::new(),
            poses: Vec::new(),
            has_owner_paint: false,
            max_depth: 0,
        };
        let mut stack = Vec::new();
        for row in &self.objects {
            let prior = plan.poses.len();
            self.visit_family(row, &mut stack, &mut plan, left, expected.unwrap_or(8192))?;
            if prior != plan.poses.len() {
                plan.roots.push(row.object.id.clone());
            }
        }
        if expected.is_some_and(|n| plan.poses.len() != n) || plan.link.anchor.is_empty() {
            return Err(conflict());
        }
        Ok(plan)
    }

    fn visit_family<'a>(
        &self,
        row: &'a Creation,
        stack: &mut Vec<&'a Creation>,
        plan: &mut Family,
        left: &mut usize,
        expected: usize,
    ) -> Result<()> {
        *left = left
            .checked_sub(1)
            .ok_or_else(|| Failure::new("limit", "Check at most 65536 placements."))?;
        let top = stack.is_empty() && row.container.is_none();
        let source = if top {
            plan.link.visible.as_deref()
        } else {
            Some(plan.link.embedded.as_str())
        };
        if source.is_some() && row.source_id() == source {
            if row.container.is_some() || plan.poses.len() >= expected {
                return Err(conflict());
            }
            let mut world = Pose::default();
            for node in stack.iter().copied().chain(std::iter::once(row)) {
                let obj = &node.object;
                plan.has_owner_paint |= obj.material.is_some();
                if !obj.editable
                    || obj.locked
                    || obj.hidden
                    || self
                        .ctx
                        .blocked_layers
                        .contains(obj.layer.as_deref().unwrap_or(DEFAULT_LAYER))
                {
                    return fail("locked", "An instance or its parent is locked or hidden.");
                }
                if let Some(group) = &node.container {
                    if node.mesh.is_some()
                        || group.source.is_some()
                        || group.terrain.is_some()
                        || group.text.is_some()
                    {
                        return Err(conflict());
                    }
                }
                world = world.child(node.pose())?;
            }
            if !top {
                plan.link.members.push(row.object.id.clone());
                if row.object.id == plan.link.embedded {
                    if !row
                        .mesh
                        .as_ref()
                        .is_some_and(|m| m.same_snapshot(&plan.mesh))
                    {
                        return Err(conflict());
                    }
                    plan.link.anchor = stack
                        .iter()
                        .map(|node| node.object.id.clone())
                        .chain(std::iter::once(row.object.id.clone()))
                        .collect();
                }
            }
            if row.object.id == plan.picked.id {
                plan.picked.translation = Some(world.origin);
                world.orientation.write(&mut plan.picked);
                if plan.picked.material.is_none() {
                    plan.picked.material = stack
                        .iter()
                        .rev()
                        .find_map(|node| node.object.material.clone());
                }
            }
            plan.max_depth = plan.max_depth.max(stack.len());
            plan.poses.push(world);
        }
        if !row.children().is_empty() {
            stack.push(row);
            for child in row.children() {
                self.visit_family(child, stack, plan, left, expected)?;
            }
            stack.pop();
        }
        Ok(())
    }

    pub(super) fn swap_family(&mut self, patch: &mut Patch) {
        let link = patch.family.as_ref().expect("resolved family");
        let mesh = patch
            .definitions
            .get_mut(link.key())
            .expect("one definition");
        let nested = self
            .nested
            .get_mut(&link.embedded)
            .expect("embedded handle");
        std::mem::swap(mesh, &mut nested.mesh);
        if let Some(id) = &link.visible {
            self.objects[self.index[id]].mesh = Some(nested.mesh.clone());
        }
        let mut anchor = &mut self.objects[self.index[&link.anchor[0]]];
        for id in &link.anchor[1..] {
            anchor = anchor
                .container
                .as_mut()
                .unwrap()
                .children
                .iter_mut()
                .find(|c| c.object.id == *id)
                .expect("verified family path");
        }
        anchor.mesh = Some(nested.mesh.clone());
    }
}

#[test]
fn family_group_split_keeps_the_seam_and_two_sided_paint_on_the_right_faces() {
    use crate::model::{batch::Batch, topology};
    use formo_api::{Element, ElementKind};
    let mut d = Document::default();
    let request = serde_json::json!({"version":1,"unit":"mm","action":"apply","base":d.status().revision,
    "steps":[
        {"op":"define_material","name":"Front","rgb":[220,160,30]},
        {"op":"define_material","name":"Back","rgb":[40,90,160]},
        {"op":"build_mesh","as":"panel","mesh":{
            "points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0]],
            "edges":[[0,1],[1,2],[2,3],[3,0],[0,2]],
            "faces":[[[0,1,2]],[[0,2,3]]]},
         "attributes":{"faces":[
             {"face":0,"material":"Front","back_material":"Back"},
             {"face":1,"material":"Back","back_material":"Front"}]}},
        {"op":"make_component","target":{"ref":"panel"}},
        {"op":"instance","target":{"ref":"panel"},"origin":[2000,0,0]}
    ]});
    let reply = d.execute_json(Access::OWNER, &serde_json::to_vec(&request).unwrap());
    assert!(reply.ok, "{reply:?}");
    let mesh = d.objects[0].mesh.as_ref().unwrap();
    let picked = &d.objects[1].object;
    let stamp = topology::Snapshot::new(mesh).unwrap().stamp();
    let handle = topology::handle(&d.ctx.namespace, picked, None, stamp);
    let control = RequestControl::default();
    let mut batch = Batch::new(&d, formo_api::Unit::M, true, &control);
    let poses = [d.objects[0].pose(), d.objects[1].pose()];
    let mut elements = vec![Element {
        kind: ElementKind::Face,
        index: 0,
    }];
    // Include the diagonal, which must remain on the second triangle too.
    elements.extend([0, 1, 4].map(|index| Element {
        kind: ElementKind::Edge,
        index,
    }));
    let (selected, other) = batch
        .split_family_group(picked, mesh.clone(), &poses, false, &handle, &elements)
        .unwrap();
    for (part, front, back) in [
        (selected, "Front", "Back"),
        (other.unwrap(), "Back", "Front"),
    ] {
        let graph = topology::Snapshot::new(&part).unwrap().graph;
        assert_eq!(
            (graph.points.len(), graph.edges.len(), graph.faces.len()),
            (3, 3, 1)
        );
        assert!(graph.edges.iter().any(|&[a, b]| {
            let edge = [graph.points[a], graph.points[b]];
            edge.contains(&[0., 0., 0.]) && edge.contains(&[1., 1., 0.])
        }));
        let attrs = part.attributes().unwrap();
        assert_eq!(attrs.faces.len(), 1);
        let face = &attrs.faces[0];
        assert_eq!(face.face, 0);
        assert_eq!(face.material.as_deref(), Some(front));
        assert_eq!(face.back_material.as_deref(), Some(back));
    }
    assert_eq!(mesh.local().faces, 2);
}
