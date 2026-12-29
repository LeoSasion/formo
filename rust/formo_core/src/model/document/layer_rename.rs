// SPDX-License-Identifier: GPL-3.0-or-later
//! A layer or material name is the native FM reference. A standalone rename requires
//! a free destination. A merge uses the same paired mesh snapshots but must
//! retain the exact source occurrences and annotation slots for undo.
use super::{Changes, Creation, Document, Result};
use crate::model::{attributes, fail, hierarchy, Mesh, MAX_NATIVE_FILE_BYTES};
use formo_api::{Layer, DEFAULT_LAYER};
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
        let Some(attrs) = mesh.attributes() else {
            return Ok(mesh.clone());
        };
        if !self.references(attrs).any(|(key, _)| lookup(key).is_some()) {
            return Ok(mesh.clone());
        }
        let mut table = attrs.clone();
        let replace = |value: &mut Option<String>| {
            if let Some(new) = value.as_deref().and_then(&lookup) {
                *value = match self {
                    Self::Layer => crate::model::batch::layer_label(new),
                    Self::Material => Some(new.to_owned()),
                };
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
        // The default layer has no explicit edge or face override. Drop only
        // empty rows, preserving both materials, UVs and visibility flags.
        if self == Self::Layer {
            table
                .edges
                .retain(|e| e.layer.is_some() || e.material.is_some() || e.protected);
            table.faces.retain(|f| !attributes::empty_face(f));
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

    pub(super) fn references(
        self,
        table: &formo_api::MeshAttributes,
    ) -> impl Iterator<Item = (&str, bool)> {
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

// These vectors index the original, ordered tables. This single-step edit
// never adds, removes or reorders a carrier; history restores later changes
// before reversing this edit. Placements have persistent occurrence IDs.
#[derive(Clone, Debug)]
struct LayerMerge {
    layer: Layer,
    index: usize,
    objects: BTreeSet<String>,
    pictures: Vec<usize>,
    guides: Vec<usize>,
    labels: Vec<usize>,
    dimensions: Vec<usize>,
}

impl LayerMerge {
    fn capture(
        doc: &Document,
        old: &str,
        new: &str,
        definitions: &BTreeSet<String>,
    ) -> Result<Self> {
        let Some((index, layer)) = doc.layers.iter().enumerate().find(|(_, l)| l.name == old)
        else {
            return fail("layer", "Choose an existing layer.");
        };
        if old == DEFAULT_LAYER
            || old == new
            || !layer.writable()
            || !doc.layers.iter().any(|l| l.name == new && l.writable())
        {
            return fail("layer", "Choose different, visible and unlocked layers.");
        }
        let mut objects = BTreeSet::new();
        // A shared mesh can also occur under a different, blocked ancestor.
        // Check each occurrence, not just the one carrying the mesh data.
        fn visit(
            doc: &Document,
            rows: &[Creation],
            blocked: bool,
            old: &str,
            definitions: &BTreeSet<String>,
            objects: &mut BTreeSet<String>,
        ) -> Result<()> {
            for row in rows {
                let o = &row.object;
                let blocked = blocked
                    || !o.editable
                    || o.hidden
                    || o.locked
                    || doc
                        .ctx
                        .blocked_layers
                        .contains(o.layer.as_deref().unwrap_or(DEFAULT_LAYER));
                let placement = o.layer.as_deref() == Some(old);
                let definition = definitions.contains(row.source_id().unwrap_or(&o.id));
                if blocked && (placement || definition) {
                    return fail(
                        "locked",
                        "Show and unlock affected objects and their parents.",
                    );
                }
                if placement {
                    objects.insert(o.id.clone());
                }
                if let Some(mesh) = &row.mesh {
                    if mesh.pictures().is_some_and(|pictures| {
                        pictures
                            .iter()
                            .any(|p| p.locked && (placement || p.layer == old))
                    }) {
                        return fail("locked", "Unlock the affected reference images.");
                    }
                    if definition && mesh.has_hidden_elements() {
                        if let Some(a) = mesh.attributes() {
                            let wire = mesh.wire();
                            if a.faces
                                .iter()
                                .any(|f| f.hidden && f.layer.as_deref() == Some(old))
                                || a.edges.iter().any(|e| {
                                    e.layer.as_deref() == Some(old) && wire.flags(e.edge) & 2 != 0
                                })
                            {
                                return fail("locked", "Show affected edges and faces first.");
                            }
                        }
                    }
                }
                visit(doc, row.children(), blocked, old, definitions, objects)?;
            }
            Ok(())
        }
        visit(doc, &doc.objects, false, old, definitions, &mut objects)?;
        visit(doc, &doc.kept, false, old, definitions, &mut objects)?;
        let mut pictures = Vec::new();
        for (i, image) in doc.reference_images.iter().enumerate() {
            if image.layer == old {
                if image.locked {
                    return fail("locked", "Unlock the affected reference images.");
                }
                pictures.push(i);
            }
        }
        fn slots<'a>(names: impl Iterator<Item = Option<&'a str>>, old: &str) -> Vec<usize> {
            names
                .enumerate()
                .filter_map(|(i, n)| (n == Some(old)).then_some(i))
                .collect()
        }
        Ok(Self {
            index,
            layer: layer.clone(),
            objects,
            pictures,
            guides: slots(doc.guides.iter().map(|g| g.layer.as_deref()), old),
            labels: slots(doc.labels.iter().map(|l| l.layer.as_deref()), old),
            dimensions: slots(doc.dimensions.iter().map(|d| d.layer.as_deref()), old),
        })
    }

    fn apply(&self, doc: &mut Document, forward: bool, destination: &str) {
        if forward {
            doc.layers.remove(self.index);
        } else {
            doc.layers.insert(self.index, self.layer.clone());
        }
        // Pictures require a name even for Layer 0. The other fields are
        // optional, and their default has no explicit entry in native FM.
        for &i in &self.pictures {
            doc.reference_images[i].layer = destination.to_owned();
        }
        let label = crate::model::batch::layer_label(destination);
        for &i in &self.guides {
            doc.guides[i].layer.clone_from(&label);
        }
        for &i in &self.labels {
            doc.labels[i].layer.clone_from(&label);
        }
        for &i in &self.dimensions {
            doc.dimensions[i].layer.clone_from(&label);
        }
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
    merge: Option<Box<LayerMerge>>,
}

impl ResourceRename {
    pub(super) fn plan_layer_merge(doc: &Document, old: &str, new: &str) -> Result<Self> {
        let mut plan = Self::plan(doc, ResourceKind::Layer, old, new)?;
        // Include retained definitions even when no live placement refers to them.
        plan.definitions.extend(plan.meshes.keys().cloned());
        plan.merge = Some(Box::new(LayerMerge::capture(
            doc,
            old,
            new,
            &plan.definitions,
        )?));
        Ok(plan)
    }

    pub(in crate::model) fn layer_merge(&self) -> Option<(&str, &str)> {
        self.merge
            .as_ref()
            .map(|_| (self.old.as_str(), self.new.as_str()))
    }

    pub(super) fn plan(doc: &Document, kind: ResourceKind, old: &str, new: &str) -> Result<Self> {
        let picture_uses = |p: &super::super::textures::Reference| match kind {
            ResourceKind::Material => p.material == old,
            ResourceKind::Layer => p.layer == old,
        };
        let uses = |mesh: &Mesh| {
            mesh.pictures()
                .is_some_and(|images| images.iter().any(picture_uses))
                || mesh
                    .attributes()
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
        for _ in doc.reference_images.iter().filter(|p| picture_uses(p)) {
            charge()?;
        }
        if kind == ResourceKind::Layer && new != DEFAULT_LAYER {
            for _ in doc
                .guides
                .iter()
                .map(|g| g.layer.as_deref())
                .chain(doc.labels.iter().map(|l| l.layer.as_deref()))
                .chain(doc.dimensions.iter().map(|d| d.layer.as_deref()))
                .filter(|name| *name == Some(old))
            {
                charge()?;
            }
        }
        for row in hierarchy::walk(&doc.objects) {
            if kind.placement(row) == Some(old) {
                charge()?;
                if let Some(id) = row.source_id() {
                    placements.insert(id.to_owned());
                }
            }
            if let Some(mesh) = row.mesh.as_ref().filter(|m| uses(m)) {
                if let Some(images) = mesh.pictures() {
                    for _ in images.iter().filter(|p| picture_uses(p)) {
                        charge()?;
                    }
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
                for _ in images.iter().filter(|p| picture_uses(p)) {
                    charge()?;
                }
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
            Ok([
                mesh.clone(),
                kind.remap_mesh(mesh, |key| (key == old).then_some(new))?,
            ])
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
                || hierarchy::walk(&doc.objects).chain(&doc.kept).any(|row| {
                    row.mesh
                        .as_ref()
                        .and_then(Mesh::pictures)
                        .is_some_and(|images| images.iter().any(picture_uses))
                }),
            guides: kind == ResourceKind::Layer
                && doc.guides.iter().any(|g| g.layer.as_deref() == Some(old)),
            labels: kind == ResourceKind::Layer
                && doc.labels.iter().any(|l| l.layer.as_deref() == Some(old)),
            merge: None,
        })
    }

    pub(in crate::model) fn changes(&self, changes: &mut Changes) {
        match self.kind {
            ResourceKind::Layer => {
                changes.layers_removed.push(self.old.clone());
                if let Some(merge) = &self.merge {
                    changes.layer_folders_changed |= merge.layer.folder.is_some();
                } else {
                    changes.layers_added.push(self.new.clone());
                }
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
        let substitute = |value: &mut Option<String>| {
            if let Some(label) = value.as_mut().filter(|s| *s == old) {
                label.clone_from(new);
            }
        };
        if let Some(merge) = &self.merge {
            merge.apply(doc, forward, new);
        } else {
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
                    substitute(&mut row.layer);
                }
                for row in &mut doc.labels {
                    substitute(&mut row.layer);
                }
                for row in &mut doc.dimensions {
                    substitute(&mut row.layer);
                }
            }
        }
        let rename = |id: &str, value: &mut Option<String>| {
            if let Some(merge) = &self.merge {
                if merge.objects.contains(id) {
                    *value = crate::model::batch::layer_label(new);
                }
            } else {
                substitute(value);
            }
        };
        fn update(
            rows: &mut [Creation],
            kind: ResourceKind,
            rename: &impl Fn(&str, &mut Option<String>),
            update_mesh: &impl Fn(&str, &mut Mesh),
        ) {
            for row in rows {
                match kind {
                    ResourceKind::Layer => rename(&row.object.id, &mut row.object.layer),
                    ResourceKind::Material => rename(&row.object.id, &mut row.object.material),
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
