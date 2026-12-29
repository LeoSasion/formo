// SPDX-License-Identifier: GPL-3.0-or-later
//! A trusted interactive gesture may extend a neighboring loose mesh.
//! Run before receipts, dimensions and FM admission, in the original patch.
use super::{Document, Patch, Regroup, Removal, Result};
use crate::model::{
    attributes, fail,
    geometry::{placed, Orientation, Point},
    topology, Access, Edit, GeometryChange, Mesh, RequestControl,
};
use formo_api::{
    Action, EventEntry, EventOrigin, EventSource, Object, ObjectEdit, Outcome, Reply, Request,
    Step, TopologyEdit, DEFAULT_LAYER,
};

/// Visit a bound face first. For unbound strokes a marked wire must keep
/// its original owner when a straight neighbor is reached on the same
/// stroke. Preserve document order within each pass, without sorting rows.
pub(super) fn contact_order(
    rows: &[super::Creation],
    bound: Option<usize>,
    prefer_curve: bool,
) -> impl Iterator<Item = usize> + '_ {
    let prioritize = prefer_curve && bound.is_none();
    let marked =
        move |i: usize| prioritize && rows[i].mesh.as_ref().is_some_and(Mesh::authored_curve);
    let first = (0..if prioritize { rows.len() } else { 0 }).filter(move |&i| marked(i));
    bound
        .into_iter()
        .chain(first)
        .chain((0..rows.len()).filter(move |&i| Some(i) != bound && !marked(i)))
}

/// A pre-existing mesh absorbed during a copy, distinct from new leaves.
/// Keep the already validated indices, shared across array history clones.
#[derive(Clone, Debug)]
pub(super) struct Contact {
    pub owner: String,
    pub source: String,
    pub stamp: String,
    pub rows: std::sync::Arc<topology::join::Incoming>,
}

impl Document {
    /// Native editor only. Recipes and plugin requests use execute_from,
    /// including when their event source is also the workbench.
    pub fn execute_gesture(&mut self, request: Request) -> Reply {
        let drawing = super::redraw::original(&request);
        let reply = self.dispatch_gesture(request, None);
        if !reply.events.is_empty() {
            if let Some(step) = drawing {
                self.undo.back_mut().expect("committed drawing").drawing = Some(step);
            }
        }
        reply
    }

    pub(super) fn dispatch_gesture(
        &mut self,
        request: Request,
        previous_motion: Option<&std::sync::Arc<formo_api::Changes>>,
    ) -> Reply {
        if matches!(
            request.steps.as_slice(),
            [
                Step::EditTopology {
                    target: formo_api::Target::Member { .. },
                    ..
                },
                ..,
                Step::EditObjects { .. }
            ]
        ) || matches!(request.steps.as_slice(), [Step::DefineLayer { .. }, Step::EditObjects {
            targets: formo_api::EditTargets::Items(items), edit: ObjectEdit::AssignLayer { .. }
        }] | [Step::EditObjects {
            targets: formo_api::EditTargets::Items(items), ..
        }] if matches!(items.first(), Some(formo_api::Target::Member { .. })))
        {
            return self
                .plan_member_edit(request, previous_motion)
                .unwrap_or_else(|err| self.ctx.reply().failed(err));
        }
        let source = EventSource {
            entry: EventEntry::Workbench,
            plugin_command: None,
        };
        let control = RequestControl::default();
        let bound = match request.steps.as_slice() {
            [
                Step::Get {
                    target: formo_api::Target::Id { id },
                },
                Step::DrawCurve { center: None, .. },
            ] => Some(id.clone()),
            [
                Step::Get {
                    target: formo_api::Target::Member { path, .. },
                },
                Step::Linework { .. } | Step::DrawCurve { center: None, .. },
                ..,
                Step::PlaceMember { .. },
            ] => path.last().cloned(),
            [
                Step::Get {
                    target: formo_api::Target::Id { id },
                },
                Step::Linework { .. },
                tail @ ..,
            ] if matches!(
                tail,
                [] | [Step::EditTopology {
                    edit: TopologyEdit::ClosePath { .. },
                    ..
                }]
            ) =>
            {
                Some(id.clone())
            }
            _ => None,
        };
        // The workbench emits one run of copies per array position, then
        // moves exactly those aliases. Do not reinterpret arbitrary recipes.
        let array = super::array::is_copy(&request.steps);
        let scoped = super::array::scoped(&request.steps);
        let guide_copies = super::array::guide_copies(&request.steps);
        let sources = (request.action == Action::Apply && (array || guide_copies || scoped))
            .then(|| super::array::sources(&request.steps))
            .flatten();
        // Moving text ends must not bypass the usual contact and welding checks.
        // Dispatch checks that the complete selection shares one move.
        let motion = match request.steps.as_slice() {
            [prefix @ .., Step::EditLeader {
                edit: formo_api::LeaderEdit::MoveMany { .. },
            }] => prefix,
            all => all,
        };
        let motion = match motion {
            [prefix @ .., Step::EditDimension {
                edit: formo_api::DimensionEdit::Move { .. },
            }] => prefix,
            all => all,
        };
        let model_len = motion
            .iter()
            .position(|s| {
                matches!(
                    s,
                    Step::TranslateGuide { copy: false, .. }
                        | Step::RotateGuide { copy: false, .. }
                )
            })
            .unwrap_or(motion.len());
        let (model, aux) = motion.split_at(model_len);
        let stroke = match motion {
            [head @ .., Step::PlaceMember { .. }] => head,
            _ => motion,
        };
        let draw_wire = matches!(stroke, [Step::DrawCurve { .. } | Step::Linework { .. }])
            || bound.is_some()
                && matches!(
                    stroke,
                    [
                        Step::Get { .. },
                        Step::Linework { .. } | Step::DrawCurve { .. }
                    ]
                );
        let local_turns = |steps: &[Step]| {
            steps.iter().all(|s| {
                matches!(
                    s,
                    Step::EditTopology {
                        edit: TopologyEdit::RotateElements { .. } | TopologyEdit::RotateWithFolds { .. },
                        ..
                    }
                )
            })
        };
        let mixed = !model.is_empty()
            && !aux.is_empty()
            && (aux
                .iter()
                .all(|s| matches!(s, Step::TranslateGuide { copy: false, .. }))
                && (model.iter().all(|s| {
                    matches!(
                        s,
                        Step::EditTopology {
                            edit: TopologyEdit::MoveElements { .. } | TopologyEdit::MoveWithFolds { .. },
                            ..
                        }
                    )
                }) || matches!(
                    model,
                    [Step::EditTopology {
                        edit: TopologyEdit::MoveElement { .. } | TopologyEdit::MoveConnected { .. },
                        ..
                    } | Step::EditObjects {
                        edit: ObjectEdit::Translate { .. },
                        ..
                    }]
                ))
                || aux
                    .iter()
                    .all(|s| matches!(s, Step::RotateGuide { copy: false, .. }))
                    && (matches!(
                        model,
                        [Step::EditObjects {
                            edit: ObjectEdit::Rotate { .. },
                            ..
                        }]
                    ) || local_turns(model)));
        let linked_placements = matches!(model,
            [local @ .., Step::EditObjects{edit:ObjectEdit::Translate{..},..}]
            if !local.is_empty() && local.iter().all(|s|matches!(s,Step::EditTopology{edit:TopologyEdit::MoveElements{..}|TopologyEdit::MoveWithFolds{..},..})));
        let linked = motion.len() > 1
            && (local_turns(motion)
                || motion.iter().all(|s| {
                    matches!(
                        s,
                        Step::EditTopology {
                            edit: TopologyEdit::MoveElements { .. } | TopologyEdit::MoveWithFolds { .. },
                            ..
                        }
                    )
                }));
        let regroup = matches!(
            request.steps.as_slice(),
            [Step::GroupObjects { .. }
                | Step::Ungroup { .. }
                | Step::GroupMembers { .. }
                | Step::UngroupMember { .. }]
                | [Step::GroupElements { .. }, ..]
        ) || request.steps.len() > 1
            && request
                .steps
                .iter()
                .all(|s| matches!(s, Step::Ungroup { .. }));
        // The legacy container has no public leaf prototype. Only the
        // native, revision-bound single command may split the entire tree.
        let unique_container = request.action == Action::Apply
            && request.base.is_some()
            && matches!(request.steps.as_slice(),
                [Step::MakeUnique { target: formo_api::Target::Id { id } }]
                if self.index.get(id).is_some_and(|&i| self.objects[i].container.is_some()));
        let eligible = request.action == Action::Apply
            && (matches!(request.steps.last(), Some(Step::PlaceMember { .. }))
                || linked
                || unique_container
                || regroup
                || linked_placements
                || matches!(model,
                    [local @ .., Step::EditObjects { edit: ObjectEdit::Rotate { .. }, .. }]
                    if !local.is_empty() && local_turns(local))
                || mixed
                || scoped && sources.is_some()
                || array
                || bound.is_some()
                || matches!(
                    motion,
                    [Step::Rectangle { .. }
                        | Step::RadialProfile { .. }
                        | Step::DrawCurve { .. }
                        | Step::Linework { .. }
                        | Step::Extrude { .. }
                        | Step::Scale { .. }
                        | Step::ScaleAbout { .. }
                        | Step::ScaleExact { .. }
                        | Step::Ungroup { .. }
                        | Step::UngroupMember { .. }
                        | Step::EditTopology {
                            edit: TopologyEdit::Bevel { .. }
                                | TopologyEdit::RoundCorner { .. }
                                | TopologyEdit::FollowPath { .. }
                                | TopologyEdit::Revolve { .. }
                                | TopologyEdit::PullFace { .. }
                                | TopologyEdit::MoveElement { .. }
                                | TopologyEdit::MoveConnected { .. }
                                | TopologyEdit::MoveElements { .. } | TopologyEdit::MoveWithFolds { .. }
                                | TopologyEdit::RotateElements { .. } | TopologyEdit::RotateWithFolds { .. }
                                | TopologyEdit::ExtendPath { .. }
                                | TopologyEdit::ClosePath { .. },
                            ..
                        }
                        | Step::EditObjects {
                            edit: ObjectEdit::Translate { .. }
                                | ObjectEdit::Rotate { .. }
                                | ObjectEdit::Mirror { .. },
                            ..
                        }]
                ));
        if previous_motion.is_some() && (regroup || array || scoped || unique_container) {
            return self.ctx.reply().failed(formo_api::Failure::new(
                "conflict",
                "Please select the original moving elements again.",
            ));
        }
        let ordinary = !eligible && !(array && request.action == Action::Preview);
        let reply = if ordinary && previous_motion.is_none() {
            self.execute_from(Access::OWNER, request, &control, &source)
        } else {
            crate::model::dispatch_with(
                self,
                Access::OWNER,
                request,
                EventOrigin::Model,
                &control,
                &source,
                if let Some(changes) = previous_motion {
                    super::redraw::motion_mode(changes)
                } else if array {
                    super::super::GestureMode::GroupCopies
                } else if unique_container {
                    super::super::GestureMode::UniqueContainer
                } else if regroup {
                    super::super::GestureMode::Regroup
                } else {
                    super::super::GestureMode::Normal
                },
                |doc, patch, results| {
                    // Guide-only and boundary gestures go through ordinary
                    // dispatch initially. Keep the same contact semantics.
                    if ordinary {
                        return Ok(false);
                    }
                    if patch.replaced_group.is_some()
                        || patch.regroup.as_ref().is_some_and(|g| g.grouping)
                    {
                        return Ok(false);
                    }
                    if scoped {
                        return doc.join_edited_members(patch, results, true);
                    }
                    if !patch.member_paths.is_empty() {
                        // Private component forks must remain independent. Never
                        // pass an edited child to the root placement planner.
                        if !patch.member_forks.is_empty()
                            || !patch.created.is_empty()
                            || !patch.definitions.is_empty()
                        {
                            return Ok(false);
                        }
                        return doc.join_edited_members(patch, results, false);
                    }
                    if !patch.additional_regroups.is_empty() {
                        return Regroup::join_many(doc, patch, results);
                    }
                    let Some(mut group) = patch.regroup.take() else {
                        return doc.join_drawing(patch, results, bound.as_deref(), draw_wire);
                    };
                    // Inspect precisely the poses that will be published (including
                    // inherited paint). Restore the original tree even on conflict.
                    group.apply(doc, true);
                    if !group.path.is_empty() {
                        let outcome = doc.join_members(
                            &group.path,
                            &group.members,
                            patch,
                            super::member_join::JoinKind::Dissolve,
                            results,
                        );
                        group.apply(doc, false);
                        group.weld = outcome?;
                        if let [Outcome::Reparented { parent, .. }] = results.as_mut_slice() {
                            *parent = group.parent_change();
                        }
                        let changed = !group.weld.pairs.is_empty();
                        patch.regroup = Some(group);
                        return Ok(changed);
                    }
                    for id in &group.members {
                        let member = &doc.objects[doc.index[id]].object;
                        patch.edited.push(Edit {
                            before: member.clone(),
                            after: member.clone(),
                            repaint: false,
                        });
                    }
                    let outcome = doc.join_loose(patch, results, None);
                    if let [Outcome::Reparented { parent, .. }] = results.as_slice() {
                        group.weld.pairs.clone_from(&parent.joined);
                    }
                    patch
                        .edited
                        .retain(|e| patch.geometry.contains_key(&e.after.id));
                    group.apply(doc, false);
                    patch.regroup = Some(group);
                    outcome
                },
            )
            .unwrap_or_else(|err| self.ctx.reply().failed(err))
        };
        if !reply.events.is_empty() {
            if let Some(sources) = sources {
                self.remember_copies(sources);
            }
        }
        reply
    }

    pub(super) fn loose(&self, o: &Object, mesh: &Mesh) -> bool {
        mesh.pictures().is_none() && o.prototype_id.is_none()
            && !self.shared.contains_key(&o.id) && self.editable_leaf(o, mesh)
    }

    pub(super) fn editable_leaf(&self, o: &Object, mesh: &Mesh) -> bool {
        let blocked = |name: &str| self.ctx.blocked_layers.contains(name);
        o.editable
            && !o.hidden
            && !o.locked
            && o.child_count == 0
            && !blocked(o.layer.as_deref().unwrap_or(DEFAULT_LAYER))
            && !blocked(DEFAULT_LAYER)
            && mesh.pictures().is_none_or(|images| images.iter().all(|p| !blocked(&p.layer)))
            && mesh
                .attributes()
                .is_none_or(|a| !attributes::assigned_layers(a).any(blocked))
    }

    pub(super) fn join_drawing(
        &mut self,
        patch: &mut Patch,
        results: &mut Vec<Outcome>,
        bound: Option<&str>,
        stroke: bool,
    ) -> Result<bool> {
        let Some(drawing) = patch.member_edit.take() else {
            return self.join_roots(patch, results, bound, stroke);
        };
        self.join_new_members(
            patch,
            results,
            drawing,
            super::member_join::JoinKind::Draw { bound, stroke },
        )
    }

    pub(super) fn join_paste(
        &mut self,
        patch: &mut Patch,
        results: &mut Vec<Outcome>,
    ) -> Result<bool> {
        let Some(paste) = patch.member_edit.take() else {
            return self.join_roots(patch, results, None, false);
        };
        self.join_new_members(patch, results, paste, super::member_join::JoinKind::Paste)
    }

    fn join_new_members(
        &mut self,
        patch: &mut Patch,
        results: &mut Vec<Outcome>,
        mut drawing: Box<super::MemberEdit>,
        kind: super::member_join::JoinKind<'_>,
    ) -> Result<bool> {
        drawing.apply(self, true);
        let weld = self.join_members(&drawing.path, &drawing.ids, patch, kind, results);
        drawing.apply(self, false);
        drawing.weld = weld?;
        let changed = !drawing.weld.pairs.is_empty();
        patch.member_edit = Some(drawing);
        Ok(changed)
    }

    pub(super) fn join_loose(
        &self,
        patch: &mut Patch,
        results: &mut Vec<Outcome>,
        bound: Option<&str>,
    ) -> Result<bool> {
        self.join_roots(patch, results, bound, false)
    }

    pub(super) fn join_roots(
        &self,
        patch: &mut Patch,
        results: &mut Vec<Outcome>,
        bound: Option<&str>,
        draw_wire: bool,
    ) -> Result<bool> {
        if !patch.created.is_empty() && !patch.edited.is_empty() {
            return Ok(false);
        }
        let created = !patch.created.is_empty();
        let multi = !patch.additional_regroups.is_empty();
        let released = patch.edited.len();
        let mut pairs = Vec::new();
        let mut lifted_rows = match results.as_slice() {
            [Outcome::Reparented { ids, .. }] => Some(super::array::LiftedRows::new(ids)),
            _ if multi => {
                let ids = patch
                    .edited
                    .iter()
                    .map(|e| e.after.id.clone())
                    .collect::<Vec<_>>();
                Some(super::array::LiftedRows::new(&ids))
            }
            _ => None,
        };
        let lifted = lifted_rows.is_some();
        let mut placements: std::collections::HashMap<_, _> = patch
            .edited
            .iter()
            .enumerate()
            .map(|(i, e)| (e.after.id.clone(), i))
            .collect();
        // Only a root dissolve may choose a measured neighbor over a lifted
        // member. Freeze the stationary set before earlier contacts add edits.
        let mut anchored = std::collections::HashSet::<&str>::new();
        if self.ctx.has_dimensions
            && (multi
                || matches!(results.as_slice(), [Outcome::Reparented { parent, .. }]
                if parent.before.is_some() && parent.after.is_none() && parent.path.is_empty()))
        {
            anchored.extend(
                self.dimensions
                    .iter()
                    .flat_map(|d| d.anchor_leaf_ids())
                    .filter(|id| !placements.contains_key(*id)),
            );
        }
        let mut measured_hosts = std::collections::HashSet::new();
        let mut joined = std::collections::BTreeSet::new();
        let mut work = 4_194_304usize;
        let mut topology_left = 131_072usize;
        let mut bytes = attributes::BUDGET;
        let mut changed = Vec::new();
        let mut contacts = Vec::new();
        let bounds = |o: &Object, m: &Mesh| -> Result<[Point; 2]> {
            Ok(placed(
                m.extent(),
                o.translation.unwrap_or_default(),
                Orientation::from(o),
            )?
            .bounds)
        };
        let mut consumed = std::collections::HashSet::new();
        // An array can contain a chain of contacts between brand-new copies.
        // Collapse those contacts first, before joining the existing drawing.
        // No existing references point into the new leaves.
        for i in 1..patch.created.len() {
            let (earlier, rest) = patch.created.split_at_mut(i);
            let current = &mut rest[0];
            let Some(mesh) = current
                .mesh
                .as_mut()
                .filter(|m| self.loose(&current.object, m))
            else {
                continue;
            };
            for other in earlier {
                if consumed.contains(&other.object.id) || current.object.layer != other.object.layer
                {
                    continue;
                }
                let Some(previous) = other.mesh.as_ref().filter(|m| self.loose(&other.object, m))
                else {
                    continue;
                };
                let [lo, hi] = bounds(&current.object, mesh)?;
                let [min, max] = bounds(&other.object, previous)?;
                if (0..3).any(|k| min[k] > hi[k] + 0.00005 || max[k] < lo[k] - 0.00005) {
                    continue;
                }
                let Some(plan) = topology::join::new_leaf(
                    (&current.object, mesh),
                    (&other.object, previous),
                    &mut work,
                )?
                else {
                    continue;
                };
                if plan.per_face_paint {
                    current.object.material = None
                }
                let (_, _, topics) = topology::apply(
                    mesh,
                    (&self.ctx.namespace, &current.object, None),
                    None,
                    None,
                    topology::Mutation::Join(plan),
                    1.,
                    (&mut topology_left, &mut bytes),
                )?;
                patch.attribute_topics.include(topics);
                consumed.insert(other.object.id.clone());
            }
        }
        for index in 0..(patch.created.len() + patch.edited.len()) {
            let (object, mesh) = if created {
                let new = &patch.created[index];
                if consumed.contains(&new.object.id) {
                    continue;
                }
                (&new.object, new.mesh.as_ref())
            } else {
                let o = &patch.edited[index].after;
                if joined.contains(&o.id) {
                    continue;
                }
                let mesh = patch
                    .geometry
                    .get(&o.id)
                    .map(|g| &g.after)
                    .or_else(|| self.objects[self.index[&o.id]].mesh.as_ref());
                (o, mesh)
            };
            let Some(mesh) = mesh.filter(|m| self.loose(object, m)) else {
                continue;
            };
            let [lo, hi] = bounds(object, mesh)?;
            let mut owner = object.clone();
            let mut next = mesh.clone();
            let mut result = None;
            let first = bound.and_then(|id| self.index.get(id)).copied();
            for at in contact_order(&self.objects, first, draw_wire || !mesh.has_rims()) {
                let item = &self.objects[at];
                work = work.checked_sub(1).ok_or_else(|| {
                    formo_api::Failure::new("limit", "Reduce the number of placements in the join.")
                })?;
                // Compare all moved members in their final positions. A neighbor
                // may already contain a previous contact from this same gesture.
                let id = &item.object.id;
                if joined.contains(id) {
                    continue;
                }
                // Each released member must test its own original bounds once.
                // Absorbing a later one now could miss a neighbor at its far end.
                if multi
                    && placements
                        .get(id)
                        .is_some_and(|&i| i > index && i < released)
                {
                    continue;
                }
                let o = placements
                    .get(id)
                    .map_or(&item.object, |&i| &patch.edited[i].after);
                if bound.is_some() && bound != Some(&o.id) && result.is_none() {
                    return fail(
                        "conflict",
                        "The line is no longer attached to its original owner.",
                    );
                }
                if o.id == object.id || item.container.is_some() || o.layer != object.layer {
                    continue;
                }
                let Some(other) = patch
                    .geometry
                    .get(id)
                    .map(|g| &g.after)
                    .or(item.mesh.as_ref())
                    .filter(|m| self.loose(o, m))
                else {
                    continue;
                };
                let [min, max] = bounds(o, other)?;
                if (0..3).any(|i| min[i] > hi[i] + 0.00005 || max[i] < lo[i] - 0.00005) {
                    continue;
                }
                // An authored object keeps its handle. For a new stroke the
                // first existing owner survives, even if it bridges two others.
                // On lifting a curved boundary reuse the stationary
                // definition, including its original curve and vertex IDs.
                let restore_arc = lifted
                    && result.is_none()
                    && !placements.contains_key(id)
                    && topology::join::restore_boundary(&next, other);
                let stationary_arc = !created
                    && result.is_none()
                    && !placements.contains_key(id)
                    && !next.has_rims()
                    && other.authored_curve();
                // Straight loose meshes use the same checked dissolve plan,
                // with the measured mesh as the base. Its original vertices
                // and every incident split still pass through transfer_vertices.
                let measured = lifted
                    && result.is_none()
                    && anchored.contains(id.as_str())
                    && !next.has_rims()
                    && !other.has_rims();
                let keep_stationary = restore_arc || stationary_arc || measured;
                let first = (created || keep_stationary) && result.is_none();
                let plan = if draw_wire
                    && first
                    && patch.created.len() == 1
                    && (other.has_rims() || next.has_rims())
                {
                    topology::join::draw_wire(
                        (o, other),
                        (&owner, &next),
                        &mut work,
                        bound.is_some(),
                    )?
                } else if restore_arc {
                    topology::join::reunite((o, other), (&owner, &next), &mut work)?
                } else if keep_stationary {
                    topology::join::plan((o, other), (&owner, &next), &mut work, lifted)?
                } else if first {
                    topology::join::new_leaf((o, other), (&owner, &next), &mut work)?
                } else {
                    topology::join::plan((&owner, &next), (o, other), &mut work, lifted)?
                };
                let Some(mut plan) = plan else {
                    continue;
                };
                // Once these meshes join, one UID cannot represent two
                // different scene masks, even when lifting only one group.
                if lifted && self.scenes.views.iter().any(|view| view.hidden(&owner) != view.hidden(o)) {
                    return fail(
                        "protected",
                        "A saved scene shows only one side of this shared edge.",
                    );
                }
                if multi {
                    if !Regroup::can_weld(&next) || !Regroup::can_weld(other) {
                        return fail(
                            "protected",
                            "Explode protected or curved contacts separately.",
                        );
                    }
                    pairs.push(if first {
                        [owner.id.clone(), o.id.clone()]
                    } else {
                        [o.id.clone(), owner.id.clone()]
                    });
                }
                let incoming_owner = (lifted && first).then(|| owner.id.clone());
                if first {
                    if keep_stationary {
                        if measured && !self.plugin_data.is_empty() {
                            measured_hosts.insert(id.as_str());
                        }
                        if let [Outcome::Reparented { parent, ids }] = results.as_mut_slice() {
                            parent.joined.push([owner.id.clone(), o.id.clone()]);
                            parent.members.clone_from(ids);
                        }
                        joined.insert(owner.id.clone());
                    }
                    owner = o.clone();
                    next = other.clone();
                } else {
                    if let Some(rim) = &plan.equator {
                        crate::model::dimensions::bind_equator(
                            &self.dimensions,
                            &[],
                            &o.id,
                            &owner.id,
                            rim,
                            &mut patch.transfers,
                        )?;
                    }
                    if other.has_rims() && next.has_rims() {
                        patch.curve_transfers.push(super::curve_ids::Transfer {
                            source: o.id.clone(),
                            owner: owner.id.clone(),
                            offset: next.curve_count(),
                            count: other.curve_count(),
                        });
                    }
                    joined.insert(o.id.clone());
                }
                if plan.per_face_paint {
                    owner.material = None;
                }
                // A previously edited source needs composition of its own
                // changes. Leave the selection unresolved in that case.
                let incoming = if lifted || created && !first && !patch.geometry.contains_key(id) {
                    plan.incoming.take()
                } else {
                    None
                };
                let (handle, change, topics) = topology::apply(
                    &mut next,
                    (&self.ctx.namespace, &owner, None),
                    None,
                    None,
                    topology::Mutation::Join(plan),
                    1.,
                    (&mut topology_left, &mut bytes),
                )?;
                if self.ctx.has_dimensions {
                    topology::transfer_vertices(
                        patch.vertex_maps.entry(owner.id.clone()).or_default(),
                        &change,
                    )?;
                }
                if lifted {
                    let source = incoming_owner.as_deref().unwrap_or(id);
                    if lifted_rows.as_mut().is_some_and(|rows| {
                        rows.join(&owner.id, source, &change, incoming.as_ref()).is_none()
                    }) {
                        lifted_rows = None;
                    }
                } else if let Some(rows) = incoming {
                    contacts.push(Contact {
                        owner: owner.id.clone(),
                        source: id.clone(),
                        stamp: change.after.clone(),
                        rows: std::sync::Arc::new(rows),
                    });
                }
                patch.attribute_topics.include(topics);
                result = Some(Outcome::TopologyChanged {
                    object: owner.clone(),
                    handle,
                    change: Box::new(change),
                });
            }
            let Some(result) = result else {
                if bound.is_some() {
                    return fail("conflict", "Pick the current boundary again.");
                }
                continue;
            };
            bounds(&owner, &next)?;
            let original = &self.objects[self.index[&owner.id]];
            let Some(before) = original.mesh.clone() else {
                return fail("placement", "Expected a loose mesh.");
            };
            patch.geometry.insert(
                owner.id.clone(),
                GeometryChange {
                    before,
                    after: next,
                },
            );
            if created || owner.id != object.id {
                if created {
                    consumed.insert(object.id.clone());
                }
                if let Some(&i) = placements.get(&owner.id) {
                    patch.edited[i].after = owner;
                } else {
                    placements.insert(owner.id.clone(), patch.edited.len());
                    patch.edited.push(Edit {
                        before: original.object.clone(),
                        after: owner,
                        repaint: false,
                    });
                }
            } else {
                patch.edited[index].after = owner;
            }
            changed.push(result);
        }
        if !consumed.is_empty() {
            patch.created.retain(|c| !consumed.contains(&c.object.id));
        }
        if changed.is_empty() && consumed.is_empty() {
            if bound.is_some() {
                return fail("conflict", "The original path is no longer editable.");
            }
            return Ok(false);
        }
        if !measured_hosts.is_empty() {
            // These survivors no longer pass through Removal::plan. Check
            // declared plugin links once, and only for confirmed contacts.
            crate::model::data::check_relocation(self, &self.plugin_data, &measured_hosts)?;
        }
        if !joined.is_empty() {
            // The relocation guard covers shared sources, dimensions,
            // plugin references and FM curve identifiers before publication.
            patch.edited.retain(|e| !joined.contains(&e.after.id));
            patch.geometry.retain(|id, _| !joined.contains(id));
            patch.vertex_maps.retain(|id, _| !joined.contains(id));
            changed.retain(|r| matches!(r, Outcome::TopologyChanged { object,.. } if !joined.contains(&object.id)));
            let ids = joined.into_iter().collect();
            let mut plan = if patch.curve_transfers.is_empty() {
                Removal::plan(self, ids, None, None, |_| Ok(()))?
            } else {
                Removal::curve_weld(self, ids, &patch.transfers)?
            };
            plan.contacts = contacts;
            patch.attribute_topics.include(plan.topics);
            patch.joined = Some(Box::new(plan));
        }
        if let Some(rows) = lifted_rows {
            rows.remember(patch);
        }
        if multi {
            Regroup::record_welds(patch, results, pairs)?;
        }
        if !lifted {
            changed.extend(patch.created.iter().map(|c| Outcome::Object {
                object: c.object.clone(),
            }));
            changed.extend(
                results.drain(..).filter(|v| {
                    matches!(v, Outcome::GuideAdded { .. } | Outcome::GuideMoved { .. })
                }),
            );
            *results = changed;
        }
        Ok(true)
    }
}
