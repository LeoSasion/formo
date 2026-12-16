// SPDX-License-Identifier: GPL-3.0-or-later
//! Batch face picking in world space. The document owns the actual faces.
//! Cache only local triangles and their source ordinals for this request.
use super::{fail, Located, Result, Surface};
use crate::{ray_triangle, triangulation::projected_triangles};
use formo_api::{Failure, ModelRay, Outcome, RayHit};
use sculta_core::math::Vec3;
use std::rc::Rc;

struct Ray {
    origin: Vec3,
    direction: Vec3,
    limit: f64,
}

impl Ray {
    fn new(ray: ModelRay, scale: f64) -> Result<Self> {
        let origin = ray.origin.map(|v| v * scale);
        let limit = ray.max_distance.map(|v| v * scale);
        let largest = ray.direction.iter().map(|v| v.abs()).fold(0., f64::max);
        if origin.iter().any(|v| !v.is_finite() || v.abs() > 1e9)
            || !ray.direction.iter().all(|v| v.is_finite())
            || largest == 0.
            || limit.is_some_and(|t| !t.is_finite() || t <= 0.)
        {
            return fail(
                "ray",
                "Use a finite model origin, nonzero direction and positive maximum distance.",
            );
        }
        // Component-wise scaling also handles extremely small or large directions.
        let direction = Vec3::from_array(ray.direction.map(|v| v / largest)).normalized();
        Ok(Self {
            origin: Vec3::from_array(origin),
            direction,
            limit: limit.unwrap_or(f64::INFINITY),
        })
    }
}

struct Triangle {
    a: Vec3,
    ab: Vec3,
    ac: Vec3,
    face: usize,
    normal: Vec3,
}

pub(super) struct Index {
    pieces: Vec<Triangle>,
}

impl Index {
    fn build(data: &Surface) -> Result<Self> {
        let mesh = &data.mesh;
        let mut pieces = Vec::with_capacity(mesh.faces.len() * 2);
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
                let corners: Vec<u32> = row.verts.iter().map(|&j| j as u32).collect();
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
        Ok(Self { pieces })
    }

    fn closest(&self, origin: Vec3, d: Vec3, limit: f64) -> Option<(&Triangle, f64)> {
        let mut best = limit;
        let mut hit = None;
        let norm = d.len();
        for tri in &self.pieces {
            let (t, ok) = ray_triangle::intersect(
                origin.to_array(),
                d.to_array(),
                tri.a.to_array(),
                tri.ab.to_array(),
                tri.ac.to_array(),
                [0; 3],
                norm,
            );
            if ok && t.is_finite() && (t < best || (t == best && hit.is_none())) {
                hit = Some(tri);
                best = t;
            }
        }
        hit.map(|tri| (tri, best))
    }
}

fn index(data: &Surface) -> Result<&Index> {
    if let Some(cached) = data.picking.get() {
        return Ok(cached);
    }
    let prepared = Index::build(data)?;
    Ok(data.picking.get_or_init(|| Rc::new(prepared)))
}

pub(in crate::model) fn cast(
    parts: Vec<Located>,
    rays: Vec<ModelRay>,
    scale: f64,
) -> Result<Outcome> {
    let indexed = |i: usize, mut e: Failure| {
        e.item = Some(i);
        e
    };
    let rays = rays
        .into_iter()
        .enumerate()
        .map(|(i, r)| Ray::new(r, scale).map_err(|e| indexed(i, e)))
        .collect::<Result<Vec<_>>>()?;
    let tables = parts
        .iter()
        .enumerate()
        .map(|(i, p)| index(&p.data).map_err(|e| indexed(i, e)))
        .collect::<Result<Vec<_>>>()?;
    let mut items = Vec::with_capacity(rays.len());
    for ray in rays {
        let mut best = ray.limit;
        let mut selected = None;
        for (i, (part, table)) in parts.iter().zip(&tables).enumerate() {
            if let Some((tri, t)) = table.closest(ray.origin - part.offset, ray.direction, best) {
                if t < best || selected.is_none() {
                    selected = Some((i, tri));
                    best = t;
                }
            }
        }
        items.push(selected.map(|(i, tri)| RayHit {
            id: parts[i].id.clone(),
            face: tri.face,
            point: (ray.origin + ray.direction * best).to_array(),
            normal: tri.normal.to_array(),
            distance_m: best,
            front: tri.normal.dot(ray.direction) < 0.,
        }));
    }
    Ok(Outcome::RayHits { items })
}
