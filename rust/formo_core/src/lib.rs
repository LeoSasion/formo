// SPDX-License-Identifier: GPL-3.0-or-later
//! FORMO modeling kernel. The host-independent engine runs without CPython.
//! The workbench extension exposes this same code alongside its existing kernels.

mod jsondoc;
pub mod model;

/// Redistributable notices for this kernel and the native modeling tools.
pub const OPEN_SOURCE_NOTICES: &str = concat!(
    include_str!("../../THIRD_PARTY.txt"),
    "\n",
    include_str!("../../../LICENSE")
);

#[cfg(feature = "python")]
include!("python.rs");
