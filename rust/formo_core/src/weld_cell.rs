// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! Shared FORMO vertex grid, using round-to-even after float32 storage.
pub(crate) type Cell = (i64, i64, i64);

pub(crate) fn cell(point: &[f32; 3], scale: f64) -> Cell {
    point
        .map(|x| (f64::from(x) * scale).round_ties_even() as i64)
        .into()
}
