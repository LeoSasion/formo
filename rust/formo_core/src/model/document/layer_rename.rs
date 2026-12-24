// SPDX-License-Identifier: GPL-3.0-or-later
//! A layer name is the native FM reference. A standalone rename requires
//! a free destination, so reversing the same substitution is unambiguous.
use super::{Changes, Creation, Document, Result};
use crate::model::{MAX_NATIVE_FILE_BYTES, Mesh, attributes, fail, hierarchy};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug)]
pub(in crate::model) struct LayerRename {
    old: String,
    new: String,
    roots: Vec<String>,
    meshes: BTreeMap<String, [Mesh; 2]>,
    pub(in crate::model) definitions: BTreeSet<String>,
    pub(in crate::model) placements: BTreeSet<String>,
    guides: bool,
    labels: bool,
}

fn uses(mesh: &Mesh, name: &str) -> bool {
    mesh.attributes()
        .is_some_and(|table| attributes::assigned_layers(table).any(|key| key == name))
}

impl LayerRename {
    pub(super) fn plan(doc: &Document, old: &str, new: &str) -> Result<Self> {
        // Reject excessive expansion before allocating replacement strings.
        // The final file is also checked with the ordinary bounded FM writer.
        let mut remaining = MAX_NATIVE_FILE_BYTES;
        let mut charge = || {
            remaining = remaining
                .checked_sub(new.len())
                .ok_or_else(super::output::too_large)?;
            Ok::<_, formo_api::Failure>(())
        };
        let mut definitions = BTreeSet::new();
        let mut placements = BTreeSet::new();
        for row in hierarchy::walk(&doc.objects) {
            if row.object.layer.as_deref() == Some(old) {
                charge()?;
                if let Some(id) = row.source_id() {
                    placements.insert(id.to_owned());
                }
            }
            if let Some(mesh) = row.mesh.as_ref().filter(|m| uses(m, old)) {
                let attrs = mesh.attributes().unwrap();
                if attrs
                    .edges
                    .iter()
                    .any(|e| e.protected && e.layer.as_deref() == Some(old))
                    || attrs
                        .faces
                        .iter()
                        .any(|f| f.protected && f.layer.as_deref() == Some(old))
                {
                    return fail("protected", "A protected element references this layer.");
                }
                for _ in attributes::assigned_layers(attrs).filter(|s| *s == old) {
                    charge()?;
                }
                definitions.insert(row.object.id.clone());
            }
        }
        for row in &doc.kept {
            if let Some(attrs) = row.mesh.as_ref().and_then(Mesh::attributes) {
                for _ in attributes::assigned_layers(attrs).filter(|s| *s == old) {
                    charge()?;
                }
            }
        }
        // The embedded anchor, its visible root and the nested registry
        // must share the very same immutable edits on both sides of history.
        // In particular, reversing a preview must restore the original handles.
        let revised = |mesh: &Mesh| {
            let mut table = mesh.attributes().unwrap().clone();
            for layer in table.edges.iter_mut().map(|e| &mut e.layer)
                .chain(table.faces.iter_mut().map(|f| &mut f.layer))
            {
                if let Some(label) = layer.as_mut().filter(|s| s.as_str() == old) {
                    *label = new.to_owned();
                }
            }
            let mut next = mesh.clone();
            next.set_attributes(table);
            [mesh.clone(), next]
        };
        let mut meshes = BTreeMap::new();
        for (id, nested) in &doc.nested {
            if uses(&nested.mesh, old) {
                definitions.insert(id.clone());
                definitions.extend(nested.visible.iter().cloned());
                let pair = revised(&nested.mesh);
                if let Some(root) = &nested.visible {
                    meshes.insert(root.clone(), pair.clone());
                }
                meshes.insert(id.clone(), pair);
            }
        }
        for row in hierarchy::walk(&doc.objects).chain(&doc.kept) {
            if let Some(mesh) = row.mesh.as_ref().filter(|m| uses(m, old)) {
                let pair = meshes.entry(row.object.id.clone()).or_insert_with(|| revised(mesh));
                if !pair[0].same_snapshot(mesh) {
                    return fail("definition_conflict", "Check the shared definition before renaming.");
                }
            }
        }
        let roots = doc
            .objects
            .iter()
            .filter(|root| {
                hierarchy::walk(std::slice::from_ref(*root)).any(|row| {
                    row.object.layer.as_deref() == Some(old)
                        || definitions.contains(row.source_id().unwrap_or(&row.object.id))
                })
            })
            .map(|row| row.object.id.clone())
            .collect();
        Ok(Self {
            old: old.to_owned(),
            new: new.to_owned(),
            roots,
            meshes,
            definitions,
            placements,
            guides: doc.guides.iter().any(|g| g.layer.as_deref() == Some(old)),
            labels: doc.labels.iter().any(|l| l.layer.as_deref() == Some(old)),
        })
    }

    pub(in crate::model) fn changes(&self, changes: &mut Changes) {
        changes.layers_removed.push(self.old.clone());
        changes.layers_added.push(self.new.clone());
        changes.updated.clone_from(&self.roots);
        changes.guides_changed = self.guides;
        changes.labels_changed = self.labels;
    }

    pub(super) fn apply(&self, doc: &mut Document, forward: bool) {
        let (old, new) = if forward {
            (&self.old, &self.new)
        } else {
            (&self.new, &self.old)
        };
        let layer = doc
            .layers
            .iter_mut()
            .find(|l| &l.name == old)
            .expect("checked native layer");
        layer.name.clone_from(new);
        let rename = |value: &mut Option<String>| {
            if let Some(label) = value.as_mut().filter(|s| *s == old) {
                label.clone_from(new);
            }
        };
        for row in &mut doc.guides {
            rename(&mut row.layer);
        }
        for row in &mut doc.labels {
            rename(&mut row.layer);
        }
        for row in &mut doc.dimensions {
            rename(&mut row.layer);
        }

        fn update(
            rows: &mut [Creation],
            rename: &impl Fn(&mut Option<String>),
            update_mesh: &impl Fn(&str, &mut Mesh),
        ) {
            for row in rows {
                rename(&mut row.object.layer);
                if let Some(mesh) = &mut row.mesh {
                    update_mesh(&row.object.id, mesh);
                }
                if let Some(group) = &mut row.container {
                    update(&mut group.children, rename, update_mesh);
                }
            }
        }
        let update_mesh = |id: &str, mesh: &mut Mesh| {
            if let Some(pair) = self.meshes.get(id) {
                *mesh = pair[usize::from(forward)].clone();
            }
        };
        update(&mut doc.objects, &rename, &update_mesh);
        update(&mut doc.kept, &rename, &update_mesh);
        for (id, entry) in &mut doc.nested {
            update_mesh(id, &mut entry.mesh);
        }
    }
}
