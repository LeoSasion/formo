// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! Shared FORMO vertex grid, using round-to-even after float32 storage.
pub(crate) type Cell = (i64, i64, i64);

pub(crate) fn cell<T: Copy + Into<f64>>(point: &[T; 3], scale: f64) -> Cell {
    point
        .map(|x| (x.into() * scale).round_ties_even() as i64)
        .into()
}

/// Refuse separate vertices the live graph could weld. Inputs are finite,
/// stored float32 positions widened to f64. Sweep the longest axis so a
/// vertical path uses the same bounded neighbourhood as a horizontal one.
pub(crate) fn welds(points: &[[f64; 3]], [lo, hi]: [[f64; 3]; 2]) -> bool {
    let mut axis = 0;
    for i in 1..3 {
        if hi[i] - lo[i] > hi[axis] - lo[axis] {
            axis = i;
        }
    }
    let mut grid: Vec<_> = points
        .iter()
        .enumerate()
        .map(|(i, &p)| {
            let key: [i64; 3] = cell(&p.map(|v| v as f32), 1e4).into();
            (key, i)
        })
        .collect();
    grid.sort_unstable_by_key(|(key, _)| key[axis]);
    for (index, &(key, i)) in grid.iter().enumerate() {
        let [x, y, z] = points[i];
        for &(other, j) in &grid[index + 1..] {
            // Include a second cell for ties on either rounding boundary.
            if other[axis] - key[axis] > 2 {
                break;
            }
            let [u, v, w] = points[j];
            let (dx, dy, dz) = ((x - u) as f32, (y - v) as f32, (z - w) as f32);
            if key == other || f64::from(dx * dx + dy * dy + dz * dz) <= 1e-8 {
                return true;
            }
        }
    }
    false
}
