// SPDX-License-Identifier: GPL-3.0-or-later
//! Work from two world picks without downloading a mesh or guessing an edge ordinal.
use super::ENTRIES;
use formo_plugin_api::{
    Action, BoundaryPair, BoundaryPoint, Capability, ComponentScope, Context, Entry, Extension,
    ExtensionResult, Failure, MeshHandle, Next, Snapshot, Step,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    /// Observed occurrence and definition at the chosen revision.
    handle: MeshHandle,
    face: usize,
    /// Consecutive original face indices after the first face, in stroke
    /// order. Omit for a strict single-face chord.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = 63))]
    across: Vec<usize>,
    /// Positions on the two original outer edges, in world millimetres.
    points_mm: [[f64; 3]; 2],
    /// Also connect unambiguous loose edges along the new seam.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    join_crossings: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scope: Option<ComponentScope>,
}

#[derive(Serialize, JsonSchema)]
pub struct Locations {
    source_revision: String,
    ends: [BoundaryPoint; 2],
}

#[derive(Serialize, Deserialize)]
pub enum Locate {
    Positions(Selection),
    Boundary {
        pair: BoundaryPair,
        faces: Vec<usize>,
        join_crossings: bool,
        scope: Option<ComponentScope>,
    },
}

pub struct Divide;

impl Extension for Divide {
    type Arguments = Selection;
    type State = Locate;
    type Output = Locations;
    const NAME: &'static str = "divide";
    const DESCRIPTION: &'static str = "Locate two outer-edge picks in world mm, then preview or divide consecutive coplanar faces. Query only locates the picks.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead, Capability::ModelWrite];

    fn start(_: Context, args: Selection) -> ExtensionResult<Self> {
        if args.across.len() > 63 {
            return Err(Failure::new(
                "limit",
                "Cross at most 64 faces in one stroke.",
            ));
        }
        let target = args.handle.target()?;
        let points = args.points_mm.map(|p| p.map(|mm| mm * 0.001));
        Ok(Next::read(
            BoundaryPair::world_steps(target, points),
            Locate::Positions(args),
        ))
    }

    fn resume(ctx: Context, state: Locate, snapshot: Snapshot) -> ExtensionResult<Self> {
        let (pair, faces, join_crossings, scope) = match state {
            Locate::Positions(state) => {
                let pair = BoundaryPair::from_world_snaps(
                    state.points_mm.map(|p| p.map(|mm| mm * 0.001)),
                    &snapshot.results,
                )?;
                if pair.handle() != &state.handle {
                    return Err(Failure::new(
                        "conflict",
                        "Refresh the selected face before dividing it.",
                    ));
                }
                return Ok(Next::read(
                    vec![pair.adjacency()?],
                    Locate::Boundary {
                        pair,
                        faces: std::iter::once(state.face).chain(state.across).collect(),
                        join_crossings: state.join_crossings,
                        scope: state.scope,
                    },
                ));
            }
            Locate::Boundary {
                pair,
                faces,
                join_crossings,
                scope,
            } => (pair, faces, join_crossings, scope),
        };
        let (ends, stroke) = pair.stroke(&snapshot.results, &faces, join_crossings)?;
        let output = Locations {
            source_revision: snapshot.revision,
            ends,
        };
        if ctx.action == Action::Query {
            return Ok(Next::report(output));
        }
        let edit = Step::EditTopology {
            target: pair.handle().target()?,
            expected: Some(pair.handle().clone()),
            scope,
            edit: stroke,
        };
        Ok(Next::finish(output, vec![edit]))
    }
}
