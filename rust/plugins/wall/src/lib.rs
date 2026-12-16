// SPDX-License-Identifier: GPL-3.0-or-later
//! Example guest. The host owns the geometry, identities, permissions and history.
use formo_plugin_api::{
    Capability, Command, Entry, Failure, ObjectFilter, Recipe, Step, Target, Unit,
};
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Dimensions {
    pub length_mm: f64,
    pub thickness_mm: f64,
    pub height_mm: f64,
    #[serde(default)]
    pub origin_mm: [f64; 3],
    #[serde(default)]
    pub name: Option<String>,
}

pub struct Wall;

impl Command for Wall {
    type Arguments = Dimensions;
    const NAME: &'static str = "wall";
    const DESCRIPTION: &'static str = "Create and measure an isolated wall along X in millimetres.";
    const ENTRIES: &'static [Entry] = &[Entry::Workbench, Entry::Cli, Entry::Mcp];
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead, Capability::ModelWrite];

    fn plan(args: Dimensions) -> Result<Recipe, Failure> {
        let target = Target::Ref {
            alias: "wall".into(),
        };
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![
                Step::Rectangle {
                    alias: Some("wall".into()),
                    origin: args.origin_mm,
                    size: [args.length_mm, args.thickness_mm],
                    name: Some(args.name.unwrap_or_else(|| "Wall".into())),
                },
                Step::Extrude {
                    target: target.clone(),
                    height: args.height_mm,
                },
                Step::Measure { target },
            ],
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Named {
    pub name: String,
}

/// A read-only guest can inspect the current document without receiving it
/// or making a second command round trip to resolve a name.
pub struct InspectNamed;

impl Command for InspectNamed {
    type Arguments = Named;
    const NAME: &'static str = "inspect_named";
    const DESCRIPTION: &'static str = "Measure and check one uniquely named top-level group.";
    const ENTRIES: &'static [Entry] = &[Entry::Workbench, Entry::Cli, Entry::Mcp];
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead];

    fn plan(args: Named) -> Result<Recipe, Failure> {
        let target = Target::Ref {
            alias: "item".into(),
        };
        Ok(Recipe {
            unit: Unit::M,
            steps: vec![
                Step::FindObjects {
                    filter: ObjectFilter {
                        name: Some(args.name),
                        ..Default::default()
                    },
                    alias: Some("item".into()),
                    offset: 0,
                    limit: 1,
                },
                Step::Measure {
                    target: target.clone(),
                },
                Step::Inspect { target },
            ],
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Placements {
    /// Stable placement ID. Use promote only for an independent group.
    pub source_id: String,
    #[schemars(length(min = 1, max = 256))]
    pub origins_mm: Vec<[f64; 3]>,
    /// Give each new placement its own component definition (up to 128 origins).
    #[serde(default)]
    pub independent: bool,
    /// Convert the source to a component before placement, in this same transaction.
    #[serde(default)]
    pub promote: bool,
}

pub struct PlaceInstances;

impl Command for PlaceInstances {
    type Arguments = Placements;
    const NAME: &'static str = "place_instances";
    const DESCRIPTION: &'static str =
        "Place an existing component at the given millimetre origins in one transaction.";
    const ENTRIES: &'static [Entry] = &[Entry::Workbench, Entry::Cli, Entry::Mcp];
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead, Capability::ModelWrite];

    fn plan(args: Placements) -> Result<Recipe, Failure> {
        let limit = (formo_plugin_api::MAX_STEPS - usize::from(args.promote))
            / if args.independent { 2 } else { 1 };
        if !(1..=limit).contains(&args.origins_mm.len()) || args.source_id.len() > 256 {
            return Err(Failure::new(
                "limit",
                &format!("Use one source ID and 1 to {limit} placements with these options."),
            ));
        }
        let target = Target::Id { id: args.source_id };
        let mut steps = Vec::new();
        if args.promote {
            steps.push(Step::MakeComponent {
                target: target.clone(),
            });
        }
        for (index, origin) in args.origins_mm.into_iter().enumerate() {
            let alias = args.independent.then(|| format!("copy{index}"));
            steps.push(Step::Instance {
                target: target.clone(),
                name: None,
                alias: alias.clone(),
                origin,
            });
            if let Some(alias) = alias {
                steps.push(Step::MakeUnique {
                    target: Target::Ref { alias },
                });
            }
        }
        Ok(Recipe {
            unit: Unit::Mm,
            steps,
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Profiles {
    /// Distinct existing profile IDs, in processing order.
    #[schemars(length(min = 1, max = 64))]
    pub ids: Vec<String>,
    pub height_mm: f64,
}

/// Build one typed transaction. Resolve profiles, validate geometry and
/// publish edits only inside the host's authoritative document.
pub struct ExtrudeProfiles;

impl Command for ExtrudeProfiles {
    type Arguments = Profiles;
    const NAME: &'static str = "extrude_profiles";
    const DESCRIPTION: &'static str =
        "Extrude one to 64 independent XY profiles, then measure and inspect each.";
    const ENTRIES: &'static [Entry] = &[Entry::Workbench, Entry::Cli, Entry::Mcp];
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead, Capability::ModelWrite];

    fn plan(args: Profiles) -> Result<Recipe, Failure> {
        if !(1..=64).contains(&args.ids.len()) {
            return Err(Failure::new("limit", "Select 1 to 64 profiles."));
        }
        let mut ids = std::collections::BTreeSet::new();
        let mut steps = Vec::with_capacity(args.ids.len() * 3);
        for id in args.ids {
            if id.trim().is_empty() || id.len() > 256 || !ids.insert(id.clone()) {
                return Err(Failure::new(
                    "plugin_arguments",
                    "Use distinct, nonempty profile IDs.",
                ));
            }
            let target = Target::Id { id };
            steps.extend([
                Step::Extrude {
                    target: target.clone(),
                    height: args.height_mm,
                },
                Step::Measure {
                    target: target.clone(),
                },
                Step::Inspect { target },
            ]);
        }
        Ok(Recipe {
            unit: Unit::Mm,
            steps,
        })
    }
}

formo_plugin_api::export_plugin!(
    "formo.example",
    Wall,
    InspectNamed,
    PlaceInstances,
    ExtrudeProfiles
);
