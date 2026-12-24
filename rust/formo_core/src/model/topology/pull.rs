// SPDX-License-Identifier: GPL-3.0-or-later
//! A local pull on original loops, independent of the rest of the sheet.
//! The shared seam stays welded, including legitimate three-face edges.
mod curves;
pub(in crate::model) use curves::verify_arc_walls;
pub(super) use curves::{arc_faces, ArcPull};
mod extension;
mod partition;
mod sweep;
mod terrace;
use super::super::{
    explicit::plane,
    fail,
    geometry::{precise_point, swept_walls, Point},
    profile, Result,
};
use super::connectivity::SurfaceGraph;
use formo_api::{Failure, MeshAttributes, MeshTopology};
use sculta_core::math::Vec3;
pub(super) use terrace::Junctions;

pub(super) fn same_seam(hole: &[usize], outer: &[usize]) -> bool {
    hole.len() == outer.len()
        && hole
            .iter()
            .position(|&i| i == outer[0])
            .is_some_and(|first| {
                outer
                    .iter()
                    .enumerate()
                    .all(|(i, &v)| hole[(first + hole.len() - i) % hole.len()] == v)
            })
}

/// A complete inset shares an entire seam. A partition instead follows
/// the neighboring faces along its original outer edges. A displaced cap
/// can recover either support from its side walls after a file reload.
struct Region {
    free: bool,
    origin: Vec3,
    normal: Vec3,
    adjacent: Vec<usize>,
    extension: Option<extension::Extension>,
    patch: Option<partition::Partition>,
}

impl Region {
    fn multi_contact(&self) -> bool {
        self.patch
            .as_ref()
            .is_some_and(|p| p.joins.iter().any(|j| j.seam.len() > 2))
    }

    // Validate immutable supports as well as the old vertices we actually
    // move. New side faces take fresh top vertices, so an unrelated hidden
    // edge on a stationary part of the sheet cannot veto a local edit.
    fn accessible(
        &self,
        graph: &SurfaceGraph<'_>,
        face: usize,
        attrs: &MeshAttributes,
        protected: &std::collections::HashSet<usize>,
    ) -> Result<()> {
        use super::edit::visible_face;
        if let Some(patch) = &self.patch {
            for link in &patch.joins {
                link.accessible(graph, attrs)?;
            }
            for peer in &patch.neighbors {
                visible_face(attrs, peer.face)?;
            }
            if let Some(base) = patch.base {
                visible_face(attrs, base)?;
            }
        }
        if let Some(old) = &self.extension {
            for &wall in &old.walls {
                visible_face(attrs, wall)?;
            }
            for seat in &old.islands {
                if let Some(id) = seat.face {
                    visible_face(attrs, id)?;
                }
            }
            if self.patch.is_some() {
                let mesh = graph.mesh;
                for (i, ring) in mesh.faces[face].iter().enumerate() {
                    if i != 0 && old.islands[i - 1].level.is_none() {
                        continue;
                    }
                    if ring.iter().any(|v| protected.contains(v)) {
                        return fail(
                            "hidden",
                            "A moving corner belongs to a hidden edge or face.",
                        );
                    }
                }
                let marked = |u: &formo_api::EdgeUse| {
                    mesh.soft.binary_search(&u.edge).is_ok()
                        || mesh.curved.binary_search(&u.edge).is_ok()
                };
                if graph.corners.face(face).iter().any(marked)
                    || old
                        .walls
                        .iter()
                        .any(|&w| graph.corners.face(w).iter().any(marked))
                {
                    return fail(
                        "pull_scope",
                        "Choose a patch bounded by ordinary straight edges.",
                    );
                }
            }
        }
        Ok(())
    }
}

pub(super) fn coplanar(points: &[Point], origin: Vec3, normal: Vec3, ring: &[usize]) -> bool {
    ring.iter()
        .all(|&v| ((Vec3::from_array(points[v]) - origin).dot(normal)).abs() < 0.00005)
}

impl SurfaceGraph<'_> {
    fn region(&self, face: usize, arc: bool) -> Option<Region> {
        self.flush_region(face)
            .or_else(|| self.partition_region(face, arc))
            .or_else(|| self.extension(face, arc))
            .or_else(|| {
                self.terrace(face, true)
                    .filter(|r| arc || !r.multi_contact())
            })
    }
    fn flush_region(&self, face: usize) -> Option<Region> {
        self.flush_rings(face, false)
    }

    fn flush_rings(&self, face: usize, skip_outer: bool) -> Option<Region> {
        let mesh = self.mesh;
        let rings = mesh.faces.get(face)?;
        let mut uses = self.corners.face(face);
        let (origin, normal, _) = plane(&mesh.points, &rings[0]).ok()?;
        let mut region = Region {
            free: true,
            origin,
            normal,
            adjacent: Vec::new(),
            extension: None,
            patch: None,
        };
        for (i, ring) in rings.iter().enumerate() {
            let (row, tail) = uses.split_at(ring.len());
            uses = tail;
            if (skip_outer && i == 0) || row.iter().all(|u| self.uses[u.edge].len() == 1) {
                continue;
            }
            let other = self.twin(row[0])?;
            let neighbor = &mesh.faces[other.face];
            if (i == 0) == (other.ring == 0)
                || !same_seam(&neighbor[other.ring], ring)
                || row.iter().any(|u| self.uses[u.edge].len() != 2)
                || !neighbor
                    .iter()
                    .all(|r| coplanar(&mesh.points, origin, normal, r))
            {
                return None;
            }
            // Validated explicit meshes use opposite winding for holes.
            // Also compare orientations on very narrow, rounded surfaces.
            let (_, peer, _) = plane(&mesh.points, &neighbor[0]).ok()?;
            if peer.dot(normal) <= 0. {
                return None;
            }
            region.adjacent.push(other.face);
            if i == 0 {
                region.free = false;
            }
        }
        if !region.adjacent.is_empty()
            && !rings
                .iter()
                .all(|r| coplanar(&mesh.points, origin, normal, r))
        {
            return None;
        }
        Some(region)
    }

    pub(super) fn can_continue(&self, face: usize, arc_cap: Option<usize>) -> bool {
        self.extension(face, arc_cap == Some(face)).is_some()
            || self.terrace(face, false).is_some_and(|r| {
                !r.multi_contact()
                    || arc_cap.is_some_and(|cap| {
                        cap == face
                            || r.patch
                                .is_some_and(|p| p.joins.iter().any(|j| j.peer == cap))
                    })
            })
    }

    pub(super) fn attached_cap(&self, face: usize) -> bool {
        self.extension(face, false)
            .is_some_and(|r| r.patch.is_none_or(|p| !p.neighbors.is_empty()))
            || self
                .terrace(face, false)
                .is_some_and(|r| !r.multi_contact())
    }

    pub(super) fn pullable_faces(
        &self,
        attrs: &MeshAttributes,
        protected: &std::collections::HashSet<usize>,
    ) -> Vec<usize> {
        (0..self.mesh.faces.len())
            .filter(|&i| {
                self.region(i, false)
                    .is_some_and(|r| r.accessible(self, i, attrs, protected).is_ok())
            })
            .collect()
    }
}

pub(in crate::model) struct Probe {
    pub axis: Point,
    pub stop: Option<formo_api::PullStop>,
    pub levels: Vec<formo_api::PullLevel>,
    pub walls: Vec<usize>,
}

/// Reconstruct the movement axis independently of the triangulation
/// normal. Only a depth request needs to search for a back surface.
pub(in crate::model) fn pull_target(
    mesh: &MeshTopology,
    face: usize,
    axis_only: bool,
) -> Result<Probe> {
    let graph = SurfaceGraph::read(mesh)?;
    let region = graph.region(face, false);
    let axis = if let Some(local) = &region {
        local.normal
    } else {
        plane(&mesh.points, &mesh.faces[face][0])?.1
    };
    let mut probe = Probe {
        axis: axis.to_array(),
        stop: None,
        levels: Vec::new(),
        walls: Vec::new(),
    };
    if axis_only {
        return Ok(probe);
    }
    match super::opening::prepare_pull(&graph, face, false) {
        Ok(Some(band)) => {
            probe.stop = Some(band.stop(mesh, face));
            probe.walls = band.sides;
        }
        Err(_) => (),
        Ok(None) => {
            if let Some(r) = region.filter(|_| mesh.faces[face].len() == 1) {
                if !r.free {
                    probe.stop = sweep::suggest(&graph, face, &r);
                }
                if let Some(patch) = r.patch.as_ref().filter(|p| !p.joins.is_empty()) {
                    // Reference the recovered original surfaces once per
                    // gesture. Do not sweep for each candidate on hover.
                    let blocked = super::opening::protected_vertices(mesh, None);
                    if r.accessible(&graph, face, &MeshAttributes::default(), &blocked)
                        .is_ok()
                    {
                        probe
                            .levels
                            .extend(patch.joins.iter().filter_map(terrace::Join::pull_level));
                        probe.levels.sort_unstable_by_key(|item| item.face);
                        probe.walls.extend(patch.base);
                        probe.walls.extend(patch.neighbors.iter().map(|u| u.face));
                        for link in &patch.joins {
                            probe.walls.extend_from_slice(&link.covered);
                        }
                    }
                }
                if let Some(extension) = r.extension {
                    probe.walls.extend(extension.walls);
                }
            }
        }
    }
    Ok(probe)
}

pub(super) struct LocalPull {
    relevel: Option<terrace::Relevel>,
    pub(super) cap: Vec<Point>,
    pub(super) back: Option<usize>,
    pub(super) reveal: bool,
    /// A first stroke separates every ring. During a continuation only
    /// newly drawn, still flush islands need to leave their supports.
    pub(super) separate: Option<Vec<usize>>,
    pub(super) verify: Vec<usize>,
    joins: Vec<terrace::Attach>,
    free: bool,
}

pub(super) fn prepare(
    graph: &SurfaceGraph<'_>,
    face: usize,
    distance: f64,
    keep: bool,
    attrs: &MeshAttributes,
    arc: Option<&ArcPull>,
) -> Result<LocalPull> {
    let region = graph.region(face, arc.is_some()).ok_or_else(|| {
        Failure::new(
            "pull_scope",
            "Choose a profile, an undivided prism face, a coplanar panel or its existing cap.",
        )
    })?;
    let protected = if region.extension.is_some() && region.patch.is_some() {
        super::opening::protected_vertices(graph.mesh, Some(attrs))
    } else {
        Default::default()
    };
    region.accessible(graph, face, attrs, &protected)?;
    if keep && region.extension.is_some() {
        return fail(
            "pull_scope",
            "An existing cap already has walls. Turn off Keep Base.",
        );
    }
    let separate = region.extension.as_ref().map(|old| {
        old.islands
            .iter()
            .enumerate()
            .filter_map(|(k, inner)| inner.level.is_none().then_some(k + 1))
            .collect()
    });
    check_distance(distance)?;
    let sweep::Sweep { cap, back, joins } = sweep::check(graph, face, &region, distance, keep)?;
    // Interior reveals on an existing skin inherit both sides and their
    // layer at creation, just as in a single through stroke. Never repaint
    // an existing wall. Open sheets retain their original extrusion rule.
    let reveal = back.is_none()
        && distance < 0.
        && !keep
        && !region.free
        && region.extension.is_none()
        && graph.mesh.faces[face].len() == 1
        && attrs.faces.binary_search_by_key(&face, |r| r.face).is_ok()
        && sweep::candidate(graph, face, &region).is_some_and(|end| end.depth_m > -distance);
    // Validate the recovered support against the final stored graph.
    // A new retained base can turn an enclosing island into a three-face
    // seam. Refuse the edit if that would disable another live control.
    let mut verify = Vec::new();
    if let Some(patch) = &region.patch {
        verify.extend(patch.joins.iter().map(|link| link.peer));
        verify.push(if region.free || keep {
            graph.mesh.faces.len() + joins.iter().map(|link| link.split_count()).sum::<usize>()
        } else {
            face
        });
    }
    if back.is_none() {
        verify.extend(
            region
                .adjacent
                .iter()
                .copied()
                .filter(|&i| graph.can_continue(i, None)),
        );
    }
    Ok(LocalPull {
        relevel: terrace::Relevel::prepare(graph, face, &region, &joins)?,
        verify,
        joins,
        cap,
        back,
        reveal,
        free: region.free,
        separate,
    })
}

pub(super) fn check_distance(distance: f64) -> Result<()> {
    if !distance.is_finite() || distance.abs() <= 1e-4 || distance.abs() > 1e9 {
        return fail("size", "Pull by more than the weld tolerance of 0.1 mm.");
    }
    Ok(())
}

type Face = Vec<Vec<usize>>;
/// Both a free pull and the first stroke into an existing skin preserve
/// original vertex identity and emit the same ordered side faces.
fn swept_faces(
    mesh: &mut MeshTopology,
    face: usize,
    cap: Vec<Point>,
    reverse: bool,
    separate: Option<&[usize]>,
    shared: &[terrace::Stitch],
) -> (Face, Vec<Face>) {
    let source = &mesh.faces[face];
    let mut top = Vec::new();
    let mut moved = source.clone();
    let mut cap = cap.into_iter();
    let mut walls = Vec::new();
    for (i, ring) in source.iter().enumerate() {
        if separate.is_some_and(|rings| rings.binary_search(&i).is_err()) {
            for (&v, stored) in ring.iter().zip(cap.by_ref()) {
                mesh.points[v] = stored;
            }
            continue;
        }
        if top.is_empty() {
            top.resize(mesh.points.len(), 0);
        }
        for (j, (v, stored)) in moved[i].iter_mut().zip(cap.by_ref()).enumerate() {
            if let Some(tip) = shared.get(j).filter(|_| i == 0).and_then(|s| s.tip) {
                top[*v] = tip;
                *v = tip;
                continue;
            }
            top[*v] = mesh.points.len();
            *v = mesh.points.len();
            mesh.points.push(stored);
        }
        // Validated hole loops already wind against the outer contour.
        // An opening in the neighboring panel cannot change this wall.
        for (j, quad) in swept_walls(ring, |i| top[i]).enumerate() {
            let mut side = Vec::from(quad);
            if i == 0 && !shared.is_empty() {
                let k = (j + 1) % ring.len();
                let bottom = match shared[j].side {
                    terrace::Side::Covered => continue,
                    terrace::Side::Full => [quad[0], quad[1]],
                    terrace::Side::Upper(pair) => pair,
                };
                side.clear();
                side.extend(bottom);
                side.extend(shared[k].inside(bottom[1]));
                side.extend([quad[2], quad[3]]);
                side.extend(shared[j].inside(bottom[0]).rev());
            }
            if reverse {
                side.reverse();
            }
            walls.push(vec![side]);
        }
    }

    (moved, walls)
}
pub(super) fn move_panel(
    mesh: &mut MeshTopology,
    face: usize,
    cap: Vec<Point>,
    separate: Option<&[usize]>,
) {
    let (moved, walls) = swept_faces(mesh, face, cap, false, separate, &[]);
    mesh.faces[face] = moved;
    mesh.faces.extend(walls);
}

pub(super) fn apply(
    mesh: &mut MeshTopology,
    plan: LocalPull,
    face: usize,
    distance: f64,
    keep_base: bool,
    attrs: &mut MeshAttributes,
    retained: &mut super::opening::Retained,
    has_owner_paint: bool,
) -> Result<Vec<formo_api::Relation>> {
    if let Some(shift) = plan.relevel {
        let changes = shift.apply(mesh, attrs, face, &plan.cap, &plan.joins, has_owner_paint)?;
        retained.remap(&changes)?;
        return Ok(changes);
    }
    // Attachment is classified on the outer loop. Holes add walls but do
    // not turn an attached panel into a free sheet. Keeping that panel
    // leaves its winding and front/back paint intact in both directions.
    let LocalPull {
        cap,
        free,
        separate,
        joins,
        ..
    } = plan;
    // A continuation with a changed contact order was handled above.
    // Otherwise all existing cap vertices can move in place.
    let (shared, mut changes) = if separate.is_none() {
        terrace::Attach::install(&joins, mesh, attrs, face, &cap)?
    } else {
        (Vec::new(), Vec::new())
    };
    let keep = free || keep_base;
    let reverse = free && distance < 0.;
    let (mut moved, walls) = swept_faces(mesh, face, cap, reverse, separate.as_deref(), &shared);
    let cap = if keep {
        if free {
            let flip = if reverse {
                &mut moved
            } else {
                &mut mesh.faces[face]
            };
            for ring in flip {
                ring.reverse();
            }
        }
        mesh.faces.push(moved);
        mesh.faces.len() - 1
    } else {
        mesh.faces[face] = moved;
        face
    };
    let start = mesh.faces.len();
    mesh.faces.extend(walls);
    if let Ok(i) = attrs.faces.binary_search_by_key(&face, |v| v.face) {
        let mut original = attrs.faces[i].clone();
        original.face = cap;
        if keep {
            if free && !reverse {
                profile::flip_base_paint(&mut attrs.faces[i]);
            }
            attrs.faces.push(original.clone());
        }
        attrs.faces.extend(
            (start..mesh.faces.len()).filter_map(|index| profile::wall_paint(&original, index)),
        );
    }
    if cap != face {
        changes.push(super::edit::relation(
            formo_api::ElementKind::Face,
            face,
            vec![face, cap],
        ));
    }
    Ok(changes)
}
