// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! Placement in paper millimetres. A missing position is distinct from
//! placing a view beside the last one when a full page permits overlap.
use pyo3::prelude::*;

type Rect = (f64, f64, f64, f64);

/// Row-major search. Add each step to keep the same rounding at a seam:
/// computing the nth position by multiplication can move it a pixel.
#[pyfunction]
pub(crate) fn first_sheet_slot(
    page: (f64, f64),
    margin: f64,
    width: f64,
    height: f64,
    gap: f64,
    occupied: Vec<Rect>,
) -> Option<(f64, f64)> {
    let (pw, ph) = page;
    let half = gap / 2.;
    let mut y = margin + gap;
    while y + height <= ph - margin {
        let mut x = margin + gap;
        while x + width <= pw - margin {
            let Some(&(_, _, right, _)) = occupied.iter().find(|&&(a, b, c, d)| {
                !(x + width + half <= a || x - half >= c || y + height + half <= b || y - half >= d)
            }) else {
                return Some((x, y));
            };
            // Until we clear this rectangle's right edge the same frame
            // still blocks every cell on this row, in any frame order.
            loop {
                if x + gap <= x {
                    return None;
                }
                x += gap;
                if x - half >= right || x + width > pw - margin {
                    break;
                }
            }
        }
        if y + gap <= y {
            return None;
        }
        y += gap;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn row_order_half_gap_and_extent() {
        let find = |page, r| first_sheet_slot(page, 0., 10., 10., 10., vec![r]);
        let p = (40., 40.);
        assert_eq!(find(p, (25., 10., 35., 20.)), Some((10., 10.)));
        assert_eq!(find(p, (10., 10., 20., 20.)), Some((30., 10.)));
        assert_eq!(find(p, (10., 10., 40., 20.)), Some((10., 30.)));
        assert_eq!(find((20., 20.), (24.99999, 10., 35., 20.)), None);
        assert_eq!(find((20., 20.), (0., 0., 5., 50.)), Some((10., 10.)));
        assert_eq!(find((20., 20.), (f64::NAN, 0., f64::NAN, 50.)), None);
    }
}
