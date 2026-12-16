// SPDX-License-Identifier: GPL-3.0-or-later
//! FORMO modeling kernel. The host-independent engine runs without CPython.
//! The workbench extension exposes this same code alongside its existing kernels.

mod contours;
mod earcut;
mod index_order;
mod jsondoc;
mod planar;
mod ray_triangle;
mod segment;
mod triangulation;
mod weld_cell;
pub mod model;

/// Redistributable notices for this kernel and the native modeling tools.
pub const OPEN_SOURCE_NOTICES: &str = concat!(
    include_str!("../../THIRD_PARTY.txt"),
    "\n",
    include_str!("../../../LICENSE")
);

#[cfg(feature = "python")]
include!("python.rs");
