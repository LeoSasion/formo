// SPDX-License-Identifier: GPL-3.0-or-later
//! This guest sees only requested data. No kernel, UI or document dependencies.
use formo_plugin_api::{
    Capability, Context, Entry, Extension, ExtensionResult, Failure, MeshHandle, Next, Outcome,
    PreviewTargets, SkinDiagnosis, Snapshot, Step, Target,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

mod align;
mod attributes;
mod divide;
mod inset;
mod opening;
mod pull;
use align::Align;
use attributes::Attributes;
use divide::Divide;
use inset::Inset;
use opening::{MovePartition, ResizeOpening};
use pull::Pull;

const ENTRIES: &[Entry] = &[Entry::Workbench, Entry::Cli, Entry::Mcp];

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    targets: PreviewTargets,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Inspection {
    targets: PreviewTargets,
    /// Include source handles for top-level placements too. Nested ones always carry their path.
    #[serde(default)]
    with_handles: bool,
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
    /// Use with source_revision for a later operation such as formo.solid.align.
    #[serde(skip_serializing_if = "Option::is_none")]
    handle: Option<MeshHandle>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Report {
    instances: Vec<Placement>,
    definitions: Vec<SkinDiagnosis>,
}

fn malformed() -> Failure {
    Failure::new(
        "topology",
        "The requested graph contains missing or ambiguous edge references.",
    )
}

fn report(mut snapshot: Snapshot, with_handles: bool) -> Result<Report, Failure> {
    let Some(Outcome::Skin {
        instances,
        definitions,
    }) = snapshot.results.pop()
    else {
        return Err(malformed());
    };
    if instances.iter().any(|item| {
        item.definition >= definitions.len() || item.handle.path.last() != Some(&item.object.id)
    }) {
        return Err(malformed());
    }
    let instances = instances
        .into_iter()
        .map(|item| Placement {
            id: item.object.id,
            definition: item.definition,
            editable: item.object.editable,
            handle: (with_handles || item.handle.path.len() > 1).then_some(item.handle),
        })
        .collect();
    Ok(Report {
        instances,
        definitions,
    })
}

pub struct Inspect;
impl Extension for Inspect {
    type Arguments = Inspection;
    type State = bool;
    type Output = Report;
    const NAME: &'static str = "inspect";
    const DESCRIPTION: &'static str =
        "Report edge incidence, duplicate faces and internal walls per original mesh.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead];

    fn start(_: Context, args: Inspection) -> ExtensionResult<Self> {
        Ok(Next::read(
            vec![Step::InspectSkin {
                targets: args.targets,
            }],
            args.with_handles,
        ))
    }

    fn resume(_: Context, with_handles: bool, snapshot: Snapshot) -> ExtensionResult<Self> {
        Ok(Next::report(report(snapshot, with_handles)?))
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
        Ok(Next::read(vec![Step::InspectSkin { targets }], ()))
    }

    fn resume(context: Context, _: (), snapshot: Snapshot) -> ExtensionResult<Self> {
        let report = report(snapshot, false)?;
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

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Linked {
    handle: MeshHandle,
    /// Original local index on the observed definition.
    element: formo_plugin_api::Element,
    /// Translation along the definition's X, Y and Z, in millimetres.
    delta_mm: [f64; 3],
    #[serde(default)]
    scope: Option<formo_plugin_api::ComponentScope>,
}

pub struct MoveElement;

impl formo_plugin_api::Command for MoveElement {
    type Arguments = Linked;
    const NAME: &'static str = "move_element";
    const DESCRIPTION: &'static str =
        "Translate a vertex, an edge or all loops of a face in local mm. Preserve incident surfaces and check the full sweep.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead, Capability::ModelWrite];

    fn plan(args: Linked) -> Result<formo_plugin_api::Recipe, Failure> {
        topology_recipe(
            args.handle,
            args.scope,
            formo_plugin_api::TopologyEdit::MoveElement {
                element: args.element,
                delta: args.delta_mm,
            },
        )
    }
}

fn topology_recipe(
    handle: MeshHandle,
    scope: Option<formo_plugin_api::ComponentScope>,
    edit: formo_plugin_api::TopologyEdit,
) -> Result<formo_plugin_api::Recipe, Failure> {
    Ok(formo_plugin_api::Recipe {
        unit: formo_plugin_api::Unit::Mm,
        steps: vec![Step::EditTopology {
            target: handle.target()?,
            expected: Some(handle),
            scope,
            edit,
        }],
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Loops {
    handle: MeshHandle,
    /// Optional observer position in the definition's local millimetres.
    #[serde(default)]
    eye_mm: Option<[f64; 3]>,
    #[serde(default)]
    scope: Option<formo_plugin_api::ComponentScope>,
}

pub struct FillLoops;

impl formo_plugin_api::Command for FillLoops {
    type Arguments = Loops;
    const NAME: &'static str = "fill_loops";
    const DESCRIPTION: &'static str =
        "Form a planar face from closed wire loops. Keep the original edges and any holes.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead, Capability::ModelWrite];

    fn plan(args: Loops) -> Result<formo_plugin_api::Recipe, Failure> {
        topology_recipe(
            args.handle,
            args.scope,
            formo_plugin_api::TopologyEdit::FillLoops { eye: args.eye_mm },
        )
    }
}

formo_plugin_api::export_plugin!(
    "formo.solid",
    recipes = [MoveElement, FillLoops],
    extensions = [
        Inspect,
        Fill,
        Align,
        Attributes,
        Divide,
        ResizeOpening,
        MovePartition,
        Inset,
        Pull
    ]
);
