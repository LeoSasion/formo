// SPDX-License-Identifier: GPL-3.0-or-later
//! Versioned data contract. Keep host permissions, Qt/Python and engine internals
//! out of this crate. All lengths in replies are in metres.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

mod attributes;
pub mod discovery;
pub use attributes::*;
mod events;
pub mod viewport;
pub use events::*;
mod intersections;
mod resources;
pub use intersections::*;
mod sections;
pub use sections::*;
mod spatial;
pub use spatial::*;
mod topology;
pub use resources::*;
pub use topology::*;

pub const VERSION: u32 = 1;
pub const MAX_STEPS: usize = 256;
/// New groups across all steps of one transaction, including compact placements.
pub const MAX_CREATED: usize = 8192;
/// Total targets across compact edit_objects steps within a single request.
pub const MAX_OBJECT_EDITS: usize = 8192;
/// Repeated surface inspections count towards the same per-batch limit.
pub const MAX_ANALYSES: usize = 64;
pub const MAX_RAYS: usize = 256;
pub const MAX_SNAP_POINTS: usize = 256;
pub const MAX_SNAP_EDGES: usize = 32_768;
pub const MAX_REQUEST_BYTES: usize = 1_048_576;
pub const MAX_PAGE: usize = 100;
/// The same identity is used in plugin manifests and document storage.
pub fn valid_plugin_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 48
        && name.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
}

pub const MAX_DOCUMENT_DATA_BYTES: usize = 65_536;
pub const MAX_DOCUMENT_DATA_PLUGINS: usize = 32;
/// Public name of the implicit default. A placement stores this as no label.
pub const DEFAULT_LAYER: &str = "Layer 0";

#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Query,
    Validate,
    Preview,
    Apply,
    Undo,
    Redo,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Unit {
    #[default]
    M,
    Mm,
    Cm,
    In,
    Ft,
}

impl Unit {
    /// Exact definition for predicates mixing guide coordinates with stored metres.
    pub const fn metres_ratio(self) -> (u32, u32) {
        match self {
            Self::M => (1, 1),
            Self::Mm => (1, 1000),
            Self::Cm => (1, 100),
            Self::In => (127, 5000),
            Self::Ft => (381, 1250),
        }
    }

    pub fn metres(self) -> f64 {
        let (n, d) = self.metres_ratio();
        f64::from(n) / f64::from(d)
    }
}

/// Query with empty steps to obtain the current revision. For every write,
/// copy that revision into base. A recipe can never grant itself access.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Request {
    #[schemars(range(min = 1, max = 1))]
    pub version: u32,
    pub action: Action,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(default)]
    pub unit: Unit,
    #[serde(default)]
    #[schemars(length(max = 256))]
    pub steps: Vec<Step>,
}

impl Request {
    pub fn new(action: Action) -> Self {
        Self {
            version: VERSION,
            action,
            base: None,
            unit: Unit::M,
            steps: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema, PartialEq, Eq)]
#[serde(untagged, deny_unknown_fields)]
pub enum Target {
    /// Stable, document-local group identifier.
    Id { id: String },
    /// An earlier creation or unique lookup in this recipe, named with "as".
    Ref {
        #[serde(rename = "ref")]
        alias: String,
    },
    /// Read-only address relative to an existing top-level group. Each ID
    /// must identify one direct child of the preceding placement.
    Member {
        root_id: String,
        #[schemars(length(min = 1, max = 32))]
        path: Vec<String>,
    },
}

pub fn render_size() -> usize {
    256
}

/// Neutral CPU geometry views shared by native, desktop and plugin hosts.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PreviewView {
    #[default]
    Quad,
    Front,
    Back,
    Right,
    Left,
    Top,
    Iso,
}

impl PreviewView {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Quad => "quad",
            Self::Front => "front",
            Self::Back => "back",
            Self::Right => "right",
            Self::Left => "left",
            Self::Top => "top",
            Self::Iso => "iso",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FaceFilter {
    Top,
    Bottom,
    Front,
    Back,
    Left,
    Right,
    Sides,
    MaxX,
    MinX,
    MaxY,
    MinY,
    MaxZ,
    MinZ,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Contact {
    Separated,
    ContactOrThinOverlap,
    LikelyOverlap,
}

/// Export only verified face geometry. No automatic promotion to a curved surface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StepRepresentation {
    #[default]
    Planar,
    AnalyticCylinder,
}

/// Grid in the requested parent frame (world axes at the top level). X varies fastest, followed by Y, then Z.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlacementGrid {
    #[serde(default)]
    pub origin: [f64; 3],
    pub spacing: [f64; 3],
    pub counts: [u32; 3],
}

/// Explicit targets are processed in input order. A filter selects all
/// matches in document order and must match the exact count before use.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum SelectionTargets<const MAX: usize, const MIN: usize = 1> {
    Items(#[schemars(length(min = MIN, max = MAX))] Vec<Target>),
    Matching {
        filter: ObjectFilter,
        #[schemars(range(min = MIN, max = MAX))]
        expected: usize,
    },
}

pub type EditTargets = SelectionTargets<MAX_OBJECT_EDITS>;
pub type PreviewTargets = SelectionTargets<MAX_ANALYSES>;
pub type ClearanceTargets = SelectionTargets<MAX_ANALYSES, 2>;

impl<const MAX: usize, const MIN: usize> SelectionTargets<MAX, MIN> {
    pub fn requested_count(&self) -> usize {
        match self {
            Self::Items(items) => items.len(),
            Self::Matching { expected, .. } => *expected,
        }
    }
}

/// World axis used by quarter turns and coordinate-plane reflections.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    X,
    Y,
    Z,
}
impl Axis {
    pub fn index(self) -> usize {
        match self {
            Self::X => 0,
            Self::Y => 1,
            Self::Z => 2,
        }
    }
}

/// Existing SDK name for reflection commands.
pub type MirrorAxis = Axis;
/// Signed permutation matrix in row order. Maps local to world directions.
pub type Frame = [[i8; 3]; 3];

/// Per-placement edits. These never modify a prototype's local geometry.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum ObjectEdit {
    Translate {
        delta: [f64; 3],
    },
    Rotate {
        axis: Axis,
        degrees: i32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pivot: Option<[f64; 3]>,
    },
    RotateZ {
        degrees: i32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pivot: Option<[f64; 2]>,
    },
    Mirror {
        axis: MirrorAxis,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<f64>,
    },
    AssignLayer {
        layer: String,
    },
    Paint {
        material: String,
    },
    /// Toggle the placement's own visibility flag. The layer is unchanged.
    SetHidden {
        hidden: bool,
    },
    /// Toggle the placement's own lock. The layer is unchanged.
    SetLocked {
        locked: bool,
    },
    /// One value per target, in target order.
    Rename {
        #[schemars(length(min = 1, max = 8192))]
        names: Vec<String>,
    },
}

pub const fn event_page_size() -> usize {
    16
}

pub const fn page_size() -> usize {
    50
}

/// A child specification has local coordinates and only adds placements.
/// Top-level source IDs and recipe references must resolve to leaf components.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum AssemblyPart {
    Group {
        name: String,
        #[serde(default)]
        origin: [f64; 3],
        #[schemars(length(min = 1, max = 8191))]
        children: Vec<AssemblyPart>,
    },
    Instance {
        target: Target,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        origin: [f64; 3],
    },
    PlaceInstances {
        target: Target,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(length(min = 1, max = 8191))]
        origins: Option<Vec<[f64; 3]>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        grid: Option<PlacementGrid>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        names: Option<Vec<String>>,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    /// An isolated XY face. Origin is the lower left corner.
    Rectangle {
        #[serde(rename = "as", default)]
        alias: Option<String>,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        origin: [f64; 3],
        size: [f64; 2],
    },
    /// An isolated, outward-facing solid. Origin is the minimum XYZ corner.
    Box {
        #[serde(rename = "as", default)]
        alias: Option<String>,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        origin: [f64; 3],
        size: [f64; 3],
    },
    /// Loose edges in an isolated group. Supply local XYZ points in request
    /// units. Without edges the path follows point order and may repeat the
    /// start once to close. With edges use zero-based pairs for each segment.
    /// Only shared endpoint indices connect edges. Never creates a face.
    Linework {
        #[serde(rename = "as", default)]
        alias: Option<String>,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        origin: [f64; 3],
        #[schemars(length(min = 2, max = 8192))]
        points: Vec<[f64; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(length(min = 1, max = 8192))]
        edges: Option<Vec<[usize; 2]>>,
    },
    /// Explicit local geometry in request units. Retain ordered edges, add
    /// missing loop edges in first-use order, never infer faces or intersections.
    /// Holes must wind opposite the outer ring. Use read_meshes to recover the
    /// first-edge-use point indices before addressing individual corners.
    BuildMesh {
        #[serde(rename = "as", default)]
        alias: Option<String>,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        origin: [f64; 3],
        mesh: MeshTopology,
        /// Indexed against the completed edge list and the original face order.
        #[serde(default, skip_serializing_if = "MeshAttributes::is_empty")]
        attributes: MeshAttributes,
    },
    /// A simple XY outline with optional disjoint holes. Each ring is
    /// implicitly closed. Coordinates are relative to the group's origin.
    Polygon {
        #[serde(rename = "as", default)]
        alias: Option<String>,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        origin: [f64; 3],
        #[schemars(length(min = 3, max = 512))]
        vertices: Vec<[f64; 2]>,
        #[serde(default)]
        #[schemars(length(max = 32))]
        holes: Vec<Vec<[f64; 2]>>,
    },
    /// A segmented +Z cylinder. Origin is the centre of its bottom circle.
    Cylinder {
        #[serde(rename = "as", default)]
        alias: Option<String>,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        origin: [f64; 3],
        radius: f64,
        height: f64,
        #[schemars(range(min = 3, max = 2048))]
        segments: u32,
    },
    /// Make one horizontal face from the complete cycles of an independent
    /// plain wire group. Interior loops become holes. Preserve directed edges.
    FillProfile {
        target: Target,
    },
    /// Extrude an independent horizontal profile along +Z without changing its ID.
    /// Existing groups must contain a single plain face with no managed metadata.
    Extrude {
        target: Target,
        height: f64,
    },
    /// Set an independent prism's absolute local +Z height, keeping its base,
    /// placement, topology and object ID. Use the request's length unit.
    SetHeight {
        target: Target,
        height: f64,
    },
    /// Set the local +Z height of every placement of this component.
    /// The expected number of placements includes the original.
    SetComponentHeight {
        target: Target,
        #[schemars(range(min = 1, max = MAX_OBJECT_EDITS))]
        expected: usize,
        height: f64,
    },
    /// Promote an independent leaf group to a reusable definition.
    /// The placement keeps its ID. Further edits require component scope.
    MakeComponent {
        target: Target,
    },
    /// Give a placement its own definition without changing its ID, name,
    /// appearance or pose. Existing siblings retain their shared geometry.
    MakeUnique {
        target: Target,
    },
    /// Place a component at an absolute origin, inheriting the source heading.
    /// Each placement has its own name, active layer and optional paint.
    Instance {
        target: Target,
        #[serde(rename = "as", default)]
        alias: Option<String>,
        #[serde(default)]
        name: Option<String>,
        origin: [f64; 3],
    },
    /// Place one component at a series of absolute origins, in input order.
    /// Bind the endpoints for later steps without returning a full object per row.
    PlaceInstances {
        target: Target,
        /// Explicit origins and a regular grid are mutually exclusive.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(length(min = 1, max = 8192))]
        origins: Option<Vec<[f64; 3]>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        grid: Option<PlacementGrid>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        names: Option<Vec<String>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        first_as: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        last_as: Option<String>,
    },
    /// Add one editable root with ordered groups and shared component
    /// placements. All child origins are local to the immediate parent.
    PlaceAssembly {
        #[serde(rename = "as", default)]
        alias: Option<String>,
        name: String,
        #[serde(default)]
        origin: [f64; 3],
        #[schemars(length(min = 1, max = 8191))]
        children: Vec<AssemblyPart>,
    },
    /// Edit one or more distinct placements as one ordered step. A single
    /// failure discards all edits and resources planned by this recipe.
    EditObjects {
        targets: EditTargets,
        edit: ObjectEdit,
    },
    /// Update the placement origin without editing the shared prototype.
    Translate {
        target: Target,
        delta: [f64; 3],
    },
    /// Rotate about a world axis through a pivot in request units.
    /// Use multiples of 90 degrees. The default pivot is the placement origin.
    Rotate {
        target: Target,
        axis: Axis,
        degrees: i32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pivot: Option<[f64; 3]>,
    },
    /// Reflect this placement about x=at, y=at or z=at in request units.
    /// If omitted, the plane passes through the placement origin.
    Mirror {
        target: Target,
        axis: MirrorAxis,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<f64>,
    },
    /// Rotate this placement about a vertical world line by a multiple of 90°.
    /// With no pivot the placement keeps its own origin.
    RotateZ {
        target: Target,
        degrees: i32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pivot: Option<[f64; 2]>,
    },
    Rename {
        target: Target,
        name: String,
    },
    /// Create a new named RGB paint. Existing resources are never overwritten.
    DefineMaterial {
        name: String,
        rgb: [u8; 3],
    },
    /// Update one existing solid RGB paint throughout the document.
    /// Textured materials need their dedicated host editor.
    SetMaterialColor {
        name: String,
        rgb: [u8; 3],
    },
    /// Add a visible, unlocked layer without changing the active layer.
    DefineLayer {
        name: String,
    },
    /// Set at least one control explicitly. A hidden or locked active layer
    /// yields to Layer 0. Showing or unlocking never activates a layer.
    SetLayerState {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        visible: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        locked: Option<bool>,
    },
    /// Change the destination of subsequent creations. Never unlock a layer.
    ActivateLayer {
        name: String,
    },
    /// Change one placement's label without editing its shared mesh.
    AssignLayer {
        target: Target,
        layer: String,
    },
    /// Apply an existing document material to the group, preserving face paint.
    Paint {
        target: Target,
        material: String,
    },
    Get {
        target: Target,
    },
    Measure {
        target: Target,
    },
    /// Read direct children in saved order. Each path segment names a
    /// direct child of the preceding node, starting at the top-level target.
    ListChildren {
        target: Target,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[schemars(length(max = 32))]
        path: Vec<String>,
        #[serde(default)]
        offset: usize,
        #[serde(default = "page_size")]
        #[schemars(range(min = 1, max = 100))]
        limit: usize,
    },
    /// Read an ordered page of original edges, including loose,
    /// hidden and non-manifold edges. Use a common base across pages.
    ListEdges {
        target: Target,
        #[serde(default)]
        offset: usize,
        #[serde(default = "page_size")]
        #[schemars(range(min = 1, max = 100))]
        limit: usize,
    },
    /// Read original local vertices, edges and face loops. Return shared
    /// definitions once, with a world transform for each placement.
    ReadMeshes {
        targets: PreviewTargets,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        with_attributes: bool,
    },
    /// Read a bounded neighborhood of original elements on one leaf.
    /// Supply the previous handle when using saved element indices.
    Adjacency {
        target: Target,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected: Option<MeshHandle>,
        #[schemars(length(min = 1, max = 256))]
        elements: Vec<Element>,
    },
    /// Edit a leaf. Components require an explicit scope. Existing groups
    /// require the observed handle and base. A new group may use its alias.
    EditTopology {
        target: Target,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scope: Option<ComponentScope>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected: Option<MeshHandle>,
        edit: TopologyEdit,
    },
    /// Follow vertex, edge or face provenance on this exact occurrence.
    ResolveElements {
        target: Target,
        from: MeshHandle,
        #[schemars(length(min = 1, max = 256))]
        elements: Vec<Element>,
    },
    /// Read the boundary topology. Open geometry is legal.
    Inspect {
        target: Target,
    },
    /// Estimate planar and cylindrical regions and sampled wall thickness.
    Features {
        target: Target,
    },
    /// Read fitted regions in world metres, one report per selected leaf.
    FeatureReports {
        targets: PreviewTargets,
        #[serde(default)]
        with_handles: bool,
    },
    /// Measure a horizontal section through a closed shell at a world Z.
    Section {
        target: Target,
        z: f64,
    },
    /// Minimum surface gap and approximate contact classification.
    Clearance {
        a: Target,
        b: Target,
    },
    /// Sum per-placement measures without welding or performing a union.
    /// Up to 8192 placements per recipe. Each distinct definition and
    /// orientation in a step uses one of the recipe's 64 analyses.
    SummarizeObjects {
        targets: EditTargets,
    },
    /// Include every nonempty local mesh in depth-first order, even on
    /// containers. Shares the placement and analysis budgets of summaries.
    SummarizeAssembly {
        target: Target,
    },
    /// All unordered pairs within an inclusive gap, in selection order.
    /// Supply the nonnegative threshold in request units. All objects must be solids.
    CheckClearances {
        targets: ClearanceTargets,
        #[schemars(range(min = 0))]
        max_gap: f64,
        #[serde(default)]
        offset: usize,
        #[serde(default = "page_size")]
        #[schemars(range(min = 1, max = 100))]
        limit: usize,
    },
    /// Intersect explicit pairs of original edges, planar faces and guides.
    /// Omit targets for guides only. Echo handles to reject stale indices.
    IntersectElements {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        targets: Option<PreviewTargets>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(length(max = 64))]
        expected: Option<Vec<MeshHandle>>,
        #[schemars(length(min = 1, max = 256))]
        pairs: Vec<[IntersectionOperand; 2]>,
    },
    /// Cut the original graph by world planes. Default tolerance is 1e-9 m.
    IntersectPlanes {
        targets: PreviewTargets,
        #[schemars(length(min = 1, max = 16))]
        planes: Vec<CutPlane>,
        #[serde(default)]
        output: PlaneOutput,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(range(min = 0))]
        tolerance: Option<f64>,
    },
    /// All intersected original faces, front to back. Return the first
    /// limit per ray and an untruncated count. Request handles for editing.
    TraceRays {
        targets: PreviewTargets,
        #[schemars(length(min = 1, max = 256))]
        rays: Vec<ModelRay>,
        #[serde(default = "hits_per_ray")]
        #[schemars(range(min = 1, max = 64))]
        limit: usize,
        #[serde(default)]
        with_handles: bool,
    },
    /// One solid relation per (point, occurrence). Tolerance in request units,
    /// defaults to 1e-9 metres. Only boundary relations include a nearest hit.
    ClassifyPoints {
        targets: PreviewTargets,
        #[schemars(length(min = 1, max = 256))]
        points: Vec<[f64; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(range(min = 0))]
        tolerance: Option<f64>,
        #[serde(default)]
        with_handles: bool,
    },
    /// Nearest point on an original face (including its boundary). Excludes
    /// isolated edges. Maximum distance is inclusive and in request units.
    NearestSurfaces {
        targets: PreviewTargets,
        #[schemars(length(min = 1, max = 256))]
        points: Vec<[f64; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(range(min = 0))]
        max_distance: Option<f64>,
        #[serde(default)]
        with_handles: bool,
    },
    /// First geometric face intersection of each ray. Equal distances
    /// prefer the earlier target, then its first matching face.
    CastRays {
        targets: PreviewTargets,
        #[schemars(length(min = 1, max = 256))]
        rays: Vec<ModelRay>,
    },
    /// Closest feature on the original edges, in world space. Without a
    /// feature restriction equal distances prefer vertices, then midpoints.
    SnapPoints {
        targets: PreviewTargets,
        #[schemars(length(min = 1, max = 256))]
        points: Vec<[f64; 3]>,
        #[schemars(range(min = 0))]
        tolerance: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        feature: Option<SnapFeature>,
        #[serde(default)]
        include_hidden: bool,
    },
    /// Find oriented or extreme faces without persisting face ordinals.
    SelectFaces {
        target: Target,
        by: FaceFilter,
        #[serde(default)]
        offset: usize,
        #[serde(default = "page_size")]
        #[schemars(range(min = 1, max = 100))]
        limit: usize,
    },
    /// One STEP AP214 solid in millimetres. Returns text, never a server-side file.
    ExportStep {
        target: Target,
        #[serde(default)]
        representation: StepRepresentation,
    },
    /// Four neutral geometry views on a single CPU-rendered PNG.
    Render {
        target: Target,
        #[serde(default = "render_size")]
        #[schemars(range(min = 128, max = 512))]
        size: usize,
    },
    /// A single scene image of 1 to 64 explicit placements or an exact
    /// counted selection. The per-batch geometry and image limits still apply.
    RenderSelection {
        targets: PreviewTargets,
        #[serde(default)]
        view: PreviewView,
        #[serde(default = "render_size")]
        #[schemars(range(min = 128, max = 512))]
        size: usize,
    },
    /// One assembly or floor, including hidden descendants. The result is
    /// a render_selection with the ID of the requested placement.
    RenderAssembly {
        target: Target,
        #[serde(default)]
        view: PreviewView,
        #[serde(default = "render_size")]
        #[schemars(range(min = 128, max = 512))]
        size: usize,
    },
    /// Collect event keys for explicitly selected placements and their subtrees.
    ReadDependencies {
        #[schemars(length(min = 1, max = 64))]
        targets: Vec<Target>,
    },
    /// Read a continuous page of committed events after an opaque revision.
    /// Use this step alone. Resume with the returned next revision.
    ChangesSince {
        since: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        filter: Option<Box<EventFilter>>,
        #[serde(default = "event_page_size")]
        #[schemars(range(min = 1, max = 64))]
        limit: usize,
    },
    /// Return matches in document order. With "as", require exactly one
    /// match across all pages and bind its stable ID for subsequent steps.
    FindObjects {
        filter: ObjectFilter,
        #[serde(rename = "as", default)]
        alias: Option<String>,
        #[serde(default)]
        offset: usize,
        #[serde(default = "page_size")]
        #[schemars(range(min = 1, max = 100))]
        limit: usize,
    },
    List {
        #[serde(default)]
        offset: usize,
        #[serde(default = "page_size")]
        #[schemars(range(min = 1, max = 100))]
        limit: usize,
    },
    /// Inspect a portable version 1 .iglib supplied as bytes, without installation.
    InspectResourceBundle {
        data_base64: String,
    },
    /// Install opaque resources into one plugin library in the model transaction.
    PutResources {
        plugin: String,
        #[schemars(length(min = 1, max = 128))]
        items: Vec<Resource>,
        #[serde(default)]
        conflict: ResourceConflict,
    },
    /// Import an .iglib whose entries belong to this plugin.
    ImportResourceBundle {
        plugin: String,
        data_base64: String,
        #[serde(default)]
        conflict: ResourceConflict,
    },
    /// Select a page of metadata in insertion order. Omit the local type filter for all.
    ListResources {
        plugin: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        type_key: Option<String>,
        #[serde(default)]
        offset: usize,
        #[serde(default = "page_size")]
        #[schemars(range(min = 1, max = 100))]
        limit: usize,
    },
    /// Read one payload by key and optional exact version.
    GetResource {
        plugin: String,
        #[serde(rename = "ref")]
        reference: ResourceRef,
    },
    /// Export a root and its dependency closure, without writing to the filesystem.
    ExportResourceBundle {
        plugin: String,
        root: ResourceRef,
    },
    /// Read the named public plugin record. A missing record returns null.
    GetDocumentData {
        plugin: String,
    },
    /// Write one bounded JSON value, as part of this same model transaction.
    SetDocumentData {
        plugin: String,
        value: serde_json::Value,
        /// Required for updates to versioned records. Never inferred from the payload.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        schema: Option<RecordUpdate>,
    },
    /// Page through the document's layers, including the implicit default.
    Layers {
        #[serde(default)]
        offset: usize,
        #[serde(default = "page_size")]
        #[schemars(range(min = 1, max = 100))]
        limit: usize,
    },
    Materials {
        #[serde(default)]
        offset: usize,
        #[serde(default = "page_size")]
        #[schemars(range(min = 1, max = 100))]
        limit: usize,
    },
}

impl Step {
    /// Plugins can name only their own document record.
    pub fn data_owner(&self) -> Option<&str> {
        match self {
            Self::GetDocumentData { plugin }
            | Self::SetDocumentData { plugin, .. }
            | Self::PutResources { plugin, .. }
            | Self::ImportResourceBundle { plugin, .. }
            | Self::ListResources { plugin, .. }
            | Self::GetResource { plugin, .. }
            | Self::ExportResourceBundle { plugin, .. } => Some(plugin),
            _ => None,
        }
    }

    /// A shared capability check for the core, guest manifest and host.
    pub fn writes_resources(&self) -> bool {
        matches!(
            self,
            Self::DefineMaterial { .. }
                | Self::SetMaterialColor { .. }
                | Self::DefineLayer { .. }
                | Self::SetLayerState { .. }
                | Self::ActivateLayer { .. }
                | Self::SetDocumentData { .. }
                | Self::PutResources { .. }
                | Self::ImportResourceBundle { .. }
        )
    }

    pub fn writes(&self) -> bool {
        !matches!(
            self,
            Self::Get { .. }
                | Self::GetDocumentData { .. }
                | Self::InspectResourceBundle { .. }
                | Self::GetResource { .. }
                | Self::ListResources { .. }
                | Self::ExportResourceBundle { .. }
                | Self::List { .. }
                | Self::FindObjects { .. }
                | Self::ChangesSince { .. }
                | Self::ReadDependencies { .. }
                | Self::Measure { .. }
                | Self::SummarizeObjects { .. }
                | Self::SummarizeAssembly { .. }
                | Self::ListEdges { .. }
                | Self::ReadMeshes { .. }
                | Self::Adjacency { .. }
                | Self::IntersectElements { .. }
                | Self::IntersectPlanes { .. }
                | Self::ResolveElements { .. }
                | Self::ListChildren { .. }
                | Self::Materials { .. }
                | Self::Layers { .. }
                | Self::Inspect { .. }
                | Self::Features { .. }
                | Self::FeatureReports { .. }
                | Self::Section { .. }
                | Self::Clearance { .. }
                | Self::CheckClearances { .. }
                | Self::CastRays { .. }
                | Self::TraceRays { .. }
                | Self::NearestSurfaces { .. }
                | Self::ClassifyPoints { .. }
                | Self::SnapPoints { .. }
                | Self::SelectFaces { .. }
                | Self::Render { .. }
                | Self::RenderSelection { .. }
                | Self::RenderAssembly { .. }
                | Self::ExportStep { .. }
        )
    }
}

/// A world-space placement point or an inclusive box in the request unit.
/// A zero span can select a single level. This never tests mesh bounds.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum OriginFilter {
    At([f64; 3]),
    Within { min: [f64; 3], max: [f64; 3] },
}

/// Test closed world-space boxes at model precision. This is a broad-phase
/// selection of extents, not a solid intersection or contact calculation.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BoundsRelation {
    /// Object and query bounds share at least one point.
    Intersects,
    /// The complete object bounds lie inside the query box.
    Inside,
    /// The object bounds contain the entire query box.
    Contains,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoundsFilter {
    pub min: [f64; 3],
    pub max: [f64; 3],
    pub relation: BoundsRelation,
}

/// Exact conditions on top-level groups. All supplied predicates must match.
/// No substring, case folding, or implied selection of a similarly named item.
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ObjectFilter {
    /// Match the definition of this component, including its first placement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instances_of: Option<Target>,
    /// Only leaf groups with a supported world placement participate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<OriginFilter>,
    /// Use measured world bounds of the mesh or entire assembly in the request unit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds: Option<Box<BoundsFilter>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editable: Option<bool>,
    /// Exact per-object flag, independent of layer visibility.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
    /// Exact per-object flag, independent of layer locks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locked: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct Object {
    pub id: String,
    /// ID of the first supported top-level placement sharing this definition.
    /// Omitted for independent groups. Address an individual placement by id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prototype_id: Option<String>,
    pub name: String,
    pub layer: Option<String>,
    pub material: Option<String>,
    /// Number of directly owned placements. Omitted on a leaf.
    #[serde(default, skip_serializing_if = "no_children")]
    pub child_count: usize,
    /// Metres, present on supported placements.
    pub translation: Option<[f64; 3]>,
    /// Complete local-to-world direction transform for non-upright placements.
    /// When present this includes the reflection and supersedes rotation_z.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<Frame>,
    /// Upright counterclockwise degrees about +Z. Zero is omitted.
    #[serde(default, skip_serializing_if = "unrotated")]
    pub rotation_z: u16,
    /// Negative determinant. In the upright encoding negate Y before rotation_z.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mirrored: bool,
    /// Per-placement flags. Omitted values are false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    /// Includes layer, placement and ownership restrictions in query replies.
    pub editable: bool,
}

fn no_children(count: &usize) -> bool {
    *count == 0
}

fn unrotated(degrees: &u16) -> bool {
    *degrees == 0
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct Layer {
    pub name: String,
    pub visible: bool,
    pub locked: bool,
}

impl Layer {
    pub fn writable(&self) -> bool {
        self.visible && !self.locked
    }

    pub fn new(name: String) -> Self {
        Self {
            name,
            visible: true,
            locked: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct Material {
    pub name: String,
    pub rgb: Option<[u8; 3]>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct Placement {
    /// Translation in metres. Frame rows map column vectors to the parent or world axes.
    pub origin: [f64; 3],
    pub frame: Frame,
}

/// One direct child. Flags, material and layer describe the child itself.
/// A child ID identifies a path segment, not a writable top-level target.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct Child {
    pub id: String,
    pub name: String,
    pub component: bool,
    pub child_count: usize,
    pub layer: Option<String>,
    pub material: Option<String>,
    pub hidden: bool,
    pub locked: bool,
    pub local: Placement,
    pub world: Placement,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct Measurement {
    pub vertices: usize,
    pub edges: usize,
    pub faces: usize,
    /// Axis-aligned world-space minimum and maximum in metres.
    pub bounds: [[f64; 3]; 2],
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct EdgeInfo {
    /// Zero-based edge and endpoint ordinals in this shape at this revision.
    pub index: usize,
    pub vertices: [usize; 2],
    /// Directed world-space endpoints in metres.
    pub start: [f64; 3],
    pub end: [f64; 3],
    /// Straight chord in stored local geometry, including on a curve.
    pub length_m: f64,
    pub faces: usize,
    pub soft: bool,
    pub hidden: bool,
    /// Membership in a curve group, not an analytic curve assertion.
    pub curved: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct Topology {
    pub boundary_edges: usize,
    pub loose_edges: usize,
    pub non_manifold_edges: usize,
    pub non_manifold_vertices: usize,
    pub degenerate_faces: usize,
    pub shells: usize,
    pub watertight: bool,
    pub consistent_winding: bool,
    pub area_m2: f64,
    /// Only for a single closed, outward, consistently wound surface.
    /// This diagnostic does not certify absence of self-intersections.
    pub volume_m3: Option<f64>,
}

/// Declaration order is the tie break before target and edge order.
#[derive(
    Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Deserialize, Serialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SnapFeature {
    Vertex,
    Midpoint,
    Edge,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct SnapHit {
    /// Stable placement. Edge and optional vertex ordinals refer to list_edges
    /// at the same revision and at the same position within a recipe.
    pub id: String,
    pub edge: usize,
    pub vertex: Option<usize>,
    pub feature: SnapFeature,
    /// Fraction from the edge's directed start to end, in [0, 1].
    pub parameter: f64,
    pub point: [f64; 3],
    pub distance_m: f64,
    pub soft: bool,
    pub hidden: bool,
    pub curved: bool,
}

/// World origin and optional maximum distance are in request units. Supply
/// any finite nonzero direction. The engine normalizes it before testing faces.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ModelRay {
    pub origin: [f64; 3],
    pub direction: [f64; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_distance: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct RayHit {
    /// Stable placement ID. The face index is local to its current geometry.
    pub id: String,
    pub face: usize,
    pub point: [f64; 3],
    pub normal: [f64; 3],
    pub distance_m: f64,
    pub front: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct FaceHit {
    pub holes: usize,
    /// Mean of the outer ring vertices in world coordinates.
    pub center: [f64; 3],
    pub normal: [f64; 3],
    pub area_m2: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct PlaneEstimate {
    /// Fitted direction in world coordinates. This is not a face handle.
    pub normal: [f64; 3],
    pub centroid: [f64; 3],
    pub area_m2: f64,
    /// Contributing projection faces, including triangles used for holes.
    pub faces: usize,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct FeatureReport {
    #[schemars(length(max = 16))]
    pub planes: Vec<PlaneEstimate>,
    #[schemars(length(max = 32))]
    pub cylinders: Vec<CylinderEstimate>,
    pub sampled_thickness: Option<ThicknessEstimate>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct CylinderEstimate {
    pub kind: String,
    pub axis: [f64; 3],
    pub center: [f64; 3],
    pub radius_m: f64,
    pub height_m: f64,
    pub arc_degrees: f64,
    pub faces: usize,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct ThicknessEstimate {
    pub min_m: f64,
    pub samples: usize,
}

/// Stable placement identities, in the same order as the two-input query.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct ClearanceHit {
    pub a: String,
    pub b: String,
    pub gap_m: f64,
    pub contact: Contact,
    pub flush_tolerance_m: f64,
}

/// Ordered, zero-based topology local to one reply and one document revision.
/// Each face contains an outer loop followed by its holes. Edges include loose
/// geometry. Sparse flag lists are edge indices. No triangulation is introduced.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MeshTopology {
    pub points: Vec<[f64; 3]>,
    #[serde(default)]
    pub edges: Vec<[usize; 2]>,
    #[serde(default)]
    pub faces: Vec<Vec<Vec<usize>>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub soft: Vec<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden: Vec<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub curved: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct MeshInstance {
    pub object: Object,
    pub handle: MeshHandle,
    /// Index into this response's definitions, never a persistent object ID.
    pub definition: usize,
    /// Complete local-to-world direction matrix, including any reflection.
    pub axes: Frame,
}

impl MeshInstance {
    pub fn world_point(&self, point: [f64; 3]) -> [f64; 3] {
        let offset = self.object.translation.unwrap_or_default();
        std::array::from_fn(|i| {
            let [x, y, z] = self.axes[i].map(f64::from);
            x * point[0] + y * point[1] + z * point[2] + offset[i]
        })
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Outcome {
    TopologyChanged {
        object: Object,
        handle: MeshHandle,
        change: Box<TopologyChange>,
    },
    Elements {
        handle: MeshHandle,
        matches: Vec<ElementMatch>,
    },
    Meshes {
        instances: Vec<MeshInstance>,
        definitions: Vec<MeshTopology>,
        /// When requested, one sparse table per definition, including empty ones.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attributes: Vec<MeshAttributes>,
    },
    Object {
        object: Object,
    },
    Objects {
        total: usize,
        items: Vec<Object>,
    },
    ResourceBundleInfo {
        root: ResourceRef,
        items: Vec<ResourceInfo>,
        /// Dependencies declared by the entries but not included in the archive.
        external: Vec<ResourceDependency>,
    },
    ResourcesStored {
        plugin: String,
        imported: Vec<ResourceRef>,
        skipped: Vec<ResourceRef>,
    },
    Resources {
        total: usize,
        items: Vec<ResourceInfo>,
    },
    Resource {
        item: Resource,
    },
    ResourceBundle {
        root: ResourceRef,
        entries: usize,
        data_base64: String,
    },
    DocumentData {
        plugin: String,
        value: Option<serde_json::Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        schema: Option<RecordSchema>,
    },
    DataStored {
        plugin: String,
        bytes: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        schema_version: Option<u32>,
    },
    /// Pass affected unchanged to EventFilter at this revision.
    Dependencies {
        affected: EventDependencies,
    },
    /// Previously committed events. Reading them never emits a new event.
    Changes {
        items: Vec<Event>,
        next: String,
        more: bool,
    },
    /// Target order for this step. The transaction event deduplicates IDs
    /// across steps and only lists newly created placements under created.
    Edited {
        count: usize,
        first_id: String,
        last_id: String,
    },
    /// The committed IDs occupy changes.created[start..start + count].
    /// Prototype ownership is reported as of this step, before later edits.
    Placements {
        start: usize,
        count: usize,
        first_id: String,
        last_id: String,
        prototype_id: String,
    },
    Measurement {
        id: String,
        geometry: Measurement,
    },
    Layer {
        layer: Layer,
        active: bool,
    },
    Layers {
        total: usize,
        active: String,
        items: Vec<Layer>,
    },
    Material {
        material: Material,
    },
    Materials {
        total: usize,
        items: Vec<Material>,
    },
    Children {
        root_id: String,
        parent_id: String,
        total: usize,
        offset: usize,
        items: Vec<Child>,
    },
    Edges {
        id: String,
        total: usize,
        offset: usize,
        items: Vec<EdgeInfo>,
    },
    /// World bounds with additive counts and surface area. Each placement
    /// is included even when its geometry is shared or overlaps another.
    Summary {
        placements: usize,
        /// Distinct definitions plus independent objects.
        sources: usize,
        geometry: Measurement,
        solids: usize,
        area_m2: f64,
        /// Available only when inspect reports a volume for every placement.
        volume_m3: Option<f64>,
    },
    Inspection {
        id: String,
        topology: Topology,
    },
    Features {
        id: String,
        planar_regions: usize,
        cylinder_count: usize,
        /// At most 32 fitted regions.
        cylinders: Vec<CylinderEstimate>,
        sampled_thickness: Option<ThicknessEstimate>,
    },
    FeatureReports {
        targets: Vec<SurfaceTarget>,
        items: Vec<FeatureReport>,
    },
    Section {
        id: String,
        z: f64,
        area_m2: f64,
        perimeter_m: f64,
        loops: usize,
    },
    Clearance {
        a: String,
        b: String,
        gap_m: f64,
        contact: Contact,
        /// Scale-dependent tolerance used to separate thin contacts from deep overlap.
        flush_tolerance_m: f64,
    },
    Clearances {
        ids: Vec<String>,
        max_gap_m: f64,
        /// Number of distinct unordered pairs in the selection.
        pairs: usize,
        /// Number of matching pairs across all pages.
        total: usize,
        items: Vec<ClearanceHit>,
    },
    Adjacency {
        handle: MeshHandle,
        items: Vec<Neighborhood>,
    },
    ElementIntersections {
        targets: Vec<MeshHandle>,
        items: Vec<PairIntersection>,
    },
    PlaneMeasures {
        targets: Vec<MeshHandle>,
        tolerance_m: f64,
        items: Vec<PlaneMeasures>,
    },
    PlaneSections {
        targets: Vec<MeshHandle>,
        tolerance_m: f64,
        items: Vec<PlaneSection>,
    },
    RayStacks {
        targets: Vec<SurfaceTarget>,
        items: Vec<RayStack>,
    },
    PointClasses {
        targets: Vec<SurfaceTarget>,
        tolerance_m: f64,
        items: Vec<PointLocations>,
    },
    NearestSurfaces {
        targets: Vec<SurfaceTarget>,
        items: Vec<Option<NearestSurface>>,
    },
    RayHits {
        items: Vec<Option<RayHit>>,
    },
    Snaps {
        items: Vec<Option<SnapHit>>,
    },
    Faces {
        id: String,
        by: FaceFilter,
        total: usize,
        items: Vec<FaceHit>,
    },
    StepFile {
        id: String,
        representation: StepRepresentation,
        geometry_only: bool,
        faces: usize,
        volume_m3: f64,
        text: String,
    },
    Render {
        id: String,
        size: usize,
        png_base64: String,
    },
    RenderSelection {
        ids: Vec<String>,
        view: PreviewView,
        size: usize,
        png_base64: String,
    },
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct ActiveLayerChange {
    pub before: String,
    pub after: String,
}

/// One event per accepted transaction, never emitted for a dry run.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct Changes {
    /// Conservative invalidations for the complete committed transaction.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub topics: Vec<EventTopic>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub definitions: Vec<DefinitionChange>,
    pub created: Vec<String>,
    pub updated: Vec<String>,
    pub removed: Vec<String>,
    pub materials_added: Vec<String>,
    pub materials_removed: Vec<String>,
    /// Existing palette entries changed, including all their references.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub materials_updated: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers_added: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers_removed: Vec<String>,
    /// Existing layer controls changed. Refresh editability for their members.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers_updated: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_layer: Option<ActiveLayerChange>,
    /// Invalidate these records. Events never carry their contents.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub document_data: Vec<String>,
    /// The named libraries changed. Do not publish payloads in events.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resource_libraries: Vec<String>,
}

/// Object and resource references in the committed journal of one open document.
pub const MAX_EVENT_REFERENCES: usize = 16_384;
/// Derived family keys have an independent ceiling. Two full batches of
/// 8192 placements must remain replayable even with membership hints.
pub const MAX_EVENT_DEFINITIONS: usize = 16_384;

impl Changes {
    /// Count object and resource references once per transaction. Both
    /// the journal and read-only WASM host use this definition.
    pub fn reference_count(&self) -> usize {
        self.created.len()
            + self.updated.len()
            + self.removed.len()
            + self.materials_added.len()
            + self.materials_removed.len()
            + self.materials_updated.len()
            + self.layers_added.len()
            + self.layers_removed.len()
            + self.layers_updated.len()
            + self.document_data.len()
            + self.resource_libraries.len()
            + usize::from(self.active_layer.is_some()) * 2
    }

    pub fn inverse(&self) -> Self {
        Self {
            topics: self.topics.clone(),
            definitions: self.definitions.clone(),
            created: self.removed.clone(),
            updated: self.updated.clone(),
            removed: self.created.clone(),
            materials_added: self.materials_removed.clone(),
            materials_removed: self.materials_added.clone(),
            materials_updated: self.materials_updated.clone(),
            layers_added: self.layers_removed.clone(),
            layers_updated: self.layers_updated.clone(),
            document_data: self.document_data.clone(),
            resource_libraries: self.resource_libraries.clone(),
            layers_removed: self.layers_added.clone(),
            active_layer: self.active_layer.as_ref().map(|c| ActiveLayerChange {
                before: c.after.clone(),
                after: c.before.clone(),
            }),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct Event {
    pub origin: EventOrigin,
    pub action: Action,
    pub revision: String,
    /// Shared with the document history and event journal. Wire format is a plain object.
    pub changes: Arc<Changes>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct Failure {
    pub code: String,
    pub message: String,
    /// Zero-based, when the error belongs to a specific step.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<usize>,
    /// Zero-based element of a bulk step, when applicable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item: Option<usize>,
}

impl Failure {
    pub fn new(code: &str, message: &str) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            step: None,
            item: None,
        }
    }
}

/// A plugin's own report is separate from authoritative model results
/// and history. The host binds it to the command and observed revision.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct PluginResult {
    pub command: String,
    pub source_revision: String,
    pub data: serde_json::Value,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct Reply {
    pub version: u32,
    pub ok: bool,
    pub document_id: String,
    pub revision: String,
    pub unit: Unit,
    pub results: Vec<Outcome>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<PluginResult>,
    pub events: Vec<Event>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<Failure>,
}

impl Reply {
    pub fn empty(document_id: &str, revision: &str) -> Self {
        Self {
            version: VERSION,
            ok: true,
            document_id: document_id.into(),
            revision: revision.into(),
            unit: Unit::M,
            results: vec![],
            plugin: None,
            events: vec![],
            error: None,
        }
    }

    pub fn failed(mut self, error: Failure) -> Self {
        self.ok = false;
        self.error = Some(error);
        self.events.clear();
        self.results.clear();
        self.plugin = None;
        self
    }
}

pub fn request_schema() -> serde_json::Value {
    schemars::schema_for!(Request).to_value()
}

pub fn reply_schema() -> serde_json::Value {
    schemars::schema_for!(Reply).to_value()
}
