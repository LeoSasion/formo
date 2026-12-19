// SPDX-License-Identifier: GPL-3.0-or-later
// Compile the exact same declaration list for Cargo's native build host.
#[path = "src/lib.rs"]
mod inspector;

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=src");
    formo_plugin_api::build_recipe_manifest(inspector::handle)
}
