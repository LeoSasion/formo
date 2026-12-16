// SPDX-License-Identifier: GPL-3.0-or-later
//! Place an existing component at named levels. Retain the input schedule
//! with the document and let the host publish both in one transaction.
use formo_plugin_api::{
    AssemblyPart, Capability, Command, Entry, Failure, PlacementGrid, Recipe, Step, Target, Unit,
};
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

fn validate_levels(levels: &[Level]) -> Result<(), Failure> {
    if !(1..=128).contains(&levels.len())
        || levels
            .windows(2)
            .any(|v| v[0].elevation_mm >= v[1].elevation_mm)
    {
        return Err(Failure::new(
            "levels",
            "Use 1 to 128 levels in increasing elevation order.",
        ));
    }
    Ok(())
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
        validate_levels(&args.levels)?;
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
struct Building {
    source_id: String,
    name: String,
    #[serde(default)]
    origin_mm: [f64; 3],
    /// Local positions in millimetres relative to each level.
    grid: PlacementGrid,
    #[schemars(length(min = 1, max = 128))]
    levels: Vec<Level>,
}

struct Assembly;
impl Command for Assembly {
    type Arguments = Building;
    const NAME: &'static str = "assembly";
    const DESCRIPTION: &'static str =
        "Create a building with one group per level and a shared component grid on each. Return bounds and the first page of levels (mm inputs).";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead, Capability::ModelWrite];

    fn plan(args: Building) -> Result<Recipe, Failure> {
        validate_levels(&args.levels)?;
        let children = args
            .levels
            .into_iter()
            .map(|level| AssemblyPart::Group {
                name: level.name,
                origin: [0., 0., level.elevation_mm],
                children: vec![AssemblyPart::PlaceInstances {
                    target: Target::Id {
                        id: args.source_id.clone(),
                    },
                    origins: None,
                    grid: Some(args.grid.clone()),
                    names: None,
                }],
            })
            .collect();
        let target = Target::Ref {
            alias: "building".into(),
        };
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![
                Step::PlaceAssembly {
                    alias: Some("building".into()),
                    name: args.name,
                    origin: args.origin_mm,
                    children,
                },
                Step::Measure {
                    target: target.clone(),
                },
                Step::ListChildren {
                    target,
                    path: Vec::new(),
                    offset: 0,
                    limit: formo_plugin_api::page_size(),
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

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct GridArgs {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    origin_mm: [f64; 3],
    /// Local x and y station coordinates in increasing order.
    #[schemars(length(min = 2, max = 512))]
    x_mm: Vec<f64>,
    #[schemars(length(min = 2, max = 512))]
    y_mm: Vec<f64>,
}

struct GridLines;

impl Command for GridLines {
    type Arguments = GridArgs;
    const NAME: &'static str = "grid_lines";
    const DESCRIPTION: &'static str =
        "Create an editable group of grid lines at increasing X and Y stations (mm). Crossings are not split.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead, Capability::ModelWrite];

    fn plan(args: GridArgs) -> Result<Recipe, Failure> {
        for stations in [&args.x_mm, &args.y_mm] {
            if !(2..=512).contains(&stations.len())
                || stations.iter().any(|x| !x.is_finite())
                || stations.windows(2).any(|v| v[1] <= v[0])
            {
                return Err(Failure::new(
                    "grid",
                    "Use 2 to 512 increasing stations per axis.",
                ));
            }
        }
        let xs = &args.x_mm;
        let ys = &args.y_mm;
        let (nx, ny) = (xs.len(), ys.len());
        // The grid has exactly four shared corners. Preserve the order of
        // the vertical lines, then horizontal lines. Crossings have no node.
        let mut points = Vec::with_capacity(2 * (nx + ny) - 4);
        let mut edges = Vec::with_capacity(nx + ny);
        for &x in xs {
            let i = points.len();
            points.extend([[x, ys[0], 0.], [x, ys[ny - 1], 0.]]);
            edges.push([i, i + 1]);
        }
        edges.push([0, 2 * (nx - 1)]);
        for &y in &ys[1..ny - 1] {
            let i = points.len();
            points.extend([[xs[0], y, 0.], [xs[nx - 1], y, 0.]]);
            edges.push([i, i + 1]);
        }
        edges.push([1, 2 * nx - 1]);
        let target = Target::Ref {
            alias: "grid".into(),
        };
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![
                Step::Linework {
                    alias: Some("grid".into()),
                    name: Some(args.name.unwrap_or_else(|| "Grid".into())),
                    origin: args.origin_mm,
                    points,
                    edges: Some(edges),
                },
                Step::Measure { target },
            ],
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct BundleInput {
    /// Complete .iglib content encoded as standard padded base64.
    #[schemars(length(max = 174764))]
    data_base64: String,
    #[serde(default)]
    conflict: formo_plugin_api::ResourceConflict,
}

struct Install;
impl Command for Install {
    type Arguments = BundleInput;
    const NAME: &'static str = "import_bundle";
    const DESCRIPTION: &'static str =
        "Import a portable library of formo.levels resources. Resolve conflicts and dependencies before publication.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = Place::PERMISSIONS;

    fn plan(args: BundleInput) -> Result<Recipe, Failure> {
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![Step::ImportResourceBundle {
                plugin: PLUGIN.into(),
                data_base64: args.data_base64,
                conflict: args.conflict,
            }],
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct BundleOutput {
    root: formo_plugin_api::ResourceRef,
}

struct Export;
impl Command for Export {
    type Arguments = BundleOutput;
    const NAME: &'static str = "export_bundle";
    const DESCRIPTION: &'static str =
        "Return one formo.levels resource with its dependencies in a portable .iglib.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = Read::PERMISSIONS;

    fn plan(args: BundleOutput) -> Result<Recipe, Failure> {
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![Step::ExportResourceBundle {
                plugin: PLUGIN.into(),
                root: args.root,
            }],
        })
    }
}

formo_plugin_api::export_plugin!(
    "formo.levels",
    Place,
    Assembly,
    Read,
    LockLayers,
    GridLines,
    Install,
    Export
);
