// SPDX-License-Identifier: GPL-3.0-or-later
//! Topology references are scoped to one occurrence, its definition and an
//! observed version of that graph. A write also requires the document base.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One original mesh, bound to the observed revision and occurrence.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ElementSelection {
    pub id: String,
    pub expected: Option<MeshHandle>,
    pub elements: Vec<Element>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EdgeStyle {
    Hide,
    Soften,
    Restore,
}

mod division;
pub use division::BoundaryPair;

/// Incidence on the original graph. Indices are scoped by the matching
/// instance's MeshHandle and revision. This test cannot certify a solid.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[schemars(rename = "Diagnosis")]
pub struct SkinDiagnosis {
    /// Original totals include partitions and loose edges.
    pub faces: usize,
    pub edges: usize,
    pub loose: Vec<usize>,
    pub boundary: Vec<usize>,
    pub non_manifold: Vec<usize>,
    /// Exactly two uses of an edge in the same direction.
    pub same_direction: Vec<usize>,
    /// Repeated outer and hole vertex sets, excluding marked partitions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub duplicate_faces: Vec<usize>,
    /// Every boundary step has over two uses after removing duplicates.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub internal_walls: Vec<usize>,
    /// Faces explicitly excluded from the skin by the source model.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub partitions: Vec<usize>,
    /// A possible fill in local XY, subject to full geometry checks.
    pub xy_cycles: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MeshHandle {
    /// Root first, then all child UIDs. Never a renderer index.
    pub path: Vec<String>,
    /// Opaque identity of the observed definition, including shared state.
    pub owner: String,
    /// Fingerprint of the ordered graph and its most recent edit.
    pub stamp: String,
}

impl MeshHandle {
    /// Recover the occurrence address without dropping any ancestor. The
    /// host still checks the path, observed handle, revision and permissions.
    pub fn target(&self) -> Result<crate::Target, crate::Failure> {
        match self.path.as_slice() {
            [id] => Ok(crate::Target::Id { id: id.clone() }),
            [root_id, path @ ..] if path.len() <= 32 => Ok(crate::Target::Member {
                root_id: root_id.clone(),
                path: path.to_vec(),
            }),
            _ => Err(crate::Failure::new(
                "path",
                "Supply the observed occurrence path.",
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ElementKind {
    Vertex,
    Edge,
    Face,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Element {
    pub kind: ElementKind,
    pub index: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Relation {
    pub source: Element,
    /// Empty for removal. More than one candidate requires a choice.
    pub targets: Vec<usize>,
}

/// Editing a component requires an explicit choice. A nested occurrence
/// cannot grant permission to edit its definition.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ComponentScope {
    /// Detach one top-level occurrence or a component leaf under independent groups.
    Instance,
    /// Edit exactly this many writable top-level uses of one definition.
    Definition {
        #[schemars(range(min = 1, max = 8192))]
        expected: usize,
    },
}

/// Sparse correspondence between two versions of the same definition.
/// Entries absent from relations retain their ordinal. Counts are V, E, F.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TopologyChange {
    pub before: String,
    pub after: String,
    /// Digest of the destination graph, including ordered loops and edge flags.
    pub graph: String,
    pub input: [usize; 3],
    pub output: [usize; 3],
    pub relations: Vec<Relation>,
    /// Binding between the two observed owner IDs and the occurrence
    /// detached in this edit. Absent when the owner ID did not change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fork: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Resolution {
    Unique,
    Ambiguous,
    Removed,
    Stale,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub struct ElementMatch {
    pub source: Element,
    pub state: Resolution,
    pub targets: Vec<usize>,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VertexPosition {
    pub vertex: usize,
    /// Absolute local position in request units.
    pub point: [f64; 3],
}

/// An observed original edge and the directed fraction returned by snap_points.
/// Individual operations check the boundary role against the same mesh handle.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoundaryPoint {
    pub edge: usize,
    /// Fraction along this directed edge. Zero and one reuse existing vertices.
    #[schemars(range(min = 0., max = 1.))]
    pub parameter: f64,
}

impl BoundaryPoint {
    /// One occurrence, visible model edges, metres. A returned handle must
    /// still match the caller's original observation.
    pub fn snap_step(
        target: crate::Target,
        points: Vec<[f64; 3]>,
        feature: Option<crate::SnapFeature>,
    ) -> crate::Step {
        crate::Step::SnapPoints {
            targets: crate::PreviewTargets::Items(vec![target]),
            points,
            feature,
            tolerance: Self::TOLERANCE_M,
            include_hidden: false,
            with_handles: true,
        }
    }

    /// Resolve two observed points on the same occurrence in a single read.
    /// Different requested snap features need separate steps in that batch.
    /// Inputs, query tolerances and returned distances are in metres.
    pub fn snap_steps(
        target: crate::Target,
        ends: [([f64; 3], Option<crate::SnapFeature>); 2],
    ) -> Vec<crate::Step> {
        let snap = |points, feature| Self::snap_step(target.clone(), points, feature);
        let [(a, first), (b, second)] = ends;
        if first == second {
            vec![snap(vec![a, b], first)]
        } else {
            vec![snap(vec![a], first), snap(vec![b], second)]
        }
    }

    const TOLERANCE_M: f64 = 0.00005;

    /// Validate exactly N visible picks from a single read and placement.
    /// The host still checks the selected face or opening before editing.
    pub fn from_snaps<const N: usize>(
        outcomes: &[crate::Outcome],
    ) -> Result<(&MeshHandle, [Self; N]), crate::Failure> {
        let (handle, hits) = Self::snap_hits::<N>(outcomes)?;
        if hits.iter().any(|h| h.multiple_edges) {
            return Err(crate::Failure::new("snap", "Pick a single visible edge."));
        }
        Ok((handle, hits.map(Self::at)))
    }

    fn at(hit: &crate::SnapHit) -> Self {
        Self {
            edge: hit.edge,
            parameter: hit.parameter,
        }
    }

    // Validate the snapshot before selecting the role of each hit. Both
    // consumers must reject multiple edges unless resolving a proven vertex.
    fn snap_hits<const N: usize>(
        outcomes: &[crate::Outcome],
    ) -> Result<(&MeshHandle, [&crate::SnapHit; N]), crate::Failure> {
        let miss = || crate::Failure::new("snap", "Snap to visible edges of the same occurrence.");
        let mut owner = None;
        let mut ends = Vec::new();
        for outcome in outcomes {
            let crate::Outcome::Snaps { targets, items } = outcome else {
                return Err(miss());
            };
            let [handle] = targets.as_slice() else {
                return Err(miss());
            };
            if items.is_empty()
                || items.len() > N - ends.len()
                || owner.is_some_and(|old| old != handle)
            {
                return Err(miss());
            }
            owner = Some(handle);
            for hit in items {
                let hit = hit
                    .as_ref()
                    .filter(|hit| {
                        hit.target == Some(0)
                            && !hit.hidden
                            && (0.0..Self::TOLERANCE_M).contains(&hit.distance_m)
                            && (0.0..=1.0).contains(&hit.parameter)
                    })
                    .ok_or_else(miss)?;
                ends.push(hit);
            }
        }
        Ok((
            owner.ok_or_else(miss)?,
            ends.try_into().map_err(|_| miss())?,
        ))
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BevelMeasure {
    #[default]
    Radius,
    Offset,
    Width,
    Depth,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BevelPreset {
    Steps,
    Supports,
    Cornice,
    Crown,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum BevelShape {
    Preset(BevelPreset),
    Controls(Vec<(f64, f64, bool)>),
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BevelOptions {
    pub size: f64,
    pub segments: usize,
    #[serde(default)]
    pub measure: BevelMeasure,
    #[serde(default = "round_profile")]
    pub profile: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<BevelShape>,
    #[serde(default)]
    pub cut: bool,
}
fn round_profile() -> f64 {
    0.5
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TopologyEdit {
    /// Original edges or original vertices in a single occurrence.
    Bevel {
        elements: Vec<Element>,
        options: BevelOptions,
    },
    /// Trim a convex two-edge face corner to a circular arc. Distance is
    /// the setback along each original edge, in request units.
    RoundCorner {
        edges: [usize; 2],
        distance: f64,
        segments: usize,
    },
    /// Turn a radial face once around the axis of a complete, ordered
    /// regular circle in local coordinates. Do not repeat the first vertex.
    Revolve { face: usize, path: Vec<[f64; 3]> },
    /// Sweep one independent profile along ordered stations in local coordinates.
    /// A closed path returns to station zero without repeating its coordinates.
    FollowPath {
        face: usize,
        path: Vec<[f64; 3]>,
        #[serde(default)]
        closed: bool,
    },
    /// Requires an observed handle. Change only the hidden flag of original
    /// faces and edges, preserving edge softness, layers and paint.
    SetHidden {
        elements: Vec<Element>,
        hidden: bool,
    },
    /// Change only display flags on original edges. Restore clears both flags.
    StyleEdges { edges: Vec<usize>, style: EdgeStyle },
    /// Remove exactly these elements and dependent faces. For extraction,
    /// keep shared edges that still support an unselected face.
    EraseElements {
        elements: Vec<Element>,
        #[serde(default)]
        keep_shared: bool,
    },
    /// Workbench eyedropper. One checked definition-local placement per original face.
    PaintSample {
        material: String,
        /// A faded construction image needs a separate swatch at paint time.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reference_opacity: Option<u8>,
        back: bool,
        placements: Vec<(usize, [f64; 8])>,
    },
    /// Workbench only. Local U and V gradients per metre with offsets. Null restores tiling.
    PositionTexture {
        face: usize,
        back: bool,
        material: String,
        uvw: Option<[f64; 8]>,
    },
    /// Replace the listed edge and face records. An index alone clears that record.
    SetAttributes { attributes: super::MeshAttributes },
    /// Strictly between 0 and 1, measured along the ordered edge.
    SplitEdge { edge: usize, parameter: f64 },
    /// Append a local vertex to a single open chain in drawing order.
    ExtendPath { point: [f64; 3] },
    /// Join the tail to the first vertex and form one planar face. The
    /// optional observer and the up axis are in the definition's local frame.
    ClosePath {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        eye: Option<[f64; 3]>,
    },
    /// Form one planar face from an existing closed wire object. Inner
    /// loops must be holes. Preserve all original point and edge ordinals.
    FillLoops {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        eye: Option<[f64; 3]>,
    },
    /// Insert an interior diagonal between two existing outer-loop vertices.
    SplitFace { face: usize, vertices: [usize; 2] },
    /// Insert a chord, splitting up to two outer edges on the same input graph.
    CutFace {
        face: usize,
        ends: [BoundaryPoint; 2],
        /// Join visible loose wires along this chord in the same graph. Explicit
        /// construction does not infer intersections or alter other edges.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        join_crossings: bool,
    },
    /// One straight stroke across consecutive coplanar outer loops in
    /// drawing order. All indices refer to the input graph. Both picks
    /// and every shared seam are rechecked before the first face changes.
    CutAcross {
        #[schemars(length(min = 2, max = 64))]
        faces: Vec<usize>,
        ends: [BoundaryPoint; 2],
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        join_crossings: bool,
    },
    /// Divide a visible face with a simple closed path strictly within it.
    /// Local coordinates in request units, implicit last-to-first segment.
    /// Retain collinear user splits. The host supplies the outer winding.
    InsetLoop {
        face: usize,
        #[schemars(length(min = 3, max = 256))]
        points: Vec<[f64; 3]>,
        /// Connect only visible, loose edges on this face in the active graph.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        join_crossings: bool,
    },
    /// Partition a rectangular plate with a complete regular circle on a
    /// picked face. Ordered local stations, without repeating the first one.
    /// Its circular panel supports an exact through pull to the opposite face.
    InsetCircle {
        face: usize,
        #[schemars(length(min = 12, max = 256))]
        points: Vec<[f64; 3]>,
    },
    /// Split a planar face at two opposite local rectangle corners in request
    /// units. By default leave a clear margin on all four sides. Interactive
    /// drawing may join one side along a straight run of existing boundary
    /// edges. Reuse original collinear vertices where the chain continues.
    InsetRectangle {
        face: usize,
        corners: [[f64; 3]; 2],
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        join_boundary: bool,
    },
    /// Move both rims of one through aperture. Positive enlarges the
    /// opening on the selected side, negative reduces it. Measure in
    /// the support plane perpendicular to the edge. The endpoints
    /// follow their respective neighbors on both skins.
    MoveOpeningEdge { edge: usize, distance: f64 },
    /// Slide a straight coplanar divider, including its split points and
    /// continuous segments across junctions. Measure perpendicular to
    /// the seam. The dominant local component of positive travel is
    /// positive (ties in X, Y, Z order).
    MovePartitionEdge { edge: usize, distance: f64 },
    /// Partition one isolated planar face with a parallel loop. A positive
    /// distance is inward. A negative distance adds an exterior band.
    OffsetFace { face: usize, distance: f64 },
    /// Pull an explicit face bordered by free loops or complete, reversed
    /// coplanar seams. Check unrelated geometry throughout the sweep.
    /// On a solid block, push an inner panel inward in stages. Measure
    /// each step from its current position. Reaching the back opens a hole.
    /// Free faces keep their base. Attached panels do so with keep_base.
    PullFace {
        face: usize,
        distance: f64,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        keep_base: bool,
    },
    /// Remove a shared seam between two coplanar, consistently wound faces.
    MergeFaces { edge: usize },
    /// Reverse complete faces, including hole loops. Keep the first corner of each loop.
    ReverseFaces {
        #[schemars(length(min = 1, max = 8192))]
        faces: Vec<usize>,
    },
    /// Move a set of points together, then check every affected ring.
    MoveVertices {
        #[schemars(length(min = 1, max = 8192))]
        positions: Vec<VertexPosition>,
    },
    /// Translate one original vertex, both endpoints of an original edge or
    /// every loop of a face. Delta is local to the definition in request units.
    MoveElement { element: Element, delta: [f64; 3] },
    /// Move the vertex-connected component of an original hit, including
    /// all loops of each incident face. Never infer contact from positions.
    MoveConnected { element: Element, delta: [f64; 3] },
    /// Copy selected edges and faces inside one independent member or an
    /// explicitly scoped shared definition. Offsets are world displacement
    /// vectors in request units, all measured from the same original rows.
    CopyWithin {
        #[schemars(length(min = 1, max = 8192))]
        elements: Vec<Element>,
        #[schemars(length(min = 1, max = 129))]
        offsets: Vec<[f64; 3]>,
    },
    /// Rotate copies about a world axis through the picked pivot in request
    /// units. Each signed angle starts at the same observed selection.
    RotateWithin {
        #[schemars(length(min = 1, max = 8192))]
        elements: Vec<Element>,
        axis: crate::RotationAxis,
        pivot: [f64; 3],
        #[schemars(length(min = 1, max = 129))]
        degrees: Vec<f64>,
    },
    /// Rigidly turn isolated islands around a world-space pivot and axis.
    RotateElements {
        #[schemars(length(min = 1, max = 8192))]
        elements: Vec<Element>,
        axis: crate::RotationAxis,
        pivot: [f64; 3],
        degrees: f64,
    },
    /// Like RotateElements, with explicit permission to fold incident faces.
    /// Requires the original handle and checks the full angular sweep.
    RotateWithFolds {
        #[schemars(length(min = 1, max = 8192))]
        elements: Vec<Element>,
        axis: crate::RotationAxis,
        pivot: [f64; 3],
        degrees: f64,
    },
    /// Translate observed elements and partition incident faces that would
    /// otherwise warp. The original handle is required. Existing boundaries
    /// remain intact and split faces report all successors.
    MoveWithFolds {
        #[schemars(length(min = 1, max = 8192))]
        elements: Vec<Element>,
        delta: [f64; 3],
    },
    /// Translate the union of the selected original elements in one stroke.
    MoveElements {
        elements: Vec<Element>,
        delta: [f64; 3],
    },
}

/// One original oriented edge of a face. Ring zero is the exterior.
/// Corner is the start index, reversed is relative to the stored edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub struct EdgeUse {
    pub face: usize,
    pub ring: usize,
    pub corner: usize,
    pub edge: usize,
    pub reversed: bool,
}

impl super::MeshTopology {
    /// Return the reached face count (including the seed) and original faces
    /// to reverse. Keep the seed fixed. A branch with three or more incident
    /// faces stops propagation, or fails the entire query in strict mode.
    /// Conflicting directions always fail, even on open sheets.
    pub fn orient_faces(
        &self,
        seed: usize,
        reject_branches: bool,
    ) -> Result<(usize, Vec<usize>), super::Failure> {
        use super::Failure;
        if seed >= self.faces.len() {
            return Err(Failure::new("face", "Select a face in this definition."));
        }
        // One compact table instead of two heap vectors per edge and face.
        // An edge with a third incidence is marked as a branch. Only reject
        // branches reached from the selected seed in strict mode.
        #[derive(Clone, Copy)]
        enum Uses {
            Free,
            One((usize, bool)),
            Two((usize, bool), (usize, bool)),
            Branch,
        }
        let mut edges = vec![Uses::Free; self.edges.len()];
        let mut offsets = vec![0; self.faces.len() + 1];
        let mut links = Vec::with_capacity(2 * self.edges.len());
        self.visit_edges(|step| {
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
        let mut flips = vec![None; self.faces.len()];
        flips[seed] = Some(false);
        let mut stack = vec![(seed, false)];
        let mut connected = 0;
        while let Some((f, flip)) = stack.pop() {
            connected += 1;
            for &e in &links[offsets[f]..offsets[f + 1]] {
                let ((a, ad), (b, bd)) = match edges[e] {
                    Uses::One(_) => continue,
                    Uses::Branch if !reject_branches => continue,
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

    /// Visit original uses in face, ring and corner order. Return vertex
    /// degrees including free edges. Reject ambiguous or absent references.
    pub fn visit_edges(&self, mut visit: impl FnMut(EdgeUse)) -> Result<Vec<u32>, super::Failure> {
        let malformed = || {
            super::Failure::new(
                "topology",
                "The requested graph contains missing or ambiguous edge references.",
            )
        };
        let key = |a: usize, b: usize| [a.min(b), a.max(b)];
        let mut edges = std::collections::HashMap::with_capacity(self.edges.len());
        let mut degree = vec![0_u32; self.points.len()];
        for (i, &[a, b]) in self.edges.iter().enumerate() {
            if a == b || edges.insert(key(a, b), i).is_some() {
                return Err(malformed());
            }
            for v in [a, b] {
                *degree.get_mut(v).ok_or_else(malformed)? += 1;
            }
        }
        for (face, rings) in self.faces.iter().enumerate() {
            if rings.is_empty() {
                return Err(malformed());
            }
            for (ring, ids) in rings.iter().enumerate() {
                if ids.len() < 3 {
                    return Err(malformed());
                }
                for (corner, &a) in ids.iter().enumerate() {
                    let b = ids[(corner + 1) % ids.len()];
                    let &edge = edges.get(&key(a, b)).ok_or_else(malformed)?;
                    visit(EdgeUse {
                        face,
                        ring,
                        corner,
                        edge,
                        reversed: self.edges[edge][0] != a,
                    });
                }
            }
        }
        Ok(degree)
    }
}

#[cfg(test)]
mod face_orientation_tests {
    use super::super::MeshTopology;

    #[test]
    fn hole_rims_propagate_but_branches_stop_or_fail() {
        let mut mesh = MeshTopology {
            points: vec![[0.; 3]; 10],
            edges: vec![
                [0, 1],
                [2, 1],
                [2, 3],
                [0, 3],
                [4, 5],
                [5, 6],
                [7, 6],
                [7, 4],
                [4, 8],
                [5, 8],
                [4, 9],
                [5, 9],
            ],
            faces: vec![
                vec![vec![0, 1, 2, 3], vec![4, 5, 6, 7]],
                vec![vec![4, 5, 8]],
            ],
            ..Default::default()
        };
        assert_eq!(mesh.orient_faces(0, false).unwrap(), (2, vec![1]));
        assert_eq!(mesh.orient_faces(1, true).unwrap(), (2, vec![0]));
        mesh.faces.push(vec![vec![4, 5, 9]]);
        assert_eq!(mesh.orient_faces(0, false).unwrap(), (1, vec![]));
        assert_eq!(mesh.orient_faces(0, true).unwrap_err().code, "non_manifold");
        assert_eq!(mesh.orient_faces(3, false).unwrap_err().code, "face");
    }

    #[test]
    fn contradictory_winding_never_yields_a_partial_plan() {
        let mesh = MeshTopology {
            points: vec![[0.; 3]; 4],
            edges: vec![[0, 1], [1, 2], [2, 3], [3, 0], [1, 3], [2, 0]],
            faces: vec![vec![vec![0, 1, 2, 3]], vec![vec![0, 1, 3, 2]]],
            ..Default::default()
        };
        for strict in [true, false] {
            assert_eq!(
                mesh.orient_faces(0, strict).unwrap_err().code,
                "orientation"
            );
        }
    }
}

/// Geometry hint for one original face of one occurrence. The final pull
/// still checks visibility, edit rights, clearance and the current handle.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct PullStop {
    /// Face index on the same current definition.
    pub opposite: usize,
    /// Remaining distance in metres. Pull by its negative to reach the back.
    pub depth_m: f64,
    /// A boundary notch cannot stop part of the way through.
    pub through_only: bool,
}

/// Signed travel to an adjacent cap on the same recovered support.
/// This describes a reference plane. The edit must still check the sweep.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct PullLevel {
    /// Original face of the neighbor under the returned handle.
    pub face: usize,
    /// Signed metres along the positive pull axis, independent of input units.
    pub distance_m: f64,
}

/// One-hop original graph incidence. Sorted unique lists omit the seed.
/// Edge neighbors meet at a vertex. Face neighbors share an original edge.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub struct Neighborhood {
    pub source: Element,
    pub vertices: Vec<usize>,
    pub edges: Vec<usize>,
    pub faces: Vec<usize>,
    /// For a vertex, outgoing corners. For an edge, all face uses.
    /// For a face, all directed edges of all its loops.
    pub uses: Vec<EdgeUse>,
}
