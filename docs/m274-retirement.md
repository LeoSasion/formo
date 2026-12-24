# M274 Python 退役逐项对照

[English](locales/en/m274-retirement.md) · [原审计](legacy-retirement-review.md) · [待确认文件清单](python-retirement-inventory.md)

基线为 `e717d0e4`。A、B、C 按原审计的三个场景章节顺序编号。原生表示所述操作不依赖 Python 文档服务。明确拒绝可保护当前工程，依赖未支持数据的项目仍需保留旧入口。下列测试名用于定位回归，执行结果另计。尚未授权删除旧代码。

## A 原件、恢复与项目隔离

### A1 保存与备份

原生。另存为要求明确的模型后缀，检查备份是否已打开或有符号链接、硬链接。Windows 还检查并发写入租约。旧 Qt 保存入口另验。

- `save_as_requires_an_explicit_model_destination_before_rotating_backups`
- `linked_backup_cannot_be_replaced_by_a_desktop_save`
- `saving_respects_a_concurrent_writer_to_the_backup`
- `stale_editor_must_preserve_the_newer_file_and_previous_backup`

### A2 预览与恢复

原生。推拉首次松键后触发恢复定时器和保存，再取消。两个文件只应包含已提交的几何。测试注入保存路径，系统对话框另验。

- `staged_pull_save_and_recovery_reopen_only_committed_geometry`

### A3 测绘与项目隔离

原生测点导入核对基准点、修改提示与新项目。选择文件期间修订变化会使结果失效。拒绝在打开旧 `photo_mesh` 时替换当前项目，摄影测量网格仍需旧宿主。

- `native_survey_import_owns_its_datum_dirty_prompt_and_project`
- `native_survey_picker_cannot_commit_against_a_changed_datum`
- `native_survey_rejects_photo_mesh_before_replacing_the_active_project`

### A4 导出与覆盖

原生桌面在发布最终帧前处理 Esc，保护活动、后台和正在打开的项目路径。CLI 测试覆盖未完成与并发输出。整套图纸 PDF 需服务，无服务时拒绝，第二页失败用模拟回复验证。实际多页渲染和 Qt 直接导出待验。

- `cancelled_or_conflicting_final_frame_never_reports_success`
- `pdf_exports_preserve_active_inactive_and_opening_projects_even_under_aliases`
- `incomplete_or_racing_exports_never_replace_another_file`
- `sheet_set_requires_service_and_page_failure_clears_prior_success`

### A5 异步结果与面板

Rust 工作台切换项目时断开旧助手回复、文件选择与实体修复面板，即使两项目修订相同。助手依赖旧服务，模拟队列只检验隔离。

- `replacement_detaches_answers_and_image_pickers_before_the_panel_draws`
- `replacement_at_the_same_revision_discards_repair_targets_and_pending_replies`
- `replacing_site_disconnects_old_overlay_responses_even_at_the_same_revision`
- `replacing_terrain_disconnects_pending_survey_pickers`

### A6 重复身份

原生 FM 拒绝重复组 UID，保留原项目。重合实例也按原身份处理改名和删除。旧 IGZ 入口另验。

- `duplicate_group_ids_cannot_replace_a_project_or_redirect_a_coincident_dimension`

## B 事务、编辑权限与引用

### B1 撤销或重做失败

原生内核按历史项复核写权限。权限撤销后检查两栈、修订、文件与事件不变，恢复授权可重试。旧宿主异常抛出路径另验。

- `revoked_resource_grant_keeps_both_history_heads_available_for_retry`

### B2 替换编辑

原生拒绝过小的推拉改值，保留原操作及身份。地形显示和从点建模不接受旧边长限制或替换参数。受限重建待迁移。

- `retype_too_small_pull_keeps_the_original_undo_and_redo`
- `native_terrain_rejects_unsupported_rim_rebuild_without_changing_history`

### B3 共享组件历史

原生测试从空历史和已满历史分别修改共享实例、核对尺寸。组件内拒绝项目辅助点，退出后可单独添加并撤销。组件内部辅助点未迁移。

- `component_history_keeps_project_guides_separate_at_the_undo_limit`

### B4 锁定与擦除

原生全选限制在可编辑范围。擦除扩展到整条曲线，受保护段或跨锁定对象的笔画整笔拒绝。旧树面板和脚本入口需独立验收。

- `scoped_select_all_delete_preserves_hidden_locked_and_layer_protected_rows`
- `native_eraser_expands_the_arc_and_refuses_an_unpicked_locked_segment`
- `native_eraser_never_partially_applies_across_locked_tree_rows`
- `native_eraser_removes_a_plain_arc_as_one_reviewed_edit`

### B5 批量修复

原生插件通过共享内核验证第二个目标的图层与自交。失败时比较两对象、保存内容和历史。该测试需要 `formo_solids.wasm`，须显式运行。旧插件另验。

- `native_repair_checks_each_target_and_rolls_back_the_whole_batch`

### B6 定位目标

原生按下到释放期间禁止旧选择进入删除确认。重合外环按实际命中面区分，测试经过孔洞选择和撤销。旧 Qt 悬停路径另验。

- `delete_during_a_new_pick_never_reviews_the_previous_face`
- `delete_through_a_hole_keeps_the_other_face_with_the_same_outer_loop`

### B7 缓存与拾取

原生隐藏首面后核对热缓存和重开后的着色对象。Qt 磁盘缓存的索引映射另验。

- `native_hidden_first_face_does_not_renumber_the_visible_paint_target`

## C 模型、图纸与交换保真

### C1 尺寸实例身份

原生保留同位置的两条实例标注。被引用实例的删除明确拒绝，不会改绑另一实例。旧宿主断链展示另验。

- `identical_dimension_lines_preserve_both_occurrences_after_reopen_and_history`
- `duplicate_group_ids_cannot_replace_a_project_or_redirect_a_coincident_dimension`

### C2 材质与 UV

原生 `rename_material` 需资源写权限并单独提交。带图材质改色和改名保留纹理尺寸、双面 UV 与继承。插件私有字段不自动改写，透明度编辑仍需旧服务。

- `renaming_a_textured_material_changes_only_its_key_across_history`
- `material_rename_keeps_nested_instances_editable_as_one_definition`

### C3 几何保真

原生合并保留独立线段。拒绝无法表示的组图片，以及会改变继承贴图局部坐标的拼接。旧导入简化和完整组图片编辑待迁移。

- `merged_panel_keeps_detached_wire_and_rejects_unrepresented_group_images`
- `joining_skins_must_keep_the_local_frame_of_inherited_texture`

### C4 图纸引用

原生地形纵断面按路径 ID 查询。删除前项保留选择，删除所选项清空选择。旧图纸锚点拒绝替换。服务图纸测量排除隐藏、透视和缺场景的图框。真实吸附标高、引线及图框联动待迁移。

- `profile_queries_follow_the_route_id_after_earlier_and_selected_deletions`
- `removing_the_selected_profile_never_selects_its_neighbour`
- `native_rejects_legacy_sheet_anchors_before_replacing_the_active_document`

### C5 图纸历史

原生保存视图覆盖同尺寸相机更改、撤销、重做和重开。服务图纸刷新使旧拾取、拖动和迟到预览失效。原生整套图纸历史、吸附与导出联验待完成。

- `native_same_size_saved_view_history_refreshes_the_capture_camera`
- `same_size_sheet_history_cancels_old_picks_drags_and_late_replies`

### C6 同名纹理

原生 FM 测试导入两个目录的同名等长 PNG，按像素、材质归属和原图字节核对改名、历史和重开。SKP 与 OBJ 的外部贴图交换仍需旧宿主。

- `same_name_textures_remain_distinct_after_rename_history_and_reopen`

## DX12 与构建边界

`rust/formo_workbench/src/windows_gpu.rs` 仅将 DXGI 的枚举结束视为正常终止。遇到暂时失败时，保留探测成功的设备，在次数和时间限制内重试设备探测及 wgpu 打开。指定硬件不可用时仍应报错，自动软件回退另行记录。回归包括 `late_probe_and_failed_wgpu_handoff_retry_until_device_opens`、`available_or_unsupported_never_waits` 和 `persistent_failure_has_a_finite_retry_budget`。

独立版“关于”面板编译时不再包含 `core/branding.py` 或 `core/version.py`。服务版仍读取旧版本。解压版启动与源码、依赖检查分别验收。

## 保留的旧宿主回归

- `test_reopening_a_document_keeps_no_chunk_or_face_of_the_old_one` 先关闭标签页再重开，核查旧缓存面生命周期。
- `test_1083_ring_pushed_through` 使用实际推拉工具视口的历史执行撤销和重做。
- `test_rebuilding_after_a_right_click_on_a_row_does_not_crash` 要求子进程正常退出且输出完成标记。

原审计中的 GeoTIFF 缩减和 Blender 握手仍属于旧宿主回归。原生影像支持和真实外部渲染器须分别验收。

## 实测与边界

使用 Windows x64 GNU、DX12 和 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。以下均为隔离开发机结果，未在干净离线系统或远端 CI 验收，未发布。

- 真实窗口使用独立桌面测试构建和仅含 Windows 系统目录的 PATH。打开建筑样板副本，进入材质库，选择“混凝土”，改成“混凝土-C30”，点击“仅重命名材质”。撤销恢复已保存状态，重做恢复未保存状态。保存关闭后，备份与原件逐字节一致。除视图和相机外，场景仅材质名和四个组引用变化，三个尺寸保留。另起进程重新打开，从结构树选楼板，将局部高度从 200 改为 180 mm 并保存。楼板和三根柱的材质引用仍一致。
- 同一独显另跑 `desktop_replay` 的 `save-history,room`，保存历史与连续房间通过。覆盖墙带、窗、相邻落地开口、联动修改及重开续编，属于自动输入回放。
- 指定该显卡，23 项离屏测试首轮全过。独立进程运行 `depth_occludes_selected_groups_and_preserves_same_owner_material`，修改前后各 10 次均通过。原有偶发失败未在此基线批次复现。设备层改动由注入晚到设备、交接失败和持续失败的测试验证。驱动永久故障仍可能导致回退或显式失败。下表为整个测试进程耗时，包含实际绘图，不能据此分离设备启动时间。

| 批次 | 全部样本（毫秒） |
| --- | --- |
| 基线 | 3136, 4462, 1761, 1908, 1893, 1715, 1609, 1865, 1854, 1943 |
| 修改后 | 1937, 1696, 1798, 1669, 1683, 1699, 1751, 1608, 1668, 1594 |

从 `b4f07e37` 导出 Rust、资源、示例、文档、测试数据与根许可文件，排除全部 `.py`。在本机缓存依赖可用的条件下，以 Cargo 离线模式、锁定依赖和 standalone 特性构建测试配置桌面程序。常规依赖树不含 PyO3、pythonize 或 NumPy。初次导出漏带根 LICENSE，补齐后构建通过。该程序在空白真实窗口绘制矩形，拾取面进入推拉并输入 3，未确认时点击工具栏保存。按 Esc 取消，重新拾取并推拉约 2.93 米，保存退出。备份为 Z=0 的 4 边单面，正式文件为 12 边 6 面。进程未加载 Python、PyO3 或外部内核动态库。此项未构建发行包。

| 验证范围 | 结果 |
| --- | --- |
| Rust 内核 | 784 通过，7 忽略 |
| 工作台 standalone 与 qa-benchmark | 1,175 通过，52 忽略 |
| 其余 Rust 工作区 | 59 通过，34 忽略 |
| 专项 | WASM 插件宿主 24 通过，原生插件套件 1 通过 |
| Python 调用 Rust 的集成测试 | 93 个文件，1,505 通过 |
| 旧 Qt 三个测试文件 | 离屏 100 通过，图纸子进程另跑 10 次正常退出 |
| Web | wasm32 检查通过，保留 set_scene 未使用警告，30,926 个字符验证通过 |

专项与默认集重叠，不能相加。仍需保留旧宿主及其测试。当前没有获准删除的文件。
