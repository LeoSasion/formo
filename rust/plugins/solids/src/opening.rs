// SPDX-License-Identifier: GPL-3.0-or-later
//! Locate an existing edge from a single world-space pick. The host owns
//! the support checks, edit scope, unit conversion and history.
use super::ENTRIES;
use formo_plugin_api::{
    Action, BoundaryPoint, Capability, ComponentScope, Context, Entry, Extension, ExtensionResult,
    Failure, MeshHandle, Next, Outcome, PreviewTargets, SnapFeature, Snapshot, Step, TopologyEdit,
    Unit,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Pick {
    handle: MeshHandle,
    /// World millimetres on one visible edge, over 0.1 mm from any corner.
    point_mm: [f64; 3],
    /// Signed offset in the local support plane, in millimetres.
    distance_mm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scope: Option<ComponentScope>,
}

#[derive(Serialize, JsonSchema)]
pub struct Location {
    source_revision: String,
    hit: BoundaryPoint,
}

pub struct MoveEdge<const PARTITION: bool>;
pub type ResizeOpening = MoveEdge<false>;
pub type MovePartition = MoveEdge<true>;

impl<const PARTITION: bool> Extension for MoveEdge<PARTITION> {
    type Arguments = Pick;
    type State = Pick;
    type Output = Location;
    const NAME: &'static str = if PARTITION {
        "move_partition"
    } else {
        "resize_opening"
    };
    const DESCRIPTION: &'static str = if PARTITION {
        "Slide the straight chain of coplanar divisions through this edge. Positive distance moves toward the dominant positive local axis (X, Y, Z tie order). Query locates the edge. Preview checks the full chain."
    } else {
        "Slide both rims of a through opening by a signed distance in mm. Positive widens the opening. Query locates the edge. Preview checks the opening."
    };
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead, Capability::ModelWrite];

    fn start(_: Context, args: Pick) -> ExtensionResult<Self> {
        let point = args.point_mm.map(|mm| mm * Unit::Mm.metres());
        let target = args.handle.target()?;
        let snap = BoundaryPoint::snap_step(target.clone(), vec![point], Some(SnapFeature::Edge));
        // Rounding may move an exact corner just inside an edge. Test a
        // physical radius. BoundaryPoint independently rejects a hit on
        // multiple edges, including near the tip of an acute angle.
        let corner = Step::SnapPoints {
            targets: PreviewTargets::Items(vec![target]),
            points: vec![point],
            feature: Some(SnapFeature::Vertex),
            tolerance: 0.1 * Unit::Mm.metres(),
            include_hidden: false,
            with_handles: false,
        };
        Ok(Next::read(vec![snap, corner], args))
    }

    fn resume(ctx: Context, args: Pick, snapshot: Snapshot) -> ExtensionResult<Self> {
        let [edge @ Outcome::Snaps { targets, .. }, Outcome::Snaps { items, .. }] =
            snapshot.results.as_slice()
        else {
            return Err(Failure::new("snap", "Missing edge picks."));
        };
        // A stale pick may have moved into empty space. Check the
        // observed placement before reporting a missing snap.
        if targets.as_slice() != std::slice::from_ref(&args.handle) {
            return Err(Failure::new(
                "conflict",
                "Refresh the edge before editing it.",
            ));
        }
        let (handle, [hit]) = BoundaryPoint::from_snaps(std::slice::from_ref(edge))?;
        if !matches!(items.as_slice(), [None]) {
            return Err(Failure::new("snap", "Pick one edge away from a corner."));
        }
        let output = Location {
            source_revision: snapshot.revision,
            hit,
        };
        if ctx.action == Action::Query {
            return Ok(Next::report(output));
        }
        let edge = hit.edge;
        let distance = args.distance_mm * Unit::Mm.metres();
        let step = Step::EditTopology {
            target: handle.target()?,
            expected: Some(args.handle),
            scope: args.scope,
            edit: if PARTITION {
                TopologyEdit::MovePartitionEdge { edge, distance }
            } else {
                TopologyEdit::MoveOpeningEdge { edge, distance }
            },
        };
        Ok(Next::finish(output, vec![step]))
    }
}
