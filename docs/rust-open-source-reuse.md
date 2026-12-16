# Rust 开源技术复用目录

[迁移路线图](workbench-rust-migration.md) · [项目规则](../AGENTS.md) · [行为契约](../rust/RULES.md) · [已有计算入口](../benchmarks/results/workbench-rust-migration/kernel-map.md) · [关键调用与失败边界](rust-source-audit.md) · [实测证据](../benchmarks/results/reuse/README.md)

## 新能力如何选型

先查 [formo_core](../rust/formo_core/src) 和本目录。找到合适实现后，固定提交和依赖，检查许可证、第三方来源及分发文件。用真实输入与边界反例核对结果、完整耗时和内存。选用时记录依赖、薄适配或局部复用的理由。只有现有方案存在具体差距才开发专用算法。每次采用或淘汰都更新条目和证据。

每个会话只有一个权威文档。工作台、插件、CLI 和 MCP 共享 [Rust 命令与事务](../rust/formo_core/src/model/mod.rs)。正式建模只走 `formo_core`，每个操作保留一条实现。临时探针、上游应用和性能对照不进入产品。优先传递受影响的对象、索引与数据切片，避免全量转换。

[公开 Rust SDK](formo-plugin-api.md#公开-sdk-的验收顺序)是当前首要方向。直接复用已有 wasmi、serde 与 schemars。Sculta 语言层只参考批处理与诊断设计。保留 JSON 数据协议，取消语言解释器计划。第三方可自行选用 Rust crate、临时结构和经授权的外部求解器。只有正式写入使用共享内核的校验和事务。

[插件数据升级](formo-api.md#版本化记录与依赖)复用现有 [FM 记录](../rust/formo_core/src/model/data.rs)、[资源依赖与文档事务](../rust/formo_core/src/model/batch/records.rs)及 serde。wasmi 只执行插件的受限转换，记录、版本和依赖的最终校验由同一内核负责。[回滚与进程中断](../tests/test_formo_record_versions.py)和[七入口计时](../benchmarks/results/reuse/sdk-records-1/README.md)已覆盖首个插件。未增加独立数据库或脚本迁移器。

**状态按具体功能记录。** 候选表示尚待核查。已审计表示已追踪源码、许可和失败边界。已实测须能复现本地运行并指出未通过项。已接入须有正式调用入口及对应验收。某项通过不代表整个库可替代 FORMO。

点与实体关系已完成选型。[Sculta 的立体角判据](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/spatial.rs#L357)限制在上游 crate 内，只返回二值结果。按 GPL-3.0-or-later 保留来源与修改说明，局部适配到 [FORMO 已有面索引](../rust/formo_core/src/model/analysis/picking.rs)，复用[最近点和原面命中](../rust/formo_core/src/model/analysis/picking/nearest.rs)以及同一份 [Sculta 完整性检查](../rust/formo_core/src/model/analysis.rs)。补充边界容差、无法判定原因和摆放路径，避免每点重建三角片或仅凭包围盒判定内部。对已核实的直棱柱，完整三维立体角会重复处理上下相同的轮廓。评估以[原轮廓校验](../rust/formo_core/src/model/profile.rs)及[半开射线规则](../rust/formo_core/src/planar.rs)在原始分段上作等价降维，严格核对两端和每块侧壁，避免相信圆柱标签。

[任意平面剖切与局部邻接](formo-api.md#任意平面剖切与局部邻接)已接入。[Sculta 的水平截面](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/spatial.rs#L798)继续用于封闭实体水平量测，返回的量值缺少原边和面引用。针对开放面、孤边与孔环，复用 [FORMO 原始拓扑](../rust/formo_core/src/model/topology.rs)、[面平面与环](../rust/formo_core/src/model/explicit.rs)、[既有裁剪交点](../rust/formo_core/src/segment.rs)和从 Solid Inspector 提取的[有向遍历](../rust/formo_api/src/topology.rs)。按原始边求交，保留切点和共面来源，避免从剖分三角形拼回边界或另建场景。无新增外部依赖。

[组件拓扑编辑](formo-api.md#编辑单个实例或整份定义)直接复用 [`formo_core` 既有的组件计数与替换](../rust/formo_core/src/model/batch/definition.rs)、单件分离、[来源追踪](../rust/formo_core/src/model/topology/lineage.rs)和现有 FM 网格原型。Sculta 共享几何可供对照，无法单独表达本项目在摆放重新归属、混合嵌套和撤销后的来源约束。保留当前模型和一次提交。见[实测](../benchmarks/results/reuse/sdk-components-1/README.md)。

独立拾取与捕捉提供器沿用 [wasmi 工具会话](../rust/formo_plugin_host/src/tool.rs)、[相机投影](../rust/formo_workbench/src/viewport.rs)与既有命中距离规则。`formo_core` 的射线和边点查询用于实际模型。已通过 [PointerProvider](../rust/formo_plugin_api/src/provider.rs) 接入[测量网格示例](../rust/plugins/survey/src/lib.rs)。当前限桌面工具显式授权的指针采样，支持范围见[提供器契约](formo-plugin-api.md#独立拾取与捕捉提供器)。外部提供器只产生候选，宿主负责裁剪、选取和授权。避免向插件复制显示几何或内核的模型索引。

模型观察沿用 [formo_core 事务记录](../rust/formo_core/src/model/journal.rs)、共享的 `Arc<Changes>` 与撤销重做回执。沿用修订游标检测缺口，在同一份记录上实现[过滤与异步通知](formo-api.md#观察器投递与恢复)。[Model Info 模块](../rust/plugins/model_info/src/lib.rs)使用原有 wasmi、serde 和 schemars，后台队列由 Rust 标准库限长。各阶段按 [SDK 验收清单](formo-sdk-acceptance.md)确认，不另设事件数据库、消息代理或第二套撤销栈。高频视图事件独立于正式事务。

多命中与最近表面继续用 [FORMO 面来源与局部剖分](../rust/formo_core/src/model/analysis/picking.rs)和已有 [Sculta Bvh4](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/bvh4.rs#L450)。公开的最近距离遍历可以直连。上游 [Ericson 点到三角形函数](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/spatial.rs#L106)仅限库内调用，`clearance` 需要两份曲面，不能代替点查询。选用 GPL-3.0-or-later 下的局部适配，保留出处、稳定决胜和原面索引。复用 [射线谓词](../rust/formo_core/src/ray_triangle.rs)、[拓扑来源](../rust/formo_core/src/model/topology/lineage.rs)与共享摆放缓存，无需第二份空间树。按[对照实测](../benchmarks/results/reuse/sdk-spatial-1/README.md)采用[按文档限量复用](../rust/formo_core/src/model/analysis/reuse.rs)。保留初次投影成本、工作台逐项校验和较慢场景的记录。

视口原位图像复用[工作台已有相机和画框](../rust/formo_workbench/src/viewport.rs)、[多窗格](../rust/formo_workbench/src/view_grid.rs)和现有 glam。公开类型只传矩阵、布局和资源引用，避免暴露设备或复制图像。已有 Blender 居中适配与重新取景无法保证构图，记录实际帧并[离线验证映射](../benchmarks/results/reuse/sdk-viewport-1/README.md)。[持续视口会话](../rust/formo_plugin_host/src/stream.rs)复用单帧校验、场景版本与标准库取消信号。各视角无需传回模型，详见[离线证据](../benchmarks/results/reuse/sdk-stream-1/README.md)。未引入图像服务或新渲染依赖。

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
| 平面轮廓叠加 | [iShape-Rust/iOverlay](https://github.com/iShape-Rust/iOverlay) `i_overlay 9.1.0` | MIT 或 Apache-2.0，见锁定包 | [visible.rs](../rust/formo_core/src/visible.rs) · [锁文件](../rust/formo_core/Cargo.lock) | 已接入。沿用整数网格和既有填充规则，升级需复验精度与洞环 |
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

[嵌套变换和空间选择](formo-api.md#量测和移动整栋)共用 [`geometry::placed` 与计数归并](../rust/formo_core/src/model/geometry.rs)，按层合成摆放。对照工作台 [`placement_points`](../core/group.py) 的逐点极值，逐个验证隐藏或锁定的子件。轴置换与镜像可用局部范围直接得出极值，无须构造合并网格。非轴向的摆放仍按原精度拒绝，未加入第二套几何库。[工作台整栋移动与旋转](../benchmarks/results/reuse/README.md#工作台移动与旋转整栋)也通过 `edit_objects` 更新顶层矩阵，省去图层命令前后的两次全树扫描。

[显式网格](../rust/formo_core/src/model/explicit.rs)复用现有线框的顶点首次出现顺序、焊接校验、轮廓自交和孔洞检查、Earcut、FM 端点与工作台延迟计划。任意平面只在校验和带孔面分析时投影。未采用闭合实体转换来构建编辑网格，该转换无法保证孤边、非流形邻接和分割边的语义。见[构建契约](formo-api.md#显式批量构建)。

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
| 空间查询和稳健谓词 | [dimforge/parry](https://github.com/dimforge/parry)、[georust/rstar](https://github.com/georust/rstar)、[georust/robust](https://github.com/georust/robust) | 实际索引维护成本、距离、近退化结果 |
| 轮廓、曲线和三角网 | [jbuckmccready/cavalier_contours](https://github.com/jbuckmccready/cavalier_contours)、[Stoeoef/spade](https://github.com/Stoeoef/spade)、[mattatz/curvo](https://github.com/mattatz/curvo)、[Arinko-inc/geo-straight-skeleton](https://github.com/Arinko-inc/geo-straight-skeleton) | 圆弧、孔洞、偏移、曲面和屋面 |
| 隐式与地理坐标 | [mkeeter/fidget](https://github.com/mkeeter/fidget)、[3liz/proj4rs](https://github.com/3liz/proj4rs) | 单位与大坐标，避免以网格误差代替解析误差 |
| 建模内核参考 | [ricosjp/truck](https://github.com/ricosjp/truck)、[virtualritz/monstertruck](https://github.com/virtualritz/monstertruck)、[tangency-labs/solidcore](https://github.com/tangency-labs/solidcore)、[OpenGeometry-io/OpenGeometry](https://github.com/OpenGeometry-io/OpenGeometry)、[springcraft-ai/springrep](https://github.com/springcraft-ai/springrep)、[timschmidt/csgrs](https://github.com/timschmidt/csgrs)、[Open-Physical-Systems/Chamfera](https://github.com/Open-Physical-Systems/Chamfera)、[netrondev/cadrs](https://github.com/netrondev/cadrs) | 核对拓扑、容差、来源与编辑生命周期，避免第二套场景 |
| 应用与原生绑定 | [KittyCAD/modeling-app](https://github.com/KittyCAD/modeling-app)、[bschwind/opencascade-rs](https://github.com/bschwind/opencascade-rs) | 应用交互分工，后者为 C++ 绑定 |
| 历史参考 | [hannobraun/fornjot](https://github.com/hannobraun/fornjot)、[CADmium-Co/CADmium](https://github.com/CADmium-Co/CADmium) | 归档项目只用于设计追溯 |
