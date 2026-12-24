// SPDX-License-Identifier: GPL-3.0-or-later
//! Continuous separation of the moving part from the original local graph.
//! Triangles are temporary certificates, never new editable edges.
use super::{fail, Result, SurfaceGraph, Track, GAP};
use crate::{model::explicit, segment::Projection};
use formo_api::Failure;
use sculta_core::{
    bvh4::Bvh4,
    math::{Aabb, Vec3},
};

fn contact() -> Failure {
    Failure::new(
        "move_contact",
        "Keep the affected faces and edges clear throughout the move.",
    )
}

type Ids = [usize; 3];

impl Track<'_> {
    fn at(self, t: f64, stored: bool) -> Vec3 {
        let end = if stored { self.stored } else { self.requested };
        let chord = self.from + (end - self.from) * t;
        if let Some(orbit) = self.orbit {
            return chord + (orbit.displacement(t) - orbit.displacement(1.) * t);
        }
        chord
    }

    // Linear interpolation error on an interval is bounded by max |p''|
    // times its squared duration divided by eight, in any unit direction.
    fn departure(self, duration: f64) -> f64 {
        self.orbit
            .map_or(0., |o| o.curvature() * duration.powi(2) / 8.)
    }
}

/// A separating direction must work for the entire time interval. With
/// linear motion endpoint gaps suffice. For a turn, also reserve the
/// largest chord error on each side before accepting either endpoint.
fn apart(a: &[Track], b: &[Track], range: [f64; 2]) -> bool {
    let mid = (range[0] + range[1]) * 0.5;
    let reserve = |points: &[Track]| {
        points
            .iter()
            .map(|p| p.departure(range[1] - range[0]))
            .fold(0., f64::max)
    };
    let clearance = GAP + 1e-9 + reserve(a) + reserve(b);
    let separates = |n: Vec3| {
        let length = n.dot(n).sqrt();
        if length <= 1e-18 {
            return false;
        }
        let gap = clearance * length;
        let side = if (a[0].at(mid, true) - b[0].at(mid, true)).dot(n) < 0. {
            -n
        } else {
            n
        };
        for t in range {
            for stored in [false, true] {
                let origin = b[0].at(t, stored);
                let mut high: f64 = 0.;
                for q in &b[1..] {
                    high = high.max((q.at(t, stored) - origin).dot(side));
                }
                if a.iter()
                    .any(|p| (p.at(t, stored) - origin).dot(side) <= high + gap)
                {
                    return false;
                }
            }
        }
        true
    };
    // Candidate directions come from faces, edge pairs, and endpoints.
    // These also handle a point and edge on one plane, and parallel wires.
    let edges = |v: &[Track]| {
        let mut e = [Vec3::ZERO; 3];
        for i in 0..v.len() {
            e[i] = v[(i + 1) % v.len()].at(mid, true) - v[i].at(mid, true);
        }
        e
    };
    let u = edges(a);
    let v = edges(b);
    if separates(u[0].cross(u[1])) || separates(v[0].cross(v[1])) {
        return true;
    }
    let dirs = |e: [Vec3; 3], n| e.into_iter().take(if n == 3 { 3 } else { n - 1 });
    for x in dirs(u, a.len()) {
        if dirs(v, b.len()).any(|y| separates(x.cross(y))) {
            return true;
        }
    }
    for p in a {
        for q in b {
            let d = p.at(mid, true) - q.at(mid, true);
            if separates(d)
                || dirs(u, a.len())
                    .chain(dirs(v, b.len()))
                    .any(|x| separates(x.cross(d).cross(x)))
            {
                return true;
            }
        }
    }
    false
}

fn check(a: &[Track], b: &[Track], times: [f64; 2], depth: u8, left: &mut usize) -> Result<()> {
    if *left == 0 {
        return fail("limit", "Too many potential contacts in this move.");
    }
    *left -= 1;
    if apart(a, b, times) {
        return Ok(());
    }
    if depth == 0 {
        return Err(contact());
    }
    let [lo, hi] = times;
    let mid = (lo + hi) * 0.5;
    check(a, b, [lo, mid], depth - 1, left)?;
    check(a, b, [mid, hi], depth - 1, left)
}

struct Piece {
    vertices: Ids,
    face: Option<usize>,
    bounds: Aabb,
    moving: bool,
}

impl Piece {
    fn ids(&self) -> &[usize] {
        if self.face.is_some() {
            &self.vertices
        } else {
            &self.vertices[..2]
        }
    }

    /// If two simplices meet outside their shared vertices/edge, subtract
    /// the smaller barycentric weight at every common vertex. Renormalizing
    /// leaves a contact between disjoint subsets. Check every assignment
    /// of shared vertices without ignoring the rest of either incident fan.
    fn separate(
        &self,
        other: &Piece,
        graph: &SurfaceGraph<'_>,
        tracks: &[Track],
        left: &mut usize,
    ) -> Result<()> {
        let a = self.ids();
        let b = other.ids();
        let mut common = [0; 3];
        let mut count = 0;
        for &id in a {
            if b.contains(&id) {
                common[count] = id;
                count += 1;
            }
        }
        if count == 3 {
            return Err(contact());
        }
        if count == 2 && self.face != other.face {
            // A temporary diagonal must never turn a loose wire or a
            // non-neighbor into a shared topological boundary.
            let [u, v, _] = common;
            if !graph.spokes(u).iter().any(|&edge| {
                graph.mesh.edges[edge].contains(&v)
                    && [self.face, other.face].into_iter().flatten().all(|f| {
                        graph.uses[edge]
                            .iter()
                            .any(|&c| graph.corners.at(c).face == f)
                    })
            }) {
                return Err(contact());
            }
        }
        for mask in 0..(1 << count) {
            let copy = |ids: &[usize], take: bool, out: &mut [usize; 3]| {
                let mut n = 0;
                for &id in ids {
                    if common[..count]
                        .iter()
                        .position(|&v| v == id)
                        .is_some_and(|bit| ((mask >> bit) & 1 != 0) != take)
                    {
                        continue;
                    }
                    out[n] = id;
                    n += 1;
                }
                n
            };
            let mut x = [a[0]; 3];
            let mut y = [b[0]; 3];
            let nx = copy(a, true, &mut x);
            let ny = copy(b, false, &mut y);
            if nx * ny != 0 {
                let x = x.map(|i| tracks[i]);
                let y = y.map(|i| tracks[i]);
                check(&x[..nx], &y[..ny], [0., 1.], 26, left)?;
            }
        }
        Ok(())
    }
}

fn bounds(tracks: &[Track], ids: impl Iterator<Item = usize>) -> Aabb {
    let mut bb = Aabb::empty();
    for id in ids {
        let t = tracks[id];
        bb.include(t.from);
        bb.include(t.stored);
        bb.include(t.requested);
        if t.orbit.is_some() {
            let pad = Vec3::from_array([t.departure(1.) + 1e-9; 3]);
            for p in [t.from, t.stored, t.requested] {
                bb.include(p - pad);
                bb.include(p + pad);
            }
        }
    }
    bb
}

fn shape(t: [Track; 3]) -> Result<()> {
    let [a, b, c] = t.map(|v| v.from);
    let u = b - a;
    let v = c - a;
    let n = u.cross(v);
    for [x, y, z] in [t.map(|q| q.requested), t.map(|q| q.stored)] {
        let s = y - x;
        let r = z - x;
        // The signed area during a linear move is quadratic. Its three
        // Bernstein coefficients must stay positive in this projection.
        if n.dot(s.cross(r)) <= 0. || n.dot(u.cross(r) + s.cross(v)) <= 0. {
            return Err(contact());
        }
    }
    Ok(())
}

pub(super) fn verify(graph: &SurfaceGraph<'_>, tracks: &[Track]) -> Result<()> {
    verify_all(graph, tracks, false)
}
pub(super) fn verify_all(graph: &SurfaceGraph<'_>, tracks: &[Track], whole: bool) -> Result<()> {
    let mesh = graph.mesh;
    let is_moving = |id: &usize| whole || tracks[*id].moving();
    let mut region = Aabb::empty();
    let mut left = 262_144;
    for (e, &pair) in mesh.edges.iter().enumerate() {
        if pair.iter().any(is_moving) {
            let [a, b] = pair.map(|v| tracks[v]);
            if a.orbit.is_some() || b.orbit.is_some() {
                check(&[a], &[b], [0., 1.], 26, &mut left)?;
            } else {
                for end in [b.requested - a.requested, b.stored - a.stored] {
                    let path = Projection::new((b.from - a.from).to_array(), end.to_array());
                    if path.off2([0.; 3]) <= GAP * GAP {
                        return Err(contact());
                    }
                }
            }
            if graph.uses[e].is_empty() {
                let bb = bounds(tracks, pair.into_iter());
                region.include(bb.min);
                region.include(bb.max);
            }
        }
    }
    let faces = mesh
        .faces
        .iter()
        .map(|rings| {
            let bb = bounds(tracks, rings.iter().flatten().copied());
            if rings.iter().flatten().any(is_moving) {
                region.include(bb.min);
                region.include(bb.max);
            }
            bb
        })
        .collect::<Vec<_>>();
    let mut pieces = Vec::new();
    let mut add = |vertices: Ids, face: Option<usize>| -> Result<()> {
        let bb = bounds(tracks, vertices.into_iter());
        if region.overlaps(&bb, GAP) {
            let moving = vertices.iter().any(is_moving);
            if let Some(f) = face.filter(|_| moving) {
                // Pairwise tests do not compare a triangle with itself.
                // A curved path must keep every triangle nondegenerate,
                // including temporary diagonals. Any collapse puts at least
                // one corner on the segment between the other two.
                let turning = vertices.iter().any(|&v| tracks[v].orbit.is_some());
                for k in 0..3 {
                    let [u, v] = [vertices[(k + 1) % 3], vertices[(k + 2) % 3]];
                    if turning
                        || graph.spokes(u).iter().any(|&edge| {
                            mesh.edges[edge].contains(&v)
                                && graph.uses[edge]
                                    .iter()
                                    .any(|&c| graph.corners.at(c).face == f)
                        })
                    {
                        check(
                            &[tracks[vertices[k]]],
                            &[tracks[u], tracks[v]],
                            [0., 1.],
                            26,
                            &mut left,
                        )?;
                    }
                }
            }
            pieces.push(Piece {
                vertices,
                face,
                bounds: bb,
                moving,
            });
        }
        Ok(())
    };
    let requested = tracks
        .iter()
        .map(|q| q.requested.to_array())
        .collect::<Vec<_>>();
    for (face, rings) in mesh.faces.iter().enumerate() {
        if region.overlaps(&faces[face], GAP) {
            let mut triangles =
                explicit::validate(&mesh.points, rings, true)?.ok_or_else(contact)?;
            if rings.iter().flatten().any(is_moving) {
                // Test the typed destination before rounding. A temporary
                // diagonal may turn outside a newly concave loop. In that
                // case use the destination's partition, but prove every
                // triangle over the entire sweep, including the source.
                let stable = |tris: &[[u32; 3]]| {
                    tris.iter()
                        .all(|tri| shape(tri.map(|v| tracks[v as usize])).is_ok())
                };
                let replace = !stable(&triangles);
                let end = explicit::validate(&requested, rings, replace)?;
                if replace {
                    triangles = end.ok_or_else(contact)?;
                    if !stable(&triangles) {
                        return Err(contact());
                    }
                }
            }
            for tri in triangles {
                add(tri.map(|v| v as usize), Some(face))?;
            }
        }
    }
    for (e, &[a, b]) in mesh.edges.iter().enumerate() {
        if graph.uses[e].is_empty() {
            add([a, b, b], None)?;
        }
    }
    let index = Bvh4::build(
        pieces.len(),
        |i| pieces[i].bounds,
        |i| pieces[i].bounds.center(),
    );
    for (i, p) in pieces.iter().enumerate().filter(|(_, p)| p.moving) {
        let mut ok = Ok(());
        index.for_each_aabb_overlap(&p.bounds, GAP, |leaf| {
            for &item in leaf {
                if ok.is_err() {
                    return;
                }
                let j = item as usize;
                let q = &pieces[j];
                if (j > i || !q.moving) && p.bounds.overlaps(&q.bounds, GAP) {
                    ok = p.separate(q, graph, tracks, &mut left);
                }
            }
        });
        ok?;
    }
    Ok(())
}
