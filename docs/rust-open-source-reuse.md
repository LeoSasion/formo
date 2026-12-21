# Rust 开源技术复用目录

[迁移路线图](workbench-rust-migration.md) · [项目规则](../AGENTS.md) · [行为契约](../rust/RULES.md) · [已有计算入口](../benchmarks/results/workbench-rust-migration/kernel-map.md) · [关键调用与失败边界](rust-source-audit.md) · [实测证据](../benchmarks/results/reuse/README.md)

## 独立桌面保存与恢复

Alpha 直接使用 [RustCrypto sha2 0.10.9](https://github.com/RustCrypto/hashes)（MIT 或 Apache-2.0）和 [BurntSushi same-file 1.0.6](https://github.com/BurntSushi/same-file)（Unlicense 或 MIT），见[实际锁文件](../rust/formo_workbench/Cargo.lock)和[许可补充](../rust/formo_workbench/THIRD_PARTY.txt)。[原生保存](../rust/formo_workbench/src/api/save_guard.rs)只保留打开字节的长度与 SHA-256，后台流式核对磁盘内容，用系统文件身份识别路径别名，复用临时文件和操作系统锁。无需第二套文档、原生 CAD 库或 Python。摘要用于检测内容变化，不证明发行者身份。

[保存测试](../rust/formo_workbench/src/api.rs)覆盖同长度异内容、锁定、另存、移走、无扩展名、备份和重复保存。[恢复测试](../rust/formo_workbench/src/project_store.rs)覆盖两个独立存储实例抢占、选择失效和释放。Windows 在替换前须关闭原目标句柄，短期锁由同目录临时文件持有。不能由此承诺任意网络盘、外部编辑器和异常断电下的并发写入安全。升级时重测文件锁和替换，重建许可记录。

## 新能力如何选型

先查 [formo_core](../rust/formo_core/src) 和本目录。找到合适实现后，固定提交和依赖，检查许可证、第三方来源及分发文件。用真实输入与边界反例核对结果、完整耗时和内存。选用时记录依赖、薄适配或局部复用的理由。只有现有方案存在具体差距才开发专用算法。每次采用或淘汰都更新条目和证据。

纯色通道复用 [formo_core 的颜色换算](../rust/formo_core/src/paint.rs)，原生和过渡宿主共用半整数取偶规则。保留工程原始通道，只在色板和命令边界派生字节。文件内引用按名称展开，[回归](../rust/formo_core/tests/fm_attributes.rs)覆盖几何、共享与撤销，不引入第二个颜色库。

每个会话只有一个权威文档。工作台、插件、CLI 和 MCP 共享 [Rust 命令与事务](../rust/formo_core/src/model/mod.rs)。正式建模只走 `formo_core`，每个操作保留一条实现。临时探针、上游应用和性能对照不进入产品。优先传递受影响的对象、索引与数据切片，避免全量转换。

复杂角点沿用[共面分区](../rust/formo_core/src/model/topology/pull/partition.rs)、[有向邻接](../rust/formo_core/src/model/topology/connectivity.rs)、[边面拆分与来源](../rust/formo_core/src/model/topology/edit.rs)和[侧壁扫掠](../rust/formo_core/src/model/topology/pull/sweep.rs)。原相邻推拉只处理端点分离的接缝。通用布尔库依赖闭合外壳，不能推断开放分区里哪些原边、内墙和多面共边必须保留。先在同一张图中按底点恢复各高度的邻接，不把整件转换为实体。

局部缩放先复用 [摆放坐标系](../rust/formo_core/src/model/geometry/orientation.rs)、[原轮廓重建](../rust/formo_core/src/model/geometry/prism.rs)和[顶点编辑](../rust/formo_core/src/model/topology/edit.rs)。旧的 `resize_prism` 需要给出所有正交分割面的位置，覆盖不了斜放轮廓、折线和已开洞自由网格的固定点缩放。新增命令只描述局部倍率和固定点，仍由原图验证、来源链和历史处理。禁止用非刚性摆放隐去几何变化，不引入第二个网格库。沿用[有向体积累加](../rust/formo_core/src/skin/volume.rs)，按[共享边连通分量](../rust/formo_core/src/model/topology/connectivity.rs)独立检查闭壳方向。复用原生开洞、推拉及分界识别检查[落盘后的可编辑性](../rust/formo_core/src/model/topology/scaling.rs)。

[着色轮廓](formo-api.md#方向和局部涂装)继续用 [formo_core 的轮廓构造](../rust/formo_core/src/model/profile.rs)及 [FM 稀疏属性](../rust/formo_core/src/model/fm_input/attributes.rs)。矩形模板与有孔棱柱的面序不同。复用现成无向端点对和局部坐标反射，按已证明的原顶点索引转移边的涂装。参照[推拉](../tools/pushpull.py)和[自动翻面](../core/mesh.py)的双面语义，避免再次三角化或按邻近位置猜材质。

[已有构件编组](formo-api.md#编组和解组已有构件)和移除共用[按原位置可逆移动](../rust/formo_core/src/model/document/slots.rs)。沿用 `Pose::child`、摆放精度校验、嵌套命中、尺寸证明与 FM 读写。组名和父级改变有项目特有的权限和引用约束，未引入额外场景树。父组涂装参照[原有整组解开行为](../core/history.py)，只传给没有自身材质的子件。

[原生选区移除](formo-api.md#按明确选区移除构件)沿用同一份 `Document`、原有补丁、事件及逆操作。仅保存被移除的记录和位置。外部场景或几何库没有 FM 定义顺序、组件引用、插件记录及图层权限这些约束，未引入额外依赖。[完整提交计时](../benchmarks/results/reuse/sdk-native-removal-1/README.md)核对了去掉重复 FM 编码后的文件一致性。

[改墙与调整正交棱柱](../rust/formo_core/src/model/geometry/prism.rs)复用既有轮廓、拉伸和材质逻辑。只调整局部坐标平面，重建后逐项比对边、面和孔环顺序。重新做布尔裁切可能改变这些顺序，破坏原构件的边面属性和尺寸锚点。[跨入口用例](../tests/test_formo_model_prism.py)覆盖窗、门、实墙、镜像和多孔楼板，无新增依赖。

[公开 Rust SDK](formo-plugin-api.md#公开-sdk-的验收顺序)服务于[独立桌面里程碑](rust-standalone.md)。桌面直接链接关闭 Python 特性的同一内核，复用已有工作台、视口、命令与文件原子发布。直接复用已有 wasmi、serde 与 schemars。独立工作台、CLI 和 MCP 使用同一个插件宿主和[七个可选模块](standalone-plugins.txt)，[实测](../benchmarks/results/reuse/sdk-native-desktop-1/README.md)包含原生文档手势、确认与文件往返。Sculta 语言层只参考批处理与诊断设计。保留 JSON 数据协议，取消语言解释器计划。第三方可自行选用 Rust crate、临时结构和经授权的外部求解器。只有正式写入使用共享内核的校验和事务。

[插件数据升级](formo-api.md#版本化记录与依赖)复用现有 [FM 记录](../rust/formo_core/src/model/data.rs)、[资源依赖与文档事务](../rust/formo_core/src/model/batch/records.rs)及 serde。wasmi 只执行插件的受限转换，记录、版本和依赖的最终校验由同一内核负责。[回滚与进程中断](../tests/test_formo_record_versions.py)和[七入口计时](../benchmarks/results/reuse/sdk-records-1/README.md)已覆盖首个插件。未增加独立数据库或脚本迁移器。

**状态按具体功能记录。** 候选表示尚待核查。已审计表示已追踪源码、许可和失败边界。已实测须能复现本地运行并指出未通过项。已接入须有正式调用入口及对应验收。某项通过不代表整个库可替代 FORMO。

[边材质与焊接](../benchmarks/results/reuse/sdk-welded-paint-1/README.md)复用 [formo_core 的逐点映射、格点和距离判据](../rust/formo_core/src/weld.rs)。新读取器保留稀疏行号，旧二进制块仅在实存边上验证无歧义的端点。通用最近邻查询无法证明同一坐标在不同构建时刻所指的顶点，未引入第二个空间索引库。

[带漆边的大文件](../benchmarks/results/reuse/sdk-painted-fm-1/README.md)复用 [formo_core 原生 FM 解析器](../rust/formo_core/src/jsondoc.rs)的网格块和材质识别。原生宿主读取值的字节范围，过渡工作台按块取回稀疏原始行。沿用现有通用 JSON 读取器处理不支持的输入，避免另建文件解析器。原生可编辑子集及交付指纹保持原约束。

[边面属性](formo-api.md#原始边和面属性)复用 `formo_core` 的[有序拓扑与来源链](../rust/formo_core/src/model/topology/lineage.rs)、[原生 FM 解析](../rust/formo_core/src/model/fm_input/attributes.rs)、工作台延迟网格和原有材质事务。复用 [FMG1](../rust/formo_plugin_api/src/mesh_packet.rs) 的几何传输，稀疏属性进入消息头。只需要[定义属性表](../benchmarks/results/reuse/sdk-property-reads-1/README.md)时，同一投影过程释放点和面环，复用原有的边标记、稀疏行和句柄校验。通用网格库没有本项目的双面材质引用、图层权限和实例编辑范围，保留这些校验在内核中。未增加第三方依赖。测量覆盖 64 个摆放共享 513 条属性，暂不另设属性二进制格式。见[原始记录](../benchmarks/results/reuse/sdk-attributes-1/README.md)。

[工作台尺寸端点](formo-api.md#保留尺寸端点)复用内核[拓扑来源](../rust/formo_core/src/model/topology/lineage.rs)、原有棱柱顺序验证、[顶点持有关系](../core/dimension.py)和文档命名空间。文件地址由适配层按现有有向边保存。第三方几何库无法判断两个重合摆放中哪一个持有标注，保留文档自己的身份与历史。未引入新依赖。见[回归与实测](../benchmarks/results/reuse/sdk-anchors-1/README.md)。

[间接依赖](formo-api.md#读取摆放的间接依赖)复用现有的分层路径、定义归属迁移和提交日志。读取时去重依赖键，提交时保留原有变化集，避免另建一套会随重做和分离失效的全局反向索引。工作台通知复用锁定的 ureq 和当前串行回环服务。最多 16 个待唤醒连接，等待期间继续接收建模请求。未增加外部服务或依赖。见[源码、实测和未采用方案](../benchmarks/results/reuse/sdk-dependencies-1/README.md)。

[组件增量事件](formo-api.md#按组件定义追踪变化)复用提交前已核验的写入集、分离前后的归属以及装配规划收集的定义键。全局重扫无法还原上一步的归属，也会重复访问未改动的几何。[批量几何特征](formo-api.md#批量几何特征)复用 [Sculta 提取器](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/features.rs#L1320)和已有摆放投影、方向变换、完整性与来源检查。单件接口仅返回平面数量，不提供区域量测。上游面积阈值和排序会截断结果，拟合区域也没有可直接编辑的原面身份。插件应按需要重新拾取和核验拓扑。已接入公开 Inspector。缓存按朝向保留局部报告，中心与引用按摆放生成，参见[首次查询、重复读取和改高后重读的实测](../benchmarks/results/reuse/sdk-definitions-1/README.md)。

[原边、构造线和面求交](formo-api.md#原边构造线和面求交)已接入。既有[捕捉和拆边](../core/topology.py#L255)在[已编译的捕捉实现](../rust/formo_core/src/snap.rs#L217)上使用 Qt 长度和相对容差，平行不返回交点。[交面编辑](../core/intersect.py)通过[投影区间裁切](../rust/formo_core/src/intersect.rs)只取有长度的交线。两者不能直接提供共线段、孤立相切点和共面区域。[Sculta 线段最近点](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/spatial.rs#L248)是私有距离函数，不保存重叠区间。[求交实现](../rust/formo_core/src/model/topology/intersections.rs)复用原始网格、[有向剖面事件](../rust/formo_core/src/model/topology/sections.rs)、区间交集与局部投影。采用 [GeoRust robust 1.2.0](https://github.com/georust/robust/blob/654f34cb8cdb3ae21bf59ef3472f92652942cd74/src/lib.rs#L77) 的自适应方向判据，并将已用的 [i_overlay 9.1.0](https://github.com/iShape-Rust/iOverlay/blob/117637e3a65804973da2bfd7c59f42773f4dcc0d/iOverlay/src/core/overlay.rs#L425) 用于共面面积。方向判定与输出坐标的舍入精度分开说明，避免用吸附容差强行合并近邻。两者分别已通过 [10 项](../benchmarks/results/reuse/sdk-intersections-1/robusttest.txt)和[585 项](../benchmarks/results/reuse/sdk-intersections-1/iOverlayA.txt)上游发行版测试。[七路径复测](../benchmarks/results/reuse/sdk-intersections-1/README.md)采用相邻边复用端点方向的实现，保留逐块范围筛选的失败对照。

[逐件点与实体关系](formo-api.md#点与实体的关系)已接入。[Sculta 的立体角判据](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/spatial.rs#L357)限制在上游 crate 内，只返回二值结果。按 GPL-3.0-or-later 保留来源与修改说明，局部适配到 [FORMO 已有面索引](../rust/formo_core/src/model/analysis/picking.rs)，复用[最近点和原面命中](../rust/formo_core/src/model/analysis/picking/nearest.rs)以及同一份 [Sculta 完整性检查](../rust/formo_core/src/model/analysis.rs)。补充边界容差、无法判定原因和摆放路径，避免每点重建三角片或仅凭包围盒判定内部。对已核实的直棱柱，完整三维立体角会重复处理上下相同的轮廓。[直棱柱分支](../rust/formo_core/src/model/analysis/picking/containment/prism.rs)以[原轮廓校验](../rust/formo_core/src/model/profile.rs)及[半开射线规则](../rust/formo_core/src/planar.rs)在原始分段上作等价降维，严格核对两端和每块侧壁，无需依赖圆柱标签。用 Sculta 包围盒预排带外点。[实测](../benchmarks/results/reuse/sdk-containment-1/README.md)末轮 2.23%，停止本项调优。

[任意平面剖切与局部邻接](formo-api.md#任意平面剖切与局部邻接)已接入。[Sculta 的水平截面](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/spatial.rs#L798)继续用于封闭实体水平量测，返回的量值缺少原边和面引用。针对开放面、孤边与孔环，复用 [FORMO 原始拓扑](../rust/formo_core/src/model/topology.rs)、[面平面与环](../rust/formo_core/src/model/explicit.rs)、[既有裁剪交点](../rust/formo_core/src/segment.rs)和从 Solid Inspector 提取的[有向遍历](../rust/formo_api/src/topology.rs)。按原始边求交，保留切点和共面来源，避免从剖分三角形拼回边界或另建场景。无新增外部依赖。

[组件拓扑编辑](formo-api.md#编辑单个实例或整份定义)直接复用 [`formo_core` 既有的组件计数与替换](../rust/formo_core/src/model/batch/definition.rs)、单件分离、[来源追踪](../rust/formo_core/src/model/topology/lineage.rs)和现有 FM 网格原型。Sculta 共享几何可供对照，无法单独表达本项目在摆放重新归属、混合嵌套和撤销后的来源约束。保留当前模型和一次提交。见[实测](../benchmarks/results/reuse/sdk-components-1/README.md)。

独立拾取与捕捉提供器沿用 [wasmi 工具会话](../rust/formo_plugin_host/src/tool.rs)、[相机投影](../rust/formo_workbench/src/viewport.rs)与既有命中距离规则。`formo_core` 的射线和边点查询用于实际模型。已通过 [PointerProvider](../rust/formo_plugin_api/src/provider.rs) 接入[测量网格示例](../rust/plugins/survey/src/lib.rs)。当前限桌面工具显式授权的指针采样，支持范围见[提供器契约](formo-plugin-api.md#独立拾取与捕捉提供器)。外部提供器只产生候选，宿主负责裁剪、选取和授权。避免向插件复制显示几何或内核的模型索引。

[重复面和内墙](../benchmarks/results/reuse/sdk-internal-1/README.md)需要原始边界、外环与孔洞身份，以及去重前后的引用次数。Sculta 的投影网格可给出整体流形与体积信息，无法还原原始孔环和重复面次序。[共享实现](../rust/formo_core/src/skin.rs)统一比较原始环的顶点身份与连接次序。STEP 的起点标准化需要保留绕向，无法直接复用来识别反向副本或重复顶点。[检查器](../plugins/solid_inspector.py)已经用同一内核判断可修复的副本。判定只产生候选，不自动修改开放或非流形几何。[inspect_skin](formo-api.md#按原始边界诊断面与边)复用现有 `MeshTopology::visit_edges`、实例解析与工作台的隔断标记。正式插件不再重复构建边索引。朝向对齐算法仍需完整邻接图。[诊断复查](../benchmarks/results/reuse/sdk-skin-2/README.md)与空间投影共用容量控制实现，分开计算预算。原生文档仅保留弱引用与诊断，不复制网格。

[原边分类和连通分量](../benchmarks/results/reuse/sdk-inspector-edges-2/README.md)复用原有并查集及内核的带向边遍历，工作台保留原相邻面列表语义。隔墙对壳体边计数和方向连通的作用不同，三角化后的流形统计无法还原输入对象或末尾孤边，未增加依赖。

[执行中的取消](formo-plugin-api.md#执行中的取消)复用 wasmi 2.0.6 的 `TypedFunc::call_resumable` 和原有宿主取消信号。未给来宾增加导入或回调线程。[测试](../rust/formo_plugin_host/src/fuel.rs)对照一次执行的冷、热燃料，覆盖大函数首次翻译和额度边界。升级 wasmi 时重验入口翻译错误与正常暂停的区别，防止重放已部分执行的操作。见[真实 Model Info 对照](../benchmarks/results/reuse/sdk-callbacks-1/README.md)。

文档生命周期沿用[工作台的项目切换与确认关闭](../rust/formo_workbench/src/projects.rs)、现有 wasmi 通知协议、订阅数量限制和取消机制。旧模型日志没有窗格绑定，视图帧也不能确认文档关闭。用[独立授权的桌面订阅](../rust/formo_plugin_host/src/lifecycle.rs)传递文档绑定的开始和结束，只携带当前文档的身份与修订。[真实插件及回放](../benchmarks/results/reuse/sdk-lifecycle-1/README.md)核对旧插件收不到新文档数据，关闭也不加入建模历史。

模型观察沿用 [formo_core 事务记录](../rust/formo_core/src/model/journal.rs)、共享的 `Arc<Changes>` 与撤销重做回执。沿用修订游标检测缺口，在同一份记录上实现[过滤与异步通知](formo-api.md#观察器投递与恢复)。[Model Info 模块](../rust/plugins/model_info/src/lib.rs)使用原有 wasmi、serde 和 schemars，后台队列由 Rust 标准库限长。各阶段按 [SDK 验收清单](formo-sdk-acceptance.md)确认，不另设事件数据库、消息代理或第二套撤销栈。高频视图事件独立于正式事务。

多命中与最近表面继续用 [FORMO 面来源与局部剖分](../rust/formo_core/src/model/analysis/picking.rs)和已有 [Sculta Bvh4](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/bvh4.rs#L450)。公开的最近距离遍历可以直连。上游 [Ericson 点到三角形函数](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/spatial.rs#L106)仅限库内调用，`clearance` 需要两份曲面，不能代替点查询。选用 GPL-3.0-or-later 下的局部适配，保留出处、稳定决胜和原面索引。复用 [射线谓词](../rust/formo_core/src/ray_triangle.rs)、[拓扑来源](../rust/formo_core/src/model/topology/lineage.rs)与共享摆放缓存，无需第二份空间树。[首次命中](../benchmarks/results/reuse/sdk-ray-handles-1/README.md)沿用最近交点的距离裁剪，原面引用和多命中共用路径表及定义印记。按[对照实测](../benchmarks/results/reuse/sdk-spatial-1/README.md)采用[按文档限量复用](../rust/formo_core/src/model/analysis/reuse.rs)。保留初次投影成本、工作台逐项校验和较慢场景的记录。

视口原位图像复用[工作台已有相机和画框](../rust/formo_workbench/src/viewport.rs)、[多窗格](../rust/formo_workbench/src/view_grid.rs)和现有 glam。公开类型只传矩阵、布局和资源引用，避免暴露设备或复制图像。已有 Blender 居中适配与重新取景无法保证构图，记录实际帧并[离线验证映射](../benchmarks/results/reuse/sdk-viewport-1/README.md)。[持续视口会话](../rust/formo_plugin_host/src/stream.rs)复用单帧校验、场景版本与标准库取消信号。各视角无需传回模型，详见[离线证据](../benchmarks/results/reuse/sdk-stream-1/README.md)。未引入图像服务或新渲染依赖。

### 有序折线与朝向

[自由开窗](formo-api.md#在实体侧面分区和开窗)复用内核的边界配对、拉伸侧壁、顶点移动、属性继承与来源链。[局部校验](../rust/formo_core/src/model/topology/opening.rs)限定原始环和对面一一对应。连续开窗沿用已有每面 32 孔上限，按实际顶点和反向环找对侧，避免同序假设。壁龛复用已有侧壁生成和面属性顺移。续推只改动四个底面顶点，打通时复用底面环，不保存独立的窗参数。原生视口拾取沿用已有面索引，接缝候选由[内核双精度射线判定](../rust/formo_core/src/ray_triangle.rs)复核，锁定、组件与可编辑几何使用同一遮挡规则。现有三角布尔仍不能证明正背面属性、尺寸锚点和原始分割边会随重建保留，故本操作不经中间三角网。桌面复用既有拾取索引，插件复用 [BoundaryPoint](../rust/formo_api/src/topology.rs) 和有范围的批量捕捉，无新依赖。见[对照测试](../tests/test_formo_model_free_window.py)。

[连续墙圈验收](rust-standalone.md#同一圈墙连续编辑)优先复用原始面环的[平面、投影与建图](../rust/formo_core/src/model/explicit.rs)、[相交和包含判定](../rust/formo_core/src/planar.rs)、[有向边拆分](../rust/formo_core/src/model/topology/edit.rs)、[共边和拉伸](../rust/formo_core/src/model/topology/pull.rs)与[来源映射](../rust/formo_core/src/model/topology/lineage.rs)。已有整件计数无法表示转角处的不同推拉方向或三面共边的墙脚。已复用[有向边访问](../rust/formo_core/src/model/topology/connectivity.rs)查找侧壁和背面。[扫过范围检查](../rust/formo_core/src/model/topology/volume.rs)复用 Sculta 的 `Aabb`、`Vec3` 和现有 `intervals::common`，用有限边段和实际面环复核接触。旧拾取射线会将零方向替换成很小的非零量，不适合判定恰好贴边的有限段。常规封闭体布尔排除了这一合法输入，三角化重建也不保留原始的分割边和全部属性。[触边分区](../rust/formo_core/src/model/topology/opening/contact.rs)沿用原边的全邻环拆分、共用轮廓截断及属性和索引映射。沿用[原有并查集](../rust/formo_core/src/skin/incidence.rs)，每份局部拓扑只在需要找背面时建立一次连通索引，避免每个候选重新展开高邻接边。没有新增布尔库或第二份持久几何。

已有分点的接合继续复用 `split_at` 对全部邻环的更新以及原始边来源。原有 `Span` 只能在一条边中插入两个新点，无法表达重用分点、前后两面分段不同以及接合后仍归地面所有的中段。只在原环上识别连续同向直线段，沿用既有拆边和截断。若原分点将成为无任何边引用的孤点则拒绝推穿。整模布尔和重新三角化无法保留这些分点或准确还原其归属，不另引库。

[外边分割](formo-api.md#按外边位置分割面)复用 [formo_core 拆边、分面和孔归属](../rust/formo_core/src/model/topology/edit.rs)与原拓扑来源链。接口共用 [BoundaryPoint](../rust/formo_api/src/topology.rs) 批量捕捉，桌面校验实际可见的目标。现有多边形布尔运算能输出区域，缺少拆边对所有相邻环的同步更新和原始面边引用关系。这里保留原生局部编辑，新增落盘精度及边界相切检查，无新依赖。见[两孔楼板对照](../tests/test_formo_model_cut_face.py)。

同一对象有多个面时，孤边或相邻面可能先命中同一顶点。原先直接沿用捕捉返回的边，无法证明该边在哪个外环上。工作台沿用已有的面拾取索引筛选可见原面。桌面和插件共用 [BoundaryPair](../rust/formo_api/src/topology/division.rs)，用同一版本两处命中的[有向邻接](../rust/formo_core/src/model/topology/connectivity.rs)确定共同外环及端点方向。沿用 `cut_face` 的原图校验和一次提交，避免读回整件网格或以剖分三角形的序号代替原面。没有新增依赖。

分界线与同一份拓扑内的孤边可能在面内相交或共线。仅检查目标面环无法发现重边和未连接的交点。优先复用原边[有限段求交](../rust/formo_core/src/model/topology/intersections/linear.rs)、[拆边与属性转移](../rust/formo_core/src/model/topology/edit.rs)、有向面环与来源追踪。显式建图保留输入连接，交互画线只在本次分界线上请求融合。避开把已有自由边和开放面全部转换为封闭实体，也不从显示三角形重建邻接。

跨分割线的直笔沿用原有[邻接索引](../rust/formo_core/src/model/topology/connectivity.rs)、[有向面积与交点插值](../rust/formo_core/src/model/topology/intersections/linear.rs)、[逐面分割](../rust/formo_core/src/model/topology/edit.rs)和[孤边接合](../rust/formo_core/src/model/topology/edit/crossings.rs)。单面操作不能独自确定下一面的边界，也无法保证重复拆边后仍引用原来的面。只补相邻面的次序、共同支承平面和共享交点核验。视口复用面拾取树和[有限线段裁剪](../rust/formo_core/src/model/topology/intersections/stroke.rs)检查整笔可见性。只测各段中点会漏掉接缝上的窄遮挡。实际接合仍在原始面环上进行。避免重新三角化后丢掉旧边和涂装，无新依赖。

闭合轮廓分区延续[已有偏移](../rust/formo_core/src/model/topology/offset.rs)的内外环归属。优先复用[原面投影](../rust/formo_core/src/model/explicit.rs)、[轮廓校验](../rust/formo_core/src/model/profile.rs)和[共边区域推拉](../rust/formo_core/src/model/topology/pull.rs)。现有矩形识别只表达两对对角坐标，不能描述斜面凹轮廓。显式建图无法单独记录新老面的对应，也不应替用户自动决定归属。只补原面内部的分区和校验，保留原有实体开洞与触边规则。

[连续画线](formo-api.md#连续画线与闭合成面)复用 [formo_core 有序线组](../rust/formo_core/src/model/geometry.rs)、[显式网格校验](../rust/formo_core/src/model/explicit.rs)及[拓扑来源](../rust/formo_core/src/model/topology/lineage.rs)。首点、边序、焊接容差和观察点决定的新面朝向影响后续推拉与稳定引用。直接使用布尔结果或三角网难以保留这些条件。既有 Newell 法向与 Qt 数值顺序提取到[共用实现](../rust/formo_core/src/drawing_vector.rs)，过渡宿主只转换点与返回顺序。单独的显式面复用[区域推拉](../rust/formo_core/src/model/topology/pull.rs)及原侧壁着色。无新增依赖。[实测和局限](rust-stage-review.md#连续画线和单面推拉)。

### 单面偏移与墙带

[原工具](../tools/offset.py#L520)内偏为正，外偏为负。偏移墙带和房间地面共用边。原有[轮廓运算](../core/offset.py#L96)在尖角截断斜接，保留共线分割。现有视口的凸轮廓预览只在显示坐标工作。正式命令应沿用[原始网格](../rust/formo_core/src/model/topology.rs)、[点边面与孔校验](../rust/formo_core/src/model/explicit.rs)和拆面来源，不为两个区域另建两个独立构件。

用已锁定的 `i_overlay 9.1.0` 编译对照 8×6 米矩形、分段矩形、L 形、宽 0.38/0.4 米窄条、锐角三角形和直角等腰三角形。正反各 200 毫米，`OutlineOffset::outline_as::<i64>` 的正负号与 FORMO 相反。矩形内缩为 7.6×5.6 米，窄条缩空。L 形内外轮廓可用。两个保留共线点选项同时打开仍丢失原第 3 米处分割，外偏时还会带出接缝顶点。锐角外偏可能生成截短斜接，与原工具的平截不同。

决定直接复用该库构造平面偏移区域。只接受能确认的单区域，校核方向与拓扑。共线原点沿边法线平移，只有在新轮廓上能唯一定位才插回。超出原工具斜接范围、多区域、坍缩和孔洞相交明确拒绝。现有孔、原始有向边、分割点及全部涂装仍由统一拓扑保管。

[本轮接入](../rust/formo_core/src/model/topology/offset.rs)关闭默认 5° 小转角平截，清除构造出的共线冗余点后恢复用户分割，逐段核对有向平行支撑线。8 m 宽、屋脊仅抬高 100 mm 的五边形外偏 200 mm，库的原始输出从 8 点变为 9 点，清理后保留 5 条用户边和正确交点。另一个六边形原可因短倒角消失和浅凹角增加一段而恰好仍是 6 点，现明确拒绝。偏移和推拉共用存储后离面误差检查。[回归用例](../rust/formo_core/tests/offset.rs)覆盖大坐标斜面、浅角、孔洞与共线分割。

## 已有与优先审计组

2026-12-16 对九个项目固定提交。表中“已实测”包含已完成相应能力的源码及许可审阅，详细取舍按功能记录在[源码审计](rust-source-audit.md)中。未引入的上游应用和工具只用于隔离验证。按[清单](../benchmarks/results/reuse/inventory)核对分包依赖及许可，更新时先复测发生变化的路径。

| 功能 | 归属、版本与上游 | 许可 | 关键入口 | 状态、依赖与决策 |
|---|---|---|---|---|
| 摆放隐藏与锁定 | FORMO [组编辑](../rust/formo_core/src/model/batch/edits.rs)与[工作台历史](../core/history.py) | 本仓 GPL-3.0-or-later | [接口](formo-api.md#隐藏与锁定单个摆放) · [实测](../benchmarks/results/reuse/README.md#对象的隐藏和锁定) | 已接入。复用按摆放 ID 的事务、权限和文件字段，沿用 HideCommand、LockCommand 的对象和选择语义。宿主有共享网格和独立图层保护，不需额外场景库。 |
| 已有构件改高 | FORMO [有序边识别](../rust/formo_core/src/model/prism.rs)、[几何](../rust/formo_core/src/model/geometry.rs)、Sculta 与 meshbrep（下列固定版本） | 沿用各自许可和归属 | [模型命令](formo-api.md#改变已有构件的高度) · [回归](../tests/test_formo_model_height.py) | 已接入。复用文件识别、已有孔环剖分、meshbrep 圆柱来源及 Sculta 完整性检查。只读计算可复用，独立构件仍可单独编辑。任意面或带局部修饰的实体未接入。 |
| 新文件写出 | [Stebalien/tempfile](https://github.com/Stebalien/tempfile/tree/5c8fa12eb584931b4f1bccfde87eb72fbfa7dc61) `3.27.0` | Steven Allen，MIT 或 Apache-2.0，见[随包声明](../rust/THIRD_PARTY.txt) | [Rust 写出](../rust/formo_cli/src/output.rs) · [保存验证](../tests/test_formo_native_save.py) | 已接入。复用桌面已有的 Rust 库及系统文件操作，使用同目录临时文件和 [persist_noclobber](https://docs.rs/tempfile/3.27.0/tempfile/struct.NamedTempFile.html#method.persist_noclobber) 发布，不允许替换已有文件。平台的断电保证和临时文件残留风险需分别核验。[实测](../benchmarks/results/reuse/README.md#无界面-mcp-保存) |
| 批量射线拾取 | [Sculta BVH4](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/bvh4.rs#L549) · FORMO 已有[面剖分](../rust/formo_core/src/triangulation.rs)和[射线判定](../rust/formo_core/src/ray_triangle.rs) | 沿用下方 Sculta 和本仓许可 | [建模查询](../rust/formo_core/src/model/analysis/picking.rs) · [实测](../benchmarks/results/reuse/README.md#批量射线拾取) | 已接入。复用已有依赖做候选筛选。最终相交沿用双精度判定，命中按源面和摆放顺序归并。索引仅在批内按共享定义与朝向复用。升级检查平行分量、截断、接缝、镜像和带孔面来源 |
| 可移植资源包 | [zip-rs/zip2](https://github.com/zip-rs/zip2/tree/14ded2960736eac53da02675114679892cf686b3) [9.9.0](https://docs.rs/crate/zip/9.9.0) | Mathijs van de Nes，[MIT](https://raw.githubusercontent.com/zip-rs/zip2/14ded2960736eac53da02675114679892cf686b3/LICENSE)。依赖归属和许可见[随附声明](../rust/THIRD_PARTY.txt) | [内存 ZIP](../rust/formo_core/src/model/resource_zip.rs) · [同一文档库](../rust/formo_core/src/model/resources.rs) · [回归](../tests/test_formo_model_bundles.py) | 已接入。禁用默认特性，使用 flate2 1.1.11 和 [zlib-rs 0.6.10](https://docs.rs/crate/zlib-rs/0.6.10) 的纯 Rust Deflate。复用压缩、重名、重叠、局部头和校验读取。只接受有界的 v1 清单，未采用文件系统提取。升级核查按原名查索引后解压、损坏包、现有提供器和事务。 |
| 原生文档材质表 | [indexmap-rs/indexmap](https://github.com/indexmap-rs/indexmap) `2.15.0` | MIT 或 Apache-2.0，见[发布公告](../rust/THIRD_PARTY.txt) | [文档](../rust/formo_core/src/model/document.rs) · [FM 读](../rust/formo_core/src/model/fm_input.rs)和[写](../rust/formo_core/src/model/fm.rs) | 已接入。沿用 CLI 已锁定的纯 Rust crate、`hashbrown`、`equivalent`。一个有序表同时负责名称查找、分页、追加、撤销截断和文件顺序，避免给每个摆放扫描全部材质。升级复核重复名称拒绝、历史分支和原始文件逐字节对照 |
| 本机工作台传输 | [algesten/ureq](https://github.com/algesten/ureq) `2.12.1` | MIT 或 Apache-2.0 | [Rust 宿主](../rust/formo_cli/src/workbench.rs) · [桌面](../rust/formo_workbench/src/api.rs) | 已接入。复用现有 Rust HTTP 客户端，关闭默认特性。绑定入口仅接受指定回环端点，不跟随重定向。升级核对超时、代理、数据上限和断开连接 |
| 带孔轮廓和直棱柱 | [Sculta 曲线模块](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/curves.rs#L393) · 本仓现有几何 | 见下方 Sculta 记录与本仓 GPL | [profile.rs](../rust/formo_core/src/model/profile.rs) · [实测](../benchmarks/results/reuse/README.md#带孔轮廓和楼板) | 已实测。8 个样本体积符合预期，端盖三角化不满足可编辑面和环要求。正式路径复用本仓焊接、轮廓谓词、Earcut、圆柱端盖与侧壁构造、索引传输。只对不完整水平投影另选轴并复核所有边界 |
| 面与孔洞剖分 | [Mapbox Earcut](https://github.com/mapbox/earcut) · [许可版本](https://github.com/mapbox/earcut/blob/5fe0c616e296afd6bf31709fef5ecaf02328a701/LICENSE) | ISC | [现有 Rust 实现](../rust/formo_core/src/earcut.rs) · [回归](../tests/test_earcut_rust.py) | 已接入。纯 Rust，沿用项目原有移植，三角片只用于计算，环顺序影响纹理与拾取。原始移植的上游提交未记录。发布公告按许可文件的 Git blob 校验 |
| 子元素引用与局部变更 | [uuid](https://github.com/uuid-rs/uuid) 1.29.3 v5，沿用下行依赖 | 同下 | [来源映射](../rust/formo_core/src/model/topology/lineage.rs) · [编辑](../rust/formo_core/src/model/topology/edit.rs) · [方向修复](../rust/plugins/solids/src/align.rs) | 已接入。复用已有文件身份、坐标存储精度、`linework` 点序、平面检查、显式网格和事务。Cadr 的历史依赖自己的拓扑，Sculta 检查整体实体，均不能直接给出 FORMO 原始有孔面及孤边的序号对应关系。插件用已有有向边遍历从指定面传播一致方向，允许开放分量，不替代内核实体判定。摘要为版本比对，不能证明数据来源可信 |
| IFC 稳定标识 | [uuid](https://github.com/uuid-rs/uuid) 1.29.3 v5 与 [sha1_smol](https://github.com/mitsuhiko/sha1-smol) 1.0.1 | MIT 或 Apache-2.0，后者 BSD-3-Clause，[声明与作者](../rust/THIRD_PARTY.txt) | [内核](../rust/formo_core/src/ifc_ids.rs) · [宿主语义键](../core/ifc_identity.py) · [实测](../benchmarks/results/reuse/README.md#ifc-稳定对象标识) | 已接入。纯 Rust 生成规定的 UUIDv5，保持 IFC 字母表和历史 JSON 键。文档指纹仍按原有摘要规则计算。升级复测跨文件标识、错误输入和独立读取器 |
| 插件声明与结果校验 | [jsonschema 0.66.1](https://docs.rs/jsonschema/0.66.1/jsonschema/) · [固定源码](https://github.com/Stranger6667/jsonschema/tree/0399b89fe0145d6be90492f513d6319b44d479bf/crates/jsonschema) | MIT，Dmitry Dygalo。纯 Rust，关闭默认功能 | [原生插件宿主](../rust/formo_plugin_host/src/schema.rs) · [ABI v2](formo-plugin-api.md#协议版本与执行类型) | 已接入。[五模块首个预览](../benchmarks/results/reuse/sdk-protocol-2/README.md)增加 2.0809 ms。校验对象结构、本地引用和数组上下限，注册时编译一次。关闭文件和网络解析，限制正则表达式。清单生成仍复用 schemars。升级时复查启动开销、离线解析、非法输入和写入前结果检查。依赖归属见[许可清单](../rust/THIRD_PARTY.txt) |
| 插件拓扑批量传输 | [postcard 1.1.3](https://docs.rs/postcard/1.1.3/postcard/) · [源码](https://github.com/jamesmunns/postcard/tree/718aa6a6850456017c19eeff67303c633f875736/source/postcard) | MIT 或 Apache-2.0，Anthony James Munns | `formo_plugin_api` | 已接入。只在宿主向 WASM 返回拓扑时使用 [FMG1](../rust/formo_plugin_api/src/mesh_packet.rs) 和 serde。外部协议及文件格式不变。768 段圆柱的[完整回调](../benchmarks/results/reuse/sdk-transfer-3/README.md)最快从 6.9811 降到 2.5368 ms。禁用默认功能，启用 use-std。随锁文件记录 cobs 和 embedded-io 许可。升级须复核坐标位、字段顺序、截断、尺寸和燃料 |
| Rust 插件执行 | [wasmi-labs/wasmi](https://github.com/wasmi-labs/wasmi) `2.0.6` | MIT 或 Apache-2.0 | [宿主](../rust/formo_plugin_host/src/lib.rs) · [契约](formo-plugin-api.md) | 已接入。桌面、CLI、MCP 共用注册表和 Rust 解释器，每次调用使用新实例，限制内存与指令预算。开启 `auto-dispatch`，用真实 WASM 回归调试构建。无文件或网络导入。升级需重测资源预算、权限与 ABI |
| 方向和共面关系 | [GeoRust/robust](https://github.com/georust/robust) `1.2.0` | Spade 和 GeoRust 开发者，MIT 或 Apache-2.0，保留 [MIT 声明](../rust/THIRD_PARTY.txt) | [linear.rs](../rust/formo_core/src/model/topology/intersections/linear.rs) | 已接入。纯 Rust，无运行依赖。复用 `orient2d` 和 `orient3d`。升级须复核斜穿角点、单位比例、近乎平行与共面孔洞。判据针对实际输入值，不能还原存储前的坐标 |
| 平面轮廓叠加 | [iShape-Rust/iOverlay](https://github.com/iShape-Rust/iOverlay) `i_overlay 9.1.0` | MIT 或 Apache-2.0，见锁定包 | [visible.rs](../rust/formo_core/src/visible.rs) · [锁文件](../rust/formo_core/Cargo.lock) | 已接入。保留可见面原有填充规则。[共面求交](../rust/formo_core/src/model/topology/intersections/area.rs)在两个宿主使用 i64 局部网格和奇偶填充，升级复验精度与洞环 |
| 空间、特征、检查和预览 | [wrong-nebula/sculta](https://github.com/wrong-nebula/sculta/tree/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b) 0.4.8-dev `bdf85539` | GPL-3.0-or-later | [spatial.rs](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/spatial.rs) · [计算内核](../rust/formo_core/src/model) | 已接入。纯 Rust 的 sculta-core 用于检查、特征、间距、截面、选面和 CPU 预览。单对查询与[批量净距检查](formo-api.md#批量净距检查)共用同一 `spatial::clearance`，保留薄重叠限制。[PolyMesh::scale](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/mesh.rs#L1562) 用于[镜像摆放](formo-api.md#镜像摆放)的临时分析投影，连同角点属性恢复向外绕向。保留 FORMO 文档、布尔及原始分段。开发版锁提交，升级复核近似和来源 |
| 拓扑、推拉、捕捉、布尔重建 | [sawhorse3d/sawhorse](https://github.com/sawhorse3d/sawhorse) 0.1.0-alpha.7 [`33e84f58`](https://github.com/sawhorse3d/sawhorse/tree/33e84f58dfd69d9b4b906111655eebeba2a13e3e) | MIT 或 Apache-2.0 | [上游](https://github.com/sawhorse3d/sawhorse/blob/33e84f58dfd69d9b4b906111655eebeba2a13e3e/crates/kernel/src/boolean.rs) · [FORMO](../core/mesh.py) | 已实测。纯 Rust 内核依赖 Manifold 0.16.0。借鉴用户分割线与重建策略。保留 FORMO 自由几何，复用既有角点键和面来源。[有序轮廓恢复](../rust/formo_core/src/contours.rs)已按当前模型的首点、孔环、重合点和不规则面专门适配，[实测](../benchmarks/results/reuse/README.md#布尔后的有序轮廓恢复)未引入第二套拓扑与推断数据 |
| 实体布尔与来源 | [larsbrubaker/manifold-rust](https://github.com/larsbrubaker/manifold-rust) 0.19.8 [`0ea2b7f5`](https://github.com/larsbrubaker/manifold-rust/tree/0ea2b7f52391e499447c3e26a41c5d830b50eed2) | Apache-2.0 | [上游](https://github.com/larsbrubaker/manifold-rust/blob/0ea2b7f52391e499447c3e26a41c5d830b50eed2/src/types_meshgl.rs) · [FORMO](../core/solids.py) | 已实测。纯 Rust，源码需同级 clipper2-rust。对照 0.16.0 和 0.19.8。完整操作及来源尚未同时达标，保留现用 C++ Manifold。manifold-csg 另属 C++ 绑定 |
| SKP | [iamahsanmehmood/openskp](https://github.com/iamahsanmehmood/openskp) 1.9.0 [`2ab050e6`](https://github.com/iamahsanmehmood/openskp/tree/2ab050e6bd2f4c4f47e34554c716ea161d722f57) | MIT | [上游](https://github.com/iamahsanmehmood/openskp/blob/2ab050e6bd2f4c4f47e34554c716ea161d722f57/packages/rust/src/lib.rs) · [FORMO](../formats/openskp_compat.py) | 已实测。Rust 包无运行依赖。已验证读取，已有文档重写丢失孤边和场景，标签有差异。保留固定的 [Python 1.4.0](../requirements.txt) 及修复用例 |
| 命令与插件 | [tangency-labs/solidcraft](https://github.com/tangency-labs/solidcraft) 0.65.0 [`e6ac67a3`](https://github.com/tangency-labs/solidcraft/tree/e6ac67a307d64e61ff51151fa52d86aae4bb387c) | MIT 或 Apache-2.0，品牌另计 | [上游](https://github.com/tangency-labs/solidcraft/blob/e6ac67a307d64e61ff51151fa52d86aae4bb387c/crates/craft-plugin/wit/plugin.wit) · [FORMO](../rust/formo_plugin_api/src/lib.rs) | 已实测。参考批次、权限和 WIT。Rust 工作区含 SolidCore、Wasmtime 与 vendor，不引入其宿主、字体和美术。沿用轻量 WASM 宿主 |
| 房间、墙与楼层 | [IPedrax/BIMCraft](https://github.com/IPedrax/BIMCraft) 1.0.0-pre.1 [`59b9c9b6`](https://github.com/IPedrax/BIMCraft/tree/59b9c9b6265d4d59e5aefaf8dcb5c8f3561a65e1) | MIT 或 Apache-2.0，分包复核 | [上游](https://github.com/IPedrax/BIMCraft/blob/59b9c9b6265d4d59e5aefaf8dcb5c8f3561a65e1/crates/core/src/rooms.rs) · [FORMO](../scripts/formo_workbench.py) | 已实测。借鉴分层边界与局部重算。保留 FORMO 楼层、房间和 IFC 数据，避免重建第二份模型。默认含 LAZ，另核对 NOTICE 中的 RVT 来源 |
| 非流形、历史、约束和隐藏线 | [ml-rust/cadr](https://github.com/ml-rust/cadr) 0.6.5 [`1f5587dc`](https://github.com/ml-rust/cadr/tree/1f5587dcdc16818e7a1b23b121c8b5034360e71a) | Apache-2.0 | [上游](https://github.com/ml-rust/cadr/blob/1f5587dcdc16818e7a1b23b121c8b5034360e71a/crates/cadr-brep/src/history/mod.rs) · [FORMO](../rust/formo_core/src/hlr_section.rs) | 已实测。参考径向边、变更历史及歧义处理。整套 Rust 拓扑和 numr 仍需适配，保留现有几何 |
| 曲面重建和 STEP | [neoscad/meshbrep](https://github.com/neoscad/meshbrep) 0.4.0 [`27cfbf86`](https://github.com/neoscad/meshbrep/tree/27cfbf86d9b1b862ec5ca0f88438f7bbd2e06208) | MIT 或 Apache-2.0 | [上游](https://github.com/neoscad/meshbrep/blob/27cfbf86d9b1b862ec5ca0f88438f7bbd2e06208/src/lib.rs) · [FORMO](../rust/formo_core/src/solid_mesh.rs) | 已接入。Rust 加 libm。用 [STEP 适配](../rust/formo_core/src/model/step.rs) 交付平面和可核实的解析圆柱。[坐标轴直角旋转](../rust/formo_core/src/model/geometry/orientation.rs)复用 [Transform::rotate](https://github.com/neoscad/meshbrep/blob/27cfbf86d9b1b862ec5ca0f88438f7bbd2e06208/src/primitives.rs#L42)，镜像单独保留绕向，手性正确后重建解析曲面。升级核对 48 种朝向的符号、原型不变及[独立读回](../benchmarks/results/reuse/axis-step.tsv)。OCCT 仅作外部回读 |
| DWG 与 DXF | [hakanaktt/acadrust](https://github.com/hakanaktt/acadrust) 0.6.9 [`c8a735f9`](https://github.com/hakanaktt/acadrust/tree/c8a735f96c6e27c13cb0a7860d3364f8298fa100) | MPL-2.0，含 ACadSharp 的 MIT 通知 | [上游](https://github.com/hakanaktt/acadrust/blob/c8a735f96c6e27c13cb0a7860d3364f8298fa100/src/io/dwg) · [FORMO](../formats/dwg_bridge.py) | 已实测。Rust 读写。未知对象与回读差异阻止替换。后续可评估诊断入口，保留 LibreDWG、ezdxf 与现有几何映射，复核 ACadSharp 通知 |

[自由边与三维折线](formo-api.md#自由边与三维折线)已接入。复用 FORMO 的 [WireMesh](../rust/formo_core/src/model/geometry.rs)、[焊点网格](../rust/formo_core/src/weld_cell.rs)和 FM 端点编码。轮廓与线组共用存储精度检查。Sculta 的面投影不能单独表达孤边及其顺序，故将索引保留在原网格，检查时直接提供孤边数。无需引入第二份场景或按交点重建拓扑。见[构造与验证](../rust/formo_core/src/model/linework.rs)和[跨入口对照](../benchmarks/results/reuse/README.md#自由边和轴网)。

[改变整个组件定义的高度](formo-api.md#改变整个组件定义的高度)直接复用 [直棱柱校验](../rust/formo_core/src/model/prism.rs)、[有序网格](../rust/formo_core/src/model/geometry.rs)、共享定义分离与现有可写性检查。[定义事务](../rust/formo_core/src/model/batch/definition.rs)用同一套 `Mesh::set_height` 更新局部几何，按最终定义交付一次。沿用 Arc 写时复制，保留实际孔环和曲线，不增加场景或外部依赖。

[选集汇总](formo-api.md#汇总选中构件)复用 [FORMO 原始计数和摆放](../rust/formo_core/src/model/geometry.rs)及[已有 Sculta 完整性检查](../rust/formo_core/src/model/analysis.rs)。原始面、孔和自由边的数量来自模型，投影仅用于表面积及可用体积。[汇总层](../rust/formo_core/src/model/batch/summary.rs)按摆放计入，在同一步按定义和朝向复用检查。沿用已锁定的依赖与许可证。模型涂装报告和此查询的面积口径有别，不能互相替换。

[模型信息](../benchmarks/results/reuse/README.md#工作台与绑定-mcp-的模型信息)已接入 [formo_core 统计归约](../rust/formo_core/src/takeoff.rs)，复用 [Newell 面几何](../rust/formo_core/src/facegeom.rs)、[边界与校准向量](../rust/formo_core/src/python.rs)及 [BIM 测量](../core/bim.py)。原始外环的三角形估算、涂装有效面、孔洞净面积、层级继承和 Qt 单精度位置都属于现有口径。Sculta 的拓扑面积适合实体检查，不能直接替代涂装表。无新增生产依赖。

[原始边与顶点捕捉](formo-api.md#捕捉原始边和顶点)复用 [FORMO 双精度线段参数](../rust/formo_core/src/segment.rs)与[公开边表](../rust/formo_core/src/model/edges.rs)。[Sculta 四叉包围盒树](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/bvh4.rs#L286)用于保守筛选，精确距离与等距顺序由 [formo_core](../rust/formo_core/src/model/snap.rs) 判断。沿用当前锁定的 GPL-3.0-or-later 依赖。Sawhorse 的 [closest_on_segment](https://github.com/sawhorse3d/sawhorse/blob/33e84f58dfd69d9b4b906111655eebeba2a13e3e/crates/inference/src/infer.rs#L824)针对射线，已有视口捕捉按像素判断，均不能直接给出原始边的三维点距。[实测与独立穷举核对](../benchmarks/results/reuse/README.md#捕捉原始边和顶点)

[按页读取有向边](formo-api.md#按页读取边)已接入。原生与工作台复用[首次出现顺序编号](../rust/formo_core/src/index_order.rs)，从原网格和受检的延迟数组读取端点与邻接。三角投影会加入孔面辅助边且缺少孤边，不能满足这项查询。仅在[统一内核](../rust/formo_core/src/model/edges.rs)计算摆放和弦长。见[复测结果](../benchmarks/results/reuse/README.md#按页读取有向边)。

[线框成面](formo-api.md#线框成面)已复用本仓 [trace_plan](../rust/formo_core/src/contours.rs) 和[带孔轮廓内核](../rust/formo_core/src/model/profile.rs)。前者按拓扑追踪各环，后者复核包含、相交、孔和剖分。复用原组与原边，避免引入另一个拓扑模型。[直接传递索引的候选](../benchmarks/results/reuse/README.md#既有线框成面和拉伸)未降低完整事务耗时，保留首版。

[嵌套摆放](formo-api.md#读取嵌套组和世界坐标)复用 [组的父子关系与坐标合成约定](../core/group.py)、`jsondoc::mesh_blocks` 的原型读取和 [formo_core 的朝向及位置运算](../rust/formo_core/src/model/geometry.rs)。[层级查询](../rust/formo_core/src/model/hierarchy.rs)从原生文档或当前工作台文档沿路径借用已有记录，坐标逐级按工作台精度处理。Sculta 的共享原型和事务检查点作为设计参照。FORMO 的空容器、独立子件 ID 和现有文件引用由原文档管理，不再建第二份场景。见[五入口测试](../benchmarks/results/reuse/README.md#按层读取嵌套摆放)。

[跨层共享定义](formo-api.md#顶层和嵌套组件共用定义)继续使用 [formo_core 的原型与分离历史](../rust/formo_core/src/model/document.rs)和 [FM 读写](../rust/formo_core/src/model/fm_input.rs)。文件的首个网格持有者和第一个可操作的顶层实例可以不同。两者复用同一份不可变几何，分离时记录顶层引用的转交。按文件遍历顺序只写一份原型，不能仅凭外形相同归并。参见[真实工作台文件与校验](../benchmarks/results/reuse/README.md#跨层共享组件的文件读写)。

[按需获取命令参数](formo-api.md#按需查询操作与插件参数)直接使用 [formo_api](../rust/formo_api/src/discovery.rs) 的 schemars 定义和 [formo_plugin_host](../rust/formo_plugin_host/src/lib.rs) 的已登记插件。上游 CLI 与 MCP 的发现方式可借鉴，无须再维护操作清单、插件注册表或解释器。只缓存静态类型，权限和插件始终按当前会话生成。[跨入口验证与实测](../benchmarks/results/reuse/README.md#按需查询操作与插件参数)。

[创建嵌套组](formo-api.md#从组件创建嵌套组)复用 [Positions 阵列生成与精度检查](../rust/formo_core/src/model/placements.rs)、[既有的共享定义与历史](../rust/formo_core/src/model/document/assembly.rs)、[工作台组与子件的归属](../core/group.py)。[Rust 楼层插件](../rust/plugins/levels/src/lib.rs)只描述每层参数和要调用的命令。没有引入插件场景或重复生成网格。见[按层布置与历史对照](../tests/test_formo_model_place_assembly.py)。

[子件定位与检查](formo-api.md#按路径检查楼层和子件)沿用 [层级解析](../rust/formo_core/src/model/hierarchy.rs)、[共享定义交接与只读寻址](../rust/formo_core/src/model/batch/member.rs)及现有 Sculta 分析、原边、捕捉和受控 STEP 写出。解析只返回当前节点与世界变换。顶层实例分离后重新确定共享来源，子件不进入写索引。沿用 `schemars` 的模式值生成 WASM 清单，避免同一份参数模式再序列化。见[原始对照与成本](../benchmarks/results/reuse/README.md#按路径检查楼层和子件)。

[按楼层或整栋预览](formo-api.md#预览整栋或单层)直接复用 Sculta 的 `PolyMesh::append_mesh` 与 `render_view_png_bytes`。由 [formo_core](../rust/formo_core/src/model/analysis.rs) 计算各来源的精确朝向和偏移，按需组装有额度限制的临时几何。显式选件与整栋共用一套投影、相机和图片返回值。避免持有第二份场景。核对[七个视角](../tests/test_formo_model_assembly_preview.py)和[实际开销](../benchmarks/results/reuse/README.md#整栋与楼层的图片预览)。

[整栋与楼层汇总](formo-api.md#汇总整栋或单层)沿用 [整组量测遍历](../rust/formo_core/src/model/hierarchy.rs)、[按来源与朝向分析](../rust/formo_core/src/model/analysis.rs)和[工程量归并](../rust/formo_core/src/model/batch/summary.rs)。每件沿用当前世界坐标，不把几何复制成一个新网格。相同来源和朝向只算一次拓扑，逐件用一个字节记录加法顺序。容器自身的网格独立计入。已有的工作台 BIM 分项、涂装和 CSV 继续由完整报告提供。[性能与对照](../benchmarks/results/reuse/README.md#汇总整栋或单层)。

[嵌套变换和空间选择](formo-api.md#量测和移动整栋)共用 [`geometry::placed` 与计数归并](../rust/formo_core/src/model/geometry.rs)，按层合成摆放。对照工作台 [`placement_points`](../core/group.py) 的逐点极值，逐个验证隐藏或锁定的子件。轴置换与镜像可用局部范围直接得出极值，无须构造合并网格。过渡 Qt 宿主仍拒绝非轴向的摆放，未加入第二套几何库。[工作台整栋移动与旋转](../benchmarks/results/reuse/README.md#工作台移动与旋转整栋)也通过 `edit_objects` 更新顶层矩阵，省去图层命令前后的两次全树扫描。

[斜向摆放](rust-stage-review.md#斜向摆放与继续绘制)直接复用已审核的 meshbrep `Transform::rotate` 和 sculta-core `Vec3`。[方向合成](../rust/formo_core/src/model/geometry/orientation.rs)保留正交轴、镜像和局部残角。[范围](../rust/formo_core/src/model/geometry/bounds.rs)直接投影不可变定义中的实际顶点，紧凑方盒才取八角。通用矩阵库无法替代 FM 版本、尺寸引用、原型共享和逐层舍入的验证。这部分继续由 formo_core 承接，无新依赖。

[工作平面矩形](formo-api.md#在任意工作平面画矩形)沿用下述 Sculta 的 `ortho_ref_dir` 投影参考轴、原有矩形原型和刚性摆放。上游在几乎平行时会自行改选方向。为保护用户键入尺寸的朝向，显式退化参考轴先在 [Orientation](../rust/formo_core/src/model/geometry/orientation.rs) 拒绝。默认投影 X，长度小于 0.1 时按工作台原有规则选 Y。两个分支用同一法向和双精度阈值做预览、约束和提交。没有新增几何依赖。

[任意方向旋转](formo-api.md#绕任意方向旋转)复用 sculta-core 的 [ortho_ref_dir](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/analytic.rs#L99) 和内核的稳健方向归一化。meshbrep 自身接收三轴角度，先把旋转轴变到局部 Z，组合三个三阶矩阵即可继续使用同一角度路径。没有变换或拷贝整份网格。[对照](../rust/formo_core/tests/rotation/direction.rs)覆盖方向正负、极端倍率、主轴精确性和保存重开。

[显式网格](../rust/formo_core/src/model/explicit.rs)复用现有线框的顶点首次出现顺序、焊接校验、轮廓自交和孔洞检查、Earcut、FM 端点与工作台延迟计划。任意平面只在校验和带孔面分析时投影。未采用闭合实体转换来构建编辑网格，该转换无法保证孤边、非流形邻接和分割边的语义。见[构建契约](formo-api.md#显式批量构建)。

[边面属性](formo-api.md#原始边和面属性)沿用 `formo_core` 的显式图、历史和按几何身份复用的投影索引。属性行、句柄与履历按版本独立更新，几何未变化时复用点、边、环和分析结果。真实拓扑变化仍重建和验证。见[连续编辑、拾取和进程内存](../benchmarks/results/reuse/sdk-attribute-edits-2/README.md)。

## 共同的验收边界

- 自由几何允许孤边、开口、非流形及用户分割线。封闭实体另查方向、孔洞、体积、薄体、大坐标和共面。BIM 构件另查宿主、楼层、分类和交付数据。
- 记录精度、单位、稳定引用、面来源、材质、图层、父子实例、文件往返、失败整批回滚和单次撤销重做。语义改变或有损降级不能计成加速。
- 相同构建、工作量、条件和次数取最快有效整次样本。分别测核心、装配、命令和端到端。各阶段最低值不可相加。新增能力报绝对成本。依照 [AGENTS.md](../AGENTS.md#performance-optimization)，同一功能末次有效优化节省低于 15% 即换项。正确性修复与验证独立完成。

## 按需复核的候选

下列为选型线索，尚未按优先组标准验收。引入前需补全提交、许可、依赖、实际调用和成本。

| 功能 | 上游 | 需要验证的差距 |
|---|---|---|
| 几何一致性 | [springcraft-ai/brep-conformance](https://github.com/springcraft-ai/brep-conformance) | 复用几何测试契约与适配器，按自由几何、实体、构件分别验收 |
| 布尔与基准 | [komietty/boolmesh](https://github.com/komietty/boolmesh)、[zmerlynn/manifold-csg](https://github.com/zmerlynn/manifold-csg) | 后者为 C++ Manifold 绑定，单列编译与跨语言成本 |
| SKP 交叉核验 | [hew3d/skpwright](https://github.com/hew3d/skpwright)、[dutchman-cad/skp](https://github.com/dutchman-cad/skp) | 区分经典、VFF、材质、场景、标注和写入能力 |
| DXF | [ixmilia/dxf-rs](https://github.com/ixmilia/dxf-rs) | 复核单位、布局、文字及未知记录的保留 |
| IFC 和工程量 | [LTplus-AG/ifc-lite](https://github.com/LTplus-AG/ifc-lite)、[ml-rust/ifcr](https://github.com/ml-rust/ifcr)、[ml-rust/aecr](https://github.com/ml-rust/aecr) | 分别核对 FORMO 自有 IFC 导出、工程量与 IfcOpenShell 的 EXPRESS 交付校验 |
| 草图与约束 | [neoscad/sketch-solver](https://github.com/neoscad/sketch-solver)、[akiselev/solverang](https://github.com/akiselev/solverang)、[muni-works/vcad](https://github.com/muni-works/vcad) | 欠约束与冲突诊断、增量求解、重放一致性 |
| 制图与 PDF | [draconitic-labs/gnomon](https://github.com/draconitic-labs/gnomon)、[LaurenzV/krilla](https://github.com/LaurenzV/krilla)、[J-F-Liu/lopdf](https://github.com/J-F-Liu/lopdf) | 比例、字体、矢量图纸、中文文字与图层 |
| 空间查询和稳健谓词 | [dimforge/parry](https://github.com/dimforge/parry)、[georust/rstar](https://github.com/georust/rstar) | 实际索引维护成本、距离、近退化结果 |
| 轮廓、曲线和三角网 | [jbuckmccready/cavalier_contours](https://github.com/jbuckmccready/cavalier_contours)、[Stoeoef/spade](https://github.com/Stoeoef/spade)、[mattatz/curvo](https://github.com/mattatz/curvo)、[Arinko-inc/geo-straight-skeleton](https://github.com/Arinko-inc/geo-straight-skeleton) | 圆弧、孔洞、偏移、曲面和屋面 |
| 隐式与地理坐标 | [mkeeter/fidget](https://github.com/mkeeter/fidget)、[3liz/proj4rs](https://github.com/3liz/proj4rs) | 单位与大坐标，避免以网格误差代替解析误差 |
| 建模内核参考 | [ricosjp/truck](https://github.com/ricosjp/truck)、[virtualritz/monstertruck](https://github.com/virtualritz/monstertruck)、[tangency-labs/solidcore](https://github.com/tangency-labs/solidcore)、[OpenGeometry-io/OpenGeometry](https://github.com/OpenGeometry-io/OpenGeometry)、[springcraft-ai/springrep](https://github.com/springcraft-ai/springrep)、[timschmidt/csgrs](https://github.com/timschmidt/csgrs)、[Open-Physical-Systems/Chamfera](https://github.com/Open-Physical-Systems/Chamfera)、[netrondev/cadrs](https://github.com/netrondev/cadrs) | 核对拓扑、容差、来源与编辑生命周期，避免第二套场景 |
| 应用与原生绑定 | [KittyCAD/modeling-app](https://github.com/KittyCAD/modeling-app)、[bschwind/opencascade-rs](https://github.com/bschwind/opencascade-rs) | 应用交互分工，后者为 C++ 绑定 |
| 历史参考 | [hannobraun/fornjot](https://github.com/hannobraun/fornjot)、[CADmium-Co/CADmium](https://github.com/CADmium-Co/CADmium) | 归档项目只用于设计追溯 |

### 共面分割后的局部推拉

[九格斜板](../examples/model/inclined-grid.json)中心的四条边分属不同相邻面。旧的完整孔环配对无法表达这种连接。新增的[分区检查](../rust/formo_core/src/model/topology/pull/partition.rs)沿用原始 `SurfaceGraph` 和 `EdgeUse`，按共边追踪交点。共边以外的部分复用 `Projection::off2`、`planar::segments_meet` 与 `volume::contains` 判相交、距离和包含。重开时复用[沿侧壁找到原边](../rust/formo_core/src/model/topology/connectivity/strip.rs)与平移检查，生成顶面、侧壁和颜色共用[原推拉](../rust/formo_core/src/model/topology/pull.rs)。无需转封闭实体或新增依赖。保留合法三面共边，重叠支承、孤立共点仍拒绝，后续[共墙验收](rust-stage-review.md#相邻高低分区)增加相邻推拉。[阶段检查](rust-stage-review.md#分割后局部推拉)分别记录内核、实际入口和发行结果。

[分界平移](../rust/formo_core/src/model/topology/seam.rs)继续用有向边邻接、洞边的支承线位移、平面投影、环自交、`formo_core` 的有限线段和存储精度校验。原来只配对贯通孔两侧的边，无法表达同一平面上的普通交点。增加的部分是沿直分界找唯一延续，并验证每条被牵动的支承段。[扫掠](../rust/formo_core/src/model/topology/seam/sweep.rs)仅在支承有偏转时使用现有 Sculta `Bvh4` 索引移动区域，不建立第二份全模。单个投影或包围盒不能确认实际接触。未新增依赖。见[反例和跨入口检查](rust-stage-review.md#连续分界移边)。

[相邻推拉](../rust/formo_core/src/model/topology/pull/terrace.rs)复用 `SurfaceGraph` 的有向环、`translation`、共面扇区、分区支承、`Splits` 和 `divide`。既有四边墙遍历不能直接通过低台阶带来的第五个点。仅从已证明的共棱位置补充[侧壁遍历](../rust/formo_core/src/model/topology/pull/terrace/restore.rs)，用同一精度规则核对产生和重开的顶点。推拉与移边共用有限段高度裁剪，继续用 Sculta 的向量和包围盒。保留开放底面、合法三面接缝和拆分来源。整模布尔需要先补成封闭体，无法直接表达这些输入。未引入新依赖。

[等高接合](rust-stage-review.md#相邻分区等高连接)仍走同一分区推拉。复用已有顶边、端点、有限扫掠和落盘校验。[从等高分开](../rust/formo_core/src/model/topology/pull/terrace/level.rs)只更新所选顶面和相邻侧壁，继续用原拆墙方法和正反面涂装规则。没有单独焊接全网格或引入新依赖。

[多条独立接缝](rust-stage-review.md#多条独立接缝)沿用接平、分段、侧壁重接和有限扫掠。原两格遍历无法判断同一侧壁两端各有一个中间点的情形。改为从[每条有向共边](../rust/formo_core/src/model/topology/pull/terrace/ridge.rs)沿顶环和支承环分别核对两端，在一次事务内接合。只恢复本次相邻的分区和确需验证的远端接缝。没有按格数分派或引入其他内核。

[多面共角](rust-stage-review.md#多条接缝共用角点)继续使用 `SurfaceGraph`、`Projection`、有向环遍历、`split_at`、`divide`、侧壁和来源映射。只有两端的度数无法辨认多面共边，也无法保护静止顶点，故补[完整入射核对](../rust/formo_core/src/model/topology/pull/terrace/fan.rs)及[分段重接](../rust/formo_core/src/model/topology/pull/terrace/level.rs)。局部邻接证明只在同一张只读网格和原支承平面复用。没有新增依赖，保留原始开放面、非流形接触和人工分割。[实测记录](../benchmarks/results/formo-core-snapshots/shared-corner.tsv)含 64、128、256 个扇区。

### 从原有交点继续分割

[跨交点检查](../rust/formo_core/src/model/topology/edit/span/junction.rs)沿用 [SurfaceGraph](../rust/formo_core/src/model/topology/connectivity.rs) 中的有向边、每点度数和反向相邻面。分区推拉和画线共用外环转角。向量侧别调用[原投影方向判定](../rust/formo_core/src/model/topology/intersections/linear.rs)中的 `robust::orient2d`。不重建平面边图，不按显示网格猜测邻接。单有点坐标无法判定缝隙和重复覆盖，因此按实际绕行及直线两侧验证连续性。精度前后的交接、孔、孤边和引用仍走原来的画线流程。暂不穿过折角、反角扇区或同点的其他线网。

### 多分区连续推拉的复用取舍

早期 `pull::partition` 将整网格限定为两个面，新增第二个内轮廓会使两块面一起失去推拉。采用 [原始有向邻接](../rust/formo_core/src/model/topology/connectivity.rs) 与完整反向共环识别当前面的每个邻居，沿用显式面环、原坐标、[局部推拉](../rust/formo_core/src/model/topology/pull.rs)、共边墙带、正反面属性和既有来源映射。视口读取同一资格判断，提交时再按距离核实扫过区域。检查复用 [面与包围盒](../rust/formo_core/src/model/topology/volume.rs)、Sculta 的 `Aabb`、`Vec3` 和现有平面包含、有限线段距离。保留孔洞和凹口的净空。对方向、未接合交线或近距离关系无法证明安全的编辑先拒绝。整模布尔不能保持局部稳定引用，三角形外壳也不能替代合法孤边和三面共边。本项无需新增依赖。

### 轮廓推到相对平面

[原有窗口](../rust/formo_core/src/model/topology/opening.rs)可处理正交矩形、贴边贯通和深度调整。独立轮廓能直接在斜面上拉起或下压，但任意内环遇到对面会作为障碍拒绝。继续用同一 `pull_face` 判断目标，沿用原面环和拓扑连通分量、局部精度与净空检查、[平面包含](../rust/formo_core/src/model/profile.rs)、[侧壁生成](../rust/formo_core/src/model/geometry.rs)以及原有移除内面、属性继承和来源记录。需要证明目标面反向平行、距离吻合、开口完全在其有效区域内。按原始拓扑核验可保留孔环和已有面内分割。整体布尔和重新拟合三角汤会丢失编辑边、颜色与原始引用，故不引入第二套几何。

贯通提示也在同一内核按当前面查询。沿用 `read_leaf` 的局部图、网格句柄、图层检查与预算。矩形和贴边情况复用已有控件，其他内环复用接触检查和方向判据。只在首击查询，传递目标面和深度。视口不重建对面拓扑，插件不必下载整份网格。

### 联动移动和原线框成面

[移动已有点、边、面](../rust/formo_core/src/model/topology/linked.rs)直接按 `SurfaceGraph` 与 `move_vertices` 的有序顶点更新。复用 [Sculta BVH4](../rust/formo_core/src/model/topology/linked/sweep.rs)查找可能进入扫掠范围的原面与孤边，并沿用 [Earcut 和边界核对](../rust/formo_core/src/model/profile.rs)。通用静态相交查询无法区分允许的共点、共边和编辑过程临时翻折。只对可能接触的组合做有界的连续分离检查，三角片仅供验证，不写回图。共用[朝向、闭壳及操作控件验证](../rust/formo_core/src/model/topology/scaling.rs)。

[闭合边线](formo-api.md#闭合边线成面)复用 [`trace_plan`](../rust/formo_core/src/contours.rs)、已有局部投影、方向规则和[显式面校验](../rust/formo_core/src/model/explicit.rs)。保持点边身份，省去用外部实体布尔重建临时壳体的转换。未引入新依赖。

### 沿现有侧壁继续推拉

上一次位移在当前网格中已有对应点和侧壁。[正交洞口](../rust/formo_core/src/model/topology/opening.rs)会沿四边形找到对边，既有检查还要求轴向矩形和特定的背面。[局部推拉](../rust/formo_core/src/model/topology/pull.rs)只识别自由环或共面接缝，无法继续编辑一般顶面。将有向四边形的对边遍历放回 [SurfaceGraph](../rust/formo_core/src/model/topology/connectivity.rs)，以同一支承孔环、现有侧壁、`MeshTopology::visit_edges` 已统计的动点边数与存储精度识别可续推表面。复用 `pull_face` 与 `pull_target`。在支承环上检查总扫掠量，另校验从当前坐标开始的本次位移。保留动点、侧壁、属性与来源，无需维护上一步的工具状态或生成重叠棱柱。

### 同时移动两侧的轮廓边

[偏移](../rust/formo_core/src/model/topology/offset.rs)借助 iOverlay 计算一整个环的等距线，并校验分点与原始边序。本次只移动选中的一段，要求每一个端点沿自己的原邻边移动、两侧共用同一组原始侧壁并保留引用。完整孔环复用侧壁遍历、支承面法向、逐轴位移校验及扫掠接触判据，正交与斜面共用算法。贴到墙脚的开放边界继续校验原始支承条带和地面分点。工作台从内核获得每个端点的预览方向。正式变更复用 `move_opening_edge`、`move_vertices`、精度检查与拓扑历史。
