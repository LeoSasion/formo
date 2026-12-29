// SPDX-License-Identifier: GPL-3.0-or-later
//! The open path belongs to a document session. The FM and its undo
//! history contain model changes only.
use super::{Project, commands};
use formo_api::{Action, ComponentScope, Request, Step, Target, TopologyEdit};
use formo_core::model::display::Drawing;
use std::ops::Range;

#[derive(Default)]
pub(super) struct Scope {
    pub ids: Vec<String>,
    pub(super) family: Option<usize>,
}

pub(crate) struct Focus {
    pub names: Vec<String>,
    pub frame: Option<[[f64; 3]; 4]>,
    pub depth: usize,
    pub rows: Range<usize>,
    pub family: Option<usize>,
}

impl Focus {
    // The drawing is in parent-first depth order. Restrict each lookup to
    // immediate children in the previously resolved subtree.
    pub(super) fn locate(drawing: &Drawing<'_>, path: &[String]) -> Result<Self, String> {
        let items = &drawing.items;
        let mut current = Self {
            names: vec![],
            frame: None,
            depth: 0,
            rows: 0..items.len(),
            family: None,
        };
        for (level, id) in path.iter().enumerate() {
            let mut found = current
                .rows
                .clone()
                .filter(|&i| items[i].depth == level && items[i].object.id == *id);
            let index = found.next().ok_or("请选择当前编辑范围内的组。")?;
            let row = &items[index];
            if found.next().is_some() || !row.editable {
                return Err("无法编辑不明确、隐藏或锁定的组。".into());
            }
            if row.component
                && level + 1 == path.len()
                && row.object.child_count == 0
                && row
                    .definition
                    .and_then(|key| drawing.definitions.get(key))
                    .is_some_and(|definition| definition.pictures.is_none())
            {
                let mut count = 0;
                let mut parents = vec![true];
                for peer in items {
                    parents.truncate(peer.depth + 1);
                    let allowed = parents.last() == Some(&true) && peer.editable;
                    if peer.definition == row.definition {
                        if !allowed || !peer.component || peer.object.child_count != 0 {
                            return Err(
                                "共享定义中有锁定、隐藏或受保护的实例，不能一起编辑。".into()
                            );
                        }
                        count += 1;
                    }
                    parents.push(
                        allowed
                            && !peer.component
                            && peer.definition.is_none()
                            && peer.terrain.is_none(),
                    );
                }
                if count > 8192 {
                    return Err("共享实例超过 8192 个，不能一起编辑。".into());
                }
                current.family = Some(count);
                current.rows = index..index + 1;
            } else if !row.component && row.object.child_count > 0 && row.definition.is_none() {
                current.depth = level + 1;
                let end = (index + 1..current.rows.end)
                    .find(|&i| items[i].depth <= level)
                    .unwrap_or(current.rows.end);
                current.rows = index + 1..end;
            } else {
                return Err("请选择独立的组或几何组件。".into());
            }
            current.names.push(row.object.name.clone());
            let drawing = row.drawing_frame();
            let axis = |v| drawing.frame.apply(v);
            current.frame = Some([
                drawing.origin,
                axis([1., 0., 0.]),
                axis([0., 1., 0.]),
                axis([0., 0., 1.]),
            ]);
        }
        Ok(current)
    }

    pub(super) fn scope(&self, ids: Vec<String>) -> Scope {
        Scope {
            ids,
            family: self.family,
        }
    }
}

impl Scope {
    pub(super) fn target(&self, id: &str) -> Result<Target, String> {
        match self.ids.split_first() {
            None => Ok(Target::Id { id: id.into() }),
            Some((root, path)) if self.family.is_some() => {
                if self.ids.last().map(String::as_str) != Some(id) {
                    return Err("请在正在编辑的组件上重新选择。".into());
                }
                if path.is_empty() {
                    Ok(Target::Id { id: id.into() })
                } else {
                    Ok(Target::Member {
                        root_id: root.clone(),
                        path: path.to_vec(),
                    })
                }
            }
            Some((root, path)) => Ok(Target::Member {
                root_id: root.clone(),
                path: path
                    .iter()
                    .cloned()
                    .chain(std::iter::once(id.into()))
                    .collect(),
            }),
        }
    }
}

impl Project {
    // A move or rotation copy is normally expressed as temporary root aliases followed
    // by a placement. Fold just those exact runs into local mesh edits.
    // Replacements obtain original handles from the verified undo range.
    pub(super) fn bind_copies(
        &mut self,
        request: &mut Request,
        replacement: bool,
    ) -> Result<(), String> {
        use formo_api::{EditTargets, ObjectEdit};
        let invalid = "请重新选择组内的边或面，再按 M 或 Q 并配合 Ctrl 复制。";
        if request.action != Action::Apply
            || request.steps.is_empty()
            || request.steps.len() > formo_api::MAX_STEPS
        {
            return Err(invalid.into());
        }
        let mut sources = Vec::new();
        let mut offsets = Vec::new();
        let mut rotation = None;
        let mut angles = Vec::new();
        let mut pending = Vec::new();
        let mut aliases = std::collections::HashSet::new();
        for step in &request.steps {
            match step {
                Step::CopyElements {
                    target: Target::Id { id },
                    expected: None,
                    elements,
                    alias: Some(alias),
                } if aliases.insert(alias) => {
                    pending.push((id, elements, alias));
                }
                Step::EditObjects {
                    targets: EditTargets::Items(targets),
                    edit,
                } if !pending.is_empty() && targets.len() == pending.len() => {
                    for (i, ((id, elements, alias), target)) in
                        pending.drain(..).zip(targets).enumerate()
                    {
                        if !matches!(target,Target::Ref{alias:a} if a==alias) {
                            return Err(invalid.into());
                        }
                        if offsets.is_empty() && angles.is_empty() {
                            sources.push((id, elements));
                        } else if sources.get(i) != Some(&(id, elements)) {
                            return Err(invalid.into());
                        }
                    }
                    if targets.len() != sources.len() {
                        return Err(invalid.into());
                    }
                    match edit {
                        ObjectEdit::Translate { delta } if rotation.is_none() => {
                            offsets.push(*delta)
                        }
                        ObjectEdit::Rotate {
                            axis: formo_api::RotationAxis::Direction(axis),
                            degrees,
                            pivot: Some(center),
                        } if offsets.is_empty()
                            && *rotation.get_or_insert((*axis, *center)) == (*axis, *center) =>
                        {
                            angles.push(*degrees)
                        }
                        _ => return Err(invalid.into()),
                    }
                }
                _ => return Err(invalid.into()),
            }
        }
        if !pending.is_empty() || offsets.is_empty() && angles.is_empty() {
            return Err(invalid.into());
        }
        let mut seen = std::collections::HashSet::new();
        let mut steps = Vec::with_capacity(sources.len());
        for (id, elements) in sources {
            if !seen.insert(id) {
                return Err(invalid.into());
            }
            let target = self.scope.target(id)?;
            let expected = if replacement {
                None
            } else {
                Some(commands::observed_handle(
                    self,
                    request.base.as_deref(),
                    &target,
                )?)
            };
            steps.push(Step::EditTopology {
                target,
                expected,
                scope: self
                    .scope
                    .family
                    .map(|expected| ComponentScope::Definition { expected }),
                edit: if let Some((axis, pivot)) = rotation {
                    TopologyEdit::RotateWithin {
                        elements: elements.clone(),
                        axis: formo_api::RotationAxis::Direction(axis),
                        pivot,
                        degrees: angles.clone(),
                    }
                } else {
                    TopologyEdit::CopyWithin {
                        elements: elements.clone(),
                        offsets: offsets.clone(),
                    }
                },
            });
        }
        request.steps = steps;
        Ok(())
    }

    // Only the retained-selection job can detach several siblings. The
    // document rechecks that these are all and only the selected components
    // in model order, independently of the user's original pick order.
    pub(super) fn bind_unique_members(
        &mut self,
        request: &mut Request,
        geometry: &formo_core::model::CopiedSelection,
    ) -> Result<Vec<String>, String> {
        use formo_api::{EditTargets, ObjectEdit, Outcome, PreviewTargets};
        let invalid = "请重新选择当前组内的共享组件和一起选中的边、面或组。";
        if self.scope.ids.is_empty() || self.scope.family.is_some()
            || request.action != Action::Apply || request.operation_id.is_some()
            || request.base.as_deref() != Some(self.document.status().revision.as_str())
            || geometry.whole.len() + geometry.parts.len() > formo_api::MAX_OBJECT_EDITS
        {
            return Err(invalid.into());
        }

        // The allocator appends at most one Rename containing an ordered
        // subset. Never let extra, repeated or reordered names bind by index.
        let (steps, renamed, names): (&[Step], &[Target], &[String]) = match request.steps.as_slice() {
            [steps @ .., Step::EditObjects {
                targets: EditTargets::Items(items),
                edit: ObjectEdit::Rename { names },
            }] if !items.is_empty() && items.len() == names.len() => (steps, items, names),
            steps => (steps, &[], &[]),
        };
        if !(1..formo_api::MAX_STEPS).contains(&steps.len()) {
            return Err(invalid.into());
        }
        let mut whole: std::collections::HashSet<_> = geometry.whole.iter().collect();
        let mut rename = renamed.iter().zip(names).peekable();
        let mut ids = Vec::with_capacity(steps.len());
        let mut labels = Vec::with_capacity(steps.len());
        for step in steps {
            let Step::MakeUnique { target } = step else { return Err(invalid.into()) };
            let Target::Id { id } = target else { return Err(invalid.into()) };
            if !whole.remove(id) || geometry.parts.contains_key(id) {
                return Err(invalid.into());
            }
            ids.push(id.clone());
            labels.push(rename.next_if(|(other, _)| *other == target).map(|(_, name)| name));
        }
        if rename.next().is_some() || whole.len() + ids.len() != geometry.whole.len() {
            return Err(invalid.into());
        }
        if ids.len() == 1 {
            self.bind_scoped(request, false)?;
            return Ok(ids);
        }

        // Share definition reads within the API's per-query placement limit.
        // Resolve every handle before publishing any step to the write route.
        let mut bound = Vec::with_capacity(ids.len());
        for chunk in ids.chunks(formo_api::MAX_ANALYSES) {
            let targets = chunk.iter().map(|id| self.scope.target(id)).collect::<Result<_, _>>()?;
            let mut query = Request::new(Action::Query);
            query.base.clone_from(&request.base);
            query.steps.push(Step::ReadMeshes {
                targets: PreviewTargets::Items(targets),
                with_attributes: false,
            });
            let reply = self.document.execute(super::Access::READ, query);
            if let Some(error) = reply.error {
                return Err(super::failure(error));
            }
            let [Outcome::Meshes { instances, .. }] = reply.results.as_slice() else {
                return Err(invalid.into());
            };
            if instances.len() != chunk.len() {
                return Err(invalid.into());
            }
            for (id, row) in chunk.iter().zip(instances) {
                if row.handle.path.split_last() != Some((id, self.scope.ids.as_slice())) {
                    return Err(invalid.into());
                }
                bound.push(Step::MakeUniqueMember {
                    path: self.scope.ids.clone(),
                    id: id.clone(),
                    expected: row.handle.clone(),
                    name: labels[bound.len()].cloned(),
                });
            }
        }
        request.steps = bound;
        Ok(ids)
    }

    // Bind the actual occurrence, including all ancestors, before asking
    // for its handle. A selection in an open group must never fall through
    // to an object command on a root, even if IDs happen to coincide.
    pub(super) fn bind_scoped(
        &mut self,
        request: &mut Request,
        remove: bool,
    ) -> Result<bool, String> {
        if matches!(request.action, Action::Undo | Action::Redo) && request.steps.is_empty() {
            return Ok(false);
        }
        if request.action != Action::Apply
            || request.steps.is_empty()
            || request.steps.len() > formo_api::MAX_STEPS
        {
            return Err("请先退出当前编辑范围。".into());
        }
        if !remove && self.scope.family.is_none() {
            match request.steps.as_mut_slice() {
                [Step::Extrude { target, .. }] => {
                    let Target::Id { id } = target else {
                        return Err("请重新选择组内轮廓。".into());
                    };
                    *target = self.scope.target(id)?;
                    return Ok(true);
                }
                [Step::Get { target }, Step::Linework { .. }, ..]
                | [Step::Get { target }, Step::DrawCurve { center: None, .. }] => {
                    let Target::Id { id } = target else {
                        return Err("请重新选择组内线段。".into());
                    };
                    *target = self.scope.target(id)?;
                    request.steps.push(Step::PlaceMember {
                        path: self.scope.ids.clone(),
                    });
                    return Ok(true);
                }
                [
                    Step::Rectangle { .. }
                    | Step::Linework { .. }
                    | Step::RadialProfile { .. }
                    | Step::DrawCurve { .. },
                ] => {
                    request.steps.push(Step::PlaceMember {
                        path: self.scope.ids.clone(),
                    });
                    return Ok(true);
                }
                [Step::MakeUnique { target: Target::Id { id } }, tail @ ..] => {
                    // The name allocator can append a single rename of this
                    // same occurrence. Never fold unrelated edits into it.
                    let name = match tail {
                        [] => None,
                        [Step::EditObjects {
                            targets: formo_api::EditTargets::Items(targets),
                            edit: formo_api::ObjectEdit::Rename { names },
                        }] if names.len() == 1
                            && matches!(targets.as_slice(), [Target::Id { id: other }]
                                if other.as_str() == id.as_str())
                            => names.pop(),
                        _ => return Err("请只选择当前组内的一个共享组件实例。".into()),
                    };
                    let target = self.scope.target(id)?;
                    let expected = commands::observed_handle(self, request.base.as_deref(), &target)?;
                    request.steps = vec![Step::MakeUniqueMember {
                        path: self.scope.ids.clone(),
                        id: std::mem::take(id),
                        expected,
                        name,
                    }];
                    return Ok(true);
                }
                [Step::ComponentElements { name, selections }] => {
                    let [part] = selections.as_mut_slice() else {
                        return Err("请只选择当前组内一个散网格的边或面。".into());
                    };
                    if part.expected.is_some()
                        || !part.elements.iter().any(|e| matches!(
                            e.kind, formo_api::ElementKind::Edge | formo_api::ElementKind::Face
                        ))
                    {
                        return Err("请重新选择组内的边或面。".into());
                    }
                    let target = self.scope.target(&part.id)?;
                    part.expected = Some(commands::observed_handle(
                        self,
                        request.base.as_deref(),
                        &target,
                    )?);
                    request.steps = vec![Step::ComponentMembers {
                        path: self.scope.ids.clone(),
                        name: std::mem::take(name),
                        selections: std::mem::take(selections),
                    }];
                    return Ok(true);
                }
                [
                    Step::GroupElements {
                        whole,
                        name,
                        selections,
                    },
                    tail @ ..,
                ] if !selections.is_empty()
                    && selections.len() + whole.len() <= formo_api::MAX_GROUP_MEMBERS
                    && tail.len() == selections.len() =>
                {
                    for (part, step) in selections.iter_mut().zip(tail) {
                        if part.expected.is_some()
                            || !matches!(step,Step::EditTopology{
                            target:Target::Id{id},scope:None,expected:None,
                            edit:TopologyEdit::EraseElements{elements,keep_shared:true}
                        } if *id==part.id && *elements==part.elements)
                        {
                            return Err("请重新选择组内几何。".into());
                        }
                        let target = self.scope.target(&part.id)?;
                        part.expected = Some(commands::observed_handle(
                            self,
                            request.base.as_deref(),
                            &target,
                        )?);
                    }
                    // Closed direct children have no mesh handle or element
                    // rows. Only the native gesture accepts these entries.
                    selections.extend(whole.drain(..).map(|id| formo_api::ElementSelection {
                        id,
                        expected: None,
                        elements: Vec::new(),
                    }));
                    request.steps = vec![Step::GroupMembers {
                        path: self.scope.ids.clone(),
                        name: std::mem::take(name),
                        selections: std::mem::take(selections),
                    }];
                    return Ok(true);
                }
                [Step::GroupObjects { ids, name }]
                    if (1..=formo_api::MAX_GROUP_MEMBERS).contains(&ids.len()) =>
                {
                    // These IDs belong to direct children of the open parent.
                    // Batch resolves each as an entire group or leaf instance.
                    request.steps = vec![Step::GroupMembers {
                        path: self.scope.ids.clone(),
                        name: std::mem::take(name),
                        selections: ids
                            .drain(..)
                            .map(|id| formo_api::ElementSelection {
                                id,
                                expected: None,
                                elements: Vec::new(),
                            })
                            .collect(),
                    }];
                    return Ok(true);
                }
                [Step::Ungroup { id }] => {
                    request.steps = vec![Step::UngroupMember {
                        path: self.scope.ids.clone(),
                        id: std::mem::take(id),
                    }];
                    return Ok(true);
                }
                _ => {}
            }
        }
        if !remove && matches!(request.steps.first(), Some(Step::CopyElements { .. })) {
            self.bind_copies(request, false)?;
            return Ok(true);
        }
        if !remove && self.scope.family.is_none()
            && let [Step::Rename { target: Target::Id { id }, name }] = request.steps.as_slice()
        {
            request.steps = vec![Step::EditObjects {
                targets: formo_api::EditTargets::Items(vec![self.scope.target(id)?]),
                edit: formo_api::ObjectEdit::Rename { names: vec![name.clone()] },
            }];
            return Ok(true);
        }
        let mut unique = std::collections::HashSet::new();
        let steps = match request.steps.as_mut_slice() {
            [local @ .., Step::SetMemberVisibility { path, .. }]
                if !remove && self.scope.family.is_none() && *path == self.scope.ids =>
            {
                local
            }
            [
                local @ ..,
                Step::EditObjects {
                    targets: formo_api::EditTargets::Items(items),
                    edit:
                        formo_api::ObjectEdit::Translate { .. } | formo_api::ObjectEdit::Rotate { .. }
                        | formo_api::ObjectEdit::Paint { .. } | formo_api::ObjectEdit::ClearPaint
                        | formo_api::ObjectEdit::AssignLayer { .. }
                        | formo_api::ObjectEdit::Rename { .. } | formo_api::ObjectEdit::SetLocked { .. },
                },
            ] if !remove && self.scope.family.is_none() && !items.is_empty() => {
                for target in items {
                    let Target::Id { id } = target else {
                        return Err("请重新选取同一父组中的子组。".into());
                    };
                    *target = self.scope.target(id)?;
                }
                if matches!(local, [Step::DefineLayer { .. }]) {
                    // Only an assignment to this same new layer is accepted by the kernel.
                    return Ok(true);
                }
                local
            }
            all => all,
        };
        for step in steps {
            let Step::EditTopology {
                target,
                scope,
                expected,
                edit,
            } = step
            else {
                return Err("当前操作需要先退出组或组件。".into());
            };
            let Target::Id { id } = target else {
                return Err("请重新选择组内几何。".into());
            };
            let cut = matches!(
                edit,
                TopologyEdit::CutFace { .. } | TopologyEdit::CutAcross { .. }
            );
            if scope.is_some()
                || self.scope.family.is_some() && matches!(edit, TopologyEdit::RoundCorner { .. })
                || expected.is_some() != cut
                || !unique.insert(id.clone())
                || matches!(edit, TopologyEdit::EraseElements { .. }) != remove
            {
                return Err("请重新核对组内选区。".into());
            }
            *target = self.scope.target(id)?;
            *scope = self
                .scope
                .family
                .map(|expected| ComponentScope::Definition { expected });
            if !cut {
                *expected = Some(commands::observed_handle(
                    self,
                    request.base.as_deref(),
                    target,
                )?);
            }
        }
        Ok(true)
    }
}
