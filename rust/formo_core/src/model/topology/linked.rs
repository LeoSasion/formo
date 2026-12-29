// SPDX-License-Identifier: GPL-3.0-or-later
//! Direct edits use the existing vertex identities. All incident surfaces and
//! wires move with them, including every side of a non-manifold junction.
mod sweep;

use super::{connectivity::SurfaceGraph, fail, opening, Result};
use crate::model::geometry::{precise_point, Point};
use formo_api::{Element, ElementKind, Failure, MeshAttributes, VertexPosition};
use sculta_core::math::Vec3;

const GAP: f64 = 0.0001;

#[derive(Clone, Copy)]
struct Orbit {
    radial: Vec3,
    tangent: Vec3,
    angle: f64,
}

impl Orbit {
    fn displacement(self, t: f64) -> Vec3 {
        let (sin, cos) = (self.angle * t).sin_cos();
        self.radial * (cos - 1.) + self.tangent * sin
    }

    // Norm bound on the second derivative in local coordinates. The
    // endpoint correction is linear and adds no curvature.
    fn curvature(self) -> f64 {
        (self.radial.dot(self.radial).sqrt() + self.tangent.dot(self.tangent).sqrt())
            * self.angle.powi(2)
    }
}

#[derive(Clone, Copy)]
struct Track<'a> {
    orbit: Option<&'a Orbit>,
    from: Vec3,
    requested: Vec3,
    stored: Vec3,
}

impl Track<'_> {
    fn moving(self) -> bool {
        self.from != self.stored || self.orbit.is_some()
    }
}

/// New sweep surfaces must also be disjoint before rounding. Test every
/// facet over the short motion from requested to stored coordinates.
pub(super) fn validate_shell(graph: &SurfaceGraph<'_>, requested: &[Point]) -> Result<()> {
    let tracks = graph
        .mesh
        .points
        .iter()
        .zip(requested)
        .map(|(&stored, &p)| Track {
            orbit: None,
            from: Vec3::from_array(stored),
            stored: Vec3::from_array(stored),
            requested: Vec3::from_array(p),
        })
        .collect::<Vec<_>>();
    sweep::verify_all(graph, &tracks, true)
}

/// The display wire and the edit graph may number vertices differently.
/// Resolve incidence in the caller's original numbering in each case.
/// Each face connects its outer ring to each hole, even without a bridge edge.
pub(in crate::model) fn connected_vertices(
    count: usize,
    edges: &[[usize; 2]],
    rings: impl Iterator<Item = [usize; 2]>,
    seeds: &[usize],
) -> Vec<bool> {
    let mut sets = crate::skin::incidence::Components::new(count);
    for [a, b] in edges.iter().copied().chain(rings) {
        sets.connect(&mut Some(a), b);
    }
    let labels = sets.labels();
    let mut chosen = vec![false; count];
    for &seed in seeds {
        chosen[labels[seed]] = true;
    }
    labels.into_iter().map(|label| chosen[label]).collect()
}

fn selection(mesh: &formo_api::MeshTopology, elements: &[Element]) -> Result<Vec<bool>> {
    let missing = || {
        Failure::new(
            "element",
            "Pick an existing vertex, edge or face on this mesh.",
        )
    };
    if elements.is_empty()
        || elements.len() > mesh.points.len() + mesh.edges.len() + mesh.faces.len()
    {
        return Err(missing());
    }
    let mut seen = std::collections::HashSet::new();
    let mut marked = vec![false; mesh.points.len()];
    for &element in elements {
        if !seen.insert(element) {
            return fail("element", "Each selected element must occur only once.");
        }
        let i = element.index;
        match element.kind {
            ElementKind::Vertex => *marked.get_mut(i).ok_or_else(missing)? = true,
            ElementKind::Edge => {
                for &v in mesh.edges.get(i).ok_or_else(missing)? {
                    marked[v] = true;
                }
            }
            ElementKind::Face => {
                for &v in mesh.faces.get(i).ok_or_else(missing)?.iter().flatten() {
                    marked[v] = true;
                }
            }
        }
    }
    Ok(marked)
}

/// Bound each side by a narrow sector around its farthest stored radius.
/// Include the angular spread of *all* vertices instead of projecting them
/// onto an ideal plane. A sector of width < pi is convex, so it covers
/// every edge, face interior and hole rim on that side.
#[derive(Default)]
struct HingeSide {
    ray: [f64; 2],
    radius: f64,
    spread: f64,
}

impl HingeSide {
    fn include(&mut self, [x, y]: [f64; 2]) -> Option<()> {
        let radius = x.hypot(y);
        if radius <= GAP {
            return None;
        }
        if radius > self.radius {
            self.ray = [x / radius, y / radius];
            self.radius = radius;
        }
        Some(())
    }

    fn bound(&mut self, [x, y]: [f64; 2]) -> Option<()> {
        let [u, v] = self.ray;
        let along = x * u + y * v;
        let off = (x * v - y * u).abs();
        if along <= 0. || off >= GAP * 0.5 {
            return None;
        }
        self.spread = self.spread.max(off / along);
        Some(())
    }
}

/// For points on opposite sides, squared distance is
/// dz²+r²+s²-2rs*cos(theta). A minimum inside the turn requires angular
/// alignment. Exclude that for the entire stroke, without wrapping its
/// signed end angle. Then endpoint clearance suffices. Within each side
/// distances stay fixed. Check rounding to stored points separately.
fn separated_turn([fixed, moving]: &[HingeSide; 2], degrees: f64) -> bool {
    let [u, v] = fixed.ray;
    let [x, y] = moving.ray;
    let start = (u * y - v * x)
        .atan2(u * x + v * y)
        .rem_euclid(std::f64::consts::TAU);
    let end = start + degrees.to_radians();
    let margin = fixed.spread.atan() + moving.spread.atan() + 1e-12;
    start.min(end) > margin && start.max(end) < std::f64::consts::TAU - margin
}

fn hinge_edges(
    graph: &SurfaceGraph<'_>,
    marked: &[bool],
    axis: usize,
    degrees: f64,
    pivot: Point,
    to_world: impl Fn(Point) -> Option<Point>,
) -> Option<Vec<usize>> {
    let mesh = graph.mesh;
    let a = (axis + 1) % 3;
    let b = (axis + 2) % 3;
    let mut sides = [HingeSide::default(), HingeSide::default()];
    let mut radial = Vec::with_capacity(mesh.points.len());
    let mut on_axis = Vec::with_capacity(mesh.points.len());
    for (&p, &moving) in mesh.points.iter().zip(marked) {
        let w = to_world(p)?;
        let r = [w[a] - pivot[a], w[b] - pivot[b]];
        // Every axis vertex belongs to the selection. Never snap a near miss.
        let axial = moving && r == [0.; 2];
        if !axial {
            sides[usize::from(moving)].include(r)?;
        }
        on_axis.push(axial);
        radial.push(r);
    }
    if sides.iter().any(|s| s.radius == 0.) {
        return None;
    }
    for (i, r) in radial.into_iter().enumerate() {
        if !on_axis[i] {
            sides[usize::from(marked[i])].bound(r)?;
        }
    }
    if !separated_turn(&sides, degrees) {
        return None;
    }

    let mut moving_faces = Vec::with_capacity(mesh.faces.len());
    for rings in &mesh.faces {
        let moves = rings.iter().flatten().all(|&v| marked[v]);
        if !moves && rings.iter().flatten().any(|&v| marked[v] && !on_axis[v]) {
            return None;
        }
        moving_faces.push(moves);
    }
    let mut seam = Vec::new();
    let mut supported = vec![false; marked.len()];
    for (i, &[a, b]) in mesh.edges.iter().enumerate() {
        if on_axis[a] && on_axis[b] {
            let [left, right] = graph.uses[i].as_slice() else {
                return None;
            };
            let (l, r) = (graph.corners.at(*left), graph.corners.at(*right));
            if l.reversed == r.reversed || moving_faces[l.face] == moving_faces[r.face] {
                return None;
            }
            seam.push(i);
            supported[a] = true;
            supported[b] = true;
        } else if marked[a] != marked[b] && !on_axis[a] && !on_axis[b] {
            return None;
        }
    }
    (!seam.is_empty() && supported == on_axis).then_some(seam)
}

/// Rigid rotation of an isolated island or one side of a proven hinge.
pub(super) fn turn(
    mesh: &mut formo_api::MeshTopology,
    attrs: &mut MeshAttributes,
    object: &formo_api::Object,
    elements: &[Element],
    axis: formo_api::RotationAxis,
    pivot: Point,
    degrees: f64,
    allow_folds: bool,
    retained: &mut opening::Retained,
) -> Result<(super::scaling::Guard, Vec<formo_api::Relation>)> {
    use crate::model::geometry::{direction, Orientation};
    use sculta_core::math::Aabb;
    let marked = selection(mesh, elements)?;
    if !(f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&degrees) || degrees % 360. == 0. {
        return fail("rotation", "Choose a nonzero signed rotation within range.");
    }
    let attached = mesh.edges.iter().any(|&[a, b]| marked[a] != marked[b])
        || mesh.faces.iter().any(|rings| {
            rings
                .iter()
                .flatten()
                .any(|&v| marked[v] != marked[rings[0][0]])
        });
    let protected = opening::protected_vertices(mesh, Some(attrs));
    if protected.iter().any(|&v| marked[v]) || !mesh.curved.is_empty() {
        return fail("hidden", "Keep hidden geometry and analytic curves intact.");
    }
    let origin = object
        .translation
        .ok_or_else(|| Failure::new("placement", "Pick a leaf placement."))?;
    let frame = Orientation::from(object);
    let inverse = frame.linear().inverse_axes();
    let rotation = Orientation::about(axis, degrees)?;
    let n = match axis {
        formo_api::RotationAxis::Coordinate(a) => {
            let mut v = [0.; 3];
            v[a.index()] = 1.;
            Vec3::from_array(v)
        }
        formo_api::RotationAxis::Direction(v) => {
            direction(v).ok_or_else(|| Failure::new("rotation", "Pick a valid axis."))?
        }
    };
    let world = |p| {
        let offset = frame.apply(p);
        Vec3::from_array(std::array::from_fn(|i| origin[i] + offset[i]))
    };
    let graph = SurfaceGraph::read(mesh)?;
    let mut guard = super::scaling::Guard::read(&graph, Some([1.; 3]), Some(attrs))?;
    let mut deform = false;
    if attached {
        let edges = axis
            .cardinal()
            .filter(|_| degrees.abs() < 360. && frame.rows().signed().is_some())
            .and_then(|(a, sign)| {
                hinge_edges(&graph, &marked, a.index(), sign * degrees, pivot, |p| {
                    // An imprecise placement must not collapse a nearby
                    // vertex onto the axis. Require reversible addition.
                    let offset = frame.apply(p);
                    let w = world(p).to_array();
                    (0..3)
                        .all(|i| w[i] - origin[i] == offset[i] && w[i] - offset[i] == origin[i])
                        .then_some(w)
                })
            });
        if let Some(edges) = edges {
            validate_shell(&graph, &mesh.points)?;
            guard.hinge(edges);
        } else if allow_folds
            && degrees.abs() < 360.
            && !crate::model::attributes::positioned(attrs)
            && mesh.soft.is_empty()
        {
            deform = true;
        } else {
            return fail("rotation_connected", "Align the rotation axis with a shared edge parallel to a world axis. Keep both panels flat and avoid turning through the other side.");
        }
    }
    drop(graph);
    guard.turn_normals(mesh, &marked, |v| {
        inverse.apply(rotation.apply(frame.apply(v)))
    });
    let pinned = crate::model::attributes::positioned(attrs).then(|| mesh.points.clone());
    let mut requested = mesh.points.clone();
    let mut orbits = if deform {
        vec![None; mesh.points.len()]
    } else {
        Vec::new()
    };
    let mut original = deform.then(|| mesh.points.clone());
    let mut relations = Vec::new();
    let mut swept = Aabb::empty();
    let mut changed = false;
    for (i, point) in mesh.points.iter_mut().enumerate() {
        if !marked[i] {
            continue;
        }
        let start = world(*point);
        // Each coordinate of a circular trajectory is bounded by the
        // projection of its radius. The union also bounds every point of
        // each moving edge and triangle, for all intermediate angles.
        let d = start - Vec3::from_array(pivot);
        let radial = d - n * d.dot(n);
        let centre = start - radial;
        let tangent = n.cross(radial).to_array();
        let r = radial.to_array();
        let extent = Vec3::from_array(std::array::from_fn(|j| r[j].hypot(tangent[j])));
        swept.include(centre - extent);
        swept.include(centre + extent);
        let (_, exact) = rotation.pivoted(start.to_array(), pivot)?;
        let motion = Vec3::from_array(exact) - start;
        let delta = inverse.apply(motion.to_array());
        requested[i] = std::array::from_fn(|k| point[k] + delta[k]);
        let stored = precise_point(
            requested[i],
            "Move the pivot closer to preserve this rotation.",
        )?;
        let end = world(stored);
        let drift = end - Vec3::from_array(exact);
        if drift.dot(drift) >= (GAP * 0.5).powi(2)
            || (motion.dot(motion) > 0. && (end - start).dot(motion) <= 0.)
        {
            return fail(
                "precision",
                "The stored turn would lose the requested motion.",
            );
        }
        if deform && radial.dot(radial) > 0. {
            let orbit = Orbit {
                radial: Vec3::from_array(inverse.apply(r)),
                tangent: Vec3::from_array(inverse.apply(tangent)),
                angle: degrees.to_radians(),
            };
            let discrepancy = Vec3::from_array(delta) - orbit.displacement(1.);
            if stored == *point
                || !orbit.curvature().is_finite()
                || discrepancy.dot(discrepancy) > 1e-18
            {
                return fail(
                    "precision",
                    "Move the pivot closer to preserve the angular path.",
                );
            }
            orbits[i] = Some(orbit);
        }
        swept.include(start);
        swept.include(Vec3::from_array(exact));
        swept.include(end);
        changed |= *point != stored;
        *point = stored;
    }
    if !changed {
        return fail("unchanged", "No vertex changed at model precision.");
    }
    let clear = |ids: &[usize]| {
        if marked[ids[0]] {
            return true;
        }
        let mut fixed = Aabb::empty();
        for &v in ids {
            fixed.include(world(mesh.points[v]));
        }
        !fixed.overlaps(&swept, GAP)
    };
    if !attached
        && (mesh.edges.iter().any(|edge| !clear(edge)) || mesh.faces.iter().any(|f| !clear(&f[0])))
    {
        return fail(
            "move_contact",
            "Keep the entire turn clear of stationary geometry.",
        );
    }
    if let Some(ref mut stored) = original {
        std::mem::swap(&mut mesh.points, stored);
        relations = super::edit::fold::partition(mesh, attrs, &requested, stored, retained)?;
        let tracks: Vec<_> = mesh
            .points
            .iter()
            .enumerate()
            .map(|(v, &p)| Track {
                from: Vec3::from_array(p),
                requested: Vec3::from_array(requested[v]),
                stored: Vec3::from_array(stored[v]),
                orbit: orbits[v].as_ref(),
            })
            .collect();
        // A polygon can be planar at both ends yet warp midway through
        // a turn. Mixed triangles are defined by their corner paths. For
        // longer mixed rings require a common coordinate that is invariant
        // under every arc, including its endpoint correction.
        let mut incident = false;
        for face in &mesh.faces {
            if face.iter().flatten().any(|&v| tracks[v].moving())
                && face.iter().flatten().any(|&v| !marked[v])
            {
                let planar = || {
                    (0..3).any(|k| {
                        let level = mesh.points[face[0][0]][k];
                        face[0].iter().all(|&v| {
                            mesh.points[v][k] == level
                                && stored[v][k] == level
                                && requested[v][k] == level
                                && orbits[v].is_none_or(|o| {
                                    o.radial.to_array()[k] == 0. && o.tangent.to_array()[k] == 0.
                                })
                        })
                    })
                };
                if face.len() != 1 || (face[0].len() != 3 && !planar()) {
                    return fail(
                        "rotation_connected",
                        "Split the affected panel before rotating it.",
                    );
                }
                incident = true;
            }
        }
        if !incident {
            return fail(
                "rotation_connected",
                "Select an incident face or use the shared hinge.",
            );
        }
        let graph = SurfaceGraph::read(mesh)?;
        sweep::verify(&graph, &tracks)?;
        guard = super::scaling::Guard::read(&graph, None, Some(attrs))?;
        guard.turn_normals(mesh, &marked, |v| {
            inverse.apply(rotation.apply(frame.apply(v)))
        });
        std::mem::swap(&mut mesh.points, stored);
    }
    validate_shell(&SurfaceGraph::read(mesh)?, &requested)?;
    if let Some(points) = pinned {
        super::join::carry_positions(
            attrs,
            mesh,
            super::join::TextureSource::Turn {
                points: &points,
                requested: &requested,
                marked: &marked,
            },
            frame,
            rotation.after(frame),
        )?;
    }
    Ok((guard, relations))
}

pub(super) fn shifted(
    mesh: &mut formo_api::MeshTopology,
    elements: &[Element],
    connected: bool,
    wires_only: bool,
    delta: Point,
    attrs: &mut MeshAttributes,
    folds: bool,
    retained: &mut opening::Retained,
    deformation: &mut Option<super::scaling::Guard>,
) -> Result<Vec<formo_api::Relation>> {
    let vertices: Vec<_> = selection(mesh, elements)?
        .into_iter()
        .enumerate()
        .filter_map(|(i, yes)| yes.then_some(i))
        .collect();
    let vertices = if connected || wires_only {
        let rings = mesh
            .faces
            .iter()
            .flat_map(|face| face[1..].iter().map(|ring| [face[0][0], ring[0]]));
        let island = connected_vertices(mesh.points.len(), &mesh.edges, rings, &vertices);
        // Every loop, including each hole, belongs to its face's island.
        // A wire touching even one support vertex is not independent.
        if wires_only && mesh.faces.iter().any(|f| island[f[0][0]]) {
            return fail(
                "curve",
                "Keep the circular rims and their connecting faces intact.",
            );
        }
        if connected {
            island
                .into_iter()
                .enumerate()
                .filter_map(|(i, yes)| yes.then_some(i))
                .collect()
        } else {
            vertices
        }
    } else {
        vertices
    };
    let d = Vec3::from_array(delta);
    if !d.dot(d).is_finite() || d.dot(d) <= GAP * GAP {
        return fail("distance", "Move the element by more than 0.1 mm.");
    }
    let protected = opening::protected_vertices(mesh, Some(attrs));
    if vertices.iter().any(|v| protected.contains(v)) {
        return fail("hidden", "The edit would move a hidden edge or face.");
    }
    let mut tracks = mesh
        .points
        .iter()
        .map(|&p| {
            let from = Vec3::from_array(p);
            Track {
                orbit: None,
                from,
                requested: from,
                stored: from,
            }
        })
        .collect::<Vec<_>>();
    let mut positions = Vec::with_capacity(vertices.len());
    for vertex in vertices {
        let t = &mut tracks[vertex];
        t.requested = t.from + d;
        let point = precise_point(
            t.requested.to_array(),
            "Cannot preserve the requested displacement at this location.",
        )?;
        t.stored = Vec3::from_array(point);
        let motion = t.stored - t.from;
        if motion.dot(d.normalized()) <= GAP {
            return fail("precision", "The stored displacement must exceed 0.1 mm.");
        }
        positions.push(VertexPosition { vertex, point });
    }
    if mesh
        .soft
        .iter()
        .any(|&e| mesh.edges[e].iter().any(|&v| tracks[v].moving()))
    {
        return fail("curve", "Do not bend or detach a smooth or curved edge.");
    }
    // A mixed wire can translate a complete authored path. Each chord
    // must retain both its direction and length at stored precision.
    for &i in &mesh.curved {
        let [a, b] = mesh.edges[i].map(|v| &tracks[v]);
        let chord = b.from - a.from;
        let drift = (b.stored - a.stored) - chord;
        let error = a.stored - a.requested;
        let other = b.stored - b.requested;
        // FM stores f32 points. Bound total displacement error below
        // half the snap tolerance and relative chord drift to 10 ppm.
        if a.moving() != b.moving()
            || error.dot(error).max(other.dot(other)) >= 2.5e-13
            || drift.dot(drift) > chord.dot(chord) * 1e-10
        {
            return fail(
                "wire_motion",
                "Move a complete curve without bending its segments.",
            );
        }
    }
    let mut requested = Vec::new();
    let changes = if folds
        && mesh.faces.iter().any(|f| {
            let ring = &f[0];
            ring.len() > 3
                && ring
                    .iter()
                    .any(|&v| tracks[v].moving() != tracks[ring[0]].moving())
        }) {
        requested.extend(tracks.iter().map(|t| t.requested.to_array()));
        let stored = tracks
            .iter()
            .map(|t| t.stored.to_array())
            .collect::<Vec<_>>();
        super::edit::fold::partition(mesh, attrs, &requested, &stored, retained)?
    } else {
        Vec::new()
    };
    // Sweep the actual new surfaces from their original positions. A proof
    // using a temporary display diagonal would not cover the folded shape.
    let graph = SurfaceGraph::read(mesh)?;
    sweep::verify(&graph, &tracks)?;
    *deformation = Some(super::scaling::Guard::read(&graph, None, Some(attrs))?);
    super::edit::move_vertices(mesh, positions, 1.)?;
    if !changes.is_empty() {
        validate_shell(&SurfaceGraph::read(mesh)?, &requested)?;
    }
    Ok(changes)
}
