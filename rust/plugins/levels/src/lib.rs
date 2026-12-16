// SPDX-License-Identifier: GPL-3.0-or-later
//! Place an existing component at named levels. Retain the input schedule
//! with the document and let the host publish both in one transaction.
use formo_plugin_api::{Capability, Command, Entry, Failure, Recipe, Step, Target, Unit};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

const PLUGIN: &str = "formo.levels";
const ENTRIES: &[Entry] = &[Entry::Workbench, Entry::Cli, Entry::Mcp];

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Level {
    name: String,
    elevation_mm: f64,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Schedule {
    source_id: String,
    #[serde(default)]
    anchor_mm: [f64; 2],
    #[schemars(length(min = 1, max = 128))]
    levels: Vec<Level>,
}

struct Place;
impl Command for Place {
    type Arguments = Schedule;
    const NAME: &'static str = "place";
    const DESCRIPTION: &'static str =
        "Place a component at named elevations and store this schedule together.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = &[
        Capability::ModelRead,
        Capability::ModelWrite,
        Capability::ResourceWrite,
        Capability::DocumentData,
    ];

    fn plan(args: Schedule) -> Result<Recipe, Failure> {
        if !(1..=128).contains(&args.levels.len())
            || args
                .levels
                .windows(2)
                .any(|v| v[0].elevation_mm >= v[1].elevation_mm)
        {
            return Err(Failure::new(
                "levels",
                "Use 1 to 128 levels in increasing elevation order.",
            ));
        }
        let value = serde_json::to_value(&args)
            .map_err(|_| Failure::new("levels", "Invalid level schedule."))?;
        let [x, y] = args.anchor_mm;
        let (origins, names) = args
            .levels
            .into_iter()
            .map(|level| ([x, y, level.elevation_mm], level.name))
            .unzip();
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![
                Step::SetDocumentData {
                    plugin: PLUGIN.into(),
                    value,
                },
                Step::PlaceInstances {
                    target: Target::Id { id: args.source_id },
                    origins: Some(origins),
                    grid: None,
                    names: Some(names),
                    first_as: None,
                    last_as: None,
                },
            ],
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NoArguments {}

struct Read;
impl Command for Read {
    type Arguments = NoArguments;
    const NAME: &'static str = "read";
    const DESCRIPTION: &'static str =
        "Read the last stored level schedule without editing the model.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead, Capability::DocumentData];

    fn plan(_: NoArguments) -> Result<Recipe, Failure> {
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![Step::GetDocumentData {
                plugin: PLUGIN.into(),
            }],
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct LayerNames {
    #[schemars(length(min = 1, max = 64))]
    names: Vec<String>,
}

/// Freeze reviewed levels together. This guest never reveals or unlocks one.
struct LockLayers;
impl Command for LockLayers {
    type Arguments = LayerNames;
    const NAME: &'static str = "lock_layers";
    const DESCRIPTION: &'static str =
        "Lock the named level layers together, preserving visibility.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = &[
        Capability::ModelRead,
        Capability::ModelWrite,
        Capability::ResourceWrite,
    ];

    fn plan(args: LayerNames) -> Result<Recipe, Failure> {
        if !(1..=64).contains(&args.names.len()) {
            return Err(Failure::new("levels", "Choose 1 to 64 layer names."));
        }
        let mut steps: Vec<_> = args
            .names
            .into_iter()
            .map(|name| Step::SetLayerState {
                name,
                locked: Some(true),
                visible: None,
            })
            .collect();
        steps.push(Step::Layers {
            offset: 0,
            limit: 64,
        });
        Ok(Recipe {
            unit: Unit::Mm,
            steps,
        })
    }
}

formo_plugin_api::export_plugin!("formo.levels", Place, Read, LockLayers);
