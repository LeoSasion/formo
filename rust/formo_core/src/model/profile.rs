// SPDX-License-Identifier: GPL-3.0-or-later
//! Editable horizontal profiles. Outer and inner rings are authoritative.
//! Derive a checked triangulation only for consumers needing a surface.
use super::{
    analysis::intact,
    fail,
    geometry::{coordinate, Mesh, WireMesh},
    Result,
};
use crate::{
    planar::{self, XY},
    weld_cell::welds,
};
use formo_api::FaceAttributes;
use std::{borrow::Cow, sync::Arc};

pub(super) const MAX_CORNERS: usize = 512;
pub(super) const MAX_HOLES: usize = 32;
const EPS: f64 = 1e-12;

/// A live host may store vertices in an order different from its edge stream.
/// Only measured profiles need the host-to-first-use permutation.
pub(super) struct Input {
    pub mesh: Mesh,
    pub vertices: Option<Vec<u16>>,
}

/// Both prism builders retain the flat point array as their bottom half. The
/// directed edge streams, however, can differ on both sides of an extrusion.
/// Compose host -> first use -> local index -> first use without matching by
/// position. The equality check verifies the construction, never selects a point.
pub(super) fn extrude(
    mesh: &mut Mesh,
    height: f64,
    reverse: bool,
    compact: bool,
    transfer: Option<&mut Arc<Vec<u16>>>,
    bytes: &mut usize,
) -> Result<super::attributes::Topics> {
    use super::attributes::{charge, check, Topics};
    let before = (transfer.is_some() || mesh.attributes().is_some()).then(|| mesh.clone());
    if compact {
        *mesh = mesh.existing_profile(before.is_some());
    }
    mesh.extrude(height)?;
    let Some(before) = before else {
        return Ok(Topics::default());
    };
    let flat = before.wire();
    let raised = mesh.wire();
    let n = flat.points.len();
    let invalid =
        || formo_api::Failure::new("protected_mesh", "Cannot verify the profile base vertices.");
    if n > MAX_CORNERS
        || raised.points.len() != n * 2
        || raised.points[..n]
            .iter()
            .zip(&flat.points)
            .any(|(a, b)| a.map(f64::to_bits) != b.map(f64::to_bits))
    {
        return Err(invalid());
    }
    if let Some(map) = transfer {
        if map.len() != n {
            return Err(invalid());
        }
        let incoming = first_use(&flat).ok_or_else(invalid)?;
        let outgoing = first_use(&raised).ok_or_else(invalid)?;
        let mut ranks = vec![0; n * 2];
        for (ordinal, point) in outgoing.into_iter().enumerate() {
            ranks[point] = ordinal as u16;
        }
        for idx in Arc::make_mut(map) {
            let local = *incoming.get(usize::from(*idx)).ok_or_else(invalid)?;
            *idx = ranks[local];
        }
    }
    let Some(table) = before.attributes() else {
        return Ok(Topics::default());
    };
    let next = raised_attributes(table, &flat, &raised, reverse)?;
    charge(bytes, check(&next, raised.edges.len(), raised.faces.len())?)?;
    let topics = Topics::between(Some(table), &next);
    mesh.set_attributes(next);
    Ok(topics)
}

/// Transfer sparse stamps from one verified profile to its prism. The
/// cuboid template numbers its caps and edges differently from WireMesh::prism.
fn raised_attributes(
    table: &formo_api::MeshAttributes,
    flat: &WireMesh,
    raised: &WireMesh,
    reverse: bool,
) -> Result<formo_api::MeshAttributes> {
    use super::explicit::pair;
    use formo_api::MeshAttributes;
    let n = flat.points.len();
    let mut result = MeshAttributes::default();
    if !table.edges.is_empty() {
        // The unchanged base vertices have already been proved by index.
        // Do not copy a stroke to a new edge on the top or the side.
        let base: std::collections::HashMap<_, _> = raised
            .edges
            .iter()
            .enumerate()
            .filter(|(_, e)| e[0] < n && e[1] < n)
            .map(|(i, &e)| (pair(e), i))
            .collect();
        for row in &table.edges {
            let key = pair(flat.edges[row.edge]);
            let Some(&edge) = base.get(&key) else {
                return fail("protected_mesh", "Cannot locate the original painted edge.");
            };
            let mut next = row.clone();
            next.edge = edge;
            result.edges.push(next);
        }
        result.edges.sort_unstable_by_key(|row| row.edge);
    }
    if let Some(original) = table.faces.first() {
        for (face, ring) in raised.faces.iter().enumerate() {
            let bottom = ring.iter().all(|&i| i < n);
            if bottom || ring.iter().all(|&i| i >= n) {
                let mut next = original.clone();
                next.face = face;
                if bottom && !reverse {
                    flip_base_paint(&mut next);
                }
                result.faces.push(next);
            } else if let Some(side) = wall_paint(original, face) {
                result.faces.push(side);
            }
        }
    }
    Ok(result)
}

/// Turning the base outward trades independently painted sides. A single
/// front paint or a mirrored back follows the front.
pub(super) fn flip_base_paint(base: &mut FaceAttributes) {
    if base.back_material.is_some() {
        std::mem::swap(&mut base.material, &mut base.back_material);
    }
}

pub(super) fn wall_paint(source: &FaceAttributes, face: usize) -> Option<FaceAttributes> {
    Some(FaceAttributes {
        face,
        material: Some(source.material.clone()?),
        ..Default::default()
    })
}

pub(super) fn first_use(wire: &WireMesh) -> Option<Vec<usize>> {
    let uses: Vec<_> = wire.edges.iter().flatten().map(|&i| i as i64).collect();
    let n = wire.points.len();
    let (first, _) = crate::index_order::first_rows(&uses, Some(n)).ok()?;
    (first.len() == n).then(|| {
        first
            .into_iter()
            .map(|i| uses[i as usize] as usize)
            .collect()
    })
}

fn twice_area([x, y]: XY, b: XY, c: XY) -> f64 {
    (b[0] - x) * (c[1] - y) - (b[1] - y) * (c[0] - x)
}

// Order only the candidate indices. Original corner order drives area,
// orientation, face identities and all subsequent topology.
fn self_contact(ring: &[XY], before: usize) -> bool {
    let n = ring.len();
    let end = |i: usize| ring[(i + 1) % n];
    let mut spans: Vec<_> = ring
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let x = end(i)[0];
            (p[0].min(x), p[0].max(x), i)
        })
        .collect();
    spans.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    for (index, &(_, right, i)) in spans.iter().enumerate() {
        for &(left, _, j) in &spans[index + 1..] {
            // Keep a full weld cell of padding before the exact predicate.
            if left > right + 1e-4 {
                break;
            }
            if i.min(j) >= before || i.abs_diff(j) == 1 || i.abs_diff(j) == n - 1 {
                continue;
            }
            if planar::segments_meet([ring[i], end(i)], [ring[j], end(j)], EPS) {
                return true;
            }
        }
    }
    false
}

fn normalize(ring: &mut Vec<XY>, outer: bool, scale: f64) -> Result<f64> {
    if ring.len() > 1 && ring.last() == ring.first() {
        ring.pop();
    }
    let n = ring.len();
    if n < 3 {
        return fail(
            "polygon",
            "Every ring needs at least three distinct vertices.",
        );
    }
    for [x, y] in ring.iter_mut() {
        *x = coordinate(*x * scale)?;
        *y = coordinate(*y * scale)?;
    }
    let area = checked_area(ring)?;
    if (area > 0.) != outer {
        ring[1..].reverse();
    }
    Ok(if outer { area.abs() } else { -area.abs() })
}

/// Shared by horizontal profiles and projections of arbitrary planar faces.
/// Keep the sign and the authored corner order for explicit topology.
pub(super) fn checked_area(ring: &[XY]) -> Result<f64> {
    let n = ring.len();
    let mut area = 0.;
    let mut fold = n;
    for i in 0..n {
        let (a, b, c) = (ring[i], ring[(i + 1) % n], ring[(i + 2) % n]);
        // Forward collinear corners carry a user edge split. Only a
        // reversal along the adjacent segment is an overlap.
        if planar::orientation(a, b, c, EPS) == 0
            && (b[0] - a[0]) * (c[0] - b[0]) + (b[1] - a[1]) * (c[1] - b[1]) <= 0.
        {
            fold = i;
            break;
        }
        area += twice_area(ring[0], a, b);
    }
    // Preserve the diagnostic at the first offending edge in authored
    // order, even if the sweep visits that edge last.
    if self_contact(ring, fold) {
        return fail("polygon", "An outline crosses or touches itself.");
    }
    if fold != n {
        return fail(
            "polygon",
            "A ring doubles back or collapses at model precision.",
        );
    }
    if area.abs() <= EPS {
        return fail("polygon", "A ring has no usable area.");
    }
    Ok(area)
}

pub(super) fn check_hole(vertices: &[XY], earlier: &[Vec<XY>], h: &[XY]) -> Result<()> {
    // After contact has been ruled out a single point determines containment.
    let inside = |ring: &[XY], p| planar::inside::<formo_api::Failure>(ring, p, |_, _| Ok(false));
    if planar::outlines_meet(vertices, h, EPS) || !inside(vertices, h[0])? {
        return fail("polygon", "Each hole must lie strictly inside the outline.");
    }
    for other in earlier {
        if planar::outlines_meet(other, h, EPS) || inside(other, h[0])? || inside(h, other[0])? {
            return fail("polygon", "Holes cannot intersect, touch or nest.");
        }
    }
    Ok(())
}

pub(super) fn build(
    mut vertices: Vec<XY>,
    mut holes: Vec<Vec<XY>>,
    scale: f64,
) -> Result<WireMesh> {
    let count = vertices.len() + holes.iter().map(Vec::len).sum::<usize>();
    if holes.len() > MAX_HOLES || count > MAX_CORNERS {
        return fail(
            "limit",
            "Use at most 512 input corners and 32 holes in a polygon.",
        );
    }
    let mut area = normalize(&mut vertices, true, scale)?;
    for i in 0..holes.len() {
        let (earlier, tail) = holes.split_at_mut(i);
        let h = &mut tail[0];
        area += normalize(h, false, scale)?;
        check_hole(&vertices, earlier, h)?;
    }

    let mut points = Vec::with_capacity(count);
    let mut edges = Vec::with_capacity(count);
    let mut rings = Vec::with_capacity(1 + holes.len());
    for ring in std::iter::once(&vertices).chain(&holes) {
        let start = points.len();
        for &[x, y] in ring {
            let i = points.len();
            points.push([x, y, 0.]);
            edges.push([
                i,
                if i + 1 == start + ring.len() {
                    start
                } else {
                    i + 1
                },
            ]);
        }
        rings.push((start..points.len()).collect::<Vec<_>>());
    }

    let bounds = WireMesh::bounds_of(&points);
    if welds(&points, bounds) {
        return fail(
            "size",
            "Separate polygon vertices beyond the weld tolerance.",
        );
    }

    let mut pieces = Vec::new();
    if !holes.is_empty() {
        let indices: Vec<_> = (0..points.len() as u32).collect();
        let loops: Vec<_> = rings
            .iter()
            .map(|r| &indices[r[0]..r[0] + r.len()])
            .collect();
        pieces = triangulate(&points, &loops, area, false).ok_or_else(|| {
            formo_api::Failure::new(
                "polygon",
                "Cannot preserve every profile boundary in the surface projection.",
            )
        })?;
    }
    let outer = rings.remove(0);
    Ok(WireMesh {
        bounds,
        points,
        edges: Cow::Owned(edges),
        faces: Cow::Owned(vec![outer]),
        holes: if rings.is_empty() {
            vec![]
        } else {
            vec![rings]
        },
        pieces,
        cylinder: None,
        radial: None,
        edge_roles: Vec::new(),
        explicit: None,
        projections: Default::default(),
    })
}

/// Earcut's hole bridges can run along other rim edges when several
/// holes line up. A second projection turns the clipping axes by 45°.
/// Neither projection changes a stored vertex, ring index or split.
pub(super) fn triangulate(
    points: &[[f64; 3]],
    rings: &[&[u32]],
    signed_area: f64,
    diagonal_only: bool,
) -> Option<Vec<[u32; 3]>> {
    let mut corners = Vec::new();
    let mut starts = Vec::new();
    for &ring in rings {
        if !corners.is_empty() {
            starts.push(corners.len());
        }
        corners.extend_from_slice(ring);
    }
    let [u, v, z] = points[corners[0] as usize];
    let sign = signed_area.signum();
    let mut projection = Vec::with_capacity(corners.len());
    for &i in &corners {
        let [x, y, w] = points[i as usize];
        if w != z {
            return None;
        }
        projection.push((x - u, sign * (y - v)));
    }
    for diagonal in [false, true] {
        if !diagonal && diagonal_only {
            continue;
        }
        if diagonal {
            for (x, y) in &mut projection {
                (*x, *y) = (*x - *y, *x + *y);
            }
        }
        let triangles = crate::earcut::earcut(&projection, &starts);
        if triangles.len() + 2 != corners.len() + 2 * starts.len() {
            continue;
        }
        let pieces: Vec<_> = triangles
            .into_iter()
            .map(|t| t.map(|i| corners[i]))
            .collect();
        let mut sum = 0.;
        let valid = pieces.iter().all(|tri| {
            let [a, b, c] = tri.map(|i| {
                let [x, y, _] = points[i as usize];
                [x, y]
            });
            let area = twice_area(a, b, c);
            sum += area;
            sign * area > 0.
        });
        if valid
            && (sum - signed_area).abs() <= EPS.max(signed_area.abs() * 1e-10)
            && intact(rings, &pieces)
        {
            return Some(pieces);
        }
    }
    None
}

/// Only reconsider an incomplete horizontal live projection. All successful
/// workbench projections retain their existing triangle order.
#[cfg(feature = "python")]
pub(super) fn recover_xy(points: &[[f64; 3]], rings: &[&[u32]]) -> Option<Vec<[u32; 3]>> {
    if rings.len() > MAX_HOLES + 1 || rings.iter().map(|r| r.len()).sum::<usize>() > MAX_CORNERS {
        return None;
    }
    let signed_area = |ring: &[u32]| {
        let point = |i: u32| {
            let [x, y, _] = points[i as usize];
            [x, y]
        };
        let a = point(ring[0]);
        ring[1..]
            .windows(2)
            .map(|e| twice_area(a, point(e[0]), point(e[1])))
            .sum::<f64>()
    };
    let outer = signed_area(rings[0]);
    let net = outer.abs() - rings[1..].iter().map(|r| signed_area(r).abs()).sum::<f64>();
    if net <= EPS {
        return None;
    }
    triangulate(points, rings, net.copysign(outer), true)
}

/// Identify one outside boundary and any enclosed loops without renumbering
/// the source graph. Both profile builders validate the actual containment.
pub(super) fn traced_rings(
    points: &[[f64; 3]],
    edges: &[[usize; 2]],
    xy: bool,
) -> Result<Vec<Vec<usize>>> {
    if edges.len() > MAX_CORNERS || points.len() > MAX_CORNERS {
        return fail("limit", "Fill at most 512 corners and 32 holes.");
    }
    let ends: Vec<_> = edges.iter().map(|pair| pair.map(|i| i as i64)).collect();
    let mut rings: Vec<Vec<_>> = crate::contours::trace_plan(&ends)
        .into_iter()
        .map(|ring| ring.into_iter().map(|i| i as usize).collect())
        .collect();
    if rings.is_empty() || points.len() != edges.len() {
        return fail(
            "open_wire",
            "Every vertex must connect exactly two distinct edges.",
        );
    }
    // The first loop may be a hole. Use one common projection for every
    // area. A non-coplanar set cannot pass the final explicit face builder.
    let axis = if xy {
        2
    } else {
        super::explicit::plane(points, &rings[0])?.2
    };
    let p = |v| super::explicit::project(points[v], axis);
    let area = |r: &[usize]| {
        r[1..]
            .windows(2)
            .map(|ab| twice_area(p(r[0]), p(ab[0]), p(ab[1])))
            .sum::<f64>()
    };
    let (outer, signed) = rings
        .iter()
        .enumerate()
        .map(|(i, r)| (i, area(r)))
        .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
        .unwrap();
    let shell = rings.remove(outer);
    if !xy {
        for ring in &mut rings {
            if area(ring).signum() == signed.signum() {
                ring[1..].reverse();
            }
        }
    }
    rings.insert(0, shell);
    Ok(rings)
}

pub(super) fn fill(source: &WireMesh) -> Result<WireMesh> {
    if !source.faces.is_empty() || source.points.iter().any(|p| p[2] != 0.) {
        return fail("not_wire", "Choose a wire group in its local XY plane.");
    }
    let mut rings = traced_rings(&source.points, &source.edges, true)?
        .into_iter()
        .map(|ring| {
            ring.into_iter()
                .map(|i| {
                    let [x, y, _] = source.points[i];
                    [x, y]
                })
                .collect()
        });
    let shell = rings.next().expect("nonempty wire");
    let mut mesh = build(shell, rings.collect(), 1.)?;
    use super::linework::key;
    let ids: std::collections::HashMap<_, _> = mesh
        .points
        .iter()
        .enumerate()
        .map(|(i, &p)| (key(p), i))
        .collect();
    let remap: Vec<_> = source
        .points
        .iter()
        .map(|&p| ids.get(&key(p)).copied())
        .collect::<Option<_>>()
        .ok_or_else(|| formo_api::Failure::new("geometry", "Missing original boundary vertex."))?;
    // The XY construction cannot carry the sign of the original plane
    // coordinate. The bijection above has proven every corresponding corner.
    for (&i, p) in remap.iter().zip(&source.points) {
        mesh.points[i][2] = p[2];
    }
    mesh.edges = Cow::Owned(
        source
            .edges
            .iter()
            .map(|pair| pair.map(|i| remap[i]))
            .collect(),
    );
    Ok(mesh)
}
