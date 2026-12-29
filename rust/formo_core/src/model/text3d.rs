// SPDX-License-Identifier: GPL-3.0-or-later
//! Turn one shaped line into independent letter meshes. Keep the insertion
//! point at the bottom centre of the back, including after a depth change.
use super::{
    fail,
    geometry::{self, Orientation, Point},
    topology, Creation, Mesh, Result,
};
use formo_api::{Failure, Frame, MeshTopology, TextGlyph, TextSettings, WorkPlane};
use i_overlay::{
    core::{
        fill_rule::FillRule,
        overlay::{Overlay, ShapeType},
        overlay_rule::OverlayRule,
    },
    i_float::int::point::IntPoint,
};
use sculta_core::math::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Record {
    pub settings: TextSettings,
    // Child identity, name and the original stored topology. Rebuilding
    // cannot rely on fonts still having identical outlines after reopening.
    pub letters: Vec<(String, String, String)>,
}

impl Record {
    pub fn valid(&self) -> bool {
        validate(&self.settings).is_ok()
            && !self.letters.is_empty()
            && self.letters.len() <= 120
            && self.letters.iter().all(|(id, name, stamp)| {
                id.len() <= 128 && name.chars().count() == 1 && stamp.len() == 32
            })
    }

    // A shaped cluster can own several characters. Check the recorded owners
    // in order, without depending on the font still being installed.
    pub(super) fn check_glyphs(&self, children: &[Creation]) -> Result<()> {
        let invalid = || {
            Failure::new(
                "text",
                "Choose original lettering without individual edits.",
            )
        };
        if children.len() != self.letters.len() {
            return Err(invalid());
        }
        let front = geometry::coordinate(-self.settings.thickness)?;
        let mut owners = self.settings.text.chars().filter(|c| !c.is_whitespace());
        for ((_, name, _), child) in self.letters.iter().zip(children) {
            let mesh = child.mesh.as_ref().ok_or_else(invalid)?;
            let [lo, hi] = mesh.local().bounds;
            if !owners.any(|c| name.starts_with(c))
                || child.object.instance_scale.is_some()
                || child.object.child_count != 0
                || !mesh.is_explicit()
                || mesh.has_hidden_elements()
                || mesh.pictures().is_some()
                || lo[1] != front
                || hi[1] != 0.
            {
                return Err(invalid());
            }
        }
        Ok(())
    }

    pub(super) fn rebind_copy(&self, children: &[Creation]) -> Result<Self> {
        let invalid = || Failure::new("text", "Copy the original, unmodified lettering.");
        self.check_glyphs(children)?;
        let mut copy = self.clone();
        for ((id, _, _), child) in copy.letters.iter_mut().zip(children) {
            id.clone_from(&child.object.id);
        }
        // Never mint fresh stamps from a modified glyph. Recheck the exact
        // original names and topology against the newly identified children.
        if !copy.matches(children) {
            return Err(invalid());
        }
        Ok(copy)
    }

    pub fn matches(&self, children: &[Creation]) -> bool {
        children.len() == self.letters.len()
            && children
                .iter()
                .zip(&self.letters)
                .all(|(c, (id, name, stamp))| {
                    let o = &c.object;
                    o.id == *id
                        && o.name == *name
                        && o.translation == Some([0.; 3])
                        && Orientation::from(o) == Orientation::default()
                        && o.material.is_none()
                        && o.layer.is_none()
                        && !o.hidden
                        && !o.locked
                        && o.prototype_id.is_none()
                        && o.drawing_axes.is_none()
                        && o.scale_factors.is_none()
                        && c.container.is_none()
                        && c.mesh.as_ref().is_some_and(|m| {
                            m.attributes().is_none()
                                && m.history().is_none()
                                && topology::Snapshot::new(m)
                                    .is_ok_and(|snap| snap.stamp() == *stamp)
                        })
                })
    }
}

impl Creation {
    pub(super) fn pristine_text(&self) -> bool {
        self.mesh.is_none()
            && self.object.scale_factors.is_none()
            && self.source_id().is_none()
            && self
                .container
                .as_ref()
                .and_then(|c| c.text.as_ref())
                .is_some_and(|t| t.matches(self.children()))
    }
}

impl super::Document {
    /// Record presence only. Edited or damaged lettering is still protected.
    pub fn has_text_record(&self, id: &str) -> bool {
        use super::Host;
        self.root_group(id).is_ok_and(|root| {
            root.container
                .as_ref()
                .is_some_and(|group| group.text.is_some())
        })
    }

    pub fn text_settings(&self, id: &str) -> Option<&TextSettings> {
        use super::Host;
        let root = self.root_group(id).ok()?;
        let record = root.container.as_ref()?.text.as_ref()?;
        root.pristine_text().then_some(&record.settings)
    }
}

fn validate(params: &TextSettings) -> Result<()> {
    if params.text.trim().is_empty()
        || params.text.chars().count() > 120
        || params.text.chars().any(char::is_control)
        || params.font.trim().is_empty()
        || params.font.chars().count() > 120
        || params.font.chars().any(char::is_control)
        || !(0.001..=1000.).contains(&params.height)
        || !(0.0..=1000.).contains(&params.thickness)
    {
        return fail("text","Use a single line of up to 120 characters, height at least 1 mm and non-negative thickness.");
    }
    Ok(())
}

pub fn frame(normal: Option<Point>) -> Result<Frame> {
    let Some(normal) = normal else {
        return Ok(Orientation::default().rows());
    };
    let n = geometry::direction(normal)
        .ok_or_else(|| Failure::new("plane", "Choose a visible face."))?;
    let up = if n.z.abs() > 0.99 { Vec3::Y } else { Vec3::Z };
    let basis = super::work_plane(WorkPlane {
        normal,
        x_hint: Some(up.cross(n).to_array()),
    })?;
    Ok(Frame(basis.0.map(|[x, y, z]| [x, -z, y])))
}

pub(super) fn letters(
    settings: &TextSettings,
    glyphs: &[TextGlyph],
) -> Result<Vec<(String, Mesh)>> {
    validate(settings)?;
    let chars: Vec<_> = settings.text.chars().collect();
    let mut last = None;
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    let mut count = 0;
    for g in glyphs {
        if chars.get(g.character).is_none_or(|c| c.is_whitespace())
            || last.is_some_and(|i| g.character <= i)
            || g.contours.is_empty()
        {
            return fail("text", "Invalid glyph ownership.");
        }
        last = Some(g.character);
        for ring in &g.contours {
            count += ring.len();
            if ring.len() < 3 || count > 8192 {
                return fail("limit", "Use simpler or fewer glyph contours.");
            }
            for p in ring {
                for i in 0..2 {
                    if !p[i].is_finite() || p[i].abs() > 1024. {
                        return fail("text", "Invalid glyph coordinates.");
                    }
                    lo[i] = lo[i].min(p[i]);
                    hi[i] = hi[i].max(p[i]);
                }
            }
        }
    }
    if lo[1] >= hi[1] || lo[0] >= hi[0] {
        return fail("text", "The line has no visible outlines.");
    }
    let factor = settings.height / (hi[1] - lo[1]);
    let center = (lo[0] + hi[0]) * 0.5;
    let mut remaining = 8192usize;
    glyphs
        .iter()
        .map(|g| {
            let mut overlay = Overlay::<i64>::new(g.contours.iter().map(Vec::len).sum());
            // One common sub-micron grid per line. The non-zero fill retains
            // counters and joins overlapping outlines within a shaped cluster.
            for r in &g.contours {
                let path = r
                    .iter()
                    .map(|[x, z]| {
                        let pt = [(x - center) * factor, (z - lo[1]) * factor];
                        if pt.iter().any(|v| !v.is_finite() || v.abs() > 1e6) {
                            return fail("precision", "Text is too wide.");
                        }
                        Ok(IntPoint::new(
                            (pt[0] * 1e8).round() as i64,
                            (pt[1] * 1e8).round() as i64,
                        ))
                    })
                    .collect::<Result<Vec<_>>>()?;
                overlay.add_contour(&path, ShapeType::Subject);
            }
            let mut graph = MeshTopology::default();
            for shape in overlay.overlay(OverlayRule::Subject, FillRule::NonZero) {
                let mut front = Vec::new();
                let mut back = Vec::new();
                let mut walls = Vec::new();
                for (index, ring) in shape.into_iter().enumerate() {
                    let mut xy: Vec<_> = ring
                        .iter()
                        .map(|p| [p.x as f64 / 1e8, p.y as f64 / 1e8])
                        .collect();
                    if (super::profile::checked_area(&xy)? > 0.) != (index == 0) {
                        xy.reverse();
                    }
                    let n = xy.len();
                    remaining = remaining
                        .checked_sub(n * if settings.thickness > 0. { 3 } else { 1 })
                        .ok_or_else(|| {
                            Failure::new("limit", "Use fewer characters or simpler outlines.")
                        })?;
                    let a = graph.points.len();
                    let b = a + n;
                    graph
                        .points
                        .extend(xy.iter().map(|&[x, z]| [x, -settings.thickness, z]));
                    front.push((a..b).collect());
                    if settings.thickness == 0. {
                        continue;
                    }
                    graph.points.extend(xy.iter().map(|&[x, z]| [x, 0., z]));
                    back.push((b..b + n).rev().collect());
                    for i in 0..n {
                        let j = (i + 1) % n;
                        walls.push(vec![vec![a + i, b + i, b + j, a + j]]);
                        let dir = |k: usize| {
                            let p = xy[k];
                            let q = xy[(k + 1) % n];
                            Vec3::from_array([q[0] - p[0], 0., q[1] - p[1]]).normalized()
                        };
                        // Match the legacy glyph_wall_seams dihedral threshold.
                        if dir((i + n - 1) % n).dot(dir(i)) > 0.85 {
                            graph.soft.push(graph.edges.len());
                        }
                        graph.edges.push([a + i, b + i]);
                    }
                }
                graph.faces.push(front);
                if !back.is_empty() {
                    graph.faces.push(back);
                    graph.faces.extend(walls);
                }
            }
            if graph.faces.is_empty() {
                return fail("text", "A glyph has no usable outline.");
            }
            let mesh = Mesh::explicit(graph, 1., &mut Vec::new())?;
            Ok((chars[g.character].to_string(), mesh))
        })
        .collect()
}

/// Local edges of the same validated meshes used at placement.
pub fn preview(settings: &TextSettings, glyphs: &[TextGlyph]) -> Result<Vec<[Point; 2]>> {
    let mut edges = Vec::new();
    for (_, mesh) in letters(settings, glyphs)? {
        let g = topology::local(&mesh)?;
        edges.extend(g.edges.iter().map(|e| e.map(|i| g.points[i])));
    }
    Ok(edges)
}
