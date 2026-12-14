# 独立接口与生产接口的输入范围

[录制与精确匹配](contracts.tsv) · [单元、入口与调用回放](gate-map.md) · [完整对照表](contract-limits.tsv) · [复现包](../workbench-rust-migration-evidence.zip)

对 91 个独立单元录制的 172,431 条输入，逐条精确匹配。其中另有 44 个单元保留了类型、范围或候选版本的补充观察。下表只列这些观察在检查什么。记录包括相同结果、不同错误、不同数值，以及被放弃的候选。44 是有这种记录的单元数，不能按缺陷数理解。

批次验证使用的独立接口有时把实际对象摊平成数字列表。直接向它传入布尔编号、任意精度整数、字符串或缺项，可能与原函数不同。实际输入要沿调用点查看。有的生产函数使用更宽的类型，有的依赖数据在上一步已经是有序数组、浮点坐标或来自合法网格的下标。把这些函数用于新的导入器或脚本前，需要重查数据范围、异常顺序和对象可变性。

## 实际调用中的处理

- [顶点查询](../../../core/mesh.py#L453)的独立样例里超过 64 位的键可能溢出。生产实现 [probe_neighbour](../../../rust/formo_core/src/weld.rs#L808)直接对 Python 的键执行相邻偏移，随后查原登记表。
- [英寸显示](../../../core/units.py#L135)传入的是舍入后的整数刻度。[inch_parts](../../../rust/formo_core/src/units.rs#L39)对超长刻度保留完整商，只取小余数做分数化简。
- [寻找图纸空位](../../../core/outliner.py#L552)先按原字段的类型加出右、下边，再交给 Rust 进行格网试放。找不到空位后的放置规则仍在调用方。
- [纵剖面](../../../georef/profile.py#L134)按站点批量插值。[贴图变换](../../../core/group.py)和照片计算还需要核对输入来源。多个大整数先运算再转为双精度，有可能不同于先转换再运算。
- [DAE 导出](../../../formats/dae.py#L394)只采用了索引文本处理。浮点数的另一项候选通过独立比较后，因实际计时变慢而撤回。

## 怎样查证

表内链接指向生产调用方的一个或多个直接引用点。包括静态引用，不能据此推断运行频率。逐项实测见[调用证据](kernel-map.md)与[额外追踪](extra-kernels.md)。复现包中的 `reports/<单元名>-limits.txt` 为对应观察。表格文件另给出原始文本的 SHA-256，按 UTF-8、LF 换行计算。

### 索引、键与编号

| 独立单元 | 功能与附加观察 | 生产入口和调用点 |
|---|---|---|
| `anchorcells` | 标注锚点。超出有符号 64 位的格子键，坐标不满三项时先报哪一种错 | `registered_rows` [dimension.py 第 186 行](../../../core/dimension.py#L186) |
| `breprows` | IFC 实体行。布尔编号在文本中会写成 False 或 0。另查缺坐标和超大编号 | `ifc_body` [ifc.py 第 164 行](../../../formats/ifc.py#L164) |
| `catalogrows` | 导入目录变动。超大编号与非法插入位置的检查顺序 | `import_changes` [history.py 第 5128 行](../../../core/history.py#L5128)<br>`revise_import` [history.py 第 5142 行](../../../core/history.py#L5142) |
| `cutpatch` | 剖切批次。布尔索引与缺项，另查无法转成浮点的坐标 | `clip_section_edge_planes` [hlr.py 第 483 行](../../../core/hlr.py#L483)、[hlr.py 第 484 行](../../../core/hlr.py#L484)、[workbench_annotations.py 第 461 行](../../../scripts/workbench_annotations.py#L461)<br>`clip_section_triangle_planes` [hlr.py 第 482 行](../../../core/hlr.py#L482) |
| `dimrows` | 标注投影。超大轴号、以浮点数给出的类型标签 | `dimension_rows` [dimension.py 第 297 行](../../../core/dimension.py#L297) |
| `drawrings` | 贴图三角形。面环长度错误、超大下标、浮点索引 | `placement_triangles` [formo_workbench.py 第 271 行](../../../scripts/formo_workbench.py#L271) |
| `folderlinks` | 对象树。越界的父索引与负号 | `folder_links` [scene_folders.py 第 55 行](../../../core/scene_folders.py#L55) |
| `glyphwalls` | 文字侧壁。超长环、非法邻接与有符号范围 | `glyph_wall_seams` [text3d.py 第 197 行](../../../core/text3d.py#L197) |
| `probecells` | 地形测高。超大格子下标与无效格子序号 | `profile_cells` [photomesh.py 第 220 行](../../../georef/photomesh.py#L220) |
| `removerows` | 删除顺序。无法转成定宽整数的行号 | `removal_slots` [history.py 第 7247 行](../../../core/history.py#L7247) |
| `skincheck` | 壳体诊断。无效环长度、超大编号 | `winding_conflicts` [orient.py 第 908 行](../../../core/orient.py#L908)<br>`skin_moments` [solid_inspector.py 第 196 行](../../../plugins/solid_inspector.py#L196) |
| `solidin` | 实体输入。元组作为长度、超长十进制编号、面编号限值 | `solid_triangles` [solids.py 第 455 行](../../../core/solids.py#L455) |
| `straight` | 共线点清理。切片长度为浮点数或超长整数 | `solid_ring_edits` [solids.py 第 421 行](../../../core/solids.py#L421) |
| `sweepwalls` | 路径扫掠。越界站点长度与无效坐标同时出现 | `sweep_wall_indices` [sweep.py 第 317 行](../../../core/sweep.py#L317) |
| `walkcells` | 顶点查找。超过 64 位的相邻格子键。生产查询对原键加减 1 | `probe_neighbour` [mesh.py 第 457 行](../../../core/mesh.py#L457) |

### 坐标运算与数值类型

| 独立单元 | 功能与附加观察 | 生产入口和调用点 |
|---|---|---|
| `chainage` | 里程插值。整数相差 1 时先相减和先转浮点的区别 | `profile_stations` [profile.py 第 139 行](../../../georef/profile.py#L139) |
| `crossings3d` | 线段求交。阈值的类型和端点数。样例含一致结果 | `segment_hits` [snap.py 第 1503 行](../../../core/snap.py#L1503)、[snap.py 第 1614 行](../../../core/snap.py#L1614) |
| `frameslot` | 图纸空位。已占用矩形的端点加法及无空位时的行为 | `first_sheet_slot` [outliner.py 第 568 行](../../../core/outliner.py#L568) |
| `holemeet` | 偏移孔洞。同一组数字按整数或浮点进行接触判断 | `offset_contacts` [offset.py 第 682 行](../../../tools/offset.py#L682) |
| `inchparts` | 分数英寸。刻度超出 64 位、浮点刻度和分母类型 | `inch_parts` [units.py 第 138 行](../../../core/units.py#L138) |
| `landbrush` | 地形笔刷。整数半径、非有限权重、缺项时的异常 | `terrain_weight` [terrain_mesh.py 第 208 行](../../../core/terrain_mesh.py#L208)<br>`terrain_lifts` [terrain_mesh.py 第 248 行](../../../core/terrain_mesh.py#L248) |
| `landcut` | 贴地切割。先转换为浮点的坐标差与投影阈值 | `terrain_intersections` [terrain_mesh.py 第 516 行](../../../core/terrain_mesh.py#L516)<br>`terrain_projections` [terrain_mesh.py 第 482 行](../../../core/terrain_mesh.py#L482)、[terrain_mesh.py 第 532 行](../../../core/terrain_mesh.py#L532) |
| `markclip` | 图案线裁剪。大整数坐标与浮点化后可表示的范围 | `clip_hatch_marks` [hatches.py 第 1079 行](../../../core/hatches.py#L1079)、[hatches.py 第 1136 行](../../../core/hatches.py#L1136)、[hatches.py 第 1157 行](../../../core/hatches.py#L1157)、[hatches.py 第 1163 行](../../../core/hatches.py#L1163)、[hatches.py 第 1173 行](../../../core/hatches.py#L1173) |
| `mergeboxes` | 合并重叠平面。大整数端点转浮点前后包围盒的间隔 | `MergeBoxes` [history.py 第 6426 行](../../../core/history.py#L6426) |
| `photoframe` | 照片匹配。输入为整数的乘积抵消、字符串与残缺的控制线 | `photo_frame` [photo_match.py 第 454 行](../../../core/photo_match.py#L454) |
| `sheetbounds` | 图纸标注范围。整数和浮点的类型差异及超大整数精度 | `sheet_dimension_bounds` [workbench_sheets.py 第 161 行](../../../scripts/workbench_sheets.py#L161) |
| `surveyruns` | 测量线段。异常长度与超出精确表示范围的整数坐标 | `survey_runs` [dxf_in.py 第 337 行](../../../formats/dxf_in.py#L337) |
| `utmproject` | 测区投影。角度转换与减法的顺序 | `utm_project` [datum.py 第 73 行](../../../georef/datum.py#L73) |

### 编码、颜色与异常

| 独立单元 | 功能与附加观察 | 生产入口和调用点 |
|---|---|---|
| `bytepaint` | 面和色卡颜色。缺少通道、不可比较的值和超大整数 | `swatch_bytes` [workbench_materials.py 第 37 行](../../../scripts/workbench_materials.py#L37)、[workbench_materials.py 第 38 行](../../../scripts/workbench_materials.py#L38)<br>`surface_paint` [formo_workbench.py 第 166 行](../../../scripts/formo_workbench.py#L166) |
| `colorsample` | 纹理颜色提取。非字节通道和颜色累加范围 | `texture_cutout` [texture.py 第 104 行](../../../core/texture.py#L104)<br>`texture_sample` [skp_openskp.py 第 316 行](../../../formats/skp_openskp.py#L316) |
| `cutbasis` | 剖面投影基底。空值转浮点、索引越界与无效尺寸 | `section_uv_systems` [workbench_annotations.py 第 414 行](../../../scripts/workbench_annotations.py#L414) |
| `cutselect` | 剖切点排序。无效端点，另含针对性回归输入 | `cut_indices` [topology.py 第 311 行](../../../core/topology.py#L311) |
| `daetext` | DAE 导出。布尔值和浮点数作为索引时的拼写，未采用浮点序列候选 | `dae_indices` [dae.py 第 394 行](../../../formats/dae.py#L394)、[dae.py 第 395 行](../../../formats/dae.py#L395)、[dae.py 第 399 行](../../../formats/dae.py#L399)、[dae.py 第 404 行](../../../formats/dae.py#L404)、[dae.py 第 417 行](../../../formats/dae.py#L417) |
| `groupcut` | 建组时移除几何。索引溢出、浮点索引与无效行 | `GroupCutQuery` [history.py 第 5438 行](../../../core/history.py#L5438) |
| `guardcoords` | 历史快照。无法转换的坐标、非有限值和单精度位模式 | `checkpoint_positions` [history.py 第 5451 行](../../../core/history.py#L5451)、[mesh.py 第 1332 行](../../../core/mesh.py#L1332) |
| `hatchhits` | 剖面排线。高程或坐标越界与线段缺项的报错顺序 | `hatch_crossings` [section.py 第 749 行](../../../core/section.py#L749) |
| `landpick` | 地形采样。空面、非法长度与 XY 范围 | `terrain_faces` [terrain_mesh.py 第 335 行](../../../core/terrain_mesh.py#L335) |
| `patchgrid` | 倒角补片。三角网格尺寸大于可分配的下标范围 | `bevel_patch` [fillet.py 第 1172 行](../../../core/fillet.py#L1172) |
| `pinquad` | 贴图定位。NumPy 的报错模式和缺失轴，另查超大坐标 | `pin_transverse` [vista_caras.py 第 460 行](../../../core/vista_caras.py#L460)<br>`pin_corners` [vista_caras.py 第 467 行](../../../core/vista_caras.py#L467)<br>`pin_texture` [vista_caras.py 第 472 行](../../../core/vista_caras.py#L472)、[vista_caras.py 第 482 行](../../../core/vista_caras.py#L482) |
| `ringowners` | 剖面嵌套。环长度越界与外部 NumPy 报错模式 | `section_nesting` [section.py 第 672 行](../../../core/section.py#L672) |
| `tintpixels` | 纹理改色。颜色值超过字节或整数范围 | `tint_rgba` [texture.py 第 674 行](../../../core/texture.py#L674) |
| `uvbasis` | 纹理平面。字符串分量、旋转值和无效法线长度 | `texture_basis` [texture.py 第 258 行](../../../core/texture.py#L258)<br>`texture_axes` [texture.py 第 275 行](../../../core/texture.py#L275)、[texture.py 第 277 行](../../../core/texture.py#L277) |
| `uvcarry` | 组内纹理变换。仿射矩阵或贴图行缺失、非有限乘积 | `UvTransform` [group.py 第 436 行](../../../core/group.py#L436)、[group.py 第 451 行](../../../core/group.py#L451)、[group.py 第 462 行](../../../core/group.py#L462) |
| `uvwire` | 快照贴图坐标。三角形坐标为空、乘法中出现字符串 | `texture_triangle` [formo_workbench.py 第 1093 行](../../../scripts/formo_workbench.py#L1093)<br>`texture_triangle_dots` [formo_workbench.py 第 1090 行](../../../scripts/formo_workbench.py#L1090) |
