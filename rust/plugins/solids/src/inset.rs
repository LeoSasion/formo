// SPDX-License-Identifier: GPL-3.0-or-later
//! A closed stroke in world millimetres. Resolve only the picked face and
//! its occurrence transform. The host verifies all geometry at commit.
use super::ENTRIES;
use formo_plugin_api::{
    Action, Capability, ComponentScope, Context, Element, ElementKind, Entry, Extension,
    ExtensionResult, Failure, MeshHandle, Next, Outcome, Snapshot, Step, TopologyEdit, Unit,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Stroke {
    handle: MeshHandle,
    face: usize,
    /// Simple outline, implicit closing segment. Do not repeat the first point.
    #[schemars(length(min = 3, max = 256))]
    points_mm: Vec<[f64; 3]>,
    #[serde(default)]
    join_crossings: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scope: Option<ComponentScope>,
}

#[derive(Serialize, JsonSchema)]
pub struct Location {
    source_revision: String,
    corners: usize,
    source_loops: usize,
}

pub struct Inset;

impl Extension for Inset {
    type Arguments = Stroke;
    type State = Stroke;
    type Output = Location;
    const NAME: &'static str = "inset";
    const DESCRIPTION: &'static str =
        "Divide a face with a closed stroke in world mm. Query locates the face. Preview validates the geometry.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead, Capability::ModelWrite];

    fn start(_: Context, args: Stroke) -> ExtensionResult<Self> {
        let request = Step::Adjacency {
            target: args.handle.target()?,
            expected: Some(args.handle.clone()),
            elements: vec![Element {
                kind: ElementKind::Face,
                index: args.face,
            }],
            with_attributes: false,
            with_placement: true,
        };
        Ok(Next::read(vec![request], args))
    }

    fn resume(ctx: Context, args: Stroke, snapshot: Snapshot) -> ExtensionResult<Self> {
        let mismatch = || Failure::new("conflict", "Refresh the selected face and placement.");
        let [Outcome::Adjacency {
            handle,
            items,
            placement: Some(placement),
            ..
        }] = snapshot.results.as_slice()
        else {
            return Err(mismatch());
        };
        let [one] = items.as_slice() else {
            return Err(mismatch());
        };
        if handle != &args.handle
            || one.source.kind != ElementKind::Face
            || one.source.index != args.face
        {
            return Err(mismatch());
        }
        let output = Location {
            source_revision: snapshot.revision,
            corners: args.points_mm.len(),
            source_loops: one.uses.iter().map(|u| u.ring).max().ok_or_else(mismatch)? + 1,
        };
        if ctx.action == Action::Query {
            return Ok(Next::report(output));
        }
        let points = args
            .points_mm
            .into_iter()
            .map(|p| placement.local_point(p.map(|v| v * Unit::Mm.metres())))
            .collect();
        Ok(Next::finish(
            output,
            vec![Step::EditTopology {
                target: args.handle.target()?,
                expected: Some(args.handle),
                scope: args.scope,
                edit: TopologyEdit::InsetLoop {
                    face: args.face,
                    points,
                    join_crossings: args.join_crossings,
                },
            }],
        ))
    }
}
