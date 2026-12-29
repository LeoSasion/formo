// SPDX-License-Identifier: GPL-3.0-or-later
//! Local incidence edits on one scoped graph. Indices here are the authored
//! point and edge order seen by the caller. The builder verifies the resulting
//! graph and translates the point order once at the storage boundary.
mod crossings;
pub(in crate::model) mod fold;
pub(in crate::model) mod follow;
pub(in crate::model) mod bevel;
pub(in crate::model) mod imprint;
mod inset;
mod span;
pub(super) use span::{arc_disk, verify_divided_run};
use super::super::{
    explicit::{boundary, pair, plane, project},
    fail,
    geometry::{point, precise_point, Point},
    Result,
};
use crate::planar::{self, XY};
use crossings::Contacts;
use formo_api::{
    Element, ElementKind, Failure, MeshTopology, Relation, TopologyEdit, VertexPosition,
};
use sculta_core::math::Vec3;

/// A boundary panel already shares its base. Only its three new sides must
/// be clear of other edges, apart from actual common endpoint identities.
pub(super) fn check_panel_sides(
    mesh: &MeshTopology,
    [a, d, c, b]: [usize; 4],
    axis: usize,
) -> Result<()> {
    let mut normal = [0.; 3];
    normal[axis] = 1.;
    Contacts::find_all(
        mesh,
        &[[a, d], [d, c], [c, b]],
        false,
        Vec3::from_array(mesh.points[a]),
        Vec3::from_array(normal),
    )?;
    Ok(())
}

pub(super) fn relation(kind: ElementKind, index: usize, targets: Vec<usize>) -> Relation {
    Relation {
        source: Element { kind, index },
        targets,
    }
}

fn get_edge(mesh: &MeshTopology, index: usize) -> Result<[usize; 2]> {
    mesh.edges
        .get(index)
        .copied()
        .ok_or_else(|| Failure::new("edge", "Select a current edge."))
}

/// Insert at full precision. The caller installs the checked storage value
/// only after validating any chord between the two requested locations.
fn point_on_edge(mesh: &MeshTopology, edge: usize, t: f64) -> Result<Point> {
    let [a, b] = get_edge(mesh, edge)?;
    if !(0. < t && t < 1.) {
        return fail("parameter", "Split strictly between the edge endpoints.");
    }
    let [p, q] = [mesh.points[a], mesh.points[b]];
    Ok(std::array::from_fn(|i| p[i] + (q[i] - p[i]) * t))
}

/// Insert a known point on an edge, already checked to be strictly between
/// the endpoints. Keep exact profile coordinates on axis-aligned spans.
pub(super) fn split_at(
    mesh: &mut MeshTopology,
    edge: usize,
    mid: Point,
    attrs: &mut formo_api::MeshAttributes,
) -> Result<(Relation, Point)> {
    let [a, b] = mesh.edges[edge];
    let stored = precise_point(mid, "Move the local origin closer to the split point.")?;
    // A sub-tolerance gap can round *up* into two separate stored points.
    // Check the input too, including any endpoint inserted earlier in this cut.
    check_gap(mid, mesh.points.iter())?;
    let v = mesh.points.len();
    mesh.points.push(mid);
    let change = split_edge_row(mesh, edge, v, attrs);
    for ring in mesh.faces.iter_mut().flatten() {
        let at = boundary(ring).position(|e| pair(e) == pair([a, b]));
        if let Some(i) = at {
            ring.insert(i + 1, v);
        }
    }
    Ok((change, stored))
}

/// Keep ordered endpoints and edge metadata together. A compound edit
/// can update every incident loop in one pass after all splits are known.
pub(super) fn split_edge_row(
    mesh: &mut MeshTopology,
    edge: usize,
    v: usize,
    attrs: &mut formo_api::MeshAttributes,
) -> Relation {
    let [a, b] = mesh.edges[edge];
    let next = mesh.edges.len();
    mesh.edges[edge] = [a, v];
    mesh.edges.push([v, b]);
    for flags in [&mut mesh.soft, &mut mesh.hidden] {
        if flags.contains(&edge) {
            flags.push(next);
        }
    }
    if let Ok(i) = attrs.edges.binary_search_by_key(&edge, |v| v.edge) {
        attrs.edges.push(formo_api::EdgeAttributes {
            edge: next,
            ..attrs.edges[i].clone()
        });
    }
    relation(ElementKind::Edge, edge, vec![edge, next])
}

fn check_gap<'a>(mid: Point, mut points: impl Iterator<Item = &'a Point>) -> Result<()> {
    if points.any(|&point| {
        let d = Vec3::from_array(mid) - Vec3::from_array(point);
        d.dot(d) <= 1e-8
    }) {
        return fail("size", "Split more than 0.1 mm from existing vertices.");
    }
    Ok(())
}

struct Chord {
    lo: usize,
    hi: usize,
    axis: usize,
    holes: Vec<bool>,
}

fn checked_chord(
    mesh: &MeshTopology,
    face: usize,
    vertices: [usize; 2],
    join_crossings: bool,
    axis: usize,
) -> Result<Chord> {
    let rings = mesh
        .faces
        .get(face)
        .ok_or_else(|| Failure::new("face", "Select a current face."))?;
    let outer = &rings[0];
    let [Some(i), Some(j)] = vertices.map(|v| outer.iter().position(|&p| p == v)) else {
        return fail("diagonal", "Choose two vertices of this outer loop.");
    };
    if i == j || (!join_crossings && mesh.edges.iter().any(|&e| pair(e) == pair(vertices))) {
        return fail("diagonal", "Select a new interior diagonal.");
    }
    let (lo, hi) = (i.min(j), i.max(j));
    let xy = |v: usize| project(mesh.points[v], axis);
    let segment = vertices.map(xy);
    let midpoint = std::array::from_fn(|d| (segment[0][d] + segment[1][d]) * 0.5);
    let projected = |ring: &[usize]| ring.iter().copied().map(xy).collect::<Vec<_>>();
    if !planar::inside::<Failure>(&projected(outer), midpoint, |a, b| {
        Ok(planar::segments_meet([a, b], [midpoint, midpoint], 1e-12))
    })? || rings.iter().any(|ring| {
        boundary(ring).any(|e| {
            // A pair of incident edges can share a collinear corner
            // between the ends. It must not turn into a new face.
            match e.map(|v| vertices.contains(&v)) {
                [false, false] => planar::segments_meet(segment, e.map(xy), 1e-12),
                [true, true] => true,
                [a, _] => {
                    let p = xy(e[usize::from(a)]);
                    planar::segments_meet(segment, [p, p], 1e-12)
                }
            }
        })
    }) {
        return fail(
            "diagonal",
            "The diagonal crosses a boundary or leaves the face.",
        );
    }
    let mut holes = Vec::new();
    if rings.len() > 1 {
        let side = outer[..=lo]
            .iter()
            .chain(&outer[hi..])
            .copied()
            .map(xy)
            .collect::<Vec<_>>();
        for hole in &rings[1..] {
            holes.push(planar::inside::<Failure>(&side, xy(hole[0]), |_, _| {
                Ok(false)
            })?);
        }
    }
    Ok(Chord {
        lo,
        hi,
        axis,
        holes,
    })
}

fn split_face(
    mesh: &mut MeshTopology,
    face: usize,
    vertices: [usize; 2],
    attrs: &mut formo_api::MeshAttributes,
    chord: Chord,
    mut via: Vec<usize>,
    changes: &mut Vec<Relation>,
) -> Result<()> {
    let Chord {
        lo,
        hi,
        axis,
        holes,
    } = chord;
    let check_via = !via.is_empty() && !holes.is_empty();
    let rings = &mesh.faces[face];
    let outer = &rings[0];
    let xy = |v: usize| project(mesh.points[v], axis);
    if outer[lo] != vertices[0] {
        via.reverse();
    }
    // Keep the child containing the first directed outer segment in place.
    let mut a = vec![outer[..=lo]
        .iter()
        .chain(&via)
        .chain(&outer[hi..])
        .copied()
        .collect::<Vec<_>>()];
    let mut b = vec![outer[lo..=hi].to_vec()];
    b[0].extend(via.into_iter().rev());
    let side = check_via.then(|| a[0].iter().copied().map(xy).collect::<Vec<XY>>());
    for (hole, inside) in rings[1..].iter().zip(holes) {
        if let Some(side) = &side {
            if planar::inside::<Failure>(side, xy(hole[0]), |_, _| Ok(false))? != inside {
                return fail("precision", "An inserted joint changes the side of a hole.");
            }
        }
        if inside {
            a.push(hole.clone());
        } else {
            b.push(hole.clone());
        }
    }
    let second = mesh.faces.len();
    if lo == 0 {
        std::mem::swap(&mut a, &mut b);
    }
    mesh.faces[face] = a;
    mesh.faces.push(b);
    inherit_face(attrs, face, second);
    changes.push(relation(ElementKind::Face, face, vec![face, second]));
    Ok(())
}

/// Insert one ordered path as the common boundary of two child faces.
/// The caller has already checked every span against this support.
pub(super) fn partition_curve(
    mesh: &mut MeshTopology,
    face: usize,
    path: &[usize],
    attrs: &mut formo_api::MeshAttributes,
    changes: &mut Vec<Relation>,
) -> Result<()> {
    let [start, end] = [path[0], *path.last().unwrap()];
    let rings = &mesh.faces[face];
    let outer = &rings[0];
    let (.., normal, axis) = plane(&mesh.points, outer)?;
    let locate = |v| {
        outer
            .iter()
            .position(|&p| p == v)
            .ok_or_else(|| Failure::new("arc_partition", "Pick outer boundaries."))
    };
    let (i, j) = (locate(start)?, locate(end)?);
    let (lo, hi) = (i.min(j), i.max(j));
    let via = &path[1..path.len() - 1];
    let xy = |v: &usize| project(mesh.points[*v], axis);
    let mut side = outer[..=lo].iter().map(xy).collect::<Vec<_>>();
    if i < j {
        side.extend(via.iter().map(xy));
    } else {
        side.extend(via.iter().rev().map(xy));
    }
    side.extend(outer[hi..].iter().map(xy));
    let holes = rings[1..]
        .iter()
        .map(|ring| planar::inside::<Failure>(&side, xy(&ring[0]), |_, _| Ok(false)))
        .collect::<Result<Vec<_>>>()?;
    let next = mesh.faces.len();
    split_face(
        mesh,
        face,
        [start, end],
        attrs,
        Chord {
            lo,
            hi,
            axis,
            holes,
        },
        via.to_vec(),
        changes,
    )?;
    for f in [face, next] {
        let loop_ids = &mesh.faces[f][0];
        if plane(&mesh.points, loop_ids)?.1.dot(normal) <= 0. {
            return fail("arc_partition", "The arc reverses a child face.");
        }
    }
    Ok(())
}

/// A stroke is a sequence of ordinary face chords. Validate every chord
/// before creating any shared wires or changing the original face rows.
fn divide(
    mesh: &mut MeshTopology,
    faces: &[usize],
    joints: &[usize],
    join: bool,
    attrs: &mut formo_api::MeshAttributes,
    splits: Splits,
) -> Result<Vec<Relation>> {
    let Splits {
        mut changes,
        rounded,
    } = splits;
    let sides: Vec<_> = joints.windows(2).map(|e| [e[0], e[1]]).collect();
    let plan = |mesh: &MeshTopology| -> Result<_> {
        let first = mesh
            .faces
            .get(faces[0])
            .ok_or_else(|| Failure::new("face", "Select a current face."))?;
        let (anchor, normal, axis) = plane(&mesh.points, &first[0])?;
        let chords = faces
            .iter()
            .zip(&sides)
            .map(|(&face, &pair)| checked_chord(mesh, face, pair, join, axis))
            .collect::<Result<Vec<_>>>()?;
        Ok((
            chords,
            Contacts::find_stroke(
                mesh,
                joints,
                join,
                anchor,
                normal,
                mesh.points.len() - changes.len(),
            )?,
        ))
    };
    let (mut chords, mut contacts) = plan(mesh)?;
    if !rounded.is_empty() {
        Contacts::check_gaps(&contacts, mesh)?;
        for (vertex, point) in rounded {
            mesh.points[vertex] = point;
        }
        let stored = plan(mesh)?;
        if chords
            .iter()
            .zip(&stored.0)
            .any(|(a, b)| a.holes != b.holes)
        {
            return fail("precision", "A hole changes sides at file precision.");
        }
        for (a, b) in contacts.iter().zip(&stored.1) {
            a.confirm(b)?;
        }
        (chords, contacts) = stored;
    }
    let via = Contacts::connect_all(mesh, &sides, contacts, attrs, &mut changes)?;
    for (((&face, vertices), chord), path) in faces.iter().zip(sides).zip(chords).zip(via) {
        split_face(mesh, face, vertices, attrs, chord, path, &mut changes)?;
    }
    Ok(changes)
}

#[derive(Default)]
struct Splits {
    changes: Vec<Relation>,
    rounded: Vec<(usize, Point)>,
}

impl Splits {
    fn insert(
        &mut self,
        mesh: &mut MeshTopology,
        edge: usize,
        p: Point,
        attrs: &mut formo_api::MeshAttributes,
    ) -> Result<usize> {
        let vertex = mesh.points.len();
        let (row, stored) = split_at(mesh, edge, p, attrs)?;
        self.changes.push(row);
        if stored != p {
            self.rounded.push((vertex, stored));
        }
        Ok(vertex)
    }
}

/// A corner may belong to more than one incident wall. Its column
/// has already been split exactly once, retaining all directed uses.
pub(super) fn divide_wall(
    mesh: &mut MeshTopology,
    attrs: &mut formo_api::MeshAttributes,
    wall: usize,
    joints: [usize; 2],
) -> Result<Vec<Relation>> {
    divide(mesh, &[wall], &joints, false, attrs, Splits::default())
}

/// Both picks refer to original, directed outer edges. Resolve them before
/// any new joints or storage permutations can change an index.
fn cut_face(
    mesh: &mut MeshTopology,
    faces: &[usize],
    ends: [formo_api::BoundaryPoint; 2],
    join_crossings: bool,
    attrs: &mut formo_api::MeshAttributes,
) -> Result<Vec<Relation>> {
    let mut vertices = [0; 2];
    for (i, end) in ends.iter().enumerate() {
        let face = if i == 0 {
            faces[0]
        } else {
            faces[faces.len() - 1]
        };
        let outer = mesh
            .faces
            .get(face)
            .and_then(|rings| rings.first())
            .ok_or_else(|| Failure::new("face", "Select a current face."))?;
        let [a, b] = get_edge(mesh, end.edge)?;
        if !boundary(outer).any(|side| pair(side) == pair([a, b])) {
            return fail("edge", "Select an edge of the outer boundary.");
        }
        if !(0.0..=1.0).contains(&end.parameter) {
            return fail("parameter", "Choose a fraction from zero to one.");
        }
        vertices[i] = if end.parameter == 0. { a } else { b };
    }
    if ends[0].edge == ends[1].edge {
        return fail("diagonal", "Select two different outer edges.");
    }
    let mut splits = Splits::default();
    for (i, end) in ends.into_iter().enumerate() {
        if end.parameter > 0. && end.parameter < 1. {
            let p = point_on_edge(mesh, end.edge, end.parameter)?;
            vertices[i] = splits.insert(mesh, end.edge, p, attrs)?;
        }
    }
    if faces.len() == 1 {
        return divide(mesh, faces, &vertices, join_crossings, attrs, splits);
    }
    let joints = span::cross(mesh, faces, ends, vertices, attrs, &mut splits)?;
    divide(mesh, faces, &joints, join_crossings, attrs, splits)
}

/// Rotate an outer loop so the common edge is its implicit closing pair.
pub(super) fn cut_at(ring: &[usize], start: usize) -> Vec<usize> {
    let next = start + 1;
    ring[next..].iter().chain(&ring[..next]).copied().collect()
}

/// Keep untouched rows in source order and return the old-to-new indices.
pub(super) fn compact<T>(rows: &mut Vec<T>, removed: &[usize]) -> Vec<Option<usize>> {
    let mut slots = vec![Some(0); rows.len()];
    for &i in removed {
        slots[i] = None;
    }
    let mut dest = slots.iter_mut();
    let mut count = 0;
    rows.retain(|_| {
        let Some(to) = dest.next().unwrap() else {
            return false;
        };
        *to = count;
        count += 1;
        true
    });
    slots
}

/// Compact only the consumed edges, preserving original order and all
/// unrelated loose edges. Compose the endpoint splits with the output
/// numbering in this same transaction.
pub(super) fn consume_edges(
    m: &mut MeshTopology,
    attrs: &mut formo_api::MeshAttributes,
    input: usize,
    removed: &[usize],
    splits: &[Relation],
) -> Vec<Relation> {
    let permutation = compact(&mut m.edges, removed);
    let map = |i: &mut usize| {
        if let Some(j) = permutation[*i] {
            *i = j;
            true
        } else {
            false
        }
    };
    m.soft.retain_mut(map);
    m.hidden.retain_mut(map);
    m.curved.retain_mut(map);
    attrs.edges.retain_mut(|e| map(&mut e.edge));
    let mut changes = Vec::new();
    for i in 0..input {
        let list = if let Some(r) = splits.iter().find(|r| r.source.index == i) {
            r.targets.iter().filter_map(|&j| permutation[j]).collect()
        } else if permutation[i] != Some(i) {
            permutation[i].into_iter().collect()
        } else {
            continue;
        };
        changes.push(relation(ElementKind::Edge, i, list));
    }
    changes
}

pub(super) fn merge_faces(
    mesh: &mut MeshTopology,
    edge: usize,
    attrs: &mut formo_api::MeshAttributes,
) -> Result<Vec<Relation>> {
    let seam = pair(get_edge(mesh, edge)?);
    let mut found = Vec::new();
    for (i, rings) in mesh.faces.iter().enumerate() {
        for (k, ring) in rings.iter().enumerate() {
            if let Some(j) = boundary(ring).position(|e| pair(e) == seam) {
                if k != 0 || found.len() == 2 {
                    return fail("seam", "Merge exactly two outer loops sharing this edge.");
                }
                found.push((i, cut_at(ring, j)));
            }
        }
    }
    let [(first, a), (other, b)] = found.as_slice() else {
        return fail("seam", "Select an edge incident to two faces.");
    };
    let (first, other) = (*first, *other);
    crate::model::attributes::merge(attrs, edge, first, other)?;
    if a.first() != b.last() || a.last() != b.first() {
        return fail(
            "winding",
            "The faces must traverse their shared edge in opposite directions.",
        );
    }
    let (anchor, normal, _) = plane(&mesh.points, a)?;
    if mesh.faces[other].iter().flatten().any(|&i| {
        (Vec3::from_array(mesh.points[i]) - anchor)
            .dot(normal)
            .abs()
            > 1e-4
    }) {
        return fail("non_planar", "Only coplanar faces may be merged.");
    }
    // Opposite seam traversal also occurs when one face folds back over
    // the other. Splicing those rings would subtract the overlapping area.
    if normal.dot(plane(&mesh.points, b)?.1) <= 0. {
        return fail("winding", "Merge faces on opposite sides of the seam.");
    }
    let mut ring = a.clone();
    ring.extend_from_slice(&b[1..b.len() - 1]);
    let seed = mesh.faces[first][0][0];
    if let Some(i) = ring.iter().position(|&v| v == seed) {
        ring.rotate_left(i);
    }
    mesh.faces[first][0] = ring;
    let removed = mesh.faces.remove(other);
    mesh.faces[first].extend(removed.into_iter().skip(1));
    let mut removed = consume_edges(mesh, attrs, mesh.edges.len(), &[edge], &[]);
    let mut changes = vec![
        removed.remove(0),
        relation(ElementKind::Face, first, vec![first]),
        relation(ElementKind::Face, other, vec![first]),
    ];
    changes.extend((other..mesh.faces.len()).map(|i| relation(ElementKind::Face, i + 1, vec![i])));
    changes.extend(removed);
    Ok(changes)
}

pub(super) fn move_vertices(
    mesh: &mut MeshTopology,
    positions: Vec<VertexPosition>,
    scale: f64,
) -> Result<Vec<Relation>> {
    if positions.is_empty() || positions.len() > mesh.points.len() {
        return fail("vertex", "Move one or more distinct, existing vertices.");
    }
    let mut seen = vec![false; mesh.points.len()];
    let mut changed = false;
    for (i, p) in positions.into_iter().enumerate() {
        if p.vertex >= seen.len() || std::mem::replace(&mut seen[p.vertex], true) {
            let mut error = Failure::new("vertex", "Use each current vertex at most once.");
            error.item = Some(i);
            return Err(error);
        }
        let v = precise_point(
            p.point.map(|n| n * scale),
            "The requested vertex position loses precision at file storage.",
        )?;
        changed |= mesh.points[p.vertex] != v;
        mesh.points[p.vertex] = v;
    }
    if !changed {
        return fail("unchanged", "No vertex changed at model precision.");
    }
    Ok(Vec::new())
}

/// Place the new common loop once in each direction. Enclosed holes
/// belong to the child in original order. Other holes keep their order.
pub(super) fn insert_panel(
    mesh: &mut MeshTopology,
    face: usize,
    inner: Vec<usize>,
    enclosed: &[usize],
) {
    let seam = inner.iter().rev().copied().collect();
    let mut panel = vec![inner];
    let outer = &mut mesh.faces[face];
    if !enclosed.is_empty() {
        for (i, hole) in outer.split_off(1).into_iter().enumerate() {
            if enclosed.contains(&(i + 1)) {
                panel.push(hole);
            } else {
                outer.push(hole);
            }
        }
    }
    outer.push(seam);
    mesh.faces.push(panel);
}

fn panel_changes(
    mesh: &MeshTopology,
    attrs: &mut formo_api::MeshAttributes,
    face: usize,
    edges: Vec<Relation>,
) -> Vec<Relation> {
    let child = mesh.faces.len() - 1;
    inherit_face(attrs, face, child);
    let mut changes = vec![relation(ElementKind::Face, face, vec![face, child])];
    changes.extend(edges);
    changes
}

fn inherit_face(attrs: &mut formo_api::MeshAttributes, face: usize, child: usize) {
    if let Ok(i) = attrs.faces.binary_search_by_key(&face, |v| v.face) {
        attrs.faces.push(formo_api::FaceAttributes {
            face: child,
            ..attrs.faces[i].clone()
        });
    }
}

/// Construct a single chain in an existing local graph. Only a close
/// request creates a face. Ordinary linework remains wire geometry.
fn open_path(mesh: &MeshTopology) -> Result<usize> {
    let n = mesh.points.len();
    if n < 2
        || !mesh.faces.is_empty()
        || mesh.edges.len() != n - 1
        || mesh.edges.iter().enumerate().any(|(i, e)| *e != [i, i + 1])
    {
        return fail("path", "Choose a single open chain in drawing order.");
    }
    Ok(n)
}

fn extend_path(mesh: &mut MeshTopology, next: [f64; 3], scale: f64) -> Result<()> {
    let n = open_path(mesh)?;
    let exact = next.map(|x| x * scale);
    let stored = precise_point(exact, "Move the local origin closer to the path.")?;
    mesh.points.push(stored);
    mesh.edges.push([n - 1, n]);
    Ok(())
}

fn orient_face(
    mesh: &MeshTopology,
    rings: &mut [Vec<usize>],
    eye: Option<[f64; 3]>,
    scale: f64,
) -> Result<()> {
    use crate::drawing_vector::{reverse_new_face, Hypot, V3};
    let vector = |[x, y, z]: [f64; 3]| V3(x as f32, y as f32, z as f32);
    let eye = eye
        .map(|p| point(p.map(|x| x * scale)))
        .transpose()?
        .map(vector);
    if reverse_new_face(
        rings[0].iter().map(|&i| vector(mesh.points[i])),
        eye,
        Hypot::native(),
    ) {
        for ring in rings {
            ring[1..].reverse();
        }
    }
    Ok(())
}

fn close_path(mesh: &mut MeshTopology, eye: Option<[f64; 3]>, scale: f64) -> Result<()> {
    let n = open_path(mesh)?;
    if !(3..=super::super::profile::MAX_CORNERS).contains(&n) {
        return fail("path", "Close an open chain of 3 to 512 vertices.");
    }
    let mut rings = vec![(0..n).collect()];
    orient_face(mesh, &mut rings, eye, scale)?;
    // Retain every existing edge and vertex ID, including collinear splits.
    // The explicit builder checks planarity, crossing and welding as usual.
    mesh.edges.push([n - 1, 0]);
    mesh.faces.push(rings);
    Ok(())
}

/// An explicit command on an existing wire object. Never infer a closure
/// during a translation, or change vertex order to create a profile.
fn fill_loops(mesh: &mut MeshTopology, eye: Option<[f64; 3]>, scale: f64) -> Result<()> {
    if !mesh.faces.is_empty() {
        return fail("not_wire", "Choose a wire object without existing faces.");
    }
    if !mesh.hidden.is_empty() || !mesh.soft.is_empty() || !mesh.curved.is_empty() {
        return fail(
            "wire_edges",
            "Choose visible, straight, unsmoothed boundary edges.",
        );
    }
    let mut rings = super::super::profile::traced_rings(&mesh.points, &mesh.edges, false)?;
    orient_face(mesh, &mut rings, eye, scale)?;
    mesh.faces.push(rings);
    Ok(())
}

pub(super) fn visible_face(attrs: &formo_api::MeshAttributes, face: usize) -> Result<()> {
    if attrs
        .faces
        .binary_search_by_key(&face, |a| a.face)
        .is_ok_and(|i| attrs.faces[i].hidden)
    {
        return fail("hidden", "Choose visible faces to pull and open.");
    }
    Ok(())
}

// A missing front paint inherits from the placement, while a missing
// back paint behind an explicit front stays blank (FaceAttributes::paints).
// Swapping sparse slots would add or lose the placement's finish.
pub(super) fn ensure_reversible(row: &formo_api::FaceAttributes, has_owner_paint: bool) -> Result<()> {
    if has_owner_paint && !row.double_sided && row.material.is_some() != row.back_material.is_some() {
        return fail(
            "attribute_conflict",
            "Paint both sides explicitly before reversing a face on a painted placement.",
        );
    }
    Ok(())
}

pub(super) fn apply(
    mesh: &mut MeshTopology,
    edit: TopologyEdit,
    scale: f64,
    attrs: &mut formo_api::MeshAttributes,
    owner: Option<&String>,
    other_owner_paint: bool,
    retained: &mut super::opening::Retained,
    deformation: &mut Option<super::scaling::Guard>,
    arc: Option<&super::pull::ArcPull>,
    roles: Option<&mut Vec<u8>>,
) -> Result<Vec<Relation>> {
    match edit {
        TopologyEdit::RoundCorner {
            edges,
            distance,
            segments,
        } => {
            *retained = super::opening::graph_controls(mesh)?;
            let changes = bevel::round_corner(mesh, attrs, edges, distance * scale, segments)?;
            retained.remap(&changes)?;
            Ok(changes)
        }
        TopologyEdit::Bevel {
            elements,
            mut options,
        } => {
            options.size *= scale;
            *retained = super::opening::graph_controls(mesh)?;
            let changes = bevel::apply(mesh, attrs, &elements, &options)?;
            retained.remap(&changes)?;
            Ok(changes)
        }
        TopologyEdit::FollowPath { face, path, closed } => {
            follow::with_controls(
                mesh,
                attrs,
                face,
                &path,
                follow::Sweep::Path(closed),
                scale,
                roles,
                retained,
                owner.is_some() || other_owner_paint,
            )
        }
        TopologyEdit::Revolve { face, path } => {
            follow::apply(
                mesh,
                attrs,
                face,
                &path,
                follow::Sweep::Revolve,
                scale,
                roles,
            )
        }
        TopologyEdit::SetHidden { elements, hidden } => {
            // Preserve softness, curvature, both sides of paint, UVs and layer.
            // Require every requested flag to change. A stale pick cannot
            // claim a previously hidden edge as part of the new hide batch.
            if elements.is_empty() || elements.len() > mesh.edges.len() + mesh.faces.len() {
                return fail("selection", "Choose edges or faces.");
            }
            let mut edges = vec![false; mesh.edges.len()];
            for &i in &mesh.hidden {
                edges[i] = true;
            }
            let mut faces = std::collections::BTreeSet::new();
            for e in elements {
                match e.kind {
                    ElementKind::Edge if e.index < edges.len() && edges[e.index] != hidden => {
                        edges[e.index] = hidden
                    }
                    ElementKind::Face if e.index < mesh.faces.len() && faces.insert(e.index) => {
                        if attrs
                            .faces
                            .binary_search_by_key(&e.index, |a| a.face)
                            .is_ok_and(|i| attrs.faces[i].hidden)
                            == hidden
                        {
                            return fail("unchanged", "Choose faces with the opposite visibility.");
                        }
                    }
                    _ => return fail("selection", "Check the original edges and faces."),
                }
            }
            mesh.hidden = edges
                .into_iter()
                .enumerate()
                .filter_map(|(i, h)| h.then_some(i))
                .collect();
            for row in &mut attrs.faces {
                if faces.remove(&row.face) {
                    row.hidden = hidden;
                }
            }
            if hidden {
                attrs
                    .faces
                    .extend(faces.into_iter().map(|face| formo_api::FaceAttributes {
                        face,
                        hidden: true,
                        ..Default::default()
                    }));
                attrs.faces.sort_unstable_by_key(|a| a.face);
            } else {
                attrs
                    .faces
                    .retain(|a| !crate::model::attributes::empty_face(a));
            }
            Ok(vec![])
        }
        TopologyEdit::StyleEdges { edges, style } => {
            use formo_api::EdgeStyle;
            if edges.is_empty() || edges.len() > mesh.edges.len() {
                return fail("edge", "Select existing edges.");
            }
            let mut selected = vec![false; mesh.edges.len()];
            for i in edges {
                if i >= selected.len() || selected[i] {
                    return fail("edge", "Select each original edge once.");
                }
                selected[i] = true;
            }
            let flags = |current: &[usize], set: bool| {
                let mut bits = vec![false; mesh.edges.len()];
                for &i in current {
                    bits[i] = true
                }
                bits.into_iter()
                    .enumerate()
                    .filter_map(|(i, flag)| (if selected[i] { set } else { flag }).then_some(i))
                    .collect::<Vec<_>>()
            };
            let soft = flags(&mesh.soft, matches!(style, EdgeStyle::Soften));
            let hidden = flags(&mesh.hidden, matches!(style, EdgeStyle::Hide));
            if soft == mesh.soft && hidden == mesh.hidden {
                return fail("unchanged", "No edges changed.");
            }
            mesh.soft = soft;
            mesh.hidden = hidden;
            Ok(vec![])
        }
        TopologyEdit::EraseElements {
            elements,
            keep_shared,
        } => super::subset::filter(
            mesh,
            attrs,
            &elements,
            if keep_shared {
                super::subset::Mode::Detach
            } else {
                super::subset::Mode::Erase
            },
        ),
        TopologyEdit::PaintSample { reference_opacity: Some(_), .. } => {
            return fail("reference_image", "Resolve reference paint in the document.");
        }
        TopologyEdit::PaintSample {
            reference_opacity: None,
            material,
            back,
            placements,
        } => {
            crate::model::textures::paint_sample(mesh, attrs, owner, &material, back, placements)?;
            Ok(Vec::new())
        }
        TopologyEdit::PositionTexture {
            face, back, uvw, ..
        } => {
            let outer = mesh
                .faces
                .get(face)
                .and_then(|f| f.first())
                .ok_or_else(|| formo_api::Failure::new("face", "Pick an existing face."))?;
            let row = attrs
                .faces
                .iter_mut()
                .find(|r| r.face == face)
                .ok_or_else(|| formo_api::Failure::new("face", "Pick a painted face."))?;
            let target = if back {
                &mut row.back_texture
            } else {
                &mut row.texture
            };
            let next = uvw.map(crate::model::textures::map);
            if *target == next {
                return fail("unchanged", "Texture placement did not change.");
            }
            if let Some(m) = uvw {
                crate::model::textures::validate(&mesh.points, outer, m)?;
            }
            *target = next;
            Ok(Vec::new())
        }
        TopologyEdit::SetAttributes { attributes } => {
            crate::model::attributes::replace(
                attrs,
                attributes,
                mesh.edges.len(),
                mesh.faces.len(),
            )?;
            Ok(Vec::new())
        }
        TopologyEdit::SplitEdge { edge, parameter } => {
            let index = mesh.points.len();
            let p = point_on_edge(mesh, edge, parameter)?;
            let (relation, stored) = split_at(mesh, edge, p, attrs)?;
            mesh.points[index] = stored;
            Ok(vec![relation])
        }
        TopologyEdit::ExtendPath { point } => {
            extend_path(mesh, point, scale)?;
            Ok(Vec::new())
        }
        TopologyEdit::ClosePath { eye } => {
            close_path(mesh, eye, scale)?;
            Ok(Vec::new())
        }
        TopologyEdit::FillLoops { eye } => {
            fill_loops(mesh, eye, scale)?;
            Ok(Vec::new())
        }
        TopologyEdit::SplitFace { face, vertices } => {
            divide(mesh, &[face], &vertices, false, attrs, Splits::default())
        }
        TopologyEdit::CutFace {
            face,
            ends,
            join_crossings,
        } => cut_face(mesh, &[face], ends, join_crossings, attrs),
        TopologyEdit::CutAcross {
            faces,
            ends,
            join_crossings,
        } => {
            if !(2..=64).contains(&faces.len()) {
                return fail("limit", "Choose 2 to 64 consecutive faces.");
            }
            cut_face(mesh, &faces, ends, join_crossings, attrs)
        }
        TopologyEdit::InsetLoop {
            face,
            points,
            join_crossings,
        } => {
            let edges = inset::apply(mesh, face, points, scale, join_crossings, attrs)?;
            Ok(panel_changes(mesh, attrs, face, edges))
        }
        TopologyEdit::InsetCircle { face, mut points } => {
            if !mesh.curved.is_empty() || !mesh.hidden.is_empty() || !mesh.soft.is_empty() {
                return fail("curve", "Pick a clear support without protected edges.");
            }
            if !(12..=256).contains(&points.len()) {
                return fail("segments", "Use 12 to 256 circle segments.");
            }
            for p in &mut points {
                *p = p.map(|v| v * scale);
            }
            super::circular::regular(&points, false)?;
            let sides = points.len();
            let edges = inset::apply(mesh, face, points, 1., false, attrs)?;
            if !edges.is_empty() {
                return fail("circle", "Keep the full circle inside a single face.");
            }
            let rows = roles.ok_or_else(|| Failure::new("circle", "Bind the original plate."))?;
            // Contacts has already appended the directed chords. The panel
            // may have reversed its winding while keeping the first station.
            // Only reverse a proven complete new run, never an existing edge.
            let invalid = || Failure::new("circle", "Keep one complete circular panel.");
            let [ring] = mesh.faces.last().ok_or_else(invalid)?.as_slice() else {
                return Err(invalid());
            };
            let added = mesh.edges.get_mut(rows.len()..).ok_or_else(invalid)?;
            if added.len() != sides {
                return Err(invalid());
            }
            if !boundary(ring).eq(added.iter().copied()) {
                if !boundary(ring).eq(added.iter().rev().map(|&[a, b]| [b, a])) {
                    return Err(invalid());
                }
                added.reverse();
                for edge in added {
                    edge.reverse();
                }
            }
            rows.resize(mesh.edges.len(), 1);
            Ok(panel_changes(mesh, attrs, face, edges))
        }
        TopologyEdit::InsetRectangle {
            face,
            corners,
            join_boundary,
        } => {
            let span = super::opening::inset(mesh, face, corners, scale, join_boundary, attrs)?;
            Ok(panel_changes(mesh, attrs, face, span))
        }
        TopologyEdit::MovePartitionEdge { edge, distance } => {
            let graph = super::connectivity::SurfaceGraph::read(mesh)?;
            let (positions, direction) =
                super::seam::shifted(&graph, edge, distance * scale, attrs)?;
            *retained = super::opening::stored_controls(&graph);
            retained.divider = Some((edge, direction));
            move_vertices(mesh, positions, 1.)
        }
        TopologyEdit::MoveOpeningEdge { edge, distance } => {
            let positions = super::opening::shifted(
                mesh,
                edge,
                distance * scale,
                attrs,
                &mut retained.opening,
            )?;
            move_vertices(mesh, positions, 1.)
        }
        TopologyEdit::OffsetFace { face, distance } => {
            let distance = distance * scale;
            visible_face(attrs, face)?;
            let (points, enclosed) = super::offset::contour(mesh, face, distance)?;
            if mesh.faces.len() > 1 {
                // The contour is already in local meters. Validate both its
                // intended and stored positions against all adjacent geometry.
                let edges = inset::apply(mesh, face, points, 1., false, attrs)?;
                return Ok(panel_changes(mesh, attrs, face, edges));
            }
            let child = mesh.faces.len();
            super::offset::apply_isolated(mesh, face, distance, points, &enclosed)?;
            inherit_face(attrs, face, child);
            if distance > 0. {
                Ok(vec![relation(ElementKind::Face, face, vec![face, child])])
            } else {
                // The entire original face survives an outward extension.
                Ok(Vec::new())
            }
        }
        TopologyEdit::PullFace {
            face,
            distance,
            keep_base,
        } => {
            let next = mesh.faces.len();
            visible_face(attrs, face)?;
            let distance = distance * scale;
            let graph = super::connectivity::SurfaceGraph::read(mesh)?;
            let circle = arc.is_none() && roles.is_some();
            let effect = if let Some(band) = super::opening::prepare_pull(&graph, face, keep_base)?
            {
                if circle {
                    return fail("circle", "Keep the complete circular panel.");
                }
                super::opening::pull(mesh, band, face, distance, attrs)?
            } else {
                let plan = super::pull::prepare(&graph, face, distance, keep_base, attrs, arc)?;
                if circle && (plan.back.is_none() || keep_base) {
                    return fail("circle", "Push the circular panel exactly to the opposite face.");
                }
                retained.caps.extend_from_slice(&plan.verify);
                retained.opening = super::opening::opening_hints(&graph);
                if plan.back.is_none() && !plan.reveal {
                    return super::pull::apply(
                        mesh, plan, face, distance, keep_base, attrs, retained,
                        owner.is_some() || other_owner_paint,
                    );
                }
                if let Some(back) = plan.back {
                    visible_face(attrs, back)?;
                    if let Some(previous) = retained.opening.as_mut().and_then(|c| c.panel.as_mut())
                    {
                        if previous.face == face {
                            return fail(
                                "opening_controls",
                                "Finish the existing panel before pulling another.",
                            );
                        }
                        previous.face -= usize::from(previous.face > face);
                    }
                }
                super::pull::move_panel(mesh, face, plan.cap, plan.separate.as_deref());
                if let Some(rows) = roles.filter(|_| circle) {
                    mesh.edges.extend(boundary(&mesh.faces[face][0]));
                    rows.resize(mesh.edges.len(), 2);
                }
                super::opening::finish(mesh, face, plan.back)
            };
            // Each new reveal inherits the removed panel. A split
            // supporting surface inherits its own independent paint.
            let limit = mesh.faces.len() - usize::from(effect.split.is_some());
            for wall in next..limit {
                inherit_face(attrs, face, wall);
            }
            if let Some(source) = effect.split {
                inherit_face(attrs, source, limit);
            }
            if !effect.through {
                return Ok(Vec::new());
            }
            mesh.faces.remove(face);
            crate::model::attributes::remove_face(attrs, face);
            let mut changes = vec![relation(ElementKind::Face, face, Vec::new())];
            for index in 0..next {
                if index == face {
                    continue;
                }
                let dest = index - usize::from(index > face);
                if effect.split == Some(index) {
                    changes.push(relation(ElementKind::Face, index, vec![dest, limit - 1]));
                } else if index != dest {
                    changes.push(relation(ElementKind::Face, index, vec![dest]));
                }
            }
            changes.extend(effect.edges);
            Ok(changes)
        }
        TopologyEdit::MergeFaces { edge } => merge_faces(mesh, edge, attrs),
        TopologyEdit::ReverseFaces { faces } => {
            if faces.is_empty() || faces.len() > mesh.faces.len() {
                return fail("face", "Reverse one or more distinct faces.");
            }
            let mut seen = vec![false; mesh.faces.len()];
            for (i, face) in faces.into_iter().enumerate() {
                if face >= seen.len() || std::mem::replace(&mut seen[face], true) {
                    let mut error = Failure::new("face", "Choose each current face only once.");
                    error.item = Some(i);
                    return Err(error);
                }
                for ring in &mut mesh.faces[face] {
                    ring[1..].reverse();
                }
            }
            Ok(Vec::new())
        }
        TopologyEdit::MoveElement { .. }
        | TopologyEdit::MoveConnected { .. }
        | TopologyEdit::MoveElements { .. }
        | TopologyEdit::MoveWithFolds { .. } => {
            let folds = matches!(edit, TopologyEdit::MoveWithFolds { .. });
            let (elements, connected, delta) = match edit {
                TopologyEdit::MoveElement { element, delta } => (vec![element], false, delta),
                TopologyEdit::MoveConnected { element, delta } => (vec![element], true, delta),
                TopologyEdit::MoveElements { elements, delta }
                | TopologyEdit::MoveWithFolds { elements, delta } => (elements, false, delta),
                _ => unreachable!(),
            };
            let wires_only = roles.is_some_and(|r| super::circular::closed(&mesh.edges, r));
            super::linked::shifted(
                mesh, &elements, connected, wires_only, delta.map(|x| x * scale),
                attrs, folds, retained, deformation,
            )
        }
        TopologyEdit::RotateElements { .. } | TopologyEdit::RotateWithFolds { .. } => {
            fail("scope", "Rotate in the observed placement frame.")
        }
        TopologyEdit::CopyWithin { .. } | TopologyEdit::RotateWithin { .. } => {
            fail("scope", "Copy inside a verified occurrence.")
        }
        TopologyEdit::MoveVertices { positions } => move_vertices(mesh, positions, scale),
    }
}
