// SPDX-License-Identifier: GPL-3.0-or-later
//! Ordered arc runs on an explicit sheet. The shared pull planner still
//! checks every segment and every corner. Only complete runs can be swept.
use super::{MeshAttributes, MeshTopology, Result, SurfaceGraph};
use crate::model::geometry::{Mesh, WireMesh};
use formo_api::Failure;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

fn invalid() -> Failure {
    Failure::new(
        "arc_pull",
        "Keep the complete arc, cap and side walls together.",
    )
}

struct Runs<'a> {
    roles: &'a [u8],
    first: [usize; 256],
    count: [usize; 256],
}

impl<'a> Runs<'a> {
    fn new(roles: &'a [u8]) -> Self {
        let mut runs = Self {
            roles,
            first: [usize::MAX; 256],
            count: [0; 256],
        };
        for (i, &slot) in roles.iter().enumerate() {
            let k = usize::from(slot);
            runs.first[k] = runs.first[k].min(i);
            runs.count[k] += 1;
        }
        runs
    }

    fn role(&self, edge: usize) -> usize {
        self.roles[edge].into()
    }

    // A side quad containing just one segment is not a movable cap.
    fn complete(&self, g: &SurfaceGraph<'_>, face: usize) -> Option<BTreeSet<usize>> {
        g.mesh.faces.get(face)?;
        let mut slots = BTreeSet::new();
        let mut total = 0;
        for u in g.corners.face(face) {
            let slot = self.role(u.edge);
            if slot != 0 {
                slots.insert(slot);
                total += 1;
            }
        }
        (total > 0
            && slots.iter().all(|&s| self.count[s] >= 2)
            && total == slots.iter().map(|&s| self.count[s]).sum::<usize>())
        .then_some(slots)
    }

    // Recover the base via the directed, unique wall strip. Both chains
    // must agree segment for segment, including order and endpoint winding.
    fn pairs(
        &self,
        g: &SurfaceGraph<'_>,
        face: usize,
        slots: &BTreeSet<usize>,
        region: &super::Region,
    ) -> Option<Vec<(usize, usize)>> {
        let patch = region.patch.as_ref()?;
        if patch.base.is_none() {
            return None;
        }
        let mut base = [0; 256];
        let mut uses = g.corners.face(face);
        for (index, ring) in g.mesh.faces[face].iter().enumerate() {
            let (row, tail) = uses.split_at(ring.len());
            uses = tail;
            if index != 0
                && region.extension.as_ref()?.islands[index - 1]
                    .level
                    .is_none()
            {
                if row.iter().any(|u| self.role(u.edge) != 0) {
                    return None;
                }
                continue;
            }
            let feet = if index == 0 && !patch.joins.is_empty() {
                g.terrace_feet(face)?
            } else {
                g.side_walls(face, index)?.far
            };
            let lower = &region.extension.as_ref()?.rims[index];
            for ((u, foot), &v) in row.iter().zip(feet).zip(lower) {
                let a = self.role(u.edge);
                let b = self.role(foot.edge);
                if a == 0 && b == 0 {
                    continue;
                }
                if b == 0
                    || a <= b
                    || self.count[a] != self.count[b]
                    || u.edge - self.first[a] != foot.edge - self.first[b]
                    || u.reversed != (g.mesh.edges[foot.edge][0] != v)
                    || (base[a] != 0 && base[a] != b)
                {
                    return None;
                }
                base[a] = b;
            }
        }
        slots
            .iter()
            .map(|&s| (base[s] != 0).then_some((s, base[s])))
            .collect()
    }

    fn patch(&self, g: &SurfaceGraph<'_>, face: usize) -> Option<(BTreeSet<usize>, super::Region)> {
        let slots = self.complete(g, face)?;
        let r = g.region(face, true)?;
        if r.extension.is_some() {
            self.pairs(g, face, &slots, &r)?;
            return Some((slots, r));
        }
        if !r.free {
            return None;
        }
        (self.count.iter().skip(1).filter(|&&n| n != 0).count() + slots.len() <= 255)
            .then_some((slots, r))
    }
}

// Called only after the ordinary explicit builder and run ordering checks.
// Recover each swept run once, including the three-use seam left by a base.
pub(in crate::model) fn verify_arc_walls(
    wire: &WireMesh,
    roles: &[u8],
    pending: [bool; 256],
    intermediate: [bool; 256],
    divided: Vec<std::ops::Range<usize>>,
) -> Result<()> {
    let mesh = super::super::local_wire(wire)?;
    let g = SurfaceGraph::read(&mesh)?;
    for run in divided {
        super::super::edit::verify_divided_run(&g, run)?;
    }
    if !pending.contains(&true) {
        return Ok(());
    }
    let runs = Runs::new(roles);
    let mut parent = [0; 256];
    let mut used = [false; 256];
    let mut lower = [0usize; 256];
    for face in 0..mesh.faces.len() {
        let Some(slots) = runs.complete(&g, face) else {
            continue;
        };
        let Some(region) = g.extension(face, true).or_else(|| g.terrace(face, false)) else {
            continue;
        };
        if let Some(pairs) = runs.pairs(&g, face, &slots, &region) {
            let outer = g.corners.face(face);
            for j in region.patch.iter().flat_map(|p| &p.joins) {
                for k in j.lower_span(mesh.faces[face][0].len()) {
                    lower[runs.role(outer[k].edge)] += 1;
                }
            }
            for (a, b) in pairs {
                // Two caps can share their base, and a flush ledge has
                // one cap run used by both. Never accept a chain of IDs.
                if !pending[a]
                    || !pending[b]
                    || (parent[a] != 0 && parent[a] != b)
                    || parent[b] != 0
                    || (used[a] && parent[a] == 0)
                {
                    return Err(invalid());
                }
                parent[a] = b;
                used[a] = true;
                used[b] = true;
            }
        }
    }
    if pending != used
        || (1..256).any(|i| lower[i] != if intermediate[i] { runs.count[i] } else { 0 })
    {
        return Err(invalid());
    }
    Ok(())
}

pub(in crate::model::topology) fn arc_faces(
    mesh: &mut MeshTopology,
    roles: &[u8],
    attrs: &MeshAttributes,
    protected: &HashSet<usize>,
) -> Result<Vec<usize>> {
    // This private query graph uses the explicit roles as the curve source.
    // Other edit hints still see all of the original curve flags.
    let marks = std::mem::take(&mut mesh.curved);
    let faces = SurfaceGraph::read(mesh).map(|g| {
        let runs = Runs::new(roles);
        (0..mesh.faces.len())
            .filter(|&f| {
                runs.patch(&g, f)
                    .is_some_and(|(_, region)| region.accessible(&g, f, attrs, protected).is_ok())
            })
            .collect()
    });
    mesh.curved = marks;
    faces
}

pub(in crate::model::topology) struct ArcPull {
    segments: Vec<(usize, [usize; 2])>,
    continuing: bool,
    rings: Vec<Vec<usize>>,
    reverse: bool,
}

impl ArcPull {
    pub(in crate::model::topology) fn prepare(
        mesh: &mut MeshTopology,
        roles: &[u8],
        face: usize,
        distance: f64,
    ) -> Result<Self> {
        // Keep the IDs separately through the normal straight segment sweep.
        // Only the transaction's scratch graph is changed, after handle checks.
        mesh.curved.clear();
        let g = SurfaceGraph::read(mesh)?;
        let runs = Runs::new(roles);
        let (slots, region) = runs.patch(&g, face).ok_or_else(invalid)?;
        let continuing = region.extension.is_some();
        let segments = mesh
            .edges
            .iter()
            .enumerate()
            .filter_map(|(i, &e)| slots.contains(&runs.role(i)).then_some((runs.role(i), e)))
            .collect();
        Ok(Self {
            segments,
            continuing,
            rings: mesh.faces[face].clone(),
            reverse: !continuing && distance < 0.,
        })
    }

    pub(in crate::model::topology) fn finish(
        self,
        mesh: &mut MeshTopology,
        roles: &mut Vec<u8>,
        cap: usize,
        changes: &[formo_api::Relation],
    ) -> Result<Vec<u8>> {
        let rings = mesh.faces.get(cap).ok_or_else(invalid)?;
        if rings.len() != self.rings.len() {
            return Err(invalid());
        }
        // Match old *positions in each loop*, not vertex IDs. Reaching
        // a ledge can compact both vertices and edges in the same edit.
        let mut lift = HashMap::new();
        for (ring, upper) in self.rings.into_iter().zip(rings) {
            if ring.len() != upper.len() {
                return Err(invalid());
            }
            for (k, v) in ring.into_iter().enumerate() {
                if lift
                    .insert(v, upper[if self.reverse { upper.len() - 1 - k } else { k }])
                    .is_some()
                {
                    return Err(invalid());
                }
            }
        }
        let mut blocks = CapRuns::new();
        for (slot, edge) in self.segments {
            let row = edge.map(|v| lift.get(&v).copied().unwrap_or(usize::MAX));
            if row.contains(&usize::MAX) {
                return Err(invalid());
            }
            blocks.entry(slot).or_default().push(row);
        }
        let original = roles.len();
        let retained = if self.continuing {
            remap_runs(roles, &blocks, changes, mesh.edges.len())?
        } else {
            if roles.len() > mesh.edges.len() {
                return Err(invalid());
            }
            roles.resize(mesh.edges.len(), 0);
            Vec::new()
        };
        install_runs(
            mesh,
            roles,
            blocks,
            if self.continuing {
                None
            } else {
                Some(original)
            },
            changes,
        )?;
        Ok(retained)
    }
}

type CapRuns = BTreeMap<usize, Vec<[usize; 2]>>;

// Only the published successor of a marked segment can carry its role.
// Retire an entire run or none of it. Return the old slots for FM binding.
fn remap_runs(
    roles: &mut Vec<u8>,
    blocks: &CapRuns,
    changes: &[formo_api::Relation],
    edge_count: usize,
) -> Result<Vec<u8>> {
    let mut retained = Vec::new();
    let mut changed = HashMap::new();
    for r in changes
        .iter()
        .filter(|r| r.source.kind == formo_api::ElementKind::Edge)
    {
        if changed
            .insert(r.source.index, r.targets.as_slice())
            .is_some()
        {
            return Err(invalid());
        }
    }
    let mut assigned = vec![0u8; edge_count];
    let mut counts = [0usize; 256];
    for (i, &role) in roles.iter().enumerate() {
        if role == 0 {
            continue;
        }
        counts[usize::from(role)] += 1;
        let to = match changed.get(&i).copied() {
            None => i,
            Some(&[target]) => target,
            _ => return Err(invalid()),
        };
        let dest = assigned.get_mut(to).ok_or_else(invalid)?;
        if *dest != 0 {
            // Coincident caps keep the stationary ID on every chord.
            let moving = blocks.contains_key(&usize::from(role));
            if moving == blocks.contains_key(&usize::from(*dest)) {
                return Err(invalid());
            }
            if moving {
                continue;
            }
        }
        *dest = role;
    }
    let mut kept = [0usize; 256];
    for &slot in &assigned {
        kept[usize::from(slot)] += 1;
    }
    let mut renumber = [0u8; 256];
    for i in 1..256 {
        if kept[i] == 0 {
            if counts[i] != 0 && !blocks.contains_key(&i) {
                return Err(invalid());
            }
            continue;
        }
        if kept[i] != counts[i] {
            return Err(invalid());
        }
        retained.push(i as u8);
        renumber[i] = retained.len() as u8;
    }
    for slot in &mut assigned {
        *slot = renumber[usize::from(*slot)];
    }
    *roles = assigned;

    Ok(retained)
}

fn install_runs(
    mesh: &mut MeshTopology,
    roles: &mut Vec<u8>,
    blocks: CapRuns,
    original: Option<usize>,
    changes: &[formo_api::Relation],
) -> Result<()> {
    use crate::model::explicit::pair;
    let existing: HashMap<_, _> = mesh
        .edges
        .iter()
        .enumerate()
        .map(|(i, &e)| (pair(e), i))
        .collect();
    let mut reused = Vec::new();
    let mut fresh = Vec::new();
    for run in blocks.into_values() {
        let mut found: Vec<_> = run
            .iter()
            .filter_map(|&row| existing.get(&pair(row)).copied())
            .collect();
        if found.is_empty() {
            fresh.push(run);
            continue;
        }
        if found.len() != run.len() {
            return Err(invalid());
        }
        // A flush ledge shares the existing ID. A new lower ledge
        // consists of the chords just created by dividing the walls.
        if original.is_none_or(|n| found[0] < n) {
            let slot = roles[found[0]];
            if slot == 0
                || !found
                    .iter()
                    .enumerate()
                    .all(|(k, &i)| i == found[0] + k && roles[i] == slot && mesh.edges[i] == run[k])
            {
                return Err(invalid());
            }
        } else {
            found.sort_unstable();
            let first = found[0];
            if original.is_none_or(|n| first < n)
                || !found.iter().enumerate().all(|(k, &i)| i == first + k)
            {
                return Err(invalid());
            }
            reused.push((first, run));
        }
    }
    reused.sort_by_key(|r| r.0);
    for (first, run) in reused {
        // Do not reorder a split successor. Only fresh wall chords
        // without an earlier identity can be written in arc order.
        let rows = first..first + run.len();
        if changes.iter().any(|r| {
            r.source.kind == formo_api::ElementKind::Edge
                && r.targets.iter().any(|i| rows.contains(i))
        }) {
            return Err(invalid());
        }
        let next = Mesh::next_curve_role(roles)?;
        mesh.edges[first..first + run.len()].copy_from_slice(&run);
        roles[first..first + run.len()].fill(next);
    }
    for run in fresh {
        let next = Mesh::next_curve_role(roles)?;
        roles.resize(roles.len() + run.len(), next);
        mesh.edges.extend(run);
    }

    Ok(())
}
