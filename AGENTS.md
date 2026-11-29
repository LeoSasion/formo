# FORMO development rules

- Rust is a required runtime dependency throughout FORMO. Build and package `rust/formo_core` for development, CI, and releases.
- When a Rust implementation passes geometry, edit-history, and performance checks, replace the superseded algorithm. Keep one production path and add no Python-only fallback or engine switch for the migrated operation.
- Offer a preference only when users have a meaningful trade-off between behavior and performance. Apply behavior-preserving speedups by default.
