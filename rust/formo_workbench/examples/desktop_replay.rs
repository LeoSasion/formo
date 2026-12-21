// SPDX-License-Identifier: GPL-3.0-or-later
//! Run in a new isolated QA folder. No commands or input are sent to any
//! other application or to a pre-existing workbench.
#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    formo_workbench::run_desktop_replay()
}

#[cfg(target_arch = "wasm32")]
fn main() {}
