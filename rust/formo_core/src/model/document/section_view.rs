// SPDX-License-Identifier: GPL-3.0-or-later
//! Clip presentation primitives only. Original face and edge ordinals
//! remain available for modeling. Caps and ink never acquire an owner.
use super::{Definition, DrawingLimits, Placement, Result};
use crate::model::{
    cuts::{Section, Shape},
    fail,
};
use crate::section_clip::{
    clip_edge_chunk, clip_triangle_chunk, clip_triangles, distance, ClipRows, EPS,
};
use formo_api::{HatchPattern, LayerHatch, SectionFill};
use std::collections::HashMap;

type Point = [f32; 3];
type Plane = [f64; 4];
#[derive(Default, Clone)]
pub struct SectionVolume {
    planes: Vec<Plane>,
    fills: Vec<CapStyle>,
}
#[derive(Default)]
pub struct SectionMesh {
    pub faces: Vec<(usize, [Point; 3])>,
    pub caps: Vec<(SectionFill, [Point; 3])>,
    pub ink: Vec<[Point; 2]>,
    // Aligned with the surviving ink, empty for uniform default widths.
    ink_scales: Vec<f32>,
    /// Layer, section colour and presentation-only strokes, per cut island.
    pub pat_ink: Vec<(usize, Option<[u8; 3]>, Vec<[Point; 2]>)>,
    cap_runs: Vec<(std::ops::Range<usize>, CapStyle)>,
}

/// The visible courses in a mixed masonry cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BondView {
    Face,
    Plan,
    Upright,
}

#[derive(Clone, Copy, Debug)]
pub struct MasonryBond {
    pub view: BondView,
    pub half_bricks: u8,
    /// Length including head joint divided by width including head joint.
    pub ratio: f64,
    /// Header phase lost when rebasing UVs by whole stretcher lengths.
    pub header_phase: f64,
    /// Fitted block pitch along the course (up in a vertical cut) and real wall depth.
    pub block_mm: Option<[f32; 2]>,
}

/// An unpickable cut triangle. Layer indices address the current Drawing only.
pub struct SectionCap {
    pub pattern: SectionFill,
    pub points: [Point; 3],
    pub color: Option<[u8; 3]>,
    pub uv: Option<[[f32; 2]; 3]>,
    pub key: Option<HatchPattern>,
    /// Signed cell coordinates removed from the UVs of a seeded pattern.
    pub cell_origin: [i32; 2],
    /// Full joint widths as fractions of each brick repeat (before staggering).
    pub joint_widths: Option<[f32; 2]>,
    /// Count across a fitted wall. Zero for unconstrained pattern origins.
    pub wythes: u8,
    pub bond: Option<MasonryBond>,
    pub layer: Option<usize>,
}

#[derive(Clone, Copy)]
struct CapStyle {
    layer: Option<usize>,
    pattern: SectionFill,
    color: Option<[u8; 3]>,
    hatch: Option<(formo_api::Frame, [f64; 2])>,
    rotation: (f64, f64),
    offset: [f64; 2],
    joint_widths: Option<[f32; 2]>,
    wythes: u8,
    bond: Option<MasonryBond>,
    pattern_key: Option<HatchPattern>,
    cell_origin: [i32; 2],
}

struct BrickBand {
    length: f64,
    direction: [f64; 2],
    start: [f64; 2],
    thickness: f64,
}

// Like Qt fit_band, compare the boxes along the convex hull edges.
// A contour is already bounded by the 512 section chord limit.
fn brick_band(points: Vec<[f64; 3]>, plan: bool) -> Option<BrickBand> {
    let hull = crate::model::terrain::hull(points);
    if hull.len() < 3 {
        return None;
    }
    let bounds = |c: f64, s: f64| {
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        for &[x, y, _] in &hull {
            let p = [c * x + s * y, c * y - s * x];
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        (lo, hi[0] - lo[0], hi[1] - lo[1])
    };
    let mut direction = [1., 0.];
    if plan {
        let mut best = f64::INFINITY;
        for (a, b) in hull.iter().zip(hull.iter().cycle().skip(1)) {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let norm = dx.hypot(dy);
            if norm <= 1e-9 {
                continue;
            }
            let (c, s) = (dx / norm, dy / norm);
            let (_, along, across) = bounds(c, s);
            if along * across < best {
                best = along * across;
                let (c, s) = if along >= across { (c, s) } else { (-s, c) };
                direction = if c < -1e-9 || c.abs() <= 1e-9 && s < 0. {
                    [-c, -s]
                } else {
                    [c, s]
                };
            }
        }
    }
    let (start, along, across) = bounds(direction[0], direction[1]);
    Some(BrickBand {
        length: along,
        direction,
        start,
        thickness: if plan { across } else { along },
    })
}

// The full translation period includes the stagger of successive rows.
// Keeping a whole period here lets hatch_uv rebase each triangle independently.
// Dimensions in paper millimetres, following core/hatches.py line families.
fn paper_repeat(pattern: HatchPattern) -> Option<(f64, [f64; 2])> {
    use HatchPattern::*;
    Some(match pattern {
        Steel => (45., [1.2, 1.2]),
        Aluminium => (45., [1.6, 2.]),
        Bronze => (45., [3., 2.]),
        Lead => (45., [2., 2.]),
        Glass => (45., [5.5, 26.4]),
        Plastic => (45., [1.6, 3.]),
        Mesh => (0., [2.8 / 3_f64.sqrt(), 2.8]),
        FireBrick => (45., [3., 3.]),
        Tile => (0., [3., 3.]),
        RigidInsulation => (0., [4., 2.]),
        Parquet => (0., [6., 6.]),
        Hexagon => (0., [3.6, 1.2 * 3_f64.sqrt()]),
        Crops => (0., [1.6, 2.2]),
        Water => (0., [3.6, 2.8]),
        Earth => (45., [3., 9.]),
        Clay => (0., [2.6, 2.4]),
        Waterproofing => (0., [2.3, 16.1]),
        Plywood => (0., [3.5, 70.]),
        Clt => (0., [6.6, 44.]),
        Acoustic => (0., [1.5, 2.61]),
        Tactile => (0., [2.5, 4.35]),
        Canopy => (0., [5., 8.7]),
        WoodEnd => (0., [5., 8.7]),
        ChequerPlate => (0., [4., 4.]),
        RoofTile => (0., [3., 3.6]),
        Wood => (0., [7., 1.]),
        WoodDiagonal => (35., [14., 1.7]),
        Herringbone => (45., [6.4, 6.4]),
        WoodHerringbone => (45., [9., 9.]),
        Insulation => (0., [1.32, 3.]),
        InsulationZigzag => (0., [3., 3.]),
        WoodCross => (0., [4.5, 3.]),
        key => {
            let cell = scatter_pitch(key)?;
            let angle = if key == WoodFlame { 25. } else { 0. };
            let height = if key == Rubble { cell * 0.62 } else { cell };
            return Some((angle, [cell, height]));
        }
    })
}

// Model spacing relative to the native 1:50 paper pitch. Course dimensions
// and fitted symbols already come directly from the model.
fn model_factor(pattern: HatchPattern) -> f64 {
    use HatchPattern::*;
    match pattern {
        Tile => 300. / 150.,
        RoofTile => 250. / 150.,
        Parquet => 240. / 150.,
        Herringbone => 100. / 80.,
        WoodHerringbone => 70. / 45.,
        WoodBoards => 140. / 75.,
        Cobblestone => 120. / 120.,
        Tactile => 60. / 125.,
        _ => 100. / 50.,
    }
}

// The random draw is addressed by the original signed lattice index.
// These are cell pitches in paper mm, not repetition periods.
fn scatter_pitch(pattern: HatchPattern) -> Option<f64> {
    use HatchPattern::*;
    Some(match pattern {
        Concrete => 2.,
        Reinforced => 2.,
        LeanConcrete => 3.4,
        Sand => 0.9,
        Fill => 1.3,
        Gravel => 1.6,
        RammedEarth => 1.8,
        Plaster => 1.2,
        Asphalt => 0.7,
        Stone => 3.,
        Rock => 3.5,
        Rubble => 2.6,
        Cobblestone => 2.4,
        Osb => 1.6,
        Shrubs => 3.,
        Grass => 2.4,
        Wetland => 3.2,
        WoodBoards => 1.5,
        WoodGrain => 1.,
        WoodOpen => 2.,
        WoodFlame => 0.85,
        _ => return None,
    })
}

// Sample inside a filled triangle, even for concave sections or a centre hole.
// Use the visible occurrence before clipping by other planes in a section box.
fn timber_depth(fill: &[[f64; 9]], original: &[[f64; 9]], normal: [f64; 3]) -> Option<f64> {
    use sculta_core::math::Vec3;
    let vertices = |t: &[f64; 9]| {
        std::array::from_fn::<_, 3, _>(|i| Vec3::new(t[i * 3], t[i * 3 + 1], t[i * 3 + 2]))
    };
    let area = |tri| {
        let [a, b, c] = vertices(tri);
        (b - a).cross(c - a).len()
    };
    let [a, b, c] = vertices(fill.iter().max_by(|a, b| area(a).total_cmp(&area(b)))?);
    let origin = ((a + b + c) * (1. / 3.)).to_array();
    let mut nearest = [f64::INFINITY; 2];
    for tri in original {
        let [a, b, c] = vertices(tri);
        for (i, dir) in [normal, normal.map(|x| -x)].into_iter().enumerate() {
            let (t, hit) = crate::ray_triangle::intersect(
                origin,
                dir,
                a.to_array(),
                (b - a).to_array(),
                (c - a).to_array(),
                [0; 3],
                1.,
            );
            if hit {
                nearest[i] = nearest[i].min(t);
            }
        }
    }
    let depth = nearest[0] + nearest[1];
    depth.is_finite().then_some(depth)
}

impl CapStyle {
    fn on_layer(
        mut self,
        layer: Option<(usize, LayerHatch)>,
        plane: Plane,
        fill: &[[f64; 9]],
        original: &[[f64; 9]],
    ) -> Self {
        let [x, y, z, _] = plane;
        self.layer = layer.map(|v| v.0);
        let Some((_, h)) = layer.filter(|(_, h)| h.pattern != HatchPattern::Solid) else {
            self.pattern = SectionFill::Solid;
            self.hatch = None;
            return self;
        };
        let Ok(frame) = crate::model::work_plane(formo_api::WorkPlane {
            normal: [x, y, z],
            x_hint: None,
        }) else {
            return self;
        };
        if h.pattern == HatchPattern::Pat {
            self.pattern_key = Some(h.pattern);
            self.pattern = SectionFill::Solid;
            self.hatch = Some((frame.transposed(), [1.; 2]));
            return self;
        }
        // Qt draws generic paper patterns at 1:50.
        let (degrees, pitch) = match h.pattern {
            HatchPattern::Diagonal | HatchPattern::Crosshatch | HatchPattern::DashedDiagonal => {
                (45., 0.075)
            }
            HatchPattern::DoubleDiagonal => (45., 0.1),
            HatchPattern::Plus => (0., 0.175),
            HatchPattern::Dots => (0., 0.05),
            _ => (0., 0.075),
        };
        let paper = paper_repeat(h.pattern);
        let degrees = paper.map_or(degrees, |(angle, _)| angle);
        self.pattern = match h.pattern {
            HatchPattern::Grid | HatchPattern::Crosshatch | HatchPattern::BrickRowlock => {
                SectionFill::Cross
            }
            _ => SectionFill::Hatch,
        };
        self.pattern_key = Some(h.pattern);
        self.rotation = (degrees + h.angle).to_radians().sin_cos();
        if h.pattern.can_offset() {
            self.offset = h.offset_mm.unwrap_or_default().map(|mm| mm / 1000.);
        }
        let axes = h
            .pattern
            .brick_axes(h.brick_mm.unwrap_or_else(|| h.pattern.default_brick_size()));
        let spacing = if let Some([length, _, height, bed, head]) = axes {
            if h.joints == Some(formo_api::JointStyle::Double) {
                self.joint_widths = Some([
                    (head / (length + head)) as f32,
                    (bed / (height + bed)) as f32,
                ]);
            }
            [(length + head) / 1000., (height + bed) / 1000.]
        } else {
            paper.map_or([pitch; 2], |(_, period)| period.map(|mm| mm * 0.05))
        };
        let factor = if h.on_paper == Some(false) && axes.is_none() {
            model_factor(h.pattern)
        } else {
            1.
        };
        self.hatch = Some((frame.transposed(), spacing.map(|v| v * h.scale * factor)));
        if matches!(
            h.pattern,
            HatchPattern::Insulation | HatchPattern::InsulationZigzag | HatchPattern::WoodCross
        ) {
            self.fit_symbol(h, fill, None);
        } else if h.cross && h.pattern.timber() {
            let depth = timber_depth(fill, original, [x, y, z]);
            self.fit_symbol(h, fill, depth);
        }
        if let Some(dims) = axes {
            if h.pattern.mixed_courses() {
                self.configure_bond(h, dims, dims[0], BondView::Face);
            }
            if h.angle == 0. {
                self.fit_brick(h, dims, plane, fill);
            }
        }
        self
    }

    // Fit the original untrimmed island on its own plane, including sloped cuts.
    fn fit_symbol(&mut self, hatch: LayerHatch, fill: &[[f64; 9]], depth: Option<f64>) {
        let Some((basis, _)) = self.hatch else { return };
        let Some(first) = fill.first() else { return };
        let base = [first[0], first[1], first[2]];
        let points = fill
            .iter()
            .flat_map(|t| t.chunks_exact(3))
            .map(|p| basis.apply(std::array::from_fn(|k| p[k] - base[k])))
            .collect();
        let Some(band) = brick_band(points, true) else {
            return;
        };
        if band.length.min(band.thickness) <= 1e-9 {
            return;
        }
        if hatch.pattern.timber() {
            let across = depth.map_or(
                band.length <= 0.6 && band.length <= 6. * band.thickness,
                |d| d >= band.length,
            );
            if !across {
                return;
            }
            self.pattern_key = Some(HatchPattern::WoodCross);
        }
        let [u, v, _] = basis.apply(base);
        let [c, s] = band.direction;
        let [a, b] = band.start;
        self.offset = [u + c * a - s * b, v + s * a + c * b];
        self.rotation = (s, c);
        let period = match hatch.pattern {
            HatchPattern::Insulation => 2. * hatch.batt_radius() * band.thickness,
            HatchPattern::InsulationZigzag => hatch.scale.clamp(0.2, 5.) * band.thickness,
            _ => band.length,
        };
        self.hatch = Some((basis, [period, band.thickness]));
    }

    fn configure_bond(
        &mut self,
        h: LayerHatch,
        [length, width, height, bed, head]: [f64; 5],
        thickness_mm: f64,
        view: BondView,
    ) {
        let half_bricks = if h.pattern == HatchPattern::BrickHoneycomb {
            1
        } else if matches!(
            h.pattern,
            HatchPattern::BrickFlemish | HatchPattern::BrickDutch
        ) {
            2
        } else if h.pattern == HatchPattern::BrickOneHalf {
            3
        } else {
            ((thickness_mm + head) / (width + head))
                .round_ties_even()
                .clamp(2., 8.) as u8
        };
        self.bond = Some(MasonryBond {
            view,
            half_bricks,
            ratio: (length + head) / (width + head),
            header_phase: 0.,
            block_mm: None,
        });
        if h.joints == Some(formo_api::JointStyle::Double) {
            self.joint_widths = Some([
                (head / (width + head)) as f32,
                (bed / (height + bed)) as f32,
            ]);
        }
    }

    // Fit each closed cut region before other clipping planes shorten it.
    // Explicit rotation keeps the free pattern, including on oblique cuts.
    fn fit_brick(&mut self, h: LayerHatch, dims: [f64; 5], [x, y, z, _]: Plane, fill: &[[f64; 9]]) {
        let Some((_, mut spacing)) = self.hatch else {
            return;
        };
        let Some(first) = fill.first() else { return };
        let base = [first[0], first[1], first[2]];
        let plan = x.hypot(y) <= 1e-10;
        let basis = if plan {
            formo_api::Frame([[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]])
        } else if z.abs() <= 1e-10 {
            // Keep the course level and the origin on the same end when
            // a section is reversed.
            let norm = x.hypot(y);
            let sign = if y < 0. || y == 0. && x > 0. { -1. } else { 1. };
            formo_api::Frame([
                [sign * y / norm, -sign * x / norm, 0.],
                [0., 0., 1.],
                [x / norm, y / norm, 0.],
            ])
        } else {
            return;
        };
        let points = fill
            .iter()
            .flat_map(|t| t.chunks_exact(3))
            .map(|p| basis.apply(std::array::from_fn(|k| p[k] - base[k])))
            .collect::<Vec<_>>();
        let Some(band) = brick_band(points, plan) else {
            return;
        };
        let thick = band.thickness;
        if thick <= 1e-9 || thick > if plan { 1.5 } else { 0.7 } {
            return;
        }
        let [_, width, height, bed, head] = dims;
        let pattern = if h.pattern == HatchPattern::BrickAuto {
            if thick * 1000. < (width + height) / 2. {
                HatchPattern::BrickOnEdge
            } else if ((thick * 1000. + head) / (width + head)).round_ties_even() <= 1. {
                HatchPattern::Brick
            } else {
                HatchPattern::BrickBond
            }
        } else {
            h.pattern
        };
        let block = matches!(pattern, HatchPattern::Block | HatchPattern::AacBlock);
        if block || pattern.mixed_courses() {
            let [u, v, _] = basis.apply(base);
            let [c, s] = band.direction;
            let [a, b] = band.start;
            let view = if plan {
                BondView::Plan
            } else {
                BondView::Upright
            };
            if block {
                let pitch = if plan { dims[0] + head } else { height + bed };
                self.bond = Some(MasonryBond {
                    view,
                    half_bricks: 1,
                    ratio: (dims[0] + head) / (width + head),
                    header_phase: 0.,
                    block_mm: Some([pitch as f32, (thick * 1000.) as f32]),
                });
            } else {
                self.configure_bond(h, dims, thick * 1000., view);
            }
            // Across the wall all wythes fit the whole depth. Offset only
            // along the course in plan, or up the wall in an upright cut.
            if plan {
                self.offset = [
                    u + c * (a + self.offset[0]) - s * b,
                    v + s * (a + self.offset[0]) + c * b,
                ];
                self.rotation = (s, c);
                spacing[1] = thick;
            } else {
                self.offset = [u + a, v + b + self.offset[1]];
                spacing[0] = thick;
            }
            self.hatch = Some((basis, spacing));
            return;
        }
        if pattern.cellular_brick() || h.pattern == HatchPattern::BrickAuto {
            // Changing only the thickness must not change the offset frame.
            let [c, s] = band.direction;
            self.offset = if plan {
                [c * self.offset[0], s * self.offset[0]]
            } else {
                [0., self.offset[1]]
            };
        }
        let depth = if pattern != h.pattern && pattern == HatchPattern::BrickOnEdge {
            spacing[1] = (width + bed) * h.scale / 1000.;
            if let Some(gaps) = &mut self.joint_widths {
                gaps[1] = (bed / (width + bed)) as f32;
            }
            height
        } else {
            width
        };
        let count = match pattern {
            HatchPattern::BrickOnEdge | HatchPattern::BrickRowlock | HatchPattern::Ashlar => 1.,
            _ => ((thick * 1000. + head) / (depth + head))
                .round_ties_even()
                .max(1.),
        };
        let [u, v, _] = basis.apply(base);
        let [c, s] = band.direction;
        let [a, b] = band.start;
        if pattern.cellular_brick() {
            // Single-line joints also need the absolute row for the hole grid.
            self.wythes = count as u8;
        }
        if let Some(gaps) = &mut self.joint_widths {
            let across = usize::from(plan);
            gaps[across] = (head / (depth + head)) as f32;
            // Only suppress the two outside joints when the pattern aligns
            // to the wall faces. A transverse offset can place a seam inside.
            let shift = if plan {
                c * self.offset[1] - s * self.offset[0]
            } else {
                self.offset[0]
            };
            if shift.abs() < 1e-10 {
                self.wythes = count as u8;
            }
        }
        self.offset[0] += u + c * a - s * b;
        self.offset[1] += v + s * a + c * b;
        if plan {
            spacing[1] = thick / count;
            if matches!(
                pattern,
                HatchPattern::BrickHeader | HatchPattern::BrickRowlock
            ) {
                // Header ends align between wythes. The aligned shader
                // expects wall depth on X, as in an upright cross section.
                self.pattern = SectionFill::Cross;
                self.rotation = (c, -s);
                spacing.swap(0, 1);
                if let Some(gaps) = &mut self.joint_widths {
                    gaps.swap(0, 1);
                }
            } else {
                self.rotation = (s, c);
            }
        } else {
            self.pattern = SectionFill::Cross;
            spacing[0] = thick / count;
        }
        self.hatch = Some((basis, spacing));
    }

    fn hatch_uv(&mut self, points: [Point; 3]) -> Option<[[f32; 2]; 3]> {
        if self.pattern_key == Some(HatchPattern::Pat) {
            return None;
        }
        let (basis, [stride, spacing]) = self.hatch?;
        let uv = points.map(|point| {
            let [x, y, _] = basis.apply(point.map(f64::from));
            if let Some(key) = self.pattern_key {
                // Shift in the original plane before evaluating the rotated
                // pattern. Scaling a piece does not scale the requested shift.
                let (x, y) = (x - self.offset[0], y - self.offset[1]);
                let (s, c) = self.rotation;
                let across = (c * y - s * x) / spacing;
                let along = (c * x + s * y) / stride;
                if let Some(bond) = self.bond {
                    // The mixed row repeats after one stretcher and one header.
                    // Wall depth in an upright section is already normalized.
                    let u = match (bond.view, key) {
                        (BondView::Upright, _) => along,
                        (_, HatchPattern::BrickHoneycomb) => along / 1.5,
                        (_, HatchPattern::BrickFlemish | HatchPattern::BrickDutch) => {
                            along * bond.ratio / (1. + bond.ratio)
                        }
                        _ => along,
                    };
                    return [
                        u,
                        match bond.view {
                            _ if bond.block_mm.is_some() => across,
                            BondView::Plan => across,
                            BondView::Upright if key == HatchPattern::BrickDutch => across / 4.,
                            BondView::Face
                                if matches!(
                                    key,
                                    HatchPattern::BrickCross | HatchPattern::BrickDutch
                                ) =>
                            {
                                across / 4.
                            }
                            _ => across / 2.,
                        },
                    ];
                }
                match key {
                    k if paper_repeat(k).is_some() => [along, across],
                    k if k.coursed() && self.pattern == SectionFill::Cross => [along, across],
                    k if k.coursed()
                        || matches!(k, HatchPattern::Dots | HatchPattern::DashedDiagonal) =>
                    {
                        [along, across / 2.]
                    }
                    _ => [across, along],
                }
            } else if self.pattern == SectionFill::Layers {
                [y / spacing, 0.]
            } else {
                let scale = std::f64::consts::FRAC_1_SQRT_2 / spacing;
                [(x + y) * scale, (x - y) * scale]
            }
        });
        // Subtract whole cells before converting to f32. Adjacent triangles
        // share hatch phase, including when the model is far from the origin.
        let mut base = uv[0].map(f64::floor);
        match self.pattern_key {
            Some(
                HatchPattern::WoodCross | HatchPattern::Insulation | HatchPattern::InsulationZigzag,
            ) => base = [0.; 2],
            Some(key) if scatter_pitch(key).is_some() => {
                // Rebase by a multiple of all cell grouping sizes used by the
                // grain and staggered courses. Keep local fractions in f32.
                base = base.map(|n| (n / 180.).floor() * 180.);
                self.cell_origin = base.map(|n| n as i32);
            }
            _ => {}
        }
        if let Some(bond) = &mut self.bond {
            match bond.view {
                BondView::Plan => base[1] = 0.,
                BondView::Upright => base[0] = 0.,
                _ => {}
            }
            // AAC pores use a continuous lattice from the wall end, even
            // across course boundaries. Coordinates are already band-local.
            if self.pattern_key == Some(HatchPattern::AacBlock) {
                base = [0.; 2];
            }
            let units = if self.pattern_key == Some(HatchPattern::BrickHoneycomb) {
                1.5
            } else {
                1.
            };
            bond.header_phase = (base[0] * units * bond.ratio).rem_euclid(1.);
        }
        if self.wythes > 0 {
            // Fitted walls have at most 50 wythes. Keep this axis absolute
            // so the shader can distinguish the outside from an inner joint.
            base[usize::from(self.pattern != SectionFill::Cross)] = 0.;
        }
        Some(uv.map(|p| std::array::from_fn(|k| (p[k] - base[k]) as f32)))
    }


}

impl SectionMesh {
    /// Visible cut segments with their multiplier of the viewport cut width.
    pub fn weighted_ink(&self) -> impl ExactSizeIterator<Item = ([Point; 2], f32)> + '_ {
        debug_assert!(self.ink_scales.is_empty() || self.ink_scales.len() == self.ink.len());
        self.ink.iter().enumerate().map(|(i, &edge)| {
            (edge, self.ink_scales.get(i).copied().unwrap_or(1.))
        })
    }

    /// Each style run belongs to one original clipping plane, even when the
    /// active plane and box share a pattern. The display caps stay unpickable.
    pub fn styled_caps(
        &self,
    ) -> impl Iterator<
        Item = (
            SectionFill,
            [Point; 3],
            Option<[u8; 3]>,
            Option<[[f32; 2]; 3]>,
        ),
    > + '_ {
        self.painted_caps()
            .map(|(pattern, points, color, uv, _)| (pattern, points, color, uv))
    }

    pub fn painted_caps(
        &self,
    ) -> impl Iterator<
        Item = (
            SectionFill,
            [Point; 3],
            Option<[u8; 3]>,
            Option<[[f32; 2]; 3]>,
            Option<HatchPattern>,
        ),
    > + '_ {
        self.section_caps()
            .map(|cap| (cap.pattern, cap.points, cap.color, cap.uv, cap.key))
    }

    pub(super) fn draw_patterns(
        &mut self,
        layers: &[formo_api::Layer],
        patterns: &crate::model::pat::Library,
        work: &mut crate::model::pat::InkBudget,
        budget: &mut DrawingLimits,
    ) -> Result<()> {
        for (range, style) in &self.cap_runs {
            if style.pattern_key != Some(HatchPattern::Pat) {
                continue;
            }
            let (Some(index), Some((basis, _))) = (style.layer, style.hatch) else {
                continue;
            };
            let layer = &layers[index];
            let (Some(key), Some(hatch)) = (&layer.pat, layer.hatch) else {
                return fail("pat", "Missing PAT reference.");
            };
            let Some(pattern) = patterns.get(key) else {
                return fail("pat", "Missing PAT definition.");
            };
            let lines = pattern.strokes(
                &self.caps[range.clone()],
                basis,
                hatch,
                work,
                &mut budget.edges,
            )?;
            self.pat_ink.push((index, style.color, lines));
        }
        Ok(())
    }

    pub fn section_caps(&self) -> impl Iterator<Item = SectionCap> + '_ {
        self.cap_runs.iter().flat_map(|(range, style)| {
            self.caps[range.clone()]
                .iter()
                .map(move |&(pattern, points)| {
                    let mut style = *style;
                    SectionCap {
                        pattern,
                        points,
                        color: style.color,
                        uv: style.hatch_uv(points),
                        key: style.pattern_key,
                        cell_origin: style.cell_origin,
                        joint_widths: style.joint_widths,
                        wythes: style.wythes,
                        bond: style.bond,
                        layer: style.layer,
                    }
                })
        })
    }
}

fn points<const N: usize>(p: &[f64]) -> [Point; N] {
    std::array::from_fn(|i| std::array::from_fn(|j| p[3 * i + j] as f32))
}

impl SectionVolume {
    pub(super) fn new(
        rows: &[Section],
        show_fill: bool,
        shown: &std::collections::HashSet<&str>,
    ) -> Self {
        let mut cuts = Self::default();
        // The validated table contains at most one active plane and one
        // active box. Cap order matters when their faces coincide.
        let mut active = rows.iter().filter(|s| s.cuts_when(|name| shown.contains(name)));
        let mut pair = [active.next(), active.next()];
        if pair[0].is_some_and(|s| s.after_plane) {
            pair.swap(0, 1);
        }
        for s in pair.into_iter().flatten() {
            match s.shape {
                Shape::Plane { plane, .. } => {
                    let [x, y, z] = plane.normal;
                    let [a, b, c] = plane.origin;
                    cuts.planes.push([x, y, z, x * a + y * b + z * c]);
                }
                Shape::Box { lo, hi } => {
                    for axis in 0..3 {
                        for sign in [-1., 1.] {
                            let mut p = [0.; 4];
                            p[axis] = sign;
                            p[3] = if sign < 0. { -lo[axis] } else { hi[axis] };
                            cuts.planes.push(p);
                        }
                    }
                }
            }
            for &[x, y, z, _] in &cuts.planes[cuts.fills.len()..] {
                let hatch = s
                    .spacing
                    .filter(|_| {
                        matches!(
                            s.pattern,
                            SectionFill::Hatch | SectionFill::Cross | SectionFill::Layers
                        )
                    })
                    .and_then(|spacing| {
                        let frame = crate::model::work_plane(formo_api::WorkPlane {
                            normal: [x, y, z],
                            x_hint: None,
                        })
                        .ok()?;
                        Some((frame.transposed(), [spacing; 2]))
                    });
                cuts.fills.push(CapStyle {
                    pattern: if show_fill {
                        s.pattern
                    } else {
                        SectionFill::None
                    },
                    color: s.color,
                    hatch,
                    rotation: (0., 1.),
                    offset: [0.; 2],
                    joint_widths: None,
                    wythes: 0,
                    bond: None,
                    pattern_key: None,
                    cell_origin: [0; 2],
                    layer: None,
                });
            }
        }
        cuts
    }

    pub(super) fn uses_layers(&self) -> bool {
        self.fills
            .iter()
            .any(|style| style.pattern == SectionFill::Layers)
    }

    pub fn contains(&self, p: Point) -> bool {
        self.planes
            .iter()
            .all(|&plane| distance(p.map(f64::from), plane) <= EPS)
    }

    pub fn segment(&self, p: [Point; 2]) -> Option<[Point; 2]> {
        if self.contains(p[0]) && self.contains(p[1]) {
            return Some(p);
        }
        let row = std::array::from_fn(|i| f64::from(p[i / 3][i % 3]));
        let clipped = clip_edge_chunk(&[row], 0, &self.planes);
        if clipped.rows.is_empty() {
            return None;
        }
        let line: [Point; 2] = points(&clipped.flat);
        (line[0] != line[1]).then_some(line)
    }

    pub(super) fn clip(
        &self,
        mesh: &Definition,
        world: &Placement,
        visible: impl Fn(&str) -> bool,
        budget: &mut DrawingLimits,
        layer: &str,
        hatches: &HashMap<&str, (usize, LayerHatch)>,
        cut_pens: &HashMap<&str, f32>,
    ) -> Result<Option<SectionMesh>> {
        let Some((&first, rest)) = self.planes.split_first() else {
            return Ok(None);
        };
        let vertices: Vec<_> = mesh
            .points()
            .iter()
            .map(|&p| world.transform_point(p).map(|x| x as f32))
            .collect();
        if vertices.iter().all(|&v| self.contains(v)) {
            return Ok(None);
        }
        let mut out = SectionMesh::default();
        let mut original = Vec::new();
        let mut indices = Vec::new();
        for (index, tri) in mesh.triangles.iter().enumerate() {
            if mesh
                .attributes
                .and_then(|a| {
                    a.faces
                        .binary_search_by_key(&tri.face, |f| f.face)
                        .ok()
                        .map(|i| &a.faces[i])
                })
                .is_some_and(|a| a.hidden || a.layer.as_deref().is_some_and(|l| !visible(l)))
            {
                continue;
            }
            let p = tri.vertices.map(|i| vertices[i]);
            original.push(std::array::from_fn(|i| f64::from(p[i / 3][i % 3])));
            indices.push(index);
        }
        let capacity = budget.triangles + mesh.triangles.len();
        for (block, chunk) in original.chunks(512).enumerate() {
            let (kept, _) = clip_triangle_chunk(chunk, block * 512, first, rest);
            for (row, &source) in kept.flat.chunks_exact(9).zip(&kept.rows) {
                let tri = points(row);
                if distinct(tri) {
                    out.faces.push((indices[source], tri));
                }
            }
            if out.faces.len() > capacity {
                return fail(
                    "display_limit",
                    "Section exceeds the viewport triangle budget.",
                );
            }
        }
        // Intersect each plane against the uncut solid. Otherwise the first
        // box face opens all of the contours needed for the next five.
        for (i, &plane) in self.planes.iter().enumerate() {
            let mut chords = ClipRows::default();
            clip_triangles(
                original.iter().enumerate(),
                plane,
                true,
                &mut ClipRows::default(),
                &mut chords,
            );
            if chords.rows.is_empty() {
                continue;
            }
            let others: Vec<_> = self
                .planes
                .iter()
                .copied()
                .enumerate()
                .filter_map(|(j, p)| (j != i).then_some(p))
                .collect();
            let pattern = self.fills[i].pattern;
            let source_layer = |source: usize| {
                let face = mesh.triangles[indices[source]].face;
                mesh.attributes
                    .and_then(|a| {
                        let i = a.faces.binary_search_by_key(&face, |f| f.face).ok()?;
                        a.faces[i].layer.as_deref()
                    })
                    .unwrap_or(layer)
            };
            let lines = clip_edge_chunk(chords.flat.as_chunks::<6>().0, 0, &others);
            for (row, &chord) in lines.flat.chunks_exact(6).zip(&lines.rows) {
                let edge: [Point; 2] = points(row);
                if edge[0] == edge[1] {
                    continue;
                }
                if budget.edges == 0 {
                    return fail("display_limit", "Section exceeds the viewport edge budget.");
                }
                budget.edges -= 1;
                out.ink.push(edge);
                if !cut_pens.is_empty() {
                    // The other planes can remove whole chords. Follow their
                    // source rows through the visibility-filtered triangles.
                    let scale = if pattern == SectionFill::Layers {
                        let name = source_layer(chords.rows[chord]);
                        cut_pens.get(name).copied().unwrap_or(1.)
                    } else {
                        1.
                    };
                    out.ink_scales.push(scale);
                }
            }
            if pattern == SectionFill::None {
                continue;
            }
            let by_layer = pattern == SectionFill::Layers && !hatches.is_empty();
            for (fill, owner) in cap(&chords, plane, by_layer.then_some(source_layer)) {
                let style = if by_layer {
                    self.fills[i].on_layer(
                        owner.and_then(|key| hatches.get(key).copied()),
                        plane,
                        &fill,
                        &original,
                    )
                } else {
                    self.fills[i]
                };
                let result = if let Some((&start, rest)) = others.split_first() {
                    clip_triangle_chunk(&fill, 0, start, rest).0.flat
                } else {
                    fill.into_flattened()
                };
                let start = out.caps.len();
                for row in result.chunks_exact(9) {
                    let tri = points(row);
                    if distinct(tri) {
                        out.caps.push((style.pattern, tri));
                    }
                }
                if out.caps.len() > start {
                    out.cap_runs.push((start..out.caps.len(), style));
                }
            }
            if out.faces.len() + out.caps.len() > capacity {
                return fail(
                    "display_limit",
                    "Section fill exceeds the viewport triangle budget.",
                );
            }
        }
        budget.triangles -= (out.faces.len() + out.caps.len()).saturating_sub(mesh.triangles.len());
        Ok(Some(out))
    }
}

fn distinct([a, b, c]: [Point; 3]) -> bool {
    a != b && b != c && a != c
}

/// Fill only closed unbranched rings. The overlay resolves nesting in
/// section coordinates, including an island inside a window or shaft.
/// Keep just section ink for ambiguous, open or over-budget contours.
fn cap<'a>(
    chords: &ClipRows,
    [x, y, z, _]: Plane,
    layer: Option<impl Fn(usize) -> &'a str>,
) -> Vec<(Vec<[f64; 9]>, Option<&'a str>)> {
    use i_overlay::{
        core::{
            fill_rule::FillRule,
            overlay::{Overlay, ShapeType},
            overlay_rule::OverlayRule,
        },
        i_float::int::point::IntPoint,
    };
    if chords.rows.len() > 512 {
        return vec![];
    }
    let Ok(frame) = crate::model::work_plane(formo_api::WorkPlane {
        normal: [x, y, z],
        x_hint: None,
    }) else {
        return vec![];
    };
    let base: [f64; 3] = chords.flat[..3].try_into().unwrap();
    let mut nodes = HashMap::new();
    let mut xy = Vec::new();
    let mut edges = Vec::new();
    let mut sources = Vec::new();
    for (row, &source) in chords.flat.chunks_exact(6).zip(&chords.rows) {
        let ends: [i64; 2] = std::array::from_fn(|i| {
            let [u, v, _] = frame
                .transposed()
                .apply(std::array::from_fn(|j| row[3 * i + j] - base[j]));
            let key = ((u * 1e7).round() as i64, (v * 1e7).round() as i64);
            *nodes.entry(key).or_insert_with(|| {
                xy.push(IntPoint::new(key.0, key.1));
                xy.len() as i64 - 1
            })
        });
        if ends[0] != ends[1] {
            edges.push(ends);
            if layer.is_some() {
                sources.push(source);
            }
        }
    }
    let rings = crate::contours::trace_plan(&edges);
    if rings.is_empty() {
        return vec![];
    }
    // An outer contour owns its holes. Count the actual chord lengths
    // before collinear vertices are simplified, independent of triangulation.
    let mut owners = HashMap::new();
    if let Some(tag) = layer {
        let mut membership = vec![0; xy.len()];
        let mut totals = vec![std::collections::BTreeMap::<&str, f64>::new(); rings.len()];
        for (index, ring) in rings.iter().enumerate() {
            for &node in ring {
                membership[node as usize] = index;
            }
        }
        for (&[a, b], source) in edges.iter().zip(sources) {
            let index = membership[a as usize];
            let (a, b) = (xy[a as usize], xy[b as usize]);
            let length = ((a.x - b.x) as f64).hypot((a.y - b.y) as f64);
            *totals[index].entry(tag(source)).or_default() += length;
        }
        for (ring, counts) in rings.iter().zip(totals) {
            // The lexicographically first name wins an exact tie.
            let winner = counts
                .into_iter()
                .rev()
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap()
                .0;
            for &node in ring {
                let p = xy[node as usize];
                owners.insert((p.x, p.y), winner);
            }
        }
    }
    let mut overlay = Overlay::<i64>::new(edges.len());
    for ring in rings {
        let contour: Vec<_> = ring.into_iter().map(|i| xy[i as usize]).collect();
        overlay.add_contour(&contour, ShapeType::Subject);
    }
    let shapes = overlay.overlay(OverlayRule::Subject, FillRule::EvenOdd);
    if shapes.iter().flatten().map(Vec::len).sum::<usize>() > edges.len() {
        return vec![];
    }
    let mut fills: Vec<(Vec<[f64; 9]>, Option<&str>)> = Vec::new();
    for shape in shapes {
        let owner = shape
            .first()
            .and_then(|r| r.first())
            .and_then(|p| owners.get(&(p.x, p.y)))
            .copied();
        // Islands on one layer may run in different directions.
        if owner.is_some() || fills.last().is_none_or(|(_, prior)| *prior != owner) {
            fills.push((Vec::new(), owner));
        }
        let triangles = &mut fills.last_mut().unwrap().0;
        let mut holes = Vec::new();
        let mut projection = Vec::new();
        for ring in shape {
            if !projection.is_empty() {
                holes.push(projection.len());
            }
            projection.extend(
                ring.into_iter()
                    .map(|p| (p.x as f64 / 1e7, p.y as f64 / 1e7)),
            );
        }
        let world: Vec<[f64; 3]> = projection
            .iter()
            .map(|&(u, v)| {
                let p = frame.apply([u, v, 0.]);
                std::array::from_fn(|k| base[k] + p[k])
            })
            .collect();
        for t in crate::earcut::earcut(&projection, &holes) {
            triangles.push(std::array::from_fn(|i| world[t[i / 3]][i % 3]));
        }
    }
    fills
}
