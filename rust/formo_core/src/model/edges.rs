// SPDX-License-Identifier: GPL-3.0-or-later
//! A revision-local page of ordered graph edges, including non-surface edges.
//! Read adjacency from the graph, never from a triangulated projection.
use super::{
    fail,
    geometry::{Mesh, Orientation, Point},
    Result,
};
use formo_api::{EdgeInfo, Failure, Object};

// Vertex ordinals, local endpoints, incident faces and display attributes.
// Hosts only supply the requested rows, with no placement baked into them.
pub(super) type Row = ([usize; 2], [Point; 2], usize, bool, bool, bool);
pub(super) type Page = (usize, Vec<Row>);

pub(super) fn local(mesh: &Mesh, offset: usize, limit: usize) -> Result<Page> {
    let wire = mesh.wire();
    let total = wire.edges.len();
    let end = total.min(offset + limit);
    if offset >= end {
        return Ok((total, Vec::new()));
    }
    // The live builder allocates vertices on their first appearance in
    // the ordered edge list. A prism stores its upper ring separately.
    let ranks = if wire.faces.is_empty() || wire.explicit.is_some() {
        None // wire groups are already in first-use order
    } else {
        let uses = wire.edges[..end]
            .iter()
            .flatten()
            .map(|&i| i as i64)
            .collect::<Vec<_>>();
        let (_, ids) = crate::index_order::first_rows(&uses, Some(wire.points.len()))
            .map_err(|_| invalid())?;
        Some(ids)
    };
    // Native primitives are wire-only, a single face (including its
    // holes), or closed shells. Live hosts supply actual face counts.
    let faces = wire.faces.len().min(2);
    let items = (offset..end)
        .map(|index| {
            let pair = wire.edges[index];
            let vertices = ranks.as_ref().map_or(pair, |ids| {
                [ids[2 * index] as usize, ids[2 * index + 1] as usize]
            });
            let role = wire.edge_roles.get(index);
            (
                vertices,
                pair.map(|i| wire.points[i]),
                wire.explicit.as_ref().map_or(faces, |g| g.incidence[index]),
                wire.flags(index) & 1 != 0,
                wire.flags(index) & 2 != 0,
                role.is_some_and(|&r| r != 0),
            )
        })
        .collect();
    Ok((total, items))
}

fn invalid() -> Failure {
    Failure::new("geometry", "Cannot read a consistent page of edge records.")
}

/// Both paged rows and graph-backed snaps must reject edge collapse after
/// transforming into world coordinates, including for hidden edges.
pub(super) fn validate_segment(vertices: [usize; 2], start: Point, end: Point) -> Result<()> {
    if start
        .iter()
        .chain(&end)
        .any(|v| !v.is_finite() || v.abs() > 1e9)
    {
        return fail(
            "range",
            "Edge coordinates must be finite and within one billion metres.",
        );
    }
    if vertices[0] == vertices[1] || start == end {
        return fail(
            "precision",
            "An edge collapses to one point in world space.",
        );
    }
    Ok(())
}

pub(super) fn world(
    object: &Object,
    offset: usize,
    limit: usize,
    (total, rows): Page,
) -> Result<(usize, Vec<EdgeInfo>)> {
    if rows.len() != total.saturating_sub(offset).min(limit) {
        return Err(invalid());
    }
    let delta = object.translation.unwrap_or_default();
    let orientation = Orientation::from(object);
    let place = |p: Point| {
        let v = orientation.apply(p);
        std::array::from_fn(|i| v[i] + delta[i])
    };
    let mut items = Vec::with_capacity(rows.len());
    for (i, (vertices, [a, b], faces, soft, hidden, curved)) in rows.into_iter().enumerate() {
        // Measure before translation so a distant origin cannot round away
        // part of the chord. Only instance stretch changes its length.
        let [x, y, z] = std::array::from_fn(|k| {
            let delta = b[k] - a[k];
            object.instance_scale.as_ref().map_or(delta, |s| delta * s[k])
        });
        let length_m = (x * x + y * y + z * z).sqrt();
        let (start, end): (Point, Point) = (place(a), place(b));
        validate_segment(vertices, start, end)?;
        items.push(EdgeInfo {
            index: offset + i,
            vertices,
            start,
            end,
            length_m,
            faces,
            soft,
            hidden,
            curved,
        });
    }
    Ok((total, items))
}
