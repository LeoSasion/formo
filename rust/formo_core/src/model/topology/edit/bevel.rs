// SPDX-License-Identifier: GPL-3.0-or-later
//! Plan from the unmodified edge fan. Every original face keeps its ordinal,
//! and each surviving spoke is shortened exactly once at either end.
mod patch;
mod profile;
mod rebuild;
use super::{plane, Element, ElementKind, Failure, MeshTopology, Point, Relation, Result, Vec3};
use crate::model::topology::connectivity::SurfaceGraph;
use formo_api::{BevelMeasure, BevelOptions, MeshAttributes};
use std::collections::{BTreeMap, BTreeSet, HashMap};

fn invalid() -> Failure {
    Failure::new(
        "bevel",
        "Use a smaller bevel on ordinary edges or simple corners.",
    )
}
fn limit() -> Failure {
    Failure::new("limit", "Reduce the bevel segments or selection.")
}
fn unit(d: Vec3) -> Result<Vec3> {
    if d.dot(d) < 1e-16 {
        return Err(invalid());
    }
    Ok(d.normalized())
}
fn same(a: Vec3, b: Vec3) -> bool {
    (a - b).dot(a - b) < 1e-16
}

#[derive(Default)]
struct Plan {
    points: Vec<Point>,
    // (original vertex, original face) in that face's traversal direction.
    replace: HashMap<(usize, usize), Vec<usize>>,
    // (original vertex, remaining spoke) -> shortened endpoint.
    ends: HashMap<(usize, usize), usize>,
    faces: Vec<(Vec<usize>, Vec<usize>)>,
    soft: BTreeSet<[usize; 2]>,
}
impl Plan {
    fn p(&self, i: usize) -> Vec3 {
        Vec3::from_array(self.points[i])
    }
    fn point(&mut self, p: Vec3) -> Result<usize> {
        if self.points.len() >= 16384 {
            return Err(limit());
        }
        let index = self.points.len();
        self.points.push(p.to_array());
        Ok(index)
    }
    fn add(&mut self, ring: Vec<usize>, sources: &[usize]) -> Result<()> {
        if self.faces.len() >= 8192 {
            return Err(limit());
        }
        self.faces.push((ring, sources.to_vec()));
        Ok(())
    }
    fn face(&mut self, v: usize, f: usize, index: usize) -> Result<()> {
        if self
            .replace
            .insert((v, f), vec![index])
            .is_some_and(|old| old != [index])
        {
            return Err(invalid());
        }
        Ok(())
    }
    fn path(&mut self, points: &[Vec3]) -> Result<Vec<usize>> {
        points.iter().map(|&p| self.point(p)).collect()
    }
    fn cap(
        &mut self,
        g: &SurfaceGraph<'_>,
        v: usize,
        f: usize,
        mut path: Vec<usize>,
    ) -> Result<()> {
        let first = g
            .corners
            .face(f)
            .iter()
            .find(|u| {
                let row = &g.mesh.faces[f][u.ring];
                row[(u.corner + 1) % row.len()] == v
            })
            .ok_or_else(invalid)?;
        let start = *self.ends.get(&(v, first.edge)).ok_or_else(invalid)?;
        if path[0] != start {
            path.reverse()
        }
        if path[0] != start || self.replace.insert((v, f), path).is_some() {
            return Err(invalid());
        }
        Ok(())
    }
}

fn outgoing(g: &SurfaceGraph<'_>, e: usize, v: usize) -> Vec3 {
    let [a, b] = g.mesh.edges[e];
    (Vec3::from_array(g.mesh.points[if a == v { b } else { a }])
        - Vec3::from_array(g.mesh.points[v]))
    .normalized()
}
fn normal(g: &SurfaceGraph<'_>, face: usize) -> Result<Vec3> {
    Ok(plane(&g.mesh.points, &g.mesh.faces[face][0])?.1)
}
fn faces(g: &SurfaceGraph<'_>, e: usize) -> Result<[usize; 2]> {
    let [a, b] = g.uses[e].as_slice() else {
        return Err(invalid());
    };
    let (a, b) = (g.corners.at(*a), g.corners.at(*b));
    if a.reversed == b.reversed || a.face == b.face {
        return Err(invalid());
    }
    Ok([a.face, b.face])
}
struct Strip {
    sides: [usize; 2],
    offsets: Vec<Vec3>,
    ends: [Vec<usize>; 2],
}
impl Strip {
    fn new(g: &SurfaceGraph<'_>, e: usize, o: &BevelOptions, outline: &[[f64; 2]]) -> Result<Self> {
        let mut sides = faces(g, e)?;
        let [a, b] = g.mesh.edges[e];
        let axis = outgoing(g, e, a);
        let inward = |i: usize| -> Result<Vec3> {
            let u = g.corners.at(g.uses[e][i]);
            let n = normal(g, u.face)?;
            unit(n.cross(if u.reversed { outgoing(g, e, b) } else { axis }))
        };
        let (mut u, mut v) = (inward(0)?, inward(1)?);
        if o.shape.is_some()
            && normal(g, sides[1])?.to_array()[2] > normal(g, sides[0])?.to_array()[2] + 1e-6
        {
            sides.swap(0, 1);
            std::mem::swap(&mut u, &mut v);
        }
        let cos = u.dot(v);
        if cos.abs() > 0.99985 {
            return Err(invalid());
        }
        let half = cos.acos() * 0.5;
        let t = o.size
            / match o.measure {
                BevelMeasure::Radius => half.tan(),
                BevelMeasure::Offset => 1.,
                BevelMeasure::Width => 2. * half.sin(),
                BevelMeasure::Depth => half.cos(),
            };
        let mut offsets = Vec::new();
        for (i, &[x, y]) in outline.iter().enumerate() {
            offsets.push(if i == 0 {
                u * t
            } else if i + 1 == outline.len() {
                v * t
            } else if o.profile == 0.5 && o.shape.is_none() {
                let center = (u + v) * (t / (1. + cos));
                let first = u * t - center;
                let last = v * t - center;
                let theta = std::f64::consts::PI - 2. * half;
                let phi = theta * i as f64 / (outline.len() - 1) as f64;
                center + (first * (theta - phi).sin() + last * phi.sin()) / theta.sin()
            } else {
                (u * (1. - y) + v * (1. - x)) * t
            });
        }
        Ok(Self {
            sides,
            offsets,
            ends: Default::default(),
        })
    }
    fn cut(&self, origin: Vec3, axis: Vec3, n: Vec3) -> Result<Vec<Vec3>> {
        let den = n.dot(axis);
        if den.abs() < 0.05 {
            return Err(invalid());
        }
        Ok(self
            .offsets
            .iter()
            .map(|&p| origin + p - axis * (n.dot(p) / den))
            .collect())
    }
}

fn at_end(g: &SurfaceGraph<'_>, e: usize, v: usize) -> usize {
    usize::from(g.mesh.edges[e][1] == v)
}

fn trim(
    plan: &mut Plan,
    g: &SurfaceGraph<'_>,
    v: usize,
    group: &[usize],
    strips: &mut BTreeMap<usize, Strip>,
    o: &BevelOptions,
) -> Result<()> {
    let spokes = g.spokes(v);
    if spokes.len() != 3 {
        return Err(invalid());
    }
    let origin = plan.p(v);
    let mut incident = BTreeSet::new();
    for &e in spokes {
        incident.extend(faces(g, e)?);
    }
    if incident.len() != 3 {
        return Err(invalid());
    }
    let neighbor = |f| {
        spokes
            .iter()
            .copied()
            .find(|e| !group.contains(e) && faces(g, *e).is_ok_and(|row| row.contains(&f)))
            .ok_or_else(invalid)
    };
    match group {
        &[a] => {
            let strip = strips.get_mut(&a).unwrap();
            let [f, h] = strip.sides;
            let cap = incident
                .into_iter()
                .find(|&i| i != f && i != h)
                .ok_or_else(invalid)?;
            let cut = strip.cut(origin, outgoing(g, a, v), normal(g, cap)?)?;
            let section = plan.path(&cut)?;
            let (p, q) = (section[0], *section.last().unwrap());
            plan.face(v, f, p)?;
            plan.face(v, h, q)?;
            plan.ends.insert((v, neighbor(f)?), p);
            plan.ends.insert((v, neighbor(h)?), q);
            plan.cap(g, v, cap, section.clone())?;
            strip.ends[at_end(g, a, v)] = section;
        }
        &[a, b] => {
            let (u, w) = (outgoing(g, a, v), outgoing(g, b, v));
            let bisector = unit(u - w)?;
            let sides = strips[&a].sides;
            let other = strips[&b].sides;
            let shared = sides
                .into_iter()
                .find(|f| other.contains(f))
                .ok_or_else(invalid)?;
            let first = strips[&a].cut(origin, u, bisector)?;
            let mut second = strips[&b].cut(origin, w, bisector)?;
            let reversed = (sides[0] == shared) != (other[0] == shared);
            if reversed {
                second.reverse()
            }
            if first.iter().zip(&second).any(|(&p, &q)| !same(p, q)) {
                return Err(invalid());
            }
            let mut path = plan.path(&first)?;
            for (edge, pair) in [(a, sides), (b, other)] {
                if edge == b && reversed {
                    path.reverse()
                }
                for (f, index) in pair.into_iter().zip([path[0], *path.last().unwrap()]) {
                    plan.face(v, f, index)?;
                    if f != shared {
                        plan.ends.insert((v, neighbor(f)?), index);
                    }
                }
                strips.get_mut(&edge).unwrap().ends[at_end(g, edge, v)] = path.clone();
            }
        }
        &[a, b, c] => patch::corner(plan, g, v, [a, b, c], strips, o)?,
        _ => return Err(invalid()),
    }
    Ok(())
}

// The finished shell alone misses a wire wholly inside a removed wedge.
// Every span lies between the two terminal sections. Test a conservative
// envelope of both sections, including patch sites and their FM coordinates.
fn check_clearance(
    mesh: &MeshTopology,
    plan: &Plan,
    extent: &BTreeMap<usize, std::ops::Range<usize>>,
    mut edges: impl Iterator<Item = usize>,
    corner_axis: Option<Vec3>,
) -> Result<()> {
    use crate::model::topology::volume;
    use sculta_core::math::Aabb;
    let mut work = 4194304usize;
    let mut clear = |ends: [usize; 2]| -> Result<()> {
        let mut bounds = Aabb::empty();
        let origin = Vec3::from_array(mesh.points[ends[0]]);
        let mut far = 0f64;
        let gap = Vec3::from_array([0.0001; 3]);
        for v in ends {
            for id in std::iter::once(v).chain(extent[&v].clone()) {
                let exact = plan.points[id];
                let stored = crate::model::geometry::point(exact)?;
                for p in [exact, stored].map(Vec3::from_array) {
                    bounds.include(p - gap);
                    bounds.include(p + gap);
                    if let Some(n) = corner_axis {
                        far = far.max((p - origin).dot(n));
                    }
                }
            }
        }
        work = work.checked_sub(mesh.edges.len()).ok_or_else(limit)?;
        // A square hole can meet the bounding box yet be entirely
        // beyond the wedge. Only discard a candidate if all its vertices
        // clear a supporting plane of both the exact and stored corner.
        let beyond = |vertices: &[usize]| {
            corner_axis.is_some_and(|n| {
                vertices
                    .iter()
                    .all(|&i| (Vec3::from_array(mesh.points[i]) - origin).dot(n) > far + 0.00010001)
            })
        };
        for edge in &mesh.edges {
            if !edge.iter().any(|v| ends.contains(v))
                && volume::meets_segment(&bounds, edge.map(|i| mesh.points[i]))
                && !beyond(edge)
            {
                return Err(invalid());
            }
        }
        for rings in &mesh.faces {
            work = work
                .checked_sub(rings.iter().map(Vec::len).sum())
                .ok_or_else(limit)?;
            if !rings[0].iter().any(|v| ends.contains(v))
                && volume::meets_face(&bounds, &mesh.points, rings)?
                && !rings.iter().all(|r| beyond(r))
            {
                return Err(invalid());
            }
        }
        Ok(())
    };
    if let Some(first) = edges.next() {
        for e in std::iter::once(first).chain(edges) {
            clear(mesh.edges[e])?;
        }
    } else {
        for &v in extent.keys() {
            clear([v, v])?;
        }
    }
    Ok(())
}

/// Metres of occurrence travel per definition metre on the fillet plane.
/// Check an orthonormal pair: two equally stretched spokes can still shear.
pub(in crate::model) fn fillet_scale(
    frame: formo_api::Frame,
    corner: Point,
    ends: [Point; 2],
) -> Option<f64> {
    use crate::model::geometry::direction;
    let [a, b] = ends.map(|p| Vec3::from_array(p) - Vec3::from_array(corner));
    let u = direction(a.to_array())?;
    let n = direction(u.cross(b).to_array())?;
    let v = direction(n.cross(u).to_array())?;
    let (x, sx) = frame.axis_travel(u.to_array());
    let (y, sy) = frame.axis_travel(v.to_array());
    let tolerance = 256. * f64::EPSILON;
    ((sx - sy).abs() <= tolerance * sx.max(sy)
        && Vec3::from_array(x).dot(Vec3::from_array(y)).abs() <= tolerance)
        .then_some((sx + sy) * 0.5)
}

/// Tangent arc between two original spokes. The distance is measured
/// along both edges, not along the chord or the angle bisector.
pub(in crate::model) fn tangent_path(
    corner: Point,
    ends: [Point; 2],
    distance: f64,
    segments: usize,
) -> Result<(Vec<Point>, f64)> {
    let v = Vec3::from_array(corner);
    let rays = ends.map(|p| Vec3::from_array(p) - v);
    if !(2..=720).contains(&segments)
        || !distance.is_finite()
        || distance <= 0.0001
        || rays.iter().any(|&r| r.dot(r).sqrt() - distance <= 0.0001)
    {
        return Err(invalid());
    }
    let [a, b] = rays.map(|r| r.normalized());
    let bisector = unit(a + b)?;
    let cos = a.dot(bisector);
    let turn = a.cross(b);
    let sine = turn.dot(turn).sqrt();
    if cos < 1e-6 || sine < 1e-6 {
        return Err(invalid());
    }
    let angle = sine.atan2(-a.dot(b));
    let offset = a * distance;
    let radial = offset - bisector * (distance / cos);
    let radius = radial.dot(radial).sqrt();
    if !radius.is_finite() || radius <= 0.0001 {
        return Err(invalid());
    }
    let mut points = Vec::with_capacity(segments + 1);
    points.push((v + offset).to_array());
    for i in 1..segments {
        let theta = angle * i as f64 / segments as f64;
        let sag = 2. * (theta * 0.5).sin().powi(2);
        points.push((v + offset - radial * sag - a * (radius * theta.sin())).to_array());
    }
    points.push((v + b * distance).to_array());
    Ok((points, radius))
}

/// Round only an exposed convex corner. Reuse the ordinary bevel's fan,
/// clearance, spoke, loop, vertex compaction and swept-shell verification.
pub(super) fn round_corner(
    mesh: &mut MeshTopology,
    attrs: &mut MeshAttributes,
    edges: [usize; 2],
    distance: f64,
    segments: usize,
) -> Result<Vec<Relation>> {
    let g = SurfaceGraph::read(mesh)?;
    let [a, b] = edges;
    if a == b
        || edges.iter().any(|&i| {
            i >= mesh.edges.len()
                || !g.ordinary(i)
                || g.uses[i].len() != 1
                || attrs.edges.iter().any(|e| e.edge == i && e.protected)
        })
    {
        return Err(invalid());
    }
    let v = mesh.edges[a]
        .into_iter()
        .find(|x| mesh.edges[b].contains(x))
        .ok_or_else(invalid)?;
    if g.spokes(v).len() != 2 {
        return Err(invalid());
    }
    let [f, h] = edges.map(|e| g.corners.at(g.uses[e][0]));
    if f.face != h.face
        || f.ring != 0
        || h.ring != 0
        || attrs
            .faces
            .iter()
            .any(|r| r.face == f.face && (r.hidden || r.protected))
    {
        return Err(invalid());
    }
    let ring = &mesh.faces[f.face][0];
    let at = ring.iter().position(|&i| i == v).ok_or_else(invalid)?;
    let prev = Vec3::from_array(mesh.points[ring[(at + ring.len() - 1) % ring.len()]]);
    let next = Vec3::from_array(mesh.points[ring[(at + 1) % ring.len()]]);
    let origin = Vec3::from_array(mesh.points[v]);
    if (origin - prev)
        .cross(next - origin)
        .dot(normal(&g, f.face)?)
        <= 0.
    {
        return Err(invalid());
    }
    let ends = edges.map(|e| {
        let [p, q] = mesh.edges[e];
        mesh.points[if p == v { q } else { p }]
    });
    let (points, _) = tangent_path(mesh.points[v], ends, distance, segments)?;
    let start = mesh.points.len();
    let mut plan = Plan {
        points: mesh.points.clone(),
        ..Default::default()
    };
    let mut path = Vec::with_capacity(points.len());
    for point in points {
        path.push(plan.point(Vec3::from_array(point))?);
    }
    plan.ends.insert((v, a), path[0]);
    plan.ends.insert((v, b), path[segments]);
    plan.cap(&g, v, f.face, path)?;
    let extent = BTreeMap::from([(v, start..plan.points.len())]);
    let axis = unit((prev - origin).normalized() + (next - origin).normalized())?;
    check_clearance(mesh, &plan, &extent, std::iter::empty(), Some(axis))?;
    rebuild::finish(plan, mesh, attrs, &[], &[v])
}

pub(in crate::model) fn preview(
    mesh: &mut MeshTopology,
    attrs: &mut MeshAttributes,
    elements: &[Element],
    o: &BevelOptions,
) -> Result<Vec<[f64; 2]>> {
    let mut retained = crate::model::topology::opening::graph_controls(mesh)?;
    let changes = apply(mesh, attrs, elements, o)?;
    retained.remap(&changes)?;
    retained.check(mesh, attrs)?;
    profile::outline(o)
}

pub(in crate::model) fn apply(
    mesh: &mut MeshTopology,
    attrs: &mut MeshAttributes,
    elements: &[Element],
    o: &BevelOptions,
) -> Result<Vec<Relation>> {
    let outline = profile::outline(o)?;
    let vertices = elements
        .first()
        .is_some_and(|e| e.kind == ElementKind::Vertex);
    if elements.is_empty() || elements.len() > 4096 || vertices && o.shape.is_some() {
        return Err(invalid());
    }
    let g = SurfaceGraph::read(mesh)?;
    let mut strips = BTreeMap::new();
    let mut cuts: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for &Element { kind, index } in elements {
        match kind {
            ElementKind::Vertex if vertices && index < mesh.points.len() => {
                if cuts.insert(index, vec![]).is_some() {
                    return Err(invalid());
                }
            }
            ElementKind::Edge if !vertices && index < mesh.edges.len() => {
                if strips.contains_key(&index) || attrs.edges.iter().any(|e| e.edge == index) {
                    return Err(invalid());
                }
                if (strips.len() + 1) * outline.len() > 8192 {
                    return Err(limit());
                }
                strips.insert(index, Strip::new(&g, index, o, &outline)?);
                for v in mesh.edges[index] {
                    cuts.entry(v).or_default().push(index);
                }
            }
            _ => return Err(invalid()),
        }
    }
    let mut plan = Plan {
        points: mesh.points.clone(),
        ..Default::default()
    };
    let mut extent = BTreeMap::new();
    for (&v, edges) in &cuts {
        let start = plan.points.len();
        for &e in g.spokes(v) {
            if !g.ordinary(e)
                || g.uses[e].is_empty()
                || g.uses[e].len() > 2
                || attrs
                    .edges
                    .binary_search_by_key(&e, |row| row.edge)
                    .is_ok_and(|i| attrs.edges[i].protected)
            {
                return Err(invalid());
            }
            for &i in &g.uses[e] {
                let u = g.corners.at(i);
                if u.ring != 0 {
                    return Err(invalid());
                }
                super::visible_face(attrs, u.face)?;
                if let Ok(index) = attrs.faces.binary_search_by_key(&u.face, |row| row.face) {
                    let row = &attrs.faces[index];
                    if row.protected || row.texture.is_some() || row.back_texture.is_some() {
                        return Err(invalid());
                    }
                }
            }
        }
        if vertices {
            patch::vertex(&mut plan, &g, v, &outline, o)?;
        } else {
            trim(&mut plan, &g, v, edges, &mut strips, o)?;
        }
        extent.insert(v, start..plan.points.len());
    }
    check_clearance(mesh, &plan, &extent, strips.keys().copied(), None)?;
    let mut removed = Vec::new();
    for (
        e,
        Strip {
            sides,
            ends: [a, b],
            ..
        },
    ) in strips
    {
        if a.len() != b.len() || a.len() < 2 {
            return Err(invalid());
        }
        let u = outgoing(&g, e, mesh.edges[e][0]);
        for (i, (&x, &y)) in a.iter().zip(&b).enumerate() {
            if (plan.p(y) - plan.p(x)).dot(u) <= 0.0001 {
                return Err(invalid());
            }
            if o.shape.is_none() && a.len() > 2 {
                plan.soft.insert(super::pair([x, y]));
            }
            if i > 0 {
                plan.add(vec![a[i - 1], x, y, b[i - 1]], &sides)?;
            }
        }
        removed.push(e);
    }
    let retired = cuts.into_keys().collect::<Vec<_>>();
    rebuild::finish(plan, mesh, attrs, &removed, &retired)
}
