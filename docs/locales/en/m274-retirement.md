# M274 Python retirement by workflow

[简体中文](../../m274-retirement.md) · [Original audit](legacy-retirement-review.md) · [Files pending review](python-retirement-inventory.md)

Based on `e717d0e4`. A, B and C follow the original audit sections in order. Native means the named operation runs without a Python document service. Refusal protects the current project and leaves the legacy workflow necessary for unsupported data. Test names identify regression cases. Check execution results separately. No removal is authorized.

## A Files, recovery and isolation

### A1 Save and backup

Native. Save As requires an explicit model suffix. Reject open backups and symbolic or multiple hard links. Windows also checks the writer lease. Verify the Qt save dialog separately.

- `save_as_requires_an_explicit_model_destination_before_rotating_backups`
- `linked_backup_cannot_be_replaced_by_a_desktop_save`
- `saving_respects_a_concurrent_writer_to_the_backup`
- `stale_editor_must_preserve_the_newer_file_and_previous_backup`

### A2 Preview and recovery

Native. Trigger timed recovery and Save after releasing the first pull click, then cancel. Both files should contain only committed geometry. The test supplies the destination directly. Verify the OS dialog separately.

- `staged_pull_save_and_recovery_reopen_only_committed_geometry`

### A3 Survey and project isolation

Native survey point import checks the datum, dirty prompt and new project. A revision change invalidates file picks. Opening legacy `photo_mesh` data refuses replacement. Photogrammetry meshes still need the legacy host.

- `native_survey_import_owns_its_datum_dirty_prompt_and_project`
- `native_survey_picker_cannot_commit_against_a_changed_datum`
- `native_survey_rejects_photo_mesh_before_replacing_the_active_project`

### A4 Export and overwrite

Native desktop handles Esc before publishing a final frame and protects active, inactive and opening project paths. CLI tests cover incomplete and competing writes. Sheet-set PDF export requires the service and refuses without it. Page-two failure uses a simulated reply. Real multipage rendering and direct Qt export need separate checks.

- `cancelled_or_conflicting_final_frame_never_reports_success`
- `pdf_exports_preserve_active_inactive_and_opening_projects_even_under_aliases`
- `incomplete_or_racing_exports_never_replace_another_file`
- `sheet_set_requires_service_and_page_failure_clears_prior_success`

### A5 Async replies and panels

The Rust workbench detaches old assistant replies, pickers and repair panels on replacement even at equal revisions. The assistant relies on the legacy service. Queue tests cover isolation only.

- `replacement_detaches_answers_and_image_pickers_before_the_panel_draws`
- `replacement_at_the_same_revision_discards_repair_targets_and_pending_replies`
- `replacing_site_disconnects_old_overlay_responses_even_at_the_same_revision`
- `replacing_terrain_disconnects_pending_survey_pickers`

### A6 Duplicate identity

Native FM rejects duplicate group UIDs and keeps the original project. Rename and removal use identity even for coincident occurrences. Check the old IGZ loader separately.

- `duplicate_group_ids_cannot_replace_a_project_or_redirect_a_coincident_dimension`

## B Transactions, permissions and references

### B1 Failed undo or redo

The native kernel checks write grants for the history entry. A denied attempt should preserve both stacks, revision, file and events. Restore the grant and retry. Test legacy exceptions separately.

- `revoked_resource_grant_keeps_both_history_heads_available_for_retry`

### B2 Replacing an edit

Native input refuses an undersized replacement pull and retains the original operation and identity. Terrain display and construction from points reject legacy edge limits or replacement fields. Constrained rebuilds remain pending.

- `retype_too_small_pull_keeps_the_original_undo_and_redo`
- `native_terrain_rejects_unsupported_rim_rebuild_without_changing_history`

### B3 Shared component history

Native tests edit shared instances and verify dimensions with empty and full histories. Project guides are refused inside a component. Add and undo them separately after exit. Component-local guides remain pending.

- `component_history_keeps_project_guides_separate_at_the_undo_limit`

### B4 Locks and erasing

Native Select All stays in the editable scope. Erasure expands to the curve and refuses the stroke if it includes a protected segment or crosses locked objects. Verify the legacy outliner and scripts separately.

- `scoped_select_all_delete_preserves_hidden_locked_and_layer_protected_rows`
- `native_eraser_expands_the_arc_and_refuses_an_unpicked_locked_segment`
- `native_eraser_never_partially_applies_across_locked_tree_rows`
- `native_eraser_removes_a_plain_arc_as_one_reviewed_edit`

### B5 Batch repair

The native plugin uses the shared kernel to check the second target for a layer lock or crossing. Check both objects, saved data and history on failure. Run this ignored test explicitly with `formo_solids.wasm`. Verify the legacy plugin separately.

- `native_repair_checks_each_target_and_rolls_back_the_whole_batch`

### B6 Target identity

Native input blocks deletion of the old selection between press and release. Picks distinguish faces with the same outer ring. Exercise through-hole selection and undo. Check legacy Qt hover separately.

- `delete_during_a_new_pick_never_reviews_the_previous_face`
- `delete_through_a_hole_keeps_the_other_face_with_the_same_outer_loop`

### B7 Cache and picking

Native tests hide the first face and check the paint target with a warm cache and after reopening. Verify Qt disk cache indexing separately.

- `native_hidden_first_face_does_not_renumber_the_visible_paint_target`

## C Model, sheet and interchange fidelity

### C1 Dimension identity

Native dimensions preserve both coincident occurrences. Removal of a referenced occurrence is refused without retargeting. Check broken-link presentation separately in the old host.

- `identical_dimension_lines_preserve_both_occurrences_after_reopen_and_history`
- `duplicate_group_ids_cannot_replace_a_project_or_redirect_a_coincident_dimension`

### C2 Materials and UVs

Native `rename_material` requires resource writes and a separate submission. Recoloring and renaming textured materials retain dimensions, two-sided UVs and inheritance. Private plugin data is left alone. Opacity editing still requires the legacy service.

- `renaming_a_textured_material_changes_only_its_key_across_history`
- `material_rename_keeps_nested_instances_editable_as_one_definition`

### C3 Geometry fidelity

Native merging preserves detached wires. Refuse unsupported group images and joins that would change the local frame of inherited textures. Legacy import simplification and full group-image editing remain pending.

- `merged_panel_keeps_detached_wire_and_rejects_unrepresented_group_images`
- `joining_skins_must_keep_the_local_frame_of_inherited_texture`

### C4 Sheet references

Native terrain profiles use route IDs. Removing an earlier route retains selection. Removing the selected route clears it. Legacy sheet anchors block replacement. Service-backed measurements exclude hidden, perspective and missing-scene frames. Snapped levels, leaders and linked frame motion still need native support.

- `profile_queries_follow_the_route_id_after_earlier_and_selected_deletions`
- `removing_the_selected_profile_never_selects_its_neighbour`
- `native_rejects_legacy_sheet_anchors_before_replacing_the_active_document`

### C5 Sheet history

Native saved views cover same-size camera changes, undo, redo and reopen. Service sheet refresh invalidates old picks, drags and late previews. Full native sheet history, snapping and export still need integrated verification.

- `native_same_size_saved_view_history_refreshes_the_capture_camera`
- `same_size_sheet_history_cancels_old_picks_drags_and_late_replies`

### C6 Same-name textures

Native FM tests import equal-length PNGs of the same name from two directories and check pixels, ownership and original bytes across rename, history and reopen. SKP and OBJ external texture exchange still needs the old host.

- `same_name_textures_remain_distinct_after_rename_history_and_reopen`

## DX12 and build boundary

`rust/formo_workbench/src/windows_gpu.rs` treats only DXGI end-of-list as normal enumeration completion. On a transient failure it retries both the device probe and wgpu opening while retaining the probed device. Attempts and elapsed time bound retries. Requesting a specific hardware adapter must still fail if unavailable. Record automatic software fallback separately. Regression cases include `late_probe_and_failed_wgpu_handoff_retry_until_device_opens`, `available_or_unsupported_never_waits` and `persistent_failure_has_a_finite_retry_budget`.

The standalone About panel no longer includes `core/branding.py` or `core/version.py` when compiling. The service build still reads the legacy version. Check extracted desktop startup separately from source and dependency checks.

## Legacy regression checks to retain

- `test_reopening_a_document_keeps_no_chunk_or_face_of_the_old_one` closes the tab before reopening and checks the lifetime of cached faces.
- `test_1083_ring_pushed_through` uses the pull tool viewport history for undo and redo.
- `test_rebuilding_after_a_right_click_on_a_row_does_not_crash` requires a normal subprocess exit and the expected completion message.

The original GeoTIFF reduction and Blender handshake checks still belong to the old host. Native imagery support and a real external renderer require separate acceptance.

## Validation and limits

Windows x64 GNU, DX12, NVIDIA RTX PRO 6000 Blackwell Workstation Edition. These runs used an isolated development machine. Clean offline Windows and remote CI remain unverified. Nothing was published.

- In the standalone test build with only Windows system directories on PATH, open a copy of the building example. Select 混凝土 in the material library, rename it to 混凝土-C30 and click Rename Material. Undo returned to saved state and redo made the document dirty. Save and close. The backup matched the input byte for byte. Aside from camera and views, the only scene changes were the name and four group references. All three dimensions remained. Reopen in a new process, select the slab in the tree, change its local height from 200 to 180 mm and save again. The slab and three columns retained the new material.
- Separate automated input replay passed `desktop_replay` suites `save-history,room` on the same GPU, including a wall band, window, adjacent floor-level opening, linked editing and continued work after reopening.
- All 23 offscreen tests pinned to this adapter passed on the first run. Ten fresh processes before and ten after the changes passed `depth_occludes_selected_groups_and_preserves_same_owner_material`. This baseline series did not reproduce the earlier intermittent failure. Injected failures exercise late readiness, failed handoff and persistent failure. Permanent driver failures can still cause fallback or explicit failure. Whole process times below include rendering and cannot isolate device initialization.

| Series | All samples in ms |
| --- | --- |
| Baseline | 3136, 4462, 1761, 1908, 1893, 1715, 1609, 1865, 1854, 1943 |
| Revised | 1937, 1696, 1798, 1669, 1683, 1699, 1751, 1608, 1668, 1594 |

Export Rust, assets, examples, documentation, test data and the root license from `b4f07e37`, excluding all `.py` files. The test profile desktop built with cached dependencies, Cargo offline mode, locked dependencies and the standalone feature. Normal dependencies exclude PyO3, pythonize and NumPy. The initial export omitted the root LICENSE and the build passed after including it. In a blank window, draw a rectangle, pick the face, type 3 for a pull and use toolbar Save before confirming. Cancel with Esc, pick again and pull about 2.93 m, save and exit. The backup contained four edges and one face at Z=0. The saved solid contained 12 edges and six faces. No Python, PyO3 or external kernel module loaded. This run did not build a distribution package.

| Scope | Result |
| --- | --- |
| Rust kernel | 784 passed, 7 ignored |
| Workbench standalone and qa-benchmark | 1,175 passed, 52 ignored |
| Other Rust workspace | 59 passed, 34 ignored |
| Targeted checks | 24 WASM host tests and one native plugin suite passed |
| Python integration with Rust | 1,505 passed across 93 files |
| Three legacy Qt files | 100 passed offscreen, ten additional sheet subprocess runs exited normally |
| Web | wasm32 check passed with the existing unused set_scene warning, 30,926 characters verified |

Targeted and default suites overlap. Retain the legacy host and its tests. No files have been approved for removal.
