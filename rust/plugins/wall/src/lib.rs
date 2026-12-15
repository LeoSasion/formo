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

formo_plugin_api::export_plugin!("formo.example", Wall, InspectNamed);
