// SPDX-License-Identifier: GPL-3.0-or-later
//! A single native move can change mesh rows and rigid sibling placements.
//! Keep the mesh handles in normal dispatch and stage the placements only
//! after the original occurrence paths and contacts have been checked.
use super::{fail, Document, MemberEdit, Result};
use crate::model::{
    geometry::{self, Orientation},
    hierarchy::{self, Pose},
    Access, GestureMode, RequestControl,
};
use formo_api::{
    Action, EditTargets, EventEntry, EventOrigin, EventSource, Failure, ObjectEdit, Outcome, Reply,
    Request, Step, Target, TopologyEdit,
};
use std::collections::{BTreeMap, HashSet};

fn invalid() -> Failure {
    Failure::new(
        "selection",
        "Select direct groups or instances in one open parent.",
    )
}

fn direct_child(target: &Target, route: &[String]) -> Result<String> {
    let (root, parent) = route.split_first().ok_or_else(invalid)?;
    match target {
        Target::Member { root_id, path }
            if root_id == root && path.len() == parent.len() + 1 && path.starts_with(parent) =>
        {
            path.last().cloned().ok_or_else(invalid)
        }
        _ => Err(invalid()),
    }
}

impl Document {
    pub(super) fn plan_member_edit(
        &mut self,
        mut request: Request,
        previous: Option<&std::sync::Arc<formo_api::Changes>>,
    ) -> Result<Reply> {
        if request.action != Action::Apply || request.steps.len() > formo_api::MAX_STEPS {
            return Err(invalid());
        }
        let Some(Step::EditObjects {
            targets: EditTargets::Items(items),
            edit,
        }) = request.steps.pop()
        else {
            return Err(invalid());
        };
        let Some(Target::Member { root_id, path }) = items.first() else {
            return Err(invalid());
        };
        let Some((_, parent)) = path.split_last() else {
            return Err(invalid());
        };
        if items.is_empty() || items.len() + request.steps.len() > formo_api::MAX_STEPS {
            return Err(invalid());
        }
        let route: Vec<_> = std::iter::once(root_id).chain(parent).cloned().collect();
        let sibling = |target: &Target| direct_child(target, &route);
        let ids = items.iter().map(sibling).collect::<Result<Vec<_>>>()?;
        let mut seen: HashSet<_> = ids.iter().cloned().collect();
        if seen.len() != ids.len() {
            return Err(invalid());
        }
        let property = matches!(
            edit,
            ObjectEdit::Paint { .. } | ObjectEdit::ClearPaint | ObjectEdit::AssignLayer { .. }
                | ObjectEdit::Rename { .. } | ObjectEdit::SetLocked { .. }
        );
        let create_layer = matches!((&edit, request.steps.as_slice()),
            (ObjectEdit::AssignLayer { layer }, [Step::DefineLayer { name }]) if layer == name);
        if property && (previous.is_some() || !request.steps.is_empty() && !create_layer) {
            return Err(invalid());
        }
        let mut moves = BTreeMap::new();
        for step in request.steps.iter().skip(usize::from(create_layer)) {
            let Step::EditTopology {
                target,
                scope: None,
                expected: Some(_),
                edit: local,
            } = step
            else {
                return Err(invalid());
            };
            let id = sibling(target)?;
            if !seen.insert(id.clone()) {
                return Err(invalid());
            }
            match (local, &edit) {
                (TopologyEdit::MoveElements { delta, .. } | TopologyEdit::MoveWithFolds { delta, .. }, ObjectEdit::Translate { .. }) => {
                    moves.insert(id, *delta);
                }
                (
                    TopologyEdit::RotateElements {
                        axis,
                        pivot,
                        degrees,
                        ..
                    } | TopologyEdit::RotateWithFolds {
                        axis,
                        pivot,
                        degrees,
                        ..
                    },
                    ObjectEdit::Rotate {
                        axis: other,
                        pivot: Some(center),
                        degrees: angle,
                    },
                ) if pivot == center
                    && degrees == angle
                    && match (axis, other) {
                        (
                            formo_api::RotationAxis::Direction(a),
                            formo_api::RotationAxis::Direction(b),
                        ) => a == b,
                        _ => {
                            matches!((axis.cardinal(), other.cardinal()), (Some((a,s)), Some((b,t))) if a.index()==b.index() && s==t)
                        }
                    } => {}
                _ => return Err(invalid()),
            }
        }
        let whole = request.steps.is_empty();
        let mode = if property {
            let layer = match &edit {
                ObjectEdit::AssignLayer { layer } => Some(layer.as_str()),
                _ => None,
            };
            GestureMode::ChildProperty(&route, layer)
        } else if whole {
            GestureMode::ChildMotion(&route, previous.map(AsRef::as_ref))
        } else if let Some(previous) = previous {
            super::redraw::motion_mode(previous)
        } else {
            GestureMode::Normal
        };
        let scale = request.unit.metres();
        crate::model::dispatch_with(
            self,
            Access::OWNER,
            request,
            EventOrigin::Model,
            &RequestControl::default(),
            &EventSource {
                entry: EventEntry::Workbench,
                plugin_command: None,
            },
            mode,
            |doc, patch, results| {
                let result = Outcome::Edited {
                    count: ids.len(),
                    first_id: ids[0].clone(),
                    last_id: ids[ids.len() - 1].clone(),
                };
                if property {
                    patch.member_property = Some(Box::new(doc.plan_member_property(&route, &ids, &edit)?));
                    results.push(result);
                    return Ok(false);
                }
                let mut affected = Vec::new();
                let poses = doc.child_poses(&route, &ids, &edit, scale, moves, &mut affected)?;
                if !whole {
                    doc.join_edited_members(patch, results, false)?;
                }
                let plan = patch
                    .member_edit
                    .get_or_insert_with(|| Box::new(MemberEdit::new(route.clone(), Vec::new())));
                if plan.path != route {
                    return Err(invalid());
                }
                plan.affected_definitions = affected;
                plan.poses = poses;
                results.push(result);
                Ok(true)
            },
        )
    }

    // Only the selection-layer builder may combine attributes on loose mesh
    // rows with layer changes on sibling placements. Keep general property
    // commands separate from geometry and never run the motion/join planner.
    pub(super) fn execute_member_layer_request(
        &mut self,
        request: Request,
        path: &[String],
        layer: &str,
    ) -> Reply {
        self.plan_member_layer(request, path, layer)
            .unwrap_or_else(|error| self.ctx.reply().failed(error))
    }

    fn plan_member_layer(
        &mut self,
        mut request: Request,
        path: &[String],
        layer: &str,
    ) -> Result<Reply> {
        if path.is_empty() || request.action != Action::Apply || request.steps.len() > formo_api::MAX_STEPS {
            return Err(invalid());
        }
        let mut ids = Vec::new();
        if matches!(request.steps.last(), Some(Step::EditObjects { .. })) {
            let Some(Step::EditObjects {
                targets: EditTargets::Items(items),
                edit: ObjectEdit::AssignLayer { layer: target },
            }) = request.steps.pop() else {
                return Err(invalid());
            };
            if target != layer || items.is_empty() || items.len() + request.steps.len() > formo_api::MAX_STEPS {
                return Err(invalid());
            }
            for item in items {
                ids.push(direct_child(&item, path)?);
            }
        }
        let mut seen: HashSet<_> = ids.iter().cloned().collect();
        if seen.len() != ids.len() {
            return Err(invalid());
        }
        for (i, step) in request.steps.iter().enumerate() {
            match step {
                Step::DefineLayer { name } if i == 0 && name == layer => continue,
                Step::EditTopology {
                    target, expected: Some(_), scope: None, edit: TopologyEdit::SetAttributes { .. },
                } if seen.insert(direct_child(target, path)?) => {}
                _ => return Err(invalid()),
            }
        }
        if seen.is_empty() {
            return Err(invalid());
        }
        crate::model::dispatch_with(
            self,
            Access::OWNER,
            request,
            EventOrigin::Model,
            &RequestControl::default(),
            &EventSource {
                entry: EventEntry::Workbench,
                plugin_command: None,
            },
            GestureMode::ChildProperty(path, Some(layer)),
            |doc, patch, results| {
                if !ids.is_empty() {
                    let edit = ObjectEdit::AssignLayer { layer: layer.to_owned() };
                    patch.member_property = Some(Box::new(doc.plan_member_property(path, &ids, &edit)?));
                    results.push(Outcome::Edited {
                        count: ids.len(),
                        first_id: ids[0].clone(),
                        last_id: ids[ids.len() - 1].clone(),
                    });
                }
                if !patch.member_paths.is_empty() {
                    patch.group_change = Some(formo_api::MemberChange {
                        path: path.to_vec(),
                        updated: patch.member_paths.keys().chain(&ids).cloned().collect(),
                        ..Default::default()
                    });
                }
                Ok(false)
            },
        )
    }

    fn child_poses(
        &self,
        route: &[String],
        ids: &[String],
        edit: &ObjectEdit,
        scale: f64,
        mut moves: BTreeMap<String, geometry::Point>,
        affected: &mut Vec<String>,
    ) -> Result<BTreeMap<String, Pose>> {
        let mut parent = &self.objects[*self.index.get(&route[0]).ok_or_else(invalid)?];
        let mut frame = parent.pose();
        for id in &route[1..] {
            parent = parent
                .children()
                .iter()
                .find(|c| &c.object.id == id)
                .ok_or_else(invalid)?;
            frame = frame.child(parent.pose())?;
        }
        // A rotated parent can still carry an exact world displacement.
        // Keep the full ancestor rounding check and prove the round trip below.
        let oblique = !frame.orientation.aligned();
        if frame.exact_origin.is_some_and(|v| v != frame.origin)
            || oblique && frame.orientation.linear() != frame.orientation.rows()
        {
            return fail(
                "precision",
                "Use an aligned parent for a mixed placement edit.",
            );
        }
        if let ObjectEdit::Translate { delta } = edit {
            // Local MoveElements vectors and the whole placement must
            // describe the same world stroke in the original input unit.
            for row in parent.children() {
                if let Some(local) = moves.remove(&row.object.id) {
                    let world = frame.child(row.pose())?;
                    if world.orientation.linear().inverse_axes().apply(*delta) != local {
                        return Err(invalid());
                    }
                }
            }
            if !moves.is_empty() {
                return Err(invalid());
            }
        }
        let inverse = Orientation::from_rows(frame.orientation.rows().transposed());
        let selected: HashSet<_> = ids.iter().collect();
        let budget = std::cell::Cell::new(65_536);
        let mut poses = BTreeMap::new();
        let mut linked = HashSet::new();
        let mut remaining = 65_536;
        for row in parent
            .children()
            .iter()
            .filter(|c| selected.contains(&c.object.id))
        {
            let occurrence = row.container.is_none() && row.source_id().is_some();
            if (!occurrence && row.container.is_none()) || row.object.translation.is_none() {
                return Err(invalid());
            }
            let old = row.pose();
            let before = frame.child(old)?;
            // With an oblique parent the unsnapped location and the displayed
            // location can differ. Prove the motion from both starting points.
            let base = before.exact_origin.unwrap_or(before.origin);
            let rebase = |point: geometry::Point, orientation| -> Result<Pose> {
                Ok(Pose {
                    origin: geometry::point(
                        inverse.apply(std::array::from_fn(|i| point[i] - frame.origin[i])),
                    )?,
                    orientation: inverse.after(orientation),
                    exact_origin: None,
                })
            };
            let (origin, exact, orientation, local) = match edit {
                ObjectEdit::Translate { delta } => {
                    let delta = delta.map(|x| x * scale);
                    let stored = geometry::translate(before.origin, delta)?;
                    let exact = std::array::from_fn(|i| base[i] + delta[i]);
                    let local = if oblique {
                        // Invert only the displacement. Preserve the local
                        // orientation and every unmoved coordinate.
                        Pose {
                            origin: geometry::translate_checked(
                                old.origin,
                                inverse.apply(delta),
                                inverse.offset_roundoff(delta),
                            )?,
                            ..old
                        }
                    } else {
                        rebase(stored, before.orientation)?
                    };
                    (stored, exact, before.orientation, local)
                }
                ObjectEdit::Rotate {
                    axis,
                    degrees,
                    pivot: Some(pivot),
                } if degrees.is_finite() => {
                    let turn = Orientation::about(*axis, *degrees)?;
                    let pivot = pivot.map(|x| x * scale);
                    let (stored, exact) = turn.pivoted(before.origin, pivot)?;
                    let exact = if oblique && base != before.origin {
                        turn.pivoted(base, pivot)?.1
                    } else {
                        exact
                    };
                    let orientation = turn.after(before.orientation);
                    let local = rebase(if oblique { exact } else { stored }, orientation)?;
                    (stored, exact, orientation, local)
                }
                _ => return Err(invalid()),
            };
            let mut after = frame.child(local)?;
            // On an unchanged axis the local file coordinate may already
            // be rounded (e.g. 100 mm along Z). Permit only the requested
            // coordinate or its direct storage result, never another drift.
            let composed = after.exact_origin.unwrap_or(after.origin);
            if after.origin != origin
                || after.orientation.linear() != orientation.linear()
                || oblique && geometry::point(exact)? != origin
                || oblique
                    && (0..3).any(|i| {
                        (composed[i] != exact[i] && composed[i] != origin[i])
                            || (origin[i] - exact[i]).abs() >= geometry::DISPLAY_TOLERANCE_M
                    })
            {
                return fail(
                    "precision",
                    "The local placement would change the world motion.",
                );
            }
            if exact != origin {
                after.exact_origin = Some(exact);
            }
            let check = |mesh: &crate::model::Mesh| {
                if mesh.attributes().is_some_and(|a| {
                    a.faces.iter().any(|f| f.protected || f.hidden)
                        || a.edges.iter().any(|e| e.protected)
                }) {
                    return fail("locked", "Keep protected descendants in place.");
                }
                Ok(())
            };
            if occurrence {
                check(self.check_occurrence(row, after, &mut linked, &mut remaining)?)?;
            } else {
                super::regroup::measure_branch(
                    self,
                    row,
                    after,
                    route.len(),
                    &budget,
                    super::regroup::BranchFamilies::CheckNow(&mut linked),
                    |o, mesh| {
                        if !self.editable_leaf(o, mesh) {
                            return fail("locked", "Keep protected descendants in place.");
                        }
                        check(mesh)
                    },
                )?;
            }
            if poses.insert(row.object.id.clone(), local).is_some() {
                return Err(hierarchy::ambiguous());
            }
        }
        if poses.len() != ids.len() {
            return Err(invalid());
        }
        affected.extend(
            linked
                .iter()
                .filter_map(|id| self.nested.get(id)?.visible.clone()),
        );
        Ok(poses)
    }
}
