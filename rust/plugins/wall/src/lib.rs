// SPDX-License-Identifier: GPL-3.0-or-later
//! Example guest. The host owns the geometry, identities, permissions and history.
use formo_plugin_api::{
    BoundsFilter, BoundsRelation, Capability, Command, EditTargets, Entry, Failure, MirrorAxis,
    ObjectEdit, ObjectFilter, OriginFilter, Recipe, Step, Target, TopologyEdit, Unit,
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
    pub plane: Option<formo_plugin_api::WorkPlane>,
    #[serde(default)]
    pub origin_mm: [f64; 3],
    #[serde(default)]
    pub name: Option<String>,
}

pub struct Wall;

impl Command for Wall {
    type Arguments = Dimensions;
    const NAME: &'static str = "wall";
    const DESCRIPTION: &'static str =
        "Create and measure an isolated wall in millimetres, optionally on a work plane.";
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
                    plane: args.plane,
                    size: [args.length_mm, args.thickness_mm],
                    name: Some(args.name.unwrap_or_else(|| "Wall".into())),
                },
                Step::Extrude {
                    target: target.clone(),
                    height: args.height_mm,
                    reverse: false,
                },
                Step::Measure { target },
            ],
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GableArgs {
    pub length_mm: f64,
    pub thickness_mm: f64,
    /// Height of both eaves above the local base.
    pub eaves_mm: f64,
    /// Total height to the ridge, measured from the same base.
    pub ridge_mm: f64,
    /// Horizontal distance to the ridge from the left corner. Defaults to half the span.
    #[serde(default)]
    pub ridge_x_mm: Option<f64>,
    #[serde(default)]
    pub origin_mm: [f64; 3],
    #[serde(default)]
    pub name: Option<String>,
}

pub struct GableWall;

impl Command for GableWall {
    type Arguments = GableArgs;
    const NAME: &'static str = "gable_wall";
    const DESCRIPTION: &'static str =
        "Build and measure a gable end in XZ with positive thickness along Y, in millimetres.";
    const ENTRIES: &'static [Entry] = &[Entry::Workbench, Entry::Cli, Entry::Mcp];
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead, Capability::ModelWrite];

    fn plan(args: GableArgs) -> Result<Recipe, Failure> {
        let x = args.length_mm;
        let z = args.eaves_mm;
        let peak = args.ridge_x_mm.unwrap_or(0.5 * x);
        if !(z > 0. && args.ridge_mm > z && peak > 0. && peak < x && args.thickness_mm > 0.) {
            return Err(Failure::new(
                "gable",
                "Use positive dimensions and place the ridge above and between the eaves.",
            ));
        }
        let target = Target::Ref {
            alias: "gable".into(),
        };
        let edit = |edit| Step::EditTopology {
            target: target.clone(),
            expected: None,
            scope: None,
            edit,
        };
        // All corners are known. Submit one ordered path instead of
        // issuing a host call for each point. Its front faces -Y.
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![
                Step::Linework {
                    alias: Some("gable".into()),
                    name: args.name,
                    origin: args.origin_mm,
                    points: vec![
                        [0., 0., 0.],
                        [x, 0., 0.],
                        [x, 0., z],
                        [peak, 0., args.ridge_mm],
                        [0., 0., z],
                    ],
                    edges: None,
                },
                edit(TopologyEdit::ClosePath { eye: None }),
                edit(TopologyEdit::PullFace {
                    face: 0,
                    distance: -args.thickness_mm,
                    keep_base: false,
                }),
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
pub struct PerimeterArgs {
    /// Simple building footprint in local XY. Do not repeat the first corner.
    #[schemars(length(min = 3, max = 256))]
    pub vertices_mm: Vec<[f64; 2]>,
    #[serde(default)]
    pub origin_mm: [f64; 3],
    /// Positive on the inside of the outline, negative on the outside.
    pub offset_mm: f64,
    pub height_mm: f64,
    #[serde(default)]
    pub name: Option<String>,
}

pub struct PerimeterWalls;

impl Command for PerimeterWalls {
    type Arguments = PerimeterArgs;
    const NAME: &'static str = "perimeter_walls";
    const DESCRIPTION: &'static str =
        "Raise a perimeter band around a flat floor. Shared floor edges are non-manifold.";
    const ENTRIES: &'static [Entry] = &[Entry::Workbench, Entry::Cli, Entry::Mcp];
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead, Capability::ModelWrite];

    fn plan(args: PerimeterArgs) -> Result<Recipe, Failure> {
        let target = Target::Ref {
            alias: "room".into(),
        };
        let edit = |edit| Step::EditTopology {
            target: target.clone(),
            expected: None,
            scope: None,
            edit,
        };
        // The two face numbers are local to the fresh partition created
        // in this recipe. No index is retained across transactions.
        let band = usize::from(args.offset_mm < 0.);
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![
                Step::Polygon {
                    alias: Some("room".into()),
                    name: args.name,
                    origin: args.origin_mm,
                    vertices: args.vertices_mm,
                    holes: vec![],
                },
                edit(TopologyEdit::OffsetFace {
                    face: 0,
                    distance: args.offset_mm,
                }),
                edit(TopologyEdit::PullFace {
                    face: band,
                    distance: args.height_mm,
                    keep_base: false,
                }),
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
pub struct Named {
    pub name: String,
    /// Optional world placement origin in millimetres to disambiguate repeated names.
    #[serde(default)]
    pub origin_mm: Option<[f64; 3]>,
    /// Optional world bounds in millimetres. Uses the same closed intervals as the host.
    #[serde(default)]
    pub bounds_mm: Option<BoundsFilter>,
}

/// A read-only guest can inspect the current document without receiving it
/// or making a second command round trip to resolve a name.
pub struct InspectNamed;

impl Command for InspectNamed {
    type Arguments = Named;
    const NAME: &'static str = "inspect_named";
    const DESCRIPTION: &'static str =
        "Check one named group with optional world origin and bounds conditions.";
    const ENTRIES: &'static [Entry] = &[Entry::Workbench, Entry::Cli, Entry::Mcp];
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead];

    fn plan(args: Named) -> Result<Recipe, Failure> {
        let target = Target::Ref {
            alias: "item".into(),
        };
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![
                Step::FindObjects {
                    filter: ObjectFilter {
                        name: Some(args.name),
                        origin: args.origin_mm.map(OriginFilter::At),
                        bounds: args.bounds_mm.map(Box::new),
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
    /// Explicit coordinates. For larger regular arrays supply grid_mm instead.
    #[serde(default)]
    #[schemars(length(min = 1, max = 512))]
    pub origins_mm: Option<Vec<[f64; 3]>>,
    /// Regular arrays are expanded inside the modeling transaction.
    #[serde(default)]
    pub grid_mm: Option<formo_plugin_api::PlacementGrid>,
    /// Use a single shared-placement step and return an ordered range of IDs.
    #[serde(default)]
    pub compact: bool,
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
        if args.origins_mm.is_some() == args.grid_mm.is_some() {
            return Err(Failure::new(
                "placement",
                "Supply either origins_mm or grid_mm.",
            ));
        }
        let compact = args.compact || args.grid_mm.is_some();
        if compact && args.independent {
            return Err(Failure::new(
                "placement",
                "Compact placement uses one shared definition.",
            ));
        }
        let limit = if compact {
            512
        } else {
            (formo_plugin_api::MAX_STEPS - usize::from(args.promote))
                / if args.independent { 2 } else { 1 }
        };
        if args
            .origins_mm
            .as_ref()
            .is_some_and(|origins| !(1..=limit).contains(&origins.len()))
            || args.source_id.len() > 256
        {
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
        if compact {
            steps.push(Step::PlaceInstances {
                target,
                origins: args.origins_mm,
                grid: args.grid_mm,
                names: None,
                first_as: None,
                last_as: None,
            });
            return Ok(Recipe {
                unit: Unit::Mm,
                steps,
            });
        }
        for (index, origin) in args
            .origins_mm
            .expect("checked explicit origins")
            .into_iter()
            .enumerate()
        {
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
    /// Explicitly fill each plain closed wire group before extrusion.
    #[serde(default)]
    pub fill_first: bool,
    /// Pull toward local -Z without flipping the fixed face's paint.
    #[serde(default)]
    pub reverse: bool,
}

/// Build one typed transaction. Resolve profiles, validate geometry and
/// publish edits only inside the host's authoritative document.
pub struct ExtrudeProfiles;

impl Command for ExtrudeProfiles {
    type Arguments = Profiles;
    const NAME: &'static str = "extrude_profiles";
    const DESCRIPTION: &'static str =
        "Extrude 1 to 64 independent XY profiles, then measure and inspect. Set fill_first for plain closed wire groups.";
    const ENTRIES: &'static [Entry] = &[Entry::Workbench, Entry::Cli, Entry::Mcp];
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead, Capability::ModelWrite];

    fn plan(args: Profiles) -> Result<Recipe, Failure> {
        heights(
            args.ids,
            args.height_mm,
            Mode::Extrude {
                fill_first: args.fill_first,
                reverse: args.reverse,
            },
        )
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Heights {
    /// Distinct existing solid IDs in edit order.
    #[schemars(length(min = 1, max = 64))]
    pub ids: Vec<String>,
    /// Absolute height along the object's local +Z axis.
    pub height_mm: f64,
}

pub struct SetHeights;

impl Command for SetHeights {
    type Arguments = Heights;
    const NAME: &'static str = "set_heights";
    const DESCRIPTION: &'static str =
        "Set the local height of 1 to 64 independent boxes, extruded profiles or cylinders. Measure and inspect each edit.";
    const ENTRIES: &'static [Entry] = &[Entry::Workbench, Entry::Cli, Entry::Mcp];
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead, Capability::ModelWrite];

    fn plan(args: Heights) -> Result<Recipe, Failure> {
        heights(args.ids, args.height_mm, Mode::Resize)
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ComponentHeight {
    /// Any placement of the shared definition.
    pub source_id: String,
    /// Include the original placement.
    #[schemars(range(min = 1, max = formo_plugin_api::MAX_OBJECT_EDITS))]
    pub expected: usize,
    /// Absolute height along the definition's local positive Z.
    pub height_mm: f64,
}

pub struct SetComponentHeight;

impl Command for SetComponentHeight {
    type Arguments = ComponentHeight;
    const NAME: &'static str = "set_component_height";
    const DESCRIPTION: &'static str =
        "Change the local height in mm of ALL placements of one component. Require the exact placement count and write access to every placement.";
    const ENTRIES: &'static [Entry] = &[Entry::Workbench, Entry::Cli, Entry::Mcp];
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead, Capability::ModelWrite];

    fn plan(args: ComponentHeight) -> Result<Recipe, Failure> {
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![Step::SetComponentHeight {
                target: Target::Id { id: args.source_id },
                expected: args.expected,
                height: args.height_mm,
            }],
        })
    }
}

enum Mode {
    Extrude { fill_first: bool, reverse: bool },
    Resize,
}

fn heights(objects: Vec<String>, height: f64, mode: Mode) -> Result<Recipe, Failure> {
    if !(1..=64).contains(&objects.len()) {
        return Err(Failure::new("limit", "Select 1 to 64 objects."));
    }
    let mut ids = std::collections::BTreeSet::new();
    let fill = matches!(
        mode,
        Mode::Extrude {
            fill_first: true,
            ..
        }
    );
    let mut steps = Vec::with_capacity(objects.len() * if fill { 4 } else { 3 });
    for id in objects {
        if id.trim().is_empty() || id.len() > 256 || !ids.insert(id.clone()) {
            return Err(Failure::new(
                "plugin_arguments",
                "Use distinct, nonempty object IDs.",
            ));
        }
        let target = Target::Id { id };
        if fill {
            steps.push(Step::FillProfile {
                target: target.clone(),
            });
        }
        steps.push(match mode {
            Mode::Resize => Step::SetHeight {
                target: target.clone(),
                height,
            },
            Mode::Extrude { reverse, .. } => Step::Extrude {
                target: target.clone(),
                height,
                reverse,
            },
        });
        steps.push(Step::Measure {
            target: target.clone(),
        });
        steps.push(Step::Inspect { target });
    }
    Ok(Recipe {
        unit: Unit::Mm,
        steps,
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShiftArea {
    /// A supported member of the component family, inside or outside the area.
    pub source_id: String,
    /// When omitted, select by placement origins. Otherwise test the full bounds.
    #[serde(default)]
    pub bounds_relation: Option<BoundsRelation>,
    pub min_mm: [f64; 3],
    pub max_mm: [f64; 3],
    pub delta_mm: [f64; 3],
    #[schemars(range(min = 1, max = 8192))]
    pub expected: usize,
}

/// Keep selection and mutation together. Do not fetch IDs or model geometry
/// in the guest, where another edit could invalidate the selection.
pub struct ShiftInstances;

impl Command for ShiftInstances {
    type Arguments = ShiftArea;
    const NAME: &'static str = "shift_instances";
    const DESCRIPTION: &'static str =
        "Move an expected count by placement origin or measured bounds in a world-space box.";
    const ENTRIES: &'static [Entry] = &[Entry::Workbench, Entry::Cli, Entry::Mcp];
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead, Capability::ModelWrite];

    fn plan(args: ShiftArea) -> Result<Recipe, Failure> {
        let filter = ObjectFilter {
            instances_of: Some(Target::Id { id: args.source_id }),
            origin: args
                .bounds_relation
                .is_none()
                .then_some(OriginFilter::Within {
                    min: args.min_mm,
                    max: args.max_mm,
                }),
            bounds: args.bounds_relation.map(|relation| {
                Box::new(BoundsFilter {
                    min: args.min_mm,
                    max: args.max_mm,
                    relation,
                })
            }),
            ..Default::default()
        };
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![Step::EditObjects {
                targets: EditTargets::Matching {
                    filter,
                    expected: args.expected,
                },
                edit: ObjectEdit::Translate {
                    delta: args.delta_mm,
                },
            }],
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MirrorSelection {
    /// Explicit placement IDs, or a filter with the exact expected count.
    pub targets: EditTargets,
    /// Reflect the selected world coordinate, leaving the other axes fixed.
    pub axis: MirrorAxis,
    /// Constant world coordinate in mm. Defaults to the individual origins.
    #[serde(default)]
    pub at_mm: Option<f64>,
}

pub struct MirrorInstances;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TurnSelection {
    pub targets: EditTargets,
    pub axis: formo_plugin_api::RotationAxis,
    /// Signed decimal degrees about a coordinate axis or a directed world vector.
    #[schemars(range(min = i32::MIN, max = i32::MAX))]
    pub degrees: f64,
    /// World pivot in mm. Omit to turn each placement about its own origin.
    #[serde(default)]
    pub pivot_mm: Option<[f64; 3]>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScaleArguments {
    pub target: Target,
    /// Positive factors along the object's local X, Y and Z.
    pub factors: [f64; 3],
    /// Fixed point as fractions of the local bounds, 0 to 1.
    pub anchor: [f64; 3],
}

pub struct ScaleObject;

impl Command for ScaleObject {
    type Arguments = ScaleArguments;
    const NAME: &'static str = "scale";
    const DESCRIPTION: &'static str =
        "Scale an independent group from a local bounding box anchor.";
    const ENTRIES: &'static [Entry] = &[Entry::Workbench, Entry::Cli, Entry::Mcp];
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead, Capability::ModelWrite];

    fn plan(args: ScaleArguments) -> Result<Recipe, Failure> {
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![Step::Scale {
                target: args.target,
                factors: args.factors,
                anchor: args.anchor,
            }],
        })
    }
}

pub struct RotateInstances;

impl Command for RotateInstances {
    type Arguments = TurnSelection;
    const NAME: &'static str = "rotate_instances";
    const DESCRIPTION: &'static str =
        "Rotate selected placements by signed degrees about a world axis, keeping shared definitions.";
    const ENTRIES: &'static [Entry] = &[Entry::Workbench, Entry::Cli, Entry::Mcp];
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead, Capability::ModelWrite];

    fn plan(args: TurnSelection) -> Result<Recipe, Failure> {
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![Step::EditObjects {
                targets: args.targets,
                edit: ObjectEdit::Rotate {
                    axis: args.axis,
                    degrees: args.degrees,
                    pivot: args.pivot_mm,
                },
            }],
        })
    }
}

impl Command for MirrorInstances {
    type Arguments = MirrorSelection;
    const NAME: &'static str = "mirror_instances";
    const DESCRIPTION: &'static str =
        "Reflect selected placements across x, y or z = at_mm without changing the shared mesh.";
    const ENTRIES: &'static [Entry] = &[Entry::Workbench, Entry::Cli, Entry::Mcp];
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead, Capability::ModelWrite];

    fn plan(args: MirrorSelection) -> Result<Recipe, Failure> {
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![Step::EditObjects {
                targets: args.targets,
                edit: ObjectEdit::Mirror {
                    axis: args.axis,
                    at: args.at_mm,
                },
            }],
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Color {
    pub name: String,
    pub rgb: [u8; 3],
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Palette {
    #[schemars(length(min = 1, max = 64))]
    pub colors: Vec<Color>,
}

pub struct Recolor;

impl Command for Recolor {
    type Arguments = Palette;
    const NAME: &'static str = "recolor";
    const DESCRIPTION: &'static str =
        "Change existing solid RGB paints across the document in one transaction.";
    const ENTRIES: &'static [Entry] = &[Entry::Workbench, Entry::Cli, Entry::Mcp];
    const PERMISSIONS: &'static [Capability] = &[
        Capability::ModelRead,
        Capability::ModelWrite,
        Capability::ResourceWrite,
    ];

    fn plan(args: Palette) -> Result<Recipe, Failure> {
        if !(1..=64).contains(&args.colors.len()) {
            return Err(Failure::new("palette", "Supply 1 to 64 solid paints."));
        }
        Ok(Recipe {
            unit: Unit::Mm,
            steps: args
                .colors
                .into_iter()
                .map(|Color { name, rgb }| Step::SetMaterialColor { name, rgb })
                .collect(),
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StateAction {
    Hide,
    Show,
    Lock,
    Unlock,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ObjectStateArgs {
    /// Distinct placements or an exact filter with coordinates in mm.
    targets: EditTargets,
    operation: StateAction,
}

pub struct ObjectState;

impl Command for ObjectState {
    type Arguments = ObjectStateArgs;
    const NAME: &'static str = "object_state";
    const DESCRIPTION: &'static str =
        "Hide, show, lock or unlock selected objects. Each placement keeps its layer and shared geometry.";
    const ENTRIES: &'static [Entry] = &[Entry::Workbench, Entry::Cli, Entry::Mcp];
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead, Capability::ModelWrite];

    fn plan(args: ObjectStateArgs) -> Result<Recipe, Failure> {
        let edit = match args.operation {
            StateAction::Hide => ObjectEdit::SetHidden { hidden: true },
            StateAction::Show => ObjectEdit::SetHidden { hidden: false },
            StateAction::Lock => ObjectEdit::SetLocked { locked: true },
            StateAction::Unlock => ObjectEdit::SetLocked { locked: false },
        };
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![Step::EditObjects {
                targets: args.targets,
                edit,
            }],
        })
    }
}

formo_plugin_api::export_plugin!(
    "formo.example",
    Recolor,
    Wall,
    GableWall,
    PerimeterWalls,
    InspectNamed,
    PlaceInstances,
    ShiftInstances,
    MirrorInstances,
    RotateInstances,
    ScaleObject,
    ExtrudeProfiles,
    SetHeights,
    SetComponentHeight,
    ObjectState
);
