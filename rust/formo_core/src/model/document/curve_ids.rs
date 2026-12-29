// SPDX-License-Identifier: GPL-3.0-or-later
//! Keep the public FM curve numbers when ordered runs change owners.
//! Only a change to a surviving binding promotes legacy numbering. Subsequent
//! edits exchange the affected rows with the transaction's history entry.
use super::{Document, Patch, Result};
use crate::model::{fm, hierarchy};
use formo_api::Failure;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

fn invalid() -> Failure {
    Failure::new(
        "protected_curve",
        "Cannot preserve the original curve identifiers.",
    )
}

#[derive(Clone, Debug)]
pub(in crate::model) struct Transfer {
    pub source: String,
    pub owner: String,
    pub offset: u8,
    pub count: u8,
}

#[derive(Clone, Debug, Default)]
pub(in crate::model) struct Delta(BTreeMap<String, Option<Arc<[u64]>>>);

impl Delta {
    pub(super) fn swap(&mut self, table: &mut fm::CurveTable) {
        for (id, next) in &mut self.0 {
            *next = match next.take() {
                Some(row) => table.insert(id.clone(), row),
                None => table.remove(id),
            };
        }
    }
}

// Resolved against the original tree before applying the candidate patch.
// A shared component has distinct editor and FM handles. Only FM order
// determines the key of its single curve row.
pub(super) struct Frozen {
    legacy: Option<fm::CurveTable>,
    successors: Vec<(String, String)>,
}

impl Document {
    fn curve_rows(&self) -> impl Iterator<Item = (&str, usize)> {
        let tree = hierarchy::FileTree::new(&self.objects, &self.index, &self.shared);
        hierarchy::walk(&self.objects).chain(&self.kept).filter_map(move |row| {
            let mesh = row.mesh.as_ref()?;
            (mesh.has_rims() && tree.defines(row))
                .then(|| (row.object.id.as_str(), usize::from(mesh.curve_count())))
        })
    }

    pub(super) fn validate_curve_table(&self) -> Result<()> {
        if self.curves.is_empty() {
            return Ok(());
        }
        let mut seen = HashSet::new();
        let mut rows = 0;
        for (id, count) in self.curve_rows() {
            let ids = self.curves.get(id).ok_or_else(invalid)?;
            if count == 0
                || ids.len() != count
                || ids
                    .iter()
                    .any(|&v| v == 0 || v > i64::MAX as u64 || !seen.insert(v))
            {
                return Err(invalid());
            }
            rows += 1;
        }
        if rows != self.curves.len() {
            return Err(invalid());
        }
        Ok(())
    }

    // Inserting in an earlier parent can make the new occurrence the FM
    // writer. A first mount shares a visible root. Later mounts can replace
    // an existing embedded anchor, even in a family without a visible root.
    fn inserted_peers<'a>(&'a self, patch: &'a Patch) -> impl Iterator<Item = (&'a str, &'a str)> {
        patch
            .mounts
            .iter()
            .filter_map(|m| match &m.kind {
                hierarchy::MountKind::Create(Some(id))
                    if patch.member_edit.is_some()
                        && m.mesh.has_rims()
                        && self.index.contains_key(id) =>
                {
                    Some((id.as_str(), m.embedded.id.as_str()))
                }
                _ => None,
            })
            .chain(patch.earlier_instances.iter().filter_map(|(prev, next)| {
                self.nested
                    .get(&prev.id)
                    .filter(|n| n.mesh.has_rims())
                    .map(|_| (prev.id.as_str(), next.id.as_str()))
            }))
    }

    // Placement, painting and parameter-only edits leave the table intact.
    // Revisit file order only for ownership changes or a change to the runs.
    pub(super) fn curve_changes(&self, patch: &Patch) -> bool {
        if patch.piece_swap.is_some() || !patch.curve_transfers.is_empty()
            || !patch.curve_retained.is_empty()
            || !patch.curve_groups.is_empty()
            || patch.removal.as_ref().is_some_and(|r| r.bind_curves)
            || patch.relocation.is_some() || patch.replacement.is_some()
            || patch.regroups().any(|g| g.bind_curves)
            // A private copy of an existing placement inserts a definition
            // in file order, even when the copied mesh has no curves itself.
            || !patch.forks.links.is_empty()
            || !patch.member_forks.is_empty()
            || self.inserted_peers(patch).next().is_some()
            // Removing an entire loose member shifts ordinals just like a
            // reviewed child. Both paths validate the exact rows in prepare_removal.
            || patch.member_edit.as_ref().is_some_and(|p| !p.removed.is_empty())
            // A fresh embedded definition can precede a legacy cylinder or
            // authored curve. Snapshot the writer's original numbering and
            // use the ordinary reversible table only if ordinals would shift.
            || patch.mounts.iter().any(|m| {
                matches!(m.kind, hierarchy::MountKind::Create(None)) && m.mesh.has_rims()
            })
        {
            return true;
        }
        (!self.curves.is_empty() || !self.kept.is_empty())
            && (!self.kept.is_empty() && !patch.created.is_empty()
                || patch.removal.is_some()
                || patch.joined.is_some()
                || patch.regroup.is_some()
                || patch.member_edit.is_some()
                || patch.group_change.is_some()
                || patch.replaced_group.is_some()
                || patch.family.is_some()
                || !patch.definitions.is_empty()
                || !patch.forks.is_empty()
                || !patch.mounts.is_empty()
                || hierarchy::walk(&patch.created)
                    .any(|row| row.mesh.as_ref().is_some_and(|m| m.has_rims()))
                || patch
                    .geometry
                    .values()
                    .any(|edit| edit.before.curve_count() != edit.after.curve_count()))
    }

    pub(super) fn freeze_curves(&self, patch: &Patch) -> Option<Frozen> {
        if !self.curve_changes(patch) {
            return None;
        }
        let mut moves = self
            .inserted_peers(patch)
            .chain(patch.replacement.iter().flat_map(|g| g.curve_successors()))
            .chain(patch.relocation.iter().flat_map(|g| g.curve_successors()))
            .chain(patch.regroups().flat_map(|g| g.curve_successors()))
            .chain(patch.removal.iter().flat_map(|r| r.curve_successors()))
            .chain(patch.member_edit.iter().flat_map(|m| {
                m.transfers
                    .curves
                    .iter()
                    .map(|(a, b)| (a.as_str(), b.as_str()))
            }))
            .peekable();
        let mut frozen = Frozen {
            legacy: None,
            successors: Vec::new(),
        };
        if self.curves.is_empty() || moves.peek().is_some() {
            let tree = hierarchy::FileTree::new(&self.objects, &self.index, &self.shared);
            if self.curves.is_empty() {
                frozen.legacy = Some(fm::existing_curves(&tree, &self.kept, self.workbench.as_ref()));
            }
            frozen
                .successors
                .extend(moves.map(|(old, next)| (tree.owner(old).to_owned(), next.to_owned())));
        }
        Some(frozen)
    }

    // Run on the validated candidate geometry, before observers or FM output.
    // Zero denotes a run from this gesture, never an existing identifier.
    pub(super) fn bind_curves(&mut self, patch: &mut Patch, snapshot: Frozen) -> Result<()> {
        let Frozen {
            legacy: frozen,
            successors,
        } = snapshot;
        let original = frozen.as_ref().unwrap_or(&self.curves);
        let mut pending = BTreeMap::<String, Vec<u64>>::new();
        let mut retired = HashSet::new();
        let mut used = HashSet::new();
        for &n in original.values().flat_map(|row| row.iter()) {
            if n == 0 || !used.insert(n) {
                return Err(invalid());
            }
        }
        for (id, slots) in &patch.curve_retained {
            let row = original.get(id).ok_or_else(invalid)?;
            if !slots.is_empty() {
                let ids = slots
                    .iter()
                    .map(|&s| {
                        if s == 0 {
                            Ok(0)
                        } else {
                            row.get(usize::from(s) - 1).copied().ok_or_else(invalid)
                        }
                    })
                    .collect::<Result<Vec<_>>>()?;
                pending.insert(id.clone(), ids);
            }
        }
        // An extracted run keeps its number only if the original actually lost
        // it. A boundary shared with a surviving face is an independent copy.
        for (source, child, slots) in &patch.curve_groups {
            let Some(kept) = patch.curve_retained.get(source) else {
                continue;
            };
            let row = original.get(source).ok_or_else(invalid)?;
            let ids = slots
                .iter()
                .map(|&slot| {
                    if kept.contains(&slot) {
                        Ok(0)
                    } else {
                        row.get(usize::from(slot) - 1).copied().ok_or_else(invalid)
                    }
                })
                .collect::<Result<Vec<_>>>()?;
            if pending.insert(child.clone(), ids).is_some() {
                return Err(invalid());
            }
        }
        for transfer in &patch.curve_transfers {
            let Transfer {
                owner,
                source,
                offset,
                count,
            } = transfer;
            if source == owner
                || !retired.insert(source.as_str())
                || retired.contains(owner.as_str())
            {
                return Err(invalid());
            }
            let mut moved = pending
                .remove(source)
                .unwrap_or_else(|| original.get(source).map_or_else(Vec::new, |v| v.to_vec()));
            let dest = pending
                .entry(owner.clone())
                .or_insert_with(|| original.get(owner).map_or_else(Vec::new, |v| v.to_vec()));
            if moved.is_empty()
                || moved.len() > usize::from(*count)
                || dest.len() > usize::from(*offset)
            {
                return Err(invalid());
            }
            moved.resize(usize::from(*count), 0);
            dest.resize(usize::from(*offset), 0);
            dest.extend(moved);
        }
        // Use the same writer as FM, even if the clipboard addresses a
        // different visible peer. Only exact mesh handoffs enter this list.
        if !successors.is_empty() {
            let tree = hierarchy::FileTree::new(&self.objects, &self.index, &self.shared);
            // Replacing the first instance may give its ID to another
            // definition in the very same transaction. Establish the full
            // permutation before assigning even one curve to a new key.
            let moved: HashSet<_> = successors.iter()
                .filter(|(old, target)| old.as_str() != tree.owner(target))
                .map(|(old, _)| old.as_str()).collect();
            let simultaneous = patch.replacement.is_some() && pending.is_empty();
            for (source, target) in &successors {
                let old = source.as_str();
                let new = tree.owner(target);
                let ids = original.get(old).ok_or_else(invalid)?;
                if old == new {
                    continue;
                }
                if original.contains_key(new) && !(simultaneous && moved.contains(new))
                    || !simultaneous && pending.contains_key(old)
                    || !retired.insert(old)
                    || pending.insert(new.to_owned(), ids.to_vec()).is_some()
                {
                    return Err(invalid());
                }
            }
            if simultaneous {
                retired.retain(|id| !pending.contains_key(*id));
            }
        }
        // Wrapping can change which occurrence writes a shared prototype.
        // Reject an unplanned handoff even if the successor has equal geometry.
        // Only a recorded join or extraction may retire the original owner.
        let mut required = HashSet::new();
        if patch.relocation.is_some() || patch.replacement.is_some() {
            required.extend(original.keys().map(String::as_str).filter(|id| !retired.contains(id)));
        }
        if patch.regroup.is_some() {
            let joined: HashSet<_> = patch.regroups()
                .flat_map(|g| &g.weld.pairs)
                .map(|p| p[0].as_str())
                .collect();
            for id in original.keys() {
                if !retired.contains(id.as_str())
                    && !joined.contains(id.as_str())
                    && !patch.curve_retained.get(id).is_some_and(Vec::is_empty)
                {
                    required.insert(id.as_str());
                }
            }
        }
        // For a local extraction or erasure, keep the old format whenever
        // its own numbering pass still produces every surviving binding.
        // Newly copied runs have no previous number to compare against.
        if frozen.is_some() && patch.curve_transfers.is_empty() {
            let tree = hierarchy::FileTree::new(&self.objects, &self.index, &self.shared);
            let generated = fm::existing_curves(&tree, &self.kept, self.workbench.as_ref());
            if required.iter().all(|id| generated.contains_key(*id))
                && pending.keys().all(|id| generated.contains_key(id))
                && generated.iter().all(|(id, row)| {
                    let prior = pending
                        .get(id)
                        .map(Vec::as_slice)
                        .or_else(|| original.get(id).map(AsRef::as_ref))
                        .unwrap_or_default();
                    row.len() >= prior.len()
                        && prior
                            .iter()
                            .zip(row.iter())
                            .all(|(&a, &b)| a == 0 || a == b)
                })
            {
                return Ok(());
            }
        }
        let mut delta = Delta::default();
        let mut remaining = self
            .curves
            .keys()
            .map(String::as_str)
            .collect::<HashSet<_>>();
        // A fresh block distinct from legacy authored IDs. Sparse imported
        // values, including those retired by this operation, stay reserved.
        let mut fresh = (1_u64 << 40)..(1_u64 << 53);
        for (id, count) in self.curve_rows() {
            if retired.contains(id) || count == 0 {
                return Err(invalid());
            }
            remaining.remove(id);
            required.remove(id);
            let old = original.get(id);
            let next = pending.remove(id);
            if next.is_none() && old.is_some_and(|v| v.len() == count) {
                if frozen.is_some() {
                    delta.0.insert(id.into(), old.cloned());
                }
                continue;
            }
            if next.as_ref().is_some_and(|v| v.len() > count) {
                return Err(invalid());
            }
            let mut ids = next.unwrap_or_else(|| old.map_or_else(Vec::new, |r| r.to_vec()));
            ids.resize(count, 0);
            for n in ids.iter_mut().filter(|n| **n == 0) {
                *n = fresh.find(|v| !used.contains(v)).ok_or_else(invalid)?;
            }
            delta.0.insert(id.into(), Some(ids.into()));
        }
        if !pending.is_empty() || !required.is_empty() {
            return Err(invalid());
        }
        delta
            .0
            .extend(remaining.into_iter().map(|id| (id.to_owned(), None)));
        if !delta.0.is_empty() {
            delta.swap(&mut self.curves);
            patch.curve_delta = Some(Box::new(delta));
            self.validate_curve_table()?;
        }
        Ok(())
    }
}
