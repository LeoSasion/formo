// SPDX-License-Identifier: GPL-3.0-or-later
//! World-plane intersections on the original graph. Every source index is
//! scoped to the handle at the same target position in the step result.
use super::Element;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SectionFill {
    Hatch,
    Cross,
    Solid,
    Layers,
    None,
}

/// Built-in section patterns shared by the layer panel and native FM.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HatchPattern {
    /// References Layer::pat in the current project.
    Pat,
    FromSection,
    Solid,
    Diagonal,
    DoubleDiagonal,
    DashedDiagonal,
    Crosshatch,
    Grid,
    Dots,
    Plus,
    Brick,
    BrickHeader,
    BrickOnEdge,
    BrickRowlock,
    BrickBond,
    BrickAuto,
    BrickCross,
    BrickOneHalf,
    BrickFlemish,
    BrickDutch,
    BrickHoneycomb,
    Block,
    AacBlock,
    HollowBrick,
    PerforatedBlock,
    ConcreteBrick,
    Steel,
    Aluminium,
    Bronze,
    Lead,
    Glass,
    Plastic,
    Mesh,
    FireBrick,
    Tile,
    RigidInsulation,
    Parquet,
    Hexagon,
    Crops,
    Water,
    Earth,
    Clay,
    Waterproofing,
    Plywood,
    Clt,
    Concrete,
    Reinforced,
    LeanConcrete,
    Sand,
    Fill,
    Gravel,
    RammedEarth,
    Plaster,
    Asphalt,
    Stone,
    Rock,
    Rubble,
    Cobblestone,
    Osb,
    Shrubs,
    Grass,
    Wetland,
    WoodBoards,
    WoodGrain,
    WoodOpen,
    WoodFlame,
    Acoustic,
    Tactile,
    Canopy,
    WoodEnd,
    ChequerPlate,
    RoofTile,
    Wood,
    WoodDiagonal,
    Herringbone,
    WoodHerringbone,
    Insulation,
    InsulationZigzag,
    WoodCross,
    Ashlar,
}

impl HatchPattern {
    /// Timber patterns eligible for a per-piece end-grain cross.
    pub fn timber(self) -> bool {
        use HatchPattern::*;
        matches!(
            self,
            Wood | WoodGrain | WoodOpen | WoodFlame | WoodDiagonal | WoodBoards
                | WoodEnd | Plywood | Osb | Clt | Parquet | WoodHerringbone
        )
    }

    /// Patterns made of pieces have a movable origin.
    pub fn can_offset(self) -> bool {
        self.is_brick()
            || matches!(
                self,
                Self::Grid | Self::Tile | Self::Parquet | Self::Clt | Self::FireBrick
                    | Self::Ashlar | Self::Stone | Self::RoofTile | Self::WoodBoards
                    | Self::WoodHerringbone | Self::Herringbone | Self::Cobblestone
                    | Self::Tactile | Self::ChequerPlate
            )
    }

    /// Ashlar uses fixed 800 × 400 mm courses without a brick-size editor.
    pub fn coursed(self) -> bool {
        self == Self::Ashlar || self.is_brick()
    }

    pub fn is_brick(self) -> bool {
        matches!(
            self,
            Self::Brick
                | Self::BrickHeader
                | Self::BrickOnEdge
                | Self::BrickRowlock
                | Self::BrickBond
                | Self::BrickAuto
                | Self::BrickCross
                | Self::BrickOneHalf
                | Self::BrickFlemish
                | Self::BrickDutch
                | Self::BrickHoneycomb
                | Self::Block
                | Self::AacBlock
                | Self::HollowBrick
                | Self::PerforatedBlock
                | Self::ConcreteBrick
        )
    }

    pub fn default_brick_size(self) -> BrickSize {
        match self {
            Self::Block => BrickSize::Common([390., 140., 190., 10.]),
            Self::AacBlock => BrickSize::Common([600., 150., 200., 3.]),
            Self::HollowBrick => BrickSize::Common([250., 120., 170., 10.]),
            Self::PerforatedBlock => BrickSize::Common([250., 120., 190., 10.]),
            Self::ConcreteBrick => BrickSize::Common([250., 120., 60., 10.]),
            _ => BrickSize::default(),
        }
    }

    pub fn cellular_brick(self) -> bool {
        matches!(
            self,
            Self::HollowBrick | Self::PerforatedBlock | Self::ConcreteBrick
        )
    }

    pub fn mixed_courses(self) -> bool {
        matches!(
            self,
            Self::BrickBond
                | Self::BrickCross
                | Self::BrickOneHalf
                | Self::BrickFlemish
                | Self::BrickDutch
                | Self::BrickHoneycomb
        )
    }

    /// Length along the course, depth across the wall, height, bed and head
    /// in mm. Rotating the brick does not exchange the mortar joints.
    pub fn brick_axes(self, size: BrickSize) -> Option<[f64; 5]> {
        let [l, w, h, bed, head] = size.dimensions();
        let [along, across, up] = match self {
            Self::Brick
            | Self::BrickBond
            | Self::BrickAuto
            | Self::BrickCross
            | Self::BrickOneHalf
            | Self::BrickFlemish
            | Self::BrickDutch
            | Self::BrickHoneycomb
            | Self::Block
            | Self::AacBlock
            | Self::HollowBrick
            | Self::PerforatedBlock
            | Self::ConcreteBrick => [l, w, h],
            Self::BrickHeader => [w, l, h],
            Self::Ashlar => return Some([790., 390., 390., 10., 10.]),
            Self::BrickOnEdge => [l, h, w],
            Self::BrickRowlock => [h, l, w],
            _ => return None,
        };
        Some([along, across, up, bed, head])
    }
}

/// Fixed normalized sRGB or a live reference to the owning layer.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HatchColor {
    Layer,
    #[serde(untagged)]
    Rgb([f64; 3]),
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum LayerColor {
    Rgb([f64; 3]),
    Rgba([f64; 4]),
}

impl LayerColor {
    pub fn rgba(self) -> [f64; 4] {
        match self {
            Self::Rgb([r, g, b]) => [r, g, b, 1.],
            Self::Rgba(v) => v,
        }
    }
}

/// Explicit masonry override. Omission follows the drawing scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum JointStyle {
    Single,
    Double,
    None,
}

/// Brick length, width, height and mortar joints, in real millimetres.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum BrickSize {
    Common([f64; 4]),
    /// Bed joint first, then head joint.
    Separate([f64; 5]),
}

impl Default for BrickSize {
    fn default() -> Self {
        Self::Common([215., 102.5, 65., 10.])
    }
}

impl BrickSize {
    pub fn dimensions(self) -> [f64; 5] {
        match self {
            Self::Common([l, w, h, joint]) => [l, w, h, joint, joint],
            Self::Separate(values) => values,
        }
    }

    pub fn checked([l, w, h, bed, head]: [f64; 5]) -> Option<Self> {
        if !(60.0..=600.).contains(&l)
            || !(30.0..=400.).contains(&w)
            || w > l
            || !(20.0..=400.).contains(&h)
            || !(0.0..=40.).contains(&bed)
            || !(0.0..=40.).contains(&head)
        {
            return None;
        }
        Some(if bed == head {
            Self::Common([l, w, h, bed])
        } else {
            Self::Separate([l, w, h, bed, head])
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LayerHatch {
    /// Explicit paper or model sizing. None preserves native default spacing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_paper: Option<bool>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cross: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brick_mm: Option<BrickSize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joints: Option<JointStyle>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mortar: bool,
    /// Translation of the pattern origin in the section frame, in real mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_mm: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ink: Option<HatchColor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ground: Option<HatchColor>,
    pub pattern: HatchPattern,
    #[serde(default)]
    pub angle: f64,
    #[serde(default = "unit_scale")]
    pub scale: f64,
}

impl LayerHatch {
    /// Radius as a fraction of the fitted section band thickness.
    pub fn batt_radius(self) -> f64 {
        (0.22 * self.scale.clamp(0.2, 5.)).min(0.45)
    }
}

fn unit_scale() -> f64 {
    1.0
}

/// Editor-only persistent viewport cuts, independent of topology slicing.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SectionEdit {
    Place {
        plane: CutPlane,
    },
    Box {
        lo: [f64; 3],
        hi: [f64; 3],
    },
    Face {
        id: u64,
        face: usize,
        value: f64,
    },
    Reverse {
        id: u64,
    },
    Offset {
        id: u64,
        distance: f64,
    },
    /// Move the original plane marker in world coordinates, including in-plane motion.
    Translate {
        id: u64,
        delta: [f64; 3],
    },
    Rotate {
        id: u64,
        pivot: [f64; 3],
        axis: super::RotationAxis,
        degrees: f64,
    },
    RenameBox {
        id: u64,
        name: String,
    },
    Activate {
        id: u64,
        active: bool,
    },
    Frame {
        id: u64,
        shown: bool,
    },
    /// Assign an existing plane to a writable layer, optionally creating it
    /// in this transaction. Section boxes are independent of layers.
    AssignLayer {
        id: u64,
        layer: String,
        create: bool,
    },
    Rename {
        id: u64,
        name: String,
        symbol: String,
    },
    Fill {
        id: u64,
        pattern: SectionFill,
    },
    /// Replace the cut's optional ink and hatch spacing. Spacing uses request units.
    /// Omitted values restore native defaults without changing the pattern.
    Appearance {
        id: u64,
        color: Option<[u8; 3]>,
        spacing: Option<f64>,
    },
    Remove {
        id: u64,
    },
}
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CutPlane {
    /// A world point in request units. Returned in metres.
    pub origin: [f64; 3],
    /// Nonzero world direction. Returned as a unit vector.
    pub normal: [f64; 3],
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct CutPoint {
    /// Original vertex in the tolerance band or a strict edge crossing.
    pub source: Element,
    pub point: [f64; 3],
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct CutSegment {
    /// An original in-plane edge or an interior chord of one face.
    pub source: Element,
    /// Directed indices in this cut's point table.
    pub endpoints: [usize; 2],
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct CutContour {
    /// Segment indices in travel order. Follow the stored directions.
    pub segments: Vec<usize>,
    pub length_m: f64,
    /// Oriented algebraic area projected onto the given plane.
    pub signed_area_m2: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct PlaneCut {
    pub points: Vec<CutPoint>,
    pub segments: Vec<CutSegment>,
    pub coplanar_faces: Vec<usize>,
    /// No interior chords inferred for these faces.
    pub ambiguous_faces: Vec<usize>,
    /// Only when every point belongs to one directed, closed chord loop.
    /// This is a graph test. It does not assert solidity or simplicity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contours: Option<Vec<CutContour>>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct PlaneSection {
    pub plane: CutPlane,
    /// One row per occurrence, including empty intersections.
    pub cuts: Vec<PlaneCut>,
}

/// The computation and resource limits are identical for both response forms.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlaneOutput {
    #[default]
    Graph,
    Measures,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct ContourMeasure {
    pub segments: usize,
    pub length_m: f64,
    pub signed_area_m2: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct CutMeasures {
    pub points: usize,
    pub segments: usize,
    pub coplanar_faces: usize,
    pub ambiguous_faces: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contours: Option<Vec<ContourMeasure>>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct PlaneMeasures {
    pub plane: CutPlane,
    pub cuts: Vec<CutMeasures>,
}

impl From<PlaneSection> for PlaneMeasures {
    fn from(value: PlaneSection) -> Self {
        let cuts = value
            .cuts
            .into_iter()
            .map(|cut| CutMeasures {
                points: cut.points.len(),
                segments: cut.segments.len(),
                coplanar_faces: cut.coplanar_faces.len(),
                ambiguous_faces: cut.ambiguous_faces.len(),
                contours: cut.contours.map(|loops| {
                    loops
                        .into_iter()
                        .map(|c| ContourMeasure {
                            segments: c.segments.len(),
                            length_m: c.length_m,
                            signed_area_m2: c.signed_area_m2,
                        })
                        .collect()
                }),
            })
            .collect();
        Self {
            plane: value.plane,
            cuts,
        }
    }
}
