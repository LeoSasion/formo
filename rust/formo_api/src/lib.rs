// SPDX-License-Identifier: GPL-3.0-or-later
//! Versioned data contract. Keep host permissions, Qt/Python and engine internals
//! out of this crate. All lengths in replies are in metres.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

// Every FORMO binary depends on this crate. Track the checkout when sharing
// a target directory, even if the other checkout has older source mtimes.
// This leaves third-party dependencies reusable and embeds no local path.
const _: Option<&str> = option_env!("FORMO_CHECKOUT_ROOT");

mod attributes;
mod bricks;
pub use bricks::BrickLibrary;
pub mod discovery;
pub use attributes::*;
mod events;
mod frame;
pub use frame::{Frame, WorkPlane};
pub mod viewport;
pub use events::*;
mod intersections;
mod message;
pub use message::{check_argument_size, json_byte_len, read_message};
mod resources;
pub use intersections::*;
mod watermarks;
pub use watermarks::*;
mod scenes;
pub use scenes::*;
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
/// Maximum UTF-8 payload of a standalone layer template.
pub const MAX_LAYER_TEMPLATE_BYTES: usize = 4 * 1024 * 1024;
/// Explicit, separately confirmed top-level IDs. No filters or aliases.
pub const MAX_REMOVALS: usize = 255;
/// One wrapper and up to 255 existing members in a structural command.
pub const MAX_GROUP_MEMBERS: usize = 255;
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

/// A client-chosen operation ID is distinct from a JSON-RPC message ID.
/// Prefer a fresh UUID in its compact lowercase representation.
pub const OPERATION_ID_PATTERN: &str = "^[0-9a-f]{32}$";

/// An omitted field opts out. Explicit null must not silently disable retry protection.
pub fn deserialize_operation_id<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<Option<String>, D::Error> {
    String::deserialize(input).map(Some)
}

pub fn check_operation_id(id: &str) -> Result<(), Failure> {
    if id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        Ok(())
    } else {
        Err(Failure::new(
            "invalid_operation_id",
            "Use exactly 32 lowercase hexadecimal digits for operation_id.",
        ))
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
    /// Check for a prior commit in this open document. Only a committed
    /// revision records an ID. A probe requires the same host write grant.
    #[serde(
        default,
        deserialize_with = "deserialize_operation_id",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String", length(min = 32, max = 32), regex(pattern = OPERATION_ID_PATTERN))]
    pub operation_id: Option<String>,
    #[serde(default)]
    pub unit: Unit,
    #[serde(default)]
    #[schemars(length(max = 256))]
    pub steps: Vec<Step>,
}

impl Request {
    /// Probes can reveal an earlier publication even when sent as a query.
    /// Use this on every hop, including reads requested by a running guest.
    pub fn requires_write_grant(&self) -> bool {
        self.operation_id.is_some()
            || matches!(self.action, Action::Apply | Action::Undo | Action::Redo)
    }

    pub fn new(action: Action) -> Self {
        Self {
            version: VERSION,
            action,
            base: None,
            operation_id: None,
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
    /// Address relative to an existing top-level group. Each ID identifies
    /// a direct child. A path does not itself grant edit permission.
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

/// A world coordinate axis.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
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

/// A signed world direction is dimensionless. Its magnitude does not
/// change the geometry, angular unit, or distance from the pivot.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum RotationAxis {
    Coordinate(Axis),
    Direction([f64; 3]),
}

impl From<Axis> for RotationAxis {
    fn from(value: Axis) -> Self {
        Self::Coordinate(value)
    }
}

impl RotationAxis {
    /// Preserve the exact principal axis path only for genuine cardinal
    /// directions. A tiny nonzero component still changes the rotation.
    pub fn cardinal(self) -> Option<(Axis, f64)> {
        match self {
            Self::Coordinate(a) => Some((a, 1.)),
            Self::Direction(v) => {
                let mut nonzero = [Axis::X, Axis::Y, Axis::Z]
                    .into_iter()
                    .filter(|a| v[a.index()] != 0.);
                let axis = nonzero.next()?;
                let x = v[axis.index()];
                (nonzero.next().is_none() && x.is_finite()).then_some((axis, x.signum()))
            }
        }
    }
}

/// Pick two original vertices. A span binds its selected
/// endpoints once. It never searches for different extrema on subsequent edits.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DimensionBinding {
    /// One original vertex per distinct occurrence. The second handle supplies
    /// its own target path. Validate both at the same observed revision.
    BetweenVertices {
        expected: [MeshHandle; 2],
        vertices: [usize; 2],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        axis: Option<Axis>,
    },
    Span {
        axis: Axis,
    },
    Vertices {
        expected: MeshHandle,
        vertices: [usize; 2],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        axis: Option<Axis>,
    },
}

/// A read-only projection in metres. Paths identify the attached occurrence,
/// not a mutable vertex index. A null path denotes a fixed endpoint.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema, PartialEq)]
pub struct DimensionInfo {
    pub anchors_m: [[f64; 3]; 2],
    pub paths: [Option<Vec<String>>; 2],
    pub offset_m: [f64; 3],
    pub axis: Option<String>,
    pub layer: String,
    pub text: Option<String>,
    pub length_m: f64,
}

/// Existing SDK name for reflection commands.
pub type MirrorAxis = Axis;

/// Per-placement edits. These never modify a prototype's local geometry.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum ObjectEdit {
    Translate {
        delta: [f64; 3],
    },
    Rotate {
        axis: RotationAxis,
        #[schemars(range(min = i32::MIN, max = i32::MAX))]
        degrees: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pivot: Option<[f64; 3]>,
    },
    RotateZ {
        #[schemars(range(min = i32::MIN, max = i32::MAX))]
        degrees: f64,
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
    /// Remove only the placement override and keep definition paints intact.
    ClearPaint,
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

/// Ordered tools use the first operand as the cutter.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SolidOperation {
    OuterShell,
    Union,
    Subtract,
    Trim,
    Intersect,
    Split,
}

/// Linear dimensions in the workbench. Each index belongs to the observed revision.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DimensionEdit {
    Text {
        index: usize,
        text: String,
    },
    Move {
        indices: Vec<usize>,
        delta: [f64; 3],
    },
    Remove {
        indices: Vec<usize>,
    },
}

/// Floating text with a fixed model anchor. Row indices belong to the
/// request's observed document revision.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum LeaderEdit {
    MoveMany {
        indices: Vec<usize>,
        delta: [f64; 3],
    },
    RemoveMany {
        indices: Vec<usize>,
    },
    Place {
        anchor: [f64; 3],
        at: [f64; 3],
        text: String,
    },
    Text {
        index: usize,
        text: String,
    },
    Move {
        index: usize,
        delta: [f64; 3],
    },
    Remove {
        index: usize,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum SitePosition {
    /// Coordinates in request units. Geographic altitudes and UTM distances are always metres.
    Local { values: [f64; 3] },
    Wgs84 {
        values: [f64; 2],
        altitude: Option<f64>,
    },
    Utm {
        values: [f64; 2],
        zone: u8,
        northern: bool,
        altitude: Option<f64>,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TerrainEdit {
    /// Source columns are always in metres, independent of the document units.
    ImportSurvey {
        name: String,
        csv: String,
        zone: Option<u8>,
        northern: Option<bool>,
    },
    AddProfile {
        target: String,
        points: Vec<[f64; 3]>,
    },
    RemoveProfile {
        id: String,
    },
    RemovePath {
        id: String,
    },
    Locate {
        position: SitePosition,
        move_existing: bool,
    },
    SurveyPoint {
        position: SitePosition,
        name: String,
    },
    Trace {
        points: Vec<SitePosition>,
        closed: bool,
        name: Option<String>,
    },
    MoveNode {
        id: String,
        node: usize,
        xy: [f64; 2],
    },
    Grid {
        start: [f64; 3],
        end: [f64; 3],
        cell: f64,
        #[serde(default)]
        relief: f64,
        #[serde(default)]
        seed: u32,
    },
    Deform {
        target: String,
        start: [f64; 3],
        radius: f64,
        height: f64,
    },
    Points {
        sources: Vec<ElementSelection>,
        guides: Vec<usize>,
    },
    /// Like Points, with an explicit plan-length limit on exposed rim edges.
    /// Zero keeps the entire hull. Older readers reject the new command.
    PointsWithRim {
        sources: Vec<ElementSelection>,
        guides: Vec<usize>,
        max_side: f64,
    },
    Contours {
        sources: Vec<ElementSelection>,
        cell: f64,
    },
    Display {
        target: String,
        show_contours: Option<bool>,
        spacing: Option<f64>,
    },
    Stamp {
        target: String,
        footprint: String,
        height: f64,
        slope: f64,
    },
    Drape {
        target: String,
        sources: Vec<ElementSelection>,
    },
    GuideHeight {
        index: usize,
        height: f64,
    },
    EdgeHeight {
        target: String,
        edge: usize,
        height: f64,
    },
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TextSettings {
    pub text: String,
    pub font: String,
    pub bold: bool,
    pub italic: bool,
    pub height: f64,
    pub thickness: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TextGlyph {
    /// Scalar position of the owning character in reading order.
    pub character: usize,
    pub contours: Vec<Vec<[f64; 2]>>,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    Terrain {
        edit: TerrainEdit,
    },
    /// Isolated native workbench command. Contours are shaped in em units.
    SolidText {
        settings: TextSettings,
        glyphs: Vec<TextGlyph>,
        #[serde(default)]
        origin: [f64; 3],
        normal: Option<[f64; 3]>,
        replace: Option<String>,
    },
    /// Standalone native transaction. Confirm replacement of the named roots.
    SolidTools {
        operation: SolidOperation,
        #[schemars(length(min = 2, max = MAX_REMOVALS))]
        ids: Vec<String>,
    },
    /// An isolated face in a working plane. Defaults to world XY.
    Rectangle {
        #[serde(rename = "as", default)]
        alias: Option<String>,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        origin: [f64; 3],
        size: [f64; 2],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        plane: Option<WorkPlane>,
    },
    /// An ordered curve in world coordinates. Repeat the start to close
    /// a planar stroke, or provide a center to close with two straight edges.
    DrawCurve {
        #[serde(rename = "as", default)]
        alias: Option<String>,
        #[serde(default)]
        name: Option<String>,
        #[schemars(length(min = 2, max = 721))]
        points: Vec<[f64; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        center: Option<[f64; 3]>,
    },
    /// A regular closed curve and face on a work plane. The first rim
    /// vertex lies on the local X axis. Smooth controls the walls on extrusion.
    RadialProfile {
        #[serde(rename = "as", default)]
        alias: Option<String>,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        origin: [f64; 3],
        radius: f64,
        #[schemars(range(min = 3, max = 512))]
        sides: u32,
        smooth: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        plane: Option<WorkPlane>,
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
    /// Extrude one independent local XY profile. Height is a positive distance.
    /// Preserve the base, object ID and supported paints on each side.
    Extrude {
        target: Target,
        height: f64,
        /// Pull toward local -Z. The fixed face keeps its original front.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        reverse: bool,
    },
    /// Set an independent prism's absolute local +Z height, keeping its base,
    /// placement, topology and object ID. Use the request's length unit.
    SetHeight {
        target: Target,
        height: f64,
    },
    /// Relocate the sorted, distinct local X and Y planes of an independent
    /// orthogonal prism. The plane counts, ring order and placement stay fixed.
    /// Height is the new absolute local +Z extent, in the request's unit.
    ResizePrism {
        target: Target,
        #[schemars(length(min = 2, max = 512))]
        x: Vec<f64>,
        #[schemars(length(min = 2, max = 512))]
        y: Vec<f64>,
        height: f64,
    },
    /// Scale an independent leaf in its local frame. Factors are positive.
    /// Anchor coordinates are fractions of the current local bounds, with
    /// 0 at minimum, 1 at maximum and 0.5 at the centre on each axis.
    Scale {
        target: Target,
        factors: [f64; 3],
        anchor: [f64; 3],
    },
    /// Set absolute scale in the local axes. Use either a world-space pivot
    /// in request units or local bounds fractions. By default fix the
    /// drawing origin for a leaf component and the bounds center otherwise.
    ScaleExact {
        target: Target,
        factors: [f64; 3],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pivot: Option<[f64; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        anchor: Option<[f64; 3]>,
    },
    /// Scale an independent leaf around an inferred world point in request
    /// units. The pivot may be outside the object's local bounds.
    ScaleAbout {
        target: Target,
        factors: [f64; 3],
        pivot: [f64; 3],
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
    /// Workbench only. Detach one shared leaf under an ordinary open group.
    /// The path ends at the parent. The handle includes the selected child.
    MakeUniqueMember {
        #[schemars(length(min = 1, max = 32))]
        path: Vec<String>,
        id: String,
        expected: MeshHandle,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    /// Extract the selected faces (including their rings) and loose edges.
    CopyElements {
        target: Target,
        expected: Option<MeshHandle>,
        elements: Vec<Element>,
        #[serde(rename = "as", default)]
        alias: Option<String>,
    },
    /// Workbench-only. Extract loose geometry into one new shared definition.
    /// Every selected source must have a current occurrence handle.
    ComponentElements {
        name: String,
        selections: Vec<ElementSelection>,
    },
    /// Extract independent children, paired with the corresponding
    /// keep_shared edits on the same original meshes in the same batch.
    GroupElements {
        name: String,
        /// Independent whole roots to wrap alongside the extracted parts.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        whole: Vec<String>,
        selections: Vec<ElementSelection>,
    },
    /// Pick an origin and points on the red and green sides, all in world
    /// coordinates in the request unit. Components require the family count.
    ChangeAxes {
        target: Target,
        origin: [f64; 3],
        red: [f64; 3],
        green: [f64; 3],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        instances: Option<usize>,
    },
    /// Group original elements inside an independent container. The path
    /// includes the root and ends at the current parent. Every source must
    /// be an immediate child with a current occurrence handle.
    GroupMembers {
        path: Vec<String>,
        name: String,
        selections: Vec<ElementSelection>,
    },
    /// Workbench only. Make a leaf component from original rows of one
    /// independent child. The path ends at its open, independent parent.
    ComponentMembers {
        #[schemars(length(min = 1, max = 32))]
        path: Vec<String>,
        name: String,
        #[schemars(length(min = 1, max = 1))]
        selections: Vec<ElementSelection>,
    },
    /// Place the immediately preceding profile or stroke inside
    /// this independent parent instead of publishing a new root.
    PlaceMember {
        path: Vec<String>,
    },
    /// Dissolve an immediate child of the specified open parent.
    UngroupMember {
        path: Vec<String>,
        id: String,
    },
    /// Duplicate a writable native leaf at its current pose. Independent
    /// objects keep independent geometry. Components share their definition.
    /// Use the alias to transform or edit the new object in the same batch.
    Duplicate {
        target: Target,
        #[serde(rename = "as", default)]
        alias: Option<String>,
        #[serde(default)]
        name: Option<String>,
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
    /// Wrap independent top-level objects in document order. Native standalone step.
    GroupObjects {
        #[schemars(length(min = 1, max = MAX_GROUP_MEMBERS))]
        ids: Vec<String>,
        name: String,
    },
    /// Workbench only. Move existing siblings between independent containers.
    /// Empty paths denote the root list. Identity and world geometry are retained.
    ReparentObjects {
        path: Vec<String>,
        #[schemars(length(min = 1, max = MAX_GROUP_MEMBERS))]
        ids: Vec<String>,
        destination: Vec<String>,
    },
    /// Lift a plain container's independent members, preserving their world poses.
    Ungroup {
        id: String,
    },
    /// Only the first step of a confirmed mixed selection. Follow with
    /// one bound erase per distinct partial mesh, disjoint from these IDs.
    RemoveSelectedRoots {
        #[schemars(length(min = 1, max = MAX_REMOVALS))]
        ids: Vec<String>,
    },
    /// Native-only standalone step. Applying it requires separate host
    /// authorization for this exact selection, in addition to model writes.
    RemoveObjects {
        #[schemars(length(min = 1, max = MAX_REMOVALS))]
        ids: Vec<String>,
    },
    /// Update the placement origin without editing the shared prototype.
    Translate {
        target: Target,
        delta: [f64; 3],
    },
    /// Rotate about a world axis through a pivot in request units.
    /// Signed decimal degrees. Defaults to the placement origin.
    Rotate {
        target: Target,
        axis: RotationAxis,
        #[schemars(range(min = i32::MIN, max = i32::MAX))]
        degrees: f64,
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
    /// Rotate this placement about a vertical world line in signed degrees.
    /// With no pivot the placement keeps its own origin.
    RotateZ {
        target: Target,
        #[schemars(range(min = i32::MIN, max = i32::MAX))]
        degrees: f64,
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
    /// Place a camera-facing picture group at its feet, with the tile size in metres.
    PlaceFaceMeImage { name: String, image: TextureImage, origin: [f64; 3] },
    /// Place one independent construction image on the active layer. Origin and
    /// edge vectors use the request unit. Tile dimensions are always in metres.
    PlaceReferenceImage {
        name: String,
        image: TextureImage,
        origin: [f64; 3],
        u: [f64; 3],
        v: [f64; 3],
    },
    /// Translate a single placed reference in request units. Existing paints stay fixed.
    MoveReferenceImage { material: String, delta: [f64; 3] },
    /// Move distinct loose pictures together in one workbench transaction.
    MoveReferenceImages { materials: Vec<String>, delta: [f64; 3] },
    /// Rotate the image plane about a world axis through the pivot in request units.
    RotateReferenceImage {
        material: String,
        pivot: [f64; 3],
        axis: RotationAxis,
        #[schemars(range(min = i32::MIN, max = i32::MAX))]
        degrees: f64,
    },
    /// Rotate loose references together around the same world pivot.
    RotateReferenceImages {
        materials: Vec<String>,
        pivot: [f64; 3],
        axis: RotationAxis,
        #[schemars(range(min = i32::MIN, max = i32::MAX))]
        degrees: f64,
    },
    /// Scale at least two pictures about a fractional point of their world box.
    ScaleReferenceImages {
        materials: Vec<String>,
        anchor: [f64; 3],
        factors: [f64; 3],
    },
    /// Scale along the two picture axes about a fractional anchor in the plane.
    ScaleReferenceImage {
        material: String,
        anchor: [f64; 2],
        factors: [f64; 2],
    },
    /// Fit one placed reference to a width in request units using its pixel aspect.
    ResizeReferenceImage { material: String, width: f64 },
    /// Lock this picture for tracing, independently of its layer.
    SetReferenceLock { material: String, locked: bool },
    /// Lock several selectable pictures for tracing. Unlock each explicitly by name.
    LockReferenceImages { materials: Vec<String> },
    /// Replace one confirmed reference with an independent textured group.
    ExplodeReferenceImage { material: String },
    /// Convert every reviewed loose picture into a separate textured group.
    ExplodeReferenceImages { materials: Vec<String> },
    /// Remove only the reviewed loose placements. A batch cannot unlock a picture.
    RemoveReferenceImages { materials: Vec<String> },
    /// Keep the raster as an image in a new group or named shared definition.
    GroupReferenceImage { material: String, component: Option<String> },
    /// Group loose pictures in drawing order, retaining their individual layers.
    GroupReferenceImages { materials: Vec<String>, component: Option<String> },
    /// Return one reviewed picture placement to the loose reference stack.
    UngroupReferenceImage { id: String },
    /// Drop one confirmed placement only. Unlock must match the reviewed lock state.
    RemoveReferenceImage {
        material: String,
        #[serde(default)]
        unlock: bool,
    },
    /// Set the display opacity of one placed reference without modifying its pixels.
    SetReferenceOpacity { material: String, percent: u8 },
    /// Workbench image and tile dimensions, independent of the request unit.
    SetMaterialTexture {
        name: String,
        image: Option<TextureImage>,
    },
    /// Update one existing solid RGB paint throughout the document.
    /// Textured materials need their dedicated host editor.
    SetMaterialColor {
        name: String,
        rgb: [u8; 3],
    },
    /// Rename one native palette entry and its references as the only step.
    RenameMaterial {
        name: String,
        new_name: String,
    },
    /// Add a visible, unlocked layer without changing the active layer.
    DefineLayer {
        name: String,
    },
    /// Edit the layer tree in a single document transaction.
    EditLayerFolder {
        edit: LayerFolderEdit,
    },
    /// Rename one writable native layer and its references in place.
    /// Use as the only step of a batch. The default layer has a fixed name.
    RenameLayer {
        name: String,
        new_name: String,
    },
    /// Move the source layer's references to an existing writable layer
    /// (DEFAULT_LAYER for ordinary removal). Requires a separate workbench
    /// confirmation at the current revision, including on redo.
    RemoveLayer {
        name: String,
        into: String,
    },
    /// Override the automatic layer palette with a straight RGBA8 colour.
    SetLayerColor {
        name: String,
        rgba: [u8; 4],
    },
    /// Replace just the RGB components, retaining stored opacity.
    SetLayerRgb {
        name: String,
        rgb: [u8; 3],
    },
    /// Use the host's displayed palette color only for layers without a color.
    SetLayerOpacity {
        name: String,
        alpha: u8,
        fallback_rgb: [u8; 3],
    },
    /// Face opacity in every modeling view, independent of the layer color's alpha.
    SetLayerFaceOpacity {
        name: String,
        #[schemars(range(min = 0.1, max = 1.))]
        opacity: f64,
    },
    /// Set one paper pen in millimetres. Explicit null restores the sheet's pen.
    SetLayerPen {
        name: String,
        pen: LayerPen,
        #[serde(deserialize_with = "LayerPen::read_mm")]
        #[schemars(schema_with = "LayerPen::schema_mm")]
        mm: Option<f64>,
    },
    ResetLayerColor {
        name: String,
    },
    /// Import a project-local pattern library from PAT text.
    ImportPat {
        text: String,
    },
    ImportLin {
        text: String,
    },
    DefineLin {
        name: String,
        pieces: Vec<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lettering: Option<LineLettering>,
    },
    /// Confirm the current custom style and every referring layer in document order.
    RemoveLin {
        name: String,
        layers: Vec<String>,
    },
    /// Set the shared color of the line type currently assigned to this layer.
    SetLineTypeColor {
        name: String,
        rgb: [f64; 3],
    },
    ResetLineTypeColor {
        name: String,
    },
    SetLayerLin {
        name: String,
        lin: String,
    },
    SetLayerLinetype {
        name: String,
        linetype: LineType,
    },
    SetLayerPat {
        name: String,
        pat: String,
        hatch: LayerHatch,
    },
    SetLayerHatch {
        name: String,
        hatch: LayerHatch,
    },
    /// Use this piece throughout the project. Resolve its family from the
    /// observed layer and release local overrides in that family only.
    SetProjectBrick {
        layer: String,
        size: BrickSize,
    },
    /// Merge a legacy JSON layer template in one revision-bound workbench edit.
    ImportLayerTemplate {
        text: String,
    },
    /// Change only sheet output eligibility in a single workbench transaction.
    SetLayerPrint {
        layers: Vec<String>,
        printable: bool,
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
    EditDimension {
        edit: DimensionEdit,
    },
    EditLeader {
        edit: LeaderEdit,
    },
    /// Explicit members of the open ordinary group.
    SetMemberVisibility {
        path: Vec<String>,
        ids: Vec<String>,
        hidden: bool,
    },
    /// Workbench only. Clear explicit object flags, including nested occurrences.
    UnhideObjects {
        last: bool,
    },
    EditScene {
        edit: SceneEdit,
    },
    EditSection {
        edit: SectionEdit,
    },
    /// Clockwise from +Y, in degrees. Does not rotate any placement.
    SetNorth {
        degrees: f64,
    },
    GetNorth,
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
    /// Read sparse edge and face assignments and edge flags once per
    /// definition, without transferring vertex positions or face loops.
    ReadMeshAttributes {
        targets: PreviewTargets,
    },
    /// Diagnose the original boundary graph once per shared definition.
    /// Return edge and face indices, not vertex buffers or triangulation.
    InspectSkin {
        targets: PreviewTargets,
    },
    /// Resolve an inward stop and neighboring levels for an observed panel.
    /// A missing stop gives no permission to bridge other geometry.
    PullTarget {
        target: Target,
        face: usize,
        /// Skip reference surfaces for a signed numeric stroke.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        axis_only: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected: Option<MeshHandle>,
    },
    /// Read a bounded neighborhood of original elements on one leaf.
    /// Supply the previous handle when using saved element indices.
    Adjacency {
        target: Target,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected: Option<MeshHandle>,
        #[schemars(length(min = 1, max = 256))]
        elements: Vec<Element>,
        /// Include sparse edge and face properties for the union of seeds and neighbors.
        #[serde(default)]
        with_attributes: bool,
        /// Include the resolved occurrence's transform in the same snapshot.
        #[serde(default)]
        with_placement: bool,
    },
    /// A construction point, or a line parallel to the picked reference.
    /// Coordinates and optional signed offset use request units.
    AddGuide {
        point: [f64; 3],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origin: Option<[f64; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parallel_to: Option<[[f64; 3]; 2]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        distance: Option<f64>,
    },
    /// Specify exactly one of rim or radius. The normal is a direction.
    AddGuideCircle {
        center: [f64; 3],
        normal: [f64; 3],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rim: Option<[f64; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        radius: Option<f64>,
    },
    /// Move or copy one guide in world coordinates. The row belongs to the
    /// observed revision, including earlier guide edits in the same batch.
    TranslateGuide {
        index: usize,
        delta: [f64; 3],
        #[serde(default)]
        copy: bool,
    },
    /// Rotate the observed guide about the specified world axis and pivot.
    RotateGuide {
        index: usize,
        axis: RotationAxis,
        degrees: f64,
        pivot: [f64; 3],
        #[serde(default)]
        copy: bool,
    },
    /// Confirm these zero-based guide rows at the observed revision.
    /// Requires a removal grant. Standalone in recipes. A confirmed native
    /// workbench selection may include these rows after its geometry.
    RemoveGuides {
        #[schemars(length(min = 1, max = MAX_REMOVALS))]
        indices: Vec<usize>,
    },
    ListGuides {
        #[serde(default)]
        offset: usize,
        #[schemars(range(min = 1, max = 100))]
        limit: usize,
    },
    /// Place a linear dimension in the active layer. Offset is a world
    /// vector in request units. The host owns the persisted anchor proof.
    AddDimension {
        target: Target,
        binding: DimensionBinding,
        offset: [f64; 3],
    },
    /// Explicit static points in request units. These endpoints never follow
    /// an object and do not accept inferred vertex identities.
    AddFixedDimension {
        points: [[f64; 3]; 2],
        /// Project onto a world axis. Omit to measure the true length.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        axis: Option<Axis>,
        offset: [f64; 3],
    },
    /// A page of dimensions at the committed document revision.
    ListDimensions {
        #[serde(default)]
        offset: usize,
        #[schemars(range(min = 1, max = 100))]
        limit: usize,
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
        /// Include the scoped occurrence table, without computing the number
        /// of deeper hits. Reuse its mesh handles with the original face.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        with_handles: bool,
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
        /// Read each original definition once and bind hits to its occurrence.
        #[serde(default)]
        with_handles: bool,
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
    /// Ordered folder table, including empty folders. Membership lives on each layer.
    LayerFolders,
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
            Self::EditTopology {
                edit: TopologyEdit::PositionTexture { .. } | TopologyEdit::PaintSample { .. },
                ..
            } | Self::DefineMaterial { .. }
                | Self::PlaceReferenceImage { .. } | Self::PlaceFaceMeImage { .. }
                | Self::MoveReferenceImage { .. }
                | Self::MoveReferenceImages { .. }
                | Self::ResizeReferenceImage { .. }
                | Self::RotateReferenceImage { .. } | Self::RotateReferenceImages { .. }
                | Self::ScaleReferenceImage { .. } | Self::ScaleReferenceImages { .. }
                | Self::SetReferenceLock { .. } | Self::LockReferenceImages { .. }
                | Self::ExplodeReferenceImage { .. } | Self::ExplodeReferenceImages { .. }
                | Self::GroupReferenceImage { .. } | Self::GroupReferenceImages { .. }
                | Self::UngroupReferenceImage { .. }
                | Self::RemoveReferenceImage { .. } | Self::RemoveReferenceImages { .. }
                | Self::SetReferenceOpacity { .. }
                | Self::SetMaterialTexture { .. }
                | Self::SetMaterialColor { .. }
                | Self::RenameMaterial { .. }
                | Self::DefineLayer { .. }
                | Self::RenameLayer { .. }
                | Self::RemoveLayer { .. }
                | Self::EditLayerFolder { .. }
                | Self::SetLayerState { .. }
                | Self::SetLayerPrint { .. }
                | Self::ImportLayerTemplate { .. }
                | Self::SetProjectBrick { .. }
                | Self::ImportPat { .. }
                | Self::ImportLin { .. }
                | Self::DefineLin { .. }
                | Self::RemoveLin { .. }
                | Self::SetLineTypeColor { .. }
                | Self::ResetLineTypeColor { .. }
                | Self::SetLayerLin { .. }
                | Self::SetLayerLinetype { .. }
                | Self::SetLayerPat { .. }
                | Self::SetLayerHatch { .. }
                | Self::SetLayerColor { .. }
                | Self::SetLayerRgb { .. }
                | Self::SetLayerOpacity { .. }
                | Self::SetLayerFaceOpacity { .. }
                | Self::SetLayerPen { .. }
                | Self::ResetLayerColor { .. }
                | Self::EditDimension { .. }
                | Self::EditLeader { .. }
                | Self::EditScene { .. }
                | Self::UnhideObjects { .. }
                | Self::SetMemberVisibility { .. }
                | Self::EditSection { .. }
                | Self::Terrain {
                    edit: TerrainEdit::ImportSurvey { .. }
                        | TerrainEdit::AddProfile { .. }
                        | TerrainEdit::RemoveProfile { .. }
                        | TerrainEdit::RemovePath { .. }
                        | TerrainEdit::Locate { .. }
                        | TerrainEdit::SurveyPoint { .. }
                        | TerrainEdit::Trace { .. }
                        | TerrainEdit::MoveNode { .. }
                }
                | Self::SetNorth { .. }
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
                | Self::ListGuides { .. }
                | Self::GetNorth
                | Self::ListDimensions { .. }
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
                | Self::ReadMeshAttributes { .. }
                | Self::InspectSkin { .. }
                | Self::PullTarget { .. }
                | Self::Adjacency { .. }
                | Self::IntersectElements { .. }
                | Self::IntersectPlanes { .. }
                | Self::ResolveElements { .. }
                | Self::ListChildren { .. }
                | Self::Materials { .. }
                | Self::Layers { .. }
                | Self::LayerFolders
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
    /// Optional drawing axes relative to the mesh frame. Geometry queries
    /// and vertex bindings always use the original placement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawing_axes: Option<Box<Placement>>,
    /// Absolute factors already applied to geometry, never a second transform.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale_factors: Option<Box<[f64; 3]>>,
    /// Positive per-occurrence factors along the mesh axes, applied before
    /// rotation. The shared definition and its baked scale remain unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_scale: Option<Box<[f64; 3]>>,
    /// Metres, present on supported placements.
    pub translation: Option<[f64; 3]>,
    /// Full local-to-world direction transform for tilted or oblique placements.
    /// When present this includes the reflection and supersedes rotation_z.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<Frame>,
    /// Compact upright quarter turns about +Z in degrees. Zero is omitted.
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

pub mod line_types;

/// One centered label per repeat. Size in paper mm, at indexes a negative piece.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LineLettering {
    pub text: String,
    pub size: f64,
    pub at: usize,
}

/// Standard layer strokes. Each pair is a dash and a gap in paper millimetres.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum LineType {
    #[default]
    Continuous,
    Dashed,
    DashedShort,
    DashedLong,
    Dotted,
    Dashdot,
    Dashdotdot,
    Center,
    Phantom,
    Border,
}

impl LineType {
    pub fn continuous(&self) -> bool {
        *self == Self::Continuous
    }

    pub fn pattern(self) -> &'static [f32] {
        match self {
            Self::Continuous => &[],
            Self::Dashed => &[3., 1.5],
            Self::DashedShort => &[1.5, 0.75],
            Self::DashedLong => &[8., 2.],
            Self::Dotted => &[0.5, 1.],
            Self::Dashdot => &[6., 1.5, 0.5, 1.5],
            Self::Dashdotdot => &[6., 1.5, 0.5, 1.5, 0.5, 1.5],
            Self::Center => &[12., 1.5, 2., 1.5],
            Self::Phantom => &[12., 1.5, 2., 1.5, 2., 1.5],
            Self::Border => &[6., 1.5, 6., 1.5, 0.5, 1.5],
        }
    }
}

/// Independent paper widths for projected lines and section cuts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LayerPen {
    Normal,
    Cut,
}

impl LayerPen {
    // Requiring a field decoder keeps a missing command argument distinct
    // from a deliberate reset. The batch validates typed and wire values alike.
    fn read_mm<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<f64>, D::Error> {
        Option::<f64>::deserialize(input)
    }

    fn schema_mm(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": ["number", "null"],
            "minimum": 0.05,
            "maximum": 5.0,
            "multipleOf": 0.001
        })
    }
}

/// Folder names and layer names occupy different namespaces.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LayerFolder {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum LayerFolderEdit {
    Create {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<String>,
    },
    /// Create a layer directly under an existing folder.
    CreateLayer {
        name: String,
        parent: String,
    },
    /// Create a visible layer at the root or in a folder. Only scenes
    /// already saved at this revision hide the new layer.
    CreateLayerHiddenInScenes {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<String>,
    },
    Rename {
        name: String,
        new_name: String,
    },
    /// A missing destination moves the selected rows to the root.
    Move {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        folders: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        layers: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<String>,
    },
    State {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        visible: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        locked: Option<bool>,
    },
    /// Requires removal permission. Promote direct children by one level.
    Remove {
        name: String,
    },
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct Layer {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Screen visibility and editability are independent of sheet output.
    #[serde(default = "Layer::default_printable", skip_serializing_if = "Layer::is_true")]
    pub printable: bool,
    pub visible: bool,
    pub locked: bool,
    /// A layer-wide limit on face opacity. It never replaces a material or palette color.
    #[serde(
        default = "Layer::full_opacity",
        skip_serializing_if = "Layer::is_opaque",
        deserialize_with = "Layer::read_opacity"
    )]
    #[schemars(range(min = 0.1, max = 1.))]
    pub opacity: f64,
    /// Paper millimetres. Omission keeps the sheet's ordinary pens.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "Layer::read_pen")]
    #[schemars(schema_with = "LayerPen::schema_mm")]
    pub lineweight: Option<f64>,
    /// Paper millimetres for section cuts only.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "Layer::read_pen")]
    #[schemars(schema_with = "LayerPen::schema_mm")]
    pub cut_weight: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hatch: Option<LayerHatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pat: Option<String>,
    #[serde(default, skip_serializing_if = "LineType::continuous")]
    pub linetype: LineType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<LayerColor>,
}

impl Layer {
    /// Match the persisted millimetre precision without silently rounding an edit.
    pub fn valid_pen_mm(value: f64) -> bool {
        (0.05..=5.0).contains(&value) && (value * 1000.).round() / 1000. == value
    }

    fn read_pen<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<f64>, D::Error> {
        let value = LayerPen::read_mm(input)?;
        if value.is_some_and(|mm| !Self::valid_pen_mm(mm)) {
            return Err(serde::de::Error::custom("Invalid layer pen width in millimetres."));
        }
        Ok(value)
    }

    fn full_opacity() -> f64 {
        1.0
    }

    fn is_opaque(value: &f64) -> bool {
        *value == Self::full_opacity()
    }

    pub fn valid_opacity(value: f64) -> bool {
        (0.1..=1.0).contains(&value)
    }

    fn read_opacity<'de, D: serde::Deserializer<'de>>(input: D) -> Result<f64, D::Error> {
        let value = f64::deserialize(input)?;
        if !Self::valid_opacity(value) {
            return Err(serde::de::Error::custom("Layer face opacity must be between 0.1 and 1."));
        }
        Ok(value)
    }

    fn default_printable() -> bool {
        true
    }

    fn is_true(value: &bool) -> bool {
        *value
    }

    pub fn writable(&self) -> bool {
        self.visible && !self.locked
    }

    pub fn new(name: String) -> Self {
        Self {
            name,
            folder: None,
            printable: true,
            visible: true,
            locked: false,
            opacity: Self::full_opacity(),
            lineweight: None,
            cut_weight: None,
            hatch: None,
            pat: None,
            linetype: LineType::Continuous,
            lin: None,
            color: None,
        }
    }
}

/// Straight RGBA8 rows from the top left. Tile dimensions are in metres.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TextureImage {
    pub pixels: [u32; 2],
    pub metres: [f64; 2],
    pub rgba: String,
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

impl Placement {
    /// Transform from the parent or world frame back into a model placement.
    /// The columns are orthogonal and may include instance scale.
    pub fn local_point(&self, world: [f64; 3]) -> [f64; 3] {
        self.frame
            .inverse_axes()
            .apply(std::array::from_fn(|i| world[i] - self.origin[i]))
    }

    /// Transform a local point using the same basis as a geometry query.
    pub fn transform_point(&self, point: [f64; 3]) -> [f64; 3] {
        let delta = self.frame.apply(point);
        std::array::from_fn(|i| self.origin[i] + delta[i])
    }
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawing_axes: Option<Box<Placement>>,
    /// Absolute factors already applied to geometry, never a second transform.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale_factors: Option<Box<[f64; 3]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_scale: Option<Box<[f64; 3]>>,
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
    /// Index in this step's targets, only present when handles were requested.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<usize>,
    pub edge: usize,
    pub vertex: Option<usize>,
    pub feature: SnapFeature,
    /// An edge hit has another original edge inside the search tolerance.
    /// The nearest edge is still reported for non-editing clients.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub multiple_edges: bool,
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
    /// Index in this step's target table only when handles were requested.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<usize>,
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
        Placement {
            origin: self.object.translation.unwrap_or_default(),
            frame: self.axes,
        }
        .transform_point(point)
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Outcome {
    DimensionAdded {
        handle: MeshHandle,
        /// Present when the second vertex belongs to a different occurrence.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        second_handle: Option<MeshHandle>,
        vertices: [usize; 2],
        dimension: Box<DimensionInfo>,
    },
    FixedDimensionAdded {
        dimension: Box<DimensionInfo>,
    },
    Dimensions {
        total: usize,
        items: Vec<DimensionInfo>,
    },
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
    MeshProperties {
        instances: Vec<MeshInstance>,
        definitions: Vec<MeshProperties>,
    },
    Skin {
        instances: Vec<MeshInstance>,
        definitions: Vec<SkinDiagnosis>,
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
    /// Unchanged child IDs in their original relative order.
    Reparented {
        parent: ParentChange,
        ids: Vec<String>,
    },
    /// One or more new result groups, in operation order.
    Solids {
        removed: Vec<String>,
        created: Vec<String>,
    },
    /// Confirmed IDs in request order, also returned for dry runs.
    Removed {
        ids: Vec<String>,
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
    GuideAdded {
        guide: ConstructionGuide,
    },
    GuideMoved {
        index: usize,
        guide: ConstructionGuide,
    },
    GuidesRemoved {
        indices: Vec<usize>,
    },
    Guides {
        total: usize,
        items: Vec<ConstructionGuide>,
    },
    DimensionEdited {
        index: usize,
    },
    LeaderEdited {
        index: usize,
    },
    SiteLocated,
    SurveyPointAdded {
        index: usize,
    },
    SiteRouteEdited {
        id: String,
    },
    MembersVisibilityChanged {
        count: usize,
    },
    ObjectsUnhidden {
        count: usize,
    },
    SceneEdited {
        id: Option<String>,
    },
    SectionEdited {
        id: u64,
    },
    North {
        degrees: f64,
    },
    LineTypeColor {
        name: String,
        rgb: Option<[f64; 3]>,
    },
    LinRemoved {
        name: String,
        layers: Vec<String>,
    },
    LinImported {
        names: Vec<String>,
        skipped: Vec<String>,
    },
    PatImported {
        names: Vec<String>,
    },
    Layer {
        layer: Layer,
        active: bool,
    },
    /// Layer counts exclude unchanged rows and folder or line library changes.
    LayerTemplateImported {
        added: usize,
        updated: usize,
    },
    LayerPrint {
        changed: usize,
    },
    LayerFolderEdited {
        name: Option<String>,
    },
    LayerFolders {
        items: Vec<LayerFolder>,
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
    PullTarget {
        handle: MeshHandle,
        face: usize,
        /// World unit vector for positive travel. On an existing cap this
        /// follows the original seam, which can differ from a pick normal.
        axis: [f64; 3],
        stop: Option<PullStop>,
        /// Adjacent reference planes by original face, excluding the current level.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        levels: Vec<PullLevel>,
    },
    Adjacency {
        handle: MeshHandle,
        /// Transform of this occurrence in the same revision and batch.
        /// World metres. Omitted unless requested and the placement is supported.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        placement: Option<Placement>,
        items: Vec<Neighborhood>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attributes: Option<MeshAttributes>,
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
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        targets: Vec<SurfaceTarget>,
        items: Vec<Option<RayHit>>,
    },
    Snaps {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        targets: Vec<MeshHandle>,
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

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConstructionGuide {
    /// The line direction, or the plane normal of a circular guide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    /// Leader start in world metres. Present only on measured points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<[f64; 3]>,
    pub point: [f64; 3],
    /// Radius in metres. For a circle, point is the center.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct NorthChange {
    pub before: f64,
    pub after: f64,
}

/// A missing parent denotes the document root. Each member keeps its ID.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct ParentChange {
    /// Non-empty for edits below the root list. The top-level updated
    /// object invalidates this subtree in both directions of history.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<String>,
    /// New children extracted from selected elements, retired on undo.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extracted: Vec<String>,
    /// Absorbed member and survivor on nested dissolution. Undo restores
    /// the absorbed member and the survivor's prior mesh together.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub joined: Vec<[String; 2]>,
    /// Empty for a pure top-level regroup, where all updated IDs change parent.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<String>,
    pub before: Option<String>,
    pub after: Option<String>,
}

impl ParentChange {
    fn inverse(&self) -> Self {
        let mut reverse = self.clone();
        std::mem::swap(&mut reverse.before, &mut reverse.after);
        reverse
    }

    pub fn moved<'a>(&'a self, updated: &'a [String]) -> &'a [String] {
        if self.path.is_empty() && self.members.is_empty() {
            updated
        } else {
            &self.members
        }
    }
}

// In a single top-level receipt an omitted member list means "all updated".
// That shorthand cannot identify the children of two different parents.
fn read_reparentings<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<ParentChange>, D::Error> {
    let rows = Vec::<ParentChange>::deserialize(deserializer)?;
    if rows.len() == 1 || rows.iter().any(|p| p.members.is_empty()) {
        return Err(serde::de::Error::custom(
            "Supply explicit members for each of two or more parent changes.",
        ));
    }
    Ok(rows)
}

/// Direct children affected inside an independent editing context.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct MemberChange {
    pub path: Vec<String>,
    pub created: Vec<String>,
    pub updated: Vec<String>,
    pub removed: Vec<String>,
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
    /// Only the specified members change parent in a mixed edit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reparented: Option<ParentChange>,
    /// Multiple parents, in original request order in both directions of
    /// history. Each row names its own members. Never sent with reparented.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "read_reparentings"
    )]
    pub reparentings: Vec<ParentChange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub members: Option<MemberChange>,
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
    /// Refresh the folder tree, even if no layer changed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub layer_folders_changed: bool,
    /// Print flags changed without affecting interactive layer controls.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub layer_print_changed: bool,
    /// Only face opacity changed. Members and subelement selections retain their identities.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub layer_face_opacity_changed: bool,
    /// Only layer pen widths changed. Geometry and selection identities are unchanged.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub layer_pen_changed: bool,
    /// Only layer definitions, folders and drafting resources were merged.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub layer_template_changed: bool,
    /// A project masonry edit updated defaults or released layer overrides.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub project_brick_changed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_layer: Option<ActiveLayerChange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub north_deg: Option<NorthChange>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub guides_changed: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sections_changed: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub patterns_changed: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub line_types_changed: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub scenes_changed: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub site_changed: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reference_images_changed: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub labels_changed: bool,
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
    /// Single-parent events retain the original wire shape and member shorthand.
    pub fn parent_changes(&self) -> impl Iterator<Item = &ParentChange> {
        self.reparented.iter().chain(&self.reparentings)
    }

    /// Net number of top-level objects introduced by this revision.
    /// A reparented ID can enter or leave the root list without being
    /// created or removed from the document.
    pub fn top_level_delta(&self) -> i64 {
        let roots = self.created.len() as i64 - self.removed.len() as i64;
        self.parent_changes().fold(roots, |net, parent| {
            let direction = i64::from(parent.before.is_some()) - i64::from(parent.after.is_some());
            net + direction * parent.moved(&self.updated).len() as i64
        })
    }

    /// Count object and resource references once per transaction. Both
    /// the journal and read-only WASM host use this definition.
    pub fn reference_count(&self) -> usize {
        self.created.len()
            + self.updated.len()
            + self.removed.len()
            + self
                .parent_changes()
                .map(|p| {
                    1 + p.members.len() + p.path.len() + p.extracted.len() + 2 * p.joined.len()
                })
                .sum::<usize>()
            + self.members.as_ref().map_or(0, |m| {
                m.path.len() + m.created.len() + m.updated.len() + m.removed.len()
            })
            + self.materials_added.len()
            + self.materials_removed.len()
            + self.materials_updated.len()
            + self.layers_added.len()
            + self.layers_removed.len()
            + self.layers_updated.len()
            + self.document_data.len()
            + self.resource_libraries.len()
            + usize::from(self.north_deg.is_some()) * 2
            + usize::from(self.active_layer.is_some()) * 2
    }

    pub fn inverse(&self) -> Self {
        Self {
            topics: self.topics.clone(),
            definitions: self.definitions.clone(),
            created: self.removed.clone(),
            updated: self.updated.clone(),
            removed: self.created.clone(),
            reparented: self.reparented.as_ref().map(ParentChange::inverse),
            reparentings: self
                .reparentings
                .iter()
                .map(ParentChange::inverse)
                .collect(),
            members: self.members.as_ref().map(|m| MemberChange {
                path: m.path.clone(),
                created: m.removed.clone(),
                updated: m.updated.clone(),
                removed: m.created.clone(),
            }),
            materials_added: self.materials_removed.clone(),
            materials_removed: self.materials_added.clone(),
            materials_updated: self.materials_updated.clone(),
            layers_added: self.layers_removed.clone(),
            layers_updated: self.layers_updated.clone(),
            layer_folders_changed: self.layer_folders_changed,
            layer_print_changed: self.layer_print_changed,
            layer_face_opacity_changed: self.layer_face_opacity_changed,
            layer_pen_changed: self.layer_pen_changed,
            layer_template_changed: self.layer_template_changed,
            project_brick_changed: self.project_brick_changed,
            document_data: self.document_data.clone(),
            resource_libraries: self.resource_libraries.clone(),
            layers_removed: self.layers_added.clone(),
            guides_changed: self.guides_changed,
            sections_changed: self.sections_changed,
            patterns_changed: self.patterns_changed,
            line_types_changed: self.line_types_changed,
            scenes_changed: self.scenes_changed,
            site_changed: self.site_changed,
            reference_images_changed: self.reference_images_changed,
            labels_changed: self.labels_changed,
            north_deg: self.north_deg.as_ref().map(|c| NorthChange {
                before: c.after,
                after: c.before,
            }),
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
    pub source: EventSource,
    /// Undo and redo link to the first successful apply, even when the
    /// current event journal no longer retains the original transaction.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replay_of: Option<String>,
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
    /// On operation_used, the revision that consumed the ID. This says
    /// nothing about payload equality or the current state of the objects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_revision: Option<String>,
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
            operation_revision: None,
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
        self.operation_revision = None;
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
