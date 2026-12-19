// SPDX-License-Identifier: GPL-3.0-or-later
//! A tagged circle can have dihedrals smaller than the general stitcher's
//! plane and smoothing cutoffs. Only protect an entire isolated cylinder.
use crate::hlr_merge::{cross, dot};
use pyo3::{prelude::*, types::PySet};
use std::collections::{HashMap, HashSet};

type Point = [f64; 3];
type Id = usize;
fn id(obj: &Bound<'_, PyAny>) -> Id {
    obj.as_ptr() as Id
}
fn ids(items: &Bound<'_, PyAny>) -> PyResult<Vec<Id>> {
    items.try_iter()?.map(|x| Ok(id(&x?))).collect()
}
fn pair(a: Id, b: Id) -> [Id; 2] {
    [a.min(b), a.max(b)]
}
fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|k| a[k] - b[k])
}
fn length(p: Point) -> f64 {
    dot(p, p).sqrt()
}
fn center(ps: &[Point]) -> Point {
    std::array::from_fn(|k| ps.iter().map(|p| p[k]).sum::<f64>() / ps.len() as f64)
}

// Adjacent walls of a regular n-gon first exceed cos(turn) = .999 at
// n = 141. Limit the exception to the workbench's radial input range.
const SIDES: std::ops::RangeInclusive<usize> = 141..=1024;

struct Axis {
    start: Point,
    end: Point,
    unit: Point,
}

// Fit the first harmonic of the ordered ring in 3D. A true circle has
// equal perpendicular coefficients. Check *every* corner on both rims,
// with the mates taken from the live side edges, never a nearest match.
fn cylinder_axis(a: &[Point], b: &[Point]) -> Option<Axis> {
    let n = a.len();
    if !SIDES.contains(&n) || b.len() != n || !a.iter().chain(b).flatten().all(|x| x.is_finite()) {
        return None;
    }
    let (start, end) = (center(a), center(b));
    let step = std::f64::consts::TAU / n as f64;
    let angles: Vec<_> = (0..n).map(|i| (step * i as f64).sin_cos()).collect();
    let (mut u, mut v) = ([0.; 3], [0.; 3]);
    for (&p, &(s, c)) in a.iter().zip(&angles) {
        let d = sub(p, start);
        for k in 0..3 {
            u[k] += d[k] * c;
            v[k] += d[k] * s;
        }
    }
    let u = u.map(|x| 2. * x / n as f64);
    let v = v.map(|x| 2. * x / n as f64);
    let r = length(u);
    let extent = a.iter().chain(b).flatten().fold(r, |s, x| s.max(x.abs()));
    // QVector3D rounds to f32. Never allow enough slack to flatten a
    // genuine turn, even on a small circle far from the model origin.
    let tol = (8. * f64::from(f32::EPSILON) * extent).min(0.35 * r * (1. - step.cos()));
    if r <= 0. || (length(v) - r).abs() > tol || dot(u, v).abs() > r * tol {
        return None;
    }
    let normal = cross(u, v);
    let unit = normal.map(|x| x / length(normal));
    let offset = sub(end, start);
    let height = dot(offset, unit);
    if height.abs() <= 4. * tol || length(sub(offset, unit.map(|x| x * height))) > tol {
        return None;
    }
    for ((&p, &q), (s, c)) in a.iter().zip(b).zip(angles) {
        let d = std::array::from_fn(|k| u[k] * c + v[k] * s);
        if length(sub(sub(p, start), d)) > tol || length(sub(sub(q, end), d)) > tol {
            return None;
        }
    }
    Some(Axis { start, end, unit })
}

struct Sweep {
    cap: Id,
    edges: HashSet<Id>,
    faces: HashSet<Id>,
}

fn authored(
    new_faces: &Bound<'_, PySet>,
    commands: &Bound<'_, PyAny>,
    cap_cmd: &Bound<'_, PyAny>,
) -> PyResult<Option<Sweep>> {
    if cap_cmd.is_none() {
        return Ok(None);
    }
    let hist = commands.py().import("core.history")?;
    let edge_cmd = hist.getattr("AddEdgeCommand")?;
    let face_cmd = hist.getattr("AddFaceCommand")?;
    let cap = id(&cap_cmd.getattr("face")?);
    let mut faces = HashSet::new();
    let mut edges = HashSet::new();
    let mut found_cap = false;
    for cmd in commands.try_iter()? {
        let cmd = cmd?;
        if cmd.is_instance(&edge_cmd)? {
            let edge = cmd.getattr("edge")?;
            if edge.is_none() || !cmd.getattr("_owned")?.is_truthy()? || !edges.insert(id(&edge)) {
                return Ok(None);
            }
        } else if cmd.is_instance(&face_cmd)? {
            let face = cmd.getattr("face")?;
            if !new_faces.contains(&face)? || !faces.insert(id(&face)) {
                return Ok(None);
            }
            if cmd.is(cap_cmd) {
                found_cap = true;
                continue;
            }
            // Reject even one welded substitution. These quads cover
            // every coordinate of the cap as well as the source ring.
            let vertices = cmd.getattr("vertices")?;
            let actual = face.getattr("vertices")?;
            if vertices.len()? != 4 || actual.len()? != 4 {
                return Ok(None);
            }
            for (a, b) in vertices.try_iter()?.zip(actual.try_iter()?) {
                let bits = |v: Bound<'_, PyAny>| -> PyResult<_> {
                    Ok(v.call_method0("toTuple")?
                        .extract::<[f32; 3]>()?
                        .map(f32::to_bits))
                };
                if bits(a?)? != bits(b?)? {
                    return Ok(None);
                }
            }
        } else {
            return Ok(None);
        }
    }
    Ok((found_cap && faces.len() == new_faces.len()).then_some(Sweep { cap, edges, faces }))
}

struct Cylinder<'py> {
    axis: Axis,
    risers: Vec<Bound<'py, PyAny>>,
}

// Build incidence from the live loops, then match it against every edge
// and its radial faces. Incidence alone is insufficient: also require a
// bijection between the two disjoint rims and one complete curve per rim
// (the new cap gets its own tag after stitching).
fn inspect<'py>(
    mesh: &Bound<'py, PyAny>,
    base: &Bound<'py, PyAny>,
    fresh: Option<&Sweep>,
) -> PyResult<Option<Cylinder<'py>>> {
    let n = base.getattr("loop")?.len()?;
    let faces = mesh.getattr("faces")?;
    let edges = mesh.getattr("edges")?;
    let vertices = mesh.getattr("vertices")?;
    if !SIDES.contains(&n)
        || faces.len()? != n + 2
        || edges.len()? != 3 * n
        || vertices.len()? != 2 * n
    {
        return Ok(None);
    }
    let mut rims = [Vec::new(), Vec::new()];
    let mut live = HashSet::new();
    let mut radial = HashMap::<[Id; 2], Vec<Id>>::new();
    for face in faces.try_iter()? {
        let f = face?;
        if !live.insert(id(&f)) || !f.getattr("hole_loops")?.is_empty()? {
            return Ok(None);
        }
        let ring = ids(&f.getattr("loop")?)?;
        for (&a, &b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            if a == b {
                return Ok(None);
            }
            radial.entry(pair(a, b)).or_default().push(id(&f));
        }
        if !f.is(base) && fresh.is_some_and(|s| !s.faces.contains(&id(&f))) {
            return Ok(None);
        }
        if ring.len() == n {
            let side = usize::from(!f.is(base));
            if !rims[side].is_empty() || (side == 1 && fresh.is_some_and(|s| s.cap != id(&f))) {
                return Ok(None);
            }
            rims[side] = ring;
        } else if ring.len() != 4 {
            return Ok(None);
        }
    }
    let mut index = HashMap::new();
    for (i, &v) in rims.iter().flatten().enumerate() {
        if index.insert(v, i).is_some() {
            return Ok(None);
        }
    }
    if index.len() != 2 * n || radial.len() != 3 * n {
        return Ok(None);
    }
    let mut points = vec![[0.; 3]; 2 * n];
    let mut unseen = index.clone();
    for v in vertices.try_iter()? {
        let v = v?;
        let Some(i) = unseen.remove(&id(&v)) else {
            return Ok(None);
        };
        points[i] = v
            .getattr("position")?
            .call_method0("toTuple")?
            .extract::<[f32; 3]>()?
            .map(f64::from);
    }
    let mut curves = [None; 2];
    let mut mates = vec![None; n];
    let mut taken = vec![false; n];
    let mut risers = Vec::with_capacity(n);
    for e in edges.try_iter()? {
        let e = e?;
        let a = id(&e.getattr("v0")?);
        let b = id(&e.getattr("v1")?);
        let Some(expected) = radial.remove(&pair(a, b)) else {
            return Ok(None);
        };
        let actual = ids(&e.getattr("faces")?)?;
        if expected.len() != 2
            || actual.len() != 2
            || expected[0] == expected[1]
            || pair(expected[0], expected[1]) != pair(actual[0], actual[1])
        {
            return Ok(None);
        }
        let (Some(&i), Some(&j)) = (index.get(&a), index.get(&b)) else {
            return Ok(None);
        };
        let [lo, hi] = pair(i, j);
        if fresh.is_some_and(|s| s.edges.contains(&id(&e)) != (hi >= n)) {
            return Ok(None);
        }
        let tag = e.getattr("curve")?;
        if lo < n && hi >= n {
            if !tag.is_none() || taken[hi - n] || mates[lo].replace(points[hi]).is_some() {
                return Ok(None);
            }
            taken[hi - n] = true;
            risers.push(e);
        } else if hi < n || fresh.is_none() {
            let Ok(cid) = tag.extract::<i64>() else {
                return Ok(None);
            };
            if cid <= 0 || *curves[lo / n].get_or_insert(cid) != cid {
                return Ok(None);
            }
        } else if !tag.is_none() {
            return Ok(None);
        }
    }
    if curves[0].is_none() || curves[0] == curves[1] || risers.len() != n {
        return Ok(None);
    }
    let Some(mates) = mates.into_iter().collect::<Option<Vec<_>>>() else {
        return Ok(None);
    };
    Ok(cylinder_axis(&points[..n], &mates).map(|axis| Cylinder { axis, risers }))
}

#[pyfunction]
pub(crate) fn pushpull_cylinder_risers<'py>(
    mesh: &Bound<'py, PyAny>,
    new_faces: &Bound<'py, PySet>,
    base: &Bound<'py, PyAny>,
    commands: &Bound<'py, PyAny>,
    cap_command: &Bound<'py, PyAny>,
) -> PyResult<Vec<Bound<'py, PyAny>>> {
    let n = base.getattr("loop")?.len()?;
    if !SIDES.contains(&n) || new_faces.len() != n + 1 || mesh.getattr("faces")?.len()? != n + 2 {
        return Ok(Vec::new());
    }
    let Some(sweep) = authored(new_faces, commands, cap_command)? else {
        return Ok(Vec::new());
    };
    if sweep.edges.len() != 2 * n {
        return Ok(Vec::new());
    }
    Ok(inspect(mesh, base, Some(&sweep))?
        .map(|c| c.risers)
        .unwrap_or_default())
}

#[pyfunction]
pub(crate) fn pushpull_cylinder_levels(
    mesh: &Bound<'_, PyAny>,
    cap: &Bound<'_, PyAny>,
    normal: Point,
) -> PyResult<Option<(f64, f64)>> {
    let Some(c) = inspect(mesh, cap, None)? else {
        return Ok(None);
    };
    let axis = c.axis;
    if !normal.iter().all(|x| x.is_finite())
        || (length(normal) - 1.).abs() > 1e-5
        || dot(axis.unit, normal).abs() < 0.99999
    {
        return Ok(None);
    }
    Ok(Some((dot(axis.start, normal), dot(axis.end, normal))))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ring(n: usize, z: f64) -> Vec<Point> {
        (0..n)
            .map(|i| {
                let (s, c) = (std::f64::consts::TAU * i as f64 / n as f64).sin_cos();
                [23. + c, -7. + s, z].map(|x| f64::from(x as f32))
            })
            .collect()
    }
    #[test]
    fn float_rings_keep_both_sweep_directions() {
        for n in [141, 512, 574, 628, 629, 768, 1024] {
            for z in [3.5, 2.5] {
                let a = ring(n, 3.);
                let b = ring(n, z);
                assert!(cylinder_axis(&a, &b).is_some());
                assert!(cylinder_axis(&b, &a).is_some());
            }
        }
    }
    #[test]
    fn malformed_or_non_circular_sweeps_are_ineligible() {
        let a = ring(768, 0.);
        let b = ring(768, 1.);
        assert!(cylinder_axis(&a, &a).is_none());
        assert!(cylinder_axis(&a, &b[1..]).is_none());
        let mut moved = b.clone();
        moved.rotate_left(1);
        assert!(cylinder_axis(&a, &moved).is_none());
        let oval = |p: &Point| [p[0], p[1] * 1.01, p[2]];
        assert!(cylinder_axis(
            &a.iter().map(oval).collect::<Vec<_>>(),
            &b.iter().map(oval).collect::<Vec<_>>()
        )
        .is_none());
        let mut slanted = b.clone();
        for p in &mut slanted {
            p[0] += 0.001;
        }
        assert!(cylinder_axis(&a, &slanted).is_none());
        let mut changed = b;
        for x in [24., f64::NAN, f64::INFINITY] {
            changed[457][0] = x;
            assert!(cylinder_axis(&a, &changed).is_none());
        }
    }
}
