// SPDX-License-Identifier: GPL-3.0-or-later
//! Signed paper lengths shared by the editor, file reader and viewport.
pub const MAX_PIECES: usize = 32;

pub fn valid_pieces(pieces: &[f64]) -> bool {
    pieces.len() <= MAX_PIECES
        && pieces.iter().all(|x| x.abs() <= 1000.)
        && pieces.iter().any(|x| *x >= 0.)
        && pieces.iter().any(|x| *x < 0.)
        && pieces.iter().map(|x| x.abs()).sum::<f64>() >= 0.05
        && distinct_boundaries(pieces)
}

// The viewport stores cumulative distances as f32. A gap must advance
// the end of the preceding dash even at the far end of a long pattern.
fn distinct_boundaries(pieces: &[f64]) -> bool {
    let mut end = 0f32;
    drawn_dashes(pieces).into_iter().all(|length| {
        let start = end;
        end += length;
        end > start
    })
}

// Join neighbouring pieces of one kind and move any leading gap to the
// end of the repeat. A dot gets the same minimum ink length as in Qt.
pub fn drawn_dashes(pieces: &[f64]) -> Vec<f32> {
    let mut runs = Vec::<f64>::new();
    let split = pieces.iter().position(|&v| v >= 0.).unwrap_or(0);
    for &v in pieces[split..].iter().chain(&pieces[..split]) {
        if (runs.len() % 2 == 0) == (v >= 0.) {
            runs.push(v.abs());
        } else if let Some(last) = runs.last_mut() {
            *last += v.abs();
        }
    }
    if runs.len() % 2 == 1 {
        runs.push(0.);
    }
    runs.into_iter()
        .enumerate()
        .map(|(i, x)| {
            if i % 2 == 0 {
                x.max(0.25) as f32
            } else {
                x as f32
            }
        })
        .collect()
}
