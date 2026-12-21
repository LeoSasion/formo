// SPDX-License-Identifier: GPL-3.0-or-later
//! Single command path for native documents, the workbench, MCP and plugins.
//! Hosts supply the current document and one atomic history slot. No work is
//! published until the entire ordered recipe has been planned successfully.

mod analysis;
mod attributes;
mod batch;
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
pub use document::Document;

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
    forward: Arc<Changes>,
    reverse: Weak<Changes>,
}

impl Receipt {
    fn new(changes: &Arc<Changes>, applied: String) -> Self {
        Self {
            applied,
            forward: Arc::clone(changes),
            reverse: Weak::new(),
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
    #[serde(skip)]
    attribute_topics: attributes::Topics,
    #[serde(skip)]
    removal: Option<Box<document::Removal>>,
    #[serde(skip)]
    regroup: Option<Box<document::Regroup>>,
    /// Source ordinal to current ordinal per final owner, transaction-local.
    /// Independent of the bounded history persisted with an explicit graph.
    #[serde(skip)]
    vertex_maps: std::collections::BTreeMap<String, Arc<Vec<u16>>>,
    #[serde(skip)]
    transfers: Vec<dimensions::Transfer>,
    #[serde(skip)]
    motions: Vec<dimensions::Motion>,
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
    #[serde(skip)]
    member_forks: std::collections::BTreeMap<String, hierarchy::MemberFork>,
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
    pub created: Vec<Creation>,
    pub edited: Vec<Edit>,
    pub materials: Vec<Material>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    colors: std::collections::BTreeMap<String, ColorChange>,
    pub layers: Vec<Layer>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    layer_changes: std::collections::BTreeMap<String, LayerChange>,
    pub active_layer: Option<ActiveLayerChange>,
    #[serde(skip)]
    plugin_data: data::Pending,
}

impl Patch {
    /// Metadata in the plugin store has no effect on built-in drawing
    /// buffers. Include layers because revealing a subtree changes capacity.
    fn affects_drawing(&self) -> bool {
        self.removal.is_some()
            || self.regroup.is_some()
            || !self.created.is_empty()
            || !self.edited.is_empty()
            || !self.geometry.is_empty()
            || !self.definitions.is_empty()
            || !self.forks.is_empty()
            || !self.member_forks.is_empty()
            || !self.dimensions.is_empty()
            || !self.layers.is_empty()
            || !self.layer_changes.is_empty()
            || self.active_layer.is_some()
            || !self.materials.is_empty()
            || !self.colors.is_empty()
    }

    /// Appending an unrelated root or changing a label cannot displace an anchor.
    fn moves_dimensions(&self) -> bool {
        !self.dimensions.is_empty()
            || self.has_anchors
                && (self.removal.is_some()
                    || self.regroup.is_some()
                    || !self.geometry.is_empty()
                    || !self.definitions.is_empty()
                    || !self.forks.is_empty()
                    || !self.member_forks.is_empty()
                    || self.edited.iter().any(|e| {
                        let (a, b) = (&e.before, &e.after);
                        a.translation != b.translation
                            || a.frame != b.frame
                            || a.rotation_z != b.rotation_z
                            || a.mirrored != b.mirrored
                            || a.prototype_id != b.prototype_id
                    }))
    }

    pub fn changes(&self, topology: bool, nested: &std::collections::HashSet<String>) -> Changes {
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
        let mut changes = Changes {
            definitions: self.definition_changes(nested),
            created: self.created.iter().map(|c| c.object.id.clone()).collect(),
            removed: self
                .removal
                .as_ref()
                .map(|r| r.ids.clone())
                .unwrap_or_default(),
            updated,
            materials_added: self.materials.iter().map(|m| m.name.clone()).collect(),
            materials_updated: self.colors.keys().cloned().collect(),
            layers_added: self.layers.iter().map(|layer| layer.name.clone()).collect(),
            layers_updated: self
                .layer_changes
                .keys()
                .filter(|key| !self.layers.iter().any(|l| &l.name == *key))
                .cloned()
                .collect(),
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
        if let Some(plan) = &self.regroup {
            if plan.grouping {
                changes.created.push(plan.root.id.clone());
            } else {
                changes.removed.push(plan.root.id.clone());
            }
            changes.updated = plan.members.clone();
            changes.reparented = Some(plan.parent_change());
        }
        changes.topics = self.topics(&changes, topology);
        changes
    }
}

/// Fetch only the requested pages and geometry. No whole model JSON export
/// and no second document mirroring live workbench edits.
trait Host {
    /// Whether the host can preserve a full direction matrix in model files.
    const RIGID_PLACEMENTS: bool = false;
    fn context(&self) -> &Context;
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
    fn plan_regroup(
        &self,
        _root: Object,
        _ids: Option<Vec<String>>,
        _check: impl FnMut(&Object, &Mesh) -> Result<()>,
    ) -> Result<document::Regroup> {
        fail("unsupported_host", "Regrouping requires a native document.")
    }
    fn plan_removal(
        &self,
        _ids: Vec<String>,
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
    fn commit(&mut self, patch: Patch, receipt: Receipt) -> Result<()>;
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
    use Action::*;
    control.check()?;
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
    if !access.read
        || (requires_write_grant && !access.write)
        || (history && !access.history)
        || (write && !access.resources && steps.iter().any(Step::writes_resources))
    {
        return fail("permission", "The host has not granted this operation.");
    }
    let removing = steps
        .iter()
        .any(|s| matches!(s, Step::RemoveObjects { .. }));
    if (removing && source.plugin_command.is_some())
        || (write && !access.remove && (removing || action == Redo && host.redo_removes()))
    {
        return fail(
            "permission",
            "Confirm this set of objects separately before removal.",
        );
    }
    if steps.len() != 1
        && steps
            .iter()
            .any(|s| matches!(s, Step::GroupObjects { .. } | Step::Ungroup { .. }))
    {
        return fail(
            "invalid_request",
            "Change the parent of existing objects in a standalone step.",
        );
    }
    if removing && steps.len() != 1 {
        return fail(
            "invalid_request",
            "Remove explicit objects in a standalone step.",
        );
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
    if action == Apply && !steps.iter().any(Step::writes) {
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
        let only_imports = action == Apply
            && steps.iter().all(|step| {
                !step.writes()
                    || matches!(
                        step,
                        Step::PutResources { .. } | Step::ImportResourceBundle { .. }
                    )
            });
        host.prepare_search(&steps);
        let mut batch = batch::Batch::new(host, unit, action != Apply, control);
        let mut record_writes = std::collections::BTreeMap::new();
        let mut topology = false;
        let mut steps = steps.into_iter();
        for index in 0..steps.len() {
            control.check()?;
            let step = steps.next().expect("remaining recipe step");
            topology |= matches!(
                &step,
                Step::EditTopology { .. } | Step::Extrude { .. } | Step::FillProfile { .. }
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
        let (patch, nested) = batch.finish();
        if action == Apply {
            if only_imports && patch.plugin_data.is_empty() {
                None
            } else {
                let changes = Arc::new(patch.changes(topology, &nested));
                let ctx = host.context();
                let receipt = Receipt::new(&changes, ctx.revision_at(ctx.generation + 1));
                control.begin_commit()?;
                host.commit(patch, receipt)?;
                Some(changes)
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
