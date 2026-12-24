# Python host retirement audit

[简体中文](../../legacy-retirement-review.md) · [Line review and window acceptance](m273-line-review.md) · [M274 workflow mapping](m274-retirement.md) · [Files pending review](python-retirement-inventory.md)

**Decision** Retire one workflow at a time. Keep the existing entry point for projects that need legacy sheets, surveys or extensions. If native handling would lose data, refuse before replacing the document or writing the file.

The review covers Qt, Python, infrastructure and tests at `7418b8a3`, checked against changes through `6dc834fd`. Production line numbers refer to the baseline.
The findings describe behavior visible in code. The acceptance steps remain to be run. They establish neither equivalent defects in standalone Rust nor a successful desktop run.

## Dependencies and scope

- `main.py:41–44,196–199`, `core/_native.py:20`, `core/extensions.py:163–181,229–239`. The legacy desktop uses PySide6, the compiled formo_core extension and a Python tool host. Inventory active entries, grants and callbacks during migration.
- `core/history.py:729–788`, `core/composition.py:2179–2205`. Models and sheets maintain separate histories. Check both for edits, save prompts and references after reopening.
- `scripts/formo_workbench.py` and `scripts/formo_mcp.py` are legacy Python paths. Test cold startup and editing in the standalone package without Python, a document server or PyO3. Record development and benchmark dependencies separately.

## Fixes in this review and regressions to retain

- `tests/test_igz_plain_json.py` covers sidecar collisions, failed saves, backup references and files sharing a stem. Check prior survey geometry, atlas and texture bytes.
- `tests/test_igz_load_integrity.py` covers unique staging, nested metadata after progress cleanup, invalid prototypes and matching read/write depth limits. Preserve the original and any existing .part file.
- `tests/test_extension_restart_documents.py` covers dirty background tabs on extension restart, cancelled Save As for imports and subsequent quit prompts after a refused close.
- Keep `tests/test_save_plan_keeps_rings.py`, `tests/test_maximal_holes_apart.py` and `tests/test_pick_kernels_native.py` for separate hole rings and parallel boundary picks. Keep `tests/test_pytest_batches.py` and `tests/test_release_workflows.py` for failure propagation and release triggers.

## First priority — originals, recovery and project isolation

1. **Save destinations.** `views/main_window.py:10533–10544,10624–10643` replaces unknown suffixes after the dialog, checks only the main target against other tabs and copies directly to .bak.
   In an isolated fixture, try foo.other beside an existing foo.fm, a backup open in another tab and a backup aliasing another project. Check both original and backup byte for byte on unconfirmed or conflicting targets.
2. **Preview geometry in saves.** `views/main_window.py:1198–1240,10610–10657` reads the live scene. A staged push/pull preview changes that scene, and the mouse-button guard no longer applies after release.
   Extend `tests/test_pushpull_staged_preview.py:220–225,292–313`. Make an unsaved edit, click and move to preview, and exercise explicit and recovery saves separately. Press Esc and reopen each copy. Only committed edits may appear.
3. **Survey carryover.** Survey mesh import at `views/main_window.py:12411–12437,13030` does not advance the content version. Clearing the scene at `core/scene.py:1011–1083` leaves photo_mesh available for serialization at `formats/igz.py:1294`.
   Closing a blank project after importing only a survey must prompt to save. Save a new project and verify no previous mesh. A failed import must preserve the original datum.
4. **Export replacement.** `views/video_export.py:219–247,339–347` removes previous output up front. `views/composer.py:15444–15523` writes a PDF directly to the destination.
   Extend `tests/test_scene_animation.py` and `tests/test_sheet_browser.py` with cancellation over existing video and frames, failure on PDF page two and a destination matching an open project. Verify intact originals and no success message.
5. **Delayed results and panels.** `plugins/ai_assistant.py:874,929,1035,1057` lacks an originating document binding. `plugins/solid_inspector.py:703–745,947–973,1279–1330` retains meshes and uses the current history when invoked.
   Simulate a pending result locally in A, keep the inspector open and switch to B. Reject stale replies and repairs without reading B’s view or changing either model or history.
6. **Ambiguous identity.** `formats/igz.py:2259–2266` accepts duplicate group UIDs. Single lookup and batch indexing in `scripts/formo_workbench.py:2051,2070–2071,2640–2652,3155–3159` select the first and last match respectively.
   Load a fixture containing two groups with the same UID. Reject replacement and keep the original document active. Neither rename nor delete may guess a target.

## Transactions, editing permissions and references

1. **Failed undo.** `core/history.py:288–289,879–933` pops commands before execution. On exception, only the branch with a material snapshot restores the command.
   Extend `tests/test_transactional_history.py`. Inject failures before an ordinary edge command mutates geometry on undo and redo. Verify both stacks, scene and revision remain unchanged and retry works.
2. **Replacing edits.** `tools/pushpull.py:1146–1176,2800–2804` and `tools/terrain.py:636–660` undo before determining whether the replacement succeeds.
   Retype a distance below the extrusion minimum or set a 0.01 m maximum edge on three terrain points metres apart. Rejection must retain the original edit, identities and both stacks.
3. **Component history.** `views/viewport/group_edit.py:55,147–173` folds edits by stack length. `core/history.py:815,5638–5691` trims old entries and the component update omits independent guide-point edits.
   Start with empty and full histories. Edit a shared instance, add a guide point, exit and undo/redo. Check each instance, guide point and dimension.
4. **Locked objects.** Select All at `views/main_window.py:8322–8344` includes hidden and locked objects. Group actions at `views/outliner.py:2875,3246` miss layer locks. Curve erase at `scripts/formo_workbench.py:144–163` skips member lock checks.
   Set object, layer and ancestor locks independently. Exercise Select All and Delete, tree actions and cross-layer erasing. Keep the fixture in `tests/test_workbench_eraser.py:57–77` and require rejection of the whole restricted curve during migration.
5. **Batch repair.** `plugins/solid_inspector.py:538–552,582–615,1279–1352` lacks per-group lock rechecks and multi-mesh rollback on a later failure.
   Extend `tests/test_solid_inspector_plugin.py:463`. Fail the second repair and compare both meshes, interior flags and history. Test layer locks on individual and batch repairs.
6. **Target selection.** `views/viewport/interaction.py:776–790,1211–1216` and `tools/select.py:1119–1134` can read the old target before hover updates. `core/history.py:1283–1309` resolves coincident faces by first matching outer ring.
   Move quickly from A to B and immediately press Delete. Separately select the second of two faces with identical outlines and different holes. Edit only the intended target or refuse. Verify identities and both finishes after undo.
7. **Cached picking.** `views/viewport/chunks.py:2264–2271,2561–2563` skips hidden faces during construction but restores the full face list from disk.
   Hide the first face of a group large enough for caching. Compare visible face picks, paint targets and reopened results on a cold load and a cache hit.

## Model, sheet and interchange fidelity

1. **Dimension identity.** `core/dimension.py:376–379,449–470` deduplicates without the occurrence path and allows rebinding by position after a root instance disappears.
   Overlap two occurrences and remove the dimensioned one. Check broken-reference reporting, undo, redo and reopening without silent retargeting.
2. **Materials and UVs.** `views/tray.py:3368,3396–3404,3695–3699` and `core/history.py:2550–2597` restamp individual mappings on rename. Palette selection initializes height from width and clears rotation.
   Give two faces independent front and back mappings of one rectangular texture. Rename and tint separately. Check each corner’s UV, rotation, size and group inheritance through history and reopening.
3. **Geometry loss.** Simplification at `formats/fuse.py:267–310` omits loose edges. Merging groups at `core/history.py:6324–6375` omits group images and inherited paint.
   Test a triangle plus a disjoint wire and groups with images and inherited paint. Preserve every item or reject before mutation. Check more than face counts.
4. **Sheet references.** `views/composer.py:5926–5935,6921–6963` clears the first hit early during placement. `views/composer.py:13801–13804` resolves profile paths by index.
   Snap an elevation mark and leader on the canvas and move the frame. Create a profile for B among A, B and C, then remove A or B. On reopening, retain B or report it missing.
5. **Sheet history.** After undoing a camera edit without changing frame size, `views/composer.py:11337–11346,11904–11921,11965,14246` can reuse stale render and snap caches.
   Warm the caches, pan and zoom, then undo and redo. Compare canvas, snaps, export and the reopened camera.
6. **Texture name collisions.** `formats/skp_openskp.py:386–414` reuses textures by filename and size. `formats/obj.py:59–67,125–135` uses source basenames.
   Use same-name, equal-length images with different bytes in two folders. Compare bytes and face bindings after import and export, and verify pre-existing destination images survive.

## Responsiveness and acceptance evidence

- Fixed the loop at `georef/geotiff.py:387–389` by reusing reduction across bands. The bounded test in `tests/test_geotiff.py` passed byte-for-byte for 16×16 tiles at factor 32, including a partial last band.
- Fixed the handshake prefix mismatch and split UTF-8 reads at `resources/blender/render_scene.py:35–36,430` and `plugins/render_blender.py:392–402`. Simulated ready, done and quit passed in `tests/test_render_sync.py`. The real server test now has a timeout and cleanup. Blender was unavailable for backend verification.
- Retain existing regressions and add production-entry assertions. Close and reopen in `tests/test_document_caches_reset.py:31–39`, undo on the actual push/pull history in `tests/test_pushpull_cases.py:626–639` and record abnormal termination in `tests/test_composer_items_panel.py:288–293` as a failure.
- Separate Qt, script, CLI/MCP, replay, native window and clean offline machine results. Start real-window checks from a blank document with actual picks, then model, cancel, undo, redo, save, close, reopen and continue editing. Record version, backend and adapter.
