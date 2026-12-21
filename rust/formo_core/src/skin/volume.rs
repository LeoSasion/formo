// SPDX-License-Identifier: GPL-3.0-or-later
//! Signed tetrahedral sum shared by native topology and Python-hosted shells.
#[derive(Default)]
pub(crate) struct SignedVolume {
    first: Option<[f64; 3]>,
    pub(crate) total: f64,
}

impl SignedVolume {
    pub(crate) fn push(&mut self, triangle: [[f64; 3]; 3]) {
        // Subtract the very first triangle's corner in double precision.
        // Dividing each term before summing also affects low bits far from 0.
        let [x, y, z] = *self.first.get_or_insert(triangle[0]);
        let [[ax, ay, az], [bx, by, bz], [cx, cy, cz]] =
            triangle.map(|[a, b, c]| [a - x, b - y, c - z]);
        self.total +=
            (ax * (by * cz - bz * cy) - ay * (bx * cz - bz * cx) + az * (bx * cy - by * cx)) / 6.0;
    }
}
