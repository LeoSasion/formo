// SPDX-License-Identifier: GPL-3.0-or-later
//! A common vertex is not by itself permission to join two panels. Recover
//! the original sectors and prove all uses of each vertical interval.
use super::super::partition::Partition;
use super::{on_spine, plane, translation, Join, SurfaceGraph, Vec3};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet, HashMap},
    rc::Rc,
};

// Reuse a proof only on the immutable incidence graph on which it was
// established. Bind it to the exact support plane, not a rounded axis or
// merely the vertex ID. A fresh stroke still has a sheet sector to check.
#[derive(Default)]
pub(in crate::model::topology) struct Junctions {
    by_foot: RefCell<HashMap<usize, Proof>>,
    entries: Cell<usize>,
}
struct Proof {
    origin: Vec3,
    normal: Vec3,
    caps: Rc<[Mate]>,
}

struct Mate {
    peer: usize,
    tip: usize,
    height: f64,
    rim: Vec<usize>,
    covered: Vec<usize>,
    neighbors: Vec<formo_api::EdgeUse>,
    base: Option<usize>,
}

struct Stop {
    edge: usize,
    vertex: usize,
    caps: Vec<usize>,
}

impl SurfaceGraph<'_> {
    fn column(&self, foot: usize, normal: Vec3) -> Option<Vec<Stop>> {
        let points = &self.mesh.points;
        let p = |v: usize| Vec3::from_array(points[v]);
        let mut v = foot;
        let mut height = 0.;
        let mut stops = Vec::new();
        loop {
            let mut up = None;
            for &edge in self.spokes(v) {
                let [a, b] = self.mesh.edges[edge];
                let w = if a == v { b } else { a };
                let dz = (p(w) - p(foot)).dot(normal);
                if dz <= height
                    || self.uses[edge].len() < 2
                    || translation(p, &[foot], &[w], normal).is_none()
                {
                    continue;
                }
                if up.replace((edge, w, dz)).is_some() {
                    return None;
                }
            }
            let Some((edge, w, dz)) = up else { break };
            if (v != foot && !on_spine(points[foot], points[w], points[v])) || !self.ordinary(edge)
            {
                return None;
            }
            stops.push(Stop {
                edge,
                vertex: w,
                caps: Vec::new(),
            });
            v = w;
            height = dz;
        }
        // A face that turns between two radial edges is a candidate
        // cap. A face turning onto a vertical edge belongs to a wall.
        for i in 0..stops.len() {
            let v = stops[i].vertex;
            let vertical = [Some(stops[i].edge), stops.get(i + 1).map(|s| s.edge)];
            for &edge in self.spokes(v) {
                if vertical.contains(&Some(edge)) {
                    continue;
                }
                if !self.ordinary(edge) || self.uses[edge].is_empty() {
                    return None;
                }
                for &k in &self.uses[edge] {
                    let u = self.corners.at(k);
                    if self.ordered(u)[0] == v && !vertical.contains(&Some(self.around(u, v)?.edge))
                    {
                        stops[i].caps.push(u.face);
                    }
                }
            }
            // Never consume an arbitrary subdivision of a shoulder.
            if stops[i].caps.is_empty() {
                return None;
            }
        }
        Some(stops)
    }

    fn recover_fan(
        &self,
        foot: usize,
        origin: Vec3,
        normal: Vec3,
        selected: (usize, usize),
        fresh: Option<(usize, &[usize], usize)>,
    ) -> Option<Rc<[Mate]>> {
        if fresh.is_none() {
            if let Some(saved) = self.junctions.by_foot.borrow().get(&foot) {
                if saved.normal == normal && saved.origin == origin {
                    return Some(Rc::clone(&saved.caps));
                }
            }
        }
        let column = self.column(foot, normal)?;
        if column.is_empty() {
            return fresh.map(|_| Rc::default());
        }
        let mut caps = BTreeMap::new();
        for (i, stop) in column.iter().enumerate() {
            for &id in &stop.caps {
                if caps.insert(id, i).is_some() {
                    return None;
                }
            }
        }
        // A single continuing cap without another sector was already
        // proved by its own walk. There is no junction to reuse here.
        if fresh.is_none() && caps.len() == 1 {
            return (column[*caps.get(&selected.0)?].vertex == selected.1).then(Rc::default);
        }
        let points = &self.mesh.points;
        let p = |v| Vec3::from_array(points[v]);
        let mut fan = Fan::default();
        if let Some((_, rim, at)) = fresh {
            fan.sector(rim, at)?;
        }
        let mut mates = Vec::with_capacity(caps.len());
        for (peer, index) in caps {
            let walk = self.walk_panel(peer, None)?;
            let k = walk.rim.iter().position(|&v| v == foot)?;
            let panel = &self.mesh.faces[peer][0];
            if panel[k] != column[index].vertex
                || plane(points, &walk.rim).ok()?.1.dot(normal) < 1. - 5e-9
                || plane(points, panel).ok()?.1.dot(normal) <= 0.
            {
                return None;
            }
            let height = translation(p, &walk.rim, panel, normal)?;
            if height <= 0. {
                return None;
            }
            let mut shared: Vec<_> = walk.links.iter().map(|l| l.foot.edge).collect();
            shared.sort_unstable();
            let support = self.partition_around(
                &walk.rim,
                &walk.feet,
                origin,
                normal,
                Some(height),
                &shared,
                false,
            )?;
            fan.bases.extend(support.base);
            fan.sector(&walk.rim, k)?;
            for j in [k, (k + walk.rim.len() - 1) % walk.rim.len()] {
                let u = walk.feet[j];
                fan.wall(u.face, u.edge, index)?;
                if let Some(upper) = walk
                    .links
                    .iter()
                    .find(|l| l.edge.corner == j)
                    .and_then(|l| l.upper())
                {
                    fan.wall(upper, u.edge, index)?;
                }
            }
            let mut covered = walk.walls;
            covered.push(peer);
            covered.extend(support.base);
            mates.push(Mate {
                peer,
                tip: panel[k],
                height,
                rim: walk.rim,
                covered,
                neighbors: support.neighbors,
                base: support.base,
            });
        }
        fan.verify(
            self,
            &column,
            (fresh.map(|(id, _, _)| id), foot),
            origin,
            normal,
        )?;
        let caps: Rc<[_]> = mates.into();
        // A large perimeter can recur at many junctions. Keep the
        // total cached ring lengths within one incidence table.
        let cache = &self.junctions;
        let cost = caps.iter().map(|v| v.rim.len()).sum::<usize>();
        if fresh.is_none() && caps.len() > 2 && cost + cache.entries.get() <= self.corners.len() {
            cache.entries.set(cache.entries.get() + cost);
            cache.by_foot.borrow_mut().insert(
                foot,
                Proof {
                    origin,
                    normal,
                    caps: Rc::clone(&caps),
                },
            );
        }
        Some(caps)
    }

    pub(in crate::model::topology::pull) fn complete_corners(
        &self,
        patch: &mut Partition,
        face: usize,
        rim: &[usize],
        origin: Vec3,
        normal: Vec3,
        level: f64,
    ) -> Option<()> {
        let mut peers: HashMap<_, _> = patch
            .joins
            .iter()
            .enumerate()
            .map(|(i, j)| (j.peer, i))
            .collect();
        for (at, &foot) in rim.iter().enumerate() {
            let initial = (level == 0.).then_some((face, rim, at));
            let tip = self.mesh.faces[face][0][at];
            let caps = self.recover_fan(foot, origin, normal, (face, tip), initial)?;
            if level != 0.
                && !caps.is_empty()
                && !caps.iter().any(|c| c.peer == face && c.tip == tip)
            {
                return None;
            }
            if patch.joins.iter().any(|j| {
                j.seam.contains(&foot) && caps.binary_search_by_key(&j.peer, |c| c.peer).is_err()
            }) {
                return None;
            }
            for c in caps.iter() {
                if c.peer == face {
                    continue;
                }
                if let Some(&i) = peers.get(&c.peer) {
                    let other = &patch.joins[i];
                    if !other.seam.contains(&foot) || c.rim != other.rim || c.base != other.base {
                        return None;
                    }
                    continue;
                }
                if c.rim.iter().filter(|v| rim.contains(v)).count() != 1
                    || level != 0. && (level - c.height).abs() <= 0.0001 && tip != c.tip
                {
                    return None;
                }
                peers.insert(c.peer, patch.joins.len());
                patch.joins.push(Join {
                    peer: c.peer,
                    seam: vec![foot],
                    rim: c.rim.clone(),
                    covered: c.covered.clone(),
                    at,
                    base: c.base,
                    neighbors: c.neighbors.clone(),
                    ledge: vec![c.tip],
                    contacts: Vec::new(),
                    peer_level: if level != 0. && c.tip == tip {
                        level
                    } else {
                        c.height
                    },
                    current: level,
                });
            }
        }
        Some(())
    }
}

#[derive(Default)]
struct Fan {
    bases: BTreeSet<usize>,
    // Wall face to original radial edge, and highest occupied stop on each ray.
    walls: BTreeMap<usize, usize>,
    reaches: BTreeMap<usize, usize>,
    sectors: BTreeMap<usize, usize>,
}

impl Fan {
    fn sector(&mut self, ring: &[usize], i: usize) -> Option<()> {
        let a = ring[(i + 1) % ring.len()];
        let b = ring[(i + ring.len() - 1) % ring.len()];
        self.sectors.insert(a, b).is_none().then_some(())
    }
    fn wall(&mut self, face: usize, edge: usize, index: usize) -> Option<()> {
        if self.walls.insert(face, edge).is_some_and(|old| old != edge) {
            return None;
        }
        let far = self.reaches.entry(edge).or_default();
        *far = (*far).max(index);
        Some(())
    }
    fn verify(
        mut self,
        g: &SurfaceGraph<'_>,
        stops: &[Stop],
        (face, foot): (Option<usize>, usize),
        origin: Vec3,
        normal: Vec3,
    ) -> Option<()> {
        for (i, stop) in stops.iter().enumerate() {
            let mut seen = BTreeSet::new();
            for &row in &g.uses[stop.edge] {
                let ray = *self.walls.get(&g.corners.at(row).face)?;
                if self.reaches[&ray] < i || !seen.insert(ray) {
                    return None;
                }
            }
            if seen.len() != self.reaches.values().filter(|&&k| k >= i).count() {
                return None;
            }
        }
        // Only walk onto sheets connected across an actual radial edge.
        // A detached sector at this vertex is still a sweep obstacle.
        let rays: BTreeSet<_> = self.sectors.iter().flat_map(|(&a, &b)| [a, b]).collect();
        let mut flat = BTreeSet::new();
        for &e in g.spokes(foot) {
            if !g.mesh.edges[e].iter().any(|v| rays.contains(v)) {
                continue;
            }
            for &row in &g.uses[e] {
                let mut u = g.corners.at(row);
                while Some(u.face) != face
                    && !self.walls.contains_key(&u.face)
                    && !self.bases.contains(&u.face)
                    && flat.insert(u.face)
                {
                    if u.ring != 0 || !g.on_sheet(u.face, origin, normal, true) {
                        return None;
                    }
                    let ring = &g.mesh.faces[u.face][0];
                    let k = ring.iter().position(|&v| v == foot)?;
                    self.sector(ring, k)?;
                    let Some(next) = g.twin(g.around(u, foot)?) else {
                        break;
                    };
                    u = next;
                }
            }
        }
        // One continuous fan, open or closed. Check turns too: matching
        // incoming and outgoing counts alone allow a double winding.
        let ends: BTreeSet<_> = self.sectors.values().copied().collect();
        if ends.len() != self.sectors.len() {
            return None;
        }
        let mut starts = self.sectors.keys().filter(|v| !ends.contains(v));
        let start = *starts.next().or_else(|| self.sectors.keys().next())?;
        if starts.next().is_some() {
            return None;
        }
        let p = |i: usize| Vec3::from_array(g.mesh.points[i]);
        let mut v = start;
        let mut total = 0.;
        while let Some(next) = self.sectors.remove(&v) {
            let a = p(v) - p(foot);
            let b = p(next) - p(foot);
            let angle = a
                .cross(b)
                .dot(normal)
                .atan2(a.dot(b))
                .rem_euclid(std::f64::consts::TAU);
            if angle <= 1e-10 {
                return None;
            }
            total += angle;
            v = next;
        }
        if !self.sectors.is_empty() || total > std::f64::consts::TAU + 1e-7 {
            return None;
        }
        if start != v {
            // An open fan must leave an actual gap. Distinct radial
            // vertices on the same ray cannot certify closure by ID.
            let points = &g.mesh.points;
            for (end, other) in [(start, v), (v, start)] {
                let side = crate::segment::Projection::new(points[foot], points[end]);
                if side.off2(points[other]) <= 0.0001_f64.powi(2) {
                    return None;
                }
            }
        }
        Some(())
    }
}
