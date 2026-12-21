// SPDX-License-Identifier: GPL-3.0-or-later
//! Reversible moves of existing roots. Keep both subsequences in document order.
use super::super::{hierarchy, Mesh};
use super::{fail, Creation, Document, Result};
use std::collections::HashSet;

#[derive(Clone, Debug, Default)]
pub(super) struct Slots(pub Vec<usize>);

impl Slots {
    /// Compare only surviving cylinders and the ordinals used by the FM
    /// writer. A native file counts every definition (even an empty group).
    /// Workbench files count only cylinders without assigned rim IDs.
    /// No instance acquires a different owner in an admitted root move.
    pub fn check_rims(
        &self,
        doc: &Document,
        selected: &HashSet<&str>,
        wrapping: bool,
    ) -> Result<()> {
        let tree = hierarchy::FileTree::new(&doc.objects, &doc.index, &doc.shared);
        let cylinder = |row: &Creation| row.mesh.as_ref().and_then(Mesh::source).is_some();
        let counted = |row: &&Creation| {
            tree.defines(row)
                && doc.workbench.as_ref().is_none_or(|meta| {
                    cylinder(row) && !meta.rims.contains_key(tree.curve_source(&row.object.id))
                })
        };
        let changed = |row: &Creation| selected.contains(row.object.id.as_str());
        let original = hierarchy::walk(&doc.objects[self.0[0]..]);
        let before = original
            .clone()
            .filter(counted)
            .enumerate()
            .filter(|(_, row)| cylinder(row) && (wrapping || !changed(row)))
            .map(|(i, row)| (i, &row.object.id));
        // Wrapping inserts one empty definition, then the selected leaves.
        // Lifting removes just the wrapper, leaving its children in order.
        let inserted = usize::from(wrapping && doc.workbench.is_none());
        let members = self
            .0
            .iter()
            .take(if wrapping { self.0.len() } else { 0 })
            .map(|&i| &doc.objects[i]);
        let after = members
            .chain(original.filter(|row| !changed(row)))
            .filter(counted)
            .enumerate()
            .filter(|(_, row)| cylinder(row))
            .map(|(i, row)| (i + inserted, &row.object.id));
        if !before.eq(after) {
            return fail(
                "protected_curve",
                "A surviving cylinder would lose its rim IDs.",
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

    pub fn take(&self, doc: &mut Document) -> Vec<Creation> {
        let n = doc.objects.len();
        for (selected, rows) in self.runs(n) {
            doc.objects[rows].rotate_left(selected);
        }
        let lifted = doc.objects.split_off(n - self.0.len());
        for row in &lifted {
            doc.index.remove(&row.object.id);
        }
        lifted
    }

    pub fn restore(&self, doc: &mut Document, mut rows: Vec<Creation>) {
        doc.objects.append(&mut rows);
        for (selected, rows) in self.runs(doc.objects.len()).rev() {
            doc.objects[rows].rotate_right(selected);
        }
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
