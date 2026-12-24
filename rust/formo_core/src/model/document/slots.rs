// SPDX-License-Identifier: GPL-3.0-or-later
//! Reversible moves of existing roots. Keep both subsequences in document order.
use super::super::{hierarchy, Mesh};
use super::{fail, Creation, Document, Result};
use std::collections::HashSet;

#[derive(Clone, Debug, Default)]
pub(in crate::model) struct Slots(pub Vec<usize>);

impl Slots {
    /// Compare only surviving curves and the ordinals used by the FM
    /// writer. Legacy native cylinders count every definition. New native
    /// curves have their own sequence. Workbench files allocate missing IDs.
    /// No instance acquires a different owner in an admitted root move.
    pub fn rims_stable(
        &self,
        doc: &Document,
        selected: &HashSet<&str>,
        wrapping: bool,
        extracted: usize,
    ) -> bool {
        // Explicit bindings are checked by owner during admission.
        if !doc.curves.is_empty() {
            return true;
        }
        let tree = hierarchy::FileTree::new(&doc.objects, &doc.index, &doc.shared);
        let curved = |row: &Creation| {
            row.mesh
                .as_ref()
                .is_some_and(|m| m.has_rims() && (doc.workbench.is_some() || !m.authored_curve()))
        };
        let counted = |row: &&Creation| {
            tree.defines(row)
                && doc.workbench.as_ref().is_none_or(|meta| {
                    curved(row)
                        && meta
                            .rims
                            .get(tree.curve_source(&row.object.id))
                            .is_none_or(|r| r.ids[..2].contains(&0))
                })
        };
        let changed = |row: &Creation| selected.contains(row.object.id.as_str());
        let original = hierarchy::walk(&doc.objects[self.0[0]..]);
        let before = original
            .clone()
            .filter(counted)
            .enumerate()
            .filter(|(_, row)| curved(row) && (wrapping || !changed(row)))
            .map(|(i, row)| (i, &row.object.id));
        // Wrapping inserts one empty definition, then the selected leaves.
        // Lifting removes just the wrapper, leaving its children in order.
        let inserted = usize::from(wrapping && doc.workbench.is_none());
        let members = self
            .0
            .iter()
            .take(if wrapping { self.0.len() } else { 0 })
            .map(|&i| &doc.objects[i]);
        if doc.workbench.is_none() {
            let authored = |row: &&Creation| {
                tree.defines(row) && row.mesh.as_ref().is_some_and(Mesh::authored_curve)
            };
            let old = original
                .clone()
                .filter(authored)
                .enumerate()
                .filter(|(_, row)| wrapping || !changed(row))
                .map(|(i, row)| (i, &row.object.id));
            let new = members
                .clone()
                .chain(original.clone().filter(|row| !changed(row)))
                .filter(authored)
                .enumerate()
                .map(|(i, row)| (i, &row.object.id));
            if !old.eq(new) {
                return false;
            }
        }
        let after = members
            .chain(original.filter(|row| !changed(row)))
            .filter(counted)
            .enumerate()
            .filter(|(_, row)| curved(row))
            .map(|(i, row)| {
                // Extracted meshes follow the wrapped members. They have no
                // analytic rims but count as definitions in a native FM.
                let extra = if doc.workbench.is_none() && !changed(row) {
                    extracted
                } else {
                    0
                };
                (i + inserted + extra, &row.object.id)
            });
        before.eq(after)
    }

    pub fn check_rims(
        &self,
        doc: &Document,
        selected: &HashSet<&str>,
        wrapping: bool,
        extracted: usize,
    ) -> Result<()> {
        if !self.rims_stable(doc, selected, wrapping, extracted) {
            return fail(
                "protected_curve",
                "A surviving curve would lose its ID.",
            );
        }
        Ok(())
    }

    // After each turn the selected rows form a contiguous block just
    // before the next selected row. Undo rotates those same slices back.
    fn runs(
        &self,
        len: usize,
    ) -> impl DoubleEndedIterator<Item = (usize, std::ops::Range<usize>)> + '_ {
        self.0.iter().enumerate().filter_map(move |(i, &start)| {
            let end = self.0.get(i + 1).copied().unwrap_or(len);
            (start + 1 < end).then_some((i + 1, start - i..end))
        })
    }

    pub fn take_rows<T>(&self, items: &mut Vec<T>) -> Vec<T> {
        let n = items.len();
        for (selected, rows) in self.runs(n) {
            items[rows].rotate_left(selected);
        }
        items.split_off(n - self.0.len())
    }

    pub fn restore_rows<T>(&self, items: &mut Vec<T>, rows: &mut Vec<T>) {
        items.append(rows);
        for (selected, range) in self.runs(items.len()).rev() {
            items[range].rotate_right(selected);
        }
    }

    pub fn take(&self, doc: &mut Document) -> Vec<Creation> {
        let lifted = self.take_rows(&mut doc.objects);
        for row in &lifted {
            doc.index.remove(&row.object.id);
        }
        lifted
    }

    pub fn restore(&self, doc: &mut Document, mut rows: Vec<Creation>) {
        self.restore_rows(&mut doc.objects, &mut rows);
    }

    pub fn reindex(&self, doc: &mut Document) {
        for (i, row) in doc.objects.iter().enumerate().skip(self.0[0]) {
            if let Some(old) = doc.index.get_mut(&row.object.id) {
                *old = i;
            } else {
                doc.index.insert(row.object.id.clone(), i);
            }
        }
    }
}
