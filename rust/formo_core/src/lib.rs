// SPDX-License-Identifier: GPL-3.0-or-later
//! FORMO modeling kernel. The host-independent engine runs without CPython.
//! The workbench extension exposes this same code alongside its existing kernels.

mod contours;
mod dimension_layout;
mod drawing_vector;
mod earcut;
pub mod ifc_ids;
mod index_order;
mod intervals;
mod jsondoc;
pub mod model;
mod paint;
mod planar;
mod ray_triangle;
mod segment;
mod skin;
mod triangulation;
mod weld_cell;

/// Redistributable notices for this kernel and the native modeling tools.
pub const OPEN_SOURCE_NOTICES: &str = concat!(
    include_str!("../../THIRD_PARTY.txt"),
    "\n",
    include_str!("../../../LICENSE")
);

fn include_position<T: Copy + PartialOrd>([lo, hi]: &mut [[T; 3]; 2], p: [T; 3]) {
    for k in 0..3 {
        if p[k] < lo[k] {
            lo[k] = p[k];
        }
        if p[k] > hi[k] {
            hi[k] = p[k];
        }
    }
}

#[cfg(feature = "python")]
include!("python.rs");
