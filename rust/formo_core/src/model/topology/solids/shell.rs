// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use std::collections::BTreeMap;

pub(super) struct Shells {
    pub reverse: Vec<bool>,
    pub external: Vec<bool>,
}
impl Shells {
    pub fn outward(&self) -> Result<()> {
        if self.reverse.iter().any(|&reverse| reverse) {
            return Err(precision());
        }
        Ok(())
    }
}

// A closed edge fan alone allows two separate shells touching at a vertex.
// Walk the link of each vertex and require a single cycle.
fn closed(g: &SurfaceGraph<'_>) -> Result<()> {
    if g.mesh.faces.is_empty()
        || g.uses.iter().any(|uses| uses.len() != 2)
        || (0..g.mesh.faces.len()).any(|f| !g.oriented(f))
    {
        return Err(invalid());
    }
    let mut links = vec![BTreeMap::new(); g.mesh.points.len()];
    for rings in &g.mesh.faces {
        for ring in rings {
            for i in 0..ring.len() {
                let v = ring[i];
                let prev = ring[(i + ring.len() - 1) % ring.len()];
                if links[v].insert(prev, ring[(i + 1) % ring.len()]).is_some() {
                    return Err(invalid());
                }
            }
        }
    }
    for mut link in links {
        let start = *link.keys().next().ok_or_else(invalid)?;
        let mut last = start;
        while let Some(next) = link.remove(&last) {
            last = next;
        }
        if start != last || !link.is_empty() {
            return Err(invalid());
        }
    }
    Ok(())
}

// Signed solid angles of oriented polygon fans give the winding number
// even for a concave face with holes. Disjoint shells are verified first.
fn encloses(mesh: &MeshTopology, faces: &[usize], sample: Vec3) -> Result<bool> {
    let mut sum = 0.;
    for &i in faces {
        let (o, n, _) = support(&mesh.points, &mesh.faces[i][0])?;
        if (sample - o).dot(n).abs() < 1e-11 {
            continue;
        }
        for ring in &mesh.faces[i] {
            let v = |i: usize| (point(mesh.points[i]) - sample).normalized();
            let a = v(ring[0]);
            for pair in ring[1..].windows(2) {
                let (b, c) = (v(pair[0]), v(pair[1]));
                sum += 2. * a.dot(b.cross(c)).atan2(1. + a.dot(b) + b.dot(c) + c.dot(a));
            }
        }
    }
    let winding = sum.abs() / (4. * std::f64::consts::PI);
    if winding < 1e-6 {
        Ok(false)
    } else if (winding - 1.).abs() < 1e-6 {
        Ok(true)
    } else {
        Err(precision())
    }
}

// A thin concave ring can have a small signed area compared to its
// span. Its area normal amplifies independent FM rounding errors.
// Choose a long chord and the farthest corner from that chord, keeping
// the signed area normal for orientation and the dominant projection.
pub(super) fn support(points: &[Point], ring: &[usize]) -> Result<(Vec3, Vec3, usize)> {
    let (_, normal, axis) = plane(points, ring)?;
    // Break ties geometrically so changing a ring's starting corner or
    // numbering cannot change the recovered support.
    let order = |a: &Vec3, b: &Vec3| {
        a.to_array()
            .partial_cmp(&b.to_array())
            .unwrap_or(std::cmp::Ordering::Equal)
    };
    let origin = ring
        .iter()
        .map(|&v| point(points[v]))
        .min_by(order)
        .ok_or_else(invalid)?;
    let arms = ring.iter().map(|&v| point(points[v]) - origin);
    let longest = |a: &Vec3, b: &Vec3| a.dot(*a).total_cmp(&b.dot(*b)).then_with(|| order(a, b));
    let u = arms.clone().max_by(longest).ok_or_else(invalid)?;
    let mut n = arms
        .map(|v| u.cross(v))
        .max_by(longest)
        .ok_or_else(invalid)?
        .normalized();
    if n.dot(normal) < 0. {
        n = n * -1.;
    }
    if !n.dot(normal).is_finite() || n.dot(normal) < 0.999999 {
        return Err(precision());
    }
    Ok((origin, n, axis))
}

pub(super) fn check(mesh: &MeshTopology, requested: &[Point]) -> Result<Shells> {
    let g = SurfaceGraph::read(mesh)?;
    closed(&g)?;
    let mut parts = BTreeMap::<usize, Vec<usize>>::new();
    for (f, &label) in g.components().iter().enumerate() {
        let rings = &mesh.faces[f];
        validate(&mesh.points, rings, false)?;
        let (o, n, _) = support(requested, &rings[0])?;
        // A previously clipped side may contain several independently
        // rounded corners. Bound deviation by a file-coordinate ULP and
        // the same absolute half-weld budget, both before and after storage.
        let (stored, sn, _) = support(&mesh.points, &rings[0])?;
        let scale = rings
            .iter()
            .flatten()
            .flat_map(|&v| requested[v])
            .map(f64::abs)
            .fold(0., f64::max);
        let tolerance = (scale * f32::EPSILON as f64).clamp(1e-10, 0.00005);
        if sn.dot(n) < 0.999999
            || rings.iter().flatten().any(|&v| {
                (point(requested[v]) - o).dot(n).abs() >= tolerance
                    || (point(mesh.points[v]) - stored).dot(sn).abs() >= tolerance
            })
        {
            return Err(precision());
        }
        parts.entry(label).or_default().push(f);
    }
    if parts.len() > 256 {
        return Err(limit());
    }
    linked::validate_shell(&g, requested)?;
    let mut reverse = vec![false; mesh.faces.len()];
    let mut external = vec![false; mesh.faces.len()];
    for (&label, faces) in &parts {
        let origin = point(mesh.points[mesh.faces[faces[0]][0][0]]);
        let mut enclosing = 0;
        for (&other, rows) in &parts {
            if label != other && encloses(mesh, rows, origin)? {
                enclosing += 1;
            }
        }
        let mut vol = 0.;
        let local = |v: usize| point(mesh.points[v]) - origin;
        for &f in faces {
            for ring in &mesh.faces[f] {
                for pair in ring[1..].windows(2) {
                    vol += local(ring[0]).dot(local(pair[0]).cross(local(pair[1])));
                }
            }
        }
        if vol.abs() < 1e-12 {
            return Err(precision());
        }
        for &f in faces {
            reverse[f] = (vol < 0.) != (enclosing % 2 == 1);
            external[f] = enclosing == 0;
        }
    }
    Ok(Shells { reverse, external })
}
