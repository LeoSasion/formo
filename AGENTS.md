# FORMO development rules

## Open-source reuse for Rust

- Before adding or migrating a calculation, check `formo_core` and the [Rust 开源技术复用目录](docs/rust-open-source-reuse.md). Prefer existing code that passes correctness, performance, maintainability and license review. Record any gaps and trade-offs before implementing a specialized algorithm. Update the catalog when adopting or retiring a dependency.
- Route production modeling through `formo_core`. Keep one authoritative document per session and one implementation per operation. Share the same versioned commands and transactions across the workbench, Rust plugins, CLI and MCP. Avoid duplicate kernels, data, computation and whole-model round trips.
- Preserve documented model behavior, precision, file data, resource references, transactions and undo/redo. Python plugin APIs, monkey patches and unofficial overrides are outside the compatibility target. Keep real dependencies working during the transition. The Python host still requires the compiled extension. Native Rust hosts link the same kernel directly.
- For repeated performance trials report the fastest valid whole sample in each matched series. Preserve all samples including errors and exclusions. Never combine minima of separate stages into a claimed end-to-end time.

- Run interactive FORMO tests one client at a time. Before launching, close previous test windows and Web tabs and stop stale test servers. Finish and close the current client before switching between Qt, Rust desktop, and Web. Close test instances when finished unless the user asks to keep one open.

- The Python host requires the compiled `formo_core` extension. Build and install it from `rust/formo_core` for development and CI, and package it with Python-hosted releases. Native hosts link the same crate directly. The Rust toolchain is a build dependency.
- When a Rust implementation passes geometry, edit-history, and performance checks, replace the superseded algorithm. Keep one production path and add no Python-only fallback or engine switch for the migrated operation.
- Offer a preference only when users have a meaningful trade-off between behavior and performance. Apply behavior-preserving speedups by default.
- Keep each verified implementation whose results match and whose elapsed time matches or improves on the previous accepted version.
- For each feature, use only the latest valid optimization round. Let T0 and T1 be the fastest valid whole times for the last accepted and newly accepted versions in matched series with equal trial counts. Compute savings as `100 × (T0 − T1) / T0` for T0 greater than zero. A rejected candidate leaves T1 equal to T0. Never accumulate gains across rounds.
- If savings are below 15%, keep the latest accepted version and move on to the next feature immediately, even after the first round. Exactly 15% does not trigger this stop. The threshold governs further tuning only. Complete correctness fixes, migration acceptance and requested verification independently.
