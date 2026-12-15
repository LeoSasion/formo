# FORMO 初始审计与优先级

[返回迁移路线图](workbench-rust-migration.md) · [逐批结果](workbench-rust-migration-batches.md)

以下内容保留修改前的判断。代码行号、分派和剖析对应提交 `dd3ee084`，实现文件链接指向目前的代码。部分瓶颈已经在后续批次消除，当前状态和新的优先级以路线图为准。

## 原始功能归属

“已 Rust 化”以表中列出的计算或客户端环节为单位。“部分”表示同一功能仍由多种运行时共同完成。“待迁”描述权威实现留在 Python 或外部库的部分。外部专业库已有本机实现时，先量化转换成本。

| 状态 | 功能 | 代码证据与剩余边界 |
|---|---|---|
| 已 Rust 化 | 桌面与浏览器的相机、渲染、着色、预览、图元拾取、轮廓和实例绘制 | [viewport.rs](../rust/formo_workbench/src/viewport.rs)、[分层面拾取](../rust/formo_workbench/src/viewport_face_pick.rs)、[实例绘制](../rust/formo_workbench/src/viewport_placement_gpu.rs)。只读客户端职责保留在 Workbench |
| 已 Rust 化 | 客户端请求序号、回复应用、增量校验、桌面最近项目与恢复文件存放 | [api.rs](../rust/formo_workbench/src/api.rs)、[project_store.rs](../rust/formo_workbench/src/project_store.rs)。服务端产生工程正文 |
| 已 Rust 化 | 焊点候选、网格邻接规划、Earcut、三角覆盖查询、面相交、平面切分、射线、局部折面测试 | [weld.rs](../rust/formo_core/src/weld.rs)、[mesh_plan.rs](../rust/formo_core/src/mesh_plan.rs)、[facegeom.rs](../rust/formo_core/src/facegeom.rs)、[coverage.rs](../rust/formo_core/src/coverage.rs)、[arrangement.rs](../rust/formo_core/src/arrangement.rs)、[pushpull_folds.rs](../rust/formo_core/src/pushpull_folds.rs)。这些是内核，命令还要管理状态 |
| 已 Rust 化 | 隐线遮挡、合线、分段与剖切的批量计算 | [hlr.rs](../rust/formo_core/src/hlr.rs)、[hlr_section.rs](../rust/formo_core/src/hlr_section.rs)、[hlr_spans.rs](../rust/formo_core/src/hlr_spans.rs)。图纸排版和导出仍经过 Python |
| 部分 | .fm / .igz 打开、延迟网格、保存与恢复 | [igz.py](../formats/igz.py) 负责文件结构、属性与对象建造。达到 2 MiB 的 JSON 才尝试 [jsondoc.rs](../rust/formo_core/src/jsondoc.rs) 的受支持子集。二进制块、非典型记录与小文件另有现有读取规则 |
| 部分 | 线、矩形、圆与弧、面重建、擦边、合并、整体定向 | [edits.py](../core/edits.py) 和 [history.py](../core/history.py) 组织拆边与命令。[orient.py](../core/orient.py) 使用 `triangulate_faces`，属性归属走 `covering_triangles`。拓扑写回及用户分割线仍在 Python |
| 部分 | 推拉、实体拉伸、倒角、偏移、路径跟随 | `Document._push_pull` 仍调用 [PushPullTool](../tools/pushpull.py)，平面重建调用 [cap_rebuild.py](../core/cap_rebuild.py) 和 Rust 共面筛选。倒角和跟随各有 [fillet.py](../core/fillet.py)、[sweep.py](../core/sweep.py) 规划 |
| 部分 | 移动、旋转、缩放、翻转、组、组件与剪贴板 | 客户端本地预览，服务端 [group.py](../core/group.py)、[history.py](../core/history.py) 提交，`Document.translation_shape` 核对三角化。打开组和粘贴复用 [group_edit.py](../views/viewport/group_edit.py)、[clipboard.py](../views/viewport/clipboard.py) |
| 部分 | 显示快照、材质、正反面纹理、背面、剖面、标注和地形等高线 | 服务端 `Document.snapshot` 负责可见性、对象 ID、UV 和字典装配。[annotations](../scripts/workbench_annotations.py)、[terrain](../scripts/workbench_terrain.py) 调用原生裁剪。基线仅开档的两个主图元数组走 [Rust JSON](../rust/formo_core/src/workbench_geometry_json.rs) |
| 部分 | OBJ、STL、DXF、SKP、IFC、矢量图与 GLB | [OBJ](../rust/formo_core/src/obj.rs) 和 [STL](../rust/formo_core/src/stl.rs) 在基线中负责原生**写出**。[OBJ 读取](../formats/obj.py)、[STL 读取](../formats/stl.py)、[GLB 网格构造](../formats/glb.py) 及其他格式仍有 Python 解析、映射与第三方库调用。导出可复用隐线与三角化结果 |
| 部分 | 布尔、实体诊断、地形、文字实体、建筑属性 | [solids.py](../core/solids.py) 将数据交给 Manifold3D，布尔后的来源面和材质映射仍需保留。[地形命令](../scripts/workbench_terrain.py)、[文字](../scripts/workbench_solid_text.py)、[BIM](../scripts/workbench_bim.py) 仍有 Python 业务规则 |
| 待迁 | 文档事务、回滚、撤销重做、编辑上下文、图层权限、对象树及选择规则 | [Scene](../core/scene.py)、[History](../core/history.py)、[Document](../scripts/formo_workbench.py)。先固定操作序列与身份契约，再按批量只读查询、变更集、事务所有权的顺序推进 |
| 待迁或保留适配 | 场景树、单位、偏好、摄影匹配、地理坐标、图纸、交付、渲染器集成和插件 | [Workbench 服务模块](../scripts)、[georef](../georef)、[plugins](../plugins)。先测量解算、布局、转换等独立算法。Python 控制台、扩展和 Blender 脚本保留宿主接口 |

## 扫描依据

- `rust-anything 5.3.1` 的 `map` 没有已登记的自动桥接单元。手写 PyO3 扩展实际注册了 **71 个函数、12 个类**。将 `wrap_pyfunction!` 和 `add_class` 的登记名、PyO3 改名和基线扩展实际公开的符号逐一核对后，全库 Python 中按属性名找到 122 个引用位置，覆盖 81 个符号，其中 26 个符号的直接引用只见于 `views/`。`earcut_indices` 以 `earcut` 导出，基线 `core/triangulate.py:473` 直接调用。另有 `marquee_box_sides` 通过 getattr 访问，`occlusion_span` 用于能力检查。无直接引用不能证明外部使用者不存在。[基线导出与调用点](../benchmarks/results/workbench-rust-migration/native.tsv)
- 全库 Python 扫描由工具识别 404 个源文件、1,059 个测试文件，0 个解析错误。聚焦后端及模型工具的第二遍扫描计 240 个源文件、97,938 行。它包括工具目录和资源脚本，排除了旧界面与测试驱动。静态导入包含局部和条件导入，不等同于运行时调用。客户端 107 个、核心 35 个 `.rs` 源文件单独核查入口与依赖。
- [分析明细](../benchmarks/results/workbench-rust-migration/analysis.tsv) 中，第 0 波的 `core/` 与 `formats/`、`georef/`、`tools/` 循环依赖，工具将 194 个文件合在一起。第 1 波 `plugins/` 和第 2 波 `scripts/` 也有动态代码或动态导入。自动首选的 `resources/blender/` 依赖 bpy 和 mathutils，脱离宿主没有独立运行价值。单文件分析显示 `lazy_mesh.py` 和 `arrangement.py` 可拆分，`history.py`、`orient.py` 和 Workbench 需逐步验证。
- 工具对 NumPy 的 ndarray 映射仅部分匹配，PySide6、Manifold3D、ezdxf、ifcopenshell、openskp、fontTools、pypdf、bpy、mathutils、certifi、truststore 和项目自有 `formo_core` 均没有可靠的自动对应。保留现有依赖边界。对 Qt 数学要复核单精度运算次序、舍入、退化面和平台校准。
- [操作索引](../benchmarks/results/workbench-rust-migration/operations.tsv) 枚举 144 个分派命令名（含 new、demo 与图纸命令）、68 个会话 action 值（含空值）。其中 136 个命令名在客户端有完整字符串。动态拼接的命令与兼容入口也需查分派，字符串出现不能证明 UI 覆盖。独立端点和服务端其他路由没有计入命令总数。

## 起点的九项实施建议

[分析器原始热点](../benchmarks/results/workbench-rust-migration/profile.tsv) 的耗时包括子调用和插桩，不能相加，也不能作为用户操作加速比。独立网格、共享组件、少量大网格和多层组各取 5,000 份几何。另有 Courtyard Pavilion 加 64 份 Walls 和 32×32 组内编辑。构造夹具及导入模块的时间排除在排序之外。

| 顺序 | 预期收益 / 风险 | 实测线索与迁移动作 | 验收主指标 |
|---|---|---|---|
| 1 | 高 / 低 | 独立小网格的 `_placement_indices` 5,000 次共 206.1 ms，内含三角化 90.8 ms。把 `coords[indices]`、float64 提升、叉积、开方与计数前缀移到原生三角化结束前。保留用于编辑的细面 | 新进程首次完整快照及打开到响应就绪。校验有序三角形和每面偏移 |
| 2 | 中高 / 中 | 同场景 `drawing_source` 203.7 ms，内含规划 154.7 ms、焊点 86.1 ms。Rust 已知道每个顶点的首个位置，减少 Python 的稳定排序和反向映射 | 顺序焊点与首次规划耗时。保留邻格焊接、负坐标、输入次序和批量路径 |
| 3 | 高 / 中 | 组内 14 次快照累计 1,092.4 ms，`coplanar_plane` 调用 13,324 次共 132.8 ms。同一轮廓又被读出用于三角化。批量计算可否显示平面轮廓 | 组内操作后快照。核对偏离阈值两侧、孔、退化边和共边选择 |
| 4 | 高 / 低 | 共享对象首开 `frame_axes` 5,001 次 54.6 ms、`group_scale` 5,000 次 34.2 ms。已确认纯平移的原型不必再算单位基底，局部自定义坐标系必须保留 | v3 原型开档到回复就绪。检查镜像、缩放、自定义轴及实际响应 |
| 5 | 中高 / 中 | 编辑序列 12 次 `_compact_json` 共 95.8 ms。复用 Rust 已有的几何编码器，量化长浮点数、短标识、字典遍历与内存复制，按完整回环成本取舍 | 输出逐字节一致，编辑、撤销和重做至服务端回复就绪 |
| 6 | 潜在高 / 高 | 5,000 面分在 8 个大组时，`_materialize` 179.1 ms，`_load_mesh_json` 163.2 ms。优先直接使用 Rust 拓扑规划，消除数组还原成嵌套字典再焊点。确认重复边、空环、属性和体量阈值后扩大范围 | 单个大组首次展示与进入编辑。核对环、属性、顺序、保存重开 |
| 7 | 潜在高 / 高 | 组内编辑 `editable_edge` 27,472 次，整个序列 `_layer_state` 88,966 次。分离一次快照内的可见性和可选性查询，避免隐藏边、锁定层和外部编辑上下文串用 | 大量可编辑边的操作、投影及选择一致性 |
| 8 | 中 / 高 | 画线时 `_plane_owners` 把 Rust 结果展开成 `xyz[indices].ravel().tolist()` 再送回 Rust。保留首次命中顺序，并审计平面重建的其他环和候选遍历 | 画线提交、面属性继承与撤销，不以单个覆盖函数计分 |
| 9 | 长期架构收益 / 很高 | 保持服务端命令和历史接口，逐步把连续数组、原生变更计划和局部拓扑维护收进 `formo_core`。先验证保存、删除、共享实例身份、编辑失败回滚和跨版本装载，再迁移文档所有权 | 同一编辑日志在桌面与 Web 得到相同模型，可在任意步骤保存重开 |

### 已知基线与取舍

- [十万独立小网格](../benchmarks/results/workbench-small-mesh-cold.md) 的历史桌面和 Web 首帧分别为 20.80 s、20.06 s。[共享原型](../benchmarks/results/workbench-shared-prototype-snapshot.md) 将另一类模型的 10 万例响应从 157,213,435 B 减到 66,855,155 B。两类数据不能混作一组。
- [通信优化](../benchmarks/results/workbench-modeling.md) 已覆盖局部提交。[场景基础设施](../benchmarks/results/workbench-scene-infrastructure.md) 已有实例化、分层拾取和 GPU 复用。保留客户端职责，暂不引入新协议、图形后端或设置开关。
- [旧面覆盖](../benchmarks/results/workbench-plane-coverage.md)、[重叠清理](../benchmarks/results/workbench-heal-snapshot.md)、[画线重建](../benchmarks/results/workbench-line-rebuild.md) 已做过多轮优化。尊重已完成的停止条件，不重跑已经拒绝的参数调整。
- 每项先做独立差分，再测同配置、同输入、同次数的生产路径。按[现行规则](../AGENTS.md#performance-optimization)比较最快有效整次耗时，只保留正确且不慢的版本。末次有效优化节省低于 15% 就转下一项，拒绝的候选记零。保留测试参考实现，生产端没有旧算法切换开关。
