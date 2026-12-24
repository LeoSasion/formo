// SPDX-License-Identifier: GPL-3.0-or-later
//! Join authored boundaries in one editable context. The graph builder and
//! batch construction retain the caller's original connectivity.
use super::{edit, intersections, local, Mesh, MeshTopology, Result};
use crate::model::{
    explicit::{boundary, pair, plane},
    geometry::{precise_point, Orientation, Point},
    linework::{key, MAX_ITEMS},
};
use formo_api::{
    ElementKind, FaceAttributes, Failure, MeshAttributes, Object, PairIntersection, Relation,
};
use std::collections::HashMap;

pub(in crate::model) mod crossing;
pub(in crate::model) mod equator;

/// The incoming mesh after interval splits, expressed in destination rows.
/// Shared intervals and interfaces point to their reused rows as well.
#[derive(Debug)]
pub(in crate::model) struct Incoming {
    pub splits: Vec<Relation>,
    pub edges: Vec<usize>,
    pub faces: Vec<usize>,
}

pub(in crate::model) struct Plan {
    pub incoming: Option<Incoming>,
    pub(super) disk: Option<crate::model::geometry::Radial>,
    pub crossing: Option<crossing::Crossing>,
    pub equator: Option<equator::Equator>,
    pub graph: MeshTopology,
    pub(super) wire_roles: Option<Vec<u8>>,
    pub attrs: MeshAttributes,
    pub relations: Vec<Relation>,
    pub per_face_paint: bool,
    pub(super) controls: super::opening::Retained,
}

fn conflict() -> Failure {
    Failure::new(
        "join_conflict",
        "Cannot join the boundaries without losing geometry or attributes.",
    )
}

fn limit() -> Failure {
    Failure::new("limit", "Reduce the number of edges in the join.")
}

fn distance(a: Point, b: Point) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
}

fn editable(mesh: &Mesh) -> bool {
    mesh.section_circle().is_none()
        && mesh.crossing().is_none()
        && mesh.source().is_none()
        && mesh.attributes().is_none_or(|a| {
            a.edges.iter().all(|e| !e.protected)
                && a.faces.iter().all(|f| !f.hidden && !f.protected)
        })
}

/// Keep the survivor's frame, including a work plane rotated away from XY.
/// Never introduce a new contact by discarding a small placement component.
fn project(src: &Object, dst: &Object, g: &mut MeshTopology) -> Result<()> {
    let a = src.translation.unwrap_or_default();
    let b = dst.translation.unwrap_or_default();
    let from = Orientation::from(src);
    let to = Orientation::from(dst).linear().inverse_axes();
    if from.mirrored != Orientation::from(dst).mirrored {
        return Err(conflict());
    }
    for p in &mut g.points {
        let world = from.apply(*p);
        let relative = std::array::from_fn(|k| (a[k] - b[k]) + world[k]);
        let mut exact = to.apply(relative);
        // Undo only cancellation in the change of basis. A genuine small
        // component with no opposite contribution must remain nonzero.
        for (value, row) in exact.iter_mut().zip(to.0) {
            let scale: f64 = (0..3).map(|i| (row[i] * relative[i]).abs()).sum();
            if value.abs() <= scale * 8. * f64::EPSILON {
                *value = 0.;
            }
        }
        *p = exact;
    }
    Ok(())
}

// Re-expressing distant geometry at a new local origin can round a gap
// away or turn a single crossing into a shared interval.
fn same_contact(before: &PairIntersection, after: &PairIntersection) -> bool {
    use PairIntersection::{Disjoint, Linear};
    match (before, after) {
        (Disjoint, Disjoint) => true,
        (
            Linear {
                points: p,
                segments: s,
            },
            Linear {
                points: q,
                segments: t,
            },
        ) => {
            p.len() == q.len()
                && s.len() == t.len()
                && p.iter()
                    .chain(s.iter().flatten())
                    .zip(q.iter().chain(t.iter().flatten()))
                    .all(|(&a, &b)| distance(a, b) < 0.00005)
        }
        _ => false,
    }
}

fn splits(
    g: &mut MeshTopology,
    attrs: &mut MeshAttributes,
    cuts: Vec<Vec<Point>>,
    keep: bool,
    checked_rounding: &[(usize, Point, Point)],
) -> Result<Vec<Relation>> {
    let mut relations = Vec::new();
    for (i, mut points) in cuts.into_iter().enumerate() {
        if points.is_empty() {
            continue;
        }
        let [a, b] = g.edges[i].map(|v| g.points[v]);
        let axis = crate::segment::Projection::new(a, b);
        points.sort_by(|p, q| axis.parameter(*p).total_cmp(&axis.parameter(*q)));
        points.dedup();
        // FM lineage permits three successors per original edge.
        if keep && points.len() > 2 {
            return Err(limit());
        }
        let mut pieces = vec![i];
        for p in points {
            let edge = *pieces.last().unwrap();
            let (r, stored) = edit::split_at(g, edge, p, attrs)?;
            if !intersections::collinear([a, b], stored)
                && !checked_rounding.contains(&(i, p, stored))
            {
                return Err(conflict());
            }
            *g.points.last_mut().unwrap() = stored;
            pieces.push(r.targets[1]);
        }
        relations.push(edit::relation(ElementKind::Edge, i, pieces));
    }
    Ok(relations)
}

// Explicit curve runs must stay contiguous and directed. Ordinary splits
// can append their last piece. For a split on a marked interval, place the
// pieces next to their source and report every changed row to lineage.
fn split_runs(
    graph: &mut MeshTopology,
    attrs: &mut MeshAttributes,
    cuts: Vec<Vec<Point>>,
    keep: bool,
    roles: &mut Vec<u8>,
    checked_rounding: &[(usize, Point, Point)],
) -> Result<Vec<Relation>> {
    let n = graph.edges.len();
    let reorder = graph.curved.iter().any(|&i| !cuts[i].is_empty());
    let changes = splits(graph, attrs, cuts, keep, checked_rounding)?;
    if !reorder {
        if !roles.is_empty() {
            roles.resize(graph.edges.len(), 0);
        }
        return Ok(changes);
    }
    if roles.len() != n || graph.edges.len() > MAX_ITEMS {
        return Err(conflict());
    }
    let mut changes = changes.into_iter().peekable();
    let mut indices = vec![0; graph.edges.len()];
    let mut edges = Vec::with_capacity(graph.edges.len());
    let mut updated = Vec::with_capacity(graph.edges.len());
    let mut links = Vec::new();
    for (i, &role) in roles.iter().enumerate() {
        let start = edges.len();
        let change = changes.next_if(|r| r.source.index == i);
        let parts = change
            .as_ref()
            .map_or(std::slice::from_ref(&i), |r| r.targets.as_slice());
        for &old in parts {
            indices[old] = edges.len();
            edges.push(graph.edges[old]);
            updated.push(role);
        }
        if start != i || parts.len() > 1 {
            links.push(edit::relation(
                ElementKind::Edge,
                i,
                (start..edges.len()).collect(),
            ));
        }
    }
    if edges.len() != graph.edges.len() || changes.next().is_some() {
        return Err(conflict());
    }
    for flags in [&mut graph.soft, &mut graph.hidden] {
        for i in flags.iter_mut() {
            *i = indices[*i];
        }
        flags.sort_unstable();
    }
    for row in &mut attrs.edges {
        row.edge = indices[row.edge];
    }
    attrs.edges.sort_unstable_by_key(|r| r.edge);
    graph.curved = updated
        .iter()
        .enumerate()
        .filter_map(|(i, &r)| (r != 0).then_some(i))
        .collect();
    graph.edges = edges;
    *roles = updated;
    Ok(links)
}

// A placement's inherited color cannot become the default for its
// neighbor. Expand it only on the faces that actually inherited it.
fn inherit(attrs: &mut MeshAttributes, object: &Object, count: usize) {
    let Some(name) = &object.material else { return };
    let mut rows = std::mem::take(&mut attrs.faces).into_iter().peekable();
    for face in 0..count {
        let mut row = rows.next_if(|r| r.face == face).unwrap_or(FaceAttributes {
            face,
            ..Default::default()
        });
        if row.material.is_none() {
            row.material = Some(name.clone());
            row.double_sided = row.back_material.is_none();
        }
        attrs.faces.push(row);
    }
}

// A pair of coincident, opposite sheets is not a solid interface. Require
// a side attached to each interval, with the solids on opposite sides.
fn backed(mesh: &MeshTopology, face: usize) -> Result<bool> {
    let ring = &mesh.faces[face][0];
    let (origin, normal, _) = plane(&mesh.points, ring)?;
    let mut sides: std::collections::HashSet<_> = boundary(ring).map(|[a, b]| [b, a]).collect();
    for (i, other) in mesh.faces.iter().enumerate() {
        if i == face {
            continue;
        }
        for edge in boundary(&other[0]) {
            if !sides.remove(&edge) {
                continue;
            }
            let mut behind = false;
            for &v in other.iter().flatten() {
                let z = (sculta_core::math::Vec3::from_array(mesh.points[v]) - origin).dot(normal);
                if z > 0.00005 {
                    return Ok(false);
                }
                behind |= z < -0.0001;
            }
            if !behind {
                return Ok(false);
            }
        }
    }
    Ok(sides.is_empty())
}

fn same_ring(a: &[usize], b: &[usize]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let Some(i) = b.iter().position(|v| *v == a[0]) else {
        return false;
    };
    (0..a.len()).all(|j| a[j] == b[(i + j) % b.len()])
        || (0..a.len()).all(|j| a[j] == b[(i + b.len() - j) % b.len()])
}

/// Intersect both sets before mutating either one. Splits update every
/// incident ring, including reverse uses and non-manifold fans.
pub(in crate::model) fn plan(
    (dst, base): (&Object, &Mesh),
    (src, incoming): (&Object, &Mesh),
    budget: &mut usize,
    lifting_group: bool,
) -> Result<Option<Box<Plan>>> {
    // Only an existing, independently addressable disk can transfer its
    // curve and dimension identities. Never use this for new_leaf.
    if !lifting_group && base.section_circle().is_some() && incoming.radial().is_some() {
        if let Some(plan) = equator::plan(
            (dst, base),
            (src, incoming),
            &local(base)?,
            &local(incoming)?,
            budget,
        )? {
            return Ok(Some(plan));
        }
    }
    plan_for(
        (dst, base),
        (src, incoming),
        budget,
        if lifting_group {
            Purpose::Dissolve
        } else {
            Purpose::Contact
        },
    )
}

/// Only an unpublished copy is free to take new curve IDs. Existing
/// owners still go through the relocation and reference guards in plan.
pub(in crate::model) fn new_leaf(
    dst: (&Object, &Mesh),
    src: (&Object, &Mesh),
    budget: &mut usize,
) -> Result<Option<Box<Plan>>> {
    if let Some(plan) = crossing::plan(dst, src, budget)? {
        return Ok(Some(plan));
    }
    let purpose = if src.1.wire_roles().is_some() {
        Purpose::NewCopy
    } else {
        Purpose::Contact
    };
    plan_for(dst, src, budget, purpose)
}

/// Keep the stationary occurrence when lifting a boundary out of a group.
/// The contact and attribute checks happen in reunite.
pub(in crate::model) fn restore_boundary(a: &Mesh, b: &Mesh) -> bool {
    a.wire_roles().is_some() && b.wire_roles().is_some()
        || a.wire_circle().is_some() && b.radial().is_some()
        || b.wire_circle().is_some() && a.radial().is_some()
}

pub(in crate::model) fn reunite(
    dst: (&Object, &Mesh),
    src: (&Object, &Mesh),
    budget: &mut usize,
) -> Result<Option<Box<Plan>>> {
    let (owner, base) = dst;
    let (lifted, incoming) = src;
    // A tagged wire and its matching disk have already verified every
    // original chord. Do not snap one local frame to another on dissolve.
    let (rim, disk) = if base.wire_circle().is_some() {
        (base, incoming)
    } else {
        (incoming, base)
    };
    if let Some(r) = rim.wire_circle().filter(|r| {
        disk.radial() == Some(*r)
            && owner.translation == lifted.translation
            && Orientation::from(owner).rows().0 == Orientation::from(lifted).rows().0
    }) {
        *budget = budget.checked_sub(2 * r.sides as usize).ok_or_else(limit)?;
        let attrs = disk.attributes().cloned().unwrap_or_default();
        let rim_edges = rim
            .attributes()
            .map(|a| a.edges.as_slice())
            .unwrap_or_default();
        if owner.material != lifted.material
            || !editable(base)
            || !editable(incoming)
            || rim_edges != attrs.edges
        {
            return Err(conflict());
        }
        return Ok(Some(Box::new(Plan {
            incoming: None,
            disk: Some(r),
            graph: local(disk)?,
            attrs,
            wire_roles: None,
            crossing: None,
            equator: None,
            relations: Vec::new(),
            per_face_paint: false,
            controls: Default::default(),
        })));
    }
    plan_for(dst, src, budget, Purpose::Reunite)
}

pub(in crate::model) fn draw_wire(
    dst: (&Object, &Mesh),
    src: (&Object, &Mesh),
    budget: &mut usize,
    bound: bool,
) -> Result<Option<Box<Plan>>> {
    let purpose = if bound && !dst.1.wire().faces.is_empty() && src.1.stroke_segments().is_some() {
        Purpose::DrawFace
    } else {
        Purpose::DrawWire
    };
    plan_for(dst, src, budget, purpose)
}

fn plan_for(
    (dst, base): (&Object, &Mesh),
    (src, incoming): (&Object, &Mesh),
    budget: &mut usize,
    purpose: Purpose,
) -> Result<Option<Box<Plan>>> {
    let a = local(base)?;
    let b = local(incoming)?;
    // A compact wall with an aperture retains parametric controls. It
    // cannot be converted into an explicit loose graph by a neighboring edit.
    if (!base.is_explicit() && super::parametric_wall(&a))
        || (!incoming.is_explicit() && super::parametric_wall(&b))
    {
        return Ok(None);
    }
    combine(
        (dst, Some(base), a),
        (src, incoming, b),
        budget,
        purpose,
        None,
    )
}

struct CopyRows<'a> {
    // Indices refer to the current destination and the compact selection,
    // not to the original definition passed for placement and edit gates.
    current_roles: Option<&'a [u8]>,
    selected_roles: Option<&'a [u8]>,
    attrs: MeshAttributes,
    selected: MeshAttributes,
    motion: Motion,
}

enum Motion {
    Shift(Point),
    Turn { pivot: Point, rotation: Orientation },
}

impl Motion {
    fn displacement(&self, frame: Orientation, origin: Point, p: Point) -> Result<Point> {
        match self {
            Self::Shift(v) => Ok(*v),
            Self::Turn { pivot, rotation } => {
                let offset = frame.apply(p);
                let original = std::array::from_fn(|i| origin[i] + offset[i]);
                let (_, destination) = rotation.pivoted(original, *pivot)?;
                Ok(std::array::from_fn(|i| destination[i] - original[i]))
            }
        }
    }
}

/// Every position starts from the initial subset, even if an earlier
/// position split its boundary. Intermediate graphs stay in original
/// indexing until the one final explicit build and history transition.
pub(super) fn copy_within(
    object: &Object,
    mesh: &Mesh,
    graph: &MeshTopology,
    edit: formo_api::TopologyEdit,
    scale: f64,
    topology_left: &mut usize,
) -> Result<Box<Plan>> {
    use formo_api::TopologyEdit;
    let (elements, motions) = match edit {
        TopologyEdit::CopyWithin { elements, offsets } if (1..=129).contains(&offsets.len()) => {
            let motions = offsets
                .into_iter()
                .map(|v| Motion::Shift(v.map(|x| x * scale)))
                .collect::<Vec<_>>();
            (elements, motions)
        }
        TopologyEdit::RotateWithin {
            elements,
            axis,
            pivot,
            degrees,
        } if (1..=129).contains(&degrees.len()) => {
            let mut motions = Vec::with_capacity(degrees.len());
            let pivot = pivot.map(|x| x * scale);
            for angle in degrees {
                if !(f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&angle)
                    || angle % 360. == 0.
                {
                    return Err(Failure::new(
                        "rotation",
                        "Choose a nonzero signed rotation within range.",
                    ));
                }
                motions.push(Motion::Turn {
                    pivot,
                    rotation: Orientation::about(axis, angle)?,
                });
            }
            (elements, motions)
        }
        _ => return Err(conflict()),
    };
    if !editable(mesh) || (!graph.curved.is_empty() && mesh.wire_roles().is_none()) {
        return Err(conflict());
    }
    let mut selected = graph.clone();
    let mut attrs = mesh.attributes().cloned().unwrap_or_default();
    let mut paint = attrs.clone();
    let removed = super::subset::filter(
        &mut selected,
        &mut paint,
        &elements,
        super::subset::Mode::Copy,
    )?;
    let mut current_roles = mesh.wire_roles().map(<[u8]>::to_vec);
    let selected_roles = current_roles
        .as_deref()
        .map(|source| {
            super::lineage::filtered_roles(&selected, source, &removed, true, Some(mesh), None)
        })
        .transpose()?
        .flatten();
    let mut budget = 4_194_304usize;
    let mut original = graph.clone();
    let mut splits = std::collections::BTreeMap::<usize, Vec<usize>>::new();
    let mut motions = motions.into_iter().peekable();
    while let Some(motion) = motions.next() {
        super::charge(&selected, topology_left)?;
        let mut prior = super::opening::graph_controls(&original)?;
        let mut plan = combine(
            (object, Some(mesh), original),
            (object, mesh, selected.clone()),
            &mut budget,
            if current_roles.is_some() {
                Purpose::NewCopy
            } else {
                Purpose::Contact
            },
            Some(CopyRows {
                current_roles: current_roles.as_deref(),
                selected_roles: selected_roles.as_deref(),
                attrs,
                selected: paint.clone(),
                motion,
            }),
        )?
        .ok_or_else(conflict)?;
        prior.remap(&plan.relations)?;
        prior.check(&plan.graph, &plan.attrs)?;
        // A split retains the first segment's original index. Compose
        // only original edges, never report a new seam as an old source.
        let mut changes: HashMap<_, _> = plan
            .relations
            .drain(..)
            .map(|r| (r.source.index, r.targets))
            .collect();
        for row in splits.values_mut() {
            let mut next = Vec::new();
            for id in row.drain(..) {
                if let Some(parts) = changes.remove(&id) {
                    next.extend(parts)
                } else {
                    next.push(id)
                }
            }
            if next.len() > 3 {
                return Err(limit());
            }
            *row = next;
        }
        splits.extend(changes.into_iter().filter(|(i, _)| *i < graph.edges.len()));
        if motions.peek().is_none() {
            plan.relations = splits
                .into_iter()
                .map(|(i, ids)| edit::relation(ElementKind::Edge, i, ids))
                .collect();
            return Ok(plan);
        }
        plan.controls.check(&plan.graph, &plan.attrs)?;
        original = plan.graph;
        current_roles = plan.wire_roles;
        // Protect every added segment against splits by later copies.
        if let Some(rows) = &current_roles {
            original.curved = rows
                .iter()
                .enumerate()
                .filter_map(|(i, &slot)| (slot != 0).then_some(i))
                .collect();
        }
        attrs = plan.attrs;
    }
    Err(conflict())
}

// Copies move each point relative to the original frame. When joining two
// objects the incoming origin instead moves to the survivor's local frame.
pub(super) enum TextureSource<'a> {
    // A direct turn keeps local point indices. Its displacement is
    // already expressed in the destination frame.
    Turn {
        points: &'a [Point],
        requested: &'a [Point],
        marked: &'a [bool],
    },
    Copy(&'a [(Point, Point)]),
    Join {
        points: &'a [Point],
        offset: Point,
    },
}

// Carry both affine rows before splitting or sharing any of the edges.
pub(super) fn carry_positions(
    attrs: &mut MeshAttributes,
    stored: &MeshTopology,
    source: TextureSource,
    frame: Orientation,
    moved: Orientation,
) -> Result<()> {
    use sculta_core::math::Vec3;
    let inverse = frame.linear().inverse_axes();
    let vec = Vec3::from_array;
    for row in &mut attrs.faces {
        let loops = &stored.faces[row.face];
        let anchor = loops[0][0];
        let (start, delta) = match source {
            TextureSource::Turn {
                points,
                requested,
                marked,
            } => {
                if !loops.iter().flatten().all(|&v| marked[v]) {
                    continue;
                }
                (points[anchor], vec(requested[anchor]) - vec(points[anchor]))
            }
            TextureSource::Copy(steps) => {
                let (start, shift) = steps[anchor];
                (start, vec(inverse.apply(shift)))
            }
            TextureSource::Join { offset, .. } => ([0.; 3], vec(inverse.apply(offset))),
        };
        for map in [&mut row.texture, &mut row.back_texture]
            .into_iter()
            .flatten()
        {
            let uv = map.uvw.as_mut().ok_or_else(conflict)?;
            for part in uv.chunks_exact_mut(4) {
                let before = vec([part[0], part[1], part[2]]);
                let after = if moved.rows().0 == frame.rows().0 {
                    before
                } else {
                    vec(inverse.apply(moved.apply(before.to_array())))
                };
                let offset = part[3] + (before - after).dot(vec(start)) - after.dot(delta);
                // Reject drift exceeding half a pixel even at the largest supported image size.
                let limit = 0.5 / f64::from(crate::model::textures::MAX_SIDE);
                for &i in loops.iter().flatten() {
                    let point = match source {
                        TextureSource::Copy(steps) => steps[i].0,
                        TextureSource::Join { points, .. } | TextureSource::Turn { points, .. } => {
                            points[i]
                        }
                    };
                    let old = before.dot(vec(point)) + part[3];
                    let new = after.dot(vec(stored.points[i])) + offset;
                    if !(new - old).is_finite() || (new - old).abs() > limit {
                        return Err(Failure::new(
                            "precision",
                            "The edit would shift texture coordinates at file precision.",
                        ));
                    }
                }
                part[..3].copy_from_slice(&after.to_array());
                part[3] = offset;
            }
            crate::model::textures::validate(&stored.points, &loops[0], *uv)?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn rigid_copy_keeps_mirrored_uv_and_checks_the_stored_hole() {
    let f = Orientation {
        mirrored: true,
        ..Default::default()
    };
    let turn = Orientation::turn(formo_api::Axis::Z, 90.);
    let mut target = MeshTopology {
        faces: vec![vec![vec![0, 1, 2, 3], vec![4, 5, 6, 7]]],
        ..Default::default()
    };
    let mut steps = Vec::new();
    for p in [
        [0., 0., 0.],
        [2., 0., 0.],
        [2., 2., 0.],
        [0., 2., 0.],
        [0.5, 0.5, 0.],
        [0.5, 1.5, 0.],
        [1.5, 1.5, 0.],
        [1.5, 0.5, 0.],
    ] {
        let q = turn.apply(f.apply(p));
        let world = f.apply(p);
        steps.push((p, std::array::from_fn(|i| q[i] - world[i])));
        target.points.push(f.rows().transposed().apply(q));
    }
    let mut attrs = MeshAttributes::default();
    attrs.faces.push(FaceAttributes {
        material: Some("Tile".into()),
        texture: Some(crate::model::textures::map([
            100., 0., 0., 0.2, 0., 2., 0., 0.8,
        ])),
        ..Default::default()
    });
    let mut copy = attrs.clone();
    carry_positions(
        &mut copy,
        &target,
        TextureSource::Copy(&steps),
        f,
        turn.after(f),
    )
    .unwrap();
    assert_eq!(
        copy.faces[0].texture.as_ref().unwrap().uvw,
        Some([0., -100., 0., 0.2, 2., 0., 0., 0.8])
    );
    let mut sibling = target.clone();
    let points: Vec<_> = steps.iter().map(|s| s.0).collect();
    let source = || TextureSource::Join {
        points: &points,
        offset: [2., 1., 0.],
    };
    let mut joined = attrs.clone();
    for p in &mut sibling.points {
        p[0] += 2.;
        p[1] -= 1.;
    }
    carry_positions(&mut joined, &sibling, source(), f, turn.after(f)).unwrap();
    let placed = joined.faces[0].texture.as_ref().unwrap().uvw.unwrap();
    assert_eq!(placed, [0., -100., 0., -99.8, 2., 0., 0., -3.2]);
    sibling.points[6][1] += 1e-5;
    assert_eq!(
        carry_positions(&mut attrs.clone(), &sibling, source(), f, turn.after(f))
            .unwrap_err()
            .code,
        "precision"
    );
    // The geometry tolerance alone would accept a ten-micron drift on the hole.
    target.points[6][1] += 1e-5;
    assert_eq!(
        carry_positions(
            &mut attrs,
            &target,
            TextureSource::Copy(&steps),
            f,
            turn.after(f)
        )
        .unwrap_err()
        .code,
        "precision"
    );
}

// A component may contain disconnected islands. Build them in the same
// frame and use the normal join checks whenever their boundaries meet.
#[derive(Clone, Copy, PartialEq)]
enum Purpose {
    DrawWire,
    DrawFace,
    NewCopy,
    Reunite,
    Contact,
    Dissolve,
    Component,
}

pub(in crate::model) fn component(
    root: &Object,
    mut result: Option<Mesh>,
    parts: Vec<(Object, Mesh)>,
    library: &crate::model::textures::Library,
    namespace: &str,
    (topology_left, attribute_bytes): (&mut usize, &mut usize),
    control: &crate::model::RequestControl,
) -> Result<Mesh> {
    use crate::model::{attributes, textures};
    let mut work = 4_194_304usize;
    let fresh = result.is_none();
    for (object, mut mesh) in parts {
        control.check()?;
        let graph = local(&mesh)?;
        // Moving the origin changes even default image tiling. Capture it
        // in the old definition before carrying both sides into the new one.
        let mut table = mesh.attributes().cloned().unwrap_or_default();
        inherit(&mut table, &object, graph.faces.len());
        for row in &mut table.faces {
            if row.double_sided
                && row
                    .material
                    .as_deref()
                    .and_then(|n| library.get(n))
                    .is_some()
            {
                row.double_sided = false;
                row.back_material.clone_from(&row.material);
            }
            for (name, map) in [
                (&row.material, &mut row.texture),
                (&row.back_material, &mut row.back_texture),
            ] {
                if map.is_none() {
                    if let Some(tile) = name.as_deref().and_then(|n| library.get(n)) {
                        let normal = plane(&graph.points, &graph.faces[row.face][0])?.1;
                        *map = Some(textures::map(tile.mapping(normal.to_array(), None)));
                    }
                }
            }
        }
        mesh.set_attributes(table);
        let base = result.as_ref();
        let prior = base.map(local).transpose()?.unwrap_or_default();
        let plan = combine(
            (root, base, prior),
            (&object, &mesh, graph),
            &mut work,
            Purpose::Component,
            None,
        )?
        .ok_or_else(conflict)?;
        if let Some(current) = result.as_mut() {
            super::apply(
                current,
                (namespace, root, None),
                None,
                None,
                super::Mutation::Join(plan),
                1.,
                (topology_left, attribute_bytes),
            )?;
        } else {
            let cost = attributes::check_mapped(
                &plan.attrs,
                plan.graph.edges.len(),
                plan.graph.faces.len(),
            )?;
            attributes::charge(attribute_bytes, cost)?;
            let mut initial = Mesh::explicit(plan.graph, 1., &mut Vec::new())?;
            plan.controls.check(&local(&initial)?, &plan.attrs)?;
            initial.set_attributes(plan.attrs);
            result = Some(initial);
        }
    }
    let mut mesh = result.ok_or_else(conflict)?;
    // Existing components retain the lineage of all previously published
    // elements. Only a brand new definition starts with an empty history.
    if fresh {
        mesh.attach_history(Default::default());
    }
    Ok(mesh)
}

fn combine(
    (dst, base, mut a): (&Object, Option<&Mesh>, MeshTopology),
    (src, incoming, mut b): (&Object, &Mesh, MeshTopology),
    budget: &mut usize,
    purpose: Purpose,
    copy: Option<CopyRows<'_>>,
) -> Result<Option<Box<Plan>>> {
    let cost = a.edges.len().saturating_mul(b.edges.len());
    *budget = budget.checked_sub(cost).ok_or_else(limit)?;
    let mut controls = if incoming.is_explicit() || copy.is_some() {
        super::opening::graph_controls(&b)?
    } else {
        Default::default()
    };
    let incoming_positions = (copy.is_none()
        && incoming
            .attributes()
            .is_some_and(crate::model::attributes::positioned))
    .then(|| b.points.clone());
    let source_points = if let Some(c) = &copy {
        let frame = Orientation::from(dst);
        let inverse = frame.linear().inverse_axes();
        let origin = dst.translation.ok_or_else(conflict)?;
        let mut steps = Vec::with_capacity(b.points.len());
        let mut moved = false;
        for p in &mut b.points {
            let world = c.motion.displacement(frame, origin, *p)?;
            let local = inverse.apply(world);
            if local.iter().any(|v| !v.is_finite()) {
                return Err(conflict());
            }
            moved |= distance(local, [0.; 3]) >= 0.0001;
            steps.push((*p, world));
            *p = std::array::from_fn(|i| p[i] + local[i]);
        }
        if !moved {
            return Err(conflict());
        }
        Some(steps)
    } else {
        project(src, dst, &mut b)?;
        None
    };
    // A detached face can leave its full wire perimeter behind. On
    // dissolution only, allow an exact wire to rejoin that same boundary.
    let mut exact_wire = matches!(purpose, Purpose::Dissolve | Purpose::Reunite)
        && b.faces.is_empty()
        && dst.material == src.material;
    // A pointer sample and a placed FM vertex may have rounded at different
    // origins. Reuse only one original endpoint at sub-micron separation.
    let reunite = purpose == Purpose::Reunite
        && incoming.wire_roles().is_some()
        && base.is_some_and(|m| m.wire_roles().is_some());
    let has_hidden = !a.hidden.is_empty() || !b.hidden.is_empty();
    for p in &mut b.points {
        let mut near = a.points.iter().filter(|&&v| distance(*p, v) < 1e-6);
        if let Some(&v) = near.next() {
            if near.next().is_some()
                || (has_hidden || reunite || purpose == Purpose::Component) && v != *p
            {
                return Err(conflict());
            }
            exact_wire &= *p == v;
            *p = v;
        }
    }
    let original = b.points.clone();
    for p in &mut b.points {
        let stored = precise_point(*p, "Move the geometry closer to the join.")?;
        if distance(*p, stored) >= 0.00005 {
            return Err(conflict());
        }
        exact_wire &= *p == stored;
        *p = stored;
    }
    if let Some(points) = &source_points {
        let frame = Orientation::from(dst);
        let inverse = frame.linear().inverse_axes();
        for (&(p, world), q) in points.iter().zip(&b.points) {
            let tolerance = frame.offset_roundoff(world);
            let local = inverse.apply(world);
            let step = std::array::from_fn(|i| q[i] - p[i]);
            let actual = frame.apply(step);
            if distance(actual, world) >= 0.00005
                || (0..3).any(|i| {
                    local[i].abs() > tolerance && step[i] * local[i] <= 0.
                        || world[i].abs() > tolerance && actual[i] * world[i] <= 0.
                })
            {
                return Err(Failure::new(
                    "precision",
                    "The copied displacement is lost at storage precision.",
                ));
            }
        }
    }
    let mut ca = vec![vec![]; a.edges.len()];
    let mut cb = vec![vec![]; b.edges.len()];
    let mut contact = false;
    // A drawn line can start or end at the displayed midpoint of a
    // chord. Only its exact FM image qualifies, never a nearby sample.
    // Check the entire rounding path on the final graph below.
    let infer_midpoint = purpose == Purpose::DrawWire
        && b.edges.len() == 1
        && b.faces.is_empty()
        && b.curved.is_empty()
        && !has_hidden;
    let mut midpoints = Vec::new();
    let mut arc_hits = Vec::new();
    let mut exact_joints = HashMap::new();
    for (i, e) in a.edges.iter().enumerate() {
        let x = e.map(|v| a.points[v]);
        for (j, f) in b.edges.iter().enumerate() {
            let y = f.map(|v| b.points[v]);
            let exact = f.map(|v| original[v]);
            if infer_midpoint && a.curved.binary_search(&i).is_ok() {
                let mid = std::array::from_fn(|k| (x[0][k] + x[1][k]) * 0.5);
                let stored = mid.map(|v| v as f32 as f64);
                if let Some(k) = y.iter().position(|&p| mid != stored && p == stored) {
                    let drift = distance(mid, stored);
                    if (exact[k] != mid && exact[k] != stored)
                        || drift >= 0.0000005
                        || drift > distance(x[0], mid) * 1e-5
                        || midpoints.iter().any(|&(_, _, p)| p == stored)
                    {
                        return Err(conflict());
                    }
                    ca[i].push(mid);
                    midpoints.push((i, mid, stored));
                    contact = true;
                    continue;
                }
            }
            let hit = intersections::finite_segments(x, y)?;
            let before = if exact != y {
                let raw = intersections::finite_segments(x, exact)?;
                if !same_contact(&raw, &hit) {
                    return Err(conflict());
                }
                Some(raw)
            } else {
                None
            };
            let PairIntersection::Linear { points, segments } = hit else {
                continue;
            };
            // A copied face may meet its neighbor at a visible seam while
            // two hidden perimeter lines merely meet end to end. Never
            // consume, split or snap a hidden interval into a junction.
            if has_hidden
                && (a.hidden.binary_search(&i).is_ok() || b.hidden.binary_search(&j).is_ok())
                && (!segments.is_empty()
                    || points
                        .iter()
                        .any(|p| !x.contains(p) || !y.contains(p) || !exact.contains(p)))
            {
                return Err(conflict());
            }
            for p in points.into_iter().chain(segments.into_iter().flatten()) {
                contact = true;
                if !x.contains(&p) {
                    ca[i].push(p);
                }
                if !y.contains(&p) {
                    if purpose == Purpose::DrawFace && !x.contains(&p) {
                        let q = precise_point(p, "Move the arc closer to its local origin.")?;
                        // Keep the same interior crossing before and after FM
                        // storage. Never bend the pre-existing seam.
                        let source = match &before {
                            None => p,
                            Some(PairIntersection::Linear { points, segments })
                                if points.len() == 1 && segments.is_empty() =>
                            {
                                points[0]
                            }
                            _ => return Err(conflict()),
                        };
                        if q != p || source != p {
                            let gap = distance(p, q).max(distance(source, q));
                            if !intersections::collinear(x, q)
                                || gap >= 0.0000005
                                || y.iter().chain(&x).any(|&end| gap > distance(p, end) * 1e-5)
                                || exact
                                    .iter()
                                    .chain(&x)
                                    .any(|&end| gap > distance(source, end) * 1e-5)
                                || exact_joints.insert(key(q), source).is_some()
                            {
                                return Err(conflict());
                            }
                            arc_hits.push((j, p, q));
                        }
                    }
                    cb[j].push(p);
                }
            }
        }
    }
    if !contact && copy.is_none() && purpose != Purpose::Component {
        return Ok(None);
    }
    for ring in b.faces.iter().flatten() {
        if plane(&original, ring)?.1.dot(plane(&b.points, ring)?.1) <= 0. {
            return Err(conflict());
        }
    }
    if base.is_some_and(|m| !editable(m)) || !editable(incoming) {
        return Err(conflict());
    }
    // Contacts on authored segments are split in their original direction.
    // The final weld still rejects any shared marked interval.
    let curved = !a.curved.is_empty() || !b.curved.is_empty();
    // Joining a straight peer into a marked owner needs no curve ID
    // transfer. Keep the owner and check every affected straight split.
    let keep_runs = curved
        && b.curved.is_empty()
        && !incoming.has_rims()
        && (matches!(purpose, Purpose::Contact | Purpose::Dissolve)
            || purpose == Purpose::DrawWire && b.edges.len() == 1 && b.faces.is_empty())
        && base.is_some_and(|m| {
            m.wire_roles().is_some()
                || a.faces.is_empty() && m.stroke_segments() == Some(a.edges.len())
        });
    // Two authored runs can meet. The document transfers
    // the original file numbers in the same transaction as the weld.
    let connect_runs = !b.curved.is_empty()
        && !a.curved.is_empty()
        && matches!(purpose, Purpose::Contact | Purpose::Dissolve)
        && (incoming.wire_roles().is_some()
            || b.faces.is_empty() && incoming.stroke_segments() == Some(b.edges.len()))
        && base.is_some_and(|m| {
            m.wire_roles().is_some()
                || a.faces.is_empty() && m.stroke_segments() == Some(a.edges.len())
        });
    if connect_runs || keep_runs {
        if dst.material != src.material {
            return Err(conflict());
        }
    } else if reunite {
        if dst.material != src.material
            || ca.iter().chain(&cb).any(|cuts| !cuts.is_empty())
            || b.points != original
        {
            return Err(conflict());
        }
    } else if curved && purpose == Purpose::NewCopy {
        if incoming.wire_roles().is_none()
            || base.is_none_or(|m| {
                m.has_rims()
                    && m.wire_roles().is_none()
                    && !(a.faces.is_empty() && m.stroke_segments() == Some(a.edges.len()))
            })
        {
            return Err(conflict());
        }
    } else if curved {
        if !matches!(purpose, Purpose::DrawWire | Purpose::DrawFace)
            || (!a.faces.is_empty()
                && (purpose != Purpose::DrawFace
                    || base.is_none_or(|m| m.has_rims() && m.wire_roles().is_none())))
            || !b.faces.is_empty()
            || (dst.material != src.material
                && (purpose != Purpose::DrawFace || src.material.is_some()))
            || incoming.is_explicit() && incoming.has_rims()
            || !b.curved.is_empty() && incoming.stroke_segments() != Some(b.edges.len())
        {
            return Err(conflict());
        }
    }
    let source_frame = match &copy {
        Some(CopyRows {
            motion: Motion::Turn { rotation, .. },
            ..
        }) => rotation.after(Orientation::from(src)),
        _ => Orientation::from(src),
    };
    let base_wire;
    let (current_roles, selected_roles) = match &copy {
        Some(c) => (c.current_roles, c.selected_roles),
        None => {
            base_wire = base.filter(|m| m.has_rims()).map(Mesh::wire);
            (
                base_wire.as_ref().map(|w| w.edge_roles.as_slice()),
                incoming.wire_roles(),
            )
        }
    };
    let (mut attrs, mut other) = match copy {
        Some(mut c) => {
            if crate::model::attributes::positioned(&c.selected) {
                carry_positions(
                    &mut c.selected,
                    &b,
                    TextureSource::Copy(source_points.as_deref().ok_or_else(conflict)?),
                    Orientation::from(dst),
                    source_frame,
                )?;
            }
            (c.attrs, c.selected)
        }
        None => (
            base.and_then(Mesh::attributes).cloned().unwrap_or_default(),
            incoming.attributes().cloned().unwrap_or_default(),
        ),
    };
    if let Some(points) = &incoming_positions {
        let from = src.translation.unwrap_or_default();
        let to = dst.translation.unwrap_or_default();
        carry_positions(
            &mut other,
            &b,
            TextureSource::Join {
                points,
                offset: std::array::from_fn(|i| from[i] - to[i]),
            },
            Orientation::from(dst),
            source_frame,
        )?;
    }
    // A face partition adds no new surface paint. Leave the surviving
    // placement's inherited material in place on both children.
    let per_face_paint = purpose != Purpose::DrawFace && dst.material != src.material;
    if per_face_paint {
        inherit(&mut attrs, dst, a.faces.len());
        inherit(&mut other, src, b.faces.len());
    }
    exact_wire &= ca.iter().chain(&cb).all(Vec::is_empty);
    // A split can change the edge order of either mesh. Move role tags
    // with the actual pieces before offsetting the incoming run numbers.
    let mut dest_roles = current_roles.unwrap_or_default().to_vec();
    let mut src_roles = selected_roles.unwrap_or_default().to_vec();
    if src_roles.is_empty() && !b.curved.is_empty() {
        if b.curved.len() != b.edges.len() {
            return Err(conflict());
        }
        src_roles = vec![1; b.edges.len()];
    }
    let mut relations = split_runs(&mut a, &mut attrs, ca, true, &mut dest_roles, &midpoints)?;
    let incoming_splits = split_runs(&mut b, &mut other, cb, false, &mut src_roles, &arc_hits)?;
    controls.remap(&incoming_splits)?;
    let mut wire_roles = if curved {
        dest_roles.resize(a.edges.len(), 0);
        let offset = dest_roles.iter().copied().max().unwrap_or(0);
        if !src_roles.is_empty() && !reunite {
            for slot in src_roles {
                dest_roles.push(if slot == 0 {
                    0
                } else {
                    offset.checked_add(slot).ok_or_else(|| {
                        Failure::new("wire_capacity", "Too many curves in the joined mesh.")
                    })?
                });
            }
        } else {
            dest_roles.resize(a.edges.len() + b.edges.len(), 0);
        }
        Some(dest_roles)
    } else {
        None
    };
    let mut vertices: HashMap<_, _> = a
        .points
        .iter()
        .enumerate()
        .map(|(i, &p)| (key(p), i))
        .collect();
    let mut indices = Vec::new();
    for &p in &b.points {
        let v = *vertices.entry(key(p)).or_insert_with(|| {
            a.points.push(p);
            a.points.len() - 1
        });
        indices.push(v);
    }
    let old_edges = a.edges.len();
    let old_faces = a.faces.len();
    let mut edge_ids: HashMap<_, _> = a
        .edges
        .iter()
        .enumerate()
        .map(|(i, &e)| (pair(e), i))
        .collect();
    let mut added = Vec::new();
    for (i, e) in b.edges.iter().enumerate() {
        let edge = e.map(|v| indices[v]);
        // Splits have already passed each original flag to its subintervals.
        // A shared interval must have exactly one agreed visibility style.
        let soft = b.soft.binary_search(&i).is_ok();
        let id = match edge_ids.entry(pair(edge)) {
            std::collections::hash_map::Entry::Occupied(entry) => {
                let id = *entry.get();
                if a.soft.binary_search(&id).is_ok() != soft
                    || ((purpose == Purpose::Component || reunite)
                        && attrs.edges.binary_search_by_key(&id, |r| r.edge).is_ok()
                            != other.edges.binary_search_by_key(&i, |r| r.edge).is_ok())
                {
                    return Err(conflict());
                }
                id
            }
            std::collections::hash_map::Entry::Vacant(entry) => {
                let id = a.edges.len();
                a.edges.push(edge);
                if soft {
                    a.soft.push(id);
                }
                if b.hidden.binary_search(&i).is_ok() {
                    a.hidden.push(id);
                }
                entry.insert(id);
                id
            }
        };
        added.push(id);
        if exact_wire {
            let original = attrs.edges.binary_search_by_key(&id, |r| r.edge);
            let incoming = other.edges.binary_search_by_key(&i, |r| r.edge);
            exact_wire &= original.is_ok() == incoming.is_ok();
        }
        if let Ok(k) = other.edges.binary_search_by_key(&i, |r| r.edge) {
            let mut row = other.edges[k].clone();
            row.edge = id;
            match attrs.edges.binary_search_by_key(&id, |r| r.edge) {
                Ok(j) if attrs.edges[j] != row => return Err(conflict()),
                Ok(_) => (),
                Err(j) => attrs.edges.insert(j, row),
            }
        }
    }
    let mut face_ids = Vec::with_capacity(b.faces.len());
    for (i, face) in b.faces.iter().enumerate() {
        let rings: Vec<Vec<_>> = face
            .iter()
            .map(|r| r.iter().map(|&v| indices[v]).collect())
            .collect();
        if let Some(k) = a.faces.iter().position(|r| same_ring(&r[0], &rings[0])) {
            // One undivided, unpainted interface between two volumes.
            if purpose == Purpose::Component
                || rings.len() != 1
                || a.faces[k].len() != 1
                || k >= old_faces
                || !backed(&a, k)?
                || !backed(&b, i)?
                || attrs.faces.iter().any(|r| r.face == k)
                || other.faces.iter().any(|r| r.face == i)
                || plane(&a.points, &a.faces[k][0])?
                    .1
                    .dot(plane(&a.points, &rings[0])?.1)
                    >= 0.
            {
                return Err(conflict());
            }
            face_ids.push(k);
            continue;
        }
        face_ids.push(a.faces.len());
        if let Ok(k) = other.faces.binary_search_by_key(&i, |r| r.face) {
            let mut row = other.faces[k].clone();
            row.face = a.faces.len();
            attrs.faces.push(row);
        }
        a.faces.push(rings);
    }
    // The second mesh may have its own editable caps and openings. Check
    // them at their new addresses after FM ordering and precision checks.
    for face in &mut controls.caps {
        *face = face_ids[*face];
    }
    if let Some(open) = &mut controls.opening {
        if let Some(panel) = &mut open.panel {
            panel.face = face_ids[panel.face];
            panel.opposite = face_ids[panel.opposite];
        }
        for rim in &mut open.rims {
            rim.edges = rim.edges.map(|e| added[e]);
            rim.outward = Orientation::from(dst)
                .rows()
                .transposed()
                .apply(source_frame.apply(rim.outward));
        }
        for edge in &mut open.blocked_edges {
            *edge = added[*edge];
        }
    }
    if reunite {
        let src = incoming.wire_roles().ok_or_else(conflict)?;
        let dest = base.and_then(Mesh::wire_roles).ok_or_else(conflict)?;
        let mut matched = [0u8; 256];
        let mut counts = [0usize; 256];
        for &id in dest {
            counts[usize::from(id)] += 1;
        }
        for (i, &to) in added.iter().enumerate() {
            let from = usize::from(src[i]);
            let slot = dest.get(to).copied().unwrap_or_default();
            if from == 0 && slot == 0 {
                continue;
            }
            if from == 0
                || slot == 0
                || a.edges[to] != b.edges[i].map(|v| indices[v])
                || (matched[from] != 0 && matched[from] != slot)
            {
                return Err(conflict());
            }
            matched[from] = slot;
            counts[usize::from(slot)] = counts[usize::from(slot)]
                .checked_sub(1)
                .ok_or_else(conflict)?;
        }
        let mut seen = [false; 256];
        let mut graph = None;
        for (role, &slot) in matched.iter().enumerate().filter(|(_, s)| **s != 0) {
            if std::mem::replace(&mut seen[usize::from(slot)], true) {
                return Err(conflict());
            }
            if counts[usize::from(slot)] == 0 {
                continue;
            }
            // Extracting a panel only copied the part of a longer
            // stationary curve used by its boundary. Reuse that exact
            // interval only when it restores the missing directed side.
            if graph.is_none() {
                graph = Some(super::connectivity::SurfaceGraph::read(&a)?);
            }
            let g = graph.as_ref().unwrap();
            let start = dest.iter().position(|&s| s == slot).ok_or_else(conflict)?;
            let len = dest[start..].iter().take_while(|&&s| s == slot).count();
            edit::verify_divided_run(g, start..start + len).map_err(|_| conflict())?;
            let mut last = None;
            for (&id, &e) in src.iter().zip(&added) {
                if usize::from(id) != role {
                    continue;
                }
                if last.is_some_and(|i| i + 1 != e) {
                    return Err(conflict());
                }
                let &[p, q] = g.uses[e].as_slice() else {
                    return Err(conflict());
                };
                if (g.corners.at(p).face < old_faces) == (g.corners.at(q).face < old_faces) {
                    return Err(conflict());
                }
                last = Some(e);
            }
        }
        wire_roles
            .as_mut()
            .ok_or_else(conflict)?
            .truncate(a.edges.len());
    }
    // A copied face may share a straight boundary. Compact the incoming
    // roles with the actual edge map, never merging a tagged interval.
    if !reunite && curved {
        if let Some(rows) = wire_roles.as_mut() {
            for (i, &dest) in added.iter().enumerate() {
                let slot = rows[old_edges + i];
                if dest < old_edges {
                    if slot != 0 || rows[dest] != 0 {
                        return Err(conflict());
                    }
                } else {
                    rows[dest] = slot;
                }
            }
            rows.truncate(a.edges.len());
        }
    }
    if wire_roles
        .as_ref()
        .is_some_and(|r| r.len() != a.edges.len())
    {
        return Err(conflict());
    }
    if !exact_wire && a.edges.len() == old_edges && a.faces.len() == old_faces {
        return Err(conflict());
    }
    if a.edges.len().max(a.faces.len()).max(a.points.len()) > MAX_ITEMS {
        return Err(limit());
    }
    if !midpoints.is_empty() {
        let mut requested = a.points.clone();
        for (_, mid, stored) in midpoints {
            let id = *vertices.get(&key(stored)).ok_or_else(conflict)?;
            requested[id] = mid;
        }
        super::linked::validate_shell(&super::connectivity::SurfaceGraph::read(&a)?, &requested)?;
    }
    if purpose == Purpose::DrawFace {
        if indices.len() < 3 || indices.len() != added.len() + 1 || !b.faces.is_empty() {
            return Err(conflict());
        }
        // split_runs preserves chord order but appends new vertices.
        // Walk the ordered edges instead of interpreting storage order.
        let exact = exact_joints;
        let mut path = vec![indices[b.edges[0][0]]];
        let mut requested = vec![original[b.edges[0][0]]];
        for &[v, w] in &b.edges {
            if path.last() != Some(&indices[v]) {
                return Err(conflict());
            }
            path.push(indices[w]);
            requested.push(
                original
                    .get(w)
                    .copied()
                    .or_else(|| exact.get(&key(b.points[w])).copied())
                    .unwrap_or(b.points[w]),
            );
        }
        intersections::divide_sheet(
            &mut a,
            &path,
            &requested,
            &exact,
            &mut attrs,
            &mut relations,
            budget,
        )?;
        if !arc_hits.is_empty() {
            let mut points = a.points.clone();
            for (&v, &p) in path.iter().zip(&requested) {
                points[v] = p;
            }
            super::linked::validate_shell(&super::connectivity::SurfaceGraph::read(&a)?, &points)?;
        }
    }
    intersections::check_seams(&a, 0..old_faces, &added, budget)?;
    intersections::check_seams(
        &a,
        old_faces..a.faces.len(),
        &(0..if purpose == Purpose::DrawFace {
            a.edges.len()
        } else {
            old_edges
        })
            .collect::<Vec<_>>(),
        budget,
    )?;
    Ok(Some(Box::new(Plan {
        disk: None,
        crossing: None,
        equator: None,
        incoming: Some(Incoming {
            splits: incoming_splits,
            edges: added,
            faces: face_ids,
        }),
        graph: a,
        wire_roles,
        attrs,
        relations,
        per_face_paint,
        controls,
    })))
}
