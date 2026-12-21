// SPDX-License-Identifier: GPL-3.0-or-later
//! Batch face picking in world space. The document owns the actual faces.
//! Cache local triangles and source ordinals on the checked projection.
use super::{fail, Located, Result, Surface};
use crate::{ray_triangle, triangulation::projected_triangles};
use formo_api::{Failure, ModelRay, RayHit, RayStack, SurfaceHit};
mod containment;
pub(in crate::model) use containment::classify;
mod nearest;
pub(in crate::model) use nearest::nearest;
use sculta_core::{
    bvh4::Bvh4,
    math::{Aabb, Vec3},
};
use std::sync::{Arc, OnceLock};

struct Ray {
    origin: Vec3,
    direction: Vec3,
    limit: f64,
}

impl Ray {
    fn new(ray: ModelRay, scale: f64) -> Result<Self> {
        let origin = ray.origin.map(|v| v * scale);
        let limit = ray.max_distance.map(|v| v * scale);
        let direction = crate::model::geometry::direction(ray.direction)
            .filter(|_| {
                origin.iter().all(|v| v.is_finite() && v.abs() <= 1e9)
                    && !limit.is_some_and(|t| !t.is_finite() || t <= 0.)
            })
            .ok_or_else(|| {
                Failure::new(
                    "ray",
                    "Use a finite model origin, nonzero direction and positive maximum distance.",
                )
            })?;
        Ok(Self {
            origin: Vec3::from_array(origin),
            direction,
            limit: limit.unwrap_or(f64::INFINITY),
        })
    }
}

const BLOCK: usize = 4;

struct Triangle {
    a: Vec3,
    ab: Vec3,
    ac: Vec3,
    face: usize,
    normal: Vec3,
}

pub(super) struct Index {
    pieces: Vec<Triangle>,
    prism: OnceLock<Option<containment::Prism>>,
    tree: OnceLock<Bvh4>,
    extent: f64,
}

impl Index {
    fn build(data: &Surface) -> Result<Self> {
        let mesh = &data.mesh;
        // The projection budget already counted all corners. Each simple
        // face contributes at most n - 2 triangles, including cap fans.
        let capacity = data
            .work
            .saturating_sub(mesh.verts.len() + 2 * mesh.faces.len());
        let mut pieces = Vec::with_capacity(capacity);
        let mut corners = Vec::new();
        let mut face = 0;
        let mut first = 0;
        while first < mesh.faces.len() {
            let source = mesh.faces[first].op_id;
            let count = data.holed.get(&source).map_or(1, |h| h.pieces);
            if count == 0 || count > mesh.faces.len() - first {
                return fail("face_mapping", "Incomplete source face.");
            }
            for i in first..first + count {
                let row = &mesh.faces[i];
                let n = mesh.face_normal(i);
                if row.op_id != source || row.verts.len() < 3 || !n.is_finite() || n == Vec3::ZERO {
                    return fail("face_mapping", "Face has no reliable oriented projection.");
                }
                corners.clear();
                corners.extend(row.verts.iter().map(|&j| j as u32));
                // Project along the dominant axis, preserving the input winding.
                let xyz = n.to_array();
                let mut axis = 0;
                for j in 1..3 {
                    if xyz[j].abs() > xyz[axis].abs() {
                        axis = j;
                    }
                }
                let origin = mesh.verts[row.verts[0]];
                let triangles = projected_triangles(&[&corners], |j| {
                    let p = (mesh.verts[j as usize] - origin).to_array();
                    (p[(axis + 1) % 3], p[(axis + 2) % 3] * xyz[axis].signum())
                });
                if triangles.as_slice().len() + 2 != corners.len() {
                    return fail(
                        "face_mapping",
                        "The projection did not preserve the whole face.",
                    );
                }
                let start = pieces.len();
                for tri in triangles.as_slice() {
                    let [a, b, c] = tri.map(|j| mesh.verts[j as usize]);
                    let (ab, ac) = (b - a, c - a);
                    let signed = ab.cross(ac).dot(n);
                    if signed < 0. {
                        return fail("face_mapping", "The face projection overlaps itself.");
                    }
                    // A fan may cross a collinear split on one boundary.
                    if signed > 0. {
                        pieces.push(Triangle {
                            a,
                            ab,
                            ac,
                            face,
                            normal: n,
                        });
                    }
                }
                if pieces.len() == start {
                    return fail("face_mapping", "Face has no usable triangles.");
                }
            }
            // Box faces can share an operation ID. Only explicitly grouped
            // pieces of a holed face share one model face ordinal.
            face += 1;
            first += count;
        }
        let extent = data.bounds().size().len();
        Ok(Self {
            pieces,
            tree: OnceLock::new(),
            prism: OnceLock::new(),
            extent,
        })
    }

    /// Avoid building a hierarchy for one-off picks and small meshes.
    fn candidates(&self, rays: usize) -> Option<&Bvh4> {
        if self.pieces.len() < 96 || rays < 32 {
            return self.tree.get();
        }
        Some(self.tree.get_or_init(|| {
            // Pairs of adjacent triangles usually form a quad or part of
            // the same cap. Share bounds without changing their order.
            let bounds: Vec<_> = self
                .pieces
                .chunks(BLOCK)
                .map(|block| {
                    let mut bb = Aabb::empty();
                    for t in block {
                        bb.include(t.a);
                        bb.include(t.a + t.ab);
                        bb.include(t.a + t.ac);
                    }
                    bb
                })
                .collect();
            Bvh4::build(bounds.len(), |i| bounds[i], |i| bounds[i].center())
        }))
    }

    fn closest(
        &self,
        origin: Vec3,
        d: Vec3,
        limit: f64,
        tree: Option<&Bvh4>,
    ) -> Option<(&Triangle, f64)> {
        let mut best = limit;
        let mut hit = None;
        self.intersections(origin, d, tree, &mut best, |i, t, bound| {
            // Traversal order can vary. Break exact ties in source order.
            if t < *bound || hit.is_none_or(|j| i < j) {
                hit = Some(i);
                *bound = t;
            }
        });
        hit.map(|i| (&self.pieces[i], best))
    }

    fn intersections(
        &self,
        origin: Vec3,
        d: Vec3,
        tree: Option<&Bvh4>,
        best: &mut f64,
        mut visit: impl FnMut(usize, f64, &mut f64),
    ) {
        let norm = d.len();
        let mut check = |i: usize, bound: &mut f64| {
            let tri = &self.pieces[i];
            let (t, ok) = ray_triangle::intersect(
                origin.to_array(),
                d.to_array(),
                tri.a.to_array(),
                tri.ab.to_array(),
                tri.ac.to_array(),
                [0; 3],
                norm,
            );
            if ok && t.is_finite() && t <= *bound {
                visit(i, t, bound);
            }
        };
        if let Some(tree) = tree {
            // Broad phase only. Also cover the displacement of an almost
            // parallel direction component (<1e-15) across the model.
            let pad = 1e-9 + (origin.len() + self.extent) * 64. * f64::EPSILON;
            tree.traverse_ray_ordered(origin, d, pad, best, |leaf, bound| {
                for &i in leaf {
                    let start = i as usize * BLOCK;
                    for j in start..(start + BLOCK).min(self.pieces.len()) {
                        check(j, bound);
                    }
                }
            });
        } else {
            for i in 0..self.pieces.len() {
                check(i, best);
            }
        }
    }
}

fn index(data: &Surface) -> Result<&Index> {
    if let Some(cached) = data.picking.get() {
        return Ok(cached);
    }
    let prepared = Index::build(data)?;
    Ok(data.picking.get_or_init(|| Arc::new(prepared)))
}

fn indexed(i: usize, mut e: Failure) -> Failure {
    e.item = Some(i);
    e
}

fn normalize(rays: Vec<ModelRay>, scale: f64) -> Result<Vec<Ray>> {
    rays.into_iter()
        .enumerate()
        .map(|(i, r)| Ray::new(r, scale).map_err(|e| indexed(i, e)))
        .collect()
}

fn tables(parts: &[Located], probes: usize) -> Result<Vec<(&Index, Option<&Bvh4>)>> {
    parts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let table = index(&p.data).map_err(|e| indexed(i, e))?;
            Ok((table, table.candidates(probes)))
        })
        .collect()
}

pub(in crate::model) fn trace(
    parts: &[Located],
    rays: Vec<ModelRay>,
    scale: f64,
    limit: usize,
    control: &crate::model::RequestControl,
) -> Result<Vec<RayStack>> {
    let rays = normalize(rays, scale)?;
    let tables = tables(parts, rays.len())?;
    let mut rows = Vec::with_capacity(rays.len());
    let mut candidates = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for ray in rays {
        control.check()?;
        candidates.clear();
        seen.clear();
        for (target, (part, &(table, tree))) in parts.iter().zip(&tables).enumerate() {
            let mut limit = ray.limit;
            table.intersections(
                ray.origin - part.offset,
                ray.direction,
                tree,
                &mut limit,
                |piece, t, _| {
                    candidates.push((t, target, piece));
                },
            );
        }
        // Piece ordinals follow original face order. Keep the first hit of
        // each face, including on triangulation diagonals and holed caps.
        candidates
            .sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        let mut hits = Vec::with_capacity(candidates.len().min(limit));
        for &(distance_m, target, piece) in &candidates {
            let tri = &tables[target].0.pieces[piece];
            if seen.insert((target, tri.face)) && hits.len() < limit {
                hits.push(SurfaceHit {
                    target,
                    face: tri.face,
                    distance_m,
                    point: (ray.origin + ray.direction * distance_m).to_array(),
                    normal: tri.normal.to_array(),
                    front: Some(tri.normal.dot(ray.direction) < 0.),
                });
            }
        }
        rows.push(RayStack {
            total: seen.len(),
            hits,
        });
    }
    Ok(rows)
}

pub(in crate::model) fn cast(
    parts: &[Located],
    rays: Vec<ModelRay>,
    scale: f64,
    with_handles: bool,
    control: &crate::model::RequestControl,
) -> Result<Vec<Option<RayHit>>> {
    let rays = normalize(rays, scale)?;
    let tables = tables(parts, rays.len())?;
    let mut items = Vec::with_capacity(rays.len());
    for ray in rays {
        control.check()?;
        let mut best = ray.limit;
        let mut selected = None;
        for (i, (part, &(table, tree))) in parts.iter().zip(&tables).enumerate() {
            if let Some((tri, t)) =
                table.closest(ray.origin - part.offset, ray.direction, best, tree)
            {
                if t < best || selected.is_none() {
                    selected = Some((i, tri));
                    best = t;
                }
            }
        }
        items.push(selected.map(|(i, tri)| RayHit {
            id: parts[i].id.clone(),
            target: with_handles.then_some(i),
            face: tri.face,
            point: (ray.origin + ray.direction * best).to_array(),
            normal: tri.normal.to_array(),
            distance_m: best,
            front: tri.normal.dot(ray.direction) < 0.,
        }));
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Mesh;

    #[test]
    fn ray_candidates_include_incomplete_last_block() {
        let pieces = (0..97)
            .map(|face| Triangle {
                a: Vec3::new(face as f64 * 2., 0., 0.),
                ab: Vec3::new(1., 0., 0.),
                ac: Vec3::new(0., 1., 0.),
                face,
                normal: Vec3::new(0., 0., 1.),
            })
            .collect();
        let index = Index {
            pieces,
            tree: OnceLock::new(),
            prism: OnceLock::new(),
            extent: 200.,
        };
        let tree = index.candidates(32).unwrap();
        let hit = index.closest(
            Vec3::new(192.25, 0.25, 1.),
            Vec3::new(0., 0., -1.),
            1.,
            Some(tree),
        );
        assert_eq!(hit.map(|(t, _)| t.face), Some(96));
    }

    #[test]
    fn ray_candidates_preserve_linear_hits_at_seams_and_extreme_directions() {
        for (radius, height, segments) in [(1., 2., 768), (0.02, 0.05, 64), (1e7, 1e6, 256)] {
            let surface = Surface::primitive(&Mesh::cylinder(radius, height, segments).unwrap());
            let index = Index::build(&surface).unwrap();
            assert!(index.candidates(1).is_none());
            let tree = index.candidates(256).unwrap();
            let compare = |o: Vec3, d: Vec3| {
                let d = d.normalized();
                let pick = |limit, tree| {
                    index
                        .closest(o, d, limit, tree)
                        .map(|(tri, t)| (tri.face, tri.normal, t))
                };
                let expected = pick(f64::INFINITY, None);
                assert_eq!(pick(f64::INFINITY, Some(tree)), expected, "{o:?} {d:?}");
                if let Some((_, _, t)) = expected {
                    assert_eq!(pick(t, Some(tree)), expected, "clipped {o:?} {d:?}");
                }
            };
            for i in 0..segments {
                let corner = surface.mesh.verts[i as usize];
                let mut o = corner;
                o.z = 2. * height;
                compare(o, Vec3::new(0., 0., -1.));
                compare(o, Vec3::new(-1e-17, 1e-16, -1.));
                compare(Vec3::new(0., 0., height * 0.5), Vec3::new(o.x, o.y, 0.));
                let a = f64::from(i) * 2.399963;
                let (s, c) = a.sin_cos();
                let source = Vec3::new(c * 1.3 * radius, s * 1.2 * radius, (1. + s) * height);
                compare(
                    source,
                    Vec3::new(s * 0.3 * radius, c * 0.7 * radius, height * 0.4) - source,
                );
                compare(
                    Vec3::new(s * radius, c * radius, 1e9),
                    Vec3::new(1e-16, -1e-16, -1.),
                );
            }
        }
    }
}
