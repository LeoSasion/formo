// SPDX-License-Identifier: GPL-3.0-or-later
//! Re-lay only the native copy gestures named by a confirmed revision range.
//! Reuse the normal planner on the original graph. No public undo is issued.
use super::{fail, Document, HistoryEntry, Patch, Result};
use crate::model::{Access, RequestControl};
use formo_api::{
    Action, Changes, EditTargets, Element, EventEntry, EventOrigin, EventSource, MeshHandle,
    ObjectEdit, Reply, Request, Step, Target,
};
use std::{collections::BTreeSet, sync::Arc};

pub(super) fn is_copy(steps: &[Step]) -> bool {
    let mut aliases = vec![];
    let mut guides = Vec::new();
    for step in steps {
        match step {
            Step::Duplicate {
                alias: Some(name), ..
            }
            | Step::CopyElements {
                alias: Some(name), ..
            } => {
                if !guides.is_empty() {
                    return false;
                }
                aliases.push(name);
            }
            Step::TranslateGuide { copy: true, .. } | Step::RotateGuide { copy: true, .. }
                if !aliases.is_empty() =>
            {
                guides.push(step)
            }
            Step::EditObjects {
                targets: EditTargets::Items(items),
                edit:
                    edit @ (ObjectEdit::Translate { .. }
                    | ObjectEdit::Rotate { .. }
                    | ObjectEdit::Mirror { .. }),
            } => {
                if aliases.is_empty()
                    || items.len() != aliases.len()
                    || !items.iter().zip(&aliases).all(
                        |(target, &name)| matches!(target, Target::Ref { alias } if alias == name),
                    )
                {
                    return false;
                }
                for guide in guides.drain(..) {
                    let same = match (edit, guide) {
                        (
                            ObjectEdit::Translate { delta },
                            Step::TranslateGuide { delta: shift, .. },
                        ) => delta == shift,
                        (
                            ObjectEdit::Rotate {
                                axis: formo_api::RotationAxis::Direction(axis),
                                degrees,
                                pivot: Some(pivot),
                            },
                            Step::RotateGuide {
                                axis: formo_api::RotationAxis::Direction(dir),
                                degrees: angle,
                                pivot: center,
                                ..
                            },
                        ) => axis == dir && degrees == angle && pivot == center,
                        _ => false,
                    };
                    if !same {
                        return false;
                    }
                }
                aliases.clear();
            }
            _ => return false,
        }
    }
    !steps.is_empty() && aliases.is_empty()
}

pub(super) fn guide_copies(steps: &[Step]) -> bool {
    !steps.is_empty()
        && steps.iter().all(|step| {
            matches!(
                step,
                Step::TranslateGuide { copy: true, .. } | Step::RotateGuide { copy: true, .. }
            )
        })
}

#[derive(PartialEq)]
pub(super) enum Source {
    Clipboard(uuid::Uuid, Vec<String>, Option<[[f64; 3]; 2]>),
    Mesh(String, Option<(MeshHandle, Vec<Element>)>),
    Guide(usize),
    Scoped(MeshHandle, Option<formo_api::ComponentScope>, Vec<Element>),
}

// Each position must use the same ordered selection. Only retain one set of
// handles, even when there are many copies of a large face selection.
pub(super) struct Series {
    sources: Vec<Source>,
    positions: usize,
    rotate: bool,
}

impl Series {
    pub(super) fn paste(
        id: uuid::Uuid,
        path: &[String],
        placements: crate::model::ClipPlacements<'_>,
    ) -> Self {
        let frame = match placements {
            crate::model::ClipPlacements::Translate(_) => None,
            crate::model::ClipPlacements::Rotate { axis, pivot, .. } => Some([axis, pivot]),
        };
        Self {
            sources: vec![Source::Clipboard(id, path.to_vec(), frame)],
            positions: placements.len(),
            rotate: frame.is_some(),
        }
    }
}

pub(super) fn scoped(steps: &[Step]) -> bool {
    !steps.is_empty()
        && steps.iter().all(|s| {
            matches!(
                s,
                Step::EditTopology {
                    edit: formo_api::TopologyEdit::CopyWithin { .. }
                        | formo_api::TopologyEdit::RotateWithin { .. },
                    ..
                }
            )
        })
}

pub(super) fn sources(steps: &[Step]) -> Option<Series> {
    if steps.len() <= formo_api::MAX_STEPS && scoped(steps) {
        let mut paths = std::collections::HashSet::new();
        let mut positions = None;
        let mut sources = Vec::new();
        let mut rotation = None;
        for step in steps {
            let Step::EditTopology {
                target,
                scope,
                expected: Some(h),
                edit,
            } = step
            else {
                return None;
            };
            let (elements, count, rotate) = match edit {
                formo_api::TopologyEdit::CopyWithin { elements, offsets } => {
                    (elements, offsets.len(), false)
                }
                formo_api::TopologyEdit::RotateWithin {
                    elements, degrees, ..
                } => (elements, degrees.len(), true),
                _ => return None,
            };
            if *rotation.get_or_insert(rotate) != rotate {
                return None;
            }
            let exact = match (target, scope) {
                (
                    Target::Member { root_id, path },
                    None | Some(formo_api::ComponentScope::Definition { expected: 1..=8192 }),
                ) => !path.is_empty() && h.path.iter().eq(std::iter::once(root_id).chain(path)),
                (Target::Id { id }, Some(formo_api::ComponentScope::Definition { expected })) => {
                    *expected > 0 && h.path == std::slice::from_ref(id)
                }
                _ => false,
            };
            if !exact
                || !paths.insert(&h.path)
                || !(1..=129).contains(&count)
                || *positions.get_or_insert(count) != count
            {
                return None;
            }
            sources.push(Source::Scoped(h.clone(), *scope, elements.clone()));
        }
        return Some(Series {
            sources,
            positions: positions?,
            rotate: rotation?,
        });
    }
    if steps.len() > formo_api::MAX_STEPS {
        return None;
    }
    let mut rotate = None;
    let mut first = Vec::new();
    let mut width = None;
    let mut pos = 0;
    for step in steps {
        let angular = match step {
            Step::EditObjects {
                edit: ObjectEdit::Rotate { .. },
                ..
            }
            | Step::RotateGuide { .. } => Some(true),
            Step::EditObjects {
                edit: ObjectEdit::Translate { .. },
                ..
            }
            | Step::TranslateGuide { .. } => Some(false),
            _ => None,
        };
        if let Some(angle) = angular {
            if *rotate.get_or_insert(angle) != angle {
                return None;
            }
        }
        let item = match step {
            Step::Duplicate {
                target: Target::Id { id },
                name: None,
                ..
            } => Source::Mesh(id.clone(), None),
            Step::CopyElements {
                target: Target::Id { id },
                expected: Some(h),
                elements,
                ..
            } => Source::Mesh(id.clone(), Some((h.clone(), elements.clone()))),
            Step::TranslateGuide {
                index, copy: true, ..
            }
            | Step::RotateGuide {
                index, copy: true, ..
            } => {
                if first.first() == Some(&Source::Guide(*index)) {
                    if *width.get_or_insert(first.len()) != pos {
                        return None;
                    }
                    pos = 0;
                }
                Source::Guide(*index)
            }
            Step::EditObjects {
                edit: ObjectEdit::Translate { .. } | ObjectEdit::Rotate { .. },
                ..
            } => {
                if *width.get_or_insert(first.len()) != pos {
                    return None;
                }
                pos = 0;
                continue;
            }
            _ => return None,
        };
        if width.is_none() {
            first.push(item);
        } else if first.get(pos) != Some(&item) {
            return None;
        }
        pos += 1;
    }
    if first.is_empty() || pos != 0 && pos != first.len() {
        return None;
    }
    let stride = first.len() + usize::from(matches!(first[0], Source::Mesh(..)));
    let positions = steps.len() / stride;
    (1..=129).contains(&positions).then_some(Series {
        sources: first,
        positions,
        rotate: rotate?,
    })
}

/// A native copy may append to an existing mesh. Whole placements and
/// original element indices are separate so an empty hit never selects an owner.
#[derive(Default)]
pub struct CopiedSelection {
    pub whole: Vec<String>,
    pub parts: std::collections::BTreeMap<String, Vec<Element>>,
}

// In the join planner every row is either retained, split or appended.
// Keep a mask only for the affected meshes, while answering the query.
struct CopyRows {
    edges: Vec<bool>,
    faces: Vec<bool>,
}

impl CopyRows {
    fn new(input: [usize; 3], copied: bool) -> Self {
        Self {
            edges: vec![copied; input[1]],
            faces: vec![copied; input[2]],
        }
    }

    fn changes<'a>(
        before: &crate::model::Mesh,
        after: &'a crate::model::Mesh,
    ) -> Option<&'a [formo_api::TopologyChange]> {
        if after.crossing().is_some() || after.equator().is_some() {
            return None;
        }
        let history = after.history()?;
        let stamp = match before.history().and_then(|h| h.last()) {
            Some(last) => last.after.clone(),
            None => crate::model::topology::Snapshot::new(before).ok()?.stamp(),
        };
        let index = history.iter().rposition(|h| h.before == stamp)?;
        Some(&history[index..])
    }

    fn split(&mut self, links: &[formo_api::Relation], count: usize) -> Option<()> {
        use formo_api::ElementKind::{Edge, Vertex};
        if self.edges.len() > count {
            return None;
        }
        // Keep the input order while resolving permutations of curve runs.
        let old = self.edges.len();
        self.edges.resize(count, true);
        let mut mapped = Vec::new();
        for link in links {
            match link.source.kind {
                Vertex if link.targets.len() == 1 => continue,
                Edge if link.source.index < old && !link.targets.is_empty() => {
                    let copied = self.edges[link.source.index];
                    mapped.extend(link.targets.iter().map(|&i| (i, copied)));
                }
                _ => return None,
            }
        }
        for (i, copied) in mapped {
            *self.edges.get_mut(i)? = copied;
        }
        Some(())
    }

    fn append(&mut self, change: &formo_api::TopologyChange) -> Option<()> {
        if self.edges.len() != change.input[1]
            || self.faces.len() != change.input[2]
            || self.faces.len() > change.output[2]
        {
            return None;
        }
        self.split(&change.relations, change.output[1])?;
        self.faces.resize(change.output[2], true);
        Some(())
    }

    fn absorb(
        &mut self,
        rows: &crate::model::topology::join::Incoming,
        mut previous: Option<Self>,
    ) -> Option<()> {
        if let Some(source) = &mut previous {
            source.split(&rows.splits, rows.edges.len())?;
            if source.faces.len() != rows.faces.len() {
                return None;
            }
        }
        // A reused row touching any stationary geometry stays stationary.
        for (i, &to) in rows.edges.iter().enumerate() {
            *self.edges.get_mut(to)? &= previous.as_ref().is_some_and(|p| p.edges[i]);
        }
        for (i, &to) in rows.faces.iter().enumerate() {
            *self.faces.get_mut(to)? &= previous.as_ref().is_some_and(|p| p.faces[i]);
        }
        Some(())
    }

    fn elements(self) -> Vec<Element> {
        let selected = |mask: Vec<bool>, kind| {
            mask.into_iter()
                .enumerate()
                .filter_map(move |(index, copied)| copied.then_some(Element { kind, index }))
        };
        selected(self.edges, formo_api::ElementKind::Edge)
            .chain(selected(self.faces, formo_api::ElementKind::Face))
            .collect()
    }
}

impl Series {
    fn accepts(&self, batch: &Self) -> bool {
        batch.sources.len() == self.sources.len()
            && batch.rotate == self.rotate
            && batch
                .sources
                .iter()
                .zip(&self.sources)
                .all(|(a, b)| match (a, b) {
                    // A weld turns a whole source into its verified original rows.
                    (Source::Mesh(a, part), Source::Mesh(b, source)) => {
                        a == b
                            && source.as_ref().is_none_or(|(_, elements)| {
                                part.as_ref().is_some_and(|(_, next)| elements == next)
                            })
                    }
                    (Source::Scoped(a, sa, ea), Source::Scoped(b, sb, eb)) => {
                        a.path == b.path && a.owner == b.owner && sa == sb && ea == eb
                    }
                    _ => a == b,
                })
    }
}

impl Document {
    // The same revision and source checks bind both re-layout and selection.
    fn copy_start(&self, first: &str, count: usize) -> Option<usize> {
        if !(1..=129).contains(&count) {
            return None;
        }
        let offset = self
            .undo
            .iter()
            .rev()
            .take(count)
            .position(|e| e.receipt.applied == first)?;
        let start = self.undo.len() - 1 - offset;
        let series = &self.undo[start].copies.as_ref()?.series;
        let mut positions = 0;
        for (i, entry) in self.undo.range(start..).enumerate() {
            let batch = entry.copies.as_ref()?;
            positions += batch.series.positions;
            if (i > 0 && !batch.previous.is_empty())
                || positions > count
                || entry.receipt.applied
                    != self
                        .ctx
                        .revision_at(self.ctx.generation.checked_sub((offset - i) as u64)?)
                || !series.accepts(&batch.series)
            {
                return None;
            }
        }
        (positions == count).then_some(start)
    }

    /// Recover only rows authored by the current native copy series. A join
    /// appends edges and faces, but splitting an old edge also appends rows.
    /// Carry those descendants with the old mesh, including on later appends.
    pub fn copied_selection(
        &self,
        base: &str,
        first: &str,
        count: usize,
        path: &[String],
    ) -> Option<CopiedSelection> {
        if base != self.ctx.revision() {
            return None;
        }
        let start = self.copy_start(first, count)?;
        let mut selection = CopiedSelection::default();
        let initial = &self.undo[start];
        if !initial.patch.definitions.is_empty() {
            // A definition is swapped on publication. Its undo slot holds
            // the input mesh, and the live mesh covers the entire series.
            match initial.copies.as_ref()?.series.sources.as_slice() {
                [Source::Scoped(h, Some(formo_api::ComponentScope::Definition { .. }), _)]
                    if h.path == path => {}
                [Source::Clipboard(_, target, _)] if target == path => {}
                _ => return None,
            }
            let (owner, before) = initial.patch.definitions.iter().next()?;
            for entry in self.undo.range(start..) {
                let patch = &entry.patch;
                if patch.definitions.len() != 1
                    || !patch.definitions.contains_key(owner)
                    || !patch.geometry.is_empty()
                    || patch.member_edit.is_some()
                {
                    return None;
                }
            }
            let after = match &initial.patch.family {
                Some(link) => &self.nested.get(&link.embedded)?.mesh,
                None => self.local_mesh(owner).ok()?,
            };
            let changes = CopyRows::changes(before, after)?;
            let mut mask = CopyRows::new(changes.first()?.input, false);
            for change in changes {
                mask.append(change)?;
            }
            let rows = mask.elements();
            if rows.is_empty() {
                return None;
            }
            selection.parts.insert(path.last()?.clone(), rows);
            return Some(selection);
        }
        let mut original = std::collections::BTreeMap::new();
        let mut pasted = BTreeSet::new();
        for entry in self.undo.range(start..) {
            let patch = &entry.patch;
            if patch.family.is_some() {
                return None;
            }
            let mut contacts = std::collections::BTreeMap::new();
            if let Some(joined) = &patch.joined {
                if joined.ids.len() != joined.contacts.len() {
                    return None;
                }
                for contact in &joined.contacts {
                    let source = &contact.source;
                    // A previously independent copy may now touch the array.
                    // It contributes copied rows rather than stationary rows.
                    if let Some(i) = selection.whole.iter().position(|id| id == source) {
                        selection.whole.swap_remove(i);
                        original.remove(source);
                    } else {
                        contacts.insert(
                            (&contact.owner, &contact.stamp),
                            (&contact.rows, original.remove(source)),
                        );
                    }
                }
            }
            if path.is_empty() {
                selection
                    .whole
                    .extend(entry.output().created.iter().cloned());
            }
            for (id, edit) in &patch.geometry {
                match patch.member_paths.get(id) {
                    Some(p) if p.split_last() == Some((id, path)) => {}
                    None if path.is_empty() => {}
                    _ => return None,
                }
                let changes = CopyRows::changes(&edit.before, &edit.after)?;
                let input = changes.first()?.input;
                let mask = original
                    .entry(id)
                    .or_insert_with(|| CopyRows::new(input, selection.whole.contains(id)));
                for change in changes {
                    mask.append(change)?;
                    if let Some((rows, prior)) = contacts.remove(&(id, &change.after)) {
                        selection.whole.retain(|owner| owner != id);
                        mask.absorb(rows, prior)?;
                    }
                }
            }
            if !contacts.is_empty() {
                return None;
            }
            if let Some(members) = &patch.member_edit {
                let weld = &members.weld;
                if members.path != path
                    || !members.removed.is_empty()
                    || !members.poses.is_empty()
                    || weld.copy_joins.len() != weld.pairs.len()
                {
                    return None;
                }
                if !members.ids.is_empty() {
                    match entry.copies.as_ref()?.series.sources.as_slice() {
                        [Source::Clipboard(_, target, _)] if target == path => {}
                        _ => return None,
                    }
                    pasted.extend(members.ids.iter());
                }
                for join in &weld.copy_joins {
                    // A clipboard row can receive another copy before either
                    // touches the original. Follow both sides in join order.
                    let incoming = pasted.remove(&join.source);
                    let prior = original.remove(&join.source);
                    let mask = original.entry(&join.owner).or_insert_with(|| {
                        CopyRows::new(join.change.input, pasted.contains(&join.owner))
                    });
                    mask.append(&join.change)?;
                    if !incoming || prior.is_some() {
                        mask.absorb(&join.rows, prior)?;
                    }
                }
            }
        }
        for (id, mask) in original {
            pasted.remove(id);
            if selection.whole.contains(id) {
                continue;
            }
            let rows = mask.elements();
            if rows.is_empty() {
                return None;
            }
            selection.parts.insert(id.clone(), rows);
        }
        if pasted.is_empty() && selection.parts.is_empty() {
            return None;
        }
        selection.whole.extend(pasted.into_iter().cloned());
        Some(selection)
    }
}

pub(super) struct Copies {
    series: Series,
    original_bound: usize,
    // Only the active forward patches, never their displaced history.
    previous: Vec<(Patch, usize)>,
}
impl Copies {
    pub(super) fn withdraw_previous(&mut self, doc: &mut Document) {
        for (patch, count) in self.previous.iter_mut().rev() {
            doc.backward(patch, *count);
        }
    }
    pub(super) fn restore_previous(&mut self, doc: &mut Document) {
        for (patch, _) in &mut self.previous {
            doc.forward(patch);
        }
    }
}
impl HistoryEntry {
    pub(super) fn output(&self) -> &Arc<Changes> {
        self.receipt
            .array_output
            .as_ref()
            .unwrap_or(&self.receipt.forward)
    }
}
impl Document {
    pub(super) fn previous_paste(&self, series: &Series, scoped: bool) -> Option<&[String]> {
        let entry = self.undo.back()?;
        if entry.receipt.applied != self.ctx.revision()
            || entry.copies.as_ref()?.series.sources != series.sources
        {
            return None;
        }
        if scoped {
            Some(&entry.output().members.as_ref()?.created)
        } else {
            Some(&entry.output().created)
        }
    }

    pub(super) fn remember_copies(&mut self, series: Series) {
        if let Some(entry) = self.undo.back_mut() {
            entry.copies = Some(Box::new(Copies {
                series,
                original_bound: entry.alternate_bound,
                previous: vec![],
            }));
        }
    }

    /// Workbench only. Both the first applied revision and the current base
    /// must match the confirmation. Recipes cannot request this operation.
    pub fn replace_copy_array(
        &mut self,
        access: Access,
        first: &str,
        count: usize,
        request: Request,
    ) -> Reply {
        self.relayout(access, first, count, request, None)
            .unwrap_or_else(|e| self.ctx.reply().failed(e))
    }

    pub(super) fn relayout(
        &mut self,
        access: Access,
        first: &str,
        count: usize,
        mut request: Request,
        paste: Option<super::clipboard::Paste<'_>>,
    ) -> Result<Reply> {
        if !access.remove || !access.history || !access.read || !access.write {
            return fail("permission", "Confirm the exact array to replace.");
        }
        let conflict =
            || formo_api::Failure::new("conflict", "The original array is no longer current.");
        if !(1..=129).contains(&count)
            || request.action != Action::Apply
            || request.base.as_deref() != Some(self.ctx.revision().as_str())
            || !self.redo.is_empty()
            || self
                .undo
                .back()
                .is_none_or(|e| Some(&e.receipt.applied) != request.base.as_ref())
            || request.steps.len() > formo_api::MAX_STEPS
            || if paste.is_some() {
                !request.steps.is_empty()
            } else {
                !(is_copy(&request.steps) || guide_copies(&request.steps) || scoped(&request.steps))
            }
        {
            return Err(conflict());
        }
        let start = self.copy_start(first, count).ok_or_else(conflict)?;
        let initial = self.undo[start].copies.as_ref().ok_or_else(conflict)?;
        let mut pos = 0;
        for step in &mut request.steps {
            match step {
                Step::CopyElements {
                    expected,
                    target: Target::Id { id },
                    ..
                } => {
                    let Some(Source::Mesh(owner, Some((handle, _)))) =
                        initial.series.sources.get(pos)
                    else {
                        return Err(conflict());
                    };
                    if owner != id || expected.as_ref().is_some_and(|h| h != handle) {
                        return Err(conflict());
                    }
                    *expected = Some(handle.clone());
                    pos += 1;
                }
                Step::EditTopology {
                    expected,
                    edit:
                        formo_api::TopologyEdit::CopyWithin { .. }
                        | formo_api::TopologyEdit::RotateWithin { .. },
                    ..
                } => {
                    let Some(Source::Scoped(h, _, _)) = initial.series.sources.get(pos) else {
                        return Err(conflict());
                    };
                    if expected.as_ref().is_some_and(|e| e != h) {
                        return Err(conflict());
                    }
                    *expected = Some(h.clone());
                    pos += 1;
                }
                Step::Duplicate { .. } => pos += 1,
                Step::EditObjects { .. } => pos = 0,
                _ => {}
            }
        }
        let series = match &paste {
            Some(plan) => plan.series(),
            None => sources(&request.steps).ok_or_else(conflict)?,
        };
        if series.sources != initial.series.sources || series.rotate != initial.series.rotate {
            return Err(conflict());
        }
        let mut old = vec![];
        let mut previous = vec![];
        for entry in self.undo.range(start..) {
            old.push(Arc::clone(entry.output()));
            previous.push((entry.patch.clone(), entry.output().created.len()));
        }
        let mut batch = Box::new(Copies {
            series,
            original_bound: initial.original_bound,
            previous,
        });
        let bound = self.fm_bound;
        self.fm_bound = batch.original_bound;
        batch.withdraw_previous(self);
        let source = EventSource {
            entry: EventEntry::Workbench,
            plugin_command: None,
        };
        let guides = guide_copies(&request.steps);
        let local = scoped(&request.steps);
        let family_mode = self.family_mode(&request.steps);
        let result = crate::model::dispatch_with(
            self,
            access,
            request,
            EventOrigin::Model,
            &RequestControl::default(),
            &source,
            if let Some(plan) = &paste {
                plan.mode()
            } else if !local && !guides {
                super::super::GestureMode::GroupCopies
            } else {
                family_mode
            },
            |doc, patch, results| {
                let topology = if paste.as_ref().is_some_and(|p| p.family.is_some()) {
                    false
                } else if paste.is_some() {
                    doc.join_paste(patch, results)?
                } else if local {
                    doc.join_edited_members(patch, results, true)?
                } else if guides {
                    false
                } else {
                    doc.join_loose(patch, results, None)?
                };
                patch.replaced_copies = old;
                Ok(topology)
            },
        );
        if result.as_ref().is_ok_and(|r| !r.events.is_empty()) {
            let entry = self.undo.back_mut().expect("committed copy batch");
            entry.alternate_bound = bound;
            entry.copies = Some(batch);
        } else {
            batch.restore_previous(self);
            self.fm_bound = bound;
        }
        result
    }
}

// A prior copy consumed by a later weld no longer exists at either
// endpoint. Compute the same net change for roots and scoped children.
fn transition_ids<'a>(
    prior: impl Iterator<Item = (&'a Vec<String>, &'a Vec<String>, &'a Vec<String>)> + Clone,
    created: &mut Vec<String>,
    updated: &mut Vec<String>,
    removed: &mut Vec<String>,
) {
    let mut copies = BTreeSet::new();
    let mut absorbed = BTreeSet::new();
    let mut touched = BTreeSet::new();
    for (added, changed, lost) in prior.clone() {
        copies.extend(added);
        for id in lost {
            if !copies.remove(id) {
                absorbed.insert(id);
            }
        }
        touched.extend(changed);
    }
    for id in prior.clone().flat_map(|(added, _, _)| added) {
        touched.remove(id);
    }
    // A pre-existing neighbor absent on both sides is unchanged. A
    // restored neighbor reappears even if it absorbed a new copy.
    for id in &absorbed {
        touched.remove(*id);
    }
    updated.retain(|id| !absorbed.contains(id));
    removed.retain(|id| !absorbed.remove(id));
    created.extend(absorbed.into_iter().cloned());
    for id in updated.iter().chain(removed.iter()) {
        touched.remove(id);
    }
    // Preserve placement order when undo restores the previous copies.
    removed.extend(
        prior
            .flat_map(|(added, _, _)| added)
            .filter(|id| copies.contains(*id))
            .cloned(),
    );
    updated.extend(touched.into_iter().cloned());
}

pub(in crate::model) fn transition(old: &[Arc<Changes>], new: &Changes) -> Result<Changes> {
    let mut net = new.clone();
    transition_ids(
        old.iter().map(|e| (&e.created, &e.updated, &e.removed)),
        &mut net.created,
        &mut net.updated,
        &mut net.removed,
    );
    let members = old.iter().filter_map(|e| e.members.as_ref());
    if let Some(first) = members.clone().next() {
        let next = net.members.get_or_insert_with(|| formo_api::MemberChange {
            path: first.path.clone(),
            ..Default::default()
        });
        if members.clone().any(|prior| prior.path != next.path) {
            return fail("conflict", "The array changed editing contexts.");
        }
        transition_ids(
            members.map(|e| (&e.created, &e.updated, &e.removed)),
            &mut next.created,
            &mut next.updated,
            &mut next.removed,
        );
    }
    for event in old {
        net.scenes_changed |= event.scenes_changed;
        net.guides_changed |= event.guides_changed;
        for topic in &event.topics {
            if !net.topics.contains(topic) {
                net.topics.push(*topic);
            }
        }
        for d in &event.definitions {
            if let Some(info) = net
                .definitions
                .iter_mut()
                .find(|x| x.prototype_id == d.prototype_id)
            {
                info.geometry |= d.geometry;
                info.placement |= d.placement;
                info.membership |= d.membership;
            } else {
                net.definitions.push(d.clone());
            }
        }
    }
    if net.reference_count() > formo_api::MAX_EVENT_REFERENCES
        || net.definitions.len() > formo_api::MAX_EVENT_DEFINITIONS
    {
        return fail("limit", "Too many affected copies.");
    }
    Ok(net)
}
