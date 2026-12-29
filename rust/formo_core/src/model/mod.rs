// SPDX-License-Identifier: GPL-3.0-or-later
//! Single command path for native documents, the workbench, MCP and plugins.
//! Hosts supply the current document and one atomic history slot. No work is
//! published until the entire ordered recipe has been planned successfully.

mod analysis;
mod attributes;
mod batch;
use batch::layer_folders;
#[cfg(feature = "python")]
pub(crate) mod bridge;
mod control;
mod data;
mod dimensions;
mod document;
mod edges;
mod explicit;
mod fm;
mod fm_input;
mod geometry;
mod guides;
pub mod cuts;
mod layer_template;
pub mod lin;
pub mod pat;
pub mod scenes;
pub mod watermarks;
pub mod leaders;
pub mod terrain;
pub mod survey;
pub mod textures;
pub mod text3d;
mod hierarchy;
mod journal;
mod linework;
mod placements;
mod prism;
mod profile;
mod resource_zip;
mod resources;
mod snap;
mod step;
mod topology;

pub use control::RequestControl;
pub use document::display;
pub use document::{
    CopiedSelection, Document, GeometryClip, GroupRemovalReview, HiddenSelection, LayerUsage,
    ProfileValue, StarterModel,
};

/// Resolve sketch axes with the same conventions used to create a profile.
/// The columns of the returned frame are U, V and the front normal.
pub fn work_plane(plane: formo_api::WorkPlane) -> Result<formo_api::Frame> {
    Ok(geometry::Orientation::on_plane(plane)?.rows())
}
pub use fm_input::MAX_NATIVE_FILE_BYTES;
use geometry::Mesh;
use journal::Journal;
use std::sync::{Arc, Weak};

use formo_api::{
    Action, ActiveLayerChange, Changes, Event, EventEntry, EventSource, Failure, Layer, Material,
    Measurement, Object, Reply, Request, Step, MAX_STEPS, VERSION,
};
use serde::{Deserialize, Serialize};

pub type Result<T> = std::result::Result<T, Failure>;

/// One ordered palette. Page positions and FM entries retain insertion
/// order while placement stamps and resource edits resolve names directly.
/// Keep exact FM channels. Eight-bit swatches are a view of the palette.
type Palette = indexmap::IndexMap<String, [f64; 3]>;

fn fail<T>(code: &str, message: &str) -> Result<T> {
    Err(Failure::new(code, message))
}

/// Share a replayed change list only while the journal or a reply still
/// owns it. The history limit must not pin a second copy of all the IDs.
struct Receipt {
    applied: String,
    // History requests carry no steps. Keep the original grant requirement
    // even when the event only mentions geometry (e.g. a texture mapping).
    writes_resources: bool,
    forward: Arc<Changes>,
    reverse: Weak<Changes>,
    // A re-layout publishes a net delta but replays a fresh copy batch.
    array_output: Option<Arc<Changes>>,
}

impl Receipt {
    fn new(changes: &Arc<Changes>, applied: String, writes_resources: bool) -> Self {
        Self {
            applied,
            writes_resources,
            forward: Arc::clone(changes),
            reverse: Weak::new(),
            array_output: None,
        }
    }

    fn undo(&mut self) -> (Arc<Changes>, String) {
        if let Some(reverse) = self.reverse.upgrade() {
            return (reverse, self.applied.clone());
        }
        let reverse = Arc::new(self.forward.inverse());
        self.reverse = Arc::downgrade(&reverse);
        (reverse, self.applied.clone())
    }

    fn redo(&self) -> (Arc<Changes>, String) {
        (Arc::clone(&self.forward), self.applied.clone())
    }
}

/// Trusted host grant. It is deliberately not deserializable from a request.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Access {
    pub read: bool,
    pub write: bool,
    pub resources: bool,
    pub history: bool,
    /// Granted separately by the host for the selected objects only.
    /// Neither ordinary write access nor a guest plan confers this right.
    pub remove: bool,
}

impl Access {
    pub const READ: Self = Self {
        read: true,
        write: false,
        resources: false,
        history: false,
        remove: false,
    };
    pub const OWNER: Self = Self {
        read: true,
        write: true,
        resources: true,
        history: true,
        remove: false,
    };

    pub fn intersect(self, other: Self) -> Self {
        Self {
            read: self.read && other.read,
            write: self.write && other.write,
            resources: self.resources && other.resources,
            history: self.history && other.history,
            remove: self.remove && other.remove,
        }
    }
}

#[derive(Debug, Deserialize)]
struct Context {
    pub document_id: String,
    /// Persistent document identity, distinct from the revision scope of an open session.
    pub namespace: String,
    pub generation: u64,
    pub active_layer: Option<String>,
    /// None for hosts which cannot persist a scene bearing.
    #[serde(skip)]
    pub north_deg: Option<f64>,
    /// Names only. Never copy or invalidate every object on a layer toggle.
    pub blocked_layers: std::collections::HashSet<String>,
    pub editing_group: bool,
    /// The document holds vertex references outside the recipe.
    pub has_dimensions: bool,
}

impl Context {
    pub fn revision(&self) -> String {
        self.revision_at(self.generation)
    }

    fn revision_at(&self, generation: u64) -> String {
        format!("{}-{generation}", self.document_id)
    }

    pub fn reply(&self) -> Reply {
        Reply::empty(&self.document_id, &self.revision())
    }
}

#[derive(Clone, Debug, Serialize)]
struct Creation {
    pub object: Object,
    // Only the first placement owns geometry. A sibling references that
    // placement directly, even when its source was itself an instance.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mesh: Option<Mesh>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub container: Option<Box<hierarchy::Container>>,
}

#[derive(Clone, Debug, Serialize)]
struct Edit {
    pub before: Object,
    pub after: Object,
    // Reapplying a named resource refreshes its paint even if its name is unchanged.
    pub repaint: bool,
}

/// Split definitions without copying every sibling into the write set.
/// Sources always point at the original mesh, even after repeated splits.
#[derive(Clone, Debug, Default, Serialize)]
struct Forks {
    /// Existing placements that need a private mesh in the mutable host.
    private: std::collections::BTreeSet<String>,
    /// Each new first placement and its original source.
    sources: std::collections::BTreeMap<String, String>,
    /// Old/new owner for existing siblings. Python derives these from
    /// mesh identity. The native host needs both for exact undo and redo.
    #[serde(skip)]
    links: std::collections::BTreeMap<String, (String, String)>,
    #[serde(skip)]
    handoffs: Vec<hierarchy::Handoff>,
}

impl Forks {
    fn is_empty(&self) -> bool {
        self.private.is_empty() && self.sources.is_empty()
    }
}

/// Native undo keeps the two immutable definitions. The live host retains
/// its original graph and receives only the replacement geometry.
#[derive(Clone, Debug)]
struct GeometryChange {
    before: Mesh,
    after: Mesh,
}

#[derive(Clone, Debug, Serialize)]
struct ColorChange {
    before: [u8; 3],
    after: [u8; 3],
    /// Native history exchanges the exact previous color with the document.
    /// The service owns its own original material references.
    #[serde(skip)]
    exchange: Option<[f64; 3]>,
}

#[derive(Clone, Debug, Serialize)]
struct LayerChange {
    before: Layer,
    after: Layer,
}

#[derive(Clone, Debug, Default, Serialize)]
struct Patch {
    // Only native regroup gestures. The validated element rows are bounded
    // by the batch topology budget and leave with this undo/redo entry.
    #[serde(skip)]
    regroup_parts: Option<Arc<std::collections::BTreeMap<String, Vec<formo_api::Element>>>>,
    #[serde(skip)]
    erased_selection: Option<Box<document::ErasedSelection>>,
    // Session-only catalog keys. No recipe, event or FM field is added.
    #[serde(skip)]
    previous_starters: Option<Box<std::collections::HashMap<&'static str, String>>>,
    #[serde(skip)]
    attribute_topics: attributes::Topics,
    #[serde(skip)]
    curve_transfers: Vec<document::curve_ids::Transfer>,
    #[serde(skip)]
    curve_retained: std::collections::BTreeMap<String, Vec<u8>>,
    #[serde(skip)]
    curve_groups: Vec<(String, String, Vec<u8>)>,
    #[serde(skip)]
    curve_delta: Option<Box<document::curve_ids::Delta>>,
    #[serde(skip)]
    replaced_copies: Vec<Arc<Changes>>,
    #[serde(skip)]
    removal: Option<Box<document::Removal>>,
    #[serde(skip)]
    erased_elements: bool,
    // A geometric join transfers all geometry into a surviving mesh. The
    // former placements are held here for exact, ordered undo.
    #[serde(skip)]
    joined: Option<Box<document::Removal>>,
    #[serde(skip)]
    regroup: Option<Box<document::Regroup>>,
    // A single gesture may dissolve several independent root containers.
    // Preserve request order in receipts, independent of the slot edit order.
    #[serde(skip)]
    additional_regroups: Vec<document::Regroup>,
    #[serde(skip)]
    placed_template: Option<Box<(usize, Creation)>>,
    #[serde(skip)]
    replacement: Option<Box<document::Replacement>>,
    #[serde(skip)]
    piece_swap: Option<Box<Creation>>,
    #[serde(skip)]
    relocation: Option<Box<document::Relocation>>,
    #[serde(skip)]
    member_edit: Option<Box<document::MemberEdit>>,
    #[serde(skip)]
    family: Option<Box<document::FamilyLink>>,
    #[serde(skip)]
    replaced_group: Option<Box<hierarchy::Container>>,
    #[serde(skip)]
    group_change:Option<formo_api::MemberChange>,
    // A bounding-box candidate cannot authorize either a merge or an
    // independent copy. The interactive planner must prove each junction.
    #[serde(skip)]
    member_contacts: std::collections::BTreeSet<(String, String)>,
    /// Source ordinal to current ordinal per final owner, transaction-local.
    /// Independent of the bounded history persisted with an explicit graph.
    #[serde(skip)]
    vertex_maps: std::collections::BTreeMap<String, Arc<Vec<u16>>>,
    #[serde(skip)]
    transfers: Vec<dimensions::Transfer>,
    #[serde(skip)]
    motions: Vec<dimensions::Motion>,
    #[serde(skip)]
    guides: Vec<formo_api::ConstructionGuide>,
    #[serde(skip)]
    guide_moves: std::collections::BTreeMap<usize, formo_api::ConstructionGuide>,
    #[serde(skip)]
    guide_start: Option<usize>,
    #[serde(skip)]
    guide_removal: Option<document::Slots>,
    #[serde(skip)]
    dimensions: Vec<dimensions::Dimension>,
    #[serde(skip)]
    dimension_start: Option<usize>,
    #[serde(skip)]
    has_anchors: bool,
    /// Unanchored FM dimensions can still be hidden by their layer.
    #[serde(skip)]
    has_dimension_rows: bool,
    #[serde(skip)]
    geometry: std::collections::BTreeMap<String, GeometryChange>,
    /// A verified child route for a local geometry change.
    /// Keys never join the top-level editable object index.
    #[serde(skip)]
    member_paths: std::collections::BTreeMap<String, Vec<String>>,
    // A reverse extrusion reflects only the selected leaf's local frame.
    #[serde(skip)]
    member_frame: Option<Box<[geometry::Orientation; 2]>>,
    #[serde(skip)]
    member_forks: std::collections::BTreeMap<String, hierarchy::MemberFork>,
    #[serde(skip)]
    container_fork: Option<Box<hierarchy::ContainerFork>>,
    #[serde(skip)]
    promotions: document::members::Promotions,
    // Final shared definitions, including forks created after a resize.
    // Native history swaps them after the ownership links are in place.
    #[serde(skip)]
    definitions: std::collections::BTreeMap<String, Mesh>,
    #[serde(skip_serializing_if = "Forks::is_empty")]
    forks: Forks,
    #[serde(skip)]
    mounts: Vec<hierarchy::Mount>,
    #[serde(skip)]
    copy_links: std::collections::HashMap<String, hierarchy::CopyLink>,
    #[serde(skip)]
    earlier_instances: Vec<(hierarchy::Embedded, hierarchy::Embedded)>,
    pub created: Vec<Creation>,
    pub edited: Vec<Edit>,
    pub materials: Vec<Material>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    colors: std::collections::BTreeMap<String, ColorChange>,
    pub layers: Vec<Layer>,
    #[serde(skip)]
    layer_folders: Option<Vec<formo_api::LayerFolder>>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    layer_changes: std::collections::BTreeMap<String, LayerChange>,
    #[serde(skip)]
    resource_rename: Option<Box<document::ResourceRename>>,
    pub active_layer: Option<ActiveLayerChange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    north_deg: Option<formo_api::NorthChange>,
    #[serde(skip)]
    sections: Option<Vec<cuts::Section>>,
    // Transient pick restoration is bound to the originating history entry.
    #[serde(skip)]
    section_layer_pick: Option<u64>,
    #[serde(skip)]
    patterns: Option<pat::Library>,
    #[serde(skip)]
    bricks: Option<formo_api::BrickLibrary>,
    // Layer rows that inherit a new masonry size without a stored override.
    #[serde(skip)]
    brick_users: Vec<String>,
    #[serde(skip)]
    lines: Option<lin::Styles>,
    #[serde(skip)]
    scenes: Option<scenes::Book>,
    #[serde(skip)]
    pane_style: Option<Box<formo_api::PaneStyleChange>>,
    #[serde(skip)]
    removes_scene: bool,
    #[serde(skip)]
    scene_visibility: scenes::Visibility,
    #[serde(skip)]
    member_property: Option<Box<document::MemberProperty>>,
    #[serde(skip)]
    hidden_parts: Vec<(formo_api::MeshHandle, Vec<formo_api::Element>)>,
    #[serde(skip)]
    hidden_in: Option<Vec<String>>,
    #[serde(skip)]
    texture_changes: Vec<textures::Change>,
    #[serde(skip)]
    reference_images: Option<Vec<textures::Reference>>,
    site: Option<survey::Book>,
    removes_route: bool,
    #[serde(skip)]
    dimension_edit: Option<dimensions::Change>,
    #[serde(skip)]
    leader: Option<leaders::Change>,
    #[serde(skip)]
    removes_section: bool,
    #[serde(skip)]
    plugin_data: data::Pending,
}

impl Patch {
    fn regroups(&self) -> impl Iterator<Item = &document::Regroup> {
        self.regroup.as_deref().into_iter().chain(&self.additional_regroups)
    }

    /// Metadata in the plugin store has no effect on built-in drawing
    /// buffers. Include layers because revealing a subtree changes capacity.
    fn affects_drawing(&self) -> bool {
        self.removal.is_some()
            || self.member_edit.is_some()
            || self.relocation.is_some()
            || self.replacement.is_some() || self.piece_swap.is_some()
            || self.regroup.is_some()
            || !self.created.is_empty()
            || !self.edited.is_empty()
            || !self.geometry.is_empty()
            || !self.definitions.is_empty()
            || !self.forks.is_empty()
            || !self.member_forks.is_empty()
            || !self.dimensions.is_empty()
            || !self.layers.is_empty()
            || !self.guide_moves.is_empty()
            || self.guide_removal.is_some()
            || !self.guides.is_empty()
            || self.member_property.is_some()
            || !self.scene_visibility.roots.is_empty()
            || self.sections.is_some()
            || self.patterns.is_some()
            || self.bricks.is_some()
            || self.lines.is_some()
            || !self.texture_changes.is_empty()
            || self.reference_images.is_some()
            || self.site.is_some()
            || self.dimension_edit.is_some()
            || self.leader.is_some()
            || !self.layer_changes.is_empty()
            || self.resource_rename.is_some()
            || self.active_layer.is_some()
            || !self.materials.is_empty()
            || !self.colors.is_empty()
    }

    /// Appending an unrelated root or changing a label cannot displace an anchor.
    fn moves_dimensions(&self) -> bool {
        !self.dimensions.is_empty()
            || self.has_anchors
                && (self.removal.is_some()
                    || self.replaced_group.is_some()
                    || self.member_edit.is_some()
                    || self.relocation.is_some()
                    || self.replacement.is_some() || self.piece_swap.is_some()
                    || self.regroup.is_some()
                    || !self.geometry.is_empty()
                    || !self.definitions.is_empty()
                    || !self.forks.is_empty()
                    || !self.member_forks.is_empty()
                    || self.edited.iter().any(|e| {
                        let (a, b) = (&e.before, &e.after);
                        a.translation != b.translation
                            || a.instance_scale != b.instance_scale
                            || a.frame != b.frame
                            || a.rotation_z != b.rotation_z
                            || a.mirrored != b.mirrored
                            || a.prototype_id != b.prototype_id
                    }))
    }

    fn changes(&self, nested: &std::collections::HashSet<String>) -> Changes {
        let mut updated: Vec<_> = self.edited.iter().map(|e| e.after.id.clone()).collect();
        if !self.forks.links.is_empty() {
            let explicit: std::collections::HashSet<_> =
                self.edited.iter().map(|e| &e.after.id).collect();
            updated.extend(
                self.forks
                    .links
                    .keys()
                    .filter(|id| !explicit.contains(id))
                    .cloned(),
            );
        }
        if let Some(fork) = &self.container_fork {
            updated.push(fork.target.clone());
            updated.extend(fork.reassigned.iter().filter(|id| **id != fork.target).cloned());
        }
        if !self.scene_visibility.roots.is_empty() {
            let explicit: std::collections::HashSet<_> =
                self.edited.iter().map(|e| &e.after.id).collect();
            updated.extend(
                self.scene_visibility
                    .roots
                    .iter()
                    .filter(|id| !explicit.contains(id))
                    .cloned(),
            );
        }
        if let Some(property) = &self.member_property {
            // A mixed layer assignment may already mark the root via a mesh edit.
            if !updated.contains(&property.path[0]) {
                updated.push(property.path[0].clone());
            }
        }
        if let Some(target) = &self.piece_swap {
            updated.push(target.object.id.clone());
        }
        // Imported locked or hidden layers can occur in both tables. Index
        // the intersection once and keep the update list in document key order.
        let added_layers: std::collections::HashSet<_> = if self.layer_changes.is_empty() {
            Default::default()
        } else {
            self.layers.iter().map(|layer| &layer.name).collect()
        };
        let mut changes = Changes {
            definitions: self.definition_changes(nested),
            members: self.member_edit.as_ref().map(|d| {
                let mut changes = d.changes();
                for id in self.member_paths.keys() {
                    if !changes.removed.contains(id) && !changes.updated.contains(id) {
                        changes.updated.push(id.clone());
                    }
                }
                changes
            }).or_else(|| self.member_property.as_ref().map(|p| formo_api::MemberChange {
                path: p.path.clone(),
                updated: p.values.keys().cloned().collect(),
                ..Default::default()
            })).or_else(|| self.container_fork.as_ref().map(|fork| formo_api::MemberChange {
                path: vec![fork.target.clone()],
                updated: self.member_paths.keys().cloned().collect(),
                ..Default::default()
            })),
            created: self.created.iter().map(|c| c.object.id.clone()).collect(),
            removed: self
                .removal
                .as_ref()
                .or(self.joined.as_ref())
                .map(|r| r.ids.clone())
                .unwrap_or_default(),
            updated,
            materials_added: self.materials.iter().map(|m| m.name.clone()).collect(),
            materials_updated: self
                .colors
                .keys()
                .chain(self.texture_changes.iter().map(|c| &c.name).filter(|key| {
                    !self.colors.contains_key(*key)
                        && !self.materials.iter().any(|m| &m.name == *key)
                }))
                .cloned()
                .collect(),
            layers_added: self.layers.iter().map(|layer| layer.name.clone()).collect(),
            layer_folders_changed: self.layer_folders.is_some()
                || self.layers.iter().any(|l| l.folder.is_some())
                || self.layer_changes.values().any(|c| c.before.folder != c.after.folder),
            layer_print_changed: self
                .layer_changes
                .values()
                .any(|c| c.before.printable != c.after.printable),
            layers_updated: self
                .layer_changes
                .keys()
                .filter(|key| !added_layers.contains(*key))
                .cloned()
                .collect(),
            sections_changed: self.sections.is_some(),
            patterns_changed: self.patterns.is_some() || self.bricks.is_some(),
            line_types_changed: self.lines.is_some(),
            scenes_changed: self.scenes.is_some() || self.pane_style.is_some(),
            reference_images_changed: self.reference_images.is_some(),
            site_changed:self.site.is_some(),
            labels_changed: self.leader.is_some(),
            guides_changed: !self.guide_moves.is_empty()
                || self.guide_removal.is_some()
                || !self.guides.is_empty(),
            north_deg: self.north_deg.clone(),
            active_layer: self.active_layer.clone(),
            document_data: self
                .plugin_data
                .keys()
                .filter(|key| {
                    !key.ends_with(resources::SUFFIX) && !key.ends_with(data::SCHEMA_SUFFIX)
                })
                .map(|key| key[data::PREFIX.len()..].to_owned())
                .collect(),
            resource_libraries: self
                .plugin_data
                .keys()
                .filter_map(|key| {
                    key[data::PREFIX.len()..]
                        .strip_suffix(resources::SUFFIX)
                        .map(str::to_owned)
                })
                .collect(),
            ..Changes::default()
        };
        if let Some(plan) = &self.replacement {
            changes.updated = plan.updated.clone();
        }
        if let Some(plan) = &self.relocation {
            changes.updated = plan.updated.clone();
            changes.reparented = Some(plan.parent_change());
        }
        if !self.additional_regroups.is_empty() {
            // A weld may absorb a lifted member or a former neighbor. Keep
            // every change of parent, but never advertise a retired ID as live.
            changes.removed.extend(self.regroups().map(|p| p.root.id.clone()));
            changes.updated.retain(|id| !changes.removed.contains(id));
            for plan in self.regroups() {
                changes.reparentings.push(plan.parent_change());
                for id in &plan.members {
                    if !changes.removed.contains(id) && !changes.updated.contains(id) {
                        changes.updated.push(id.clone());
                    }
                }
            }
        } else if let Some(plan) = &self.regroup {
            let parent = plan.parent_change();
            if plan.path.is_empty() {
                if plan.grouping {
                    changes.created.push(plan.root.id.clone());
                } else {
                    changes.removed.push(plan.root.id.clone());
                }
                if plan.root.child_count > plan.members.len() {
                    changes.updated.extend_from_slice(&plan.members);
                } else if parent.joined.is_empty() {
                    changes.updated = plan.members.clone();
                } else {
                    // Reparented members count towards the root delta even if
                    // an exact seam absorbed one. Only live owners are updated.
                    for id in &plan.members {
                        if !changes.removed.contains(id) && !changes.updated.contains(id) {
                            changes.updated.push(id.clone());
                        }
                    }
                }
            }
            changes.reparented = Some(parent);
        }
        if let Some(change)=&self.group_change {changes.members=Some(change.clone());}
        if let Some(rename) = &self.resource_rename {
            rename.changes(&mut changes);
        }
        if !self.brick_users.is_empty() {
            changes.layers_updated.extend_from_slice(&self.brick_users);
            changes.layers_updated.sort_unstable();
        }
        changes
    }
}

/// Fetch only the requested pages and geometry. No whole model JSON export
/// and no second document mirroring live workbench edits.
trait Host {
    /// Whether the host can preserve a full direction matrix in model files.
    const RIGID_PLACEMENTS: bool = false;
    const CURVE_BINDINGS: bool = false;
    fn lettering(&self, _id: &str) -> Result<&Creation> {
        fail("unsupported_host", "Edit lettering in a native document.")
    }
    fn check_terrain_copy(&self, _root: &Creation) -> Result<()> {
        fail("unsupported_host", "Copy terrain in a native document.")
    }
    fn scale_group(&self, _id: &str) -> Result<&Creation> {
        fail("unsupported_host", "Scale groups in a native document.")
    }
    fn family(&self, _target: &formo_api::Target, _expected: usize) -> Result<document::Family> {
        fail(
            "unsupported_host",
            "Edit nested instances in the native document.",
        )
    }
    fn copy_link(
        &self,
        _id: &str,
        _left: &std::cell::Cell<usize>,
    ) -> Result<Option<hierarchy::CopyLink>> {
        Ok(None)
    }
    fn visible_definition<'a>(&'a self, _embedded: &'a str) -> Result<&'a str> {
        fail(
            "unsupported_host",
            "Copy shared members in a native document.",
        )
    }
    fn has_nested_instances(&self, _owner: &str) -> bool {
        true
    }
    fn can_draw_in(&self, _group: &Self::Group<'_>) -> bool {
        false
    }
    fn context(&self) -> &Context;
    fn dimension_rows(&self) -> Option<&[dimensions::Dimension]> {
        None
    }

    fn leaders(&self) -> Option<&[leaders::Leader]> {
        None
    }
    fn textures(&self) -> Option<&textures::Library> {
        None
    }
    fn reference_images(&self) -> Option<&[textures::Reference]> {
        None
    }
    fn site(&self) -> Option<&survey::Book> {
        None
    }
    fn unhide_objects(&self, _last: bool) -> Result<scenes::Visibility> {
        fail(
            "unsupported",
            "Restore hidden objects in a native document.",
        )
    }
    fn set_member_visibility(
        &self,
        _path: &[String],
        _ids: &[String],
        _hidden: bool,
    ) -> Result<scenes::Visibility> {
        fail("unsupported", "Edit members in a native document.")
    }
    fn plan_resource_rename(&self, _kind: document::ResourceKind, _old: &str, _new: &str) -> Result<document::ResourceRename> {
        fail("unsupported_host", "Rename layers and materials in a native document.")
    }
    fn plan_layer_merge(&self, _old: &str, _new: &str) -> Result<document::ResourceRename> {
        fail("unsupported_host", "Merge layers in a native document.")
    }
    fn pictures(&self, _owner: &str) -> Option<&[textures::Reference]> {
        None
    }
    fn scene_roots(&self) -> Option<&[Creation]> {
        None
    }
    fn scenes(&self) -> Option<&scenes::Book> {
        None
    }
    fn line_types(&self) -> Option<(&lin::Styles, &[Layer])> {
        None
    }
    fn patterns(&self) -> Option<(&pat::Library, &[Layer])> {
        None
    }
    fn project_bricks(&self) -> Option<&formo_api::BrickLibrary> {
        None
    }
    fn cuts(&self) -> Option<&[cuts::Section]> {
        None
    }
    fn guides(&self) -> Option<&[formo_api::ConstructionGuide]> {
        None
    }
    fn dimension_count(&self) -> Option<usize> {
        None
    }
    fn list_dimensions(
        &self,
        _offset: usize,
        _limit: usize,
        _bytes: &mut usize,
    ) -> Result<formo_api::Outcome> {
        fail(
            "unsupported_host",
            "Dimension commands require a native document.",
        )
    }
    fn journal(&self) -> &Journal;
    fn journal_mut(&mut self) -> &mut Journal;
    fn object(&self, id: &str) -> Result<Option<Object>>;
    fn container_family(&self, _id: &str) -> Result<Vec<&Creation>> {
        fail("unsupported_host", "A component tree requires a native document.")
    }
    fn plan_relocation(
        &self,
        _path: Vec<String>,
        _ids: Vec<String>,
        _destination: Vec<String>,
        _check: impl FnMut(&Object, &Mesh) -> Result<()>,
    ) -> Result<document::Relocation> {
        fail("unsupported_host", "Moving between groups requires a native document.")
    }
    fn plan_regroup(
        &self,
        _path: Vec<String>,
        _root: Object,
        _ids: Option<Vec<String>>,
        _parts: Vec<Creation>,
        _allow_groups: bool,
        _multi_budget: Option<&std::cell::Cell<usize>>,
        _check: impl FnMut(&Object, &Mesh) -> Result<()>,
    ) -> Result<document::Regroup> {
        fail("unsupported_host", "Regrouping requires a native document.")
    }
    fn solid_plan(
        &self,
        _ids: Vec<String>,
        _op: formo_api::SolidOperation,
        _check: impl FnMut(&Object, &Mesh) -> Result<()>,
        _left: &mut usize,
    ) -> Result<document::SolidPlan> {
        fail("unsupported_host", "Solid tools require a native document.")
    }
    fn plan_removal(
        &self,
        _ids: Vec<String>,
        _groups: Option<&[String]>,
        _dimensions: Option<&dimensions::Change>,
        _check: impl FnMut(&Mesh) -> Result<()>,
    ) -> Result<document::Removal> {
        fail(
            "unsupported_host",
            "Removing placements requires a native document.",
        )
    }
    fn redo_removes(&self) -> bool {
        false
    }
    fn redo_removes_layer(&self) -> bool {
        false
    }
    // Hosts unable to inspect the next entry before replay need the grant.
    fn history_writes_resources(&self, _action: Action) -> bool {
        true
    }
    fn copy_leaf_mesh(&self, _source: &Object, _staged: Option<&Mesh>) -> Result<Option<Mesh>> {
        fail(
            "unsupported_host",
            "Copying or scaling a leaf requires a native document.",
        )
    }
    fn objects(&self, offset: usize, limit: usize) -> Result<(usize, Vec<Object>)>;
    type Group<'a>: hierarchy::Node
    where
        Self: 'a;
    fn root_group(&self, id: &str) -> Result<Self::Group<'_>>;
    fn member_child<'a>(
        &'a self,
        parent: &Self::Group<'a>,
        key: &str,
        count: usize,
    ) -> Result<Self::Group<'a>> {
        hierarchy::child(parent, key, count)
    }
    fn check_member(&self, _group: &Self::Group<'_>) -> Result<()> {
        Ok(())
    }
    fn check_member_write(&self, _group: &Self::Group<'_>) -> Result<()> {
        Ok(())
    }
    fn mesh_dependencies(
        &self,
        _group: &Self::Group<'_>,
        _keys: &mut batch::dependencies::Keys,
    ) -> Result<()> {
        Ok(())
    }
    fn member_source(&self, group: &Self::Group<'_>) -> Result<hierarchy::MemberSource>;
    fn assembly_measurement<'a>(
        &'a self,
        root: Self::Group<'a>,
        pose: hierarchy::Pose,
        depth: usize,
        budget: &std::cell::Cell<usize>,
        include: impl FnMut(&Self::Group<'a>, hierarchy::Pose) -> Result<Option<geometry::Extent>>,
    ) -> Result<Measurement>;
    /// A live host may reuse source fields during one plan, before commit.
    fn prepare_search(&mut self, _steps: &[Step]) {}
    /// Visit only metadata needed by the predicate. Resolve full records
    /// for the returned page after counting matches and testing uniqueness.
    fn scan(
        &self,
        budget: usize,
        filter: &formo_api::ObjectFilter,
        limit: usize,
        visit: impl FnMut(batch::Candidate<'_>) -> Result<()>,
    ) -> Result<usize>;
    // Native definitions have exactly one source by construction.
    fn consistent_definition(&self, _id: &str) -> Result<bool> {
        Ok(true)
    }
    fn document_data(&self, key: &str) -> Result<Option<serde_json::Value>>;
    fn document_data_count(&self) -> Result<usize>;
    fn layer(&self, name: &str) -> Result<Option<Layer>>;
    fn layer_tree(&self) -> Option<(&[formo_api::LayerFolder], &[Layer])> {
        None
    }
    fn layers(&self, offset: usize, limit: usize) -> Result<(usize, Vec<Layer>)>;
    fn material(&self, name: &str) -> Result<Option<Material>>;
    fn supports_color_edit(&self, _name: &str) -> Result<bool> {
        Ok(true)
    }
    fn materials(&self, offset: usize, limit: usize) -> Result<(usize, Vec<Material>)>;
    // Native non-components are independent by construction. The live
    // host also has assemblies, linked assets and unflagged shared meshes.
    fn can_promote(&self, _id: &str) -> Result<bool> {
        Ok(true)
    }
    fn profile(&self, id: &str, want_wire: bool) -> Result<Option<profile::Input>>;
    fn prism(&self, id: &str, shared: bool) -> Result<Option<Mesh>>;
    fn local_measurement(&self, id: &str) -> Result<geometry::Extent>;
    fn edges(&self, id: &str, offset: usize, limit: usize) -> Result<edges::Page>;
    /// Only skin queries need the live host's transient partition marks.
    fn topology(&self, id: &str, partitions: Option<&mut Vec<usize>>)
        -> Result<topology::Snapshot>;
    /// A surface query also needs the rings from which this stamp was
    /// derived. A live host can borrow both in the same authorized read.
    fn surface_topology(&self, id: &str) -> Result<topology::Snapshot> {
        self.topology(id, None)
    }
    fn inspect_skin(
        &self,
        id: &str,
        _member: Option<&Mesh>,
        remaining: &mut usize,
    ) -> Result<(String, formo_api::SkinDiagnosis)> {
        let mut partitions = Vec::new();
        let mesh = self.topology(id, Some(&mut partitions))?;
        topology::diagnose(mesh, partitions, remaining)
    }
    fn mesh_attributes(
        &self,
        id: &str,
        scope: Option<&attributes::Selection>,
    ) -> Result<formo_api::MeshAttributes>;
    fn solid_stamp(&self, _name: &str) -> Result<bool> {
        Ok(true)
    }
    fn editable_mesh(
        &self,
        id: &str,
        scope: Option<formo_api::ComponentScope>,
        staged: Option<&Mesh>,
        edit: &formo_api::TopologyEdit,
    ) -> Result<Option<Mesh>>;
    fn surface(
        &self,
        id: &str,
        orientation: geometry::Orientation,
        member: Option<&Mesh>,
    ) -> Result<Arc<analysis::Surface>>;
    /// On success the host advances generation once. On failure it must
    /// leave the model, the generation and both history stacks untouched.
    fn commit(&mut self, patch: Patch, receipt: Receipt) -> Result<Arc<Changes>>;
    /// Only native hosts create projected dimensions and bind a drawing.
    fn check_preview(&mut self, _patch: Patch) -> Result<()> {
        Ok(())
    }
    fn history(&mut self, action: Action) -> Result<(Arc<Changes>, String)>;
}

pub fn decode(bytes: &[u8]) -> Result<Request> {
    decode_message(formo_api::read_message(bytes)?)
}

/// The desktop already parsed a bounded message to route tool, observer
/// and model input. Do not encode and parse that message a second time.
pub fn decode_message(message: serde_json::Value) -> Result<Request> {
    serde_json::from_value(message).map_err(|_| {
        Failure::new(
            "invalid_request",
            "Expected a valid formo_api request with known fields and step types.",
        )
    })
}

fn execute_json(host: &mut impl Host, access: Access, bytes: &[u8], entry: EventEntry) -> Reply {
    match decode(bytes) {
        Ok(request) => execute_controlled(
            host,
            access,
            request,
            &RequestControl::default(),
            &EventSource {
                entry,
                plugin_command: None,
            },
        ),
        Err(error) => host.context().reply().failed(error),
    }
}

fn execute(host: &mut impl Host, access: Access, request: Request) -> Reply {
    execute_controlled(
        host,
        access,
        request,
        &RequestControl::default(),
        &EventSource::default(),
    )
}

fn execute_controlled(
    host: &mut impl Host,
    access: Access,
    request: Request,
    control: &RequestControl,
    source: &EventSource,
) -> Reply {
    match dispatch(
        host,
        access,
        request,
        formo_api::EventOrigin::Model,
        control,
        source,
    ) {
        Ok(reply) => reply,
        Err(error) => host.context().reply().failed(error),
    }
}

fn dispatch(
    host: &mut impl Host,
    access: Access,
    request: Request,
    origin: formo_api::EventOrigin,
    control: &RequestControl,
    source: &EventSource,
) -> Result<Reply> {
    dispatch_with(
        host,
        access,
        request,
        origin,
        control,
        source,
        GestureMode::Normal,
        |_, _, _| Ok(false),
    )
}

#[derive(Clone, Copy)]
enum ClipPlacements<'a> {
    Translate(&'a [[f64; 3]]),
    Rotate {
        axis: [f64; 3],
        pivot: [f64; 3],
        degrees: &'a [f64],
    },
}

impl ClipPlacements<'_> {
    fn len(self) -> usize {
        match self {
            Self::Translate(rows) => rows.len(),
            Self::Rotate { degrees, .. } => degrees.len(),
        }
    }
}

/// Only bound, native project insertions can introduce absent resources.
/// Shared tiles stay immutable. Ordinary copy/paste still requires a match.
struct ModelResources {
    base: String,
    layers: Vec<Layer>,
    paints: Vec<(Material, Option<Arc<textures::Tile>>)>,
}

enum GestureMode<'a> {
    Normal,
    GroupCopies,
    // Issued only after verifying an ordered, complete pick in one group.
    UniqueMembers,
    UniqueContainer,
    Redraw(&'a Changes),
    RedrawWeld(&'a Arc<Changes>),
    RedrawMotion(&'a Changes),
    RedrawDefinition {
        previous: &'a Changes,
        embedded: bool,
    },
    Regroup,
    ConfirmedRemoval(&'a [String]),
    ComponentLibrary,
    DrawingLayer(&'a str),
    ReferenceLayer(&'a str, &'a [String]),
    SplitParts,
    ConfirmedChildren(&'a [String]),
    ChildMotion(&'a [String], Option<&'a Changes>),
    ChildProperty(&'a [String], Option<&'a str>),
    Family,
    Paste {
        resources: Option<&'a ModelResources>,
        rows: &'a [Creation],
        definitions: &'a [Option<usize>],
        family: Option<usize>,
        path: &'a [String],
        placements: ClipPlacements<'a>,
    },
}

fn dispatch_with<H: Host>(
    host: &mut H,
    access: Access,
    request: Request,
    origin: formo_api::EventOrigin,
    control: &RequestControl,
    source: &EventSource,
    mode: GestureMode<'_>,
    after_gesture: impl FnOnce(&mut H, &mut Patch, &mut Vec<formo_api::Outcome>) -> Result<bool>,
) -> Result<Reply> {
    use Action::*;
    control.check()?;
    let importing_layers = request.steps.iter().any(|s| matches!(s, Step::ImportLayerTemplate { .. }));
    let project_size = request.steps.iter().any(|s| matches!(s, Step::SetProjectBrick { .. }));
    if (importing_layers || project_size)
        && (request.steps.len() != 1
            || source.entry != EventEntry::Workbench
            || source.plugin_command.is_some()
            || !matches!(mode, GestureMode::Normal)
            || !access.resources
            || request.base.is_none())
    {
        return fail("permission", if project_size {
            "Set a project brick size in one step at the project root."
        } else {
            "Import a layer template in one step at the project root."
        });
    }
    if request.steps.iter().any(|s| matches!(s, Step::SetLayerPrint { .. }))
        && (request.steps.len() != 1
            || source.entry != EventEntry::Workbench
            || source.plugin_command.is_some()
            || !access.resources
            || request.base.is_none())
    {
        return fail("permission", "Set layer printing in one step in the current workbench document.");
    }
    if request.steps.iter().any(|s| matches!(s,
        Step::PlaceReferenceImage { .. } | Step::PlaceFaceMeImage { .. } | Step::SetReferenceOpacity { .. }
        | Step::MoveReferenceImage { .. } | Step::MoveReferenceImages { .. }
        | Step::ResizeReferenceImage { .. }
        | Step::RotateReferenceImage { .. } | Step::RotateReferenceImages { .. }
        | Step::GroupReferenceImage { .. } | Step::GroupReferenceImages { .. }
        | Step::UngroupReferenceImage { .. }
        | Step::ScaleReferenceImage { .. } | Step::ScaleReferenceImages { .. } | Step::SetReferenceLock { .. }
        | Step::LockReferenceImages { .. }
        | Step::ExplodeReferenceImage { .. } | Step::RemoveReferenceImage { .. }
        | Step::ExplodeReferenceImages { .. } | Step::RemoveReferenceImages { .. }
    ))
        && (request.steps.len() != 1 || source.entry != EventEntry::Workbench
            || source.plugin_command.is_some() || !access.resources || request.base.is_none())
    {
        return fail("permission", "Edit reference images in one step in the current workbench document.");
    }
    if request.steps.iter().any(|s| matches!(s, Step::EditLayerFolder { .. }))
        && (request.steps.len() != 1
            || source.entry != EventEntry::Workbench
            || source.plugin_command.is_some()
            || !access.resources)
    {
        return fail("permission", "Edit layer folders in one workbench step.");
    }
    if matches!(
        request.steps.as_slice(),
        [Step::EditLayerFolder {
            edit: formo_api::LayerFolderEdit::CreateLayerHiddenInScenes { .. },
        }]
    ) && (request.base.is_none() || !matches!(mode, GestureMode::Normal))
    {
        return fail("permission", "Create the layer against the current saved scenes.");
    }
    let requires_write_grant = request.requires_write_grant();
    let Request {
        version,
        base,
        operation_id,
        unit,
        action,
        steps,
    } = request;
    if version != VERSION {
        return fail("version", "Use formo_api version 1.");
    }
    let write = matches!(action, Apply | Undo | Redo);
    let history = matches!(action, Undo | Redo);
    if let Some(command) = &source.plugin_command {
        if history
            || !matches!(
                source.entry,
                EventEntry::Cli | EventEntry::Mcp | EventEntry::Workbench
            )
            || !formo_api::valid_plugin_command(command)
        {
            return fail(
                "invalid_source",
                "Provide a registered native plugin command for a modeling request.",
            );
        }
    }
    let importing = matches!(mode, GestureMode::Paste { resources: Some(_), .. });
    if importing && (source.entry != EventEntry::Workbench || source.plugin_command.is_some()
        || !access.write || !steps.is_empty() || action != Apply)
    {
        return fail("permission", "Import model resources in a native workbench placement.");
    }
    // Drawing rows are staged alongside the optional geometry steps. As with
    // EditDimension and EditLeader, history must retain the resource grant.
    let drawing_layer = matches!(mode, GestureMode::DrawingLayer(_) | GestureMode::ReferenceLayer(..));
    if drawing_layer
        && (source.entry != EventEntry::Workbench || source.plugin_command.is_some()
            || action != Apply || access != Access::OWNER)
    {
        return fail("permission", "Assign drawing layers in the native workbench.");
    }
    let writes_resources =
        write && (importing || drawing_layer || steps.iter().any(Step::writes_resources));
    if !access.read
        || (requires_write_grant && !access.write)
        || (history && !access.history)
        || (!access.resources
            && (writes_resources || history && host.history_writes_resources(action)))
    {
        return fail("permission", "The host has not granted this operation.");
    }
    // A history request has no steps. Check the current redo entry as well
    // as the original command, before accepting a preview or publishing it.
    let removing_layer = steps.iter().any(|s| matches!(s, Step::RemoveLayer { .. }));
    if (removing_layer || action == Redo && host.redo_removes_layer())
        && (source.entry != EventEntry::Workbench
            || source.plugin_command.is_some()
            || !matches!(mode, GestureMode::Normal)
            || removing_layer && steps.len() != 1
            || base.is_none()
            || !access.write
            || !access.resources
            || !access.remove)
    {
        return fail("permission", "Confirm the layer and its destination in the current workbench document.");
    }
    if steps.len() != 1
        && steps.iter().any(|s| {
            matches!(
                s,
                Step::Extrude {
                    target: formo_api::Target::Member { .. },
                    ..
                }
            )
        })
    {
        return fail(
            "invalid_request",
            "Extrude a single observed member at a time.",
        );
    }
    if steps.iter().any(|s| matches!(s, Step::PlaceMember { .. })) {
        use formo_api::{Target, TopologyEdit};
        let valid = match steps.as_slice() {
            [Step::Rectangle { .. }
            | Step::Linework { .. }
            | Step::RadialProfile { .. }
            | Step::DrawCurve { .. }, Step::PlaceMember { .. }] => true,
            [Step::Get {
                target:
                    Target::Member {
                        root_id,
                        path: route,
                    },
            }, Step::DrawCurve {
                center: None,
                alias: None,
                ..
            }, Step::PlaceMember { path }] => {
                !route.is_empty()
                    && path
                        .iter()
                        .eq(std::iter::once(root_id).chain(&route[..route.len() - 1]))
            }
            [Step::Get {
                target:
                    Target::Member {
                        root_id,
                        path: route,
                    },
            }, Step::Linework {
                alias: Some(name), ..
            }, tail @ .., Step::PlaceMember { path }] => {
                !route.is_empty()
                    && path
                        .iter()
                        .eq(std::iter::once(root_id).chain(&route[..route.len() - 1]))
                    && (tail.is_empty()
                        || matches!(tail,[Step::EditTopology{
                    target:Target::Ref{alias},expected:None,scope:None,edit:TopologyEdit::ClosePath{..}
                }] if alias==name))
            }
            _ => false,
        };
        if !valid {
            return fail(
                "invalid_request",
                "Place one new profile or stroke inside an open group.",
            );
        }
    }
    let member_component = steps
        .iter()
        .any(|s| matches!(s, Step::ComponentMembers { .. }));
    let unique_member = steps
        .iter()
        .any(|s| matches!(s, Step::MakeUniqueMember { .. }));
    let mut component_from_parts = member_component
        || steps
            .iter()
            .any(|s| matches!(s, Step::ComponentElements { .. }));
    // A normal request, even one labelled Workbench, cannot batch bound
    // child steps. Only the selection-aware native gesture has this mode.
    let member_batch = matches!(mode, GestureMode::UniqueMembers);
    if member_batch
        && (action != Apply
            || steps.len() < 2
            || !steps.iter().all(|s| matches!(s, Step::MakeUniqueMember { .. })))
    {
        return fail("permission", "Select only component instances in this group.");
    }
    if (component_from_parts || unique_member)
        && ((!member_batch && steps.len() != 1)
            || source.entry != EventEntry::Workbench
            || (member_component || unique_member)
                && (!H::RIGID_PLACEMENTS
                    || !matches!(mode, GestureMode::Normal | GestureMode::UniqueMembers)
                    || base.is_none()
                    || !access.write)
            || source.plugin_command.is_some())
    {
        return fail(
            "permission",
            if unique_member {
                "Make one component instance unique inside the current group."
            } else {
                "Make one component from the current workbench selection."
            },
        );
    }
    // Detaching is only non-destructive when the exact same original
    // rows are retained in a new group in this transaction.
    use formo_api::{Target as Owner, TopologyEdit::EraseElements};
    let mut selected = std::collections::HashSet::new();
    if steps.iter().any(|s| {
        matches!(
            s,
            Step::GroupElements { .. }
                | Step::EditTopology {
                    edit: EraseElements {
                        keep_shared: true,
                        ..
                    },
                    ..
                }
        )
    }) {
        let valid = matches!(steps.as_slice(),[Step::GroupElements{selections,whole,..},tail @ ..]
        if !selections.is_empty() && selections.len()+whole.len()<=formo_api::MAX_GROUP_MEMBERS &&
            whole.iter().all(|id| selected.insert(id)) &&
            tail.len()==selections.len() && selections.iter().zip(tail).all(|(s,step)|{
                selected.insert(&s.id) && matches!(step,Step::EditTopology{
                    target:Owner::Id{id},expected:Some(h),scope:None,
                    edit:EraseElements{elements,keep_shared:true}
                } if id==&s.id && Some(h)==s.expected.as_ref() && elements==&s.elements)
            }));
        // A component must own the exact copied rows before detaching them.
        // No intervening edits, alternate aliases, or unrelated sources.
        component_from_parts = source.entry == EventEntry::Workbench
            && source.plugin_command.is_none()
            && matches!(steps.as_slice(),[
                Step::CopyElements{target:Owner::Id{id},expected:Some(h),elements,alias:Some(alias)},
                Step::Rename{target:Owner::Ref{alias:renamed},..},
                Step::MakeComponent{target:Owner::Ref{alias:promoted}},
                Step::EditTopology{target:Owner::Id{id:original},expected:Some(handle),scope:None,
                    edit:EraseElements{elements:detached,keep_shared:true}}
            ] if id==original && h==handle && elements==detached && alias==renamed && alias==promoted);
        if !valid && !component_from_parts {
            return fail(
                "invalid_request",
                "Detach only into a matching independent group or component.",
            );
        }
    }
    let samples_only = steps.iter().all(|s| {
        matches!(
            s,
            Step::EditTopology {
                edit: formo_api::TopologyEdit::PaintSample { .. },
                ..
            }
        )
    });
    for step in &steps {
        if let Step::EditTopology {
            edit:
                formo_api::TopologyEdit::PositionTexture { material, .. }
                | formo_api::TopologyEdit::PaintSample { material, .. },
            expected,
            ..
        } = step
        {
            if (steps.len() != 1 && !samples_only)
                || source.entry != EventEntry::Workbench
                || source.plugin_command.is_some()
                || expected.is_none()
                || !access.resources
                || host.textures().and_then(|t| t.get(material)).is_none()
            {
                return fail(
                    "permission",
                    "Position one observed image in the workbench.",
                );
            }
        }
    }
    if steps
        .iter()
        .any(|s| matches!(s, Step::SetMaterialTexture { .. }))
    {
        if source.entry != EventEntry::Workbench
            || source.plugin_command.is_some()
            || steps
                .iter()
                .filter(|s| matches!(s, Step::SetMaterialTexture { .. }))
                .count()
                != 1
            || !steps.iter().all(|s| {
                matches!(
                    s,
                    Step::SetMaterialTexture { .. }
                        | Step::SetMaterialColor { .. }
                        | Step::DefineMaterial { .. }
                        | Step::EditTopology {
                            edit: formo_api::TopologyEdit::SetAttributes { .. },
                            ..
                        }
                        | Step::EditObjects {
                            edit: formo_api::ObjectEdit::Paint { .. },
                            ..
                        }
                )
            })
        {
            return fail(
                "permission",
                "Use the workbench material editor to change a texture.",
            );
        }
    }
    if steps.iter().any(|s| matches!(s, Step::EditLeader { .. } | Step::EditDimension { .. }))
        && (source.entry != EventEntry::Workbench
            || source.plugin_command.is_some()
            || steps.len() > MAX_STEPS
            || !leaders::selection_batch(host, &steps))
    {
        return fail(
            "permission",
            "Edit annotations alone or with the current workbench selection.",
        );
    }
    if steps.iter().any(|s| {
        matches!(
            s,
            Step::EditSection { .. }
                | Step::EditScene { .. }
                | Step::SolidText { .. }
                | Step::Terrain { .. }
        )
    }) && (steps.len() != 1
        || source.entry != EventEntry::Workbench
        || source.plugin_command.is_some())
    {
        return fail(
            "permission",
            "Use a separate editor transaction for scenes, sections, lettering or terrain.",
        );
    }
    if steps.iter().any(|s| {
        matches!(
            s,
            Step::UnhideObjects { .. } | Step::SetMemberVisibility { .. }
        )
    }) {
        let (tail, edits) = steps.split_last().expect("visibility command");
        let allowed=match tail {
            Step::UnhideObjects{..}=>edits.iter().all(|s|matches!(s,Step::EditTopology{
                target:formo_api::Target::Id{..},scope:None,expected:Some(_),
                edit:formo_api::TopologyEdit::SetHidden{hidden:false,..}})),
            Step::SetMemberVisibility{path,ids,hidden}=>edits.iter().all(|s|matches!(s,Step::EditTopology{
                target:formo_api::Target::Member{..},scope:None, expected:Some(handle),
                edit:formo_api::TopologyEdit::SetHidden{hidden:flag,..}}
                if flag==hidden && handle.path.split_last().is_some_and(|(id,parent)| parent==path && !ids.contains(id)))),
            _=>false
        };
        if !allowed || source.entry != EventEntry::Workbench || source.plugin_command.is_some() {
            return fail(
                "permission",
                "Use the workbench visibility command in one scope.",
            );
        }
    }
    if steps.iter().any(|s| matches!(s, Step::ReparentObjects { .. }))
        && (source.entry != EventEntry::Workbench || source.plugin_command.is_some() || steps.len() != 1)
    {
        return fail("permission", "Move objects in a separate workbench transaction.");
    }
    let child_removal = matches!(mode, GestureMode::ConfirmedChildren(_));
    let removing = child_removal
        || steps.iter().any(|s| {
            matches!(
                s,
                Step::EditScene {
                    edit: formo_api::SceneEdit::Remove { .. }
                        | formo_api::SceneEdit::RemoveFolder { .. }
                        | formo_api::SceneEdit::Watermarks {
                            edit: formo_api::WatermarkEdit::Remove { .. },
                            ..
                        }
                } | Step::EditLayerFolder {
                    edit: formo_api::LayerFolderEdit::Remove { .. }
                } | Step::EditSection {
                    edit: formo_api::SectionEdit::Remove { .. }
                } | Step::EditDimension {
                    edit: formo_api::DimensionEdit::Remove { .. }
                } | Step::EditLeader {
                    edit: formo_api::LeaderEdit::Remove { .. }
                        | formo_api::LeaderEdit::RemoveMany { .. }
                } | Step::SetMaterialTexture { image: None, .. }
                    | Step::UngroupReferenceImage { .. }
                    | Step::ExplodeReferenceImage { .. } | Step::RemoveReferenceImage { .. }
                    | Step::ExplodeReferenceImages { .. } | Step::RemoveReferenceImages { .. }
                    | Step::Terrain {
                        edit: formo_api::TerrainEdit::RemoveProfile { .. }
                            | formo_api::TerrainEdit::RemovePath { .. }
                    }
                    | Step::SolidText {
                        replace: Some(_),
                        ..
                    }
                    | Step::SolidTools { .. }
                    | Step::RemoveLin { .. }
                    | Step::RemoveLayer { .. }
                    | Step::RemoveGuides { .. }
                    | Step::RemoveObjects { .. }
                    | Step::RemoveSelectedRoots { .. }
                    | Step::EditTopology {
                        edit: EraseElements {
                            keep_shared: false,
                            ..
                        },
                        ..
                    }
            )
        });
    if (removing && source.plugin_command.is_some())
        || (write && !access.remove && (removing || action == Redo && host.redo_removes()))
    {
        return fail(
            "permission",
            "Confirm this set of objects separately before removal.",
        );
    }
    if steps.len() != 1 && steps.iter().any(|s| matches!(s, Step::RenameMaterial { .. })) {
        return fail("invalid_request", "Rename one material in a standalone step.");
    }
    if steps.len() != 1 && steps.iter().any(|s| matches!(s, Step::RenameLayer { .. })) {
        return fail("invalid_request", "Rename one layer in a standalone step.");
    }
    if steps.len() != 1 && steps.iter().any(|s| matches!(s, Step::ScaleExact { .. })) {
        return fail(
            "invalid_request",
            "Set the absolute scale in a standalone step.",
        );
    }
    // Only a native gesture stages all released meshes for one joint weld.
    // Explicit batches and plugin recipes still require standalone regrouping.
    let multi_ungroup = matches!(mode, GestureMode::Regroup)
        && source.entry == EventEntry::Workbench
        && source.plugin_command.is_none()
        && action == Apply
        && operation_id.is_none()
        && base.is_some()
        && (2..=formo_api::MAX_GROUP_MEMBERS).contains(&steps.len())
        && steps.iter().all(|s| matches!(s, Step::Ungroup { .. }));
    if steps.len() != 1 && !multi_ungroup
        && steps
            .iter()
            .any(|s| matches!(s, Step::GroupObjects { .. } | Step::Ungroup { .. } | Step::GroupMembers{..} | Step::UngroupMember{..}))
    {
        return fail(
            "invalid_request",
            "Change the parent of existing objects in a standalone step.",
        );
    }
    // Only the editor can confirm a removal inside one open context.
    // Never combine root deletions, guide rows or separate definitions
    // with a nested edit. The occurrence handles are rechecked in Batch.
    let scoped_removal = removing
        && source.entry == EventEntry::Workbench
        && source.plugin_command.is_none()
        && steps.len() <= formo_api::MAX_REMOVALS
        && match steps.as_slice() {
            [] if child_removal => true,
            [Step::EditTopology {
                target: Owner::Id { id },
                scope: Some(formo_api::ComponentScope::Definition { expected }),
                expected: Some(h),
                edit: EraseElements {
                    keep_shared: false, ..
                },
            }] => *expected > 0 && h.path == std::slice::from_ref(id),
            [Step::EditTopology {
                target: Owner::Member { root_id, path },
                scope: Some(formo_api::ComponentScope::Definition { expected }),
                expected: Some(h),
                edit: EraseElements {
                    keep_shared: false, ..
                },
            }] if matches!(mode, GestureMode::Family) => {
                *expected > 0
                    && !path.is_empty()
                    && h.path.iter().eq(std::iter::once(root_id).chain(path))
            }
            [Step::EditTopology {
                target: Owner::Member { root_id, path },
                ..
            }, ..]
                if !path.is_empty() =>
            {
                let parent = &path[..path.len() - 1];
                let mut members = std::collections::HashSet::new();
                steps.iter().all(|step|matches!(step,Step::EditTopology{
                    target:Owner::Member{root_id:root,path:p},expected:Some(h),scope:None,edit:EraseElements{keep_shared:false,..}
                } if root==root_id && p.len()==parent.len()+1 && p.starts_with(parent)
                    && h.path.iter().eq(std::iter::once(root).chain(p)) && members.insert(&p[parent.len()])))
            }
            _ => false,
        };
    if removing
        && !scoped_removal
        && !matches!(
            steps.as_slice(),
            [Step::EditScene {
                edit: formo_api::SceneEdit::Remove { .. }
                    | formo_api::SceneEdit::RemoveFolder { .. }
                    | formo_api::SceneEdit::Watermarks {
                        edit: formo_api::WatermarkEdit::Remove { .. },
                        ..
                    }
            } | Step::EditLayerFolder {
                edit: formo_api::LayerFolderEdit::Remove { .. }
            } | Step::EditSection {
                edit: formo_api::SectionEdit::Remove { .. }
            } | Step::EditDimension {
                edit: formo_api::DimensionEdit::Remove { .. }
            } | Step::EditLeader {
                edit: formo_api::LeaderEdit::Remove { .. }
                    | formo_api::LeaderEdit::RemoveMany { .. }
            } | Step::SetMaterialTexture { image: None, .. }
                | Step::UngroupReferenceImage { .. }
                | Step::ExplodeReferenceImage { .. } | Step::RemoveReferenceImage { .. }
                | Step::ExplodeReferenceImages { .. } | Step::RemoveReferenceImages { .. }
                | Step::Terrain {
                    edit: formo_api::TerrainEdit::RemoveProfile { .. }
                        | formo_api::TerrainEdit::RemovePath { .. }
                }
                | Step::SolidText {
                    replace: Some(_),
                    ..
                }
                | Step::SolidTools { .. }
                | Step::RemoveObjects { .. }
                | Step::RemoveLin { .. }
                | Step::RemoveLayer { .. }
                | Step::RemoveGuides { .. }]
        )
    {
        // One confirmed editor selection can also include original guide
        // rows. No ordinary recipe, plugin, or unrelated edit may join it.
        let (selection, labels) = match steps.as_slice() {
            [selection @ .., Step::EditLeader {
                edit: formo_api::LeaderEdit::RemoveMany { indices },
            }] => (selection, indices.len()),
            _ => (steps.as_slice(), 0),
        };
        let (selection, dimensions)=match selection {
            [Step::EditDimension{edit:formo_api::DimensionEdit::Remove{indices}},rest @ ..] if !indices.is_empty()=>(rest,indices.len()),
            _=>(selection,0),
        };
        let (geometry, guides) = match selection {
            [geometry @ .., Step::RemoveGuides { indices }]
                if source.entry == EventEntry::Workbench
                    && source.plugin_command.is_none()
                    && !indices.is_empty() =>
            {
                (geometry, indices.len())
            }
            _ => (selection, 0),
        };
        let (whole, parts) = match geometry {
            [Step::RemoveSelectedRoots { ids }, rest @ ..]
                if !ids.is_empty() && !rest.is_empty() =>
            {
                (ids.as_slice(), rest)
            }
            [Step::RemoveObjects { ids }] if guides + labels + dimensions > 0 && !ids.is_empty() => {
                (ids.as_slice(), &[][..])
            }
            _ => (&[][..], geometry),
        };
        if geometry.is_empty() && [guides, labels, dimensions].into_iter().filter(|n|*n>0).count()<2
            || whole.len() + parts.len() + guides + labels + dimensions > formo_api::MAX_REMOVALS
            || !whole.iter().all(|id| selected.insert(id))
            || !parts.iter().all(|s| {
                matches!(s, Step::EditTopology {
                    target: Owner::Id { id }, expected: Some(_), scope: None,
                    edit: EraseElements { keep_shared: false, .. }
                } if selected.insert(id))
            })
        {
            return fail(
                "invalid_request",
                "Confirm a distinct set of current independent meshes.",
            );
        }
    }
    if steps.len() > MAX_STEPS {
        return fail("limit", "At most 256 steps are allowed per recipe.");
    }
    if history && !steps.is_empty() {
        return fail(
            "invalid_request",
            "Undo and redo are standalone operations.",
        );
    }
    if (steps.len() != 1 || action != Query)
        && steps.iter().any(|s| matches!(s, Step::LayerFolders))
    {
        return fail("invalid_request", "Read layer folders in a standalone query.");
    }
    if (steps.len() != 1 || write)
        && steps
            .iter()
            .any(|step| matches!(step, Step::ChangesSince { .. }))
    {
        return fail(
            "invalid_request",
            "Read model changes in a standalone query.",
        );
    }
    if action == Query && steps.iter().any(Step::writes) {
        return fail("read_only", "Query accepts read operations only.");
    }
    if steps
        .iter()
        .any(|s| matches!(s, Step::ListDimensions { .. }))
        && steps.iter().any(Step::writes)
    {
        return fail(
            "invalid_request",
            "Read committed dimensions separately from pending edits.",
        );
    }
    if action == Apply
        && !steps.iter().any(Step::writes)
        && !drawing_layer
        && !matches!(
            mode,
            GestureMode::ComponentLibrary | GestureMode::SplitParts
                | GestureMode::Paste { .. }
                | GestureMode::ConfirmedChildren(_)
                | GestureMode::ChildMotion(..)
                | GestureMode::ChildProperty(..)
        )
    {
        return fail("empty_recipe", "Apply requires at least one write.");
    }
    let ctx = host.context();
    if write && base.is_none() {
        return fail(
            "base_required",
            "Query the current revision and supply it in base.",
        );
    }
    // A response can be lost after a successful publication. Check IDs only
    // after authorization, including on host-managed extension reads. Never
    // reissue the original payload, guest output or event on a repeated ID.
    if let Some(id) = &operation_id {
        formo_api::check_operation_id(id)?;
        if !ctx.editing_group {
            if let Some(revision) = host.journal().operation_revision(id) {
                let mut reply = ctx.reply().failed(Failure::new(
                    "operation_used",
                    "This operation ID already committed. Check that revision before taking further action.",
                ));
                reply.operation_revision = Some(revision.to_owned());
                return Ok(reply);
            }
        }
    }
    if base.as_ref().is_some_and(|b| *b != ctx.revision()) {
        return fail("conflict", "Document changed. Query again before retrying.");
    }
    if write && ctx.generation == u64::MAX {
        return fail("limit", "The document revision limit was reached.");
    }
    if ctx.editing_group {
        return fail(
            "edit_context",
            "Close the current group before using the top-level model API.",
        );
    }
    let mut results = vec![];
    let mut replay_of = None;
    let changes = if history {
        control.begin_commit()?;
        let (changes, applied) = host.history(action)?;
        replay_of = Some(applied);
        Some(changes)
    } else {
        // A fully skipped import is a successful no-op. It must not clear redo
        // or publish a synthetic document revision. Other writes keep their contract.
        // Camera motion and unchanged layer assignments or folders preserve redo.
        let face_opacity_only = !steps.is_empty()
            && steps.iter().all(|s| matches!(s, Step::SetLayerFaceOpacity { .. }));
        let pens_only = !steps.is_empty()
            && steps.iter().all(|s| matches!(s, Step::SetLayerPen { .. }));
        let allow_unchanged = face_opacity_only || pens_only || matches!(
            steps.as_slice(),
            [Step::EditScene { .. }
                | Step::UnhideObjects { .. }
                | Step::EditLayerFolder { .. }
                | Step::SetLayerPrint { .. }
                | Step::ImportLayerTemplate { .. }
                | Step::SetProjectBrick { .. }
                | Step::EditSection {
                    edit: formo_api::SectionEdit::AssignLayer { .. },
                }]
        );
        let only_imports = action == Apply
            && !steps.is_empty()
            && steps.iter().all(|step| {
                !step.writes()
                    || matches!(
                        step,
                        Step::PutResources { .. } | Step::ImportResourceBundle { .. }
                    )
            });
        let erased_selection = if removing && action == Apply && source.entry == EventEntry::Workbench {
            document::ErasedSelection::capture(&steps)
        } else {
            None
        };
        host.prepare_search(&steps);
        let mut batch = batch::Batch::new(host, unit, action != Apply, control);
        batch.remember_component_parts =
            component_from_parts && action == Apply && H::RIGID_PLACEMENTS;
        if let GestureMode::Redraw(previous) = mode {
            batch.redraw_id = document::redraw::created(previous).map(|(id, _)| id.to_owned());
        }
        batch.copy_groups = matches!(mode, GestureMode::GroupCopies);
        batch.regroup_containers = matches!(mode, GestureMode::Regroup);
        batch.unique_container = matches!(mode, GestureMode::UniqueContainer);
        // All selected wrappers share one descendant traversal limit.
        batch.multi_ungroup_budget = multi_ungroup.then(|| std::cell::Cell::new(65_536));
        if let GestureMode::ConfirmedRemoval(members) = mode {
            batch.remove_groups = Some(members.to_vec());
        }
        batch.edit_family = matches!(
            mode,
            GestureMode::Family | GestureMode::RedrawDefinition { embedded: true, .. }
        );
        if let GestureMode::ConfirmedChildren(parent) | GestureMode::ChildMotion(parent, _) | GestureMode::ChildProperty(parent, _) = mode {
            batch.check_edit_parent(parent)?;
        }
        let mut record_writes = std::collections::BTreeMap::new();
        let mut topology = false;
        if let GestureMode::Paste {
            resources,
            rows,
            definitions,
            family,
            path,
            placements,
        } = mode
        {
            if let Some(additions) = resources {
                batch.model_resources(additions)?;
            }
            if let Some(count) = family {
                let ClipPlacements::Translate(deltas) = placements else {
                    return fail("scope", "Paste translated geometry in a component.");
                };
                batch.paste_family(rows, path, count, deltas)?;
            } else {
                batch.stamp_geometry(rows, definitions, path, placements)?;
            }
            topology = true;
        }
        let mut steps = steps.into_iter();
        for index in 0..steps.len() {
            control.check()?;
            let step = steps.next().expect("remaining recipe step");
            topology |= matches!(
                &step,
                Step::EditTopology { .. } | Step::Extrude { .. } | Step::FillProfile { .. }
                    | Step::ComponentMembers { .. }
                    | Step::Terrain{edit:formo_api::TerrainEdit::Grid{..}|formo_api::TerrainEdit::ImportSurvey{..}|formo_api::TerrainEdit::Points{..}|formo_api::TerrainEdit::PointsWithRim{..}|formo_api::TerrainEdit::Contours{..}|formo_api::TerrainEdit::Drape{..}|formo_api::TerrainEdit::Stamp{..}|formo_api::TerrainEdit::Deform{..}|formo_api::TerrainEdit::EdgeHeight{..}} | Step::SolidText{..} | Step::SolidTools { .. } | Step::PlaceMember{..} | Step::CopyElements{..} | Step::GroupElements{..} | Step::ComponentElements{..} | Step::GroupMembers{..} | Step::UngroupMember{..}
            );
            if let Some(owner) = step.data_owner().filter(|_| step.writes()) {
                record_writes.insert(owner.to_owned(), index);
            }
            let value = batch
                .step(step, steps.as_slice().first())
                .map_err(|mut error| {
                    error.step = Some(index);
                    error
                })?;
            if action != Validate {
                results.push(value);
            }
        }
        for (plugin, index) in record_writes {
            control.check()?;
            batch.check_record(&plugin, false).map_err(|mut error| {
                error.step = Some(index);
                error
            })?;
        }
        if let GestureMode::ChildProperty(_, Some(layer))
            | GestureMode::DrawingLayer(layer)
            | GestureMode::ReferenceLayer(layer, _) = mode
        {
            batch.writable_layer(layer)?;
        }
        if let GestureMode::ReferenceLayer(layer, names) = mode {
            batch.assign_reference_layer(names, layer)?;
        }
        let (mut patch, nested) = batch.finish();
        patch.erased_selection = erased_selection;
        if action == Apply {
            topology |= after_gesture(host, &mut patch, &mut results)?;
        }
        if !patch.member_contacts.is_empty() {
            return fail(
                "member_contact",
                "Cannot verify all neighboring members in this group.",
            );
        }
        if action == Apply {
            if only_imports && patch.plugin_data.is_empty()
                || drawing_layer && !patch.affects_drawing()
                || allow_unchanged
                    && patch.scenes.is_none()
                    && patch.layer_folders.is_none()
                    && patch.pane_style.is_none()
                    && !patch.affects_drawing()
            {
                None
            } else {
                let mut delta = patch.changes(&nested);
                delta.layer_template_changed = importing_layers;
                delta.project_brick_changed = project_size;
                delta.layer_face_opacity_changed = face_opacity_only && !delta.layers_updated.is_empty();
                delta.layer_pen_changed = pens_only && !delta.layers_updated.is_empty();
                // Derive subscription topics only once the command-specific flags are set.
                delta.topics = patch.topics(&delta, topology);
                if multi_ungroup
                    && (delta.reference_count() > formo_api::MAX_EVENT_REFERENCES
                        || delta.definitions.len() > formo_api::MAX_EVENT_DEFINITIONS)
                {
                    return fail("limit", "Explode fewer groups to keep all event references.");
                }
                let mut changes = Arc::new(delta);
                let ctx = host.context();
                let mut receipt = Receipt::new(
                    &changes,
                    ctx.revision_at(ctx.generation + 1),
                    writes_resources,
                );
                if !patch.replaced_copies.is_empty() {
                    let old = std::mem::take(&mut patch.replaced_copies);
                    receipt.array_output = Some(Arc::clone(&changes));
                    changes = Arc::new(document::array::transition(&old, &changes)?);
                    receipt.forward = Arc::clone(&changes);
                }
                // Correcting a definition or child placement must affect the
                // same occurrences and definition keys as the original stroke.
                if let GestureMode::RedrawDefinition { previous, .. }
                | GestureMode::RedrawMotion(previous)
                | GestureMode::ChildMotion(_, Some(previous)) = mode
                {
                    if changes.as_ref() != previous {
                        return fail("conflict", "Reopen the component and check its instances.");
                    }
                }
                let updated = if let GestureMode::RedrawWeld(previous) = mode {
                    Some(Arc::new(document::redraw::weld_event(&changes, previous)?))
                } else if let GestureMode::Redraw(previous) = mode {
                    Some(Arc::new(document::redraw::update_event(&changes, previous)?))
                } else {
                    None
                };
                control.begin_commit()?;
                let committed = host.commit(patch, receipt)?;
                Some(updated.unwrap_or(committed))
            }
        } else {
            if matches!(action, Validate | Preview) {
                host.check_preview(patch)?;
            }
            None
        }
    };
    control.check()?;
    let mut reply = host.context().reply();
    reply.results = results;
    if let Some(changes) = changes {
        let event = Event {
            origin,
            source: source.clone(),
            replay_of,
            action,
            revision: reply.revision.clone(),
            changes,
        };
        host.journal_mut().record(
            base.expect("checked write revision"),
            event.clone(),
            operation_id,
        );
        reply.events.push(event);
    }
    Ok(reply)
}
