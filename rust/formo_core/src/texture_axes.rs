// SPDX-License-Identifier: GPL-3.0-or-later
#[cfg(feature = "python")]
use crate::scalar_pow;
#[cfg(not(feature = "python"))]
fn scalar_pow(x: f64, y: f64) -> f64 {
    x.powf(y)
}

type Direction = (f64, f64, f64);
pub(crate) type Axes = (Direction, Direction);
pub(crate) const VERTICAL_TOLERANCE: f64 = 1e-3;

/// .skp projection in Python's binary64 precision, including on export.
pub(crate) fn world_axes([mut nx, mut ny, mut nz]: [f64; 3]) -> Axes {
    let len = scalar_pow(nx * nx + ny * ny + nz * nz, 0.5);
    if len > 1e-30 {
        nx /= len;
        ny /= len;
        nz /= len;
    }
    let (mut xx, mut xy) = (-ny, nx);
    let lx = scalar_pow(xx * xx + xy * xy, 0.5);
    if lx < VERTICAL_TOLERANCE {
        // On an underside, negate X only. This is the measured .skp convention.
        return ((if nz > 0. { 1. } else { -1. }, 0., 0.), (0., 1., 0.));
    }
    xx /= lx;
    xy /= lx;
    ((xx, xy, 0.), (-nz * xy, nz * xx, nx * xy - ny * xx))
}
