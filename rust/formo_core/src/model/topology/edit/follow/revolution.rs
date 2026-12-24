// SPDX-License-Identifier: GPL-3.0-or-later
//! Rotate from the authored seam, even if the guide circle starts between
//! profile stations. Never infer a circle from a generic closed path.
use super::super::{compact, consume_edges};
use super::{
    boundary, pair, plane, precise_point, relation, ElementKind, Failure, MeshAttributes,
    MeshTopology, Relation, Result, Vec3,
};
use crate::model::geometry::Orientation;
use formo_api::RotationAxis;
use std::collections::{HashMap, HashSet};

fn poles_needed() -> Failure {
    Failure::new(
        "sphere_poles",
        "Use an even number of path segments and place two opposite profile vertices on the axis.",
    )
}

fn invalid() -> Failure {
    Failure::new("revolve","Use a complete regular circle and a radial profile. A crossing must be symmetric and holes must clear the axis.")
}

struct Circle {
    center: Vec3,
    axis: Vec3,
}
impl Circle {
    fn read(path: &[Vec3]) -> Result<Self> {
        if !(3..=1025).contains(&path.len()) {
            return Err(invalid());
        }
        let center = path.iter().fold(Vec3::ZERO, |sum, &p| sum + (p - path[0]))
            / (path.len() as f64)
            + path[0];
        let normal = path
            .iter()
            .zip(path.iter().cycle().skip(1))
            .fold(Vec3::ZERO, |n, (&a, &b)| n + (a - center).cross(b - center));
        let area = normal.dot(normal).sqrt();
        if !area.is_finite() || area <= 1e-12 {
            return Err(invalid());
        }
        Ok(Self {
            center,
            axis: normal / area,
        })
    }
    fn contains_axis(&self, origin: Vec3, normal: Vec3) -> bool {
        (origin - self.center).dot(normal).abs() < 1e-7 && self.axis.dot(normal).abs() < 1e-7
    }
}

pub(in crate::model) fn radial_plane(
    origin: Vec3,
    normal: Vec3,
    path: impl Iterator<Item = Vec3>,
) -> bool {
    Circle::read(&path.collect::<Vec<_>>()).is_ok_and(|c| c.contains_axis(origin, normal))
}

pub(super) struct Spin {
    circle: Circle,
    turns: Vec<Orientation>,
    poles: HashSet<usize>,
    opposite: HashMap<usize, usize>,
    pub dirs: Vec<Vec3>,
    pub changes: Vec<Relation>,
}

impl Spin {
    pub fn at(&self, i: usize, p: Vec3) -> Vec3 {
        if i == 0 {
            return p;
        }
        self.circle.center
            + Vec3::from_array(self.turns[i].apply((p - self.circle.center).to_array()))
    }
    pub fn opposite(&self, station: usize, v: usize) -> Option<usize> {
        if station * 2 == self.turns.len() {
            self.opposite.get(&v).copied()
        } else {
            None
        }
    }
    pub fn pole(&self, id: usize) -> bool {
        self.poles.contains(&id)
    }
    // Bound the full station drift, including radial and axial errors together.
    pub fn check(&self, original: Vec3, stored: Vec3) -> Result<()> {
        let a = original - self.circle.center;
        let b = stored - self.circle.center;
        let z = (a - b).dot(self.circle.axis);
        let distance = |v: Vec3| {
            let r = v.cross(self.circle.axis);
            r.dot(r).sqrt()
        };
        let dr = distance(a) - distance(b);
        if !(z * z + dr * dr < 0.00005f64.powi(2)) {
            return Err(invalid());
        }
        Ok(())
    }

    pub fn prepare(
        mesh: &mut MeshTopology,
        attrs: &mut MeshAttributes,
        path: &[Vec3],
        roles: Option<&mut Vec<u8>>,
        section: Option<crate::model::geometry::Radial>,
    ) -> Result<Self> {
        let circle = Circle::read(path)?;
        let Circle { center, axis } = circle;
        let (origin, normal, _) = plane(&mesh.points, &mesh.faces[0][0])?;
        if !circle.contains_axis(origin, normal) {
            return Err(invalid());
        }
        let n = path.len();
        let turns = (0..n)
            .map(|i| {
                Orientation::about(
                    RotationAxis::Direction(axis.to_array()),
                    360. * i as f64 / n as f64,
                )
            })
            .collect::<Result<Vec<_>>>()?;
        let ray = path[0] - center;
        let radius = ray.dot(ray).sqrt();
        let tol = (radius * 2e-6).clamp(1e-8, 0.00005);
        if !radius.is_finite() || radius <= 0.0001 || ray.dot(axis).abs() >= tol {
            return Err(invalid());
        }
        for (i, &p) in path.iter().enumerate() {
            let d = (p - center) - Vec3::from_array(turns[i].apply(ray.to_array()));
            let span = p - path[(i + 1) % n];
            if d.dot(d) >= tol * tol || span.dot(span) <= 1e-8 {
                return Err(invalid());
            }
        }

        let mut radial = axis.cross(normal).normalized();
        let mut side = mesh
            .points
            .iter()
            .map(|&p| (Vec3::from_array(p) - center).dot(radial))
            .collect::<Vec<_>>();
        let ring = &mesh.faces[0][0];
        let (lo, hi) = ring.iter().fold((0f64, 0f64), |(lo, hi), &i| {
            (lo.min(side[i]), hi.max(side[i]))
        });
        // A symmetric crossing has two identical halves. Pick the same one
        // after reversing the ring or the path.
        let major = radial
            .to_array()
            .into_iter()
            .max_by(|a, b| a.abs().total_cmp(&b.abs()))
            .unwrap();
        let flip = if (lo + hi).abs() < 1e-7 {
            major < 0.
        } else {
            hi < -lo
        };
        if flip {
            radial = radial * (-1.);
            for x in &mut side {
                *x = -*x;
            }
        }
        let mut changes = Vec::new();
        // Preserve the entire original boundary, except the part consumed
        // by a proved reflection. Additional loose rails are ambiguous here.
        let perimeter = mesh.faces[0]
            .iter()
            .flat_map(|r| boundary(r).map(pair))
            .collect::<HashSet<_>>();
        if mesh.edges.len() != perimeter.len()
            || mesh.edges.iter().any(|&e| !perimeter.contains(&pair(e)))
            || mesh.points.len() != perimeter.len()
        {
            return Err(invalid());
        }
        for x in &mut side {
            if x.abs() < 1e-8 {
                *x = 0.;
            } else if x.abs() <= 0.0001 {
                return Err(invalid());
            }
        }
        if mesh.faces[0]
            .iter()
            .skip(1)
            .flatten()
            .any(|&i| side[i] <= 0.)
        {
            return Err(invalid());
        }
        let mut opposite = HashMap::new();
        if let Some(profile) = section {
            if !profile.smooth
                || profile.height != 0.
                || mesh.faces[0].len() != 1
                || profile.sides as usize != mesh.edges.len()
                || mesh.curved.len() != mesh.edges.len()
            {
                return Err(invalid());
            }
            // The actual circle can cross the axis even when every sampled
            // chord misses it. Use the analytic radius to rule out pinches.
            let offset = center.dot(radial).abs();
            if offset < 1e-8 {
                if n % 2 != 0 || side.iter().filter(|&&v| v == 0.).count() != 2 {
                    return Err(poles_needed());
                }
                // Keep the original back half as the meridian at 180 degrees.
                // Every one of its edges and dimension vertices survives.
                let ring = &mut mesh.faces[0][0];
                let m = ring.len();
                let pole = ring
                    .iter()
                    .position(|&v| side[v] == 0.)
                    .ok_or_else(poles_needed)?;
                for (k, &v) in ring.iter().enumerate() {
                    if side[v] <= 0. {
                        continue;
                    }
                    let partner = ring[(2 * pole + m - k) % m];
                    let p = Vec3::from_array(mesh.points[v]);
                    let delta =
                        p - radial * (2. * side[v]) - Vec3::from_array(mesh.points[partner]);
                    if side[partner] >= 0. || delta.dot(delta) >= 1e-14 {
                        return Err(poles_needed());
                    }
                    opposite.insert(v, partner);
                }
                ring.retain(|&v| side[v] >= 0.);
                if opposite.len() * 2 + 2 != m {
                    return Err(poles_needed());
                }
            } else if offset <= profile.radius + 0.0001 || side.iter().any(|&v| v <= 0.) {
                return Err(invalid());
            }
        } else if side.iter().any(|&v| v < 0.) {
            if roles.is_some() || mesh.faces[0].len() != 1 {
                return Err(invalid());
            }
            clip_half(mesh, attrs, &mut side, radial, &mut changes)?;
        }
        let poles = side
            .iter()
            .enumerate()
            .filter_map(|(i, &d)| (d == 0.).then_some(i))
            .collect::<HashSet<_>>();
        if !poles.is_empty() {
            // One continuous axis interval becomes the interior. A single
            // point of contact would instead create a pinched vertex.
            let ends = boundary(&mesh.faces[0][0])
                .filter(|[a, b]| poles.contains(a) && poles.contains(b))
                .count();
            if ends != 1 || poles.len() != 2 {
                return Err(invalid());
            }
            let remove = mesh
                .edges
                .iter()
                .enumerate()
                .filter_map(|(i, [a, b])| (poles.contains(a) && poles.contains(b)).then_some(i))
                .collect::<Vec<_>>();
            if !remove.is_empty() {
                if !changes.is_empty() || remove.len() != 1 || mesh.curved.contains(&remove[0]) {
                    return Err(invalid());
                }
                if let Some(t) = roles {
                    compact(t, &remove);
                }
                changes.extend(consume_edges(mesh, attrs, mesh.edges.len(), &remove, &[]));
            }
        }
        let rays = turns
            .iter()
            .map(|r| Vec3::from_array(r.apply(radial.to_array())))
            .collect::<Vec<_>>();
        let dirs = (0..n)
            .map(|i| (rays[(i + 1) % n] - rays[i]).normalized())
            .collect();
        Ok(Self {
            circle,
            turns,
            poles,
            opposite,
            dirs,
            changes,
        })
    }
}

// The reflected boundary must be the same cyclic sequence in reverse.
// Retire only the redundant half. Keep every surviving row in source order.
fn clip_half(
    mesh: &mut MeshTopology,
    attrs: &mut MeshAttributes,
    side: &mut Vec<f64>,
    radial: Vec3,
    changes: &mut Vec<Relation>,
) -> Result<()> {
    let ring = &mesh.faces[0][0];
    let n = ring.len();
    let point = |v: usize| Vec3::from_array(mesh.points[v]);
    let mirrored = |a: usize, b: usize| {
        let d = point(a) - radial * (2. * side[a]) - point(b);
        d.dot(d) < 1e-14
    };
    let start = ring
        .iter()
        .position(|&b| mirrored(ring[0], b))
        .ok_or_else(invalid)?;
    if ring
        .iter()
        .enumerate()
        .any(|(i, &a)| !mirrored(a, ring[(start + n - i) % n]))
    {
        return Err(invalid());
    }
    let mut cut = HashMap::new();
    let mut kept = Vec::new();
    for [a, b] in boundary(ring) {
        if side[a] >= 0. {
            kept.push(a);
        }
        if side[a] * side[b] < 0. {
            let p = Vec3::from_array(mesh.points[a]);
            let q = Vec3::from_array(mesh.points[b]);
            let hit = p + (q - p) * (side[a] / (side[a] - side[b]));
            let stored = precise_point(hit.to_array(), "Cannot store the axis intersection.")?;
            if (Vec3::from_array(stored) - hit).dot(radial).abs() >= 1e-8 {
                return Err(invalid());
            }
            cut.insert(pair([a, b]), mesh.points.len());
            kept.push(mesh.points.len());
            mesh.points.push(stored);
            side.push(0.);
        }
    }
    if kept.len() < 3 || kept.iter().filter(|&&i| side[i] == 0.).count() != 2 {
        return Err(invalid());
    }
    let mut remove = Vec::new();
    for (i, e) in mesh.edges.iter_mut().enumerate() {
        if let Some(&hit) = cut.get(&pair(*e)) {
            let k = usize::from(side[e[1]] < 0.);
            e[k] = hit;
        } else if side[e[0]] <= 0. && side[e[1]] <= 0. {
            remove.push(i);
        }
    }
    changes.extend(consume_edges(mesh, attrs, mesh.edges.len(), &remove, &[]));
    let retired = side
        .iter()
        .enumerate()
        .filter_map(|(v, &d)| (d < 0.).then_some(v))
        .collect::<Vec<_>>();
    let map = compact(&mut mesh.points, &retired);
    compact(side, &retired);
    changes.extend(
        retired
            .iter()
            .map(|&v| relation(ElementKind::Vertex, v, vec![])),
    );
    for v in mesh.edges.iter_mut().flatten().chain(&mut kept) {
        *v = map[*v].ok_or_else(invalid)?;
    }
    mesh.faces[0][0] = kept;
    Ok(())
}
