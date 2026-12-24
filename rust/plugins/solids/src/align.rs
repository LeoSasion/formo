// SPDX-License-Identifier: GPL-3.0-or-later
//! Align a connected set with an explicitly chosen reference face. A sheet
//! need not bound a volume. Do not guess an outside for it.
use super::{malformed, ENTRIES};
use formo_plugin_api::{
    Action, Capability, ComponentScope, Context, Entry, Extension, ExtensionResult, Failure,
    MeshHandle, Next, Outcome, PreviewTargets, Snapshot, Step, TopologyEdit,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Seed {
    /// Handle returned by read_meshes on the selected occurrence.
    handle: MeshHandle,
    /// Keep this face fixed, even if it points inward.
    face: usize,
    /// Required to write a component. Omit for independent groups.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scope: Option<ComponentScope>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    /// One reference per distinct occurrence.
    #[schemars(length(min = 1, max = 64))]
    seeds: Vec<Seed>,
}

#[derive(Serialize, JsonSchema)]
pub struct Patch {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<Vec<String>>,
    reference: usize,
    connected: usize,
    reverse: Vec<usize>,
}

#[derive(Serialize, JsonSchema)]
pub struct Proposal {
    patches: Vec<Patch>,
}

pub struct Align;

impl Extension for Align {
    type Arguments = Selection;
    type State = Selection;
    type Output = Proposal;
    const NAME: &'static str = "align";
    const DESCRIPTION: &'static str =
        "Match face directions to a selected face per patch. Does not infer which side is outside.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead, Capability::ModelWrite];

    fn start(_: Context, args: Selection) -> ExtensionResult<Self> {
        let mut targets = Vec::with_capacity(args.seeds.len());
        for seed in &args.seeds {
            targets.push(seed.handle.target()?);
        }
        Ok(Next::read(
            vec![Step::ReadMeshes {
                targets: PreviewTargets::Items(targets),
                with_attributes: false,
            }],
            args,
        ))
    }

    fn resume(ctx: Context, state: Selection, mut snapshot: Snapshot) -> ExtensionResult<Self> {
        let Some(Outcome::Meshes {
            instances,
            definitions,
            ..
        }) = snapshot.results.pop()
        else {
            return Err(malformed());
        };
        if instances.len() != state.seeds.len() {
            return Err(malformed());
        }
        let mut output = Vec::with_capacity(instances.len());
        let mut steps = Vec::new();
        for (i, (item, seed)) in instances.into_iter().zip(state.seeds).enumerate() {
            if item.handle != seed.handle {
                let mut error =
                    Failure::new("conflict", "Read this mesh again before choosing a face.");
                error.item = Some(i);
                return Err(error);
            }
            let mesh = definitions.get(item.definition).ok_or_else(malformed)?;
            let (connected, reverse) = mesh.orient_faces(seed.face, true).map_err(|mut e| {
                e.item = Some(i);
                e
            })?;
            let id = item.object.id;
            if ctx.action != Action::Query && !reverse.is_empty() {
                steps.push(Step::EditTopology {
                    target: item.handle.target()?,
                    scope: seed.scope,
                    expected: Some(item.handle),
                    edit: TopologyEdit::ReverseFaces {
                        faces: reverse.clone(),
                    },
                });
            }
            output.push(Patch {
                id,
                path: (seed.handle.path.len() > 1).then_some(seed.handle.path),
                reference: seed.face,
                connected,
                reverse,
            });
        }
        Ok(Next::finish(Proposal { patches: output }, steps))
    }
}
