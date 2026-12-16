// SPDX-License-Identifier: GPL-3.0-or-later
//! This guest sees only requested data. No kernel, UI or document dependencies.
use formo_plugin_api::{
    Capability, Context, Entry, Extension, ExtensionResult, Failure, MeshTopology, Next, Outcome,
    PreviewTargets, Snapshot, Step, Target,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

mod align;
use align::Align;

const ENTRIES: &[Entry] = &[Entry::Workbench, Entry::Cli, Entry::Mcp];

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    targets: PreviewTargets,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Wires {
    /// Explicit independent groups in their local XY planes.
    #[schemars(length(min = 1, max = 64))]
    ids: Vec<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Placement {
    id: String,
    definition: usize,
    editable: bool,
}

/// All indices refer to the original edge order at source_revision.
/// These are incidence tests. They do not establish volume or outward normals.
#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct Diagnosis {
    faces: usize,
    edges: usize,
    loose: Vec<usize>,
    boundary: Vec<usize>,
    non_manifold: Vec<usize>,
    /// Exactly two faces traverse the edge in the same direction.
    same_direction: Vec<usize>,
    /// A possible fill, subject to the engine's full geometry checks.
    xy_cycles: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Report {
    instances: Vec<Placement>,
    definitions: Vec<Diagnosis>,
}

fn malformed() -> Failure {
    Failure::new(
        "topology",
        "The requested graph contains missing or ambiguous edge references.",
    )
}

/// Visit the directed incidences of original edges, including holes. Share
/// this indexing pass between statistics and local orientation proposals.
fn walks(
    mesh: &MeshTopology,
    mut visit: impl FnMut(usize, usize, bool),
) -> Result<Vec<u32>, Failure> {
    let key = |a: usize, b: usize| [a.min(b), a.max(b)];
    let mut edges = HashMap::with_capacity(mesh.edges.len());
    let mut degree = vec![0_u32; mesh.points.len()];
    for (i, &[a, b]) in mesh.edges.iter().enumerate() {
        if a == b || edges.insert(key(a, b), i).is_some() {
            return Err(malformed());
        }
        for v in [a, b] {
            *degree.get_mut(v).ok_or_else(malformed)? += 1;
        }
    }
    for (f, face) in mesh.faces.iter().enumerate() {
        for ring in face {
            let mut a = *ring.last().ok_or_else(malformed)?;
            for &b in ring {
                let &edge = edges.get(&key(a, b)).ok_or_else(malformed)?;
                visit(f, edge, a > b);
                a = b;
            }
        }
    }
    Ok(degree)
}

fn diagnose(mesh: &MeshTopology) -> Result<Diagnosis, Failure> {
    let mut uses = vec![[0_u32; 2]; mesh.edges.len()];
    let degree = walks(mesh, |_, edge, dir| uses[edge][usize::from(dir)] += 1)?;
    let mut out = Diagnosis {
        faces: mesh.faces.len(),
        edges: mesh.edges.len(),
        xy_cycles: mesh.faces.is_empty()
            && !mesh.edges.is_empty()
            && mesh.points.len() <= 512
            && degree.iter().all(|&n| n == 2)
            && mesh.points.iter().all(|p| p[2] == 0.)
            && mesh.soft.is_empty()
            && mesh.hidden.is_empty()
            && mesh.curved.is_empty(),
        ..Default::default()
    };
    for (i, [a, b]) in uses.into_iter().enumerate() {
        match a + b {
            0 => out.loose.push(i),
            1 => out.boundary.push(i),
            2 if a != b => out.same_direction.push(i),
            2 => {}
            _ => out.non_manifold.push(i),
        }
    }
    Ok(out)
}

fn report(mut snapshot: Snapshot) -> Result<Report, Failure> {
    let Some(Outcome::Meshes {
        instances,
        definitions,
    }) = snapshot.results.pop()
    else {
        return Err(malformed());
    };
    let definitions = definitions
        .iter()
        .map(diagnose)
        .collect::<Result<Vec<_>, _>>()?;
    let instances = instances
        .into_iter()
        .map(|item| Placement {
            id: item.object.id,
            definition: item.definition,
            editable: item.object.editable,
        })
        .collect();
    Ok(Report {
        instances,
        definitions,
    })
}

pub struct Inspect;
impl Extension for Inspect {
    type Arguments = Selection;
    type State = ();
    type Output = Report;
    const NAME: &'static str = "inspect";
    const DESCRIPTION: &'static str =
        "Report loose, boundary, non-manifold and same-direction edges per original mesh.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead];

    fn start(_: Context, args: Selection) -> ExtensionResult<Self> {
        Ok(Next::read(
            vec![Step::ReadMeshes {
                targets: args.targets,
            }],
            (),
        ))
    }

    fn resume(_: Context, _: (), snapshot: Snapshot) -> ExtensionResult<Self> {
        Ok(Next::report(report(snapshot)?))
    }
}

pub struct Fill;
impl Extension for Fill {
    type Arguments = Wires;
    type State = ();
    type Output = Report;
    const NAME: &'static str = "fill";
    const DESCRIPTION: &'static str =
        "Inspect and fill selected plain XY wire groups in one batch. The report describes the input.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead, Capability::ModelWrite];

    fn start(_: Context, args: Wires) -> ExtensionResult<Self> {
        let targets =
            PreviewTargets::Items(args.ids.into_iter().map(|id| Target::Id { id }).collect());
        Ok(Next::read(vec![Step::ReadMeshes { targets }], ()))
    }

    fn resume(context: Context, _: (), snapshot: Snapshot) -> ExtensionResult<Self> {
        let report = report(snapshot)?;
        if context.action == formo_plugin_api::Action::Query {
            return Ok(Next::report(report));
        }
        let mut steps = Vec::with_capacity(report.instances.len());
        for (i, instance) in report.instances.iter().enumerate() {
            if !report
                .definitions
                .get(instance.definition)
                .ok_or_else(malformed)?
                .xy_cycles
            {
                let mut error = Failure::new(
                    "wire_cycles",
                    "Choose only closed, unadorned XY wire groups.",
                );
                error.item = Some(i);
                return Err(error);
            }
            steps.push(Step::FillProfile {
                target: Target::Id {
                    id: instance.id.clone(),
                },
            });
        }
        Ok(Next::finish(report, steps))
    }
}

formo_plugin_api::export_plugin!(
    "formo.solid",
    recipes = [],
    extensions = [Inspect, Fill, Align]
);
