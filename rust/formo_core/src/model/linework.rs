// SPDX-License-Identifier: GPL-3.0-or-later
//! An editable graph of unadorned loose edges. FM stores endpoint pairs
//! rather than an independent vertex table. Keep first-use vertex order.
use super::{
    fail,
    geometry::{point, Point, WireMesh},
    Result,
};
use crate::weld_cell::welds;
use std::{borrow::Cow, collections::HashSet};

pub(super) const MAX_ITEMS: usize = 8192;

/// Exact endpoint equality including the two representations of zero.
pub(super) fn key(p: Point) -> [u64; 3] {
    p.map(|v| if v == 0. { 0 } else { v.to_bits() })
}

pub(super) fn build(
    points: Vec<Point>,
    edges: Option<Vec<[usize; 2]>>,
    scale: f64,
) -> Result<WireMesh> {
    ordered(points, edges, scale, &mut Vec::new())
}

/// With indexed input, return the input-to-FM vertex permutation as well.
pub(super) fn ordered(
    mut points: Vec<Point>,
    edges: Option<Vec<[usize; 2]>>,
    scale: f64,
    ids: &mut Vec<u16>,
) -> Result<WireMesh> {
    if !(2..=MAX_ITEMS).contains(&points.len()) {
        return fail("linework", "Supply 2 to 8192 local points.");
    }
    // Implicit paths use every point once in index order. Only closing
    // paths with fewer than 3 unique indices can repeat or collapse an
    // edge. Keep those on the common path for the same item diagnostic.
    let implicit = edges.is_none();
    let edges = if let Some(edges) = edges {
        edges
    } else {
        let closed = points.first() == points.last();
        if closed {
            points.pop();
        }
        let n = points.len();
        let mut path = Vec::with_capacity(n);
        path.extend((1..n).map(|i| [i - 1, i]));
        if closed {
            path.push([n - 1, 0]);
        }
        path
    };
    if !(1..=MAX_ITEMS).contains(&edges.len()) {
        return fail("linework", "Supply 1 to 8192 edges.");
    }

    let (ordered, edges) = if implicit && (points.len() >= 3 || edges.len() < points.len()) {
        for p in &mut points {
            *p = point(p.map(|x| x * scale))?;
        }
        (points, edges)
    } else {
        indexed(&points, edges, scale, ids)?
    };
    let bounds = WireMesh::bounds_of(&ordered);
    if welds(&ordered, bounds) {
        return fail(
            "size",
            "Separate distinct points beyond the weld tolerance. Use one index for a junction.",
        );
    }
    Ok(WireMesh {
        points: ordered,
        bounds,
        edges: Cow::Owned(edges),
        faces: Cow::Borrowed(&[]),
        cylinder: None,
        radial: None,
        holes: Vec::new(),
        pieces: Vec::new(),
        edge_roles: Vec::new(),
        explicit: None,
        projections: Default::default(),
    })
}

fn indexed(
    points: &[Point],
    mut edges: Vec<[usize; 2]>,
    scale: f64,
    ids: &mut Vec<u16>,
) -> Result<(Vec<Point>, Vec<[usize; 2]>)> {
    // Compact pair keys are safe after both bounds checks.
    const _: () = assert!(MAX_ITEMS < u16::MAX as usize);
    let mut used = HashSet::with_capacity(edges.len());
    ids.clear();
    ids.resize(points.len(), u16::MAX);
    let mut ordered = Vec::with_capacity(points.len());
    for (index, pair) in edges.iter_mut().enumerate() {
        let [a, b] = *pair;
        if a == b
            || a >= points.len()
            || b >= points.len()
            || !used.insert([a.min(b) as u16, a.max(b) as u16])
        {
            let mut error = formo_api::Failure::new(
                "edge",
                "Use two different point indices per edge, without duplicate edges.",
            );
            error.item = Some(index);
            return Err(error);
        }
        for end in pair {
            let slot = &mut ids[*end];
            if *slot == u16::MAX {
                *slot = ordered.len() as u16;
                ordered.push(point(points[*end].map(|x| x * scale))?);
            }
            *end = usize::from(*slot);
        }
    }
    if ordered.len() != points.len() {
        return fail("linework", "Every point must belong to at least one edge.");
    }
    Ok((ordered, edges))
}
