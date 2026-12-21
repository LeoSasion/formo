# FORMO 的 Rust 迁移审计与实施路线图

## 当前实施顺序

**FORMO 0.1.0 Alpha 已冻结功能。** M28 结束于 `ff618e3c`。[独立 Windows x64 版](rust-standalone.md)主打离线基础建筑建模。先做集成审查、发行阻塞修复、PR 检查与合并，再从明确的干净提交重建 ZIP、对应源码与摘要，核验普通发行窗口及干净系统。暂不扩展局部拓扑。启动、数据、精度、授权、严重卡顿、崩溃和基础工作流问题优先，复杂输入可安全拒绝并解释原因。以[版本说明](standalone-release.txt)为支持范围，以[阶段审查](rust-stage-review.md#alpha-集成审查)为实测依据。正式发布须单独确认版本、渠道和具体文件。

**M4 基线和自由建模验收。** [64afef6f](rust-stage-review.md#m4-windows-x64-独立候选包) 从干净提交生成，按[解压验收清单](rust-standalone.md#独立候选包复核)核验。开发机隔离与无开发环境装机分别记账。后续版本已用[桌面输入回放](../rust/formo_workbench/src/desktop_replay_window.rs)从空白拉出实体，在可见侧面画矩形、自动分区、推到对面打通、移动洞边改宽、撤销重做、保存重开后再改窄。[单窗解压版](rust-stage-review.md#windows-独立发行程序复核)在两个独立桌面进程走通。预设墙改洞口和[同参配方](../examples/model/free-window.json)另验。

同一侧面已可[继续开窗](../examples/model/two-windows.json)，先后调整两扇窗并核对间距、尺寸、材质、图层、独立编辑和引用。[壁龛](../examples/model/window-niche.json)已可分次续推。[同一圈墙连续编辑](rust-standalone.md#同一圈墙连续编辑)已由[桌面键鼠回放](../rust/formo_workbench/src/desktop_replay_room.rs)贯通。地面、窗和相邻墙上的落地门保留在原对象中。局部环和邻接用于分区、找背面、处理触边分割、合并和联动移边。[分项验收](rust-stage-review.md#同一墙圈的门窗和地面)已检查支承面孔洞和折返边、额外共点、边序和双面属性。两个[普通发行进程](rust-stage-review.md#同一墙圈的-windows-发行程序)通过空白建模、保存重开与继续改宽。[已有直线分点](rust-stage-review.md#已有分点的局部接合)可复用，跨段推穿要求同一支承面且原分点仍有边相连。后续以真实输入检查点边面联动、旋转缩放、嵌套编辑和贴图 UV。M5、M6 优先解决妨碍上述流程的接口与文件问题。既有面、边和组件无法保真时拒绝提交。

[斜面分界](../examples/model/join-wires.json)现在使用两个原始邻接和同一可见面。在本次分界线上接合孤边。[斜面闭合轮廓](../examples/model/raised-profile.json)已通过原生输入回放、CLI、MCP 和插件分区验证。[多个独立分区](rust-stage-review.md#多分区按局部环推拉)已按局部环判断，能先后推拉并校验中途遮挡与孔洞。[增强预览 `79d65a7c`](rust-stage-review.md#多分区发行验证)已在两个普通发行进程验证。[一般轮廓贯通](rust-stage-review.md#面内轮廓推到连通对面)已通过斜板三角形和凹多边形验证。[沿现有侧壁续推](rust-stage-review.md#沿现有侧壁修改深度)已覆盖凸起、凹底、回拉和最终贯通。[孔环联动](rust-stage-review.md#斜板孔环联动)已让正交、斜面和凹多边形开口从两侧改宽，保留地面分点与原始尺寸。[增强预览 `c421f2f6`](rust-stage-review.md#孔环联动发行验证)在四个独立发行进程通过斜板续推、重开和两种孔环移边。

[跨分区画线](formo-api.md#跨已有分区画直线)已用同一块斜板的连续输入验证，两处交点共用原接缝，一笔可撤销。[增强预览 `217290f7`](rust-stage-review.md#跨分区发行验证)在普通发行窗口通过横切、跨进程重开、纵切和小数毫米移边。无界面入口提供同一份原始路径，显式批量建图仍保留调用方指定的连接关系。

[分割后的局部推拉](formo-api.md#从已有分割边推拉一个面)已覆盖角格、边格、中心格和抬高后新增内面。斜板九格回放从单面开始画线，选中心格抬高，重开后再回拉。[增强预览 `33cd70f0`](rust-stage-review.md#九格分区发行验证)已在三个普通发行进程验证中心、重开和边角留底。

[直线穿过已有交点](rust-stage-review.md#共面分割穿过已有交点)已通过原生键鼠回放。重开后可继续推拉其中的三角分区。[共面分界移动](rust-stage-review.md#连续分界移边)已验证一条直线上多个交点沿各自支承移动，保存重开后继续改宽并推拉，尺寸和涂装保留。[增强预览 `29cbfb81`](rust-stage-review.md#多段移边与共点分割发行验证)在四个发行窗口验证了两组操作。

[相邻高低分区](rust-stage-review.md#相邻高低分区)可先后抬升、分别调整。两种先后顺序均核对共墙、分段来源、尺寸、历史和重开。第二格初次抬升可与已有顶面[等高连接](rust-stage-review.md#相邻分区等高连接)，两侧仍能分别调整。[增强预览 `5e41ff11`](rust-stage-review.md#共墙推拉发行验证)已在四个普通发行进程验证这两条流程。

[连续多格](rust-stage-review.md#多条独立接缝)已用三格接平、重开分开、七格续推及多边形三侧接合检验。同一角已有[多面共边验证](rust-stage-review.md#多条接缝共用角点)。[本地预览 `bf0c505b`](rust-stage-review.md#三格与旋转发行验证)在四个发行进程验证了三格续推和旋转副本的重开续画。

[斜向摆放与继续绘制](rust-stage-review.md#斜向摆放与继续绘制)已走通世界三轴小数角、Q 复制、重开后 R 分区和局部推拉。[任意轴旋转](formo-api.md#绕任意方向旋转)沿倾斜板法向验证了继续推拉。[工作平面矩形](formo-api.md#在任意工作平面画矩形)已从空白回放到斜板重开推拉。[预览 `1348853d`](rust-stage-review.md#斜面矩形与旋转发行验证)在四次普通发行窗口中完成斜向绘制、法向旋转和再次推拉。[局部缩放](rust-stage-review.md#单件局部缩放)已通过桌面回放与跨入口验证，保留朝向、闭壳、标注和可继续编辑的边界。

**通用拓扑与自动融合。** [九格斜板](../examples/model/inclined-grid.json)的对角接触、相邻接缝共点、不同拉升顺序、等高与错层、非矩形和 L、T 接合已有内核验证。同一栋建筑已在门窗改宽后跨分区画线，接合三格并重开后续推。[联动移动与线框成面](rust-stage-review.md#联动移动和闭合边线成面)已在同一外墙验证顶点、边、面和后续推拉，另用带孔斜板验证移边后成面。[M28 接平和越高](formo-api.md#接平和交换高低)已纳入冻结基线。反穿原始支承及组合侧壁开洞后置。合面与保留合法边线沿用具体操作的授权要求。每组都回到同一栋连墙工程继续编辑，先解决数据和引用风险。后续再扩充嵌套编辑、变换与阵列、高级 UV，复杂曲面最后。

**现有基础。** Windows 本地预览已走通建筑样板和重开编辑。[原生文件验证](workbench-rust-migration-progress.md#m6-原生文件与资源)覆盖边面属性、精确纯色和容量保护。[墙体改尺寸](formo-api.md#调整正交棱柱与墙体洞口)沿用现有棱柱和锚定尺寸。[纠正误画](formo-api.md#按明确选区移除构件)单独确认选区，正式文档、串行命令和历史共用同一条执行路径。已有独立构件可[编组和解组](formo-api.md#编组和解组已有构件)，保留尺寸和子件身份。[轮廓拉伸](formo-api.md#方向和局部涂装)复用原边涂装及尺寸对应，支持正反方向。[偏移和区域推拉](formo-api.md#偏移和区域推拉)支持共边的墙带与地面，覆盖 F、P 的直接操作及公开插件的同批建模。[连续画线](formo-api.md#连续画线与闭合成面)把一条折线保存在同一个对象里，支持逐段撤销、闭合后推拉和成批建山墙。[外边分割](formo-api.md#按外边位置分割面)在一个事务内处理两条边和原面，可在含有其他面或孤边的顶层独立对象上选取同一可见面的两处外边。原生工作台可在当前工程执行七个[公开 SDK 示例](standalone-plugins.txt)，已用实际保存的墙体做跨入口对照。保留无 Python 装机复测和全产品集成审查。详见[阶段验证](rust-stage-review.md)。

[SDK 验收清单](formo-sdk-acceptance.md) · [《Rust 开源技术复用目录》](rust-open-source-reuse.md) · [九项源码与许可审计](rust-source-audit.md) · [实测与原始记录](../benchmarks/results/reuse/README.md) · [内核进展](workbench-rust-migration-progress.md) · [统一建模接口](formo-api.md) · [插件契约与缺口](formo-plugin-api.md)

已完成九项固定提交的优先审计和实测，覆盖 117 个工作区包的清单。上游选定测试 12,995 项通过、5 项失败、95 项忽略，另有一项隔离压力测试。采用 Sculta 的只读几何能力与 meshbrep 的受控 STEP 写出。多切具来源、SKP 资源往返和 DXF 代理仍有差异，保留现有生产路径。

原生文档、工作台、Rust 插件、CLI、MCP 已经共用首组命令与[显式共享组件](formo-api.md#重复摆放一个组件)。5,000 个独立 ID 共用一份高分段网格，原生内存编码 2.4331 ms，重开 7.5734 ms。[阶段审查](rust-stage-review.md)已覆盖共享子件尺寸、背面材质、默认层写保护、订阅失效、属性预算、工作台重试和 MCP 拥塞取消。下表中的 P0 表示首版依赖的共同基础。后文的审计基线与原计划保留为历史记录。Python 插件、monkey patch 和非正式动态覆盖已退出兼容目标，仍使用的 Python 宿主、业务依赖、文件格式与建模行为继续验证。

插件语言统一为 Rust。取消自建语言和脚本运行时。JSON 继续承载命令、结果与事务。按已有插件的实际功能替代 Python 宿主，保留过渡期真实业务依赖及原有文件。具体能力按 [SketchUp 和 Blender 扩展验收表](formo-plugin-api.md#公开-sdk-的验收顺序)验收。

| 次序 | 交付和依据 | 预期收益 | 风险与验收条件 |
|---|---|---|---|
| **P0 优先** | [统一事件系统](formo-api.md#观察器投递与恢复)。已从 [`changes_since` 与事务游标](formo-api.md#按版本读取已提交的变更)接通[只读观察器](formo-plugin-api.md#只读模型观察器)、桌面通知和取消。[Model Info](../rust/plugins/model_info/src/lib.rs)验证分主题、来源、对象、[记录、资源库与活动层](formo-api.md#按插件命名空间和活动层订阅)及操作过滤，续读遇缺口须刷新。[桌面瞬时观察器](formo-plugin-api.md#桌面瞬时观察器)已覆盖选择、工具、相机、指针、活动场景和环境。[文档生命周期](formo-plugin-api.md#桌面文档生命周期)可区分激活、切换、替换、关闭及进入子层级。[MCP 修订通知](formo-api.md#mcp-修订通知)已接通独立文档和绑定工作台。[按定义过滤](formo-api.md#按组件定义追踪变化)已区分几何、归属和摆放变化。[按依赖回读和外部唤醒](../benchmarks/results/reuse/sdk-dependencies-1/README.md)已验证。已验证 [MCP 取消边界](../benchmarks/results/reuse/sdk-cancellation-1/README.md)、[提交来源和历史回放](formo-api.md#提交来源与历史关联)。[提交编号](formo-api.md#断线后的提交确认)支持在同一打开文档内确认丢失的回执。[长回调内中断](formo-plugin-api.md#执行中的取消)已覆盖命令和观察器。后续补跨插件防循环 | 高。插件增量更新，工作台与无界面入口共用已提交记录 | 高。每个已提交修订记录一次，重送须去重。观察器失败隔离，限制循环触发和积压。视图和工具输入可合并，不进入历史。换文档、撤权和卸载后拒绝迟到写入 |
| **P0 优先** | [统一几何查询](formo-api.md#空间查询的身份与边界)。已接入[多命中射线与最近表面](formo-api.md#多命中射线与最近表面)，保留[单命中](formo-api.md#用射线拾取面)与[边点捕捉](formo-api.md#捕捉原始边和顶点)。[单命中射线](../benchmarks/results/reuse/sdk-ray-handles-1/README.md)和捕捉都支持按需返回完整子件路径和网格句柄。[任意平面剖切和局部邻接](formo-api.md#任意平面剖切与局部邻接)共用原始拓扑，已支持精简量测和[逐件判定点与实体的关系](formo-api.md#点与实体的关系)。[原边、构造线和面求交](formo-api.md#原边构造线和面求交)已接入公开 SDK。[批量特征](formo-api.md#批量几何特征)复用按定义与方向核验的投影。[容器与资源依赖](formo-api.md#读取摆放的间接依赖)支持按选择刷新。[工作台尺寸端点](formo-api.md#保留尺寸端点)已覆盖改高、显式拓扑编辑、实例分离、历史和 FM 重开。[边面属性](formo-api.md#原始边和面属性)支持按定义批读和[按邻接读取](formo-api.md#由命中读取局部属性)，材质和图层可追踪到嵌套实例。已覆盖[独立子件的局部写入](formo-api.md#独立子件拓扑编辑)和[嵌套组件逐件编辑](formo-api.md#独立编辑一个嵌套组件)。[版本 1 尺寸端点](formo-api.md#保留尺寸端点)已支持原生保存重开 | 高。插件可在限定范围获得真实命中与距离，复用定义、摆放和空间索引 | 高。分开包围盒、近似和精确结果。验证实例路径、单位、孔洞、开放面、孤边、非流形、嵌套镜像、批内编辑与回滚失效 |
| **P0 基础** | [公开 SDK 的拓扑编辑](formo-plugin-api.md#公开-sdk-的验收顺序)。[线框诊断与修复](formo-plugin-api.md#让插件读取拓扑并返回诊断)已在桌面、CLI 和两种 MCP 验收。[边面诊断](formo-api.md#按原始边界诊断面与边)在内核按定义计算一次。插件按范围读取问题下标，可[直接传递修复句柄](../benchmarks/results/reuse/sdk-skin-handles-1/README.md)，使用同一事务成面。[实测](../benchmarks/results/reuse/sdk-skin-1/README.md)覆盖 2,048 段。原生文档可[复用未变的诊断](../benchmarks/results/reuse/sdk-skin-2/README.md)。[显式批量构建](formo-api.md#显式批量构建)已完成双向文件回归。[局部编辑与来源追踪](formo-api.md#局部拓扑编辑与引用)已接通独立叶组和[显式指定的单件或整份组件](formo-api.md#编辑单个实例或整份定义)，[方向修复](formo-plugin-api.md#基于相邻关系的局部修复)覆盖四个入口。[5,000 件实测](../benchmarks/results/reuse/sdk-components-1/README.md)已完成。[尺寸锚点实测](../benchmarks/results/reuse/sdk-anchors-1/README.md)已覆盖 5,000 件与 128 条尺寸。[纯色边面属性](../benchmarks/results/reuse/sdk-attributes-1/README.md)已覆盖批建、拆合、私有和整份组件编辑。[原生尺寸文件](../benchmarks/results/reuse/sdk-native-dimensions-1/README.md)已覆盖嵌套实例和编辑重排。[工作台端点核对](../benchmarks/results/reuse/sdk-dimension-batches-1/README.md)复用同一 Rust 实现，保留历史文件路径。[带标注的成面与拉伸](../benchmarks/results/reuse/sdk-measured-profiles-1/README.md)覆盖镜像、孔环、同批拆边与回滚。[默认层检查](../tests/test_formo_model_profile_layers.py)涵盖组内未分层的轮廓边面。[属性编辑与投影复用](../benchmarks/results/reuse/sdk-attribute-edits-2/README.md)已验收。检查插件按定义[单独读取属性](../benchmarks/results/reuse/sdk-property-reads-1/README.md)，保留原始序号和实例句柄。[工具执行中断](../benchmarks/results/reuse/sdk-tool-cancel-1/README.md)覆盖工具与提供器。接续精确的空间查询与引用 | 高。官方与第三方复用同一接口，插件能自行实现主程序未预定义的算法 | 高。以 Solid Inspector 为首例，检查越权、版本冲突、批次失败、撤销重做、保存重开和跨入口一致性 |
| **P0 基础** | [自定义墙体工具](formo-plugin-api.md#交互式墙体工具)已接入桌面事件，和 CLI、MCP 复用同一 Rust 命令。[会话回放](../benchmarks/results/reuse/sdk-topology-2/README.md#工具生命周期)覆盖连续预览和确认，已支持[失焦取消、当前进程内卸载与撤权](formo-plugin-api.md#桌面插件管理)。已验收[独立拾取与捕捉](formo-plugin-api.md#独立拾取与捕捉提供器)。[移动合并](../benchmarks/results/reuse/sdk-tool-motion-1/README.md)须工具和所有提供器共同授权。后续跨工具协作和通用后台取消保留前端分工 | 高。第三方可编写自己的交互和手柄，无须修改宿主 | 高。对照输入重放、连续预览、取消、冲突、卸载与换文档。提交和显式调用的几何及历史一致 |
| P0 | [Rust 插件多模块注册](formo-plugin-api.md#多插件会话)已接入原生桌面、CLI 和 MCP。已支持[批量净距检查](formo-api.md#批量净距检查)、[七种视角的多构件预览](formo-api.md#多构件预览)、[楼栋和单层预览](../benchmarks/results/reuse/README.md#整栋与楼层的图片预览)和[世界坐标射线拾取](formo-api.md#用射线拾取面)，以及检查、建模、事件续读和[楼层表与构件联动](formo-plugin-api.md#保存楼层表和楼板)、[按版本升级和校验依赖](formo-plugin-api.md#升级旧楼层表)、[批量锁定已审核的图层](formo-plugin-api.md#锁定已审核的楼层)和[资源库、依赖及 `.iglib` 交换](formo-api.md#插件资源库与资源包)，后续覆盖工具与更多文件处理，逐步退出 run_python | 高。四入口共用事务与参数约束 | 中高。Rust WASM 插件按声明与宿主授权的交集执行，工具、菜单和视口配合前端计划 |
| P0 | 扩展 [formo_core](../rust/formo_core/src/model/mod.rs) 的已有组件查找与重复摆放。已支持叶级实例平移、[绕任意方向旋转](formo-api.md#绕任意方向旋转)、[坐标平面镜像](formo-api.md#镜像摆放)、[分离定义](formo-api.md#从共享组件分离一件)与独立摆放。[单批摆放 5,000 件](formo-api.md#在一次事务中摆放阵列)已贯通，保留 5,000 个稳定 ID、一个历史项。现有 48 种精确朝向均已核对。[嵌套组的原生读写与逐层查询](formo-api.md#读取嵌套组和世界坐标)与[跨层共享组件及分离保护](formo-api.md#顶层和嵌套组件共用定义)已贯通，支持[量测和变换整组](formo-api.md#量测和移动整栋)。支持[从现有组件创建嵌套楼栋](formo-api.md#从组件创建嵌套组)及[按楼层阵列摆放](formo-plugin-api.md#按标高生成整栋)。已可[按路径量测楼层并检查叶件](formo-api.md#按路径检查楼层和子件)。已可[一次汇总整栋或单层](formo-api.md#汇总整栋或单层)。工作台[整栋移动和旋转](../benchmarks/results/reuse/README.md#工作台移动与旋转整栋)已使用同一事务。已支持[按层或整栋预览](formo-api.md#预览整栋或单层)，与紧邻的同目标汇总共享一次检查。下一步核对 IFC 稳定对象引用与多层房间的局部重算 | 高。让重复构件只生成、过桥和保存一次几何，缩小批量配方 | 中高。五入口比较、局部改动、图层和材质隔离、单步撤销、整批失败与重开。不得无意合并相同形状的独立组 |
| P0 | [带孔轮廓](formo-api.md#带孔轮廓)、[跨批次拉伸](formo-api.md#接着编辑已有轮廓)、[调整已有独立构件的高度](formo-api.md#改变已有构件的高度)、[整份组件定义改高](formo-api.md#改变整个组件定义的高度)和[将已有独立组转为共享组件](formo-api.md#将现有楼板重复摆放到其他楼层)已贯通五入口。创建组件菜单也已接入支持的单组选取 | 高。复用已有轮廓和稳定引用，避免脚本重建整份文档 | 中高。检查原始孔环、分割边、图层和材质，事务失败及撤销要恢复原网格。共享定义、受管理构件和带子对象的组继续按各自编辑语义处理 |
| P0 | 扩展 [formo_api](../rust/formo_api/src/lib.rs) 的选择、批次和已有文档能力。[基础图层事务](formo-api.md#给构件分层)已通过五入口对照，[原生绑定 MCP](formo-api.md#连接正在编辑的文档)默认有五个内置工具。CLI 和 MCP 已支持[按需读取建模与插件参数](formo-api.md#按需查询操作与插件参数)。[独立 MCP](formo-api.md#从无界面-mcp-保存一次快照)支持按版本将本次建模结果保存到预先指定的新文件。已支持[按版本续读事件](formo-api.md#按版本读取已提交的变更)，检测到缺口则要求重新同步。工作台[整批撤销和重做](../benchmarks/results/reuse/README.md#整批撤销和重做)已接入同一调度器。[按世界原点和闭区间选择](formo-api.md#按世界坐标查找构件)已能在批内引用中间构件。已可[一次编辑一组构件](formo-api.md#编辑一组构件)，按[摆放独立隐藏与锁定](formo-api.md#隐藏与锁定单个摆放)，保留共享定义。[图层菜单](formo-api.md#给构件分层)和[对象菜单](formo-api.md#工作台对象菜单)的顶层常用操作已经接入，包括[隐藏和锁定组](../benchmarks/results/reuse/README.md#工作台菜单隐藏和锁定)、[给选择的组上色](../benchmarks/results/reuse/README.md#工作台选择整组上色)、[移动共享实例](../benchmarks/results/reuse/README.md#工作台移动共享实例)、[竖轴直角旋转](../benchmarks/results/reuse/README.md#工作台整组旋转)及[绕 X 和 Y 轴直角旋转](../benchmarks/results/reuse/README.md#工作台绕-x-和-y-轴旋转)。[公开文档记录](formo-api.md#随文档保存插件数据)也已接入同一批次。[按世界包围盒选择和编辑](formo-api.md#按世界包围盒选择)使用量测的同一数据。已可[打开工作台保存的常见文件](formo-api.md#用原生-rust-打开工作台文件)。读写共用[有序材质表](../benchmarks/results/reuse/README.md#大材质表的原生文件读写)。[图层状态与编辑权限](formo-api.md#保护图层和批量复核)及[现有纯色材质改色](formo-api.md#改变全模型的同名材质)已纳入同一事务 | 高。Agent、插件和工作台在一份文档上操作，减少逐项跨进程调用 | 中。锁定、活动层、版本冲突、权限与数据保真逐项验证。文件读取目前覆盖规范快照和能完整复现的工作台格式 1 JSON |
| P1 接口预留 | [视口原位图像契约](viewport-presentation.md)。已记录原生桌面相机矩阵和画框。[离线验收](../benchmarks/results/reuse/sdk-viewport-1/README.md)通过 100 个标记和资源生命周期检查。[持续会话](viewport-presentation.md#持续视口会话)补充 480 个移动标记、最新视角调度、按修订复用和释放验收。实际出图、合成与专业日照分析后置 | 高。未来渲染与 AI 图生图共用取景、资源和失效边界 | 中。验证相机画框、分屏、DPI、裁剪与乱序，不开发新渲染器、外部 AI 服务或新界面 |
| P1 | [纯线组和轴网](formo-api.md#自由边与三维折线)已支持三维路径、分支、独立线段与文件往返。已支持[按页核对原始边及顶点连接](formo-api.md#按页读取边)、[闭合线框成面和拉伸](formo-api.md#线框成面)与[按世界坐标捕捉原始端点、中点和线段](formo-api.md#捕捉原始边和顶点) | 高。一次操作能创建整组中心线并校验，便于 Agent 复核与继续编辑 | 中。保护用户分段、独立交叉与闭合无面的线框。原生读取暂限普通纯线组 |
| P1 | 布尔后的[有序边界与孔环追踪](../benchmarks/results/reuse/README.md#布尔后的有序轮廓恢复)已接入 formo_core。沿用已有来源映射与 Manifold，另行评估余下的网格装配与发布 | 中。768 段配对重测的重建从 37.5587 到 32.0998 ms。完整命令节省 3.725% 后转项，小模型仍有退化 | 高。自由边、开口、孔、非流形和用户分割边分别验收。拆合面和材质来源须可追溯 |
| P1 | [工作台与绑定 MCP 的模型信息](../benchmarks/results/reuse/README.md#工作台与绑定-mcp-的模型信息)共用按原型读取的几何和涂装统计。[选集件数、世界范围、面积及体积](formo-api.md#汇总选中构件)已接入统一接口，支持原生批次和只读 WASM 插件 | 高。101 根共享圆柱的完整报告从 127.4357 到 1.1647 ms。单板仍略慢 | 中。维持嵌套继承、孔洞净面积、世界边界、CSV 与 BIM 来源，按摆放逐件计数 |
| P1 | [同一请求的房间工程量和空间索引](../benchmarks/results/reuse/README.md#ifc-交付快照)已复用。后续根据 BIMCraft 的分层测试检查楼层局部更新 | 中高。676 室交付快照首轮节省 22.303%，末轮 4.456% 后换项。跨请求复用仍待验证 | 中高。分清中心线与完成面，核对门窗宿主、标注、IFC 和撤销 |
| P2 | OpenSKP、acadrust 的只读适配和格式诊断，继续独立回读。按证据替换余下 Python 路径 | 有读取潜力。先量完整装配，再决定是否迁移 | 高。材质贴图、中文、布局、尺寸、场景、标签和代理数据完整前不切换 |

**渲染分工。** 基础视口内置，专业渲染由可替换的 Rust 插件提供。按[渲染插件实施与验收](render-plugins.md#实施与验收)，P1 规划共同材质、灯光、权限和帧交换，P2 用模拟插件核对切换、数据往返和故障恢复。后续官方实时插件与第三方共用公开 SDK。当前不启动渲染器开发，事件和几何查询仍优先。

高级曲线曲面在项目主体完成后最后开发，包括贝塞尔、样条、NURBS、放样、高级扫掠和细分曲面。当前保护已有线弧、圆、路径跟随、曲线身份、软边和解析参数，继续验证文件无损往返。

所有正式建模计算经 `formo_core`。每个会话只保留一个权威文档。前端继续按既定分工开发，旧 Qt 界面不在迁移范围。按[现行规则](../AGENTS.md#performance-optimization)，相同条件和次数取最快有效整次样本。每个功能只看末次有效优化，节省低于 15% 就转下一项。已通过的改进保留，正确性与迁移验收继续完成。

## 首轮与第二阶段记录

**后续执行进展**　[按收益与风险查看第二阶段记录](workbench-rust-migration-progress.md)，包括[62 组当前职责及下一步](../benchmarks/results/formo-core-snapshots/coverage.md)、[实际入口](../benchmarks/results/formo-core-snapshots/routes.tsv)、十万组实测、编辑历史、文件导出和 IFC 交付。[按最快完整操作复查阶段计时](../benchmarks/results/formo-core-snapshots/historical-fast.md)。下文保留首轮版本的测量口径和决策。

基线 `dd3ee084` · 迁移计时版 `N143k` · 含删除修复的交付版 `E145k` · `formo_core` 指纹 `0dcb80c6754ee592` · Windows x86_64

**建模算法继续统一到 [formo_core](../rust/formo_core/src/lib.rs)。** 这次先让内核批量接收点、环和索引，再清理调用前后的重复装配。工作台服务仍持有文档、对象身份和历史栈。桌面与 Web 客户端未改动，旧 Qt 界面不在迁移范围内。

原版与 `N143k` 用相同输入做了 **250 项对照**，其中 **237 项中位耗时未增加**，228 项在八对进程中均未变慢。有 11 项在首轮和反序复测中均变慢，且每轮至少五对进程变慢。各项按输入计数，不能换算成整体应用提速率。在 [Python 3.12 的独立复测](../benchmarks/results/workbench-rust-migration/runtime-312.md)中，这 11 项里有 5 项仍然两轮较慢。

**收益主要来自大批量建模和快照。** 一万个独立小组的 v3 开档从 1,724.1 降到 687.1 毫秒。64 × 64 格网上十二步编辑节省 43.39%。单独的撤销重做、照片求解等输入却变慢。四项回复复查仍有顺序或三角划分差异。下文分开列出计时、结果对照和四项经确认的行为修复。

[审计起点与原始优先级](workbench-rust-migration-baseline.md) · [141 批实施记录](workbench-rust-migration-batches.md) · [按功能查入口](../benchmarks/results/workbench-rust-migration/domains.md) · [完整计时](../benchmarks/results/workbench-rust-migration/workloads.md) · [下一步排序](../benchmarks/results/workbench-rust-migration/priorities.md) · [验收范围](../benchmarks/results/workbench-rust-migration/validation.md) · [复现指引](../benchmarks/results/workbench-rust-migration/reproduction.md) · [复现包](../benchmarks/results/workbench-rust-migration-evidence.zip)

## 迁移到了哪一层

| 状态 | 功能与证据 | 保留的边界 |
|---|---|---|
| 已 Rust 化的客户端 | [桌面与浏览器共用的工作台](../rust/formo_workbench/src/app.rs)、[协议解码](../rust/formo_workbench/src/api.rs)、[原型展开](../rust/formo_workbench/src/viewport_shared_geometry.rs)、[视口与拾取](../rust/formo_workbench/src/viewport_pick.rs) | 处理显示和交互。提交后的可编辑对象及历史以服务端为准 |
| 已 Rust 化的建模计算 | [焊点与位置](../rust/formo_core/src/weld.rs)、[有序建网格](../rust/formo_core/src/mesh_plan.rs)、[三角化与法向](../rust/formo_core/src/facegeom.rs)、[平面区域归属](../rust/formo_core/src/coverage.rs)、[剖切](../rust/formo_core/src/hlr_section.rs)、[贴图投影](../rust/formo_core/src/texture.rs)等 | 指已验证的计算和输入范围。平台数值规则、任意 Python 运算对象和可变状态仍有相应处理 |
| 部分 Rust 化的服务功能，共 51 组 | 绘图、开洞、推拉、组件、变换、材质、尺寸、地形、BIM、剖面、工程读写和导入导出 | 批量数值、索引、查询或编码在 Rust。权限、对象写回、资源、进度与错误处理仍有 Python 代码 |
| 主职责尚未 Rust 化，共 6 组 | 辅助线与捕捉设置、交付与对象属性、样式与水印、对象树、单位、动画计划 | 以设置、对象关系、顺序和时间线为主。个别步骤会调用原生计算 |
| 保留宿主适配，共 5 组 | 渲染设置、会话管理、交付、场景与 Blender、自动化与扩展 | 独立测量文件、系统服务和第三方调用，不按语言标签重写外部工具 |

后三行覆盖服务端 144 个命令和 68 个会话动作。212 个入口实际触达，其中 212 个见到正常返回。**命令执行和生成回复分别记录**，仅在生成快照时调用了三角化，不足以说明该命令本身已迁移。补充回放包含助手空队列和预先准备的交付、Blender 文件，未调用外部服务。详见[逐个入口和处理模块](../benchmarks/results/workbench-rust-migration/ownership.tsv)、[分派实测](../benchmarks/results/workbench-rust-migration/dispatch-trace.tsv)和[调用路径](../benchmarks/results/workbench-rust-migration/dispatch-paths.tsv)。

内核原有 83 个公开函数和类，末版 176 个函数、25 个类，共 201 个。其中 142 个在分派或计时负载的独立追踪中出现。另用 96 个共用建模与适配测试模块[核对真实宿主调用](../benchmarks/results/workbench-rust-migration/extra-kernels.md)，补到 18 个入口。再用 [10 个测试模块和两组专门构造的输入](../benchmarks/results/workbench-rust-migration/host-gap.md)补到 10 个，合计 170/201。例如标准实体走 `solid_shell`，面对象自行提供三角化时才走 `solid_triangles`。[间接调用补查](../benchmarks/results/workbench-rust-migration/indirect-kernels.md)在框选分类和包围盒校准中又确认了 2 个原有入口，合计 172/201。本轮新增的 118 个入口均有宿主调用记录。仍未观察到的 29 个中，25 个仅查到旧视图直接引用，另 4 个未查到直接属性引用。临时验证桥不进入应用。查看[生产入口、调用方及实测负载](../benchmarks/results/workbench-rust-migration/kernel-map.md)和[独立验证到生产回放的对应表](../benchmarks/results/workbench-rust-migration/gate-map.md)。

## 原版到末版的实际耗时

下表单位为毫秒。同一个输入每版八个新进程，按相同的预热、重复次数交错运行。配对列按各进程内中位数比较。五千个小组和一万个小组由不同的驱动测量。格网是推拉、擦边、画线及其历史共十二步。首帧、磁盘冷缓存、网络和显卡均未计入。

| 场景 | 原版 P50 | 末版 P50 | 节省 | 末版不慢的配对 | 对应批次 |
|---|---:|---:|---:|---:|---|
| 一万个独立小组 `smallv3-10000` | 1,724.1 | 687.1 | 60.15% | 8/8 | 1–6、10、141 |
| 一万个共享实例 `sharedv3-10000` | 363.4 | 147.0 | 59.55% | 8/8 | 1–6、10、141 |
| 五千个顺序小组冷开 `deck-5000` | 812.2 | 321.5 | 60.42% | 8/8 | 141 |
| 64² 格网的十二步编辑 `grid-64` | 2,113.0 | 1,196.1 | 43.39% | 8/8 | 3、7–9、43 |
| STL 读入 128² `stl-128` | 205.0 | 42.14 | 79.45% | 8/8 | 11–14 |
| GLB 导出 `exportglb-96` | 294.9 | 81.88 | 72.23% | 8/8 | 51–55 |
| 交错 512 面 `lattice-512` | 95.73 | 17.45 | 81.78% | 8/8 | 135 |
| 3,400 共享实例的锚点 `anchoradd-3400` | 40.59 | 12.97 | 68.05% | 8/8 | 94–96 |
| 全模型 384 个根组改色 `recoat-384` | 3.85 | 0.716 | 81.38% | 8/8 | 120–121、123 |
| 变换 4,608 个面的贴图映射 `pinmap-48` | 19.28 | 9.03 | 53.17% | 8/8 | 136–137 |
| 256 盒可见面 `ink-16` | 44.69 | 31.17 | 30.24% | 8/8 | 89–91 |
| 填充环嵌套 `poche-24` | 25.80 | 8.40 | 67.43% | 8/8 | 75–80 |
| 密集等高线 `contourwarmdense-96` | 31.25 | 16.68 | 46.62% | 8/8 | 47–49 |
| 撤销、重做各一次 `archiverestore-56` | 6.19 | 15.17 | -145.23% | 0/8 | 130 |
| 1,536 个相机基底 `photofit-1536` | 11.51 | 15.84 | -37.62% | 0/8 | 112 |
| 800 个独立延迟组标注 `anchoraddlazydistinct-800` | 8.48 | 10.70 | -26.18% | 0/8 | 94–95、129 |

首轮 P95 上升的 15 项都有反序复测，其中 9 项两次 P95 都上升。每版只有 8 或 16 个观测时，P95 是其中最慢的一个。详见[长尾复查](../benchmarks/results/workbench-rust-migration/tails.md)。对中位数变慢或至多四对进程未变慢的 14 项，反转顺序另做一轮。两次均慢的输入中，按第二次增加的毫秒数排序，需优先关注 `archiverestore-56`（6.30 → 16.14）、`photofit-1536`（11.84 → 16.87）、`panel-1`（4.71 → 8.59）、`anchoraddlazydistinct-800`（8.15 → 10.83）。见[首轮完整数据](../benchmarks/results/workbench-rust-migration/final-comparison.tsv)、[逐进程输出核对](../benchmarks/results/workbench-rust-migration/timed-results.md)和[独立复测](../benchmarks/results/workbench-rust-migration/confirmation.md)。

**其中六项与循环回收的时点相关。** 撤销重做、64 个小组、三项尺寸标注和一项照片求解，在按驱动要求先完整回收时较慢。独立实验中，略去这一步、允许自动回收，六项中位耗时都下降。撤销重做的两版在计时区间都没有调用原生函数。见[回收时点和原生调用](../benchmarks/results/workbench-rust-migration/slower-inputs.md)及[相机求解](../benchmarks/results/workbench-rust-migration/photo-collections.md)。同样求解 1,536 次，保持所有结果存活并暂缓自动回收，Python 3.14 下两版分别有 0 和 6,144 个结果元组进入循环回收跟踪，差别集中在相机的三个轴和位置。3.11 与 3.12 下两版均为 9,216 个。各版数值摘要相同。见[对象跟踪明细](../benchmarks/results/workbench-rust-migration/photo-layout.tsv)。

**另五项在三种回收条件下都较慢。** 实际重叠面的解组、脚本读取变更、跨格邻域单点查询、小工程拉伸和单站插值。自然条件下额外耗时最大的是脚本追加空组后检查变更，约 0.52 毫秒。已建组的数量、是否相交和是否批量处理都会影响结果。速度提升集中在大批量调用。没有用改变回收设置或删除慢项来改善统计。

**有四项需要区分运行速度与回复顺序。** 在计时环境中，另行对没有自带结果摘要的 17 个负载逐帧取样，普通遍历时 65/73 帧字节摘要一致。两种格网的共面擦边可能改变三角划分，两个选择负载的首选对象也可能改变。仅在单独诊断中固定对象的身份哈希后，这四项 37/37 帧一致。正式计时未使用该控制。见[Python 3.14 完整帧检查](../benchmarks/results/workbench-rust-migration/reply-frames-314.md)。

另在 Python 3.11 和 NumPy 1.26 上做了无计时对照。233 项自带的结果摘要相同。其余 17 项单独采集的 73 帧中，67 帧字节摘要一致，6 帧有差异。详见[差异帧和复现条件](../benchmarks/results/workbench-rust-migration/snapshot-order.md)。

## 十万组工程和客户端开销

用同一份 IGZ 请求体走工作台 v3 上传处理，计时从读取请求体、写临时文件到构造文档、生成快照和编码，止于写出回复前。文件页可能已缓存。两个版本的每组响应摘要一致。表内各项分别取中位数。

| 十万组场景 | 服务端原版 → 末版 ms | 响应字节 | 峰值工作集原版 → 末版 MiB | Rust 客户端解码 ms |
|---|---:|---:|---:|---:|
| 独立网格 | 15,730.6 → 6,326.1 | 164,574,904 | 1,856.3 → 1,641.7 | 350.7 |
| 共享原型 | 3,582.9 → 1,408.3 | 91,557,039 | 727.9 → 625.5 | 258.2 |

[服务端分段与内存](../benchmarks/results/workbench-rust-migration/scale.tsv)和[客户端 CPU 对照](../benchmarks/results/workbench-rust-migration/client-cpu.tsv)分开采集。客户端以 `--release --features qa-benchmark` 构建，用原有解码器读同一份完整回复，包含必要的原型展开。另用插桩版看展开成本。以上时间不能当作首帧，不能和[历史桌面或 Web 结果](../benchmarks/results/workbench-rust-migration/prior-reports.md)直接相减。

回环 HTTP 用实测驱动执行连续的 34 次请求。在不含诊断头的对照中，每段请求总耗时中位数（毫秒）为 `pavilion` 660.3 → 613.9、`many_walls` 836.0 → 756.5、`instances` 831.0 → 795.5。这里的客户端是 Python 基准驱动。见[逐项与诊断模式对照](../benchmarks/results/workbench-rust-migration/http.tsv)。

**命令与回复分开看。** [九个补测入口](../benchmarks/results/workbench-rust-migration/extra-actions.md)独立于 250 项主表。改名 256 个组件实例时，命令本身 0.395 → 0.618 毫秒，含回复的服务端总耗时 7.958 → 3.525 毫秒。这个场景的净收益来自命令之外的处理。粘贴预览和修改交付项目说明两项总耗时增加，分别为 2.993 → 3.190、1.650 → 1.698 毫秒。

## 一次编辑经过哪里

1. [app.rs](../rust/formo_workbench/src/app.rs) 的 `edit` 和 `command` 调用 [api.rs](../rust/formo_workbench/src/api.rs) 的 `ModelingApi::command`。桌面使用 ureq，浏览器使用 ehttp。两端建模请求协商 `X-Formo-Sync: 3`，几何支持 `prototypes-v1`，提交带上次确认的修订。
2. [WorkbenchHandler._api](../scripts/formo_workbench.py) 检查会话与修订后调用 `Document.command`。命令修改文档和历史。冲突、回滚后身份变化或客户端无法确认结果时，需要重新读取权威状态。直接重发编辑可能写入两次历史。
3. 服务端依次判断是否可以只回元数据、整体平移、实例位姿或局部分组片段。拓扑变化、部分剪切及组内编辑需要完整快照。全组平移仍核对前后三角形索引与有关法向，因为单精度加法可能让细面消失或改变对角线。
4. [快照应用](../rust/formo_workbench/src/viewport_patch.rs)、[共享几何](../rust/formo_workbench/src/viewport_shared_geometry.rs)、[视口](../rust/formo_workbench/src/viewport.rs) 消费有序的显示图元。三角形序号只在该快照内有意义。编辑多边形的环、孔洞、角属性与历史不能从显示三角形重建。边界详见[网格所有权](workbench-mesh-first.md)。

## 重复计算和跨语言损耗

250 个输入逐一重放，原版有 74 个在计时区间内调用原生内核，末版有 228 个。向量操作减少的输入有 174 个，增加的有 7 个。这些数值受驱动选取影响，不代表功能完成率。见[按输入核对](../benchmarks/results/workbench-rust-migration/boundary-counts.tsv)。

下列调用次数来自单独追踪，不取自计时进程。列中的数字为原版 → 末版。把一批面留在数组里直接交给内核，有时会增加原生入口次数，同时减少更多 Python 循环。

| 负载 | Python 调用 | 进入 Rust | 向量转元组 | 已做的改动 |
|---|---:|---:|---:|---|
| `smallv3-10000` | 1,703,815 → 585,354 | 30,004 → 50,007 | 187,003 → 7,003 | 小组复用焊好的索引、包围盒点列和绘制计划，首次编辑才建对象 |
| `sharedv3-10000` | 840,690 → 300,432 | 5 → 11 | 30,026 → 26 | 纯平移共享局部范围、单位基底与原型，保留自定义轴 |
| `line-64` | 857,494 → 651,327 | 4 → 287 | 107,599 → 120,181 | 平面重建直接查索引，合并质心、最大片、面积向量及归属计算 |
| `lattice-512` | 306,749 → 29,283 | 0 → 516 | 8,192 → 12,288 | 解组先查询可能重叠的有序范围，再做平面重建 |
| `recoat-384` | 7,732 → 1,597 | 0 → 1 | 0 → 0 | 按共享网格和材质命中项记录对象，扩展命令保留完整恢复记录 |
| `pinmap-48` | 4,611 → 4,613 | 0 → 4,609 | 0 → 0 | 每次放置复用逆变换，普通标量直接计算，重载运算继续按 Python 顺序执行 |

[按功能查看重复路径](../benchmarks/results/workbench-rust-migration/duplicate-work.md) · [函数和方法入参](../benchmarks/results/workbench-rust-migration/boundaries.tsv) · [分派、计算与回调时间](../benchmarks/results/workbench-rust-migration/flow-costs.md)。同一缓冲区被重复传入时会重复计数。逻辑字节量不能推算为实际复制量。

1. **实际生产绑定。** 在各自已核对次数的插桩样本中，函数与方法的较大差值分别为 `smallv3-10000` 的 `workbench_placement_points` 调用 10,000 次，相差 35.78 毫秒，`exportobj-96` 的 `ObjMesh.add_corners` 调用 5 次，相差 4.94 毫秒。差值是外层调用减去 Rust 函数体，含参数提取、返回装配、分派和计时开销。可对照[函数](../benchmarks/results/workbench-rust-migration/probe.tsv)及[方法](../benchmarks/results/workbench-rust-migration/methods.tsv)里的空调用结果。

2. **Rust 回调 Python。** 在 `smallv3-10000` 中，`workbench_geometry_json.rs:261:39 self.quote.call1((value,))` 的显式调用耗时中位数为 8.65 毫秒。这里只覆盖插桩点，已扣除嵌套调用，仍可能与 Rust 函数体重叠。见[反向调用](../benchmarks/results/workbench-rust-migration/reverse.tsv)。

3. **独立验证桥。** 99 个独立接口中有 72 个的边界耗时达到一半，占比中位数 75.4%。例如将绘制行按 Python 列表逐行传递比原版还慢，生产端改为直接读取 NumPy 数组。DAE 浮点拼写保留原实现，只迁移有收益的索引拼写。[桥接微基准](../benchmarks/results/workbench-rust-migration/bridge-costs.tsv)不能用作应用整体占比。

### 三种容易误判的开销

- **把垃圾回收算进参数转换。** 一万个小组的模块函数调用为 30,004 → 50,007 次，整段回收暂停反而从 145.167 降至 48.101 毫秒。末版的 `workbench_placement_points` 在八个进程中都遇到回收。外层调用与函数体相差 32.112 毫秒，单独实验只在计时段暂停回收后相差 4.326 毫秒。时点移动不能直接抵扣。见[128 个诊断进程](../benchmarks/results/workbench-rust-migration/probe-gc.md)。

- **从 Rust 回调 Python 对象。** 同一输入里，`_json.encode_basestring_ascii` 从 39,544 次升至 185,452 次。末版的 165,435 次回调重复传入同一存活对象，首次遇到它们时 4,096 条缓存已满。编码器是 CPython 内建函数，仍须经过对象调用协议。见[重复字符串和调用条件](../benchmarks/results/workbench-rust-migration/quote-values.md)。

- **向量计算是否校准。** 同一份含 8,192 个三角面的 OBJ，进入平滑判断的法向只有 7,940 个，低于首次校准阈值 16,384。新进程有 43,284 次显式 Qt 向量调用，先完成校准后为零。两者都在 Rust 中选择边。见[同一输入的两种状态](../benchmarks/results/workbench-rust-migration/obj-vectors.md)。这些诊断只解释成本来源，不能相加或直接当作可节省时间。

### 哪些输入可以复用

**等高线重复传的是同一片地形。** `contourwarmdense-96` 中，各次高度参数都不同。[分批求交](../scripts/workbench_terrain.py#L197)将每层一次的调用合并为多高程批次，调用 335 → 6 次，重复传同一个数组对象 334 → 5 次，对应的重复逻辑字节 443,252,736 → 6,635,520。原版和末版都可以借用数组，这些数字并非复制量。

**小组重复的是拓扑。** 一万份独立网格的位置各不相同。[建网格计划](../core/lazy_mesh.py#L58)先焊点，再把连接关系交给 `planned_topology`。两个版本都有 9,999 次完整参数及结果等值，但输出的 60,000 个数组可以各自写入，合计 1,760,000 字节。分别改动首份计划的六个字段，其他组均保持原值。共享原型只需一份、六个数组，共 176 字节。共用连接关系前必须解决可写结果的隔离。见[计划数组写入隔离](../benchmarks/results/workbench-rust-migration/plan-ownership.json)。

以下为单独插桩的 P50，单位为毫秒。每格依次列出入口时间、Rust 函数体、逐次差值的中位数，三项分别统计。横线表示未调用该函数。

| 样本与入口 | 调用数原版 → 末版 | 原版入口 / 函数体 / 差值 | 末版入口 / 函数体 / 差值 |
|---|---:|---:|---:|
| 一万个小组 · 连接计划 | 10,000 → 10,000 | 24.99 / 13.72 / 11.27 | 23.74 / 14.32 / 9.17 |
| 一万个小组 · 几何 JSON | 1 → 1 | 44.67 / 44.64 / 0.023 | 45.01 / 44.99 / 0.022 |
| 八个大组 · 连接计划 | 0 → 8 | — | 1.40 / 1.37 / 0.033 |
| 八个大组 · 几何 JSON | 1 → 1 | 23.33 / 23.31 / 0.015 | 23.60 / 23.59 / 0.012 |

一万面分在八个大组中时，几何编码比连接计划更值得关注。另一个例子是规则格网 `stl-256`，32 批焊点边界计算中有 30 次完整输入与输出重复。它来自相似的分块结构，不能据此推断任意 STL 文件都能命中缓存。

分数英寸是另一类重复。[长度格式化](../core/units.py#L135)保留原有的舍入和进位，逐条把整数刻度与分母交给 Rust。在 `lengthfraction-8192` 的 8,192 次调用中，两项输入只有 1,338 种组合，6,854 次参数和结果都与之前相同。它反映了这一批刻度的分布。任意精度和不同单位的文本不能按显示值直接复用。

[等值实参及数组](../benchmarks/results/workbench-rust-migration/repeat-arguments.md)按输入、调用方和入口给出检测范围与缺口。[未观察到原生调用的 22 项](../benchmarks/results/workbench-rust-migration/no-native.md)单独列出耗时和实际调用链。

## rust-anything 看到的热点如何变化

以整个包自动桥接的条件看，[验收代码扫描](../benchmarks/results/workbench-rust-migration/analysis-current.tsv)仍把所选范围内的 `core/`、`scripts/` 和 `plugins/` 评为 `blocked`。动态类型、共享状态和相互依赖需要逐项判断。实际做法是隔离能定义输入输出的小函数，在验证后把算法接进已有的 PyO3 扩展。两版从工作台服务入口静态可达的 Python 模块均为 337 个。与导出同名的属性引用由 122 处增至 266 处，实际调用还要通过跟踪确认。见[分组扫描](../benchmarks/results/workbench-rust-migration/summary-current.json)、[符号变化](../benchmarks/results/workbench-rust-migration/differences-current.tsv)与[末版分派位置](../benchmarks/results/workbench-rust-migration/operations-current.tsv)。

使用 `rust-anything profile` 分别记录相同输入。每格选出该次记录返回的 25 行中**自身耗时最高**的一行，列函数、调用次数与毫秒。每次剖析独立取样。表里的两列经常是不同函数，不能相减求提速。未出现在前 25 行不代表函数没有执行。[基线明细](../benchmarks/results/workbench-rust-migration/profile.tsv) · [末版明细](../benchmarks/results/workbench-rust-migration/profile-current.tsv)

| 路径 | 原版热点 · 次数 · 自身 ms | 末版热点 · 次数 · 自身 ms |
|---|---|---|
| 5,000 个小组 | `_build_planned_geometry` · 5,000 · 89.89 | [`_json_arrays`](../formats/igz.py#L2436) · 5,000 · 69.04 |
| 5,000 个共享实例 | `frame_axes` · 5,001 · 31.99 | [`snapshot`](../scripts/formo_workbench.py#L967) · 1 · 15.09 |
| 8 个大组，共 5,000 面 | `add_edge` · 20,000 · 42.88 | [`_json_arrays`](../formats/igz.py#L2436) · 8 · 25.89 |
| 多层组，5,000 面 | `add_edge` · 20,000 · 40.13 | [`add_face`](../scripts/formo_workbench.py#L1097) · 5,000 · 41.17 |
| 展亭和 64 份墙 | `add_edge` · 11,744 · 23.33 | [`_build_planned_geometry`](../formats/igz.py#L2809) · 68 · 15.82 |
| 32² 格网编辑 | `snapshot` · 14 · 113.57 | [`snapshot`](../scripts/formo_workbench.py#L967) · 14 · 72.48 |

小组和大组都出现了 `_json_arrays`，一次处理的数据量差别很大。独立小组要处理 5,000 份输入，大组只处理 8 份。评估合并调用要同时看组数和面数。多层组里仍有较多逐面写入，须保持嵌套顺序、材质与共享实例的归属。

## 最初九项建议执行到了哪里

下表对应[初始审计](workbench-rust-migration-baseline.md)中的顺序，标明最早一批工作的验收版，便于从[前十批记录](../benchmarks/results/workbench-rust-migration/rounds-001-010.md#b1)追到后续批次。标识指向复现包中的源码版本。单项停止后，后续工作在新的操作或数据结构上展开。

| 初始目标 | 交付结果和保留的行为 | 最初的主指标 | 保留版 |
|---|---|---|---|
| 1 · 筛除过小的显示三角形 | [三角化时返回保留的索引和累计个数](../scripts/formo_workbench.py#L176)。可编辑面的数据不随显示筛选丢弃 | 开档总耗时 | C |
| 2 · 小网格顺序焊点 | [建网格时复用顶点顺序和拓扑](../core/lazy_mesh.py#L105)。后续批次把同一规则用于顺序读入的小组 | 开档总耗时 | F |
| 3 · 检测平面轮廓 | [在同一次三角化写入平面标志](../scripts/formo_workbench.py#L193)。未校准的斜面仍按既有向量规则判断 | 十二次快照 | I |
| 4 · 共享实例基底 | [识别可共享的原型](../scripts/formo_workbench.py#L949)，对已确认的纯平移复用基底，自定义坐标轴单独处理 | v3 开档总耗时 | M |
| 5 · 响应编码 | [组装几何 JSON](../scripts/formo_workbench.py#L2953)时复用面环、坐标和对象行。其他元数据仍需宿主编码 | 十二次编码 | V |
| 6 · 大网格的首次读取 | [延迟建网格](../core/lazy_mesh.py)直接使用可识别的拓扑计划。额外处理了二进制网格，见第 10 批 | v3 开档总耗时 | Y1、X10e |
| 7 · 层、锁定与可选性 | [已绘制几何在一次查层中返回可见性与可编辑性](../core/scene.py#L443)，上下文权限仍由场景决定 | 十二次快照 | Z3 |
| 8 · 画线时的面归属 | [平面重建](../core/history.py#L6848)合并三角化、质心与有序覆盖查询，减少索引展开 | 画线提交 | P8d |
| 9 · 文档与历史 | [网格状态](../core/mesh.py#L1325)按用途捕获坐标与属性，后续批次加入局部变更计划。对象身份、提交、撤销仍由 [History](../core/history.py#L439) 负责，文档所有权尚未迁移 | 四次编辑提交 | H9cf |

## 四项独立修复

当前工作区已包含以下四项修改。前两项在迁移期间分别交付，后两项在迁移计时结束后独立修正。表内“末版”指 `N143k`，后续删除与重做的测量单独列在 [E145k 验收记录](../benchmarks/results/workbench-rust-migration/erase.md)。

- **切换活动层。** 只有切换后绘制的新对象使用当时的活动层。已有对象不随切换、撤销或重做改层。覆盖复合命令、关闭组和共享组件回放。原版 18 项失败、2 项通过，单独修复后 20 项通过。[图层补丁](../benchmarks/results/workbench-rust-migration/activate-layer-dd3ee084.diff) · [图层用例](../tests/test_workbench_layer_activation.py) · [组件回放](../tests/test_component_layer_activation.py)
- **全模型材质修改。** 后面的贴图来源损坏时，恢复材质登记表及原次序、面属性、边与组材质、共享纹理引用和历史位置。包括之前成功的子命令、首次尝试失败后重试及撤销重做失败。原版 26 项失败，单独修复后 26 项通过。[材质补丁](../benchmarks/results/workbench-rust-migration/material-rollback-dd3ee084.diff) · [回归测试](../tests/test_material_transaction_rollback.py)
- **图层和材质的组合验证。** 在干净的 `dd3ee084` 上先用图层补丁，再用[接续材质补丁](../benchmarks/results/workbench-rust-migration/material-after-layer.diff)。46 项新测试通过，另有 205 项既有测试在原版和组合版都通过。256 种引用组合分别连续失败两次，再重试、撤销和重做。图层回放包含 96 个组件会话、288 次保存重开。另经 v3 处理函数检查冲突回复以及 16 份正常保存和恢复副本。参见[独立应用记录](../benchmarks/results/workbench-rust-migration/standalone-combined.txt)、[正常操作成本](../benchmarks/results/workbench-rust-migration/repair-cost.md)和[验收细节](../benchmarks/results/workbench-rust-migration/validation.md)。
- **沿外边界批量删除与重做。** 合并后的新面可能复用已删除中间面的地址。现在按当前索引中的实际对象判断。5 × 5 格网左侧的一格删去四条边后，首次删除和重做都剩同一组 21 个面，撤销恢复原来的 25 个。[地址复用测试](../tests/test_erase_face_lifetime.py) · [重复执行记录](../benchmarks/results/workbench-rust-migration/erase/erase-repeat.tsv)
- **重合面。** 两面合并时保留的原面只占一个有效索引行。再删外边时删除失去边界的面，再删洞边时填洞。单独验证两个补丁、再叠加验证。共 1,728 组旋转与删边次序检查，另有两类场景共 144 次保存重开。[重合面测试](../tests/test_erase_stacked_faces.py) · [源码与补丁](../benchmarks/results/workbench-rust-migration/erase.md)

修复保证今后的编辑和故障恢复，不会猜测旧文件中已经丢失的图层或原材质。另有两项在基线、迁移中间版与首轮末版都能复现的行为单独记录。[带变换组件进入编辑时丢失边图层](../benchmarks/results/workbench-rust-migration/component-layers.md)不需要切换活动层即可触发。[工作台离屏文字预览后复制再退出](../benchmarks/results/workbench-rust-migration/clipboard-shutdown.md)会让 Windows 服务进程异常退出。第二阶段已[分两次提交修复并复验](../benchmarks/results/formo-core-snapshots/recovery.md#按独立提交修复旧行为)。

## 余下工作按收益与风险排序

首轮按[最初优先级](workbench-rust-migration-baseline.md)完成 141 批迁移和验证。下表保留首轮的收益与风险评估，当前次序以[本页开头](#当前实施顺序)为准。当时优先考虑四组只读工作，即快照与命令入口、剖面与剖切盒、矢量图和模型导出。这四组的收益和风险评级相同，下表优先列出多条路径共用的快照。涉及同一操作的已停止优化，需有可区分的新负载或不同的数据组织方案再启动。优先采用可复用的只读计算，延后影响文档身份和持久格式的修改。

| 顺序 | 预期收益 / 实施风险 | 建议与验收条件 |
|---|---|---|
| 1 · 快照和显示装配 | 高 / 中 | 优先评估在同一修订内共用有序数组，避免先装配 Python 行再供编码读取。用独立小组、共享实例和局部编辑三种流量，核对回复字节、对象编号、峰值内存与首次进入组 |
| 2 · 剖切、填充与矢量图 | 高 / 中 | 在剖切、排线和出图之间复用投影与遮挡输入。用孔洞、嵌套、透视和切面移动检查顺序及缓存失效。确保进度回调与中止语义不变 |
| 3 · 导出 | 高 / 中 | 评估把连续的角属性、材质分段和索引写出合成较大的调用。先验证孔洞、镜像、单位、UV、贴图资源和文件重读。保留有实测优势的现有格式化器 |
| 4 · 局部编辑和历史 | 高 / 高至很高 | 先让内核返回明确的受影响对象和变更计划，再收敛写回。用对象身份、同一组件的多实例、失败后分支、撤销重做与保存重开验收。迁移权威文档之前保持一个提交者 |
| 5 · 少量字段和宿主服务 | 低或受平台约束 | 设置与对象树优先减少无关网格遍历。文件对话、字体、外部格式库和 Blender 继续由宿主处理。只拆出已有可复测热点的独立算法 |

[完整 62 组排序与每组依据](../benchmarks/results/workbench-rust-migration/priorities.md)将收益、风险与实测输入并列。表中示例耗时是整条操作的成本，不能作为下一项的预计节省。另见[九个专用场景](../benchmarks/results/workbench-rust-migration/extra-actions.md)及[服务层仍依赖的 Qt 与视图代码](../benchmarks/results/workbench-rust-migration/host-dependencies.md)。

**统一 Rust 实现的边界**见[建模和客户端共用规则](../benchmarks/results/workbench-rust-migration/shared-rules.md)。服务端扩展依赖 PyO3 和 NumPy，浏览器不能直接使用这份动态库。先统一数据、容差、错误和回放，再从现有内核中隔离确实需要两端共用且无宿主依赖的纯 Rust 算法。已独立核对 86,016 个长度标签和 1,024 份共享变换矩阵。

## 验收、限制与复现

- **行为验证。** rust-anything 5.3.1 独立验证 91 个单元、99 个函数，172,431 条录制逐条精确匹配，含 25,387 个预期报错。152,217 次影子调用无差异。[独立重验](../benchmarks/results/workbench-rust-migration/gate-recheck.tsv)再核对了全部录制。录制范围外的[输入类型、数值范围和对应调用点](../benchmarks/results/workbench-rust-migration/contract-limits.md)另列 44 个单元的观察，包括直接传异常类型时可能不同的返回值或报错。数值验证和用户授权的行为修复分别记录。[独立验证](../benchmarks/results/workbench-rust-migration/contracts.tsv) · [生产回放 179 组](../benchmarks/results/workbench-rust-migration/production-replays.tsv)，其中 [3 组首次未通过，复核后通过](../benchmarks/results/workbench-rust-migration/production-review.md)
- **集成测试。** 迁移版工作台与共用建模测试为 7,575 通过，12 跳过，1 预期失败，801 未选。解释器、依赖、Rust 测试、模糊测试与跳过项见[验收范围](../benchmarks/results/workbench-rust-migration/validation.md)。不同套件有重叠，不相加。另有[整数位宽、交付与 DWG 补测](../benchmarks/results/workbench-rust-migration/runtime-checks.md)和[删除修复后的再次验收](../benchmarks/results/workbench-rust-migration/erase.md)。
- **交付版跨环境复查。** [Python 3.11、3.12 和 3.14 的 571 文件回归](../benchmarks/results/workbench-rust-migration/runtime-dev.md)在配置 IFC 校验依赖后，每个环境各 7,593 项通过、12 项跳过、1 项预期失败、801 项未选。3.12 第一轮有一次图纸栅格预览超时，完整复跑通过。独立回放还有一次未通过栅格能力检测。保留[两次失败和实际渲染器](../benchmarks/results/workbench-rust-migration/runtime-raster.json)。Windows 隐藏图纸进程使用 llvmpipe 软件兼容模式，硬件渲染尚未验证。
- **首轮历史口径。** 当时同一场景用主指标 P50 选择版本。慢的候选不保留，该轮按零计。按最近两轮整体计算 `100 × (T0 − T2) / T0`，低于 8% 停止。两份判定表共 510 个有效的两轮窗口，其中 104 个窗口的末轮候选未采纳。首轮、作废、取消和代码整理实验不计入这两个数。表中 690 是第 69 批后追加的投影复用实验编号。[早期判定](../benchmarks/results/workbench-rust-migration/early-decisions.tsv) · [后续判定](../benchmarks/results/workbench-rust-migration/decisions.tsv) · [顺序组长尾](../benchmarks/results/workbench-rust-migration/deckcheck.md)
- **已知限制。** 独立门禁通过不代表整个原生库没有诊断项。两次整理候选因主指标变慢撤回。Clippy 警告从 70 条增至 85 条。rustfmt 从 32 个文件的 535 处差异增至 33 个文件的 634 处差异。见[质量复查](../benchmarks/results/workbench-rust-migration/rounds-127-141.md#bquality)。原版可复现的 58 项离屏 Qt 预览失败和 1 项非有限数测试失败单列。没有用软件渲染或无窗口测试声称硬件图形验证通过。
- **文件与环境。** 两份随仓示例原先以 CRLF 签出，现已恢复为 Git 中的原始字节。原临时副本消失后，按已有换行记录[重建了两份 CRLF 副本](../benchmarks/results/workbench-rust-migration/examples-crlf.zip)，逐份字节数和 SHA-256 均与[处理前记录](../benchmarks/results/workbench-rust-migration/example-endings.tsv)吻合。项目运行时要求已编译的 `formo_core`，未添加引擎切换或 Python 备用实现。

在启用项目虚拟环境后，从仓库根目录构建并运行最小回归组。使用 Windows GNU 工具链时，先核对 [GNU Binutils 与链接环境](../benchmarks/results/workbench-rust-migration/reproduction.md#windows-gnu-构建前检查)。本机若缺少这些工具，按[本地构建说明](../benchmarks/results/workbench-rust-migration/reproduction.md#本机临时工具失效后的重建)启用虚拟环境内的工具。下面六个测试文件在新编译的扩展上共 67 项通过。最后一行只列出单个建模模块的迁移候选。

```powershell
maturin develop --locked --release -m rust/formo_core/Cargo.toml
python -c "import formo_core; print(formo_core.SOURCE_HASH)"
python -m pytest -q tests/test_required_rust_engine.py tests/test_workbench_layer_activation.py tests/test_component_layer_activation.py tests/test_material_transaction_rollback.py tests/test_erase_face_lifetime.py tests/test_erase_stacked_faces.py
rust-anything analyze . --lang python --include core/mesh.py --json
```

再次委托迁移时，给出目标操作、典型文件或规模、必须保持的行为。例如「用 rust-anything 检查十万共享实例首次进入编辑的耗时。定位重复构造的数组，复用 formo_core，核对材质、图层和保存重开，再按同一场景计时」。先从[分派与调用链](../benchmarks/results/workbench-rust-migration/dispatch-paths.tsv)找进入算法的位置。静态分析的就绪等级衡量工具能处理的接口，不能代替实际热度和生产验收。

[复现包](../benchmarks/results/workbench-rust-migration-evidence.zip)含 `README.md`、逐版本差异、独立契约、原始计时和生成报告的脚本。解压后先用 `python verify_archive.py` 检查摘要，再按说明用 `check_evidence.py` 复核表格，或用 `reproduce.py` 在隔离目录构建原版与保留版。在独立目录里加载两份扩展。`python verify_erase.py` 另行还原两项删除修复。校验值和实际复跑顺序见[复现指引](../benchmarks/results/workbench-rust-migration/reproduction.md)。
