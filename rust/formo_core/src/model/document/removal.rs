// SPDX-License-Identifier: GPL-3.0-or-later
//! Explicit top-level removal, independent of viewport selection and undo of creation.
use super::super::hierarchy::{walk, Embedded, Mount, MountKind};
use super::super::{attributes::Topics, data, dimensions, Mesh};
use super::{fail, slots::Slots, Creation, Document, Result};
use std::collections::{HashMap, HashSet};

/// The original review identifies which rows the user picked, even when
/// erasing a single seam heals both incident faces. Retain no mesh data.
#[derive(Clone, Debug, Default)]
pub(in crate::model) struct ErasedSelection {
    path: Vec<String>,
    whole: Vec<String>,
    parts: std::collections::BTreeMap<String, Vec<formo_api::Element>>,
    guides: Vec<usize>,
    dimensions: Vec<usize>,
    labels: Vec<usize>,
}

impl ErasedSelection {
    const MAX_ROWS: usize = 131_072;

    // Only direct picks count. Descendants reviewed for safety are not selected.
    fn whole_objects(path: &[String], ids: &[String]) -> Box<Self> {
        Box::new(Self {
            path: path.to_vec(),
            whole: ids.to_vec(),
            ..Default::default()
        })
    }

    pub(in crate::model) fn capture(steps: &[formo_api::Step]) -> Option<Box<Self>> {
        use formo_api::{ComponentScope, DimensionEdit, LeaderEdit, Step, TopologyEdit};
        // Only remove_reviewed_selection binds a standalone root review.
        if matches!(steps, [Step::RemoveObjects { .. }]) {
            return None;
        }
        let mut picked = Self::default();
        let mut left = Self::MAX_ROWS;
        for step in steps {
            match step {
                Step::RemoveSelectedRoots { ids } | Step::RemoveObjects { ids } => {
                    picked.whole.clone_from(ids);
                }
                Step::RemoveGuides { indices } if indices.len() <= formo_api::MAX_REMOVALS => {
                    picked.guides.clone_from(indices);
                }
                Step::EditDimension {
                    edit: DimensionEdit::Remove { indices },
                } if indices.len() <= formo_api::MAX_REMOVALS => {
                    picked.dimensions.clone_from(indices);
                }
                Step::EditLeader {
                    edit: LeaderEdit::RemoveMany { indices },
                } if indices.len() <= formo_api::MAX_REMOVALS => {
                    picked.labels.clone_from(indices);
                }
                Step::EditLeader {
                    edit: LeaderEdit::Remove { index },
                } => picked.labels.push(*index),
                Step::EditTopology {
                    expected: Some(handle),
                    scope,
                    edit: TopologyEdit::EraseElements { elements, keep_shared: false },
                    ..
                } => {
                    left = left.checked_sub(elements.len())?;
                    let (id, parent) = handle.path.split_last()?;
                    let path = match scope {
                        None => parent,
                        Some(ComponentScope::Definition { .. }) => handle.path.as_slice(),
                        _ => return None,
                    };
                    if picked.parts.is_empty() {
                        picked.path = path.to_vec();
                    }
                    if picked.path != path || elements.is_empty() || picked.parts.contains_key(id) {
                        return None;
                    }
                    picked.parts.insert(id.clone(), elements.clone());
                }
                // Never restore a partial review of an unsupported operation.
                _ => return None,
            }
        }
        let global =
            !picked.guides.is_empty() || !picked.dimensions.is_empty() || !picked.labels.is_empty();
        // Global rows have no member occurrence. Never infer a scoped pick.
        if global && !picked.path.is_empty() {
            return None;
        }
        (global || !picked.parts.is_empty()).then(|| Box::new(picked))
    }
}

impl Document {
    /// Cut one reviewed loose pick. A selected corner travels with the clip
    /// and is restored on undo, but never erases its other incident edges.
    pub fn cut_reviewed_local_geometry(
        &mut self,
        access: crate::model::Access,
        mut request: formo_api::Request,
    ) -> formo_api::Reply {
        use formo_api::{
            Action, ElementKind, EventEntry, EventSource, Failure, Step, Target, TopologyEdit,
        };
        if !access.read || !access.write || !access.remove {
            return self.ctx.reply().failed(Failure::new(
                "permission",
                "Confirm the selected geometry before cutting.",
            ));
        }
        let invalid = || {
            self.ctx.reply().failed(Failure::new(
                "selection",
                "Review one partial selection with corners on the selected edges or faces.",
            ))
        };
        let [Step::EditTopology {
            target: Target::Id { id }, expected: Some(handle), scope: None,
            edit: TopologyEdit::EraseElements { elements, keep_shared: false },
        }] = request.steps.as_mut_slice() else {
            return invalid();
        };
        if request.action != Action::Apply || self.ctx.editing_group || request.base.is_none()
            || handle.path.as_slice() != std::slice::from_ref(id)
            || elements.len() > ErasedSelection::MAX_ROWS
            || !elements.iter().any(|e| e.kind == ElementKind::Vertex)
        {
            return invalid();
        }
        let mut pick = super::CopiedSelection::default();
        let original = std::mem::take(elements);
        elements.extend(original.iter().copied().filter(|e| e.kind != ElementKind::Vertex));
        if elements.is_empty() {
            return invalid();
        }
        pick.parts.insert(id.clone(), original);
        let control = crate::model::RequestControl::default();
        let source = EventSource { entry: EventEntry::Workbench, plugin_command: None };
        // Let the normal dispatcher report an already committed operation
        // before trying to resolve rows that may have since disappeared.
        if request.operation_id.as_deref()
            .is_some_and(|op| self.journal.operation_revision(op).is_some())
        {
            return self.execute_from(access, request, &control, &source);
        }
        if request.base.as_deref() != Some(self.ctx.revision().as_str()) {
            return self.ctx.reply().failed(Failure::new(
                "conflict",
                "Select geometry in the current revision.",
            ));
        }
        if let Err(error) = self.check_geometry_pick(&pick, None, None) {
            return self.ctx.reply().failed(error);
        }
        // Use the clipboard's own original-index filter, including inner
        // rings and the exact mesh handle. A complete member has a separate
        // removal review and must not be inferred from a local command.
        let Some(Creation { object, mesh: Some(mesh), .. }) =
            self.index.get(id.as_str()).and_then(|&index| self.objects.get(index))
        else {
            return invalid();
        };
        let mut batch = crate::model::batch::Batch::new(&*self, request.unit, true, &control);
        match batch.filter_selection(
            mesh.clone(), &pick.parts[id.as_str()], true, Some((object, None, handle)),
        ) {
            Ok(Some(_)) => {}
            Ok(None) => return invalid(),
            Err(error) => return self.ctx.reply().failed(error),
        }
        let reply = self.execute_from(access, request, &control, &source);
        if let [event] = reply.events.as_slice() {
            if self.live_history_entry(event).is_some() {
                let patch = &mut self.undo.back_mut().expect("committed cut").patch;
                if let Some(erased) = &mut patch.erased_selection {
                    erased.parts = pick.parts;
                }
            }
        }
        reply
    }

    /// A reviewed top-level Cut moves only geometry to the clipboard.
    /// Companion guides stay in the document and rejoin the selection on undo.
    pub fn cut_reviewed_geometry(
        &mut self,
        access: crate::model::Access,
        request: formo_api::Request,
        instances: &[String],
        retained_guides: Vec<usize>,
    ) -> formo_api::Reply {
        self.cut_reviewed_geometry_with_annotations(
            access,
            request,
            instances,
            retained_guides,
            Vec::new(),
            Vec::new(),
        )
    }

    /// A geometry cut never removes companion rows. Keep their original
    /// storage indices in the same history entry for selection on undo.
    pub fn cut_reviewed_geometry_with_annotations(
        &mut self,
        access: crate::model::Access,
        request: formo_api::Request,
        instances: &[String],
        retained_guides: Vec<usize>,
        retained_dimensions: Vec<usize>,
        retained_labels: Vec<usize>,
    ) -> formo_api::Reply {
        use formo_api::{Action, EventEntry, EventSource, Failure, Step, Target, TopologyEdit};
        if !access.read || !access.write || !access.remove {
            return self.ctx.reply().failed(Failure::new(
                "permission",
                "Confirm the selected geometry before cutting.",
            ));
        }
        let invalid = || {
            self.ctx.reply().failed(Failure::new(
                "invalid_request",
                "Review only top-level geometry and its companion rows.",
            ))
        };
        if request.action != Action::Apply
            || request.base.is_none()
            || self.ctx.editing_group
            || (retained_guides.is_empty()
                && retained_dimensions.is_empty()
                && retained_labels.is_empty())
            || request.steps.len() > formo_api::MAX_REMOVALS
        {
            return invalid();
        }
        let (has_roots, parts) = match request.steps.as_slice() {
            [Step::RemoveObjects { ids }] if ids.len() <= formo_api::MAX_REMOVALS => {
                (true, &[][..])
            }
            [Step::RemoveSelectedRoots { .. }, rest @ ..] if !rest.is_empty() => (true, rest),
            steps if !steps.is_empty() && instances.is_empty() => (false, steps),
            _ => return invalid(),
        };
        let mut count = 0usize;
        for step in parts {
            let Step::EditTopology {
                target: Target::Id { id }, expected: Some(handle), scope: None,
                edit: TopologyEdit::EraseElements { elements, keep_shared: false },
            } = step else {
                return invalid();
            };
            count = count.saturating_add(elements.len());
            if elements.is_empty() || count > ErasedSelection::MAX_ROWS
                || handle.path != std::slice::from_ref(id)
            {
                return invalid();
            }
        }
        if let Err(error) = self
            .check_retained_guides(&retained_guides)
            .and_then(|_| self.check_retained_annotations(&retained_dimensions, &retained_labels))
        {
            return self.ctx.reply().failed(error);
        }
        let reply = if has_roots {
            self.remove_reviewed_selection(access, request, instances)
        } else {
            self.execute_from(
                access, request, &crate::model::RequestControl::default(),
                &EventSource { entry: EventEntry::Workbench, plugin_command: None },
            )
        };
        if let [event] = reply.events.as_slice() {
            if self.live_history_entry(event).is_some() {
                let patch = &mut self.undo.back_mut().expect("committed cut").patch;
                if let Some(pick) = &mut patch.erased_selection {
                    pick.guides = retained_guides;
                    pick.dimensions = retained_dimensions;
                    pick.labels = retained_labels;
                    pick.guides.shrink_to_fit();
                    pick.dimensions.shrink_to_fit();
                    pick.labels.shrink_to_fit();
                }
            }
        }
        reply
    }

    pub(super) fn check_retained_annotations(
        &self,
        dimensions: &[usize],
        labels: &[usize],
    ) -> Result<()> {
        if dimensions.is_empty() && labels.is_empty() {
            return Ok(());
        }
        // Retained rows do not count against the geometry removal limit.
        // Both annotation tables have independent, bounded storage indices.
        let invalid = || {
            formo_api::Failure::new(
                "selection",
                "Select each current dimension and leader label at most once.",
            )
        };
        if dimensions.len() > self.dimensions.len() || labels.len() > self.labels.len() {
            return Err(invalid());
        }
        let check_layer = |layer: Option<&str>| {
            if self
                .ctx
                .blocked_layers
                .contains(layer.unwrap_or(formo_api::DEFAULT_LAYER))
            {
                return fail("layer", "Select annotations on visible, unlocked layers.");
            }
            Ok(())
        };
        let mut seen = HashSet::with_capacity(dimensions.len().max(labels.len()));
        for &index in dimensions {
            let row = self
                .dimensions
                .get(index)
                .filter(|_| seen.insert(index))
                .ok_or_else(invalid)?;
            check_layer(row.layer.as_deref())?;
        }
        seen.clear();
        for &index in labels {
            let row = self
                .labels
                .get(index)
                .filter(|_| seen.insert(index))
                .ok_or_else(invalid)?;
            check_layer(row.layer.as_deref())?;
        }
        Ok(())
    }

    /// Undo restores the pre-edit rows in the very same occurrence.
    /// Apply and redo must not select whatever now occupies those indices.
    pub fn erased_selection(
        &self,
        event: &formo_api::Event,
        path: &[String],
    ) -> Option<super::CopiedSelection> {
        // A geometry-only caller cannot safely restore half of a review.
        let (geometry, guides, dimensions, labels) = self.erased_rows(event, path)?;
        (guides.is_empty() && dimensions.is_empty() && labels.is_empty()).then_some(geometry)
    }

    /// Geometry, guides (lines and points), dimensions and leader labels
    /// from one review. Only undo has restored the original row numbering.
    pub fn erased_rows(
        &self,
        event: &formo_api::Event,
        path: &[String],
    ) -> Option<(super::CopiedSelection, Vec<usize>, Vec<usize>, Vec<usize>)> {
        let erased = self
            .live_history_entry(event)?
            .patch
            .erased_selection
            .as_ref()?;
        if event.action != formo_api::Action::Undo || erased.path != path {
            return Some(Default::default());
        }
        Some((
            super::CopiedSelection {
                whole: erased.whole.clone(),
                parts: erased.parts.clone(),
            },
            erased.guides.clone(),
            erased.dimensions.clone(),
            erased.labels.clone(),
        ))
    }
}

#[derive(Clone, Debug, Default)]
pub(in crate::model) struct Removal {
    pub ids: Vec<String>,
    pub(super) contacts: Vec<super::loose::Contact>,
    pub definitions: Vec<(String, bool)>,
    pub geometry: bool,
    pub(super) bind_curves: bool,
    pub topics: Topics,
    // Runs follow document order. The receipt instead preserves request order.
    slots: Slots,
    rows: Vec<Creation>,
    links: InstanceTransfers,
    pub(super) roots: Vec<super::regroup::families::Transfer>,
}

/// Keep the first surviving embedded handle or release its mount when
/// no embedded uses survive. Root and member removals share this plan.
#[derive(Clone, Debug, Default)]
pub(super) struct InstanceTransfers {
    relink: Vec<(Embedded, Embedded)>,
    released: Vec<Mount>,
    // Only families with a surviving handle. A complete removal retires
    // its row instead, including a simultaneous root and group removal.
    pub(super) curves: Vec<(String, String)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Scope<'a> {
    Leaves,
    CurveWeld(&'a [dimensions::Transfer]),
    ConfirmedGroups(&'a [String]),
    Solids,
}

/// Extent of a possible review, never a grant to delete anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupRemovalReview {
    ElementsOnly,
    EntireGroup,
    WouldEmptyParent,
}

impl Document {
    /// Resolve every original edge and face before offering a separate
    /// review of the containing group. This check grants no removal rights.
    pub fn selection_fills_group(
        &self,
        base: &str,
        id: &str,
        parts: &std::collections::BTreeMap<String, Vec<formo_api::Element>>,
    ) -> bool {
        self.group_removal_review(base, &[id.to_owned()], parts) == GroupRemovalReview::EntireGroup
    }

    /// A nested review can remove only the current group. Never include
    /// another container just because its last child would disappear.
    pub fn group_removal_review(
        &self,
        base: &str,
        path: &[String],
        parts: &std::collections::BTreeMap<String, Vec<formo_api::Element>>,
    ) -> GroupRemovalReview {
        self.group_contents_review(base, path, parts, &[], &[])
    }

    /// A closed child must be named as a placement. Empty element lists
    /// never stand for whole meshes. Descendant instances are reviewed in
    /// document order, independently of the order of the direct picks.
    pub fn group_contents_review(
        &self,
        base: &str,
        path: &[String],
        parts: &std::collections::BTreeMap<String, Vec<formo_api::Element>>,
        placements: &[String],
        instances: &[String],
    ) -> GroupRemovalReview {
        use GroupRemovalReview::*;
        let Some((root, tail)) = path.split_first() else {
            return ElementsOnly;
        };
        if base != self.ctx.revision()
            || parts.len().saturating_add(placements.len()) > formo_api::MAX_REMOVALS
            || instances.len() > formo_api::MAX_CREATED
        {
            return ElementsOnly;
        }
        let control = crate::model::RequestControl::default();
        let mut batch = crate::model::batch::Batch::new(self, formo_api::Unit::M, true, &control);
        if batch.check_edit_parent(path).is_err() {
            return ElementsOnly;
        }
        let Some(mut group) = self.index.get(root).map(|&i| &self.objects[i]) else {
            return ElementsOnly;
        };
        let mut only_child = false;
        for id in tail {
            let siblings = group.children();
            only_child = siblings.len() == 1;
            let Some(child) = siblings.iter().find(|c| &c.object.id == id) else {
                return ElementsOnly;
            };
            group = child;
        }
        let children = group.children();
        if children.is_empty()
            || children.len() > formo_api::MAX_GROUP_MEMBERS
            || children.len() != parts.len() + placements.len()
            || group.mesh.is_some()
            || group.source_id().is_some()
            || group
                .container
                .as_ref()
                .is_none_or(|c| c.text.is_some() || c.terrain.is_some())
        {
            return ElementsOnly;
        }
        let mut closed: HashSet<_> = placements.iter().collect();
        let mut listed = instances.iter();
        let mut review = Removal::default();
        let mut checked = HashSet::new();
        let mut sources = HashSet::new();
        let complete = children.iter().all(|child| {
            if child.container.is_some() || child.source_id().is_some() {
                return closed.remove(&child.object.id)
                    && review
                        .include_group(
                            self,
                            child,
                            &mut checked,
                            &mut |id| listed.next() == Some(id),
                            &mut sources,
                            &mut |mesh| {
                                if mesh.has_hidden_elements()
                                    || self.ctx.blocked_layers.contains(formo_api::DEFAULT_LAYER)
                                    || mesh.attributes().is_some_and(|a| {
                                        super::super::attributes::assigned_layers(a)
                                            .any(|name| self.ctx.blocked_layers.contains(name))
                                    })
                                {
                                    return fail("locked", "Keep hidden or locked group members.");
                                }
                                Ok(())
                            },
                        )
                        .is_ok();
            }
            let (Some(elements), Some(mesh)) = (parts.get(&child.object.id), child.mesh.as_ref())
            else {
                return false;
            };
            let local = mesh.local();
            self.loose(&child.object, mesh)
                && elements.len() == local.edges + local.faces
                && elements
                    .iter()
                    .all(|e| e.kind != formo_api::ElementKind::Vertex)
                && matches!(
                    batch.filter_selection(mesh.clone(), elements, true, None),
                    Ok(None)
                )
                && !mesh.has_hidden_elements()
        });
        if !complete || !closed.is_empty() || listed.next().is_some() {
            ElementsOnly
        } else if only_child {
            WouldEmptyParent
        } else {
            EntireGroup
        }
    }

    /// Only the native review of these exact root IDs and this revision
    /// can extend removal to groups. Recipes remain leaf-only.
    pub fn remove_confirmed_objects(
        &mut self,
        access: crate::model::Access,
        base: String,
        ids: Vec<String>,
    ) -> formo_api::Reply {
        self.remove_reviewed_groups(access, base, ids, &[])
    }

    /// Confirm a mixed selection in a single ordinary group. Every loose
    /// member has an observed handle. The other IDs name entire direct
    /// child groups, never leaves, ancestors or shared occurrences.
    pub fn remove_reviewed_members(
        &mut self,
        access: crate::model::Access,
        request: formo_api::Request,
        groups: Vec<String>,
    ) -> formo_api::Reply {
        self.remove_reviewed_member_selection(access, request, groups, &[])
    }

    /// Preserve extra corner hits on fully selected loose members for undo.
    /// The ordinary member transaction still checks every handle, disallows
    /// an empty parent, and reviews any closed children separately.
    pub fn remove_reviewed_member_corners(
        &mut self,
        access: crate::model::Access,
        mut request: formo_api::Request,
        groups: Vec<String>,
        instances: &[String],
        complete: &[String],
    ) -> formo_api::Reply {
        use formo_api::{
            Action, ElementKind, EventEntry, EventSource, Failure, Step, Target, TopologyEdit,
        };
        if !access.read || !access.write || !access.remove {
            return self.ctx.reply().failed(Failure::new(
                "permission",
                "Confirm this member selection before removal.",
            ));
        }
        let invalid = || {
            self.ctx.reply().failed(Failure::new(
                "selection",
                "Review the selected geometry in one open group.",
            ))
        };
        if request.action != Action::Apply || self.ctx.editing_group || request.base.is_none()
            || complete.is_empty() || complete.len() > request.steps.len()
            || request.steps.len() + groups.len() > formo_api::MAX_REMOVALS
            || instances.len() > formo_api::MAX_CREATED || groups.is_empty() && !instances.is_empty()
            || !request.steps.iter().all(|step| matches!(step,
                Step::EditTopology {
                    target: Target::Member { root_id, path }, expected: Some(handle), scope: None,
                    edit: TopologyEdit::EraseElements { keep_shared: false, .. },
                } if !path.is_empty() && path.len() <= crate::model::hierarchy::MAX_DEPTH
                    && handle.path.iter().eq(std::iter::once(root_id).chain(path))
            ))
        {
            return invalid();
        }
        let projected: HashSet<_> = complete.iter().map(String::as_str).collect();
        if projected.len() != complete.len() {
            return invalid();
        }
        // Capture before projection, including the original row budget,
        // occurrence path and one distinct handle per direct child.
        let Some(original) = ErasedSelection::capture(&request.steps) else {
            return invalid();
        };
        let pick = super::CopiedSelection { whole: Vec::new(), parts: original.parts };
        // A replay goes to the normal operation receipt check even after
        // the affected members have disappeared from this revision.
        if !request.operation_id.as_deref().is_some_and(|op| self.journal.operation_revision(op).is_some()) {
            if request.base.as_deref() != Some(self.ctx.revision().as_str()) {
                return self.ctx.reply().failed(Failure::new(
                    "conflict",
                    "Review the current group again.",
                ));
            }
            if let Err(error) = self.check_member_corner_pick(&original.path, &pick, &projected) {
                return self.ctx.reply().failed(error);
            }
        }
        for step in &mut request.steps {
            if let Step::EditTopology {
                target: Target::Member { path, .. },
                edit: TopologyEdit::EraseElements { elements, .. }, ..
            } = step {
                if path.last().is_some_and(|id| projected.contains(id.as_str())) {
                    elements.retain(|e| e.kind != ElementKind::Vertex);
                }
            }
        }
        let reply = if groups.is_empty() {
            self.execute_from(
                access, request, &crate::model::RequestControl::default(),
                &EventSource { entry: EventEntry::Workbench, plugin_command: None },
            )
        } else {
            self.remove_reviewed_member_selection(access, request, groups, instances)
        };
        if let [event] = reply.events.as_slice() {
            if self.live_history_entry(event).is_some() {
                let patch = &mut self.undo.back_mut().expect("committed member removal").patch;
                if let Some(erased) = &mut patch.erased_selection {
                    // The closed placements come from remove_member_set.
                    erased.parts = pick.parts;
                }
            }
        }
        reply
    }

    /// As above, with an additional explicit list of direct component
    /// instances shown to the operator. Transfer any removed embedded owner.
    pub fn remove_reviewed_member_selection(
        &mut self,
        access: crate::model::Access,
        request: formo_api::Request,
        groups: Vec<String>,
        instances: &[String],
    ) -> formo_api::Reply {
        use formo_api::{Action, Step, Target, TopologyEdit};
        let invalid = || {
            formo_api::Failure::new("selection", "Review the direct children of one open group.")
        };
        let Some(Step::EditTopology {
            target: Target::Member { root_id, path },
            ..
        }) = request.steps.first()
        else {
            return self.ctx.reply().failed(invalid());
        };
        let Some((_, parent)) = path.split_last() else {
            return self.ctx.reply().failed(invalid());
        };
        let mut ids: HashSet<_> = groups.iter().collect();
        if request.action != Action::Apply
            || request.base.is_none()
            || instances.len() > formo_api::MAX_CREATED
            || groups.is_empty()
            || groups.len() + request.steps.len() > formo_api::MAX_REMOVALS
            || ids.len() != groups.len()
            || !request.steps.iter().all(|step| {
                matches!(step,
                    Step::EditTopology {
                        target: Target::Member { root_id: root, path: p },
                        expected: Some(_), scope: None,
                        edit: TopologyEdit::EraseElements { elements, keep_shared: false },
                    } if root == root_id && p.len()==path.len() && p.starts_with(parent)
                        && !elements.is_empty() && ids.insert(&p[parent.len()])
                )
            })
        {
            return self.ctx.reply().failed(invalid());
        }
        let route: Vec<_> = std::iter::once(root_id).chain(parent).cloned().collect();
        self.remove_member_set(access, request, &route, groups, instances)
    }

    /// Confirm complete direct children without inventing an erase on a
    /// neighboring mesh. Only an explicit editor review can enter this mode.
    pub fn remove_reviewed_children(
        &mut self,
        access: crate::model::Access,
        base: String,
        path: &[String],
        groups: Vec<String>,
        instances: &[String],
    ) -> formo_api::Reply {
        if path.is_empty()
            || groups.is_empty()
            || groups.len() > formo_api::MAX_REMOVALS
            || groups.iter().collect::<HashSet<_>>().len() != groups.len()
            || instances.len() > formo_api::MAX_CREATED
        {
            return self.ctx.reply().failed(formo_api::Failure::new(
                "selection",
                "Review the selected children again.",
            ));
        }
        let mut request = formo_api::Request::new(formo_api::Action::Apply);
        request.base = Some(base);
        self.remove_member_set(access, request, path, groups, instances)
    }

    fn remove_member_set(
        &mut self,
        access: crate::model::Access,
        request: formo_api::Request,
        route: &[String],
        groups: Vec<String>,
        instances: &[String],
    ) -> formo_api::Reply {
        use crate::model::Host;
        use formo_api::{EventEntry, EventOrigin, EventSource};
        let invalid = || {
            formo_api::Failure::new("selection", "Review the direct children of one open group.")
        };
        let whole_only = request.steps.is_empty();
        let mode = if whole_only {
            crate::model::GestureMode::ConfirmedChildren(route)
        } else {
            crate::model::GestureMode::Normal
        };
        crate::model::dispatch_with(
            self,
            access,
            request,
            EventOrigin::Model,
            &crate::model::RequestControl::default(),
            &EventSource {
                entry: EventEntry::Workbench,
                plugin_command: None,
            },
            mode,
            move |doc, patch, _| {
                // Revalidate the path in Batch even when no loose element was selected.
                patch.erased_elements = true;
                let mut node = doc.root_group(&route[0])?;
                for id in &route[1..] {
                    node = node
                        .children()
                        .iter()
                        .find(|c| &c.object.id == id)
                        .ok_or_else(invalid)?;
                }
                let selected: HashSet<_> = groups.iter().collect();
                let mut review = Removal::default();
                let mut checked = HashSet::new();
                let mut count = 0;
                let mut declared: HashSet<_> = instances.iter().collect();
                if declared.len() != instances.len() {
                    return Err(invalid());
                }
                let mut sources = HashSet::new();
                for child in node
                    .children()
                    .iter()
                    .filter(|c| selected.contains(&c.object.id))
                {
                    if child.container.is_none() && child.source_id().is_none() {
                        return Err(invalid());
                    }
                    review.include_group(
                        doc,
                        child,
                        &mut checked,
                        &mut |id| declared.remove(id),
                        &mut sources,
                        &mut |mesh| {
                            if doc.ctx.blocked_layers.contains(formo_api::DEFAULT_LAYER)
                                || mesh.attributes().is_some_and(|a| {
                                    super::super::attributes::assigned_layers(a)
                                        .any(|name| doc.ctx.blocked_layers.contains(name))
                                        || a.faces.iter().any(|f| f.hidden)
                                })
                            {
                                return fail(
                                    "locked",
                                    "Keep hidden or locked geometry inside its group.",
                                );
                            }
                            Ok(())
                        },
                    )?;
                    count += 1;
                }
                let plan = patch
                    .member_edit
                    .get_or_insert_with(|| Box::new(super::MemberEdit::removal(route.to_vec())));
                if !declared.is_empty() || count != groups.len() || plan.path != route {
                    return Err(invalid());
                }
                if !sources.is_empty() {
                    review.links.protect_instances(doc, &checked, &sources)?;
                    plan.transfers = review.links;
                }
                patch.attribute_topics.include(review.topics);
                plan.affected_definitions =
                    review.definitions.into_iter().map(|(id, _)| id).collect();
                plan.reviewed_children = groups.len();
                if whole_only {
                    patch.erased_selection = Some(ErasedSelection::whole_objects(route, &groups));
                } else if let Some(erased) = &mut patch.erased_selection {
                    erased.whole.clone_from(&groups);
                }
                plan.removed.extend(groups);
                Ok(true)
            },
        )
        .unwrap_or_else(|error| self.ctx.reply().failed(error))
    }

    /// In addition to the selected roots, review the precise nested
    /// instances in root selection order and depth-first child order.
    pub fn remove_reviewed_groups(
        &mut self,
        access: crate::model::Access,
        base: String,
        ids: Vec<String>,
        instances: &[String],
    ) -> formo_api::Reply {
        use formo_api::{Action, Request, Step};
        let mut request = Request::new(Action::Apply);
        request.base = Some(base);
        request.steps.push(Step::RemoveObjects { ids });
        self.remove_reviewed_selection(access, request, instances)
    }

    /// One explicit workbench review can include groups and original mesh
    /// rows. Dispatch still checks distinct targets, grants and erase handles.
    pub fn remove_reviewed_selection(
        &mut self,
        access: crate::model::Access,
        request: formo_api::Request,
        instances: &[String],
    ) -> formo_api::Reply {
        use formo_api::{Action, EventEntry, EventOrigin, EventSource, Step};
        let roots = match request.steps.as_slice() {
            [Step::EditDimension {
                edit: formo_api::DimensionEdit::Remove { .. },
            }, rest @ ..] => rest,
            steps => steps,
        };
        let whole_only = matches!(request.steps.as_slice(), [Step::RemoveObjects { .. }]);
        if request.action != Action::Apply
            || request.base.is_none()
            || !(whole_only
                || matches!(
                    roots,
                    [
                        Step::RemoveSelectedRoots { .. },
                        Step::EditTopology {
                            edit: formo_api::TopologyEdit::EraseElements {
                                keep_shared: false,
                                ..
                            },
                            ..
                        },
                        ..
                    ]
                ))
        {
            return self.ctx.reply().failed(formo_api::Failure::new(
                "invalid_request",
                "Review the selected groups and original elements again.",
            ));
        }
        if instances.len() > formo_api::MAX_CREATED {
            return self
                .ctx
                .reply()
                .failed(formo_api::Failure::new("limit", "Review fewer instances."));
        }
        crate::model::dispatch_with(
            self,
            access,
            request,
            EventOrigin::Model,
            &crate::model::RequestControl::default(),
            &EventSource {
                entry: EventEntry::Workbench,
                plugin_command: None,
            },
            crate::model::GestureMode::ConfirmedRemoval(instances),
            |_, patch, _| {
                if whole_only {
                    // The validated roots retain review order. Storage slots are
                    // sorted and reviewed descendants are not separate picks.
                    let Some(removal) = &patch.removal else {
                        return fail("selection", "Review the selected objects again.");
                    };
                    patch.erased_selection = Some(ErasedSelection::whole_objects(&[], &removal.ids));
                }
                Ok(false)
            },
        )
        .unwrap_or_else(|error| self.ctx.reply().failed(error))
    }
}

impl Removal {
    fn include_group<'a>(
        &mut self,
        doc: &Document,
        root: &'a Creation,
        selected: &mut HashSet<&'a str>,
        reviewed: &mut impl FnMut(&String) -> bool,
        sources: &mut HashSet<&'a str>,
        check: &mut impl FnMut(&Mesh) -> Result<()>,
    ) -> Result<()> {
        // Include descendants in the same reference and curve-order checks
        // as the roots. The receipt and undo slots refer only to the roots.
        for row in crate::model::hierarchy::walk(std::slice::from_ref(root)) {
            let obj = &row.object;
            if !obj.editable
                || obj.locked
                || obj.hidden
                || doc
                    .ctx
                    .blocked_layers
                    .contains(obj.layer.as_deref().unwrap_or(formo_api::DEFAULT_LAYER))
            {
                return fail("locked", "Keep hidden or locked members in place.");
            }
            if doc.shared.contains_key(&obj.id) {
                return fail("definition_conflict", "Keep shared group members in place.");
            }
            selected.insert(obj.id.as_str());
            if selected.len() > formo_api::MAX_CREATED {
                return fail("limit", "Reduce the number of group members.");
            }
            self.topics.layers |= obj.layer.is_some();
            self.topics.materials |= obj.material.is_some();
            let geometry = if let Some(source) = row.source_id() {
                if row.container.is_some() || !reviewed(&obj.id) {
                    return fail(
                        "definition_conflict",
                        "Review all component instances in the selected groups.",
                    );
                }
                let nested = doc
                    .nested
                    .get(source)
                    .ok_or_else(super::super::hierarchy::missing)?;
                if sources.insert(source) {
                    // Only top-level definitions have public event IDs.
                    if let Some(owner) = &nested.visible {
                        self.definitions.push((owner.clone(), false));
                    }
                }
                Some(&nested.mesh)
            } else {
                row.mesh.as_ref()
            };
            match (&row.container, geometry) {
                (Some(group), None) if !group.children.is_empty() => {
                    // The two member-review callers pass a child as root.
                    // Special groups require their own explicit root review.
                    let direct_root = || {
                        std::ptr::eq(row, root)
                            && doc
                                .index
                                .get(&obj.id)
                                .is_some_and(|&slot| std::ptr::eq(row, &doc.objects[slot]))
                    };
                    if group.terrain.is_some() {
                        if !direct_root() {
                            return fail("terrain", "Review a whole top-level terrain group.");
                        }
                        if doc
                            .survey_book()
                            .routes
                            .iter()
                            .any(|r| r.terrain_id.as_ref() == Some(&obj.id))
                        {
                            return fail("object_in_use", "Remove the terrain profiles first.");
                        }
                        super::super::terrain::check_independent(row, doc.survey_book())?;
                    }
                    if let Some(record) = &group.text {
                        if !direct_root()
                            || obj.prototype_id.is_some()
                            || obj.instance_scale.is_some()
                            || obj.child_count != group.children.len()
                            || !record.valid()
                            || !row.pristine_text()
                        {
                            return fail("text", "Review the original top-level lettering.");
                        }
                        record.check_glyphs(&group.children)?;
                    }
                }
                (None, Some(mesh)) => {
                    check(mesh)?;
                    if let Some(table) = mesh.attributes() {
                        if table.edges.iter().any(|e| e.protected)
                            || table.faces.iter().any(|f| f.protected)
                        {
                            return fail(
                                "protected_mesh",
                                "Keep protected group members in place.",
                            );
                        }
                        self.topics.include(Topics::between(None, table));
                    }
                    self.geometry = true;
                }
                _ => {
                    return fail(
                        "placement",
                        "Select an independent group of editable meshes.",
                    )
                }
            }
        }
        Ok(())
    }

    pub(super) fn curve_weld(
        doc: &Document,
        ids: Vec<String>,
        transfers: &[dimensions::Transfer],
    ) -> Result<Self> {
        Self::build(doc, ids, |_| Ok(()), Scope::CurveWeld(transfers), None)
    }

    pub(super) fn plan(
        doc: &Document,
        ids: Vec<String>,
        groups: Option<&[String]>,
        edit: Option<&dimensions::Change>,
        check: impl FnMut(&Mesh) -> Result<()>,
    ) -> Result<Self> {
        Self::build(
            doc,
            ids,
            check,
            groups.map_or(Scope::Leaves, Scope::ConfirmedGroups),
            edit,
        )
    }

    fn build(
        doc: &Document,
        ids: Vec<String>,
        mut check: impl FnMut(&Mesh) -> Result<()>,
        scope: Scope<'_>,
        edit: Option<&dimensions::Change>,
    ) -> Result<Self> {
        let mut selected: HashSet<_> = ids.iter().map(String::as_str).collect();
        let mut distinct = HashSet::new();
        let mut plan = Self::default();
        let mut reviewed = match scope {
            Scope::ConfirmedGroups(ids) => ids.iter(),
            _ => [].iter(),
        };
        let mut sources = HashSet::new();
        let mut shared_owners = Vec::new();
        for (i, id) in ids.iter().enumerate() {
            // Batch has already resolved the complete selection against this
            // document, without allowing container paths or aliases.
            let index = doc.index[id];
            let c = &doc.objects[index];
            let mut validate = || -> Result<()> {
                if matches!(scope, Scope::ConfirmedGroups(_)) && c.container.is_some() {
                    return plan.include_group(
                        doc,
                        c,
                        &mut selected,
                        &mut |id| reviewed.next() == Some(id),
                        &mut sources,
                        &mut check,
                    );
                }
                if scope == Scope::Solids && c.container.is_some() {
                    if doc.shared.contains_key(&c.object.id) {
                        return fail(
                            "definition_conflict",
                            "Keep the owner of a shared definition.",
                        );
                    }
                    for child in plain_children(c)? {
                        if doc.shared.contains_key(&child.object.id) {
                            return fail(
                                "definition_conflict",
                                "Keep the owner of a shared definition.",
                            );
                        }
                        selected.insert(&child.object.id);
                        plan.topics.layers |= child.object.layer.is_some();
                        plan.topics.materials |= child.object.material.is_some();
                        if let Some(table) = child.mesh.as_ref().unwrap().attributes() {
                            plan.topics.include(Topics::between(None, table));
                        }
                    }
                    plan.geometry = true;
                    return Ok(());
                }
                if c.container.is_some() {
                    return fail("placement", "Select leaf objects without children.");
                }
                if let Some(anchor) = doc.shared.get(id) {
                    if !matches!(scope, Scope::ConfirmedGroups(_)) {
                        return fail(
                            "definition_conflict",
                            "The selected definition has nested uses.",
                        );
                    }
                    // The owner may precede the groups in selection order.
                    // Require its actual reviewed nested anchor after the walk.
                    shared_owners.push(anchor.id.as_str());
                }
                if let Some(owner) = c.object.prototype_id.as_ref() {
                    plan.definitions.push((owner.clone(), c.mesh.is_some()));
                }
                let owner = c.object.prototype_id.as_ref().unwrap_or(id);
                if distinct.insert(owner.as_str()) {
                    let mesh = doc.local_mesh(owner)?;
                    check(mesh)?;
                    if let Some(table) = mesh.attributes() {
                        plan.topics.include(Topics::between(None, table));
                    }
                }
                Ok(())
            };
            validate().map_err(|mut error| {
                error.item = Some(i);
                error
            })?;
            plan.topics.layers |= c.object.layer.is_some();
            plan.topics.materials |= c.object.material.is_some();
            plan.geometry |= c.mesh.is_some();
            plan.slots.0.push(index);
        }
        if reviewed.next().is_some() {
            return fail("definition_conflict", "Review the component list again.");
        }
        plan.roots = super::regroup::families::root_transfers(
            doc,
            &selected,
            matches!(scope, Scope::ConfirmedGroups(_)),
        )?;
        // A simultaneous root + embedded handoff owns both keys. Never
        // detach the same embedded mount a second time via InstanceTransfers.
        let mut transferred = HashSet::new();
        for transfer in &plan.roots {
            if let Some(link) = doc.shared.get(transfer.original()) {
                transferred.insert(link.id.as_str());
                sources.remove(link.id.as_str());
            }
            if let Some(new) = transfer.next_visible() {
                plan.definitions.push((new.to_owned(), false));
            }
        }
        if shared_owners.iter().any(|id| {
            !transferred.contains(id) && (!sources.contains(id) || !selected.contains(id))
        }) {
            return fail("definition_conflict", "Review the component list again.");
        }
        if !sources.is_empty() {
            plan.links.protect_instances(doc, &selected, &sources)?;
        }
        // Protect even a terrain or sign anchor included in the
        // same removal. Check the other dimensions and plugin records once
        // per batch below, including every glyph ID gathered by include_group.
        if let Some(dimensions::Change::Remove { slots, .. }) = edit {
            if slots
                .0
                .iter()
                .flat_map(|&i| doc.dimensions[i].path_ids())
                .any(|id| {
                    selected.contains(id.as_str())
                        && doc.index.get(id).is_some_and(|&slot| {
                            doc.objects[slot].container.as_ref().is_some_and(|group| {
                                group.text.is_some() || group.terrain.is_some()
                            })
                        })
                })
            {
                return fail(
                    "object_in_use",
                    "A dimension is attached to the selected object.",
                );
            }
        }
        if let Scope::CurveWeld(changes) = scope {
            dimensions::check_weld(&doc.dimensions, changes, &selected)?;
        } else if dimensions::survivors(&doc.dimensions, edit)
            .flat_map(|d| d.path_ids())
            .any(|id| selected.contains(id.as_str()))
        {
            return fail(
                "object_in_use",
                "A dimension is attached to the selected object.",
            );
        }
        data::check_relocation(doc, &doc.plugin_data, &selected)?;
        plan.slots.0.sort_unstable();
        if plan.geometry && !matches!(scope, Scope::CurveWeld(_)) {
            if matches!(scope, Scope::ConfirmedGroups(_)) {
                // A fully reviewed removal may retire a whole curve owner or
                // shift a later definition. Preserve all survivors by ID.
                plan.bind_curves = plan.curve_successors().next().is_some()
                    || plan.links.released.iter().any(|m| m.mesh.has_rims())
                    || !plan.slots.rims_stable(doc, &selected, false, 0);
            } else {
                plan.slots.check_rims(doc, &selected, false, 0)?;
            }
        }

        plan.ids = ids;
        Ok(plan)
    }
}

use crate::model::topology::solids::Solid;
use formo_api::{Object, SolidOperation};

fn plain_children(c: &Creation) -> Result<&[Creation]> {
    // Boolean tools do not review retiring a terrain or lettering record.
    if c.container
        .as_ref()
        .is_some_and(|g| g.text.is_none() && g.terrain.is_none())
        && c.mesh.is_none()
        && c.source_id().is_none()
        && !c.children().is_empty()
        && c.children().len() <= formo_api::MAX_GROUP_MEMBERS
        && c.children().iter().all(|child| {
            child.mesh.is_some() && child.source_id().is_none() && child.container.is_none()
        })
    {
        return Ok(c.children());
    }
    fail(
        "solid",
        "Select closed meshes in one group without nested groups or instances.",
    )
}

pub(in crate::model) struct SolidPlan {
    pub base: [f64; 3],
    pub inputs: Vec<Solid>,
    pub removal: Removal,
    pub layers: Vec<Option<String>>,
}
impl Document {
    /// First-pick feedback only. Re-resolve the complete operands at commit.
    pub fn solid_candidate(&self, id: &str) -> bool {
        let Some(&i) = self.index.get(id) else {
            return false;
        };
        self.solid_operand(
            id,
            self.objects[i].pose().origin,
            &mut |_, _| Ok(()),
            &mut 131072,
        )
        .is_ok()
    }
    fn solid_operand(
        &self,
        id: &str,
        base: [f64; 3],
        check: &mut impl FnMut(&Object, &Mesh) -> Result<()>,
        left: &mut usize,
    ) -> Result<Solid> {
        let root = &self.objects[*self
            .index
            .get(id)
            .ok_or_else(crate::model::hierarchy::missing)?];
        if root.container.is_some() {
            let mut parts = Vec::new();
            for child in plain_children(root)? {
                let mesh = child.mesh.as_ref().unwrap();
                check(&child.object, mesh)?;
                let material = child
                    .object
                    .material
                    .as_ref()
                    .or(root.object.material.as_ref());
                parts.push(Solid::read(
                    mesh,
                    root.pose().child(child.pose())?,
                    base,
                    material,
                    child.object.layer.as_ref(),
                    left,
                )?);
            }
            Solid::combine(parts)
        } else if let Some(owner) = &root.object.prototype_id {
            let mesh = self.local_mesh(owner)?;
            check(&root.object, mesh)?;
            Solid::read(
                mesh,
                root.pose(),
                base,
                root.object.material.as_ref(),
                None,
                left,
            )
        } else {
            fail("solid", "Select a closed group or component.")
        }
    }
}
impl SolidPlan {
    pub(super) fn new(
        doc: &Document,
        mut ids: Vec<String>,
        op: SolidOperation,
        mut check: impl FnMut(&Object, &Mesh) -> Result<()>,
        left: &mut usize,
    ) -> Result<Self> {
        let mut inputs = Vec::new();
        let mut layers = Vec::new();
        let base = doc.objects[doc.index[&ids[0]]].pose().origin;
        for id in &ids {
            let root = &doc.objects[doc.index[id]];
            inputs.push(doc.solid_operand(id, base, &mut check, left)?);
            layers.push(root.object.layer.clone());
        }
        if op == SolidOperation::Trim {
            ids.remove(0);
        }
        let removal = Removal::build(doc, ids, |_| Ok(()), Scope::Solids, None)?;
        Ok(Self {
            base,
            inputs,
            removal,
            layers,
        })
    }
}

impl Removal {
    pub(super) fn curve_successors(&self) -> impl Iterator<Item = (&str, &str)> {
        self.roots.iter().filter_map(|t| t.curve_successor()).chain(
            self.links
                .curves
                .iter()
                .map(|(a, b)| (a.as_str(), b.as_str())),
        )
    }

    pub(super) fn surviving_definition<'a>(&'a self, id: &'a str) -> Option<&'a str> {
        self.links.surviving_definition(id)
    }

    pub(super) fn transfers_links(&self) -> bool {
        !self.roots.is_empty() || !self.links.relink.is_empty() || !self.links.released.is_empty()
    }
}

pub(super) fn surviving_instances<'a>(
    doc: &'a Document,
    selected: &HashSet<&str>,
    sources: &HashSet<&str>,
) -> HashMap<&'a str, (&'a String, &'a String)> {
    let mut next = HashMap::new();
    for root in &doc.objects {
        if root.container.is_none() || selected.contains(root.object.id.as_str()) {
            continue;
        }
        for row in walk(std::slice::from_ref(root)) {
            if selected.contains(row.object.id.as_str()) {
                continue;
            }
            if let Some(source) = row.source_id().filter(|s| sources.contains(s)) {
                next.entry(source)
                    .or_insert((&root.object.id, &row.object.id));
            }
        }
    }
    next
}

impl InstanceTransfers {
    pub(super) fn surviving_definition<'a>(&'a self, id: &'a str) -> Option<&'a str> {
        if self.released.iter().any(|m| m.embedded.id == id) {
            return None;
        }
        Some(
            self.relink
                .iter()
                .find(|(from, _)| from.id == id)
                .map_or(id, |(_, to)| to.id.as_str()),
        )
    }

    fn protect_instances(
        &mut self,
        doc: &Document,
        selected: &HashSet<&str>,
        sources: &HashSet<&str>,
    ) -> Result<()> {
        let next = surviving_instances(doc, selected, sources);
        let budget = std::cell::Cell::new(65_536);
        let mut ordered: Vec<_> = sources.iter().copied().collect();
        ordered.sort_unstable();
        for id in ordered {
            let owner = &doc.nested[id].visible;
            // Check the source, every peer and every parent. An unrelated
            // occurrence may have to take over the FM definition handle.
            let Some(link) = doc.embedded_copy_link(id, &budget)? else {
                return fail(
                    "definition_conflict",
                    "Check the original nested definition.",
                );
            };
            if &link.visible != owner || link.anchor.id != id {
                return fail(
                    "definition_conflict",
                    "Check the original nested definition.",
                );
            }
            if owner
                .as_ref()
                .is_some_and(|root| selected.contains(root.as_str()))
                && next.contains_key(id)
            {
                return fail("definition_conflict", "Keep the top-level definition.");
            }
            let anchor = match owner {
                Some(root) => doc
                    .shared
                    .get(root)
                    .filter(|a| a.id == id)
                    .ok_or_else(super::super::hierarchy::missing)?,
                None => &link.anchor,
            };
            if !selected.contains(anchor.id.as_str()) {
                continue;
            }
            if link.mesh.has_rims() {
                if let Some(successor) = next.get(id).map(|(_, child)| *child).or_else(|| {
                    owner
                        .as_ref()
                        .filter(|root| !selected.contains(root.as_str()))
                }) {
                    self.curves.push((anchor.id.clone(), successor.clone()));
                }
            }
            if let Some(&(root, id)) = next.get(anchor.id.as_str()) {
                self.relink.push((
                    anchor.clone(),
                    Embedded {
                        id: id.clone(),
                        root: root.clone(),
                        original: anchor.original.clone(),
                    },
                ));
            } else {
                self.released.push(Mount {
                    kind: MountKind::Create(owner.clone()),
                    embedded: anchor.clone(),
                    mesh: link.mesh,
                });
            }
        }
        Ok(())
    }

    pub(super) fn detach(&self, doc: &mut Document) {
        doc.relink_earlier_instances(&self.relink, true);
        for mount in &self.released {
            doc.retract_mount(mount);
        }
    }

    pub(super) fn restore(&self, doc: &mut Document) {
        for mount in &self.released {
            doc.publish_mount(mount);
        }
        doc.relink_earlier_instances(&self.relink, false);
    }
}

impl Removal {
    pub(super) fn take(&mut self, doc: &mut Document) {
        self.links.detach(doc);
        self.rows = self.slots.take(doc);
        self.slots.reindex(doc);
        super::regroup::families::apply(doc, &self.roots, true);
    }

    pub(super) fn restore(&mut self, doc: &mut Document) {
        super::regroup::families::apply(doc, &self.roots, false);
        self.slots.restore(doc, std::mem::take(&mut self.rows));
        self.slots.reindex(doc);
        self.links.restore(doc);
    }
}
