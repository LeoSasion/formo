// SPDX-License-Identifier: GPL-3.0-or-later
//! Resolve the original face under a world ray on the chosen occurrence.
//! The same local edit handles sloped profiles, bands and opening caps.
use super::ENTRIES;
use formo_plugin_api::{
    Action, Capability, ComponentScope, Context, Entry, Extension, ExtensionResult, Failure,
    MeshHandle, ModelRay, Next, Outcome, PreviewTargets, Snapshot, Step, SurfaceHit, TopologyEdit,
    Unit,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Pick {
    handle: MeshHandle,
    /// World origin and optional maximum distance in mm.
    ray_mm: ModelRay,
    /// Signed distance along the pull axis in mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    distance_mm: Option<f64>,
    /// Original neighboring face on this exact handle. Match its level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    level_face: Option<usize>,
    /// Use the verified opposing surface instead of a numeric distance.
    #[serde(default)]
    through: bool,
    #[serde(default)]
    keep_base: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scope: Option<ComponentScope>,
}

#[derive(Serialize, Deserialize)]
pub enum State {
    Ray(Pick),
    Interior(Pick, SurfaceHit),
}

#[derive(Serialize, JsonSchema)]
pub struct Location {
    source_revision: String,
    face: usize,
    point_m: [f64; 3],
    /// Geometric normal at the pick.
    normal: [f64; 3],
    /// Positive movement in world coordinates, recovered from the supporting seam.
    axis: [f64; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    stop: Option<formo_plugin_api::PullStop>,
    #[serde(skip_serializing_if = "Option::is_none")]
    level: Option<formo_plugin_api::PullLevel>,
}

pub struct Pull;
impl Extension for Pull {
    type Arguments = Pick;
    type State = State;
    type Output = Location;
    const NAME: &'static str = "pull";
    const DESCRIPTION: &'static str = "Pull the first unambiguous face under a ray on one occurrence. Supply distance_mm, level_face, or through=true for a connected opposing face.";
    const ENTRIES: &'static [Entry] = ENTRIES;
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead, Capability::ModelWrite];

    fn start(_: Context, args: Pick) -> ExtensionResult<Self> {
        let references = [
            args.through,
            args.level_face.is_some(),
            args.distance_mm.is_some(),
        ];
        if references.into_iter().filter(|v| *v).count() != 1
            || args.keep_base && args.distance_mm.is_none()
        {
            return Err(Failure::new(
                "arguments",
                "Choose one distance, level face or through. Keep Base requires a distance.",
            ));
        }
        let mut ray = args.ray_mm.clone();
        ray.origin = ray.origin.map(|v| v * Unit::Mm.metres());
        ray.max_distance = ray.max_distance.map(|v| v * Unit::Mm.metres());
        let trace = Step::TraceRays {
            targets: PreviewTargets::Items(vec![args.handle.target()?]),
            rays: vec![ray],
            limit: 2,
            with_handles: true,
        };
        Ok(Next::read(vec![trace], State::Ray(args)))
    }

    fn resume(ctx: Context, state: State, snapshot: Snapshot) -> ExtensionResult<Self> {
        let ambiguous = || {
            Failure::new(
                "ambiguous",
                "Pick inside one face, away from seams and edges.",
            )
        };
        let (args, hit, axis, stop, level) = match state {
            State::Ray(args) => {
                let [Outcome::RayStacks { targets, items }] = snapshot.results.as_slice() else {
                    return Err(ambiguous());
                };
                let [row] = items.as_slice() else {
                    return Err(ambiguous());
                };
                // After a through-cut this ray may have no hits. Resolve
                // the occurrence first, including for an empty hit stack.
                let [target] = targets.as_slice() else {
                    return Err(ambiguous());
                };
                if target.mesh_handle().as_ref() != Some(&args.handle) {
                    return Err(Failure::new(
                        "conflict",
                        "Refresh the selected occurrence before pulling.",
                    ));
                }
                let hit = row.hits.first().ok_or_else(|| {
                    Failure::new("miss", "The ray missed the selected occurrence.")
                })?;
                if hit.target != 0 {
                    return Err(ambiguous());
                }
                if row
                    .hits
                    .get(1)
                    .is_some_and(|next| next.distance_m - hit.distance_m <= 0.0001)
                {
                    return Err(ambiguous());
                }
                // A grazing neighbor can be parallel to the ray. Check the
                // original edges, never internal triangulation diagonals.
                let boundary = Step::SnapPoints {
                    targets: PreviewTargets::Items(vec![args.handle.target()?]),
                    points: vec![hit.point],
                    feature: None,
                    tolerance: 0.0001,
                    include_hidden: true,
                    with_handles: false,
                };
                let reads = vec![
                    boundary,
                    Step::PullTarget {
                        target: args.handle.target()?,
                        face: hit.face,
                        axis_only: args.distance_mm.is_some(),
                        expected: Some(args.handle.clone()),
                    },
                ];
                return Ok(Next::read(reads, State::Interior(args, hit.clone())));
            }
            State::Interior(args, hit) => {
                let [Outcome::Snaps { items, .. }, Outcome::PullTarget {
                    handle,
                    face,
                    axis,
                    stop,
                    levels,
                }] = snapshot.results.as_slice()
                else {
                    return Err(ambiguous());
                };
                if *handle != args.handle
                    || *face != hit.face
                    || !matches!(items.as_slice(), [None])
                {
                    return Err(ambiguous());
                }
                if args.through && stop.is_none() {
                    return Err(Failure::new(
                        "pull_target",
                        "No clear opposing face for this panel.",
                    ));
                }
                let level = args
                    .level_face
                    .map(|face| {
                        levels
                            .iter()
                            .find(|p| p.face == face)
                            .copied()
                            .ok_or_else(|| {
                                Failure::new(
                                    "pull_target",
                                    "Choose an adjoining cap at another level.",
                                )
                            })
                    })
                    .transpose()?;
                (args, hit, *axis, *stop, level)
            }
        };
        let location = Location {
            source_revision: snapshot.revision,
            face: hit.face,
            point_m: hit.point,
            normal: hit.normal,
            axis,
            stop,
            level,
        };
        if ctx.action == Action::Query {
            return Ok(Next::report(location));
        }
        let edit = Step::EditTopology {
            target: args.handle.target()?,
            expected: Some(args.handle),
            scope: args.scope,
            edit: TopologyEdit::PullFace {
                face: hit.face,
                distance: match (args.distance_mm, level, stop) {
                    (Some(mm), None, _) => mm * Unit::Mm.metres(),
                    (None, Some(item), _) => item.distance_m,
                    (None, None, Some(end)) => -end.depth_m,
                    _ => return Err(ambiguous()),
                },
                keep_base: args.keep_base,
            },
        };
        Ok(Next::finish(location, vec![edit]))
    }
}
