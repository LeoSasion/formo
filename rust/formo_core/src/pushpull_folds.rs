// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, BTreeSet};

type Point = [f32; 3];
type Xy = [u32; 2];
pub(crate) type Wall = [Point; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ineligible {
    ChangedWall,
    UnsupportedSweep,
    AmbiguousTurn,
    VisualBoundary,
}

// The production sharpness policy is unchanged. Near its existing 0.99995
// soft-edge cutoff, a newly retained seam could become a visible hard edge.
// Restrict admission to a conservative subset; do not hide/reclassify edges.
const VISUAL_ADMISSION_LIMIT: f64 = 0.99994;

/// Classify interior risers of a single, vertical, two-level sweep. Caller
/// supplies fresh authored walls and the same live faces after connectivity
/// repair. Before accepting the result it must also verify that each riser
/// has exactly its two expected live wall faces and no other incident face.
/// This routine is not a general coplanarity or crease detector.
pub(crate) fn protected_risers(
    authored: &[Wall],
    realized: &[Wall],
) -> Result<Vec<[Point; 2]>, Ineligible> {
    if authored.len() != realized.len() || authored.len() < 3 {
        return Err(Ineligible::UnsupportedSweep);
    }
    let mut levels = None;
    let mut adjacency = BTreeMap::<Xy, Vec<Xy>>::new();
    for (expected, live) in authored.iter().zip(realized) {
        if expected.map(|p| p.map(f32::to_bits)) != live.map(|p| p.map(f32::to_bits)) {
            return Err(Ineligible::ChangedWall);
        }
        let ([a, b], z) = validate_quad(expected).ok_or(Ineligible::UnsupportedSweep)?;
        if *levels.get_or_insert(z) != z {
            return Err(Ineligible::UnsupportedSweep);
        }
        adjacency.entry(a).or_default().push(b);
        adjacency.entry(b).or_default().push(a);
    }
    if adjacency.values().any(|v| v.len() != 2 || v[0] == v[1]) {
        return Err(Ineligible::UnsupportedSweep);
    }
    // Reject several perimeter loops. Walls borrowed from a different
    // boundary, or holes, are not part of this narrowly checked path.
    let start = *adjacency.keys().next().ok_or(Ineligible::UnsupportedSweep)?;
    let mut seen = BTreeSet::new();
    let mut prev = start;
    let mut at = adjacency[&start][0];
    seen.insert(start);
    while at != start {
        if !seen.insert(at) {
            return Err(Ineligible::UnsupportedSweep);
        }
        let next = adjacency[&at].iter().copied().find(|&x| x != prev)
            .ok_or(Ineligible::UnsupportedSweep)?;
        prev = at;
        at = next;
    }
    if seen.len() != adjacency.len() {
        return Err(Ineligible::UnsupportedSweep);
    }

    let [low, high] = levels.ok_or(Ineligible::UnsupportedSweep)?;
    let mut result = Vec::new();
    for (at, neighbors) in adjacency {
        let [a, b] = [neighbors[0], neighbors[1]];
        if is_proven_fold(at, a, b)? {
            let [x, y] = at.map(f32::from_bits);
            result.push([[x, y, low], [x, y, high]]);
        }
    }
    Ok(result)
}

fn validate_quad(wall: &Wall) -> Option<([Xy; 2], [f32; 2])> {
    if !wall.iter().flatten().all(|n| n.is_finite()) {
        return None;
    }
    let [a, b, c, d] = (*wall).map(|p| [p[0].to_bits(), p[1].to_bits()]);
    let zs = (*wall).map(|p| p[2]);
    // Two vertical and two horizontal edges in either traversal direction.
    let ends = if a != b && a == d && b == c && zs[0] == zs[1] && zs[2] == zs[3] {
        [a, b]
    } else if a != d && a == b && c == d && zs[0] == zs[3] && zs[1] == zs[2] {
        [a, d]
    } else {
        return None;
    };
    let bounds = [zs.into_iter().fold(f32::INFINITY, f32::min),
                  zs.into_iter().fold(f32::NEG_INFINITY, f32::max)];
    (bounds[0] < bounds[1]).then_some((ends, bounds))
}

fn is_proven_fold(at: Xy, a: Xy, b: Xy) -> Result<bool, Ineligible> {
    let as_f64 = |p: Xy| p.map(|n| f64::from(f32::from_bits(n)));
    let [x, y] = as_f64(at);
    let [ax, ay] = as_f64(a);
    let [bx, by] = as_f64(b);
    let (ux, uy, vx, vy) = (ax - x, ay - y, bx - x, by - y);
    let (p, q) = (ux * vy, uy * vx);
    let cross = p - q;
    let dot = ux * vx + uy * vy;
    if cross == 0.0 {
        return if dot < 0.0 { Ok(false) } else { Err(Ineligible::AmbiguousTurn) };
    }
    // Bound the propagated endpoint uncertainty before treating the turn as
    // construction evidence, especially far away from the world origin.
    let eps = 2.0 * f64::from(f32::EPSILON);
    let (ex, ey) = (eps * (ax.abs() + x.abs()), eps * (ay.abs() + y.abs()));
    let (fx, fy) = (eps * (bx.abs() + x.abs()), eps * (by.abs() + y.abs()));
    let bound = ux.abs() * fy + vy.abs() * ex + ex * fy
        + uy.abs() * fx + vx.abs() * ey + ey * fx
        + 8.0 * f64::EPSILON * (p.abs() + q.abs());
    if cross.abs() <= bound {
        return Err(Ineligible::AmbiguousTurn);
    }
    if dot.abs() / (ux.hypot(uy) * vx.hypot(vy)) >= VISUAL_ADMISSION_LIMIT {
        return Err(Ineligible::VisualBoundary);
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sweep(points: &[[f32; 2]], levels: [f32; 2]) -> Vec<Wall> {
        points.iter().zip(points.iter().cycle().skip(1)).map(|(&[x,y], &[u,v])| {
            [[x,y,levels[0]],[u,v,levels[0]],[u,v,levels[1]],[x,y,levels[1]]]
        }).collect()
    }

    fn ring(n: usize) -> Vec<[f32; 2]> {
        (0..n).map(|i| {
            let angle = std::f64::consts::TAU * i as f64 / n as f64;
            let (s,c) = angle.sin_cos();
            [(2.0*c) as f32,(2.0*s) as f32]
        }).collect()
    }

    #[test]
    fn guarded_supported_circle_and_hard_control() {
        for n in [6,512] {
            for levels in [[0.0,2.0],[0.0,-2.0]] {
                for flipped in [false,true] {
                    let mut points = ring(n);
                    if flipped { points.reverse(); }
                    let walls = sweep(&points,levels);
                    assert_eq!(protected_risers(&walls,&walls).unwrap().len(), n);
                }
            }
        }
    }

    #[test]
    fn legitimate_straight_continuation_does_not_get_protected() {
        for off in [0.0,1000.0] {
            let walls = sweep(&[[off,off],[off+1.0,off],[off+2.0,off],[off+2.0,off+1.0],[off,off+1.0]],[0.0,2.0]);
            let risers = protected_risers(&walls,&walls).unwrap();
            assert_eq!(risers.len(),4);
            assert!(risers.iter().all(|e| e[0][0] != off+1.0));
        }
    }

    #[test]
    fn dense_soft_boundary_falls_back_without_any_partial_result() {
        for n in [628,629] {
            let walls = sweep(&ring(n),[0.0,2.0]);
            assert_eq!(protected_risers(&walls,&walls), Err(Ineligible::VisualBoundary));
        }
    }

    #[test]
    fn welded_substitution_falls_back_for_the_whole_transaction() {
        let authored = sweep(&ring(512),[0.0,2.0]);
        let mut actual = authored.clone();
        actual[80][2][0] += 0.00004;
        assert_eq!(protected_risers(&authored,&actual), Err(Ineligible::ChangedWall));
    }

    #[test]
    fn open_or_multi_loop_sweep_is_outside_this_gate() {
        let one = sweep(&ring(6),[0.0,2.0]);
        assert_eq!(protected_risers(&one[..5],&one[..5]), Err(Ineligible::UnsupportedSweep));
        let another = sweep(&ring(6).into_iter().map(|[x,y]|[x+10.0,y]).collect::<Vec<_>>(), [0.0,2.0]);
        let two = [one,another].concat();
        assert_eq!(protected_risers(&two,&two), Err(Ineligible::UnsupportedSweep));
    }

    #[test]
    fn tilted_walls_and_degenerate_levels_are_outside_this_gate() {
        let mut tilted = sweep(&ring(6),[0.0,2.0]);
        for w in &mut tilted { w[3][0] += 0.1; w[2][0] += 0.1; }
        assert_eq!(protected_risers(&tilted,&tilted), Err(Ineligible::UnsupportedSweep));
        let flat = sweep(&ring(6),[0.0,0.0]);
        assert_eq!(protected_risers(&flat,&flat), Err(Ineligible::UnsupportedSweep));
    }
}

use pyo3::{prelude::*, types::PySet};

fn qt_point(p: &Bound<'_, PyAny>) -> PyResult<Point> {
    p.call_method0("toTuple")?.extract()
}

fn point_ring(v: &Bound<'_, PyAny>) -> PyResult<Option<Wall>> {
    let ring = v.try_iter()?.map(|p| qt_point(&p?)).collect::<PyResult<Vec<_>>>()?;
    Ok(ring.try_into().ok())
}

fn rim_segments(points: &[Point]) -> BTreeSet<[Xy; 2]> {
    let xy = |p: &Point| [p[0].to_bits(), p[1].to_bits()];
    points.iter().zip(points.iter().cycle().skip(1)).map(|(a, b)| {
        let mut segment = [xy(a), xy(b)];
        segment.sort_unstable();
        segment
    }).collect()
}

/// Verify an entire edit mesh is one two-level prism, with the same outline
/// on both caps and no extra topology to meet during a cap translation.
#[pyfunction]
pub(crate) fn pushpull_isolated_prism_levels(
    mesh: &Bound<'_, PyAny>,
    cap: &Bound<'_, PyAny>,
) -> PyResult<Option<(f32, f32)>> {
    let cap_vertices = cap.getattr("vertices")?;
    let n = cap_vertices.len()?;
    let faces = mesh.getattr("faces")?;
    let edges = mesh.getattr("edges")?;
    if n < 3 || faces.len()? != n + 2 || edges.len()? != 3 * n
        || mesh.getattr("vertices")?.len()? != 2 * n
    {
        return Ok(None);
    }
    let points = |ring: &Bound<'_, PyAny>| -> PyResult<Vec<Point>> {
        ring.try_iter()?.map(|p| qt_point(&p?)).collect()
    };
    let cap_points = points(&cap_vertices)?;
    let level = cap_points[0][2];
    if cap_points.iter().any(|p| p[2] != level) {
        return Ok(None);
    }
    let outline = rim_segments(&cap_points);
    let mut other_level = None;
    let mut found_cap = false;
    let mut walls = Vec::with_capacity(n);
    let mut wall_segments = BTreeSet::new();
    for face in faces.try_iter()? {
        let face = face?;
        if !face.getattr("hole_loops")?.is_empty()? {
            return Ok(None);
        }
        if face.is(cap) {
            found_cap = true;
            continue;
        }
        let ring = points(&face.getattr("vertices")?)?;
        if let Some(z) = ring.first().map(|p| p[2])
            .filter(|z| *z != level && ring.iter().all(|p| p[2] == *z))
        {
            if other_level.replace(z).is_some() || ring.len() != n
                || rim_segments(&ring) != outline
            {
                return Ok(None);
            }
            continue;
        }
        let Ok(wall) = Wall::try_from(ring) else { return Ok(None); };
        let Some((mut segment, _)) = validate_quad(&wall) else { return Ok(None); };
        segment.sort_unstable();
        wall_segments.insert(segment);
        walls.push(wall);
    }
    let Some(other_level) = other_level else { return Ok(None); };
    if !found_cap || wall_segments != outline || walls.len() != n
        || walls.iter().flatten().any(|p| p[2] != level && p[2] != other_level)
        || !protected_risers(&walls, &walls).is_ok_and(|risers| !risers.is_empty())
    {
        return Ok(None);
    }
    for edge in edges.try_iter()? {
        if edge?.getattr("faces")?.len()? != 2 {
            return Ok(None);
        }
    }
    Ok(Some((level, other_level)))
}

#[pyfunction]
pub(crate) fn pushpull_protected_risers<'py>(
    mesh: &Bound<'py, PyAny>,
    new_faces: &Bound<'py, PySet>,
    base: &Bound<'py, PyAny>,
    commands: &Bound<'py, PyAny>,
    cap_command: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PySet>> {
    let py = mesh.py();
    let empty = || PySet::empty(py);
    let faces = mesh.getattr("faces")?;
    if cap_command.is_none() || !base.getattr("hole_loops")?.is_empty()? ||
        faces.len()? != new_faces.len() + 1
    {
        return empty();
    }
    let live = faces.try_iter()?.map(|f| f.map(|f| f.as_ptr() as usize))
        .collect::<PyResult<BTreeSet<_>>>()?;
    let cap = cap_command.getattr("face")?;
    if !live.contains(&(base.as_ptr() as usize)) || !live.contains(&(cap.as_ptr() as usize))
        || !new_faces.contains(&cap)? || !cap.getattr("hole_loops")?.is_empty()?
    {
        return empty();
    }

    let cls = py.import("core.history")?.getattr("AddFaceCommand")?;
    let mut authored = Vec::new();
    let mut realized = Vec::new();
    let mut used_faces = BTreeSet::new();
    let mut incidence = BTreeMap::<Xy, (Vec<usize>, Vec<Bound<'py, PyAny>>)>::new();
    for cmd in commands.try_iter()? {
        let cmd = cmd?;
        if cmd.is(cap_command) || !cmd.is_instance(&cls)? {
            continue;
        }
        let face = cmd.getattr("face")?;
        let id = face.as_ptr() as usize;
        if !live.contains(&id) || !new_faces.contains(&face)? || !used_faces.insert(id)
            || !face.getattr("hole_loops")?.is_empty()?
        {
            return empty();
        }
        let Some(expected) = point_ring(&cmd.getattr("vertices")?)? else { return empty(); };
        let Some(actual) = point_ring(&face.getattr("vertices")?)? else { return empty(); };
        let Some((ends, _)) = validate_quad(&actual) else { return empty(); };
        authored.push(expected);
        realized.push(actual);
        for xy in ends {
            let entry = incidence.entry(xy).or_default();
            entry.0.push(id);
            if entry.1.is_empty() {
                for v in face.getattr("loop")?.try_iter()? {
                    let v = v?;
                    let [x, y, _z] = qt_point(&v.getattr("position")?)?;
                    if [x.to_bits(), y.to_bits()] == xy {
                        entry.1.push(v);
                    }
                }
            }
        }
    }
    if used_faces.len()+1 != new_faces.len() {
        return empty();
    }
    let Ok(protected) = protected_risers(&authored, &realized) else { return empty(); };
    let protected = protected.iter().map(|e| [e[0][0].to_bits(),e[0][1].to_bits()])
        .collect::<BTreeSet<_>>();
    let mut result = Vec::new();
    for (xy,(ids,vertices)) in incidence {
        let [v0,v1] = vertices.as_slice() else { return empty(); };
        let edge = mesh.call_method1("find_edge",(v0,v1))?;
        if edge.is_none() { return empty(); }
        let radial = edge.getattr("faces")?;
        let actual = radial.try_iter()?.map(|f| f.map(|f| f.as_ptr() as usize))
            .collect::<PyResult<BTreeSet<_>>>()?;
        if radial.len()? != 2 || actual != ids.into_iter().collect() {
            return empty();
        }
        if protected.contains(&xy) { result.push(edge); }
    }
    PySet::new(py,result)
}

#[pyfunction]
pub(crate) fn pushpull_region_crosses_fold(
    mesh: &Bound<'_, PyAny>,
    faces: &Bound<'_, PySet>,
    protected: &Bound<'_, PySet>,
) -> PyResult<bool> {
    let mut seen = BTreeSet::new();
    for face in faces.iter() {
        // Eligible sweep walls have no holes. If a region gains a hole
        // after some successful merges, check the inner boundaries too.
        let outer = face.getattr("loop")?;
        let holes = face.getattr("hole_loops")?.try_iter()?;
        for ring in std::iter::once(Ok(outer)).chain(holes) {
            let ring = ring?.try_iter()?.collect::<PyResult<Vec<_>>>()?;
            for (a,b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                let edge = mesh.call_method1("find_edge",(a,b))?;
                if protected.contains(&edge)? && !seen.insert(edge.as_ptr() as usize) {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}
