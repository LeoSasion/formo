// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
use crate::facegeom::{length, Hypot, V3};

fn point(x: &[f64]) -> V3 {
    V3(x[0] as f32, x[1] as f32, x[2] as f32)
}

struct Triangle {
    index: i64,
    normal: V3,
    sides: [(V3, V3, f64); 3],
}

impl Triangle {
    fn prepare(index: usize, coords: &[f64], h: Hypot) -> Option<Self> {
        let (a, b, c) = (point(coords), point(&coords[3..]), point(&coords[6..]));
        let normal = b.sub(a).cross(c.sub(a), h);
        let nl = f64::from(length(normal, h));
        let edges = [(a, b.sub(a)), (b, c.sub(b)), (c, a.sub(c))];
        let [mut longest, bc, ca] = edges.map(|(_, v)| v.dot(v, h));
        for value in [bc, ca] {
            if value > longest {
                longest = value;
            }
        }
        // A straight border can triangulate into slivers. They cover nothing.
        if nl < 1e-12 || nl < 1e-9 * f64::from(longest) {
            return None;
        }
        let sides = edges.map(|(start, edge)| (start, edge, nl * f64::from(length(edge, h))));
        Some(Self {
            index: index as i64,
            normal,
            sides,
        })
    }

    fn covers(&self, p: V3, h: Hypot) -> bool {
        for &(a, edge, scale) in &self.sides {
            let cross = edge.cross(p.sub(a), h);
            // Qt vector arithmetic is f32. Python divides in f64, in metres.
            if scale > 0.0 && f64::from(cross.dot(self.normal, h)) / scale < -1e-7 {
                return false;
            }
        }
        true
    }
}

/// Preserve input order on shared boundaries and overlapping faces.
pub fn first_hits(triangles: &[f64], probes: &[f64], h: Hypot) -> Vec<i64> {
    let prepared: Vec<_> = triangles
        .as_chunks::<9>()
        .0
        .iter()
        .enumerate()
        .filter_map(|(i, t)| Triangle::prepare(i, t, h))
        .collect();
    let queries = probes.as_chunks::<3>().0;
    let hit = |xyz: &[f64; 3]| {
        let p = point(xyz);
        prepared
            .iter()
            .find(|t| t.covers(p, h))
            .map_or(-1, |t| t.index)
    };
    // Different probes are independent. Search triangles in original order.
    if queries.len().saturating_mul(prepared.len()) >= 1_000_000 {
        use rayon::prelude::*;
        queries.par_iter().map(hit).collect()
    } else {
        queries.iter().map(hit).collect()
    }
}
