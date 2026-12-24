// SPDX-License-Identifier: GPL-3.0-or-later
use super::super::{boundary, compact, consume_edges, pair, precise_point, relation};
use super::*;
use crate::model::topology::linked;

// Propagate winding from preserved faces. A strip or a patch must have
// exactly one opposing use on every seam, including the triangular grid.
fn orient(mesh: &mut MeshTopology, original: usize) -> Result<()> {
    let g = SurfaceGraph::read(mesh)?;
    let mut flip = vec![None; mesh.faces.len()];
    flip[..original].fill(Some(false));
    let mut queue = (0..original).collect::<Vec<_>>();
    while let Some(i) = queue.pop() {
        for &u in g.corners.face(i) {
            let row = &g.uses[u.edge];
            if i < original && row.iter().all(|&j| g.corners.at(j).face < original) {
                continue;
            }
            if row.len() != 2 {
                return Err(invalid());
            }
            let v = g.adjacent(u).next().ok_or_else(invalid)?;
            let swap = flip[i].unwrap() ^ (u.reversed == v.reversed);
            match flip[v.face] {
                None => {
                    queue.push(v.face);
                    flip[v.face] = Some(swap);
                }
                Some(value) if value != swap => return Err(invalid()),
                _ => {}
            }
        }
    }
    for (rings, swap) in mesh.faces.iter_mut().zip(flip) {
        if swap.ok_or_else(invalid)? {
            for ring in rings {
                ring.reverse()
            }
        }
    }
    Ok(())
}
fn check_spoke(a: Vec3, b: Vec3, p: Vec3, q: Vec3) -> Result<()> {
    let d = unit(b - a)?;
    for off in [p - a, b - q] {
        let h = off.dot(d);
        let error = off - d * h;
        if h < -1e-9 || error.dot(error) >= 0.00005_f64.powi(2) {
            return Err(invalid());
        }
    }
    if (q - p).dot(d) <= 0.0001 {
        return Err(invalid());
    }
    Ok(())
}

pub(super) fn finish(
    mut plan: Plan,
    mesh: &mut MeshTopology,
    attrs: &mut MeshAttributes,
    removed: &[usize],
    retired: &[usize],
) -> Result<Vec<Relation>> {
    let original = mesh.faces.len();
    let mut stored = plan
        .points
        .iter()
        .map(|&p| precise_point(p, "The bevel cannot be stored accurately."))
        .collect::<Result<Vec<_>>>()?;
    for (e, ends) in mesh.edges.iter_mut().enumerate() {
        let [a, b] = *ends;
        let [p, q] = ends.map(|v| plan.ends.get(&(v, e)).copied().unwrap_or(v));
        if [p, q] == [a, b] {
            continue;
        }
        for points in [&plan.points, &stored] {
            let [x, y, u, v] = [a, b, p, q].map(|index| Vec3::from_array(points[index]));
            check_spoke(x, y, u, v)?;
        }
        *ends = [p, q];
    }
    let mut changes = consume_edges(mesh, attrs, mesh.edges.len(), removed, &[]);
    for (f, rings) in mesh.faces.iter_mut().enumerate() {
        let outer = &mut rings[0];
        if outer.iter().all(|&v| !plan.replace.contains_key(&(v, f))) {
            continue;
        }
        let normal = plane(&mesh.points, outer)?.1;
        let mut new = Vec::new();
        for &v in outer.iter() {
            if let Some(row) = plan.replace.remove(&(v, f)) {
                new.extend(row)
            } else {
                new.push(v)
            }
        }
        for positions in [&plan.points, &stored] {
            if plane(positions, &new)?.1.dot(normal) < 0.999999 {
                return Err(invalid());
            }
        }
        *outer = new;
    }
    if !plan.replace.is_empty() {
        return Err(invalid());
    }
    for (ring, sides) in plan.faces {
        let attr = |face| {
            attrs
                .faces
                .binary_search_by_key(&face, |row| row.face)
                .ok()
                .map(|i| {
                    let mut row = attrs.faces[i].clone();
                    row.face = mesh.faces.len();
                    row
                })
        };
        if let Some(row) = attr(sides[0]) {
            if sides[1..].iter().all(|&f| attr(f).as_ref() == Some(&row)) {
                attrs.faces.push(row);
            }
        }
        mesh.faces.push(vec![ring]);
    }
    let mut edges = mesh
        .edges
        .iter()
        .copied()
        .map(pair)
        .collect::<BTreeSet<_>>();
    for edge in mesh.faces.iter().flatten().flat_map(|r| boundary(r)) {
        let key = pair(edge);
        if edges.insert(key) {
            if plan.soft.contains(&key) {
                mesh.soft.push(mesh.edges.len());
            }
            mesh.edges.push(edge);
        }
    }
    if mesh.edges.len() > 8192 || mesh.faces.len() > 8192 {
        return Err(limit());
    }
    let ids = compact(&mut stored, retired);
    compact(&mut plan.points, retired);
    for v in mesh
        .edges
        .iter_mut()
        .flatten()
        .chain(mesh.faces.iter_mut().flatten().flatten())
    {
        *v = ids[*v].ok_or_else(invalid)?;
    }
    mesh.points = stored;
    changes.extend(
        retired
            .iter()
            .map(|&i| relation(ElementKind::Vertex, i, vec![])),
    );
    orient(mesh, original)?;
    let graph = SurfaceGraph::read(mesh)?;
    linked::validate_shell(&graph, &plan.points).map_err(|e| {
        if e.code == "move_contact" {
            invalid()
        } else {
            e
        }
    })?;
    Ok(changes)
}
