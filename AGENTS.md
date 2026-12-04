# FORMO development rules

- Run interactive FORMO tests one client at a time. Before launching, close previous test windows and Web tabs and stop stale test servers. Finish and close the current client before switching between Qt, Rust desktop, and Web. Close test instances when finished unless the user asks to keep one open.

- Rust is a required runtime dependency throughout FORMO. Build and package `rust/formo_core` for development, CI, and releases.
- When a Rust implementation passes geometry, edit-history, and performance checks, replace the superseded algorithm. Keep one production path and add no Python-only fallback or engine switch for the migrated operation.
- Offer a preference only when users have a meaningful trade-off between behavior and performance. Apply behavior-preserving speedups by default.
- Keep each verified implementation whose results match and whose elapsed time matches or improves on the previous accepted version.
- For each feature, measure the combined elapsed-time savings across the latest two consecutive optimization rounds. Use the elapsed time before those two rounds as the denominator. When the combined savings fall below 8%, keep the latest verified version and move on to another feature.
