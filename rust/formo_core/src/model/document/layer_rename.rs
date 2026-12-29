// SPDX-License-Identifier: GPL-3.0-or-later
//! A layer or material name is the native FM reference. A standalone rename requires
//! a free destination, so reversing the same substitution is unambiguous.
use super::{Changes, Creation, Document, Result};
use crate::model::{MAX_NATIVE_FILE_BYTES, Mesh, attributes, fail, hierarchy};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::model) enum ResourceKind {
    Layer,
    Material,
}

impl ResourceKind {
    /// Apply a single substitution per original key, preserving UVs and side ownership.
    pub(super) fn remap_mesh<'a>(
        self,
        mesh: &Mesh,
        lookup: impl Fn(&str) -> Option<&'a str>,
    ) -> Result<Mesh> {
        if let Some(images) = mesh.pictures() {
            let mut revised = images.to_vec();
            for picture in &mut revised {
                let key = match self {
                    Self::Layer => &mut picture.layer,
                    Self::Material => &mut picture.material,
                };
                if let Some(name) = lookup(key) {
                    *key = name.to_owned();
                }
            }
            return Ok(Mesh::from_pictures(revised));
        }
        let Some(attrs) = mesh.attributes() else { return Ok(mesh.clone()) };
        if !self.references(attrs).any(|(key, _)| lookup(key).is_some()) {
            return Ok(mesh.clone());
        }
        let mut table = attrs.clone();
        let replace = |value: &mut Option<String>| {
            if let Some(new) = value.as_deref().and_then(&lookup) {
                *value = Some(new.to_owned());
            }
        };
        for edge in &mut table.edges {
            match self {
                ResourceKind::Layer => replace(&mut edge.layer),
                ResourceKind::Material => replace(&mut edge.material),
            }
        }
        for face in &mut table.faces {
            match self {
                ResourceKind::Layer => replace(&mut face.layer),
                ResourceKind::Material => {
                    replace(&mut face.material);
                    replace(&mut face.back_material);
                }
            }
        }
        // Renaming may expand an otherwise admissible file past the
        // per-definition attribute budget used by the FM reader.
        let counts = mesh.local();
        attributes::check_mapped(&table, counts.edges, counts.faces)?;
        let mut next = mesh.clone();
        next.set_attributes(table);
        Ok(next)
    }

    fn placement(self, row: &Creation) -> Option<&str> {
        match self {
            Self::Layer => row.object.layer.as_deref(),
            Self::Material => row.object.material.as_deref(),
        }
    }

    fn references(self, table: &formo_api::MeshAttributes) -> impl Iterator<Item = (&str, bool)> {
        let edges = table.edges.iter().filter_map(move |edge| {
            let label = match self {
                Self::Layer => edge.layer.as_deref(),
                Self::Material => edge.material.as_deref(),
            };
            label.map(|name| (name, edge.protected))
        });
        edges.chain(table.faces.iter().flat_map(move |face| {
            let labels = match self {
                Self::Layer => [face.layer.as_deref(), None],
                Self::Material => [face.material.as_deref(), face.back_material.as_deref()],
            };
            labels
                .into_iter()
                .flatten()
                .map(move |name| (name, face.protected))
        }))
    }
}

#[derive(Clone, Debug)]
pub(in crate::model) struct ResourceRename {
    kind: ResourceKind,
    old: String,
    new: String,
    roots: Vec<String>,
    meshes: BTreeMap<String, [Mesh; 2]>,
    pub(in crate::model) definitions: BTreeSet<String>,
    pub(in crate::model) placements: BTreeSet<String>,
    reference_images: bool,
    guides: bool,
    labels: bool,
}

impl ResourceRename {
    pub(super) fn plan(doc: &Document, kind: ResourceKind, old: &str, new: &str) -> Result<Self> {
        let picture_uses = |p: &super::super::textures::Reference| match kind {
            ResourceKind::Material => p.material == old,
            ResourceKind::Layer => p.layer == old,
        };
        let uses = |mesh: &Mesh| {
            mesh.pictures().is_some_and(|images| images.iter().any(picture_uses)) || mesh.attributes()
                .is_some_and(|table| kind.references(table).any(|(key, _)| key == old))
        };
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
            if kind.placement(row) == Some(old) {
                charge()?;
                if let Some(id) = row.source_id() {
                    placements.insert(id.to_owned());
                }
            }
            if let Some(mesh) = row.mesh.as_ref().filter(|m| uses(m)) {
                if let Some(images) = mesh.pictures() {
                    for _ in images.iter().filter(|p| picture_uses(p)) { charge()?; }
                    definitions.insert(row.object.id.clone());
                    continue;
                }
                let attrs = mesh.attributes().unwrap();
                for (_, protected) in kind.references(attrs).filter(|(key, _)| *key == old) {
                    if protected {
                        return fail("protected", "A protected element references this resource.");
                    }
                    charge()?;
                }
                definitions.insert(row.object.id.clone());
            }
        }
        for row in &doc.kept {
            if let Some(images) = row.mesh.as_ref().and_then(Mesh::pictures) {
                for _ in images.iter().filter(|p| picture_uses(p)) { charge()?; }
            }
            if let Some(attrs) = row.mesh.as_ref().and_then(Mesh::attributes) {
                for _ in kind.references(attrs).filter(|(key, _)| *key == old) {
                    charge()?;
                }
            }
        }
        // The embedded anchor, its visible root and the nested registry
        // must share the very same immutable edits on both sides of history.
        // In particular, reversing a preview must restore the original handles.
        let revised = |mesh: &Mesh| -> Result<[Mesh; 2]> {
            Ok([mesh.clone(), kind.remap_mesh(mesh, |key| (key == old).then_some(new))?])
        };
        let mut meshes = BTreeMap::new();
        for (id, nested) in &doc.nested {
            if uses(&nested.mesh) {
                definitions.insert(id.clone());
                definitions.extend(nested.visible.iter().cloned());
                let pair = revised(&nested.mesh)?;
                if let Some(root) = &nested.visible {
                    meshes.insert(root.clone(), pair.clone());
                }
                meshes.insert(id.clone(), pair);
            }
        }
        for row in hierarchy::walk(&doc.objects).chain(&doc.kept) {
            if let Some(mesh) = row.mesh.as_ref().filter(|m| uses(m)) {
                let pair = match meshes.entry(row.object.id.clone()) {
                    std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                    std::collections::btree_map::Entry::Vacant(entry) => {
                        entry.insert(revised(mesh)?)
                    }
                };
                if !pair[0].same_snapshot(mesh) {
                    return fail(
                        "definition_conflict",
                        "Check the shared definition before renaming.",
                    );
                }
            }
        }
        let roots = doc
            .objects
            .iter()
            .filter(|root| {
                hierarchy::walk(std::slice::from_ref(*root)).any(|row| {
                    kind.placement(row) == Some(old)
                        || definitions.contains(row.source_id().unwrap_or(&row.object.id))
                })
            })
            .map(|row| row.object.id.clone())
            .collect();
        Ok(Self {
            kind,
            old: old.to_owned(),
            new: new.to_owned(),
            roots,
            meshes,
            definitions,
            placements,
            reference_images: doc.reference_images.iter().any(picture_uses)
                || hierarchy::walk(&doc.objects).chain(&doc.kept)
                    .any(|row| row.mesh.as_ref().and_then(Mesh::pictures).is_some_and(|images| images.iter().any(picture_uses))),
            guides: kind == ResourceKind::Layer
                && doc.guides.iter().any(|g| g.layer.as_deref() == Some(old)),
            labels: kind == ResourceKind::Layer
                && doc.labels.iter().any(|l| l.layer.as_deref() == Some(old)),
        })
    }

    pub(in crate::model) fn changes(&self, changes: &mut Changes) {
        match self.kind {
            ResourceKind::Layer => {
                changes.layers_removed.push(self.old.clone());
                changes.layers_added.push(self.new.clone());
            }
            ResourceKind::Material => {
                changes.materials_removed.push(self.old.clone());
                changes.materials_added.push(self.new.clone());
            }
        }
        changes.updated.clone_from(&self.roots);
        changes.reference_images_changed = self.reference_images;
        changes.guides_changed = self.guides;
        changes.labels_changed = self.labels;
    }

    pub(super) fn apply(&self, doc: &mut Document, forward: bool) {
        let (old, new) = if forward {
            (&self.old, &self.new)
        } else {
            (&self.new, &self.old)
        };
        let rename = |value: &mut Option<String>| {
            if let Some(label) = value.as_mut().filter(|s| *s == old) {
                label.clone_from(new);
            }
        };
        for row in &mut doc.reference_images {
            let key = match self.kind {
                ResourceKind::Layer => &mut row.layer,
                ResourceKind::Material => &mut row.material,
            };
            if key == old {
                key.clone_from(new);
            }
        }
        if self.kind == ResourceKind::Material {
            let (index, _, color) = doc
                .materials
                .shift_remove_full(old)
                .expect("checked native material");
            doc.materials.shift_insert(index, new.clone(), color);
            doc.textures.rename(old, new);
        } else {
            let layer = doc
                .layers
                .iter_mut()
                .find(|l| &l.name == old)
                .expect("checked native layer");
            layer.name.clone_from(new);
            for row in &mut doc.guides {
                rename(&mut row.layer);
            }
            for row in &mut doc.labels {
                rename(&mut row.layer);
            }
            for row in &mut doc.dimensions {
                rename(&mut row.layer);
            }
        }
        fn update(
            rows: &mut [Creation],
            kind: ResourceKind,
            rename: &impl Fn(&mut Option<String>),
            update_mesh: &impl Fn(&str, &mut Mesh),
        ) {
            for row in rows {
                match kind {
                    ResourceKind::Layer => rename(&mut row.object.layer),
                    ResourceKind::Material => rename(&mut row.object.material),
                }
                if let Some(mesh) = &mut row.mesh {
                    update_mesh(&row.object.id, mesh);
                }
                if let Some(group) = &mut row.container {
                    update(&mut group.children, kind, rename, update_mesh);
                }
            }
        }
        let update_mesh = |id: &str, mesh: &mut Mesh| {
            if let Some(pair) = self.meshes.get(id) {
                *mesh = pair[usize::from(forward)].clone();
            }
        };
        update(&mut doc.objects, self.kind, &rename, &update_mesh);
        update(&mut doc.kept, self.kind, &rename, &update_mesh);
        for (id, entry) in &mut doc.nested {
            update_mesh(id, &mut entry.mesh);
        }
    }
}
