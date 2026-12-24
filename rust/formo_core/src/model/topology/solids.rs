// SPDX-License-Identifier: GPL-3.0-or-later
//! Solid Tools work on closed, oriented authoring faces. No display triangles
//! or rebuilt normals participate in finding the intersection.
mod clip;
mod fuse;
mod shell;
mod stitch;
#[cfg(test)]
mod tests;

use super::{connectivity::SurfaceGraph, linked, Failure, MeshTopology, Result};
use crate::model::{
    explicit::{boundary, pair, plane, validate},
    fail,
    geometry::{precise_point, Point},
    hierarchy::Pose,
    Mesh,
};
use formo_api::{FaceAttributes, MeshAttributes, SolidOperation as Op};
use sculta_core::math::Vec3;

fn invalid() -> Failure {
    Failure::new("solid", "Choose closed, non-intersecting manifold shells.")
}
fn precision() -> Failure {
    Failure::new(
        "precision",
        "The solid intersection cannot be stored without losing a boundary.",
    )
}
fn limit() -> Failure {
    Failure::new("limit", "Reduce the complexity of the selected solids.")
}
fn empty() -> Failure {
    Failure::new("solid_empty", "The operation would leave an empty solid.")
}
fn overlap() -> Failure {
    Failure::new("no_overlap", "Select solids with overlapping volume.")
}
fn flip(row: &mut FaceAttributes) {
    if !row.double_sided {
        std::mem::swap(&mut row.material, &mut row.back_material);
    }
}
fn point(p: Point) -> Vec3 {
    Vec3::from_array(p)
}

pub(in crate::model) struct Solid {
    pub graph: MeshTopology,
    pub attrs: MeshAttributes,
}

impl Solid {
    pub(in crate::model) fn read(
        mesh: &Mesh,
        pose: Pose,
        base: Point,
        material: Option<&String>,
        layer: Option<&String>,
        left: &mut usize,
    ) -> Result<Self> {
        let mut graph = super::local(mesh)?;
        super::charge(&graph, left)?;
        let mut attrs = mesh.attributes().cloned().unwrap_or_default();
        if mesh.has_rims()
            || attrs
                .faces
                .iter()
                .any(|r| r.hidden || r.protected || r.texture.is_some() || r.back_texture.is_some())
            || attrs.edges.iter().any(|r| r.protected)
        {
            return fail(
                "protected_mesh",
                "Keep mapped, hidden, protected or analytic surfaces intact.",
            );
        }
        if material.is_some() || layer.is_some() {
            let mut rows = attrs.faces.into_iter().peekable();
            attrs.faces = (0..graph.faces.len())
                .map(|face| {
                    let mut row = rows.next_if(|r| r.face == face).unwrap_or(FaceAttributes {
                        face,
                        ..Default::default()
                    });
                    row.layer = row.layer.or_else(|| layer.cloned());
                    // Resolve both sides before replacing the placement. An
                    // explicit front can have an intentionally bare back.
                    if material.is_some() && row.material.is_none() {
                        let [front, back] = row.paints(material).map(|paint| paint.cloned());
                        row.material = front;
                        if !row.double_sided {
                            row.back_material = back;
                        }
                    }
                    row
                })
                .collect();
        }
        for p in &mut graph.points {
            let delta = pose.orientation.apply(*p);
            *p = std::array::from_fn(|k| (pose.origin[k] - base[k]) + delta[k]);
        }
        if pose.orientation.mirrored {
            for ring in graph.faces.iter_mut().flatten() {
                ring.reverse();
            }
        }
        let mut solid = Self { graph, attrs };
        solid.prepare()?;
        Ok(solid)
    }

    pub(in crate::model) fn combine(parts: Vec<Self>) -> Result<Self> {
        let mut iter = parts.into_iter();
        let mut out = iter.next().ok_or_else(invalid)?;
        if iter.len() == 0 {
            return Ok(out);
        }
        for Self { graph, attrs } in iter {
            let v = out.graph.points.len();
            let e = out.graph.edges.len();
            let f = out.graph.faces.len();
            if v + graph.points.len() > 8192
                || e + graph.edges.len() > 8192
                || f + graph.faces.len() > 8192
            {
                return Err(limit());
            }
            out.graph.points.extend(graph.points);
            out.graph
                .edges
                .extend(graph.edges.into_iter().map(|row| row.map(|i| i + v)));
            for mut rings in graph.faces {
                for i in rings.iter_mut().flatten() {
                    *i += v
                }
                out.graph.faces.push(rings);
            }
            out.graph.soft.extend(graph.soft.into_iter().map(|i| i + e));
            out.graph
                .hidden
                .extend(graph.hidden.into_iter().map(|i| i + e));
            for mut row in attrs.edges {
                row.edge += e;
                out.attrs.edges.push(row);
            }
            for mut row in attrs.faces {
                row.face += f;
                out.attrs.faces.push(row);
            }
        }
        // Grouping independent solids must not turn a completely enclosed
        // member into an implicit void, or accept overlapping surfaces.
        shell::check(&out.graph, &out.graph.points)?.outward()?;
        Ok(out)
    }

    fn prepare(&mut self) -> Result<()> {
        let shells = shell::check(&self.graph, &self.graph.points)?;
        // Source files may wind an entire object inward. Correct the winding
        // without moving either physical finish through the surface.
        for (f, rings) in self.graph.faces.iter_mut().enumerate() {
            if shells.reverse[f] {
                for ring in rings {
                    ring.reverse();
                }
            }
        }
        for row in &mut self.attrs.faces {
            if shells.reverse[row.face] {
                flip(row);
            }
        }
        Ok(())
    }

    pub(in crate::model) fn store(mut self, base: Point) -> Result<(MeshTopology, MeshAttributes)> {
        let requested = self.graph.points.clone();
        for p in &mut self.graph.points {
            if (0..3).any(|k| !crate::model::geometry::placement_fits(base[k], p[k])) {
                return Err(precision());
            }
            *p = precise_point(*p, "Use smaller coordinates for a solid operation.")?;
        }
        shell::check(&self.graph, &requested)?.outward()?;
        Ok((self.graph, self.attrs))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Union,
    Difference,
    Intersection,
}

fn pairwise(
    a: &Solid,
    b: &Solid,
    mode: Mode,
    work: &mut usize,
    poll: &impl Fn() -> Result<()>,
) -> Result<Option<Solid>> {
    let mut build = stitch::Builder::default();
    let mut boundary = 0;
    for (src, other, second) in [(a, b, false), (b, a, true)] {
        for f in 0..src.graph.faces.len() {
            poll()?;
            let reverse = second && mode == Mode::Difference;
            let mut attr = src
                .attrs
                .faces
                .binary_search_by_key(&f, |r| r.face)
                .ok()
                .map(|i| src.attrs.faces[i].clone());
            if reverse {
                if let Some(row) = &mut attr {
                    flip(row);
                }
            }
            clip::face(&src.graph, f, &other.graph, second, mode, work, |rings| {
                build.add(rings, attr.as_ref())
            })?;
        }
        if !second {
            boundary = build.len();
        }
    }
    let Some(result) = build.finish(&[a, b], work)? else {
        return Ok(None);
    };
    fuse::adjacent(result, boundary, work).map(Some)
}

pub(in crate::model) fn apply(
    op: Op,
    inputs: Vec<Solid>,
    poll: impl Fn() -> Result<()>,
) -> Result<Vec<(usize, Solid)>> {
    let mut iter = inputs.into_iter();
    let mut a = iter.next().ok_or_else(invalid)?;
    let mut work = 16_777_216usize;
    match op {
        Op::Union | Op::OuterShell | Op::Intersect => {
            let mode = if op == Op::Intersect {
                Mode::Intersection
            } else {
                Mode::Union
            };
            for b in iter {
                a = pairwise(&a, &b, mode, &mut work, &poll)?.ok_or_else(overlap)?;
            }
            if op == Op::OuterShell {
                a = stitch::outer(a, &mut work)?;
            }
            Ok(vec![(0, a)])
        }
        Op::Subtract | Op::Trim | Op::Split => {
            let b = iter.next().ok_or_else(invalid)?;
            let common =
                pairwise(&a, &b, Mode::Intersection, &mut work, &poll)?.ok_or_else(overlap)?;
            let target = pairwise(&b, &a, Mode::Difference, &mut work, &poll)?;
            if op != Op::Split {
                return Ok(vec![(1, target.ok_or_else(empty)?)]);
            }
            let mut results = Vec::new();
            if let Some(s) = target {
                results.push((1, s));
            }
            if let Some(s) = pairwise(&a, &b, Mode::Difference, &mut work, &poll)? {
                results.push((0, s));
            }
            results.push((0, common));
            Ok(results)
        }
    }
}
