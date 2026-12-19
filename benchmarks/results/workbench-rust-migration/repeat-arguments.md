# 哪些调用反复传入相同值

[回到路线图](../../../docs/workbench-rust-migration.md) · [函数与调用方明细](repeat-arguments.tsv) · [调用次数](duplicate-work.md) · [边界时间](flow-costs.md)

每版每项输入另起一个新进程，不计时、不预热。在驱动原有计时段内观察模块函数。只在同一次工作负载、同一个 Python 调用函数、同一个 Rust 入口内部比较。一个工作负载可以包含多个动作。类、构造器和方法另有[原有调用追踪](boundaries.tsv)，不进入下表。

## 完整参数和返回值

按实参顺序、类型及内容生成 SHA-256。只有每个实参都可读取，每次返回值都可读取，输入在调用前后保持相同，并且同一输入的每次结果也相同时，才将第一次以外的调用列为“重复且同输出”。一个值出现五次记四次。不同版本内部各自比较。

| 版本 | 模块调用 | 完整输入可读 | 输入不变且返回可读 | 重复输入 | 重复且同输出 |
|---|---:|---:|---:|---:|---:|
| A | 100,024 | 99,985 | 99,985 | 30,941 | 30,941 |
| N143k | 242,617 | 220,470 | 217,633 | 41,979 | 41,565 |

按末版的重复次数列出不同的函数。每个函数仅取一项代表输入。短标量查询和高成本几何操作的次数不能直接折算成时间。

| 输入 | Rust 入口 | Python 调用方 | 调用 | 重复且同输出 |
|---|---|---|---:|---:|
| smallv3-10000 | `planned_topology` | [plan](../../../core/lazy_mesh.py#L58) | 10,000 | 9,999 |
| lengthfraction-8192 | `inch_parts` | [_inch_label](../../../core/units.py#L135) | 8,192 | 6,854 |
| uvturned-8192 | `texture_axes` | [_planar_axes](../../../core/texture.py#L267) | 8,192 | 1,634 |
| skpparts-16 | `fusion_neighbours` | [_adjacent_faces](../../../formats/fuse.py#L118) | 256 | 255 |
| weave-16 | `pin_transverse` | [_uv_pins](../../../core/vista_caras.py#L444) | 512 | 145 |
| pushcapkeep-128 | `arrangement_cycles` | [_arrange](../../../core/arrangement.py#L113) | 128 | 123 |
| cutouts-96 | `texture_cutout` | [_decoded_has_cutout](../../../core/texture.py#L98) | 96 | 95 |
| stl-256 | `welded_boundaries` | [Mesh.add_faces_welded](../../../core/mesh.py#L878) | 32 | 30 |
| pushcapkeep-128 | `arrangement_graph_rows` | [_split_graph](../../../core/arrangement.py#L99) | 128 | 18 |
| pushcapkeep-128 | `plane_crease_mask` | [_union_outline](../../../core/cap_rebuild.py#L335) | 128 | 18 |

## 同一参数位置上的等值数组

同一入口和调用函数，再按参数序号或关键字区分槽位。在调用前检查顶层 NumPy 数组的数据类型、形状、步长、对齐、可写性和逻辑字节。与此前某次相同的值重合就记一次。仅当上次传入该值的数组仍活着，且弱引用确认还是原对象，才另计为“同一对象”。后者是前者的子集。

| 版本 | 数组次数 | 可读取 | 等值再传次数 | 其中同一对象 | 逻辑字节 | 等值再传字节 | 其中同一对象字节 |
|---|---:|---:|---:|---:|---:|---:|---:|
| A | 254,104 | 254,104 | 185,733 | 444 | 559,416,870 | 504,589,152 | 493,678,176 |
| N143k | 449,650 | 449,650 | 328,489 | 67 | 156,871,614 | 46,706,087 | 10,581,504 |

| 输入 | Rust 入口 | Python 调用方 | 逻辑字节 | 等值再传字节 | 其中同一对象 |
|---|---|---|---:|---:|---:|
| contourwarmdense-96 | `clip_section_heights` | [_contour_levels](../../../scripts/workbench_terrain.py#L197) | 7,965,304 | 6,635,520 | 6,635,520 |
| stl-256 | `welded_boundaries` | [Mesh.add_faces_welded](../../../core/mesh.py#L878) | 5,242,880 | 4,980,736 | 0 |
| binaryedit-10000 | `workbench_placement_points` | [_plain_placement](../../../scripts/formo_workbench.py#L245) | 3,900,000 | 2,800,000 | 840,000 |
| smallv3-10000 | `planned_topology` | [plan](../../../core/lazy_mesh.py#L58) | 2,120,000 | 2,119,788 | 0 |
| grid-64 | `triangulate_faces` | [triangulate_face_indices](../../../core/orient.py#L117) | 2,605,472 | 1,581,248 | 0 |
| opening-256 | `touching_boxes` | [_heal_partners](../../../core/topology.py#L2286) | 1,482,720 | 1,110,816 | 889,632 |
| sectionbox-16 | `clip_section_triangles` | [_whole_chords](../../../core/hlr.py#L502) | 1,105,920 | 884,736 | 884,736 |
| smallv3-10000 | `placement_triangles` | [_plain_placement](../../../scripts/formo_workbench.py#L245) | 1,440,000 | 479,952 | 0 |
| exportstl-128 | `export_quad_positions` | [export_triangle_batches](../../../formats/meshexport.py#L62) | 262,144 | 196,608 | 0 |
| contourcold-96 | `export_triangle_positions` | [export_triangle_batches](../../../formats/meshexport.py#L62) | 221,184 | 49,152 | 0 |

## 解释限制

- 三角化的两个可选数组接收法向与平面判断。对记录中 35 次调用后摘要变化的情况，另用两个初值和关闭可选输出的方式重放了涉及的 15 个负载，见[三角化输出区](output-buffers.md)。上面的统计仍按原始参数计数。

- 等值数组可能只是多次借用同一个缓冲区，或由不同数组带入相同的索引和颜色。另一个参数也可能不同。字节量表示按次计入的数据范围，不能当作实际复制量、内存峰值或可省耗时。完整参数和数组两张表有重叠。

- 内置标量保留类型、整数、浮点位模式，字典保留顺序。只记录普通容器、数值数组和指定的 NumPy 标量。对象数组、超出 18 层或 131,072 个值的容器、自定义对象和迭代器等不作完整比较。可变内置容器与数组在一组参数内的重复引用会被编码。没有验证共享底层存储、外部状态、回调或调用期间先写后恢复的副作用。相同的输出也可能需要独立的可变对象。

- 此实验只查重复候选。建议优先核对同一文档修订和同一编辑上下文内多次生成的中间结果。超过作用域需要另证失效与所有权规则。只有整个操作同负载计时不变慢且几何、历史一致才能采纳。

- 另对照独立计数回放的每个调用函数和入口次数、以及统一计时中同版本同负载的某一完整摘要序列。没有摘要时仅检查步骤数和次数。若有不同，保留原始观测，以下列出这些样本，上方汇总不使用它们。

两版共 500 个独立样本，均通过上述对照。
