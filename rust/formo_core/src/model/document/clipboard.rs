// SPDX-License-Identifier: GPL-3.0-or-later
//! A native clip carries immutable geometry in world space. Its contents
//! are never decoded from clipboard text, a recipe or an untrusted handle.
use super::{fail, Creation, Document, Host, Result};
use crate::model::{
    batch::Batch, hierarchy, textures::Tile, Access, ClipPlacements, GestureMode, RequestControl,
};
use formo_api::{Action, Element, EventEntry, EventOrigin, EventSource, Reply, Request, Unit};
use std::{collections::{HashMap, HashSet}, sync::Arc};

/// A validated, private source for a library card. Decoding and building its
/// wire preview need no access to an open editing session.
pub struct StarterModel {
    source: Document,
    name: String,
    edges: Vec<[[f32; 3]; 2]>,
}

impl StarterModel {
    pub fn decode(bytes: &[u8], name: String) -> Result<Self> {
        let source = super::legacy_insert::starter::source(bytes, name.clone())?;
        let wire = source.objects[0].mesh.as_ref().ok_or_else(hierarchy::missing)?.wire();
        let edges = wire.edges.iter().map(|e| e.map(|i| wire.points[i].map(|v| v as f32))).collect();
        Ok(Self { source, name, edges })
    }

    /// Resolve resources only after rechecking the original destination revision.
    pub fn bind(self, dest: &Document, base: &str) -> Result<(GeometryClip, Vec<[[f32; 3]; 2]>)> {
        dest.check_starter_scope(base)?;
        let revision = self.source.ctx.revision();
        let clip = dest.prepare_insert(base, &self.source, &revision, self.name, true)?;
        Ok((clip, self.edges))
    }
}

// A direct M/Q copy and a clipboard paste can stamp identical geometry.
// Only the gesture has an observed selection to restore on its first undo.
struct MemberCopy {
    revision: String,
    parent: Vec<String>,
    selection: Arc<super::CopiedSelection>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ClipScope {
    Anywhere,
    // Independent native signs and terrain already provide their own isolation.
    Root,
    // Terrain with survey or profile bindings stays in its source project.
    ProjectRoot,
}

// Preserve only the named layers referenced by this clip and their ancestor
// links. Two leaves with matching names and immediate parents can still sit
// in different branches. Unfiled layers must not acquire a folder on transfer.
#[derive(Clone, Default)]
struct LayerPaths {
    layers: HashMap<String, (Option<String>, bool)>,
    folders: HashMap<String, Option<String>>,
    // Untagged owners, edges and faces use Layer 0. This is not a request
    // to import its other style settings or replace the destination layer.
    default_printable: Option<bool>,
    // An insertion wrapper can reuse a name from the source. Both
    // bindings must then survive until the last repeated placement.
    bricks: HashMap<String, Vec<BoundBrick>>,
    // Insertion requires named source layers to match, even when nothing
    // needs importing. Ordinary clipboard copies use the receiving style.
    // Built-in line colours are project settings, separate from Layer.
    matched: HashMap<String, (formo_api::Layer, Option<[f64; 3]>)>,
}

// Cross-project transfers retain the receiving layer's style. Compare only
// matching masonry families when at least one side uses a project size.
// A material, unrelated hatch or unused library entry is not a dependency.
#[derive(Clone, Copy)]
struct BoundBrick {
    pattern: formo_api::HatchPattern,
    size: formo_api::BrickSize,
    from_project: bool,
}

impl BoundBrick {
    fn read(doc: &Document, layer: &formo_api::Layer) -> Option<Self> {
        let hatch = layer.hatch.filter(|h| h.pattern.is_brick())?;
        let resolved = doc.bricks.resolve(hatch);
        Some(Self {
            pattern: hatch.pattern,
            size: resolved.brick_mm.unwrap_or_else(|| hatch.pattern.default_brick_size()),
            from_project: hatch.brick_mm.is_none() && resolved.brick_mm.is_some(),
        })
    }
}

impl LayerPaths {
    fn record_brick(&mut self, doc: &Document, layer: &formo_api::Layer) {
        if let Some(size) = BoundBrick::read(doc, layer) {
            self.bricks.entry(layer.name.clone()).or_default().push(size);
        }
    }

    fn check_brick(&self, doc: &Document, layer: &formo_api::Layer) -> Result<()> {
        if let Some(sizes) = self.bricks.get(&layer.name) {
            let Some(now) = BoundBrick::read(doc, layer) else { return Ok(()) };
            if sizes.iter().any(|original| {
                (original.from_project || now.from_project)
                    && original.pattern.same_brick_kind(now.pattern)
                    && original.size != now.size
            }) {
                return fail("layer_bricks", "Match the inherited brick sizes in both projects.");
            }
        }
        Ok(())
    }

    fn capture(&mut self, doc: &Document, names: &HashSet<&String>) -> Result<()> {
        if names.is_empty() {
            return Ok(());
        }
        for layer in doc.layers.iter().filter(|l| names.contains(&l.name)) {
            self.record_brick(doc, layer);
            self.layers.insert(layer.name.clone(), (layer.folder.clone(), layer.printable));
            let mut key = layer.folder.as_ref();
            while let Some(name) = key {
                if self.folders.contains_key(name) {
                    break;
                }
                let folder = doc.layer_folders.iter().find(|f| &f.name == name)
                    .ok_or_else(hierarchy::missing)?;
                self.folders.insert(name.clone(), folder.parent.clone());
                key = folder.parent.as_ref();
            }
        }
        Ok(())
    }

    fn check(&self, doc: &Document, pending: &[formo_api::Layer], allow_missing: bool) -> Result<()> {
        if self.default_printable.is_some_and(|print| print != doc.layers[0].printable) {
            return fail("layer_print", "Match default layer printing in both projects.");
        }
        if self.default_printable.is_some() {
            self.check_brick(doc, &doc.layers[0])?;
        }
        if self.layers.is_empty() {
            return Ok(());
        }
        let matches = self.folders.iter().all(|(name, parent)| {
            doc.layer_folders.iter().any(|row| &row.name == name && &row.parent == parent)
        });
        let mut found = 0;
        let mut filed = 0;
        for layer in doc.layers.iter().chain(pending) {
            if let Some((expected, printable)) = self.layers.get(&layer.name) {
                if expected != &layer.folder {
                    return fail("layer_folder", "Match the layer folder in both projects.");
                }
                if *printable != layer.printable {
                    return fail("layer_print", "Match layer printing in both projects.");
                }
                self.check_brick(doc, layer)?;
                if let Some((bound, colour)) = self.matched.get(&layer.name) {
                    if bound != layer || doc.lines.color(layer) != *colour {
                        return fail("conflict", "Insert with unchanged project layer settings and line colours.");
                    }
                }
                found += 1;
                filed += usize::from(expected.is_some());
            }
        }
        // A destination may lack an unfiled layer at clipboard binding,
        // but every reference must resolve before any placement.
        if !matches || filed != self.layers.values().filter(|(path, _)| path.is_some()).count() {
            return fail("layer_folder", "Match the layer folder path in both projects.");
        }
        if !allow_missing && found != self.layers.len() {
            return fail("missing_layer", "Restore the referenced layers before pasting.");
        }
        Ok(())
    }
}

pub struct GeometryClip {
    member_copy: Option<Box<MemberCopy>>,
    resources: Option<Box<crate::model::ModelResources>>,
    id: uuid::Uuid,
    document: String,
    state: u64,
    owners: HashSet<String>,
    // One slot per node in depth-first placement order. Only detached
    // families have an index. Live references keep their prototype ID.
    definitions: Vec<Option<usize>>,
    // Only a staged source cut can travel without resolving a live owner.
    // A destination's array seed is never a new transferable source.
    staged_cut: bool,
    // A transferred copy carries no live links to either tree. Source IDs
    // are labels, even in a second project opened from the very same FM.
    fresh_import: bool,
    // Maximum number of child levels below a selected placement.
    depth: usize,
    // Keep the root classification when import strips source IDs.
    groups_only: bool,
    scope: ClipScope,
    // Undoing a survey import can free a slot for an unrelated import.
    // A clip may reuse that slot only while it denotes the very same record.
    surveys: Vec<(usize, std::sync::Weak<crate::model::survey::Survey>)>,
    layer_paths: Arc<LayerPaths>,
    rows: Vec<Creation>,
    paints: Vec<(String, [f64; 3], Option<Arc<Tile>>)>,
}

pub(super) struct Paste<'a> {
    clip: &'a GeometryClip,
    pub(super) family: Option<usize>,
    path: &'a [String],
    placements: ClipPlacements<'a>,
}

impl Paste<'_> {
    pub(super) fn mode(&self) -> GestureMode<'_> {
        GestureMode::Paste {
            resources: self.clip.resources.as_deref(),
            rows: &self.clip.rows,
            definitions: &self.clip.definitions,
            family: self.family,
            path: self.path,
            placements: self.placements,
        }
    }

    pub(super) fn series(&self, source: Option<Arc<super::CopiedSelection>>) -> super::array::Series {
        super::array::Series::paste(self.clip.id, self.path, self.placements, source)
    }
}

impl GeometryClip {
    /// Names and original IDs for display during a replacement review.
    /// The source may since have been cut, regrouped or renamed.
    pub fn source_labels(&self) -> impl ExactSizeIterator<Item = (&str, &str)> {
        self.rows
            .iter()
            .map(|row| (row.object.name.as_str(), row.object.id.as_str()))
    }

    /// Directly selected instances that will retain a live link on paste.
    /// Group descendants are listed separately by the removal review.
    pub fn linked_instances(&self) -> impl Iterator<Item = &str> {
        self.rows
            .iter()
            .filter_map(|row| row.source_id().map(|_| row.object.id.as_str()))
    }

    /// A transferable selection with at least one shared definition.
    /// Loose roots in the selection still participate in ordinary welding.
    pub fn component_selection(&self) -> bool {
        self.staged_cut || !self.owners.is_empty()
    }

    /// At least one family needs a new definition on paste.
    pub fn creates_definitions(&self) -> bool {
        !self.definitions.is_empty()
    }

    /// Loose geometry and groups with no shared definitions.
    pub fn independent(&self) -> bool {
        self.owners.is_empty() && self.definitions.is_empty()
    }

    pub fn groups_only(&self) -> bool {
        self.groups_only
    }

    pub fn includes_group(&self) -> bool {
        !self.definitions.is_empty()
            || self
                .rows
                .iter()
                .any(|row| row.container.is_some() || row.source_id().is_some())
    }

    /// The snapshot includes a sign or terrain that cannot be nested.
    pub fn root_only(&self) -> bool {
        self.scope != ClipScope::Anywhere
    }

    /// A survey or profile bound at capture restricts this clip to its source.
    pub fn local_only(&self) -> bool {
        self.scope == ClipScope::ProjectRoot
    }

    /// A cross-project transfer rebuilds every family in the destination.
    /// Destination-local array seeds cannot be used as transfer sources.
    pub fn permits_transfer(&self, path: &[String]) -> bool {
        let allowed = match self.scope {
            ClipScope::Anywhere => true,
            ClipScope::Root => path.is_empty() && !self.fresh_import,
            ClipScope::ProjectRoot => false,
        };
        allowed
            && path.len() + self.depth <= hierarchy::MAX_DEPTH
            && (self.independent() || self.component_selection())
    }

    /// The selection must fit under at least one parent. Linked and
    /// detached curves are resolved separately during document admission.
    pub fn permits_embedding(&self) -> bool {
        !self.root_only() && self.depth < hierarchy::MAX_DEPTH
    }

    /// An independent copy may enter another group, never its own subtree.
    pub fn permits_path(&self, path: &[String]) -> bool {
        (path.is_empty() || !self.root_only())
            && path.len() + self.depth <= hierarchy::MAX_DEPTH
            && (path.is_empty()
                || self.fresh_import
                || !self
                    .rows
                    .iter()
                    .any(|row| row.container.is_some() && path.contains(&row.object.id)))
    }
}

impl Document {
    /// Prepare the visible model as one independent group at the source
    /// origin. The source may be open or a decoded file snapshot. Paste
    /// allocates all destination IDs and rechecks the destination layers.
    pub fn prepare_model_insert(
        &self,
        base: &str,
        source: &Document,
        source_base: &str,
        name: String,
    ) -> Result<GeometryClip> {
        self.prepare_insert(base, source, source_base, name, false)
    }

    /// Check a session-local library binding against the original owner.
    /// Replacing the occurrence with a different family invalidates it.
    pub fn is_root_definition(&self, id: &str) -> bool {
        self.index.get(id).is_some_and(|&at| self.objects[at].source_id() == Some(id))
    }

    /// Prepare one bundled definition. The returned preview and pending
    /// clip share the same local coordinates and bottom-centre anchor.
    pub fn prepare_starter_insert(&self, base: &str, bytes: &[u8], name: String)
        -> Result<(GeometryClip, Vec<[[f32; 3]; 2]>)>
    {
        self.check_starter_scope(base)?;
        StarterModel::decode(bytes, name)?.bind(self, base)
    }

    fn check_starter_scope(&self, base: &str) -> Result<()> {
        if self.ctx.revision() != base || self.ctx.editing_group {
            return fail("conflict", "Leave group editing and choose the component again.");
        }
        Ok(())
    }

    fn prepare_insert(
        &self, base: &str, source: &Document, source_base: &str, name: String, starter: bool,
    ) -> Result<GeometryClip> {
        if self.ctx.revision() != base || source.ctx.revision() != source_base
            || self.ctx.document_id == source.ctx.document_id
        {
            return fail("conflict", "Choose another open model at its current revision.");
        }
        if !source.dimensions.is_empty() || !source.labels.is_empty()
            || !source.reference_images.is_empty() || !source.plugin_data.is_empty()
            || !source.site.routes.is_empty() || !source.site.markers.is_empty()
            || !source.site.surveys.is_empty() || source.site.datum.is_some()
        {
            return fail("protected_model", "Keep dimensions, labels, reference images and linked data in their original project.");
        }
        let skip = source.initial_figure();
        let count = source.objects.len() - usize::from(skip.is_some());
        if !(1..=formo_api::MAX_GROUP_MEMBERS).contains(&count) {
            return fail("model_size", "Insert 1 to 255 objects apart from the initial figure.");
        }
        let control = RequestControl::default();
        let mut reader = Batch::new(source, Unit::M, true, &control);
        let mut children = Vec::with_capacity(count);
        for root in &source.objects {
            if Some(root.object.id.as_str()) != skip {
                children.push(reader.capture_row(&[], root.object.id.clone(), &[], None)?);
            }
        }
        // An existing independent group already provides the isolation
        // boundary. Stamp its pose relative to the file origin just once.
        let single = children.len() == 1 && (children[0].container.is_some() || starter);
        let terrain = children.iter().any(|row| {
            row.container
                .as_ref()
                .is_some_and(|group| group.terrain.is_some())
        });
        if terrain && (!single || starter) {
            return fail(
                "model_terrain",
                "Copy unbound terrain separately and paste it at the project root.",
            );
        }
        let lettering = children.iter().any(|row| {
            row.container
                .as_ref()
                .is_some_and(|group| group.text.is_some())
        });
        if lettering && (!single || starter) {
            return fail(
                "model_lettering",
                "The model contains lettering and other objects. Copy the sign and paste it at the project root.",
            );
        }
        let roots = if lettering || terrain {
            // A sign or terrain named "Group" still has an authored label.
            children
        } else if single {
            // Native Make Group uses a localized placeholder. Old projects
            // used a numbered one. Only replace these exact patterns.
            let label = &mut children[0].object.name;
            if matches!(label.as_str(), "Group" | "组")
                || label.strip_prefix("Group ").is_some_and(|n| {
                    !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())
                })
            {
                *label = crate::model::batch::name(name)?;
            }
            children
        } else {
            let target = Batch::new(self, Unit::M, true, &control);
            let mut object = target.placement_record(
                uuid::Uuid::new_v4().simple().to_string(), Some(name), [0.; 3], "", None,
            )?;
            // Its destination layer is bound below, never against a source
            // layer with a coincidentally matching name.
            object.layer = None;
            object.child_count = children.len();
            vec![Creation {
                object,
                mesh: None,
                container: Some(Box::new(hierarchy::Container {
                    source: None,
                    text: None,
                    terrain: None,
                    children,
                })),
            }]
        };
        let rebind_root = starter || !single;
        let clip = source.freeze_rows(roots, None, rebind_root)?;
        if clip.local_only() {
            return fail(
                "model_terrain",
                "Keep surveyed or profiled terrain in its original project.",
            );
        }
        if !clip.permits_transfer(&[]) {
            return fail("limit", "Reduce the nesting depth before inserting the model.");
        }
        // Detach families while their original palette and definitions can
        // still be verified. Only then bind the frozen tree to its destination.
        let mut local = if clip.component_selection() {
            if !source.retains_clip_owners(&clip) {
                return fail("conflict", "Check the source component definitions.");
            }
            source.map_definitions(source, &clip, &Default::default())?
        } else {
            clip
        };
        local.fresh_import = true;
        local.document = self.ctx.document_id.clone();
        local.state = self.history_state;
        self.bind_model_resources(source, &mut local, base)?;
        if rebind_root {
            local.rows[0].object.layer = self.ctx.active_layer.clone();
            let paths = Arc::make_mut(&mut local.layer_paths);
            if let Some(name) = &self.ctx.active_layer {
                paths.capture(self, &HashSet::from([name]))?;
            } else {
                paths.default_printable = Some(self.layers[0].printable);
                paths.record_brick(self, &self.layers[0]);
            }
        }
        Ok(local)
    }

    fn bind_model_resources(
        &self, source: &Document, clip: &mut GeometryClip, base: &str,
    ) -> Result<()> {
        let mut additions = crate::model::ModelResources {
            base: base.to_owned(), layers: Vec::new(), paints: Vec::new(),
        };
        let existing: std::collections::HashMap<_,_> =
            self.layers.iter().map(|l| (&l.name,l)).collect();
        let mut matched = HashMap::new();
        for layer in source.layers.iter().filter(|l| clip.layer_paths.layers.contains_key(&l.name)) {
            if !layer.writable() || layer.pat.is_some() || layer.lin.is_some() {
                return fail("layer", "Check locked layers and external pattern definitions.");
            }
            let colour = source.lines.color(layer);
            if self.lines.color(layer) != colour {
                return fail("layer", "Match the line type colours in both projects.");
            }
            if let Some(other) = existing.get(&layer.name) {
                if *other != layer {
                    return fail("layer", "Match the layer settings in both projects.");
                }
            } else {
                additions.layers.push(layer.clone());
            }
            matched.insert(layer.name.clone(), (layer.clone(), colour));
        }
        if !matched.is_empty() {
            Arc::make_mut(&mut clip.layer_paths).matched = matched;
        }
        // Insertion may supply a missing layer, but never create a directory.
        clip.layer_paths.check(self, &additions.layers, false)?;
        let tiles: std::collections::HashMap<_,_> = self.textures.iter().collect();
        clip.paints.sort_by_key(|(name,_,_)| source.materials.get_index_of(name));
        // Reserve even later source keys. An incoming "Brick (2)" must
        // keep its own identity when "Brick" conflicts in this project.
        let mut reserved: HashSet<_> = clip.paints.iter().map(|p| p.0.clone()).collect();
        let mut names = HashMap::new();
        let mut probes = 1_000_000usize;
        for (key, rgb, image) in &mut clip.paints {
            let conflicts = |label: &String| {
                self.materials.get(label).is_some_and(|color| {
                    color != rgb || match (tiles.get(label), image.as_ref()) {
                        (None, None) => false,
                        (Some(a), Some(b)) => a.metres != b.metres || a.pixels != b.pixels || a.rgba != b.rgba,
                        _ => true,
                    }
                })
            };
            if conflicts(key) {
                for n in 2.. {
                    if probes == 0 {
                        return fail("limit", "Reduce the number of colliding material names.");
                    }
                    probes -= 1;
                    let suffix = format!(" ({n})");
                    let candidate = key.chars().take(120 - suffix.len()).collect::<String>() + &suffix;
                    if !reserved.contains(&candidate) && !conflicts(&candidate) {
                        reserved.insert(candidate.clone());
                        names.insert(std::mem::replace(key, candidate.clone()), candidate);
                        break;
                    }
                }
            }
            if self.materials.contains_key(key.as_str()) {
                *image = tiles.get(&*key).copied().cloned();
            } else {
                let channels = crate::paint::rgb8(*rgb);
                if crate::paint::normalized(channels) != *rgb {
                    return fail("material_conflict", "Keep the original colour precision.");
                }
                additions.paints.push((formo_api::Material {
                    name: key.clone(), rgb: Some(channels),
                },image.clone()));
            }
        }
        let count = additions.layers.len() + additions.paints.len();
        if count > formo_api::MAX_STEPS {
            return fail("limit","Insert at most 256 new layers and materials at a time.");
        }
        if !names.is_empty() {
            // Preserve one immutable mesh per detached definition, including
            // when all the numbered materials already exist on a repeat insert.
            let mut slots = clip.definitions.iter();
            let mut mapped = HashMap::<usize, crate::model::Mesh>::new();
            hierarchy::visit_mut(&mut clip.rows, true, &mut |row, _| {
                let family = slots.next().copied().flatten();
                if let Some(key) = &mut row.object.material {
                    if let Some(name) = names.get(key) {
                        *key = name.clone();
                    }
                }
                if let Some(mesh) = &mut row.mesh {
                    if let Some(shared) = family.and_then(|id| mapped.get(&id)) {
                        *mesh = shared.clone();
                    } else {
                        *mesh = super::ResourceKind::Material.remap_mesh(mesh, |key| {
                            names.get(key).map(String::as_str)
                        })?;
                        if let Some(id) = family {
                            mapped.insert(id, mesh.clone());
                        }
                    }
                }
                Ok(())
            })?;
        }
        if count > 0 {
            let control = RequestControl::default();
            Batch::new(self, Unit::M, true, &control).model_resources(&additions)?;
            clip.resources = Some(Box::new(additions));
        }
        Ok(())
    }

    /// Resolve all indices in one observed revision. Independent geometry
    /// survives source changes. Shared occurrences recheck the definition.
    pub fn capture_geometry(
        &self,
        base: &str,
        path: &[String],
        selection: Vec<(String, Vec<Element>)>,
    ) -> Result<GeometryClip> {
        self.capture_rows(base, path, selection, false)
    }

    /// Capture a direct move-copy or rotate-copy in an open ordinary group.
    /// Retain the validated rows separately from the frozen placement mesh.
    pub fn capture_member_copy(
        &self,
        base: &str,
        path: &[String],
        selection: Vec<(String, Vec<Element>)>,
    ) -> Result<GeometryClip> {
        if path.is_empty() {
            return fail("scope", "Select direct children in an open group.");
        }
        self.capture_rows(base, path, selection, true)
    }

    fn capture_rows(
        &self,
        base: &str,
        path: &[String],
        selection: Vec<(String, Vec<Element>)>,
        member_copy: bool,
    ) -> Result<GeometryClip> {
        if self.ctx.revision() != base || path.len() > hierarchy::MAX_DEPTH {
            return fail("conflict", "Select geometry in the current revision.");
        }
        if !(1..=255).contains(&selection.len()) {
            return fail("limit", "Copy 1 to 255 selections.");
        }
        let mut inherited = None;
        if let Some((root, tail)) = path.split_first() {
            let mut node = self.root_group(root)?;
            inherited = node.object.material.as_ref();
            for id in tail {
                node = node
                    .children()
                    .iter()
                    .find(|c| c.object.id == *id)
                    .ok_or_else(hierarchy::missing)?;
                inherited = node.object.material.as_ref().or(inherited);
            }
        }
        let control = RequestControl::default();
        let mut batch = Batch::new(self, Unit::M, true, &control);
        let mut seen = HashSet::new();
        let mut rows = Vec::with_capacity(selection.len());
        let mut picked = member_copy.then(super::CopiedSelection::default);
        for (id, elements) in selection {
            if !seen.insert(id.clone()) {
                return fail("selection", "Select each source only once.");
            }
            let row = batch.capture_row(path, id, &elements, inherited)?;
            if let Some(pick) = &mut picked {
                if elements.is_empty() {
                    pick.whole.push(row.object.id.clone());
                } else {
                    pick.parts.insert(row.object.id.clone(), elements);
                }
            }
            rows.push(row);
        }
        let mut clip = self.freeze_geometry(rows)?;
        if let Some(selection) = picked {
            if !clip.includes_group() {
                return fail("scope", "Select a subgroup or component instance.");
            }
            clip.member_copy = Some(Box::new(MemberCopy {
                revision: base.to_owned(),
                parent: path.to_vec(),
                selection: Arc::new(selection),
            }));
        }
        Ok(clip)
    }

    /// Copy selected elements out of an open leaf component. Read local
    /// topology from its owner and placement from the actual occurrence.
    pub fn capture_component_geometry(
        &self,
        base: &str,
        occurrence: &str,
        expected: usize,
        elements: &[Element],
    ) -> Result<GeometryClip> {
        if base != self.ctx.revision() {
            return fail("conflict", "Select geometry in the current revision.");
        }
        if elements.is_empty() {
            return fail("selection", "Select edges or faces inside the component.");
        }
        let control = RequestControl::default();
        let mut batch = Batch::new(self, Unit::M, true, &control);
        let row = batch.capture_component_row(occurrence, expected, elements)?;
        self.freeze_geometry(vec![row])
    }

    fn accepts_transfer(&self, source: &Document, clip: &GeometryClip) -> bool {
        source.ctx.document_id == clip.document
            && clip.permits_transfer(&[])
            && (clip.scope != ClipScope::Root || self.ctx.document_id != source.ctx.document_id)
    }

    // Unlike model insertion, ordinary paste cannot add missing resources.
    // Same-project copies continue to follow the original layers after moves.
    fn check_transfer_paths(&self, source: &Document, clip: &GeometryClip) -> Result<()> {
        if self.ctx.document_id != source.ctx.document_id {
            clip.layer_paths.check(source, &[], false)?;
            clip.layer_paths.check(self, &[], true)?;
        }
        Ok(())
    }

    /// Explicit transfer between two open native projects. The ordinary
    /// paste methods still reject foreign handles. Resolve paint by content
    /// before minting a destination-local clip, never by name alone.
    pub fn import_geometry_clip(
        &self,
        source: &Document,
        clip: &GeometryClip,
    ) -> Result<GeometryClip> {
        if !clip.independent() || !self.accepts_transfer(source, clip) {
            return fail(
                "conflict",
                "Copy independent geometry from an open project.",
            );
        }
        self.check_transfer_paths(source, clip)?;
        self.check_clip_paints(clip)?;
        let mut local = self.freeze_rows(clip.rows.clone(), Some(clip), false)?;
        local.fresh_import = clip.fresh_import || self.ctx.document_id != source.ctx.document_id;
        Ok(local)
    }

    /// Resolve the future clipboard while the original selection is still
    /// present. The host publishes this snapshot only on accepted removal.
    pub fn prepare_member_cut(
        &self,
        path: &[String],
        clip: &GeometryClip,
    ) -> Result<Option<GeometryClip>> {
        let conflict =
            || formo_api::Failure::new("conflict", "Review the selected instances again.");
        if self.ctx.document_id != clip.document
            || self.history_state != clip.state
            || clip.owners.is_empty()
            || !clip.definitions.is_empty()
        {
            return Err(conflict());
        }
        let (root, tail) = path.split_first().ok_or_else(conflict)?;
        let mut parent = self.root_group(root)?;
        for id in tail {
            parent = parent
                .children()
                .iter()
                .find(|r| &r.object.id == id)
                .ok_or_else(conflict)?;
        }
        if !clip.permits_path(path) || parent.source_id().is_some() {
            return Err(conflict());
        }
        // Capture assigns fresh IDs to descendants. Resolve the exact
        // original subtrees from the selected direct placements instead.
        let mut children: HashSet<_> = clip
            .rows
            .iter()
            .filter(|r| r.container.is_some() || r.source_id().is_some())
            .map(|r| r.object.id.as_str())
            .collect();
        let mut selected = HashSet::new();
        for child in parent
            .children()
            .iter()
            .filter(|c| children.remove(c.object.id.as_str()))
        {
            for row in hierarchy::walk(std::slice::from_ref(child)) {
                if row.source_id().is_some() {
                    selected.insert(row.object.id.as_str());
                }
            }
        }
        if !children.is_empty() {
            return Err(conflict());
        }
        let at_risk: HashSet<_> = clip
            .owners
            .iter()
            .filter(|id| selected.contains(id.as_str()))
            .map(String::as_str)
            .collect();
        if at_risk.is_empty() {
            return Ok(None);
        }
        let next = super::removal::surviving_instances(self, &selected, &at_risk);
        let mut live = std::collections::HashMap::new();
        for id in &clip.owners {
            if let Some((_, successor)) = next.get(id.as_str()) {
                live.insert(id.as_str(), successor.as_str());
            } else if !at_risk.contains(id.as_str()) {
                live.insert(id.as_str(), id.as_str());
            }
        }
        self.stage_cut(clip, &live).map(Some)
    }

    /// Rebind each surviving family to the same owner as the reviewed
    /// removal. Only families with no remaining placements need a new mesh.
    pub fn prepare_root_cut(&self, clip: &GeometryClip) -> Result<GeometryClip> {
        // Only shared leaves change owners here. Freezing again preserves
        // the placement restrictions of signs and terrain.
        if clip.state != self.history_state
            || clip.document != self.ctx.document_id
            || clip.owners.is_empty()
            || !clip.definitions.is_empty()
        {
            return fail("conflict", "Review the original placements again.");
        }
        let selected: HashSet<_> = clip.rows.iter().map(|r| r.object.id.as_str()).collect();
        if selected.iter().any(|id| !self.index.contains_key(*id)) {
            return fail("conflict", "Review the top-level placements again.");
        }
        let plans = super::regroup::families::root_transfers(self, &selected, true)?;
        let mut live: std::collections::HashMap<_, _> = plans
            .iter()
            .map(|p| (p.original(), p.successor()))
            .collect();
        // Capture canonicalizes every shared leaf to its visible owner
        // whenever possible. Embedded-only families use their first child.
        let mut embedded = HashSet::new();
        for owner in &clip.owners {
            if self.nested.contains_key(owner.as_str()) {
                embedded.insert(owner.as_str());
            } else if !selected.contains(owner.as_str()) {
                live.insert(owner.as_str(), owner.as_str());
            }
        }
        if !embedded.is_empty() {
            for (id, (_, successor)) in
                super::removal::surviving_instances(self, &selected, &embedded)
            {
                live.insert(id, successor.as_str());
            }
        }
        self.stage_cut(clip, &live)
    }

    fn stage_cut(
        &self,
        clip: &GeometryClip,
        live: &std::collections::HashMap<&str, &str>,
    ) -> Result<GeometryClip> {
        if !self.retains_surveys(clip) {
            return fail("conflict", "Review the terrain survey again.");
        }
        let mut staged = self.map_definitions(self, clip, live)?;
        staged.staged_cut = staged.creates_definitions();
        Ok(staged)
    }

    /// Freeze a complete component selection before the removal review.
    /// The workbench publishes it only after the confirmed edit succeeds.
    pub fn prepare_component_cut(&self, clip: &GeometryClip) -> Result<GeometryClip> {
        if clip.owners.is_empty()
            || clip.root_only()
            || !clip.definitions.is_empty()
            || clip.document != self.ctx.document_id
            || clip.state != self.history_state
        {
            return fail("conflict", "Select the original placements again.");
        }
        // A detached definition is safe only when every occurrence belongs
        // to a selected root. Embedded copies may use a local source ID.
        let roots: HashSet<_> = clip.rows.iter().map(|r| r.object.id.as_str()).collect();
        if roots.iter().any(|id| !self.index.contains_key(*id)) {
            return fail("conflict", "Review the top-level placements again.");
        }
        for root in &self.objects {
            if roots.contains(root.object.id.as_str()) {
                continue;
            }
            if hierarchy::walk(std::slice::from_ref(root)).any(|row| {
                row.source_id().is_some_and(|id| {
                    let key = self
                        .nested
                        .get(id)
                        .and_then(|link| link.visible.as_deref())
                        .unwrap_or(id);
                    clip.owners.contains(key)
                })
            }) {
                return fail(
                    "definition_conflict",
                    "Keep the definition with its surviving instances.",
                );
            }
        }
        let mut staged = self.import_component_clip(self, clip)?;
        staged.staged_cut = true;
        Ok(staged)
    }

    /// Import one selection as fresh definitions. Resolve source occurrences
    /// first, then discard their owner IDs before crossing the document boundary.
    pub fn import_component_clip(
        &self,
        source: &Document,
        clip: &GeometryClip,
    ) -> Result<GeometryClip> {
        if !clip.component_selection()
            || !self.accepts_transfer(source, clip)
            || !source.retains_clip_owners(clip)
        {
            return fail(
                "conflict",
                "Copy whole components again from the open source project.",
            );
        }
        self.check_transfer_paths(source, clip)?;
        self.check_clip_paints(clip)?;
        self.map_definitions(source, clip, &std::collections::HashMap::new())
    }

    // Retain live links within a cut. Across projects every live link
    // becomes local, while already detached families keep their own slots.
    fn map_definitions(
        &self,
        source: &Document,
        clip: &GeometryClip,
        live: &std::collections::HashMap<&str, &str>,
    ) -> Result<GeometryClip> {
        let fresh_import = self.ctx.document_id != source.ctx.document_id;
        let control = RequestControl::default();
        let mut batch = Batch::new(source, Unit::M, true, &control);
        let mut rows = clip.rows.clone();
        let mut first = std::collections::HashMap::new();
        let mut keys = Vec::with_capacity(rows.len());
        hierarchy::visit_mut(&mut rows, true, &mut |row, root| {
            let Some(owner) = row.source_id() else {
                keys.push(None);
                return Ok(());
            };
            let mesh = row.mesh.as_ref().ok_or_else(hierarchy::missing)?;
            let (key, _) = batch.linked_mesh(owner, &row.object, Some(mesh))?;
            if let Some(&successor) = live.get(key.as_str()) {
                row.object.prototype_id = Some(successor.to_owned());
                keys.push(None);
                return Ok(());
            }
            if mesh.attributes().is_some_and(|a| {
                a.edges.iter().any(|e| e.protected) || a.faces.iter().any(|f| f.protected)
            }) {
                return fail(
                    "protected_mesh",
                    "Keep protected geometry in its original definition.",
                );
            }
            // A root handle takes precedence over an earlier group child.
            let entry = first.entry(key.clone()).or_insert((keys.len(), root));
            if root && !entry.1 {
                *entry = (keys.len(), true);
            }
            keys.push(Some(key));
            row.object.prototype_id = None;
            Ok(())
        })?;
        let mut local = self.freeze_rows(rows, Some(clip), false)?;
        local.groups_only = clip.groups_only;
        local.fresh_import = clip.fresh_import || fresh_import;
        if !first.is_empty() || !clip.definitions.is_empty() {
            local.definitions = keys
                .into_iter()
                .enumerate()
                .map(|(i, key)| key.map(|k| first[&k].0)
                    .or_else(|| clip.definitions.get(i).copied().flatten()))
                .collect();
        }
        Ok(local)
    }

    fn check_clip_paints(&self, clip: &GeometryClip) -> Result<()> {
        for (key, rgb, image) in &clip.paints {
            let same_image = match (self.textures.get(key), image.as_deref()) {
                (None, None) => true,
                (Some(a), Some(b)) => {
                    a.pixels == b.pixels && a.metres == b.metres && a.rgba == b.rgba
                }
                _ => false,
            };
            if !same_image || self.materials.get(key) != Some(rgb) {
                return fail(
                    "material_conflict",
                    "Match the paint and texture in both projects before pasting.",
                );
            }
        }
        Ok(())
    }

    pub(super) fn freeze_geometry(&self, rows: Vec<Creation>) -> Result<GeometryClip> {
        self.freeze_rows(rows, None, false)
    }

    // Retargeting component owners or importing a clip never changes the
    // original terrain bindings. An identical UID in the destination may
    // have its own profiles, unrelated to the incoming placement.
    fn freeze_rows(
        &self,
        rows: Vec<Creation>,
        original: Option<&GeometryClip>,
        rebind_root: bool,
    ) -> Result<GeometryClip> {
        let mut names = std::collections::BTreeSet::new();
        let mut layers = HashSet::new();
        let mut uses_default = false;
        let mut owners = HashSet::new();
        let mut depth = 0;
        let mut scope = original.map_or(ClipScope::Anywhere, |clip| clip.scope);
        let mut surveys = original.map_or_else(Vec::new, |clip| clip.surveys.clone());
        let mut terrain_ids = HashSet::new();
        let mut pending: Vec<_> = rows.iter().map(|r| (r, 0)).collect();
        while let Some((row, level)) = pending.pop() {
            depth = depth.max(level);
            if let Some(group) = &row.container {
                if group.text.is_some() || group.terrain.is_some() {
                    if level != 0 {
                        return fail(
                            "placement",
                            "Keep lettering and terrain at the project root.",
                        );
                    }
                    if scope == ClipScope::Anywhere {
                        scope = ClipScope::Root;
                    }
                }
                if let Some(display) = group.terrain {
                    if let Some(index) = display.survey {
                        scope = ClipScope::ProjectRoot;
                        if original.is_none() {
                            let record = self
                                .site
                                .surveys
                                .get(index)
                                .ok_or_else(hierarchy::missing)?;
                            surveys.push((index, Arc::downgrade(record)));
                        }
                    } else if original.is_none() && !self.site.routes.is_empty() {
                        terrain_ids.insert(row.object.id.as_str());
                    }
                }
            }
            pending.extend(row.children().iter().map(|r| (r, level + 1)));
            if let Some(id) = row.source_id() {
                owners.insert(id.to_owned());
            }
            names.extend(row.object.material.iter());
            if original.is_none() && !(rebind_root && level == 0) {
                layers.extend(row.object.layer.iter());
                uses_default |= row.object.layer.is_none();
            }
            if let Some(mesh) = row.mesh.as_ref().filter(|_| original.is_none() && !uses_default) {
                // Attributes are sparse. Missing rows and rows containing
                // only paint both depend on the default layer.
                let count = mesh.local();
                uses_default = match mesh.attributes() {
                    None => count.edges > 0 || count.faces > 0,
                    Some(attrs) => {
                        attrs.edges.len() < count.edges
                            || attrs.faces.len() < count.faces
                            || attrs.edges.iter().any(|e| e.layer.is_none())
                            || attrs.faces.iter().any(|f| f.layer.is_none())
                    }
                };
            }
            if let Some(images) = row.mesh.as_ref().and_then(|mesh| mesh.pictures()) {
                names.extend(images.iter().map(|image| &image.material));
                if original.is_none() {
                    layers.extend(images.iter().map(|image| &image.layer));
                }
            }
            if let Some(attrs) = row.mesh.as_ref().and_then(|mesh| mesh.attributes()) {
                if original.is_none() {
                    layers.extend(attrs.edges.iter().filter_map(|e| e.layer.as_ref()));
                    layers.extend(attrs.faces.iter().filter_map(|f| f.layer.as_ref()));
                }
                names.extend(attrs.edges.iter().filter_map(|e| e.material.as_ref()));
                for face in &attrs.faces {
                    names.extend(face.material.iter().chain(&face.back_material));
                }
            }
        }
        if !terrain_ids.is_empty()
            && self
                .site
                .routes
                .iter()
                .filter_map(|r| r.terrain_id.as_deref())
                .any(|id| terrain_ids.contains(id))
        {
            scope = ClipScope::ProjectRoot;
        }
        let images: std::collections::HashMap<_, _> = self
            .textures
            .iter()
            .filter(|(k, _)| names.contains(*k))
            .collect();
        let mut paints = Vec::new();
        for name in names {
            let Some(rgb) = self.materials.get(name) else {
                return fail("missing_material", "Restore the referenced paint.");
            };
            paints.push((name.clone(), *rgb, images.get(name).map(|t| Arc::clone(t))));
        }
        let layer_paths = if let Some(clip) = original {
            Arc::clone(&clip.layer_paths)
        } else {
            let mut paths = LayerPaths::default();
            paths.capture(self, &layers)?;
            if uses_default {
                paths.default_printable = Some(self.layers[0].printable);
                paths.record_brick(self, &self.layers[0]);
            }
            Arc::new(paths)
        };
        Ok(GeometryClip {
            member_copy: None,
            resources: None,
            id: uuid::Uuid::new_v4(),
            document: self.ctx.document_id.clone(),
            state: self.history_state,
            owners,
            definitions: vec![],
            staged_cut: false,
            fresh_import: false,
            depth,
            scope,
            surveys,
            layer_paths,
            groups_only: rows
                .iter()
                .all(|r| r.container.is_some() || r.source_id().is_some()),
            rows,
            paints,
        })
    }

    /// Publish a paste into the current edit context in a single transaction.
    pub fn paste_geometry(
        &mut self,
        base: &str,
        path: &[String],
        clip: &GeometryClip,
        delta: [f64; 3],
    ) -> Reply {
        self.paste_geometry_array(base, path, clip, &[delta])
    }

    /// Add placements in world coordinates at the observed revision.
    pub fn paste_geometry_array(
        &mut self,
        base: &str,
        path: &[String],
        clip: &GeometryClip,
        deltas: &[[f64; 3]],
    ) -> Reply {
        self.apply_clip(
            base,
            Paste {
                clip,
                path,
                placements: ClipPlacements::Translate(deltas),
                family: None,
            },
            None,
        )
    }

    /// Copy a frozen selection around a world-space axis inside an ordinary
    /// group. A replacement must identify the same clip, parent, axis and pivot.
    pub fn paste_rotation_array(
        &mut self,
        base: &str,
        path: &[String],
        clip: &GeometryClip,
        axis: [f64; 3],
        pivot: [f64; 3],
        degrees: &[f64],
        replacement: Option<(Access, &str, usize)>,
    ) -> Reply {
        // Only live occurrences may retain links. Recheck every definition
        // through linked_mesh, including leaves inside a copied child group.
        if path.is_empty()
            || clip.staged_cut
            || clip.creates_definitions()
            || !clip.includes_group()
        {
            return self.ctx.reply().failed(formo_api::Failure::new(
                "scope",
                "Select groups or live components in the open group.",
            ));
        }
        if degrees.len() > 129
            || degrees.iter().enumerate().any(|(i, &angle)| {
                !angle.is_finite()
                    || angle % 360. == 0.
                    || degrees[..i]
                        .iter()
                        .any(|other| angle.rem_euclid(360.) == other.rem_euclid(360.))
            })
        {
            return self.ctx.reply().failed(formo_api::Failure::new(
                "rotation",
                "Use distinct nonzero rotations for the copies.",
            ));
        }
        self.apply_clip(
            base,
            Paste {
                clip,
                path,
                placements: ClipPlacements::Rotate {
                    axis,
                    pivot,
                    degrees,
                },
                family: None,
            },
            replacement,
        )
    }

    /// Paste loose geometry into the open occurrence. The placement count
    /// includes all nested peers. No group or live instance can be flattened.
    pub fn paste_family_array(
        &mut self,
        base: &str,
        path: &[String],
        expected: usize,
        clip: &GeometryClip,
        deltas: &[[f64; 3]],
        replacement: Option<(Access, &str, usize)>,
    ) -> Reply {
        if path.is_empty()
            || !(1..=8192).contains(&expected)
            || !clip.independent()
            || clip.includes_group()
        {
            return self.ctx.reply().failed(formo_api::Failure::new(
                "scope",
                "Paste loose geometry into an open leaf component.",
            ));
        }
        self.apply_clip(
            base,
            Paste {
                clip,
                path,
                placements: ClipPlacements::Translate(deltas),
                family: Some(expected),
            },
            replacement,
        )
    }

    /// Only for a confirmed replacement of this specific clipboard series.
    pub fn replace_paste_array(
        &mut self,
        access: Access,
        first: &str,
        count: usize,
        base: &str,
        path: &[String],
        clip: &GeometryClip,
        deltas: &[[f64; 3]],
    ) -> Reply {
        self.apply_clip(
            base,
            Paste {
                clip,
                path,
                placements: ClipPlacements::Translate(deltas),
                family: None,
            },
            Some((access, first, count)),
        )
    }

    fn retains_surveys(&self, clip: &GeometryClip) -> bool {
        clip.surveys.iter().all(|(index, original)| {
            self.site.surveys.get(*index).is_some_and(|current| {
                original.upgrade().is_some_and(|saved| Arc::ptr_eq(current, &saved))
            })
        })
    }

    /// A Make Unique on the first occurrence can leave its ID and mesh
    /// unchanged while handing the original definition to another owner.
    /// Never retarget a frozen placement across such a split or history gap.
    fn retains_clip_owners(&self, clip: &GeometryClip) -> bool {
        if clip.owners.is_empty() || self.history_state == clip.state {
            return true;
        }
        for entry in self.undo.iter().rev() {
            if entry.patch.replacement.as_ref().is_some_and(|p| p.reuses_owner(&clip.owners)) {
                return false;
            }
            if entry
                .patch
                .forks
                .private
                .iter()
                .any(|id| clip.owners.contains(id))
            {
                return false;
            }
            if entry.alternate_state == clip.state {
                return true;
            }
        }
        false
    }

    fn apply_clip(
        &mut self,
        base: &str,
        plan: Paste<'_>,
        replacement: Option<(Access, &str, usize)>,
    ) -> Reply {
        let Paste {
            clip,
            path,
            placements,
            family,
        } = plan;
        if !(1..=129).contains(&placements.len())
            || placements.len().saturating_mul(clip.rows.len()) > formo_api::MAX_STEPS
            || path.len() > hierarchy::MAX_DEPTH
        {
            return self.ctx.reply().failed(formo_api::Failure::new(
                "limit",
                "Reduce the number of clipboard placements.",
            ));
        }
        if !clip.permits_path(path) {
            return self.ctx.reply().failed(formo_api::Failure::new(
                "placement",
                "Paste outside the original group.",
            ));
        }
        if !self.retains_surveys(clip) {
            return self.ctx.reply().failed(formo_api::Failure::new(
                "conflict",
                "The survey changed. Copy the terrain again.",
            ));
        }
        if clip.document != self.ctx.document_id || !self.retains_clip_owners(clip) {
            return self.ctx.reply().failed(formo_api::Failure::new(
                "conflict",
                "Copy again from the current document and component definition.",
            ));
        }
        let initial = clip.resources.as_ref().filter(|r| r.base == self.ctx.revision());
        if clip.fresh_import {
            let pending = initial.map_or(&[][..], |r| r.layers.as_slice());
            if let Err(error) = clip.layer_paths.check(self, pending, false) {
                return self.ctx.reply().failed(error);
            }
        }
        if clip.resources.as_ref().is_some_and(|r| {
            !path.is_empty() || family.is_some() || (initial.is_none() &&
                r.layers.iter().any(|l| !self.layers.contains(l)))
        }) {
            return self.ctx.reply().failed(formo_api::Failure::new(
                "conflict", "Insert at the top level with unchanged project layers.",
            ));
        }
        if clip.paints.iter().any(|(name, rgb, image)| {
            if initial.is_some_and(|r| r.paints.iter().any(|(m,_)| m.name == *name)) {
                return self.materials.contains_key(name) || self.textures.get(name).is_some();
            }
            self.materials.get(name) != Some(rgb)
                || match (self.textures.get(name), image.as_deref()) {
                    (None, None) => false,
                    (Some(a), Some(b)) => !std::ptr::eq(a, b),
                    _ => true,
                }
        }) {
            return self.ctx.reply().failed(formo_api::Failure::new(
                "conflict",
                "Copy again from this document with current materials.",
            ));
        }
        let mut request = Request::new(Action::Apply);
        request.base = Some(base.to_owned());
        if let Some((access, first, count)) = replacement {
            return self
                .relayout(access, first, count, request, Some(plan))
                .unwrap_or_else(|error| self.ctx.reply().failed(error));
        }
        // Only an immediately continued paste series can reuse destination
        // owners. Relayout above withdraws all old placements and starts fresh.
        // Extensions have a new revision. Their undo selects the prior
        // copies through the confirmed array prefix, never the old source.
        let source = clip.member_copy.as_ref()
            .filter(|m| family.is_none() && m.parent == path && m.revision == base)
            .map(|m| Arc::clone(&m.selection));
        let series = plan.series(source);
        let prior = if clip.definitions.is_empty() {
            None
        } else {
            self.previous_paste(&series, !path.is_empty())
        };
        let mut linked;
        let mode = if let Some(ids) = prior {
            linked = clip.rows.clone();
            let mut previous = Vec::with_capacity(clip.definitions.len());
            // Only loose roots can disappear in a weld. Match the remaining
            // groups and components in placement order, keeping the original
            // slot for every loose row even when no new ID was published.
            let mut created = ids.iter();
            let mut members = None;
            if let Some((root, tail)) = path.split_first() {
                let Ok(mut parent) = self.root_group(root) else {
                    return self.ctx.reply().failed(hierarchy::missing());
                };
                for id in tail {
                    let Some(child) = parent.children().iter().find(|c| &c.object.id == id) else {
                        return self.ctx.reply().failed(hierarchy::missing());
                    };
                    parent = child;
                }
                members = Some(
                    parent
                        .children()
                        .iter()
                        .map(|r| (&r.object.id, r))
                        .collect::<std::collections::HashMap<_, _>>(),
                );
            }
            for original in &linked {
                if original.container.is_none()
                    && original.source_id().is_none()
                    && matches!(clip.definitions.get(previous.len()), Some(None))
                {
                    previous.push(None);
                    continue;
                }
                let root = loop {
                    let Some(row) = created.next().and_then(|id| match &members {
                        Some(rows) => rows.get(id).copied(),
                        None => self.root_group(id).ok(),
                    }) else {
                        return self.ctx.reply().failed(hierarchy::missing());
                    };
                    if row.container.is_some() || row.source_id().is_some() {
                        break row;
                    }
                };
                if root.container.is_some() != original.container.is_some() {
                    return self.ctx.reply().failed(hierarchy::missing());
                }
                previous
                    .extend(hierarchy::walk(std::slice::from_ref(root)).map(Creation::source_id));
            }
            if previous.len() != clip.definitions.len() {
                return self.ctx.reply().failed(hierarchy::missing());
            }
            let mut slots = clip.definitions.iter();
            if let Err(error) = hierarchy::visit_mut(&mut linked, true, &mut |row, _| {
                if let Some(index) = slots.next().ok_or_else(hierarchy::missing)? {
                    row.object.prototype_id =
                        Some(previous[*index].ok_or_else(hierarchy::missing)?.to_owned());
                }
                Ok(())
            }) {
                return self.ctx.reply().failed(error);
            }
            GestureMode::Paste {
                resources: clip.resources.as_deref(),
                rows: &linked,
                definitions: &[],
                family,
                path,
                placements,
            }
        } else {
            plan.mode()
        };
        let reply = crate::model::dispatch_with(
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
                if family.is_some() {
                    Ok(false)
                } else {
                    doc.join_paste(patch, results)
                }
            },
        )
        .unwrap_or_else(|error| self.ctx.reply().failed(error));
        if !reply.events.is_empty() {
            self.remember_copies(series);
        }
        reply
    }
}
