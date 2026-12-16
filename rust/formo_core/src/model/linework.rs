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

pub(super) fn build(
    mut points: Vec<Point>,
    edges: Option<Vec<[usize; 2]>>,
    scale: f64,
) -> Result<WireMesh> {
    if !(2..=MAX_ITEMS).contains(&points.len()) {
        return fail("linework", "Supply 2 to 8192 local points.");
    }
    let mut edges = if let Some(edges) = edges {
        edges
    } else {
        // Only a literal repeated first point closes an implicit path.
        let closed = points.first() == points.last();
        if closed {
            points.pop();
        }
        let n = points.len();
        let mut path: Vec<_> = (1..n).map(|i| [i - 1, i]).collect();
        if closed {
            path.push([n - 1, 0]);
        }
        path
    };
    if !(1..=MAX_ITEMS).contains(&edges.len()) {
        return fail("linework", "Supply 1 to 8192 edges.");
    }

    let mut used = HashSet::with_capacity(edges.len());
    let mut ids = vec![usize::MAX; points.len()];
    let mut ordered = Vec::with_capacity(points.len());
    for (index, pair) in edges.iter_mut().enumerate() {
        let [a, b] = *pair;
        if a == b || a >= points.len() || b >= points.len() || !used.insert([a.min(b), a.max(b)]) {
            let mut error = formo_api::Failure::new(
                "edge",
                "Use two different point indices per edge, without duplicate edges.",
            );
            error.item = Some(index);
            return Err(error);
        }
        for end in pair {
            let slot = &mut ids[*end];
            if *slot == usize::MAX {
                *slot = ordered.len();
                ordered.push(point(points[*end].map(|x| x * scale))?);
            }
            *end = *slot;
        }
    }
    if ordered.len() != points.len() {
        return fail("linework", "Every point must belong to at least one edge.");
    }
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
        holes: Vec::new(),
        pieces: Vec::new(),
        edge_roles: Vec::new(),
    })
}
