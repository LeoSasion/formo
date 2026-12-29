// SPDX-License-Identifier: GPL-3.0-or-later
//! Join one side of a partition to an ordered interval of the outer loop.
//! All incident loops are split together, including floor junctions.
use super::{
    boundary, pair, planar, project, size, unsupported, MeshTopology, Point, Rect, Result, WELD,
};
use formo_api::{Failure, MeshAttributes, Relation};
use sculta_core::math::{Aabb, Vec3};

use super::chain::Chain;
use std::collections::HashSet;

pub(super) struct Span {
    pub chain: Chain,
    pub corners: [Point; 4],
}

/// Recover the directed contact side for viewport visibility checks. The
/// commit additionally validates clearance, other loops and swept contacts.
pub(in crate::model) fn rectangle_rim(
    wire: &super::WireMesh,
    face: usize,
    diagonal: [Point; 2],
    editable: impl Fn(usize) -> bool,
) -> Result<Option<([Point; 4], Vec<usize>)>> {
    let outer = wire.faces.get(face).ok_or_else(unsupported)?;
    let Ok(frame) = Rect::support(&wire.points, outer) else {
        return Ok(None);
    };
    let k = frame.axis;
    let [mut low, mut high] = super::WireMesh::bounds_of(&diagonal);
    low[k] = frame.low[k];
    high[k] = frame.low[k];
    let mut area = Rect { low, high, ..frame };
    let Some(raw) = Span::matching(&wire.points, outer, area, None)? else {
        return Ok(None);
    };
    area.check_span()?;
    area.low = super::precise_point(low, super::PRECISION)?;
    area.high = super::precise_point(high, super::PRECISION)?;
    let stored = Span::matching(&wire.points, outer, area, None)?.ok_or_else(size)?;
    if stored.chain != raw.chain {
        return Err(size());
    }
    let mut needed = stored.chain.edges().map(pair).collect::<HashSet<_>>();
    for (i, &edge) in wire.edges.iter().enumerate() {
        if needed.remove(&pair(edge)) && (wire.flags(i) != 0 || !editable(i)) {
            return Err(unsupported());
        }
    }
    if !needed.is_empty() {
        return Err(unsupported());
    }
    Ok(Some((stored.corners, stored.chain.vertices)))
}

impl Span {
    fn matching(
        points: &[Point],
        outer: &[usize],
        local: Rect,
        existing: Option<usize>,
    ) -> Result<Option<Self>> {
        let mut selected = None;
        for (j, edge) in boundary(outer).enumerate() {
            if existing.is_some() && j + 1 != outer.len() {
                continue;
            }
            let [p, q] = edge.map(|i| points[i]);
            let mut corners = local.corners();
            for _ in 0..4 {
                let [a, b, _, _] = corners;
                let [u, v] = local.axes();
                let (along, across) = if a[u] == b[u] { (v, u) } else { (u, v) };
                if p[across] == q[across] && (a[across] - p[across]).abs() < WELD / 2. {
                    let mut snapped = corners;
                    snapped[0][across] = p[across];
                    snapped[1][across] = p[across];
                    if let Some(chain) =
                        Chain::locate(points, outer, j, [snapped[0], snapped[1]], along)
                    {
                        // During a move only the old, reconstructed interval is
                        // available. Neither end may absorb another split.
                        if existing.is_some()
                            && (chain.vertices.len() != 2 || chain.neighbors != [None, None])
                        {
                            return Err(size());
                        }
                        if selected
                            .replace(Self {
                                chain,
                                corners: snapped,
                            })
                            .is_some()
                        {
                            return Err(unsupported());
                        }
                        break;
                    }
                }
                corners.rotate_left(1);
            }
        }
        Ok(selected)
    }


    /// Match one straight boundary interval in the original direction. For a
    /// width change restore just the replaced span for the containment test.
    pub(super) fn locate(
        m: &MeshTopology,
        face: usize,
        area: Rect,
        existing: Option<usize>,
    ) -> Result<Self> {
        let ring = &m.faces[face][0];
        let support = Rect::support(&m.points, ring)?;
        if area.axis != support.axis {
            return Err(unsupported());
        }
        let outline;
        let outer = if let Some(start) = existing {
            if ring.len() < 7 {
                return Err(unsupported());
            }
            outline = (4..ring.len())
                .map(|i| ring[(start + i) % ring.len()])
                .collect::<Vec<_>>();
            &outline[..]
        } else {
            ring
        };
        let mut local = area;
        let k = area.axis;
        local.low[k] = support.low[k];
        local.high[k] = support.low[k];
        local.sign = support.sign;
        local.check_span()?;
        let span = Self::matching(&m.points, outer, local, existing)?.ok_or_else(size)?;
        let [low, high] = super::WireMesh::bounds_of(&span.corners);
        let rect = Rect { low, high, ..local };
        // Exclude only the contact chain and its two verified tangents. All other margins and holes are
        // checked both before and after storage rounding.
        rect.clearance(m, face, Some(0))?;
        let extended = rect.enlarged();
        let bbox = Aabb {
            min: Vec3::from_array(extended.low),
            max: Vec3::from_array(extended.high),
        };
        let edges = span
            .chain
            .edges()
            .chain(span.chain.tangents())
            .collect::<HashSet<_>>();
        if boundary(outer).any(|edge| {
            !edges.contains(&edge)
                && super::super::volume::meets_segment(&bbox, edge.map(|v| m.points[v]))
        }) {
            return Err(size());
        }
        let xy = outer
            .iter()
            .map(|&i| project(m.points[i], k))
            .collect::<Vec<_>>();
        if !planar::inside::<Failure>(&xy, project(bbox.center().to_array(), k), |_, _| Ok(false))?
        {
            return Err(size());
        }
        Ok(span)
    }

    pub(super) fn cut(
        &self,
        m: &mut MeshTopology,
        face: usize,
        attrs: &mut MeshAttributes,
    ) -> Result<Cut> {
        use super::super::edit::split_at;
        let mut base = self.chain.vertices.clone();
        let last = base.len() - 1;
        let [a, b, c, d] = self.corners;
        let mut cuts = [(0, a), (1, b)];
        // Keep the old first-use order for two cuts on the same edge.
        if last == 1 && m.edges.iter().any(|&e| e == [base[last], base[0]]) {
            cuts.reverse();
        }
        let mut changes = Vec::<Relation>::new();
        for (side, point) in cuts {
            if self.chain.neighbors[side].is_some() {
                continue;
            }
            let i = if side == 0 { 0 } else { last - 1 };
            let ends = pair([base[i], base[i + 1]]);
            let index = m
                .edges
                .iter()
                .position(|&e| pair(e) == ends)
                .ok_or_else(unsupported)?;
            base[side * last] = m.points.len();
            let (link, _) = split_at(m, index, point, attrs)?;
            if let Some(first) = changes.iter_mut().find(|r| r.targets.contains(&index)) {
                first.targets.push(link.targets[1]);
            } else {
                changes.push(link);
            }
        }
        let outer = &mut m.faces[face][0];
        let mut at = chain_start(outer, &base).ok_or_else(unsupported)?;
        if at + last > outer.len() {
            outer.rotate_left(at);
            at = 0;
        }
        let i = m.points.len();
        m.points.extend([d, c]);
        outer.splice(at + 1..at + last, [i, i + 1]);
        Ok(Cut {
            rim: [base[0], i, i + 1, base[last]],
            base,
            changes,
        })
    }
}

pub(super) struct Cut {
    rim: [usize; 4],
    base: Vec<usize>,
    pub changes: Vec<Relation>,
}
impl Cut {
    pub(super) fn check_sides(
        &self,
        m: &mut MeshTopology,
        first_new: usize,
        [a, b, c, d]: [Point; 4],
        axis: usize,
    ) -> Result<()> {
        use super::super::edit::check_panel_sides;
        check_panel_sides(m, self.rim, axis)?;
        let stored = self.rim.map(|i| m.points[i]);
        let requested = [a, d, c, b];
        if requested == stored {
            return Ok(());
        }
        // Check the same incidence before rounding. Keep reused junctions and
        // all their other incident edges exactly at their original positions.
        let install = |m: &mut MeshTopology, points: [Point; 4]| {
            for (i, p) in self.rim.into_iter().zip(points) {
                if i >= first_new {
                    m.points[i] = p;
                }
            }
        };
        install(m, requested);
        let checked = check_panel_sides(m, self.rim, axis);
        install(m, stored);
        checked
    }

    pub fn panel(&self) -> Vec<usize> {
        self.rim
            .iter()
            .rev()
            .chain(&self.base[1..self.base.len() - 1])
            .copied()
            .collect()
    }
}

/// Find a directed chain even if the loop starts between the endpoints.
fn chain_start(ring: &[usize], chain: &[usize]) -> Option<usize> {
    let i = ring.iter().position(|&v| v == chain[0])?;
    (chain.len() <= ring.len()
        && chain
            .iter()
            .enumerate()
            .all(|(k, &v)| ring[(i + k) % ring.len()] == v))
    .then_some(i)
}

/// Match the three reversed panel sides and a straight return. Keep
/// every vertex on the return for support, provenance and floor contacts.
pub(super) fn panel_chain(m: &MeshTopology, ring: &[usize], rim: [usize; 4]) -> Option<Vec<usize>> {
    let n = ring.len();
    if n < 4 {
        return None;
    }
    let [a, left, right, b] = rim;
    let start = ring.iter().position(|&v| v == a)?;
    let v = |i: usize| ring[(start + i) % n];
    if v(n - 1) != left || v(n - 2) != right || v(n - 3) != b {
        return None;
    }
    let k = (0..3).find(|&k| m.points[a][k] != m.points[b][k])?;
    let sign = (m.points[b][k] - m.points[a][k]).signum();
    for i in 1..n - 2 {
        let [p, q] = [v(i - 1), v(i)].map(|j| m.points[j]);
        if (0..3).any(|d| d != k && p[d] != q[d]) || (q[k] - p[k]) * sign <= WELD {
            return None;
        }
    }
    Some((0..n - 2).map(v).collect())
}

fn trace_uses(
    g: &super::SurfaceGraph<'_>,
    face: usize,
    chain: &[usize],
) -> Result<Vec<super::EdgeUse>> {
    let ring = &g.mesh.faces[face][0];
    let at = chain_start(ring, chain).ok_or_else(unsupported)?;
    let corners = g.corners.face(face);
    Ok((0..chain.len() - 1)
        .map(|i| corners[(at + i) % ring.len()])
        .collect())
}

/// Each segment on both skins needs the same oppositely wound supporting
/// face. Other incident faces can still own the segment after the sweep.
fn shared_support(g: &super::SurfaceGraph<'_>, contacts: &[super::EdgeUse]) -> Result<usize> {
    let mut counts = std::collections::HashMap::new();
    for &u in contacts {
        for v in g.adjacent(u).filter(|v| v.reversed != u.reversed) {
            *counts.entry(v.face).or_insert(0usize) += 1;
        }
    }
    let mut matches = counts.into_iter().filter(|(_, n)| *n == contacts.len());
    let (face, _) = matches.next().ok_or_else(unsupported)?;
    if matches.next().is_some() {
        return Err(unsupported());
    }
    Ok(face)
}

/// A vertex-only remnant is not representable in this document format.
/// Never drop a split or fabricate a loose edge to keep its index alive.
fn check_retained(
    g: &super::SurfaceGraph<'_>,
    links: &[usize],
    near: &[usize],
    far: &[usize],
) -> Result<()> {
    if near.len() == 2 && far.len() == 2 {
        return Ok(());
    }
    let mut remaining = near[1..near.len() - 1]
        .iter()
        .chain(&far[1..far.len() - 1])
        .copied()
        .collect::<HashSet<_>>();
    let consumed = links
        .iter()
        .copied()
        .filter(|&e| g.uses[e].len() == 2)
        .collect::<HashSet<_>>();
    for (i, [p, q]) in g.mesh.edges.iter().enumerate() {
        if !consumed.contains(&i) {
            remaining.remove(p);
            remaining.remove(q);
        }
    }
    if remaining.is_empty() {
        Ok(())
    } else {
        Err(unsupported())
    }
}

/// A span replaces part of a straight chain. Verify both tangent
/// continuations before treating a concave chain as an editable rim.
pub(super) fn check_path(
    m: &MeshTopology,
    face: usize,
    start: usize,
    ring: &[usize; 4],
    front: Rect,
) -> Result<()> {
    let outer = &m.faces[face][0];
    let n = outer.len();
    let [a, _, _, b] = ring.map(|v| m.points[v]);
    let p = m.points[outer[(start + n - 1) % n]];
    let q = m.points[outer[(start + 4) % n]];
    let axis = (0..3).find(|&k| a[k] != b[k]).ok_or_else(unsupported)?;
    let sign = (b[axis] - a[axis]).signum();
    if (0..3).any(|k| k != axis && (p[k] != a[k] || q[k] != b[k]))
        || (a[axis] - p[axis]) * sign <= WELD
        || (q[axis] - b[axis]) * sign <= WELD
    {
        return Err(unsupported());
    }
    let plane = Rect::support(&m.points, outer)?;
    if plane.sign != front.sign || plane.axis != front.axis {
        return Err(unsupported());
    }
    Ok(())
}

/// The surface along the contacting side. Before a cut it holds both
/// spans. Afterwards the two transverse edges may lie on different faces.
pub(super) struct Support {
    faces: [usize; 2],
    axis: usize,
    level: f64,
    target: Option<(Vec<usize>, Span)>,
    // Contact edges before a cut, transverse edges after it.
    links: Vec<usize>,
}

impl Support {
    pub(super) fn read(
        g: &super::SurfaceGraph<'_>,
        band: &super::Band,
        front_chain: Option<Vec<usize>>,
    ) -> Result<Self> {
        let m = g.mesh;
        let rim = band.path.vertices(&m.faces[band.host])?;
        let [a, _, _, b] = rim;
        let axis = band
            .front
            .axes()
            .into_iter()
            .find(|&k| m.points[a][k] == m.points[b][k])
            .ok_or_else(unsupported)?;
        let level = m.points[a][axis];
        let edge_at = |face, ends| {
            g.corners
                .face(face)
                .iter()
                .copied()
                .find(|u| pair(m.edges[u.edge]) == pair(ends))
                .ok_or_else(unsupported)
        };
        let (faces, target, links) = if let Some(panel) = band.panel {
            // Only the swept material between the two skins can be consumed.
            // A third face such as the room floor can share the contact edge.
            let next = Span::locate(m, band.back, band.front, None)?;
            let near = front_chain.ok_or_else(unsupported)?;
            let exact = |v: usize, p: Point| {
                band.front
                    .axes()
                    .into_iter()
                    .all(|k| m.points[v][k] == p[k])
            };
            if !exact(b, next.corners[0]) || !exact(a, next.corners[1]) {
                return Err(unsupported());
            }
            let mut uses = trace_uses(g, panel, &near)?;
            uses.extend(trace_uses(g, band.back, &next.chain.vertices)?);
            let shared = shared_support(g, &uses)?;
            let links = uses.iter().map(|u| u.edge).collect::<Vec<_>>();
            check_retained(g, &links, &near, &next.chain.vertices)?;
            ([shared; 2], Some((near, next)), links)
        } else {
            let [p, _, _, q] = band.opposite;
            let [left, _, right] = band.sides.as_slice() else {
                return Err(unsupported());
            };
            let ends = [
                g.mate(edge_at(*left, [a, p])?)?,
                g.mate(edge_at(*right, [b, q])?)?,
            ];
            (ends.map(|u| u.face), None, ends.map(|u| u.edge).to_vec())
        };
        for i in faces {
            if m.faces[i]
                .iter()
                .flatten()
                .any(|&v| m.points[v][axis] != level)
            {
                return Err(unsupported());
            }
        }
        Ok(Self {
            faces,
            axis,
            level,
            target,
            links,
        })
    }

    /// Only the contact chains, transverse edges and direct tangent
    /// continuations of the authored profiles can enter the swept strip.
    /// A separate hole or even a return of the very same support matters.
    pub(super) fn check_strip(
        &self,
        g: &super::SurfaceGraph<'_>,
        band: &super::Band,
        space: &Aabb,
    ) -> Result<()> {
        let mut allowed = self.links.iter().copied().collect::<HashSet<_>>();
        let mut tangents = |face: usize, path: super::Path| -> Result<()> {
            let start = path.index().ok_or_else(unsupported)?;
            let ring = g.corners.face(face);
            let n = g.mesh.faces[face][0].len();
            allowed.extend([ring[(start + n - 1) % n].edge, ring[(start + 3) % n].edge]);
            Ok(())
        };
        tangents(band.host, band.path)?;
        if let Some(rear) = band.rear {
            tangents(band.back, rear)?;
        } else if let Some((_, span)) = &self.target {
            for edge in span.chain.tangents() {
                let start =
                    chain_start(&g.mesh.faces[band.back][0], &edge).ok_or_else(unsupported)?;
                allowed.insert(g.corners.face(band.back)[start].edge);
            }
        }
        for (i, &face) in self.faces.iter().enumerate() {
            if i == 1 && face == self.faces[0] {
                break;
            }
            for u in g.corners.face(face) {
                if !allowed.contains(&u.edge)
                    && super::super::volume::meets_segment(
                        space,
                        g.mesh.edges[u.edge].map(|v| g.mesh.points[v]),
                    )
                {
                    return Err(unsupported());
                }
            }
        }
        Ok(())
    }

    /// A floor can keep its straight boundary when an intermediate point
    /// slides along it. Moving a corner of an unrelated sheet would deform it.
    pub(super) fn check_slide(
        &self,
        m: &MeshTopology,
        rings: &[Vec<usize>],
        before: Rect,
        after: Rect,
    ) -> Result<()> {
        let along = 3 - self.axis - before.axis;
        if self.target.is_some()
            || (before.low[along] == after.low[along] && before.high[along] == after.high[along])
        {
            return Ok(());
        }
        // A third surface can meet just a middle segment of the old
        // interval. Such a patch owns neither moving endpoint. Its fixed
        // boundary must not be crossed or overlaid on the new tangent.
        for vertex in self.links.iter().flat_map(|&e| m.edges[e]) {
            let old = m.points[vertex];
            let new = if old[along] == before.low[along] {
                after.low[along]
            } else {
                after.high[along]
            };
            if old[along] == new {
                continue;
            }
            let mut low = old.map(|v| v - WELD);
            let mut high = old.map(|v| v + WELD);
            low[along] = old[along].min(new) - WELD;
            high[along] = old[along].max(new) + WELD;
            let sweep = Aabb {
                min: Vec3::from_array(low),
                max: Vec3::from_array(high),
            };
            for ring in rings {
                if boundary(ring).any(|edge| {
                    !edge.contains(&vertex)
                        && super::super::volume::meets_segment(&sweep, edge.map(|v| m.points[v]))
                }) {
                    return Err(unsupported());
                }
                let Some(i) = ring.iter().position(|&v| v == vertex) else {
                    continue;
                };
                let n = ring.len();
                let [p, q] = [(i + n - 1) % n, (i + 1) % n].map(|j| m.points[ring[j]]);
                if (0..3).any(|k| k != along && (old[k] != p[k] || old[k] != q[k]))
                    || [old[along], new].into_iter().any(|x| {
                        x - p[along].min(q[along]) <= WELD || p[along].max(q[along]) - x <= WELD
                    })
                {
                    return Err(unsupported());
                }
            }
        }
        Ok(())
    }
    pub(super) fn contains(&self, i: usize) -> bool {
        self.faces.contains(&i)
    }
    /// Permit an existing coplanar floor ending exactly at a wall skin.
    /// Other sheets extending inside the sweep must still be tested.
    pub(super) fn abuts(
        &self,
        m: &MeshTopology,
        rings: &[Vec<usize>],
        k: usize,
        lo: f64,
        hi: f64,
    ) -> bool {
        let mut points = rings.iter().flatten().map(|&v| m.points[v]);
        points.clone().all(|p| p[self.axis] == self.level)
            && (points.clone().all(|p| p[k] <= lo) || points.all(|p| p[k] >= hi))
    }
}

/// Open two traversals along a pair of opposite directed edges. Removing
/// a strip across two rings joins them. Cutting across the exterior of a
/// simple sheet creates two surfaces, each retaining its original holes.
fn bridge(
    m: &mut MeshTopology,
    face: usize,
    near: &[usize],
    far: &[usize],
) -> Result<Option<Vec<Vec<usize>>>> {
    use super::super::edit::cut_at;
    let rings = &mut m.faces[face];
    let find = |trace: &[usize]| {
        rings
            .iter()
            .enumerate()
            .find_map(|(i, r)| chain_start(r, trace).map(|j| (i, j)))
            .ok_or_else(unsupported)
    };
    let complement = |r: &[usize], at: usize, n: usize| {
        let mut path = cut_at(r, (at + n - 2) % r.len());
        path.truncate(r.len() + 2 - n);
        path
    };
    let (left, a) = find(near)?;
    let (right, b) = find(far)?;
    let mut first = complement(&rings[left], a, near.len());
    if left != right {
        first.extend(complement(&rings[right], b, far.len()));
        rings[left.min(right)] = first;
        rings.remove(left.max(right));
        return Ok(None);
    }
    if left != 0 {
        return Err(unsupported());
    }
    let middle = first
        .windows(far.len())
        .position(|w| w == far)
        .ok_or_else(unsupported)?;
    let second = first.split_off(middle + far.len() - 1);
    first.truncate(middle + 1);
    if first.len() < 3 || second.len() < 3 {
        return Err(unsupported());
    }
    let (_, normal, axis) = super::plane(&m.points, &rings[0])?;
    let inside = |v: usize, ring: &[usize]| {
        let xy = ring
            .iter()
            .map(|&i| project(m.points[i], axis))
            .collect::<Vec<_>>();
        planar::inside::<Failure>(&xy, project(m.points[v], axis), |_, _| Ok(false))
    };
    for part in [&first, &second] {
        if super::plane(&m.points, part)?.1.dot(normal) <= 0. {
            return Err(unsupported());
        }
    }
    let mut a = vec![first];
    let mut b = vec![second];
    for hole in rings.drain(1..) {
        match (inside(hole[0], &a[0])?, inside(hole[0], &b[0])?) {
            (true, false) => a.push(hole),
            (false, true) => b.push(hole),
            _ => return Err(unsupported()),
        }
    }
    *rings = a;
    Ok(Some(b))
}
/// The source face already contains an open chain. Cut the opposing
/// contour at the same coordinates, then remove precisely the strip
/// connecting the two contact edges on their common support.
pub(super) fn connect(
    m: &mut MeshTopology,
    attrs: &mut MeshAttributes,
    panel: usize,
    s: &super::Band,
    support: &Support,
) -> Result<super::Pull> {
    let initial = m.edges.len();
    let near = s.path.vertices(&m.faces[s.host])?;
    let (front, span) = support.target.as_ref().ok_or_else(unsupported)?;
    let Cut {
        rim: mut far,
        base: mut other,
        changes,
    } = span.cut(m, s.back, attrs)?;
    far.reverse();
    for (v, w) in near.into_iter().zip(far) {
        let mut p = m.points[v];
        p[s.front.axis] = s.far;
        if m.points[w] != p {
            return Err(unsupported());
        }
    }
    let face = support.faces[0];
    let first = front.iter().rev().copied().collect::<Vec<_>>();
    other.reverse();
    let split = bridge(m, face, &first, &other)?;
    // Work from current endpoints after both cuts, independent of input
    // edge order and how many segments are still used by neighboring loops.
    let mut gone = first
        .windows(2)
        .chain(other.windows(2))
        .map(|w| pair([w[0], w[1]]))
        .collect::<HashSet<_>>();
    for (i, loops) in m.faces.iter().enumerate() {
        if i == panel {
            continue;
        }
        for ring in loops {
            for e in boundary(ring) {
                gone.remove(&pair(e));
            }
        }
    }
    let removed = m
        .edges
        .iter()
        .enumerate()
        .filter_map(|(i, &e)| gone.contains(&pair(e)).then_some(i))
        .collect::<Vec<_>>();
    let edges = super::super::edit::consume_edges(m, attrs, initial, &removed, &changes);
    let mut path = near;
    path.reverse();
    for quad in
        super::swept_walls(&path, |i| far[near.iter().position(|&v| v == i).unwrap()]).take(3)
    {
        m.faces.push(vec![quad.to_vec()]);
    }
    let split_face = split.is_some();
    if let Some(other) = split {
        m.faces.push(other);
    }
    Ok(super::Pull {
        through: true,
        edges,
        split: split_face.then_some(face),
    })
}
