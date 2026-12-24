// SPDX-License-Identifier: GPL-3.0-or-later
//! A local pull can coexist with other surfaces and loose edges. Prove
//! separation in 3D or in the source plane, otherwise leave the edit alone.
use super::terrace::{Attach, Height};
use super::{
    fail, precise_point, profile, Failure, MeshTopology, Point, Region, Result, SurfaceGraph, Vec3,
};
use crate::{
    model::topology::volume::{contains, near, overlaps},
    model::{explicit::plane_axes, topology::volume},
    planar::XY,
};
use sculta_core::math::Aabb;

// The stored cap can move by < 0.05 mm on each axis. Its Euclidean
// displacement plus the 0.1 mm weld radius is strictly below this bound.
const MARGIN: f64 = 0.0002;

// The work plane may differ from the dominant-axis projection used to
// validate an authored face. Recheck handedness, holes and all boundaries
// in the actual sweep direction. Include the rest of each support face.
fn check_profile(loops: &[Vec<XY>], drift: f64, forward: bool) -> Result<()> {
    let bad = || {
        Failure::new(
            "precision",
            "The pull would fold a boundary at the stored coordinates.",
        )
    };
    for (i, ring) in loops.iter().enumerate() {
        if (profile::checked_area(ring).map_err(|_| bad())? > 0.) != ((i == 0) == forward) {
            return Err(bad());
        }
        if i > 0 {
            profile::check_hole(&loops[0], &loops[1..i], ring).map_err(|_| bad())?;
        }
        // At any height a swept edge projects into a tube around the
        // original segment. Nonincident boundaries must remain separated,
        // even when the two endpoint errors go in opposite directions.
        if drift > 0.
            && loops
                .iter()
                .enumerate()
                .any(|(j, other)| near(ring, other, 2. * drift, i == j))
        {
            return Err(bad());
        }
    }
    Ok(())
}

/// A planar target must cover the whole aperture, face in the opposite
/// direction and belong to the same connected skin. Persist corners on its
/// own plane and bound total displacement from the user's request.
struct Landing {
    face: usize,
    origin: Vec3,
    normal: Vec3,
    alignment: f64,
    spread: f64,
}
fn obstruction() -> Failure {
    Failure::new(
        "pull_contact",
        "Keep the pull clear, or stop exactly on one connected, opposing face.",
    )
}

impl Landing {
    fn surface(mesh: &MeshTopology, at: usize, direction: Vec3, support: Vec3) -> Option<Self> {
        let target = &mesh.faces[at];
        let (origin, normal, _) = super::plane(&mesh.points, &target[0]).ok()?;
        let alignment = direction.dot(normal);
        // Compare the two supporting planes, as storing a very short
        // inset at a high elevation can measurably tilt its own normal.
        // Still sweep along that exact normal and test every corner.
        let tilt = support.cross(normal);
        if alignment >= 0. || tilt.dot(tilt) > 1e-10 || support.dot(normal) >= 0. {
            return None;
        }
        // The first point is not a reference elevation. A small residual
        // warp must fit the budget at *both* extremes of the target.
        let mut low = 0_f64;
        let mut high = 0_f64;
        for &v in target.iter().flatten() {
            let z = (Vec3::from_array(mesh.points[v]) - origin).dot(normal);
            low = low.min(z);
            high = high.max(z);
        }
        let spread = (high - low) * 0.5;
        let origin = origin + normal * ((high + low) * 0.5);

        (spread < 0.00005).then_some(Self {
            face: at,
            origin,
            normal,
            alignment,
            spread,
        })
    }
    fn resolve(
        graph: &SurfaceGraph<'_>,
        face: usize,
        from: &Region,
        at: usize,
        projected: &[Vec<XY>],
        ring: &[XY],
    ) -> Result<Self> {
        let mesh = graph.mesh;
        let [host] = from.adjacent.as_slice() else {
            return Err(obstruction());
        };
        let (_, support, _) = super::plane(&mesh.points, &mesh.faces[*host][0])?;
        let target = Self::surface(mesh, at, from.normal, support).ok_or_else(obstruction)?;
        // No contact with the perimeter or earlier holes, including a
        // separate back panel completely enclosed by the proposed cut.
        if !graph.oriented(at)
            || !graph.oriented(*host)
            || !graph.connected(face, at)
            || projected
                .iter()
                .any(|other| near(ring, other, MARGIN, false) || near(other, ring, MARGIN, false))
            || profile::check_hole(&projected[0], &projected[1..], ring).is_err()
        {
            return Err(obstruction());
        }
        // Opposing surfaces have reverse winding in the source frame.
        check_profile(projected, 0., false)?;
        Ok(target)
    }
    fn travel(&self, start: Vec3) -> f64 {
        (self.origin - start).dot(self.normal) / self.alignment
    }
    fn offset(&self, start: Vec3, requested: f64) -> Result<f64> {
        let length = self.travel(start);
        if length >= -0.0001
            || (length - requested).abs() + self.spread / self.alignment.abs() >= 0.00005
        {
            return Err(obstruction());
        }
        Ok(length)
    }
    fn accepts(&self, stored: Vec3, raw: Vec3) -> bool {
        (stored - self.origin).dot(self.normal).abs() + self.spread < 0.00005
            && (stored - raw).to_array().iter().all(|v| v.abs() < 0.00005)
    }
}

// The selected cap can be below another one. A new intermediate
// station, or a change to it after storage, can pivot the entire shared
// wall *and* the side walls adjacent to its two spines. A low swept cap
// alone cannot certify these three strips.
fn prove_neighbor(
    rim: &[usize],
    outline: &[XY],
    join: &super::terrace::Join,
    projected: &[Vec<XY>],
) -> Result<()> {
    let allowed = join.seam.iter().map(|&v| (v, join.peer)).collect();
    if !super::partition::separate(
        rim,
        outline,
        std::slice::from_ref(&join.rim),
        projected,
        join.peer,
        &allowed,
        MARGIN,
    )? {
        return Err(obstruction());
    }
    Ok(())
}

struct WallBand<'a> {
    fixed: Vec<usize>,
    join: &'a super::terrace::Join,
    footprint: &'a [XY],
    walls: Vec<Vec<XY>>,
    bounds: Aabb,
    heights: [f64; 2],
}

impl<'a> WallBand<'a> {
    fn new(
        join: &'a super::terrace::Join,
        footprint: &'a [XY],
        graph: &SurfaceGraph<'_>,
        region: &Region,
    ) -> Self {
        let mut bounds = Aabb::empty();
        let mut heights = [f64::INFINITY, f64::NEG_INFINITY];
        let mut walls = Vec::with_capacity(3);
        let rim = &join.rim;
        let deck = &graph.mesh.faces[join.peer][0];
        for i in 0..rim.len() {
            let k = (i + 1) % rim.len();
            if !join.seam.contains(&rim[i]) && !join.seam.contains(&rim[k]) {
                continue;
            }
            walls.push(vec![footprint[i], footprint[k]]);
            for vertex in [rim[i], rim[k], deck[i], deck[k]] {
                let p = Vec3::from_array(graph.mesh.points[vertex]);
                bounds.include(p);
                let z = (p - region.origin).dot(region.normal);
                heights[0] = heights[0].min(z - MARGIN);
                heights[1] = heights[1].max(z + MARGIN);
            }
        }
        let pad = Vec3::from_array([MARGIN; 3]);
        bounds.min = bounds.min - pad;
        bounds.max += pad;
        Self {
            join,
            fixed: Vec::new(),
            footprint,
            walls,
            bounds,
            heights,
        }
    }

    fn check_face(
        &self,
        i: usize,
        ids: &[Vec<usize>],
        projected: &[Vec<XY>],
        contacts: &std::collections::HashSet<(usize, usize)>,
    ) -> Result<()> {
        if self.fixed.binary_search(&i).is_err()
            && overlaps(&self.walls, projected, false, MARGIN)?
            && !super::partition::separate(
                &self.join.rim,
                self.footprint,
                ids,
                projected,
                i,
                contacts,
                MARGIN,
            )?
        {
            return Err(obstruction());
        }
        Ok(())
    }
}

pub(super) struct Sweep {
    pub cap: Vec<Point>,
    pub back: Option<usize>,
    pub joins: Vec<Attach>,
}

/// Resolve every contact before generating any new vertex. The output
/// contains the actual stored corners and the one opposing face, if any.
pub(super) fn check(
    graph: &SurfaceGraph<'_>,
    face: usize,
    region: &Region,
    by: f64,
    keep: bool,
) -> Result<Sweep> {
    let MeshTopology {
        points,
        edges,
        faces,
        ..
    } = graph.mesh;
    let surface = match &region.extension {
        Some(old) => {
            if std::iter::once(old.level)
                .chain(old.islands.iter().filter_map(|i| i.level))
                .any(|z| (z + by) * z.signum() <= 0.0001)
            {
                return fail(
                    "pull_depth",
                    "Keep the moved cap on the same side of every supporting rim.",
                );
            }
            old.rims.as_slice()
        }
        None => faces[face].as_slice(),
    };
    let lift_from = |ring: usize| {
        by + match &region.extension {
            Some(old) if ring == 0 => old.level,
            Some(old) => old.islands[ring - 1].level.unwrap_or(0.),
            None => 0.,
        }
    };
    let distance = lift_from(0);
    let spans = || {
        surface
            .iter()
            .enumerate()
            .flat_map(|(i, r)| {
                let z = lift_from(i);
                r.iter().map(move |&v| (v, z))
            })
            .zip(faces[face].iter().flatten())
    };
    let p = |i: usize| Vec3::from_array(points[i]);
    let normal = region.normal;
    let origin = region.origin;
    let mut bounds = Aabb::empty();
    let mut high = f64::NEG_INFINITY;
    let mut low = f64::INFINITY;
    let height = |i| (p(i) - origin).dot(normal);
    let mut wall_high = high;
    let mut wall_low = low;
    for ((v, z), &current) in spans() {
        bounds.include(p(v));
        bounds.include(p(current));
        bounds.include(p(v) + normal * z);
        high = high.max(height(current)).max(height(v) + z);
        low = low.min(height(current)).min(height(v) + z);
        wall_high = wall_high.max(height(v));
        wall_low = wall_low.min(height(v));
    }
    let bias = Vec3::from_array([MARGIN; 3]);
    bounds.min = bounds.min - bias;
    bounds.max += bias;
    wall_high = wall_high.max(high) + MARGIN;
    wall_low = wall_low.min(low) - MARGIN;
    high += MARGIN;
    low -= MARGIN;
    // Adjacent patches share a support plane, not a first corner.
    let [u, v] = plane_axes(p(surface[0][0]), normal, p(surface[0][1]));
    let xy = |p: Vec3| {
        let a = p - origin;
        [a.dot(u), a.dot(v)]
    };
    let lift = |rings: &[Vec<usize>]| {
        rings
            .iter()
            .map(|ring| ring.iter().map(|&i| xy(p(i))).collect::<Vec<_>>())
            .collect::<Vec<_>>()
    };
    let outline = lift(surface);
    let contact = |rings: &[Vec<usize>]| -> Result<Option<Vec<Vec<XY>>>> {
        let (lo, hi) =
            rings
                .iter()
                .flatten()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &i| {
                    let z = height(i);
                    (lo.min(z), hi.max(z))
                });
        if hi < wall_low || lo > wall_high {
            return Ok(None);
        }
        let projected = lift(rings);
        Ok(overlaps(&outline, &projected, hi >= low && lo <= high, MARGIN)?.then_some(projected))
    };
    let corners = region
        .patch
        .as_ref()
        .map(|patch| patch.contacts(graph, region, &surface[0]));
    let mut steps: Vec<(&super::terrace::Join, Height)> = Vec::new();
    let mut peers: Vec<Vec<Vec<XY>>> = Vec::new();
    let mut covered = Vec::new();
    for join in region.patch.iter().flat_map(|patch| &patch.joins) {
        let height = join.resolve(points, &surface[0], normal, distance)?;
        let ids = std::slice::from_ref(&join.rim);
        let neighbor = lift(ids);
        prove_neighbor(&surface[0], &outline[0], join, &neighbor)?;
        // Neighboring supports may touch each other at a certified
        // junction or share their own radial wall. Prove their whole
        // footprints disjoint everywhere else, including all other edges.
        for (&(prior, _), other) in steps.iter().zip(&peers) {
            if !overlaps(other, &neighbor, true, MARGIN)? {
                continue;
            }
            let common: Vec<_> = join
                .rim
                .iter()
                .copied()
                .filter(|v| prior.rim.contains(v))
                .collect();
            let corner = common
                .iter()
                .any(|v| join.seam.contains(v) && prior.seam.contains(v));
            if !corner
                || common.len() > 2
                || common.len() == 2 && !join.covered.iter().any(|f| prior.covered.contains(f))
            {
                return Err(obstruction());
            }
            let allowed = common.iter().map(|&v| (v, join.peer)).collect();
            if !super::partition::separate(
                &prior.rim, &other[0], ids, &neighbor, join.peer, &allowed, MARGIN,
            )? {
                return Err(obstruction());
            }
        }
        covered.extend_from_slice(&join.covered);
        peers.push(neighbor);
        steps.push((join, height));
    }
    covered.sort_unstable();
    let mut upper = Vec::new();
    for ((join, height), rings) in steps.iter().zip(&peers) {
        if !join.changes_shoulder(*height) {
            continue;
        }
        let mut band = WallBand::new(join, &rings[0], graph, region);
        if let Some(peer) = graph.terrace(join.peer, false).and_then(|p| p.patch) {
            // A shoulder can end on another, stationary ridge. Exempt
            // that contact only from this wing check. It remains an
            // obstacle for the selected face and all other sweeps.
            for far in peer
                .joins
                .into_iter()
                .filter(|j| j.peer != face && covered.binary_search(&j.peer).is_err())
            {
                let projected = lift(std::slice::from_ref(&far.rim));
                prove_neighbor(&join.rim, &rings[0], &far, &projected)?;
                band.fixed.extend(far.covered);
            }
            band.fixed.sort_unstable();
        }
        upper.push(band);
    }
    let mut checked_neighbors = Vec::new();
    let mut landing = None;
    for (i, rings) in faces.iter().enumerate() {
        if i == face
            || covered.binary_search(&i).is_ok()
            || region.adjacent.contains(&i)
            || region.extension.as_ref().is_some_and(|old| {
                old.walls.binary_search(&i).is_ok()
                    || old.islands.iter().any(|seat| seat.face == Some(i))
            })
        {
            continue;
        }
        if let Some(contacts) = &corners {
            for wall in &upper {
                if region.patch.as_ref().and_then(|p| p.base) != Some(i)
                    && volume::meets_face(&wall.bounds, points, rings)?
                    && rings
                        .iter()
                        .flatten()
                        .any(|&v| height(v) >= wall.heights[0])
                    && rings
                        .iter()
                        .flatten()
                        .any(|&v| height(v) <= wall.heights[1])
                {
                    wall.check_face(i, rings, &lift(rings), contacts)?;
                }
            }
        }
        if !volume::meets_face(&bounds, points, rings)? {
            continue;
        }
        let Some(projected) = contact(rings)? else {
            continue;
        };
        if let (Some(patch), Some(allowed)) = (&region.patch, &corners) {
            if Some(i) == patch.base {
                checked_neighbors.push((i, !patch.free));
            } else {
                if !super::partition::separate(
                    &surface[0],
                    &outline[0],
                    rings,
                    &projected,
                    i,
                    allowed,
                    MARGIN,
                )? {
                    return Err(obstruction());
                }
                checked_neighbors.push((i, patch.forward));
            }
            continue;
        }
        if region.free || keep || distance >= 0. || surface.len() != 1 || landing.is_some() {
            return Err(obstruction());
        }
        landing = Some(Landing::resolve(
            graph,
            face,
            region,
            i,
            &projected,
            &outline[0],
        )?);
    }
    for (&pair, uses) in edges.iter().zip(&graph.uses) {
        if !uses.is_empty() {
            continue;
        }
        // The full wall and the moving cap occupy different height bands
        // on a continuation. A wire behind the cap may lie in its hollow.
        let wire = |band| {
            volume::height_band(pair.map(p), pair.map(height), band).map(|segment| segment.map(xy))
        };
        let segment = pair.map(|i| points[i]);
        for wall in &upper {
            if volume::meets_segment(&wall.bounds, segment) {
                if let Some(portion) = wire(wall.heights) {
                    if overlaps(&wall.walls, &[portion.to_vec()], false, MARGIN)? {
                        return Err(obstruction());
                    }
                }
            }
        }
        if !volume::meets_segment(&bounds, segment) {
            continue;
        }
        let Some(strip) = wire([wall_low, wall_high]) else {
            continue;
        };
        if overlaps(&outline, &[strip.to_vec()], false, MARGIN)?
            || wire([low, high])
                .map(|[first, _]| contains(&outline, first))
                .transpose()?
                .unwrap_or(false)
        {
            return Err(obstruction());
        }
    }
    let (tips, aligned) = super::terrace::Join::level_tips(&steps, points, &surface[0], normal)?;
    let mut cap = Vec::with_capacity(surface.iter().map(Vec::len).sum());
    let mut drift2 = 0_f64;
    for ((i, distance), &current) in spans() {
        let start = p(i);
        let length = match &landing {
            None => distance,
            Some(end) => end.offset(start, distance)?,
        };
        let exact = start + normal * length;
        let stored = if let Some(&Some(old)) = tips.get(cap.len()) {
            points[old]
        } else {
            let target = aligned.map_or(exact, |z| start + normal * z);
            precise_point(
                target.to_array(),
                "Move the face closer to the local origin before pulling.",
            )?
        };
        let tip = Vec3::from_array(stored);
        if !tips.is_empty() && (tip - exact).to_array().iter().any(|x| x.abs() >= 0.00005) {
            return fail(
                "precision",
                "The existing ledge does not meet the requested height.",
            );
        }
        let shift = tip - start;
        if region.extension.is_some() {
            let actual = tip - p(current);
            if actual.dot(normal) * by.signum() <= 0.0001
                || (actual - normal * by)
                    .to_array()
                    .iter()
                    .any(|x| x.abs() >= 0.00005)
            {
                return fail(
                    "precision",
                    "Cannot preserve the displacement from the current cap.",
                );
            }
        }
        if shift.dot(normal) * distance.signum() <= 0.0001
            || landing
                .as_ref()
                .is_some_and(|end| !end.accepts(tip, start + normal * distance))
        {
            return fail(
                "precision",
                "Cannot preserve the requested pull and target at file precision.",
            );
        }
        let transverse = shift - normal * shift.dot(normal);
        drift2 = drift2.max(transverse.dot(transverse));
        cap.push(stored);
    }
    for &(step, height) in &steps {
        step.check_spines(graph.mesh, face, &cap, height, normal, by)?;
    }
    let drift = drift2.sqrt();
    check_profile(&outline, drift, true)?;
    for peer in &peers {
        check_profile(peer, drift, true)?;
    }
    for &id in &region.adjacent {
        check_profile(&lift(&faces[id]), drift, true)?;
    }
    for (i, forward) in checked_neighbors {
        check_profile(&lift(&faces[i]), drift, forward)?;
    }
    let mut next = cap.iter();
    let stored: Vec<_> = surface
        .iter()
        .map(|ring| {
            next.by_ref()
                .take(ring.len())
                .map(|&q| xy(Vec3::from_array(q)))
                .collect::<Vec<_>>()
        })
        .collect();
    check_profile(&stored, 0., true)?;
    Ok(Sweep {
        cap,
        back: landing.map(|s| s.face),
        joins: steps
            .into_iter()
            .map(|(s, height)| s.attach(height))
            .collect(),
    })
}

/// A backing face must cover the complete source, even when looking
/// ahead only to choose the finish for new walls. A single ray would
/// let the order of the same corners change the paint. For a stop hint
/// we additionally check the entire sweep, including intervening faces.
pub(super) fn candidate(
    graph: &SurfaceGraph<'_>,
    face: usize,
    region: &Region,
) -> Option<formo_api::PullStop> {
    let mesh = graph.mesh;
    let [host] = region.adjacent.as_slice() else {
        return None;
    };
    let (_, support, _) = super::plane(&mesh.points, &mesh.faces[*host][0]).ok()?;
    let (source, level) = match &region.extension {
        // An outward boss cannot pass through the seam at its foot.
        Some(old) if old.level > 0. => return None,
        Some(old) => (&old.rims[0], old.level),
        None => (&mesh.faces[face][0], 0.),
    };
    let p = |v: usize| Vec3::from_array(mesh.points[v]);
    let [u, v] = plane_axes(region.origin, region.normal, p(source[1]));
    let project = |ring: &[usize]| {
        ring.iter()
            .map(|&i| {
                let d = p(i) - region.origin;
                [d.dot(u), d.dot(v)]
            })
            .collect::<Vec<_>>()
    };
    let outline = project(source);
    let mut nearest = f64::INFINITY;
    let mut target = None;
    for (at, rings) in mesh.faces.iter().enumerate() {
        if at == *host || at == face {
            continue;
        }
        let Some(surface) = Landing::surface(mesh, at, region.normal, support) else {
            continue;
        };
        let depth = -surface.travel(region.origin);
        if !(depth > 0.0001 && depth < nearest) {
            continue;
        }
        let projected = rings.iter().map(|ring| project(ring)).collect::<Vec<_>>();
        if contains(&projected, outline[0]).ok()?
            && profile::check_hole(&projected[0], &projected[1..], &outline).is_ok()
        {
            nearest = depth;
            target = Some(surface);
        }
    }
    let target = target?;
    let (mut lo, mut hi) = (nearest, nearest);
    for &i in source {
        let depth = -target.travel(p(i));
        lo = lo.min(depth);
        hi = hi.max(depth);
    }
    let depth_m = (lo + hi) * 0.5 + level;
    if depth_m <= 0.0001 {
        return None;
    }
    super::check_distance(depth_m).ok()?;
    graph
        .connected(face, target.face)
        .then_some(formo_api::PullStop {
            opposite: target.face,
            depth_m,
            through_only: false,
        })
}

pub(super) fn suggest(
    graph: &SurfaceGraph<'_>,
    face: usize,
    region: &Region,
) -> Option<formo_api::PullStop> {
    let target = candidate(graph, face, region)?;
    let back = check(graph, face, region, -target.depth_m, false)
        .ok()?
        .back;
    (back == Some(target.opposite)).then_some(target)
}
