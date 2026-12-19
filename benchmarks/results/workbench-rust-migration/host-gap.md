# 建模与适配层的十个低频分支

[首轮补查](extra-kernels.md) · [逐项记录](host-gap.tsv) · [导出清单](native-current.tsv) · [工作台调用](kernel-map.md)

在 201 个公开函数或类中，工作台分派与 250 项性能样本见过 142 个，首轮补查再见到 18 个。余下 41 个中有 10 个能从建模或适配层静态定位。这一页专门核实这 10 个入口何时被调用。

另跑 10 个测试模块，分 5 组串行。591 项通过，未选 800 项慢测。监控只记录应用文件调用的真实扩展函数，测试代码直接调用绑定不计入。这里补到 8 个入口。再为两个特殊分支构造配对输入，通过真实宿主接口触发。全部 10 个均有调用记录，其中 2 个是新增入口。

| 入口 | 来源 | 调用 | 返回 | 抛错 | 观察到的调用点 |
|---|---|---:|---:|---:|---|
| `projected_on_segment` | 测试 | 36,100 | 36,100 | 0 | `core/topology.py:410 _on_segment_2d` |
| `solid_triangles` | 配对构造 | 1 | 1 | 0 | `core/solids.py:455 _need_solid` |
| `covering_triangles` | 测试 | 13 | 13 | 0 | `core/history.py:6888 _coverage_hits / core/history.py:6897 _point_in_tri` |
| `orientation_probe` | 测试 | 366 | 366 | 0 | `core/orient.py:523 _face_probe` |
| `pushpull_region_crosses_fold` | 配对构造 | 1 | 1 | 0 | `core/history.py:4840 run_stitch` |
| `qt_px_near` | 测试 | 3,041 | 3,041 | 0 | `core/snap_batch.py:153 _px_match / core/snap_batch.py:234 EdgeBatch._near / core/snap_batch.py:259 EdgeBatch.segments_near` |
| `snap_ext_maybe` | 测试 | 3,297 | 3,297 | 0 | `core/snap_batch.py:292 EdgeBatch.extension_maybe` |
| `snap_feet_near` | 测试 | 2,272 | 2,272 | 0 | `core/snap_batch.py:318 EdgeBatch.feet_near` |
| `snap_line_hits` | 测试 | 1,226 | 1,226 | 0 | `core/snap_batch.py:305 EdgeBatch.line_hits` |
| `snap_on_segment` | 测试 | 592 | 592 | 0 | `core/snap_batch.py:284 EdgeBatch.on_segment` |

## 什么情况下会使用这些接口

- 两个相交立方体并集，标准面让两个操作数各走一次 `solid_shell`。只给第一个操作数换成派生面，由它自己提供三角化，便改走一次 `solid_triangles`。另一个仍走标准路径。原版和验收版都得到体积 15，20 个点、30 条边、12 个面。核对了顶点环的方向、面属性和边端点，比较时忽略环起点与集合顺序。派生面把剖分委托给父类，不能外推到任意第三方实现。

- 在新文档加入 2 × 1 矩形，通过工作台推拉 2 个单位。四点矩形只需标记受保护竖边。第一条边加一个共线中点后，有两个邻接壁面需要判断能否合并，两版都进入一次 `run_stitch → pushpull_region_crosses_fold`。相同输入下两版的几何签名相同，撤销和重做分别恢复对应快照。

- `projected_on_segment` 的调用来自模糊测试通过拓扑帮助函数构造的输入。捕捉的五个入口来自批量捕捉一致性测试。不能从这些调用次数推算工作台的实际使用频率。

合并四组证据可定位 170 个不同入口。剩下 26 个只查到旧视图直接引用，5 个没有查到直接属性引用，见[未覆盖列表](extra-kernels.md)。不按未观测到的调用删除接口，也不把补测次数累加进全套测试或性能样本。
