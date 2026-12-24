// SPDX-License-Identifier: GPL-3.0-or-later
//! CLI startup errors. All validation, dispatch and grants live in the host.
use formo_plugin_host::Registry;
use std::path::PathBuf;

pub fn load(paths: &[PathBuf]) -> Result<Registry, &'static str> {
    Registry::load(paths).map_err(|error| match error.code.as_str() {
        "plugin_conflict" => "Duplicate plugin ID or fully qualified command name.",
        "plugin_version" => "Rebuild the WASM plugin for ABI v3 and model protocol v1.",
        "plugin_schema" => "Check the plugin's offline Draft 2020-12 schemas and local references.",
        "limit" => "Plugin registry limit exceeded. See formo --help.",
        "plugin_budget" => {
            "WASM plugin exceeded the execution budget while describing its commands."
        }
        _ => "Cannot load this WASM plugin.",
    })
}
