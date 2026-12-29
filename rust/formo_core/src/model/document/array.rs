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

/// The workbench supplies one explicit world motion for the whole pick.
/// Keep the signed direction, pivot and angle exactly as submitted.
#[derive(PartialEq)]
enum CopyMotion<'a> {
    Translate(&'a [f64; 3]),
    Rotate {
        axis: &'a [f64; 3],
        pivot: &'a [f64; 3],
        degrees: &'a f64,
    },
}

fn copy_motion(step: &Step) -> Option<CopyMotion<'_>> {
    match step {
        Step::EditObjects {
            edit: ObjectEdit::Translate { delta },
            ..
        }
        | Step::TranslateGuide {
            delta, copy: true, ..
        } => Some(CopyMotion::Translate(delta)),
        Step::EditObjects {
            edit:
                ObjectEdit::Rotate {
                    axis: formo_api::RotationAxis::Direction(axis),
                    degrees,
                    pivot: Some(pivot),
                },
            ..
        }
        | Step::RotateGuide {
            axis: formo_api::RotationAxis::Direction(axis),
            degrees,
            pivot,
            copy: true,
            ..
        } => Some(CopyMotion::Rotate {
            axis,
            pivot,
            degrees,
        }),
        _ => None,
    }
}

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
                    ObjectEdit::Translate { .. } | ObjectEdit::Rotate { .. } | ObjectEdit::Mirror { .. },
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
                    if !copy_motion(guide).is_some_and(|motion| Some(motion) == copy_motion(step)) {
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
    // Only the first placement of a native member copy knows the original
    // picks. They are undo evidence, not part of the array's source identity.
    source_pick: Option<Arc<CopiedSelection>>,
}

impl Series {
    pub(super) fn paste(
        id: uuid::Uuid,
        path: &[String],
        placements: crate::model::ClipPlacements<'_>,
        source_pick: Option<Arc<CopiedSelection>>,
    ) -> Self {
        let frame = match placements {
            crate::model::ClipPlacements::Translate(_) => None,
            crate::model::ClipPlacements::Rotate { axis, pivot, .. } => Some([axis, pivot]),
        };
        Self {
            sources: vec![Source::Clipboard(id, path.to_vec(), frame)],
            positions: placements.len(),
            rotate: frame.is_some(),
            source_pick,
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
            source_pick: None,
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
        source_pick: None,
    })
}

/// A native copy may append to an existing mesh. Whole placements and
/// original element indices are separate so an empty hit never selects an owner.
#[derive(Clone, Default)]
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

/// During an explode, mark *stationary* rows. CopyRows::absorb keeps a
/// mark on a shared interval only if both sides are marked. Inverting the
/// result therefore includes a seam whenever either side was lifted.
pub(super) struct LiftedRows {
    members: BTreeSet<String>,
    stationary: std::collections::BTreeMap<String, CopyRows>,
}

impl LiftedRows {
    pub(super) fn new(ids: &[String]) -> Self {
        Self {
            members: ids.iter().cloned().collect(),
            stationary: Default::default(),
        }
    }

    // Consume join evidence immediately, in application order. A survivor
    // may itself be absorbed by a later neighbour in this same transaction.
    pub(super) fn join(
        &mut self,
        owner: &str,
        source: &str,
        change: &formo_api::TopologyChange,
        incoming: Option<&crate::model::topology::join::Incoming>,
    ) -> Option<()> {
        let rows = incoming?;
        let prior = self.stationary.remove(source);
        let mask = self
            .stationary
            .entry(owner.to_owned())
            .or_insert_with(|| CopyRows::new(change.input, !self.members.contains(owner)));
        mask.append(change)?;
        if self.members.contains(source) || prior.is_some() {
            mask.absorb(rows, prior)?;
        }
        Some(())
    }

    pub(super) fn remember(self, patch: &mut Patch) {
        if self.stationary.is_empty() {
            return;
        }
        let mut parts = std::collections::BTreeMap::new();
        for (owner, mut mask) in self.stationary {
            for mark in mask.edges.iter_mut().chain(&mut mask.faces) {
                *mark = !*mark;
            }
            let selected = mask.elements();
            if selected.is_empty() {
                return;
            }
            parts.insert(owner, selected);
        }
        patch.regroup_parts = Some(Arc::new(parts));
    }
}

impl Series {
    // Guide transforms may refer to a row appended earlier in a recipe.
    // Such a row was not picked in the pre-copy document.
    fn guide_sources(&self, before: usize) -> Option<Vec<usize>> {
        let mut seen = BTreeSet::new();
        let mut rows = Vec::new();
        for source in &self.sources {
            if let Source::Guide(index) = source {
                if *index >= before || !seen.insert(*index) {
                    return None;
                }
                rows.push(*index);
            }
        }
        Some(rows)
    }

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
    /// First top-level Move or Rotate copy. Dimensions and leaders stay put and rejoin
    /// the original selection only when this placement itself is undone.
    pub fn execute_copy_gesture_with_annotations(
        &mut self,
        request: Request,
        dimensions: Vec<usize>,
        labels: Vec<usize>,
    ) -> Reply {
        if let Err(error) = self.check_annotated_copy(&request, &dimensions, &labels) {
            return self.ctx.reply().failed(error);
        }
        let reply = self.execute_gesture(request);
        if let [event] = reply.events.as_slice() {
            if self.live_history_entry(event).is_some() {
                if let Some(batch) = self.undo.back_mut().and_then(|entry| entry.copies.as_mut()) {
                    batch.dimensions = dimensions.into_boxed_slice();
                    batch.labels = labels.into_boxed_slice();
                }
            }
        }
        reply
    }

    fn check_annotated_copy(
        &self,
        request: &Request,
        dimensions: &[usize],
        labels: &[usize],
    ) -> Result<()> {
        let invalid = || {
            formo_api::Failure::new(
                "invalid_request",
                "Copy one top-level selection with a single translation or rotation.",
            )
        };
        let steps = request.steps.as_slice();
        if request.action != Action::Apply
            || request.base.is_none()
            || self.ctx.editing_group
            || steps.len() > formo_api::MAX_STEPS
            || dimensions.is_empty() && labels.is_empty()
        {
            return Err(invalid());
        }
        let (last, rows) = steps.split_last().ok_or_else(invalid)?;
        let motion = copy_motion(last).ok_or_else(invalid)?;
        let selection = if is_copy(steps) {
            rows
        } else if guide_copies(steps) {
            steps
        } else {
            return Err(invalid());
        };
        // The normal gesture dispatcher verifies the aliases, exact mesh
        // handles and individual elements. Require one pick per original
        // owner. Neither a source nor a guide may be created by this request.
        let mut owners = BTreeSet::new();
        let mut guides = Vec::new();
        for step in selection {
            let owner = match step {
                Step::Duplicate {
                    target: Target::Id { id },
                    name: None,
                    ..
                } => id,
                Step::CopyElements {
                    target: Target::Id { id },
                    expected: Some(handle),
                    elements,
                    ..
                } if !elements.is_empty() && handle.path == std::slice::from_ref(id) => id,
                Step::TranslateGuide { index, .. } | Step::RotateGuide { index, .. }
                    if copy_motion(step).as_ref() == Some(&motion) =>
                {
                    guides.push(*index);
                    continue;
                }
                _ => return Err(invalid()),
            };
            if !self.index.contains_key(owner) || !owners.insert(owner) {
                return Err(invalid());
            }
        }
        self.check_retained_guides(&guides)?;
        self.check_retained_annotations(dimensions, labels)
    }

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

    /// Bind an appended batch to the exact first confirmation supplied by
    /// the live tool. Two independent copies from the same source must not
    /// be treated as a series just because their revisions are consecutive.
    pub fn confirmed_copy_selection(
        &mut self,
        base: &str,
        first: &str,
        count: usize,
        path: &[String],
    ) -> Option<CopiedSelection> {
        if base != self.ctx.revision() {
            return None;
        }
        let start = self.copy_start(first, count)?;
        let prefix = self.undo.len() - start - 1;
        if prefix > 0 {
            let batch = self.undo.back_mut()?.copies.as_mut()?;
            // A stale pane must not join independent pastes before the
            // geometry query below rejects its unrelated destination.
            if matches!(batch.series.sources.as_slice(),
                [Source::Clipboard(_, target, _)] if target != path)
            {
                return None;
            }
            batch.prefix.get_or_insert_with(|| (first.to_owned(), prefix));
        }
        self.copied_selection(base, first, count, path)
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
        self.copy_result(
            self.undo
                .range(start..)
                .map(|e| (&e.patch, e.output().as_ref())),
            &self.undo[start].copies.as_ref()?.series,
            path,
            false,
        )
    }

    /// Geometry-only callers cannot restore mixed selections.
    pub fn history_copy_selection(
        &self,
        event: &formo_api::Event,
        path: &[String],
    ) -> Option<CopiedSelection> {
        let (selection, guides) = self.history_copy_rows(event, path)?;
        guides.is_empty().then_some(selection)
    }

    /// Never restore only part of a selection containing annotations.
    pub fn history_copy_rows(
        &self,
        event: &formo_api::Event,
        path: &[String],
    ) -> Option<(CopiedSelection, Vec<usize>)> {
        let (selection, guides, dimensions, labels) =
            self.history_copy_rows_with_annotations(event, path)?;
        (dimensions.is_empty() && labels.is_empty()).then_some((selection, guides))
    }

    /// Resolve the live side of a replayed copy in its original edit context.
    /// Companion indices address stored document rows, never display order.
    /// Clear the entire selection if the geometry or guides cannot be proven.
    pub fn history_copy_rows_with_annotations(
        &self,
        event: &formo_api::Event,
        path: &[String],
    ) -> Option<(CopiedSelection, Vec<usize>, Vec<usize>, Vec<usize>)> {
        let entry = self.live_history_entry(event)?;
        let batch = entry.copies.as_ref()?;
        let series = &batch.series;
        for source in &series.sources {
            match source {
                Source::Mesh(..) | Source::Guide(_) if path.is_empty() => {}
                Source::Scoped(h, None, _) if h.path.split_last()?.1 == path => {}
                Source::Scoped(h, Some(formo_api::ComponentScope::Definition { .. }), _)
                    if h.path == path => {}
                Source::Clipboard(_, target, _) if target == path => {}
                _ => return None,
            }
        }
        if let Some((first, prefix)) = &batch.prefix {
            // The original receipts survive history replay. Their revisions
            // need not equal the new generation after undo/redo.
            let n = prefix + usize::from(event.action == Action::Redo);
            if !matches!(event.action, Action::Undo | Action::Redo) {
                return None;
            }
            let preceding = self.undo.len().checked_sub(n).and_then(|i| {
                let original = self.undo.get(i)?;
                if original.receipt.applied != *first {
                    return None;
                }
                self.history_copy_result(
                    self.undo.range(i..).map(|e| (&e.patch, e.output().as_ref())),
                    &original.copies.as_ref()?.series,
                    path,
                )
            });
            let (selection, guides) = preceding.unwrap_or_default();
            return Some((selection, guides, Vec::new(), Vec::new()));
        }
        let selection = match event.action {
            Action::Undo if batch.previous.is_empty() => {
                let Some((selection, guides)) = self.original_copy_selection(series) else {
                    return Some(Default::default());
                };
                return Some((
                    selection,
                    guides,
                    batch.dimensions.to_vec(),
                    batch.labels.to_vec(),
                ));
            }
            // Undo of a changed count restores the displaced array, not its
            // source. These patches are forward again, including definition swaps.
            Action::Undo => self.history_copy_result(
                batch
                    .previous
                    .iter()
                    .map(|(p, output)| (p, output.as_ref())),
                series,
                path,
            ),
            Action::Redo => self.history_copy_result(
                std::iter::once((&entry.patch, entry.output().as_ref())),
                series,
                path,
            ),
            _ => return None,
        };
        let (selection, guides) = selection.unwrap_or_default();
        Some((selection, guides, Vec::new(), Vec::new()))
    }

    // Every guide-copy step appends one stored row. Forward patches keep
    // their original guide_start, including displaced arrays restored on undo.
    fn history_copy_result<'a>(
        &self,
        patches: impl Iterator<Item = (&'a Patch, &'a Changes)> + Clone,
        series: &Series,
        path: &[String],
    ) -> Option<(CopiedSelection, Vec<usize>)> {
        let mut guides = Vec::new();
        if series.sources.iter().any(|s| matches!(s, Source::Guide(_))) {
            let first = patches.clone().next()?.0.guide_start?;
            let width = series.guide_sources(first)?.len();
            let mut start = first;
            for (i, (patch, output)) in patches.clone().enumerate() {
                let next = patch.guide_start?;
                if !output.guides_changed
                    || patch.guide_removal.is_some()
                    || !patch.guide_moves.is_empty()
                    || (i > 0 && next <= start)
                    || !(next - start).is_multiple_of(width)
                {
                    return None;
                }
                start = next;
            }
            let end = self.guides.len();
            if end <= start || !(end - start).is_multiple_of(width) || (end - first) / width > 129 {
                return None;
            }
            guides.extend(first..end);
            if width == series.sources.len() {
                return Some((CopiedSelection::default(), guides));
            }
        }
        Some((self.copy_result(patches, series, path, true)?, guides))
    }

    fn original_copy_selection(&self, series: &Series) -> Option<(CopiedSelection, Vec<usize>)> {
        // The live receipt and parent path were checked before resolving the original rows.
        // Never infer a source from the pasted IDs, even after a local weld.
        if let [Source::Clipboard(_, parent, _)] = series.sources.as_slice() {
            if parent.is_empty() {
                return None;
            }
            return Some((series.source_pick.as_deref()?.clone(), Vec::new()));
        }
        let mut selection = CopiedSelection::default();
        let mut seen = BTreeSet::new();
        for source in &series.sources {
            let (h, elements) = match source {
                Source::Mesh(id, None) => {
                    if !self.index.contains_key(id) || !seen.insert(id) {
                        return None;
                    }
                    selection.whole.push(id.clone());
                    continue;
                }
                Source::Mesh(id, Some((h, elements))) if h.path == std::slice::from_ref(id) => {
                    (h, elements)
                }
                Source::Scoped(h, _, elements) => (h, elements),
                Source::Guide(_) => continue,
                _ => return None,
            };
            // Only the exact pre-copy handle can interpret source row indices.
            let (root, children) = h.path.split_first()?;
            let mut row = self.objects.get(*self.index.get(root)?)?;
            for child in children {
                row = row.children().iter().find(|c| &c.object.id == child)?;
            }
            let id = &row.object.id;
            if row.container.is_some() || elements.is_empty() || !seen.insert(id) {
                return None;
            }
            let mesh = if children.is_empty() {
                self.local_mesh(row.source_id().unwrap_or(id)).ok()?
            } else if let Some(owner) = row.source_id() {
                &self.nested.get(owner)?.mesh
            } else {
                row.mesh.as_ref()?
            };
            let stamp = crate::model::topology::Snapshot::new(mesh).ok()?.stamp();
            let actual = crate::model::topology::handle(
                &self.ctx.namespace,
                &row.object,
                Some(h.path.clone()),
                stamp,
            );
            if actual != *h {
                return None;
            }
            selection.parts.insert(id.clone(), elements.clone());
        }
        Some((selection, series.guide_sources(self.guides.len())?))
    }

    fn copy_result<'a>(
        &self,
        patches: impl Iterator<Item = (&'a Patch, &'a Changes)> + Clone,
        series: &Series,
        path: &[String],
        include_whole: bool,
    ) -> Option<CopiedSelection> {
        let mut selection = CopiedSelection::default();
        let (initial, _) = patches.clone().next()?;
        if !initial.definitions.is_empty() {
            // A definition is swapped on publication. Its undo slot holds
            // the input mesh, and the live mesh covers the entire series.
            match series.sources.as_slice() {
                [Source::Scoped(h, Some(formo_api::ComponentScope::Definition { .. }), _)]
                    if h.path == path => {}
                [Source::Clipboard(_, target, _)] if target == path => {}
                _ => return None,
            }
            let (owner, before) = initial.definitions.iter().next()?;
            for (patch, _) in patches.clone() {
                if patch.definitions.len() != 1
                    || !patch.definitions.contains_key(owner)
                    || !patch.geometry.is_empty()
                    || patch.member_edit.is_some()
                {
                    return None;
                }
            }
            let after = match &initial.family {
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
        for (patch, output) in patches {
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
                selection.whole.extend(output.created.iter().cloned());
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
                    match series.sources.as_slice() {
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
        if pasted.is_empty()
            && selection.parts.is_empty()
            && (!include_whole || selection.whole.is_empty())
        {
            return None;
        }
        selection.whole.extend(pasted.into_iter().cloned());
        Some(selection)
    }
}

pub(super) struct Copies {
    series: Series,
    original_bound: usize,
    prefix: Option<(String, usize)>,
    // Undo evidence for the first placement, never part of Series identity.
    dimensions: Box<[usize]>,
    labels: Box<[usize]>,
    // Only the active forward patches, never their displaced history.
    previous: Vec<(Patch, Arc<Changes>)>,
}
impl Copies {
    pub(super) fn withdraw_previous(&mut self, doc: &mut Document) {
        for (patch, output) in self.previous.iter_mut().rev() {
            doc.backward(patch, output.created.len());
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
                prefix: None,
                dimensions: Box::default(),
                labels: Box::default(),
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
            Some(plan) => plan.series(None),
            None => sources(&request.steps).ok_or_else(conflict)?,
        };
        if series.sources != initial.series.sources || series.rotate != initial.series.rotate {
            return Err(conflict());
        }
        let mut old = vec![];
        let mut previous = vec![];
        for entry in self.undo.range(start..) {
            old.push(Arc::clone(entry.output()));
            previous.push((entry.patch.clone(), Arc::clone(entry.output())));
        }
        // Withdrawal also undoes the first card's session binding. The exact
        // clipboard series was checked above. Only a bound owner introduced by
        // this series may transfer its key, never an earlier source or peer.
        let starter = if matches!(series.sources.as_slice(),
            [Source::Clipboard(_, path, _)] if path.is_empty())
        {
            old.first().and_then(|out| out.created.first()).and_then(|first| {
                self.starters.iter().find_map(|(&key, id)| (id == first).then_some(key))
            })
        } else {
            None
        };
        let mut batch = Box::new(Copies {
            series,
            original_bound: initial.original_bound,
            prefix: None,
            dimensions: Box::default(),
            labels: Box::default(),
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
                if let Some(key) = starter {
                    let owner = patch.created.first().ok_or_else(conflict)?;
                    let id = &owner.object.id;
                    if doc.starters.contains_key(key)
                        || owner.mesh.is_none()
                        || patch.created.len() != batch.series.positions
                        || !patch.created.iter().all(|row| row.source_id() == Some(id.as_str()))
                    {
                        return Err(conflict());
                    }
                    // The normal forward/backward swaps carry the map through
                    // admission, rollback, undo, redo and subsequent relayouts.
                    let mut next = doc.starters.clone();
                    next.insert(key, id.clone());
                    patch.previous_starters = Some(Box::new(next));
                }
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
    // Both layouts use the same frozen import. Recreating its resources
    // after withdrawal is internal to replay, not an addition users observe.
    // Refuse a divergent resource set instead of dropping a layer or paint.
    if !old.iter().flat_map(|e| &e.layers_added).eq(&new.layers_added)
        || !old.iter().flat_map(|e| &e.materials_added).eq(&new.materials_added)
    {
        return fail("conflict", "Keep the original array's imported layers and materials.");
    }
    if !net.layers_added.is_empty() {
        net.layer_folders_changed = false;
        net.layers_added.clear();
    }
    net.materials_added.clear();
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
