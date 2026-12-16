// SPDX-License-Identifier: GPL-3.0-or-later
//! Editable horizontal profiles. Outer and inner rings are authoritative.
//! Derive a checked triangulation only for consumers needing a surface.
use super::{
    analysis::intact,
    fail,
    geometry::{coordinate, WireMesh},
    Result,
};
use crate::{
    planar::{self, XY},
    weld_cell::cell,
};
use std::borrow::Cow;

pub(super) const MAX_CORNERS: usize = 512;
pub(super) const MAX_HOLES: usize = 32;
const EPS: f64 = 1e-12;

fn twice_area([x, y]: XY, b: XY, c: XY) -> f64 {
    (b[0] - x) * (c[1] - y) - (b[1] - y) * (c[0] - x)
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
    let mut area = 0.;
    for i in 0..n {
        let (a, b, c) = (ring[i], ring[(i + 1) % n], ring[(i + 2) % n]);
        // Forward collinear corners carry a user edge split. Only a
        // reversal along the adjacent segment is an overlap.
        if planar::orientation(a, b, c, EPS) == 0
            && (b[0] - a[0]) * (c[0] - b[0]) + (b[1] - a[1]) * (c[1] - b[1]) <= 0.
        {
            return fail(
                "polygon",
                "A ring doubles back or collapses at model precision.",
            );
        }
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            if planar::segments_meet([a, b], [ring[j], ring[(j + 1) % n]], EPS) {
                return fail("polygon", "An outline crosses or touches itself.");
            }
        }
        area += twice_area(ring[0], a, b);
    }
    if area.abs() <= EPS {
        return fail("polygon", "A ring has no usable area.");
    }
    if (area > 0.) != outer {
        ring[1..].reverse();
    }
    Ok(if outer { area.abs() } else { -area.abs() })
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
    // Edges have already been checked for contact, so the ring test
    // cannot hit a boundary. A single point determines containment.
    let inside = |ring: &[XY], p| planar::inside::<formo_api::Failure>(ring, p, |_, _| Ok(false));
    for i in 0..holes.len() {
        let (earlier, tail) = holes.split_at_mut(i);
        let h = &mut tail[0];
        area += normalize(h, false, scale)?;
        if planar::outlines_meet(&vertices, h, EPS) || !inside(&vertices, h[0])? {
            return fail("polygon", "Each hole must lie strictly inside the outline.");
        }
        for other in earlier {
            if planar::outlines_meet(other, h, EPS) || inside(other, h[0])? || inside(h, other[0])?
            {
                return fail("polygon", "Holes cannot intersect, touch or nest.");
            }
        }
    }

    let mut points = Vec::with_capacity(count);
    let mut edges = Vec::with_capacity(count);
    let mut rings = Vec::with_capacity(1 + holes.len());
    let mut grid = Vec::with_capacity(count);
    for ring in std::iter::once(&vertices).chain(&holes) {
        let start = points.len();
        for &[x, y] in ring {
            // The live graph first checks the rounded cell, then checks
            // its neighbours for an actual weld within 0.1 mm.
            let key = cell(&[x as f32, y as f32, 0.], 1e4);
            for (p, &other) in points.iter().zip(&grid) {
                let [u, v, _]: [f64; 3] = *p;
                let (dx, dy) = ((x - u) as f32, (y - v) as f32);
                if key == other || f64::from(dx * dx + dy * dy) <= 1e-8 {
                    return fail(
                        "size",
                        "Separate polygon vertices beyond the weld tolerance.",
                    );
                }
            }
            grid.push(key);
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
        edge_roles: Vec::new(),
    })
}

/// Earcut's hole bridges can run along other rim edges when several
/// holes line up. A second projection turns the clipping axes by 45°.
/// Neither projection changes a stored vertex, ring index or split.
fn triangulate(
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
