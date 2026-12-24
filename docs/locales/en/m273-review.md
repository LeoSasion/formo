# M273 local integration review

[简体中文](../../m273-review.md) · [Subsequent line review and window acceptance](m273-line-review.md)

## Goal and acceptance

Preserve the changes found on main at 53a04019, review the repository by subsystem and production call path, and fix confirmed high-impact defects. Acceptance includes regression tests, a record of outstanding risks, a local merge into main and an empty Git status. This work does not publish Alpha or extend its M28 release scope.

The initial working tree including untracked files matched checkpoint 95e23019 exactly across 304 changed files. The two older development branches matched the trees already merged in #14 and #15. Review covered the Rust kernel, desktop and Web, CLI, plugins, Python/Qt, file formats, scripts, tests, dependencies and packaging. Review followed changes and affected paths. It did not inspect every historical file line by line.

## Fixes and checks

- Model and history. Refresh dimensions after scaling about the instance origin, preserve later cylinder rim IDs when making a component unique and report geometry and topology events for nested copies. Reject overlapping face merges and preserve front and back finishes in Boolean cuts.
- Workbench. Save As and export respect live recovery leases. Rotated golden spirals survive save and reopen. Same-frame shortcuts no longer edit the previous selection. Crossing selection respects clipped edges.
- Compatibility and packaging. Qt blocks overwriting another tab in the same window and keeps recovery data if archiving fails. Refresh fonts, component credits and extension fingerprints. Plugin ABI 3 retains model protocol 1. Rebuild old plugins with the current SDK for scaled coordinates and mixed grouping.

Windows x64 development machine, code revision 35834bb9. Linking failed under the original non-ASCII output path. CLI and workbench tests failed to start with the temporary Zig dlltool setup. Both passed after switching to an ASCII output path and GNU assembler and dlltool. The kernel result comes from its successful independent run. Suites overlap.

| Check | Result |
| --- | --- |
| formo_core without default features | 768 passed, 7 ignored |
| Rust workspace | 57 passed, 33 ignored |
| Workbench standalone,qa-benchmark | 1126 passed, 51 ignored |
| Seven rebuilt WASM plugins | 23 host checks, 2 workbench checks and the native suite passed |
| CLI and Python | Version output and connected_room example passed. 82 tests across nine files passed with the rebuilt extension |
| Static checks | 1885 Python files compiled, Web library checked, 30926 font characters verified and Git diff checked |

## Outstanding risks

- In legacy Qt, views/main_window.py and core/autosave.py can still overwrite external changes or share recovery slots across processes. The legacy JSON path in formats/igz.py can replace survey sidecar resources before the main file fails to save. Avoid concurrent edits to the same file and keep independent copies of the project and resources.
- Web api.rs reports a save when it initiates a download. Check the file before closing if the browser blocks or cancels the download.
- Full Python coverage, physical window picking, GPU, packaged release and clean offline system acceptance remain unverified. CI runs on PRs and pushes to main. Distribution workflows use version tags or manual dispatch. This local review did not run remote PR, CI or release workflows.
