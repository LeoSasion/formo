# Rust SDK 的边界与验收

[扩展作者指南](formo-plugin-api.md) · [建模命令](formo-api.md) · [宿主归属](architecture.md) · [实施路线](workbench-rust-migration.md)

“可用”对应已运行的代码和测试。“在验”表示尚有验收项。“规划”描述约束，不能当作已发布的命令调用。[FORMO 0.1.0 Alpha](rust-standalone.md)已在 M28 冻结功能，按[集成审查](rust-stage-review.md#alpha-集成审查)核对发行阻塞，事件、几何查询、拓扑编辑和有状态工具是 P0 基础。首版须核对无 Python 启动、真实桌面编辑、历史、恢复和继续编辑，以下各项单独通过不能替代整条验收。同一功能只能有一份正式计算实现。

| 范围 | 状态 | 当前证据 | 后续验收 |
|---|---|---|---|
| [独立桌面](formo-plugin-api.md#独立桌面接入) | 原生配方、WASM 命令、墙体工具、模型和视图观察器已接入 | [真实模块与排队撤权](../rust/formo_workbench/src/plugin_native_tests.rs)、[窗口输入](../rust/formo_workbench/src/desktop_replay.rs)、[大结果摘要](../rust/formo_workbench/src/recipe_output.rs) | 补齐原生窗口进程间绑定、资源与格式覆盖。在无 Python 装机环境复测 |
| [桌面瞬时观察器](formo-plugin-api.md#桌面瞬时观察器) | 活动建模窗格的六个主题可独立授权，合并高频更新 | [回放与过期响应](../rust/formo_workbench/src/plugin_views.rs)、[真实 WASM 权限和快照](../rust/formo_plugin_host/tests/views.rs)、[原始数据](../benchmarks/results/reuse/sdk-view-events-1/README.md) | 非活动窗格后台分发 |
| [桌面文档生命周期](formo-plugin-api.md#桌面文档生命周期) | 顶层绑定开始、切换、替换、关闭和进入子层级可用 | [独立授权及撤销](../rust/formo_plugin_host/tests/lifecycle.rs)、[工作台投递](../rust/formo_workbench/src/plugin_lifecycle.rs)及[计时](../benchmarks/results/reuse/sdk-lifecycle-1/README.md) | 非活动项目后台监听。进程退出前的通知只尽力投递 |
| 事件与订阅 | 事务过滤、桌面只读订阅、[MCP 修订提示](formo-api.md#mcp-修订通知)和按页查询可用 | [菜单来源、撤销重做、续读与缺口](../tests/test_formo_model_events.py)、[Model Info 回放](../tests/test_formo_model_observers.py)和[取消、撤权、错配及超额拒绝](../rust/formo_plugin_host/tests/observers.rs) | [间接依赖和外部提示](../benchmarks/results/reuse/sdk-dependencies-1/README.md)已验证。[两次等待之间进出组](../tests/test_formo_model_notifications.py)也会结束旧订阅。[MCP 取消竞态](../benchmarks/results/reuse/sdk-cancellation-1/README.md)及[可信入口和回放关联](formo-api.md#提交来源与历史关联)已覆盖。[重试编号](formo-api.md#断线后的提交确认)已覆盖模型和插件提交、历史和绑定重连。[长回调内中断](../benchmarks/results/reuse/sdk-callbacks-1/README.md)覆盖真实 WASM、卸载及重试。观察器继续只读。开放后续写入前须限制跨插件循环 |
| 空间查询 | 部分可用 | [射线](formo-api.md#用射线拾取面)、[捕捉](formo-api.md#捕捉原始边和顶点)、[多命中与最近面](formo-api.md#多命中射线与最近表面)、[原边剖切与邻接](formo-api.md#任意平面剖切与局部邻接)、[按摆放判定点与实体的关系](formo-api.md#点与实体的关系)、[原边和面求交](formo-api.md#原边构造线和面求交)和净距 | [嵌套捕捉与镜像组件](../tests/test_formo_model_spatial.py)和[首次射线命中](../benchmarks/results/reuse/sdk-ray-handles-1/README.md)可返回原始网格句柄，[拆边](../tests/test_formo_model_edit_topology.py)后拒绝旧句柄。[稀疏属性](formo-api.md#由命中读取局部属性)已按命中读取。[独立子件](formo-api.md#独立子件拓扑编辑)和[嵌套组件单件编辑](../tests/test_formo_model_member_forks.py)已覆盖批内量测、射线、依赖、同源隔离和回滚 |
| [持续会话](viewport-presentation.md#持续视口会话) | 已交付 Rust 类型和离线宿主逻辑 | [480 个投影标记、1,024 次快速改机位和工作台历史](../benchmarks/results/reuse/sdk-stream-1/README.md)覆盖画质转换、同视图帧序、合并、任务取消、授权与内存限额 | 实际场景依赖解析、任务运行时、传输和合成后置。实机单独测输入与画面延迟、交互流畅度和吞吐 |
| 原位显示 | 接口可用，离线通过 | [视口图像契约](viewport-presentation.md)和[离线验收记录](../benchmarks/results/reuse/sdk-viewport-1/README.md)覆盖投影、像素、授权和资源释放 | 实际捕获、回看及合成后置。暂不接渲染器与 AI 服务 |
| 专业渲染插件 | 规划 | [渲染分工与模拟用例](render-plugins.md#实施与验收)，尚无专业插件互换实测 | 相同公开接口接入两个模拟插件。验证无插件可建模、切换时拒绝旧帧、资源回收、共享材质及专属数据往返 |
| 原始几何和拓扑读取 | 可用 | [read_meshes](formo-api.md#读取原始网格) 保留原始环、边序、软边、隐藏边、变换与共享来源。[实例和延迟计划测试](../tests/test_formo_model_topology.py) | 补逐角点 UV、解析参数和环级引用 |
| 显式构建 | 可用 | [build_mesh](formo-api.md#显式批量构建) 支持倾斜面、孔洞、共线分割点、曲面分片、非流形邻接和自由边。[FM 双向往返](../tests/test_formo_model_build_mesh.py) | 不丢失与局部编辑无关的数据。交互自动相交和成面分别设定语义 |
| 独立算法 | 可用，范围有限 | [检查插件](../rust/plugins/solids/src/lib.rs) 按定义读取原始边面诊断，串联[定位与朝向修复](../tests/test_formo_model_member_edits.py)，用独立 XY 闭合线框完成成面修复。[跨入口验收](../tests/test_formo_rust_sdk.py) | [相邻面方向修复](formo-plugin-api.md#基于相邻关系的局部修复)已接入。已接入[重复面与内墙](formo-api.md#按原始边界诊断面与边)。已覆盖同顶点不同连接、反向、换起点、孔洞和文件重开。补整体朝向和体积等原有检查范围 |
| 有状态工具 | 可用，范围有限 | [墙体插件](../rust/plugins/wall_tool/src/lib.rs) 同时提供交互和显式参数调用。[桌面事件与无界面对照](../tests/test_formo_rust_tools.py)、[独立状态、失焦、卸载和撤权](formo-plugin-api.md#桌面插件管理) 和[独立拾取与捕捉](formo-plugin-api.md#独立拾取与捕捉提供器)、[执行中取消](../benchmarks/results/reuse/sdk-tool-cancel-1/README.md)、[有序输入和按声明合并移动](../benchmarks/results/reuse/sdk-tool-motion-1/README.md) | 暂停和恢复、重载、通用后台任务 |
| 插件协议 | 可用 | [ABI v3](formo-plugin-api.md#协议版本与执行类型) 显式声明类型、两项版本、命令授权和输入输出。校验由原生宿主执行 | [五模块启动、命令发现和结果校验成本](../benchmarks/results/reuse/sdk-protocol-2/README.md)。持续核对离线解析与兼容性 |
| [纯色材质](formo-api.md#改变全模型的同名材质) | 独立面板与公开命令可用 | [实际窗口和跨入口对照](rust-stage-review.md#独立材质库的真实窗口回归)。创建加涂装同批提交，改色经公开插件、CLI 和 MCP 对照 | 选区涂装保留原有逐面用料。贴图、透明度和改名仍待迁移 |
| [自由开窗](formo-api.md#在实体侧面分区和开窗) | 桌面 R、P、M、[按世界位置移边的 Rust 插件](formo-plugin-api.md#用世界坐标定位洞边)及命令 | [绘制回放](../rust/formo_workbench/src/desktop_replay_window.rs)、[两侧拾取、重开移边和尺寸、镜像组件、双面漆、锁层与回滚](../tests/test_formo_model_free_window.py) | 同一对平行面最多 32 个矩形孔。[内核回归](../rust/formo_core/tests/window_opening.rs)覆盖调换孔序和上限，桌面与插件验证双窗。分段推凹、回拉、打通及标注跟随另用[壁龛](../examples/model/window-niche.json)验证。参数墙保留原改尺寸方式。尚不支持一般穿透 |
| [同一圈墙连续编辑](rust-standalone.md#同一圈墙连续编辑) | 已通过[桌面回放](../rust/formo_workbench/src/desktop_replay_room.rs)和[跨入口对照](../tests/test_formo_model_connected.py) | 一件地面与墙带，正面开窗，相邻墙脚开门，M 移边，撤销重做和重开续编。CLI、MCP 和公开 Rust 插件验证标注随动、三段来源、权限和回滚 | [发行窗口](rust-stage-review.md#同一墙圈的-windows-发行程序)已完成跨进程验证。已核对支承面的孔、折返和相邻面的拐角。[分点回放](rust-stage-review.md#已有分点的局部接合)核对端点复用、前后不同分段、部分地面、固定标注与多色边漆。继续检查多支承面、非正交平面和多边形 |
| [外边分割](formo-api.md#按外边位置分割面) | 桌面 L 与 Ctrl、[Rust 插件](formo-plugin-api.md#按世界坐标分割已有面)和命令 | [两孔楼板、原边方向、来源歧义、属性、镜像组件、锁层和历史](../tests/test_formo_model_cut_face.py) | 视口从顶层独立对象的可见面起笔。核对共边、倾斜面、逆向边和同顶点孤边。插件只读定位后，仍需预览或提交验证线段 |
| [分界线接合孤边](../examples/model/join-wires.json) | 桌面分割自动接合，命令与插件可传 `join_crossings` | [十字、丁字、共线、舍入反例](../rust/formo_core/tests/draw_path.rs)和[独立编辑、共享定义、尺寸与重开](../tests/test_formo_model_cut_face.py) | 核对面、边和共享顶点的身份。已有面边、隐边、歧义接触或失去移边控制时拒绝。显式批量建图仍按输入连接 |
| [已有分区中的直线](formo-api.md#跨已有分区画直线) | 桌面 L 和 Ctrl 自动识别可见路径，插件 `formo.solid.divide` 可传 `across` | [两条反序接缝、斜面、孔洞和失败整批回滚](../rust/formo_core/tests/draw_path/span.rs)，[点边面引用、共享范围与跨入口](../tests/test_formo_model_span.py)，[重开后继续画到九个区域](../rust/formo_workbench/src/desktop_replay_inset.rs) | 路径按笔画顺序传入 2 到 64 个原面，仅桌面验证视线遮挡 |
| [穿过已有交点](formo-api.md#跨已有分区画直线) | 同一条 `cut_across` 按实际穿过的面提交，忽略仅共点的旁边分区 | [斜面、立面、混合拆边、八向交点及重叠拒绝](../rust/formo_core/tests/draw_path/span/junction.rs)，[正反顺序、属性、尺寸、跨入口历史与续推](../tests/test_formo_model_junction.py) | 仅支持共面连续扇区。折角、缺面和共点线网拒绝，交点及普通拆边可混用 |
| [沿支承移边](formo-api.md#沿支承移动共面分界) | M、`move_partition_edge`、公开命令 `formo.solid.move_partition`。同一直线可从任一段发起 | [斜向支承、T 形交点、两次同号移动、扫掠](../rust/formo_core/tests/draw_path/seam.rs)，[标注、权限和镜像](../tests/test_formo_model_seam.py)，[拾取及遮挡](../rust/formo_workbench/src/viewport_native.rs)。[阶段记录](rust-stage-review.md#连续分界移边) | 两端落在直支承上，中间保留分点和四向交点。斜交可用，折线和多重分岔拒绝 |
| [工作平面矩形](formo-api.md#在任意工作平面画矩形) | R 和 `rectangle.plane`、`formo.example.wall` | [任意方向、非法轴与回滚](../rust/formo_core/tests/rotation/plane.rs)，[桌面拾取与重开](../rust/formo_workbench/src/desktop_replay_rotation.rs)，[跨入口](../tests/test_formo_model_workplane.py) | [发行窗口通过](rust-stage-review.md#斜面矩形与旋转发行验证)。轴向和任意斜面支持。原面绑定与工作方向分别校验。过渡文档拒绝无法表示的斜向摆放 |
| [多接缝共点](formo-api.md#多条接缝共用角点) | P、`pull_face` 和 `formo.solid.pull` 共用局部编辑 | [斜面、错层、反序、T 形](../rust/formo_core/tests/draw_path/local_pull/partition/terrace/corner.rs)和[两洞、来源、标注与历史](../tests/test_formo_model_corner.py) | 同一栋连墙工程重开后续推，保留地面和七个洞边手柄。换高低单列验收 |
| [同侧接平与越高](formo-api.md#接平和交换高低) | P、`pull_target.levels`、`pull_face`、`formo.solid.pull` 的 `level_face` | [内核](../rust/formo_core/tests/draw_path/local_pull/partition/terrace/relevel.rs)、[修订与属性](../tests/test_formo_model_relevel.py)、[同一栋房间](../tests/test_formo_model_corner.py)、[桌面回放](../rust/formo_workbench/src/desktop_replay_room.rs) | 拾取参照、预览取消、同侧接平后再次分开、越过另一个高度再降回。保留静止端，标注或属性不能保真时整批拒绝 |
| [点边面联动](formo-api.md#联动移动点边面) | Shift+M、`move_element`、`formo.solid.move_element` | [原环、整段扫掠](../rust/formo_core/tests/draw_path/linked.rs)、[房间重开与镜像组件](../tests/test_formo_model_linked.py) | 验证关联顶点、孔洞、标签及续拉。不能证明共面或安全间隔则拒绝 |
| [已有闭环](formo-api.md#闭合边线成面) | Shift+J、`fill_loops`、`formo.solid.fill_loops` | [斜板键鼠验收](../rust/formo_workbench/src/desktop_replay_inset.rs)、[涂装、标注与逐步保存](../tests/test_formo_model_linked.py) | 对独立已有闭环原位成面。同一平面单一外环，最多 32 个孔 |
| [斜向摆放](formo-api.md#绕任意方向旋转) | 原生 `rotate`、`rotate_z`、批量旋转、Q 与 `formo.example.rotate_instances` | [共享定义、尺寸、权限、重开和近角点分割](../tests/test_formo_model_rotation.py)，[精度与极值](../rust/formo_core/tests/rotation.rs)，[真实窗口输入回放](../rust/formo_workbench/src/desktop_replay_rotation.rs) | 坐标轴及[三维方向](../rust/formo_core/tests/rotation/direction.rs)可用小数度。斜向 FM v4 仅由原生宿主读写，缩放按下一行验收 |
| [局部缩放](formo-api.md#按局部坐标缩放) | 原生 `scale`、S 和 `formo.example.scale` | [三入口与 FM 对照](../tests/test_formo_model_scaling.py)，[标注、边序与方向](../rust/formo_core/tests/rotation/scaling.rs)，[桌面回放](../rust/formo_workbench/src/desktop_replay_rotation.rs) | 单个独立对象、正倍率。容器和共享定义暂拒绝。普通发行窗口单列 |
| [面内闭合轮廓](formo-api.md#面内闭合分区) | L 轻按 Ctrl 从面内开始，插件 `formo.solid.inset` 使用世界毫米 | [斜板与孔归属](../rust/formo_core/tests/draw_path/inset.rs)、[共享与镜像](../tests/test_formo_model_profile_loop.py)及[输入回放](../rust/formo_workbench/src/desktop_replay_inset.rs) | 同一原面与修订，点选及键入均核对可见性。单次闭合一条历史，按 P 另记一次。隐藏面和无授权操作无变化 |
| [直线分区上的局部推拉](formo-api.md#从已有分割边推拉一个面) | P、`pull_face`、`formo.solid.pull` | [四向交点及保留内面](../rust/formo_core/tests/draw_path/local_pull/partition.rs)、[镜像、尺寸和历史](../tests/test_formo_model_panel_pull.py)、[倾斜九格](../examples/model/inclined-grid.json) | 从中间、边缘、角部正反拉伸。依据原边决定留底。重开后继续，侧壁和分界不重复，保护隐藏边与冻结层 |
| [相邻分区共用侧壁](formo-api.md#相邻分区共用侧壁) | P、`pull_face`、`formo.solid.pull`。按世界射线重取两个顶面 | [支承和层高](../rust/formo_core/tests/draw_path/local_pull/partition/terrace.rs)、[精度和净空](../rust/formo_core/tests/draw_path/local_pull/partition/terrace/precision.rs)、[涂装、镜像、历史](../tests/test_formo_model_terrace.py)、[桌面回放](rust-stage-review.md#相邻高低分区) | 两个正高度、单条完整共边。重开可分别调节。已有高差后再并高、越过邻面、近似折棱或破坏续推控件均拒绝 |
| [等高后分开](rust-stage-review.md#相邻分区等高连接) | P 与同一推拉命令。斜板或两个三角形先后拉到等高，再单独调整一侧 | [两侧和两个方向](../rust/formo_core/tests/draw_path/local_pull/partition/terrace/level.rs)、[可重开查询和授权](../tests/test_formo_model_level.py) | 原顶边一条、三面共用。分开后端点、涂装和尺寸留在静止侧。不得越过逐轴精度限制 |
| [多条独立接缝](rust-stage-review.md#多条独立接缝) | P、`pull_face`、`formo.solid.pull` 按命中接合或分开多条完整共边 | [任意顺序、长条和三侧](../rust/formo_core/tests/draw_path/local_pull/partition/terrace/row.rs)、[两侧引用与历史](../tests/test_formo_model_row.py) | 一笔可接合多侧，另一端保留原高差。共角另验，无法判断支承时整笔拒绝 |
| 同一对象的多个分区 | `pull_face`、P 和 `formo.solid.pull` | [连续推拉](../tests/test_formo_model_local_pull.py)与[斜板回放](../rust/formo_workbench/src/desktop_replay_inset.rs) | 沿法线先上拉后下压。保留远端孤边、板面和另一块的引用。明确拒绝中途相交、隐藏目标和含混的原始边拾取 |
| [面内轮廓贯通](formo-api.md#推到连通的对面) | P、`pull_target`、`pull_face`、`formo.solid.pull` | [斜板两孔](../tests/test_formo_model_punch.py)与[存储精度](../rust/formo_core/tests/draw_path/punch.rs) | 三角形与凹多边形分别拾取。按实际对面吸附或输入距离。核验孔、体积、材质、来源、镜像摆放、旧引用、撤销与文件重开 |
| [沿侧壁修改深度](formo-api.md#沿现有侧壁继续推拉) | P、`pull_target`、`pull_face` 和编译后的 Rust 插件 | [位移与净空](../rust/formo_core/tests/draw_path/punch/extension.rs)、[手势回放](../rust/formo_workbench/src/desktop_replay_inset.rs)与[跨宿主尺寸](../tests/test_formo_model_punch.py) | 抬升、回拉、凹底重开后贯通。区分拾取法线与世界运动轴，保护已有侧壁、材质、图层、动点引用和尺寸。额外共点、穿越支承环或扫过孤边时拒绝 |
| [两侧孔环联动](formo-api.md#沿邻边调整贯通孔) | M、`move_opening_edge`、`formo.solid.resize_opening` | [内核精度](../rust/formo_core/tests/draw_path/punch/slide.rs)、[拾取与拖动](../rust/formo_workbench/src/viewport_native.rs)、[共享定义与尺寸](../tests/test_formo_model_slide.py) | 斜板三角孔与凹多边形，前后拾取等价。核对四个端点、邻边、射线、净空、尺寸与重开。共线分点不能触发整件拖动，锐角多候选拒绝，隐藏地面不能被挪动 |
| [有序折线](formo-api.md#连续画线与闭合成面) | 公开 Rust 步骤、[山墙插件](formo-plugin-api.md#参数化山墙)与独立工作台 L、P | [分步和同批测试](../tests/test_formo_model_draw_path.py)核对原边与顶点、共享与单件、失效句柄、权限、失败回滚和重开。桌面另跑 96 段与同帧输入 | 不自动拼接另一组，不从任意线网找面。重新打开后续画需通过命令提供当前句柄 |
| [平面偏移和区域推拉](formo-api.md#偏移和区域推拉) | 独立工作台 F、P 与[周边墙插件](formo-plugin-api.md#用轮廓生成周边墙) | [跨入口对照](../tests/test_formo_model_offset.py)覆盖镜像共享和单件编辑、旧面歧义、边漆及尺寸、撤销重做与重开。桌面回放在松键后同帧跨缝 | 单面偏移和双区域推拉，整件含非流形边。内外偏移和正反推拉均验证带孔地面旁的内墙朝向 |
| [带色轮廓成面与拉伸](formo-api.md#方向和局部涂装) | 原生独立 XY 轮廓可用 | [WASM 组合命令、只读拒绝和回滚](../tests/test_formo_model_painted_profiles.py)及[正反向与旋转对照](../tests/test_formo_model_pull_direction.py)。核对固定边、双面漆、孔壁、尺寸端点和重开 | 附着面、贴图和任意显式网格不在此命令范围内 |
| [边面属性](formo-api.md#原始边和面属性) | 可用，限可核验的纯色、图层和显示标志 | [公开 WASM 诊断](../tests/test_formo_model_attribute_plugin.py)及[拆合、分离、历史和文件回归](../tests/test_formo_model_attributes.py)。验证正背面、封边、共享与独立实例、嵌套订阅、图层锁定和失败恢复。另测[默认层写保护、独立背漆和分离预算](../tests/test_formo_model_stage_review.py) | [改色与拾取](../benchmarks/results/reuse/sdk-attribute-edits-2/README.md)已覆盖投影复用。[不传拓扑的属性表](../benchmarks/results/reuse/sdk-property-reads-1/README.md)已对照完整读取和插件分组。工作台只读贴图映射，受保护网格拒写。仍缺纹理写入与任意自定义字段 |
| 局部拓扑引用与变更 | 可用，支持顶层叶组和独立父组下的叶件 | [拆边、拆合面、移点、翻面](formo-api.md#局部拓扑编辑与引用)、[来源追踪、失效、歧义和双向重开](../tests/test_formo_model_edit_topology.py) | 当前只保存有限变更链。[嵌套单件编辑](formo-api.md#独立编辑一个嵌套组件)已覆盖同源分离，待补轮廓转换与 BIM 关系 |
| [编组和解组](formo-api.md#编组和解组已有构件) | 原生文档写权限 | [编组与历史](../rust/formo_core/tests/regroup.rs)、[逐页净增减和命中](../tests/test_formo_native_regroup.py)验证两面墙的路径、尺寸、涂装、解组和 FM 重开 | 仅顶层独立单件和一层空容器。共享、受保护和关联插件记录的构件保持原位 |
| [选区移除](formo-api.md#按明确选区移除构件) | 原生宿主单独授权 | [非连续选区与共享定义](../rust/formo_core/tests/removal.rs)、[桌面确认](../rust/formo_workbench/src/native_removal.rs)、[CLI 与 MCP](../tests/test_formo_native_removal.py)覆盖精确集合、过期、撤销、重做、引用保护和 FM 重开 | 不向插件、桌面配方或过渡服务授予删除能力。装配、嵌套及未知引用需独立设计 |
| [正交轮廓与墙体改尺寸](formo-api.md#调整正交棱柱与墙体洞口) | Rust 公开命令可用 | [原生与过渡宿主](../tests/test_formo_model_prism.py)验证镜像、重开、原关联尺寸、旧句柄失效、撤销重做和局部属性保护 | 限独立棱柱。保留原平面顺序，不能增删洞口、换洞口类型或修改共享定义 |
| [顶点尺寸](formo-api.md#保留尺寸端点) | 工作台、CLI 和 MCP 可用，限可证明的对应关系 | [显式拓扑、同批改高、定义与私有分支、WASM 命令、故障回滚](../tests/test_formo_model_dimension_anchors.py)及[重合件、嵌套路径、损坏引用和文件往返](../tests/test_formo_model_dimension_files.py)。[共享子件](../tests/test_formo_model_stage_review.py)仅在后继唯一时重新绑定，歧义时保留静态位置。覆盖[跨批次读回和历史组 ID](../tests/test_formo_model_dimension_batch.py) | [原生 FM](../tests/test_formo_model_dimension_native.py)要求版本 1，拒绝旧式坐标绑定、散几何和未核实引用。[成面与拉伸](../tests/test_formo_model_dimension_profiles.py)限可验证的独立线框或轮廓，按构造次序传到底面。不推断共享组件或带独立属性的边面 |
| 组件写范围 | 可用 | [分离单件、整份定义、撤销重做和重开](../tests/test_formo_model_component_topology.py)、[MCP 插件与直接命令](../benchmarks/results/reuse/sdk-components-1/README.md) | 独立父组下允许[嵌套单件](formo-api.md#独立编辑一个嵌套组件)，跨层整定义编辑仍受保护。定义重新归属时无法证明来源的旧句柄返回 `stale` |
| 持久化 | 可用，范围有限 | [版本化数据](formo-api.md#版本化记录与依赖)、[资源及依赖](formo-api.md#插件资源库与资源包) 共用历史。[缺失、重装、受损输入、回滚与中断恢复](../tests/test_formo_record_versions.py) | 扩展到后台任务取消、文件替换中断和更多实际插件 |

## 从读取到确认

1. 宿主选择一个会话。由公开 SDK 声明可用入口、类型和最小权限。文档和网络参数都无权指定本机插件路径、授权自己、选择另一份历史或绕开宿主。
2. 插件只按需要的路径和范围读数据。返回原始点边面、局部坐标与世界变换。一次请求内共享定义只编码一次。局部查询不应把整个模型序列化给插件。
3. 插件在私有内存执行自己的 Rust 算法，可以生成报告、临时预览或模型步骤。允许有界的中间拓扑。正式文档与几何始终由宿主和 `formo_core` 管理。
4. 确认前核对文档、修订、入口、插件和授权，校验输出、几何、材料、图层、资源与依赖。宿主提交期间不执行第三方回调。事务失败时不得留下局部成果、模型事件或撤销记录。成功编辑只入栈一次。提交后的观察器从已确认记录独立接收通知，通知失败不能改变提交结果。
5. 分别验证桌面、CLI、MCP 和绑定工作台会话。比较可编辑图、摆放、来源、材料、图层和历史。每次创建产生的新 ID 按创建顺序建立双射，后续操作必须继续指向原对象。

## 事件与空间查询验收

已交付的[模型观察器](formo-plugin-api.md#只读模型观察器)仅处理已确认记录，不接收模型写入回调。桌面运行同一份公开 WASM 示例，通过真实工作台服务验证一批两件只通知一次、合并唤醒后依序补读撤销重做、仅重做过滤、失效与释放。独立和绑定 MCP、绑定 CLI 对照事件页和自定义结果。[宿主](../rust/formo_plugin_host/src/observer.rs)按页推进游标。[跨进程测试](../tests/test_formo_model_notifications.py)覆盖无请求时收到工作台更新、订阅和取消、写权限变化、切换文档、65 次提交后的日志缺口与 Model Info 重放。独立和绑定会话分别[记录提交到补读的整次耗时](../benchmarks/results/reuse/sdk-notifications-1/README.md)。后续验收需要覆盖下表中的其他订阅形式。

[剖切和邻接](../tests/test_formo_model_sections.py)用同一个带孔楼板验证跨入口原图、FM 重开和有向环。在一个事务中先拆面，再按剖切来源拆边，旧句柄被拒后核对回滚。镜像实例、嵌套路径、孤边和多面共边均保留独立来源。[原生用例](../rust/formo_core/tests/sections.rs)另测翘曲面、极值方向和单位换算。

[点与实体的关系](../tests/test_formo_model_containment.py)已用带洞平台和开放面核对批量查询、边界距离、不可判定原因、按需句柄与精简量测。三个方向、镜像、棱台和大坐标分别对照三维绕数、解析轮廓或最近表面。共享定义改高、分离、失败、撤销重做及 FM 重开后复核结果。见[跨入口测量](../benchmarks/results/reuse/sdk-containment-1/README.md)。

[命名空间与活动层](../tests/test_formo_model_observers.py)已验证工作台、CLI、两种 MCP 和真实桌面订阅的精确命中、空页推进、权限、预览失败与历史。见[完整测量](../benchmarks/results/reuse/sdk-event-owners-1/README.md)。

[按摆放读取依赖](../tests/test_formo_model_dependencies.py)核对父容器、嵌入路径、面与边的资源、同一网格的独立摆放、文件重开、晚步失败和撤销重做。[跨进程修订](../tests/test_formo_model_notifications.py)覆盖外部提交、订阅名额用尽、撤权、切文档和退出顶层编辑。工作台只保留有限等待，空页正常推进游标。延迟看[完整分布](../benchmarks/results/reuse/sdk-dependencies-1/README.md)。

[组件定义增量事件与几何特征](../tests/test_formo_model_definitions.py)核对单次更新 5,001 件、分离前后两个原型键、嵌套摆放、孔洞、同批改高后重新查询、镜像及换向、回滚、历史和 FM 重开。通过 [Inspector](formo-api.md#批量几何特征)和 [Model Info](formo-api.md#按组件定义追踪变化)对照直接结果。缓存只复用经过核验的几何及方向，世界坐标按每件重新计算。

[线线、线面与面面求交](../tests/test_formo_model_intersections.py)用同一份带孔楼板核对原图、透孔、共面扣孔和 FM 重开，另测嵌套路径、共享定义镜像、非流形共边、孤边、批内拆面、过期回滚和历史回放。[原生测试](../rust/formo_core/tests/intersections.rs)覆盖斜线、共线、相切、翘曲及精度不足。验收保留[七条调用路径的原始记录](../benchmarks/results/reuse/sdk-intersections-1/README.md)，区分插件燃料和正式请求耗时。

下列用例用于验收新增能力，执行进度以页首表格为准。现有回归作为基础对照。工具指针采样和事务通知分别验证。无界面入口验证模型记录，不假定存在窗口。

| 用例 | 对照与通过条件 |
|---|---|
| 快照与追赶 | 在初始清单翻页时插入提交，遇到版本冲突重取快照。快照完成到开始订阅之间再提交，补读后既无遗漏也无重复副作用 |
| 过滤与依赖 | 连续两笔不匹配后再命中，检查空页游标仍前进。用同笔移动 A、改色 B 和只改一层可见性的样例，核对事务主题、直接 ID 与间接受影响范围。更换条件或权限后不得漏读或越权 |
| 提交和通知失败 | 分别模拟提交前失败、提交成功后观察器报错、重连重送。前者整批回滚，后两者原始回复、历史与修订不变。撤销和重做各产生一条新记录 |
| 积压和退出 | 两个插件互相触发写入时能终止循环。慢订阅者不阻塞提交或其他订阅者。超出日志窗口后明确要求重新同步。取消、换文档、卸载和撤权后拒绝排队任务的写入 |
| 瞬时交互 | 高频导航可合并到最新一帧，其他窗格不受影响。切换选择和隐藏结果不入历史。[正式外观设置](../tests/test_workbench_appearance.py)仍可按原行为保存和回放 |
| 身份与几何 | 对照[嵌套成员](../tests/test_formo_model_members.py)、[射线](../tests/test_formo_model_rays.py)和[捕捉](../tests/test_formo_model_snap.py)。覆盖共享定义、不同路径、镜像、重合实例及歧义，命中可回到原摆放。遇到不支持的身份须明确拒绝 |
| 边界与排序 | 用孔边、公共边、同面剖分缝、共线交叠、等距点、相切、孤边、开放面和非流形交叉对照直接计算。核对单位、容差两侧、数量、顺序和无法判定的情况 |
| 索引与事务 | 依次查询、移动一件、改共享定义、分离实例、再查询。分别令末步失败、提交后撤销重做、保存重开。与独立重建的索引结果对照，记录构建时间、复用范围和峰值内存 |

## 子元素身份与来源

当前 `read_meshes` 中的定义、顶点、边、面、环和角点序号只在一次读取中有效。渲染三角形、屏幕拾取缓存、私有指针和枚举次序不适合跨修订引用。一个子件由根摆放和完整路径限定。共享定义与摆放必须分开记录，独立化一个实例不应改动其余实例。

`read_meshes` 已提供路径、来源及有序图句柄。`resolve_elements` 可沿变更链复核点、边、面。局部编辑按以下条件验收。

| 变更 | 所需结果 | 拒绝或失效边界 |
|---|---|---|
| 拆边 | 按原方向插点，更新所有相关外环和孔环。两个子边可追溯到原边，保留适用的软边与隐藏标志 | 分点超出开区间、超过存储精度或靠近已有点时整批失败。旧边出现多个候选时报告歧义 |
| 拆面 | 两个子面都追溯到原面，保留每个角点及可分配的孔，显式标出新增边 | 对角线穿出面、接触孔、重复已有边或切掉用户指定边时拒绝 |
| 合面 | 只处理选定的公共边，两个来源面指向合成面，旧公共边失效 | 邻接不是两个相反使用的共面外环、拓扑不合法或属性有歧义时拒绝 |
| 移点或重建 | 指向未变化子元素的引用应可核对。无法证明对应关系时要求重新选择 | 禁止按最近坐标、同名对象、容差内相似形状或复用下标静默改绑 |
| 资源和联动 | 面两侧材质、图层、UV、曲面来源、自定义字段、标注与 BIM 关系须随同可追溯编辑提交 | 暂时无法保留的属性使该编辑不可用，整批回滚。仅查询不应把合法自由几何判为错误 |

跨会话恢复必须从已读文件绑定新的运行会话，旧会话授权和回调均失效。文件中的长期身份与当前文档修订各有用途。先验证文件来源、对象路径、定义和子元素身份，再接受新修改。一个来源对应多个目标时，由调用者消除歧义。来源消失时返回明确状态。

## 工具生命周期

[当前工具宿主](../rust/formo_plugin_host/src/tool.rs)处理激活、输入、反馈及一次明确提交。[桌面适配](../rust/formo_workbench/src/plugin_tools.rs)从现有事件路径采集输入。拾取返回对象和命中要素，推断返回吸附点及依据。轴锁、数值输入和手柄状态允许跨帧保留。无界面调用只需同一算法所需的参数。

验收同时覆盖连续移动、键入长度、修改方向、拖动手柄、取消、二次确认和文档修订变化。激活时绑定插件、入口、文档、编辑路径和授权。切换文档、撤权、失效、卸载、关闭或插件失败后应释放预览与计算，丢弃迟到结果。桌面已支持本进程内的卸载和撤权。工具和提供器在 WASM 执行分片间检查失效，输入满队列不阻挡取消。窗口失焦即取消，即使同帧重新取得焦点也不提交旧确认。已送入引擎的操作正常完成或回滚。工具实例在激活期间保留私有状态，事件按序校验。[真实会话回放](../benchmarks/results/reuse/sdk-topology-2/README.md#工具生命周期)含连续预览和确认。独立后台队列、重新启用插件和多文档切换仍待接入。

## 插件记录与升级

公开数据按插件命名空间隔离。插件不能以参数冒充其他模块。原生文件读取器只打开能完整保留的文件。遇到未掌握的文件结构时停止写入并交给现有工作台。缺失插件时，普通几何和可保留的未知字段与资源随文件继续保存，不自动运行代码。

[楼层表升级](formo-plugin-api.md#升级旧楼层表)已使用显式的源版本和目标版本。先读取受权命名空间，再将迁移和依赖变更绑定到同一文档修订。旧表从 0 升至 1，后续同版本更新或逐级上升。跳级、降级、跨插件越权、依赖缺口或版本冲突都会保留原值。重复升级不新增对象和历史。把升级、资源更新与建模放在一批时，一次撤销和重做同时恢复几何、字段和资源索引。[128 层和大记录实测](../benchmarks/results/reuse/sdk-records-1/README.md)按入口单列。

[恢复试验](../tests/test_formo_record_versions.py)在发布中、提交后生成新恢复点前和新恢复点完成后分别强制退出测试子进程。用工作台和原生 CLI 检查最后一份完整快照中的几何、数据版本和资源。该结论限于已同步的工作台恢复点，尚未模拟磁盘断电或写入中断的文件系统。

## 资源预算和测量

普通命令、查询扩展和实时交互分别记录成本。首先核对业务结果、失败率与内存，然后按[项目规则](../AGENTS.md#performance-optimization)比较相同工作量和次数的最快有效整次样本。保留全部记录和排除理由。末轮收益低于 15% 就转下一个功能。正确性、文件和授权检查照常完成。
