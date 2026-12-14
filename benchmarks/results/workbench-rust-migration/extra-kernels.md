# 在工作台和性能样本以外核对调用

[公开内核入口](kernel-map.md) · [逐项明细与调用点](extra-kernels.tsv) · [生产回放](production-replays.tsv) · [功能归属](domains.md)

工作台分派和 250 项性能负载观测到 201 个公开函数或类中的 142 个。在其余 59 个中，只跟踪有建模或适配层直接引用的函数。测试直接调用原生扩展的次数没有计入。这里仅补充调用关系，不改变工作台的触达数或性能计算。

从原有的共用建模测试里选 96 个模块分 18 批串行复测，1,644 项通过，0 项跳过，0 项预期失败，0 项未选。以 CPython 监控事件核对真实扩展函数身份，记录所在应用文件、函数、行号和关联测试。初始化阶段和执行函数内的调用分列。同一测试可以多次调用一个入口。事件计数不是独立的正确性样本数。

补充观察到 18 个入口，其中 6 个是本轮新增。两类工作台记录与这组建模测试合计触达 160 个。还有 10 个存在宿主引用但在这些记录里没有出现，26 个只查到旧视图直接引用，5 个未找到直接属性引用。这里的静态分类只看调用属性，字符串、运行时获取、第三方插件和仅从测试调用仍需另查。

## 由应用代码调用的补充样本

| 入口 | 变动 | 模块顶层 | 函数体 | 正常返回 | 抛错 | 调用点示例 |
|---|---|---:|---:|---:|---:|---|
| `fusion_key` | 新增 | 0 | 36 | 36 | 0 | [formats/fuse.py:31](../../../formats/fuse.py#L31) |
| `shell_volume` | 新增 | 0 | 2 | 2 | 0 | [core/bim.py:224](../../../core/bim.py#L224) |
| `sweep_preview_walls` | 新增 | 0 | 4 | 4 | 0 | [core/sweep.py:315](../../../core/sweep.py#L315) |
| `terrain_weight` | 新增 | 0 | 6 | 4 | 2 | [core/terrain_mesh.py:208](../../../core/terrain_mesh.py#L208) |
| `texture_basis` | 新增 | 0 | 11 | 11 | 0 | [core/texture.py:258](../../../core/texture.py#L258) |
| `utm_constants` | 新增 | 18 | 0 | 18 | 0 | [georef/datum.py:38](../../../georef/datum.py#L38) |
| `clip_projected_crossings` | 原有 | 0 | 4 | 4 | 0 | [core/intersect.py:121](../../../core/intersect.py#L121) |
| `clip_section_triangle_planes` | 原有 | 0 | 73 | 73 | 0 | [core/hlr.py:482](../../../core/hlr.py#L482) |
| `coplanar_face_rows` | 原有 | 0 | 29 | 29 | 0 | [core/cap_rebuild.py:908](../../../core/cap_rebuild.py#L908) |
| `drawing_edge_rows` | 原有 | 0 | 45 | 45 | 0 | [core/hlr.py:218](../../../core/hlr.py#L218) |
| `edge_grid_bins` | 原有 | 0 | 31 | 31 | 0 | [core/edge_grid.py:111](../../../core/edge_grid.py#L111) |
| `edge_grid_near` | 原有 | 0 | 820 | 820 | 0 | [core/edge_grid.py:166](../../../core/edge_grid.py#L166) |
| `face_crossings` | 原有 | 0 | 18 | 18 | 0 | [core/intersect.py:103](../../../core/intersect.py#L103) |
| `hidden_line_runs` | 原有 | 0 | 96 | 96 | 0 | [core/hlr.py:892](../../../core/hlr.py#L892) |
| `nested_hole_faces` | 原有 | 0 | 6 | 6 | 0 | [core/lazy_mesh.py:149](../../../core/lazy_mesh.py#L149) |
| `px_near_sorted` | 原有 | 0 | 372 | 372 | 0 | [tools/pushpull.py:2367](../../../tools/pushpull.py#L2367) |
| `segment_distances` | 原有 | 0 | 321 | 321 | 0 | [core/edge_grid.py:212](../../../core/edge_grid.py#L212) |
| `segment_hits` | 原有 | 0 | 323 | 323 | 0 | [core/snap.py:1503](../../../core/snap.py#L1503) |

## 尚未观察到的入口

- **有宿主引用**（10） `covering_triangles`、`orientation_probe`、`projected_on_segment`、`pushpull_region_crosses_fold`、`qt_px_near`、`snap_ext_maybe`、`snap_feet_near`、`snap_line_hits`、`snap_on_segment`、`solid_triangles`。
- **仅旧视图**（26） `GlReplay`、`InstanceProto`、`InstanceSet`、`MovePreview`、`OcclusionSpanIndex`、`RayFaceHits`、`boxes_near_px`、`draw_buffers`、`face_geometry`、`nearest_within`、`occlusion_span_rows`、`occlusion_unit_rays`、`placed_pick_geometry`、`points_near_px`、`preview_faces_bake`、`preview_sweep_bake`、`preview_sweep_lines`、`project_px`、`qt_dot_rows`、`qt_world_boxes`、`ray_boxes_meet`、`ray_dot3_probe`、`ray_face_min`、`ray_tris`、`shade_factors`、`textured_faces_bake`。
- **无直接引用**（5） `earcut`、`erase_face_rows`、`marquee_box_sides`、`occlusion_span`、`qt_vector_probe`。

监控范围限于静态定位到的应用文件。测试收集、模块加载和具体测试里的调用都保留。记录到抛错也可能来自有意覆盖非法输入。未触达不表示代码无效，不能据此删除兼容入口。
