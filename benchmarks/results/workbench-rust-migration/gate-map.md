# 从独立验证到实际调用

91 个验证单元覆盖 99 个独立函数。按计算语义关联了 103 个生产入口和 88 项集成回放。多个单元可共用一个函数，同一函数也可能服务其他功能。此表按计算任务归类，不以源码行数或接口数量估算迁移率。

“录制匹配”含按预期报错的输入。独立桥由 rust-anything 比对，生产端复用 formo_core 的数据布局和已有算法。两端签名和装箱方式可以不同。DAE 浮点拼写候选虽通过行为门槛，耗时上升，未进入生产。

“负载”按表中生产入口在完整对照中被调用的用例去重。一个入口服务多个操作时，这个数量只证明触及该入口，不能证明每一项都走到了同一内部条件。0 表示计时负载未命中该入口，可继续查工作台分派记录和专用回放。回放列使用实验包内的任务名。

[逐项数据](gate-map.tsv) · [独立匹配与异常](contracts.tsv) · [桥接微基准](bridge-costs.tsv) · [生产回放参数](production-replays.tsv) · [入口与分派](kernel-map.md) · [负载对照](workloads.md) · [迁移路线](../../../docs/workbench-rust-migration.md)

| 验证单元 | 独立函数 | 录制匹配 | 生产入口 | 专用回放 | 负载 | 说明 |
|---|---|---:|---|---|---:|---|
| `area` | `retained` | 1051 | `triangulate_faces` | `native_replay` | 34 | 最小面积过滤 |
| `weldorder` | `ordered` | 925 | `weld_points` | `native_replay` | 15 | 同一入口顺序模式 |
| `outline` | `planar` | 1756 | `triangulate_faces` | `native_replay` | 34 | 平面判定标志，不确定时仍需平台向量判定 |
| `extent` | `limits` | 542 | `placement_bounds` | `native_replay` | 14 |  |
| `indexed` | `rows` | 721 | `covering_faces` | `indexed_replay` | 7 | 按索引查归属 |
| `peak` | `probe` | 1411 | `covering_faces` | `region_replay` | 7 | 最大三角形质心 |
| `looparea` | `area_vector` | 1358 | `covering_faces` | `region_replay` | 7 | 有序面积向量 |
| `displayrows` | `gather` | 1318 | `workbench_placement_points` | `displayrows_replay` | 10 | 保留数组批处理，逐行列表接口未采用 |
| `weldcells` | `group` | 1470 | `weld_cells` | `weldcells_replay` | 21 |  |
| `stlread` | `decode` | 2958 | `binary_stl_points` | `stlread_replay` | 3 |  |
| `weldrings` | `boundary` | 1813 | `welded_boundaries` | `weldrings_replay` | 19 |  |
| `smoothangle` | `smooth` | 1433 | `smooth_edge_indices` | `smoothangle_replay` | 10 |  |
| `fusekeys` | `keys` | 1622 | `fusion_keys`、`fusion_shapes` | `fusekeys_replay` | 13 |  |
| `skpflags` | `exact` | 1741 | `WeldedPointIndex` | `skpflags_replay` | 22 |  |
| `independent/edgeflags` | `sources` | 1702 | `fusion_edge_sources` | `edgeflags_replay` | 1 | 采用独立复核后的样例集 |
| `motion` | `plan` | 851 | `motion_plan` | `motion_replay` | 11 |  |
| `halfedges` | `cycles` | 684 | `arrangement_cycles` | `arrangement_replay` | 14 | 10 万顶点用例只做行为校验 |
| `corners` | `candidates` | 513 | `JunctionIndex` | `corners_replay` | 19 |  |
| `looppoints` | `nearest` | 904 | `plane_corner_updates` | `looppoints_replay` | 2 |  |
| `eraserows` | `resolve` | 887 | `EraseFaceQuery`、`erase_face_rows` | `eraserows_replay` | 2 |  |
| `layermatch` | `parts` | 804 | `LayerSegments` | `layermatch_replay` | 1 |  |
| `layercells` | `search` | 1100 | `LayerCoverage` | `layercells_replay` | 1 |  |
| `layerexact` | `keys` | 1126 | `LayerSegments` | `layerexact_replay` | 1 |  |
| `moveset` | `classify` | 992 | `motion_targets` | `moveset_replay` | 4 |  |
| `foldplanes` | `warped` | 914 | `warped_faces` | `foldplanes_replay` | 4 |  |
| `plantext` | `members` | 1874 | `IgzPlanEncoder` | `plantext_replay` | 5 |  |
| `flipkeys` | `first` | 1206 | `first_rounded_points` | `flipkeys_replay` | 1 |  |
| `lateral` | `inward` | 1388 | `push_lateral_limit` | `lateral_replay` | 1 |  |
| `pushboxes` | `hits` | 1218 | `PushEdgeBoxes` | `pushbox_replay` | 6 |  |
| `edgewalk` | `walk` | 1399 | `ordered_chain` | `edgewalk_replay` | 3 |  |
| `tin` | `survey` | 2010 | `survey_delaunay` | `tin_replay` | 1 |  |
| `heights` | `rows` | 1464 | `clip_section_heights` | `heights_replay` | 2 |  |
| `planeedges` | `plane_edges` | 1331 | `PlaneEdges` | `planeedges_replay` | 1 |  |
| `glbstream` | `pack` | 2108 | `gltf_primitive` | `glbstream_replay` | 1 |  |
| `ringfit` | `regular` | 2104 | `regular_curve` | `ringfit_replay` | 3 |  |
| `debris` | `prune` | 1811 | `mesh_debris` | `debris_replay` | 17 |  |
| `turns` | `turns` | 1617 | `strict_polygons` | `turns_replay` | 1 |  |
| `shellvol` | `measure` | 1418 | `shell_closed`、`shell_totals`、`shell_volume` | `bim_replay` | 8 |  |
| `breprows` | `encode` | 937 | `ifc_body` | `breprows_replay` | 1 |  |
| `edgeorigin` | `origin` | 1095 | `solid_edge_sources` | `edgeorigin_replay` | 1 |  |
| `solidin` | `index_triangles` | 2002 | `solid_triangles` | `solidin_replay` | 0 |  |
| `straight` | `kept` | 1412 | `solid_ring_edits` | `straight_replay` | 3 |  |
| `sweepwalls` | `walls` | 2489 | `sweep_wall_indices` | `sweepwalls_replay` | 2 |  |
| `sweepproject` | `project` | 1714 | `sweep_project`、`sweep_project_preview` | `sweepproject_replay` | 1 | 提交和预览共用计算 |
| `holemeet` | `contacts` | 1699 | `offset_contacts` | `holemeet_replay` | 1 |  |
| `strictloop` | `test_loop` | 2299 | `Outline2D` | `strictloop_replay` | 10 |  |
| `curveparts` | `labels` | 1676 | `curve_partitions` | `curveparts_replay` | 2 |  |
| `tagcurve` | `tagged` | 1042 | `tag_curve_paths` | `tagcurve_replay` | 2 | 单条曲线 |
| `planpick` | `select_rows` | 1312 | `PlanBoxes` | `planpick_replay` | 9 |  |
| `curveplane` | `cuts` | 1963 | `curve_junction_cuts` | `curveplane_replay` | 1 |  |
| `daetext` | `array_text`、`index_text` | 1387 | `dae_indices` | `daetext_replay` | 1 | 只采用 index_text，浮点 array_text 候选变慢，沿用原有实现 |
| `curvebatch` | `assign` | 890 | `tag_curve_paths` | `curvebatch_replay` | 2 | 多条曲线复用标记入口 |
| `patchgrid` | `patch` | 1333 | `bevel_patch` | `patchgrid_replay` | 1 |  |
| `skincheck` | `conflicts`、`reversed_volume` | 2549 | `winding_conflicts`、`skin_moments` | `skincheck_replay` | 1 |  |
| `glyphwalls` | `seams` | 1318 | `glyph_wall_seams` | `glyphwalls_replay` | 1 |  |
| `cutpatch` | `changes` | 1771 | `clip_section_edge_planes`、`clip_section_triangle_planes` | `cutpatch_replay` | 1 |  |
| `cutbasis` | `systems` | 1313 | `section_uv_systems` | `cutbasis_replay` | 1 |  |
| `ringowners` | `nesting` | 1282 | `section_nesting` | `ringowners_replay` | 6 |  |
| `hatchhits` | `crossings` | 1443 | `hatch_crossings` | `hatchhits_replay` | 1 |  |
| `uvbasis` | `basis`、`axes` | 4485 | `texture_basis`、`texture_axes` | `uvbasis_replay-all`、`uvbasis_replay-basis` | 3 |  |
| `uvwire` | `mapped` | 1361 | `texture_triangle`、`texture_triangle_dots` | `uvwire_replay` | 1 |  |
| `crossings3d` | `meeting` | 3862 | `segment_hits` | `crossings3d_replay` | 0 |  |
| `cutselect` | `retained` | 1368 | `cut_indices` | `cutselect_replay` | 1 |  |
| `landpick` | `select` | 1294 | `terrain_faces` | `landpick_replay` | 2 |  |
| `landcut` | `intersections`、`project` | 1809 | `terrain_intersections`、`terrain_projections` | `landcut_replay` | 2 |  |
| `landbrush` | `lifts`、`weight` | 2437 | `terrain_weight`、`terrain_lifts` | `landbrush_replay` | 1 |  |
| `surveyruns` | `runs` | 1786 | `survey_runs` | `surveyruns_replay` | 3 |  |
| `anchorcells` | `candidates` | 2784 | `registered_rows` | `anchorcells_replay` | 2 |  |
| `dimrows` | `project` | 4758 | `dimension_rows` | `dimrows_replay` | 6 |  |
| `catalogrows` | `changes`、`revise` | 2766 | `import_changes`、`revise_import` | `catalogrows_replay` | 10 |  |
| `removerows` | `slots` | 1939 | `removal_slots` | `removerows_replay` | 2 |  |
| `guardcoords` | `checkpoint` | 1269 | `checkpoint_positions` | `guardcoords_replay` | 38 |  |
| `sheetbounds` | `bounds` | 2374 | `sheet_dimension_bounds` | `sheetbounds_replay` | 4 |  |
| `frameslot` | `slot` | 2573 | `first_sheet_slot` | `frameslot_replay` | 2 |  |
| `inchparts` | `digits` | 4682 | `inch_parts` | `inchparts_replay` | 5 |  |
| `chainage` | `stations` | 2560 | `profile_stations` | `chainage_replay` | 4 |  |
| `probecells` | `rows` | 3293 | `profile_cells` | `probecells_replay` | 4 | 生产按数组传递，不采用逐项调用 |
| `utmproject` | `project` | 4436 | `utm_project` | `utmcore_replay-utmproject` | 3 |  |
| `utmfactors` | `factors` | 4339 | `utm_constants`、`utm_factors` | `utmcore_replay-utmfactors` | 3 |  |
| `photoframe` | `fit` | 8090 | `photo_frame` | `photocore_replay` | 5 |  |
| `markclip` | `clip` | 1694 | `clip_hatch_marks` | `mark_replay` | 22 |  |
| `folderlinks` | `resolve` | 1718 | `folder_links` | `folderlinks_replay` | 3 |  |
| `bytepaint` | `palette` | 4022 | `swatch_bytes`、`surface_paint` | `chip_replay` | 37 |  |
| `tintpixels` | `shift` | 2034 | `tint_rgba` | `tintpixels_replay` | 8 |  |
| `colorsample` | `rgba_stats` | 2280 | `texture_cutout`、`texture_sample` | `colorsample_replay` | 6 |  |
| `walkcells` | `neighbour` | 2949 | `probe_neighbour` | `walkcells_replay` | 33 |  |
| `groupcut` | `resolve` | 2350 | `GroupCutQuery` | `groupcut_replay` | 9 |  |
| `mergeboxes` | `candidates` | 1401 | `MergeBoxes` | `mergeboxes_replay` | 5 |  |
| `uvcarry` | `carry` | 1554 | `UvTransform` | `uvcarry_replay` | 10 | 保持调用方提供的矩阵、异常和运算顺序 |
| `pinquad` | `transverse`、`corners`、`texture` | 2061 | `pin_transverse`、`pin_corners`、`pin_texture` | `pinquad_replay` | 3 |  |
| `drawrings` | `partition` | 1633 | `placement_triangles` | `drawrings_replay` | 8 | 有序索引计划只计算一次 |
