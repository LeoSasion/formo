# 现有 Rust 计算入口

下表只计入工作台分派与 250 个性能负载。其他入口的建模测试调用、初始化和静态引用请见[补充核对](extra-kernels.md)。

`formo_core` 在基线登记 83 个公开函数和类，本轮新增 118 个，移除 0 个。末版 201 个入口中，有 142 个在工作台分派或 250 项负载的实测范围内出现。按入口统计，不把它折算成产品的迁移百分比。

当前实现优先复用同一个建模扩展。函数名链接指向主要实现或绑定文件，入口的注册位置与 Python 引用见[末版静态表](native-current.tsv)。类的方法计入类本身，工厂生成的 PhotoFrame 方法并入 photo_frame。沿用表示导出名保留，内部实现可能已经改变。

负载数来自[独立调用计数](boundaries.tsv)，不含计时段外的构造与校验。命令和动作数按[入口追踪](native-trace.tsv)分别去重，包含回复和命令触发的其他阶段，不能相加。只有静态引用或未见调用的入口需要更多样例才能判断使用情况，不能直接认定可以删除。

[按符号查两版调用总数、负载名、方法和调用者](kernel-map.tsv) · [按功能查命令](domains.md) · [跨语言开销](flow-costs.md) · [路线图](../../../docs/workbench-rust-migration.md)

[顶点、焊点与拓扑装配](#k0) · [面、平面图与三角化](#k1) · [曲线、吸附与建模工具](#k2) · [实体与定向](#k3) · [历史、场景和图层](#k4) · [工程、快照与导入导出](#k5) · [纹理与颜色](#k6) · [尺寸、纸张与场地](#k7) · [剖面、隐线与图案](#k8) · [视口数据、绘制与拾取](#k9)

<a id="k0"></a>

## 顶点、焊点与拓扑装配

| 导出 | 注册 | 证据 | 负载数 | 命令数 | 动作数 |
|---|---|---|---:|---:|---:|
| [`fusion_area`](../../../rust/formo_core/src/fusion.rs) | 新增函数 | 负载与分派 | 10 | 0 | 1 |
| [`fusion_edge_sources`](../../../rust/formo_core/src/fusion.rs) | 新增函数 | 负载 | 1 | 0 | 0 |
| [`fusion_key`](../../../rust/formo_core/src/fusion.rs) | 新增函数 | 仅静态线索 | 0 | 0 | 0 |
| [`fusion_keys`](../../../rust/formo_core/src/fusion.rs) | 新增函数 | 负载 | 3 | 0 | 0 |
| [`fusion_shapes`](../../../rust/formo_core/src/fusion.rs) | 新增函数 | 负载与分派 | 10 | 0 | 2 |
| [`JunctionIndex`](../../../rust/formo_core/src/junction.rs) | 沿用类 | 负载与分派 | 19 | 9 | 2 |
| [`checkpoint_positions`](../../../rust/formo_core/src/mesh_plan.rs) | 新增函数 | 负载与分派 | 38 | 3 | 1 |
| [`dae_indices`](../../../rust/formo_core/src/mesh_plan.rs) | 新增函数 | 负载与分派 | 1 | 0 | 0 |
| [`drawing_part`](../../../rust/formo_core/src/mesh_plan.rs) | 新增函数 | 负载 | 1 | 0 | 0 |
| [`first_use_indices`](../../../rust/formo_core/src/mesh_plan.rs) | 沿用函数 | 负载与分派 | 1 | 0 | 0 |
| [`first_use_objects`](../../../rust/formo_core/src/mesh_plan.rs) | 新增函数 | 负载与分派 | 7 | 2 | 4 |
| [`fusion_neighbours`](../../../rust/formo_core/src/mesh_plan.rs) | 新增函数 | 负载与分派 | 10 | 0 | 2 |
| [`glyph_wall_seams`](../../../rust/formo_core/src/mesh_plan.rs) | 新增函数 | 负载与分派 | 1 | 0 | 1 |
| [`mesh_debris`](../../../rust/formo_core/src/mesh_plan.rs) | 新增函数 | 负载与分派 | 17 | 6 | 1 |
| [`nested_hole_faces`](../../../rust/formo_core/src/mesh_plan.rs) | 沿用函数 | 仅静态线索 | 0 | 0 | 0 |
| [`ordered_chain`](../../../rust/formo_core/src/mesh_plan.rs) | 新增函数 | 负载与分派 | 3 | 0 | 4 |
| [`ordered_region_plan`](../../../rust/formo_core/src/mesh_plan.rs) | 新增函数 | 负载与分派 | 34 | 6 | 6 |
| [`owns_paint_targets`](../../../rust/formo_core/src/mesh_plan.rs) | 新增函数 | 负载与分派 | 1 | 0 | 1 |
| [`placement_triangles`](../../../rust/formo_core/src/mesh_plan.rs) | 新增函数 | 负载与分派 | 8 | 0 | 1 |
| [`planned_topology`](../../../rust/formo_core/src/mesh_plan.rs) | 沿用函数 | 负载与分派 | 15 | 0 | 4 |
| [`regular_curve`](../../../rust/formo_core/src/mesh_plan.rs) | 新增函数 | 负载与分派 | 3 | 0 | 4 |
| [`smooth_edge_indices`](../../../rust/formo_core/src/mesh_plan.rs) | 新增函数 | 负载与分派 | 10 | 0 | 1 |
| [`strict_polygons`](../../../rust/formo_core/src/mesh_plan.rs) | 新增函数 | 负载与分派 | 1 | 0 | 0 |
| [`welded_boundaries`](../../../rust/formo_core/src/mesh_plan.rs) | 新增函数 | 负载与分派 | 19 | 4 | 2 |
| [`EraseFaceQuery`](../../../rust/formo_core/src/segment_faces.rs) | 新增类 | 负载 | 2 | 0 | 0 |
| [`GroupCutQuery`](../../../rust/formo_core/src/segment_faces.rs) | 新增类 | 负载与分派 | 9 | 1 | 1 |
| [`SegmentFaces`](../../../rust/formo_core/src/segment_faces.rs) | 沿用类 | 负载与分派 | 1 | 2 | 1 |
| [`erase_face_rows`](../../../rust/formo_core/src/segment_faces.rs) | 沿用函数 | 未见调用 | 0 | 0 | 0 |
| [`WeldedPointIndex`](../../../rust/formo_core/src/weld.rs) | 新增类 | 负载与分派 | 22 | 4 | 2 |
| [`cut_indices`](../../../rust/formo_core/src/weld.rs) | 新增函数 | 负载 | 1 | 0 | 0 |
| [`first_rounded_points`](../../../rust/formo_core/src/weld.rs) | 新增函数 | 负载与分派 | 1 | 1 | 0 |
| [`motion_plan`](../../../rust/formo_core/src/weld.rs) | 新增函数 | 负载与分派 | 11 | 7 | 1 |
| [`motion_targets`](../../../rust/formo_core/src/weld.rs) | 新增函数 | 负载与分派 | 4 | 0 | 1 |
| [`plane_corner_updates`](../../../rust/formo_core/src/weld.rs) | 新增函数 | 负载与分派 | 2 | 0 | 1 |
| [`probe_neighbour`](../../../rust/formo_core/src/weld.rs) | 新增函数 | 负载与分派 | 33 | 11 | 3 |
| [`registered_rows`](../../../rust/formo_core/src/weld.rs) | 新增函数 | 负载 | 2 | 0 | 0 |
| [`survey_runs`](../../../rust/formo_core/src/weld.rs) | 新增函数 | 负载与分派 | 3 | 0 | 1 |
| [`weld_cells`](../../../rust/formo_core/src/weld.rs) | 新增函数 | 负载与分派 | 21 | 4 | 3 |
| [`weld_points`](../../../rust/formo_core/src/weld.rs) | 沿用函数 | 负载与分派 | 15 | 0 | 4 |

<a id="k1"></a>

## 面、平面图与三角化

| 导出 | 注册 | 证据 | 负载数 | 命令数 | 动作数 |
|---|---|---|---:|---:|---:|
| [`arrangement_cycles`](../../../rust/formo_core/src/arrangement.rs) | 新增函数 | 负载与分派 | 14 | 5 | 2 |
| [`arrangement_graph_rows`](../../../rust/formo_core/src/arrangement.rs) | 沿用函数 | 负载与分派 | 14 | 5 | 2 |
| [`PlaneEdges`](../../../rust/formo_core/src/cap_rebuild.rs) | 新增类 | 负载与分派 | 1 | 1 | 0 |
| [`PlaneFaces`](../../../rust/formo_core/src/cap_rebuild.rs) | 新增类 | 负载与分派 | 1 | 1 | 0 |
| [`coplanar_face_rows`](../../../rust/formo_core/src/cap_rebuild.rs) | 沿用函数 | 仅静态线索 | 0 | 0 | 0 |
| [`plane_crease_mask`](../../../rust/formo_core/src/cap_rebuild.rs) | 沿用函数 | 负载与分派 | 1 | 1 | 0 |
| [`covering_faces`](../../../rust/formo_core/src/coverage.rs) | 新增函数 | 负载与分派 | 7 | 2 | 1 |
| [`covering_triangles`](../../../rust/formo_core/src/coverage.rs) | 沿用函数 | 仅静态线索 | 0 | 0 | 0 |
| [`earcut`](../../../rust/formo_core/src/earcut.rs) | 沿用函数 | 未见调用 | 0 | 0 | 0 |
| [`earcut_rows`](../../../rust/formo_core/src/earcut.rs) | 新增函数 | 负载与分派 | 2 | 0 | 1 |
| [`export_quad_positions`](../../../rust/formo_core/src/facegeom.rs) | 新增函数 | 负载与分派 | 2 | 1 | 0 |
| [`export_triangle_positions`](../../../rust/formo_core/src/facegeom.rs) | 新增函数 | 负载与分派 | 2 | 1 | 3 |
| [`face_geometry`](../../../rust/formo_core/src/facegeom.rs) | 沿用函数 | 仅旧视图静态引用 | 0 | 0 | 0 |
| [`heal_face_geometry`](../../../rust/formo_core/src/facegeom.rs) | 沿用函数 | 负载与分派 | 7 | 8 | 1 |
| [`orientation_probe`](../../../rust/formo_core/src/facegeom.rs) | 沿用函数 | 仅静态线索 | 0 | 0 | 0 |
| [`qt_dot_rows`](../../../rust/formo_core/src/facegeom.rs) | 沿用函数 | 仅旧视图静态引用 | 0 | 0 | 0 |
| [`qt_matching_hypot`](../../../rust/formo_core/src/facegeom.rs) | 新增函数 | 负载与分派 | 37 | 2 | 3 |
| [`qt_vector_probe`](../../../rust/formo_core/src/facegeom.rs) | 沿用函数 | 未见调用 | 0 | 0 | 0 |
| [`triangulate_faces`](../../../rust/formo_core/src/facegeom.rs) | 沿用函数 | 负载与分派 | 34 | 6 | 14 |
| [`warped_faces`](../../../rust/formo_core/src/facegeom.rs) | 新增函数 | 负载与分派 | 4 | 4 | 1 |
| [`faces_view`](../../../rust/formo_core/src/facesview.rs) | 沿用函数 | 负载与分派 | 6 | 0 | 1 |
| [`clip_projected_crossings`](../../../rust/formo_core/src/intersect.rs) | 沿用函数 | 仅静态线索 | 0 | 0 | 0 |
| [`face_crossings`](../../../rust/formo_core/src/intersect.rs) | 沿用函数 | 仅静态线索 | 0 | 0 | 0 |
| [`Outline2D`](../../../rust/formo_core/src/outline.rs) | 新增类 | 负载与分派 | 10 | 4 | 1 |
| [`offset_contacts`](../../../rust/formo_core/src/outline.rs) | 新增函数 | 负载与分派 | 1 | 0 | 1 |
| [`projected_on_segment`](../../../rust/formo_core/src/outline.rs) | 新增函数 | 仅静态线索 | 0 | 0 | 0 |

<a id="k2"></a>

## 曲线、吸附与建模工具

| 导出 | 注册 | 证据 | 负载数 | 命令数 | 动作数 |
|---|---|---|---:|---:|---:|
| [`curve_junction_cuts`](../../../rust/formo_core/src/curve_parts.rs) | 新增函数 | 负载 | 1 | 0 | 0 |
| [`curve_partitions`](../../../rust/formo_core/src/curve_parts.rs) | 新增函数 | 负载与分派 | 2 | 2 | 1 |
| [`tag_curve_paths`](../../../rust/formo_core/src/curve_tag.rs) | 新增函数 | 负载与分派 | 2 | 2 | 1 |
| [`bevel_patch`](../../../rust/formo_core/src/fillet.rs) | 新增函数 | 负载 | 1 | 0 | 0 |
| [`MergeBoxes`](../../../rust/formo_core/src/plan_boxes.rs) | 新增类 | 负载与分派 | 5 | 0 | 1 |
| [`PlanBoxes`](../../../rust/formo_core/src/plan_boxes.rs) | 新增类 | 负载与分派 | 9 | 6 | 1 |
| [`PushEdgeBoxes`](../../../rust/formo_core/src/pushpull.rs) | 新增类 | 负载与分派 | 6 | 1 | 1 |
| [`push_lateral_limit`](../../../rust/formo_core/src/pushpull.rs) | 新增函数 | 负载与分派 | 1 | 1 | 0 |
| [`pushpull_isolated_prism_levels`](../../../rust/formo_core/src/pushpull_folds.rs) | 沿用函数 | 负载与分派 | 2 | 1 | 1 |
| [`pushpull_protected_risers`](../../../rust/formo_core/src/pushpull_folds.rs) | 沿用函数 | 分派 | 0 | 1 | 1 |
| [`pushpull_region_crosses_fold`](../../../rust/formo_core/src/pushpull_folds.rs) | 沿用函数 | 仅静态线索 | 0 | 0 | 0 |
| [`px_near_sorted`](../../../rust/formo_core/src/snap.rs) | 沿用函数 | 仅静态线索 | 0 | 0 | 0 |
| [`qt_px_near`](../../../rust/formo_core/src/snap.rs) | 沿用函数 | 仅静态线索 | 0 | 0 | 0 |
| [`segment_approach`](../../../rust/formo_core/src/snap.rs) | 新增函数 | 负载与分派 | 2 | 5 | 1 |
| [`segment_contacts`](../../../rust/formo_core/src/snap.rs) | 新增函数 | 负载与分派 | 10 | 2 | 1 |
| [`segment_hits`](../../../rust/formo_core/src/snap.rs) | 沿用函数 | 仅静态线索 | 0 | 0 | 0 |
| [`snap_ext_maybe`](../../../rust/formo_core/src/snap.rs) | 沿用函数 | 仅静态线索 | 0 | 0 | 0 |
| [`snap_feet_near`](../../../rust/formo_core/src/snap.rs) | 沿用函数 | 仅静态线索 | 0 | 0 | 0 |
| [`snap_line_hits`](../../../rust/formo_core/src/snap.rs) | 沿用函数 | 仅静态线索 | 0 | 0 | 0 |
| [`snap_on_segment`](../../../rust/formo_core/src/snap.rs) | 沿用函数 | 仅静态线索 | 0 | 0 | 0 |
| [`sweep_preview_walls`](../../../rust/formo_core/src/sweep.rs) | 新增函数 | 仅静态线索 | 0 | 0 | 0 |
| [`sweep_project`](../../../rust/formo_core/src/sweep.rs) | 新增函数 | 分派 | 0 | 1 | 0 |
| [`sweep_project_preview`](../../../rust/formo_core/src/sweep.rs) | 新增函数 | 负载与分派 | 1 | 0 | 1 |
| [`sweep_wall_indices`](../../../rust/formo_core/src/sweep.rs) | 新增函数 | 负载与分派 | 2 | 1 | 0 |

<a id="k3"></a>

## 实体与定向

| 导出 | 注册 | 证据 | 负载数 | 命令数 | 动作数 |
|---|---|---|---:|---:|---:|
| [`OrientationTris`](../../../rust/formo_core/src/orientation.rs) | 沿用类 | 负载与分派 | 6 | 3 | 1 |
| [`face_incidence`](../../../rust/formo_core/src/orientation.rs) | 沿用函数 | 负载与分派 | 7 | 3 | 2 |
| [`incoherent_shell_components`](../../../rust/formo_core/src/orientation.rs) | 沿用函数 | 负载与分派 | 6 | 3 | 1 |
| [`winding_conflicts`](../../../rust/formo_core/src/orientation.rs) | 新增函数 | 负载与分派 | 1 | 0 | 1 |
| [`ParityTris`](../../../rust/formo_core/src/parity.rs) | 沿用类 | 负载与分派 | 1 | 1 | 0 |
| [`RayFaceHits`](../../../rust/formo_core/src/rays.rs) | 沿用类 | 仅旧视图静态引用 | 0 | 0 | 0 |
| [`ray_dot3_probe`](../../../rust/formo_core/src/rays.rs) | 沿用函数 | 仅旧视图静态引用 | 0 | 0 | 0 |
| [`ray_face_min`](../../../rust/formo_core/src/rays.rs) | 沿用函数 | 仅旧视图静态引用 | 0 | 0 | 0 |
| [`ray_tris`](../../../rust/formo_core/src/rays.rs) | 沿用函数 | 仅旧视图静态引用 | 0 | 0 | 0 |
| [`shell_closed`](../../../rust/formo_core/src/shell.rs) | 新增函数 | 负载与分派 | 8 | 0 | 6 |
| [`shell_totals`](../../../rust/formo_core/src/shell.rs) | 新增函数 | 负载与分派 | 4 | 0 | 5 |
| [`shell_volume`](../../../rust/formo_core/src/shell.rs) | 新增函数 | 仅静态线索 | 0 | 0 | 0 |
| [`skin_moments`](../../../rust/formo_core/src/shell.rs) | 新增函数 | 负载与分派 | 1 | 0 | 1 |
| [`solid_edge_sources`](../../../rust/formo_core/src/solid_edges.rs) | 新增函数 | 负载 | 1 | 0 | 0 |
| [`solid_ring_edits`](../../../rust/formo_core/src/solid_mesh.rs) | 新增函数 | 负载与分派 | 3 | 0 | 1 |
| [`solid_shell`](../../../rust/formo_core/src/solid_mesh.rs) | 新增函数 | 负载与分派 | 3 | 0 | 1 |
| [`solid_triangles`](../../../rust/formo_core/src/solid_mesh.rs) | 新增函数 | 仅静态线索 | 0 | 0 | 0 |

<a id="k4"></a>

## 历史、场景和图层

| 导出 | 注册 | 证据 | 负载数 | 命令数 | 动作数 |
|---|---|---|---:|---:|---:|
| [`LayerCoverage`](../../../rust/formo_core/src/layer_geometry.rs) | 新增类 | 负载 | 1 | 0 | 0 |
| [`LayerSegments`](../../../rust/formo_core/src/layer_geometry.rs) | 新增类 | 负载与分派 | 1 | 2 | 0 |
| [`folder_links`](../../../rust/formo_core/src/membership.rs) | 新增函数 | 负载与分派 | 3 | 4 | 0 |
| [`import_changes`](../../../rust/formo_core/src/membership.rs) | 新增函数 | 负载与分派 | 10 | 0 | 2 |
| [`removal_slots`](../../../rust/formo_core/src/membership.rs) | 新增函数 | 负载 | 2 | 0 | 0 |
| [`revise_import`](../../../rust/formo_core/src/membership.rs) | 新增函数 | 负载与分派 | 3 | 2 | 1 |

<a id="k5"></a>

## 工程、快照与导入导出

| 导出 | 注册 | 证据 | 负载数 | 命令数 | 动作数 |
|---|---|---|---:|---:|---:|
| [`gltf_primitive`](../../../rust/formo_core/src/gltf.rs) | 新增函数 | 负载与分派 | 1 | 0 | 1 |
| [`ifc_body`](../../../rust/formo_core/src/ifc.rs) | 新增函数 | 负载与分派 | 1 | 0 | 1 |
| [`json_mesh_blocks`](../../../rust/formo_core/src/jsondoc.rs) | 沿用函数 | 负载与分派 | 5 | 0 | 2 |
| [`ObjMesh`](../../../rust/formo_core/src/obj.rs) | 沿用类 | 负载与分派 | 1 | 0 | 0 |
| [`binary_facets`](../../../rust/formo_core/src/stl.rs) | 沿用函数 | 负载与分派 | 2 | 0 | 1 |
| [`binary_stl_points`](../../../rust/formo_core/src/stl.rs) | 新增函数 | 负载 | 3 | 0 | 0 |
| [`IgzPlanEncoder`](../../../rust/formo_core/src/workbench_geometry_json.rs) | 新增类 | 负载与分派 | 5 | 0 | 1 |
| [`workbench_geometry_json`](../../../rust/formo_core/src/workbench_geometry_json.rs) | 沿用函数 | 负载与分派 | 21 | 0 | 7 |
| [`workbench_placement_points`](../../../rust/formo_core/src/workbench_geometry_json.rs) | 新增函数 | 负载与分派 | 10 | 0 | 1 |

<a id="k6"></a>

## 纹理与颜色

| 导出 | 注册 | 证据 | 负载数 | 命令数 | 动作数 |
|---|---|---|---:|---:|---:|
| [`surface_paint`](../../../rust/formo_core/src/paint.rs) | 新增函数 | 负载与分派 | 26 | 0 | 10 |
| [`swatch_bytes`](../../../rust/formo_core/src/paint.rs) | 新增函数 | 负载与分派 | 12 | 0 | 10 |
| [`UvTransform`](../../../rust/formo_core/src/texture.rs) | 新增类 | 负载与分派 | 10 | 2 | 0 |
| [`pin_corners`](../../../rust/formo_core/src/texture.rs) | 新增函数 | 负载 | 3 | 0 | 0 |
| [`pin_texture`](../../../rust/formo_core/src/texture.rs) | 新增函数 | 负载 | 3 | 0 | 0 |
| [`pin_transverse`](../../../rust/formo_core/src/texture.rs) | 新增函数 | 负载 | 3 | 0 | 0 |
| [`texture_axes`](../../../rust/formo_core/src/texture.rs) | 新增函数 | 负载与分派 | 3 | 1 | 6 |
| [`texture_basis`](../../../rust/formo_core/src/texture.rs) | 新增函数 | 仅静态线索 | 0 | 0 | 0 |
| [`texture_triangle`](../../../rust/formo_core/src/texture.rs) | 新增函数 | 负载与分派 | 1 | 0 | 3 |
| [`texture_triangle_dots`](../../../rust/formo_core/src/texture.rs) | 新增函数 | 分派 | 0 | 0 | 3 |
| [`texture_cutout`](../../../rust/formo_core/src/tint.rs) | 新增函数 | 负载与分派 | 4 | 0 | 2 |
| [`texture_sample`](../../../rust/formo_core/src/tint.rs) | 新增函数 | 负载 | 2 | 0 | 0 |
| [`tint_rgba`](../../../rust/formo_core/src/tint.rs) | 新增函数 | 负载与分派 | 8 | 0 | 1 |

<a id="k7"></a>

## 尺寸、纸张与场地

| 导出 | 注册 | 证据 | 负载数 | 命令数 | 动作数 |
|---|---|---|---:|---:|---:|
| [`utm_constants`](../../../rust/formo_core/src/datum.rs) | 新增函数 | 仅静态线索 | 0 | 0 | 0 |
| [`utm_factors`](../../../rust/formo_core/src/datum.rs) | 新增函数 | 负载与分派 | 3 | 0 | 3 |
| [`utm_project`](../../../rust/formo_core/src/datum.rs) | 新增函数 | 负载与分派 | 3 | 2 | 5 |
| [`dimension_rows`](../../../rust/formo_core/src/dimension.rs) | 新增函数 | 负载与分派 | 6 | 1 | 5 |
| [`sheet_dimension_bounds`](../../../rust/formo_core/src/dimension.rs) | 新增函数 | 负载与分派 | 4 | 0 | 3 |
| [`first_sheet_slot`](../../../rust/formo_core/src/paper.rs) | 新增函数 | 负载 | 2 | 0 | 0 |
| [`photo_frame`](../../../rust/formo_core/src/photo.rs) | 新增函数 | 负载与分派 | 5 | 0 | 4 |
| [`profile_cells`](../../../rust/formo_core/src/terrain.rs) | 新增函数 | 负载与分派 | 4 | 1 | 3 |
| [`profile_point`](../../../rust/formo_core/src/terrain.rs) | 新增函数 | 负载 | 1 | 0 | 0 |
| [`profile_stations`](../../../rust/formo_core/src/terrain.rs) | 新增函数 | 负载与分派 | 4 | 1 | 3 |
| [`survey_delaunay`](../../../rust/formo_core/src/terrain.rs) | 新增函数 | 负载与分派 | 1 | 0 | 2 |
| [`terrain_faces`](../../../rust/formo_core/src/terrain.rs) | 新增函数 | 负载与分派 | 2 | 1 | 1 |
| [`terrain_intersections`](../../../rust/formo_core/src/terrain.rs) | 新增函数 | 负载与分派 | 2 | 1 | 1 |
| [`terrain_lifts`](../../../rust/formo_core/src/terrain.rs) | 新增函数 | 负载与分派 | 1 | 0 | 1 |
| [`terrain_projections`](../../../rust/formo_core/src/terrain.rs) | 新增函数 | 负载与分派 | 2 | 1 | 1 |
| [`terrain_weight`](../../../rust/formo_core/src/terrain.rs) | 新增函数 | 仅静态线索 | 0 | 0 | 0 |
| [`inch_parts`](../../../rust/formo_core/src/units.rs) | 新增函数 | 负载与分派 | 5 | 0 | 3 |

<a id="k8"></a>

## 剖面、隐线与图案

| 导出 | 注册 | 证据 | 负载数 | 命令数 | 动作数 |
|---|---|---|---:|---:|---:|
| [`clip_hatch_marks`](../../../rust/formo_core/src/hatch.rs) | 新增函数 | 负载与分派 | 22 | 0 | 3 |
| [`HlrOccluders`](../../../rust/formo_core/src/hlr.rs) | 沿用类 | 负载与分派 | 3 | 0 | 1 |
| [`hidden_line_runs`](../../../rust/formo_core/src/hlr_hidden.rs) | 沿用函数 | 仅静态线索 | 0 | 0 | 0 |
| [`merge_collinear`](../../../rust/formo_core/src/hlr_merge.rs) | 沿用函数 | 负载与分派 | 3 | 0 | 1 |
| [`drawing_edge_rows`](../../../rust/formo_core/src/hlr_mesh.rs) | 沿用函数 | 仅静态线索 | 0 | 0 | 0 |
| [`clip_section_edge_planes`](../../../rust/formo_core/src/hlr_section.rs) | 沿用函数 | 负载与分派 | 1 | 0 | 1 |
| [`clip_section_edges`](../../../rust/formo_core/src/hlr_section.rs) | 沿用函数 | 负载 | 1 | 0 | 0 |
| [`clip_section_heights`](../../../rust/formo_core/src/hlr_section.rs) | 新增函数 | 负载与分派 | 2 | 0 | 3 |
| [`clip_section_rings`](../../../rust/formo_core/src/hlr_section.rs) | 沿用函数 | 负载与分派 | 1 | 0 | 1 |
| [`clip_section_triangle_planes`](../../../rust/formo_core/src/hlr_section.rs) | 沿用函数 | 仅静态线索 | 0 | 0 | 0 |
| [`clip_section_triangles`](../../../rust/formo_core/src/hlr_section.rs) | 沿用函数 | 负载与分派 | 1 | 0 | 1 |
| [`display_section_edges`](../../../rust/formo_core/src/hlr_section.rs) | 新增函数 | 负载与分派 | 5 | 0 | 3 |
| [`display_section_triangles`](../../../rust/formo_core/src/hlr_section.rs) | 新增函数 | 负载与分派 | 5 | 0 | 3 |
| [`section_loop_rows`](../../../rust/formo_core/src/hlr_section.rs) | 沿用函数 | 负载与分派 | 6 | 0 | 3 |
| [`section_triangle_points`](../../../rust/formo_core/src/hlr_section.rs) | 新增函数 | 负载与分派 | 5 | 0 | 3 |
| [`section_uv_systems`](../../../rust/formo_core/src/hlr_section.rs) | 新增函数 | 负载 | 1 | 0 | 0 |
| [`stable_layer_rows`](../../../rust/formo_core/src/hlr_section.rs) | 沿用函数 | 分派 | 0 | 0 | 2 |
| [`drawing_spans`](../../../rust/formo_core/src/hlr_spans.rs) | 沿用函数 | 负载与分派 | 3 | 0 | 1 |
| [`segment_geometry`](../../../rust/formo_core/src/hlr_spans.rs) | 沿用函数 | 负载与分派 | 3 | 0 | 1 |
| [`hatch_crossings`](../../../rust/formo_core/src/section_fill.rs) | 新增函数 | 负载与分派 | 1 | 0 | 2 |
| [`section_nesting`](../../../rust/formo_core/src/section_fill.rs) | 新增函数 | 负载与分派 | 6 | 0 | 3 |
| [`section_triangles`](../../../rust/formo_core/src/section_fill.rs) | 新增函数 | 负载与分派 | 5 | 0 | 3 |

<a id="k9"></a>

## 视口数据、绘制与拾取

| 导出 | 注册 | 证据 | 负载数 | 命令数 | 动作数 |
|---|---|---|---:|---:|---:|
| [`touching_boxes`](../../../rust/formo_core/src/boxes.rs) | 沿用函数 | 负载与分派 | 7 | 6 | 1 |
| [`draw_buffers`](../../../rust/formo_core/src/draw_bake.rs) | 沿用函数 | 仅旧视图静态引用 | 0 | 0 | 0 |
| [`shade_factors`](../../../rust/formo_core/src/draw_bake.rs) | 沿用函数 | 仅旧视图静态引用 | 0 | 0 | 0 |
| [`GlReplay`](../../../rust/formo_core/src/gltape.rs) | 沿用类 | 仅旧视图静态引用 | 0 | 0 | 0 |
| [`InstanceProto`](../../../rust/formo_core/src/instances.rs) | 沿用类 | 仅旧视图静态引用 | 0 | 0 | 0 |
| [`InstanceSet`](../../../rust/formo_core/src/instances.rs) | 沿用类 | 仅旧视图静态引用 | 0 | 0 | 0 |
| [`placed_pick_geometry`](../../../rust/formo_core/src/instances.rs) | 沿用函数 | 仅旧视图静态引用 | 0 | 0 | 0 |
| [`boxes_near_px`](../../../rust/formo_core/src/lib.rs) | 沿用函数 | 仅旧视图静态引用 | 0 | 0 | 0 |
| [`marquee_box_sides`](../../../rust/formo_core/src/lib.rs) | 沿用函数 | 未见调用 | 0 | 0 | 0 |
| [`nearest_within`](../../../rust/formo_core/src/lib.rs) | 沿用函数 | 仅旧视图静态引用 | 0 | 0 | 0 |
| [`placement_bounds`](../../../rust/formo_core/src/lib.rs) | 新增函数 | 负载与分派 | 14 | 0 | 10 |
| [`points_near_px`](../../../rust/formo_core/src/lib.rs) | 沿用函数 | 仅旧视图静态引用 | 0 | 0 | 0 |
| [`qt_world_boxes`](../../../rust/formo_core/src/lib.rs) | 沿用函数 | 仅旧视图静态引用 | 0 | 0 | 0 |
| [`segment_distances`](../../../rust/formo_core/src/lib.rs) | 沿用函数 | 仅静态线索 | 0 | 0 | 0 |
| [`OcclusionSpanIndex`](../../../rust/formo_core/src/occlusion.rs) | 沿用类 | 仅旧视图静态引用 | 0 | 0 | 0 |
| [`occlusion_span`](../../../rust/formo_core/src/occlusion.rs) | 沿用函数 | 未见调用 | 0 | 0 | 0 |
| [`occlusion_span_rows`](../../../rust/formo_core/src/occlusion.rs) | 沿用函数 | 仅旧视图静态引用 | 0 | 0 | 0 |
| [`occlusion_unit_rays`](../../../rust/formo_core/src/occlusion.rs) | 沿用函数 | 仅旧视图静态引用 | 0 | 0 | 0 |
| [`edge_grid_bins`](../../../rust/formo_core/src/pick.rs) | 沿用函数 | 仅静态线索 | 0 | 0 | 0 |
| [`edge_grid_near`](../../../rust/formo_core/src/pick.rs) | 沿用函数 | 仅静态线索 | 0 | 0 | 0 |
| [`project_px`](../../../rust/formo_core/src/pick.rs) | 沿用函数 | 仅旧视图静态引用 | 0 | 0 | 0 |
| [`ray_boxes_meet`](../../../rust/formo_core/src/pick.rs) | 沿用函数 | 仅旧视图静态引用 | 0 | 0 | 0 |
| [`MovePreview`](../../../rust/formo_core/src/preview.rs) | 沿用类 | 仅旧视图静态引用 | 0 | 0 | 0 |
| [`preview_faces_bake`](../../../rust/formo_core/src/preview.rs) | 沿用函数 | 仅旧视图静态引用 | 0 | 0 | 0 |
| [`preview_sweep_bake`](../../../rust/formo_core/src/preview.rs) | 沿用函数 | 仅旧视图静态引用 | 0 | 0 | 0 |
| [`preview_sweep_lines`](../../../rust/formo_core/src/preview.rs) | 沿用函数 | 仅旧视图静态引用 | 0 | 0 | 0 |
| [`textured_faces_bake`](../../../rust/formo_core/src/preview.rs) | 沿用函数 | 仅旧视图静态引用 | 0 | 0 | 0 |
| [`visible_parts`](../../../rust/formo_core/src/visible.rs) | 沿用函数 | 负载与分派 | 6 | 0 | 1 |
