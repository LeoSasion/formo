# 以实际调用定位重复计算

共 250 个相同输入，对照 A（3226cde6517cb649）与 N143k（0dcb80c6754ee592）。[逐输入索引](duplicate-work.tsv)保留最高频路径、变化最大的调用关系、最终定义位置、向量转换和各类入参规模。[多进程计时](final-comparison.tsv)另行运行。[跨语言计时](flow-costs.md)用诊断构建区分边界与函数体。

表中各列调用计数取自各版本的一个独立进程。只看驱动内实际计时区间，复合操作可能包含多次调用。每个函数出现一次 PY_START 计一次，省略生成器恢复事件和匿名函数本身。单函数名合并所有 Python 调用方，箭头标出最近的上层 Python 栈帧。中间的 Rust 或其他 C 帧可能不可见。计数可以指出反复访问的入口，不能证明传入的是同一份数据。

[未观测到原生调用的 22 个负载](no-native.md)中有复用既有结果的读操作，也有可进一步批处理的查询。另见[等值实参与同对象数组的复查](repeat-arguments.md)。

## 有明确调用方或算法线索的输入

| 输入与中位数（毫秒） | 关注的 Python 函数或路径，次数变化 | 终点最高频路径，次数变化 | Rust 入口 | 向量调用 |
|---|---|---|---:|---:|
| 小组对象与可见性 <br> `smallv3-10000` <br> 1724.140 → 687.101 | `Scene._layer_state` 84,096 → 14,096<br>`Document.snapshot.add_mesh → Document.snapshot.add_edge` 40,000 → 0<br>`Scene._visible_layer_state` 0 → 14,096<br>`_build_planned_geometry → Edge.__init__` 40,000 → 0 | `plan → plan.i64` 40,000 → 40,000 | 30,004 → 50,007 | 288,007 → 28,007 |
| 共享实例的解包 <br> `sharedv3-10000` <br> 363.410 → 146.992 | `DeferredMesh._materialize` 1 → 1<br>`group_scale` 10,000 → 0<br>`frame_axes` 10,001 → 1<br>`Scene._layer_state` 60,005 → 10,006 | `walk → walk` 30,000 → 30,000 | 5 → 11 | 180,057 → 57 |
| 大组展开 <br> `largev3-10000` <br> 424.842 → 100.495 | `DeferredMesh._materialize` 8 → 0<br>`Scene.entity_visible` 50,012 → 4<br>`Scene._layer_state` 50,028 → 12 | `_snapshot_json.fragments → _compact_json` 0 → 50 | 20 → 47 | 288,007 → 28,007 |
| 多级几何 <br> `multilevelv3-5000` <br> 207.705 → 194.406 | `frame_axes` 11 → 11<br>`group_scale` 10 → 10<br>`Scene._layer_state` 20,061 → 20,021<br>`DeferredMesh._materialize` 1 → 1 | `Scene._layer_state → layer_of` 20,061 → 20,021 | 5 → 19 | 70,319 → 70,319 |
| 连续组的只读快照 <br> `deck-5000` <br> 812.152 → 321.465 | `DeferredMesh._materialize` 5,000 → 0<br>`Scene._layer_state` 44,096 → 9,096<br>`Edge.__init__` 20,000 → 0<br>`group_scale` 5,000 → 0 | `plan → plan.i64` 20,000 → 20,000 | 15,003 → 25,006 | 158,007 → 28,007 |
| 绘线时重复求平面 <br> `line-64` <br> 404.226 → 242.420 | `Document.snapshot → coplanar_plane` 4,097 → 0<br>`_trace_faces → _trace_faces.next_he` 16,642 → 0<br>`Document.snapshot → Document.snapshot.mesh_point` 32,772 → 16,386<br>`Scene._layer_state` 24,838 → 12,420<br>`Mesh.find_edge → Edge.other` 81,232 → 81,014 | `Mesh.find_edge → Edge.other` 81,232 → 81,014 | 4 → 287 | 547,738 → 177,786 |
| 边界与面环 <br> `drawmake-32` <br> 100.531 → 55.150 | `_trace_faces.next_he` 4,224 → 0<br>`Mesh.add_face` 1,024 → 1,024 | `Mesh.find_edge → Edge.other` 10,064 → 10,096 | 1 → 2,116 | 162,188 → 116,104 |
| 导入网格 <br> `stlmesh-128` <br> 205.589 → 42.002 | `Mesh._attach_faces` 0 → 8<br>`Edge.__init__` 49,408 → 49,408<br>`Vertex.__init__` 16,641 → 16,641 | `Mesh._publish_edges → Edge.__init__` 0 → 49,408 | 0 → 24 | 33,282 → 16,641 |
| 导入曲面 <br> `obj-64` <br> 211.466 → 80.439 | `Mesh.add_face` 7,940 → 0<br>`Mesh._attach_faces` 0 → 1<br>`Edge.__init__` 12,164 → 12,164<br>`Vertex.__init__` 4,225 → 4,225<br>`_key` 100,764 → 0 | `fuse_coplanar_loops → _sig_compatible` 12,412 → 12,412 | 0 → 247 | 747,366 → 80,147 |
| 可见性筛选 <br> `targets-64` <br> 12.448 → 0.201 | `Scene._layer_state` 16,650 → 5<br>`Scene.entity_visible` 8,325 → 0<br>`Scene.entity_selectable` 8,325 → 0<br>`Scene.entity_hidden` 8,325 → 5 | `Sheets.summary → format_scale` 16 → 16 | 0 → 0 | 0 → 0 |
| 层检查与快照 <br> `layerline-32` <br> 144.235 → 75.154 | `Scene._layer_state` 1 → 1<br>`layer_of` 3,139 → 3,139<br>`Mesh.capture_state` 4 → 0<br>`Mesh._capture_state` 0 → 2 | `Mesh.find_edge → Edge.other` 30,116 → 30,266 | 12 → 1,195 | 305,524 → 150,869 |
| 整体移动 <br> `shiftwhole-96` <br> 11.420 → 9.422 | `Mesh.capture_state` 1 → 1<br>`Mesh._capture_state` 0 → 1 | `Mesh.move_vertices → Mesh._file_moved` 0 → 9,409 | 0 → 50 | 18,821 → 18,822 |
| 写盘 <br> `savemany-5000` <br> 270.705 → 95.600 | `json_chunks → json_chunks` 25,016 → 5,009 | `plan → plan.i64` 20,000 → 20,000 | 10,000 → 15,001 | 0 → 0 |
| 轮廓重分段 <br> `partscylinder-1024` <br> 7.012 → 1.244 | `Mesh.resplit_curves.is_break → Edge.other` 9,222 → 0 | `_junction_breaks → Edge.other` 0 → 3,072 | 0 → 3 | 15,370 → 32,096 |
| 布尔输入 <br> `solidcut-256` <br> 85.805 → 26.853 | `Mesh.add_face` 275 → 0<br>`Face.normal` 528 → 264 | `_attrs_sig.(生成器) → _freeze_attr` 3,192 → 3,192 | 0 → 284 | 165,746 → 26,460 |
| 锚点与共享网格 <br> `anchoradd-3400` <br> 40.585 → 12.968 | `resolve_vertex_anchor.hit → _may_hold` 6,802 → 0 | `walk → walk` 0 → 3,400 | 0 → 7 | 13,618 → 6,823 |
| 导出 <br> `exportstl-128` <br> 216.978 → 21.447 | `Scene.entity_visible` 1 → 1<br>`Face.normal` 16,384 → 0<br>`_newell_normal` 16,384 → 0 | `export_triangle_batches → _uniform_corners` 0 → 4 | 10 → 17 | 404,832 → 45,028 |
| 引用与改色 <br> `recoatloop-192` <br> 2.711 → 0.981 | `Mesh.capture_state` 1 → 0 | `walk → walk` 768 → 2,304 | 0 → 1 | 8 → 0 |
| 局部历史 <br> `guardedge-56` <br> 11.481 → 11.146 | `Mesh.capture_state` 1 → 0<br>`Mesh._capture_state` 0 → 1 | `_MaterialState.capture → _MaterialState.edits` 0 → 3 | 0 → 1 | 3,257 → 6 |
| 批量历史 <br> `archivecycle-56` <br> 23.061 → 17.232 | `Mesh.capture_state` 3 → 1<br>`Mesh._capture_state` 0 → 2<br>`Mesh.restore_state` 2 → 2 | `_MaterialState.capture → _MaterialState.edits` 0 → 3 | 0 → 3 | 16,258 → 9,758 |
| 建组 <br> `panel-32` <br> 59.529 → 24.470 | `Mesh.add_face` 2,048 → 0<br>`Mesh.vertex_at` 9,866 → 0<br>`edge_flags` 11,077 → 3,136<br>`Mesh.find_edge` 11,077 → 0<br>`MakeGroupCommand._build.L` 16,010 → 0 | `MakeGroupCommand.__init__.(生成器) → Edge.other` 21,109 → 21,129 | 0 → 2 | 49,120 → 23,450 |
| 含材质建组 <br> `panelpaint-24` <br> 56.494 → 21.947 | `Mesh.add_face` 1,152 → 0<br>`Mesh.vertex_at` 6,912 → 0<br>`edge_flags` 6,912 → 1,776<br>`MakeGroupCommand.__init__.note` 3,456 → 1,776<br>`stamp_edge_flags` 3,456 → 1,776 | `MakeGroupCommand.__init__.(生成器) → Edge.other` 11,775 → 11,812 | 0 → 2 | 31,730 → 14,642 |
| 建组提交与回放 <br> `bundle-32` <br> 92.445 → 19.132 | `Mesh.add_face` 512 → 0<br>`Mesh.vertex_at` 2,464 → 0<br>`Mesh.capture_state` 3 → 0<br>`Mesh._capture_state` 0 → 2<br>`edge_flags` 2,768 → 1,536 | `Mesh.find_edge → Edge.other` 12,352 → 9,931 | 0 → 14 | 110,724 → 13,345 |
| 解组 <br> `unpack-32` <br> 38.207 → 18.203 | `Mesh.add_face` 2,048 → 0<br>`Mesh.vertex_at` 11,308 → 0<br>`Mesh.find_edge` 11,798 → 0<br>`edge_flags` 5,654 → 3,136<br>`Mesh._attach_faces` 0 → 1 | `ExplodeGroupCommand.do → edge_flags` 2,518 → 3,136 | 0 → 2 | 18,541 → 13,505 |
| 解组与历史 <br> `unpackguardcycle-36` <br> 11.298 → 9.182 | `Mesh.capture_state` 3 → 0<br>`Mesh._capture_state` 0 → 2<br>`Mesh.restore_state` 1 → 1 | `ExplodeGroupCommand.do → _MappedVertices.__missing__` 0 → 4 | 0 → 10 | 5,488 → 1,381 |
| 重叠测试 <br> `lattice-512` <br> 95.731 → 17.446 | `Mesh.add_face` 512 → 0<br>`Mesh.find_edge` 4,096 → 2,048<br>`Mesh._lookup` 4,096 → 4,096<br>`Mesh.vertex_at` 4,096 → 4,096 | `ExplodeGroupCommand.do → Mesh.vertex_at` 4,096 → 4,096 | 0 → 516 | 33,792 → 17,408 |
| 贴图坐标 <br> `pinmap-48` <br> 19.280 → 9.028 | `_remap_uvws → _remapped_uvw` 4,608 → 0 | `_remap_uvws → _UvTransform.__call__` 0 → 4,608 | 0 → 4,609 | 0 → 0 |
| 贴图投影 <br> `weave-16` <br> 56.964 → 28.023 | `Scene.entity_visible` 1 → 1 | `_TransformedAttrs.__call__ → _TransformedAttrs.projected` 0 → 512 | 2 → 2,051 | 18,445 → 4,109 |
| 拉伸并建组 <br> `handoff-54` <br> 13.968 → 12.977 | `Mesh.capture_state` 2 → 0<br>`Mesh._capture_state` 0 → 2 | `Mesh.find_edge → Edge.other` 49 → 53 | 0 → 12 | 6,297 → 239 |

## 如何核对

- 先用输入名在 [工作负载](workloads.md) 找具体步骤。按同一输入查证据包的 `reports/host-calls.tsv`，可看到前后每一对 Python 调用方、被调函数和各自的定义行。路径消失有时来自函数改名、调用点迁移或合并。将表里的 `Mesh.capture_state` 与 `Mesh._capture_state` 放在一起看，避免把入口替换误认为消除了整个快照。
- [边界计数](boundary-counts.tsv)的 Rust 入口合并模块函数、构造和受监测的方法。向量是追踪到的 QVector3D 构造与方法，包含 toTuple。NumPy 只观察 array、asarray、ascontiguousarray、concatenate。数组与二进制字节数、序列项数只来自模块函数顶层实参，不展开元素或迭代器。同一缓冲区重复传入时会重复计数，无法由此推算复制字节、峰值内存或调用耗时。
- 核对重复求面、拓扑搜索、坐标转换时，先查看最终调用方是否仍遍历同一组顶点，再看 Rust 入口和向量构造是否同步减少。跨语言计时用于判断应合并边界还是先减少 Python 对象访问。
- 这些诊断不参与两轮 8% 判定。保留性能退步和仍有高频调用的场景，下一步的收益与风险见[按功能的建议](priorities.md)。
