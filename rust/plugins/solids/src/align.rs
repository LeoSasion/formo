// SPDX-License-Identifier: GPL-3.0-or-later
//! Align a connected set with an explicitly chosen reference face. A sheet
//! need not bound a volume. Do not guess an outside for it.
use super::{malformed, ENTRIES};
use formo_plugin_api::{
    Action, Capability, ComponentScope, Context, Entry, Extension, ExtensionResult, Failure,
    MeshHandle, MeshTopology, Next, Outcome, PreviewTargets, Snapshot, Step, TopologyEdit,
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

fn plan(mesh: &MeshTopology, seed: usize) -> Result<(usize, Vec<usize>), Failure> {
    if seed >= mesh.faces.len() {
        return Err(Failure::new("face", "Select a face in this definition."));
    }
    // One compact table instead of two heap vectors per edge and face.
    // An edge with a third incidence is marked as a branch. Only reject
    // branches reached from the selected seed.
    #[derive(Clone, Copy)]
    enum Uses {
        Free,
        One((usize, bool)),
        Two((usize, bool), (usize, bool)),
        Branch,
    }
    let mut edges = vec![Uses::Free; mesh.edges.len()];
    let mut offsets = vec![0; mesh.faces.len() + 1];
    let mut links = Vec::with_capacity(2 * mesh.edges.len());
    mesh.visit_edges(|step| {
        let (face, edge) = (step.face, step.edge);
        let record = (face, step.reversed);
        edges[edge] = match edges[edge] {
            Uses::Free => Uses::One(record),
            Uses::One(first) if first.0 != face => Uses::Two(first, record),
            _ => Uses::Branch,
        };
        links.push(edge);
        offsets[face + 1] = links.len();
    })?;
    let mut flips = vec![None; mesh.faces.len()];
    flips[seed] = Some(false);
    let mut stack = vec![(seed, false)];
    let mut connected = 0;
    while let Some((f, flip)) = stack.pop() {
        connected += 1;
        for &e in &links[offsets[f]..offsets[f + 1]] {
            let ((a, ad), (b, bd)) = match edges[e] {
                Uses::One(_) => continue,
                Uses::Two(a, b) => (a, b),
                _ => {
                    return Err(Failure::new(
                        "non_manifold",
                        "Resolve branching edges in the selected patch first.",
                    ))
                }
            };
            let other = if f == a { b } else { a };
            let expected = flip ^ (ad == bd);
            match flips[other] {
                Some(v) if v != expected => {
                    return Err(Failure::new(
                        "orientation",
                        "The patch has contradictory edge directions.",
                    ))
                }
                Some(_) => {}
                None => {
                    flips[other] = Some(expected);
                    stack.push((other, expected));
                }
            }
        }
    }
    let reverse = flips
        .into_iter()
        .enumerate()
        .filter_map(|(i, v)| (v == Some(true)).then_some(i))
        .collect();
    Ok((connected, reverse))
}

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
            let (connected, reverse) = plan(mesh, seed.face).map_err(|mut e| {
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
