# FORMO Rust 插件接口与 WASM ABI v3

[建模接口](formo-api.md) · [SDK](../rust/formo_plugin_api/src/lib.rs) · [WASM 示例](../rust/plugins/wall/src/lib.rs) · [宿主](../rust/formo_plugin_host/src/lib.rs) · [SDK 能力与验收边界](formo-sdk-acceptance.md) · [旧插件功能](plugins.md)

正式插件开发语言为 Rust。当前可交付的扩展包括按入口注册的命令与原生桌面的有状态建模工具。第三方 Rust 代码编译为 WASM，可按授权读取真实模型，运行自己的算法，返回分析结果或交给宿主提交一批建模步骤。旧插件继续随已有宿主运行，迁移按实际功能验收，不承诺 Python API、类继承、monkey patch 或动态替换兼容。前端交互与视觉实现由工作台设计线程负责。

## 独立桌面接入

从[独立工作台](rust-standalone.md)的“窗口 → 建模配方”调用。可选示例见[本机启用步骤](standalone-plugins.txt)。普通配方由当前文档的使用者发起。插件命令必须在当前宿主登记，按命令声明与本机授权的交集执行。只读命令无法借用其他命令的写权限。写入资源还要求资源写权限。调用插件不授予历史控制权。

[桌面执行入口](../rust/formo_workbench/src/plugin_recipes.rs)在调度前绑定打开的项目。宿主在文档锁外运行 WASM。每次查询和写入都在取得文档锁后重新检查模块、提供器和权限。服务模式仍经已有桥接路径。独立桌面和无界面的 CLI、MCP 可以在各自的文档中复用命令。独立桌面尚未开放外部进程直接附着到这个原生窗口。

桌面文本输出每条最多 32 KiB，累计最多 128 KiB 或 250 条。超限报告标记 `output_omitted`，保留成功状态、文档、修订、返回项数和事件数，出错时报告错误和步骤。过大的命令清单优先列名称并标记 `schemas_omitted`。完整查询请缩小范围或使用 CLI、MCP。限制只作用于最终显示，插件收到的模型结果受原有调用预算约束。

## 公开 SDK 的验收顺序

Rust 是唯一正式插件开发语言。取消 FormoScript、自建建模语言及其他脚本运行时计划。JSON 用于命令数据、结果与事务配方。旧 Python 宿主按功能迁出，插件函数签名、动态覆盖和 monkey patch 不属于兼容目标。每个功能以现有项目数据、操作效果、权限与历史记录为验收依据。保留过渡期真实依赖。

官方插件与第三方共用公开 SDK。插件可以在自己的内存中使用 Rust 算法、第三方 crate 和临时拓扑，无需主程序预先内置算法。插件只接收授权范围内的数据，不能取得宿主文档指针。当前 WASM 宿主拒绝导入，调用外部求解服务仍属规划。工具交互由宿主和插件共同定义，前端布局与美术延续既有分工。

每个会话只有一份可写文档和一套历史。独立 CLI 和 MCP 使用原生 Rust 文档。连接工作台时，过渡期 Python 文档服务持有当前场景和撤销栈，编译扩展调用相同的 `formo_core` 规划和校验事务。插件通过该会话提交，不能另存一套可写模型。见[执行路径与归属](architecture.md#execution-and-ownership)。

| 顺序 | 对照能力 | FORMO 验收样本与要求 |
|---|---|---|
| P0 优先 | [模型观察器](https://ruby.sketchup.com/Sketchup/ModelObserver.html)及撤销重做 | 以 [Model Info](../plugins/model_info.py) 为例。按[事件投递约定](formo-api.md#观察器投递与恢复)验证过滤、断线续读、去重、取消、换文档失效和按原型更新。观察器失败不得改变原提交结果 |
| P0 优先 | [几何与空间查询](formo-api.md#空间查询的身份与边界) | 共用[射线](formo-api.md#用射线拾取面)、[捕捉](formo-api.md#捕捉原始边和顶点)、截面、净距及已有空间索引。已支持[多命中与最近表面](formo-api.md#多命中射线与最近表面)。`formo.inspect.snap` 可按需返回完整路径及原始网格句柄，用于邻接查询与失效复核。`formo.inspect.adjacency` 的 `with_attributes` 可[由命中读取局部属性](formo-api.md#由命中读取局部属性)，不导出完整定义。[任意平面剖切与局部邻接](formo-api.md#任意平面剖切与局部邻接)保留原图来源。[点分类](formo-api.md#点与实体的关系)按摆放返回边界与无法判定原因。[两两求交](formo-api.md#原边构造线和面求交)覆盖构造线、原边和带孔面，拆面后旧句柄会失效 |
| P0 基础 | [SketchUp 实体集合](https://ruby.sketchup.com/Sketchup/Entities.html)和[模型事务](https://ruby.sketchup.com/Sketchup/Model.html) | 结合 [Blender BMesh](https://docs.blender.org/api/5.4/bmesh.types.html) 和 [批量构建](https://ruby.sketchup.com/Sketchup/EntitiesBuilder.html)，以 [Solid Inspector](../plugins/solid_inspector.py) 为首例。批读真实顶点、原始边、面环及实例上下文，插件自行诊断、给出结构化结果和可预览的修复。写入校验读取版本，失败整批回滚，成功一步撤销和重做。保留自由孤边、开放面、非流形编辑和共享定义 |
| P0 基础 | [交互工具](https://ruby.sketchup.com/Sketchup/Tool.html)、[输入点](https://ruby.sketchup.com/Sketchup/InputPoint.html)和[对话框](https://ruby.sketchup.com/UI/HtmlDialog.html) | 结合 [Operator](https://docs.blender.org/api/5.3/bpy.types.Operator.html) 和 [GizmoGroup](https://docs.blender.org/api/5.3/bpy.types.GizmoGroup.html) 的墙体工具。对照 [现有扩展入口](../views/extension_api.py)。工具激活、输入、拾取和捕捉、预览叠加、菜单面板与工作空间先有可离线校验的数据契约，再联调实际客户端 |
| P1 预留 | [原位图像](viewport-presentation.md) | `formo_plugin_api::viewport` 已提供[类型](../rust/formo_api/src/viewport.rs)。视图版本、像素对齐和受控图像引用通过[离线检查](../benchmarks/results/reuse/sdk-viewport-1/README.md)。[持续会话](viewport-presentation.md#持续视口会话)通过离线回放。实际展示命令后置，暂不开发渲染器、AI 服务或具体界面 |
| P2 | [导入器](https://ruby.sketchup.com/Sketchup/Importer.html)、资源与外部服务 | 对照 [Blender 渲染](../plugins/render_blender.py)、[AI 助手](../plugins/ai_assistant.py)和[连接服务](../plugins/ai_bridge.py)。格式处理只接收授权的数据流。宿主控制进程、文件、网络、敏感配置、资源额度、取消与失败清理 |

以上对照衡量扩展能力，不要求加载其他产品的插件。每项按已有功能和新增缺口分别记录。优先复用现有 WASM 沙箱。只有实测表明需要时才评估受信独立进程或带稳定版本边界的原生动态模块。

### 交互与拓扑验收清单

事件和空间查询按[独立桌面首版](rust-standalone.md)的实际需要推进。以下两项是已有的 P0 基础，验收时分别检查工具反馈、模型查询和正式编辑的边界。各项可用性以 [SDK 验收清单](formo-sdk-acceptance.md)和相应测试为准。

* 对象路径限定读取范围。版本内的局部下标描述顶点、边、面、内外环与邻接。保留孤边、开放面、非流形、分割线和共享组件的独立实例。核对属性、UV、解析曲面及拆合面的来源。工作台和独立 Rust 宿主在正式提交时追踪[尺寸端点](formo-api.md#保留尺寸端点)。插件只提交编辑和预期句柄，不能按相同坐标指定替代顶点。原始拓扑、渲染分片和求值结果分别标记。大网格按端到端测量选择二进制块。
* [显式批量构建](formo-api.md#显式批量构建)按给定连接关系校验。用公开的 `TopologyEdit::ExtendPath` 和 `ClosePath` 可指定[续画和闭合](formo-api.md#连续画线与闭合成面)，形成的独立面支持 `PullFace`。插件读取原始网格后提交当前句柄、修订和局部坐标。工作台最近一次操作的选择不会自动授权给插件。跨对象自动相交和成面仍待接入。局部修复按目标与版本提交，复核失败、撤销、重做、保存重开和移除插件后的数据保留。
* [拾取](https://ruby.sketchup.com/Sketchup/PickHelper.html)返回命中对象、子元素及[实例路径](https://ruby.sketchup.com/Sketchup/InstancePath.html)。吸附返回推断点与来源。校验局部与世界变换、轴锁、第三方捕捉与拾取提供器。输入包含激活、移动、点击、键盘、数值、手柄、确认、退出和取消。视口叠加只用于预览。
* 桌面与可重放输入走相同的状态转换。切文档、卸载、关闭或撤销授权后旧工具不能回写。对照显式参数的 CLI 与 MCP 调用，验证取消无副作用和一次确认只有一个撤销点。面板布局与美术由设计线程负责。

## 协议版本与执行类型

允许写入的命令在 `apply` 调用外层可传 [`operation_id`](formo-api.md#断线后的提交确认)，与 `base` 和 `arguments` 同级。桌面也要求带编号的写入明确传入最初读取的 `base`，重试不会自动改用新修订。`Plan` 产生的配方和 `Read` 之后的正式提交共用文档回执。宿主在每一次模型调用时检查权限和编号，插件拿不到编号，也不能在返回的配方里指定它。重发时仍可能执行插件的参数校验、`Plan` 或 `Start`，这些函数应只做计算。收到 `operation_used` 后由调用者核对该次提交，宿主不会重放插件结果。只读插件、预览和查询插件命令不接受编号。

建模请求仍使用 `version: 1`，文件和插件记录按各自格式读取。新插件通过 SDK 宏导出 ABI v3。在 `Describe` 阶段校验清单的 `abi_version = 3` 和 `model_version = 1`，版本必须准确匹配。旧 ABI 模块须以公开 SDK 重编译。缺失导出、版本不符、未知能力、缺少入口或重复声明会使整组加载失败，宿主不猜测兼容版本。

从 v2 迁移时，请检查两处计算。实例坐标轴可能包含非均匀缩放，世界点转局部点请用 `Placement::local_point`，直接转置只适用于单位正交轴。混合编组中，更新的对象可能仍在原层级。顶层对象净变化请用 `Changes::top_level_delta()`，它会区分实际移入组的成员和只修改了几何的对象。

命令较多、仅使用配方、且所有参数声明与编译目标无关时，可用 `export_plugin!("模块编号", prebuilt_recipes = [命令类型列表])`。参考 [Inspector](../rust/plugins/inspector/src/lib.rs) 和它的 [build.rs](../rust/plugins/inspector/build.rs)。在构建依赖中复用同一个 SDK、serde 和 schemars，将同一份声明传给 `build_recipe_manifest`，构建时生成 `Describe` 的响应并编入 WASM。发布前核对编译主机与客体的声明完全一致，避免依赖平台的整数或条件编译字段。宿主仍执行清单、模式、权限和资源上限检查。此选项不会预运行用户配方。预生成清单的配方命令从宿主已检查的 JSON 片段直接解码为参数类型，避免在 WASM 中再次分配完整参数树。宿主仍校验返回的步骤、权限和事务。见[冷启动校准](../rust/formo_plugin_host/src/manifest_cost.rs)和[求交配方预算](../benchmarks/results/reuse/sdk-intersections-1/README.md)。

| 清单的 `execution` | 宿主调用 | 结果契约 |
|---|---|---|
| `recipe` | `Plan` 接收显式参数 | 经授权的单批模型请求，返回标准建模回执 |
| `extension` | `Start` 发起查询，`Read` 和 `Resume` 可重复，`Finish` 提供结果和可选变更 | 必填 `output_schema` 描述回执的 `plugin.data`。宿主在写入前检查结果。失败时不发布局部步骤 |
| `document_observer` | 工作台按 `DocumentFilter` 选择绑定阶段，调用 `Document` | 仅限 `document_lifecycle` 和 `workbench`，通过独立的[生命周期通知](#桌面文档生命周期)结束旧绑定 |
| `view_observer` | 工作台按 `ViewFilter` 选择字段，调用 `View` | 仅限 `view_read` 和 `workbench`。返回符合输出模式的只读通知，不接受建模调用 |
| `observer` | 宿主按 `EventQuery` 查询，非空页调用 `Observe` | 仅限 `model_read` 和 `query`。由 `Notification` 返回符合 `output_schema` 的对象，不能提交配方 |
| `tool` | `Tool` 采集输入，确认后或无界面时调用同一个 `Plan` | 必填 `tool.session_version = 2` 和 `tool.options` 激活参数模式，必须声明工作台入口。第 1 版工具须重编译。临时反馈不进入模型历史，确认后返回标准建模回执 |

所有命令须声明对象型 `input_schema`。内置观察器的参数模式须与相应 SDK 声明完全相同，包含自动生成的说明。宿主与插件应使用同一份 SDK 构建。宿主按 [Draft 2020-12 离线校验](../rust/formo_plugin_host/src/schema.rs)检查参数、激活设置与自定义输出。引用使用 `#/$defs/名称`，不解析外部资源或动态锚点。日期等 `format` 标注不替代 Rust 类型和业务校验。模式通过后仍须执行版本、权限、几何与事务检查。

在 CLI 模式或 MCP 完整发现中，`_meta` 下的 `formo/abi`、`formo/model`、`formo/execution`、`formo/permissions` 与 `formo/entries` 分别标识版本、执行类型和授权范围。完整的 `outputSchema` 描述共同回执及可选的插件结果。精简发现只返回摘要，调用 `formo_describe` 取得完整模式。详情见[宿主测试](../rust/formo_plugin_host/src/lib.rs)与[提交前校验](../rust/formo_plugin_host/src/extension.rs)。

## 只读模型观察器

`EventFilter` 可按[宿主核实的入口与命令](formo-api.md#提交来源与历史关联)组合筛选。用 `entries` 选入口，用 `plugin_commands` 选独立宿主内实际执行的注册命令。撤销和重做用 `replay_of` 关联原始提交。跨桥调用只报告 `bridge`。观察器按本次事件的修订去重，不能把一次正常重做当成重复提交。用 `filter.affected` [按记录、资源库或活动层筛选](formo-api.md#按插件命名空间和活动层订阅)。例如 `{"observer":"formo.info.activity","filter":{"affected":{"document_data":["org.paper"],"active_layer":true}}}`。订阅指向变化的内容，与哪个命令发起修改无关。

只有能处理同一事件内全部父级变更的观察器才应声明 `Observer::MULTIPLE_PARENT_CHANGES = true`。声明使用 `EventQuery::schema_with_reparentings()` 的 `x-formo-event-page` 标记。旧观察器读到含多组解组的匹配页时，宿主在调用前返回 `resync_required`，保留原游标。请重新读取当前模型再接续。只接受原查询声明的旧宿主无法注册新版示例插件。

通过 `ChangesSince` 读取事件的 [Extension](../rust/formo_plugin_api/src/extension.rs) 也要单独声明支持。遍历 `Changes::parent_changes()` 处理提交、撤销和重做中的每一次父级变化后，才可设置 `Extension::MULTIPLE_PARENT_CHANGES = true`。SDK 会在命令输入模式中生成 `x-formo-event-page` 值为 `2` 的标记，授权范围保持不变。默认值为 `false`。只要一次读取中有一页包含多父级变化，未声明支持的扩展就会收到 `resync_required`。宿主不会用这一批数据调用 `resume`，也不会提交依赖它的写操作。调用方需要重新读取模型并刷新游标。

[Model Info 示例](../rust/plugins/model_info/src/lib.rs)实现 [Observer](../rust/formo_plugin_api/src/observer.rs)，用 `export_plugin!("formo.info", observers = [Activity], views = [Monitor], documents = [Lifetime]);` 注册。它按一页事务统计涉及的不同对象数、顶层对象净增减、撤销与重做次数、变化主题。用 `Changes::top_level_delta()` 统计顶层净变化。两件[编成一组](formo-api.md#编组和解组已有构件)时会新增父组、移入两件，净变化为 −1。解组或撤销编组时为 +1。累计统计由调用方按游标维护。原插件的体积、分类和面板等功能仍须单独验收。

1. 用下方构建命令生成 `formo_model_info.wasm`。本机在 `FORMO_WASM_PLUGINS` 中声明绝对路径，或启动 `formo mcp --plugin rust/target/wasm32-unknown-unknown/release/formo_model_info.wasm`。读取无需授予建模写权限。
2. 先取文档修订。CLI 和 MCP 调用 `formo.info.activity` 时传 `{"action":"query","arguments":{"since":"上一修订","filter":{"topics":["geometry"]}}}`。只能在同一打开会话中续读。单独启动 CLI 时可通过已授权的 `--workbench` 绑定同一文档。
3. 查询的 `results[0]` 始终保留[完整事件页](formo-api.md#观察器投递与恢复)。有匹配项时再返回 `plugin.data`。空页不调用插件，也没有 `plugin`。分页时使用 `next`，不能使用文档当前版本 `plugin.source_revision` 代替它。相同游标可以重读，调用方要避免重复计数。
4. 在原生桌面「建模配方」中，可分别执行以下三条命令。省略 `since` 从当前显示版本开始。每个命令同时只能有一个订阅。切换过滤范围前先取消，按新范围重取快照。

```json
{"observer":"formo.info.activity","limit":16,"filter":{"topics":["geometry","layers"]}}
```

```json
{"observer":"list"}
```

```json
{"observer":"cancel","name":"formo.info.activity"}
```

[桌面分发](../rust/formo_workbench/src/plugin_events.rs)最多保留 4 个后台工作线程，已取消但还在等待响应的线程也占名额。每个订阅相邻两次读取的启动间隔至少 50 ms。空闲时不会反复查询。收到的第一条回执报告游标，之后只显示有匹配项的通知。自定义数据超过 16 KiB 时控制台标记 `output_omitted`，可用同一游标单独查询。取消、撤权、卸载、关闭或切换文档时丢弃未交付结果。退出模型顶层时须重新订阅。当前不持久化订阅。原生 MCP 可订阅[修订提示](formo-api.md#mcp-修订通知)，收到后由客户端携带自己的游标调用 `formo.info.activity`。提示不执行插件，不传递视口或模型内容。

[按选择增量更新](formo-api.md#读取摆放的间接依赖)先调用 `formo.inspect.dependencies`，保存结果中的 `affected` 和回复修订。把 `affected` 放入 `formo.info.activity` 或 `formo.inspect.changes` 的 `filter`。Rust 插件可以使用 `Step::ReadDependencies`、`EventDependencies` 与 `EventFilter::affected`。键会随选择、成员和属性变化，命中后要重新读取依赖。正式回放依旧使用处理过的游标。命令模式已扩充，宿主与示例 WASM 应从同一套 SDK 重新编译。

[组件定义订阅](formo-api.md#按组件定义追踪变化)允许在 `filter.definitions` 传入顶层 `prototype_id` 列表。Observer 接收的 `event.changes.definitions` 按键合并几何、成员和单件属性变化。首件分离后要重读受影响的摆放与定义关系。订阅尽量只携带关心的键和游标，遇到空页也按宿主的 `next` 前进。跨入口对照见[定义与特征测试](../tests/test_formo_model_definitions.py)。

[宿主](../rust/formo_plugin_host/src/observer.rs)在事务外读取。插件不能指定另一种查询或伪造文档和权限。每个非空页独立执行一次。对象与资源引用、组件定义提示分别最多 16,384 条。燃料按二者合计数计费，最多计 16,384 条，每条 6,144，基础 2,000 万，总上限 120,663,296。请求与响应各限 1 MiB。失败时不推进订阅游标。可缩小每页事务数后重试，单笔过大时改读授权快照。见[宿主测试](../rust/formo_plugin_host/tests/observers.rs)、[跨入口测试](../tests/test_formo_model_observers.py)及[大事务实测](../benchmarks/results/reuse/sdk-events-1/README.md)。

## 持续视口协议

[formo_plugin_api::stream](../rust/formo_plugin_api/src/stream.rs) 版本 1 公开 `Capabilities`、`FramePlan`、`SceneSync`、`Quality` 和 `StreamFrame`，与单帧共用 `ViewSnapshot` 和 `ImageResult`。宿主的[持续会话](viewport-presentation.md#持续视口会话)持有工作票据与授权。观察器的 `view_read` 不授予场景读取、图像捕获、呈现、文件或网络权限。当前可对照[离线回放](../benchmarks/results/reuse/sdk-stream-1/README.md)实现模拟生产者。未提供实际渲染入口或 GPU 资源。

## 桌面瞬时观察器

[公开 ViewObserver](../rust/formo_plugin_api/src/view.rs) 仅接收当前原生桌面已授权的数据。示例 `formo.info.view` 和 `formo.info.activity` 共用 Model Info 模块。两者分别使用独立实例、不同输入和生命周期。在本地工作台「建模配方」运行 `{"plugin":"list"}`，查看单独列出的 `view_observers`。CLI 和 MCP 不提供现场视口，不发现这个入口。

在模型顶层显式订阅所需主题。控制台补入当前显示修订，版本过期时拒绝。每条命令同时只允许一个订阅。通过 `{"observer":"list"}` 查看状态，通过 `{"observer":"cancel","name":"formo.info.view"}` 撤回授权。切换主题需重新订阅。

```json
{"observer":"formo.info.view","view":{"version":1,"topics":["camera","selection","tool","pointer","scene","environment"]}}
```

| 主题 | 传给插件的当前值 |
|---|---|
| `camera` | [实际绘制的相机与画框](viewport-presentation.md#从视口到图像再返回)，含矩阵、镜头、裁剪、偏移、DPI |
| `selection` | 总数和至多 128 个不超过 256 字节的显示键，过长或不合法时仅返回之前的前缀。编辑需另取稳定引用 |
| `tool` | 工具名称和正在运行的插件命令名 |
| `pointer` | 窗口物理像素与主键状态。失焦、浮层遮挡或离开有效画幅时不发坐标，主键为假 |
| `scene` | 当前选用的保存场景标识，未选用时为空 |
| `environment` | 实际绘制的边、网格、坐标轴、单色状态，以及可用的天空、地面、雾和阴影参数 |

[桌面采样](../rust/formo_workbench/src/plugin_views.rs)只读取本轮正在绘制的活动建模窗格。每条消息带文档、非凭证的会话编号、模型修订、窗格、视图版本、订阅内递增的 `sequence`、变化主题和全部已选字段。不传会话地址。首次、换窗格、重新可见和丢弃过期响应后用 `snapshot=true` 重发当前值。相同字段跳过通知。高频输入允许合并，不保存逐帧记录或续读游标。

[宿主](../rust/formo_plugin_host/src/view.rs)每次检查授权与版本。一次订阅复用一个 WASM 实例，和模型观察器共享四个工作线程名额。每条订阅只允许一个未完成投递，启动间隔至少 50 ms。单次预算 2,000 万燃料。返回值必须符合输出模式且不超过 16 KiB。回调、授权或版本检查失败即结束该订阅。插件卸载、关闭、换文档和进入子层级会释放旧绑定。此处只通知，不能写入或申请更多字段。[桌面文档生命周期](#桌面文档生命周期)独立授权。跨进程主动推送及独立视口后台订阅仍待验收。

[真实插件测试](../rust/formo_plugin_host/tests/views.rs)和[工作台回放](../tests/test_formo_model_observers.py)覆盖主题授权、选择上限、过期回包和历史隔离。见[原始测量](../benchmarks/results/reuse/sdk-view-events-1/README.md)。显示帧的实时同步使用独立的[原位视图契约](viewport-presentation.md)，不受控制台通知间隔驱动。

## 桌面文档生命周期

[DocumentObserver](../rust/formo_plugin_api/src/lifecycle.rs) 只观察本次授权的顶层文档。模块注册 `documents = [Lifetime]` 即可使用。在原生工作台「建模配方」执行 `{"plugin":"list"}` 查看 `document_observers` 与 `formo/lifecycle` 版本。以下订阅由本机用户发起，无需模型写权限。

```json
{"observer":"formo.info.document","document":{"version":1,"phases":["attached","switched","replaced","closed","left_root"]}}
```

在 `phases` 中只选需要的项目，至少一项，不能重复。不能混用模型游标、模型过滤或视图主题。与其他观察器共享四个工作线程名额。通过 `{"observer":"list"}` 核对 `pending`，通过 `{"observer":"cancel","name":"formo.info.document"}` 取消。CLI 和 MCP 只读已授权的模型事件，不能代发本地生命周期事件。

| 阶段 | 触发和范围 |
|---|---|
| `attached` | 插件加载成功，工作台再次核对绑定，订阅首次激活。当前文档可以已经打开很久 |
| `switched` | 已接受另一项目的快照，原项目仍打开。仅结束当前活动绑定 |
| `closed` | 确定关闭活动项目或窗口。只打开保存提示、取消关闭和加载接替项目失败均不触发 |
| `replaced` | 同一工作台会话内替换当前文档或其内容 |
| `left_root` | 从文档顶层进入子层级编辑 |

[回调](../rust/formo_plugin_host/src/lifecycle.rs)只带版本、阶段以及原绑定的 `key.document`、`key.session` 和最后显示的 `key.revision`。会话编号在本进程中分配。没有文件路径、工作台地址、下一个文档的身份或任何建模能力。每次订阅复用一个独立的 WASM 实例。每次调用最多 2,000 万燃料，通知内容必须符合模式且不超过 16 KiB。重新进入原文档也须重新订阅。

[桌面投递](../rust/formo_workbench/src/plugin_lifecycle.rs)仅对已确认的订阅发送至多一次结束通知。过滤掉结束阶段仍会结束绑定。取消、撤权、卸载、身份不符及尚未确认的订阅直接释放。结束通知不能否决关闭、发起保存或写入模型。工作台不等待回调，也不在新文档中显示旧回复。进程退出时不保证后台来得及执行，关键数据须在此前经授权事务持久化。非活动项目的后台监听和跨进程主动推送仍属后续工作。见[真实插件测试](../rust/formo_plugin_host/tests/lifecycle.rs)、[工作台回放](../tests/test_formo_model_observers.py)及[原始数据](../benchmarks/results/reuse/sdk-lifecycle-1/README.md)。

## 让插件读取拓扑并返回诊断

[示例扩展](../rust/plugins/solids/src/lib.rs)只依赖公开 SDK、serde 和 schemars。按下节编译后运行下列命令，从[现有两层模型](../examples/model/assembly.fm)读取一个嵌套构件。

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/inspect-topology.json --open examples/model/assembly.fm --plugin rust/target/wasm32-unknown-unknown/release/formo_solids.wasm --command formo.solid.inspect
```

* 通过 `export_plugin!("formo.solid", recipes = [], extensions = [Inspect, Fill, Align, Attributes]);` 注册。每个 [Extension](../rust/formo_plugin_api/src/extension.rs) 声明入口、权限、输入、临时状态与输出类型。宿主发布输入模式，完整发现还会发布 `outputSchema` 和 `_meta["formo/execution"] = "extension"`。
* `start` 接收实际入口、动作和参数，返回 `Next::read(steps, state)`。宿主执行只读步骤。第一次查询确定文档和版本，后续读取与最终提交均绑定同一版本。传空步骤可只取版本。持续会话的提交需由调用者传 `base`，本机一次性文件命令可使用刚打开的版本。
* `resume` 收到状态及本次 `Snapshot`，可继续读取或通过 `Next::report`、`Next::finish` 结束。最多四次批读，含最终提交总计不超过 256 步。读取和写入逐步校验权限。失败回执不含插件数据或暂存结果。成功时 `plugin.command` 标识来源，`plugin.source_revision` 标识诊断所见版本，`plugin.data` 为插件定义的对象。验证模式省略数据。
* `formo.solid.inspect` 通过 [inspect_skin](formo-api.md#按原始边界诊断面与边) 取得孤边、单侧边、非流形边、方向冲突、重复面和内墙。每份定义检查一次，WASM 接收摆放、统计与问题下标。插件按选择顺序返回 `instances`。嵌套摆放始终返回完整 `handle`，顶层摆放默认省略。在 `arguments` 中传 `"with_handles":true` 可同时取得顶层句柄。尚未替代整体朝向和体积检查。
* `formo.solid.attributes` 仅需 `model_read`。通过 `Step::ReadMeshAttributes` 按 `targets` 读取[原始属性](formo-api.md#原始边和面属性)，在 [Rust 插件内](../rust/plugins/solids/src/attributes.rs)按定义、图层和三种材质位置分组。每份结果列出原始下标、隐藏边面、双面和受保护项。按 `source_revision` 与实例句柄复核。可见的空白行不代表继承后没有材质。工作台、CLI 和两种 MCP 共用该命令，见[验收](../tests/test_formo_model_attribute_plugin.py)。
* `Step::ReadMeshAttributes` 返回 `Outcome::MeshProperties`。每份 `MeshProperties` 保留源边面数量、各稀疏标记和一张 `MeshAttributes`。重用相同的实例、句柄与版本检查，WASM 无需解码坐标和面环。模型侧仍按完整图扣预算。宿主和检查插件须一并更新。
* `Step::ReadMeshes` 显式选用 `with_attributes` 后，FMG1 的 JSON 头部按定义携带稀疏表，原始几何仍使用二进制区。可通过 `MeshAttributes`、`EdgeAttributes`、`FaceAttributes` 构建，或用 `TopologyEdit::SetAttributes` 替换整行。宿主和插件需使用同一版 SDK 编译。插件最多汇总 1,024 行，实际还受 1 MiB、内存及燃料约束。扩展在 `Resume` 中按每条实际返回的属性行计 8 个工作量单位，和几何一起在四次恢复调用间分配。`Step::Adjacency` 返回的局部属性适用同一规则。未返回的行、原始下标大小和插件自报的数字不会增加额度。仅交付配方的 `Plan` 命令不进入这个恢复过程。每次最多 6,000 万、合计最多 8,000 万燃料。共享摆放不重复分配。见[有界读取实测](../benchmarks/results/reuse/sdk-attributes-1/README.md)。
* `formo.solid.fill` 处理已有独立 XY 线框。先复用 `inspect_skin` 检查局部平面和顶点度数，再由 `formo_core` 做精确成面校验。在桌面配方窗口可输入 `{"plugin":"formo.solid.fill","action":"preview","arguments":{"ids":["替换为线框组ID"]}}`。只读授权可预览，提交需要建模授权。多线框中有一条自交时，整个事务失败。成功时一次撤销全部修复。
* [边面诊断实测](../benchmarks/results/reuse/sdk-skin-1/README.md)与[跨入口回归](../tests/test_formo_rust_sdk.py)覆盖桌面会话、CLI、独立及绑定 MCP、文件重开和高分段曲面。未加载插件时仍可用常规命令读取原有形体。

### 基于相邻关系的局部修复

公开的 `MeshTopology::orient_faces(seed, reject_branches)` 返回连通面数和待反转的原始面序号。原生右键“统一面方向”传入 `false`，不越过多面共边。插件传入 `true`，保留更严格的拒绝规则。两者均通过 `reverse_faces` 写入，参数墙保护同样生效。

[方向修复插件](../rust/plugins/solids/src/align.rs)只依赖公开 SDK、Serde 和 Schemars。它与内核诊断使用同一个有向边遍历接口，分别读取所需信息。选择一个基准面后，沿两面共用的边传播方向，要求两侧相反使用该边。遇到边界就停止，选区内出现非流形分叉或矛盾约束就拒绝。不相连的分量保持原状。基准面不会翻转，闭合实体的朝外和体积另用 `inspect` 校验。

1. 需要检查报告时，调用 `formo.solid.inspect` 并传 `{"targets":[{"id":"组ID"}],"with_handles":true}`。保留 `plugin.source_revision` 与每个 `plugin.data.instances[i].handle`。已知基准面时可以[直接提交给方向修复插件](../benchmarks/results/reuse/sdk-skin-handles-1/README.md)。需要查看面环时，用同一修订的 [`read_meshes`](formo-api.md#读取原始网格) 选择基准面。问题边序号不能当作基准面。
2. 调用 `formo.solid.align`。使用 `MeshHandle::target()` 可从原始句柄取得完整的嵌套目标。插件会复核同一条路径及网格戳。[独立子件](formo-api.md#独立子件拓扑编辑)可诊断和修改。对[嵌套组件](formo-api.md#独立编辑一个嵌套组件)，在该命中的 `seed` 内加 `"scope":{"kind":"instance"}` 可只修复这一件。嵌套建议返回 `path`。参数是 `{"seeds":[{"handle":{"path":["组ID"],"owner":"返回的来源","stamp":"返回的图版本"},"face":0}]}`，每个组最多一次。示例中的占位文本须替换为实际值。动作 `query` 的 `plugin.data.patches` 返回每组的基准面、连通面数及应反向的面序号。
3. 保持参数，用 `preview` 查看实际的局部编辑。确认后用原修订号作为 `base` 申请 `apply`。宿主校验最新的句柄、写权限和修订，只将需要调整的面交给 [`reverse_faces`](formo-api.md#局部拓扑编辑与引用)。如果没有要改的面，无须提交。插件不访问文档指针，也不重建整个模型。
4. 对照[真实 WASM 用例](../tests/test_formo_rust_align.py)。桌面事件分发、CLI、独立 MCP 和工作台绑定 MCP 共用原有命令路径。后一个目标被锁定时，前面的修改也会放弃。卸载插件后，原始几何与变更记录仍可用建模接口读取。

组件的每个 `seeds[i]` 还需填写 [`scope`](formo-api.md#编辑单个实例或整份定义)。`{"kind":"instance"}` 只分离并修复这一摆放，`{"kind":"definition","expected":3}` 对三件共用的一份定义只给一个基准面。使用新读取的目标路径与句柄。未确认范围时仍可诊断，不能写入组件。实例数量、所属定义或可写状态变化时，重新读取并确认。见[共享定义与独立修复](../tests/test_formo_model_component_topology.py)和[整次计时](../benchmarks/results/reuse/sdk-components-1/README.md)。

## 交互式墙体工具

按下节编译，在启动原生桌面工作台的环境中把 `formo_wall_tool.wasm` 的绝对路径加入 `FORMO_WASM_PLUGINS`。要提交时设置 `FORMO_WASM_ALLOW_MODELING=1`。在“建模配方”窗口运行以下数据，配置只从本机读取。

```json
{"tool":"formo.tools.wall","options":{"height_mm":3000,"thickness_mm":200,"name":"绘制墙体"}}
```

1. 点击起点，移动鼠标预览。X、Y 键锁定方向，再按一次解锁。单击起点手柄重新选点。插件也可提供吸附候选，本例在起点的 X、Y 正向各提供一个相距 1 米的点。
2. 按当前方向输入 `3750`、`375cm` 或 `3.75m`。默认单位为毫米。厚度手柄接受单独的尺寸。按 Enter 或点击有效终点确认，Esc 取消。示例以有向基线左侧为墙体方向，墙底水平，沿 Z 正向拉伸。
3. 用 CLI 或 MCP 的 `formo.tools.wall` 直接传参数，跳过采集过程。对照[相同尺寸的配方](../examples/model/tool-wall.json)，把下面的命令放在仓库根目录执行。MCP 的提交还需要当前版本和入口授权。

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/tool-wall.json --plugin rust/target/wasm32-unknown-unknown/release/formo_wall_tool.wasm --command formo.tools.wall
```

### 实现自己的工具

* [墙体样例](../rust/plugins/wall_tool/src/lib.rs)同时实现 `Command` 与 [Tool](../rust/formo_plugin_api/src/tool.rs)。用 `export_plugin!("formo.tools", recipes = [], extensions = [], tools = [DrawWall]);` 注册。命令的输入参数与交互启动配置分别发布在 `inputSchema` 和 `_meta["formo/tool"].options`，紧凑发现只标明工具可用。命令可按声明开放给工作台、CLI 和 MCP。交互事件来自原生桌面。
* `activate` 和 `event` 使用 `ToolContext`、私有 Rust 状态与事件。`Update::Continue` 让 SDK 在当前 WASM 实例内保留新状态，只将序号和叠加反馈交给宿主。状态无需实现序列化。不同激活使用独立实例，重复或乱序事件使当前会话失效。每帧最多 2048 条线段、64 个手柄、256 个自定义吸附点和 512 字节提示。坐标为米，屏幕位置是相对当前视口的逻辑像素。当前桌面将文本、按键和指针交给插件，其他宿主也能发送已解析的 `Length`。
* `Pointer.hit` 表示指针下的实际命中，`Pointer.point` 是推断点，含来源、法向、可用的边和世界坐标。二者可分别为空。指针还带视线和命中的手柄。可解析的组按当前编辑上下文的稳定 ID 组成 `Target`。面或边的临时选择键不作持久组引用。要取得准确局部坐标和摆放矩阵可使用[网格查询](formo-api.md#读取原始网格)。
* [宿主](../rust/formo_plugin_host/src/tool.rs)只在确认或主键点击时接受 `Update::Commit(arguments)`。宿主用同一模块声明的命令重新规划并检查权限、文档版本和路径。移动、取消和退出都无写权限。激活绑定文档、修订、编辑路径和插件。窗口失焦、关闭、切换工具、打开模态对话框、文档变更或进入演示时放弃旧交互及待提交的结果。每端最多排队 32 条消息。
* 交互确认离开预览队列后仍可取消。桌面在处理快捷键前检查 Esc、失焦、关闭和文档绑定。原生执行在等锁、规划和发布前核查取消。进入发布后必须处理实际结果。过渡服务在发送写入时越过最后取消点。文档收到其他配方的提交时丢弃原有推拉、移动等手势的锚点和输入。普通只读查询保留手势。
* 桌面按[同帧输入顺序](../benchmarks/results/reuse/sdk-tool-motion-order-check/README.md)合并分发键盘、文本与当前交互窗格内的指针事件。同帧共享一次相机投影，按各自位置拾取和吸附。主按钮点击沿用工作台判定，在相应释放后交付。没有坐标事件时，静止位置可随投影或反馈重算。移动沿用可取得的修饰键状态，egui 不为移动单独提供修饰键快照。工具收到 Escape、窗口失焦或一帧内相关输入超过 256 项时，丢弃该帧并退出。文本框与弹窗的按键不交给工具。
* `Tool` 和 `PointerProvider` 的 `const COALESCE_MOVES: bool` 默认关闭。只有工具与全部绑定的提供器都在清单声明 `coalesce_moves: true`，并且收到激活回复后，桌面才允许在等待旧预览时额外暂存一个最新移动及其投影。只合并修饰键相同、有推断点且未命中手柄的连续移动。鼠标停下也会在前序回复到达后发送最新位置。按键、数字、按钮和确认按顺序接收，取消直接终止。不可替代的输入超出容量仍会中止工具。需要轨迹或累计距离时保留默认值。旧模块未声明时逐条接收，新字段要求更新宿主。[真实插件及混合版本回放](../benchmarks/results/reuse/sdk-tool-motion-1/README.md)。
* 桌面调用 `activate_tool_checked`，从激活到确认生成配方，工具与全部绑定的指针提供器在 WASM 执行检查点核实取消、权限及模块存续。结束交互会立即设置独立的取消信号，队列已满也能生效。插件不能依赖最后一次 `Cancel` 或 `Deactivate` 回调来释放宿主资源。模块初始化与不可拆分的指令仍可能延迟响应。交付命令前继续核验原会话及分发许可。[完整交互成本和中断测试](../benchmarks/results/reuse/sdk-tool-cancel-1/README.md)。
* [事件回放](../rust/formo_plugin_host/tests/tool_replay.rs)、[桌面适配](../rust/formo_workbench/src/plugin_tools.rs)和[跨入口验收](../tests/test_formo_rust_tools.py)覆盖无窗口 egui 事件、真实 WASM、工作台 HTTP 模型、CLI、MCP 与文件重开。[当前会话计时](../benchmarks/results/reuse/sdk-topology-2/README.md#工具生命周期)只覆盖插件宿主和命令规划。物理显卡、视觉样式、独立的全局拾取和捕捉服务仍需后续联调。

### 独立拾取与捕捉提供器

[测量网格](../rust/plugins/survey/src/lib.rs)是独立的 Rust 模块。它只实现 [PointerProvider](../rust/formo_plugin_api/src/provider.rs)，不需要定义任何建模命令。把编译好的 `formo_survey.wasm` 与 `formo_wall_tool.wasm` 的绝对路径同时配置在本机 `FORMO_WASM_PLUGINS`。桌面端执行 `{"plugin":"list"}`，`providers` 和 `tools` 分开列出。在当前文档显式启动工具时授权需要的候选种类。

```json
{
  "tool": "formo.tools.wall",
  "options": {"name": "绘制墙体"},
  "providers": [{
    "name": "formo.survey.grid",
    "features": ["pick", "snap"],
    "options": {"spacing_mm": 500, "origin_mm": [0, 0, 0], "degrees": 0}
  }]
}
```

* `provider_version = 1`，仅桌面工作台，访问范围 `pointer_read`。声明激活参数模式和 `pick`、`snap` 的非空子集。每次激活最多选择 4 个不同的提供器。每模块的命令与提供器合计最多 32 项，限定全名不能冲突。CLI 和 MCP 只调用最终参数明确的墙体命令，不能把提供器用作建模命令。
* 每个提供器有独立的常驻实例与指针序号。只收到当前文档、修订、路径、选定能力、选项和原始指针采样。看不到键盘内容、文档指针、工具内部状态或其他提供器的结果。每次每类最多返回 64 个带局部 ID 的世界点，坐标单位为米。宿主拒绝越权、同类重复 ID、非有限坐标和超界候选。提供器与工具共享会话燃料上限，各自接受单次调用和实例内存限制。
* [桌面投影](../rust/formo_workbench/src/viewport_plugin.rs)使用输入帧的实际矩阵和视口矩形。裁掉不可见区域后，各类独立选择距离指针小于 8 个逻辑像素的最近候选。同距离按提供器激活顺序和各自输出顺序决胜。只有宿主可以填入带提供器名称的 `custom_pick`、`custom_snap`。它们不覆盖真实的 `hit`、原始推断 `point` 或模型引用。手柄优先。墙体工具只在平面、面内或无原始位置时采用外部捕捉，保留端点和交点。
* 确认时按原修订和现有写授权生成同一份建模请求。卸载任一参与模块会使旧工具和排队中的确认失效。见[双插件回放与权限](../rust/formo_plugin_host/tests/tool_replay.rs)、[工作台、CLI 与 MCP 对照](../tests/test_formo_rust_tools.py)、[无界面实测](../benchmarks/results/reuse/sdk-pointer-1/README.md)。

### 桌面插件管理

只在原生桌面的“建模配方”窗口执行。操作范围限当前桌面宿主，在下次启动时重新读取本机配置。管理动作不写模型、不生成历史、不影响独立 CLI 和 MCP 进程。已交给引擎的事务由引擎正常完成或回滚。

| 输入 | 结果 |
|---|---|
| `{"plugin":"list"}` | 列出当前可用命令和各命令声明 |
| `{"plugin":"revoke_modeling"}` | 收回本宿主全部插件的模型写权限。可继续查询或预览。需要写权限的在途工具失效 |
| `{"plugin":"unload","id":"formo.tools"}` | 按完整插件 ID 从内存卸载模块，隐藏其全部命令并使未提交的调用失效。其他模块仍可用 |

不能用此入口加载路径或授予写权限。尚无进程内重新启用操作。卸载不会改动磁盘上的插件、文件中的几何、资源和插件记录。宿主在每次请求交给传输层时检查授权。撤权后等待提交的写请求返回 `permission`，已卸载模块的迟到请求返回 `plugin_unloaded`。桌面会取消失效工具并丢弃已排队的确认。[桌面分发与实测](../rust/formo_workbench/src/plugin_recipes.rs) · [读取中卸载](../rust/formo_plugin_host/src/extension.rs)

## 编译和执行示例

```sh
rustup target add wasm32-unknown-unknown
cargo build --locked --manifest-path rust/Cargo.toml --release -p formo
cargo build --locked --manifest-path rust/Cargo.toml --release -p formo_wall -p formo_inspector -p formo_levels -p formo_solids -p formo_wall_tool -p formo_survey -p formo_model_info --target wasm32-unknown-unknown
```

`formo.example.wall` 的 `arguments` 可带[工作平面](formo-api.md#在任意工作平面画矩形)。传入 `{"length_mm":4000,"thickness_mm":2000,"height_mm":250,"origin_mm":[2000,3000,1000],"plane":{"normal":[0,-3,4]}}` 会按局部 X、Y、Z 建一块斜板。需要改变面内长边方向时，在 `plane` 中增加 `x_hint`。Rust 侧用 `formo_plugin_api::WorkPlane`，已有 `Step::Rectangle` 构造式在原 XY 路径补 `plane: None`。旧 JSON 配方可以省略此字段。详见[跨入口测试](../tests/test_formo_model_workplane.py)。

以下示例假定使用 Cargo 默认的 `rust/target` 目录。自定义构建目录时相应调整路径。Windows 下可在 PowerShell 执行。

```powershell
# 此处使用 Cargo 开发构建。Windows 独立包从根目录使用 tools/formo-cli.exe 和 plugins/formo_wall.wasm。
$cli = 'rust/target/release/formo.exe'
$guest = 'rust/target/wasm32-unknown-unknown/release/formo_wall.wasm'
& $cli schema --plugin $guest
'{"action":"apply","arguments":{"length_mm":4000,"thickness_mm":200,"height_mm":3000}}' |
    & $cli run --plugin $guest --command formo.example.wall --output wall-plugin.fm
'{"action":"query","arguments":{"name":"Wall"}}' |
    & $cli run --open wall-plugin.fm --plugin $guest --command formo.example.inspect_named
& $cli mcp --open wall-plugin.fm --plugin $guest --allow-modeling
```

第二个插件命令 `formo.example.inspect_named` 只需 `model_read`。它用同一配方查找一个组、量测和检查几何。重名时可加 `origin_mm` 指定世界坐标系中的摆放原点，例如在[十层柱网](formo-api.md#按世界坐标查找构件)里传 `{"name":"圆柱","origin_mm":[56000,-20000,6000]}`。指定条件后仍无匹配或匹配多件时，拒绝选择。即使宿主允许写入，这个命令仍然只读。

写命令 `formo.example.place_instances` 以一件已有组件的 `source_id` 为起点，默认接收 1 至 256 个绝对坐标 `origins_mm`，也支持[紧凑清单与规则阵列](#紧凑清单与规则阵列)。下面的命令创建[三根柱子](../examples/model/shared-columns.json)，再用第三根的 ID 通过插件放置两根。后一次写入只生成一个历史项，任一新位置无效时整批不落地。

```powershell
$created = & $cli run examples/model/shared-columns.json --output columns.fm | ConvertFrom-Json
$body = @{
    action = 'apply'
    arguments = @{
        source_id = $created.events[0].changes.created[2]
        origins_mm = @(@(0,0,6000), @(4000,0,6000))
    }
}
$body | ConvertTo-Json -Depth 6 -Compress |
    & $cli run --open columns.fm --plugin $guest --command formo.example.place_instances --output placed.fm
```

在 `arguments` 中增加 `"independent": true` 时，插件为每个新摆放生成一次 `instance` 和一次 `make_unique`，共用同一次提交。每批最多 128 个独立摆放，还需满足[复制预算](formo-api.md#从共享组件分离一件)。默认继续共享定义，最多 256 个摆放。只有 `model_read` 的命令不能返回这些写步骤。

已有独立组可在 `arguments` 中指定 `"promote": true`。插件先输出同一条 [`make_component`](formo-api.md#将现有楼板重复摆放到其他楼层)，然后摆放，任一步失败都保留独立组。转换占一个步骤，逐件返回时按每批 256 步计算，最多再摆放 255 个共享实例，或 127 个独立实例。默认不转换，误传普通组会得到 `not_component`。已是组件时无需转换。

第一个示例最后一条命令以已有快照启动持续的 MCP 服务。通过 `tools/list` 查看该入口已登记的工具。调用 `formo_model` 查询版本，再以 `base`、`action`、`arguments` 调用 `formo.example.wall`。默认 MCP 只读，允许验证和预览。只有明确要写入时才启用建模。若连接工作台，将 `--open wall-plugin.fm` 改为 `--workbench` 并从已授权的本机桥取得会话配置。绑定工作台的 CLI 和 MCP 仍按各自入口校验权限。桌面界面内直接安装和打开插件面板尚未交付。

独立运行时可加 `--allow-save --output result.fm`，由[宿主保存当前版本](formo-api.md#从无界面-mcp-保存一次快照)。用插件建模后将成功回执中的 `revision` 交给 `save_document`。WASM 模块拿不到路径或保存权，打开保存权限也不会使只读插件获得建模权限。

### 紧凑清单与规则阵列

`formo.example.place_instances` 还可直接输出一条 [`place_instances`](formo-api.md#在一次事务中摆放阵列) 步骤。使用 `origins_mm` 加 `"compact":true` 时，示例插件允许 1 至 512 件。使用 `grid_mm` 时自动启用紧凑结果，最多 8,192 件。两种模式都允许 `promote`，都不接受 `independent`。使用前面生成的 `columns.fm` 和同一件源组件可这样调用。

```powershell
$grid = @{
    action = 'apply'
    arguments = @{
        source_id = $created.events[0].changes.created[2]
        grid_mm = @{ origin = @(8000,0,0); counts = @(25,20,10); spacing = @(4000,-4000,3000) }
    }
}
$grid | ConvertTo-Json -Depth 6 -Compress |
    & $cli run --open columns.fm --plugin $guest --command formo.example.place_instances --output east.fm
```

插件在 WASM 内解析和生成配方。ABI v3 宿主在调用插件前按输入模式核对数组长度。显式坐标超过 512 项或低于规定数量时返回 `limit`。进入 WASM 后真正耗尽执行预算才返回 `plugin_budget`。两种情况都不会写入文档。非规则大批量坐标可以通过 `formo_model` 的 `origins` 直接传给内核，仍须满足每批 1 MiB 和 8,192 件上限。

### 移动同一范围的组件

`formo.example.shift_instances` 让宿主在同一笔事务内筛选并移动组件，不把模型传入插件。需要 `model_read`，提交还需 `model_write` 和宿主授权。使用[十层柱网](formo-api.md#在一次事务中摆放阵列)的 `columns-grid.fm`，令 `$guest` 指向编译好的 `formo_wall.wasm`。

```powershell
$doc = '{"version":1,"action":"query","steps":[{"op":"list","limit":1}]}' |
    & $cli run --open columns-grid.fm | ConvertFrom-Json
$argsMove = @{
    source_id = $doc.results[0].items[0].id
    min_mm = @(4000, -76000, 6000)
    max_mm = @(100000, 0, 6000)
    delta_mm = @(0, 0, 250)
    expected = 500
}
@{action='apply'; arguments=$argsMove} | ConvertTo-Json -Depth 6 -Compress |
    & $cli run --open columns-grid.fm --output columns-by-plugin.fm --plugin $guest --command formo.example.shift_instances
```

`source_id` 可取同一组件定义下的任一受支持摆放，包含范围内或范围外的摆放。世界坐标上下界均包含在内。默认按摆放原点比较。预期数量不符返回 `count_mismatch`，锁定件命中时整批失败。原生结果与[直接配方](../examples/model/raise-columns.json)在相同输入下生成逐字节一致的文档。


需要按构件占用范围选取时，给上面的 `$argsMove` 加入 `bounds_relation`，可取 [`intersects`、`inside` 或 `contains`](formo-api.md#按世界包围盒选择)。以下预览选取经过 7,400 毫米水平面的 500 根柱。只读的 `formo.example.inspect_named` 也支持用 `bounds_mm` 指定相同条件。

```powershell
$argsMove.bounds_relation = 'intersects'
$argsMove.min_mm = @(3000, -77000, 7400)
$argsMove.max_mm = @(101000, 1000, 7400)
@{action='preview'; arguments=$argsMove} | ConvertTo-Json -Depth 6 -Compress |
    & $cli run --open columns-grid.fm --plugin $guest --command formo.example.shift_instances
```

### 绕指定方向旋转一组构件

`formo.example.rotate_instances` 按[三维旋转](formo-api.md#绕任意方向旋转)规则执行一个 `edit_objects`。支持 `targets` 列表或带确切计数的筛选。下面用原示例中的柱网及插件，预览第三层 500 件绕 X 轴转 90°。提交时换为 `apply` 并指定新的输出文件名。没有 `pivot_mm` 时每件保留自身原点。

原生工作台、CLI 和原生 MCP 的 `degrees` 都可传正负小数。以 [斜向摆放](../examples/model/oblique-placement.json)为例，传入 `{"axis":"z","degrees":37.125,"pivot_mm":[0,0,0]}` 和对应的 `targets`。已有 `frame` 使用双精度行向量，包含镜像。插件按当前版本重新编译，按 `MeshInstance::world_point` 投影。原生的方向读取、附着尺寸、预览、撤销和整批回滚有[跨入口对照](../tests/test_formo_model_rotation.py)。过渡绑定服务仍限绕坐标轴的直角倍数。

`formo_plugin_api::RotationAxis` 可用 `Coordinate(Axis::Z)` 或 `Direction([dx, dy, dz])`。例如 `{"axis":[0,-1,1.7320508075688772],"degrees":37.125,"pivot_mm":[2000,866.0254037844386,500]}` 加上 `targets` 可沿倾斜板的法向转动。向量表示世界方向，长度无关。零向量导致整批回滚。原有字符串轴载荷仍有效。

```powershell
$turn = @{
    targets = @{
        filter = @{ origin = @{ min = @(4000,-76000,6000); max = @(100000,0,6000) } }
        expected = 500
    }
    axis = 'x'
    degrees = 90
    pivot_mm = @(1000,-2000,3000)
}
@{action='preview'; arguments=$turn} | ConvertTo-Json -Depth 10 -Compress |
    & $cli run --open columns-grid.fm --plugin $guest --command formo.example.rotate_instances
```

### 缩放一个独立对象

`formo.example.scale` 从工作台、CLI 或原生 MCP 接收 `target`、`factors` 和 `anchor`，只生成一个 [`scale` 步骤](formo-api.md#按局部坐标缩放)。插件沿用文档的读写授权，不能绕开共享、锁定和精度检查。下面使用包内的斜板。实际写入使用 `apply`，CLI 指定新的输出文件，MCP 带上观测到的当前 `base`。

```powershell
$sheet = 'inclined-profile.fm'
$list = '{"version":1,"action":"query","unit":"mm","steps":[{"op":"list"}]}' |
    & $cli run --open $sheet | ConvertFrom-Json
$argsScale = @{target=@{id=$list.results[0].items[0].id}; factors=@(1.25,1.5,2); anchor=@(1,0,0.5)}
@{action='preview'; arguments=$argsScale} | ConvertTo-Json -Depth 8 -Compress |
    & $cli run --open $sheet --plugin $guest --command formo.example.scale
```

### 镜像一组摆放

`formo.example.mirror_instances` 使用 [`edit_objects` 的 `targets`](formo-api.md#编辑一组构件) 和 `axis`（`x`、`y` 或 `z`），`at_mm` 可选。与移动命令相同，预览可只读，提交需要模型写权限。下面直接从[镜像配方](../examples/model/mirror-columns.json)取得范围和预期数量。使用上面的 `$guest` 与 `columns-grid.fm`。

```powershell
$batch = Get-Content -Raw -Encoding utf8 examples/model/mirror-columns.json | ConvertFrom-Json
$reflect = @{targets=$batch.steps[0].targets; axis='x'; at_mm=1000}
@{action='apply'; arguments=$reflect} | ConvertTo-Json -Depth 12 -Compress |
    & $cli run --open columns-grid.fm --output columns-reflected-guest.fm --plugin $guest --command formo.example.mirror_instances
```

### 更新一批纯色材质

`formo.example.recolor` 接受 1 至 64 条 `{name, rgb}`。它声明模型读写和资源写权限，提交仍受入口和会话授权限制。各项由 [Rust 材质命令](formo-api.md#改变全模型的同名材质) 统一处理。此例使用建模接口开头由 `wall.json` 生成、已含“砖红”的文件。

```powershell
$colors = @{ colors = @(@{ name = '砖红'; rgb = @(141,58,42) }) }
@{ action = 'apply'; arguments = $colors } | ConvertTo-Json -Depth 6 -Compress |
    & $cli run --open wall.fm --output palette.fm --plugin $guest --command formo.example.recolor
```

### 一次拉伸多个轮廓

`formo.example.extrude_profiles` 需要 `model_read` 与 `model_write`，输入 1 至 64 个互不相同的稳定 ID 和统一的毫米高度。插件为每个目标依次提交 `extrude`、`measure` 和 `inspect`。宿主统一校验[轮廓、分段预算和事务](formo-api.md#接着编辑已有轮廓)，任何一步失败都不写入。示例沿用前面的 `$cli`、`$guest` 与全新的输出路径。

```powershell
$profile = & $cli run examples/model/slab-profile.json --output base.fm | ConvertFrom-Json
$body = @{ action = "apply"; arguments = @{
    ids = @($profile.events[0].changes.created[0]); height_mm = 250
} }
$body | ConvertTo-Json -Depth 6 -Compress |
    & $cli run --open base.fm --plugin $guest --command formo.example.extrude_profiles --output raised.fm
```

MCP 使用当前会话的 `base`。桌面使用相同的命令名和参数并携带当前显示版本。只读入口可验证或预览，提交仍需宿主明确授权。

需要向轮廓背面拉伸时，在 `arguments` 加 `"reverse": true`，仍用正数 `height_mm`。原生宿主和桌面 P 工具使用同一套[方向与涂装规则](formo-api.md#方向和局部涂装)。见[双面纯色实例](../tests/test_formo_model_pull_direction.py)。带色线组可同时设置 `fill_first` 和 `reverse`，成面和反向拉伸合计一笔历史。省略 `reverse` 的既有 JSON 默认为正向，直接构造 Rust 枚举的插件重新编译时请使用 `Step::Extrude { target, height, reverse: false }` 或显式选用反向。

若所有目标都是[普通闭合线组](formo-api.md#线框成面)，在 `arguments` 中加 `"fill_first": true`。插件先对每组调用 `fill_profile`，再拉伸、量测和检查。即使只有最后一组未闭合，整批也会回滚。成功后只需撤销一次。省略该选项时目标应已成面。

### 用轮廓生成周边墙

随包的 `formo_wall.wasm` 导出 `formo.example.perimeter_walls`。在工作台、CLI、MCP 分别授权模型读写。插件通过公开 SDK 组装建面、偏移、区域推拉和量测检查五个步骤，不直接访问文档。工作台先[加载模块](standalone-plugins.txt)，再运行下列预览。

```json
{"plugin":"formo.example.perimeter_walls","action":"preview","arguments":{"vertices_mm":[[0,0],[8000,0],[8000,3000],[5000,3000],[5000,6000],[0,6000]],"offset_mm":200,"height_mm":3000}}
```

角点以局部 XY 毫米计，给 3 至 256 个点，不重复首点。可用 `origin_mm` 指定摆放原点和 `name` 指定名称。`offset_mm` 正值在内侧建墙，负值在外侧。默认保留中心地面。插件只对这批新建的两个面使用临时序号。正式写入改为 `apply`，遵守当前入口的版本和权限要求。整件有三面共边。适用范围见[建模契约](formo-api.md#偏移和区域推拉)。

### 参数化山墙

同一个 [Rust 模块](../rust/plugins/wall/src/lib.rs)提供 `formo.example.gable_wall`。插件计算檐口和脊点，一次提交五点线组、闭合、沿背面推拉、量测及检查。宿主负责几何校验、权限和原子提交。以毫米输入时，墙沿局部 X 延伸，正面朝 −Y，厚度沿 +Y。檐高与脊高都从底边起算。`ridge_x_mm` 可在底边两端之间指定屋脊水平位置，默认居中。

```json
{"plugin":"formo.example.gable_wall","action":"preview","arguments":{"origin_mm":[0,10000,0],"length_mm":8000,"thickness_mm":200,"eaves_mm":3000,"ridge_mm":4600,"name":"入口山墙"}}
```

工作台配方使用上面的对象。CLI 和 MCP 以插件名选择命令，传 `action` 与 `arguments`，写入打开的文档时提供当前修订。示例应得到 6.08 m³ 的封闭实体。与[逐段构建](../examples/model/drawn-gable.json)核对原始点、边、面。各自保留真实的建模历史。见[插件测试](../tests/test_formo_model_draw_path.py)。

### 用世界坐标定位洞边

[formo.solid.resize_opening](../rust/plugins/solids/src/opening.rs) 在工作台、CLI 和 MCP 复用[同一移边操作](formo-api.md#在实体侧面分区和开窗)。传 `handle`、世界毫米坐标 `point_mm`、有符号的 `distance_mm`，组件另传 `scope`。先用 `read_meshes` 读取目标的 `instances[].handle`。使用 [free-window.json](../examples/model/free-window.json) 完整执行后的样板，可在 `[2900,0,1650]` 处将右边移动 `-100`，净宽从 1500 变为 1400 mm。

[formo.solid.move_partition](../rust/plugins/solids/src/opening.rs) 接收同样的四个字段，编辑的是[共面分界](formo-api.md#沿支承移动共面分界)。用 `read_meshes` 返回的当前 `handle` 和世界毫米坐标取边，`distance_mm` 的正方向按分界在局部支承平面内的垂线确定。组件才需选择编辑 `scope`。宿主先核对版本，在同一次读取里捕捉边并排除 0.1 mm 内的角点。`query` 只返回 `source_revision`、`hit`，`preview` 才验证整条分界和支承，`apply` 提交一笔。工作台、CLI 和原生 MCP 都要有相应入口和读写授权。

在 [inclined-grid.fm](../examples/model/inclined-grid.json) 的中格右边用 `point_mm=[2500,1500,750]`、`distance_mm=350`。重读句柄后再从 `[2000,1000,500]` 移 `223.6068`。两次均沿边内取点，保留四向交点和尺寸。[入口对照](../tests/test_formo_model_seam.py)还包括过期、权限、预览、撤销重做和重开。

[双窗](../examples/model/two-windows.json)完成后，用最新句柄在 `[1000,200,1650]` 点左窗背侧的右竖边，`distance_mm` 为 `100`，左窗净宽为 900 mm，右窗仍宽 1500 mm。输入 `400` 将碰到相邻洞边，`preview` 和 `apply` 都拒绝。成功改宽后须重新获取句柄。

[同一墙圈上的窗和落地门](formo-api.md#矩形接合已有边界)也使用这一命令。在 `connected-room.fm` 中更新当前句柄后，选 `[7800,2200,1200]`，传 `distance_mm=-50`，从内侧将门净宽改为 950 mm。清除旧的捕捉结果，撤销或重开后重新取得引用。[跨入口验证](../tests/test_formo_model_connected.py)同时核对门窗标注、权限、版本冲突、共享定义与单件编辑。插件只改命中的洞边，绘制和推拉使用共用建模接口。前后墙脚分段不同时也要按当前拓扑取边。拾取分点不授予跨对象编辑权。移边不会越过地面固定分点。示例核对了地面 300 mm 的分段标注在修改门窗、撤销重做和保存重开之后仍指向原顶点。

[窗与壁龛](../examples/model/window-niche.json)中右窗已贯通，可以改宽。左侧未贯通时，其口沿不能作为贯通洞边移动。用 `edit_topology` 中的 [`pull_face`](formo-api.md#在实体侧面分区和开窗) 从当前内面续推。先读当前拓扑，重开或提交后刷新句柄与面引用。

插件一次申请两项 `snap_points` 查询，定位指定摆放的一条原始边，同时检查附近顶点。命中距边须小于 0.05 mm，取点离顶点应超过 0.1 mm。跳过隐藏内容。无需向插件发送整张网格。此处传入世界位置并限定目标，不替用户从视图中判断遮挡。

[斜板孔环](formo-api.md#沿邻边调整贯通孔)与正交窗使用同一命令。两孔打通后，取 `point_mm: [1100,400,450]`，`distance_mm: 190.06578`。两端沿各自的邻边滑动，背面对应边同步。再用当前句柄在 `[3100,1800,1150]` 移动 L 形孔的另一条边 200 mm。做单件或共享定义编辑时按 `scope` 分别授权。参见[斜面、镜像、标注和撤销](../tests/test_formo_model_slide.py)。

- `query` 只返回 `source_revision` 和 `hit`（边序号和沿边参数），不证明这是可移动的洞边。读权限足以定位和预览。
- `preview` 校验两圈和移动后的几何。提交需要当前入口获准写入、当前文档版本和一致的句柄。先检查句柄，过期时即使原位置已经没有边也返回 `conflict`。当前句柄未命中、靠近端点或容差内还有别的原始边时返回 `snap`。锐角附近需要同时检查端点距离与 `multiple_edges`。
- `apply` 成功只更新原对象一次。桌面、CLI、MCP、撤销重做与 FM 对照见[宿主测试](../rust/formo_workbench/src/plugin_native_tests.rs)和[跨入口测试](../tests/test_formo_model_free_window.py)。

### 按世界坐标分割已有面

[formo.solid.divide](../rust/plugins/solids/src/divide.rs) 属于 `formo_solids.wasm`。参数为当前摆放的完整 `handle`、该快照中的 `face`、世界毫米坐标 `points_mm` 两点，组件另传 `scope`。例如对随包 `painted-profile.fm` 的首个组使用面 0 和 `[[3500,-2000,3000],[3500,4000,3000]]`。通过 `read_meshes` 获取 `instances[].handle`，不能仅传对象 ID。

插件通过 `BoundaryPair::world_steps` 在同一批中查询两点、候选顶点与摆放，用 [BoundaryPair](../rust/formo_api/src/topology/division.rs) 检查原始命中、共同句柄和小于 0.05 mm 的距离。`from_world_snaps` 按局部坐标的存储精度复核世界毫米输入。只有误差小于 1 微米、与存储位置吻合且邻接证实原边连接该顶点时，才把边内命中校正到原顶点。第二批用 `adjacency` 读取这两处原顶点或原边的邻接。`resolve` 只接受目标面外环。若顶点先命中孤边或其他面，使用该顶点在指定环中的出边，按存储方向返回参数 0 或 1，不修改孤边。两次只读都绑定同一修订，无需读取整张网格。调用 `query` 只返回 `source_revision` 和 `ends`，不证明连线合法。使用 `preview` 核验[真实分割](formo-api.md#按外边位置分割面)，提交还需模型写权限和版本检查。写入成功只产生一条历史。捕捉失效时重新选择，不把旧面序号套在新网格上。

对随包的 [join-wires.fm 源配方](../examples/model/join-wires.json)，选择斜面并传入 `points_mm=[[2000,0,0],[2000,3000,1500]]` 和 `join_crossings=true`。若省略接合选项，预览和写入都会拒绝穿过孤边。开启后，插件仍只发出一个 `edit_topology` 步骤。内核统一执行[接合、来源追踪与失败回滚](formo-api.md#按外边位置分割面)。

**已有分区。** 选 [span-panels.fm 的源配方](../examples/model/span-panels.json)对应的对象。按从左到右的次序用 `cast_rays` 核对三处原面，用 `read_meshes` 或带句柄的查询取当前摆放。这里 `points_mm=[[0,1500,750],[6000,1500,750]]`。取第一个面为 `face`，把后续面按顺序传入可选字段 `across`，最多 63 个，倒画时颠倒整个路径和两端。对于原样本，正向为 `face=0`、`across=[1,2]`。只传首面仍走单面分割。

`BoundaryPair::stroke` 复用两次按需读取，从首尾面的外环取得原边。查询只返回位置，验证整条线用 `preview`。相邻面、遮挡以外的几何条件和整笔回滚由[跨分区操作](formo-api.md#跨已有分区画直线)统一负责。插件无需下载网格或按内部编号拼多次提交。工作台在提交前还会按当前视图检查遮挡。

经过已有交点时，`across` 不包括仅在交点相接的旁边两格。用 [inclined-grid.fm 对应的板](../examples/model/inclined-grid.json)复验，在 `[625,500]`、`[1875,1500]`、`[3750,3000]` 上方 4,000 mm 标高向下取三个原面，依次传入 `face` 和 `across`。传 `points_mm=[[0,0,0],[5000,4000,2000]]`。提交后重新查询，选择 `[2100,1300]` 上方射线的首个命中，用 P 对应的 `formo.solid.pull` 上拉 223.6068 mm。[正反向对照](../tests/test_formo_model_junction.py)同时检查原接点标注和批内失败。

### 联动编辑和闭合边线成面

[Solids 示例](../rust/plugins/solids/src/lib.rs)公开两条带 `handle` 的配方命令，均声明 `model_read` 与 `model_write` 能力，入口为工作台、CLI 和 MCP。先用 `read_meshes` 取得实例句柄及其定义的原始下标。独立组省略 `scope`，组件须指定单件或已核实的共享定义范围。保留本次观察的文档修订用于提交，重新拾取或编辑后刷新句柄。

| 命令 | 其余参数及语义 |
| --- | --- |
| `formo.solid.move_element` | `element` 含 `kind` 和 `index`，`delta_mm` 是三轴局部毫米位移。允许 `vertex`、`edge`、`face`。[原邻接和扫掠约束](formo-api.md#联动移动点边面)由内核检查 |
| `formo.solid.fill_loops` | 可传 `eye_mm` 指定局部观察点。[已有闭环](formo-api.md#闭合边线成面)在原对象上形成一个可推拉面。保留孔与边序。普通 XY 线组也可使用已有的 `formo.solid.fill` 批量诊断和成面 |

两条命令均返回原生 `topology_changed` 结果。只有成功提交更新句柄和正式事件。插件不能绕过图层、范围、版本或编辑历史校验。见[逐步重开对照](../tests/test_formo_model_linked.py)。

### 按世界坐标画闭合轮廓

[formo.solid.inset](../rust/plugins/solids/src/inset.rs) 接收相同类型的 `handle`、`face` 和可选 `scope`。传世界毫米坐标 `points_mm`，末尾不重复起点。一次设置了 `with_placement=true` 的 `adjacency` 按当前句柄读取目标面的环及 `placement`，将所有点换算到定义空间，支持父级平移和镜像。使用 `query` 获取修订、输入角点数和原面环数。使用 `preview` 验证实际[分区](formo-api.md#面内闭合分区)与 `join_crossings`，写入要求当前修订和建模权限。单件独立与共享定义的影响范围遵循同一组件规则。参见[嵌套摆放、尺寸和重开测试](../tests/test_formo_model_profile_loop.py)。

### 从射线选面并推拉

[formo.solid.pull](../rust/plugins/solids/src/pull.rs) 接收当前摆放 `handle`、`ray_mm`、距离来源和可选的 `keep_base`、`scope`。在已选摆放内沿世界射线取最近的原面，检查相邻命中和离原始边的距离。指定有符号 `distance_mm` 时，首次读取限两条射线命中，第二次在一批内检查边界和取得 `axis_only` 方向。正值沿世界运动轴 `axis`，不根据视点换号。射线未命中返回 `miss`，命中深度几乎相同或离边界不超过 0.1 mm 时返回 `ambiguous`。查询返回修订、局部面号、世界命中点（米）、命中法线 `normal` 和 `axis`。预览和写入走[区域推拉](formo-api.md#偏移和区域推拉)。这是几何查询，隐藏的前片也可成为最近命中。该面尝试写入时返回 `hidden`，不会退到后面一片。真实桌面使用可见拾取。另一个对象的遮挡要由视口或调用方的全场景拾取先判定。

要贯通时，用 `through: true` 代替 `distance_mm`，同时关闭 `keep_base`。同传距离、同时保留底面或缺少两种距离来源均拒绝。第二次读取把边界检查和 [`pull_target`](formo-api.md#推到连通的对面) 合并。没有可验证的目标时返回 `pull_target`，查询成功在 `plugin.data.stop` 给出对面与米制余量。更新时使用同一个 `pull_face`。射线穿过刚开的洞时，旧句柄先返回 `conflict`，当前句柄没有命中才是 `miss`。每次更改后按新修订重取射线和完整句柄。

[分区推拉](formo-api.md#从已有分割边推拉一个面)同样使用 `formo.solid.pull`。对[九格斜面](../examples/model/inclined-grid.json)，用世界毫米射线 `{"origin":[1875,1500,4000],"direction":[0,0,-1]}` 取中心，在本次句柄上提交 `distance_mm: 223.6068`。重开后重新读句柄和射线，再提交 `distance_mm: -111.8034`。两次结果均为一个对象、20 点、32 边、13 面。不得把邻格当作贯通的目标。申请 `through` 时仍需明确的连通背面。

[相邻分区共墙](formo-api.md#相邻分区共用侧壁)仍使用这个命令。在原九格先沿上述射线抬高中心 `447.2136` mm，再从 `[3750,1500,4000]` 向下取右侧，抬高 `223.6068` mm。每次读取当前句柄。第二笔会拆原共墙和两条棱。[跨入口测试](../tests/test_formo_model_terrace.py)对照双面涂装、边材质、尺寸、镜像单件和共享定义，分别重开两个顶面再调整。插件只提交所选面、距离和编辑范围。内核负责共墙识别与保真，旧引用有多个候选时需要重新选择。

把第一笔也设为 `223.6068` mm 可[接平](rust-stage-review.md#相邻分区等高连接)。复用原顶边时，两格仍可分别拾取。分开后，顶边引用继续指向静止一侧。若需要移动后新生成的那条边，用本次提交的新句柄和几何重新查询。[插件对照](../tests/test_formo_model_level.py)覆盖两侧分别调高或调低、越权与过期写入、预览、历史和逐字节存档。

[连续多格](../tests/test_formo_model_row.py)沿用相同输入。中排左、右、中心格的竖直向下射线从 `[625,1500,4000]`、`[3750,1500,4000]`、`[1875,1500,4000]` mm 出发。每笔刷新句柄，各输入 `223.6068` mm。第三笔复用两条原顶边。重开后选中间格输入 `-55.9017` mm，两条共墙同时分段。两条接缝发生的拆分都在同一笔历史和同一个事件内。

[共角分区](formo-api.md#多条接缝共用角点)同样用 `formo.solid.pull`。在未编辑的斜板上向下取上中、左中和中心格。射线原点依次为 `[1875,3000,4000]`、`[625,1500,4000]` 和 `[1875,1500,4000]` mm。每笔读取当前修订与句柄，分别输入 447.2136、223.6068、335.4102 mm。共用棱上的各段可能同时属于多张面，不能按两个相邻面截断。向下移动等高分区时，静止侧保留原顶点和尺寸。[对照用例](../tests/test_formo_model_corner.py)覆盖连续拆分、涂装和同一栋建筑的局部推拉。

**按邻格接平。** [`formo.solid.pull`](../rust/plugins/solids/src/pull.rs) 在 `handle` 和 `ray_mm` 之外，要求 `distance_mm`、`level_face`、`through: true` 三选一。`keep_base: true` 仅能和距离配合。`level_face` 是[当前句柄下相邻高度](formo-api.md#接平和交换高低)的原面编号，不能跨修订复用。插件经宿主查询得到 `level` 的面和带符号的米数。用 `query` 只读确认参照，再按入口权限预览或提交。不能把射线上的另一个对象当作接平目标。[实测](../tests/test_formo_model_relevel.py)含过期句柄、权限、双面涂装、失效引用、标注和历史。

[侧壁续推](formo-api.md#沿现有侧壁继续推拉)沿用本命令。对同一个 L 形用 `distance_mm: -100`、`distance_mm: 40` 和 `through: true` 分三次调用。每次从当时可见的底面内取点，按世界坐标重新发射射线。侧壁和动点保留身份。最后一步底面引用失效。绘制预览应使用 `axis`，镜像后仍以当前摆放的世界方向为准。

在 [sloped-through.json](../examples/model/sloped-through.json) 生成的文件中，第一处用 `ray_mm` 取 `{"origin":[1000,900,4500],"direction":[0,0,-1]}`，第二处改为 `[2500,1800,4500]`。参见[跨进程和镜像组件验证](../tests/test_formo_model_punch.py)。

### 批量调整已有构件的高度

`formo.example.set_heights` 需要 `model_read` 和 `model_write`。传 1 至 64 个互不重复的独立组 ID 与以毫米表示的绝对高度。宿主对每个对象依次执行 [`set_height`](formo-api.md#改变已有构件的高度)、`measure` 和 `inspect`，遵守同一批次的几何和分析预算。任何一件不合格都不会改动模型。

```powershell
$slab = & $cli run examples/model/resize-height.json --output slab-before.fm | ConvertFrom-Json
$ids = @($slab.events[0].changes.created[0])
@{ action = "apply"; arguments = @{ ids = $ids; height_mm = 450 } } |
    ConvertTo-Json -Depth 6 -Compress |
    & $cli run --open slab-before.fm --output slab-after.fm --plugin $guest --command formo.example.set_heights
```

原生 MCP 和绑定工作台使用同一个插件名与参数，提交时须带当前 `base`。可先使用 `action` 为 `preview` 的请求比较体积和包围盒。保存副本时使用提交后的版本。

### 调整完整组件定义

`formo.example.set_component_height` 需要 `model_read` 和 `model_write`。以任一摆放的稳定 ID 指定定义，`expected` 包含原件。整个组件的所有摆放都必须允许编辑。高度用毫米。可先预览，再带同一版本改为 `apply`。命令只生成一个 [`set_component_height` 步骤](formo-api.md#改变整个组件定义的高度)。

```json
{"action":"preview","base":"<当前版本>","arguments":{"source_id":"<摆放 ID>","expected":3,"height_mm":3250}}
```

需要拆分单件再改高时，将 `make_unique` 和 `set_component_height` 放入同一个 `formo_model` 批次。参见[三根柱配方](../examples/model/component-height.json)。

### 显示或锁定摆放

`formo.example.object_state` 在工作台、CLI 和 MCP 注册。插件请求 `model_read` 与 `model_write`，生成一条 [`edit_objects` 命令](formo-api.md#隐藏与锁定单个摆放)。`operation` 可选 `hide`、`show`、`lock`、`unlock`。沿用显式 ID 列表或带计数的筛选，范围坐标用毫米。用上例的插件和[示例文件](formo-api.md#隐藏与锁定单个摆放)预览解锁第三件。

```powershell
'{"action":"preview","arguments":{"operation":"unlock","targets":{"filter":{"locked":true},"expected":1}}}' |
    & $cli run --open review.fm --plugin $guest --command formo.example.object_state
```

### 保存楼层表和楼板

[楼层插件](../rust/plugins/levels/src/lib.rs)的 `formo.levels.place` 在一个事务里按绝对标高摆放同一个组件，并保存本次楼层表。需要 1 至 128 个按标高严格递增的楼层。`anchor_mm` 省略时为 [0, 0]。重复执行会新增摆放并替换同一版本的楼层表。已有未版本化楼层表须先经显式升级。以下 PowerShell 示例使用仓库根目录和前面的 `$cli`，请使用空闲的输出文件名。

```powershell
$levels = 'rust/target/wasm32-unknown-unknown/release/formo_levels.wasm'
$OutputEncoding = [Text.UTF8Encoding]::new($false)
$seed = & $cli run examples/model/level-source.json --output level-source.fm | ConvertFrom-Json
if (!$seed.ok) { throw '无法新建楼板' }
$plan = @{
    action = 'preview'
    arguments = @{
        source_id = $seed.events[0].changes.created[0]
        anchor_mm = @(1000, 2000)
        levels = @(
            @{ name = '二层'; elevation_mm = 3000 }
            @{ name = '三层'; elevation_mm = 6100 }
        )
    }
}
$flags = @('run', '--open', 'level-source.fm', '--plugin', $levels, '--command', 'formo.levels.place')
$preview = $plan | ConvertTo-Json -Depth 8 -Compress | & $cli @flags | ConvertFrom-Json
if (!$preview.ok) { throw '楼层预览失败' }
$plan.action = 'apply'
$plan | ConvertTo-Json -Depth 8 -Compress | & $cli @flags --output levels.fm
'{"action":"query","arguments":{}}' |
    & $cli run --open levels.fm --plugin $levels --command formo.levels.read
```

预览不落盘。提交事件包含两个新 ID 和一个 `document_data` 名称。只读命令 `formo.levels.read` 将表返回给调用者，源楼板和两层摆放共享同一份网格。没有记录时返回空值。多插件加载时再增加一个 `--plugin $levels`。

### 升级旧楼层表

`formo.levels.upgrade` 与 `formo.levels.place` 都是查询扩展。先用 `get_document_data` 读回本命名空间的表，由[插件](../rust/plugins/levels/src/schedule.rs)解释业务字段，最后通过[版本化记录](formo-api.md#版本化记录与依赖)核对数据版本和楼板来源。表的模式版本是 1。原始数据内的整数、浮点数和省略的默认字段随升级保留。升级只给已有表补上受检的版本和引用，不摆放新对象。

1. 在桌面“建模配方”里运行 `{"plugin":"formo.levels.upgrade","action":"query","arguments":{}}` 查询表的来源、版本和层数。`from` 为 0 表示旧表。查询只检查表结构，预览时再核验对象是否存在。
2. 将 `action` 改为 `preview`。检查预览成功后以同一文档修订执行 `apply`。CLI 在单个私有副本上可用 `--command formo.levels.upgrade`，按需指定新输出路径。MCP 持续会话须提供本次读到的 `base`。
3. 数据过新、损坏、来源不存在或缺少写入授权时，保留原文档。重复升级返回 `schema_current`，不增加历史。安装、重新启用和打开文件都不会自动执行迁移。缺少插件时，普通对象仍可编辑，未加载的插件记录和资源继续随文件保存。

[跨入口实测](../benchmarks/results/reuse/sdk-records-1/README.md) · [权限与恢复](../tests/test_formo_record_versions.py)

### 按标高生成整栋

`formo.levels.assembly` 接收组件 `source_id`、楼栋 `name`、可选的世界原点 `origin_mm`、1 至 128 个标高递增的 `levels` 和一份重复使用的 `grid`。标高相对楼栋，阵列原点相对楼层，输入长度均为毫米。插件请求模型读写权限，生成 [`place_assembly`](formo-api.md#从组件创建嵌套组)、`measure` 和 `list_children` 三步。返回根、整栋量测和前 50 层，原楼层表保持原样。

沿用上例中的源楼板和插件，一层三块楼板，两层共六块，另保留顶层源件。

```powershell
$building = @{
    action = 'apply'
    arguments = @{
        name = '乙座'
        source_id = $seed.events[0].changes.created[0]
        levels = $plan.arguments.levels
        grid = @{
            counts = @(3, 1, 1)
            spacing = @(6000, 0, 0)
        }
    }
}
$building | ConvertTo-Json -Depth 10 -Compress |
    & $cli run --open level-source.fm --plugin $levels --command formo.levels.assembly --output building-levels.fm
```

### 绘制楼层轴线

`formo.levels.grid_lines` 接受以毫米表示的 `x_mm` 和 `y_mm`。每个方向给出 2 至 512 个严格递增的局部轴线位置。可选 `name` 和 `origin_mm`。插件只需模型读写权限，将整组轴线交给 [`linework`](formo-api.md#自由边与三维折线) 后量测。四个角共用端点，中间交叉处不拆线。返回一个可编辑组和一次量测，整个轴网可单步撤销。示例有 7 条边、10 个顶点。预览时将 `action` 改成 `preview` 并省略输出路径。

```powershell
& $cli run examples/model/grid-lines.json --plugin $levels --command formo.levels.grid_lines --output axes.fm
```

### 锁定已审核的楼层

`formo.levels.lock_layers` 读取 1 至 64 个图层名，逐个提交给同一份 [Rust 图层事务](formo-api.md#保护图层和批量复核)。插件请求模型读写及资源写权限。它不设置可见性，不解锁，不读取或修改楼层表。最后返回前 64 个图层和总数，另可用 `layers` 翻页。任一图层缺失时没有部分修改。

```powershell
& $cli run examples/model/layers.json --output review-input.fm
'{"action":"apply","arguments":{"names":["\u4e00\u5c42","\u5f85\u590d\u6838"]}}' |
    & $cli run --open review-input.fm --plugin $levels --command formo.levels.lock_layers --output review-locked.fm
```

这个输出和[直接配方](../examples/model/lock-layers.json)作用在同一输入文件上的输出逐字节一致。MCP 中需提供当前文档的 `base` 并获得该入口写权限。用同一授权会话的 `formo_model` 执行一次 `undo` 可还原涉及的所有图层。

### 导入和导出标准层资源

用[资源配方](../examples/model/level-bundle.json)创建 `.iglib`，然后让楼层插件把它安装到新的 FORMO 文档。插件收发字节，文件路径由 CLI 指定。变更可与其他建模步骤一起撤销。使用新的输出文件名。

```powershell
$levels = 'rust/target/wasm32-unknown-unknown/release/formo_levels.wasm'
$created = & $cli run examples/model/level-bundle.json --output floor.iglib | ConvertFrom-Json
$package = $created.results[-1]
@{ action = 'apply'; arguments = @{ data_base64 = $package.data_base64 } } |
    ConvertTo-Json -Depth 6 -Compress |
    & $cli run --plugin $levels --command formo.levels.import_bundle --output library.fm
@{ action = 'query'; arguments = @{ root = $package.root } } |
    ConvertTo-Json -Depth 6 -Compress |
    & $cli run --open library.fm --plugin $levels --command formo.levels.export_bundle --output copy.iglib
```

导入需要 `model_read`、`model_write`、`document_data` 和 `resource_write`，可选 `conflict` 只支持 [三种策略](formo-api.md#插件资源库与资源包)。导出需要 `model_read`、`document_data`。宿主把可访问的库限定在 `formo.levels`，该插件原有的楼层表单独保存。插件不会自动将载荷解释为几何或创建楼层。MCP 和桌面也可按相同命令调用，持续会话写入须提交当前 `base`。

## 按命令读取参数

用 `formo schema --plugin path.wasm --command id.name` 可单独查看一个 CLI 命令的参数、声明的能力和开放入口。MCP 在启动时加 `--compact`，再向 `formo_describe` 传 `{"command":"id.name"}` 查看当前入口的完整定义。[用法与权限](formo-api.md#按需查询操作与插件参数)包含可运行的例子。精简目录保留名称、说明、ABI、权限和允许的动作，具体 `arguments` 以单项查询为准。插件不能自行放宽宿主的写入或保存限制。

## 多插件会话

CLI、MCP 和桌面端复用 [formo_plugin_host](../rust/formo_plugin_host/src/lib.rs)。每个模块返回一份清单与命令配方，无法持有活动文档。编辑、检查和撤销重做都由原来的文档执行器处理。下例从已有的 `wall-plugin.fm` 读取墙体 ID，并在同一进程注册建模与检查两个插件。

```powershell
$check = 'rust/target/wasm32-unknown-unknown/release/formo_inspector.wasm'
$plugins = @('--plugin', $guest, '--plugin', $check)
& $cli schema @plugins
$objects = '{"version":1,"action":"query","steps":[{"op":"list"}]}' |
    & $cli run --open wall-plugin.fm | ConvertFrom-Json
$wallId = $objects.results[0].items[0].id
@{
    action = 'query'
    arguments = @{ ids = @($wallId); include_bounds = $true }
} | ConvertTo-Json -Depth 6 -Compress |
    & $cli run --open wall-plugin.fm @plugins --command formo.inspect.solids
@{
    action = 'query'
    arguments = @{
        targets = @(@{ id = $wallId })
        rays = @(@{ origin = @(1500, 50, 4000); direction = @(0, 0, -1) })
    }
} | ConvertTo-Json -Depth 8 -Compress |
    & $cli run --open wall-plugin.fm @plugins --command formo.inspect.rays
& $cli mcp --open wall-plugin.fm @plugins
```

`run` 执行一次。`stdio --command formo.inspect.solids` 将命令固定到该进程，后续每行传一个参数对象。MCP 通过 `tools/list` 查看当前入口开放的命令和模式，通过 `tools/call` 指定命令。三个入口独立授权，桌面环境变量不会替 CLI 或 MCP 加载模块或授权。

[检查插件](../rust/plugins/inspector/src/lib.rs)声明只读权限，覆盖实体检查中的一部分诊断。

| 命令 | 参数与结果 |
|---|---|
| `formo.inspect.children` | 传顶层 `id`，可选子件 ID 路径 `path`、`offset` 和 `limit`。按摆放顺序[查询下一层的属性及坐标](formo-api.md#读取嵌套组和世界坐标)。例如对双层示例传 `{"id":"0100000000000001","path":["0200000000000002"]}`。仅需 `model_read` |
| `formo.inspect.totals` | 传 `targets` [汇总选中构件](formo-api.md#汇总选中构件)，可按含 ID 或[叶件地址](formo-api.md#按路径检查楼层和子件)的列表、或带 `expected` 的顶层筛选条件选择 1 至 8,192 件，筛选坐标用毫米。也可改传 `assembly` 指定一座楼或一个楼层，例如 `{"assembly":{"id":"0100000000000001"}}`。[整组汇总](formo-api.md#汇总整栋或单层)会计入容器自有网格。两种参数互斥。体积不完整时返回 `null`。仅需 `model_read` |
| `formo.inspect.snap` | 以 `targets`、毫米制 `points` 和 `tolerance` [批量捕捉](formo-api.md#捕捉原始边和顶点)。可选 `feature` 和 `include_hidden`。返回米制位置、距离、边与可选顶点编号。仅需 `model_read` |
| `formo.inspect.trace` | 提供 `targets`、`rays`、可选 `limit` 和 `with_handles`，按距离列出[所有原面命中](formo-api.md#多命中射线与最近表面)的总数及前若干项。毫米输入，米制返回，仅需 `model_read` |
| `formo.inspect.dependencies` | 传入 `targets` 的 1 至 64 个显式摆放或嵌套路径。返回可直接传给观察器的[依赖键](formo-api.md#读取摆放的间接依赖)，只读 `model_read` |
| `formo.inspect.features` | 在 `targets` 中指定 1 到 64 个叶件或带数量保护的筛选。按需用 `with_handles` 同时取得印记。返回[平面区域、拟合圆柱与采样厚度](formo-api.md#批量几何特征)，世界坐标米制。只读 `model_read` |
| `formo.inspect.intersections` | 输入 `pairs` 和可选 `targets`、`expected`，按[原边、构造线和面求交](formo-api.md#原边构造线和面求交)。毫米输入，输出世界米制点、区间、共面区域及精度说明。仅需 `model_read`。每次最多 128 对，直接建模命令每批最多 256 对。多个只读请求请固定相同的 `base` 和目标句柄 |
| `formo.inspect.sections` | 给出 `targets`、`planes` 和可选 `tolerance`，按[原图剖切](formo-api.md#任意平面剖切与局部邻接)。毫米输入，返回世界米制交点、原边、面弦和可确定的环。仅需数量、长度和面积时可选 `output: "measures"`。仅需 `model_read` |
| `formo.inspect.classify` | 给出 `targets`、`points`、可选 `tolerance` 和 `with_handles`，按摆放[判定点与实体的关系](formo-api.md#点与实体的关系)。边界返回等距面数及最近面，非实体返回无法判定的原因。毫米输入，米制返回，仅需 `model_read` |
| `formo.inspect.adjacency` | 给出 `target`、`elements` 和可选 `expected`，读取当前顶点、边、面邻接和环方向，跨版本需重新核对引用，仅需 `model_read` |
| `formo.inspect.nearest` | 提供 `targets`、`points`、可选 `max_distance` 和 `with_handles`，取得最近表面位置、原面和等距面数，忽略自由孤边。毫米输入，米制返回，仅需 `model_read` |
| `formo.inspect.rays` | 以 `targets` 和 `rays` [拾取最近的面](formo-api.md#用射线拾取面)。原点和限距按毫米输入，命中位置与距离以米返回。`with_handles: true` 按目标返回原面可复用的路径和拓扑印记，不计算后续命中数。仅需 `model_read` |
| `formo.inspect.bundle` | 传 `data_base64` 检查[资源包](formo-api.md#插件资源库与资源包)及包外依赖，只有 `model_read` 权限 |
| `formo.inspect.edges` | 传一个顶层对象 `id` 与可选 `path`、`offset`、`limit`。[按页读取边](formo-api.md#按页读取边)，含世界坐标、局部顶点编号、弦长、相邻面数和显示标记。仅需 `model_read` |
| `formo.inspect.solids` | `ids` 依次传 1 至 64 个不同的顶层 ID 字符串或 `{"root_id":"…","path":["…"]}` 叶件地址。每项返回边界、孤边、非流形、退化、壳、绕向、面积及可用体积。设置 `include_bounds` 后，每份检查前还返回点边面数量和世界包围盒。允许开放几何 |
| `formo.inspect.changes` | `since` 为最后处理的版本，`limit` 为可选的页长。通过[统一增量查询](formo-api.md#按版本读取已提交的变更)取得变更事件和续读位置，不访问模型内存、历史栈和文件 |
| `formo.inspect.preview` | 以 `targets` 指定 1 至 64 件，支持带 `expected` 的筛选，坐标单位为毫米。也可改传 `assembly` [预览整栋或单层](formo-api.md#预览整栋或单层)。两者只能选一项。可选 `view`、`size`。用同一个[多构件预览](formo-api.md#多构件预览)返回 PNG 和有序 ID，只读命令不接受文件路径 |
| `formo.inspect.clearances` | [批量检查所有构件对](formo-api.md#批量净距检查)。使用 `targets` 选择 2 至 64 件，`max_gap` 及筛选坐标均为毫米。可传 `offset`、`limit` 分页，命中结果的间距均为米。仅需 `model_read` |
| `formo.inspect.gaps` | `reference` 传参照实体 ID，`others` 传 1 至 32 个不同的其他实体 ID。按输入顺序返回间距（米）、近似接触类别与容差。沿用 `clearance` 的封闭实体条件 |

实体与间距检查受[分析工作量限制](formo-api.md#精度和预算)。重复 ID、无效引用、超限和不支持的实体使整批失败。开放几何的检查与实体修复分开处理。当前没有逐边高亮、自动补洞或删除几何。

### 桌面工作台

从启动桌面程序的环境显式列出 WASM 文件的绝对路径。第一次本地插件调用时读取配置，修改配置或插件文件后须重启客户端。默认只读。需要用写插件提交时，才在启动前设置 `FORMO_WASM_ALLOW_MODELING=1`。该设置不会放开 MCP 的建模或保存权限。不要从文档、网络请求或第三方配方复制加载路径。

```powershell
$env:FORMO_WASM_PLUGINS = @((Resolve-Path $guest).Path, (Resolve-Path $check).Path) -join [IO.Path]::PathSeparator
```

在[建模配方窗口](../rust/formo_workbench/src/plugin_recipes.rs)输入 `{"plugin":"list"}` 查看本机已注册命令。下例只预览一面墙，确认后把 `preview` 改为 `apply` 提交。工作台使用发出请求时的文档与版本，显式传入旧 `base` 仍会触发冲突检查。

```json
{"plugin":"formo.example.wall","action":"preview","arguments":{"length_mm":4000,"height_mm":3000,"thickness_mm":200}}
```

选择其他插件时用清单中的完整名称。工作台在后台线程生成建模步骤，将一个批次发到现有会话。WASM 中不运行文档读取器，Web 版不加载本机插件。

## 插件作者的约定

- 使用 [示例清单](../rust/plugins/wall/Cargo.toml) 创建 `cdylib`。参数类型实现 `Deserialize` 和 `JsonSchema`，用 `deny_unknown_fields` 拦截拼错的参数。
- 按执行类型实现 `Command`、`Extension` 或 `Tool`，声明名称、说明、开放入口和最小权限。通过 `export_plugin!` 导出清单与调用入口。模块 ID 和命令名各最多 48 字节，按点分段，每段仅含 ASCII 字母、数字、下划线或连字符。一个清单内至多 32 个命令，名称不得重复。
- 通过 `formo.inspect.changes` 可以接收工作台用户撤销和重做插件建模批次产生的事件。若中间有未报告事件的其他操作，收到 `resync_required` 后要从当前清单重建引用。
- 普通命令和工具的无界面入口调用 `plan`，接收参数并返回 `Recipe { unit, steps }` 或结构化错误。宿主决定文档、版本、操作和授权。插件不能通过配方直接发起撤销、重做或写入服务器文件。
- 所有命令都需 `model_read`。返回编辑步骤还需 `model_write`，新建或改色材质、建层、修改图层状态或改变活动层再需 `resource_write`。用 `assign_layer` 给单个对象分配已有可写层只需建模读写授权。声明只是权限上限。客户端请求、正在使用的宿主和工作台会话均可能进一步收窄权限。
- [公开文档数据](formo-api.md#随文档保存插件数据)与[文档资源库](formo-api.md#插件资源库与资源包)的读写均需声明 `document_data` 和 `model_read`，且 `plugin` 必须等于当前模块 ID。写入另需 `model_write`、`resource_write` 和所在入口的建模授权。普通配方把结果直接交给调用者。实现 `Extension` 的模块可显式要求只读回调，取得授权范围内的结果。
- 每个 `--plugin` 显式指定一个模块。每个进程最多 16 个模块，文件合计最多 32 MiB，序列化清单合计最多 1 MiB。插件 ID 或完整命令名重复时整份注册失败，不能按加载顺序覆盖。宿主不扫描或自动下载模块。宿主离线编译命令参数、工具选项和扩展输出的 JSON Schema，仅允许本地引用。SDK 负责类型反序列化。内核独立检查尺寸、引用和权限。

### 运行时边界

ABI v3 使用 UTF-8 JSON 与可选的原始网格数据块。WASM 导出 `memory`、`formo_input_v3` 和 `formo_call_v3`。输入函数按字节数提供写入位置。调用结果的高 32 位是地址，低 32 位是字节数。普通命令使用 `Describe` 和 `Plan`。自定义工具通过 `Tool` 传递激活设置、事件、临时反馈与命令参数。有回调的命令还使用 `Start` 和 `Resume`，通过 `Read` 请求查询，以 `Finish` 提交结果及配方。每步都可返回 `Error` 终止。没有文档指针、内部 Rust 内存布局或动态库 ABI 暴露给第三方。

[wasmi 宿主](../rust/formo_plugin_host/src/lib.rs)拒绝导入。单次命令与扩展回调各用新实例。工具从激活到退出复用自己的实例，确认后以新实例执行 `Plan`。每个工具会话最多 65,536 个输入事件，含激活合计 400 亿燃料，单次上限 2000 万。模块不超过 8 MiB，输入及输出各不超过 1 MiB，含二进制部分。每次调用最多 16 MiB 线性内存、1 个表、16,384 个表元素。普通命令和扩展起始调用各限 2000 万燃料。扩展后续最多四次只读回调共用 8,000 万燃料。每次 `Resume` 的[宿主预算](../rust/formo_plugin_host/src/extension.rs)按实际返回的数据计算。

- 每份去重网格的几何工作量为 `max(点数, ceil(各面环角点总数 / 3))`。另加 `8 × (返回的边属性行数 + 返回的面属性行数)`。共享实例不会让同一份定义重复计费。`mesh_properties` 另按实际传输的软边、隐藏边和曲线边序号各加 1。`skin` 结果按实际传给来宾的边和面下标个数计入 `W`。计数、摆放份数与未传输的几何不增加额度。
- 对本次快照中的网格工作量求和得到 `W`，当次上限为 `min(剩余额度, 60_000_000, 20_000_000 + 8192 × W)`。从共享额度中扣除实际消耗。见[几何校验](../benchmarks/results/reuse/sdk-topology-2/README.md)和[属性读取实测](../benchmarks/results/reuse/sdk-attributes-1/README.md)。

### 执行中的取消

[宿主](../rust/formo_plugin_host/src/fuel.rs)借助 wasmi 的可恢复调用，在导出函数开始、暂停和完成时检查宿主信号。通常每次分配 25 万燃料，按剩余额度封顶。单条指令、大块复制或首次翻译可能需要更多，调用总额保持不变。入口翻译只有在尚未执行且燃料未消耗时才可增加分配并重试。已运行的代码在原调用栈续行，陷阱和取消不能重放。模块初始化仍受总预算约束，耗时不保证上限。

MCP 的 `Plan`、`Start`、`Resume` 和模型观察器沿用同一个请求的取消状态。桌面命令检查卸载与写授权，数据发送前仍取正式许可。桌面模型、视图和文档观察器会检查订阅取消。取消的模型页不推进游标，重新订阅时可以从上次成功位置重读。工具指针采样没有新增对外取消接口。参见[额度与中断测试](../rust/formo_plugin_host/tests/observers.rs)及[两次提交的 MCP 实测](../benchmarks/results/reuse/sdk-callbacks-1/README.md)。

插件状态和入参不能提高额度。燃料约束插件解释执行，宿主自身的建模成本另由命令预算约束。命令失败、越权、运行时错误或不合法的响应不能提交已生成的部分步骤。

### 专业渲染插件规划

未来官方与第三方渲染插件共用[公开的场景与图像交换约定](render-plugins.md)，按授权读取场景并将结果交给[视口宿主](viewport-presentation.md)。插件只持有可重建缓存。切换或缺少插件时保留[公共材质与专属记录](render-plugins.md#可移植的材质与场景)，基础建模视口继续工作。

当前 ABI v3 没有渲染器执行类型。公开的视口数据类型不授予显示或 GPU 访问权限。原生进程和可信进程内模块是待评估的执行方式，现有清单不能启用它们。

## 按旧功能推进

下表按[原宿主源码](../views/extension_api.py)核对业务需求。未实现的名称和交互仍由后续版本设计，不应据此调用尚未发布的接口。

| 能力与原入口 | Rust 现状 | 下一步与验收重点 |
|---|---|---|
| 工具、`setup`、命令和脚本 | 桌面、CLI 和 MCP 共用多插件注册、类型化配方、预览和原子提交。已接入[工具状态与取消](#交互式墙体工具)、[内存卸载与撤权](#桌面插件管理) | 补工具暂停与恢复、重新加载与后台任务取消。继续对照原有操作和历史 |
| 菜单、工具栏、面板、上下文菜单、对象树 | 尚未接入。原入口见 [218 至 385 行](../views/extension_api.py#L218) | 声明命令、可见条件和面板字段。宿主管理布局、快捷键冲突和可访问性 |
| 工作空间和多文档 | 原生一进程一文档，桥按已启用文档隔离 | 对照 [enter_workspace](../views/extension_api.py#L503) 和关闭事件。切换后旧回调不能写入新文档 |
| 视口绘制、图纸、世界转屏幕 | 已有 CPU 几何四视图和[多构件投影视图](formo-api.md#多构件预览)。叠加层和标注另见 [386 至 433 行](../views/extension_api.py#L386) | 受限的绘制指令与投影批次。核对相机、单位、图纸比例和后端 |
| 捕捉、拾取、选择 | 支持按对象 ID、摆放原点、世界包围盒和几何方向查询。[嵌套组](formo-api.md#量测和移动整栋)可按完整包围盒选取整组，也能[按路径检查叶件](formo-api.md#按路径检查楼层和子件)。可批量发送世界射线拾取面，或按世界坐标捕捉原始端点、中点和线段。活动工具能给出临时手柄，其他模块可按显式授权提供[独立候选](#独立拾取与捕捉提供器) | 对照 [434 至 475 行](../views/extension_api.py#L434)，按帧缓存候选、优先级、撤销和失效。删除仍需用户对具体动作确认 |
| 文件格式、导入导出 | 原生 CLI 可新建 FM，按请求导出 STEP | 对照 [add_file_opener](../views/extension_api.py#L476)。仅传宿主授权的数据流。格式转换先校验再提交，报告缺失字段和损失 |
| 文档数据、资源类型与资源包 | [插件公开记录](#保存楼层表和楼板)已按模块授权，支持[升级和依赖验证](#升级旧楼层表)，与摆放一起预览、提交、撤销和重做。已有材质与图层的查询、创建和引用，支持[纯色改色](#更新一批纯色材质)与[批量锁层](#锁定已审核的楼层) | 对照 [119 至 217 行](../views/extension_api.py#L119)。已支持[资源包和冲突策略](#导入和导出标准层资源)。待接入面向业务的提供器与跨模块协作 |
| 文档变更与关闭 | 写入和撤销重做返回批次事件，插件、CLI、MCP、桌面可按版本读取连续记录。断线可续读，重开、记录淘汰或版本有缺口时需重新同步 | 对照 [147 至 170 行](../views/extension_api.py#L147)。桌面[异步订阅](#只读模型观察器)已接入，[原文档结束通知](#桌面文档生命周期)已验收，[跨进程修订提示](formo-api.md#mcp-修订通知)和组件定义过滤已接入。[工作台外部提交的唤醒及按依赖回读](formo-sdk-acceptance.md#事件与空间查询验收)已验证 |

优先扩展共享的命令、资源和事件协议。若后续需要更丰富的跨组件调用，再按实测评估 WIT。当前没有引入第二个插件宿主、外部 CAD 会话或动态原生第三方插件。
