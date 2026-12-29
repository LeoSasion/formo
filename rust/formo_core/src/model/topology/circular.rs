// SPDX-License-Identifier: GPL-3.0-or-later
//! Ordered wire roles retain the authored circles. Prove their host holes
//! and any connecting walls from directed incidences, never from face slots.
use super::connectivity::SurfaceGraph;
use crate::model::{
    explicit::{boundary, plane},
    geometry::{Point, Radial, WireMesh},
    Result,
};
use formo_api::{EdgeUse, Failure};
use sculta_core::math::Vec3;
use std::ops::Range;

fn invalid() -> Failure {
    Failure::new(
        "circle",
        "Keep a full circular panel with a clear opposite face.",
    )
}

fn run(edges: &[[usize; 2]], roles: &[u8], role: u8) -> Option<Range<usize>> {
    if edges.len() != roles.len() {
        return None;
    }
    let first = roles.iter().position(|&r| r == role)?;
    let n = roles[first..].iter().take_while(|&&r| r == role).count();
    if !(12..=256).contains(&n) {
        return None;
    }
    let row = &edges[first..first + n];
    (row[0][0] == row[n - 1][1] && row.windows(2).all(|w| w[0][1] == w[1][0]))
        .then_some(first..first + n)
}

pub(in crate::model) fn closed(edges: &[[usize; 2]], roles: &[u8]) -> bool {
    // The support's ordinary boundaries always precede the appended rim.
    // A stand-alone circle or swept profile retains its own source path.
    roles.first() == Some(&0) && run(edges, roles, 1).is_some()
}

pub(super) fn panel(wire: &WireMesh) -> Option<usize> {
    let range = run(&wire.edges, &wire.edge_roles, 1)?;
    if range.end != wire.edges.len() {
        return None;
    }
    let rim = &wire.edges[range];
    wire.faces
        .iter()
        .position(|face| boundary(face).eq(rim.iter().copied()))
}

// Verify the full signed progression, not just a radius or three samples.
// The raw command gets no file-rounding allowance.
pub(super) fn regular(points: &[Point], stored: bool) -> Result<()> {
    let n = points.len();
    if !(12..=256).contains(&n) || points.iter().flatten().any(|v| !v.is_finite()) {
        return Err(invalid());
    }
    let (base, normal, _) = plane(points, &(0..n).collect::<Vec<_>>())?;
    let offset = points
        .iter()
        .fold(Vec3::ZERO, |sum, &p| sum + (Vec3::from_array(p) - base))
        / n as f64;
    let radius = offset.len();
    if !radius.is_finite() || radius <= 0.0001 {
        return Err(invalid());
    }
    let u = offset * (-1. / radius);
    let v = normal.cross(u);
    let radial = Radial {
        radius,
        height: 0.,
        sides: n as u32,
        smooth: true,
    };
    let tol = if stored {
        let extent = points
            .iter()
            .flatten()
            .map(|v| v.abs())
            .fold(radius, f64::max);
        (extent * 3e-7).min(radius * 1e-5).min(0.00005)
    } else {
        (radius * 1e-10).clamp(1e-11, 1e-8)
    };
    for (i, &p) in points.iter().enumerate() {
        let [x, y] = radial.vertex(i as u32);
        let error = ((Vec3::from_array(p) - base) - offset - u * x - v * y).len();
        if !error.is_finite() || error >= tol {
            return Err(invalid());
        }
    }
    Ok(())
}

// Each chord belongs to exactly one directed hole on the same support
// and to one opposite outer loop (the panel or a distinct reveal).
fn rim(
    graph: &SurfaceGraph<'_>,
    edges: Range<usize>,
    front: bool,
    degree: u32,
) -> Result<(EdgeUse, Vec<EdgeUse>)> {
    let mut host = None;
    let mut other = Vec::with_capacity(edges.len());
    let mut points = Vec::with_capacity(edges.len());
    let n = edges.len();
    for e in edges {
        let hole = graph.uses[e]
            .iter()
            .map(|&i| graph.corners.at(i))
            .find(|u| u.ring != 0 && u.reversed == front)
            .ok_or_else(invalid)?;
        let twin = graph.twin(hole).ok_or_else(invalid)?;
        let a = graph.mesh.edges[e][0];
        if twin.ring != 0
            || graph.mesh.faces[hole.face][hole.ring].len() != n
            || graph.corners.degree(a) != degree
            || host.is_some_and(|u: EdgeUse| (u.face, u.ring) != (hole.face, hole.ring))
        {
            return Err(invalid());
        }
        points.push(graph.mesh.points[a]);
        other.push(twin);
        host = Some(hole);
    }
    regular(&points, true)?;
    Ok((host.ok_or_else(invalid)?, other))
}

// The writer appends a complete front run, then (only on through cut)
// a far run followed by its straight connectors. On FM read, undo just
// the wall strip on this local graph and replay the ordinary sweep proof.
pub(in crate::model) fn verify(wire: &WireMesh, roles: &[u8]) -> Result<()> {
    let front = run(&wire.edges, roles, 1).ok_or_else(invalid)?;
    let n = front.len();
    let through = front.end != roles.len();
    if roles[..front.start].iter().any(|&r| r != 0)
        || (through
            && (run(&wire.edges, roles, 2) != Some(front.end..front.end + n)
                || roles.len() != front.end + 2 * n
                || roles[front.end + n..].iter().any(|&r| r != 0)))
    {
        return Err(invalid());
    }
    let mut m = super::local_wire(wire)?;
    if !m.hidden.is_empty() || !m.soft.is_empty() {
        return Err(invalid());
    }
    m.curved.clear();
    let g = SurfaceGraph::read(&m)?;
    let (host, near) = rim(&g, front.clone(), true, if through { 3 } else { 2 })?;
    let panel: Vec<_> = m.edges[front.clone()].iter().map(|e| e[0]).collect();
    if !through {
        let face = near[0].face;
        if m.faces[face] != [panel] || super::pull_target(&m, face, false)?.stop.is_none() {
            return Err(invalid());
        }
        return Ok(());
    }
    let (opposite, far) = rim(&g, front.end..front.end + n, false, 3)?;
    if host.face == opposite.face {
        return Err(invalid());
    }
    let mut walls = vec![false; m.faces.len()];
    for (a, b) in near.into_iter().zip(far) {
        let (_, other) = g.across_quad(a).ok_or_else(invalid)?;
        if other.edge != b.edge
            || other.face != b.face
            || std::mem::replace(&mut walls[a.face], true)
        {
            return Err(invalid());
        }
    }
    let first = m.points.len().checked_sub(n).ok_or_else(invalid)?;
    for (i, e) in m.edges[front.end..front.end + n].iter().enumerate() {
        if e[0] != first + i {
            return Err(invalid());
        }
    }
    let back = m.points.split_off(first);
    m.edges.truncate(front.end);
    m.faces[opposite.face].remove(opposite.ring);
    let target = walls[..opposite.face].iter().filter(|&&wall| !wall).count();
    let mut remove = walls.into_iter();
    m.faces.retain(|_| !remove.next().unwrap());
    if m.edges
        .iter()
        .flatten()
        .chain(m.faces.iter().flatten().flatten())
        .any(|&v| v >= first)
    {
        return Err(invalid());
    }
    let face = m.faces.len();
    m.faces.push(vec![panel]);
    let stop = super::pull_target(&m, face, false)?
        .stop
        .ok_or_else(invalid)?;
    let graph = SurfaceGraph::read(&m)?;
    let plan = super::pull::prepare(
        &graph,
        face,
        -stop.depth_m,
        false,
        &Default::default(),
        None,
    )?;
    if plan.back != Some(target) || plan.cap != back {
        return Err(invalid());
    }
    Ok(())
}
