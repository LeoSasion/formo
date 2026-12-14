# 哪些负载没有观测到 Rust 入口

[工作台功能归属](domains.md) · [调用次数](boundary-counts.tsv) · [完整复测](workloads.md) · [按收益和风险排序](priorities.md)

250 项负载中，下面 22 项的计时区间在原版和末版都没有观测到 `formo_core` 调用。它们包括读取已算好的数据、只改宿主属性、回放历史和仍未批量处理的查询。部分步骤会使用 Qt 或 NumPy。不能把这些样本等同于尚未迁移的整个功能，也不应为了增加入口数而让它们重新计算。

按末版中位耗时从高到低排列。同一场景的两次读数来自同一组交错对照。列出的两个函数是该样本里进入次数较多的项目函数，按定义位置合并。函数体内可能调用其他模块，出现次数不能说明它占用了同等比例的时间。

| 功能与输入 | 原版 → 末版 P50 毫秒 | 末版函数与进入次数 | 调用路径与取舍 |
|---|---:|---|---|
| 单点测高<br>`gradeheight-1024` | 20.354 → 19.420 | [PhotoMesh._ensure_index](../../../georef/photomesh.py#L266) × 1,024<br>[PhotoMesh._intersections](../../../georef/photomesh.py#L238) × 1,024 | 按调用逐点查询已建好的索引。仍有 1,024 次求交，若调用方已有一批点，应先评估复用纵剖面的批量入口。 |
| 相机帧计划<br>`tour-48` | 32.763 → 19.255 | [_camera_frame](../../../scripts/formo_workbench.py#L369) × 6,920<br>[Run.at](../../../core/scene_animation.py#L209) × 6,881 | 根据时间、停顿和转场计算相机状态。还需保持每帧的顺序、独立性和浮点规则。 |
| 回放历史<br>`archiverestore-56` | 6.188 → 15.173 | [Mesh._has_packed_positions](../../../core/mesh.py#L1318) × 4<br>[History._in_command_mesh](../../../core/history.py#L982) × 2 | 恢复已经存在的对象图和前后状态。只测撤销重做，新建原生记录不在此区间。 |
| 相机帧计划<br>`tourmany-600` | 32.281 → 15.089 | [_camera_frame](../../../scripts/formo_workbench.py#L369) × 3,813<br>[Run.at](../../../core/scene_animation.py#L209) × 3,809 | 根据时间、停顿和转场计算相机状态。还需保持每帧的顺序、独立性和浮点规则。 |
| 回放历史<br>`archivejump-40` | 8.689 → 8.039 | [Mesh._has_packed_positions](../../../core/mesh.py#L1318) × 12<br>[History._in_command_mesh](../../../core/history.py#L982) × 6 | 恢复已经存在的对象图和前后状态。只测撤销重做，新建原生记录不在此区间。 |
| 水印摘要<br>`marksmetatiny-256` | 9.806 → 6.618 | [Watermark.to_dict](../../../core/watermark.py#L54) × 2,048<br>[format_scale](../../../core/composition.py#L42) × 128 | 仅生成图像引用和元数据。没有合成像素，也不重复复制完整图像。 |
| 图纸引用<br>`paperframe-672` | 15.119 → 6.377 | [format_scale](../../../core/composition.py#L42) × 691<br>[Sheets._id](../../../scripts/workbench_sheets.py#L144) × 683 | 读取视图引用、比例和标识。与需要搜索空位的图框放置分开。 |
| 水印摘要<br>`marksmeta-8` | 1.472 → 1.412 | [format_scale](../../../core/composition.py#L42) × 128<br>[Watermark.to_dict](../../../core/watermark.py#L54) × 64 | 仅生成图像引用和元数据。没有合成像素，也不重复复制完整图像。 |
| 边标志<br>`erasering-1024` | 53.550 → 1.152 | [layer_of](../../../core/layers.py#L1946) × 1,024<br>[Scene._face_hidden](../../../core/scene.py#L370) × 1,024 | 分别隐藏一条边和柔化一整圈。处理对象、可编辑性和边标志。混合删除另测，不能据此推断它也不走内核。 |
| 材质配方<br>`recoattexresize-128` | 1.924 → 0.850 | [walk](../../../core/outliner.py#L23) × 514<br>[EditTexturedMaterialCommand.edited](../../../core/history.py#L2482) × 265 | 按面原有贴图调整尺寸，保存原登记和可变引用。与像素级改色的收益和风险不同。 |
| 照片回复<br>`camerareply-192` | 7.428 → 0.732 | [PhotoMatch.aspect](../../../core/photo_match.py#L156) × 192<br>[saved_view_pose](../../../scripts/formo_workbench.py#L378) × 192 | 已保存的照片复用有效的标定结果。换照片或更改标定点仍需重新计算。 |
| 选择与元数据<br>`targetcold-64` | 12.828 → 0.503 | [format_scale](../../../core/composition.py#L42) × 16<br>[Edge.other](../../../core/mesh.py#L183) × 12 | 按 ID 查已发布对象，取边界并发回选择元数据。预先建档或刷新几何不在计时内。避免每次反查重建整张表。 |
| 样式设置<br>`lookactiveloop-144` | 74.327 → 0.299 | [_clamped](../../../core/style.py#L323) × 72<br>[_pixel_value](../../../core/style.py#L299) × 42 | 控制样式、分窗和历史，避免为只改显示的命令遍历模型。 |
| 重复读取纵剖面<br>`gradecachedcsv-100` | 8.709 → 0.257 | [walk](../../../core/outliner.py#L23) × 2<br>[_entry](../../../scripts/workbench_terrain.py#L31) × 2 | 计时前生成过报告。相同版本再次读取或输出 CSV 时复用高程。首次生成见 graderead。 |
| 样式设置<br>`look-160` | 7.274 → 0.254 | [_clamped](../../../core/style.py#L323) × 36<br>[_pixel_value](../../../core/style.py#L299) × 21 | 控制样式、分窗和历史，避免为只改显示的命令遍历模型。 |
| 边标志<br>`erasehide-64` | 24.222 → 0.224 | [_marked](../../../core/openings.py#L1491) × 2<br>[context_groups](../../../core/openings.py#L1477) × 2 | 分别隐藏一条边和柔化一整圈。处理对象、可编辑性和边标志。混合删除另测，不能据此推断它也不走内核。 |
| 样式设置<br>`lookactivepaneloop-96` | 52.610 → 0.205 | [_clamped](../../../core/style.py#L323) × 12<br>[_pixel_value](../../../core/style.py#L299) × 7 | 控制样式、分窗和历史，避免为只改显示的命令遍历模型。 |
| 选择与元数据<br>`targets-64` | 12.448 → 0.201 | [format_scale](../../../core/composition.py#L42) × 16<br>[Edge.other](../../../core/mesh.py#L183) × 12 | 按 ID 查已发布对象，取边界并发回选择元数据。预先建档或刷新几何不在计时内。避免每次反查重建整张表。 |
| 图层与历史<br>`guardlayeractivecolor-56` | 312.683 → 0.153 | [Scene.content_version](../../../core/scene.py#L911) × 6<br>[Scene.layer](../../../core/scene.py#L307) × 6 | 变更颜色或增加图层后回放历史。没有新绘制对象，省去无关的几何捕获与三角化。 |
| 图层与历史<br>`guardlayer-48` | 9.616 → 0.150 | [Scene.content_version](../../../core/scene.py#L911) × 6<br>[History._edits_layer_settings](../../../core/history.py#L899) × 3 | 变更颜色或增加图层后回放历史。没有新绘制对象，省去无关的几何捕获与三角化。 |
| 参考点<br>`guideactive-64` | 172.511 → 0.134 | [_marked](../../../core/openings.py#L1491) × 2<br>[context_groups](../../../core/openings.py#L1477) × 2 | 只追加一个参考点，按当前层归档。无需为本次操作扫描全部已有几何。 |
| 重复读取纵剖面<br>`gradecached-100` | 8.529 → 0.134 | [walk](../../../core/outliner.py#L23) × 2<br>[_entry](../../../scripts/workbench_terrain.py#L31) × 2 | 计时前生成过报告。相同版本再次读取或输出 CSV 时复用高程。首次生成见 graderead。 |
