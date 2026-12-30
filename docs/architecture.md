# FORMO · 方墨架构

[English](locales/en/architecture.md) · [文档导航](development.md)

每个会话只有一份可写文档和一条撤销历史。要查一个操作的实现，先确定它通过哪个宿主访问文档，再看[模型约定](formo-api.md)、[插件 SDK](formo-plugin-api.md)及[迁移进展](workbench-rust-migration-progress.md)。

<a id="execution-and-ownership"></a>
## 入口与职责

| 边界 | 实现 | 由谁负责 |
| --- | --- | --- |
| 模型协议 | [formo_api](../rust/formo_api/src/lib.rs) | 定义版本、命令、查询、单位、目标、修订、结果、事件与错误。JSON 配方描述数据与事务边界。 |
| 建模内核 | [formo_core](../rust/formo_core/src/model/mod.rs) | 在同一文档中校验目标、解析批内引用并暂存修改。整批成功后才发布一次变更并记录一步历史。 |
| 原生文档 | [Document](../rust/formo_core/src/model/document.rs) · [FM 读取](../rust/formo_core/src/model/fm_input.rs) | 管理对象标识、摆放、定义、材质、图层、插件数据、历史和文件内容。拒绝无法完整保留的文件。 |
| 独立桌面版 | [项目存储](../rust/formo_workbench/src/native.rs) · [命令](../rust/formo_workbench/src/plugin_recipes.rs) · [工具](../rust/formo_workbench/src/plugin_tools.rs) | 当前项目持有原生文档。菜单、配方、工具提交和 WASM 调用共用其修订与历史。关闭项目结束该会话。 |
| 服务模式 | [文档服务](../scripts/formo_workbench.py) · [适配器](../scripts/workbench_model_api.py) · [Rust 桥接](../rust/formo_core/src/model/bridge.rs) | 过渡期由 Python 宿主持有场景与撤销栈，编译扩展在同一场景上执行 Rust 规划。连入的 CLI 或 MCP 访问该会话。 |
| 调用入口 | [CLI 与 MCP](../rust/formo_cli/src) · [工作台](../rust/formo_workbench/src) · [插件宿主](../rust/formo_plugin_host/src) | 绑定会话、检查权限、收集参数并下发请求。桌面管理临时输入和绘制状态，无窗口调用显式传参。 |
| 插件 | [公共 Rust SDK](../rust/formo_plugin_api/src) · [示例](../rust/plugins) | WASM 插件接收授权范围内的数据，返回结果或编辑请求。文档、授权与历史始终由宿主管理。 |

[Rust 工作区](../rust/Cargo.toml)包含协议、SDK、插件宿主、示例插件和 CLI。`formo_core` 与[工作台](../rust/formo_workbench/Cargo.toml)各有自己的清单和锁文件，测试时需分别运行。内核与 SDK 都依赖 `formo_api`，两者互不依赖。原生桌面和 CLI 链接内核与插件宿主。Web 客户端通过服务访问文档。

[消息读取器](../rust/formo_api/src/message.rs)在解析 JSON 时检查字节上限和重复键。[MCP 入口](../rust/formo_cli/src/session.rs)复用已校验的参数，同时校验紧凑编码大小。调用者仍须按入口检查权限、当前修订和取消状态。详见[请求边界](formo-api.md#请求大小与解析)。

[原生写入器](../rust/formo_core/src/model/document/output.rs)限制快照大小。打开时内核校验完整的重建结果，原生 FM 必须逐字节一致。只有受支持的 Qt 格式允许[等价编码](../rust/formo_core/src/jsondoc/proof.rs)。使用旧工程前请查阅[发行范围与限制](standalone-release.txt)。

<a id="events-spatial-queries-and-view-state"></a>
## 事件、空间查询与视图状态

[独立桌面](rust-standalone.md)与其他原生入口共用事件日志和几何查询。

**提交与恢复。** 写入或历史回放通过校验后，[日志](../rust/formo_core/src/model/journal.rs)为每个已提交修订记一条记录。[观察器宿主](../rust/formo_plugin_host/src/observer.rs)在事务外按过滤条件分页投递。桌面合并唤醒并在处理成功后推进游标。CLI 和 MCP 自行保存游标。[MCP 修订通知](formo-api.md#mcp-修订通知)可以合并，新增事务只能从日志确认。投递失败不改变原答复和历史。恢复时从上次成功的位置重放，遇到[日志缺口](formo-api.md#观察器投递与恢复)再取快照。后续修改要重新授权并单独提交。

[共享组件事件](formo-api.md#按组件定义追踪变化)从事务写入集提取标识，换父级时保留双方信息。[依赖查询](formo-api.md#读取摆放的间接依赖)先收集选区的根、定义和资源标识，日志直接对比变更，无需枚举资源的全部使用者。绑定的 MCP 订阅异步等待授权答复，工作台仍可编辑并释放过期读取。进入组编辑即终止顶层订阅，退出后也要重新订阅并从原游标回放。

**拾取与几何。** 内核负责[空间查询](formo-api.md#空间查询的身份与边界)。同一定义可共用索引，每次命中仍须保留具体实例路径、修订与网格句柄。工作台负责屏幕空间排序与裁剪，包围盒重叠只能筛选候选对象。

- [剖切与邻接](formo-api.md#任意平面剖切与局部邻接)沿原始边和有向环查询，返回可复核的句柄。
- [点与实体](formo-api.md#点与实体的关系)按实例区分边界、内部、外部和无法判定。[求交](formo-api.md#原边构造线和面求交)考虑原边、外环与洞环。
- [几何特征](formo-api.md#批量几何特征)按几何校验结果和朝向复用有上限的投影缓存。世界位置与实例引用每次解析。

**临时状态。** 桌面合并活动视口的[六类临时通知](formo-plugin-api.md#桌面瞬时观察器)。每个只读订阅同一时间只处理一次调用，发布前重查视口和授权。[文档观察器](formo-plugin-api.md#桌面文档生命周期)单独授权。切换文档结束原绑定，并保护新项目身份。退出时宿主不等待插件，关键数据应在文档仍活动时提交。保存场景和可撤销的外观修改仍进入文档历史。

[视口呈现协议](viewport-presentation.md)通过[离线测试](../benchmarks/results/reuse/sdk-viewport-1/README.md)把图像绑定到原始帧。[连续会话](viewport-presentation.md#持续视口会话)每条流仅保留一个在途任务和最新的目标视图。相机变化立即使旧像素失效，可复用已验证的场景依赖。修订有缺口时，按授权范围重新读取。未来宿主将分开管理临时缓冲、可复用结果与显示纹理。呈现图像应保持相机、文档、拾取和历史不变。真实呈现、渲染与 AI 服务仍属后续工作。高级曲线和曲面排在基础迁移之后，现有曲线标识和解析数据须保留。

<a id="rendering-and-plugin-ownership"></a>
## 视口和渲染插件

工作台拥有内置视口、相机帧、输入与拾取。即使专业渲染器缺失或失败，离线建模也应可用。[渲染规划](render-plugins.md)要求自带与第三方渲染器共用 Rust SDK、场景权限、呈现校验和资源限制。渲染器可以从授权数据重建加速结构。切换提供方应保留材质绑定、灯光、带版本的插件记录及原有历史。当前 WASM ABI 尚无渲染器执行类型，现有 Blender 适配和离线帧测试只覆盖各自的路径。

<a id="migration-contract"></a>
## 迁移约定

每项已迁移操作由 `formo_core` 统一实现。原生入口直接链接该库。仍在使用的功能须在原生会话验证几何、标识、文件、回滚、撤销和重做，才可停用对应编译扩展及 Python 依赖。每个会话只转交一次所有权，渲染器和插件宿主均不可另存一份可写场景。详见[网格归属](workbench-mesh-first.md)。

插件 ABI、命令约定、模型协议和持久化数据格式分别演进。遇到未知要求应拒绝执行。插件缺失时普通几何和原插件数据仍要保留。清单声明不能授予权限。工具预览只存在于交互中，提交时重新校验会话、修订和权限。进度见 [SDK 验收](formo-sdk-acceptance.md)。

<a id="earlier-qt-client"></a>
## 旧版 Qt 客户端

以下内容用于维护与行为对照。新工作台和扩展开发使用上面的 Rust 接口。

<a id="rendering-pipeline"></a>
### 渲染流程

PySide6 的 **QOpenGLWidget** 使用 Qt 能协商到的最高桌面 OpenGL 版本，最低 3.0。低于 3.3 时使用 GLSL 1.30、普通边线并逐个绘制组件。屏幕空间环境光遮蔽需要 3.3。着色器位于 `resources/shaders/`。

<a id="viewport-package"></a>
### 视口模块

`from views.viewport import Viewport` 导入同一个控件。下列模块按职责拆分，共用该实例及属性。新增维护方法放入对应模块。

| 模块 | 类 | 职责 |
| --- | --- | --- |
| `__init__.py` | `Viewport` | 主类、Qt 信号、文档切换、悬停与投影切换 |
| `interaction.py` | `InteractionMixin` | 工具、光标、导航、鼠标、滚轮、键盘与焦点 |
| `value_input.py` | `ValueInputMixin` | 尺寸输入框的按键处理与数值解析 |
| `snapping.py` | `SnappingMixin` | 捕捉、端点与中心点候选、推断锁定和刷新 |
| `picking.py` | `PickingMixin` | 拾取索引、射线命中与各类拾取查询 |
| `occlusion.py` | `OcclusionMixin` | 标注与捕捉提示的深度遮挡 |
| `projection.py` | `ProjectionMixin` | 屏幕与世界坐标转换、视线、工作平面与深度读取 |
| `group_edit.py` | `GroupEditMixin` | 进入与退出组编辑，以及编辑时其他几何的显示 |
| `clipboard.py` | `ClipboardMixin` | 复制、剪切及随剪贴板传递的原型数据 |
| `overlay.py` | `OverlayMixin` | 用 QPainter 绘制捕捉提示、辅助线、标注、尺寸与文字 |
| `sections.py` | `SectionPlaneMixin` | 剖切、剖面填充与边线、剖切框和拾取 |
| `render.py` | `RenderMixin` | 逐帧绘制、着色、预览、隐藏对象虚影、悬停与轮廓 |
| `instancing.py` | `InstancingMixin` | 组件实例、摆放、原型绘制项与 GL 绘制记录 |
| `billboards.py` | `BillboardMixin` | 始终朝向相机的组件和面片、朝向与轮廓 |
| `chunks.py` | `ChunkCacheMixin` | 网格分块缓存、边面同步、指纹、磁盘缓存与剔除 |
| `image_planes.py` | `ImagePlaneMixin` | 图像平面的绘制、轮廓与拾取 |
| `geo.py` | `GeoMixin` | 底图瓦片、地形、摄影网格、天空与地理叠加 |
| `shadows.py` | `ShadowMixin` | 太阳光源视锥、阴影图与地面阴影 |
| `gl_setup.py` | `GLSetupMixin` | GL 上下文、帧缓冲、着色器、缓冲区、纹理与资源释放 |
| `_support.py` | — | 各模块共用的函数、常量与开关 |

引用 `Viewport` 的模块先声明占位符，由 `__init__.py` 在建类后绑定到真正的类。通过 `views.viewport` 修改的开关会同步到持有该名称的模块，未在包入口定义的名称从对应模块实时读取，保留旧测试的替换行为。

`scripts/split_viewport.py --check` 用工作树或 Git 历史中的 `views/viewport.py` 对照拆分结果。该检查用来复核当年的拆分，后续主动修改可能产生差异。

<a id="scene-graph"></a>
### 场景结构

`core/scene.py` 管理边、面、组组成的平面列表，组和组件提供层级。编辑组时切换当前网格上下文。`core/topology.py` 维护共点网格。推拉会检查实体封闭性，发现破损则拒绝提交。

<a id="existing-extensions"></a>
### 已有扩展

迁入 [Rust SDK](formo-plugin-api.md) 时保留仍在使用的工具行为和文件数据。Qt 与 Python 内部接口不提供插件兼容承诺。
