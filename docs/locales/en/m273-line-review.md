# M273 line review and window acceptance

[简体中文](../../m273-line-review.md) · [Per-file coverage](../../m273-coverage.tsv) · [Legacy retirement review](legacy-retirement-review.md)

## Review boundary

The review divided source, tests, shaders, build configuration, workflows and QA scripts at `7418b8a3` into 54 partitions. The ledger uses one-based inclusive line numbers. Checking each range against the original Git objects found 2,607 contiguous ranges covering 894,658 lines in 2,560 files, with no overlaps or gaps. Reviewers revisited truncated output. The review checked embedded images and repetitive vector data in QA pages structurally. Media, binary tools, lockfiles, historical patches, documentation and test data fall outside the executable source line count. The count describes coverage only.

| Scope | Baseline lines |
| --- | ---: |
| Rust desktop and Web workbench | 188,684 |
| Rust kernel and tests | 140,569 |
| Model protocol, plugin SDK, host, plugins and CLI | 23,341 |
| Qt entry point, views and legacy plugins | 110,907 |
| Python core, formats, tools and geospatial modules | 106,016 |
| Python tests directory | 270,979 |
| Scripts, packaging, benchmarks and other configuration | 54,162 |

## Fixes and regressions

- **Shared definitions and history**. Layer renames preserve shared mesh identity through preview, commit and reversal. Preview members 1 and 10 now have distinct IDs. Solid splits charge replacement objects to the file budget. Negative FM tests first open a valid control and then mutate only the intended field.
- **Geometry and finishes**. Section perimeter, signed area, edge length, fillets and UVs account for occurrence transforms. Precision checks cover mirroring, distant coordinates and projection boundaries. A winding change that would alter one-sided inherited paint on a shared instance fails safely. Paint both sides explicitly before retrying. Parallel rays retain hits on the upper bound of a box.
- **Interaction and document ownership**. The bevel picker validates its profile index before switching modes. Import responses, solid repairs, terrain picks and MCP save grants check their intended target. Non-model exports validate extensions to protect projects, backups and recovery archives. Failed retirement keeps recovery ownership until close. Browser downloads require confirmation and cancellation leaves edits dirty. Selection exports retain custom line patterns and lettering.
- **SDK and verification**. Scaled endpoint recovery rounds in definition coordinates. Invalid, negative and oversized wall dimensions no longer submit a truncated value. Assertions cover dimensions, references, paging, reopen, CLI failures and adapter identification. Manual builds on a version tag no longer publish implicitly. Batch tests propagate failures even if the pytest summary is missing.

## Physical window on the development machine

Windows x64, Rust 1.100.1 GNU, standalone test profile. Each launch used an isolated data directory and one test window. Both logged DX12 and NVIDIA RTX PRO 6000 Blackwell Workstation Edition without software fallback.

1. On `7418b8a3`, pick two corners in a blank viewport to draw a roughly 4.04 × 6.75 m rectangle and pull it about 2.93 m. Draw a 3.44 × 1.44 m rectangle on the visible side. Verify automatic partitioning, pick the inner face and infer the opposite face for a through cut of about 4.04 m. Move one jamb about 0.35 m, undo, redo, save and exit.
2. Reopen that FM with the standalone program at `6dc834fd`. Pick the other jamb, enter 250 mm, save and exit. Both files contain one group and one definition with 16 vertices, 24 edges and 10 faces. Exactly four vertices moved +0.25 m on Y. All others stayed fixed. The backup matched the first save byte for byte. The running process showed no Python, PyO3 or external formo_core module.
3. Separately run the four `desktop_replay` suites `hinge,hinge-continue,rotation,room` on the same GPU. All passed, including connected offset walls, a window, an adjacent floor-level opening, linked edits, undo and redo, save and reopen. Some divided fixtures use the public API for setup. These results represent automated replay.


## Results and limits

- Rust kernel 777 passed and 7 ignored, workbench 1,144 passed and 51 ignored, other workspace tests 58 passed and 34 ignored. Separate runs passed 24 host tests with seven rebuilt WASM guests and one native plugin suite. The targeted and default runs overlap.
- DX12 offscreen tests pinned to the NVIDIA adapter above passed 20/23 initially. Thumbnail and two occlusion cases failed during device creation with `0x80004005`. Rerunning just those three produced 0/3, 2/3 and 3/3. The final thumbnail run acquired hardware on attempt eight. Intermittent startup delays and hardware acquisition failures remain possible.
- Python integration with Rust models, native and WASM entry points passed 1,505 tests. Legacy and infrastructure checks passed 601 with one skip. Rerunning the thumbnail file with a locally compiled Zig DLL passed six. GeoTIFF and rendering protocol checks passed 54 with four skipped because Blender was unavailable. The full Qt suite was outside this run. Legacy work focused on retirement risks. Retain the old entry points and regressions pending checks on save destinations, staged previews, project isolation and history failures.
- The Web wasm32 build check, font coverage of 30,926 characters, two Node adapter tests and release script syntax check passed. Interactive browser download confirmation remains unverified.

## Local review package

Windows x64 FORMO 0.1.0 Alpha was built from clean commit `6dc834fd52bc81fffe08935ac027394087a31712`. Later changes cover the legacy host, tests and documentation only. Extracted package checks passed for version, notices, manifest and CLI examples across a 52-file package. Both desktop and CLI are unsigned. The source ZIP passed integrity checks and excludes prebuilt LibreDWG tools and selected benchmark and QA archives. Use the local source as the commit has not been pushed.

With only Windows system directories on PATH, launch the extracted desktop and open the edited model above. DX12 acquired the same NVIDIA GPU on attempt two. The window showed the saved state. Pick a jamb for movement, cancel with Esc and exit normally. Geometry and backup checks passed again. No Python or PyO3 module loaded. This was an isolated developer machine. Clean offline Windows, remote PR and CI checks remain outstanding. Nothing was published. Report issues in the project tracker with the build, GPU, steps and a reproducible project copy.

| ZIP | SHA-256 |
| --- | --- |
| FORMO-Rust-audit-6dc834fd.zip | `D2968828025829ADDCD8737B5A327CEC16EA57BEDEEADC8AB4C5AD50C5802E12` |
| FORMO-Rust-audit-6dc834fd-source.zip | `15B9476607397176E758B9DF7CB43571E31307F93F29E171E2E7A6EA887BA24B` |
