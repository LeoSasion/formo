// SPDX-License-Identifier: GPL-3.0-or-later
//! Persistent display cuts. All coordinates are in world metres.
use super::{
    batch::{layer_label, name},
    fail, Result,
};
use formo_api::{CutPlane, Layer, SectionEdit, SectionFill, DEFAULT_LAYER};
use serde::{Deserialize, Serialize};

pub(super) const MAX_SECTIONS: usize = 128;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Section {
    pub active: bool,
    // Preserve the legacy position of this box after the plane even if its
    // UID sorts first. Native models retain their original drawing order.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) after_plane: bool,
    pub frame: bool,
    pub id: u64,
    pub name: String,
    /// The default plane layer is implicit in older native files. Boxes
    /// never participate in layer visibility or editing restrictions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    pub pattern: SectionFill,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 3]>,
    /// Model-space line spacing in metres. None retains legacy screen-space hatching.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spacing: Option<f64>,
    pub shape: Shape,
}

impl Section {
    /// Scene capture and viewport clipping use the same layer gate. Frame
    /// visibility is independent, and a box does not belong to any layer.
    pub(super) fn cuts_when(&self, visible: impl FnOnce(&str) -> bool) -> bool {
        self.active && (is_box(self) || visible(self.layer_name()))
    }

    pub fn layer_name(&self) -> &str {
        self.layer.as_deref().unwrap_or(DEFAULT_LAYER)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Shape {
    Plane { plane: CutPlane, symbol: String },
    Box { lo: [f64; 3], hi: [f64; 3] },
}

fn is_box(s: &Section) -> bool {
    matches!(s.shape, Shape::Box { .. })
}

/// Supported range in model metres for typed and stored section fills.
pub fn valid_spacing(metres: f64) -> bool {
    (0.0001..=1e8).contains(&metres)
}

/// Hole layout in one brick of a fitted wall. The inset uses the real
/// joint even when the layer shows only the centerline of each joint.
#[derive(Clone, Copy, Debug)]
pub struct BrickCells {
    pub columns: u8,
    pub rows: u8,
    pub joint_fraction: f32,
}

pub fn brick_cells(hatch: formo_api::LayerHatch, upright: bool) -> Option<BrickCells> {
    use formo_api::HatchPattern::*;
    let size = hatch
        .brick_mm
        .unwrap_or_else(|| hatch.pattern.default_brick_size());
    let [length, width, height, bed, head] = size.dimensions();
    let depth = width + head;
    let (columns, rows) = match (hatch.pattern, upright) {
        (HollowBrick, false) => return None,
        (HollowBrick, true) => ((depth / (width / 3.)).round_ties_even().max(2.), 2.),
        (PerforatedBlock, false) => (
            (length / 32.).round_ties_even().max(3.),
            (depth / 32.).round_ties_even().max(2.),
        ),
        (PerforatedBlock, true) => ((depth / 30.).round_ties_even().max(2.), 1.),
        (ConcreteBrick, false) => ((length / 80.).round_ties_even().clamp(2., 4.), 1.),
        (ConcreteBrick, true) => (2., 1.),
        _ => return None,
    };
    let fraction = if upright {
        bed / (height + bed)
    } else {
        head / (length + head)
    };
    Some(BrickCells {
        columns: columns as u8,
        rows: rows as u8,
        joint_fraction: fraction as f32,
    })
}

/// Resolve the layer's linked or fixed colours for a section plane. The
/// palette and section default come from the active drawing, never storage.
pub fn hatch_colors(
    hatch: formo_api::LayerHatch,
    layer: [f64; 3],
    section: [f64; 3],
) -> ([f64; 3], [f64; 3]) {
    use formo_api::HatchColor;
    let ink = match hatch.ink {
        None => section,
        Some(HatchColor::Rgb(rgb)) => rgb,
        Some(HatchColor::Layer) => layer.map(|c| c * 0.7),
    };
    let ground = match hatch.ground {
        None => ink.map(|c| c + (1. - c) * 0.85),
        Some(HatchColor::Rgb(rgb)) => rgb,
        Some(HatchColor::Layer) => layer.map(|c| c + (1. - c) * 0.75),
    };
    (ink, ground)
}

pub(super) fn checked_hatch(
    mut hatch: formo_api::LayerHatch,
) -> Result<Option<formo_api::LayerHatch>> {
    if !(-360.0..=360.0).contains(&hatch.angle) || !(0.05..=20.0).contains(&hatch.scale) {
        return fail(
            "layer_hatch",
            "Use an angle from -360 to 360 and scale from 0.05 to 20.",
        );
    }
    if let Some(size) = hatch.brick_mm {
        let Some(checked) = formo_api::BrickSize::checked(size.dimensions()) else {
            return fail("layer_hatch", "Invalid brick dimensions or mortar joints.");
        };
        hatch.brick_mm = Some(checked);
    }
    if let Some(offset) = hatch.offset_mm {
        if !offset.iter().all(|x| x.abs() <= 10000.) {
            return fail(
                "layer_hatch",
                "Use offsets within 10 metres of the pattern origin.",
            );
        }
        if offset == [0.; 2] {
            hatch.offset_mm = None;
        }
    }
    for color in [hatch.ink, hatch.ground] {
        if matches!(color,Some(formo_api::HatchColor::Rgb(rgb)) if !rgb.into_iter().all(|c|(0.0..=1.0).contains(&c)))
        {
            return fail("layer_hatch", "Use RGB channels between zero and one.");
        }
    }
    if hatch.pattern == formo_api::HatchPattern::FromSection {
        if hatch.angle != 0.
            || hatch.scale != 1.
            || hatch.ink.is_some()
            || hatch.ground.is_some()
            || hatch.offset_mm.is_some()
            || hatch.brick_mm.is_some()
            || hatch.joints.is_some()
            || hatch.mortar
            || hatch.cross
            || hatch.on_paper.is_some()
        {
            return fail("layer_hatch", "Clear the pattern without overrides.");
        }
        return Ok(None);
    }
    hatch.angle = hatch.angle.rem_euclid(360.);
    Ok(Some(hatch))
}

pub(super) fn validate(rows: &[Section]) -> Result<()> {
    let valid = |p: [f64; 3]| {
        p.into_iter()
            .all(|v| v.abs() <= 1e8 && (v - v as f32 as f64).abs() <= 0.0001)
    };
    let mut previous = 0;
    let mut active = [false; 2];
    if rows.len() > MAX_SECTIONS {
        return fail("limit", "Keep at most 128 planes and boxes.");
    }
    for s in rows {
        name(s.name.clone())?;
        if let Some(layer) = &s.layer {
            if is_box(s) || layer == DEFAULT_LAYER {
                return fail("invalid_section", "Only planes can reference a non-default layer.");
            }
            name(layer.clone())?;
        }
        if s.spacing.is_some_and(|v| !valid_spacing(v)) {
            return fail(
                "invalid_section",
                "Use a hatch spacing from 0.1 mm to 100000 km.",
            );
        }
        let geometry = match &s.shape {
            Shape::Plane { plane, symbol } => {
                name(symbol.clone())?;
                !s.after_plane
                    && valid(plane.origin)
                    && (plane.normal.map(|v| v * v).iter().sum::<f64>() - 1.).abs() < 1e-10
            }
            Shape::Box { lo, hi } => {
                valid(*lo)
                    && valid(*hi)
                    && (0..3).all(|i| hi[i] - lo[i] >= 0.01 - 1e-9 && hi[i] as f32 > lo[i] as f32)
            }
        };
        let flag = &mut active[is_box(s) as usize];
        if !geometry || s.id <= previous || s.id > u32::MAX.into() || (s.active && *flag) {
            return fail(
                "invalid_section",
                "Check the section position, precision and minimum 10 mm box thickness.",
            );
        }
        previous = s.id;
        *flag |= s.active;
    }
    Ok(())
}

// Activating or placing a plane can also deactivate the old one. Check
// every changed source by stable ID, including removed rows and an explicit
// target whose flags would only reveal a global display control.
pub(super) fn edited_planes<'a>(
    before: &'a [Section],
    after: &'a [Section],
    target: u64,
) -> impl Iterator<Item = &'a Section> {
    before.iter().filter(move |row| {
        !is_box(row)
            && (target == row.id
                || after.binary_search_by_key(&row.id, |s| s.id).ok().map(|i| &after[i])
                    != Some(*row))
    })
}

/// Transient motion must check the same source layers as a committed edit.
pub(super) fn validate_layer_change(
    before: &[Section],
    after: &[Section],
    layers: &[Layer],
    target: u64,
) -> Result<()> {
    for row in edited_planes(before, after, target) {
        if !layers.iter().any(|l| l.name == row.layer_name() && l.writable()) {
            return fail("layer", "Choose a plane on a visible, unlocked layer.");
        }
    }
    Ok(())
}

pub(super) fn edit(
    before: &[Section],
    edit: SectionEdit,
    scale: f64,
) -> Result<(u64, Vec<Section>)> {
    edit_on_layer(before, edit, scale, DEFAULT_LAYER)
}

pub(super) fn edit_on_layer(
    before: &[Section],
    edit: SectionEdit,
    scale: f64,
    active_layer: &str,
) -> Result<(u64, Vec<Section>)> {
    use SectionEdit::*;
    let mut rows = before.to_vec();
    let mut id = rows.last().map_or(1, |s| s.id + 1);
    let mut activate = true;
    match edit {
        Place { mut plane } => {
            plane.origin = plane.origin.map(|v| v * scale);
            plane.normal = super::work_plane(formo_api::WorkPlane {
                normal: plane.normal,
                x_hint: None,
            })?
            .apply([0., 0., 1.]);
            let symbol = (1..)
                .map(|n| n.to_string())
                .find(|v| {
                    !rows
                        .iter()
                        .any(|s| matches!(&s.shape,Shape::Plane{symbol,..} if v==symbol))
                })
                .unwrap();
            rows.push(Section {
                id,
                active: true,
                after_plane: false,
                frame: true,
                name: format!("Section {symbol}"),
                layer: layer_label(active_layer),
                pattern: SectionFill::Hatch,
                color: None,
                spacing: None,
                shape: Shape::Plane { plane, symbol },
            });
        }
        Box { lo, hi } => {
            rows.push(Section {
                id,
                active: true,
                after_plane: false,
                frame: true,
                name: format!("Section Box {id}"),
                layer: None,
                pattern: SectionFill::Hatch,
                color: None,
                spacing: None,
                shape: Shape::Box {
                    lo: lo.map(|v| v * scale),
                    hi: hi.map(|v| v * scale),
                },
            });
        }
        Face { id: key, .. }
        | Offset { id: key, .. }
        | Translate { id: key, .. }
        | Rotate { id: key, .. }
        | RenameBox { id: key, .. }
        | Reverse { id: key }
        | Activate { id: key, .. }
        | Frame { id: key, .. }
        | AssignLayer { id: key, .. }
        | Rename { id: key, .. }
        | Fill { id: key, .. }
        | Appearance { id: key, .. }
        | Remove { id: key } => {
            id = key;
            let Some(index) = rows.iter().position(|s| s.id == key) else {
                return fail("not_found", "Choose an existing section.");
            };
            let s = &mut rows[index];
            activate = false;
            match (edit, &mut s.shape) {
                (Translate { delta, .. }, Shape::Plane { plane, .. }) => {
                    let next = std::array::from_fn(|i| plane.origin[i] + delta[i] * scale);
                    super::geometry::precise_point(next, "The section would lose precision.")?;
                    plane.origin = next;
                }
                (
                    Rotate {
                        pivot,
                        axis,
                        degrees,
                        ..
                    },
                    Shape::Plane { plane, .. },
                ) => {
                    if !(f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&degrees)
                        || degrees % 360. == 0.
                    {
                        return fail(
                            "rotation",
                            "Use a nonzero turn in the supported degree range.",
                        );
                    }
                    let turn = super::geometry::Orientation::about(axis, degrees)?;
                    // Section files keep f64 coordinates. Verify the display
                    // representation without replacing the precise pivoted point.
                    plane.origin = turn.pivoted(plane.origin, pivot.map(|v| v * scale))?.1;
                    plane.normal = turn.apply(plane.normal);
                }
                (Offset { distance, .. }, Shape::Plane { plane, .. }) => {
                    for (v, n) in plane.origin.iter_mut().zip(plane.normal) {
                        *v += distance * scale * n;
                    }
                }
                (RenameBox { name, .. }, Shape::Box { .. }) => s.name = name,
                (Reverse { .. }, Shape::Plane { plane, .. }) => {
                    plane.normal = plane.normal.map(|v| -v)
                }
                (Face { face, value, .. }, Shape::Box { lo, hi }) if face < 6 => {
                    let side = if face % 2 == 0 { lo } else { hi };
                    side[face / 2] = value * scale;
                }
                (
                    Rename {
                        name, symbol: text, ..
                    },
                    Shape::Plane { symbol, .. },
                ) => {
                    s.name = name;
                    *symbol = text;
                }
                (Activate { active, .. }, _) => {
                    s.active = active;
                    activate = active;
                }
                (Frame { shown, .. }, _) => s.frame = shown,
                (AssignLayer { layer, .. }, Shape::Plane { .. }) => {
                    s.layer = layer_label(&layer);
                }
                (Fill { pattern, .. }, _) => s.pattern = pattern,
                (Appearance { color, spacing, .. }, _) => {
                    s.color = color;
                    s.spacing = spacing.map(|length| length * scale);
                }
                (Remove { .. }, _) => {
                    rows.remove(index);
                }
                _ => {
                    return fail(
                        "invalid_section",
                        "Choose the matching section type and face.",
                    )
                }
            }
        }
    }
    if activate {
        let box_kind = rows.iter().find(|s| s.id == id).is_some_and(is_box);
        for s in &mut rows {
            if is_box(s) == box_kind {
                s.active = s.id == id;
            }
        }
    }
    validate(&rows)?;
    Ok((id, rows))
}

/// Qt v1 wrote two lists with different defaults. Keep the original omissions
/// until the file reader has checked the input against its own encoding.
pub(super) mod qt {
    use super::{validate, CutPlane, Layer, Result, Section, SectionFill, Shape, MAX_SECTIONS};
    use crate::model::fm_input::unsupported;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub(in crate::model) struct Plane {
        point: [f64; 3],
        normal: [f64; 3],
        pub(in crate::model) uid: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        symbol: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        active: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        hidden: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        layer: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        fill: Option<Fill>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub(in crate::model) struct BoxCut {
        lo: [f64; 3],
        hi: [f64; 3],
        pub(in crate::model) uid: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        active: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        hidden: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        fill: Option<Fill>,
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Fill {
        #[serde(skip_serializing_if = "Option::is_none")]
        pattern: Option<SectionFill>,
        #[serde(skip_serializing_if = "Option::is_none")]
        color: Option<[f64; 3]>,
        #[serde(skip_serializing_if = "Option::is_none")]
        spacing: Option<f64>,
    }

    impl Fill {
        fn section(
            self,
            id: u64,
            name: Option<String>,
            active: bool,
            hidden: Option<bool>,
            layer: Option<String>,
            shape: Shape,
        ) -> Result<Section> {
            let color = if let Some(rgb) = self.color {
                let bytes = rgb.map(|c| (c * 255.).round() as u8);
                if bytes.map(|c| f64::from(c) / 255.) != rgb {
                    return Err(unsupported());
                }
                Some(bytes)
            } else {
                None
            };
            let pattern = self.pattern.unwrap_or(SectionFill::Solid);
            // In Qt an omitted hatch spacing meant 5 cm, whereas a native
            // missing spacing draws lines at a fixed interval on screen.
            let spacing = self.spacing.or(match pattern {
                SectionFill::Hatch | SectionFill::Cross | SectionFill::Layers => Some(0.05),
                SectionFill::Solid | SectionFill::None => None,
            });
            Ok(Section {
                active,
                after_plane: false,
                frame: !hidden.unwrap_or(false),
                id,
                name: name.ok_or_else(unsupported)?,
                layer,
                pattern,
                color,
                spacing,
                shape,
            })
        }
    }

    pub(in crate::model) fn convert(
        planes: Vec<Plane>,
        boxes: Vec<BoxCut>,
        layers: &[Layer],
    ) -> Result<Vec<Section>> {
        let count = planes.len() + boxes.len();
        if count > MAX_SECTIONS {
            return Err(unsupported());
        }
        let mut rows = Vec::with_capacity(count);
        for p in planes {
            if let Some(name) = &p.layer {
                if !layers.iter().any(|layer| &layer.name == name) {
                    return Err(unsupported());
                }
            }
            // Both models store metres and hide the normal's positive side.
            // Never repair a malformed direction or swap box bounds on load.
            rows.push(p.fill.unwrap_or_default().section(
                p.uid,
                p.name,
                p.active.unwrap_or(false),
                p.hidden,
                p.layer,
                Shape::Plane {
                    plane: CutPlane {
                        origin: p.point,
                        normal: p.normal,
                    },
                    symbol: p.symbol.ok_or_else(unsupported)?,
                },
            )?);
        }
        let last_plane = rows.iter().map(|p| p.id).max();
        for b in boxes {
            let mut row = b.fill.unwrap_or_default().section(
                b.uid,
                b.name,
                b.active.unwrap_or(true),
                b.hidden,
                None,
                Shape::Box { lo: b.lo, hi: b.hi },
            )?;
            row.after_plane = last_plane.is_some_and(|id| row.id < id);
            rows.push(row);
        }
        // Saved views refer to UIDs, never list positions. The native list is
        // ordered by that same key and validation rejects cross-kind reuse.
        rows.sort_unstable_by_key(|row| row.id);
        validate(&rows).map_err(|_| unsupported())?;
        Ok(rows)
    }
}
