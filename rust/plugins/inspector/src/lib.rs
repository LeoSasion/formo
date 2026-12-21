// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only inspection recipes. Dimensions, topology and contact are
//! evaluated against the authoritative model by the shared command engine.
use formo_plugin_api::{
    Capability, ClearanceTargets, Command, Entry, Failure, PreviewTargets, PreviewView, Recipe,
    Step, Target, Unit,
};
use schemars::JsonSchema;
use serde::Deserialize;
use std::collections::BTreeSet;

const ENTRIES: &[Entry] = &[Entry::Workbench, Entry::Cli, Entry::Mcp];
const READ: &[Capability] = &[Capability::ModelRead];

fn check(ids: &[String], reference: Option<&String>) -> Result<(), Failure> {
    let maximum = if reference.is_some() { 32 } else { 64 };
    if ids.is_empty() || ids.len() > maximum {
        return Err(Failure::new(
            "limit",
            "Check 1 to 64 solids or 1 to 32 pairs per request.",
        ));
    }
    let mut seen = BTreeSet::new();
    for id in ids.iter().chain(reference) {
        if id.trim().is_empty() || id.len() > 256 || !seen.insert(id.as_str()) {
            return Err(Failure::new(
                "plugin_arguments",
                "Use distinct, nonempty object IDs up to 256 bytes.",
            ));
        }
    }
    Ok(())
}

#[derive(Deserialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
enum Address {
    Id(String),
    Member {
        root_id: String,
        #[schemars(length(min = 1, max = 32))]
        path: Vec<String>,
    },
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Objects {
    /// Top-level IDs or read-only leaf addresses in the order to inspect.
    #[schemars(length(min = 1, max = 64))]
    ids: Vec<Address>,
    /// Include counts and world bounds immediately before each topology result.
    #[serde(default)]
    include_bounds: bool,
}

pub struct Solids;

impl Command for Solids {
    type Arguments = Objects;
    const NAME: &'static str = "solids";
    const DESCRIPTION: &'static str =
        "Check topology, area and available volume for each object. Open geometry is allowed.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = READ;

    fn plan(args: Objects) -> Result<Recipe, Failure> {
        let keys: Vec<_> = args
            .ids
            .iter()
            .map(|address| match address {
                Address::Id(id) => id.clone(),
                Address::Member { path, .. } => path.last().cloned().unwrap_or_default(),
            })
            .collect();
        check(&keys, None)?;
        let mut steps = Vec::new();
        for address in args.ids {
            let target = match address {
                Address::Id(id) => Target::Id { id },
                Address::Member { root_id, path } => Target::Member { root_id, path },
            };
            if args.include_bounds {
                steps.push(Step::Measure {
                    target: target.clone(),
                });
            }
            steps.push(Step::Inspect { target });
        }
        Ok(Recipe {
            unit: Unit::M,
            steps,
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Pairs {
    /// Compare this closed solid to each of the others.
    reference: String,
    #[schemars(length(min = 1, max = 32))]
    others: Vec<String>,
}

pub struct Gaps;

impl Command for Gaps {
    type Arguments = Pairs;
    const NAME: &'static str = "gaps";
    const DESCRIPTION: &'static str =
        "Measure gaps in metres and estimate contact with one reference solid, in input order.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = READ;

    fn plan(args: Pairs) -> Result<Recipe, Failure> {
        check(&args.others, Some(&args.reference))?;
        let reference = Target::Id { id: args.reference };
        let steps = args
            .others
            .into_iter()
            .map(|id| Step::Clearance {
                a: reference.clone(),
                b: Target::Id { id },
            })
            .collect();
        Ok(Recipe {
            unit: Unit::M,
            steps,
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DependencyArgs {
    #[schemars(length(min = 1, max = 64))]
    targets: Vec<Target>,
}

pub struct Dependencies;
impl Command for Dependencies {
    type Arguments = DependencyArgs;
    const NAME: &'static str = "dependencies";
    const DESCRIPTION: &'static str = "Collect event keys for selected paths and their subtrees. Pass affected to the changes filter from this revision. Refresh after a match.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = READ;
    fn plan(args: DependencyArgs) -> Result<Recipe, Failure> {
        Ok(Recipe {
            unit: Unit::M,
            steps: vec![Step::ReadDependencies {
                targets: args.targets,
            }],
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Cursor {
    /// Last revision applied by this reader. This is not the optional current base.
    since: String,
    #[serde(default)]
    filter: Option<Box<formo_plugin_api::EventFilter>>,
    #[serde(default = "formo_plugin_api::event_page_size")]
    #[schemars(range(min = 1, max = 64))]
    limit: usize,
}

pub struct Changes;

impl Command for Changes {
    type Arguments = Cursor;
    const NAME: &'static str = "changes";
    const DESCRIPTION: &'static str =
        "Read committed changes after a known revision. Refresh on resync_required.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = READ;

    fn plan(args: Cursor) -> Result<Recipe, Failure> {
        Ok(Recipe {
            unit: Unit::M,
            steps: vec![Step::ChangesSince {
                since: args.since,
                filter: args.filter,
                limit: args.limit,
            }],
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
#[schemars(extend("type" = "object"))]
pub enum Selection {
    Objects {
        /// Between 1 and 64 distinct items, or a filter with an exact expected count.
        /// For spatial filters, enter coordinates in millimetres.
        targets: PreviewTargets,
        #[serde(default)]
        view: PreviewView,
        #[serde(default = "formo_plugin_api::render_size")]
        #[schemars(range(min = 128, max = 512))]
        size: usize,
    },
    Tree {
        /// The whole assembly or one member, including its descendants.
        assembly: Target,
        #[serde(default)]
        view: PreviewView,
        #[serde(default = "formo_plugin_api::render_size")]
        #[schemars(range(min = 128, max = 512))]
        size: usize,
    },
}

pub struct Preview;

impl Command for Preview {
    type Arguments = Selection;
    const NAME: &'static str = "preview";
    const DESCRIPTION: &'static str =
        "Preview 1 to 64 placements (targets) or one whole group (assembly) in one PNG. Choose quad, front, back, left, right, top or iso. Filters use mm.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = READ;

    fn plan(args: Selection) -> Result<Recipe, Failure> {
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![match args {
                Selection::Objects {
                    targets,
                    view,
                    size,
                } => Step::RenderSelection {
                    targets,
                    view,
                    size,
                },
                Selection::Tree {
                    assembly,
                    view,
                    size,
                } => Step::RenderAssembly {
                    target: assembly,
                    view,
                    size,
                },
            }],
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClearanceSelection {
    /// 2 to 64 different solids. Enter spatial filter coordinates in mm.
    targets: ClearanceTargets,
    /// Include every pair at or below this distance in mm.
    #[schemars(range(min = 0))]
    max_gap: f64,
    #[serde(default)]
    offset: usize,
    #[serde(default = "formo_plugin_api::page_size")]
    #[schemars(range(min = 1, max = 100))]
    limit: usize,
}

pub struct Clearances;

impl Command for Clearances {
    type Arguments = ClearanceSelection;
    const NAME: &'static str = "clearances";
    const DESCRIPTION: &'static str =
        "Check all distinct solid pairs within max_gap (mm). Returns gaps in metres and approximate contacts, in selection order.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = READ;

    fn plan(args: ClearanceSelection) -> Result<Recipe, Failure> {
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![Step::CheckClearances {
                targets: args.targets,
                max_gap: args.max_gap,
                offset: args.offset,
                limit: args.limit,
            }],
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChildArgs {
    /// Top-level object ID, followed by direct child IDs in path order.
    id: String,
    #[serde(default)]
    #[schemars(length(max = 32))]
    path: Vec<String>,
    #[serde(default)]
    offset: usize,
    #[serde(default = "formo_plugin_api::page_size")]
    #[schemars(range(min = 1, max = 100))]
    limit: usize,
}

pub struct Children;

impl Command for Children {
    type Arguments = ChildArgs;
    const NAME: &'static str = "children";
    const DESCRIPTION: &'static str =
        "List direct child placements under a group path, including local and world frames in metres.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = READ;

    fn plan(args: ChildArgs) -> Result<Recipe, Failure> {
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![Step::ListChildren {
                target: Target::Id { id: args.id },
                path: args.path,
                offset: args.offset,
                limit: args.limit,
            }],
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EdgeArgs {
    /// Stable top-level ID, optionally followed by a path to a leaf.
    id: String,
    #[serde(default)]
    #[schemars(length(max = 32))]
    path: Vec<String>,
    #[serde(default)]
    offset: usize,
    #[serde(default = "formo_plugin_api::page_size")]
    #[schemars(range(min = 1, max = 100))]
    limit: usize,
}

pub struct Edges;

impl Command for Edges {
    type Arguments = EdgeArgs;
    const NAME: &'static str = "edges";
    const DESCRIPTION: &'static str =
        "Read one page of directed edge endpoints, chord lengths in metres and incident face counts.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = READ;

    fn plan(args: EdgeArgs) -> Result<Recipe, Failure> {
        check(std::slice::from_ref(&args.id), None)?;
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![Step::ListEdges {
                target: if args.path.is_empty() {
                    Target::Id { id: args.id }
                } else {
                    Target::Member {
                        root_id: args.id,
                        path: args.path,
                    }
                },
                offset: args.offset,
                limit: args.limit,
            }],
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BundleArgs {
    /// Complete .iglib bytes as standard padded base64. Never send a file path.
    #[schemars(length(max = 174764))]
    data_base64: String,
}

pub struct Bundle;

impl Command for Bundle {
    type Arguments = BundleArgs;
    const NAME: &'static str = "bundle";
    const DESCRIPTION: &'static str =
        "Inspect a portable FORMO resource bundle. Report dependency order and external references without installing it.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = READ;

    fn plan(args: BundleArgs) -> Result<Recipe, Failure> {
        Ok(Recipe {
            unit: Unit::M,
            steps: vec![Step::InspectResourceBundle {
                data_base64: args.data_base64,
            }],
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RaysArgs {
    /// One to 64 different placements, or an exact filtered selection.
    targets: PreviewTargets,
    /// World origins and optional upper distances in millimetres.
    #[schemars(length(min = 1, max = 256))]
    rays: Vec<formo_plugin_api::ModelRay>,
    /// Return occurrence paths and topology stamps for reuse with hit faces.
    #[serde(default)]
    with_handles: bool,
}

pub struct Rays;
impl Command for Rays {
    type Arguments = RaysArgs;
    const NAME: &'static str = "rays";
    const DESCRIPTION:&'static str="Find the first face hit by each world ray over the selected placements. Supply origins and maximum distances in mm.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = READ;

    fn plan(args: RaysArgs) -> Result<Recipe, Failure> {
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![Step::CastRays {
                targets: args.targets,
                rays: args.rays,
                with_handles: args.with_handles,
            }],
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TraceArgs {
    targets: PreviewTargets,
    #[schemars(length(min = 1, max = 256))]
    rays: Vec<formo_plugin_api::ModelRay>,
    #[serde(default = "formo_plugin_api::hits_per_ray")]
    #[schemars(range(min = 1, max = 64))]
    limit: usize,
    #[serde(default)]
    with_handles: bool,
}

pub struct Trace;
impl Command for Trace {
    type Arguments = TraceArgs;
    const NAME: &'static str = "trace";
    const DESCRIPTION:&'static str="Trace world rays through selected faces. Input in mm. Count distinct faces and return ordered hits with occurrence paths.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = READ;
    fn plan(args: TraceArgs) -> Result<Recipe, Failure> {
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![Step::TraceRays {
                targets: args.targets,
                rays: args.rays,
                limit: args.limit,
                with_handles: args.with_handles,
            }],
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FeatureArgs {
    targets: PreviewTargets,
    #[serde(default)]
    with_handles: bool,
}

pub struct Features;
impl Command for Features {
    type Arguments = FeatureArgs;
    const NAME: &'static str = "features";
    const DESCRIPTION: &'static str = "Estimate planes, cylinders and sampled thickness for selected occurrences in world metres. Fitted regions are not editable face IDs.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = READ;
    fn plan(args: FeatureArgs) -> Result<Recipe, Failure> {
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![Step::FeatureReports {
                targets: args.targets,
                with_handles: args.with_handles,
            }],
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NearestArgs {
    targets: PreviewTargets,
    #[schemars(length(min = 1, max = 256))]
    points: Vec<[f64; 3]>,
    #[schemars(range(min = 0))]
    max_distance: Option<f64>,
    #[serde(default)]
    with_handles: bool,
}

pub struct Nearest;
impl Command for Nearest {
    type Arguments = NearestArgs;
    const NAME: &'static str = "nearest";
    const DESCRIPTION:&'static str="Find closest points on original faces. World probes and optional maximum distance in mm. Reports ties and occurrence paths.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = READ;
    fn plan(args: NearestArgs) -> Result<Recipe, Failure> {
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![Step::NearestSurfaces {
                targets: args.targets,
                points: args.points,
                max_distance: args.max_distance,
                with_handles: args.with_handles,
            }],
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClassifyArgs {
    targets: PreviewTargets,
    #[schemars(length(min = 1, max = 256))]
    points: Vec<[f64; 3]>,
    #[schemars(range(min = 0))]
    tolerance: Option<f64>,
    #[serde(default)]
    with_handles: bool,
}

pub struct Classify;
impl Command for Classify {
    type Arguments = ClassifyArgs;
    const NAME: &'static str = "classify";
    const DESCRIPTION:&'static str="Classify world points against each solid as inside, outside, boundary or indeterminate. Input and boundary tolerance in mm.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = READ;
    fn plan(args: ClassifyArgs) -> Result<Recipe, Failure> {
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![Step::ClassifyPoints {
                targets: args.targets,
                points: args.points,
                tolerance: args.tolerance,
                with_handles: args.with_handles,
            }],
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IntersectionsArgs {
    targets: Option<PreviewTargets>,
    #[schemars(length(max = 64))]
    expected: Option<Vec<formo_plugin_api::MeshHandle>>,
    // A 256-pair plan with line coordinates exceeds the guest fuel cap.
    // The native command can still take 256 without the WASM round trip.
    #[schemars(length(min = 1, max = 128))]
    pairs: Vec<[formo_plugin_api::IntersectionOperand; 2]>,
}

pub struct Intersections;
impl Command for Intersections {
    type Arguments = IntersectionsArgs;
    const NAME: &'static str = "intersections";
    const DESCRIPTION: &'static str = "Intersect up to 128 pairs of original edges, faces, line segments and infinite lines. Guide coordinates in world mm. Report isolated, linear, coplanar or indeterminate results.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = READ;
    fn plan(args: Self::Arguments) -> Result<Recipe, Failure> {
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![Step::IntersectElements {
                targets: args.targets,
                expected: args.expected,
                pairs: args.pairs,
            }],
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SectionArgs {
    targets: PreviewTargets,
    #[schemars(length(min = 1, max = 16))]
    planes: Vec<formo_plugin_api::CutPlane>,
    #[serde(default)]
    output: formo_plugin_api::PlaneOutput,
    #[schemars(range(min = 0))]
    tolerance: Option<f64>,
}

pub struct Sections;
impl Command for Sections {
    type Arguments = SectionArgs;
    const NAME: &'static str = "sections";
    const DESCRIPTION: &'static str = "Intersect original geometry with world planes. Origins and tolerance in mm. Preserve edge and face references, holes and open sections.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = READ;
    fn plan(args: SectionArgs) -> Result<Recipe, Failure> {
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![Step::IntersectPlanes {
                targets: args.targets,
                planes: args.planes,
                output: args.output,
                tolerance: args.tolerance,
            }],
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AdjacencyArgs {
    target: Target,
    expected: Option<formo_plugin_api::MeshHandle>,
    #[schemars(length(min = 1, max = 256))]
    elements: Vec<formo_plugin_api::Element>,
    /// Read properties only on the selected elements and their neighborhood.
    #[serde(default)]
    with_attributes: bool,
    /// Include the local-to-world transform of this occurrence.
    #[serde(default)]
    with_placement: bool,
}

pub struct Adjacency;
impl Command for Adjacency {
    type Arguments = AdjacencyArgs;
    const NAME: &'static str = "adjacency";
    const DESCRIPTION:&'static str="Read original vertex, edge and face neighbors with directed loop uses. Pass the observed handle to reject stale references.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = READ;
    fn plan(args: AdjacencyArgs) -> Result<Recipe, Failure> {
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![Step::Adjacency {
                target: args.target,
                expected: args.expected,
                elements: args.elements,
                with_attributes: args.with_attributes,
                with_placement: args.with_placement,
            }],
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SnapArgs {
    /// One to 64 distinct placements or an exact filtered selection.
    targets: PreviewTargets,
    /// Probe positions in world millimetres.
    #[schemars(length(min = 1, max = 256))]
    points: Vec<[f64; 3]>,
    /// Inclusive maximum distance in millimetres.
    #[schemars(range(min = 0))]
    tolerance: f64,
    /// Omit to choose the closest feature of any kind.
    #[serde(default)]
    feature: Option<formo_plugin_api::SnapFeature>,
    #[serde(default)]
    include_hidden: bool,
    /// Return the original graph handle for each selected placement.
    #[serde(default)]
    with_handles: bool,
}

pub struct Snap;

impl Command for Snap {
    type Arguments = SnapArgs;
    const NAME: &'static str = "snap";
    const DESCRIPTION: &'static str =
        "Snap each world point in mm to the nearest vertex, midpoint or original segment within tolerance. Replies use metres.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = READ;

    fn plan(args: SnapArgs) -> Result<Recipe, Failure> {
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![Step::SnapPoints {
                targets: args.targets,
                points: args.points,
                tolerance: args.tolerance,
                feature: args.feature,
                include_hidden: args.include_hidden,
                with_handles: args.with_handles,
            }],
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
#[schemars(extend("type" = "object"))]
pub enum TotalsArgs {
    /// One to 8192 placements or an exact filter in millimetres.
    Selection {
        targets: formo_plugin_api::EditTargets,
    },
    /// The current assembly or floor, including all nested geometry.
    Tree { assembly: Target },
}

pub struct Totals;

impl Command for Totals {
    type Arguments = TotalsArgs;
    const NAME: &'static str = "totals";
    const DESCRIPTION: &'static str =
        "Sum a selection (targets) or a whole assembly (assembly) in SI units. Up to 64 oriented definitions. Any open geometry makes volume null.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = READ;

    fn plan(args: TotalsArgs) -> Result<Recipe, Failure> {
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![match args {
                TotalsArgs::Selection { targets } => Step::SummarizeObjects { targets },
                TotalsArgs::Tree { assembly } => Step::SummarizeAssembly { target: assembly },
            }],
        })
    }
}

formo_plugin_api::export_plugin!(
    "formo.inspect",
    prebuilt_recipes = [
        Solids,
        Gaps,
        Changes,
        Dependencies,
        Preview,
        Clearances,
        Children,
        Edges,
        Bundle,
        Rays,
        Trace,
        Nearest,
        Features,
        Sections,
        Intersections,
        Adjacency,
        Classify,
        Snap,
        Totals
    ]
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordered_measurement_and_topology_share_each_id() {
        let ids = (0..64).map(|i| Address::Id(format!("id{i}"))).collect();
        let recipe = Solids::plan(Objects {
            ids,
            include_bounds: true,
        })
        .unwrap();
        assert_eq!(recipe.steps.len(), 128);
        for (i, pair) in recipe.steps.as_chunks::<2>().0.iter().enumerate() {
            assert!(matches!(pair, [
                Step::Measure {target:Target::Id{id:a}},
                Step::Inspect {target:Target::Id{id:b}}
            ] if a==b && *a==format!("id{i}")));
        }
        for entry in ENTRIES {
            assert!(Solids::spec().permits(*entry, &recipe));
        }
    }

    #[test]
    fn reject_empty_repeated_or_excess_references() {
        let a = "a".to_string();
        for ids in [
            vec![],
            vec![a.clone(), a.clone()],
            vec![" ".into()],
            vec!["b".repeat(257)],
        ] {
            assert!(check(&ids, None).is_err());
        }
        assert!(check(std::slice::from_ref(&a), Some(&a)).is_err());
        let ids: Vec<_> = (1..=65).map(|i| i.to_string()).collect();
        assert!(check(&ids, None).is_err());
        assert!(check(&ids[..33], Some(&a)).is_err());
        let p = Gaps::plan(Pairs {
            reference: a,
            others: ids[..32].to_vec(),
        })
        .unwrap();
        assert_eq!(p.steps.len(), 32);
        assert!(Gaps::spec().permits(Entry::Mcp, &p));
    }
}
