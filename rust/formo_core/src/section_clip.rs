// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! Clipping shared by the native viewport and the Qt array bridge.
use crate::segment::crossing;
type Point = [f64; 3];
pub(crate) const EPS: f64 = 1e-9;
pub(crate) fn distance([x, y, z]: Point, [nx, ny, nz, offset]: [f64; 4]) -> f64 {
    x * nx + y * ny + z * nz - offset
}

// A tolerance-classified endpoint can be just outside the mathematical
// plane. Extrapolating a near-parallel edge would invent a distant point.
pub(crate) fn boundary(a: Point, b: Point, da: f64, db: f64) -> Point {
    if da > 0. && db > 0. {
        if da < db {
            a
        } else {
            b
        }
    } else {
        crossing(a, b, da, db)
    }
}

#[cfg(test)]
#[test]
fn tolerance_never_extends_a_nearly_parallel_edge() {
    let edges = [[0., 0., EPS, 1., 0., EPS * 1.001]];
    let clipped = clip_edge_chunk(&edges, 0, &[[0., 0., 1., 0.]]);
    assert_eq!(clipped.flat, [0., 0., EPS, 0., 0., EPS]);
}

#[derive(Default)]
pub(crate) struct ClipRows {
    pub(crate) flat: Vec<f64>,
    pub(crate) rows: Vec<usize>,
}

impl ClipRows {
    fn clear(&mut self) {
        self.flat.clear();
        self.rows.clear();
    }

    #[cfg(feature = "python")]
    pub(crate) fn append(&mut self, mut other: Self) {
        self.flat.append(&mut other.flat);
        self.rows.append(&mut other.rows);
    }
}
// Each vertex is hidden on a prefix of the nondecreasing levels.
// A triangle crosses exactly where some, but not all, vertices are hidden.
pub(crate) fn crossed_heights(row: &[f64; 9], levels: &[f64]) -> std::ops::Range<usize> {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for p in row.as_chunks::<3>().0 {
        // Non-finite x/y make the normal's dot product NaN. A NaN
        // distance never passes the strict 'hidden' test.
        let z = distance(*p, [0., 0., 1., 0.]);
        let z = if z.is_nan() { f64::NEG_INFINITY } else { z };
        lo = lo.min(z);
        hi = hi.max(z);
    }
    let first = levels.partition_point(|&h| lo - h > EPS);
    let end = first + levels[first..].partition_point(|&h| hi - h > EPS);
    first..end
}

pub(crate) fn clip_triangles<'a>(
    triangles: impl Iterator<Item = (usize, &'a [f64; 9])>,
    plane: [f64; 4],
    chords_only: bool,
    kept: &mut ClipRows,
    chords: &mut ClipRows,
) {
    for (row, triangle) in triangles {
        let points = triangle.as_chunks::<3>().0;
        let d = std::array::from_fn::<_, 3, _>(|i| distance(points[i], plane));
        let hidden = d.map(|depth| depth > EPS);
        match hidden {
            [false, false, false] => {
                if !chords_only {
                    kept.flat.extend_from_slice(triangle);
                    kept.rows.push(row);
                }
                continue;
            }
            [true, true, true] => continue,
            _ => {}
        }

        // A triangle clipped by one plane has at most four vertices.
        let mut polygon = [[0.0; 3]; 4];
        let mut n = 0;
        for i in 0..3 {
            let j = (i + 1) % 3;
            if !chords_only && d[i] <= EPS {
                polygon[n] = points[i];
                n += 1;
            }
            if hidden[i] != hidden[j] {
                let p = boundary(points[i], points[j], d[i], d[j]);
                chords.flat.extend(p);
                if !chords_only {
                    polygon[n] = p;
                    n += 1;
                }
            }
        }
        chords.rows.push(row);
        for i in 1..n.saturating_sub(1) {
            kept.flat.extend(polygon[0]);
            kept.flat.extend(polygon[i]);
            kept.flat.extend(polygon[i + 1]);
            kept.rows.push(row);
        }
    }
}

pub(crate) fn clip_triangle_chunk(
    triangles: &[[f64; 9]],
    start: usize,
    first: [f64; 4],
    rest: &[[f64; 4]],
) -> (ClipRows, Vec<ClipRows>) {
    let mut kept = ClipRows::default();
    let mut spare = ClipRows::default();
    let mut chords = Vec::with_capacity(rest.len() + 1);
    let mut cut = ClipRows::default();
    clip_triangles((start..).zip(triangles), first, false, &mut kept, &mut cut);
    chords.push(cut);
    for &plane in rest {
        let mut cut = ClipRows::default();
        spare.clear();
        let input = kept.rows.iter().copied().zip(kept.flat.as_chunks::<9>().0);
        clip_triangles(input, plane, false, &mut spare, &mut cut);
        chords.push(cut);
        std::mem::swap(&mut kept, &mut spare);
    }
    (kept, chords)
}

pub(crate) fn clip_edge_chunk(edges: &[[f64; 6]], start: usize, planes: &[[f64; 4]]) -> ClipRows {
    let mut kept = ClipRows::default();
    'edges: for (row, &[ax, ay, az, bx, by, bz]) in (start..).zip(edges) {
        let (mut a, mut b) = ([ax, ay, az], [bx, by, bz]);
        for &plane in planes {
            let (da, db) = (distance(a, plane), distance(b, plane));
            if da > EPS && db > EPS {
                continue 'edges;
            }
            if da <= EPS && db <= EPS {
                continue;
            }
            let p = boundary(a, b, da, db);
            if da <= EPS {
                b = p;
            } else {
                a = p;
            }
        }
        kept.flat.extend(a);
        kept.flat.extend(b);
        kept.rows.push(row);
    }
    kept
}
