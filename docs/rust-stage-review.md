# Rust 迁移阶段审查

[文档导航](development.md) · [桌面交互验收](desktop-interaction-audit.md) · [独立版使用与限制](rust-standalone.md)

## 0.1.0 Alpha 发行基线

[公开预发布标签](https://github.com/LeoSasion/formo/releases/tag/formo-0.1.0-alpha)指向 `0e04f327`。[PR #16](https://github.com/LeoSasion/formo/pull/16) 合并到主分支的提交为 `22054cb0`。两者相差旧文件修复测试、跟踪样本准备和 WASM 取消测试，未改变已发布的桌面程序。主分支的[持续集成记录](https://github.com/LeoSasion/formo/actions/runs/52621940181)与干净 Windows 实机验收分开记录。

以下各节按当次审查的工作树记录。“未提交”指审查开始时的状态。`D:/formo-validation-9e7c13bc/` 下的链接仅在原验证机可用，公开仓库不包含这些模型、截图与日志。

## 2026-12-30 · `22054cb0` 后的代码与文档整理

- [开发导航](development.md)与[架构说明](architecture.md)区分独立桌面、服务模式与旧 Qt 入口。构建示例从 Cargo 查询输出目录。核对了 18 组双语命令、9 个 CLI 示例和 15 组新旧版本 MCP 请求。
- 原生 FM 按块比对重编码结果，保留旧 Qt 文件的等价性校验。绘制尺寸时只复制显示所需的字段。MCP 复用已解析的参数，分别检查原始行长和参数序列化后的字节数。插件注册仍检查完整的观察者模式。
- 常规内核 1,184 项、工作台 1,856 项、其余 Rust 工作区 66 项通过。用本轮编译的扩展通过 1,688 项 Python 集成测试，另验 7 个真实插件。32 项离屏与渲染相关检查通过，包含 DX12 独显与软件适配器的独立用例。详见[多选、框选与后台回放](desktop-interaction-audit.md#review-22054cb0)。本轮为本地开发构建，公开预发布版仍指向 `0e04f327`。

<a id="2026-12-30--未提交改动的修复与复测"></a>
## 2026-12-30 · 合并前修复与复测

- 从 `aa8d41f8` 加原工作区出发，处理[审查报告](D:/formo-validation-9e7c13bc/review-20261229-1354/review.md)中的 28 项及共享编译缓存串用问题。保留原始选择和临时绘图支承的区别，按输入顺序处理退格、阵列、取样和取消。局部组件、焊接、插入和重排在历史及重开时保留场景、图片变换、资源和定义。无法保真的操作在写入前拒绝。
- 复核了隐藏行与可见支承并存、同帧重新聚焦输入法候选、替换人物为另一张朝向相机的图片等边界。原审查中要求接受超精度人物的探针不符合精度约定。改验保存前拒绝、有效窄图可用、旧设置提示并回退。旧扩展未声明支持多个父级变化时先要求重新同步。
- 常规测试通过 1,181 项内核、1,851 项工作台及 63 项其余工作区检查。32 项离屏渲染、8 项旧服务兼容、7 个实际 Rust 插件的定向检查均通过。修正了仍按旧红色判定选中轮廓的测试，保留深度、材质及遮挡断言。Web 目标编译通过。共享缓存切换 A、B、B、A，重复构建 B 无重编译，切换时只重编译验证用的两个本地包。
- Windows DX12 独显后台全量回放通过 346 个具名套件及最后的建模流程。四个剪贴板片段已包含在完整剪贴板套件中。后续增量首轮 12 项通过，组件替换遇到残留搜索词。修正回放自身，去掉对长椅场景的依赖，相关及剩余 4 项通过。单客户端串行，成功轮次均报告未获得系统焦点。中断轮只有启动保护记录。
- 最终开发版 CLI 重开房间后将门洞缩小 50 毫米，核对 32 点、49 边、18 面和六条射线。插件与原生输出一致。详见[双语检查表](desktop-interaction-audit.md)、[本地证据](D:/formo-validation-9e7c13bc/fixes-20261230-0349/checks.md)和[开发版目录](D:/formo-validation-9e7c13bc/fixes-20261230-0349/trial-final/)。桌面输入来自专用回放程序。真人键鼠和输入法、干净系统、非 Windows 后台拒绝的实机验证及发布验收仍未执行。

## M401 · 再炸开最后一个组件外壳，原地修正圆的段数

- 所有副本已炸开且子件仍完整、同序、同源时，单独选中最后一个外层，按 Ctrl+Shift+G。取出的子件继续联动。多壳首件、显隐变化、锁定和受引用的摆放仍受保护。
- 贴面画圆沿用的段数不合适时，定心后即可看到允许范围。输入 24s 回车，再输入半径，无需重新定心。
- 两项均先复现失败。修复后 19 项内核及 39 项无窗口工作台输入测试通过。 集成源码为 f0e76aa5a441ebf35a9628053e66d90d821b9f7b.

## M399–M400 · 八项建模流程与验证边界

[M400-20261228-023649](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M400-20261228-023649/formo_workbench.exe) · [guide-room.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M400-20261228-023649/guide-room.fm) · [cabinet-task.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M400-20261228-023649/cabinet-task.fm) · [plate-task.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M400-20261228-023649/plate-task.fm) · [array-task-array.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M400-20261228-023649/array-task-array.fm) · [furniture-task.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M400-20261228-023649/furniture-task.fm) · [roof-task.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M400-20261228-023649/roof-task.fm) · [release-copy.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M400-20261228-023649/release-copy.fm)

- M400 在原生工作台恢复 T 默认辅助线，Ctrl 在辅助线、辅助点和仅测量之间循环。F 在可见的简单凸面上向内偏移。双击可复用本项目上次成功的偏移值。C 先绑定原面，P 按对面深度贯通。所有改动仍交给同一个 formo_core 文档和事务历史。
- 多面偏移不跨孔、不外扩。圆孔限独立、未缩放、无保护的直边板件，12 至 256 段，须保留完整圆周且可直达对面。只验一次贯通，不含盲孔、二次开孔或复杂曲面。独立圆和垂直相交圆保留原路径。M399 可对符合条件的共享副本只解开外壳，子件仍联动。原始持有者和复杂嵌套继续受保护。
- 无窗口。试验先复现立方体侧面偏移被拒和新增圆边重复。修正后内核偏移 10 项与圆孔 3 项通过。工作台圆与偏移 12 项、常用交互 53 项通过。M399 的 18 项内核和 34 项输入通过，关联输入 469 项通过，6 项忽略。各筛选有交集。
- 桌面增量。32 套通过，113 张截图，50 份 FM。其中 43 份与既有样本归一化一致，7 份新增。柜门前两次回放分别点到不可见按钮和仍在滚动的按钮，均未到焦点终检。现经滚动、稳定等待和点按完成。板件先在形状套件输入低段数，再经数值框指定 24s。未改用户偏好。
- 后台全量。344 套和 76 步建模连续通过，451 份 FM 与此前 444 份和本轮 7 份基准逐项归一化一致，记录 858 张截图。日志中有 56 次后台帧间隔达到 1 秒，最长 11.48 秒（阶段 7975）。这是后台回放的间隔，不能推断前台响应时间。
- 本地开发机 Windows 后台原生输入回放，Dx12，NVIDIA RTX PRO 6000 Blackwell。首显前透明置底、鼠标穿透和无焦点检查通过。独立调试版另行构建，配套 CLI 只读打开 194 份 FM，目录哈希未变。普通鼠标、其他显卡、干净系统和发行包未验。未发布。

[柜门取色](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-023100/cabinet-task-paint.png) · [重开的板件](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-023130/plate-task-reopened.png) · [全量日志](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-023215/log.txt)

- 本轮使用相同起点 4ea82dd98753 的三个独立开发目录。主线集成的最终 Rust 快照为 4dac4e6cb1e31034ac8eab447e8910a94a397922。测试队列始终单客户端。保留原工作区改动、逐次删除确认和 Alpha 范围。
- F 复用 offset::contour 和 inset::apply，重新校验面的可见性、轮廓和原控制。后续内偏会破坏现有控制时整笔拒绝。C 把原面、当前句柄和局部圆周传给 inset_circle，重用已有分面生成的边。每次贯通按有向环和相邻四边形验证两端，重开时复核对面和实际行程。原圆周编号保留，出口另编号。未新增依赖。
- 任务 1 和 2 共用 guide-room。第 5 项从一组相邻面及辅助点开始。第 6 和 8 项共用一份带尺寸底座和已涂装双面板的家具项目，验证已有引用保留。第 3 项的色板为预置。第 7 项的 E 确认仅作用于回放自建的临时 FM。
- 本地独立调试版 SHA-256 为 EBF7F87493AC52BFDD1ED0737916598EE329F2498D1CE50D8CE2E94D4BC3FDB4。回放构建为 FED129D441A7E8DBD2685917720F8B532D58ABC64E9A67C321C0B324721A178C。空间不足时对本次验证目录中的闲置编译产物使用 NTFS 无损压缩并逐文件核对，见 M399 和 M400 的 ntfs.csv 记录。历史输入、无窗口筛选、后台回放和只读打开分别留证。

[M399-core-before](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M399-core-before.log) · [M399-core-current](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M399-core-current.log) · [M399-inputs-current](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M399-inputs-current.log) · [M400-face-offset-before](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M400-face-offset-before.log) · [M400-face-offset-guard](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M400-face-offset-guard.log) · [M400-circle-initial](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M400-circle-initial.log) · [M400-circle-edges](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M400-circle-edges.log) · [M400-circle-inputs](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M400-circle-inputs.log) · [M400-eight-controls](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M400-eight-controls.log)

## M398 · 与散边、散面一起封组，撤销后保留移动基点

[M398-20261228-014339](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M398-20261228-014339/formo_workbench.exe) · [wrap-shell.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M398-20261228-014339/wrap-shell.fm) · [mixed](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-014212/wrap-shell-mixed.png) · [wrapped](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-014212/wrap-shell-wrapped.png) · [reopened](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-014212/wrap-shell-reopened.png) · [released](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-014212/wrap-shell-released.png) · [local](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-014212/wrap-shell-local.png) · [local-undo](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-014212/wrap-shell-local-undo.png) · [linked](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-014212/wrap-shell-linked.png)

- S11an–S11ap。选一个符合 S11am 的独立组件，按 Ctrl 加选散边、面或完整散件后按 **Ctrl+G**。解开普通外组时保留原组件和直属子件。撤销封组后按 **M**，仍会沿用原来点中的位置和主选顺序。保存的场景若只隐藏待接合网格的一侧，会阻止这次接合。
- 无窗口。修复前，含子件组件的整件或局部封组被拒绝。另复现了接合后丢场景遮罩、边中点跳至端点和主选顺序变化。定向 16 项内核通过。加上场景遮罩保护前后的关联测试分别 229、182 项通过，库测试 15 项通过。工作台前一轮 464 项通过，修正落点后定向 31 项及扩大后 466 项通过，6 项按原设置忽略。各组有重叠。
- 后台增量。51 步覆盖封组、撤销重做、保存重开、解开外组、面中心加选组件、撤销再按 M、Esc 取消和恢复存盘状态。另 23 套通过，共 120 张截图，24 份旧 FM 归一化一致。CLI 只读核对 187 份 FM，文件未变。DX12 NVIDIA RTX PRO 6000 Blackwell，首显前透明置底、鼠标穿透、未获系统焦点。[大类全量](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-014541/log.txt)一次连续通过 337 套及 76 步建模，444 份归一化 FM 一致，813 张截图，含大纲筛选与图层标记。Dx12，RTX PRO 6000 Blackwell，首显保护和无焦点检查通过。 普通鼠标与干净系统仍待验。

[qa-20261228-014212](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-014212/log.txt) · [qa-20261228-014235](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-014235/log.txt) · [core-before](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M398-core-before.log) · [core-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M398-core-related.log) · [visibility-before](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M398-visibility-before.log) · [visibility-after](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M398-visibility-after.log) · [core-after-mask](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M398-core-after-mask.log) · [core-lib](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M398-core-lib.log) · [inputs-suite](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M398-inputs-suite.log) · [inputs-anchor-before](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M398-inputs-anchor-before.log) · [inputs-anchor-current](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M398-inputs-anchor-current.log) · [inputs-after-anchor](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M398-inputs-after-anchor.log) · [CLI](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M398-read-only.json)

- 源码检查点 4ea82dd987539dbbf127e13d63197805d2902edc。顶层放置与新提取网格在 Regroup::plan 同一步核验，外壳和叶定义不交接。接合前核对保存场景的原 UID 遮罩。保留同一历史和事件，撤销才恢复已核验的鼠标落点。共享外壳仍需先独立化，普通组内二次套壳和跨父组操作未开放。
- 验证盘只对生成的旧调试构建、测试副本和闲置缓存做无损 NTFS 压缩，逐文件核对哈希，见 M398-*-ntfs.csv。首次扩大测试指向错误的隔离目录，修正后从正确快照重跑。
- 接续先复查期间改动，核验全量回归证据，继续按清单审查已确认的旧版能力。保持增量优先、同一时刻只运行一个后台客户端，保留逐项删除确认，不发布。

## M397 · 炸开独立组件的最外层

[M397-20261228-012921](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M397-20261228-012921/formo_workbench.exe) · [release-shell.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M397-20261228-012921/release-shell.fm) · [peer](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-012438/release-shell-peer.png) · [released](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-012438/release-shell-released.png) · [release-undo](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-012438/release-shell-release-undo.png) · [reopened](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-012438/release-shell-reopened.png) · [sheet-moved](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-012438/release-shell-sheet-moved.png) · [move-undo](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-012438/release-shell-move-undo.png)

- S11am。选中一个已独立的顶层组件，按 **Ctrl+Shift+G** 或右键选 **炸开组件**，只去掉最外层。直属子件保持封闭并自动选中。撤销恢复外层和父件选区。共享组件需要先独立化。外层自带几何、子件另有共享、存在受保护引用或可能改变已保存场景显隐时拒绝。
- 无窗口。原先用例在解开外层时被拒绝。修复后内核定向 13 项、关联集成 142 项和库测试 15 项通过，覆盖原组件和其他实例隔离、遮罩、图层、引用和完整文件往返。工作台定向 9 项、扩大后 460 项通过，6 项按原设置忽略。范围有重叠。
- 后台增量。53 步覆盖右键独立化、保存重开、一次炸开、撤销重做、再保存重开、按 M 移动子件 125 毫米并撤销。另 26 套通过，共 126 张截图，27 份旧模型归一化一致。组内改层等截图返回并核对原坐标的三行标记后才发撤销。DX12 NVIDIA RTX PRO 6000 Blackwell，首显前透明置底、鼠标穿透、未获系统焦点。CLI 只读核对 186 份 FM，内容未变。普通鼠标及干净系统待验。

[qa-20261228-012438](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-012438/log.txt) · [qa-20261228-012458](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-012458/log.txt) · [core-before](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M397-core-before.log) · [core-current](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M397-core-current.log) · [core-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M397-core-related.log) · [core-lib](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M397-core-lib.log) · [inputs-release](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M397-inputs-release.log) · [inputs-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M397-inputs-related.log) · [CLI](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M397-read-only.json) · [Panels](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-003105/member-layer-Panels.png)

- 源码检查点 38061415856bc2d427cd0134900376b5e03b5b97。候选和提交共用一次完整族检查。无自带网格的私有外壳退休时记录定义变化，直属叶按原顺序提升并保持组件身份。没有改变共享定义内部编辑、混选解组和命令行配方权限。首次隔离编译缺本地依赖目录，按同一检查点补全后离线通过。
- M395 的旧截图显示 Panels 在第 2 行，撤销后该位置为 Trim。改为冻结三处物理坐标，等待截图返回并逐个核对，再放行 Ctrl+Z，超时仍失败。仅压缩验证盘 38 份闲置编译缓存，逐文件核对哈希，见 M397-*-ntfs.csv。
- 接续时先核对期间改动，再看 S11an 私有组件与散件一起封组、解开普通外组和保存重开。继续单客户端后台增量。完成组件外层这一类后做全量，保留逐次删除确认。不得抢焦点或发布。

## M396 · 让旧组件和直属子件一起独立

[M396-20261228-005521](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M396-20261228-005521/formo_workbench.exe) · [unique-shell.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M396-20261228-005521/unique-shell.fm) · [menu](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-011403/unique-shell-menu.png) · [detached](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-011403/unique-shell-detached.png) · [undo](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-011403/unique-shell-undo.png) · [redo](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-011403/unique-shell-redo.png) · [reopened](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-011403/unique-shell-reopened.png)

- S11al。单击旧组件内可见的面选中整个组件，右键选 **独立化组件**。外层和直属子组件一起解除与其他实例的共享，保留编号、名称、位置和材质。仅限顶层、外层本身没有几何、直属子件都是叶组件且对应关系明确的一套。先取消伴选。独立化后仍不能进入外层组件内部编辑。
- 无窗口。改前两项内核用例复现拒绝。改后定向 7 项、关联集成 142 项和库测试 15 项通过，覆盖第一件、后放件、连续拆分、引用、撤销重做和重开。工作台菜单定向 12 项通过，扩大后 309 项通过，5 项依原设置忽略。范围有重叠。
- 后台增量。右键独立化、撤销重做、保存关闭重开与重新拾取 36 步通过。另 28 套通过，共 111 张截图，29 份旧 FM 归一化一致。CLI 只读核对 185 份 FM，内容不变。
- M395 多组解组全量。首次通过 166 套后大纲筛选第 21 步失败。单独重放和第二轮均通过该项。第二轮通过 282 套后在 member-layer 第 35 步中断。原图 Panels 的标记在第 2 行，撤销后 Trim 移到这里，截图回包时用到了撤销后的坐标。相同构建从上一套接续，53 套通过。分段去重覆盖 334 套及建模 76 步，786 张截图，441 份模型归一化一致。尚无一轮连续通过，首次筛选失败原因待确认。M396 回放先等待筛选结果行位置稳定，再按一次 Ctrl 单击并核对两项选区。均用 DX12 和 NVIDIA RTX PRO 6000 Blackwell，首显前透明置底、鼠标穿透。接续段和增量记录了最终无系统焦点检查，中断段未到终检。普通键鼠和干净系统仍待验证。

[qa-20261228-011403](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-011403/log.txt) · [qa-20261228-011419](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-011419/log.txt) · [qa-20261228-001451](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-001451/log.txt) · [qa-20261228-003001](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-003001/log.txt) · [qa-20261228-003105](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-003105/log.txt) · [qa-20261228-010216](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-010216/log.txt) · [core-before](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M396-core-before.log) · [core-limits-source](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M396-core-limits-source.log) · [core-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M396-core-related.log) · [core-lib](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M396-core-lib.log) · [inputs-current](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M396-inputs-current.log) · [inputs-menu](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M396-inputs-menu.log) · [inputs-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M396-inputs-related.log) · [CLI](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M396-read-only.json) · [M395](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M395-20261228-001206/full-evidence.json)

- 源码检查点 a6cc41177f83841d728caee8cfc1b4888355dad9。原生 formo_core 在同一事务内处理外层与叶定义。首件按整个系列计算放置变更，其余按目标计算，候选和提交共用 65,536 个节点、255 个直属子件、8,192 个放置变更和已有网格及属性预算。外部共享、重复子定义、附着尺寸或记录、受保护面及隐藏层均保守拒绝。
- 首次菜单测试在滚动时只识别“仅复制几何”，补认已有单件“复制”入口。修正超限用例中旧场景引用后重跑。仅对验证盘中 15 份早期调试程序和 21 份闲置测试缓存做无损 NTFS 压缩，核对哈希，见 M396-archived-builds-ntfs.csv、M396-prior-builds-builds-ntfs.csv、M396-test-cache-ntfs.csv。
- 接续前核对期间改动。下一步 S11am 单件外壳炸开。保留共享、场景显隐、图层和引用检查。继续后台单客户端增量，功能大类结束后全量。禁止前台、发布和未确认删除。

## M395 · 批量解组时保留内层组

[M395-20261228-001206](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M395-20261228-001206/formo_workbench.exe) · [mixed-nested.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M395-20261228-001206/mixed-nested.fm) · [mixed](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-001028/mixed-nested-mixed.png) · [released](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-001028/mixed-nested-released.png) · [undo](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-001028/mixed-nested-undo.png) · [moved](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-001028/mixed-nested-moved.png) · [reopened](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-001028/mixed-nested-reopened.png)

- S11ak。多选顶层普通组后按 **Ctrl+Shift+G**，只去掉最外层。子组保持封闭，内部组件继续共享定义。新选区只含释放出的直属成员。撤销恢复原组和伴选。共享实例位于其他组内时，也检查它的上级和引用。
- 无窗口。修正一条旋转后标注方向无效的样本后，改前 4 项内核和 2 项工作台用例均复现限制。改后新增 4 项内核和 1 项外围实例测试通过，关联集成 118 项和库测试 10 项通过。工作台定向 39 项、扩大后 222 项通过，3 项按原设置忽略。另测移动与旋转手柄等 17 项通过，范围有重叠。
- 后台增量。首次与诊断回放均在第 42 步发现测试基点命中旋转手柄。保留手柄行为，调整基点并检查移动手势与完整输入。重跑 55 步和另 30 套均通过，121 张截图，31 份旧模型归一化一致。DX12 NVIDIA RTX PRO 6000 Blackwell 独显，首显前透明置底、鼠标穿透、未获系统焦点。CLI 只读核对 184 份 FM，文件名与内容不变。多组解组全量回归在本检查点仍在执行。普通键鼠和干净系统待验。

[qa-20261228-001028](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-001028/log.txt) · [qa-20261228-001055](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-001055/log.txt) · [qa-20261228-000532](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-000532/log.txt) · [qa-20261228-000821](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-000821/log.txt) · [qa-20261228-001451](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261228-001451/log.txt) · [core-baseline](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M395-core-baseline.log) · [inputs-before](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M395-inputs-before.log) · [core-current](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M395-core-current.log) · [deep-peers](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M395-deep-peers.log) · [core-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M395-core-related.log) · [core-lib](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M395-core-lib.log) · [inputs-current](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M395-inputs-current.log) · [inputs-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M395-inputs-related.log) · [turn-grips](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M395-turn-grips.log) · [CLI](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M395-read-only.json)

- 源码检查点 487bdffd8fbb15ad9f1ddf96d17092470e5b815e。保持单文档、单个事件与撤销步。255 个直属成员上限不重复计算后代，整批后代共用 65,536 次遍历额度。共享定义按原始树和最终顺序一次核实，再交接给新持有者。仅散几何参与接合。保护检查覆盖相关实例的祖先、图层、子元素和记录，隔离的无关分支可保持锁定。组件容器、地形、文字和图片未开放批量解组。
- 修复全量中混合组件与剪贴板样本重名。当前解组样本为 explode-families.fm，归一化核对 M394 的 mixed-families.fm，旧构建原样保留。仅对验证盘 8 份闲置测试缓存和 14 份早期独立调试程序做 NTFS 压缩，逐文件核对哈希，记录见 M395-test-cache-ntfs.csv、M395-archived-builds-ntfs.csv。
- 接续先核对暂停期间变更，复查全量 qa-20261228-001451 的完成状态和分开的两份样本。下一项 S11ac 旧组件容器独立化。继续单客户端后台增量，禁止前台、发布和未确认删除。

## M394 · 按整批解组后的顺序恢复组件定义

[M394-20261227-234614](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M394-20261227-234614/formo_workbench.exe) · [mixed-families.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M394-20261227-234614/mixed-families.fm) · [wrappers](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-234446/mixed-families-wrappers.png) · [released](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-234446/mixed-families-released.png) · [undo](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-234446/mixed-families-undo.png) · [linked](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-234446/mixed-families-linked.png)

1. Qt 400d6bda^ 的 core/history.py 只解除一层父级。Rust 原先为每个父组分别预测释放结果，无法证明多组间共享定义的归属。本轮复用 formo_core 的 inspect_family、families::resolve 和根层位置恢复逻辑。按原文件顺序计算首个根层实例和仍留在组内的首个实例。保持鼠标选取的顺序用于变更记录和选择。没有新增格式、依赖或建模算法。
2. 先逐项核实各成员的世界位置，再按定义去重复核原始树、同伴和祖先，共用 65,536 个放置记录的检查额度。在执行前统一核对所有受影响根对象的插件引用。全部就位后再更新定义。模拟接合、正式提交和历史回退共用这条路径。仅散网格参与焊接。晚期接触失败后核对原 FM 和共享关系，未提交多余事件。
3. 测试复用 mixed-instance 的历史和重开步骤，mixed-families 把两个实例分别封入普通组。检查同定义全部嵌入、两种定义交错、组外同伴、锁层、插件引用、双面涂装、尺寸、圆弧和圆柱边界。占用空间较大的旧验证产物继续使用可逆 NTFS 压缩，核对 [13 个本地构建](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M394-archived-builds-ntfs.csv) 与 [20 个内核测试缓存](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M394-test-cache-ntfs.csv) 的文件哈希，未删除文件。
4. 待办。S11ab 独立子组需要保留子件层级与嵌套共享关系，不能直接移除限制。S11ac 旧版独立化递归拆分子网格，FM 能表达父子各层共享状态，现有独立化只支持叶组件。S11ah 直接炸开组件仍待实现。Alpha 范围未变。

- 无窗口。改前 8 项内核测试中 5 项失败，6 项输入测试中 3 项失败。改后含新增圆弧和圆柱身份检查的 9 项通过。关联内核集成测试 109 项、库测试 10 项通过。工作台定向 35 项通过，扩大到相关场景后 218 项通过、3 项忽略。各轮有重叠。
- 后台增量回放 1 套新增、29 套关联，115 张截图、30 个既有模型归一化比对一致。新增用例核对 47 步输入、撤销前后选中顺序、重开后的实例绑定与移动。左件不动，右件沿 Y 移动 125 毫米。CLI 只读检查 183 个 FM，文件名和哈希未变。DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，首显前透明置底、禁止激活、鼠标穿透，无系统焦点。普通键鼠、发行包和干净系统仍待验。

[qa-20261227-234446](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-234446/log.txt) · [qa-20261227-234502](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-234502/log.txt) · [inputs-before](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M394-inputs-before.log) · [core-before](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M394-core-before.log) · [core-extended](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M394-core-extended.log) · [inputs-current](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M394-inputs-current.log) · [inputs-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M394-inputs-related.log) · [core-lib](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M394-core-lib.log) · [core-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M394-core-related.log) · [CLI](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M394-read-only.json)

## M393 · 多组解组的选择、共享实例与历史（含 M392）

[M393-20261227-232622](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M393-20261227-232622/formo_workbench.exe) · [mixed-many.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M393-20261227-232622/mixed-many.fm) · [mixed-corner.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M393-20261227-232622/mixed-corner.fm) · [mixed-instance.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M393-20261227-232622/mixed-instance.fm)

1. Qt 400d6bda^ views/main_window.py:5855–5869 仅对选中的组执行命令。大纲 views/outliner.py:3099–3157 的同层批量操作一次撤销。沿用 Rust 单文档事务，app.rs 按原序核对目标，native.rs 只接受匹配的解组请求，document/regroup.rs 验证各步、编辑路径与伴选。错序、过期、跨域或丢行整批拒绝。撤销恢复完整边面，避免重新按对象编号扩大局部选择。
2. viewport_parts.rs 区分整件移动和保留显式顶点。大纲、框选和视口点选沿用同一判据。旧组件容器不能按独立组释放，提前给出提示。普通单组与图片原路径保留。
3. 一次只展开一个含叶实例的普通组。families::plan 沿用原有共享定义交接，纯散件组不会改变同定义实例的先后位置。batch/edits.rs 与 regroup/many.rs 阻止第二个此类父组，检查外部同伴、插件、锁层、图片、尺寸和原位置。散几何仍只联合焊接一次。组外同定义实例和受保护的无关几何保持原样。
4. M393 的隔离审查树首次编译漏取资源与测试样例，补齐与集成树相同的输入后才记录失败用例。验证盘继续对 14 个、12 个和 7 个早期本地验证构建启用可逆 NTFS 压缩，分别核验 [M392](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M392-archived-builds-ntfs.csv)、[M393](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M393-archived-builds-ntfs.csv) 和 [M393e](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M393e-archived-builds-ntfs.csv) 的文件哈希。含 [M391](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M391-archived-builds-ntfs.csv) 和 [M393g](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M393g-archived-builds-ntfs.csv) 共 55 个构建，均未删除。仅本地调试构建，Alpha 范围不变。

- 无窗口。M392 在两次对照中分别复现 4 项和 4 项失败。修复后扩大回归 1,323 项通过、3 项忽略。M393 补测 4 项中原先 2 项失败，修复后 32 项定向、496 项关联工作台测试通过，另有 7 项忽略。内核 100 项通过。各轮有重叠。[CLI](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M393-read-only.json) 只读查询 182 个 FM 后文件名和哈希未变。[M392-inputs-before](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M392-inputs-before.log) · [M392-corner-before](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M392-corner-before.log) · [M392-corner-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M392-corner-related.log) · [M392-core-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M392-core-related.log) · [M393-inputs-red](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M393-inputs-red.log) · [M393-inputs-validated](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M393-inputs-validated.log) · [M393-workbench-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M393-workbench-related.log) · [M393-core-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M393-core-related.log) · [M393-order-red-input](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M393-order-red-input.log) · [M393-order-after](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M393-order-after.log) · [M393-order-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M393-order-related.log)。
- [M391](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M391-20261227-224413/full-evidence.json) 旋转矩形大类全量已结束。329 套及默认建模 76 步通过，758 张截图，436 个模型与对应归一化基线相同。解组两批在合并版本做增量验证。[M393a](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-231326/log.txt) 首次在第 18 步误要求撤销后没有边面记录。修正回放后核对原顺序、两个组以及散件的四条边和一个面。[M393c](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-231728/log.txt) 随后发现全选解组再撤销时，组顺序会受对象编号影响。工作台用例复现后，提交时按原选序保留组和散件的拾取记录。首次筛选未启用工作台测试，执行零项，不计入结果。启用后，六种建组次序和位置组合、69 项关联测试通过。3 套新增及 40 套关联回放通过，166 张截图，41 个既有模型与 M391 比对一致。另有 [三套截图补测](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-233035/log.txt)，原回放部分画面显示下一次按键结果，补测将截帧和按键分开。补测取得 16 张截图，3 个模型归一化后与原回放一致。DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，首显前透明置底、禁激活、鼠标穿透，通过无系统焦点检查。普通键鼠、发行包、干净系统待验。[qa-20261227-232429](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-232429/log.txt) · [qa-20261227-232456](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-232456/log.txt)。[mixed-many-undo](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-233035/mixed-many-undo.png) · [mixed-corner-blocked](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-233035/mixed-corner-blocked.png) · [mixed-instance-linked](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-233035/mixed-instance-linked.png)。

## M391 · 旋转矩形的两次 Alt 操作

[M391-20261227-224413](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M391-20261227-224413/formo_workbench.exe) · [rotated-alt.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M391-20261227-224413/rotated-alt.fm) · [pinned](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-223911/rotated-alt-pinned.png) · [baseline](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-223911/rotated-alt-baseline.png) · [relative](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-223911/rotated-alt-relative.png) · [reopened](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-223911/rotated-alt-reopened.png)

1. [SketchUp 桌面帮助](https://help.sketchup.com/en/sketchup/drawing-basic-shapes) 区分底边阶段锁定量角器平面和宽度阶段的临时零线。旧版 400d6bda^ tools/rotated_rectangle.py:160–196、243–244 已有 Shift 暂锁，通用 snapping.py:1686–1702 的 Alt 循环线性推断。本次按用户对齐 SketchUp 的要求补充轻按操作。未固定时仍按 FORMO 习惯用方向键切换平面。
2. drawing_plane.rs 在 0.4 秒、4 个逻辑像素内识别短按。app.rs 的交互守卫在菜单、编辑器、窗口切换时清除本次候选。viewport_dial.rs 从底边的垂面求基线，真实吸附点不变。tool_values.rs 把相对角换为物理倾角后交给原有支承和精度检查。拒绝越界后保留底边和基线，不产生历史。未修改内核、文件格式或 Alpha 发行范围。
3. 验证盘空间维护仅对 15 个早期本地验证构建的可执行文件启用可逆 NTFS 压缩，逐一核对 [SHA-256](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M391-archived-builds-ntfs.csv)，无删除。接续核查多组伴选散边面的解组与历史恢复。

- 无窗口。接入键盘操作前 14 项中 6 项失败。接入后 61 项定向和 192 项关联输入测试通过，范围有重叠。核对反向基线、离面方向、失焦、按住移动、组合键和越界重试。[CLI](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M391-read-only.json) 只读检查 179 个 FM，目录文件名和哈希不变。[inputs-before](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M391-inputs-before.log) · [inputs-validated](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M391-inputs-validated.log) · [workbench-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M391-workbench-related.log)。
- 后台增量回放。新增 43 步及 20 套关联场景通过，46 张截图，25 个既有 FM 与归一化基线一致。均为 DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，首显前透明置底、禁激活、鼠标穿透，无系统焦点。[qa-20261227-223911](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-223911/log.txt) · [qa-20261227-224006](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-224006/log.txt)。本类全量另记于 [qa-20261227-224309](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-224309/log.txt)，本检查点尚未结束。普通键鼠、发行包和干净系统待验。

## M390 · 旋转放置后的原边覆盖

[M390-20261227-222650](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M390-20261227-222650/formo_workbench.exe) · [rotated-placed.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M390-20261227-222650/rotated-placed.fm) · [border](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-222155/rotated-placed-border.png) · [split](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-222155/rotated-placed-split.png) · [picked](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-222155/rotated-placed-picked.png)

1. 首轮 7 项工作台用例有 6 项误拒。内核已找到合法外边，在屏幕三角形上直接要求叉积为零会让局部 3 米至 4.5 米的沿边区间消失，反方向有时仍成功。现在按原始边链、所在实例的拾取编号与实际显示三角形检查覆盖，只有相交区间内的真正相邻侧壁能作共边。反序、镜像、裁剪、局部第三面和前后窄遮挡有独立用例。沿用原来的显示精度及整段视线检查。
2. 用合成方形作为旋转前置，随后走原生工作台输入，检查中点、输入方向、相机、原对象与变换、9 边 2 面、3 条反向共边、底边只出现一次、撤销重做和重开选面。未改变建模命令或文件格式。两轮分别在第 5 和第 4 次内部初始化恢复独显，保留原过程记录。独立读取 FM，局部四角最大误差约 0.00006 毫米，原 30° 变换不变。
3. 400d6bda^ views/viewport/value_input.py:97、209 将 Enter 交给当前工具，tools/rotated_rectangle.py:207、419、542–550 在提交后清空首角。旧版通用数值框未独立重放这条命令。对照 [SketchUp 桌面帮助](https://help.sketchup.com/en/sketchup/drawing-basic-shapes)，Alt 锁定平面和临时基线需单独核对。

- 无窗口。7 项中复现 6 项误拒。修复后 56 项定向和 160 项关联工作台测试通过，2 项独立 GPU 渲染测试按项目设置忽略。内核定向 35 项、关联 27 项通过。各轮有重叠。[CLI](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M390-read-only.json) 只读查询 178 个 FM，目录文件名与哈希未变。[inputs-before](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M390-inputs-before.log) · [inputs-validated](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M390-inputs-validated.log) · [workbench-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M390-workbench-related.log) · [core-places](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M390-core-places.log) · [core-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M390-core-related.log)。
- 增量窗口回放。新增 32 步和 18 套关联场景通过，包含参考图、局部推拉、开窗和连续房间。共 44 张截图，29 个既有 FM 与归一化基线一致。均为 DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，首显前透明置底、禁激活和鼠标穿透，未获得系统焦点。普通键鼠、发行包和干净系统待验。前一大类全量见 M383。[qa-20261227-222155](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-222155/log.txt) · [qa-20261227-222212](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-222212/log.txt)。

## M389 · 普通组改轴与旋转矩形零度

[M389-20261227-221502](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M389-20261227-221502/formo_workbench.exe) · [rotated-axes.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M389-20261227-221502/rotated-axes.fm) · [bearing](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-221157/rotated-axes-bearing.png) · [preview](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-221157/rotated-axes-preview.png) · [drawn](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-221157/rotated-axes-drawn.png) · [reopened](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-221157/rotated-axes-reopened.png)

1. 对照 400d6bda^ tools/rotated_rectangle.py:462–475 和 core/axes.py:90。Qt 用当前红轴投影测角，Rust 原先固定从世界 X 起算。把红轴改成 +Y、绿轴改成 −X 后，输入 0°、30°、90° 均复现偏转。现在第一盘按普通矩形的选轴条件投影，锁轴保留原始方向，四分之一圈用精确坐标交换。第二盘和旋转工具保留原行为。
2. 后台回放用两块合成矩形作前置，框选左面按 Ctrl+G，三击改轴，保存关闭重开。进组输入 `750mm;0` 和 `500mm;0`。单步撤销和重做后退出组，保存关闭再重开。分开读取 FM 和备份，比较组轴、原子件和组外邻件，再用新子件的变换检查世界四边，底边为 +Y，宽度为 −X。首批显卡初始化在第 7 次内部尝试后成功。
3. 重用上轮 CLI，内核生产代码未变。当前输入值按 Enter 时生效，输入中截图只证明提示文字，角度确认后另查几何。原始 30° 放置的内核测试不替代真实视口的贴边拾取和遮挡验证。

- 无窗口。改轴后三个方向复现旧问题，修复后工作台 36 项定向与 150 项关联测试通过，覆盖范围有重叠。内核 6 项通过，补查直通点尺寸、撤销重做、重开和放置旋转后的接触区间。[CLI](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M389-read-only.json) 只读检查 177 个 FM，目录名称及文件哈希不变。[input-baseline](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M389-input-baseline.log) · [inputs-validated](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M389-inputs-validated.log) · [workbench-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M389-workbench-related.log) · [core-axes](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M389-core-axes.log)。
- 增量回放。新增 56 步与 18 套关联场景通过，52 张截图，22 个既有 FM 归一化比对一致。两批均为 DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，首显前透明置底、禁激活、鼠标穿透，均未获得系统焦点。普通键鼠、发行包及干净系统待验。大类全量见 M383。[qa-20261227-221157](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-221157/log.txt) · [qa-20261227-221214](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-221214/log.txt)。

## M388 · 沿原直边分割与散线接触校验

[M388-20261227-220732](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M388-20261227-220732/formo_workbench.exe) · [rotated-border.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M388-20261227-220732/rotated-border.fm) · [preview](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-220237/rotated-border-preview.png) · [split](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-220237/rotated-border-split.png) · [picked](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-220237/rotated-border-picked.png) · [pulled](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-220237/rotated-border-pulled.png)

1. 400d6bda^ 的 tools/rotated_rectangle.py:207、285、401–417 与 core/edits.py:693–730 以拾取平面重建边面。Rust 原先忽略贴边起点，面内起笔只走闭环。首轮 7 项工作台用例有 4 项失败。现复用普通矩形的 InsetRectangle 事务，以实际边环确定原链，显示端检查连续覆盖和遮挡，提交按输入及存储精度复核。任意方向的纯面内分割仍用 InsetLoop。
2. 内核复现单条散线横穿两条新边且没有交点。共用底边之外的三段现在复用 Contacts 检查，拒绝悬空交叉和重叠。测试覆盖顺逆序、旋转放置的水平面与立面、原有直通点、两侧材质、图层、尺寸、分裂引用、单事件和重开。验证通过不表示任意散线都能自动接合。
3. 第二轮发现先锁面后起笔的两个失败，另在 Y=64 米处，输入 ±0.00001° 的端点显示与零度相同，向外画时丢失基边方向。保留首击原面与输入方向后，正交向外和微小转角的行为已分开。独立复读 FM 确认原图从 4 点 4 边 1 面变为 8 点 9 边 2 面，三条共边绕序相反。俯视截图用于核对拾取和轮廓，250 毫米高度由原生模型四根竖边及总计 17 边确认。
4. 新场景在显卡内部初始化第 10 次成功，随后正常回放，另 19 套一次完成。为留出编译空间，对 [15 个旧调试程序](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M388-archived-builds-ntfs.csv) 启用可逆的 NTFS 压缩，逐一校验文件哈希未变。未删除或发布。下一项对照 400d6bda^ core/axes.py:90 与 viewport_dial.rs 的零度取向。

- 无窗口。内核定向 18 项，扩展 255 项通过，另 3 项发行版性能测量按原设置跳过。关联内核 27 项通过。工作台定向 48 项、关联 204 项通过。各轮有重叠。[CLI](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M388-read-only.json) 只读打开 176 个 FM，调试目录的名称和文件哈希不变。[core-before](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M388-core-before.log) · [inputs-before](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M388-inputs-before.log) · [inputs-checked](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M388-inputs-checked.log) · [inputs-probe](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M388-inputs-probe.log) · [inputs-validated](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M388-inputs-validated.log) · [workbench-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M388-workbench-related.log) · [core-checked](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M388-core-checked.log) · [core-extended](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M388-core-extended.log) · [core-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M388-core-related.log)。
- 增量回放。新增 46 步，从空白画面到贴边分面、撤销重做、保存关闭、重开后按 P 推拉 250 毫米并撤销。另 19 套包含同一圈墙的开窗、相邻墙落地洞及联动移动。38 张截图，34 个既有 FM 归一化后与历史基线一致。两批均使用 DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，首显前透明置底、禁激活和鼠标穿透。均未获得系统焦点。普通键鼠、打包和干净系统待验。上次大类全量为 M383。[qa-20261227-220237](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-220237/log.txt) · [qa-20261227-220259](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-220259/log.txt)。

## M387 · 斜面首角与锁面折回

[M387-20261227-214310](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M387-20261227-214310/formo_workbench.exe) · [rotated-scope.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M387-20261227-214310/rotated-scope.fm) · [rotated-lock.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M387-20261227-214310/rotated-lock.fm) · [组内分面](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-213641/rotated-scope-split.png) · [重输提示](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-214206/rotated-lock-refused.png)

1. 对照 400d6bda^ 的 tools/rotated_rectangle.py:207、285、401–417 和 tests/test_rotated_rectangle_plane.py:81、90。Qt 取首击宿主，锁面可覆盖方向。提交后工具重置。Qt 工具自身没有承诺提交后重输，下一步核对通用数值框历史逻辑。
2. 原分类先按工作面不平行判为独立面，锁定并折回 90° 可产生重合。内核和真实工作台事件均复现。现复核四角与原面的距离、浮点误差和原精度上限，无法区分时返回 coincident_plane。无额外拓扑命令。改角度后一次提交，撤销回到原面。面中心按原始拾取平面恢复。普通面上的射线深度误差曾使 1 米宽度提交失败，现首角与量角器对齐并保留原始精度门槛。
3. 初测工作台 5 项中 3 项失败。修正组内拓扑记录和原始文件法向的测试预期，保留外部对象、原成员、尺寸、材质、图层及过期引用检查。内核共享夹具原误用 group_objects，改用 place_assembly 后验证缺少定义权限的写入被原子拒绝。组内斜面分割复用原生 inset_loop。普通组测试涵盖双击及快捷键进入。
4. 首批回放在截图前取走了错误文本，红框仍可见。仅调整回放读错误的时机，确认状态栏显示并在重输时清除。两个回放版本的生产代码一致。检查组内模型的历史备份和保存结果，核对四条反向共边、2 米和 1 米边长及 250 毫米推拉，另核对重输后的世界坐标。为保留验证空间，对 [9 个归档调试程序](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M387-archived-builds-ntfs.csv) 启用可逆 NTFS 压缩，逐一核实哈希不变。

- 无窗口。内核定向 13 项和关联 27 项通过。扩展测试通过 65 项，其中包含前述 13 项。工作台定向 33 项、关联 189 项通过。各轮有重叠。[CLI](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M387-read-only.json) 只读查询 175 个 FM，目录内容和哈希不变。[core-before](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M387-core-before.log) · [inputs-before](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M387-inputs-before.log) · [inputs-center-baseline](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M387-inputs-center-baseline.log) · [inputs-anchor-probe](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M387-inputs-anchor-probe.log) · [inputs-validated](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M387-inputs-validated.log) · [workbench-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M387-workbench-related.log) · [core-members](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M387-core-members.log) · [core-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M387-core-related.log) · [core-extended](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M387-core-extended.log)。
- 后台增量。2 套新增、27 套关联，提示文字另复跑 rotated-lock 一次。共 53 张截图，42 个既有 FM 与基线匹配。三次均为 DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，首显前透明置底、鼠标穿透、禁止激活。全程无系统焦点。普通桌面键鼠、发行包和干净系统待验。上次大类全量见 M383。[qa-20261227-213641](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-213641/log.txt) · [qa-20261227-213659](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-213659/log.txt) · [qa-20261227-214206](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-214206/log.txt)。

## M386 · 旋转矩形的量角、朝向和面内联动

[M386-20261227-211539](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M386-20261227-211539/formo_workbench.exe) · [rotated-values.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M386-20261227-211539/rotated-values.fm) · [rotated-front.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M386-20261227-211539/rotated-front.fm) · [rotated-inset.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M386-20261227-211539/rotated-inset.fm) · [PNG](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-211413/rotated-inset-split.png) · [Delete](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-211436/member-corner-review.png)

1. M384 保留单值与鼠标量角盘。两步输入分别解析长度和度数。确认前检查两条宽边和角点储存精度。M385 依据工作平面决定正面，反转环时首点固定、两个尺寸随轴换位。直立时保留原方向。
2. M386 绑定首次实际命中的原面、会话、版本、编辑范围和选区，锁定的绘图平面与实际支撑分开。复核闭环每条边对应的连续三角覆盖、射线遮挡与参考图，沿用 inset_loop 写入及同一份事务历史。误差、越界或权限不足时不可将拒绝的分面改作重叠面。
3. 旧 Qt 的平面重建证据与现有核心的严格面内分割分开记录。下一步核对落到外边的旋转矩形、跨缝与开组范围，复核数值重输，继续分批核验其他旧工具。未扩大 Alpha 发行范围。

仍有限制。竖起或斜离绘图面会创建独立轮廓。只接通原面严格内部的闭环。贴边、跨缝、共享定义内分面及无法保真的 UV 沿用已有保护。输入 200grad 与 180° 结果一致。宽度越界后保留原底边和输入。微小倾角若会在当前高度舍入成贴面则拒绝。

无窗口。数值输入初测 8 项中 7 项失败，朝向 6 项中 5 项失败，面内分割 8 项中 5 项复现问题，另 1 项误用内核图层命令。改成工作台 layer_add 后复验。内核 10 项定向、228 项关联通过，跳过 3 项。另复现并修正半圈换算、微倾角舍入和越界后重输 3 项问题。工作台 37 项定向、196 项关联通过，跳过 1 项。CLI 只读查询 173 个 FM，文件名和哈希不变。[M384-inputs-before](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M384-inputs-before.log) · [M384-inputs-units](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M384-inputs-units.log) · [M385-inputs-baseline](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M385-inputs-baseline.log) · [M385-inputs-checked](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M385-inputs-checked.log) · [M386-inputs-baseline](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M386-inputs-baseline.log) · [M386-inputs-layer](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M386-inputs-layer.log) · [M386-inputs-rounding-before](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M386-inputs-rounding-before.log) · [M386-inputs-rounding-fixed](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M386-inputs-rounding-fixed.log) · [M386-core-checked](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M386-core-checked.log) · [M386-core-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M386-core-related.log) · [M386-workbench-checked](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M386-workbench-checked.log)。

后台增量。38 套，55 张截图，46 个既有 FM 与基线一致。[qa-20261227-211413](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-211413/log.txt) · [qa-20261227-211436](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-211436/log.txt)。

前一类 M383 全量。320 套及建模 0–75 步，714 张截图，427 个 FM 核对通过。[qa-20261227-203821](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-203821/log.txt) · [M383](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M383-20261227-203924/full-evidence.json)。增量首批 DX12 在第 7 次初始化时成功。两轮均用 DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，首显前透明置底、鼠标穿透、禁止激活，无系统焦点。普通键鼠、发行包与干净系统仍待验。

## M383 · 复核组内移除和撤销后的移动基点

[M383-20261227-203924](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M383-20261227-203924/formo_workbench.exe) · [member-corner.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M383-20261227-203924/member-corner.fm) · [Delete](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-203347/member-corner-review.png)

1. 完整成员的附选点只参与原选区复原。兄弟成员上独立选中的点仍按原有删除语义处理。每次复核作用域和原版本，保留整组确认及父级选组规则。只在成功提交后记录命中位置和法线，撤销时只还原内核核准的行。
2. 原来从下到上选共边两端，剪切撤销后按 M 落在下端。现按原点选顺序恢复上端。合成用例覆盖附选点、兄弟边和点、封闭子组、多成员、最后成员、取消、重做及重开。
3. 组与局部剪切的大类全量单独记录。下一批 D4 恢复旋转矩形两阶段长度与角度输入，再核对朝向以及在已有面内绘制。未扩大 Alpha 发行范围。

无窗口。修复前 7 项中 6 项失败。修复后 9 项内核、26 项工作台定向检查通过。关联检查内核 200 项、工作台 420 项通过，工作台另跳过 1 项。[M383-inputs-before](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M383-inputs-before.log) · [M383-core-checked](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M383-core-checked.log) · [M383-inputs-checked](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M383-inputs-checked.log) · [M383-core-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M383-core-related.log) · [M383-workbench-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M383-workbench-related.log)。

后台增量。29 套 2118 步，91 张截图，29 个既有 FM 与基线一致。两批均使用 DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，首显前透明置底、鼠标穿透、禁止激活，无系统焦点。普通键鼠和发行环境待验。[qa-20261227-203347](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-203347/log.txt) · [qa-20261227-203405](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-203405/log.txt)。

## M382 · 区分剪切边面和删除端点

[M382-20261227-202059](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M382-20261227-202059/formo_workbench.exe) · [cut-corner.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M382-20261227-202059/cut-corner.fm) · [Ctrl+X](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-201356/cut-corner-review.png)

1. M15e。保留原始点选和待确认的内部副本。工作台复核选区身份，内核按同一版本的原始实例检查权限、面环覆盖和几何句柄。只对边面执行一次现有移除事务，原始顶点行供撤销恢复。未确认、过期、孤点、共享和越权均不可改写。
2. 双面材质、尺寸绑定、隐藏锁定、共边愈合、洞内面、引用和重做授权均按原规则检查。新回放选左面和共边两端，取消再确认，撤销、重做、原位粘贴、保存重开后仍只有一条共边。
3. 下一批核对 S1g 组内完整成员删除及 M15e 剪切后的撤销，分别检查点行、主选顺序和最后一次落点。整组移除仍须单独确认并在父级恢复。未扩大 Alpha 发行范围。

无窗口。初测 8 项中 6 项失败。修复后通过 5 项内核和 14 项工作台定向测试。另跑关联测试，200 项内核及 199 项工作台通过。CLI 只读查询 169 个 FM，文件名和哈希不变。[M382-inputs-before](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M382-inputs-before.log) · [M382-core-checked](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M382-core-checked.log) · [M382-inputs-checked](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M382-inputs-checked.log) · [M382-core-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M382-core-related.log) · [M382-workbench-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M382-workbench-related.log)。

后台增量。首轮 24 套 2976 步，57 张截图。61 个关联 FM 中 60 个匹配。linked-wrapper.fm 的解组前备份在组外留了边框，解组后多出 3 条边。回放第 926 步遇到 470 毫秒的后台帧间隔，未记录当时实际点击时间，无法确认超时。只取消三击之间的等待帧，不改生产选择和焊接。[独立补测](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-202435/log.txt) 第 932 步误要求完整混选仍保留局部行，改为核对两个原始对象。重跑 47 步和整套 1130 步剪贴板，37 个剪贴板样本通过基线比对，两次解组前后均与 M378 一致。M64i 剪贴板 1130 步完整通过，两处旧偶发失败的原因仍待查。通过的各批均为 DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。首显前透明置底、鼠标穿透、禁止激活，全程无系统焦点。普通键鼠及发行环境待验。[qa-20261227-201356](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-201356/log.txt) · [qa-20261227-201413](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-201413/log.txt) · [qa-20261227-202644](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-202644/log.txt) · [qa-20261227-202656](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-202656/log.txt)。

## M381 · 普通组与独立图片的选区范围

[M381-20261227-200355](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M381-20261227-200355/formo_workbench.exe) · [explode-complete.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M381-20261227-200355/explode-complete.fm) · [fit-reference.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M381-20261227-200355/fit-reference.fm)

1. S11ae。核对大纲和视口的完整散件，拒绝部分行丢失或权限变化。混选解组只对一个普通组生效，撤销恢复完整散件的边面。继续使用原解组、焊接和历史路径。
2. D16ad。按当前可见图片的世界坐标四角取景，跨窗格保留锁定相机。核对 [Ctrl+Alt+Z](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-200214/fit-reference-menu.png) 菜单、选取单图和双图、保存重开及历史不变。
3. 下一步核对 S1d、M15 中附选端点的局部剪切，保留 Delete 的关联删除确认和剪贴板失败保护。Alpha 范围不变。

无窗口。修复前 7 项中 6 项失败，修复后扩展到 10 项全部通过。另有 241 项内核、368 项工作台和 3 项单独运行的离屏测试通过。离屏日志记录 DX12 独显，未按测试单独记录设备。跳过 1 项 CPU 基准。CLI 只读查询 168 个 FM，文件名和哈希未变。[M381-inputs-before](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M381-inputs-before.log) · [M381-inputs-fixed](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M381-inputs-fixed.log) · [M381-core-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M381-core-related.log) · [M381-workbench-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M381-workbench-related.log) · [M381-offscreen](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M381-offscreen.log)。

后台增量。首轮单图取景在第 50 步因断言使用理想点击坐标而停止。改为按实际保存的图片角点精确核对。重跑两批共 31 套 2838 步，109 张截图，30 个关联 FM 与基线一致。均为 DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，首显前透明置底、鼠标穿透、禁止激活，全程无系统焦点。普通键鼠及发行环境待验。[qa-20261227-195941](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-195941/log.txt) · [qa-20261227-200214](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-200214/log.txt) · [qa-20261227-200237](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-200237/log.txt)。

## M380 · 保留组件子树与混选

[M380-20261227-194725](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M380-20261227-194725/formo_workbench.exe) · [unique-container.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M380-20261227-194725/unique-container.fm)

1. S11ac。Qt 对每个节点分别复制网格。FM 的父级来源只描述该层网格，子件可以分别共享。以旧格式样本核对父级与子件独立共享的不同组合、材质、层、场景、世界位置与保存重开。不能按父级的一个标记代替整棵树的独立化。保留内核对不支持目标的整批拒绝及层级权限。
2. S11ad。用视口和大纲的两种语言分别检查渲染文本、省略标记、裁切及快捷键间距。核对后台中文菜单截图。其他选区仍用原宽度。[M379](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-193515/explode-many-menu.png) → [M380](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-194626/explode-many-menu.png)。
3. 下一批核对 S11v 完整散件混选解组和独立参考图片缩放至选区。未增加 FM 格式或修改 Alpha 发行范围。

无窗口。先复现误启用。修正测试模块路径和旧样本的 X 轴位移断言后，13 项定向、32 项内核、356 项工作台测试通过。另跑 2 项 DX12 独显离屏测试通过，其中组显示在第 3 次初始化成功。跳过两个性能基准。CLI 只读查询 166 个 FM，文件名和哈希不变。[M380-container-preflight](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M380-container-preflight.log) · [M380-container-scope](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M380-container-scope.log) · [M380-container-scope-fixed](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M380-container-scope-fixed.log) · [M380-container-unique](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M380-container-unique.log) · [M380-core-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M380-core-related.log) · [M380-workbench-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M380-workbench-related.log) · [M380-offscreen](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M380-offscreen.log)。

后台增量。24 套 1414 步，99 张截图。新场景覆盖容器混选、提示与原选保留、单叶独立化及撤销。另有 23 个关联 FM 与基线一致。两批均为 DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，首显前透明置底、鼠标穿透、禁激活和全程无系统焦点均已确认。普通键鼠与发行环境待验。[qa-20261227-194608](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-194608/log.txt) · [qa-20261227-194626](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-194626/log.txt)。

## M379 · 顶层多组解组、场景可见性与事件兼容

[M379-20261227-192945](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M379-20261227-192945/formo_workbench.exe) · [explode-many.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M379-20261227-192945/explode-many.fm)

1. S11ab。旧视口逐组执行，大纲支持同层批量撤销。本批只接受带当前版本的原生顶层手势，先逐组复核原始成员和权限，再按原位置逆序释放，统一处理接触。撤销正序复原。保留每个成员到最终持有者的映射，以及跨组尺寸两端的不同路径。任一约束失败整次不写入。禁止从选择里静默排除不支持的项。
2. 两组各含一个面，同时接入带尺寸的中间面，正反顺序均保留原尺寸和两条接缝，根对象净减 2。被插件引用的中间面拒绝重建。合并双方在任一已存场景中的可见性有差异时也拒绝。组自身的隐藏记录按旧单组规则随组结束。
3. 多组事件显式列出各自成员和合并对，单组不变。旧观察器对含多组事件的整页要求重新同步，不提前交付前半页或移动游标。首次共用目标目录构建生成了与旧插件相同的字节，已排除该次验证。隔离重建后确认模块标记和 SHA256 不同，新旧模块分别通过 7 项。
4. 继续核对 S11p 的旧版组件子树。顶层多组与其他伴选、嵌套组和组件仍有限制。Alpha 发行范围不变。 本地验证盘空间有限，使用 NTFS 无损压缩已归档的调试版，逐份比较 SHA256。未清理历史工作区。

无窗口。原来 3 项多组操作失败，另复现合并后不同场景可见性丢失。修复后内核相关 190 项、双侧接入带尺寸邻面 1 项、事件 6 项、API 15 项、工作台 450 项通过。另跑 6 项 DX12 独显离屏验证通过。两个性能基准未运行。CLI 只读核对独立调试目录 165 个 FM，目录文件名和哈希不变。新旧 Model Info 各 7 项事件测试通过。[M379-pre-ungroup](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M379-pre-ungroup.log) · [M379-scene-pre](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M379-scene-pre.log) · [M379-core-regroup](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M379-core-regroup.log) · [M379-stationary](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M379-stationary.log) · [M379-lib-journal](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M379-lib-journal.log) · [M379-workbench-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M379-workbench-related.log) · [M379-api-related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M379-api-related.log) · [M379-offscreen](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M379-offscreen.log) · [M379-old-observers-page](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M379-old-observers-page.log) · [M379-isolated-observers-page](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M379-isolated-observers-page.log)。

后台增量。共 32 套 2292 步、94 张截图。新场景解开相邻两组，检查 2 个面与 7 条边，撤销重做，用 M 移动且不带走外部线，保存重开再选共边。另有 33 个关联 FM 与 M378 全量结果一致。两批均用 DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，首显前透明置底、禁激活、鼠标穿透，均未取得系统焦点。中文右键中“炸开多个组”显示不全，M380 接续。 普通桌面鼠标、发行包及干净系统仍待验。[qa-20261227-193515](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-193515/log.txt) · [qa-20261227-193533](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-193533/log.txt)。

## M378 · 单边恢复显示和右键菜单保护

[M378-20261227-185929](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M378-20261227-185929/formo_workbench.exe) · [show-edge.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M378-20261227-185929/show-edge.fm)

- 大类全量回归通过。Windows 原生窗口后台注入，首显前透明置底、鼠标穿透且全程未取得系统焦点。DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition 第 4 次初始化成功，单客户端正常退出。314 个具名套件、最终建模 0–75 步、683 张截图。421 个 FM 在对齐动态标识和证明值后，420 个与首选基线一致。library-bench.fm 与 M368 仅主相机和相应窗格的角度、适配距离不同。回放在打开文档后按 Ctrl+1 并切平行投影、显示全图，结果与独立俯视回放 qa-20261226-210928 一致。参见 S11z。普通桌面鼠标仍待验。[qa-20261227-190244](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-190244/log.txt) · [full-evidence.json](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M378-20261227-185929/full-evidence.json)。

1. D11au。沿用橡皮擦 Restore 的可写原边，再核对实际绘制的灰线、屏幕距离、前景图片、原面遮挡和当前实例。只有命中的一段交给 StyleEdges。原有右键解锁和新命令共用文档、修订、路径、相机和窗格校验。
2. D11av。egui 0.33.3 placer.rs 在设置父区域最大高度时会把布局光标移回区域顶部。原有锁定图片的两行仍绘制，却被后续滚动区域挡住。调整子区域高度后以真实菜单事件再次验证确认框、取消、失效绑定和纹理入口。
3. S11aa。按键与解组的旧保护只检查按下状态及同帧事件，遗漏已松开鼠标的 M 基点。统一的命令启用检查保护两次单击之间的预览。

无窗口。初测 7 项有 6 项失败。集成时另发现确认框未打开，以及复原边线断言漏计一次拓扑历史。修正后 5 项定向测试、346 项工作台测试通过。另跑 4 项默认跳过的离屏测试通过，DX12 独显验证背面涂色、剖切、雾和阴影，软件适配器验证捕获相机。CLI 只读验证 164 个 FM，目录文件名与哈希不变。[M378-pre-edge](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M378-pre-edge.log) · [M378-show-edge](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M378-show-edge.log) · [M378-locked-image](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M378-locked-image.log) · [M378-fixed-targets](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M378-fixed-targets.log) · [M378-show-edge-fixed](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M378-show-edge-fixed.log) · [M378-offscreen](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M378-offscreen.log)。

后台增量。26 套 2257 步、83 张截图和 1 个新 FM。29 个关联 FM 对照一致。含两段连续边、图片确认、纹理、组与组件、连续墙体。两批均为 DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，关联批次初始化第 3 次成功。首显前透明置底、鼠标穿透、禁激活和无系统焦点均已确认。普通鼠标和发行包待验。[qa-20261227-185808](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-185808/log.txt) · [qa-20261227-185832](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-185832/log.txt)。

## M377 · 相邻面共边样式和可见性

[M377-20261227-184414](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M377-20261227-184414/formo_workbench.exe) · [soften-faces.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M377-20261227-184414/soften-faces.fm)

1. Qt 400d6bda^ views/main_window.py:7158–7202 与 tests/test_soften_edges.py:263–280 采用选面内部边与显式边的并集。沿用用户的单击单面偏好，避免自动扩选影响移动、封组和删除。
2. formo_core 的 PickSource::internal_face_edges 复用原始环和边表，核对外圈、洞边与全部邻面。三面共边只选其中两面时保留。viewport_parts.rs 按几何快照和选区复用结果，检查边的显示与可写性。actions.rs 沿用 StyleEdges 单事务，不改普通选择和推断。
3. S11v 多组解组仍待迁移。Qt 400d6bda^ views/main_window.py:5855–5869 在视口逐组执行，views/outliner.py:3099–3159 和 tests/test_make_group_inside.py:454–488 在大纲合为一步。当前 Changes.reparented 只跟踪一组父级变更。多组需要同一事务中验证共同焊接、引用、选区和逆操作。

离线验证。新增 9 项中 5 项先失败。修复后内核 32 项、工作台 229 项通过，另跑 3 项默认跳过的离屏检查也通过。DX12 独显检查背面涂色与剖切，软件适配器检查相机捕获。CLI 只读打开调试目录的 163 个 FM，目录文件名和内容哈希不变。[M377-pre-soften](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M377-pre-soften.log) · [M377-core](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M377-core.log) · [M377-soften](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M377-soften.log) · [M377-offscreen](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M377-offscreen.log)。

后台增量。前两次在第 10、25 步停下。修正了锁层只选所有者的预期，并核对样式操作新增的一条拓扑记录。最终 55 步新场景和 21 套关联回放通过，含连续墙体 room，共 1832 步、58 张截图和 1 份新增 FM。27 份关联 FM 与基线一致。两批均为 DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，首显前透明置底、禁激活、鼠标穿透，无系统焦点。普通鼠标和发行包待验。[qa-20261227-184040](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-184040/log.txt) · [qa-20261227-184254](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-184254/log.txt) · [qa-20261227-184557](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-184557/log.txt) · [qa-20261227-184618](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-184618/log.txt)。

## M376 对齐视图、法线与短窗口菜单

[M376-20261227-183148](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M376-20261227-183148/formo_workbench.exe) · [align-face.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M376-20261227-183148/align-face.fm)

1. Qt 400d6bda^ views/main_window.py:6972–6984 与 tests/test_context_menu_reverse.py:97–169 以原面正向、外圈顶点均值和发生位置为准。formo_core display.rs 复用原始环平面与逆转置方向，不复制整网，不受三角划分、点击背面或孔的面积影响。
2. actions.rs 绑定选区、文档版本、父路径及窗格。viewport.rs 复核原可编辑来源，固定视距，保持投影与视野，两点转回三点。水平面保留方位角，正上正下时按方位角恢复屏幕横轴。仅改变当前视图，不生成模型事件。
3. 原工作台测试未真实点击纹理子菜单。首次关联回放在入口失败。修正菜单可用高度与纹理位置，清除失效的测试坐标，并在 650 像素高的工作台中点击两级菜单检查原面、正反及版本。

离线测试。新增 5 项中 4 项在旧版失败。内核 24 项、工作台 143 项通过。3 项默认跳过的离屏测试单独通过，DX12 独显核对背面涂色和剖切填充，DX12 软件适配器核对捕获相机与预览。补齐纹理菜单点击后工作台 154 项通过。CLI 只读打开独立调试目录中 162 个 FM，全部文件名和哈希保持不变。[M376-pre-align](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M376-pre-align.log) · [M376-core](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M376-core.log) · [M376-align](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M376-align.log) · [M376-offscreen](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M376-offscreen.log) · [M376-align-texture](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M376-align-texture.log)。

后台增量回放。首轮对齐通过，关联批次在 texture-pins 未打开预览时中断。修复后 19 套通过，936 个编号步骤另含建模子流程，48 张截图，22 份关联 FM 对照一致。三批均为 DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，有首显前透明置底、禁激活、鼠标穿透与无系统焦点记录。普通鼠标和发行包待验。[qa-20261227-182309](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-182309/log.txt) · [qa-20261227-182334](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-182334/log.txt) · [qa-20261227-182957](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-182957/log.txt) · [qa-20261227-183024](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-183024/log.txt) · [qa-20261227-183046](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-183046/log.txt)。

## M374–M375 锁定范围、拾取与文档焦点

[M375-20261227-181550](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M375-20261227-181550/formo_workbench.exe) · [unlock-context.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M375-20261227-181550/unlock-context.fm) · [lock-mixed.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M375-20261227-181550/lock-mixed.fm)

1. Qt 400d6bda^ tests/test_lock_group_context_menu.py:76–185 与 views/main_window.py:12035–12060 为组锁定、右键解锁依据。原生 viewport_native.rs 按原始拾取源保留锁定目标，viewport_rotation.rs 核对前后关系，actions.rs 和 native.rs 在有效范围内确认目标。取消不更换原选区。
2. document/regroup.rs 核对版本与同父直接成员，调用现有 SetLocked。只把实际选中的闭合件放入一次提交。历史选区以文档为准，原点击顺序和坐标限本会话 8192 行。仅锁定保留伴选落点，焊接解组应用和重做不复用旧面位置。大纲行锁禁止将局部选择扩大到对象。
3. app.rs 与 inspector.rs 按会话区分大纲和图层搜索框，成功替换文档才释放对应输入焦点。普通编辑和其他文本输入保持原快捷键保护。

离线验证。右键解锁先复现 3 项失败，修复后工作台 149 项通过。混选锁定先复现 2 项失败。内核 117 项通过，工作台初测 151/155。修正大纲锁图标、对应全选与图片加选的测试预期后，扩大复测 172 项通过。独立调试目录的 161 个 FM 经 CLI 只读查询后，文件哈希与名称不变。[M374-pre-unlock](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M374-pre-unlock.log) · [M374-unlock](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M374-unlock.log) · [M375-pre-lock](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M375-pre-lock.log) · [M375-core](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M375-core.log) · [M375-lock](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M375-lock.log) · [M375-lock-tree](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M375-lock-tree.log)。

后台增量回放。Windows DX12，NVIDIA RTX PRO 6000 Blackwell Workstation Edition。M374 共 9 套 486 步、21 张截图，M375 共 17 套次 926 步、48 张截图，含两次 model-picture。均确认首显前透明置底、禁止激活、鼠标穿透及未取得系统焦点。M374 关联批次指定显卡初始化失败 3 次，默认路径仍选中同一独显。

M374 的 selection-feedback.fm 及 M373 的 group-feedback.fm 曾出现距离和俯仰、方位角差异。大纲搜索后切换文档，文字焦点仍会截获 Ctrl+1。M375 两条连续回放都核对顶视，17 份关联 FM 对照均通过，比较保留相机参数，仅归一化动态标识和凭据占位。普通鼠标、干净系统和发行包未验。[qa-20261227-175354](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-175354/log.txt) · [qa-20261227-175453](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-175453/log.txt) · [qa-20261227-181118](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-181118/log.txt) · [qa-20261227-181144](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-181144/log.txt) · [qa-20261227-181209](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-181209/log.txt)。

## M372–M373 混选编辑范围与解组历史

[M373-20261227-174422](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M373-20261227-174422/formo_workbench.exe) · [enter-mixed.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M373-20261227-174422/enter-mixed.fm) · [explode-mixed.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M373-20261227-174422/explode-mixed.fm)

1. 旧 Qt 400d6bda^ views/main_window.py:6838–6847 判断唯一组，5855–5867 逐件解组。core/history.py:5494、5569–5588 保存原选并改选释放子件。原生本轮只开放一个普通容器与明确的边面同选。多组、组件解组、包含参考图片或地形的混合解组仍受限。
2. actions.rs 和 app.rs 复核普通父组、选区、可见性与工具状态。native/scope.rs 排除图片定义。原生提交以单步 Ungroup 为入口，绑定原路径与版本后才允许组内 UngroupMember。document/regroup.rs 核对同父原始行和完整图片来源，使用既有焊接和历史事件。撤销才恢复原伴选。应用与重做只选可证明的释放部分。
3. 解组历史中模型只保存原始行。native.rs 按事务在当前文档会话暂存点击顺序和世界坐标，最多 8192 行。只有原编辑路径与事件匹配才把落点附到重新解析的可见行上。记录淘汰后按当前几何重建，缓存不写入 FM。

离线验证。进入编辑的 7 项新测试原先均失败，修复后相关 169 项通过。解组前 4 项中有 2 项失败。第一轮内核 114 项和工作台 221 项通过后，坐标日志仍显示中点和面内点跳到角点。加严断言后复现两处跳点和地形入口误开，另复现图片子件被放行。修复后内核 115 项、工作台 222 项通过，覆盖重复撤销、重做、共边焊接、尺寸、锁层和 FM 重开。[M372-pre-enter](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M372-pre-enter.log) · [M372-enter](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M372-enter.log) · [M373-pre-explode](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M373-pre-explode.log) · [M373-core](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M373-core.log) · [M373-explode](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M373-explode.log) · [M373-pre-hit](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M373-pre-hit.log) · [M373-pre-picture](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M373-pre-picture.log) · [M373-core-hits](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M373-core-hits.log) · [M373-hit](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M373-hit.log)。

M373 增量。DX12 / RTX PRO 6000 独显通过新增 2 套与关联 14 套，共 830 步、52 张截图。首次比较要求鼠标投影与输入数值完全一致，失败后逐点核对。左边实际移动 124.99988 毫米，误差约 0.00012 毫米。移动点沿用鼠标投影容差，固定边及重开内容仍精确匹配。14 个关联 FM 的模型数据均一致，其中 group-feedback 的主相机和第 2 窗格仅有距离与两个角度不同，触发条件待查。软件渲染下 weld-group 首次多出一个对象。移除双击间多余等待，新增一面四边及编组数量检查，再以 DX12 / Microsoft Basic Render Driver 软件渲染重放这两套，100 步、3 张截图、两个 FM 均与基线一致。上述三次通过的回放首显前均透明置底，退出码 0，未取得系统焦点。另有六次独显初始化 0x80004005，均未建窗。CLI 只读验证 159 个 FM，文件哈希不变。普通鼠标和干净系统待验。 [qa-20261227-173846](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-173846/log.txt) · [qa-20261227-173900](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-173900/log.txt) · [qa-20261227-174119](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-174119/log.txt) · [qa-20261227-174134](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-174134/log.txt) · [qa-20261227-174158](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-174158/log.txt) · [qa-20261227-174211](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-174211/log.txt) · [qa-20261227-174233](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-174233/log.txt) · [qa-20261227-174508](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-174508/log.txt) · [qa-20261227-174520](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-174520/log.txt) · [qa-20261227-174532](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-174532/log.txt) · [qa-20261227-174830](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-174830/log.txt)。

## M369–M371 组内独立化与移动基点

[M371-20261227-170611](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M371-20261227-170611/formo_workbench.exe) · [member-unique-mixed.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M371-20261227-170611/member-unique-mixed.fm) · [member-unique-many.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M371-20261227-170611/member-unique-many.fm)

1. 旧 Qt 400d6bda^ 的 views/main_window.py:5495–5500 逐个提交，views/outliner.py:3036–3064 通过复合命令一次撤销。原生沿用大纲的撤销粒度和当前顶层的模型顺序。旧测试 tests/test_browser_make_unique.py:80–97 有同定义部分选中证据。全选最后一件无重名时保留名字，依据原生顶层的既有测试。
2. 仅通过当前工作台选区命令对同一普通组的多个直属共享叶组件操作。native/scope.rs 分批取得当前路径的几何句柄。document/regroup.rs 检查原始模型顺序、选择集合、编辑路径和版本，普通请求不能提交多条预绑定步骤。batch/member.rs 累积定义分离和名称，document/member_property.rs 按原定义核对共享同伴，整批共用原有 65,536 次遍历预算。保留曲线原持有者、尺寸、图层和引用保护。组件子树和共享定义内建组仍未开放。
3. 旧选区恢复只记对象和边面编号。native.rs 标记独立化事件，app.rs 只在原会话及编辑范围内核对未改选的行，viewport_parts.rs 重新解析可见几何、运动轮廓和约束，再把鼠标落点关联到对应对象。没有原始落点的历史恢复按当前可见行处理。

S11q–S11s。反向加选或一次全选共享组件，独立化按模型顺序处理。伴选的散面、边和普通组可接着按 M 移动。整个操作只产生一次修订，任何一个组件不符合条件都不提交。

M369 改动前 5 项混选用例中有 3 项失败，M370 的两项多组件用例均失败。M371 复现独立化后中点和面内落点跳到角点。工作台分轮通过 50、69、75、76、85 及 99 项，后轮包含前轮的受影响用例。内核分轮通过 107、110、112 项。65 和 255 个实例按原顺序编号，均可一次撤销。检查跨组同伴、尺寸、双面材质、图层、隐藏软边与曲线编号，拒绝旧版本、越级请求、锁定同伴与不完整选区。 [M369-pre-mixed](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M369-pre-mixed.log) · [M369-core](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M369-core.log) · [M369-integrated](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M369-integrated.log) · [M369-replay-build](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M369-replay-build.log) · [M370-pre-many](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M370-pre-many.log) · [M370-core](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M370-core.log) · [M370-integrated](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M370-integrated.log) · [M370-capacity](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M370-capacity.log) · [M371-pre-anchor](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M371-pre-anchor.log) · [M371-anchor](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M371-anchor.log) · [M371-core](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M371-core.log) · [M371-hint](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M371-hint.log)。

M371 后台增量。两套新增场景在 DX12 / RTX PRO 6000 独显通过，合计 91 步、11 张截图、2 个新 FM。另 18 套关联场景两次在建窗前遇到 0x80004005，改在 DX12 / Microsoft Basic Render Driver 软件渲染下通过，58 张截图、19 个 FM 归一化后全部匹配基线。两次成功回放均在首显前保护窗口，结束无焦点，退出码 0。另用 CLI 只读打开 157 个调试样例，全部通过且文件哈希不变。普通前台鼠标和干净系统尚未验证。 [qa-20261227-171313](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-171313/log.txt) · [qa-20261227-171345](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-171345/log.txt) · [qa-20261227-171358](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-171358/log.txt) · [qa-20261227-171415](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-171415/log.txt)。

[M368 独显全量](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-164229/log.txt) 于 17:11 退出，退出码 0。前两次在建窗前出现 0x80004005，第三次通过 DX12 / NVIDIA RTX PRO 6000 Blackwell Workstation Edition 完成 305 套、剪贴板 0–1129 及建模 0–75。首显前透明置底，结束无系统焦点。638 张截图，412 个 FM 去除会话差异后与已验样例逐一一致。[清单](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M368-20261227-163804/full-evidence.json) 仅覆盖 M368。

## M367–M368 右键选择、移动基点及复制提示

[M368-20261227-163804](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M368-20261227-163804/formo_workbench.exe) · [selection-feedback.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M368-20261227-163804/selection-feedback.fm) · [transform-context.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M368-20261227-163804/transform-context.fm)

1. 旧 Qt 400d6bda^ 的 views/viewport/interaction.py:410–427 和 tests/test_right_click_on_selection_744.py 支持选区内保留、区外换选。Rust 旧入口仅在选择工具解析子元素，其余情况可能沿用同一网格上的旧面或改选整件。actions.rs 在空闲 M/Q 复用 context_part，保留正在进行的手势和副本阵列。
2. modeling_tools.rs 复用 start_selected_move，首次左击绑定局部移动，viewport.rs 防止基点改选其他边和拖动首帧出现整件预览。洞边的原轮廓与运动轴不变，只改变测距起点。普通右键恢复取消全选，反选移到选择子菜单。显式点提示不改变剪切和删除保护。
3. M367 的隔离目录最初缺少字体和样例，补齐受版本控制的资源后再跑前后对照。M368 首轮整合时 51 项有 1 项把工具切换重置连击计数误判为改选。修正测试后，先比较跨工具的实际选区，再验证右击未重建选区。

S1h–S1i。空选按 M 或 Q，右击未编组网格按点击位置选边或面。命中已选部分则保留混选。M 的第一个左键才指定基点。已绑定的手势或阵列不被另一次右击换掉。Ctrl+C 与 Ctrl+X 被顶点挡住时，提示分别说明内部副本已清空或保留。

旧版本的 6 项反馈测试有 5 项失败，11 项变换测试有 10 项失败。选区反馈复测 27 项、整合复测 51 项通过。另复现 M 旋转把手完成后右击换错对象、洞边 Ctrl 切换把基点从 0.123456789 舍入到 0.12345679104328156 的问题。角度修正期间保留原目标，洞边保留完整推断基点，最终 93 项工作台测试通过。调试版随附的 155 个 FM 经 CLI 只读打开，文件哈希不变。 [M367-first-selection](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M367-first-selection.log) · [M367-selection](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M367-selection.log) · [M368-pre-context](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M368-pre-context.log) · [M368-integrated](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M368-integrated.log) · [M368-selection-integrated](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M368-selection-integrated.log) · [M368-pre-grip](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M368-pre-grip.log) · [M368-pre-precision](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M368-pre-precision.log) · [M368-retest](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M368-retest.log)。

增量桌面回放。两次独显初始化失败（0x80004005），随后默认路径两批使用 DX12 软件渲染，16 套 992 步通过，42 张截图，新增 2 个 FM，另 17 个与基线一致。修正后指定 DX12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，第 10 次初始化成功，6 套 407 步通过，13 张截图，8 个 FM 规范化后均与基线一致。三次回放均未取得系统焦点。整次全量另记，普通鼠标和干净系统待验。 [qa-20261227-162644](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-162644/log.txt) · [qa-20261227-162710](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-162710/log.txt) · [qa-20261227-162753](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-162753/log.txt) · [qa-20261227-162916](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-162916/log.txt) · [qa-20261227-163836](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-163836/log.txt)。

## M366 普通组内独立化与砖规格菜单

[M366-20261227-161954](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M366-20261227-161954/formo_workbench.exe) · [member-unique.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M366-20261227-161954/member-unique.fm) · [19 scenarios](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-161717/log.txt)

1. 400d6bda^ 的 tests/test_make_unique_nested.py:35–77 覆盖先创建的实例。旧 Qt 还支持组件树和大纲多选。原生本轮仅支持普通父组下单个直属叶。native/scope.rs 从当前修订和完整路径读取实例，拒绝预绑定、过期菜单和额外改名。formo_core 在一次事务内移交旧定义、分离实例并记录改名。持有者若有曲线编号则拒绝，副本获得新编号，其他圆柱与尺寸保留。
2. S11p。打开普通组，选择一个共享的叶组件，右键独立化。无论选择复制件或先创建的实例，定义与当前实例分离，原位置、材质和尺寸保持不变。剩余实例继续共享。暂不处理整棵组件、多选、共享定义内的子项或带受保护曲线编号的原持有者。

改动前，工作台中三项正例都因命令禁用而停止。两项保护测试通过。整合后 21 项工作台测试和 143 项内核关联测试通过。 [M366-pre-instance](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M366-pre-instance.log) · [M366-brick-pre](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M366-brick-pre.log) · [M366-brick-scope](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M366-brick-scope.log) · [M366-second-core](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M366-second-core.log) · [M366-linked](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M366-linked.log)。

短列表切换为普通砖规格时，第四行曾被裁到仅 1 个逻辑像素。工作台测试在不同窗口尺寸复现。brick_editor.rs 改用各自列表长度区分弹层状态。修复后在同一串场景中，原来的第四行有完整的 36 个逻辑像素，灰缝和砂浆检查均通过。

DX12 独显 NVIDIA RTX PRO 6000 Blackwell 后台增量 19 套通过，含 76 步右键独立化、交接、撤销重做、重开并单独移边 125 毫米。73 张截图，23 份关联模型比对通过，153 份随附 FM 只读重开。无系统焦点。普通鼠标、整次全量仍待验。 [menu](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-161717/member-unique-menu.png) · [undo](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-161717/member-unique-undo.png) · [copy](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-161717/member-unique-copy.png) · [handoff](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-161717/member-unique-handoff.png) · [edge](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-161717/member-unique-edge.png) · [reopened](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-161717/member-unique-reopened.png)。

## M365 普通组内从一个散成员制作叶组件

[M365-20261227-154024](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M365-20261227-154024/formo_workbench.exe) · [member-component.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M365-20261227-154024/member-component.fm) · [member-component](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-155803/log.txt) · [20 related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-160714/log.txt)

1. 旧 Qt 400d6bda^ 的 views/main_window.py::_can_make_here 与 tests/test_make_group_inside.py:141–180 将组件保留在打开的普通组内。原生工作台原先在任意组内禁用。现沿用同一命名框，确认时复查选择身份、会话、父路径和修订。native/scope.rs 生成实际成员句柄。原生命令、配方、插件与重排入口拒绝传入已绑定的内部步骤。
2. 内核复用 group_members 的提取和保留共边逻辑。在父坐标系原位转换或追加独立组件，正反向检查选择行、共享定义、尺寸与撤销。内核首轮测试代码的 Arc 比较类型不一致，修正后 5 项通过。新功能前 6 项工作台用例有 3 项停在命令未启用。修复后含右键、配方和插件限制的 9 项针对性检查全部通过。关联测试通过工作台 1,184 项、内核 342 项。默认忽略工作台 9 项。工作台测试中用 M 复制后输入 2x，再次打开并进入第三个实例，移动一条边 125 毫米，三件均联动。[M365-pre-component](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M365-pre-component.log) · [M365-input-menu](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M365-input-menu.log) · [M365-core-linked](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M365-core-linked.log) · [M365-workbench](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M365-workbench.log)。
3. 后台增量共 21 项通过。member-component 走完 62 步，右键另由工作台测试覆盖。关联 20 套验证相邻、共享、撤销和图层。DX12 独显 NVIDIA RTX PRO 6000 Blackwell，77 张截图，25 份关联 FM 与基线一致，152 份调试样例只读重开。两次成功回放均未取得系统焦点。普通鼠标待验。 [name](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-155803/member-component-name.png) · [undo](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-155803/member-component-undo.png) · [component](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-155803/member-component-component.png) · [shared](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-155803/member-component-shared.png) · [reopened](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-155803/member-component-reopened.png)。
4. M364e 全量在 291 套通过后，砖尺寸第 31 步失败。375 份模型与基线一致。M364f 同版后段 12 项补测通过，含到第 75 步的建模和 37 份模型比对。M365b 通过 17 套后，新增检查发现第 19 步仍为默认尺寸。回放现从本次菜单的可点击区域取点，保持按放位置不变，第 19、27、31 步分验规格、双线灰缝和砂浆。未改生产点击逻辑。M365a 关联回放及 M365c 首次启动未能初始化独显，均未创建窗口。重启后探针命中，但第四行只剩 1 个逻辑像素可点。下一轮检查短菜单切换长菜单的可达性。单次全量仍待复验。[M364e](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-152325/log.txt) · [M364f](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-155315/log.txt) · [M365a](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-155827/log.txt) · [M365b](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-155934/log.txt) · [M365c](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-160406/log.txt)。

## M364 局部几何、移动保护与成员复核（含 M363）

[M364-20261227-152035](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M364-20261227-152035/formo_workbench.exe) · [selection-copy-endpoint.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M364-20261227-152035/selection-copy-endpoint.fm) · [endpoint-group.fm](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M364-20261227-152035/endpoint-group.fm) · [97 steps](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-151712/log.txt) · [20 related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-152146/log.txt)

1. S1d 至 S1g。M363 的 13 项早期输入用例有 11 项未通过。覆盖角点按实例和原始行号核对。M364 的两个内核回归先报 isolated_vertex，修正 Detach 后共边、孔边、材质与重开通过。保留擦除原语义。先校正错误的粘贴落点与重复落键，再通过 15 项。
2. 再测时，共选完整成员和另一件单点会把两件均报成局部，现对每个成员分别核对。Ctrl 拒绝复制时，拖动基点由 [2,1,0] 变为 [0,0,0]，同次键入 C 再松手使修订加一。现消耗这一次按键，阻止无效预览、拖动重绑和提交。14 组内核 337 项通过。工作台初轮关联 1,214 项通过，默认忽略 9 项。补测复现跨成员错误标记、基点被改及原件误移，修复后 47 项针对性测试通过。调试目录 151 份 FM 通过只读查询，文件摘要不变。普通桌面鼠标和干净 Windows 待验。[M364-kernel-linked](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M364-kernel-linked.log) · [M364-workbench](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M364-workbench.log) · [M364-chord-red](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M364-chord-red.log) · [M364-chord-green](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M364-chord-green.log)。
3. [第一次阵列回放](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-151428/log.txt) 的显示全部改变相机，保存前错误地比较了旧视图。第 27 步现确认仅视图改变，保存、重开及撤销旋转后严格比较适配后的场景。[第一次关联](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-151743/log.txt) 通过 19 项后在第 23 步截到图例淡入色 (195,49,79)。等待 egui 动画时间后原阈值通过，三个采样点分别等待 0.110、0.109、0.108 秒界面时间。两批最终增量的 53 张截图和 25 份 FM 分开留存。
4. [M362](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-145230/log.txt) 的软件回退在约 189 步未达第 566 步检查点。随后指定独显的三次启动 [qa-20261227-145830](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-145830/log.txt)、[qa-20261227-145902](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-145902/log.txt)、[qa-20261227-145934](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-145934/log.txt) 均返回 0x80004005。回放器现支持限定已验证独显，软件路径按独立空文档边界检查进度，保留每段 90 秒限制和 1,130 步原有断言。[M364 full](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-152325/log.txt) 仅在本批增量通过后启动，普通键鼠测试与回放结果分开。

## M362 图例、打印标记及多尺寸截图

[M362-20261227-145148](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M362-20261227-145148/formo_workbench.exe) · [FM](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M362-20261227-145148/layer-legend.fm) · [layer-legend](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-144705/log.txt) · [14 related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-144808/log.txt)

1. 400d6bda^ core/layers.py:908–938、views/composer.py:7159、12947、tests/test_layers_panel.py:538、1955 与 M355 的 FM44 打印标记为依据。api.rs 读取当前图层可见与可打印标记，不从面板可见行估算。inspector/layer_legend.rs 按项目和修订管理弹层，点外侧关闭不改选择。drafting/layer_swatch.rs 区分 RGB、独立线色、内置和自定义 LIN，普通实心、斜线、交叉线及标准砖纹显示图样。特殊 PAT、项目砖尺寸和带角度的图案显示类型或名称。很短的 LIN 间隔或同色前后景可能难辨，悬停查看名称。
2. 图例增量回放 105 步，桌面自动回退到 DX12 软件适配器 Microsoft Basic Render Driver。旧 Qt 合成文档共 20 层。图例初始 18 层，跳过不打印的 Roof 和隐藏的 Hidden，保留锁定的 Zinc。全部设为不打印时列表为空，恢复后重开显示 19 层。[top](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-144705/layer-legend-top.png) · [bottom](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-144705/layer-legend-bottom.png) · [empty](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-144705/layer-legend-empty.png) · [reopen](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-144705/layer-legend-reopen.png)。
3. 14 项关联回放在 DX12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition 上通过。两批合计 58 张截图、29 份 FM，27 份关联模型与原基线一致。均在后台串行且未获焦点。另有 145 项工作台与 14 项离屏图形测试通过。普通鼠标和干净 Windows 待验。
4. 软件渲染下混合照片和剖切线再缩小图片，160 × 120 的蓝色背景一度只有 1,200 个蓝色像素。捕获时改用一个渲染器，先提交底图再复用缓冲绘制标注。软件及独显均恢复全部 19,200 个蓝色像素，放回原尺寸时红蓝像素数与之前一致。[WARP](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M362-warp-photo-input.log) · [DX12](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M362-warp-photo-retest.log)。 两批增量分别自动回退与第 20 次取得硬件适配器。viewport_capture.rs 改动后，640 × 480 混合图的红蓝像素分别为 5,748 和 189,100，320 × 240 纯剖切线是 2,868 和 0。重复生成缩略图后主视图仍有 6,004 个剖切线像素。
5. 149 份调试样例只读重开前后摘要一致。[图层大类全量回放](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-145230/log.txt)单列，不计入上述两批增量。

## M361 图层笔宽、裁剪来源及文件往返

[M361-20261227-143931](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M361-20261227-143931/formo_workbench.exe) · [layer-pens](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-142917/log.txt) · [34 related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-142945/log.txt) · [FM](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M361-20261227-143931/layer-pens.fm)

1. 旧 400d6bda^ core/layers.py:632–635、784–790，views/layers_panel.py:4844 与 views/composer.py:803–857。内存调用旧版 _layer_pen 与 vector_pens，实测普通覆盖影响边、轮廓和隐藏线，隐藏线保持 1.5/0.8 毫米虚实间隔。切线仍用原墨色和实线。未打开 Qt 桌面或调用打印。
2. LayerPen、SetLayerPen、inspector/layer_pens.rs 与 native/commands.rs 复用资源权限和单一事务。mm 缺失拒绝，显式 null 恢复继承。覆盖 4,951 个合法千分毫米值、非规范输入、锁定层、混合状态、陈旧目标、命名层插入绑定、共享引用和原点边面选区。FM47 可包裹 1–46，验证模板覆盖、降级拒绝及 47→46→45→44→43→42→20。
3. 旧 views/viewport/sections.py:842 的倍率按 cut_weight / 0.5 限至 0.4–2.4。起初 0.18 毫米仍显示 1 倍，两项针对性回归失败。修复后 display.rs 单独收集笔宽，section_view.rs 沿裁剪保留行、弦段、三角形和原面还原来源。切面有无排线均可用。viewport.rs 只改变对应剖切线段。反序、隐藏层、无图案、共享嵌套与剖切框均通过。DX12 独显离屏截图中 0.18、默认、0.70、5 毫米红线像素依次为 1,216、3,608、4,796、7,184。纸面线宽不影响普通边和剖面。
4. 通过 11 项 API 测试、28 组 327 项内核测试和 1222 项工作台测试。工作台跳过 15 项，其中 12 项离屏图形测试单独通过。未测性能和外部插件订阅。后台增量通过 layer-pens 和 34 项关联回放，DX12 · NVIDIA RTX PRO 6000 Blackwell Workstation Edition。内部截图 135 张，FM 59 份，其中 56 份按原规则与已有基线一致。两次分别在第 6 次和第 14 次取得独显。初始帧最长间隔分别为 1.168 秒、0.974 秒，回放没有再次启动。layer-pens 120 步。按每条线 15 列独立取中位数，8 张截图核对两处厚度。[基准](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-142917/layer-pens-base.png) · [两层线宽](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-142917/layer-pens-split.png) · [重开](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-142917/layer-pens-reopen.png) · [恢复](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-142917/layer-pens-reset.png)。两种覆盖恢复继承后，本例从 FM47 回到 FM17。148 份 FM 文件只读重开前后内容相同。继续 U2ac 图例，图纸编排与打印、普通鼠标、干净 Windows 另验。
5. **场景缩略图与软件渲染。** DX12 软件适配器上先打开场景缩略图，能让主界面和选区描边消失。[修复前](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-141620/layer-membership-pair.png)与[修复后](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-142725/layer-membership-pair.png)取自相同操作。现在只在 Windows 软件 DX12 首次需要绘制标注或照片时，给捕获任务分配独立的设备与队列。[软件回放](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-142725/log.txt)连跑场景、图层归属及透明度，13 张截图均有界面，选区截图与单跑图层归属逐字节一致。M360 的软件透明度复验通过。第一批软件回放 [关联项](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-140807/log.txt) 21/34 后失败，[缩小范围](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-141323/log.txt)和[两项复现](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-141620/log.txt)同样在 West 描边失败，三次截图摘要一致。[单跑归属与透明度](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-141500/log.txt)通过。隔离诊断版 [按帧记录](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-142111/log.txt) 显示第 101–237 帧的标题采样为空，137 个不同帧号、138 条采样，137 号重复一次。4 次失败的回放均未记为通过。
6. 新增 [离屏复现](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M361-warp-input.log) 与[修复验证](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M361-warp-retest.log)。主图剖切线红色像素在生成缩略图前、共存和释放后，修复前为 6,004、5,976、0，修复后均为 6,004。viewport_capture.rs 在切换前清空旧设备上的几何缓存，软件设备不可用则报错。仅证实共享设备上的绘制相互干扰，未定位到具体驱动代码。所有成功的桌面回放都在首次显示前透明置底、禁止激活且鼠标穿透，最终无焦点。真实鼠标与不同尺寸底图和标注混合捕获另验。

## M360 图层面透明度、阴影和重复放置

[M360-20261227-135356](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M360-20261227-135356/formo_workbench.exe) · [layer-opacity](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-134440/log.txt) · [33 related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-134503/log.txt) · [FM](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M360-20261227-135356/layer-opacity.fm)

1. 旧 400d6bda^ core/layers.py:609、659、856–873，core/materials.py:165–205 及 views/viewport/_support.py:1078–1096 区分图层效果、按层着色与材料。views/layers_panel.py:4845、5224 对应预设。新 inspector/layer_transparency.rs 绑定会话、文档、修订和目标集合，支持 0–90% 输入。formo_api::Layer.opacity 与 SetLayerFaceOpacity 复用工作台批次和文档事务。颜色 alpha 命令仍独立。未改变有效值时保留重做。混合命令不冒用纯透明度的选区保留标志。
2. FM46 仅包裹含非默认面不透明度的 1–45，旧 Qt v1 和模板的显式 1.0 先核对再规范省略。测试包含 46→45→44→43→42→20、单默认层、锁定层、颜色、模板覆盖和降级。初测复现插入同名层绑定后改透明度仍允许放置。document/clipboard.rs 在首次和重复放置时核对原先已匹配的命名层。普通跨文件粘贴与隐式默认层仍使用目标样式。
3. 先复现正面和离屏仍完全不透明。viewport_native.rs 按出现位置解析面层效果和容器回退，viewport.rs 与 viewport.wgsl 对默认背色独立应用透明度，保持材质和贴图。旧 views/viewport/shadows.py:48、453、478 要求不透明度至少 70%。首测 60% 仍投影，色卡 0.7 因 8 位取整变为 0.69803923。全文件重排的测试夹具被正常拒绝，改成只替换颜色字段后复现精度问题。保留色卡原始 alpha 并修正 viewport_shadow.rs。独显离屏复测 1 和 0.7 均有 2,442 个阴影像素，0.6999 和 0.6 为零。测试覆盖正反面、双面纹理、关闭材质透明和点选。
4. 旧版 layer_fx、layer_look、effective_attrs 的五层输出与原生模板及 FM 一致。仅运行内存对照，未启动 Qt。首轮[软件回退](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-134150/log.txt)在关闭模型后收到最后一张截图，错误地按空白文档视角取样，未通过且没有最终焦点标记。回放改为按请求帧保存物理坐标。原图重新取样吻合。该轮不计作通过，修复版尚未在软件渲染下复测。复测 71 步，十张截图逐张检查五处 24 × 24 像素的 RGB 中位数。[按层着色](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-134440/layer-opacity-on.png) · [D 层透明度 80%](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-134440/layer-opacity-edit.png) · [恢复后重开](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-134440/layer-opacity-saved.png)。11 项 API 相关测试、26 组共 316 项内核测试、1214 项工作台测试通过。工作台跳过 13 项，其中 10 项离屏图形测试另跑通过。性能与外部插件订阅未验。后台增量回放通过新增 layer-opacity 和 33 个关联场景，DX12 · NVIDIA RTX PRO 6000 Blackwell Workstation Edition。内部截图 119 张，FM 55 份，其中 52 份与已有基线按原规则一致。两批均在首显前透明置底、禁止激活和鼠标穿透，日志确认未获得系统焦点，分别退出后才继续。DX12 初始化均在第 11 次内部尝试恢复，后台最长帧间隔为 1.177、2.946 秒。146 份 FM 只读查询前后摘要不变。本轮未跑全量。普通鼠标、系统打印及干净 Windows 仍待测。接续 U2ag 普通及剖切线宽，保留 U2ac 输出缺口。

## M359 项目砌体规格、图层覆盖和整项目应用

[M359-20261227-132327](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M359-20261227-132327/formo_workbench.exe) · [layer-bricks + layer-brick-project](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-131357/log.txt) · [32 related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-131430/log.txt) · [FM](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M359-20261227-132327/layer-brick-project.fm)

1. 依据 400d6bda^ core/hatches.py:388–442、477–506，core/layers.py:970–992、1429、1454–1483，views/layers_panel.py:1545、4607、4639–4657 及 tests/test_layer_cut.py:2649。复用 BrickSize 和剖面绘制。BrickLibrary 存六类项目值。模板按提供的类别合入，漏列受影响继承层或影响锁定层则拒绝。含非空项目表才用 FM45 包裹原内容版本，保留旧版 Qt 数据及双灰缝。
2. brick_editor.rs、drafting.rs、viewport_native.rs、document/display.rs 共用同一规格。确认前核对受影响层与覆盖数。SetProjectBrick 只接受项目顶层工作台单步，按当前图案判定同类，更新资源和受影响图层，同一次事务可撤销。预览、取消和拒绝不写历史。图层覆盖不展开写入项目值。跨文件复制、插入或重复放置按实际使用的同名同类规格核对，保留目标项目样式。
3. M359-kernel-edge-input.log 先复现两个问题。原五项记录的两道相等灰缝被误拒，现保留文件表示，绘制和编辑用统一厚度。重复放置只核对源图层时可能遗漏外组，现分别保留两处依赖。两个反例均已复测。用合成图层核实旧实现。旧版 400d6bda^ 的 load_bricks、layer_brick 和 set_document_brick 在合成图层上与原生 FM 的六类规格、覆盖、应用及重置结果一致。未启动 Qt。 两个场景共 186 步，剖面左右采样变动 5,345 和 0 像素。[跟随项目](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-131357/layer-bricks-inherited.png) · [二次确认](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-131357/layer-brick-project-review.png) · [恢复内置](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-131357/layer-brick-project-reset-review.png)。
4. API 相关测试 11 项、内核 24 组 301 项、工作台 1183 项通过。工作台定向复测 23 项与上述范围有重叠。工作台常规运行跳过 9 项，其中 7 项离屏图形检查另跑通过。性能与外部插件订阅环境未验。增量后台回放通过 2 个新增及 32 个关联场景，DX12 · NVIDIA RTX PRO 6000 Blackwell Workstation Edition。内部截图 168 张，FM 54 份，其中 48 份与既有基线按原规则一致。两批均为首显前透明置底、鼠标穿透，日志确认未获得系统焦点，分别退出后才继续。DX12 初始化分别在第 19、18 次内部尝试时恢复，后台最长帧间隔为 1.165、2.819 秒。独立调试目录的 144 份 FM 只读查询前后摘要不变。当前为开发机增量测试。图层大类结束后再全量，未验证普通鼠标、系统打印或干净 Windows。下一项 U2ag 独立透明度，面与容器、材质及按层着色分别核对，避免覆盖现有颜色 alpha。在内存中运行旧版 effective_attrs 与 layer_look，五组（颜色 alpha，不透明度）依次为 (1,1)、(0.4,1)、(1,0.6)、(0.4,0.6)、(0.8,0.6)。按层着色关闭时不透明度为 1、1、0.6、0.6、0.6，开启时为 1、0.4、0.6、0.4、0.6。此为待迁移的旧版对照值。随后对照普通与剖切线宽和 U2ac。

## M358 图层转移、选区和重做确认

[M358-20261227-124835](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M358-20261227-124835/formo_workbench.exe) · [layer-merge](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-124017/log.txt) · [22 related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-124037/log.txt) · [FM](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M358-20261227-124835/layer-merge.fm)

1. 旧 400d6bda^ views/layers_panel.py:4470–4501、4676、4804，core/history.py:1274–1337、core/purge.py:70–89 和 tests/test_layer_undo.py:134、266 对照。Qt 迁移成员和活动层、保留目标显隐。FORMO 提高确认要求，单层、空层与重做均需逐次点击。目标是默认层的合并，重做按删除转默认层披露。
2. inspector.rs → actions.rs / layer_removal.rs → native.rs 绑定会话、项目、版本和目标。在文档锁内复核根上下文与重做顶项。普通命令、配方、插件不得借道。formo_core 的 batch.rs、layer_rename.rs、scenes.rs 和 document.rs 复用成对快照及原事务，按原对象、槽位和图层索引还原。保留原有目标项，检查父级、共享实例、未放置定义、隐藏边面和图片锁。
3. 先修正测试夹具缺少确认授权与实例换父级的路径，改走原生编组手势。首测复现图片改层丢选，交叉审查发现视口剖面只持有 UID。reference_image.rs 检查纹理、可见性及可编辑性后按顺序更新，annotations.rs 对仅改图层的更新按可编辑 UID 保留剖面。修正回车辅助函数的对话框预期，区分既有边拓扑记录和默认尺寸图层省略。重做后按 M 移动 125 mm 仍联动标注和辅助线。
4. API 与插件 9 项、内核 22 组 282 项、工作台 1175 项通过，包含 9 项内核和 24 项工作台定向检查。另有 7 项离屏图形检查通过。性能及外部插件订阅环境未跑。单客户端后台增量回放通过 1 个新增及 22 个关联场景，DX12 · NVIDIA RTX PRO 6000 Blackwell Workstation Edition。内部截图 75 张，FM 35 份，其中 32 份与既有基线按原规则一致。两批均在首显前透明置底，未获得系统焦点。后台最长帧间隔分别为 0.980、1.645 秒。[合并确认框](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-124017/layer-merge-target.png)显示源层、目标层和场景影响。[重做](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-124017/layer-merge-redo.png)固定目标。取 400d6bda^ 的 DeleteLayerCommand、图层和遍历函数，在内存空网格夹具中各做两轮默认和指定目标转移、撤销。图层顺序、当前层、实例归属和隐藏列表与原生 FM 一致。此项未启动 Qt，也未验证旧渲染。调试目录 140 份 FM 只读查询通过。未运行全量，图层大类完成后再跑。普通鼠标及干净系统待验。下一项 U2ag，U2ac 图纸路径另验。

## M357 新建图层与场景显隐

[M357-20261227-122142](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M357-20261227-122142/formo_workbench.exe) · [layer-new-hidden](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-121409/log.txt) · [21 related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-121429/log.txt) · [FM](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M357-20261227-122142/layer-new-hidden.fm)

1. 旧 Qt 400d6bda^ views/layers_panel.py:4339–4376、4523，core/layers.py:1386–1402 和 tests/test_layers_panel.py:267、1238。只有手动建层读取本地偏好，模板与选区改层另行处理。旧 Qt core/history.py:1274–1286 说明建层不进入撤销栈。Rust 保持单事务历史。原生 layer_order.rs 采用独立设置文件、旧排序配置与写入前版本检查。
2. actions.rs 和 native/commands.rs 明确区分未设、关闭、开启和错误的参数。layer_folders.rs 复用原有建层及父目录校验，scenes.rs 在已验证的各个场景中按序插入新名称。权限、预览、取消、撤销和重做都经过同一个文档事务。空场景表保持为空。
3. 先复现旧命令丢失隐藏设置。接入后发现建层清掉局部选区，native.rs 现区分单层新增及其撤销与改名、已有图层更新和几何操作。selection_input_tests.rs 核对边、辅助线、尺寸、文字、材质与拓扑记录。修正过测试闭包借用和面改层后预期的拓扑记录。
4. API 与插件 9 项、内核 19 组 252 项、工作台 1154 项通过，含 6 项内核和 16 项工作台定向测试。另有 7 项离屏图形检查通过，性能测量未跑。后台单客户端增量回放通过 1 个新增和 21 个关联场景，DX12 · NVIDIA RTX PRO 6000 Blackwell Workstation Edition。内部截图 70 张，FM 32 份，其中 30 份与旧基线按既有规则一致。两批均未获得系统焦点，后台最长帧间隔为 1.106 和 1.694 秒。新增场景的 DX12 在第 3 次尝试时恢复，未使用软件回退。[菜单](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-121409/layer-new-hidden-checked.png)和 81 步回放核对本地偏好重载、一次撤销及两次重开。旧版 layers.py 的内存计算与 FM 43 的三份场景隐藏列表一致，未启动 Qt。另核对 1500×880 截图中 [Plan](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-121409/layer-new-hidden-plan.png) 与 [Later](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-121409/layer-new-hidden-later.png) 的图层眼睛图标，Rails、Glass 和 Roof 的状态改变，默认层与模板层始终可见。仅本地调试。普通鼠标及干净系统待验。U2af 需按源层、目标、文档和修订逐次确认。未执行删除。

## M356 图层模板与文档绑定

[M356-20261227-120053](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M356-20261227-120053/formo_workbench.exe) · [layer-template](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-115006/log.txt) · [layer-hatch](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-115424/log.txt) · [29 related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-115448/log.txt) · [JSON](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M356-20261227-120053/layer-template-export.json)

1. 旧 Qt 400d6bda^ views/layers_panel.py:4506–4588、core/layers.py:1405–1488 和 tests/test_layers_panel.py:273、674。模板新增层并更新同名层的外观和目录。旧版允许更新隐藏层。原生版保留锁定保护，遇到必需的锁定层样式变更或共享资源冲突时整次拒绝。
2. formo_core/model 的 layer_template.rs 复用 FM 图层编解码、父链、填充和 LIN 校验。batch/layer_template.rs 仅合并资源。按原文档修订一次提交，层名索引避免反复扫描新增层。撤销重做用 layer_template_changed 识别资源变更，复查局部边、尺寸、引线、辅助线和参考图顺序。
3. 图层更多菜单经 layer_template.rs 和 native.rs 导入，api.rs 在目标目录暂存，发布前按会话、文档、修订、编辑范围及受保护路径复核，目标已存在时不替换。已存在的文件、取消、重复层、过期请求及并发创建目标均有拒绝检查。
4. API 与插件 9 项，内核 19 组 246 项，工作台 1150 项，另有 7 项离屏图形检查通过。19 项定向测试已计入工作台。补齐后台文件选择保护后复测 38 项通过，与前述用例有重叠。1 项性能测量未跑。三批通过的单客户端后台增量回放，1 个新增和 30 个关联场景，DX12 · NVIDIA RTX PRO 6000 Blackwell Workstation Edition。96 张内部截图，43 份 FM，40 份按既有规则对照基线。三批均未获得系统焦点，后台最长帧间隔依次为 0.990、1.018、1.004 秒。最后一批 DX12 在第 11 次尝试时恢复，使用上述独显。旧 Qt 写出时省略可打印默认值，回放采用相同稀疏字段。首次回放编译用错界面字段，已改查自定义色状态和实际 FM 颜色、线型及填充，并核对非空的 named_scenes 表。首次[关联回放](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-115021/log.txt)在 layer-hatch 第 72 步找不到可视区下方的排线底色，退出码 1。回放补充面板滚动后[底色可见](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-115424/layer-hatch-84.png)，单独复测排线 176 步，另跑其余 29 项。旧版 layers.py 和 hatches.py 在内存中读取本例导出，合并得到的 4 层与 6 目录一致，未启动 Qt。普通构建提示 PathBuf 只用于回放，已加测试配置守卫并重新编译，未重复运行交互测试。系统对话框和手动鼠标仍待验。仅本地调试，下一项 U2ae。

## M355 图层打印标记、FM 44 和跨项目校验

[M355-20261227-112811](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M355-20261227-112811/formo_workbench.exe) · [layer-print](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-112251/log.txt) · [22 related](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-112312/log.txt)

1. 依据 400d6bda^ 的 core/layers.py、views/layers_panel.py 和 tests/test_layers_panel.py:1956–2033，显隐、锁定与打印分别保存。views/composer.py:14183 在非屏幕图纸中叠加场景遮罩和打印设置。当前原生 sheets.rs 仍依赖服务，本轮不承诺图纸渲染、图例、PDF 或打印机输出。
2. inspector/layer_folders.rs 和 native/commands.rs 经单步 SetLayerPrint 写入。batch.rs 用单一资源事务记录实际差异，document.rs 双向发布。journal.rs 和 native.rs 在历史切换时保留局部及参考图选择。跨项目复制、插入和再次放置核查相关同名层，未标层的边面还要核查默认层。目录和打印标记不一致时拒绝。锁定或隐藏层的几何写保护不变。
3. fm_input.rs 先回写比对旧 Qt，再核验升级后大小。fm.rs 只在有不打印层时添加 FM 44，保留原格式链。[文件实测](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M355-qt-print-outputs/results.json) 22 份各新增一个矩形后重开，11 份升至 44。12 份拒绝且不生成目的文件。34 份输入未变。
4. API 与插件 9 项，内核 15 组 222 项，工作台 1140 项，离屏 7 项。11 项定向复测已计入工作台。普通回归跳过的 8 项中，7 项离屏单跑，1 项为性能测量。初次编译修正测试借用，首次内核测试发现重做后才绑定绘图。测试改为新建及重开时绑定一次，重跑全部 15 组通过。两项后台窗口保护测试通过。两张 1500 × 880 内部截图的视口区域 (134,175) 至 (1096,831) 不含右下边界，RGB 差异为零。后台增量 23 项，DX12 · NVIDIA RTX PRO 6000 Blackwell Workstation Edition，67 张截图、33 份 FM，31 份按既有动态编号映射规则比较。两批全程无系统焦点，最长后台帧间隔分别为 1.041 和 1.023 秒。未跑全量、系统对话框、普通鼠标和干净 Windows。仅供本地调试。

## M354 图层名称、状态、反选与视口联动

- U2ab。以 M353 `d88aa67c` 为共同基线，三棵开发树、一棵回放树、独立整合。对照 `400d6bda^` 的 views/layers_panel.py:3360–3493、tests/test_layers_panel.py:1168 与 core/purge.py:163–185。复用原生大纲 matches_text，普通文本查子串，* 和 ? 匹配全名。采用 Unicode 小写，不支持 Python 的完整 casefold 或方括号字符类。反选取名称与状态交集的补集。单独顶点没有层归属。
- 使用情况仅在面板需要时按当前会话与修订读取，组内外口径一致，跨共享属性和图片表去重。失效或忙碌时不拿空结果算反选。缓存随修订、会话和关闭失效。原生屏幕内部筛选，不产生模型写入。单目录和全局眼锁控制全部子项。筛选中混选目录与层的批量操作仅纳入匹配层。含目录的多行移动需先清空筛选。
- [复现](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M354-isolate-red.log)隔离误显被过滤子层、关闭最后项目残留目录。面板单独布局后还需在无窗口输入中重新注册建模窗口再点击。[8 个专项](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M354-filter-retest.log)全部通过，含混合隔离、退出隔离、局部改层、选区按 M、关闭、撤销重做、重开和场景保留层。已包含于[工作台 1126 项](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M354-workbench.log)。[内核 11 组 192 项](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M354-kernel.log)通过。另从工作台 7 个忽略项中选跑[6 项 DX12 离屏测试](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M354-offscreen.log)，均通过。未跑场景规模性能采样。
- [新增 124 步](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-105921/log.txt)在旧 Qt 样本上另存、筛选、增减选和重开，复核内容、活动层、修订、撤销历史与磁盘文件。[关联 17 项](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-105943/log.txt)覆盖目录、改层、隔离、保存历史和场景。两批单客户端后台增量，首显前透明置底、防激活、鼠标穿透，退出 0 且无系统焦点。Windows DX12，NVIDIA RTX PRO 6000 Blackwell Workstation Edition。60 张内部截图均为 1500×880，21 份关联 FM 按既有规则映射动态身份和证明值后与历史基线一致。两批分别有 7、55 次后台帧间隔提示，最长 0.961 和 0.992 秒，不能据此推断普通鼠标时延。上次全量 M341 qa-20261227-051438。普通鼠标、系统文件对话框及干净 Windows 另验。
- [独立调试版](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M354-20261227-110419/formo_workbench.exe) `M354-20261227-110419`，SHA-256 `051BECB96CD4AA38FBA32BE0074F80C76DD233EC6CB107B301C6003DD8919AFF`。137 份文件逐一核对，130 份 FM 只读查询通过。开发缓存与本地历史调试构建使用可逆 NTFS 压缩，并复核哈希。仅本地开发，Alpha 范围不变。
- 先核对期间改动，接续 U2ac。旧 Qt 的 printable 缺省为 true，false 才写入，含单独默认层。核对 core/layers.py:661、913、1101 与 views/layers_panel.py:4660。先验跨项目同名层、引用、只改标记时选区和 FM 门控，再接面板。composer.py:14183 只为非屏幕图纸隐藏不打印层。原生 app.rs 的 session_url 返回 None，sheets.rs:512、541、1294、1318 仍依赖文档服务。图纸输出和图例另列，不能用屏幕 PNG 代替。[34 个只读样本](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M354-qt-print-probes/results.json)验证 11 个对照可读，11 份正常旧版不打印层仍拒绝，11 个错误类型、混合版本等反例和 1 个 Qt 非规范显式 true 也拒绝。输入哈希不变。U2ad 为模板。

## M353 图层目录、混合选区与跨项目路径

- U2aa。从 `8bc9e91a` 分出三棵开发树和一棵测试树，主线程在第五棵树整合。对照 `400d6bda^` 的 core/layers.py:1127–1316、1948，formats/igz.py:924、1871 和 views/layers_panel.py:3109、4429。目录与图层名分开，保留空目录、顺序、父链和层归属，折叠仅为界面状态。写入走同一文档事务。移除目录需绑定当前会话、修订和具体名称的确认。隐藏、锁定和默认层仍受保护。
- [旧版失败复现](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M353-red.log)与[最终复测](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M353-qt-folder-outputs/results.json)。29 份原件内容不变，3 份对照和 11 份候选可读并各新增一个矩形、另存、重开。10 份使用 FM 43，两份 FM 42，两份 FM 20。15 份错误或混用输入不产生输出。跨项目粘贴核对每个实际引用层和全部祖先，模型插入可引入缺层但须已有目录，落点重验。没有接触系统剪贴板。
- [内核 14 组](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M353-final-kernel.log)通过 254 项，3 个发布性能采样未跑。工作台[复现丢选](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M353-final-workbench.log)后，修复了目录调整清空文字和历史操作丢掉局部选区的路径，避免后续 M 意外作用于整件。[3 个专项](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M353-folder-history.log)纳入[611 项通过的工作台回归](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M353-working-history.log)。14 项默认忽略中另跑 [12 项 DX12 离屏](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M353-offscreen.log)均通过，2 个性能采样未跑。编译初次遇到系统盘空间不足，改到 D 盘串行构建。仅对开发缓存和既有本地调试构建做可逆压缩并校验哈希，迁移的旧临时缓存路径见 [清单](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M353-inactive-cache/paths.txt)。
- [目录 88 步](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-103734/log.txt)和[相关 20 场景](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-103750/log.txt)均退出 0。单客户端、首显前透明置底、防激活、鼠标穿透，日志确认未获系统焦点。Windows DX12，NVIDIA RTX PRO 6000 Blackwell Workstation Edition。两批 57 张内部截图为 1500×880，27 份关联 FM 按既有规则映射动态身份和证明值后与历史基线相同。后台帧间隔告警各 4、55 次，最长分别为 1.076、1.002 秒，不能据此推断普通鼠标时延。这是增量回放，上一次全量见 M341 qa-20261227-051438。普通桌面鼠标、系统对话框及干净 Windows 另验。
- [独立调试构建](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M353-20261227-104319/formo_workbench.exe) `M353-20261227-104319`，SHA-256 `99B0B7D20AB865B27465ACA6A248AFAC353AD92BF893CE598E7E2E5E96EF88DB`。135 份文件逐一核对，128 份 FM 均可只读查询。仅本地开发，不改变 Alpha 范围。下次先检查主工作区及五个隔离树的期间改动，从 U2ab 的通配、状态、反选和折叠恢复继续。U2ac 另见[不打印旧文件](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M353-qt-layer-print-probes/results.json)。旧 ZIP、共享定义内部局部改层和图层模板分开处理。

## M352 旧 Qt 剖切项与保存场景

- U2z。核对 `400d6bda^` 的 `formats/igz.py:1028`、`core/section.py:159,326` 与 `core/saved_views.py:186,346`。旧版平面默认不激活，盒默认激活。平面和盒共用 UID，切割顺序固定先平面再盒。全局显示开关、逐项框线、活动状态和图层显隐分开保存。[首次读取](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M352-red.log) 有效平面 UID 仍遭拒绝。[交叠剖切](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M352-cut-order.log) 复现编号较小的盒先于平面生成填充。
- fm_input.rs、document.rs 和 cuts.rs 在旧版 JSON 整体回写等价校验通过后才转换。拒绝歧义、无法表示的法向、坐标、盒厚度、填充间距或颜色。沿用原生单文档、剖切校验与 64 MiB 上限。数值编号按原值保存，内部按编号排序。document/section_view.rs 按盒的 `after_plane` 标志恢复旧版顺序，原生文件仍按编号裁剪。反向编号的模型给出相同轮廓、颜色与 9 平方米剖面面积。无新增依赖。
- scenes/qt.rs、scenes.rs 保留原始 `qt_display.section` 引用，校验类型和存在性。场景预览与调用共用同一解析，实时框线不被旧场景覆盖。缺失整个记录沿用现状，`active: null` 关闭平面，缺少盒编号关闭盒。移除剖切项时在同一历史步骤解除引用。fm.rs 对仍有编号引用或保留特殊裁剪顺序的场景使用 FM 42 与 content_format。两种条件均不满足时保留现有 FM 编码。旧版工作台的再编码允许键顺序变化。降级测试先证明不改内容的对照可以重开，再逐项变更。
- [两项失败用例](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M352-red-order.log) 分别复现了无样式的 Qt 剖面默认色偏深，以及原生同平面剖切盒的叠色顺序反转。转换只在确有剖切项且没有显示样式时补上旧值 [0.35, 0.37, 0.41]。显示顺序仅标在需要后裁的旧盒上。[修复后](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M352-fixed-order.log) 13 项通过。CLI [50 份旧文件](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M352-final-qt-section-outputs/results.json) 的哈希不变。17 份新增、3 份对照均能打开、添加一个矩形、另存并再读，核对每次一个事件、形状、图层和原场景引用。FM 20 和 42 各 10 份。另 30 份拒绝且没有输出。调试目录 126 份 FM 用查询重新读取，全部 133 个文件哈希保持不变。
- [内核](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M352-final-kernel.log) 12 组 237 通过，3 项性能测试未运行。[工作台](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M352-checked-workbench.log) 276 通过，12 项默认忽略。[单独运行](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M352-checked-offscreen.log) 10 项图形与 1 项原生文档监听通过。性能样本未运行。监听首次缺少原生文档配置，随后以 02b5d0bd 的旧 ABI 2 示例重试不兼容，按现行 ABI 3 同源构建 model_info 复测通过。未降低插件加载要求。
- 两次工作台测试编译与一次独立版链接因系统盘空间不足中断。保留了[失败任务缓存](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M352-interrupted-test-cache/paths.txt)和[后续缓存](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M352-inactive-cache/paths.txt)的路径与哈希，移至验证盘。只对验证目录的缓存和调试产物做可逆的磁盘压缩，复核内容一致，重新以一条编译队列完成。
- [新增回放](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-100152/log.txt) 27 步。初版样例把唯一处于盒内的 Panel 隐藏了，在启动回放前修正为只隐藏盒外的 Peer。两次重开、撤销、重做、源文件逐字节核对通过。[反转前](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-100152/qt-sections-plan.png)与[反转后](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-100152/qt-sections-reverse.png)的两侧边缘对比度从 [27,3690] 变为 [3686,0]，目视核对可见区域换侧。[关联回放](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-100212/log.txt) 的 14 项包括场景、剖面、盒、图层、历史和连续墙体。按 ID 映射比较 17 个关联模型，与已有基线一致，两批共留存 39 张 1500 × 880 截图。
- 仅本轮增量。两批均以 DX12 在 NVIDIA RTX PRO 6000 Blackwell Workstation Edition 上通过，第二批初始化第 2 次成功。后台帧间隔提示分别 3 和 38 次，最长 1.361 和 1.353 秒。首显前透明置底、鼠标穿透和禁止激活，退出码均为 0，全程无系统焦点。离屏软件 DX12 单列 1 项。上一全量为 M341。
- [调试版](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M352-20261227-100641/formo_workbench.exe) SHA-256 `E6FA705951879354A1F49D84451A614E3BBD7843AE523FDE90FDCC450DAE6873`。检查点 `checkpoint/formo-M352-20261227-100641`。普通鼠标、系统对话框、干净系统仍待验。无发布或发行范围变更。
- 下一项 U2aa。核对 `400d6bda^` 的 formats/igz.py:924、1871，core/layers.py:1127、1948 与 views/layers_panel.py:3109、4429。先用 [29 份图层目录样例](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M352-qt-folder-probes/results.json) 检查独立目录表、父映射和层归属，保留同名层与目录、创建顺序、空目录和场景绑定。旧目录动作本身不入撤销栈，原生仍须使用单一事务。折叠为会话状态，默认展开。下轮先比对期间改动，后台单客户端增量验证，功能大类结束做全量。

## M351 普通组内局部与混合选区改层

- U2u。对照 `400d6bda^` 的 `core/scene.py:525`、`views/main_window.py:7133`、`views/layers_panel.py:4720` 和 `views/tray.py:5783`。旧编辑上下文切到组内网格，三个改层入口使用当前选区。旧 `test_layer_assignment.py` 不能单独证明嵌套局部选择。原生 M350 的 `open_mixed_group(false)` 可拾取共边但命令禁用，见[修复前记录](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M351-red.log)。
- actions.rs 保留原有文档级限制，为普通组直接子项增加独立检查。app.rs 和 inspector.rs 共用按当前快照建立的成员索引。菜单、图层行、实体信息持有选区与完整编辑路径。native.rs 在会话锁内再次核对该路径。选择过期、进入共享定义、显式点、隐藏锁定层等不可写情形安全拒绝。普通组内全选或反选遇到锁层网格时跳过该网格。解析失败不退回整件 ID。大纲中显式整件操作保留原路径。
- document/regroup.rs 按可编辑父路径查找直属子项。散网格复用 layer_rows 与 SetAttributes，保留原始行、双面涂装、UV、尺寸和绑定。同层也先检查权限。member_motion.rs 仅在专用组内改层入口合并可选建层、成员属性和同级整件摆放，沿用 ChildProperty 与单文档事务。成员事件完整，根只上报一次，撤销重做按完整路径恢复选区。普通属性命令不混入其他拓扑写入。未增加依赖或修改文件格式。
- 首次工作台测试 3 个预期错误来自把父组的空原型当成叶网格。按成员编号追溯 proto 后通过。全选与反选另有 3 个断言遗漏首次修改矩形时新增的网格标记与属性历史。改为核对单条历史、图元计数和无重映射，保留完整同级比较。见 [原型记录](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M351-integrated.log) 和[历史记录](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M351-selectall.log)。
- [内核](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M351-kernel.log) 10 组 241 项通过。[工作台](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M351-workbench.log) 656 项通过，含[专项 12 项](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M351-history.log)。[另跑离屏](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M351-offscreen.log) 14 项通过，含软件 DX12。后台单客户端增量 [member-layer](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-091528/log.txt) 74 步和[关联 17 套](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-092020/log.txt) 全过，含 room。19 份关联 FM 在规范化标识后与既有结果一致。两批共 56 张内部截图，Panels 与 Trim 的红点按像素核对。客户端首显前透明置底，禁止激活且鼠标穿透，未获得系统焦点，均已退出。DX12 分别在第 7、5 次内部尝试恢复，实际使用 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。后台帧间隔提示分别 4、54 次，最大 1.235、0.858 秒，不能据此推定前台帧率。沿用 M341 全量基线，本轮为增量。CLI 只读打开 124 份样例，整个目录内容哈希未变。
- U2z 的 [50 份 v1 JSON 输入](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M351-qt-section-probes/manifest.json) 以 qt-scenes.fm 派生。[CLI 读取结果](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M351-qt-section-probes/results.json) 中 00–02 三份无模型剖面的对照可读，03–19 迁移候选与 20–49 错误或可能有损的输入均拒绝。源文件哈希不变。当前没有将新组合视作已支持。
- [本地调试版](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M351-20261227-092437/formo_workbench.exe) SHA-256 `FC124E732DAB8E918C6B7C62B97C10A2B1765E5FEC844BAAE8B7E5D9F11208DB`。[样例](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M351-20261227-092437/member-layer.fm) 的共边属于 Trim，左面与组内实例在 Panels，组外同源实例保留原层。检查点 `checkpoint/formo-M351-20261227-092437`。普通鼠标、系统文件对话框、干净 Windows 待验。只在本地开发，未修改 Alpha 发行范围。
- 下一轮从 U2z 的 Qt v1 JSON 开始。按 `formats/igz.py:1028`、`core/section.py:159`、`core/saved_views.py:186` 核对跨表 UID、活动引用、隐藏框、切割、填充和场景缺省值，先验证原文等价和转换后重开。旧 ZIP 与 U2aa 目录另列。恢复前检查工作区、五棵隔离树和新增指令。继续后台单客户端增量回放，功能大类完成后全量回归。

## M350 图层所属提示与图片选区

- 对照 `400d6bda^` 的 `core/layers.py:1336` 和 `views/layers_panel.py:3145`。先在 M349 复现组件层无标记、长列表未滚动到所属行、更改绘制层清空两图选区。首次长列表夹具从仅绘制面板的帧直接点视口，未命中。先刷新视口拾取区域后确认三处失败，见 [修改前记录](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M350-confirmed-red.log)。
- U2y。图层面板单独标点，无需改写文档、历史、绘制层或批量行目标。视口快照按定义记录可直接选择的散几何显式边面标签。局部选择用原始边面索引查标签，未标时为默认层，单独顶点无归属。原生整件保留自身层，完整散网格另列显式标签，覆盖三击或只留对象编号的全选。未进入的组和组件不遍历子项。隐藏项按大纲所选整件处理。换选滚动仅在所属层集合改变时触发，避免打断输入和手动滚动。
- 图层操作和历史回执须能证明是图层控件变化。图片先在旧修订确认选区有效，再在新快照核对会话、贴图、摆放、图层和可编辑性。任意图片失效时整批清空，避免移动对象悄然减少。图片本身的改层和历史继续按原事件恢复。该批无内核或 FM 写入格式变更。
- 首轮窗口回放中图层提示和状态栏正确，鼠标留在面板时对比选中与清选截图，建模区域完全相同，两图的八条边均未出现描边。Qt `views/viewport/image_planes.py:452` 在有选区时绘制边框。原生版把已选图片与放置预览一起放在指针所在的窗格。新增 [PointerGone 回归](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M350-red-outlines.log) 复现后，`view_grid.rs` 在各实时建模窗格按各自相机和裁剪区绘制，放置预览仍要求指针交互。替代画面和回放路径保留原门槛。
- U2aa。按 Qt `formats/igz.py:923,1871` 复制项目内 qt-scenes.fm 测试夹具，添加目录表、空目录、单项 folder、父关系和含同名图层的嵌套目录。原对照可读，[5 个变体](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M350-qt-layer-folders/results.json) 经 M349 CLI 只读打开均返回 2。未改动输入文件。缺少目录语义时不根据显示名称推断层级。
- 最终工作台增量 541 项通过，另跑默认忽略的 13 项离屏检查通过，包含独立的软件 DX12 用例。首次后台回放 [qa-20261227-085116](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-085116/log.txt) 及 [qa-20261227-085136](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-085136/log.txt) 覆盖新增图层提示与 19 个关联场景，含 room 及分面模型。修复图片边框后 [qa-20261227-085915](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-085915/log.txt) 复跑 89 步并检查八个边中点，[qa-20261227-085939](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-085939/log.txt) 复测 10 个分屏与图片场景。共覆盖 24 个不同场景，取得 98 张截图，逐次保存的 31 份关联 FM 与基线按标识归一化比对一致，前后两次图片样例亦一致。四批均为开发机原生工作台注入事件，DX12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。启动前设置透明、置底、禁止激活和鼠标穿透，四批均未取得系统焦点，退出码均为 0。后两批在第二次初始化时恢复 DX12。后台帧间隔最大 2.037 秒，不用作性能证据。调试目录 123 份 FM 由未改动的 M349 CLI 只读打开，目录内容与哈希未变。普通鼠标、系统对话框和干净 Windows 未验。图层迁移仍在进行，未跑全量，最近全量为 M341。
- 本地检查点 `checkpoint/formo-M350-20261227-090208`，调试版 SHA-256 `704ADC3F92227754B35B27F609B4E1337E0F382A4B9594D072F7792BD9F52579`。接续 U2u，在 `selection_input_tests.rs` 的 `open_mixed_group(false)` 内选择共边，核对 `actions.rs`、`native.rs`、`document/regroup.rs` 和 `batch/member.rs`，保留跨父级与共享定义检查。U2z 要区分旧平面与盒的激活默认值、米制填充间距和场景引用。发行范围不变。

## M349 剖面图层、场景与旧显示开关

- U2x。对照 `400d6bda^` 的 `core/section.py`、`core/scene.py:498`、`core/saved_views.py:186,346` 和 `tests/test_layers_panel.py:293`。旧 Qt 允许剖面挂图层，隐藏所属层时暂停剖切。原生版新剖面采用当前绘制层，旧版放在默认层。盒不挂图层。原工作台缺少剖面菜单项，图层行与换选保护测试也无法发起改层，新增 3 项先复现。
- `SectionEdit::AssignLayer` 只允许当前修订、具备资源写权限的原生工作台单步提交。新建目标层与改层共用一次事务。检查目标、显式源和可能随动停用的其他活动面。锁层仍切割，阻止预览与落盘，包含零位移预览。重复选同层不消耗撤销或重做。图层改名更新剖面和存有隐藏层的场景。提交、撤销、重做按当前文档事件回执恢复平面 ID，切换选区后的旧菜单不可移用。
- `checked_view` 与 `SectionVolume` 共用显示层集合。临时隐藏后恢复原切割，场景捕获有效切割，隐藏时保存的场景重新调用后保持停切。旧 Qt 场景没有 section 字段时，缩略预览与调用保留原来的框线和切割开关。明确 active 为空时停切。旧场景的填充和线型仍按自身样式恢复。
- `FM 41` 在平面有非默认图层时包装原版本。content_format 保留图片、场景、曲线或其他格式的原验证链。旧默认层文件不变。拒绝降级、无效层、盒上附层及错绑编号。旧 Qt 的 section_planes、section_boxes、数值活动编号及未转换的填充等仍单列 U2z。先核对原始字段和全文件重编码，再考虑转换。
- 13 组内核测试 300 项通过，另有 3 项发行性能测量默认跳过。重开测试第一次未命中原剖面，夹具只存模型，未存相机。按原标准俯视视角重新拾取后，右键、改层复选、同层不记历史、图层行、旧对话框换选、中文属性和锁层 M/Q 共 4 组通过。工作台相关范围 267 项通过。默认跳过的 9 项中另跑 8 项离屏图形测试通过，包含独显和单列的 DX12 软件适配器用例，另 1 项性能测量待验。
- [新增 section-layer](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-082655/log.txt) 92 步，7 张图。检查方块两侧像素与拾取。隐藏层显示完整方块，重显、锁层和重开均保留原切割，反转后切换到另一侧。样例中剖面 ID 1，图层 Cuts，内层格式 7，交叉填充，法线朝负 X。[关联 17 项](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-082730/log.txt) 61 张图，18 份模型按标识映射与历史输出相符。两次均为后台单客户端增量输入回放，首显前置底、透明、禁激活并允许鼠标穿透，全程无系统焦点，退出码 0。DX12 两次都在内部第 3 次尝试恢复，使用 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。两批最长帧间隔 3.659 和 3.385 秒，不作性能验收。上次全量 M341。另以更新后的 CLI 只读打开 122 份 FM，目录文件名与摘要保持不变。
- [调试版](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M349-20261227-083308/formo_workbench.exe)，SHA-256 `7B5E552446A4D3B426C79BCF9B4D73BDD2ABC02B6E84DB28BF715CD278108796`。本地检查点 `checkpoint/formo-M349-20261227-083308`。下一项 U2y 需区分图层行选择、当前绘制层和模型选区所属层。保留 `viewport_parts.rs` 的全覆盖选区语义，核对顶点、混合局部选区、图片、注记和剖面。继续单客户端后台增量回放。未做普通鼠标、系统文件对话框或干净 Windows 验收。未改变 Alpha 发行范围，未发布。

## M348 独立参考图片改层与剖面兼容性排查

- U2w。核对 `400d6bda^` 的 `core/layers.py::taggable`、`views/main_window.py::_assign_layer` 与 `core/history.py::AssignLayerCommand`。集成前单图、多图、目标选择、换选及受保护目标共 5 项工作台回归均复现改层不可用。单张或多张图片没有普通对象 ID。`actions.rs` 保存原始选区，菜单和实体信息按当前版本、图片与顺序核对。仅当所有源图片可编辑时允许改层。对话框或下拉列表换选后不可移用。
- `native.rs` 依据选区类型路由到同一文档。`document/regroup.rs` 和 `batch.rs` 复用既有图层及图片校验，按材料名称唯一解析原放置记录。只改 layer，不改图块、材质、叠放次序、透明度、位置与未选图片。新建层与改层只提交一次。全同层无事件，部分同层时仍按原点击顺序回选。保留组和组件边界，未开放外部配方写入。提交、撤销和重做后从可见图片重建整组选区。
- 内核 material_images 等 12 组共 266 项通过。工作台定向 85 项通过。扩展范围 469 项首轮 457 通过、7 项默认跳过、5 项失败。图片旋转、两项缩放、组内剪切和软边焊接失败时编译仍在进行，其中三项明确报等待模型命令超过 5 秒，另两项错误详情未完整保留，原因未定。编译结束后用同一测试程序、相同断言与时限将 5 项串行复测三轮，15 次全过。原范围复跑 462 通过、7 项默认跳过。另跑离屏图形测试 9 项通过。保留复测日志和首轮失败记录。
- 增量桌面回放。M341 之后的透明置底保护首显前生效，串行两次，退出码均为 0 且未获得系统焦点。实际为 Dx12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。[新场景](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-075129/log.txt) 共 94 步，8 张截图。检查[右键菜单](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-075129/reference-layer-menu.png)与[重开画面](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-075129/reference-layer-reopened.png)，文件中 West 在默认层，East 在 Elevations。重开核对两处采样和完整场景，单独移动 East 125 mm 后撤销。[关联回放](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261227-075201/log.txt) 覆盖图片、图层和混选 19 项，59 张截图，19 份 FM 与前次基线按标识映射后吻合。两轮最大后台帧间隔分别为 5.690 和 10.480 秒，不据此验收性能。上次全量 M341。CLI 只读打开 121 份 FM，核对整个样例目录的文件摘要未变。
- U2x。旧 Qt 的 `formats/igz.py` 分别保存 section_planes、section_boxes 与显示开关。`core/section.py:143` 与 `tests/test_layers_panel.py:293` 证明平面有可选图层，隐藏时停止剖切，盒没有此字段。Rust `model/fm_input.rs` 读取 sections，`model/cuts.rs::Section` 尚无图层。后续需核对旧 UID、场景引用、停切与恢复、版本和读写保真。`model/document/display.rs` 构造剖切体时需按场景实际图层过滤，保留活动状态，以便重新显示时恢复。隐藏边框与停切需分开。核对锁层平面改动和切换时对其他平面的影响、右键目标与历史复选。`scenes/qt.rs` 尚未验证带剖面的旧场景，不能把 UID 直接当作原生引用。未放宽文件拒绝条件。
- U2y。旧 `views/layers_panel.py::_mark_selection` 独立提示模型选区所在层。`inspector.rs` 尚未区分这个提示与图层面板自身的行选择。后续需保留批量锁定、显隐的行目标和当前绘制层。普通鼠标、系统文件对话框、干净 Windows 待验。
- [独立调试版](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M348-20261227-075214/formo_workbench.exe)，SHA-256 `6BE8AEA33EA68441B54C08C52A598543683A5FBB7295767A99B10819766353BA`。本地检查点 `checkpoint/formo-M348-20261227-075214`。下次先核对期间改动和隔离工作树，再按缺口继续。仅本地开发，未改 Alpha 范围，未发布。

## M347 顶层辅助对象、尺寸、引线与几何混选改层

- U2v。对照 `400d6bda^` 的 `core/layers.py::taggable`、`views/main_window.py::_assign_layer`、`core/history.py::AssignLayerCommand`。迁移前工作台 72 项聚焦测试中 6 项失败，复现仅标注、辅助线圆和混选不能改层、右键入口缺失。右击尺寸或引线时沿用左击拾取优先级，命中已选标注保留完整选区。属性读取原始行的指定层，过滤隐藏或锁定的图层时保留原索引。
- `app.rs` 和 `native.rs` 传递当前文档、版本、几何选区及三类项目行。`document/regroup.rs` 复核原行、顶层范围、可写层及几何约束。`dispatch_with` 只对原生工作台提供改层事务，允许只有项目行的真实写入。辅助对象复用移动补丁，尺寸和引线只交换图层字段。撤销重做复核资源授权。保留尺寸绑定、双面材质、UV、共享实例和同层项的选区。再次选择同层时不生成事件，工作台在文档、版本和编辑范围不变时复核并保留标注选区。显式顶点、组内局部、参考图片与剖面不走此入口。
- 工作台聚焦 77 项通过。内核 12 组 264 项通过，含资源授权与默认层读回。工作台相关回归首轮 1,162 项通过，3 项 `mixed_closed_` 触发 `selection_input_tests.rs:156` 的 5 秒等待上限。相同程序和超时设置单独串行复跑三轮，三项均通过，整轮分别用时 1.03、1.22、1.26 秒。首轮超时原因未定。13 项默认忽略中另跑 9 项离屏，DX12 独显 NVIDIA RTX PRO 6000 Blackwell 全通过。4 项性能探针未跑。
- 后台增量回放 `qa-20261227-070800` 跑完 `mixed-layer` 101 步。新建 Panels 同时移入一个面、一个实例、辅助点、尺寸和引线，撤销重做，仅选后三项移回默认层，核对仅省略三项 layer，撤销重做后重新打开，M 移共边 125 mm 并撤销。应用内截图 9 张。相关 `qa-20261227-070848` 的 21 项见 [回放清单](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M347-20261227-070844/replay-evidence.json)。两批共 92 张 1500×880 应用内截图。21 个旧场景的 FM 按声明顺序统一标识及证明值后与各自基线相同，保留拓扑指纹。两批分别记录 15 和 148 次后台帧间隔提示，最长分别为 4.678 秒与 10.386 秒，未作性能验收。两次都在首显前全透明置底、禁止激活、鼠标穿透，结束日志确认未获系统焦点。桌面回放使用同一型号的 DX12 独显。上一次大类全量是 M341，本轮为增量。另用现有 CLI 只读查询 120 份样例，核对目录内容和文件哈希不变。
- [独立调试版](D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M347-20261227-070844/formo_workbench.exe)，SHA-256 `789359215975EBC6A8062C843199A784539FC94ABD989C49008D53EEEB3D4947`。本地检查点 `checkpoint/formo-M347-20261227-070844`。下次先核对期间修改，保留隔离分工，优先核对参考图片的独立图层字段及 FM 重开。`document/layer_rename.rs` 已处理图片层名。`model/cuts.rs::Section` 未见图层字段，剖面需先判定存储和兼容范围。日常增量，功能大类结束再全量。普通鼠标、系统文件对话框和干净 Windows 待验。未改变 Alpha 范围，未发布。

## M346 整张网格加选顶点的改层保护

- U2u。M345 复审提出的边界。双击独立矩形，按 Ctrl 加选角点和另一矩形的一条边。旧的部分选区判定发现整张网格已覆盖全部边面，会按整件发送该网格并丢掉单独加选的角点。selection_layer_explicit_vertex_on_whole_sheet_never_disappears_from_mixed_pick 首次在命令仍启用处失败。actions.rs 在全选和局部混选时都禁止含显式顶点的改层，app.rs 同时保护属性命令。检查原几何、选区和减选后的恢复。其他工具和内核保持 M345 的实现。
- 66 项针对性、1,039 项关联工作台测试通过，默认忽略的 4 项离屏显卡检查另跑通过。增量 qa-20261227-063327 通过 selection-layer、tree-layer、layer-rows、annotation-unique-vertex 共 4 项。显式角点与完整选区同时选中由工作台输入测试直接覆盖。DX12，NVIDIA RTX PRO 6000 Blackwell。首次显示前透明置底、穿透且无激活，日志核实全程无焦点，已退出。22 次后台帧间隔，最长 2.954 秒。应用内截图 20 张，1500×880。4 份关联 FM 规范化一致。119 份样本 CLI 只读打开前后哈希不变。未重复 M345 内核测试，上次大类全量 M341。
- 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M346-20261227-063420/formo_workbench.exe`，SHA-256 `8235FE1E81AEC9DEAF98C556FBC44A0487426834DC1F6D5978F1D25D27198792`。本地检查点 `checkpoint/formo-M346-20261227-063420`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M346-20261227-063420/`。先核对期间改动。后续核对辅助对象、标注与整件混合改层的存储、历史及入口。继续保留 S11a、U4i、IFC、D13d 等限制。普通鼠标及系统文件对话框、旧版客户端和干净系统未验。未扩大 Alpha 范围。

## M345 顶层局部边面与整件混选分层

- U2u。400d6bda^ 的 core/layers.py::taggable、views/main_window.py::_assign_layer、core/history.py::AssignLayerCommand 允许边面和整件同层操作，过滤同层行，并可同一步新建层。旧版也支持标注、辅助对象和参考图，原生需单独核对各类地址、存储格式和保护条件。组内整件仍走 U2r。
- 三个开发树、回放树和集成树以 5ed80874 的 M344 源码为基线。actions.rs 将替换时的局部选择校验移入 RowTargets，同时核对改层对话框、命名和图层行。inspector.rs 显示实际的局部行标记，混合值显示「混合」。app.rs 阻止局部选择落到整件分支。native.rs、document/regroup.rs 在原文档内复用 DefineLayer、SetAttributes、AssignLayer 和编辑历史。只改原行图层，保留双面贴图、材质、软边、尺寸和其他实例。默认层清空标记，同层空操作不记历史。
- 初验 8 项中 5 项因原入口禁用失败。接通后 58 项中 3 项失败。两个断言未计入属性修改产生的拓扑历史，第三个在弹窗尚未退出时模拟换选。现在逐条检查元素数、无重映射、前后历史衔接，并分帧验证同一网格换选和实体信息下拉框。后台首轮 qa-20261227-062052 在第 70 步停止。回放误认为清空层标记后会恢复旧历史编号。topology/lineage.rs 的每次变更均接续上一条，即使属性值相同。修正回放，逐步验证历史前缀、输入输出、几何及其余场景，保留失败日志。复跑 qa-20261227-062228 已通过第 70 步、重开和移动。第 89 步撤销仍引用首次改层的快照，现改为保存时经过三次改层的完整场景，保持逐字段相等。
- 工作台针对性 60 项、关联 1,156 项和内核 11 套 251 项通过。13 项默认忽略，单跑其中 9 项离屏显卡测试通过，另 4 项为性能测量。增量 qa-20261227-062343 的 selection-layer 93 步、qa-20261227-062411 的 16 个关联场景通过。DX12，NVIDIA RTX PRO 6000 Blackwell。后台帧间隔记录 10 和 72 次，最大 1.367 和 3.314 秒，不作普通交互性能结论。首次显示前透明置底、穿透且无激活，成功场次均记录全程无焦点并退出。应用内截图 9 + 66 张，1500×880。16 份关联 FM 规范化一致，重开、移动、撤销、再存与原三次改层状态规范化一致。119 份样本经 CLI 只读检查，目录哈希不变。上次全量 M341。复审提出的整张网格加选角点再混选其他网格的情形另验。
- 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M345-20261227-062404/formo_workbench.exe`，SHA-256 `6360A78743D56ACBF5693CBA9BBA5071303D4549E9FEB15EFFB382EA58B2681E`。本地检查点 `checkpoint/formo-M345-20261227-062404`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M345-20261227-062404/`。先核对期间改动。普通键鼠、系统文件对话框和干净 Windows 待验。未扩大 Alpha 范围。

## M344 混选时替换组件

- U4t。对照 400d6bda^ 的 views/main_window.py::_on_replace_component、replace_selection_with 和 core/history.py::ReplaceComponentCommand。旧版过滤非组件，菜单排除所有已选定义，卡片允许指定已选定义来统一组件。M343 的原生入口只接受纯组件。三个开发工作树、回放树与集成树从 1c90fabc 开始。
- actions.rs 与 components.rs 分开记录完整选区和可替换的整件实例。native.rs 提交时绑定会话和修订，document/regroup.rs 复用独立化的整件与局部校验及原替换事务，保留普通组、未编组点边面、辅助对象、尺寸和引线的精确选择。沿用原定义保留、绘图轴、尺寸、图片、锁层、共享引用和插件记录保护。组内替换仍禁用。
- 初验 48 项中 5 项未通过，确认新混选入口与旧条件冲突。修复后分别加入组件卡片菜单打开期间变更选区、模拟局部旧选区指向组件两例。两例首次失败，前者会更改模型，后者会错误启用命令。现同时检查面板、右键菜单的原选区和每个目标是否为整件。选回原选区可继续。
- 复测 50 项，关联工作台 1,144 项通过、12 项默认忽略，另单跑其中 8 项离屏显卡检查通过。内核 11 套 248 项通过。增量 qa-20261227-060544 的 mixed-replace 和 qa-20261227-060610 的 16 个关联场景通过，覆盖 U4q、嵌套、保留定义、独立化、原位解组、重开后 M 移动共边。DX12，NVIDIA RTX PRO 6000 Blackwell。第二批初始化第二次成功。两批记录 7 和 67 次后台帧间隔，最大值 1.868 和 2.417 秒，均在起始阶段。不据此推断普通交互帧率。首次显示前透明置底、鼠标穿透，全程无前台焦点，均已退出。应用内 1500×880 截图 6 + 63 张，16 份已有 FM 仅归一化生成 ID 和绑定校验值后与基线相同。独立目录 118 份 FM 经 CLI 只读检查，目录文件哈希不变。此前大类全量 M341，下一项对照 U2r 顶层局部改层。
- 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M344-20261227-060625/formo_workbench.exe`，SHA-256 `3594C7B887098143260FDF8090E3BEE99B76135A655CCA319173E17A08741449`。本地检查点 `checkpoint/formo-M344-20261227-060625`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M344-20261227-060625/`。先核对期间改动。保留 S11a、U4i、IFC、D13d 等限制。普通键鼠、系统文件选择框和干净 Windows 未验。未扩大 Alpha 范围。

## M342–M343 独立化时保留伴选项并接续 M

- S11l。400d6bda^ 的 views/main_window.py::_on_make_unique 仅作用于组件。独立工作树从 939b1582 出发，2a1b3af5 冻结 M342 源码。actions.rs 恢复标注混选入口和辅助对象右键菜单，app.rs 与 native.rs 区分整件与局部选择。document/regroup.rs 对当前修订的组件集合和可选的自动改名逐项核对，原操作与选区同一条历史，主菜单、右键、撤销和重做共用。
- M342。首次测试误把独立化后的尺寸端点校验值当作不变量。地址包含定义序号，应更新两端校验值，同时验证路径、边、端点和局部坐标不变。编辑菜单十行后需滚动，测试改用实际子菜单和滚轮，等滚动停止后点击可见行。复测 34 项、关联 1135 项、内核 241 项通过。另有 12 项默认忽略。
- S11m。M342 对单独顶点伴选会禁用独立化，内核及工作台先复现。2a1b3af5 之上用首见顶点序号、可见原始端点、边来源和截断标志重建精确选区。隐藏一条边时，另一条可拾取边仍能提供公共端点。测试区分两条邻边都隐藏、仅余一条、软线、锁层、剖切盒截断点和重复行。保持普通复制、全选与反选规则。
- S11n。40 项初验中 1 项在重做后按 M 报 permission。leaders.rs 的标注验证只识别纯局部或纯整件。现仅接收工作台真实目标、绑定原网格的局部批量移动、不同整件的平移和有序的辅助对象及标注移动。按对象朝向反算局部向量，逐项校对世界位移。保留原工作台权限、事务、相邻拓扑和引用检查。新增旋转 90°、错误位移、越序、重复和失效引用测试。预览不提交，确认一次，撤销、重做和重开后核对整份 FM。
- M343 隔离集成内核 245 项通过。工作台定向 50 项、关联 1137 项通过，默认忽略 12 项中另测 DX12 独显离屏 8 项通过。4 项性能测试未运行。最终回放新增六帧验证 M，普通程序及测试程序分别从合入的源码构建。054231 单客户端后台增量的 2 项、054311 关联 16 项均通过。后端 DX12、NVIDIA RTX PRO 6000 Blackwell Workstation Edition，关联组初始化第 2 次恢复。均有首次显示前保护和无系统焦点记录。57 张截图、18 份场景，保留的新例 2 份，其余与 M341 归一后相同。顶点保持在共边上端，M 向右 125 mm 带动三边两面、独立组件、辅助点和引线文字，下端、底边尺寸和原组件不动。一次撤销后保存重开再移整条共边。开发版 117 份 FM 的 CLI 只读查询后哈希未变。本轮增量，最近全量见 M341。先接续 U4q、400d6bda^ 的 _on_replace_component 和 components.rs 的 can_replace_components，区分开始时的伴选和菜单打开后选区发生变化，保留目标绑定、未放置定义与编辑范围的保护。
- 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M343-20261227-054327/formo_workbench.exe`，SHA-256 `455C96C1DF4521D30E4AF83846960886EE873B4487D160E08EC27CA99408C6BC`。本地检查点 `checkpoint/formo-M343-20261227-054327`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M343-20261227-054327/`。先核对期间改动。保留 S11a、U4i、IFC、D13d 等限制。普通键鼠、系统文件选择框和干净 Windows 未验。未扩大 Alpha 范围。

## M341 原位解组保留带尺寸的邻面

- S11k。M340 的原位解组曾报 object_in_use。先核对 6a6d1e10 和隔离工作树。内核新增 3 项中 2 项先复现，再由 document/loose.rs 在首次确认直边接触时保留原有带尺寸的网格编号。沿用 topology::join::plan 和已有来源映射。验证单击和双击面、两侧绑定、跨件尺寸、插件引用和仅包围框重叠。两侧均须保留原编号、不能确认后续接触或无法保全插件引用时拒绝。
- 工作台回放覆盖两条不同路径。原位解组后只选新面和四条边，撤销恢复原组、第二个辅助点、尺寸和引线，重做再次回选释放几何。重开移动共边 125 mm，实际尺寸由 1 m 变为 875 mm，界面按米显示 0.88。另一路先移开组 1250 mm 再炸开。原散边、右面与绑定均保留。
- 仅测试入口 desktop_replay.rs 在首次显示前为自身窗口设置全透明、鼠标穿透、禁止激活和置底，拦截后续置顶或改样式请求，逐帧检查并过滤系统剪贴板与焦点操作。后台截图来自应用渲染结果。普通客户端显示行为不变。
- 同源隔离集成内核 239 项通过，工作台定向 30 项、关联 1132 项通过，12 项默认忽略。单独核对本轮 1447 项清单的测试程序后，离屏 8 项通过，4 项性能试验未运行。场景缩略图首次初始化重试至第 10 次恢复。早先一次使用旧缓存的离屏结果排除。Windows DX12，NVIDIA RTX PRO 6000 Blackwell Workstation Edition。051152、051227 后台增量分别通过 2 项和 11 项，共 37 张图。051438 单客户端全量通过 278 项及 75 步建模，含 move-axes、inset、window、room。剪贴板组 0–1129，后续覆盖至 1198，130 和 979 这次通过，保留偶发记录。492 张 PNG、367 份 FM，359 份匹配 012558，8 份匹配后续增量。按出现顺序归一标识符及对应引用，保留绑定校验值的相等关系和拓扑指纹。见检查点 replay-evidence.json、full-evidence.json。增量和全量均记录首次显示前保护和无系统焦点结束。开发版 115 份 FM 的 CLI 只读查询未改变文件。
- 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M341-20261227-051242/formo_workbench.exe`，SHA-256 `DDB027BBD315596977F0A4D9AAE88CA09FCC5BB979AD00860CEAFDC2CB3CAB17`。本地检查点 `checkpoint/formo-M341-20261227-051242`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M341-20261227-051242/`。接续前核对期间改动与 939b1582 上的三开发、测试和集成工作树，再处理 S11l 组件独立化伴选。日常增量，大类收尾全量。保留 S11a、U4i、IFC、D13d 等限制。普通键鼠、系统文件选择框和干净系统未测，Alpha 范围不变。

## M340 混选辅助对象或标注时炸开单个组

- S11j。旧版 400d6bda^ 的 views/main_window.py::_on_explode_group 在选区中查找组。原生以单个顶层组为限。三开发和测试工作树从 0f91a3f4 出发。集成保留 M339 的截图修正，按 4801b201 校对生产源文件。
- actions.rs、app.rs 对当前伴选项核对可见性、编辑范围与原始索引。document/regroup.rs 只接收绑定当前修订、单步、顶层容器的 Ungroup。由既有解组计划恢复原边、面及实例。撤销恢复原组和伴选项，重做只选择已释放的几何。保留图片命令、多组、内层混选、过期及绑定冲突的保护。
- 首轮 26 项工作台验证中 1 项失败。辅助对象有独立右键菜单，快捷键已通而菜单漏项。补入相同启用条件下的“炸开组”，复测 26 项通过。隔离集成内核 regroup、history、events、members、assembly、element_visibility、fm_attributes、removal、dimensions、leaders 和 material_images 共 234 项通过。
- 025753 首次桌面回放第 45 步缺辅助点。闭合组优先于组面上的同位辅助点，见 selection_input_tests.rs 已有的独立组件案例。脚本改选右侧未封组面上的第二个点，要求解组前和撤销均选中索引 1，区别于建组时的索引 0。保留原拾取规则。
- 025904 改选后，原网格带有尺寸，炸开时需并入释放件。document/loose.rs 的普通直边合并保留释放件编号，document/removal.rs 拒绝移除带有尺寸的邻件。030158 软件渲染验证拒绝前后原修订与整份场景不变，脚本未先拾取移动基点，随后移动未发生。补入整组 M 点基点、输入 -250mm,0,0 和边界核验。030338 软件渲染复查，移开 250mm 仍和封面后留下的边框重叠，按设计拒绝。改为 -1250mm,0,0，量得离原边框 250mm，离散边 350mm。与带尺寸邻件相接时的保留策略需单独核对。
- 工作台 1128 项通过，默认跳过 12 项中另跑 DX12 RTX PRO 6000 离屏 8 项通过，4 项性能测试未跑。114 份 FM 在 CLI 中只读查询且哈希不变。独显增量 qa-20261227-030538 成功，未占前台。8 张截图、1 份场景模型。重开后移动右面左边 125mm，尺寸由 1m 变为 0.875m，已释放的面与散边不动。独显全量 qa-20261227-030618 通过 14 项，含剪贴板 130 和 979。用户暂停时停止在 move-axes，53 个 FM 中 52 个与前次全量匹配，未完成的 move-axes.fm 拓扑历史不同。该次不记全量通过，S11k 合并后重跑。
- 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M340-20261227-030557/formo_workbench.exe`，SHA-256 `3FDD793BD39BB052ABDCA6FC4C9B3B54C9C3B0D0EF874913E6A974490B838713`。本地检查点 `checkpoint/formo-M340-20261227-030557`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M340-20261227-030557/`。先核对期间改动，再接续 S11k 解组共边时保留带尺寸邻件。保留 S11a、U4i、IFC、D13d 等限制。普通键鼠、系统文件选择框和干净系统未测，Alpha 范围不变。

## M339 混选标注时用 Q 旋转、复制和阵列

- D12m。400d6bda^ 的 tools/rotate.py 取组和局部几何，并另收集辅助对象。标注不单独旋转。三个隔离开发工作树从 3369d8d8 出发，分别处理旋转历史、引用与存储、工作台输入。测试工作树补两条场景。主线程集成并复核生产入口。
- 初测 4 项失败，Q 被禁用。actions.rs、app.rs、modeling_tools.rs 让顶层混选保留标注，定轴时记录选区与版本，落点时复核。只有标注、失效行、基点后缩减为另一有效选区均不提交。viewport_leaders.rs 用当前旋转矩阵预览绑定端点，复用内核标注布局。工作台验证鼠标预览与落点的文字位置差小于半像素。若旋转使原尺寸失效，操作原子拒绝。
- 第一轮接通后两项暴露原件旋转会丢混选。document/redraw/motion.rs 在原事务绑定伴选行，按拓扑变化核对原面与边，无法证明的情况整批清空选区。单独选面改角时事件记录的是相对于前一角度的变化，历史保存的是相对于原始图形的变化。单独绑定实际改角事件，拒绝内容相同的另一份事件和过期修订。native.rs 统一恢复继续编辑和撤销重做选区。document/array.rs 核对同一方向、中心与角度，旋转副本的历史保持首次撤销才恢复标注。
- 023044 首次回放第 117 步在重开后移动原面时失败。测试原本要求整组记录完全相同，未区分几何变化产生的拓扑历史。改为单独核对新历史只有一条、前后指纹不同、输入输出为 6 点 5 边 1 面且无重排，再核对所有对象、所有原型、原四角、尺寸绑定、引线和辅助对象。此处只改回放。
- 023331 枚举独显失败后使用 DX12 Microsoft Basic Render Driver，已将本测试进程调至低于正常优先级。12 项完成的 FM 与原基线一致，在 reference-turn 的像素检查中止。截图已写出。desktop_replay.rs 原先在跳帧时直接返回，可能漏掉该帧唯一的回执。现将截图引用保留到下一次脚本步骤，desktop_replay_preferences.rs 的九处像素验证继续使用原取样位置和阈值，应用仍只收到一次原事件。仅回放程序有改动，软件后端本轮未通过。
- 内核 array_relayout、rotation、redraw、dimensions、leaders、history、events、regroup、removal、element_visibility、fm_attributes、members、assembly、material_images 共 311 项通过。工作台 1123 项通过，另 12 项默认忽略，其中 8 项在 DX12 RTX PRO 6000 离屏通过，4 项性能测试未跑。113 份 FM 的 CLI 只读核对通过且哈希不变。增量 023258、024640、024944、025156 均为 DX12 NVIDIA RTX PRO 6000，后三批分别在第 3、2、5 次成功初始化。后台单客户端 2+12+22+2 项全部通过，无系统焦点。reference-turn 重叠一次，共 37 个不同场景。rotation 282 步，room、modeling 含第 75 步。既有 FM 归一化标识和证明令牌后保持一致，保留拓扑指纹。新场景单独留样。详见 replay-evidence.json。M340 混选炸开组完成后全量回归。
- 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M339-20261227-023328/formo_workbench.exe`，SHA-256 `03C742244AA4001C6E59FCB5A581F1C1BBC4ED5C0CC4077CA4229686F287BE8F`。本地检查点 `checkpoint/formo-M339-20261227-023328`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M339-20261227-023328/`。先核对期间改动，再接续 S11j 单组与辅助对象或标注混选时炸开。保留 S11a、U4i、IFC、D13d 的限制。普通键鼠、系统文件选择框和干净系统未测，Alpha 范围不变。

## M338 混选标注时用 M 复制和阵列

- D12l。400d6bda^ 的 tools/move.py::_make_copy_builder 取组、边、面和辅助对象。此前预览已排除标注，提交却拒绝混选。先复现 5 项工作台测试失败。三个开发工作树分别处理复制历史、引用和重开测试、视口输入测试。主线程核对四个工作树与 M337 的差异，集成生产调用。测试工作树补两条回放并串行运行集成版本。
- modeling_tools.rs 和 actions.rs 复核层、剖切、可编辑范围和选区。app.rs、native.rs 只在首次 M 复制时把原标注交给 document/array.rs。复用单次文档事务，核对根层原件、辅助对象、位移和标注行。伴选记录不进入阵列源或 FM，改数和重做只选副本。再按 Ctrl 切回普通移动仍跟随绑定端点。不复制标注绑定。原先直接拒绝复制的回归用例改为验证发生实际冲突时整批回滚。
- 首轮截图中底栏正确，实体信息仍提示文字会移动。inspector.rs 与 annotations.rs 现共用选择判断，复制时按钮显示“应用复制”。单独验证面板输入 500 mm，只有辅助点或另带一条边时标注均保持原位，撤销恢复原混选。
- 内核增量 262 项，工作台增量 1,096 项通过，默认跳过 11 项中另跑 8 项 DX12 离屏通过。后台桌面增量 020332 新增 2 项、020358 相关 14 项、020505 同一圈墙和基础建模 2 项至第 75 步。面板修正后 021043 两项及 021112 六项通过，含 tree-move。共 19 个不同场景。均记录无系统焦点，独显 Dx12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。除 020358 外分别于第 8、4、3、2 次尝试恢复 DX12。两张预览图确认标注提示与按钮。核对复测及已有 FM 的标识对应关系和其他字段。111 份示例经 CLI 只读查询哈希不变。大类未结束，本轮未重跑全量。
- 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M338-20261227-021104/formo_workbench.exe`，SHA-256 `8F9562C4E87CD52E03292D51E10A83B41C07406D72BCFB572D8F704083B4D66D`。本地检查点 `checkpoint/formo-M338-20261227-021104`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M338-20261227-021104/`。先核对期间改动，再沿 D12e 对照 tools/rotate.py 的 gather_targets 和 _moved_guides，验证 Q 的旋转、复制及阵列，区分随顶点更新的尺寸与留在原处的文字。继续跟踪 S11a、U4i、IFC、D13d。普通键鼠、系统文件选择框和干净系统未测，Alpha 范围不变。

## M337 几何与标注混选时建组和制作组件

- S11i。400d6bda^ 的 views/main_window.py::_on_make_group 和 _on_make_component 仅收集边、面和组。新版混选尺寸或引线文字后这两个入口都曾禁用。先复现 5 项输入失败。开发分工为内核历史、引用与文件保护、视口输入。主线程在独立工作树集成并与主目录逐文件核对，测试单客户端后台串行。
- actions.rs 在命名时核对原局部选区、项目行、版本和编辑范围。native.rs 与 document/regroup.rs 在同一次操作中保存辅助点、尺寸和引线原始选择，撤销复选、重做只选新建项。图层、剖切、组件隔离和尺寸引用检查仍生效。拒绝会吞并受测原件的操作。核对 M 移动时以鼠标放置后实际保存的偏距为准，尺寸和引线偏距都须准确增加 125 毫米，原锚点不动。
- 增量。内核 202 项通过。工作台 1,089 项通过，11 项忽略中单跑 8 项 Dx12 离屏通过，3 项性能未跑。原生桌面三批 qa-20261227-015215、qa-20261227-015239 和 qa-20261227-015358 共 20 项通过，含 2 项新增和 16 项相关套件，另有连续建筑、基础建模至第 75 步。两个新样例各留 1 面在外，1 面进入组或组件，保留 2 个辅助点、1 条引线文字和原件上 1 米关联尺寸。20 份既有模型按 M336 规则归一后与基线一致。Dx12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，单客户端后台运行，未取得系统焦点。另在命令行只读查询 109 份 FM，哈希不变。本轮未重复 M336 全量。最后一批 DX12 在同一进程第 3 次尝试恢复，未转软件渲染，原因待观察。
- 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M337-20261227-015307/formo_workbench.exe`，SHA-256 `673084E258992E4A5A2674449014A0B6573962A7F44A7FCDA1EDD73A848037E9`。本地检查点 `checkpoint/formo-M337-20261227-015307`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M337-20261227-015307/`。先核对期间改动，下一轮沿 D12e 对照 tools/move.py::_make_copy_builder，核对 M 加 Ctrl 混选复制、预览、改数和撤销。完整复制标注绑定与 Q 旋转须单独定界。继续跟踪 S11a、U4i、IFC、D13d。普通键鼠、系统文件选择框和干净系统未测，Alpha 范围不变。

## M336 混选标注时复制与剪切几何

- 400d6bda^ 的 views/viewport/clipboard.py 中 copy_selection 和 cut_selection 只处理几何。原生工作台在混选标注后禁用命令。先复现 5 项失败。3 个开发工作树分工处理内核、引用回归和视口测试。主线程接入命令、提示和历史。测试工作树维护唯一后台回放队列。
- M15c、M15d。actions.rs、native_clipboard.rs 与当前可见可编辑的行核对，只计算几何的粘贴基点。native_removal.rs、native.rs 在确认框和提交时分别核对会保留和会删除的行，换选或取消不提交。document/removal.rs 复用原始行及图层校验。保留项不占删除额度。撤销一条历史复选原边面、辅助对象、尺寸及引线文字。只有剪切成功才替换内部剪贴板。只选标注、组内混入项目标注或会破坏引用时继续拒绝。Delete 的范围与 M 的联动保持原行为。
- 内核 222 项，工作台 1,084 项通过。11 项忽略中单跑 8 项 Dx12 独显离屏均通过，3 项性能未跑。输入测试中一处粘贴坐标在屏幕外，改用可见的 250 毫米间距并核对落点。独立命令行只读查询 107 份 FM，哈希未变。增量 qa-20261227-012158、qa-20261227-012218 共 14 项通过，12 份既有模型一致。全量 qa-20261227-012558 默认 270 个具名套件及建模至 75 步一次通过，未启用可选插件。clipboard 套件 1,130 步，含后续扩展覆盖 1,199 个步骤，130、979 未复发。保存 446 张截图。统一临时 ID、引用及命名空间后，349 份 FM 匹配 M333 全量，10 份匹配本类增量，拓扑指纹保留。Dx12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，单客户端原生后台回放，全程未获得系统焦点。
- 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M336-20261227-012347/formo_workbench.exe`，SHA-256 `576AD82003AD7DD8CD8F66C28773EE6FCE0E3E9210542648180B1B07157758CE`。本地检查点 `checkpoint/formo-M336-20261227-012347`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M336-20261227-012347/`。接续前核对期间改动，下一项沿 S11g 核对建组和制作组件。S11a 共享定义内封组、U4i、IFC、D13d 继续单列。普通键鼠、系统文件选择框和干净系统未测，Alpha 范围不变。

## M335 独立地形跨项目复制和插入

- M13d。400d6bda^ 的 core/terrain_mesh.py::terrain_group 创建普通三角面组，core/group.py::copy_group 保留组属性。原生地形另有地形显示设置和测量引用。先复现四处工作台失败，涉及原位粘贴、普通放置和缺少限制提示。三名开发分别负责内核、文件及引用回归、输入测试。测试负责串行回放，主线程负责工作台提示、审查与集成。
- document/clipboard.rs 在捕获时检查纵断面和测量绑定，后续组件重联和跨项目导入保持此范围。两端旧编号相同也不重绑。无绑定快照不受其后添加的剖面影响。带绑定的快照即使原件解绑也须重新复制。单地形插入保留组名、图层和材质，原有项目级受保护数据及自动套组检查仍适用。native_clipboard.rs 和 actions.rs 用同一个判断解释禁用原因，键盘显示短时提示。剪切仍需逐次核对、确认。独立地形仅在顶层放置。
- 内核 16 套 290 项通过。工作台 1079 项通过，11 项默认忽略中另跑 8 项 DX12 离屏通过，3 项计时未跑。中英文 Ctrl+V、Ctrl+Alt+V 禁用提示保留选区、修订和 FM 内容。Windows 开发机 DX12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，后台增量 qa-20261227-010416、qa-20261227-010444、qa-20261227-010938、qa-20261227-011118，单客户端未获系统焦点。terrain-transfer 和 terrain-insert 重开后分别修改等高线、撤销和起伏，原件峰顶 0.6 m，目标 0.5 m。35 个点的平面位置保持一致。原位粘贴 X 为 0，插入 X 约 0.5 m。24 项关联回放、剪贴板 1130 步、连续房间与末段建模通过。54 张应用截图，75 份既有 FM 比对一致，CLI 只读查询 105 份样例哈希未变。上次大类全量见 M333，当前剪贴板大类仍在检查混选行为。
- 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M335-20261227-010705/formo_workbench.exe`，SHA-256 `DA021720FBA42A3D38A038BA2FB37768B11AD7B3DE951779F5518E53226A472D`。本地检查点 `checkpoint/formo-M335-20261227-010705`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M335-20261227-010705/`。核对期间修改后，沿 M15a、M15b 查局部几何和尺寸或引线文字混选时的复制与剪切，保留引用保护和删除确认。继续记录 S11a、U4i、IFC、D13d 与剪贴板偶发情况。普通键鼠、系统选择框和干净系统未测，Alpha 范围不变。

## M334 原生立体字跨项目顶层转移

- 400d6bda^ 的 views/main_window.py::_sync_foreign_clipboard 和 core/group.py::copy_group 保留另一打开项目的选择及文字设置。新工作台继续用内部剪贴板，不访问系统剪贴板。三名开发分别负责内核、文件与引用保护、工作台输入。测试负责后台回放，主线程集成、修正中英文去向提示和阵列复测。先在 M333 复现 6 项拒绝，合入后 lettering 14 项通过。
- document/clipboard.rs 区分普通组、限顶层的完整原生字牌、仅原项目顶层的地形。转移前核对来源与涂装，目标重绑字形及共享家族。已转入的阵列数据不能转发，重新选中实物后可再复制。单牌模型插入沿用资源映射和原组位置。多根自动套组、嵌入父组、个别字形修改和丢失引用继续拒绝。可编辑的旧 assembly.fm 接收新原生字牌后保留原组、原型及设置，重开能继续改字。D13d 的旧 Qt 文字记录仍不转换。
- 内核 19 套 381 项通过。工作台 1074 项通过、10 项默认忽略，另跑 8 项 DX12 离屏通过，未跑两项计时。扩展阵列用例后再过 18 项，涵盖复制和剪切后放置、3x 改 2x、逐步撤销重做、重开只改末件。后台增量 qa-20261227-005304、qa-20261227-005330、qa-20261227-005536、qa-20261227-005714，单客户端 Windows 开发机 DX12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，未获系统焦点。solid-transfer、solid-insert 从 I 改为 O8墙，源文件仍为 I。前者不带墙，位置不变，后者落点 X 约 0.5 m，保留 Signs 图层。24 条关联路径、剪贴板 1130 步、连续房间和末段建模通过。61 张截图，70 份既有 FM 比对一致。CLI 只读查询 101 份示例，哈希未变。本批为增量，大类全量见 M333。
- 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M334-20261227-005333/formo_workbench.exe`，SHA-256 `7BBD1314479C0C9370FC787F25CDD3234CE63B0C839EFE55A29A18CE8A55C71A`。本地检查点 `checkpoint/formo-M334-20261227-005333`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M334-20261227-005333/`。核对期间改动后检查独立地形跨项目的条件，尤其测量引用、海拔、图层和纵断面。保留 S11a、U4i、IFC、D13d 及剪贴板偶发记录。普通键鼠、系统文件选择框和干净系统未测，Alpha 范围不变。

## M333 顶层地形复制与整组复核

- 对照 400d6bda^ 的 core/terrain_mesh.py::terrain_group、core/group.py::copy_group 和 views/viewport/clipboard.py。开发分工为内核、引用兼容和工作台交互，测试负责唯一后台回放队列，主线程集成并复核。此前整组复制与移除受阻。修复后又复现重开点选原件、面板仍修改副本的问题。app.rs 和 terrain.rs 同步视口、大纲及面板，清除旧拖动，显示序号以区分同名地形。复制测点地形不会触发导入时的视图重置。
- batch/assembly.rs、terrain.rs 复用源网格及落位检查，要求独立、直立且满足存储精度。document/clipboard.rs 核对测量记录本身，撤销导入后复用同一序号不能把旧剪贴板绑到新记录。纵断面只跟随原件。native_removal.rs、document/removal.rs 限定当前复核的整组，保护纵断面、尺寸和插件引用。继续拒绝嵌入组、跨项目地形、布尔消耗与无确认删除。保持同一原生文档、事件及历史。
- 内核 17 套 290 项。工作台以修复面板后的 1070 项通过为准，默认跳过 10 项，其中 8 项另跑 DX12 离屏通过，未测两项计时。后台增量 qa-20261227-002008 和 002040 共 25 项，002530 复验 11 项。全量 qa-20261227-002708，Windows 开发机 DX12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，全程单客户端未获系统焦点。264 个具名场景及末段 75 步建模通过，含剪贴板独立 1130 步、后续覆盖至 1198、立体字、地形、墙带和相邻开口。保存 431 张应用截图，抽查原件和面板等高线。规范化随机身份、引用及证明标记后，338 份 FM 与 230838 全量一致，11 份与新增场景基线一致。97 份调试目录样例经 CLI 只读查询，哈希未变。
- 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M333-20261227-002753/formo_workbench.exe`，SHA-256 `3DEA49FC92A65353571208B70FFBFD4A7D4580B7EA75CA4907964840672A1677`。本地检查点 `checkpoint/formo-M333-20261227-002753`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M333-20261227-002753/`。复核期间改动后接续原生立体字跨项目顶层转移、单牌插入和资源重绑。保留 S11a、U4i、IFC、D13d 限制及剪贴板 130、979 偶发记录。未做普通鼠标、干净系统或发行验收。

## M332 原生立体字整组剪切和删除

- 400d6bda^ 的 views/viewport/clipboard.py::cut_selection 和 tools/select.py::erase_entities 通过 DeleteGroupCommand 移除整组。当前工作台保留原子事务、逐次确认和成功后才写入项目剪贴板的规则。先复现剪切禁用、删除提交失败、单字涂装后错误悬停及混选受阻。三名开发分别负责内核、输入和文件兼容，测试负责回放，主线程集成工作台、剪贴板和保护检查。
- document/removal.rs 仅对已复核的顶层实体检查原生文字记录，复用 text3d.rs 原字形顺序和拓扑检查。拒绝个别修改、引用、锁定、过期及错误名单。另复现单个闭合字形 I 被当作布尔候选，已排除并保留普通盒子对照。document/clipboard.rs 仅在同项目顶层重联混选实例。native_removal.rs 明示字形、设置及剪切去向。带辅助对象、尺寸或引线文字的删除分开复核，剪切时辅助对象留在原位。普通配方、插件、跨项目及组内粘贴权限不变。
- 内核 14 套 269 项通过，工作台 658 项通过。另测 DX12 离屏 7 项通过，2 项计时未跑。后台增量 24 项通过，含 solid-cut、solid-delete、19 项受影响场景、剪贴板 1130 步、连续房间和建模。单客户端未获系统焦点。只读核对 94 份 FM，哈希未变。 qa-20261227-000358、000440、000611、000752 共 42 张图，实际核对两种确认框的名称、编号、按钮、提示和剪切范围。2 份新增模型，另 62 份 FM 按声明的随机编号、关联和证明标记归一后与此前基线一致。DX12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。剪贴板第 130、979 步本轮通过，偶发原因未确定。上次大类全量见 M329。
- 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M332-20261227-000537/formo_workbench.exe`，SHA-256 `94FE033DFFC7E7D9E61594A6BBE66B641C6E5A3C7C360AC348FD3B9473BCAD2E`。本地检查点 `checkpoint/formo-M332-20261227-000537`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M332-20261227-000537/`。先核对期间改动，再处理 M13、M16 普通独立地形组复制和移除。鉴别测量引用、等高线与图层，保留 S11a、U4i、IFC、D13d 和剪贴板 130、979 偶发。未做普通鼠标、干净系统或发行验收。

## M331 空选时按悬停目标复核删除

- 400d6bda^ tools/select.py::delete_selection_or_hover 曾按单击范围展开目标。Rust 空选 Delete 原先无效。先复现 3 项失败。app.rs 只在键盘分发后一帧内发出请求。viewport.rs 和 view_grid.rs 在当前活动窗格重取实际命中，排除视图方块、拖拽、遮挡、端点、场地标记和歧义。native_removal.rs 仅把临时高亮交给已有复核，确认时重验，取消或失败不清除之后的不同选区。没有放开父组删除、组件写入、配方或插件权限。沿用已有历史和事件。三名开发分工为拾取、复核和回归，主线程整合键盘、遮挡及弹框，测试单队列。
- 内核关联 141 项、工作台 648 项通过。默认跳过 9 项，其中 7 项另跑 DX12 离屏通过，2 项计时未跑。后台增量 26 项通过，含 3 项新增、21 项关联、连续房间和建模。调整弹框后再过 7 项，复测 7 份 FM 与调整前一致。DX12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，单客户端未获系统焦点。只读 CLI 核对 92 份样例，哈希未变。 qa-20261226-234840、234906、235049 三批记录 50 张截图。27 份既有 FM 归一比对一致。最初的居中复核覆盖悬停面。chrome.rs 为悬停复核保留原命中点，在有空间时向另一侧停靠。235303 复测记录 17 张图，hover-delete-review 可同时看到高亮面、相邻面和确认内容。窄窗空间不足时保留居中。前次全量见 M329。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M331-20261226-235352/formo_workbench.exe`，SHA-256 `47C95C16E346C0D9A184F8A6C3320EC3ADAC4247CA84BA289EF5B86BE114619B`。本地检查点 `checkpoint/formo-M331-20261226-235352`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M331-20261226-235352/`。核对期间改动，再看 M16 完整原生文字组的剪切、复核及引用保护。S11a、U4i、IFC、D13d 和剪贴板 130、979 偶发另列。普通鼠标和干净系统未验，未发布。

## M330 原生立体字独立复制和阵列

- M13a。旧版 core/group.py::copy_group 保留文字设置。内核原先拒绝所有立体字，工作台 M、Q 和 Ctrl+C 三条路径复现。batch/assembly.rs 以现有工作台授权和 Host::lettering 检查原件，text3d.rs 复用原始轮廓和拓扑戳，按字序绑定各自的 UID。document/clipboard.rs 保持项目和顶层范围。单字涂装后，工作台过去仍会用无效的移动命令覆盖有效复制，native_clipboard.rs 现在要求整组冻结成功。混选实例保留共享关系。尺寸、插件数据、失配字形、锁定、跨文档、嵌套和普通配方继续受保护。三名开发独立处理几何、文件与引用、视口工作台，主线程集成，测试单队列。
- 内核 260 项和工作台 512 项通过，默认跳过 5 项，其中 3 项另跑 DX12 离屏通过，2 项计时未跑。增量后台 27 项通过，含 3 项新增、21 项关联、剪贴板 1130 步、连续房间和建模。51 张截图有记录，66 份既有 FM 经标识和校验值归一比对一致。DX12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，单客户端未获系统焦点。另以只读 CLI 核对 89 份样例，哈希未变。 四轮 qa-20261226-233600、233630、233801、233931。solid-copy、solid-turn、solid-clipboard 从墙上放 I 开始，2x 续排、历史、重开后在视口拾取最后一件改为 O8墙，再撤销、重做、重开。抽查移动和旋转改字截图，原件、首件和末件姿态与模型一致。剪贴板 130、979 均过。前次全量为 M329。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M330-20261226-233639/formo_workbench.exe`，SHA-256 `51131C2E734A48C7AE24611817852DD8545D44B5B0796DFBC0335804A5384B7F`。本地检查点 `checkpoint/formo-M330-20261226-233639`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M330-20261226-233639/`。核对期间改动。下一项检查旧版 tools/select.py::delete_selection_or_hover，空选按 Delete 仅用本帧可见拾取发起逐次复核。保留 S11a、U4i、IFC、D13d 和剪贴板偶发问题独立记录。未用真实鼠标，未验干净系统，未发布。

## M329 组内直接复制和阵列选区历史

- M43a。旧版 400d6bda^ 的 tools/move.py::_MoveCopiesCommand 撤销复制会在原父路径选回来源。两项组内直接复制和混选回归先失败，普通粘贴对照已通过。native_clipboard.rs 只对 M、Q 直接复制调用 capture_member_copy，沿用原 capture_row。document/clipboard.rs 和 document/array.rs 仅在首件提交时核对文档版本和普通父路径。追加和改量的历史各自指向修改前的实际副本。保留直属实例链接、局部选择、原尺寸和 FM，不从普通粘贴、撤销后的旧剪贴板或其他父路径猜测来源。三名开发分区，主线程集成，测试单队列。
- 内核 12 组 253 项、工作台筛选 499 项通过，默认跳过 5 项，其中 3 项另跑 DX12 离屏通过，两项计时未跑。增量后台 3 项新增、24 项关联通过，24 份既有 FM 相符。选区历史大类全量 `qa-20261226-230838` 通过 253 个具名套件及最后 75 步建模，400 张 PNG 已核对文件记录，338 份 FM 在统一随机标识及校验值映射后与此前结果一致。两轮均为 DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，单客户端未获系统焦点。剪贴板 130、979 此次通过，偶发失败根因待查。另以只读 CLI 核对 86 份样例，哈希未变。 增量 `qa-20261226-230613`、`qa-20261226-230641` 有 45 张截图，抽查了原件、旋转和混选副本。全量中 304 份与前次全量逐字段相符，另 34 份与近期增量相符。比对保留拓扑指纹和引用相等关系。未开启可选原生插件。详见备份内 replay-evidence.json 和 full-evidence.json。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M329-20261226-231100/formo_workbench.exe`，SHA-256 `36F0ABBC11C479D403EFE04406F9B97275AEA4087B2E099BAF6EE08DF7B50DB0`。本地检查点 `checkpoint/formo-M329-20261226-231100`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M329-20261226-231100/`。核对期间改动，接续 M13 原生立体字的移动复制、旋转复制、剪贴板、阵列及重开后独立改字。S11a 共享容器、U4i、IFC、D13d 另列。无普通鼠标或干净系统验收，未发布。

## M328 撤销整件剪切与删除后恢复选区

- 四个工作区从 7a4b5ed4 开始。三名开发分别处理顶层内核、选择输入测试和旧 FM 引用验证。测试负责两个新增桌面场景和后台串行队列。主线程接入组内整件、核对逆序选择、复核旧版与生产调用。400d6bda^ 的 core/history.py::DeleteGroupCommand 撤销恢复原组的位置，未见自动重选。沿用 S11e，作为交互改进。
- 原来普通的整件 RemoveObjects 和仅选直属子件的空步骤没有选区记录。两项内核和五项工作台测试先失败。现由 document/removal.rs 中 remove_reviewed_selection 和 remove_member_set 在原事务绑定已核对的整件及路径。撤销只恢复同范围的原始选择，重做清空。保留分开的局部行、M327 辅助对象、最后成员的单独确认、原有权限和 FM 格式。常规配方不生成选区。经 native.rs、app.rs 的原快照路径应用。
- 旧版 measured.fm 隔离副本中两个同位实例仅一个带尺寸。加正反材质和实例材质，先拒绝删除被引用实例，再删原定义所有者或反序剪切两件。核对存留定义、两端尺寸、图层、材质、撤销重做、过期确认、重开和粘贴共享。工作台输入含三击完整网格、反序 Ctrl 多选、封组隔离、子件和共享实例，撤销后 M 移动 125 mm。桌面截图核对 Room 组亮两个成员但大纲只选一组，以及移动 250 mm 后其他实例未动。
- 内核 12 套 252 项通过。工作台增量 485 项通过，5 项默认忽略，其中 3 项离屏图形测试另跑通过，剩余 CPU 和 GPU 计时两项未跑。后台增量 27 套。qa-20261226-225234 两条新增，225316 关联 22 套，225455 剪贴板 1,130 步，225645 连续房间及建模。均为 Windows 开发机 Dx12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，首批在第二次初始化时恢复，均无系统焦点。M64i 第 130、979 步本次通过，偶发原因仍未定位。
- 归一化对象 ID、命名空间和证明值，保留拓扑指纹。关联 30、剪贴板 37、建模 4 份 FM 对照既有结果一致，通用 replay.fm 只对照建模批次。另含两份新增 FM。检查点 replay-evidence.json 记录各套件、日志、42 张截图及文件哈希和对照路径。独立 CLI 查询 83 份随附 FM 成功，哈希不变。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M328-20261226-225808/formo_workbench.exe`，SHA-256 `74946BA0CA69A80075B0AA663754AFB69ACC00B6016A715A0F640270AF191CB6`。检查点 `checkpoint/formo-M328-20261226-225808`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M328-20261226-225808/`。先核对期间改动。接续 M43、M47、M48。旧 tools/move.py::_MoveCopiesCommand 在原编辑范围内撤销恢复来源。native_clipboard.rs::copy_closed_members 经过 submit_paste，document/array.rs::original_copy_selection 不从普通剪贴板猜来源。先复现 M、Q 组内子件复制、混选局部和阵列缩排，分清直接复制和普通跨文档粘贴。另跟踪 S11a、S11c、U4i、IFC、D13d、M64i。保持 FORMO_QA_BACKGROUND=1 单客户端后台串行，禁止置顶、抢焦点和占用用户键鼠。日常增量，功能大类完成再全量。普通鼠标和干净系统待验。未发布，Alpha 范围不变。

## M327 混选辅助对象时仅复制和剪切几何体

- 四个工作区从 4291b0b4 开始。三名开发分别负责内核历史、选择输入用例、剪贴板和菜单兼容。测试负责两条新增回放及唯一后台队列。主线程处理确认清单、提交、联调和复核。旧版 400d6bda^ 的 views/viewport/clipboard.py 中 copy_selection 和 cut_selection 只取面、边、组及其范围。混选时复制辅助对象仍用 M 加 Ctrl。
- 修复前两个用例因 Copy 和 Cut 被禁用失败。现在顶层混选只冻结几何，辅助点在选区外也不会拉偏粘贴基点。补测时发现辅助点与闭合组件重叠，保留组件优先拾取的断言，另在空隙选取辅助点。中英文菜单、状态和确认框标明操作范围。仅辅助对象、含标注、单独顶点仍受限。
- native_removal.rs 分开保留行和实际删除清单。document/removal.rs 在同一事务校验修订、权限、受保护数据、引用、实例和保留行，沿用原始整件顺序。撤销按事件恢复几何及辅助选区，重做清空。取消、换选、失败均不替换原有内部剪贴板。Delete 原有逐次确认不变。无系统剪贴板读写，未修改 FM 和授权协议。
- 内核 12 套 251 项通过。工作台增量 392 项通过，4 项默认忽略，其中 3 项离屏测试另跑通过，Dx12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，剩余 CPU 计时未跑。
- 后台增量回放 27 套，目录 qa-20261226-*。223753 为两条新增的首次软件回退，Dx12 Microsoft Basic Render Driver。223852 关联 22 套，224023 剪贴板长回放 1,130 步，224222 连续房间和建模，224433 文案调整后重跑新增两套。后四批均为 Dx12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，通过且无系统焦点。中文截图复核了剪切确认和复制反馈，英文界面未实测。M64i 第 130、979 步此次通过，未定因。
- 排除通用临时 replay.fm，归一化随机 ID 和证明值后，关联 25、剪贴板 37、建模 3 个 FM 与对应历史记录一致。剪贴板使用完整 185747 作对照，214317 分段回放同名 embedded-clipboard.fm 仅执行到中途。建模 replay.fm 另与 222932 一致，新增两份在软硬件间一致。独立 CLI 对 81 个随附 FM 查询成功，文件哈希不变。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M327-20261226-224459/formo_workbench.exe`，SHA-256 `45BAA5CA545F2A9FC1CA62DBD6386E0FA1B2D9437C528BF38694711A0003C4BB`。检查点 `checkpoint/formo-M327-20261226-224459`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M327-20261226-224459/`。先核对期间改动。接续 M16、M24、M26，检查无辅助对象的整件剪切与删除在撤销后是否恢复原选区及 M，核对 ErasedSelection::capture 和原整件历史路径。另跟踪 S11a、S11c、U4i、IFC、D13d、M64i。保持 FORMO_QA_BACKGROUND=1 单客户端后台串行，禁止置顶、抢焦点和占用用户键鼠。日常增量，功能大类完成再全量。普通鼠标和干净系统待验。未发布，Alpha 范围不变。

## M326 顶层封组与创建组件的混合选择

- 四个隔离工作区从 45a57e23 开始。三名开发分担内核历史、输入回归和面板计数，测试负责新增两项输入回放和唯一后台队列。主线程接入命名校验、原生命令和同一历史快照。旧版 400d6bda^ 的 views/main_window.py::_on_make_group、_on_make_component 只将几何放进容器，恢复辅助选择是沿用 S11e 的交互改进。
- 修复前，完整网格和局部面两项撤销都丢失辅助点。现在按原始文档行、当前事件和编辑范围恢复，拒绝重复、越界、隐藏或锁定的辅助行。原位转组件沿用原 ID。命名框核对辅助对象是否换选。入口沿用 execute_gesture，辅助对象不消耗建模步骤，不修改 FM、事件格式和授权。单条历史涵盖建组和选区恢复。
- S11h。原大纲合计了网格和辅助点。现在按同一元素口径显示，宽度充足时另列涉及对象数，保留单件属性入口。三击完整网格且有辅助点时，明细也按实际边面显示。
- 内核 12 组 249 项、工作台 364 项通过。默认忽略两项，其中组外淡化在 Dx12 独显另行离屏通过，独立 CPU 计时 measure_group_patch_cpu 本轮未跑。后台增量 28/28。qa-20261226-222740 两条新增，222800 关联 24 条，222932 连续墙体与基础建模两条。均为 Dx12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，日志确认未获系统焦点。44 张截图中抽查封组撤销 15 项、组件撤销 2 项、重做只选容器。29 份既有 FM 归一随机 ID 和校验标识后与基线一致。另核对两份新 FM 的原始 8 边、邻面、子件和辅助点位置。既有 CLI 只读查询 79 份样例，哈希未变。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M326-20261226-223050/formo_workbench.exe`，SHA-256 `5D8564DE8B95B573220275C316F35D3F940826766920BF23010DF66490537B6F`。检查点 `checkpoint/formo-M326-20261226-223050`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M326-20261226-223050/`。接续前核对期间的改动。M15 的旧版 views/viewport/clipboard.py 复制与剪切只取几何，原生 native_clipboard.rs::can_copy_native 遇辅助对象禁用。下一步核对混选时的复制、剪切、确认清单、粘贴和撤销，避免未确认删除或静默丢选。另跟踪共享容器 S11a、嵌套组件、U4i、IFC、D13d、剪贴板 130 和 979 偶发失败。本周期保持 FORMO_QA_BACKGROUND=1 单客户端后台串行，禁止置顶、抢焦点或占用用户键鼠。日常增量，功能大类完成再全量。普通鼠标和干净系统待验。未发布，Alpha 范围不变。

## M325 恢复辅助对象与几何的混合选区

- 四个隔离工作区从 c0a66833 开始。三个开发分别补复制阵列的行号、混合删除的原始选择和工作台输入用例。主线程集成同一历史事件和视口校验。测试负责三条新回放、原阵列断言及后台单客户端队列。400d6bda^ 的 tools/move.py 中 _MoveCopiesCommand 在原编辑范围内恢复源选区。删除撤销后恢复确认清单沿用 FORMO 的 S4a。
- 修改前复现三条丢选。撤销重排没有选回六份副本和辅助对象，撤销共边复制丢面，撤销混合删除丢边。现在使用原批次记录和追加区间定位辅助对象，重排时读取被替换的批次。删除使用确认时的行号，保留重做权限检查。工作台按文档索引核对每一项。隐藏、锁定或重复导致恢复不完整时清空。事件、FM 与单事务边界未改。
- 内核新测试最初用普通接口创建引线，触发原有权限检查。改走工作台入口后内核 12 组 246 项、工作台 262 项通过，包括 Q 旋转阵列、改数、组件隔离、重开与后续移动。后台增量 27/27。qa-20261226-221534 首次在共边阵列第 18 步误用下标配对。新面最小 Y 的存储顺序为 1、3、2，辅助点 Y 依次为 1.25、2.25、3.25。改按四角唯一匹配，保留原边面、辅助行和选中索引集合的检查。221926 三条复测通过，截图中仅高亮 9 边、3 面和 3 个辅助点。大纲按 1 个主体和 3 个辅助点显示 4 项，实体信息按局部选择显示 15 项，后续核对两处提示。221554 关联 22 项、221718 连续墙体与基础建模两项通过。三批成功日志均确认无系统焦点，实际 Dx12、NVIDIA RTX PRO 6000 Blackwell Workstation Edition，221718 初始化第二次恢复。25 份既有 FM 归一随机 ID 和校验标识后与基线一致。三份新 FM 对照核实原边、邻面和辅助点位置。既有 CLI 只读查询调试目录 77 份 FM，哈希未变。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M325-20261226-221945/formo_workbench.exe`，SHA-256 `D3FC6E624E0FD17CBF4BD19D4AC225891FEF75E409289BD14764A9F35EDC0571`。检查点 `checkpoint/formo-M325-20261226-221945`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M325-20261226-221945/`。为留出构建空间，仅压缩 13 个本项目测试缓存程序和 14 个早期调试副本，27 项压缩前后哈希一致，未删除文件。
- 先核对期间改动，接续 M7c 与 S11e 中有辅助对象时 Ctrl+G、G 的撤销重做，保持辅助对象在组外。保留 S11a、嵌套组件、U4i、IFC、D13d 和剪贴板 130、979 偶发失败。仅允许 FORMO_QA_BACKGROUND=1 单客户端后台串行，禁置顶、切前台和占用用户键鼠。日常增量，大类完成再全量。普通鼠标和干净系统待验。未发布，Alpha 范围不变。

## M324 追踪组件、局部删除和阵列的原始选区

- 以 26371895 为四个隔离工作区的共同基线。三个开发分别负责组件建模、G 与命名框、复制及阵列。主线程接入删除审核、统一历史事件资格和追加批次，补共边阵列回放。测试负责组件、删面、删边及后台队列。400d6bda^ 的 views/main_window.py::_on_make_component 从边面集合建组件，core/history.py 的 EraseSelectionCommand 移除被删的选区记录。当前撤销后恢复已确认的原始边面是 FORMO 延续 S11e 的改进。
- 首轮七条回归失败。六条暴露丢选、整选多件时 G 不可用等问题，单整件一条漏点移动基点。补齐后九条中余阵列一条。只按当前批次解析会在撤销追加时误选源面。现在按已核实的首修订绑定前序批次。撤销改数量由原批次的几何对应关系和实际输出重建选择，排除恢复的旧邻件。不从两次相似的独立复制猜阵列。历史裁剪导致依据缺失时清空。删除保留确认时的原始边面和整件，复用原有权限及单事务，重做仍需原授权。FM 和事件协议未改。
- 内核 10 组 236 项、工作台 160 项通过。后台增量 30 组通过。215909 首次组件回放第 22 步把合法新增的拓扑记录视作位置变化。离线同几何对照 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M324-topology-6e07c962.fm` 复现。仅修回放并在 220333 验证一条 [8,8,2] 到 [8,8,2] 的记录，8 边 2 面坐标与离线样例一致，面和共边移动 125 毫米，另一端、孤线和辅助点不动。215931 关联 24 组、220121 删边删面和共边阵列、220142 房间及连续建模通过。DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，成功批次均记录后台无焦点。阵列截图仅 3 面 9 边高亮。归一随机标识及证明值后，27 份同阶段 FM 与旧基线一致，额外撤销重做后的 weld-history.fm 与 weld-selection.fm 相同。调试目录 74 份 FM 经已有 CLI 只读查询，哈希不变。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M324-20261226-220351/formo_workbench.exe`，SHA-256 `10E3F750E5FE61F11EE7B64274203551C3EA5A95C4A71515BB0BEDB7BF4EDC61`。检查点 `checkpoint/formo-M324-20261226-220351`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M324-20261226-220351/`。先检查期间变更，接续几何与辅助线混选的复制、阵列、删除和历史选区，另查尺寸和引线。保留共享容器 S11a、嵌套组件、U4i、IFC、D13d 和剪贴板 130、979 偶发问题。只允许 FORMO_QA_BACKGROUND=1 单客户端后台串行，禁置顶、前台和占用用户键鼠。日常增量，大类完成再全量。普通鼠标与干净系统待验。未发布，Alpha 范围不变。

## M323 混选封组与解组后的局部编辑

- 基于 c48f993b 的三个开发工作区分别追踪拓扑、视口选区和旧 FM。测试工作区补独立场景，独占后台队列。主线程集成并检查生产请求、历史事件和编辑范围。400d6bda^ 的 core/history.py 中 MakeNestedGroupCommand 撤销会清空选择。S11e 按用户局部编辑偏好改进，三个工作台用例先复现丢选或误选整件，再验证直接 M 移动 125 毫米。
- 内核只读取当前修订和匹配的历史记录。封组时保留原边面，解组时沿两种焊接方向追踪释放的面和分段共边。原生工作台核对文档、编辑路径、等待期间的选区和每条可见记录。隐藏、缺失或有歧义时不把局部选择扩大为整件。未改 FM 格式和公共事件，未增加撤销步骤。单顶点不能封组，带冗余顶点的选择仍可能清空。
- U4s。共用 assembly.fm 派生样本，两个原生工作台用例覆盖旧文件组件预览、放置、替换和双语拒绝提示。保存前截取写入内容并重开，未操作系统对话框。M64i。剪贴板 130、979 两段独立通过。第一段在首次重开结束，embedded-clipboard.fm 与长流程的最终文件阶段不同，核实 5 个不同标识、组内两件与顶层副本共享定义、独立组件仍分离。长流程偶发原因待查。
- 内核 14 组 259 项、工作台 65 项通过。后台增量 26 组通过。214259 首轮解组第 17 步检查误用静止网格编号，直线面板焊回保留释放子件编号。只改回放，从解组前快照独立读取编号，保留两组件身份、位置、共边和隐藏线检查。214656 两项重测通过，截图核对释放面及四边和组件。214317 两段剪贴板、214328 关联 20 组、214501 房间及连续建模通过。DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。前四批分别第 9、6、7、6 次恢复，重测未报恢复。成功批次均记录未获取系统焦点。排除随机标识和证明值后，27 份同阶段 FM 与基线一致。调试目录 70 份 FM 由已有 CLI 只读查询，前后哈希不变。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M323-20261226-214713/formo_workbench.exe`，SHA-256 `31929C29942738BCE177A68AC1E7AEE48AFD05585452DFD780BE4F9EBAB50F89`。检查点 `checkpoint/formo-M323-20261226-214713`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M323-20261226-214713/`。先核对期间改动，继续 G 创建组件与局部复制、阵列、删除后的历史选区。保留 S11a、嵌套组件创建、U4i、D13d、IFC。只允许 FORMO_QA_BACKGROUND=1 单客户端串行，禁止置顶或占用键鼠。日常增量，大类完成再全量。普通鼠标和干净系统待验，Alpha 范围不变，未发布。

## M322 混选独立化、替换和解组记录

- 以 0048ea5e 为四个隔离工作区的共同基线。三开发分别处理解组历史、混选、旧文件。测试负责新增四项和唯一后台队列。主线程集成并复现替换候选误包含已选定义、变更选区后缺少说明。400d6bda^ 的 views/main_window.py::_replacement_choices 排除全部原定义，托盘右键仍能指定其中一种。components.rs 恢复此区别，失效选择保持停用，回到同一批目标可继续。
- S11c。Qt 的 _on_make_unique 仅对组件执行。工作台保留绑定版本的纯独立化及其改名请求所对应的局部选区，其他写入不沿用。G 的嵌套组件限制由菜单和快捷键说明。S11d。解组预览、合并失败和撤销丢失地形、文字设置的两条回归先失败后通过。Regroup 复用空出的原容器，不复制子树。U4r。普通旧文件沿用原有同族、位姿及引用检查。保留零实例定义、曲线、图片等受限路径继续拒绝。用旧版 formats.igz.load_into 在无窗口环境重读 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/legacy-322-0048ea5e/` 内 4 份由 assembly.fm 派生的 FM 1，逐项核对 16/32 位标识、共享原型、树、图层、材质、隐藏锁定和矩阵。未做旧版窗口验收。
- 内核 14 组 257 项、工作台 89 项通过。后台单客户端 Dx12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，无系统焦点。qa-20261226-212658 复验替换失效及独立化，212748 第 3 次尝试恢复 Dx12，解组撤销后重开，刷高地形中心至约 600 毫米、修改文字为 O8墙。212833 第 2 次尝试恢复 Dx12，mixed-review 第 20 步出现 5 行而非 4 行。双击两次释放之间原有 9 帧，后台可达 450 毫秒。仅对 mixed-review 和 nested-review 取消鼠标按钮后的空闲帧，增加第 13 步选中一面四边的断言，未改生产双击阈值、焦点检查及超时。212921 其余 16 项含 room 通过，213227 两项复测均为 4 行且通过。共 4 项新增、18 项关联，非全量。21 份关联 FM 归一化标识和证明字段后与历史一致。独立调试目录 68 份 FM 用已有 CLI 只读查询，哈希未变。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M322-20261226-213149/formo_workbench.exe`，SHA-256 `CA73F7612D84E4E1D88D116177AEF579DE99442DBEE0CB762061FB02378D2948`。检查点 `checkpoint/formo-M322-20261226-213149`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M322-20261226-213149/`。先核对期间变更，继续局部混选的封组、解组和撤销重做后的选择。保留 S11a、嵌套组件创建、U4i 其余资源、IFC、D13d、剪贴板 130/979 偶发失败。仅 FORMO_QA_BACKGROUND=1 单客户端串行，严禁置顶、前台或占用键鼠。日常增量，大类结束再全量。普通鼠标及干净系统待验。未发布，Alpha 范围不变。

## M321 端点右键、建组反馈与缩放记录

- 四个隔离工作区以 b63d2e37 为基线。三开发分别处理尺寸、端点、组件，测试负责两条新增回放和唯一后台队列。主线程复现空选、单点无反馈并集成。空选和普通组中采用短时提示，更新选区后清除。菜单沿用同一原因。输入测试从属性面板切回视口时补一帧布局，复验连续点面、建组和进入。原有单组件整体建组保留。
- S1c 按选中边的原始顶点核对端点，不扩选单面边界。S11b 仅修复共享组件预检。同父组无关尺寸不再误挡，根与嵌套实例按尺寸端点核验。插件引用仍按根保护。S11a 真实写入仍受限，旧版也拒绝。U4p 修复替换时沿用上一个定义的倍率及嵌套和零实例模板丢失记录。模板只移除实例变换。保留定义须有支持缩放的基础版本。拒绝不合法模板，旧版 assembly.fm 保留共享、隐藏和锁定。
- 内核 12 组 241 项及 1 项共边单测，工作台 66 项通过。assembly 补测仅保留定义带倍率时的格式，13 项重跑通过，未重复计数。具体缩放组合由内核核验。首批 qa-20261226-210901 在第 4 次尝试恢复 Dx12，测试进入普通组后点到组外，退出编辑导致前置失败。改为检查进入后空选，仅共享组件明确受限时放行对应错误提示。qa-20261226-210918 的 selection-endpoint、210928 的 19 项关联套件（含 room）和 211254 的 group-feedback 通过。Dx12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，后台无系统焦点。截图核对端点菜单、顶层与普通组状态栏以及共享组件选区。23 份关联 FM 归一化随机标识和证明字段后与历史一致。另用已有 CLI 只读查询调试目录 64 份 FM，哈希不变。
- 开发版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M321-20261226-211310/formo_workbench.exe`，SHA-256 `0775F74D50E40DFCCEF0A7BA55DFFBDB5B776964B97382AD6C1297288B004335`。检查点 `checkpoint/formo-M321-20261226-211310`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M321-20261226-211310/`。核对期间改动后，追踪局部选区与组件库替换、独立化及选取实例的作用范围，避免扩大到整件。保留 S11a 内核扩展、U4i 其余资源、IFC、D13d 和剪贴板 130、979 的偶发失败。仅 FORMO_QA_BACKGROUND=1 单客户端串行，禁止置顶、切前台和占用用户键鼠。日常增量，大类结束后全量。普通鼠标与干净系统待验。未发布，Alpha 范围不变。

## M320 组内混选、嵌套组件与分割检查

- 以 01f9d3c0 为四个隔离工作区的共同基线。主线程先用两个工作台用例复现组内仅存的内置定义失联，以及 Ctrl+G 无反馈，统一集成三名开发和一名测试提交的修改。U4o。跟随已验证的顶层和嵌套继任者，拒绝锁定的父组和同族实例。首次放回顶层沿用嵌套定义，撤销恢复嵌套关联，重开 FM 保留共享关系，内置卡片映射仅限会话。
- S3d。框选和 Ctrl 混选以可见面修正子组范围，不把隐藏边加入预览。S11a。旧版 400d6bda^ 的 views/main_window.py::_can_make_here 已拒绝组件内建组。原生补齐快捷键反馈。只在显式操作时预检原始元素、受影响实例、引用、尺寸、曲线和图层，复用 selection_subset 和保留共边的拓扑操作验证局部分割，文档及历史不变。核心限制仍在 visit_family、Focus::locate、FM 叶实例缩放及容器的逐实例子树身份。未将预检当成建组成功。
- 内核 10 组 222 项和 1 项共边双面色分割单测、工作台 53 项通过。测试起初未带删除授权就重做，被正确拒绝。新增无授权不写入的断言，在隔离测试模型中按已有授权路径重做并核对关联。后台 DX12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。`D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261226-205714` 的 library-bench-nested、selection-nested-boundary 及 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261226-205728` 的 16 个关联场景通过，含嵌套与混合确认、共边、room、divided。两个客户端串行且均未获得系统焦点。状态栏显示 1 条边和 1 个组，FM 核对两者各移动 2 米，原组和新子组都保留 4 条隐藏边。三张长椅的定义索引均为 2，还原底面中心后 2668 个顶点最大坐标差为 0，原边及双面色保留。相同起始视图下归一随机标识和 proof 后 20 份关联 FM 与历史样本一致。既有 CLI 对 62 份调试样例只读查询，哈希未变。
- 开发版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M320-20261226-205930/formo_workbench.exe`，SHA-256 `A0C1EECF14D0DE4CAB550488A0ABCC1909FE9C3708C91CC6CEC32A6CFBDD53C6`。检查点 `checkpoint/formo-M320-20261226-205930`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M320-20261226-205930/`。先核对期间变更。继续检查普通组及空选按 Ctrl+G 的反馈，追踪 S11a 共享容器的存储、选择与事务边界。保留 U4i 其他模型、IFC、D13d 和剪贴板 130、979 偶发失败。三开发隔离并行，主线程审查集成，一测试独占串行后台队列。仅 FORMO_QA_BACKGROUND=1，保留焦点保护，禁止抢焦点、置顶或占用键鼠。日常增量、大类完成后全量。普通鼠标和干净系统待验。未发布，Alpha 范围不变。

## M319 隐藏边框选、内置组件定义与旧模型面色

- 基线 123fb293。主线程复现首件设为唯一后卡片指向独立件，整合三份隔离开发修改，测试独占后台队列。Document 随提交后的移交和独立化记录更新内置卡片映射，随历史交换，不写 FM。若无顶层实例则解除。后台解码及预览线提取移出项目锁，绑定时复核目标版本和范围，重复点击不重复解码，状态栏区分准备与放置。
- S3c 按原面外环判断全包，隐藏或柔化原边不单独入选。D16ac 复用 BuildMesh、原生材质与资源重名处理。普通旧包不允许颜色近似。原始路灯和车辆仍保留限制。
- 内核 9 组 204 项通过。工作台 standalone 与 qa-benchmark 的 41 项无窗口测试通过，含组内阵列、混选封组和剖切边界。增量 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261226-204534` 的 library-bench-unique、model-legacy-paint、selection-boundary 和 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/qa-20261226-204608` 的 17 项关联场景通过，含 room、divided、图层、引用、撤销重做、保存重开。DX12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，初始化分别在第 2 和 6 次恢复。两批均未获得 OS 焦点。全隐藏外圈截图 1 面 0 边，单柔化 1 面 3 边。首件独立，后两件共享，定义索引 1、2、2。还原底面中心后 2668 个顶点最大坐标差为 0，原边和双面色保留，308 条新增柔化边各共用两次。旧包测试仅给隔离副本增加颜色和柔化标记，重开 39 边 19 面，正红背蓝、双面绿和一条柔化边保留。同起始视图比对，归一随机标识和 proof 后 22 份关联 FM 无差异。旧 CLI 对 60 个调试样例只读查询，哈希未变。全量留到大类完成。
- 开发版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M319-20261226-204901/formo_workbench.exe`，SHA-256 `2499BFC81B8AF8FAB4E628F477B837B66880F3EEAE2108A0DF83AF03550387C4`。检查点 `checkpoint/formo-M319-20261226-204901`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M319-20261226-204901/`。先核对期间改动，优先 S11 组件内局部封组和共享实例，另查 U4i 仅剩嵌套实例。保留 IFC、D13d、剪贴板 130 和 979 的偶发失败。本轮仅增加两处诊断，未认定解决。三开发隔离并行，一测试独占后台队列，主线程集成。仅 FORMO_QA_BACKGROUND=1，禁止抢焦点、置顶或占用键鼠。日常增量，大类完成后全量。普通鼠标及干净系统待验。未发布，Alpha 范围不变。

## M318 单击内置组件与原始姿态

- U4l 对照 views/main_window.py 的 _start_place_shared。新增无窗口用例先复现第二张长椅的变换矩阵跟随第一张旋转 90°。内置卡片改为左击进入放置、右击只选，筛选掉当前项或 Esc 取消。仍可用底部按钮。复用 document/replacement.rs 的模板归一与组件库事务。校验会话、版本、来源、锁定和编辑范围。只把新实例写入活动图层。保留定义的绘图轴和共享属性，按底面中心预览和落点。普通“本文件”保留实例方向。
- 旧包核对 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/vehicle-M318-20261226-202650`。皮卡 9 个带孔面中 4 个超 0.1 mm 平面误差，SUV 的 4 个带孔面均在公差内。两包的原边无重复或缺口。以 textures::validate 的投影方向条件作离线预检，分别有 52/476、8/478 个贴图面未通过。示例为皮卡面 995 和 SUV 面 1735，U 梯度全零。原始面序从 0 开始。外圈试算的反向、零面积或重复对角线仍需核对真实孔环和相邻面。不能当作整包导入验证。未放宽 FM 重开和贴图检查。
- 内核 9 组 199 项，工作台 library_、save_history 和 native_model_insert 共 28 项通过。测试准备中 scale_exact 应为单步，拆开后通过。工作台启用 standalone 与 qa-benchmark。仅 standalone 筛选到的 1 项不另计。原 CLI 对调试目录中 56 个 FM 做只读查询，哈希未变。
- 后台单客户端 DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。qa-20261226-203024 通过组件筛选、长椅和旋转。203044 通过历史、跨文件、树与组件等 10 套后 model-insert 失败。model-list.png 显示目标的“本文件”组件列表为空。列表每帧刷新都取消正在放置的模型。改成只取消同一来源且当前卡片被过滤的放置，加入两个无窗口回归及保持面板打开的回放检查。
- 203300 通过 8 套，覆盖嵌套、组件筛选、项目与文件插入、旧模型、旧图片、长椅及连续房间至 divided 343（58.104 秒）。203456 同一前置顺序复测筛选与长椅通过。合计 17 个不同场景，未跑全量。成功结束的客户端日志均确认未获系统焦点。
- 按模型层级、随机 ID 与尺寸 proof 对应关系归一，跳过通用 replay.fm 和失败场景的源、目标文件。四轮分别 2、12、10、2 次与基线完全一致。203300 另有一份 library-bench.fm 仅相机及 panes[1] 的俯仰、偏航和距离不同。bench-card.png 在首次放置前已为斜视图，bench-rotation.png 可见首件转向。顶点最大偏差 0，原边、颜色、柔化和邻面一致。恢复同样前置的 203456 与基线相机一致。
- 开发版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M318-20261226-203444/formo_workbench.exe`，SHA-256 `B652526F2EC21542980173B2D829DF9EDEBB506EE56BF760CC57D786FB1903AD`。检查点 `checkpoint/formo-M318-20261226-203444`，原始备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M318-20261226-203444/`。先核对期间改动，从 U4i 的首件设为唯一、编组和替换继续。当前会话只追踪原顶层定义。保留 S11、IFC、D13d 和剪贴板第 130、979 步偶发失败。用户使用电脑期间只跑单客户端后台测试，禁止置顶和抢焦点。真实鼠标及干净系统待验。日常增量、大类完成后全量。未发布，Alpha 范围不变。
- 下一轮按用户要求以本检查点为共同基线。主线程负责接口、检查表、审查与集成，三名开发分工几何与拓扑、视口与界面、旧版组件与文件，以隔离工作区开展无窗口验证。测试负责回归覆盖和唯一桌面队列，仅在主线程确认集成版本及客户端空闲后串行使用 FORMO_QA_BACKGROUND=1 并保留焦点保护。限制编译并发。

## M317 内置长椅、重复放置和共享定义

- 对照 views/main_window.py 的 _build_bundled_component 和 _start_place_shared、scripts/workbench_components.py 的 _position、PlaceGroupTool、core/triangulate.py 与 components.json。核对 M267 的 asset-index-20261224-153249 后，starter-M317-20261226-190350 用独立 Rust 探针复用 facegeom、drawing_vector 和 triangulation，检查原始非平面环的绘制三角形。试算不能证明整体通过。树的零基面 2449 有方向相反且交叉的轮廓，面积向量为零。保留拒绝和具体提示。
- 长椅的 228 个非平面环依旧绘制三角形拆分。原始面 749 扇尾的 4 个零面积三角形在相邻面的共线边界上恢复分点。2668 点、3703 条原边（3563 条柔化）、1053 个面转为 4011 条边和 1361 面。308 条新内部边柔化。沿用原生材质 8 位通道，两面同色。以底面中心为原点。组件归属和许可见 resources/components/SOURCES.md，Kator Legaz，CC BY 4.0。
- document/starter 只为内置卡片读取单组包，严格核对单一文档成员、边界、方向、精度、预算和可表达属性。普通项目和文件插入不放宽。BuildMesh、MakeComponent 建只读放置源，document/clipboard 复用资源冲突和共享定义绑定，目标仍用 paste_geometry 和单事务。按会话跟踪原始顶层定义，只有实际提交才建立关联。取消、过期和切换项目不复用旧预览。重开后库的临时绑定不持久化，使用本文件卡片继续共享。
- 无窗口先见第二次点击放置的原型号 1 而首张长椅为 4。目录刷新每次重置来源，改为只在新项目首次初始化时设置。library_starter 三项与内核 12 组 223 项通过。工作台 library_ 和 save_history 筛选共 24 项通过，随后内核复用 RGB 转换并简化对角线检查，最终调试版和回放重新构建。原 CLI 对调试目录 56 份 FM 做只读查询，哈希未变。
- 同机 Windows DX12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，单客户端后台注入。qa-20261226-194634 首次通过长椅。200047 保存历史超时，200339 备份默认值断言失败，200424、200542、200816 右键替换失败。只在后台回放限制注入时间步长至 50 ms，窗口焦点检查和 90 秒实时时限不变。200950 替换及长椅通过，可见帧间隔达 3.059 秒。不能据此判断真实点击时序。
- 201012 通过保存历史、嵌套、树、组件、材质、引用和文件插入等 17 套，随后长椅失败。bench-card.png 显示 SUV 筛选仍在。改用搜索框全选清空并核对详情，保留正式界面的搜索行为。201425 组件搜索和长椅通过，连续房间在 divided 66 超时。201616 单跑 room 原时限内通过（84.912 秒），完成 divided 343，日志确认未取得系统焦点。三轮合计 19 个不同场景通过，未跑全量。剔除未完成文件及通用 replay.fm，按组层级和首次出现关系归一随机 ID 与尺寸 proof，和 194634、M316 增量及 M315 全量对照分别 22、2、2 次一致，含重复的组件筛选。
- 201425 的 library-bench.fm 还原底面原点后，全部原顶点坐标最大差为 0，原边柔化、颜色与面边关联一致。每条新边由两个子面使用。两次放置分别落在 (0,0,0)、(4,0,0) 米，共用定义，均为 Garden 图层。见该目录 bench-reopened.png。后台回放不能替代普通鼠标实测。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M317-20261226-200323/formo_workbench.exe`，SHA-256 `F4840D59536BF0C0F9203CE240F8B43AC68CED4B07E218D6473C2D112D6B2610`。检查点 `checkpoint/formo-M317-20261226-200323`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M317-20261226-200323/`。先核对期间改动。接续 U4i 车辆的内环、纹理映射和角点精度。保留 S11、D13d、IFC 及剪贴板 130、979 偶发问题。普通窗口与干净系统待验。单客户端，仅在 FORMO_QA_BACKGROUND=1 且焦点保护有效时回放。禁止置顶、激活和切换前台。日常增量、大类结束全量。未发布，Alpha 范围不变。

## M316 旧版几何只读插入与内嵌朝向图片

- 对照 formats/igz.py 的格式常量、附件布局、原始边环和初始标记。legacy-insert-M316-20261226-184701 下的 read.rs 与 results.json 记录 15 份仓库原件经 Document::from_insert_file 的结果。哈希与 M315 清单一致。14 份在进入解码回调前拒绝，含超出 JSON 预算、共享原型、复杂材质和尺寸等情形。pestanas-prueba.igz 原始几何通过，展示设置不带入。旧项目直接打开仍使用原生读取规则。
- legacy-picture-M316-20261226-184810 只将 5 个真实图片组和各自原附件放入独立测试包。4 个无标记 billboard=true 经内核插入、一次事件、保存重读通过。billboard=mesh 在解码前拒绝。不能据此推断原包通过。桌面使用独立测试包 qt-insert-picture.igz 和仓库 checker.png 验证同位同名、同附件的两张图只排除明确标记的一张。按文件解码一次，保留对象名，材质分配编号，重开像素与原图完全相同。
- document/legacy_insert 只在插入快照使用，普通打开、恢复、写入与文件格式保持。resource_zip 共用头校验、长度和 CRC，拒绝多余或重叠附件、越界路径和重复条目。逐点校验精度，用 linework::key 核对每段原始边和外环、洞边。图片按原角点核对落地精度。复用 BuildMesh、PlaceFaceMeImage、bind_drawing、prepare_model_insert 和 paste_geometry。未新增依赖或文档事务。预算与受限数据见[插入模型](rust-standalone.md#插入模型)。
- material_images 等 12 组 222 项、工作台无窗口 1268 项（52 项默认忽略）、API 6 项、CLI connected_room 和独立调试构建通过。WebAssembly 保留 set_scene 警告。native_model_insert_legacy 验证重开后点选整组，M 输入 1000mm，只改变组平移，撤销、重做、再次重开完全一致。
- 增量窗口回放 qa-20261226-184121 分别验证旧建筑与图片，发现图片预览仅有空框。改为复用纹理和朝向图片绘制。184455 核对 picture-preview.png 的实际图片、legacy-reopened.png 的完整建筑，保存后才在测试中主动切换轴测并取景。184953 超过原 90 秒上限，止于剪贴板 1099，不计通过。185132 其余 18 套通过。185421 在插入图片后重开，通过“查找对象”输入“图片”，另查 image 匹配，命中相同的唯一子件并保留父级路径。见 picture-filter.png。185431 在 979 无法确认子组与直属实例的组合选择。184953 同一步曾通过，原因未确定。185709 仅对这组复用的按下、释放事件取消中间空帧，保留选区和编组断言并补诊断，在 130 根层级粘贴应有 3 个对象却只见 2 个，提前退出。185747 使用同一构建从头重跑剪贴板 1130 步通过，总耗时 104.24 秒，前段 61.71 秒。两次间歇性失败原因未定位，不归为已修复。仅在 566 检查已返回空项目且无剪贴板后续计第二段 90 秒，总耗时仍按整套记录。合计 19 个不同场景，覆盖 model-legacy、model-picture、model-insert、model-file、scale-figure、face-me、group-display、qt-scenes、clipboard、transfer-child、transfer-twin、library-insert、reference-group、reference-review、paint-sample、texture-pins、tree-filter、save-history、room。DX12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，无系统焦点。跳过通用 replay.fm，对照首轮和 M315 全量，按层次归一随机 ID 与尺寸 proof 后 62 份不同文件一致，共 63 次比较。原始 IGZ 副本、39 边 19 面和 RGBA 另作精确比较。未将后台回放作为普通鼠标、系统文件框或干净系统验收。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M316-20261226-185940/formo_workbench.exe`，SHA-256 `D25FDEF5998886A032D56AA4125846CFD3194DD4751843AB55D0C6A3B3918CE7`。55 份 FM 只读查询哈希不变。检查点 `checkpoint/formo-M316-20261226-185940`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M316-20261226-185940/`。先核对期间变更，接续 U4i 旧组件几何和贴图。IFC、D13d 和 S11 另列。单客户端，本次 Goal 不置顶、不抢焦点、不切换前台。无窗口优先，增量回放仅用 FORMO_QA_BACKGROUND=1，大类结束再全量。未发布，Alpha 范围不变。

## M315 磁盘模型快照、单组层级和原生插入大类回归

- D16x–D16z。核对 400d6bda^ 的 core/insert.py::component_from_scene、tests/test_insert_document.py、views/main_window.py::import_igz_path。先复现外组取代原名、额外嵌套，再核对默认组名。单个独立组只应用一次原点位移，按原始根加载图层、材料和子件。按 Qt 的 Group 加空格和十进制编号规则及原生 actions.rs 的 Group 和组两个默认名替换显示名。手动使用这些名称无法区分。其他名称保留。共享叶组件和松散几何继续置于独立外组。组编辑、层锁、受保护数据及普通剪贴板检查保持。
- actions、projects、components 与 native 共用插入预览。文件选择沿用 api::pick_assets 和 64 MiB 原生上限，后台执行 Document::from_fm 和 bind_drawing。文件只读快照不注册为项目，不建立保存或恢复绑定。目标会话、修订和编辑范围失效时丢弃，关闭对话框后旧请求无法进入下一个对话框。打开项目仍核对源修订。实际提交继续用 formo_core 的 paste_geometry 与阵列历史。无新依赖或 FM 字段。
- material_images、fm_attributes、history、regroup、array_relayout、removal、assembly、display、events、dimensions、leaders 共 210 项通过。model_insert 六例覆盖旋转和负高程、仅根使用的图层、组材质冲突、默认名和历史。无窗口轮询曾混用时钟，改成单调递增后 native_model_insert 两例通过，含无效文件、过期目标、替换对话框、取消和重开。工作台 1266 通过、52 默认忽略。API 6、CLI connected_room、独立调试和回放构建、WebAssembly 检查通过，保留 set_scene 警告。
- Windows DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。qa-20261226-180926 第 2 次尝试恢复，181242 重测。两轮增量各跑 model-insert 44 步和 model-file 40 步。按测试路径读取隔离 FM，核对文件选择入口截图、选择文件后取消、偏移、子件和源字节。未操作系统文件框。181309 大类全量保留 M312 的全部 219 套及顺序，加入两套插入场景，默认建模流程至第 75 步通过。对比 181242 的四份 FM 与 M312 全量 170848 的 300 份（含 replay.fm），归一随机标识与证明值后 304 份全部一致。后台无系统焦点，客户端已退出。普通输入、其他后端和干净系统另验。
- legacy-igz-M315-20261226-181303 记录 15 份仓库样本的 inventory.json、read.json 和同扩展名对照 control.igz。12 份 ZIP 包内合计 28 个纹理条目，另有 3 份 JSON。4 个示例含 4 个 billboard=true 和 1 个 billboard=mesh，均为内嵌四边单面，无名称和初始人物标记。jsondoc::mesh_blocks 只进入 JSON 根。CLI 对 15 份均报告不支持，哈希不变，原生样本改用 IGZ 扩展名可读。未将 CLI 结果计入视口验收。后续先验证容器、附件和几何可保留性，不能按纹理文件名推断初始人物。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M315-20261226-181303/formo_workbench.exe`，SHA-256 `41D9088F0E3D083C274EAB4B8C7CCB72B9FC6507489E14C95BEFF969A00F6EEA`。53 份 FM 只读查询哈希不变。检查点 `checkpoint/formo-M315-20261226-181303`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M315-20261226-181303/`。先核对期间改动，接续 D16z、U2h。U4i 几何、IFC、D13d、S11 另列。单客户端，本次 Goal 禁止激活、置顶和切换前台。无窗口优先，增量回放仅用 FORMO_QA_BACKGROUND=1，大类结束再全量。未发布，Alpha 范围不变。

## M314 插入模型时的材质冲突和引用重映射

- D16y。对照 400d6bda^ 的 core/materials.py::register、core/insert.py::merge_materials 和 tests/test_insert_document.py。先复现同色异像素、同图异尺寸两次 material_conflict。按源材质表顺序，保留已使用的源名称与已分配名称。编号按字符缩短前缀，最多 120 字符。整次插入最多尝试一百万个候选名，超限原子拒绝。匹配时绑定目标已有贴图。仅改写冻结的副本。复用 ResourceKind 的网格改名和属性限额检查，共享族只改写一次。保留普通复制校验、可写图层门槛、色彩精度、贴图总量和历史权限。无新依赖或 FM 字段。
- model_insert 覆盖已占用编号、长中文同前缀、整件、图片、边、双面材质与 UV、重复插入、共享阵列、重开和撤销重做。material_images、fm_attributes、history、regroup、array_relayout、removal、assembly、display、events 共 182 项，dimensions 21 项，leaders 5 项。工作台无窗口 1265 通过，52 默认忽略。API 6、CLI connected_room、调试和回放构建以及 WebAssembly 通过，已有 set_scene 警告。
- qa-20261226-175558 单跑 model-insert 44 步。175607 增量 28 套通过，含连续房间、剪贴板、跨项目、共享定义、关联底图、图层、涂装、贴图、历史和重开。排除 replay.fm，归一随机标识和证明值，70 份 FM 与 175558、M313 和 M312 对应基线相同。对照 M313 又发现测试准备同帧覆盖俯视设置。将目标材质与建面同批准备，下一帧设置相机，增加平行视图和保存视图不变断言。qa-20261226-180029 补测 13 套通过，13 份 FM 对照一致，另核对 model-insert.fm 的红褐色 Inset 与蓝绿色 Inset (2) 及引用，其余字段含相机均与 M313 一致。Windows DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，175607 第 6 次尝试恢复。后台无系统焦点，客户端已退出。普通键鼠和干净系统仍待验证。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M314-20261226-180219/formo_workbench.exe`，SHA-256 `BCFE2931DA1E438B7ADED1EC45C1D0658662D40286DE42390426F4CA74CEDC77`。51 份 FM 只读查询哈希不变。检查点 `checkpoint/formo-M314-20261226-180219`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M314-20261226-180219/`。下次先复核期间改动，接续 D16z 单组层次、直接选择模型文件。旧 Qt 图片、IFC 和 D13d 单列。本次 Goal 全程禁止激活、置顶或切换前台。单客户端，无窗口优先，增量后台仅用 FORMO_QA_BACKGROUND=1，大类结束再全量。未发布，Alpha 范围不变。

## M313 跨项目插入、初始人物来源与新增资源

- D16x–D16z。对照 400d6bda^ 的 core/insert.py、core/scale_figure.py、views/main_window.py、tests/test_insert_document.py 和 tests/test_scale_figure_choice.py。复用已打开项目和组件放置。原点与鼠标推断点对齐，预览和提交核对两个项目、修订、编辑范围与图层。新入口创建一个独立外组。源文档和普通剪贴板保持原样。formo_core 的 prepare_model_insert 复用 capture_row、map_definitions、stamp_geometry 和阵列历史，首次插入将实际引用的缺失资源加入同一事务，按整批校验贴图数量和字节。受保护内容和同名冲突拒绝。继续阵列和改数时不重复登记。无新依赖。
- 新建人物的原始组标识写入 FM 40。按标识排除独立的初始根，显式复制和手工副本不受影响。figure-markers-M313-tvmpenc4 只读检查 7 个隔离样本。新旧格式对照可读，错误目标、降版、附加 Qt ext 标记、标记加 billboard、billboard mesh 均拒绝，哈希不变。后 3 个为模拟旧字段的原生样本，旧 Qt 整包仍待验。
- 先复现空白目标缺少材质导致拒绝。model_insert 检查同位置人物、材质尺寸冲突、共享定义、资源与移除权限、层锁、尺寸、失败回退、撤销重做、改数和重开。material_images、fm_attributes、history、regroup、array_relayout、removal、assembly、display、events 共 180 项，另 dimensions 21 项通过。工作台无窗口 1265 通过、52 忽略。API 6、CLI connected_room、调试及回放构建和 WebAssembly 检查通过。现有 set_scene 警告保留。
- 后台 qa-20261226-173558 初版 44 步通过，174327 加入 Facade 图层和 Inset 材质后通过。174338 增量 25 套，覆盖剪贴板、跨项目、嵌套实例、图层、人物、关联底图、尺寸、历史、保存重开和连续房间。排除 replay.fm 后 67 份 FM 归一标识和证明值与 M312 全量及 174327 匹配。放置截图原与撤销同帧，174746 分帧后补测 model-insert 44 步，核对三个截图时点及两份模型。174327、174746 分别在第 4 和第 3 次适配器尝试后恢复。全部为 Windows DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，未取得系统焦点，测试客户端已退出。普通键鼠和干净系统待验。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M313-20261226-174728/formo_workbench.exe`，SHA-256 `86C5417FBB0C47FCCD78C2E35FBA4C8E7CC99B0BD1F12157F22E254C04ABB47A`。51 份 FM 只读查询哈希未变。检查点 `checkpoint/formo-M313-20261226-174728`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M313-20261226-174728/`。下一步先检查期间差异，接续 D16y 同名冲突的安全重映射和 D16z 直接选文件与单组层次。单客户端，本次 Goal 期间禁止激活、置顶和切换前台。无窗口优先，后台增量仅用 FORMO_QA_BACKGROUND=1。跨项目插入大类完成后全量。未发布。

## M312 比例人物、新建文档和偏好隔离

- D16w、D16v。对照 400d6bda^ 的 views/main_window.py 10667–10762、core/scale_figure.py 和 resources/components/people.json。手动插入走既有朝向图片命令，一次点击提交一次。新建模板使用 Document::with_scale_figure，在文档对外可用之前运行同一批处理校验，保留单位，初始历史为零。旧 Qt 默认工程师，当前 Rust 默认留空。新建可选人物，打开已有文档不套用。自定义图片在保存偏好时写入本机，按内容去重，读取有大小和内容校验。图片丢失时回退到工程师。复用现有素材和解码器，没有增加依赖。WebP 只放宽朝向图片与自定义人物的选择，普通底图和材质仍限制 PNG、JPEG。
- material_images、fm_attributes、history、regroup、array_relayout、removal、assembly、display、events 共 178 项通过。工作台无窗口 1264 通过，52 默认忽略，覆盖旧设置、手动放置、取消、启用和关停、历史、重开、自定义图片及 WebP 半透明像素。API 6、CLI connected_room、独立版、回放构建及 WebAssembly 检查通过。保留 set_scene 警告。
- qa-20261226-170021 的 87 步后台回放通过。初次截图显示第五张卡片换行，正视图仅见半身。收窄卡片，回放在悬停前发出滚轮事件。qa-20261226-170626 截图已见完整预览和五张卡片同排。15 套增量通过，含朝向图、人物、偏好、底图、分屏、模型树、图层、移动和连续房间，排除 replay.fm 后 17 份 FM 与先前样本一致。大类全量 qa-20261226-170848 通过 219 个具名场景和默认建模流程。客户端退出后归一随机标识与证明值，对照增量样例及 M310 全量，含 replay.fm 在内的 300 份 FM 一致。Windows DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，无系统焦点。真实文件选择、普通键鼠、其他后端及干净系统待验。
- D16x。旧版 import_igz_path 与手动复制有不同语义。只读检查 8 份内置 IGZ 和本轮两个朝向图片样例，均无 scale_figure 来源标记。当前跨项目复制必须通过原始会话、定义和贴图核验。下一步先核对期间的差异，复核带原始标记的 Qt 样本、U2h 和跨工程复制，保留 D13d 与 IFC 限制。不能通过素材名称或落脚坐标排除用户内容。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M312-20261226-170842/formo_workbench.exe`，SHA-256 `EB9F1A719E2CF9D280889F77BCE1906CAA49F966109044F0BB2328A47C30B59D`。49 份 FM 只读查询哈希未变。检查点 `checkpoint/formo-M312-20261226-170842`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M312-20261226-170842/`。单客户端，本次 Goal 周期禁止激活、置顶或切换前台。无窗口优先，仅用 FORMO_QA_BACKGROUND=1 做后台回放，按受影响场景增量，大类完成后全量。未发布。

## M311 朝向图片的放置、拾取与文件保护

- D16v、U2h。400d6bda^ 的 views/main_window.py、core/group.py、views/viewport/billboards.py 和 core/outliner.py 分别提供导入、竖直平面、落脚点和分类依据。原生工作台共用图片选择、数值栏和单文档事务。复用 Tile、Reference、Mesh::from_pictures 和放置校验，FM 39 拒绝错误降版及混入散图的朝向标记。只对本次新增的有效朝向图片组允许同时创建配套材质与贴图。原有贴图替换、移除、倾倒和解组均拒绝。无新依赖。
- 首测无法解析新命令，接入后原有成组保护拦截了新建的图片。按新建根对象和新增材质收窄例外。斜视时图片内部对角线会漏选，改为按显示平面内的两轴检查。正交、透视每种四个观察角，验证同一偏心支点、深度遮挡、框选和点选。material_images、fm_attributes、history、regroup、array_relayout、removal、assembly、display、events 共 177 项通过，含透明边距、复制、历史和重开。工作台无窗口 1259 通过、52 默认忽略。API 6、CLI connected_room、调试及回放构建、WebAssembly 检查通过。保留 set_scene 警告。
- qa-20261226-164354 的 DX12 第二次尝试恢复，正面切换后原断言把相机变化算进模型变化。重开仍核对完整场景，换角度只允许 camera 和 views 变化。qa-20261226-164445 的 face-me 71 步通过，核对正面与右视图红蓝像素、选区、取消、保存、重开和移动。qa-20261226-164856 最终后台增量 16 套通过，含层隔离、移动、底图、模型树、历史和连续房间。排除 replay.fm 并归一随机标识和证明值后，19 份 FM 与 M310 全量及首轮通过样本一致。两次通过均为 Windows DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，未取得系统焦点，客户端已退出。文件对话框、普通鼠标、其他后端和干净系统待验。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M311-20261226-165116/formo_workbench.exe`，SHA-256 `BABDB79E4C6D3A74A50216D6A79BDFCFC99B9CE314624F1D625A7E854F4E6995`。48 份 FM 只读查询通过，哈希不变。检查点 `checkpoint/formo-M311-20261226-165116`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M311-20261226-165116/`。下一步先比较期间改动，按 D16w 和 400d6bda^ 的 core/scale_figure.py、resources/components/people.json 区分手动插入和默认人物。保留空白模板。旧 Qt 图片组、IFC、D13d 和 WebP 单列。单客户端，本次 Goal 期间禁止置顶和抢焦点，无窗口优先，仅 FORMO_QA_BACKGROUND=1 增量，朝向图片和人物大类完成后全量。不发布。

## M310 多图确认、独立转面和锁定

- 对照 400d6bda^ 的 views/main_window.py、tools/move.py。D16t、D16u。Delete 和通用炸开先核对会话、修订、放置状态和选区。多图只接受未锁定的可编辑目标。复用 reference_indices 和原叠放顺序，集中验证后更新同一补丁。删除保留材质与描图，炸开逐图保留图层、双面映射和透明度。沿用取样逻辑，在共享像素的临时材质库中累计预算，末项失败不提交。批量锁定复用变换的整组选图核验。无新依赖、文件版本或 Alpha 范围变更。
- 初测缺少两条批量命令。容量测试先用手写的非规范 FM，被原有读回检查拦截。改用建材质和载入贴图命令构造 255 张贴图再重开，验证新增贴图超预算时原子拒绝。material_images、fm_attributes、history、regroup、array_relayout、removal、assembly、display、events 合计 175 通过。工作台无窗口 1257 通过、52 默认忽略。其中底图交互 31 通过。API 6、CLI connected_room、调试版及回放构建、WebAssembly 库检查通过，已有 set_scene 警告保留。
- Windows DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。后台增量 qa-20261226-160033 第三次尝试恢复设备后 4 套通过。最终 qa-20261226-160854 7 套通过，reference-review 132 步含右键锁定、撤销、Delete 后回车不确认、Esc、显式确认、撤销重做、Ctrl+Shift+G 后取消、右键炸开、重开后只移动 East 125 mm。两张截图有名称和图层。全量 qa-20261226-161232 217 套及末段到第 75 步通过。以 123555 和后续增量为基线，排除 replay.fm、归一随机身份和证明值，增量 7 份、全量 297 份 FM 均一致。均未取得系统焦点，客户端已退出。普通前台键鼠、其他显卡与干净系统待验。
- U2h 兼容性探查。400d6bda^ 的 formats/igz.py 保存 billboard 为 true 或 "mesh"，另存 ifc。native.rs 的 billboard 为 false，fm_input.rs 的 Group 无这些字段。对 reference-review.fm 的隔离副本仅附加单个标签作对照，原样副本查询通过，其余三个 CLI 拒绝且文件字节不变。记录保存在 compat-M310-20261226-161221。仅证明当前保护行为，未验收真实 Qt 文件。
- 本地 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M310-20261226-161221/formo_workbench.exe`，SHA-256 `5B7A921878E49C1063A0BACD5BD346849BBCB3A4940295AD55F3FDE8D096BEB1`。47 份 FM 只读核验通过，哈希不变。检查点 `checkpoint/formo-M310-20261226-161221`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M310-20261226-161221/`。接续先核对期间变动，按 U2h 分开追踪旧 Qt 图片组、朝向相机类型和模型树。D13d 与 IFC 另列。本次 Goal 周期禁止弹出置顶、抢焦点及切换前台。单客户端、无窗口优先，只用 FORMO_QA_BACKGROUND=1 做增量，功能大类结束后全量。不操作用户文件，不发布。

## M309 多张散图的共同旋转中心与缩放框

- D16s。复核 400d6bda^ 的 tools/rotate.py、tools/scale.py 和 core/history.py。沿用 Reference::rotated、Orientation、图片四角精度验证及工作台相对坐标控制柄。多图由 ReferenceBox 读取原始世界坐标角点。单图继续沿自己的边。变换验证全部成员后一次提交，斜图的非正交变形整笔拒绝。与固定面重合的成员保留选择。改填绑定完整材质名列表和修订，按原图重算。没有新增依赖或文件版本。
- 先复现缺少 rotate_reference_images。测试修正了拉伸后需 FM 35 的预期。无窗口旋转测试改为吸附真实中点，后台回放以实际点取中心为准。首次 qa-20261226-154612 的缩放断言写死左边界 0.25 m，实存 0.24999988079071045 m。改读原角点，保留完整场景比较。复测 qa-20261226-154712 的 150 步及两张图移动、缩放和旋转预览通过。
- 内核 material_images、fm_attributes、history、regroup、array_relayout、removal、assembly、display 和 events 共 172 通过。工作台 1255 通过、52 默认忽略。API 6、CLI connected_room、桌面和回放构建、WebAssembly 检查通过，Web 保留 set_scene 警告。最终后台增量 qa-20261226-155018 23 套通过，25 份 FM 归一一致。Windows DX12 NVIDIA 独显，未取得系统焦点。普通鼠标、其他后端与干净机器待验。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M309-20261226-155427/formo_workbench.exe`，SHA-256 `C7F85F2769628282C162ADFFF53A28A58A953D93044CCFF765514AA43ACD994B`。46 份 FM 只读核验通过。检查点 `checkpoint/formo-M309-20261226-155427`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M309-20261226-155427/`。接续先核对期间改动，再按 D16t 对照 views/main_window.py 的批量移除和转贴图面。不得操作用户数据。本次 Goal 周期单客户端，无窗口优先，禁止抢焦点、弹出置顶或切换前台。仅后台增量，图片大类完成再后台全量。不发布。

## M308 多图选择、移动与图片定义

- D16r。对照 400d6bda^ 的 gather_images、MoveImagePlanesCommand、MakeImageGroupCommand 和图片选择分支。多选快照绑定会话、修订、图层、材质和坐标。M 预览所有选图，提交一次 move_reference_images。group_reference_images 按文档顺序归入一个定义，FM 38 用 pictures 保存多个平面，FM 37 保持单图格式。解组重新选择还原的多张底图。共享实例分别解组时，新增材质累计校验贴图数量和解码预算，历史交换所有变更。绘制预算按实例中每幅图计两个三角形和四条吸附边。
- 初测发现散图会抢走同平面描线的点击。viewport_image_trace 按真实边拾取和图片平面核对前后关系，选取、右键和空选变换共用入口。先确认点击用例失败，再复测单击、直接 M 与前方图片。内核 material_images、fm_attributes、history、regroup、array_relayout、removal、assembly、display 和 events 共 170 通过。工作台 1253 通过，52 默认忽略。API 6、CLI connected_room、桌面与回放构建、WebAssembly 检查通过。Web 保留 set_scene 警告。
- 后台 qa-20261226-152239 的 reference-multi-preview.png 检查两张图和旧位置。最终增量 qa-20261226-152930 25 套通过，27 份 FM 归一一致，Windows DX12 NVIDIA 独显，未取得系统焦点。普通鼠标与其他后端待验。本轮未做大类全量。调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M308-20261226-153235/formo_workbench.exe`，SHA-256 `983C912BE2715F699F54A6ED0FAA72A3FAD9A5B2104E974F2F63D11303F398E3`。46 份 FM 只读核验通过。检查点 `checkpoint/formo-M308-20261226-153235`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M308-20261226-153235/`。
- 下次先比较期间修改，从 D16s 继续。Qt 的 RotateImagePlanesCommand 与 ScaleImagePlanesCommand 处理列表。_make_copy_builder 未见散图，因此单独核实直接复制。删除保持单图按名确认。单客户端，无窗口优先。本次 Goal 周期内禁止前台弹窗、置顶或抢焦点，后台增量，图片大类完成再后台全量。不发布。

## M307 底图组和共享图片实例

- D16q 对照 400d6bda^ 的 MakeImageGroupCommand、tests/test_image_plane.py 和 _placed_image_planes。正常选择、右键和快捷键进入单文档事务。图片实例按所属组拾取和高亮，描线优先。FM 37 只在定义里写一次图片。解组按实例矩阵恢复一张底图，保留其他实例。与已有散图同名时分配新材质并核对预算。未开放多图混合选择、组内图片改尺寸或旧 Qt 图片组导入。
- 初始回放缺少右键入口。接入后发现普通图片组移动会误入自动焊接，已从散几何候选中排除。缺材质目标一度可接受剪贴板快照，补入图片材质依赖并复测。边框吸附中点曾遮挡真实描线，现在只对绘制等推断提供边框，局部拾取读原始边。Web 构建隔离桌面解组入口后复查通过。整件阵列测试按正常 M 取基点后复制，再输入 2x。重开后无预选 M 仅移动命中实例。
- 内核 material_images、fm_attributes、history、regroup、array_relayout 和 removal 共 143 通过。工作台 1249 通过、52 默认忽略，API 6 和 connected_room 通过。WebAssembly 保留 set_scene 警告。后台 qa-20261226-145817 检查重开高亮及线框像素，最终增量 qa-20261226-150742 24 套通过，26 份 FM 归一一致。Windows DX12 NVIDIA 独显，全程未取得系统焦点。前台鼠标与其他后端待验。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M307-20261226-151044/formo_workbench.exe`，SHA-256 `C94A3BC845AFC9103B93841CE562C4E9BB6E0F2E3595D5259A43343307BF9FE6`。45 份 FM 只读核验通过。检查点 `checkpoint/formo-M307-20261226-151044`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M307-20261226-151044/`。接续先比较期间修改，再从 D16r 开始。维持单客户端，无窗口优先。用户本次 Goal 周期内不弹出置顶或切换焦点，仅后台增量，图片大类结束再后台全量。不发布。

## M306 按名移除单张参考图

- 对照 69cee8f5，D16p。400d6bda^ 的 tests/test_image_plane.py 明确锁定底图被面遮挡时仍有按名删除入口。tools/eraser.py 未找到直接擦除图片的路径，E 保留描线行为。actions 分流 Delete，reference_image 复核绑定，native 仅在指定图片确认后传递移除授权，保留原面选区。内核 batch 与炸开共用底图取出逻辑，按单图锁状态和可写图层校验，源材质可继续取样。未操作用户文件。
- 原不透明度测试沿用禁用 Delete 的旧预期，改为检查可取消的专用确认。工作台无窗口 1247 通过、52 默认忽略，内核 52、API 6、CLI connected_room 通过。WebAssembly 保留原 set_scene 警告。后台 qa-20261226-143909 检查取消、按名解锁并删除、历史、重开后取样。增量 qa-20261226-144109 的 20 套通过，22 份 FM 归一一致。Windows DX12 NVIDIA 独显，未取得系统焦点。普通鼠标、其他后端和图片大类全量仍待验。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M306-20261226-144020/formo_workbench.exe`，SHA-256 `3EB1B1FDCB148C4FF5CE222312D851CCB58FE485B77E3FC25094780235CA8462`，44 份 FM 只读核验通过。检查点 `checkpoint/formo-M306-20261226-144020`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M306-20261226-144020/`。接续先核对期间修改，再做 D16q。检查旧版 MakeImageGroupCommand、formats/igz.py、core/group.py 和 views/viewport/image_planes.py。单客户端，无窗口优先，本次 Goal 周期禁止抢焦点或置顶，仅后台增量，图片大类结束才全量。未发布。

## M305 炸开单张底图

- 对照 fe68cd40，D16o。核对 400d6bda^ 的 _on_explode_image、ImagePlane.as_group 和 MakeImageGroupCommand。区分贴图面与图片实体。右键复用原生对话框，按图片名确认。native 的确认任务单独传递会话、版本和材质名。内核限制工作台单步，检查移除权限、资源权限、重做、图层与图片锁。batch 和 textures 使用现有贴图取样、存储精度、显式网格和组事务。失败不写入调淡材质，成功一次事件同时报告新组和底图变化。已有涂装、同层相邻几何和其他底图不变。
- 工作台无窗口 1244 通过、52 默认忽略，内核 51、API 6、CLI connected_room 通过。WebAssembly 检查仅有原 set_scene 警告。142613 和 142648 暴露回放读取容器定义的问题。改为解析子成员 proto 后 qa-20261226-142720 通过，含正反两面像素、取消、确认、撤销重做、重开和继续移动。后台 qa-20261226-143009 的 18 套增量通过，20 份 FM 归一一致。Windows DX12 NVIDIA 独显，未取得系统焦点。普通键鼠、其他后端、多图和图片大类全量待验。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M305-20261226-142900/formo_workbench.exe`，SHA-256 `38FD0F27CE2BC0D14DB2C0A1ED63FE00209006221CE7DA51D3D7FF2000D62B8A`，43 份 FM 只读核验通过。检查点 `checkpoint/formo-M305-20261226-142900`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M305-20261226-142900/`。接续先核对期间变更，从 D16p 图片删除确认与隔离继续。单客户端，无窗口优先，本次 Goal 周期禁止置顶或抢焦点，仅用后台增量，大类完成后全量。未发布。

## M304 单图锁定和穿透选择

- 对照 `268cfa62`，D16n。核对旧版 image_planes.py、interaction.py、paint.py 和 main_window.py。原生版锁定即取消选中，避免预选变换误用底图。右键菜单保留原命中，解锁行绑定会话、版本、图块和图片，解锁后才选中。内核批处理先检查图层和单图锁，锁定时只能解锁。沿用工作台资源权限、单步历史和事件。FM 36 保存锁定，不改变涂装、图层和既有底图向量。
- 工作台无窗口 1243 通过、52 默认忽略，内核 49、API 6、CLI connected_room 通过。后台增量 qa-20261226-141336 和 qa-20261226-141638 通过，后者 DX12 第二次初始化成功，16 套，18 份 FM 归一一致。核对右键解锁与面菜单并存、穿透选择、绘图平面、保存关闭、重开和撤销。Windows DX12 NVIDIA 独显，未取得系统焦点。普通键鼠、其他后端和图片大类全量仍待验。
- 141408 的 reference-move 首次取样检查失败，当时并行运行无窗口测试。将吸管启用、样本命中、场景与视图不变分开断言。未改生产取样逻辑，独立重跑通过。原因未确定。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M304-20261226-141619/formo_workbench.exe`，SHA-256 `696A796E5E0E6864CD970F24B2E8C4B891EFE3702CE114747213771A2B038730`，42 份 FM 只读核验通过。检查点 `checkpoint/formo-M304-20261226-141619`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M304-20261226-141619/`。接续先核对期间修改，再做 D16o 炸开图片。用户本次 Goal 周期正在使用电脑，禁止置顶或抢焦点。单客户端，无窗口优先，仅后台增量回放，图片大类结束再做后台全量。未发布。

## M303 参考图片手柄缩放

- 对照 `cd9f7428`，D16m。复用几何缩放的手柄与相对固定点计算。预览和提交共用 Reference::scaled，沿实际两轴检查四角和显示精度。重输时由 document/redraw 核对历史顶端、版本、编辑范围和材质，使用原图重新计算，失败恢复前一次结果。只改变参考图片，独立宽高需要 FM 35，已有 FM 32 至 34 规则保留。
- 工作台无窗口 1241 通过、52 默认忽略。内核 48、API 6、CLI connected_room 通过。135816 的 DX12 初始化第三次成功，qa-20261226-140016 和 qa-20261226-140348 后台增量通过，后者 DX12 第二次初始化成功。18 套覆盖图片与几何缩放、历史、图层、公式、焦点与连续房间，20 份 FM 归一一致。检查 0.75 倍手柄预览、中心镜像及重开后两面独立取样。Windows DX12 NVIDIA 独显，未取得系统焦点。普通键鼠、其他后端和图片大类全量待验。
- 后台回放 140059 在 room 第 272 步收到系统焦点，保护中止。开发回放增加 Windows 禁用激活及工具窗口样式，启动和帧更新时核对，仅作用于后台模式。未改动正常桌面入口或移除保护。修正后 140348 加测鼠标离开再返回。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M303-20261226-140243/formo_workbench.exe`，SHA-256 `48840FF3074F3CEB51D44F13F909122737E9DBFB161C01DF7477B7C1FF23EC2A`，41 份 FM 只读核验通过。检查点 `checkpoint/formo-M303-20261226-140243`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M303-20261226-140243/`。接续先核对期间修改，再查 D16n 单图锁定和 D16o 炸开图片。本次 Goal 周期禁止测试窗口置顶或抢焦点。单客户端，仅后台增量 E2E，图片大类结束后也只在不影响前台时做全量。未发布。

## M302 参考图片绕指定轴旋转

- 对照 `2a882c48`，D16l。工作台从拾取到提交绑定单张图片和版本。预览与提交共用 formo_core 的 Orientation 和 Reference::rotated，独立校验四角精度。沿用资源授权、单步事务和 FM 版本规则。量角器侧对镜头时，只补起始方向，保留实际吸附，绝不从不可见深度猜测终角。
- 工作台无窗口 1237 通过、52 默认忽略。内核 46、API 6、CLI connected_room 通过。134626、134759 立起失败，分别补了侧向起始方向和回放取点检查。134847 已立起，重开比对误用俯视快照。修正后 qa-20261226-135003 和 qa-20261226-135020 后台增量通过，后者 15 套，21 份 FM 归一一致。图片预览、立起像素、已有面 UV、再取样、撤销重做、保存关闭、重开及正视相机均有核对。Windows DX12 NVIDIA 独显，未获取系统焦点。普通键鼠、其他后端和图片大类全量待验。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M302-20261226-135121/formo_workbench.exe`，SHA-256 `A78C5FA92C3D8CEB44EAA9F8849CA1B2559544D33E530A51D5E0BD162CEEC022`，40 份 FM 只读核验通过。本地 `checkpoint/formo-M302-20261226-135121`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M302-20261226-135121/`。接续先核对期间改动，再做 D16m 图片手柄缩放。单客户端，后台增量 E2E，图片大类结束再全量。未发布。

## M301 参考图片按实际宽度定标

- 对照 `dcefea3a`，D16k。沿用 formo_core 的图片边向量、显示精度、实际像素及材质 UV 投影。复核工作台入口和单步资源权限，共用同一图片事务。未改动图块尺寸、旧涂装或旧版文件规则。独立尺寸使用 FM 34，读入时复核像素比例及四角精度。旧版无法打开该格式。
- 工作台无窗口 1234 通过、52 默认忽略。内核 45、API 6、CLI connected_room 和 39 份只读查询通过。后台增量 133551、133807 通过。后者含 11 套，13 份 FM 归一一致。复查截图确认 1250 mm 对应 0.625 m 高度，实体信息四行完整。Windows DX12 NVIDIA 独显，未获取系统焦点。普通键鼠、其他后端和图片大类全量待验。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M301-20261226-134002/formo_workbench.exe`，SHA-256 `A5E0BE22B64960F10373460BE6F6FAD0247AC67A6B41F3BE3C92BC67F4B4055F`。本地 `checkpoint/formo-M301-20261226-134002`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M301-20261226-134002/`。接续先核对期间修改，再从 D16l 底图旋转继续。单客户端，增量 E2E，图片大类结束再全量。未发布。

## M300 参考图片移动

- 对照 `4240adae`，D16j。采用工作台原有 M 的基点、锁轴、位移和坐标输入，另存图片选择，避免把参考图片当作几何所有者。移动和预览共同复验四角位移。仅工作台可按当前版本单步提交，图层和资源权限不变。保留旧涂装和材质、边向量、不透明度及文件版本。
- 回归了跨帧直接拖动时松开不提交的问题。工作台无窗口 1233 通过、52 默认忽略，material_images 26、API 6 和 connected_room 通过。CLI 核对 38 份样例。后台增量 132536、132622 通过。11 套覆盖图片、移动、分屏、焦点、历史和连续房间，13 份 FM 归一相符。Windows DX12 NVIDIA 独显，第二轮第三次初始化成功，未获取系统焦点。普通键鼠、其他后端及全量窗口回归待验。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M300-20261226-132944/formo_workbench.exe`，SHA-256 `3D1183BD101A64A66D94DD9761F75ECE69355988DD554378180D15137D8606CE`。本地 `checkpoint/formo-M300-20261226-132944`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M300-20261226-132944/`。恢复先对照期间改动，从 D16k 右键设置等比宽度继续。单客户端，日常增量，图片大类完成后再全量。未发布。

## M299 参考图片的选择与不透明度

- 对照 424c300d，D16i。通过可见性和图层检查后，由工作台提交图片不透明度。调淡使用 FM 33，100% 仍为 FM 32。已有面和像素保持原状。淡化后用吸管重新涂装时，内核按实际像素和尺寸复用，必要时按原库限额建独立材质。与涂装单次撤销。失败不留资源。
- 工作台 1230 通过、52 默认忽略。material_images 25、API 6、connected_room 通过，CLI 查询 37 份文件哈希不变。后台 130822、131333、131534 均通过。11 套增量比较 13 份 FM。最后单独复测两种对话框入口，像素和模型一致。Windows DX12 NVIDIA 独显，未获取系统焦点。普通键鼠和其他后端待验。未另跑全量。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M299-20261226-131521/formo_workbench.exe`，SHA-256 `890B7CCDF741B814A966F2738FAE50FB67199B6BD6787057F6D051B7F36FEA2D`。本地 `checkpoint/formo-M299-20261226-131521`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M299-20261226-131521/`。重启核对期间变化，从 D16j 参考图移动继续。仅增量验证受影响路径，大类结束再全量。未发布。

## M298 立体文字混排与模型树

- 以 e863a3fe 为对照。修复同字体内文字方向、不可见隔离符报缺字、模型树缺字和行名方向。原生工作台用 unicode-bidi 和现有 rustybuzz 排版，Windows 界面从已安装字体补字。保留内核预览、提交和逐字拓扑保护。未改文件协议。旧 Qt 字组及对照四份只读拒绝，文件未变。
- 无窗口工作台 1229 项通过，52 项默认忽略，lettering 3 项和 connected_room 通过。CLI 只读核对 36 份 FM。后台增量 125415、125425、125636、125859 均未获系统焦点。9 套主增量与两次各 5 套复测分别对照 11、5、5 份 FM。第一份截图暴露方框，第二次发现整行方向不同，最后截图和模型一致。普通窗口与双向输入光标仍待验。材质全量另见 M297。
- 采用 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M298-20261226-125930/formo_workbench.exe`，SHA-256 `DD89E064C5C40535AF015E38C4C5B8F88BE7CABEED190517002DCD9D37DCA6AE`。125640 为树标题修正前的中间版。本地 `checkpoint/formo-M298-20261226-125930`，备份 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M298-20261226-125930/`。接续先核对期间修改，再查 D16i。只测受影响场景，大类结束再全量。未发布。

## M297 参考图片

- 对照 ccb2e7dd。原生工作台放置参考图片，内核复用材质库、取样、历史、事件和图层改名，图片与面按深度取样。含图片的文档使用 FM 32。无窗口工作台 1226 项、内核 791 项、API 6 项与 connected_room 通过。CLI 只读查询 35 个样本。窗口增量 9 套、11 份 FM 对照一致。首轮截图发现共面遮挡，修复后加入像素检查。普通窗口选择文件待验。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M297-20261226-123744/formo_workbench.exe`，SHA-256 `75E93B03E0ACDC7008CCE45C76568399D6AAD3019A8E02AE62D3E9399E8A6BC0`。本地 `checkpoint/formo-M297-20261226-123744`，备份在 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M297-20261226-123744/`。材质大类全量 123350 超时，123555 保留原时限，205 个具名场景及默认流程通过，日志确认后台未获得系统焦点。与 M294 全量及新增场景对照，286 份 FM（含 replay.fm）按原方法归一后一致。未扩大 Alpha 范围或发布。

## M296 纹理图钉和后台回放

- 对照 17036a73。修正红钉吸附、绿钉释放、提钉取消和失焦中断，恢复定位中右键命令，继续由原生面侧绑定提交。无窗口工作台 1223 通过、52 忽略，内核材质 21 项和 connected_room 通过。CLI 查询 34 份样本未改写。
- Windows 后台增量 qa-20261226-121718，DX12 · NVIDIA RTX PRO 6000 Blackwell Workstation Edition，9 套通过，11 份 FM 归一对照一致。核对 121313、121654 的应用截图，回放注入前未收到系统焦点。普通键鼠、最小化和锁屏未验。未执行大类全量，未改变 Alpha 范围。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M296-20261226-121857/formo_workbench.exe`，SHA-256 `D1CCC43FF3D4EC9C174212DEA64061C0E3B4B96BB8C253DB321A18284B7C3E73`。本地 `checkpoint/formo-M296-20261226-121857`，快照在 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M296-20261226-121857/`。先核对期间变更，再查 D16g 原生参考图的保存、放置和遮挡。继续单客户端增量验证，大类完成后全量。

## M295 材质吸管

- 恢复轻按 Alt 或面板按钮单次吸取面和边线材质。按住 Alt 仍可连续取样，鼠标按下后先松 Alt 不会意外涂刷。沿用原生工作台光标与涂装事务，未改模型协议。见[检查表](desktop-interaction-audit.md)及[英文记录](locales/en/desktop-interaction-audit.md)。D16g 独立参考图片尚无原生放置与采样路径。
- M294 地形和测量大类的全量回放已完成。M295 吸管增量回放 11 套通过，15 份 FM 归一对照一致。工作台 1218 项通过，52 默认忽略。普通窗口验证轻按 Alt、面板按钮、取样、邻面涂刷、Esc、撤销重做和保存。CLI 只读查询 33 个样本，connected_room 通过。
- 试用 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M295-20261226-115453/formo_workbench.exe`，SHA-256 `9F5915CA9DA4567A8B497A00D87A03715FCFF5FF99008107CD0D0C0AB864C751`。本地分支 `checkpoint/formo-M295-20261226-115453`，快照和校验单在 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M295-20261226-115453/`。基线 aa8d41f8。先核对期间变化，接续 D16b 纹理定位，单客户端，受影响路径增量，大类完成再全量。未改变 Alpha 范围，未发布或推送。

## M292–294 建面与数值修订

- 对照旧 Qt 的 _BuildTool、peel_long_rim 和原生 terrain.rs。复用三角剖分、原编辑事务、存储精度与平面检查。新增 points_with_rim 限单条工作台命令，原 points 不变。修订以原始输入重建，保留地形组与子网格标识、源线与辅助点。未改 FM 格式或 Alpha 范围。按存储精度重新检查外缘，拒绝不连通、穿孔或过密的结果。英文说明见[操作指南](locales/en/rust-standalone.md)与[检查表](locales/en/desktop-interaction-audit.md)。
- 工作台 1214 项通过，52 默认忽略。内核库及修订、组成员、地形、测量共 104 项通过，API 6 项通过。增量 E2E 14 套，18 份 FM 对照一致。混合选择和零值修订后新增 114 步复测通过。普通窗口对照测点和等高线结果，含保存后继续改值，验证中文提示与撤销，详见[检查表](desktop-interaction-audit.md)。
- M294 无默认特性内核全量 789 项通过、7 默认忽略。全量窗口回放 qa-20261226-114537 通过 202 个具名场景及默认流程。退出后全部 283 份 FM 归一对照一致。
- 调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M294-20261226-114436/formo_workbench.exe`，SHA-256 `CA9B23B8DA56BB8F0D32D472C65BC2F718EE803AC5A8772B8E15509F0979BDE6`。32 份 FM 只读检查通过。本地 `checkpoint/formo-M294-20261226-114436` 基于 aa8d41f8，快照和校验单在 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M294-20261226-114436/`。接续先核对期间改动，再查 D16 材质取样、B 与 Alt 手势。保留单客户端、增量选测和大类全量策略。未推送或发布。

## M289–291 连续设高、单边投影与平台选取

- 对照 400d6bda^ 的 tools/terrain.py 与 formo_core 的 batch/terrain.rs。拾取后按原始边求相连线，沿用三击选择的 PickSource 及剖切。放弃目标或完成设高立即清除拾取，保留空闲工具。平台预检独立水平单面，误点可重试。保留原命令、提交校验和单一历史，未改内核和文件格式。
- 普通窗口核对三段连续设高、单边投影、建平台、撤销重做、重开续改、顶视图反馈和 Esc。新增 terrain-contour 104 步。工作台 1212 项通过，52 默认忽略。内核专项 11 项通过。增量回放 12 套和 7 套，15 和 9 份 FM 对照一致。保留 DX12 启动重试记录。详见[检查表](desktop-interaction-audit.md)。
- 试用 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M291-20261225-020607/formo_workbench.exe`，SHA-256 `F9279A835ED04FD30555105884FEC025A1A804FD12FDA8DF4A3237EFC4D5AA0B`。CLI 只读核验 28 个样本。本地 `checkpoint/formo-M291-20261225-020607` 基于 aa8d41f8，原始文件和校验单在 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M291-20261225-020607/`。恢复时先检查期间改动，再接续 D14 建面输入。单客户端、增量 E2E、大类完成再全量。未扩大 Alpha 范围，未发布或推送。

## M287–288 测量坐标与路径节点

- 按 tools/geopath.py 和 scripts/workbench_site.py 对照原生 site.rs、site_trace.rs、viewport.rs 和 formo_core 的 survey.rs。抓取使用有效按下与松手位置，拖动投影到节点原高程。沿用 site_path_move 和原坐标转换，显示切换不修改原点或历史。没有新依赖、内核或存储格式变更。
- 工作台 1207 项通过、52 默认忽略，内核测量和地形 11 项通过。普通窗口验证系统选择文件、导入、坐标切换、绘制、拖动、重开继续移动及历史。增量 11 套窗口回放和 18 份 FM 对照通过。两次 DX12 启动重试后恢复，原因未定位。分层证据和待验项见[检查表](desktop-interaction-audit.md)。
- 试用 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M288-20261225-013833/formo_workbench.exe`，SHA-256 `A09BD437282E44A8F103E64998D128F73F50F28CFA3DCF19AC5358374655CEBA`。CLI 只读核验 23 个 FM。检查点 `checkpoint/formo-M288-20261225-013833` 基于 aa8d41f8。接续先核实工作区变化，再做 D14 平台、投影和设高普通窗口。维持单客户端、增量选跑和大类全量规则。未扩大 Alpha 范围，未推送或发布。

## M283–286 地形拾取与剖面采样显示

- 复核工具切换、视图方块与视口主键单击。统一使用有效松手位置，保留跨帧捕获、失焦、取消及右键处理。起伏、设高和平台复用原拾取与竖直平面求交，正俯仰视不提交高度。保持 formo_core、文档历史、可见性和锁定检查不变。菜单定位仅用于 qa-benchmark。
- 沿用 survey.rs 的站点规则及同一份剖面和 CSV 数据。3 m 短剖面会漏掉半米处的峰谷，现标出全部有效点。窗口回放由 67 步增到 87 步。独显 16 套、22 份 FM 一致，新增剖面单套另经软件和独显验证。工作台 1202 项通过、52 忽略，内核地形和测量 11 项通过。普通窗口完成起伏、历史、保存、重开、剖面绘制与 CSV 另存。详细证据与限制见[检查表](desktop-interaction-audit.md)。
- 试用 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M286-20261225-012502/formo_workbench.exe`，SHA-256 `8E08FDB1AD40D81F12F22655497B0D1D30D63997659FA89DCBF1216A2B2B4421`。20 个 FM 样例经只读 CLI 验证。先复核工作区，再接续 D15 测量文件与地理路径。保留 D14 普通窗口待验项。适用增量选跑和大类全量规则。未改 Alpha 范围，未推送或发布。

## M281–282 立体文字的落点、贴面和改字

- 对照 core/text3d.py、formats/igz.py、tests/test_text3d_letters.py。原生放置从同一个拾取结果取得精确锚点与支承法线。进入字组后右键可退出并改整行，经原生 ChangeScope 成功应答和外层状态复核再打开编辑器。没有在组内写整行或放宽替换权限。formo_core 原有字体轮廓、替换、尺寸保护与历史路径保留。
- 新增 solid-text 可选窗口回放。桌面工作台 1195 项通过、52 默认忽略，内核 lettering 3 项通过。独显增量 12 套、14 份 FM 一致，另记软件单套通过。普通窗口覆盖双击、组内右键、预览取消、右墙贴字、撤销重做、保存和重开，未通过普通窗口提交替换。4 个旧 Qt 格式样本仍拒绝读取，见[检查表](desktop-interaction-audit.md)。
- 开发版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M282-20261225-005316/formo_workbench.exe`，SHA-256 `2647ED8B197EECB8FF60D03FCADAB46D39856C329E5B4819C8B198BC9BA4AEDC`。CLI 只读核验 17 份样本。继续前核对工作区，接续 D14 地形工具，保持增量选跑与大类全量规则。未发布或推送。

## M278–280 剖切盒和选中反馈

- 基于 aa8d41f8 及未提交变更。M278 在 view_grid.rs 保留先松手后离窗的有效捕获，仍拒绝先离窗后松手。M279 对照旧 Qt 辅助线、尺寸和文字绘制，修复 viewport.rs 的局部选中色。M280 让没有几何体的选区也显示数量，复用 inspector.rs 的中英文计数，去掉 appearance.rs 中重复的色值。未改文档命令、授权、存储结构或几何计算。
- 三次 Windows 增量回放分别 9、11、10 套通过，对应 FM 按既有规则一致。均为 DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。普通窗口分开核对手柄拖动与两击、跨视口右键菜单、颜色设置、辅助对象显隐、保存重开和 M 提示。M279 单独离屏测试图层色与隐藏边。M280 工作台 1193 通过、52 默认忽略，WASM 检查通过，CLI 只读 14 个样本。范围、目录和待验项详见[检查表](desktop-interaction-audit.md)。
- 构建 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M280-20261225-003522/formo_workbench.exe`，SHA-256 `A32EFDB5842321ABE25E9173BE6E405C3C58B0096598D29D5A4C4443979C495C`。本地检查点 `checkpoint/formo-M280-20261225-003522`，归档 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M280-20261225-003522/README.md`。继续时先比较工作区和检查点，保留其他改动。下一项 D13，延续增量选跑。未做大类全量或干净系统验收，未发布。

## M277 贴边阵列键盘与输入法

- 复用数值框与现有阵列命令。数字、后缀和回车同帧时先核对顺序，避免数量中的 x 变为 X 工具快捷键。普通窗口另复现 Windows 输入法接管 x 的情形，限制数值框的输入法请求。引线与尺寸文字仍可使用中文输入法。诊断期间的递归锁问题及复测结果见[检查表](desktop-interaction-audit.md)。
- 最终调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M277-20261225-001220/formo_workbench.exe`，SHA-256 `678EC89B2B1792893192EBEE95CA784E3BC96F9055D121DB75CB30828352EB1E`。工作台 1188 通过，52 默认忽略。WASM 通过。最终开发窗口在 NVIDIA 独显逐键输入 2x 并一次回车，阵列后只封副本，撤销重做、保存和备份对照通过。软件窗口增量八套与 CLI 只读 11 文件另记。未做大类全量回放、发布或推送。

## M275–276 窗口输入和引线

- 复核 `aa8d41f8` 及 M273 暂停期间的改动。按键、长度框和视口共同检查捕获是否中断。失焦前的待定输入不得借新的焦点提交。多行文字的输入法候选缓冲只存在于对话框，应用时仍由原生标注命令提交。没有增加依赖或修改内核、文件协议与 Alpha 范围。
- [交互对照和验证目录](desktop-interaction-audit.md)区分了独显增量 26 套、软件回放失败和复跑、无窗口 1185 项及普通窗口两次实测。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M276-20261224-234649/formo_workbench.exe`，SHA-256 `D1FD6F68F41C968304D1F72725CC36E6BBE1D834726066FD794F7F5CC3E642EF`。未执行功能大类全量回归或发行。

## 交互对照后的补充验证

[检查表](desktop-interaction-audit.md)记录选择、导航、建模工具和 UI 的本轮验证范围。下面的“未编组选择与 M 键”记录描述上一个开发状态。本批已补齐独立散网格的局部编组。下文旧记录中的限制以本节和检查表为准。用户关闭原窗口并允许补测后，使用单个隔离测试窗口，测试结束后退出。

## 普通组内的局部几何与直属子组

- M43 将视口可选子组限制在同一编辑路径的直接成员。锁层导致缺少网格行时，不得据此把散网格识别为完整组。组内 M 加 Ctrl 对混选走同一个不可变几何快照和粘贴阵列事务，不替换 Ctrl+C 的内容。
- M44 在原生工作台的 `GroupMembers` 中用无句柄且无元素的行标识独立容器。成员必须实际存在于同一父路径，网格仍要求句柄。普通配方不能借此重新编排子组。深度检查包括全部祖先。解组前比较原世界位置、方向和未舍入坐标。旋转父组中的尺寸路径和原始成员 ID 经过撤销、重做与重开验证。
- M45 以 `remove_reviewed_members` 校验所选子组和局部网格。底层仍走原工作台删除授权、单修订事件、尺寸及插件引用校验。内核回归拒绝重复 ID、父组冒充子组、普通叶冒充子组、过期修订、尺寸依赖和未授权重做。连续建筑在原组及铺砖面操作后再封组，移除子组与一个散面，核对保留的边、标注、贴图和场地，重开后重新拾取。
- M46 将子组刚性变换与同层局部移动或旋转合为一次工作台事务。`document/member_motion.rs` 核对原父路径、局部向量、世界位移或相同的旋转参数。沿用 `hierarchy::measure` 和 `regroup::measure_branch` 检查后代，`MemberEdit` 保存姿态供历史交换。保留子组和后代身份，不复制网格。父组的世界坐标轴须对齐，含共享或受保护成员时拒绝。普通配方仍不能通过 `EditObjects` 修改子组。

- M47、M48 在不可变剪贴板几何上使用原生旋转放置。每份按同一世界轴和中心从原姿态计算，复用 `Orientation::pivoted`、`place_rows`、`verify_placement` 和局部接合。阵列来源额外保存轴与中心，不能以平移替换旋转。含组件时沿用 `linked_mesh` 核对定义，拒绝过期、副本独立化或更换坐标轴，不接收导入定义和暂存剪切。无新依赖或文件字段。

- M49、M50 仅允许原生手势在普通组内把直属组件实例与局部网格一起编组、解组或改变放置。`Document::check_occurrence` 限量复核同定义的全部路径和原锚点，重用已存网格检查最终姿态。分离 `editable_leaf` 与 `loose` 后，只有无共享定义的散几何参与接合。组件内封组仍被拒绝。直属实例的移除见 M52。
- M51 支持整套叶实例在根级和同一个新普通组之间转移。检查首个实例、完整集合、组内外所有引用、材质图层、世界位置及存储精度。按原顺序移动，原始网格句柄随成员保留。历史操作使用同一份 `Regroup` 计划对称更新 `Document::nested`，无跨父级的剩余实例时才允许转移。未放开普通配方。

- M52 以 `remove_reviewed_member_selection` 收窄组内实例的可移除范围。原 `remove_reviewed_members` 不会接收共享实例。新入口要求逐件确认选区内额外的直属叶实例，重新核对各定义、隐藏锁定状态和引用，首个内嵌实例见 M53，仍禁止让父组为空。定义事件区分成员变化和放置变化，撤销重做复用同一凭据记录并重新检查移除权限。

- M53 将顶层和组内删除的定义转移合并到 `InstanceTransfers`。确认前 `prepare_member_cut` 和实际移除按相同规则找接管成员，确认后才发布剪贴板。若已剪走整套内嵌实例，则粘贴时按定义建立一份新网格并重连实例，阵列改数复用同一历史操作。清空父组、无法转移的引用和锁定路径仍拒绝。

- M54、M55 将原生编组前后的定义归属记录在 `document/regroup/families.rs`。按新顺序确定首个顶层和内嵌成员，共享原网格，保留放置 ID。解组时按实际父级校验姿态。组内跳过同定义成员时只转移顺序确实受到影响的句柄。其他组、图层、引用和受保护曲线照常校验。普通配方没有获得编组组件的权限。
- M56 复用同一套句柄转移，限原生逐件核对的移除，且所有实例都在顶层。首个保留实例接管定义。剪切用 `prepare_root_cut` 先解析同一接管者，取消或失败保留原剪贴板。普通配方、嵌套关联、受保护成员、曲线归属变更、尺寸或插件引用冲突仍拒绝。

- M57 在核对后删除或剪切顶层所有者与含实例的普通组时，按实际存储顺序解析保留者。仅剩组内实例也可接管。检查所有者、子组先后顺序、漏列、锁定、尺寸、插件数据、撤销重做与重开后再编辑。
- M58 仅选直属子组或实例也可核对后删除、剪切。原生入口单独验证当前父组、修订、授权和实例清单，无需添加散面。重做再次检查移除授权。
- M59 将确认清单扩展至子组的后代。剪切按原子树恢复句柄，原位粘贴按存储顺序分配内嵌定义，防止误用尚未写入的后续实例。
- M60 编组、解开一层和混合移动时检查含实例子组的全部后代和关联定义。重排后仍使用首个实际实例保存定义。M61 允许在普通组内只选完整子组或实例 Ctrl+G。禁止跨父组或在组件定义内套组。

- M62 仅选直属子组或叶实例时，M 和 Q 直接绑定完整父路径。没有网格行的手势用 `ChildMotion` 独立核对祖先。常规配方、越界、误选散网格、重复和过期请求不能提交。副本仍走已有几何快照与阵列事务。同一建筑组中只选上部台面，沿 Z 复制 2 米并续排，核对尺寸、引线、材质、场地、历史与后续混选删除。

- M63 用 `stage_cut` 分开处理有保留实例和完整剪走的组件。粘贴时先验证仍然有效的引用和资源，再为整套组件分配新的定义。续排匹配组、独立网格和仍关联的实例。跨项目粘贴验证所有保留者再建立新的本地定义。M63 曾把混合选区中的单件也标为整套，M64 已修正。
- M64 允许把同项目顶层剪走的组件粘入普通组。对目标祖先和局部坐标继续使用 `place_rows` 的精度与权限校验。使用带圆柱的样例时，先创建的面板移除后会改变后续圆柱的编号，内核按预期拒绝。改为先建圆柱再建面板，核对旋转、平移父组中的位置与重开。独立验证带受保护曲线的整套定义及外部项目导入仍限顶层。确认框逐行区分完整组件与仅剪走的单件。中英文指南已同步。
- M65 恢复原生 Shift+R，右键和编辑菜单按当前选择动态显示可重复的操作。工具只重启，封组等写入命令提交成功才进入记录。选区、导航、失败和取消不覆盖记录。更换文档后清空。
- M66 通过工作台已有的命令转换和范围绑定执行 `reverse_faces`。按网格分发面号，单次提交。新测试发现原有命令会把带洞参数墙转换为普通网格，已在 `check_source` 拦截，同样覆盖插件调用。显式开洞网格保留原路径。检查双面材质、洞环首点、尺寸、混合选择失败和共享实例编辑。
- M67 把 solids 插件已有的方向传播移到 `formo_api::MeshTopology`，由桌面和插件共同使用。Qt 的 `core/orient_faces.py` 遇到分叉停止，插件仍拒绝。参考面不变，矛盾方向不提交。核对活动项目、路径和修订，仅查询单个原始网格。使用 M66 的写入、权限与历史，未新增依赖或权限。共享实例用例检查首次编辑后定义增加一条 `formo.topology.v1` 记录，第二件增加指向该定义的 `formo.topology.ref.v1`，身份和摆放不变。
- M68 对照 D11。Qt `400d6bda^:formats/igz.py` 的 `saved_views` 是具名场景数组。原生 `fm_input/display.rs` 的 `views` 仅表示分屏布局，`native/views.rs` 处理主相机和窗格。M68 使用独立的 `scene.named_scenes`，表非空时写 FM 13。旧 Qt 文件的无损校验未放宽。
- M68 新增工作台单步 `EditScene`，普通插件、外部建模入口不能借此写入。沿用图层和截面事务、文件预算与历史检查。删除场景或文件夹时要求单独确认。移除截面同时清理所有场景的引用，撤销时一起恢复。相机切换不清空重做。保留原生侧栏和标签页，原本依赖服务的动画与缩略图仍未接入。
- 第一次窗口回放在保存前后发现正俯视角从约 1.5707964 变成 1.5706 弧度。标准俯视和仰视本身使用独立的上方向，现分别保留正负直角。分屏测试在点标签后、接收工作线程结果前点另一窗格，验证响应返回到原窗格。连续建筑在 1.4 米剖切与外观间切换，复核组、边面、尺寸、贴图、辅助线、文字与场地，验证历史、重开和继续选边。
- M69 对照 `400d6bda^:core/saved_views.py` 的 `groups_by_uid`。场景新增显式隐藏的对象 ID。FM 13 无此字段时保留原标记，FM 14 允许空数组并校验排序、唯一性与引用。切换在原事务里应用变更的对象 ID，按顶层对象与受影响的共享定义通知。新建或更新需要 FM 14。对原工程建议另存。
- M69 重组、删除、接合和成员替换后对最终对象树核对引用。沿用原事务暂存和回滚，成功后给历史与调用端返回同一变更。剪走和重新粘贴不会把原场景引用移到新对象。用含 Oak 材质和尺寸的组件验证只隐藏一个实例、锁层回退和解组。连续建筑场景加入隐藏组，核对撤销重做、两次重开和再次拾取。
- M70 对照 `400d6bda^:views/main_window.py` 的取消隐藏操作，恢复编辑菜单的上次对象隐藏和全部对象隐藏。工作台独立步骤 `UnhideObjects` 复用同一对象显隐事务，清除对象自身标记，保留锁、图层、场景表。上次操作仅查询当前历史中的显式对象隐藏。重开后仍可用 Ctrl+Shift+H 显示组内对象。尚未合并旧版活动网格的边面隐藏命令。

- M70 局部选择回归。工作台曾在隐藏选中面的所属网格时清空可见选区，却把网格 ID 留在隐藏选区。再次显示会选中整件。新增 `native_named_scenes_reveal_does_not_promote_a_hidden_face_to_the_whole_mesh`，先复现再在 `app.rs` 的局部选择失效路径同时清除这类隐藏 ID。确认显示后 Delete 仍不可用。D11f 区分单纯取消隐藏与同时恢复硬边。

- M71 核对 Qt HideCommand 与生产命令。局部隐藏和取消隐藏走有原始句柄的 SetHidden，保留边柔化与贴图。组内完整成员走 SetMemberVisibility，与局部操作合为一批。上次记录按当前路径和唯一解析过滤。三击选中全部几何后曾残留不可见的所属对象，现同时清理局部与对象选区。已隐藏的边不再被下一次隐藏重复收入，隐藏面不参加双击边及三击选面。连续建筑从大纲重新进入仅剩隐藏几何的组，再恢复并拾取。
- M71 单窗口回放与 FM 对照见[检查表](desktop-interaction-audit.md)。另验 API 5 项、solids 2 项、connected_room 1 项、工作区、默认内核、WASM 和窗口示例编译。WASM 保留 set_scene 未使用警告。解析曲线与带参数化洞口的墙仍受编辑限制。场景不独立记录边面隐藏。

- M72 核对 Qt core/saved_views.py、core/style.py 和 scripts/workbench_appearance.py。用分屏回归先复现原生 appearance_set 被拒绝。原显示样式结构移至 formo_api 共用，浏览器目标也编译该纯协议依赖。视图菜单与显示面板在本机应用当前窗格样式，编辑器不请求样式服务。沿用分屏与项目切换的保存路径。命名场景走现有事务，样式和相机送回请求窗格，单独导航不会覆盖建模历史。保留原生默认渲染。拒绝不支持的资产、越界值和格式降级。
- FM 15 同时覆盖无场景的非默认窗格和带样式的命名场景。命名场景新建或更新会写入当前样式。对照读回按原生 f32 数值验证颜色。实际窗口、内核、工作台和离屏结果见[检查表](desktop-interaction-audit.md)。API 5、solids 2、connected_room 1 项通过，工作区、默认内核、窗口示例和 WASM 编译通过，WASM 仍提示 set_scene 未使用。范围仅限本地开发，不改 Alpha 发行范围。

- M73 对照 Qt core/sun.py、views/viewport/_support.py、tests/test_workbench_appearance.py。单发 shadow 先复现独立桌面未支持错误，再接入同一份 SceneStyle。formo_core 共享视口计算，沿用原有雾与阴影着色通道，未增加渲染器或专用日照分析。Windows 从系统读取本地年份，其他原生目标使用 UTC 年份。场地与北向变更会刷新各窗格。雾与阴影沿用 M72 窗格级保存，直接调整不进入建模历史。场景新建更新仍为一笔事务。
- 首次离屏测试使用透明背景，只读到两个面覆盖的 8 万像素。现分别断言普通背景和透明导出，核对投影移动、夜间无阴影、雾覆盖以及关闭后逐字节复原。FM 16 只在保存非默认雾或阴影时使用，禁用仍保留参数。重开验证月日、时分、UTC 偏移、深浅、颜色、以米表示的深度，不接收预先算好的光向量。保留原场地、几何、尺寸、贴图与图层。见[交互检查表](desktop-interaction-audit.md)。

- M74 对照 core/modeling_style.py、core/layers.py、scripts/workbench_appearance.py、scripts/workbench_annotations.py 与 scripts/formo_workbench.py。辅助设置经单条工作台命令写入场景记录。FM 17 表示当前工程或已保存场景含非默认设置。旧文件未更改时仍用原有格式。颜色保留原始选区，关闭辅助线移出推断与拾取，剖切开关决定裁剪体，框开关同时控制手柄。新增或再次启用剖切盒可在对应操作里恢复显示，撤销还原开关和几何。
- M74 增量选测范围、独显窗口回放及离屏证据见[检查表](desktop-interaction-audit.md)。保留完整入口，未做全量回归。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M74-20261223-021713/formo_workbench.exe`，SHA-256 `3F6A9F571D56E2A746BB7F4A233674A8FCA3B614A3F7AF71253064CC87CD6B07`。本地未提交开发构建，未发布。

- M271–273。本地检查点 `checkpoint/formo-M273-20261224-164100`，基线 `53a04019` 加原工作区全部改动与新源码。位置 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/checkpoint-M273-20261224-164100/`。独立调试目录 `M273-20261224-164217`。恢复前先对比暂停期间的分支、暂存和工作区变化，按[接续记录](desktop-interaction-audit.md)从 V1 普通窗口焦点和跨窗格捕获继续。仅选测受影响场景，完成大类再全量。未发布。
- U5c、U5d。旧版 core/pieces.py 的实物拆分不能直接用顶点连通替代。复用 Corners、Components 和方向环，用多面共边的双向匹配判断归属。普通网格按原顺序提取已证明的边面，曲线沿用子集映射。100 块板复现按件重复消耗整图额度，修复后同一额度内通过。跨成员拼接复用 join::component，替换前审阅确切成员。一个事务与历史保存父级和成员变更。D11ao 复用 checked_view 与剖切预览，按比例只替换临时图层样式。未新增依赖，未迁移整套图纸或改动 Alpha 发行范围。
- Windows 开发机，DX12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。零件增量 13 套和全量 194 套通过。272 份 FM 的已比对字段一致。同一开发机 DX12 增量 qa-20261224-164836 通过 brick-size、wall-brick、brick-joints、part-skins。brick-scale 第 19 步把实时相机与文件初始相机对比而失败，仅修正回放取景来源后 qa-20261224-164948 选跑 66 步通过，含自动灰缝、Esc、取消和重开整场景比对。未用这次增量替代 M272 全量。最终内核 763 通过、7 忽略，工作台 1122 通过、51 忽略。CLI 只读检查调试目录 182 份 FM 通过。普通窗口 os-input-20261224-165024 用同一独显和系统键鼠选组，F3 输入 split，点击拆为零件，核对两个成员后点取消。辅助功能树显示两件保留，关闭后文件哈希不变。确认后提交由窗口注入和内核验证。证据范围和待验项见中英文检查表。
- M269–M270。零件清单复用原生 Drawing、面环净面积及 Frame。既有包围盒只测给定方向，用定长三阶对称矩阵的 Jacobi 旋转求主轴，未引入新依赖。零件显隐复用 SetMemberVisibility，拒绝过期范围和锁定层。工作台全库 1119 通过、51 忽略，内核 749 通过、7 忽略。qa-20261224-160108 增量 11 套、qa-20261224-160609 增量 1 套。普通窗口复测中英文命令搜索及显隐。M270-20261224-160718，SHA-256 5E99DE229D930A8F9CE15F8BDB226B26ADB48DCA2B0F40579A334670D20B5DC9。拆分单网格和相接板件仍待迁移，未更新 Alpha 范围。
- M264–M268。U4d、U4g–j。组件替换通过 Document::replace_components 原子转移共享定义和曲线归属。仅替换导致的零实例定义使用 FM31 保存，旧版不能读取，放回最后一个后按场景内容选格式。可从仅有嵌套实例的定义放置和替换顶层。八件内置资源可预览，几何和材质无法无损导入，维持拒绝放置。开发机 DX12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。M266 全量 qa-20261224-153055 通过 189 套及主流程 75 步，266 份 FM 对照一致。M268 增量 qa-20261224-154759 通过 17 套。内核 747 通过、7 忽略，工作台库 1112 通过、51 忽略。M268-20261224-155045 目录的 177 份 FM 经 CLI 只读打开，os-input-20261224-155058 普通窗口检查取消、预览、批量替换及撤销重做，副本哈希不变。仅开发验证。
- M261–M263。U4e、U4f。显式独立化按模型顺序为重名副本编号并随原操作撤销。单击组件卡片即可放置，右键提供放置和选实例，隐藏边面与不可见元素层不生成完整网格缩略图。工作台库 1107 通过、51 忽略。开发机 DX12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。qa-20261224-145553 增量 15 套，唯一预期变化是 Rectangle #2。qa-20261224-150333 增量 13 套，15 份非占位 FM 一致。os-input-20261224-150532 系统控件搜索、单击、Esc、选实例、独立化及撤销后文件哈希不变。M263-20261224-150417，172 份样例经 CLI 只读打开。U4d 仍需处理定义替换及文件兼容，未发布。
- M258–M260。U4a–U4d。开发版组件库按定义选取，复用 Step::Instance 和只读 RenderSelection。6 项 library_native，工作台库共 1101 通过、51 忽略。开发机 DX12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。qa-20261224-144822 增量 13 套，16 份非占位 FM 与对应基准一致。系统控件在 os-input-20261224-145027 验证搜索、选实例、放置取消、过滤和切换语言。M260-20261224-144917 独立调试版 170 份样例通过只读检查。asset-review-20261224-145154 的 8 份内置 IGZ 文档不能直接读取为 FM。后续核对组件替换、无实例保留和内置资源导入。未发布。
- M257。U2s、U2t。普通组内 F2 改名、批量编号与逐项锁定统一走成员属性事务，按 ID 关联名称。内核 280 通过，工作台库 1095 通过、51 忽略。开发机 DX12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。qa-20261224-142800 增量 19 套。模型结构大类全量 qa-20261224-143013 通过 182 套和主流程 75 步，250 份 FM 与前次全量一致，9 份与对应增量一致，曲线归属一致。os-input-20261224-144721 系统控件进入组、解锁、F2 改名、撤销重做并保存，重开只改动首个子件的名称和锁定。M257-20261224-143040 独立调试版 168 份 FM 通过只读打开。未发布。
- M256。U2r。模型结构和图层行可移入已有层或在移入对话框中新建。成员属性统一由 member_property.rs 交换，覆盖尺寸可见性刷新、目标层权限和过期对话框。内核 280 通过，工作台库 1090 通过、51 忽略。DX12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，qa-20261224-141848 增量 19 套，23 份保存场景与既有基准一致。os-input-20261224-142101 系统控件与键盘新建并移入 ROOF，一次撤销，重做保存，重开仅新增图层和首个对象归属发生变化。M256-20261224-142006 独立调试版，CLI 只读打开 167 份样例。结构编辑后续 U2s、U2t。未发布。
- M255。U2q。模型结构行色块和实体信息共用文档材质与默认入口。组内交换实例覆盖，保留共享定义、双面 UV、尺寸和继承。内核 280 通过，工作台库 1086 通过、51 忽略。DX12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，qa-20261224-140914 窗口增量 27 套，32 份场景与既有基准一致。os-input-20261224-141145 系统控件与键盘上色、撤销、重做、恢复默认、保存，scene 完全一致。M255-20261224-141137 独立调试版，CLI 只读打开 166 份样例。未发布。
- M254。U2p。选择同定义实例跨范围统计，按完整路径核对目标，进入副本最多的一个范围。工作台 1081 通过、51 忽略。DX12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，qa-20261224-135705 增量 20 套，19 份可比场景无差异。另用系统控件与键盘从顶层 Panel 进入 Room，状态显示已选 2 个、其他范围 1 个。M254-20261224-140030 独立调试版，CLI 只读打开 165 份样例。未发布。
- M252–253。U2o。已有普通组之间移入、移出和回到根节点。单一工作台事务保持定义、世界位置、图层、材质、尺寸和曲线。禁止清空原组，拒绝受保护或无法保持精度的路径。内核回归 279 项，普通窗口另验快速 Shift+Tab、撤销重做与保存。见[检查表](desktop-interaction-audit.md)。后续检查 U2p 跨组选择实例。
- M247–251。U2k 至 U2n。顶层行锁、隔离、批量显隐及图层标题走现有对象和图层事务，记录恢复来源。M246 结构浏览全量 173 组及 75 步，后续功能增量 23 组和修复后 8 组。普通调试窗口另验系统控件、键盘及保存，见[检查表](desktop-interaction-audit.md)。下一步 U2o 须先解决跨父组引用和世界位置保持。
- M246。U2j。组箭头和整树折叠接入原生大纲，保留局部选区和编辑范围。工作台 1059 通过、51 忽略，增量 12 组。普通调试窗口另验系统控件与键盘，见[检查表](desktop-interaction-audit.md)。
- M245。U2i。按名称或图层查看结构，折叠图层，Shift 连选和 F2 编号跟随树顺序。沿用图层排序，缓存仅保存显示索引。工作台 1057 通过、51 忽略，增量 13 组，见[检查表](desktop-interaction-audit.md)。
- M244。U2h、S3b。结构树按状态、通配符和组合反选过滤，修复边和整件混选时误画整圈。核对内核和复用目录，未发现现成的树字段匹配函数。沿用字符串匹配，含星号和问号时按 Unicode 字符处理，不引入正则依赖。工作台 1053 通过、51 忽略，增量 22 组、另测四项离屏合成，见[检查表](desktop-interaction-audit.md)。
- M243。U2g。恢复大纲同层连选、键盘导航和翻页。工作台 1046 通过、50 忽略。大类全量 170 组和 75 步主流程，247 份 FM，另列显卡读回和取消确认补测，见[检查表](desktop-interaction-audit.md)。基于 53a04019 加本地改动，独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M243-20261224-123229/formo_workbench.exe`，SHA-256 为 `67E771BA88B35B74DD85139ADB772A7DF09D3994346D41DA3199E5D08691F498`。附 156 份 FM。未发布。
- M242。U2f。恢复大纲行的空格、Enter、F2，防止失焦后误隐藏。工作台 1041 通过、50 忽略。15 组增量回放、修复后 8 组补测和普通窗口系统按键见[检查表](desktop-interaction-audit.md)。基于 53a04019 加本地改动，独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M242-20261224-122423/formo_workbench.exe`，SHA-256 为 `75DAFE6020500B176A0065CAF13CF332B228A84079C7D114571840DD031CC32F`。附 155 份 FM。未发布。
- M241。S2c、S3a。修复大纲与视口间隐藏和选择范围，补齐整件框选与局部混选。工作台 1034 通过、50 忽略。17 组增量回放见[检查表](desktop-interaction-audit.md)。基于 53a04019 加本地改动，独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M241-20261224-121703/formo_workbench.exe`，SHA-256 为 `70FDE0949567BC3D82B8BF1C897070A30051AAA2F0AF10E5989EB51F6C7CC744`。附 154 份 FM。未发布。
- M240。S2a、S2b。保留大纲增减时的原始局部选区，阻止仅移动混选中的可见部分。工作台 1025 通过，50 忽略。17 组增量回放与普通窗口锁层输入复测见[检查表](desktop-interaction-audit.md)。基于 53a04019 加本地改动，独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M240-20261224-120133/formo_workbench.exe`，SHA-256 为 `13EDFF76BB0412BB43359C59D623913B88EAEA69C938340637F5C228DE2DC539`。附 152 份 FM。未发布。
- M239。S13a、S20a、S20b。复用视口原始边、选择目标和首个可见面，修正空选 M 误移底板。工作台 1019 通过。17 组窗口增量和角点修正后 9 组复测见[检查表](desktop-interaction-audit.md)。普通版截图受限。基于 53a04019 加本地改动，独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M239-20261224-115008/formo_workbench.exe`，SHA-256 为 `BF8C58A5D9F383F756B2EC758AF4B75B27CD177B4F13C1312053F10D3839D246`。附 151 份 FM。未发布。
- M237、M238。M64g、M64h。复用 FileTree 和现有可逆曲线表，处理顶层与组内共享定义转移、组内较早位置粘贴和单实例封组。内核 737、工作台 1012 通过。增量窗口 19 组、普通版大纲及键盘、截图限制见[检查表](desktop-interaction-audit.md)。基于 53a04019 加本地改动，独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M238-20261224-112854/formo_workbench.exe`，SHA-256 为 `D674462A1F6C14390FF2382A0B81DA8C9B788074BDFAE7BF80EB5F2E71EC29C0`。附 148 份 FM。未发布。
- M236。M64f。仅有顶层同伴时，剪切原件后转移同一网格的整行曲线编号。内核 733、工作台 1012 通过。嵌套曲线首件转移仍受保护。53a04019 加本地改动，独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M236-20261224-111639/formo_workbench.exe`，SHA-256 为 `3DDC86765AA953AD54F2CE1D1223F9CF1246FFB1F0AA54B8B05248FB9B51EAAA`。含 142 份 FM。未发布。
- M235。M64e。修复先封组、后加柱再三击删除组内独立散面时错误拒绝。内核 732、工作台 1012 通过。M234 全量 158 组和主流程、M235 增量 9 组、普通版框选封组及解组见[检查表](desktop-interaction-audit.md)。53a04019 加本地改动，`D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M235-20261224-110944/formo_workbench.exe`，SHA-256 为 `9E1FAC28F7E43E10F8A1A712D5DBEC3D92FD48C49B27CF08E0FA9CCF815FA1AD`，含 140 份 FM。未发布。
- M233、M234。M64c、M64d。整套曲线组件剪切、粘回及嵌套封组。内核 732、工作台 1011 通过，增量窗口和限制见[检查表](desktop-interaction-audit.md)。53a04019 加本地改动，调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M234-20261224-105948/formo_workbench.exe`，SHA-256 为 `0B20AD87D3B0197FB49CCA8A80DC7573AA44B816FD46D005E545D64A182B980B`。未发布。
- M232。M64b。修正粘贴预览及阵列改值的提示优先级。工作台 1010 通过，增量 6 组与普通版鼠标重开见[检查表](desktop-interaction-audit.md)。53a04019 加本地改动，独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M232-20261224-103852/formo_workbench.exe`，SHA-256 为 `7CA5B9201AAA73E38524F08F20B5E9F6A8DFD6CF7EE6FFC65229807FD106C8FE`。未发布。
- M231。M64a。跨项目复制完整曲线组件和含实例的组，按目标文档区分同编号组。工作台 1010、内核 729 通过，增量回放和普通调试版系统输入见[检查表](desktop-interaction-audit.md)。基于 53a04019 和本地改动的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M231-20261224-103349/formo_workbench.exe`，SHA-256 为 `0B2E93834B1B6C8AD3C9DA20A55876025EE4FECD3A087302923BC273CACB704B`。未发布。
- M230。D1n。画线、圆、多边形、辅助圆、偏移与卷尺的底栏读数跟随鼠标。工作台 1008 通过、50 忽略。增量 10 组窗口注入，另用普通版重开 M229 隔离副本，连线和圆的读数符合落盘结果。见[检查表](desktop-interaction-audit.md)。基于 53a04019 和本地改动的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M230-20261224-101549/formo_workbench.exe`，SHA-256 `2844EC1A237E68C81FC4429E00012425435E99FB937D622CEC4288086DF3B1EA`，未发布。
- M228–229。D1m、V2f。底栏按实际矩形和推拉距离显示。切换投影保持选区中心。工作台 1007 通过，增量注入 12 组、普通版系统鼠标回测见[检查表](desktop-interaction-audit.md)。独立调试版 D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M229-20261224-100812/formo_workbench.exe，SHA-256 50C1980D33542BF215E25B2256F6109CB8F0D5551B51A425F82EAD15602D2836。
- M227 大类复测。qa-20261224-094349 全量窗口注入 154 组及主流程 75 步通过，221 份可比 FM 一致。另用普通调试版操作隔离副本，单边 M 接合、撤销重做、双击三击、环绕、右键切投影、R 和 P 连续拉伸及保存通过。两点透视切换时偏移与数值框读数另查。见[检查表](desktop-interaction-audit.md)。
- M227。M28、M32、M64。另一个打开的项目中，复制组件和带实例的组可直接粘贴到普通组，按原定义分配新定义。受保护曲线限制不变。工作台 1005 项、内核 728 项通过，增量窗口回放 12 组，见[检查表](desktop-interaction-audit.md)。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M227-20261224-094343/formo_workbench.exe`，SHA-256 `94B3C5B60FEFAFE5F169D6BD3319D3173534EF100659FD16C4440094B3E54EEC`。CLI 读回 130 份 FM，含 transfer-source、transfer-child。基于 53a04019 和当前本地改动，未发布。
- M226。M46、M50、M60、M62。旋转父组内可移动和旋转散几何及同层完整子件。原始和存储后坐标须同时通过，不能保证精度时拒绝。工作台 1005 项、内核 728 项通过，增量窗口回放 11 组，见[检查表](desktop-interaction-audit.md)。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M226-20261224-093546/formo_workbench.exe`，SHA-256 `150422477B7A94D25D89E0718EE766209E056445C80B67B843779BC6CD54C52A`。CLI 读回 128 份 FM，含 oblique-child。基于 53a04019 和当前本地改动，未发布。
- M225。M6e 至 M6g。混选散边面、组和实例接合后可改距离或转角。M 也支持尺寸和引线。校验原选区、层级、组件放置和接合邻居。工作台 1004 项、内核 728 项通过。增量窗口回放 15 组，扩展标注后 10 组，见[检查表](desktop-interaction-audit.md)。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M225-20261224-092750/formo_workbench.exe`，SHA-256 `19245556B0C04507245EBD34DDE552951A7F1AF2AEB0510AC1DDEF22102211EC`。CLI 读回 127 份 FM，含 weld-group、aid-weld。基于 53a04019 和当前本地改动，未发布。
- M224。M30a、M45、M52、M58。全选散边面、子组和直属实例后可核对并移除当前组。粘贴保留内部层级，按原顺序恢复。缩小窗口时操作按钮保持可见。工作台 1002 项、内核 728 项通过。增量窗口回放 18 组，修正剪贴板排序后复测相关 7 组，见[检查表](desktop-interaction-audit.md)。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M224-20261224-091606/formo_workbench.exe`，SHA-256 `997508ACFDCCBD1FA77CA497BBD4B2390F5A1F82C9F77F35CE0DAA957075EE55`。CLI 读回 125 份 FM，含 mixed-review。基于 53a04019 和当前本地改动，未发布。

- M223。M30。普通嵌套组内全选边面，明确确认后移除当前组并返回父级。唯一子组提前提示，剪切仅保留几何。沿用原有子组移除事务。增量窗口回放 12 组，加入提前提示后复跑 5 组，工作台 999 项和内核 728 项通过。见[检查表](desktop-interaction-audit.md)。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M223-20261224-085912/formo_workbench.exe`，SHA-256 `7306A2BD33BA7A3841A782860AB84D814FB9D084C37102B4FC88EF4A5D97F6A8`。CLI 读回 124 份 FM，含 nested-review。基于 53a04019 和当前本地改动，未发布。

- M221–222。M6g、M7c。混选辅助对象时建组和制作组件只处理几何，整件缩放和翻转保留辅助对象，局部移动或旋转接合后改值仍带上原来的辅助对象。复用既有命令与事务。17 组增量窗口回放、工作台 997 项和内核 727 项通过。见[检查表](desktop-interaction-audit.md)。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M222-20261224-084258/formo_workbench.exe`，SHA-256 `5D1004382DC4675267AB48CD23A85A5C000DFCC9F303B52B67287FE4ADB9D05A`。CLI 读回 123 份 FM，含 guide-group、guide-scale、guide-weld。未发布。
- M220。M6g。多个局部网格同时接合后继续输入距离和角度。重用原始选择、接合检查、事务与 array::transition，核对父路径和每个原主体，拒绝新接触对象。工作台 994 项、内核 727 项通过，增量回放 17 组，详见[检查表](desktop-interaction-audit.md)。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M220-20261224-082716/formo_workbench.exe`，SHA-256 `23C24159A15B64124DC58B9D9A3B53E10A128957412761BFFF44F3F117BCC406`。含 120 份 FM，新增 weld-multi.fm。未发布。
- M219 完成场景导出类后的全量窗口回归 qa-20261224-081146。144 组和主流程 75 步通过。普通版通过 Windows 辅助功能操作导出菜单、格式和取消，未实测坐标手势和系统文件夹选择器。
- M217–219。D11m。场景导出为透明 PNG 序列或无声 Motion JPEG 视频，取消和重开不改变当前相机与历史。两轮增量回放均通过 9 组。独立 PyAV 解码、逐帧时间和跳转通过。上一类 M216 的全量窗口回归通过 143 组和主流程，详见[检查表](desktop-interaction-audit.md)。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M219-20261224-080617/formo_workbench.exe`，SHA-256 `E461016646D62D228849D4B1F688C29492F46E8345FFAF5693A91FDE4D294C28`。含 119 份 FM、Plan 序列与 SceneMovie.mkv。仅调试和 QA 入口，未发布。
- M215–216。M10g。Q 单顶点旋转、折面、平面内转动和弧线碰撞检查。增量窗口回放 18 组、工作台 989 项、内核 726 项通过。见[检查表](desktop-interaction-audit.md)。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M216-20261224-075014/formo_workbench.exe`，SHA-256 `131664F6497CD8A16788CF2F96119455B4B60D4CC08F0F2EB2F3366BB5839E0F`，附 118 份 FM，含 fold-turn 和 turn-flat。未发布。
- M213–214。M1i、M1j。移动局部顶点时允许在原面上分割后连续验证，修复锁轴拖角点被原平面吸回。保留严格移动命令和旋转限制。两批增量窗口回放分别通过 22 和 17 组，工作台 987 项、内核 725 项通过。见[检查表](desktop-interaction-audit.md)。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M214-20261224-073842/formo_workbench.exe`，SHA-256 `525F13734C1C82A0E96FDA8E14EE34203324A7467883B68DD075E119480902E4`，附 116 份 FM，含 fold-box 和 fold-move。未发布。
- M212。V1a。防止同帧失焦又恢复后误移面或误选。两个工作台回归先失败后通过，工作台共 985 项通过、50 项忽略，增量窗口回放 qa-20261224-071829 通过 16 组。详见[检查表](desktop-interaction-audit.md)。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M212-20261224-071918/formo_workbench.exe`，SHA-256 `BABD6F325B719E23D3EAD91176BCC72F4DEA1A6B8F0E83FCF5E345C725B3CBB0`，附 M211 的 113 份 FM 和新增 focus-return.fm，未发布。
- M210–211。V2d、V2e。Z 输入焦距或垂直视场角，Shift 拖动保留视点和目标。工作台 983 项通过、50 项忽略。增量窗口回放 qa-20261224-070943 通过 8 组，另用普通调试窗口输入 35MM、旋转单边、改值、撤销重做和保存，详见[检查表](desktop-interaction-audit.md)。本地独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M211-20261224-070504/formo_workbench.exe`，SHA-256 `5B41AA1DA7218ED44566E30FFABCB08DFFC3D632459E2C2D0CA9B065E0F8670B`，附 113 个 FM，未发布。
- M208–209。M10e、M10f。首次角度跟随预览，Q 空选按下点走可见边面拾取，空选点顶点不猜测目标。关闭组件转摆放，进入后转定义。工作台 978 项通过、50 项忽略。全量窗口回放 qa-20261224-065612 完成 137 组和主流程 75 步。比较了四份旋转示例和两份连续建筑的保存结果，详见[检查表](desktop-interaction-audit.md)。本地独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M209-20261224-065625/formo_workbench.exe`，SHA-256 `78AC176594F4EBD33BA7191F6C43D077E432176A7A9DB52C4074E9ACEBD8F8BC`，附 112 个 FM，未发布。
- M206–207。M1g 和 M1h。M 可从组或实例的加号启动旋转，使用原有 Q 提交、历史和局部坐标。formo_core 只在当前编辑层提供整件包围盒，独立检查缩放资格，不改存储。工作台 972 项、内核 722 项和 connected_room 通过，工作区及 wasm 检查通过，wasm 保留 set_scene 未使用警告。M205 全量与本轮 17 组增量窗口证据见[检查表](desktop-interaction-audit.md)。本地独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M207-20261224-064355/formo_workbench.exe`，SHA-256 `8ECE39C055F8DE3856595C3C363986D93F10372E5A16F777D534BDCCE11F0C10`，附 110 个 FM，未发布。
- M202–205。M1c 至 M1f。选后拖拽可换基点，M 移动和复制接受绝对坐标、相对位移和落点后修正。复用初次拾取、受限路径、确认重排和文档历史，未增加磁盘字段或依赖。工作台 962 项、内核 722 项、formo_api 5 项、connected_room 通过。两侧材质、图层和锚点见 members 的 motion_retype_two_local_frames_keep_paint_anchors_and_atomic_failure。普通窗口定向输入与增量回放见[交互检查表](desktop-interaction-audit.md)。独立开发版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M205-20261224-060249/formo_workbench.exe`，SHA-256 `A2B2F45303EC8451484273C33A0C2F481CA1B383CB810A3ECFF9912D19BD6E5E`。基线 53a04019 加未提交改动，未发布。
- M196–201。M6i 至 M6m。贴边复制后保留副本的边面选区，覆盖两侧接合、退役编号、嵌套组、组件与跨组剪贴板。M200 全量 129 套和主流程通过，M201 增量 1 加 14 套通过。独立窗口 Windows 定向输入另测选择、复制、移动、历史、退出重开、续排及取消删除复核。两次均为 DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。工作台 951、内核 722 通过，CLI 读回 104 份样例。普通窗口使用模拟输入，人工手感与干净机验收待做。详见[检查表](desktop-interaction-audit.md)。本地独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M201-20261224-053016/formo_workbench.exe`，SHA-256 `5B31F4DE483D337B1F39B4353BF1A581FD365BC6F0A9EA03216124819CD70F74`。未发布。
- M192–195。M7b 和 U2d。辅助对象续排保留原件来源和实际新增行。图层改名按行识别双击，原名不误报，实例属性与形状共用一次事件通知。M191 全量 123 套及主流程通过。后续分批增量 19、6、6 套通过。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M195-20261224-044450/formo_workbench.exe`，SHA-256 `1D8F182DD85EF4F4A8AF6A2F19F308FF221E56D5E5FB89F9DD47AE8151178206`。同目录 guide-array.fm、guide-array.png。Win32 消息与工作台回放分列于[检查表](desktop-interaction-audit.md)。未发布。
- M190–191。U2d–e。工作台现有命名框和铅笔入口，formo_api::Step::RenameLayer 通过资源授权，formo_core 单一事务更新内置引用、检查 FM 大小并允许历史反向替换。新名称必须可用，保留 Qt 服务独立实现。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M191-20261224-042714/formo_workbench.exe`，SHA-256 `4F5F28CDB01FB7B060AF5B033BD1D23C825BB530D3DF9CCE10B849A653AF1F73`。未发布。
- M188–189。M6h。追加副本选择与右键建组。M188 复现了右击缩成单选，M189 修复后已重开并进入组内拾取。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M189-20261224-040849/formo_workbench.exe`，SHA-256 `2B1004EEFB97A32062108473FD686B4B54C2B1C087B374B96F8859AD6AE33FA0`。未发布。
- M187。U2c。图层排序、连续选取与本机偏好。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M187-20261224-034845/formo_workbench.exe`，SHA-256 `959883426D3C77A2ECFCF62F2E6FE48B6293CA9561FF5836BD1BB5339A174725`。窗口回放和 Win32 消息测试见[检查表](desktop-interaction-audit.md)。未发布。
- M186。U2b。隔离图层与退出，统一显隐和锁定，保留手动隐藏层。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M186-20261224-034053/formo_workbench.exe`，SHA-256 `CAC9690825E51D8E076092EC302C90308B06F369507A1F8F85289DA9F1152ABF`。未发布。
- M185。U2a。图层连选与切换、成批显隐、锁定、改色和改线型。颜色与透明度分通道写入。验证引用层、锁定回滚、视口拾取与撤销重开。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M185-20261224-033416/formo_workbench.exe`，SHA-256 `6FB9146506BA9C42437D332C688CC5549A837718CA16C8258047DE875E6F71E3`。未发布。
- M184。D11an。原生图层面板按线型和引用图层确认删除。授权、逐字节撤销、增量回放和限制见检查表。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M184-20261224-032155/formo_workbench.exe`，SHA-256 `E8A0FB403370489E89359AA6F453A074111CAF0CE7B1FE4D5DC3573FD01DACC4`。未发布。
- M183。D11am。FM 30 和单间隙文字 LIN，内置中英文轮廓与相位、正反向、遮挡及间隙拾取验证见检查表。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M183-20261224-031034/formo_workbench.exe`，SHA-256 `7419E5BFE7BE60E21532AA540AC405AE56C161B4C77E43D3551D2AB27EAAF00E`。未发布。
- M182。D11am。固定颜色由项目线型定义或内置颜色表持有。先核对引用层，再一次写入。FM 29、Qt 兼容结构、撤销重做、房间与共享实例、视口材质恢复和增量回放详见检查表。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M182-20261224-025725/formo_workbench.exe`，SHA-256 `CBF43A5AA3512D7932B2502121F997681310863DBF675E54A3E037B61D0A5F08`。未发布。
- M181。D11am。原生简单 LIN 读写、图层定义并应用、FM 28 与场景线型显隐。核对图层锁、共边联动、共享缩放与保存重开。按钮布局修正、增量回放及保留限制见检查表。使用 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M181-20261224-024710/formo_workbench.exe`，SHA-256 `42F977769D83FAC32F3F507070B59E5DE30A703FCE1593E9CC53647AC5A62A6C`。早先的 024103 调试构建未包含布局修正和开关。未发布。
- M180。D11am。逐边图层优先，十种内置线型在视口绘制，保留原边拾取与相邻联动。核对默认层的 FM 27 存储、Qt 升级、共享缩放和项目图案。验证与尚未迁移的 LIN 入口见检查表。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M180-20261224-022528/formo_workbench.exe`，SHA-256 `18F58C050E10CF764D1D2DDE60D4276CE90BC3DD512AF0295A4EC8194A97835E`。未发布。
- M179。D11al。核对项目与版本绑定、导出只读、旧版 109 组线和路径保护。导出 PAT 的调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M179-20261224-021147/formo_workbench.exe`，SHA-256 `7105A92E030A7A0F5404BD1AFA58F8CACBD04106F9DC42BEBABB489E0FEF61AD`。测试目录包含 sample.pat、patterns.pat 和 pat-import.fm。未发布。
- M178。D11ak。核对导入、图层引用、回滚、限额、重新编码和剖面拾取。图案随项目保存，FM 26 组合旧缩放及填充选项。保留 Qt 逐字段校验。测试样本和验证层次见检查表。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M178-20261224-020302/formo_workbench.exe`，SHA-256 `32B13BC6D7D1F6DDAD28D7A5CFEFE1DEA20AD5442938764FAA0C134806943838`。未发布。
- M177。D4ag。算式复用原有单位和精度校验，保留复制阵列、重排确认及撤销边界。直接输入与算式回放的几何、位置和原备份相符。独显及软件回退分别记录在检查表。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M177-20261224-014450/formo_workbench.exe`，SHA-256 `AF442FCAF13E73E6BC57DB995CE813E55D35C47FFF22219C8565E2C22A51774A`。未发布。
- M176。D11aj。FM 25 保护显式图案尺寸和木材横切标志。先核对旧版输入的完整编码，升级后重新计算文件上限。选项仅影响显示，连通模型和共享缩放通过。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M176-20261224-013046/formo_workbench.exe`，SHA-256 `812AEB27AE8FADA133BECBD125BE1CB7C173D40D321B152CE1BB641B2D613724`。增量证据见中英文检查表。未发布。
- M175。D11ai。78 个内置键已接入。散点按原始格号定位，拟合按独立截面计算。全量与增量证据见中英文检查表。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M175-20261224-011743/formo_workbench.exe`，SHA-256 `91167482A87D7D42277E2525C00784866F06FA79645E0EFEE6A72EF86DE4E485`。未发布。
- M174。D11ah。规则排线沿用图层事务和剖切坐标。核对周期、孔、相邻图层、滚动选择、重开与引用。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M174-20261224-010039/formo_workbench.exe`，SHA-256 `287E10069990B57255BFEF44004188D8184CDF21F926BBE501FA9D0706D7AD78`。增量回放与离屏证据见中英文检查表。未发布。
- M173。D7d。复核共享叶组件的摆放、世界距离换算、面积与体积、绘图轴、双面材质、尺寸、重开与单事务历史。FM 24 保存独立实例倍率。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M173-20261224-005042/formo_workbench.exe`，SHA-256 `279060B133D5309763E8276997F358AF7F1EB0FF72F44F07C37749D365C275C2`。增量和全量窗口回放详见中英文检查表。未发布。
- M172。M6g。单网格接合后修正移动和旋转。复核组路径、被接合对象恢复、事件与撤销历史分离、原件身份和重开。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M172-20261224-002557/formo_workbench.exe`，SHA-256 `7682C37F168CF75564B91AF61A711D254BF59D09E41780E57DBFE559DD7AF918`。增量窗口回放记录见中英文检查表。未发布。
- M171。M10d。Q 从斜面续转。复核共边两侧角度范围、整段转动、贴图、尺寸、历史和重开。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M171-20261224-001655/formo_workbench.exe`，SHA-256 `1F06B46320131069B6AEBAE04D1431CDD5C93FD4498A5D463303EE1B9D5C7FE2`。九项增量窗口回放记录见中英文检查表。未发布。
- M170。M10c。Q 可绕现有共边折起一侧。对照同网格扫掠、贴图、尺寸、共享实例和编辑控制。仍拒绝需拆分邻面的操作。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M170-20261223-235602/formo_workbench.exe`，SHA-256 `9AF9F117366EDE14554AD9096FA8607790BC0A94B82F42FC695757BCE5C2DD1E`。开发机验证记录见中英文交互检查表。未发布。
- M169。D11ag。旧版 BRICKS 的最后三种多孔砖继续使用图层事务和只读切面。正反向平剖、竖剖和各类灰缝见检查表。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M169-20261223-234130/formo_workbench.exe`，SHA-256 `912236308E88B82C9EBBA875E435E0B1ED2C65F073AD028D2CF8A1ACAAE86EF7`。这是本地开发机调试构建，未发布。
- M168。D11af。沿用原生图层事务，按实际墙厚显示空心和加气砌块。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M168-20261223-233229/formo_workbench.exe`，SHA-256 `2B74C58CE97983F7DB78CD8635E46B95830BBF78B50C7E0A4764A99AF730129D`。开发机 DX12 离屏和窗口回放分列。Alpha 发行范围保持不变。
- M167。D11ae。透空花砌复用图层事务和切面三角形。平面、竖剖和宽面按旧版图案显示，不改变几何。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M167-20261223-231739/formo_workbench.exe`，SHA-256 `AC6C384F3EB6715FF4208B91E6C04F217F585AE4F124DABD9CD2986A36CEC5DF`。开发机 DX12 离屏和窗口回放分别记录，Alpha 发行范围不变。
- M166。V2c。多视图取景覆盖可见、锁定和临时放大的视口，局部边重开后可继续联动移动。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M166-20261223-231039/formo_workbench.exe`，SHA-256 `1B1514EF2DD0358641656F61EF627A795D163011D5C8125F56BB8E5C6730A5FE`。开发机增量回放，无发行操作。
- M165。V2b。视图方块和缩放至选区共用局部几何、标注和辅助对象范围。选区中心的投影在拖动中保持稳定。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M165-20261223-230455/formo_workbench.exe`，SHA-256 `60BC3D1E5DFD48905E96047324FE106EB2712CE32C4E41E6574EED603E822531`。57 份样例均可读取。仅开发机自动化验证。
- M163–M164。D12j、V2a。尺寸或引线单独拖动可改距离，选中标注和辅助对象可取景。右键菜单处理 Esc 后保留选区。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M164-20261223-230123/formo_workbench.exe`，SHA-256 `EAAF967B5EDAF29F24CA78A15CFB549DD8B2D7E5EB332A6AE84938124B741ECC`。中间构建 M164-20261223-225833 未通过菜单回归。Alpha 发行范围不变。
- M162。M6f。混选移动和旋转改值保留原始几何、辅助对象和标注的步序。尺寸重合时保留上次结果，重试成功后一步撤销。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M162-20261223-224547/formo_workbench.exe`，SHA-256 `49CD536FD0E51E869C0A8BBC425C9A2383DC62E13D7E3A26FD94D24A1FCAB933`。仅本地开发验证，Alpha 发行范围不变。
- M161。M6e。移动或旋转多个对象后可直接重输，复查多个局部坐标系、组内外实例、单步历史、尺寸与双面材质。混选计数区分散几何和完整组、组件实例。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M161-20261223-223820/formo_workbench.exe`，SHA-256 `6CAAFCC79AE375CDE2B6F2E902D1205B672A77215BE7BC662AA6BCC99BA11970`。仅本地开发验证，Alpha 发行范围不变。
- M160。M6d。在打开的父组内修改单个子组或组件实例的移动距离与旋转角，核对成员变更、同级实例位置、原组件定义、撤销重做和重开。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M160-20261223-222149/formo_workbench.exe`，SHA-256 `B06987396B5C6EDE274B9CCC703C88989E66875E032D56E90BCC41F31AD2ED8D`。仅本地开发验证，Alpha 发行范围不变。
- M159。M6c。单个对象或局部几何移动、旋转后可连续改值。重用原始拾取和文档事务，保存前后检查共享边、组件尺寸与撤销。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M159-20261223-221218/formo_workbench.exe`，SHA-256 `826EEC7FCBC177E356B654733ABAA5741E03D48C070DCF187C6A05A47E40A198`。只作开发验证，Alpha 发行范围不变。
- M158。M6b。M、Q 复制后可改距离和角度。复用原修订和编辑范围绑定的副本替换，正负号相对首次方向。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M158-20261223-215447/formo_workbench.exe`，SHA-256 `66B58941DFA3A6109305DE9F50EF6709E4A29B46D73E359A7DA518E80AF96251`。仅本地开发验证，Alpha 发行范围不变。
- M157 开发机独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M157-20261223-214102/formo_workbench.exe`。SHA-256 `E2B3710F44847BECEFE703EE823CEA8AB3468D10C0985CA3BB32983E435F185F`。基于 53a04019 和本地改动，无发行操作。编译时发现跟随路径预览类型导出遗漏，已恢复并补跑 follow-arc、follow-panel、follow-bend。增量范围与证据见[检查表](desktop-interaction-audit.md)。
- M157。D11ad。弗莱明式和荷兰式共用丁顺组合，后者在竖剖和宽面均按四皮重复。重开后核对层高，菜单回放滚动至可见行再点选。
- M156。D11ac。同层按截面区域选侧砌、顺砖或英式，另提供固定一砖半和英式十字。独立保留非模数砖的丁砖缝起点。显示沿用剖切和图层事务，无网格写入。
- M155。D11ab。丁砖、侧砌和侧砌丁砖共用 brick_axes、已有墙厚裁剪及灰缝着色。丁砖在平面按砖长排入墙厚，侧砌单排。FM 使用旧版图案键，旧构建不能识别时拒绝打开。
- M154。D11aa。灰缝和砂浆在同一次资源写入中提交。截面三角形沿用 13 字顶点布局，低 24 位仅对无源面的截面传递两种间距，各 12 位。高字节继续保存外层淡化。模型几何不变。自动模式按视口 1∶50 单线显示，图纸比例自动切换未迁移。
- M153。D11z。标准顺砖按闭合截面独立计算长向和排数，共用 terrain 里的凸包。先排砖再按其他剖面裁剪，避免切盒缩短墙体时重排。竖剖复用交叉线着色器，平面复用错缝图案。没有写入网格，也没有增加可拾取对象。
- M152。D11y。图层砖纹尺寸沿用 set_layer_hatch 单事务，界面与内核共用 BrickSize 校验。横竖周期独立，仍在原剖面显示三角形上计算。工作台在图层表达对话框打开时暂停建模快捷键。当前宽度持久化，窄墙排砖单独验收。
- M151。D11x。图层排线偏移沿剖切平面计算，先减偏移再应用图案旋转和比例。沿用 M149 的截面显示三角形与拾取。偏移超限拒绝整个批次，FM 保留有符号毫米值。见 [D11x](desktop-interaction-audit.md)。
- M150。D11w。图层配色和排线颜色沿用资源权限、图层状态事务和 FM 等价校验。显示图取最近一级已分层祖先，保持编辑权限及实例定义不变。切面复用未受光照的顶点通道传递底色。见 [D11w](desktop-interaction-audit.md)。
- M149。D11v。图层属性复用资源写权限和同一批次的图层变更。切面由原始截线确定归属，孔洞仍按同一组轮廓计算。图案不产生可拾取图元。旧文件没有图层设置时保留横纹，未支持的字段仍须通过整份 FM 等价校验。见 [D11v](desktop-interaction-audit.md)。
- M148。D7b、D7c。手柄数值输入复用长度解析和局部包围盒。重输按原始倍率、轴和固定点重走单步 scale 或 scale_exact 的历史修正，不修改共享实例策略。Shift 下单长度随所点轴。见 [D7b 与 D7c](desktop-interaction-audit.md)。
- M147。D17b。接边后继续画线时从新版本重新拾取最后一个端点，鼠标与数值输入都按本段起点核对完整可见路径，复用已有分面和重输事务。关闭整圈仍以首点为准。见 [D17b](desktop-interaction-audit.md)。
- M146。D4f。共享组件内的直线分面可重输。仅记录通过 execute_family_gesture 的分面，校验版本、原实例路径和数量，从分面前的拓扑重算。提交前逐项比较受影响对象和定义，失败时还原原操作。覆盖顶层、嵌套和没有顶层原件的共享定义、尺寸、双面涂装、图层、只读输入和一步历史。见 [D4f](desktop-interaction-audit.md)。
- M145。D4af。L 沿已有柔化接缝描线。工作台核对可编辑范围、端点和整段遮挡，内核在原局部坐标验证连续共线边，复用 StyleEdges 和圆面推拉。圆柱首次单独恢复竖缝时，按两条圆周和竖缝顺序转入显式圆面拉伸，记录边和点的映射，保留材质、图层、尺寸和原曲线编号。含硬缝的圆柱使用 formo.mesh.v1 值 11。接回的圆盘初拉仍为全柔化，继续拉伸沿用各接缝状态。未开放独立 cylinder 图元或不完整区间。见 [D4af](desktop-interaction-audit.md)。
- M144。D4f。L 分面与重输共用 formo_core 中的端点捕捉、邻接和有向边校验。在当前相机上用分面前的拾取数据检查整段可见性。只在原路径和原起点重算，失败时恢复原操作，成功时提交一次更新。检查尺寸锚点的真实边端点、路径、正反面材质和图层。面内悬空线仍由原保护拒绝。见 [D4f](desktop-interaction-audit.md)。
- M143。D4f。保留接入已有网格时闭合前的有序路径及原观察方向。重输时重用 redraw、Linework、ClosePath 和原成员放置校验。只在同一历史记录、同一父路径和同一对象更新，拒绝时恢复原图与尺寸。新增测试和回放见 [D4f](desktop-interaction-audit.md)。
- M142。D11u。工具栏、菜单和视口复用原生剖切盒操作，停用保留边框设置，显式编辑仍可调手柄。视口提示绑定会话、视口、修订和盒子，拖出松开不触发底层模型，已打开的菜单优先。验证记录见 [D11u](desktop-interaction-audit.md)。
- M141。D11t。原生建模辅助设置复用现有文档、场景、样式和单次编辑。全局关闭填充时不生成封盖，保持原切线、剖切体及持久记录。局部色优先，清空后继承当前样式。检查 Qt 场景源值有限且在 0 至 1 之间再转换，严格拒绝其余不支持数据。命名场景测试验证历史、重开及无效源色。输入回放与独立构建见 [D11t](desktop-interaction-audit.md)。逐层图案缺少图层数据，仍属限制。
- M140。D11s。单项与组合编辑共用 edit_section 路由，旧请求和 FM 省略两项覆盖值。旧原生读取器的 cuts::Section 拒绝未知字段。检查网格、孔洞和填充坐标隔离，验证预览、非法输入、单事件、撤销重做及重开。界面与合成证据见 [D11s](desktop-interaction-audit.md)。文件存储米和 RGB8。默认线距依旧以屏幕像素计，主动指定线距才使用模型平面。密集到无法分辨的条纹逐步淡出。没有修改 Alpha 发行范围。
- M139。D11r。核对 6974d902 的 tools/select.py、views/outliner.py 与原生 viewport.rs → view_grid.rs → modeling_tools.rs、actions.rs、annotations.rs。保留同一份会话和历史，复用 SectionEdit、剖面框投影和原模型边拾取。框线不会扩大到模型组选择。锁定视图不提供对齐。筛选大纲按名称和符号匹配。只有获得焦点的行接管空格、Enter、F2。剖面名称和符号作为一次编辑提交。重开撤销验证与窗口记录见 [D11r](desktop-interaction-audit.md)。工作区、独立构建、回放构建、wasm 检查通过，wasm 保留 set_scene 未使用提示。API 5、实体插件 2、connected_room 1 通过。开发版不改变 Alpha 范围。
- M138。D11q。首击、拖放和二次点取使用同一手势，绑定文档会话、修订、盒面和窗格，失焦或切换窗格取消。距离和侧栏坐标实时变化。手柄点击不跳动，输入距离跟随当前方向。临时图使用原始拾取，提交复用单步 EditSection。qa-20261223-165243 增量 10 组通过，新增双向箭头后 qa-20261223-165451 单测 box-motion。工作台 861 通过、50 忽略，内核 672 通过、7 忽略，API 5、connected_room 1 通过。工作区、默认内核、WASM 检查通过，WASM 保留 set_scene 未用警告。实体插件 2 项通过。独立调试目录 M138-20261223-165426，当前 CLI 复读 23 份 FM 通过。剖面框选择与右键操作另见 D11r。
- M137。D11o、D11p。旧版 318a8ed0 的剖面框直接操控已接到 M、Q。临时裁剪保留原始吸附和文档，执行时按会话、版本、空选和模型顶层复核。剖面旋转保留身份、填充和场景关联。窗口截图暴露闭合框线投影的退化接头，逐边绘制后七角度验证通过。qa-20261223-163918 增量 12 组和两份连续建筑复读通过。内核 672 通过、7 忽略，工作台 852 通过、50 忽略，API 5、实体插件 2、connected_room 1 通过。工作区、默认内核和 WASM 检查通过，WASM 保留 set_scene 未用警告。M137-20261223-164110 是独立调试目录，CLI 成功复读 21 份 FM。尚待剖切盒实时跟随、普通鼠标和干净机器验收。
- M136。原生窗口截图复现 M 的示例值与光标读数不符。viewport_rotation 的 linked_delta 共用轴锁和原始拾取，tool_values 使用当前文档精度，整件与分界移动沿用落点公式。状态读数只作为输入提示。工作区、connected_room、WASM 与 8 组增量回放通过。WASM 保留 set_scene 未用警告。M136-20261223-161738 是独立调试目录，沿用 M135 的 17 份样例，另有 mixed-preview 的开始和完成文件及两张窗口截图。19 份 FM 均由当前 CLI 复读。内核无变更。
- M135。D8k。旧测试用独立截面，未证明闭合路径重投影共边的安全。新开口折线复用原扫掠构造，按原顶点接回第一圈，保留原始和存储坐标做整网格接触检查，保护固定邻面、原边方向、面引用、双面材质、尺寸和图层。覆盖正反直角、浅转角、折回穿过邻面与 0.05mm 间隙、预选和手动、进组及取消。检查表列出窗口回归结果。工作区、默认内核、API、solids、connected_room 和 WASM 通过，WASM 保留 set_scene 未用警告。独立开发构建 M135-20261223-160644，当前 CLI 可读同目录 17 份样例。不变更发行范围。
- M134。D8h。用分割正方形复现 follow_profile。共享直线路径检查置于 topology/edit/follow，预览与写入同用，原有局部推拉负责扫掠、接触、保留控制点和存储后复核。预览排除未参与扫掠的邻面。工作台覆盖进组、预选和手动跟随。内核覆盖正反路径、任一分区、倾斜平面、双面材质、尺寸、分裂引用、过期句柄、错位、折角、锁层和隐藏。回放记录见检查表。通过工作区、默认内核、API、solids、connected_room 和 WASM 检查，WASM 保留 set_scene 未用警告。M134-20261223-155916 内 15 份样例均可用当前 CLI 读取，圆周局部操作等 3 份复用 M133 样例。无发行变更。
- M133。D8j。对照 318a8ed0 的 tests/test_followme_revolution.py 和 core/sweep.py。原生从空白画截面时在两个弦内交点处失败。topology/join/crossing/phase 先分割并接通直径，document/follow_path 与提交复用 turn。跟随时合并原弦，显式注销 2 个交点、2 个被路径顶点替代的端点、3 段分界和 2 个半面。仅截面转向最近路径顶点。测试覆盖 ±7.5°、±33°、97.5°、经过顶点的 30°、−45°、120°、擦边、正反路径、尺寸与旧引用、材质不一致、锁层、损坏输入、Esc 及历史。工作台、内核和窗口证据见交互检查表。另通过工作区、默认内核、API、solids、connected_room 和 WASM 检查，WASM 保留 set_scene 未用警告。独立调试目录 M133-20261223-154911。无发行变更。
- M132。S30。M131 原始解组样本在旧 CLI 和工作台拒绝推拉。本轮 edit_topology 的 pull_face 预览可用，紧凑轮廓的 extrude 仍拒绝，原文件不变。核对提示、斜面世界轴、局部推拉、普通组、共享定义保护、材质、图层、拓扑历史、FM。circle_wire_reunion 在水平和斜面测试双向首次、续拉和缩回，核对两面材质、尺寸和边点引用。锁层、过期选择、侧面、穿过底面、错误版本、半径、高度或柔化标记均拒绝。circle_turn_rejoin_pull 覆盖 17 段组内和 24 段顶层。21 组增量窗口回放见检查表。
- M131。S29。复核根对象和组内解组、原位曲线身份、拓扑历史、尺寸、材质、图层和存储。circle_wire_reunion 用反序的 12 条边和跨直径尺寸，证明接回后顶点与边绑定不变，移走过的原面引用仍失效，材质不一致拒绝且不产生事件。circle_turn_rejoin 验证顶层、组内及重开复制。受影响窗口回放 18 组见检查表。接回圆面无法继续推拉另记 S30。
- M130。D8i 和 S28。318a8ed0 tests/test_followme_revolution.py 的无盘路径。复查局部移除授权和成对封组、曲线编号、历史映射、合并、可见圆心、W 与 FM 重开。补测发现独立圆线的物体材质无面可承接，若与来件材质不同现拒绝，保证无事件且文件不变。见 circle_wire_erasure、circle_turn_wire 及检查表 M130 的 18 组增量。偏转与解组接回原圆另列。
- M129。D8g。旧 318a8ed0 的 tools/circle.py、core/edits.py 添加圆周和圆面。旧旋转测试不含路径圆面。依 FORMO 共边要求，把相交直径作为真实分割边。审查 new_leaf 两个调用范围、crossing.rs、lineage.rs、显式网格和 FM、follow_path.rs、follow_me.rs 及回放。原半径相差 1 cm 的同心圆可能留下交叠，本次拒绝。仅接受可证明对齐的完整直径。将自动分开的两个半圆作为一次 W 的截面，界面明确提示，拒绝不同面属性。核对顶点尺寸、面后继和边引用、颜色、共享实例、进组与组外、反向和异段数、撤销及损坏文件。D8i 无圆面的闭合圆线及 D8h 一般附着仍待迁移。
- 基于 53a04019 与本地改动。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M129-20261223-145139/formo_workbench.exe`，SHA-256 `2F17A92963149314BB064EE11C563607B6D3AD924F5110262E8F26BE6757ED66`。未发布，未调整 Alpha 范围。
- M128。D8f。检查 document/loose.rs、member_join.rs、removal.rs、dimensions.rs、topology/join/equator.rs、lineage.rs、FM 读写和工作台 W 事件。旧 318a8ed0 的 core/sweep.py 只柔化关联两个新面的边。tests/test_followme_revolution.py 的全柔化场景只有路径边。保留路径圆面时赤道有三个使用，仍可见。尺寸仅允许按原发生路径和完整顶点映射迁移，存储坐标变化、保护属性和冲突引用仍拒绝。两种创建顺序、正反材质、锁层、共享实例和损坏文件见 equator_join。相交圆的交互绘制与预置两圆分开验收。
- 基于 53a04019 和本地修改，独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M128-20261223-143744/formo_workbench.exe`，SHA-256 `CC1744E2922FCCA414E93547A2810B3F19B424EFF03748A073E9A6E8F9B456C9`。未发布，未调整 Alpha 范围。
- M127。D8e、S1b。核对径向来源、单实例限制、原截面环、锁层及双面材质保护。球体仅生成一侧截面的旋转，180 度时使用另一侧原始顶点。圆环须以真实半径避开轴线。平滑边仍保留原圆编号和方向。新增显式网格扩展 3，区分开放弧段和原始闭合圆，核对 FM 读写、共享实例、整件复制、拓扑历史和版本回退拒绝。工作台 W 按下确认后消费本次松开，切换工具清连击计数。与赤道重合的路径仍会在提交时被拒绝，后续见 D8f。
- 基于 53a04019 与本地修改，独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M127-20261223-142039/formo_workbench.exe`，SHA-256 `9584DB8A8BEFFFED9B4E594C5E09A4F77760808C23068A3DE18635698D645882`。未发布，未调整 Alpha 范围。
- M126。D8d。沿用工作台 W 的选区、路径观测、悬停和提交入口。仅在原圆边或圆柱端圈完整且截面平面通过轴线时传递 Revolve。正多边形继续走 FollowPath。显式旋转命令复查原句柄、光滑圆路径采样顺序、等角间隔、轴线及截面平面。复查 formo_api/topology、native/commands、document/loose、document/follow_path、topology/lineage 和 edit/follow。共轴边和原面记为移除，跨轴只裁剪能逐段证明镜像的无洞直边面。丢失尺寸端点、单点捏合、非对称截面均不提交。圆作为截面尚未开放。
- 基于 53a04019 与本地修改，独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M126-20261223-140838/formo_workbench.exe`，SHA-256 `D6B42E5A26FBD6E7970EA1035DFE5FA7F6316FD5A1801FD838AEA0388EE82F33`。未发布，未调整 Alpha 范围。
- M124 至 M125。D8c 预选路径后的弧边面原先没有预览。按原始编辑范围读取曲线表，预览与提交复用 follow，逐站按原顺序建立有向弧段和编号。复查 document/follow_path、native/commands、topology/lineage、edit/follow、geometry/stroke。闭路没有端盖，折点也没有平行的前后截面，因此从弧的两侧逐段核对端面或完整四边形带、对应弧段、轨迹方向及内部顶点的邻接。只计有面使用的边，允许相接后未被使用的直线路段。柔化限通过法向检查的非弧边。旧版可能拒绝打开该类结果。
- 见 [D8c](desktop-interaction-audit.md)。基于 53a04019 与本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M125-20261223-135603/formo_workbench.exe`，SHA-256 `AC1E67C36D49606374694208CC20B00B3C4F13CB225675323BC895A3BAC29B12`。未发布，未改变 Alpha 范围。
- M122 至 M123。初测跨界弧局部操作，提取单面误报必须选全弧，删除单面后只剩一侧的弧段被误认为推拉侧壁，删除整弧只允许一对面。现在按原有面与边的对应关系检查实际提取区间，只接受随选中面保留的一段连续边界。共点处检查完整邻接，提取后允许缺口的前提是剩余各扇区相连、共面、方向一致，起止边界唯一。删整弧沿同一条有序路径按原面配对分别合并，检查两侧材质，保留直分界和仍在使用的共点。解组只恢复精确重合的有向边界，并复查旧面及新面是否各用一次。复查 batch/topology、topology/lineage、join、subset、edit/span、geometry/stroke、document/curve_ids 及顶层、组内请求。未改动撤销栈、删除权限或 FM 格式。
- 见 [D4ad 和 D4ae](desktop-interaction-audit.md)。开发版基于 53a04019 与本地修改，`D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M123-20261223-133731/formo_workbench.exe`，SHA-256 `2AE2843ADA3C8DA9648DE555A4E5CE47EB1CB1886E5844FF1448A562DDC4345E`。未发布，未调整 Alpha 范围。
- M120 至 M121。核对两点弧、直线及连续房间的生产输入。初始测试在共面直分界处提示只能落在单个可见面。viewport_arc 现在沿用逐弦可见性，重输段数按最后一个曲线编号找回全部子面。topology/join、intersections、edit/span 在原始邻接上规划不重复的支承分区，检测完整共面环、方向和所有邻边，再将每条子路径送入原分割操作。旧直边保持严格共线，弦内交点在精确位置和 FM 位置都要检查。仅允许新弦在交点处出现小于 0.5 微米且不超过邻段长度十万分之一的偏差。geometry/stroke 和 pull/curves 重验两侧使用及完整接点，原台阶支承检查保留。复核了带洞、遮挡、折面、缺面、逆序、属性和尺寸，旧读取器可能拒绝新拓扑。
- 从空白复现普通 L 画线直接穿过面。改为首点暂存可选边界，第二点验证可见路径，沿用 cut_request、BoundaryPair 和 CutAcross。保留自由线的推断、锁轴与 Ctrl 模式。数值终点自行核对边界。首次工作台回归发现屏幕范围判断误伤两个原有指针用例，限定为数值终点后重跑通过。见 [D4ac 和 D17b](desktop-interaction-audit.md)。开发版基于 53a04019 加本地修改，独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M121-20261223-132514/formo_workbench.exe`，SHA-256 `5F4B0D10C05B46E1ACC4331B3E61D24A6CFEF6CCF49E17AEB88DAE50222E5992`。未发布，Alpha 范围不变。
- M118 至 M119。先复现共用弧一侧抬起后另一侧不能选中。原 terrace 假定每个邻面只能出现一次。现在把同一邻面沿环连续的接触段作为一条共用边界，环首尾可以落在边界中间。逐段验证对向边、底部使用、上下侧壁和各接点的完整邻接。分离区间、支承不一致、端点错位均不接受。复用原扫掠、精度验证及按立柱分段的推拉路径。普通直边轮廓仍使用原编辑范围。
- 曲线在高低互换后按原有边的后继保留编号。等高时保留静止弧，移动边指向合并后同一条边，消失顶点不能带走尺寸。退回或重新升高时只给新增整弧分配编号。四向接点必须有对应的中间台阶，缺失或部分配对拒绝。复查了 topology/lineage、opening、pull、document/curve_ids、geometry/stroke、viewport_arc 和 FM 重读。改段数时，两片临时分区合起来作为可见支承，原始面和完整遮挡仍需验证。详见 [D4ab](desktop-interaction-audit.md)。
- 本地 53a04019 加工作区改动，独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M119-20261223-130354/formo_workbench.exe`，SHA-256 `B8D73A33778F078ADCABB3DDAE87DB108D9B61CAB84E2026E4987ED3C05E0BD8`。开发机注入输入，未发布，未扩大 Alpha。
- M116 至 M117。复查 topology/pull、lineage、opening、geometry/stroke、edit/bevel、工作台编辑控制和 FM 读取。自由面有洞时，原先仅凭外环验证弧线，重开后也不能恢复穿孔的底面。现以原有向边追踪每一圈侧壁。开洞逐段匹配反向底环，保留内面时额外验证每段都由同一完整单环面占用。检查支承平面、高度与环匹配的一致性，底环不可重用或漏配。首次提交和重开后均验证完整弧链、段序和编号。
- 工作台回归暴露直边双窗墙出现额外的推拉控制。改为只在完整弧链验证路径识别带洞底面，存储后也只对本次顶面验证该能力。普通窗口轮廓仍受 opening 控制。保留原 opening_pick_matches_the_visible_skin_and_the_selected_hole 断言。M117 内圈弧仅验证 copied_wire、局部推拉、存储网格恢复、历史与缺段拒绝。未声称已有任意内圈倒圆角手势。见 [D4aa](desktop-interaction-audit.md)。
- 本地 53a04019 加工作区改动，独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M117-20261223-124209/formo_workbench.exe`，SHA-256 `91AC6A16D1DDFBAC23ACDD85129DBC85A0D4BE1FE0D26970433A157FD8CAF20F`。开发机增量回放，未发布，不扩大 Alpha。
- M114 至 M115。L 接已有弦段中点的输入原先报接触冲突，分支接已有顶点也会被判定为弧损坏。复查 topology/join、geometry/stroke、lineage、linked、document/loose、member_join、原生工作台复制与阵列及 FM 显式网格读取。拆边后按原方向排回曲线段，保留每条后继边的引用与属性。按面实际使用的边核对侧壁，独立支线不计作推拉侧壁。仍要求曲线有序、连续、不折回且不重复经过同一点。
- 仅对交互直线的端点识别非精确共线的存储中点。按原弦段重算中点，要求与文件坐标相同，位移小于 0.5 微米且不超过半段长的十万分之一。用 linked::validate_shell 检查存储前后和完整位移。支线覆盖已标记区间、经过面内、过近或无法验证时不放行。非中点不扩大吸附公差。旧网格读取器可能拒绝弧段内部有分支的文件。详见 [D4z](desktop-interaction-audit.md)。
- 本地 53a04019 加工作区改动，独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M115-20261223-122403/formo_workbench.exe`，SHA-256 `BA39F5881B076CFA110FF4209CA2CCDE570494B766E736CB6B0DB6557BF1CC56`。仅开发机验证，未发布，不扩大 Alpha。
- M113。原有顺序编号使三种旧文件操作被拒绝。先加强测试，要求共用弧删除、弧单独封组及混合封组都保持后续弧的原编号。沿用相同编号器比较变更后的定义、原槽位及提取结果，不需要新编号表时保留旧格式。原有保护层、过期确认、部分链及不允许丢失的引用继续拦截。详见 [D4y](desktop-interaction-audit.md)。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M113-20261223-120843/formo_workbench.exe`，SHA-256 `D2E41F483130383643A7CCE49B682E547DCFDCE1D4A2260336F0579DD675F2CE`。
- M111 至 M112。两条已有独立弧由 L、A 或 M 在端点接通时，原本会拒绝合并。用 topology/join 检查完整标记链，loose 和 member_join 在同一个 Patch 中提交实际来源和目标。测试发现重开后移动独立弧会被误判为部分修改，封组第一条弧又会给它分配新编号。沿用整链的移动验证，按同一次取子集和移除的实际边映射转移编号。仍被原面使用的边保留原号。
- FM 23 限本地开发版，兼容性见 [API](formo-api.md) 和 [D4w、D4x](desktop-interaction-audit.md)。首个需要保留跨网格编号的操作用原输出顺序固定已有编号，撤销可还原原格式。后续只在历史中交换有变化的行。定义归属或曲线数量变化时复核全表和文件大小，单纯移动不重建编号。显式表只用于原生文档，原有单一事务、尺寸、插件引用、锁定和文件验证继续生效。尚未覆盖全部嵌套共享定义换主和带孔曲面。
- 基于 53a04019 加工作区改动的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M112-20261223-120144/formo_workbench.exe`，SHA-256 `91ABFD7C6C3C3877AF52BB964880D03565C3482D91A39BA7AE19A4A02C0A055F`。未发布，Alpha 范围不变。
- M110。进组裁圆角的首次输入回归保留了 18 条边，应为 16 条。移除工作台对普通组的拦截后又复现内核拒绝所有带路径的句柄。改为按独立成员的原始句柄核对，保留共享定义、派生副本与失效修订保护。重用可见支承、原有裁切、保存精度、材质映射和撤销，不改几何算法。重输只替换上次圆角。
- 组内连续圆角的窗口回放定位到另一个问题，Ctrl+S 在写入前切换到空路径，丢失选择和工具。原生文件写入按完整文档和当前修订进行，不需要更改编辑权限或会话范围。改正 Workbench::save，保留服务端旧路径。复查 api::native_download、Projects::save、保存目标和过期写入检查。共享组件仍不能裁圆角，组内保存不扩大插件授权。见[检查表 D4v 和 S27](desktop-interaction-audit.md)。
- 基于 53a04019 加工作区改动的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M110-20261223-113514/formo_workbench.exe`，SHA-256 `2EB1096A08EAF3F14615B529E3A0A379B75F2763DEBBC2728544F6DF987FF7C6`。仅开发机试用，未发布，未扩大 Alpha。
- M108 至 M109。最初进组接弧被忽略，跨线桥接后重输会丢失先前合并记录，直线接到现有弧时还可能随建立顺序改变结果。核对 native/scope、document/loose、member_join、redraw、topology/join 和根级及成员级阵列入口。按实际支承或静止弧确定保留成员，只消耗本次已验证的接触对。重输须保持端点、所属对象和已移除集合，变更事件不重复移除。组内副本合并掉来源后仅允许从首次复制的历史经核对重排。工具栏数值入口复用直线重输的位移精度检查。见[检查表 D4s 至 D4u](desktop-interaction-audit.md)。
- 基于 53a04019 加工作区改动的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M109-20261223-112416/formo_workbench.exe`，SHA-256 `F04FC1868B0E3AE2A9625400A55C673C36825B257FF674217C75618E9033F8F6`。未发布，Alpha 范围不变。
- M107 复现普通组内复制弧被误判为破坏解析曲线、删除报告修订冲突、解组拒绝原弧接缝、P 无可拾取面。复用 topology/lineage 的完整弧链过滤，topology/join 每次按新图更新编号和受保护段，复制直边不带弧标记。按 batch/member、batch/definition 的实际编辑范围检查独立成员，viewport_native 仅开放独立成员的可见可写面。document/member_join 精确匹配静止成员的弧，document 核对幸存编号，native 将解组后的选择映射到同一父组的存留对象。操作沿用一次提交与单一历史。部分弧、共享定义和无法证明的接触仍受保护。两条窗口回放和斜面、负向推拉等补测见[检查表 D4q、D4r](desktop-interaction-audit.md)。
- 基于 53a04019 加工作区改动的独立调试构建 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M107-20261223-110001/formo_workbench.exe`，SHA-256 `E0F3C0380422FE42297DD679BC453249D81DA2C73AEFA52646DF65C8AD2D0C2C`。仅用于开发机试用，未发布，未扩大 Alpha 范围。
- M105 复现选择八段完整弧后复制仍要求保留其邻面，以及局部复制端点相接被拒。batch/topology 复用 subset 的原边、隐式面边界及属性压缩。topology/lineage 将完整弧链映射到副本的连续编号，以该定义的创建记录校验 FM，不向新定义继承原件引用。旧实例、原件的尺寸和历史仍属于原件。document/loose 仅允许未发布的显式副本在接触时取得新编号，保留按原区间求交和存储精度复核。端点相接可共点，拒绝将弧拆段、合并重叠弧段或绕过层锁。无新命令和依赖。
- M106 复现含弧分区无法删除和封组，以及原地解组因弧重叠被拒。topology/subset 对同一对共面外环一次去掉完整连续分界，在原有边、点和面压缩中保留合面关系，逐段检查材质和属性。geometry/stroke 保留删面后没有面使用的整段线框。document 和 topology/lineage 分别防止其他定义和同一定义中幸存弧被改号。原地解组核对有向段、映射、编号、两个端点和材质，复用原件及整条静止弧。document/loose、regroup、model/mod 与工作台 native 同步已吸收成员和存留对象，确保取消、撤销、重做、重开及继续推拉。对不完整弧链、无法精确匹配的接缝、组内及共享定义局部移除仍拒绝。删除验证只对新建测试文档使用复核入口，不涉及用户文件。
- M106 补测复现两处编号问题。封组线框中最后一条弧时误报冲突。将完整对象和弧面一起封组时，后续无关曲线从 1073741826 变为 1073741828。document.rs 先按实际定义顺序计入新曲线，再排除新增和消失的定义，核对每个幸存编号。安全提取通过，可能使无关曲线改号的编组整体回滚。见 arc_subset_group_last_wire 和 arc_subset_group_mixed_whole。全量窗口回归和修正后的八组增量复测见[检查表 D4o、D4p](desktop-interaction-audit.md)。
- M106 基于 53a04019 和工作区改动的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M106-20261223-104439/formo_workbench.exe`，SHA-256 `20635D97DB84C64A4D4FD8C939FAFDCC5D54B0967700F3868AA145985B335B1C`。仅供本机开发试用，未发布，Alpha 范围不变。
- M104 修复未编组弧分面点 P 时无法拾取。topology/pull/curves.rs 按有向使用、完整弧链和底边对应关系恢复侧壁，geometry/stroke.rs 在写入与读取时复查。topology/lineage.rs 在原句柄校验后执行既有局部推拉，新增顶弧独立编号并保留原始底边。batch/topology 使用同一接缝恢复探测轴，viewport_native 限制组和组件入口。修改前复现高亮面提示，修改后验证弧两侧、上下两个方向、重开、斜面反向作弧、双面材质、图层、尺寸、越过底面拒绝和回滚。首个向下推拉回放重开后从上面点到了遮挡的底面，现从底视图拾取。M104 限单外环、有自由边的完整弧链和可验证的顶面。旧版会拒绝带侧壁的弧链。
- M104 基于 53a04019 和本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M104-20261223-101656/formo_workbench.exe`，SHA-256 `C202080FB9CC03FBDFC9B71D72A95AD3AD534D5D815C37F7031C6F13B7F10D3B`。开发工作区构建，未发布，Alpha 范围不变。
- M103 同一混合网格第三次裁角曾因两条曲线编号上限失败。geometry/stroke、topology/join 与 lineage 共用带溢出检查的编号分配。fm_input 解析一次，保留原编号，fm 导出沿用前两号，额外编号跳过已占用区间。曾复现按导出顺序分配会在封组后改变其他定义的编号，已改为读取时为已有曲线的定义保留额外区间，并复核 regroup、slots、assembly、撤销、重开和共享实例。沿弧分面推拉仍待验证。增量窗口和离线证据见交互检查表 M103。
- M103 基于 53a04019 和本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M103-20261223-100032/formo_workbench.exe`，SHA-256 `A2839E44E4B31CDF70BC7AF9A87AC20BB6AC23B488F4F326B5104121D4409310`。仅限本地开发，未发布，Alpha 范围不变。
- M102 旧版 400d6bda^ 的 tests/test_arc_rounds_corners.py 明确要求在已有圆角处再画大弧后保留原弧。document/arc_hint.rs 按有序弧链、面外环邻接和两条直线求交恢复角点，viewport_arc.rs 在首击后缓存于当前拾取快照，modeling_tools.rs 复用可见面分割和单次修订。arc-enlarge 窗口回放和保存文件核对见[检查表 D4l](desktop-interaction-audit.md)。后续 D4n 首先核对 fm_input::wire_slots、fm.rs 的曲线号分配、document/regroup.rs 的 rim_order 以及 topology/lineage.rs 的引用保护。不能通过移除曲线标记绕过推拉的普通边检查。
- M102 基于 53a04019 和本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M102-20261223-094617/formo_workbench.exe`，SHA-256 `80BA2089D6AB07B377FAE484DADF2578C2F60E1F86AD6DDC12AEF8950D26CD80`。本机验证，未发布，未变更 Alpha 范围。
- M101 从洋红色等距点进入圆角。viewport_arc.rs 检查可编辑对象、快照、双击间隔与像素距离。native/commands.rs 绑定拾取句柄，topology/edit/bevel.rs 从原始两边推导相切点、圆心与分段。沿用倒角的邻接、包围范围与重建检查。lineage.rs 保持未改动的曲线编号，geometry/stroke.rs 区分单侧轮廓和两侧共享弧。Alt 沿用 M100 分面，修订时从新弧核对两侧临时子面，避免误判为遮挡。仍以完整视线检查其他面，并由 document/redraw.rs 按原始支承重新执行。直角以外的重复操作保留沿边距离。见[检查表 D4l](desktop-interaction-audit.md)。
- M101 基于 53a04019 和本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M101-20261223-093650/formo_workbench.exe`，SHA-256 `2BFEC71F55832751758CB4018FB6673CE162E4E4C6EFAC54C0F807F26375CE6D`。早期同名目录 093057 未包含 Alt 后修订，请使用 093650。未发布，未改变 Alpha 范围。
- M100 从顶层直边内部画两点弧时，viewport_arc.rs 绑定原始可编辑实例和快照，逐段调用 stroke_faces。native/commands.rs 将 Get 和 DrawCurve 交给同一 execute_gesture。内核在 document/loose.rs 限定当前对象，topology/join.rs 只分割直边，分割后再分配曲线编号。intersections::curve_support 核对投影与存储路径的唯一支承，edit::partition_curve 分配洞并沿用 split_face。geometry/stroke.rs 核对两个子面以相反方向使用完整弧段。沿用网格标记值 2，旧版无法读取带共享弧的面。保留原角点，自动裁角和弧边推拉见[检查表 D4l 到 D4n](desktop-interaction-audit.md)。
- M100 基于 53a04019 和本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M100-20261223-091428/formo_workbench.exe`，SHA-256 `50422B6066530C5286B28FD71BA7170426E517BB58811DC8E650AD39F3D0B7DA`。本机原生窗口增量回放，未做普通键鼠、干净系统或发行包验收。未改变 Alpha 范围，未发布。
- M99 基于 53a04019 和已有本地修改，属于 Alpha 冻结范围外的开发验证。document/loose.rs 限定顶层新增绘图，topology/join.rs 核验接触、投影和有向路径，geometry/stroke.rs 核对内部顶点度数与连续边序。显式混合线框使用 formo.mesh.v1 标记值 2，历史指纹同时绑定每段角色，旧原生读取器拒绝该值。独立弧、扇形和棱柱继续使用原格式。既有编号会变化时拒绝接合。document/display.rs 给直接 M 和预选提供同一组弧段，topology/linked.rs 检查全程扫掠、端点同移、落盘偏差小于 0.5 微米、弦向量相对偏差不超过十万分之一。核对原始绑定、单事件、重输后一次撤销、两种绘制顺序、顶点与曲线拾取、取消、旧版标记、改坏曲线分界与第三条弧拒绝。组内、面上、裁角及更多曲线见[检查表 D4k 至 D4m](desktop-interaction-audit.md)。
- M99 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M99-20261223-090033/formo_workbench.exe`，SHA-256 `273C07E5E71BE55E724A72819D8599AC27C7E38CEC852CE34B1A627838308738`。原生窗口增量回放与开发机检查通过。未做普通键鼠、干净系统和发行包验收，未发布。
- M98 对照 400d6bda^ 的 tools/arc.py 和 tests/test_arc_rounds_corners.py。formo_core 的 document/arc_hint.rs 只读解析相邻原边、三角形所属面和有序开圆弧。viewport_arc.rs 把方向限定在点选的几何快照，按同一实例筛选候选，复核裁切、遮挡、屏幕距离及工作平面。预览与吸附共用 ArcChord 的带符号弓高，插件沿用 Tangent 提示。无新 FM 字段。geometry/stroke.rs 的 tag_stroke 和 fm.rs 的 formo.curve.v1 仅能表示特定连续路径。topology/join.rs 的保护仍在，未编组接弧、裁切与重复见[检查表 D4k 和 D4l](desktop-interaction-audit.md)。
- M98 基于 53a04019 和本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M98-20261223-084506/formo_workbench.exe`，SHA-256 `7D46297F20D0E7104126526651A773454064A95597EB47B06F2623866E14E630`。本机原生窗口增量自动输入，未做普通键鼠、干净系统和发行包验收，未发布。
- M97 对照 400d6bda^ 的 tools/arc.py、tests/test_arc_rounds_corners.py 和 [SketchUp 两点弧](https://help.sketchup.com/en/sketchup/drawing-arcs)。保留起笔前裸数设段数，画完后裸数改弓高。ArcChord 保留弦端点和工作面方向。预览、鼠标提交、R、S 和重输共用双精度采样。沿用 formo_core 的 DrawCurve、OpenCurve、原端点和修订校验。半圆吸附检查屏幕距离、可见性和优先拾取，插件沿用 Custom 类型。无新 FM 字段。相切、等距和裁切见[检查表 D4i](desktop-interaction-audit.md)。
- M97 基于 53a04019 和本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M97-20261223-083136/formo_workbench.exe`，SHA-256 `CA8CC96C7AAC5E68407F10C315E6C19174AD2876E648D61E2EE0C792B6D78DE6`。本机原生窗口增量自动输入。未做普通键鼠、干净系统及发行包验收，未发布。
- M96 对照 400d6bda^ 的 tools/pushpull.py。工作台将重输和双击重复分开，原拾取绑定到最新修订和编辑路径。document/redraw.rs 重用原 Extrude 或 PullFace 事务、底面模式和交互合并，重验原始平面放置精度。重输仅覆盖单对象，失败恢复上次成功状态。反向改回正向时保留原位置变更事件主题。共享定义、邻接归属变化、贴边洞中途停下等仍受限制。没有新增 FM 字段。验证见[检查表](desktop-interaction-audit.md)。
- M96 基于 53a04019 和本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M96-20261223-081618/formo_workbench.exe`，SHA-256 `5BDECAD3329F939C9E504D0D0002C31A911AB9EB2A2A71D6E0BB4AA52BE88F29`。本机原生窗口增量与全量自动输入。未做普通键鼠、干净系统及发行包验收，未发布。
- M95 对照 400d6bda^ 的 views/viewport/value_input.py、core/units.py、tests/test_vcb_after_typed_value.py。原生工作台只在相同请求完成并改变当前模型修订后回显。输入缓冲和上次读数分离，拒绝、切换工具及撤销均有检查。native/commands.rs 的 measurement 支持单项分数、带分数和双标记英尺英寸，仍沿用原精度校验。没有引入算术表达式、额外历史或 FM 字段。见[检查表](desktop-interaction-audit.md)。
- M95 基于 53a04019 和本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M95-20261223-080502/formo_workbench.exe`，SHA-256 `34D56DC69613AF27A39E6E555D89300887ACEFCD886D365BE071415945A61A76`。本机原生窗口增量自动输入，未做普通键鼠、干净系统及发行包验收，未发布。
- M94 对照 400d6bda^ 的 tools/rectangle.py、tools/line.py、tests/test_retype_after_drawing_414.py。modeling_tools.rs 从工作平面内的移动方向记录拉伸边，保留中心、正方形和面引用。tool_values.rs 区分停留改线与移动后续画。formo_core 的 document/redraw.rs 在原图复用原始拓扑句柄、绘图、闭合和相接检查。限同一修订与编辑路径，只接受单一所属对象。拒绝时保留原图和撤销栈。成功时每次只发布一次更新，一次撤销回到原笔画前。单独测量文件验证接触另一对象时拒绝、失败后重试、历史与重开。独立闭合边可过起点再收回。已接入网格后再闭合、分面笔画和共享定义未开放。未改变 FM 或发行范围。见[检查表](desktop-interaction-audit.md)。
- M94 基于 53a04019 和本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M94-20261223-075523/formo_workbench.exe`，SHA-256 `6D294C371B9E9D0279C9214DF48FBB5ECDA1E7595166119CA451385227A0CC73`。本机原生窗口自动输入，未做人工键鼠、干净系统及发行包验收，未发布。
- M93 对照 400d6bda^ 的 tools/circle.py、tools/arc.py、tests/test_circle_sides_after_drawing.py 和 tests/test_retype_after_drawing_414.py。tool_values.rs 通过原生 Job::ReviseProfile 和 Document::revise_profile 校验会话内当前版本、路径、初次绘制的历史头和对象编号。单次重输只发一次更新，保留整笔创建的撤销重做。内核 redraw 测一条历史上限、带标注文件、倾斜平面、非法半径、过期、错误端点、路径、配方隔离及关闭重开。重输不允许吞并邻居，不开放配方、共享定义入口，不改 FM 或发行范围。见[检查表](desktop-interaction-audit.md)。
- M93 基于 53a04019 和本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M93-20261223-073602/formo_workbench.exe`，SHA-256 `AD93C00C2D86F92CA89FA9D901978F76569E8E3007E7D48DC6489577D03C4617`。原生窗口增量回放，未做人工键鼠、干净系统和发行包验收，未发布。
- M92 对照 400d6bda^ 的 tools/base.py、tools/arc.py、tools/rotated_rectangle.py 和 tests/test_axis_magnet_on_shapes.py。在 viewport.rs 统一预览和拾取时的面内吸轴，复用 viewport_axis.rs 的角度和屏幕判定。旋转矩形保留量角器近处刻度和显式方向锁。两点弧只吸弦，三点弧、圆心弧和扇形避免把第三点拉到退化位置或反向。保留原有 radial_profile、draw_curve 和辅助圆事务，无新协议、文件版本或发行范围。绘制后重输另见[检查表 D4c 至 D4e](desktop-interaction-audit.md)。
- M92 基于 53a04019 和本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M92-20261223-071742/formo_workbench.exe`，SHA-256 `D327A1DC95D2C66BA4B85E9AF063E6A816877D02C22096277DF7697C6EB54E5D`。原生窗口注入输入，未做人工键鼠、干净系统和发行包验收，未发布。
- M91 对照 400d6bda^ 的 tools/tape.py、tools/protractor.py、core/inference.py、tests/test_tape_hover_start.py、tests/test_tape_axis_source_and_guide_segment.py 和 [SketchUp 测距说明](https://help.sketchup.com/en/measuring-distance)。原生 T 初次进入保留只读测量，切到辅助线时读取当前视口的可见参考，悬停与预览不修改模型。绘图首点只在空白处取可见轴。沿用 Step::AddGuide 和已有绘图事务，插件沿用 InferenceKind::Axis，未改协议、FM 和发行范围。整编辑范围按量距缩放另评。见[检查表](desktop-interaction-audit.md)。
- M91 基于 53a04019 和本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M91-20261223-070525/formo_workbench.exe`，SHA-256 `6DC7DC9A3197AD80A061375EB119FBFEDB65AA481D059080F03BA4EB7FD97464`。QA 程序通过实际窗口注入输入，未做人工键鼠、干净系统和发行包验收，未发布。
- M90 对照 400d6bda^ 的 tools/move.py、views/viewport/projection.py、tests/test_axis_inference_is_magnetic.py 和 test_axis_inference_on_screen.py。原生 M 在抓取点选择自由移动平面，先取真实吸附位置，空白处再按投影方向吸轴。Shift 保持方向，轻按 Alt 关闭或恢复。共用直线的屏幕投影和已有方向锁，洞边约束仍单独处理。联动、阵列、尺寸更新和整件放置仍走原有文档事务，未改 FM、协议或发行范围。见[检查表](desktop-interaction-audit.md)。
- M90 基于 53a04019 和本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M90-20261223-064633/formo_workbench.exe`，SHA-256 `73A0E7EB2DFE0D653AEA659F1D28CD1A2778BF53C9BDC02AC275B83596F11DBE`。QA 程序通过实际窗口注入输入，未做人工键鼠、干净系统和发行包验收，未发布。
- M89 对照 400d6bda^ 的 core/snap.py、core/inference.py 及 tests/test_dwell_point_3d_snap_1095.py。首点参考供 L 和 R 使用，辅助线与原拾取分开，跨墙对齐留在原支承面，Shift 按落点复核拾取身份。Qt 的方向键锁悬停点和 20° 延迟脱轴默认关闭，保留方向键锁线段。共用 SnapLine、方向投影和原有分面、矩形及历史事务。未改协议、FM 或发行范围。见[检查表](desktop-interaction-audit.md)。
- M89 基于 53a04019 和本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M89-20261223-063118/formo_workbench.exe`，SHA-256 `53B9E6DA151566F5E00E88303A9EA4CCD1E0B1033858EA3B87BB390852B6C55E`。真实窗口使用独立 QA 程序注入输入，未做人工键鼠、干净系统或发行包验收，未发布。
- M88 对照 400d6bda^ 的 core/inference.py、core/snap.py 和 tests/test_dwell_point_3d_snap_1095.py。L 在每个视口暂存两处停留点、参考方向和起点所在的原直边，面上对齐复核同一实例、同一可见面。增加 SnapLine::plane_crossing，支承面外的投影不能单独确定交点。推断只提供候选，提交仍走既有 line 命令，保留分割来源和单次历史。未改变 FM 或发行范围。[检查表](desktop-interaction-audit.md)另列首点锁轴、边上对齐和跨墙窗高。
- M88 基于 53a04019 及本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M88-20261223-061610/formo_workbench.exe`，SHA-256 `099C52863F90937F38F5AC7B8DB8671B847BC40DFE40E37C7A83E98A4BC02FE0`。真实窗口通过独立 QA 程序注入输入，未做人工键鼠、干净系统或发行包验收，未发布。
- M87 对照 400d6bda^ 的 views/viewport/snapping.py 和 interaction.py。L 使用当前边锁定方向，跨连续线段保留。Shift 复用上一帧轴或相对方向，允许长度框接续。视口按父界面与窗格编号保留相同的控件标识。第一次切换窗格的空白单击保留编辑范围，下一次点范围外退出。沿用方向拾取、平面复核、数值精度检查与单一事务。未改变 FM、插件协议或发行范围。见[检查表](desktop-interaction-audit.md)。
- M87 基于 53a04019 和本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M87-20261223-055550/formo_workbench.exe`，SHA-256 `52992300D4E584EEA4839AB76EF602951052C403B18BE203E7FD6B0A8FF3F022`。真实窗口使用独立 QA 程序注入输入。未做人工键鼠、发行包或干净系统验收，未发布。
- M86 对照 400d6bda^ 的 core/snap.py、tools/line.py 与 views/viewport/snapping.py。原生 L 按 3° 或 9 个视口逻辑像素对齐，跳过起点附近及沿视线过度放大的候选。预览、点击和定长使用同一方向。工作台按可见边的原始坐标参考平行和垂直。Alt 单独松开时切换三档，避免截获组合键。面内轮廓只能沿支承面推断，显式分割仍需真实边界。沿用 line 和闭合分区事务。FM、SDK、Web 和发行范围不变。向下键明确锁定与 Shift 临时锁定分列跟进。见[检查表](desktop-interaction-audit.md)。
- M86 基于 53a04019 和本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M86-20261223-053735/formo_workbench.exe`，SHA-256 `B376C0F627E30A27DA735A9F58AF3EB509D8297B92FA50BD289D87988D64865E`。真实窗口由独立 QA 程序注入输入。未做人工键鼠、发行包或干净系统验收，未发布。
- M85 依据 400d6bda^ 的 core/snap.py、tools/text.py 和 tools/base.py 修复不同长度的原边求交，恢复原生直辅助线交点和 X 文字端轴吸附。保留实际端点优先、工作平面、剖切范围、可见性及移动排除。鼠标推断不赋予编辑权限，原生插件沿用 Intersection 和世界坐标。原生桌面接入 formo_core，Web 仅校正已有显示线段的方向归一化。单次拾取各取最近 12 条直边和直辅助线。FM 与事务格式不变。见[检查表](desktop-interaction-audit.md)。
- M85 基于 53a04019 和本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M85-20261223-052244/formo_workbench.exe`，SHA-256 `5455111A0505EC580B5DCD6C2C14648D2956FB76703296FC9831B74E63B36430`。真实窗口由独立 QA 程序注入输入。未做人工鼠标、发行包或干净系统验收，未发布。
- M84 对照 400d6bda^ 的 tools/dimension.py 和 core/dimension.py。两点或一条斜边确定后，D 按鼠标位置、Shift 或方向键显示实长或投影。内核生成预览、尺寸位置与读数，工作台沿用标注样式。M 沿投影的延长线滑动。俯视和正视下第二个固定点沿用首点深度，普通标注保留真实顶点。沿用 FM 已有 axis 字段。JSON 中 add_fixed_dimension 可省略 axis，Rust 的 Step::AddFixedDimension 旧构造处需显式加 axis: None。见[增量与全量证据](desktop-interaction-audit.md)。
- M84 基于 53a04019 和本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M84-20261223-050732/formo_workbench.exe`，SHA-256 `8460DD40B5055CAF780FF5C3BFDE7E96CA699226972C6E2036D43E6E15BC3DBD`。窗口为独立 QA 程序输入注入，未做发行包、人工鼠标或干净系统验收，未发布。
- M83 原生截面与标注面板接通尺寸样式。独立标注单位遵循 400d6bda^ 的 views/tray.py，保留 Ctrl+U 的同步。复用已有测量、标注绘制、工作台专用事务与审计事件。将导入样式和样式编辑统一进显示快照，撤销与重做交换同一份状态。原生样式不启用旧 Qt 工程读取，新增 FM 22。旧制图标准、纸面行距精度和尺寸绑定保持，原生模型视口不提供纸面基线连续排布。不能提升到 FM 22 的旧单位在编辑前拒绝。见[增量与全量证据](desktop-interaction-audit.md)。
- M83 基于 53a04019 和本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M83-20261223-044705/formo_workbench.exe`，SHA-256 `7C8F1B359B2C5632C35C73982BA079DDE6188177D049EC9F2C7443E1E5995DFF`。全量回归后对旧单位保护条件作纯排版整理，复跑 3 项内核尺寸样式检查并重建。真实窗口输入由单独的 QA 程序注入，尚未人工鼠标、干净系统或发行包验收，未发布。
- M82 对照 400d6bda^ 的 Ctrl+U、core/units.py 和 SetUnitsCommand。文档修改沿用工作台单步 EditScene 和 formo_core 的文件预算、历史、权限与事件。FM 21 写 scene.units，同步旧文件标注单位和精度。撤销恢复原来的独立样式。新建默认值只在本机配置中保存，新工程使用初值且没有人造撤销记录。两个页签同时应用时先写本机设置。输入支持十进制单个单位，未增加英尺英寸组合或表达式解析。详见[增量与全量记录](desktop-interaction-audit.md)。
- M82 基于 53a04019 和本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M82-20261223-043125/formo_workbench.exe`，SHA-256 `5D846AF6B6204D8785C152741754CE0A301E5AF09EAE72DDC5E42E0D4D6BF960`。窗口回放使用单独的 QA 程序，未代替实际调试版的普通鼠标操作、干净系统或发行包验收。未发布。
- M81 对照 53a04019 的 scripts/workbench_preferences.py、WorkbenchHistory.set_limit 和 core/history.py。保存与历史沿用原生偏好弹窗与本机配置。恢复默认开启，间隔 1 至 60 分钟。暂停时保留既有副本及占用，让活动与后台项目的旧任务失效。备份开关复用 api.rs 的当前文件复核与写入。撤销默认 200 步，0 不限，最大可指定 5000。调低时明确提示所有打开项目都会裁掉超出上限的最早撤销事务。Document 保留原重做和保存位置，不生成模型修订。阵列重排查找按已有副本数限定，撤销重做后仍拒绝旧重排请求。见[检查表 S24](desktop-interaction-audit.md)。
- M81 基于 53a04019 和本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M81-20261223-041344/formo_workbench.exe`，SHA-256 `98667E251ACBE184F0E13EBE8670C43BDE02A118B4E385586049D5110159C4F6`。
- M80 对照 400d6bda^ 的 views/viewport/group_edit.py、scripts/formo_workbench.py 和 scripts/workbench_preferences.py。原生 Ctrl+, 打开常规与组编辑页，正常、淡化、隐藏和同定义实例过滤只影响编辑视图。按完整定义判断共享实例，不按名称匹配。保留原始拾取源顺序，组外可见边可提供绘图和测量坐标。粘贴仍按原落点放置。隐藏模式同时排除根辅助线、尺寸和文字。组内不允许更改外层标注。共享权限、撤销和 FM 使用原文档。详见[检查表 S23](desktop-interaction-audit.md)。
- M80 基于 53a04019 和本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M80-20261223-035949/formo_workbench.exe`，SHA-256 `867B34B97A6C6AF484E035E22D61A1DD5489D5BEE47426CBDE0F63DEA120A446`。
- M79 对照 400d6bda^ 与当前 Qt 的 SavedView.capture、formats/igz.py、core/style.py。用旧版 save_scene 输出 0.6.3.2 格式 1 的[双实例样本](../rust/formo_core/tests/fixtures/qt-scenes.fm)。原生保留整文件等价核对，之后在同一 Document 内生成带身份的场景表，核对文件夹、引用、显示投影和写入上限。只在导入旧场景显示记录或工程样式时写 FM 20。工作台使用原视口和场景命令，工程样式只在缺少主窗格时生效。安全拒绝范围见[指南](rust-standalone.md)。
- M79 基于 53a04019 和本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M79-20261223-033309/formo_workbench.exe`，SHA-256 `B4F17DF9021147CD5B3DA24ACF7DE66EE57BA9BE0BDB39269D0401D00B3AE1BB`。qt-scenes 向下载流程提供隔离目的路径，核对原件、备份和重开后继续编辑的副本。详见[检查表](desktop-interaction-audit.md)。未发布。
- M78 依据 `400d6bda^:core/scene_animation.py`、views/scene_player.py 与 scripts/formo_workbench.py 的 animation_plan。将 camera.rs 的采样和插值移至独立的 camera_timeline.rs，保留 Python 绑定。由 presentation_native.rs 按需读取修订对应的场景，当前与下一场景共用已有只读渲染路径。工作台按帧显示镜头，标签抵达才提交 scene_show，关闭、取消和更换文档清理临时画面。预览与演示不提交。SceneEdit::Animation 采用单事务，时长 0 到 60 秒，非默认写 FM 19。旧 Qt 的场景字段见 D11n，保留原有整文件可逆性校验。
- M78 基于 53a04019 和本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M78-20261223-031905/formo_workbench.exe`，SHA-256 `D71A1DFC9DCD796A26919A792D0EA8463A75AA05A2D78EF7AAD7F3CE7515ED38`。增量 scenes 和全量 desktop_replay 均在 DX12 NVIDIA RTX PRO 6000 Blackwell Workstation Edition 单窗口注入通过。核对两次 FM 19 主文件与备份、连续房间和分面版本，详见[检查表](desktop-interaction-audit.md)。未测普通鼠标、Python 扩展运行及干净机。开发版未发布。
- M77 依据 scripts/formo_workbench.py 的 _rendered_view。场景面板复用缩略图与列表，原生按需从当前文档生成预览。Document::with_scene_drawing 复用几何缓存、层级可见性、剖切、展开预算和精度校验，绘图不可编辑。工作台与主视口共用尺寸、标注、材质、样式及水印绘制。异步返回时核对媒体代次，丢弃过期结果，保留小图。旧格式不含样式的场景随窗格样式更改重绘。FM 版本不变。
- M77 基于 53a04019 和本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M77-20261223-030227/formo_workbench.exe`，SHA-256 `04F1E7AD614AB872CD888C56F7C64C50B65B464DDAB976478E4679D3C7739ED5`。增量验证和限制见[检查表 D11l](desktop-interaction-audit.md)。Alpha 范围不变，未发布。
- M76 对照 core/watermark.py、scripts/workbench_appearance.py，移植原生水印和样式混合。导入复用工作台图像解码器，图片转成 RGBA8 PNG 后按内容去重。图层、场景与共享图片一起进入 formo_core 文档事务。图层次序按模型前后分区，窗格显示与场景水印可独立恢复。导入绑定会话、编辑路径、窗格和修订。删除单层经具名确认。FM 18 与样式库格式 2 仅在需要时启用，工程不依赖本地图片路径。容量边界见[独立版指南](rust-standalone.md)，操作证据与未测项见[检查表 D11k](desktop-interaction-audit.md)。
- M76 基于 53a04019 和本地修改的独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M76-20261223-025013/formo_workbench.exe`，SHA-256 `24E1E1302225AB440C43476AFD018470F99CAE05D73C4920832B3BF707AF4DFC`。基础和桌面依赖声明已重新生成并通过检查。Alpha 范围不变，未发布。
- M75 对照 core/style.py、core/style_mix.py、scripts/workbench_appearance.py 和 tests/test_workbench_appearance.py。旧的原生入口只显示编辑页。现支持内置样式、个人样式及边线、表面、背景、建模四类混合。工作台传入申请窗格与前后值，共用设置由同一文档事务保存。无变化不进历史。重开时不依赖本地预设库。个人库在工作台数据目录，首次保存拒绝覆盖，更新复用磁盘版本检查与原子写入。未导入 Qt 用户库，水印仍待迁移。
- M75 增量结果和剩余限制见[检查表](desktop-interaction-audit.md)。独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M75-20261223-023037/formo_workbench.exe`，SHA-256 `876D03BFA224CE298BF4483624DF4B52911EDDF1127EE770222C0D641A5099C1`。基于 53a04019 和本地修改，未发布。

M73 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M73-20261223-015909/formo_workbench.exe`，SHA-256 为 `66A50E71C32994D3B2DFFE4989B892B44D7B11072F8DBE91B5FF642745C5FBBE`。

M72 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M72-20261223-014706/formo_workbench.exe`，SHA-256 为 `F96AA0EF1DF42D19815CDF80B377318AAE3D63DBA2DB373625A1F040B57409AA`。

M71 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M71-20261223-013724/formo_workbench.exe`，SHA-256 为 `F1119A8FDBB54CB3E7F252744C889493AEE89F325AA9D190E26589E1ED69F455`。

M70 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M70-20261223-011522/formo_workbench.exe`，SHA-256 为 `28627D0EFE4845E31A1F54FA704F85BDE16CAA2FF122C1D906B75D4D9A60B999`。

M69 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M69-20261223-010650/formo_workbench.exe`，SHA-256 为 `22E4E24E637EC7538B468E0D944287DA7EF0B0DB52D14058E9AAB4552632AEE5`。M70 已修复上述选择问题，请使用 M70 试用。

M68 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M68-20261223-005343/formo_workbench.exe`，SHA-256 为 `FC10CF608197BDE963E319BF8E6D8A921B5E1B07C2DA1B36A7A092AF7D44FACC`。仅本地开发验证。

M67 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M67-20261223-003809/formo_workbench.exe`，SHA-256 为 `7F85E74A9484A95E0E05299E15BC123BFBC3ABD26026010BA53400F8BC7F0A8A`。仅本地开发验证。

M66 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M66-20261223-002922/formo_workbench.exe`，SHA-256 为 `4D79F1CDCFB8B361CDB7734BAE2796B92232F46ABCB87BE9DB8E83A66602B110`。

M65 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M65-20261223-001953/formo_workbench.exe`，SHA-256 为 `115E0B587ECB5F9E1555C03372A01CDF4E827E92EAE0D21BC77C822B6A77044F`。

M64 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M64-20261223-001457/formo_workbench.exe`，SHA-256 为 `179844DC18BE104412EBBB22810B4459DFD8A2B6DE369F38DA357C912597F3B8`。本地开发验证，未发布。

M62 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M62-20261222-235952/formo_workbench.exe`，SHA-256 为 `7D1655CD6ACB8B0EE74D7066DB332B4B0D444EB9E5BD7F5BA94174B7E33C19E0`。基于 `53a04019` 与本地改动，沿用 Alpha 之外的开发验证范围。

M61 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M61-20261222-235019/formo_workbench.exe`，SHA-256 为 `0F4277E532BCD8E941E6A64D2646E901E36F14152C986E098A5685FE1D534C1A`。基于 `53a04019` 与本地改动，仅本地验证。单窗口输入由同源 QA 示例注入，未经物理鼠标或干净 Windows 验收。

M56 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M56-20261222-232435/formo_workbench.exe`，SHA-256 为 `CFA9A8089DEE31B9E1C4BC2DB67941677684830D422023F23E66876C90F4090D`。基于 `53a04019` 和本地改动。未发布，未作干净系统验收。窗口回放使用同源 QA 示例，详见检查表。

M53 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M53-20261222-230948/formo_workbench.exe`，SHA-256 为 `CFA38CBC983E3F087DAA688EB7E59A94C31B6D7DE01ACB5413F934E9E2FEC7ED`。基于 `53a04019` 及本地改动。未发布。

M52 独立调试版 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M52-20261222-225607/formo_workbench.exe`，SHA-256 为 `C363AF9444E6B62B16290DDC3836285174BE96A6D7FADC42E2003917EDC60456`。基于 `53a04019` 及本地改动。单窗口回放使用同一源码另编的 QA 示例。未发布，未作干净系统验收。

本地调试快照 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M46-20261222-222129/formo_workbench.exe`，基线 `53a04019` 加工作区改动，SHA-256 为 `995891DC7B83E1DB3534CE0686414A289BF779B785F6AEAA9E71DB242BA2C566`。回放示例单独编译。未发布。

## 局部几何与整组混选

- M37 至 M42 的入口从 `viewport_parts.rs` 的实际命中和可见线段开始。整组只有放置 ID 和显示轮廓，不能充当局部行。选区变化按当前来源重新计算。Ctrl+A 后减选一面需要恢复原始行，无法核对整个来源时拒绝。DX12 高亮按对象掩码隔离组内重复的面号。
- `native/commands.rs` 在同一事务中绑定原始局部句柄和独立的整件目标。M 的局部位移按网格逆变换，Q 沿同一世界轴和中心。贴边后按原始行和保留下来的 ID 决定是否可续排。剪切与删除分别验证完整定义、当前修订、根与所有嵌套实例。撤销和事件沿用同一文档。
- 普通组外再封组限原生交互入口。检查后代层级、姿态、材质、曲线、引用和尺寸路径，普通配方仍拒绝嵌套。直接旋转仍受邻面约束，组件内部再封组、逐实例独立缩放和逐场景剖切未开放。连续建筑回归已覆盖带共享成员的组与铺砖面一起复制、重开后直接旋转并再次重开拾取。
- 详细回放和验证见[检查表](desktop-interaction-audit.md)。本地调试快照 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M42-20261222-215808/formo_workbench.exe` 使用基线 `53a04019` 加工作区改动。SHA-256 为 `100E860022AE91DF14210603393B8C893C606D68EDB429D9920E731B8393A35D`。没有生成发行包或改变 Alpha 范围。

## 带组内实例的整套剪切

- M31 至 M35 以 `Document::remove_reviewed_groups` 校验明确列出的根和全部嵌套实例。完整移除要等遍历完成后才能判断。若顶层所有者在选区中，检查已核对的首个组内实例以及选区外的顶层和嵌套实例。漏项、错序、尺寸、受保护曲线、锁定图层和插件引用继续阻止提交。只移除部分组时，内核保留或移交组内定义，撤销恢复原持有者。没有扩大常规配方的权限。
- `native_removal.rs` 在确认前暂存定义，`app.rs` 只在相应事务成功后发布。跨项目粘贴先核对仍打开的源项目和目标材质，再由目标的单笔事务提交。每次粘贴有独立的定义表，后续阵列沿用本次定义，阵列快照不能冒充剪切来源。源和目标各有独立历史。M26 的“保留顶层所有者”限制现在适用于部分剪切。详见[回归证据和窗口边界](desktop-interaction-audit.md)。
- M36 检查了 `Patch` 的创建顺序和 `document/loose.rs` 的贴边合并。只保留的顶层对象会出现在创建回执中，不能拿回执行号直接索引原选区。`document/clipboard.rs` 遍历同一次阵列的上批回执时跳过散网格，在原定义表保留其位置，不按名称、显示序号或几何相似性寻找定义。三击整片再加选组件和 Ctrl+A 都有输入回归。Qt 的 `views/viewport/clipboard.py` 可同时处理选中的边、面和组。M36 时原生 `viewport_parts.rs` 对局部边面和整组混选返回 `IncompatibleParts`，顶层支持见 M37 至 M42。
- S11 的组件内再封组、D7 的多实例单独非刚性缩放和 D11 的场景剖切仍有数据模型限制。`fm_input.rs` 的组子项按出现位置持有身份，现有组件编辑只共享叶网格。直接为一处加子组无法保证其余实例同步。`batch/scaling.rs` 会改写定义顶点，`fm_input/display.rs` 只保留相机和窗格。未隐式独立化或展平，未扩大发行范围。

本地调试快照位于 `D:/formo-validation-9e7c13bc/repeat-pull-53a04019/M36-20261222-212717/formo_workbench.exe`，基线 `53a04019` 加本地改动，SHA-256 为 `41413282338BAC89FF872ACCA7079E55870094353FCE37EE41C8B552C431A2AF`。没有构建发行包。窗口回放使用另行构建的 `desktop_replay` 示例。已复核 qa-20261222-212754 下的 7 个剪切、组转移及混选 FM 文件，核对空源、目标身份、定义归属、三面共边与层级。

## 组件粘贴和组内选择

- M28 和 M29 复用内核里的放置、成员检查与组件合并。跨项目只传递已核对的快照，不复用外部定义 ID。在原定义内贴回面时保留拓扑历史，既有实例的默认颜色不会写到所有面上。储存精度、双面涂装和保护行仍由合并路径验证。
- M30 仅在选区覆盖所有独立直属成员原始边面时提供专门的整组确认。提交时重查相同文档、修订、编辑路径、成员和元素。普通局部删除、配方和插件不获得整组权限。S22 的组内全选和反选沿用视口原始行与现有多选反馈。实窗注入、离线与保留限制见[检查表](desktop-interaction-audit.md)。

## 带实例的剪切和跨项目粘贴

- M24 至 M26 使用原删除事务和成功响应后替换剪贴板的逻辑。顶层组中的共享叶件按确认框列出的实例逐个核对，移除首个组内实例时移交给存留者。保留旧的仅组名确认入口对共享成员的限制。组外需保留顶层所有者。组件内剪切按编辑实例计算世界位置，在所有实例上移除局部，在外层粘贴一份独立几何。整件剪切只移除实际确认的副本。
- M27 对照 Qt 的 views/viewport/clipboard.py。原生工作台限定在同一窗口打开的项目。源项目仍需存在，用户发起粘贴时才通过 formo_core 重新核对独立几何及目标资源。普通粘贴不能使用其他文档的句柄。阵列改数只使用已绑定目标的快照。没有增加系统剪贴板读写或对外传输。跨文档共享定义、目标中缺少材质和图层的情况保留拒绝。连续建筑的跨文档粘贴复用了原有四条边并保留 ID。详见[检查表](desktop-interaction-audit.md)。

## 仅有组内实例时复制整件

- M23 从顶层独立化后组内仍能编辑但不能复制的失败用例出发。沿用 M20 的捕获、组装、阵列重排和定义转移，在临时计划内按原摆放核对共享网格。复制到顶层时，首个副本接回已有定义，撤销时仅撤回顶层关联。插入更早的父组后按原摆放身份找到新的首个成员，内部定义键不进入公开事件。保护层、绑定尺寸和独立实例检查见[检查表](desktop-interaction-audit.md)。

## 从普通组内编辑共享叶组件

- M22 接续 M20。旧版 core/group.py 和 views/viewport/group_edit.py 从所选实例编辑几何。先复现组内实例使顶层组件也无法进入。工作台按当前路径进入叶实例，按整个文档的可编辑实例数确认。原有通用定义命令仍仅处理顶层。文档另用 execute_family_gesture，复用拓扑命令、尺寸转移、变更事件、历史和 FM 定义。按拾取实例的世界姿态计算一次，逐一检查各摆放。受保护父组、丢失尺寸端点、修订过期或数量不符均不写入。
- 核对普通组内移边、连续推拉、复制、阵列改数及局部删除。验证只余嵌套实例时的共享定义、旋转父级、跨实例尺寸保护和重开。连续房间补测带贴图铺装。单窗口注入回放通过，环境及计数见[检查表](desktop-interaction-audit.md)。仍需普通鼠标复验。未改变 Alpha 发行范围。

## 整件组件跨组复制和嵌套引用

- M20 追溯 views/viewport/clipboard.py 和 core/group.py。复制完整实例保留定义，复制组时区分共享成员和独立成员。M19 取出的边面仍是独立几何。走 native_clipboard.rs、原生文档捕获、batch/member.rs、batch/assembly.rs 和 document/assembly.rs，复用现有事务、阵列重排和事件。工作台从组内复制实例回到顶层，也支持在顶层复制含共享成员的普通组。原位置可用 Ctrl+Alt+V。
- 改动前捕获整件实例报 placement。修复后先在两个方向测试粘贴，再验证同一组的不同子树、先创建组和先创建组件。FM 写入按深度优先顺序读取实例。新实例早于原首个嵌套实例时转移定义句柄，保留原对象 ID、尺寸路径和涂装。旧 FM 中含本地几何和子项的根曾在重写时多出一个定义，clipboard_component_updates_root_containers 现验证原件、子件和副本仍共用一个定义，重开、撤销和重做逐字节核对。
- clipboard_component_promotes_first_nested_user 在原实例上绑定尺寸。权限不足、位移越界均无事件，原阵列、修订和文件保持不变。缩排和历史操作保持端点，实际检查了原路径。新增嵌套引用曾漏报定义成员变化，现复用装配来源集合，以顶层定义 ID 去重，验证 membership 标记。clipboard_component_rechecks 还复现了组件轴更改后误用旧轴，现核对网格快照、轴、倍率、定义身份、图层和资源。分离原定义后拒绝旧引用。验证失败可撤销先前操作再试。
- M21 直接读 qa-20261222-194357 的 linked-clipboard.fm，输入 2x 后两个副本实际 Y 分别是 0.000000476837158203125 和 0.00000095367431640625 米。原先的放置容差按原始坐标绝对值计算，原点处容差为零。改用视口命中深度的屏幕距离上限，并保留复制平面的深度。组件和散几何共用预览与提交函数。放大后可见的位移、吸附目标和数值输入不做这项修正。qa-20261222-194733 校验三个组内实例 Y 下界，还直接检查 FM 中的五个实例，同一原型，X 坐标依次排序为 0、2、4、6、7 米，所有 Y 和 Z 为零。
- 没有顶层定义的纯嵌套实例暂不能跨组复制。用户需要继续修改共享定义时应注意，native/scope.rs 当前会阻止进入存在嵌套实例的组件族。含共享成员的整组剪切和删除继续受保护。后续整族编辑需要核对每条祖先路径、全部实例数、坐标精度、尺寸绑定和事件。保留 mixed_family_protects_nested_uses 对仅核对顶层数量的旧命令的拒绝，以及 confirmed_group_removal_preserves 对引用的保护。此批不更改 Alpha 发行范围。

- M20、M21 的无窗口工作台回归通过 524 项，默认忽略 46 项。内核通过 571 项，默认忽略 7 项。formo_api 通过 3 项，connected_room CLI 示例通过 1 项。工作区、默认内核、WebAssembly 库、窗口回放示例与 Windows x64 独立调试版构建通过。WebAssembly 保留原有 set_scene 未使用警告。含实例的普通组经 M、Ctrl 复制，2x 续排，确认 1x 缩排，重开后定义不变。
- Windows 单窗口 desktop_replay 注入 egui 输入。qa-20261222-193747 的 DX12 在第 2 次初始化恢复。qa-20261222-194357 的 FM 暴露 M21 偏移，qa-20261222-194733 已复测落点。三次均通过 87 步剪贴板和其余默认流程至第 75 步。后一次进入普通组粘贴整个实例，输入 2x，撤销、重做、保存和重开。核对五个实例的原型及位置。均使用 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。此处是窗口事件回放，未实测这些新路径的系统鼠标操作。 窗口均已退出。另行串行运行 part_tests，2 项选择和 4 项同卡 DX12 离屏测试通过，首次设备创建在第 2 次尝试恢复。

## 粘贴阵列、组件内取面与多窗格取景

- M18 复用内核的局部复制、接合、历史重排和事件记录。在原组外粘贴或剪切后粘贴，点选落点后输入 3x，或先输入 2/ 再输入 4/。每次确认只提交一次。阵列保留首次位移和原剪贴板快照。后来再按 Ctrl+C 不会改变这个阵列的来源。原位粘贴缺少方向，不能直接输入阵列。重排时核对替换确认、文档、快照身份、编辑路径、修订和原数量，失败可另选间距。重排后检查恢复的邻面、尺寸、接合后的成员事件和选区。
- V4 来自剪切普通组后的落点测试。移除远处整组曾把副窗格观察距离从约 17.91 米改为 2.56 米。现在同文档编辑锁定各窗格当前取景，打开文件和主动取景仍可重设。单窗格与双窗格测试的目标重投影偏差均小于 0.01 像素。输入回放在关闭对话框后先移动鼠标再点击，尚未确认同帧移入并点击。全量回归还暴露出水平面文字引线的 Z 偏移相差约 0.95 微米，现保留命中三角形顶点完全相同的坐标分量。
- M19 通过 capture_component_geometry 从可编辑的顶层叶组件提取边面。按选中的实例转换位置和方向，保留材质及图层，不复制共享关系。内核验证旋转、族数量、失效的修订或选集、锁定的同族实例和嵌套引用。工作台测试第二个实例、向外粘贴、阵列、历史、保存重开和独立推拉。
- 连续建筑项目在原位粘贴后曾选不到组内面。原始支承平面重合时优先当前范围。对两种创建顺序，前方 5 微米的独立面仍遮挡后方选择。见 native_clipboard_coincident_face 和 continuous_room。只在同一文档内转移，仍拒绝复制整个共享实例跨层、贴入另一共享定义或从组件内剪切。后续需先核对共享实例嵌套、引用与定义编辑范围。未改变 Alpha 发行范围。
- M18、M19、V4 的 Windows 单窗口回放 qa-20261222-192451 通过。desktop_replay 注入 egui 输入，剪贴板 60 步覆盖跨组接合、输入 3x、撤销重做、重开核对总宽 8 米，以及在第二个实例内复制面并退出原位粘贴，重开后核对位置和两个共享实例。后续默认流程通过至第 75 步。DX12 使用 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。测试窗口已退出。新路径的普通系统鼠标手感待测，确认剪切与重排使用内存样例。
- 离线工作台通过 522 项，默认忽略 46 项。内核通过 567 项，默认忽略 7 项。formo_api 通过 3 项，CLI connected_room 示例通过 1 项。工具工作区、默认内核、WebAssembly 库、desktop_replay 示例检查与 Windows x64 独立调试版构建通过。WebAssembly 仍有原有 set_scene 未使用警告。窗口退出后单独串行运行 part_tests，通过 2 项选择测试和 4 项同卡 DX12 离屏像素对比。

## 跨组粘贴、确认剪切与连续分割

- M14 在 formo_core 的 document/clipboard.rs 将独立几何和所用涂装绑定到当前文档。粘贴时重查资源、图层、精度和接合，原位放置保留世界坐标。旋转组中的一件贴边、一件独立，两种顺序均复核创建和合并后的身份、历史和尺寸。发现组内新增带图层与材质的成员未通知这两类变化，已在放置时补报。剪贴板不接受外部序列化数据。
- M15 的剪切复用具体删除确认，仅成功的对应请求可替换原剪贴板。连续工程从组内复制定位图片面，组外放置、撤销重做、重开。再剪下面，检查留边，先验证重叠拒绝，再在空白处贴出，核对贴图、尺寸和场地，撤销重做并重开。约 0.95 微米的自由落点横漂曾触发精度拒绝。现在自由预览和提交对齐原坐标的容差不超过单精度相对误差和 1 微米，吸附与内核保护不变。
- M16 补齐普通独立组跨层粘贴和确认剪切。每层分配新的成员 ID，验证世界坐标、图层、材质和精度。连续工程还核对带定位图片的组嵌入另一组后保存、重开、剪切整个外层组、撤销和重新进入内层选面。独立测试重开后只推拉副本。普通 remove_objects 配方仍拒绝组，桌面确认入口另检原修订、删除权限、全部后代和引用。无窗口测试覆盖过期确认、无授权重做、锁层、隐藏层、混合整件回滚、尺寸和共享实例。
- M17 补齐同一编辑层内普通组的原位粘贴。原先 Ctrl+Alt+V 被统一禁用。只复制普通组时，现在原位贴出独立层级，按 M 可直接移开副本。输入测试核对原件、撤销重做和重开。
- D17 的斜面窗口回放在第 250 步暴露了第二刀依赖已失效选区。现在按 Ctrl 起笔时可重新命中可编辑边或面，续画保持原身份和修订。墙体第 116 步原先假定分割提交后整件保持选中，已分别检查取消时保留面和提交后清除失效选区。
- 普通调试窗口用 Windows 辅助功能树和系统键鼠操作私有 input.fm。按 R 点击视口并输入 2000,1500，按工程单位米解析。通过命令搜索解锁样例视口，俯视并 F2，P 连续推拉 2、1 米。Ctrl+G 封组，Ctrl+Enter 进入并单击，实体信息显示 1 面、0 边。Ctrl+C、Esc、Ctrl+Alt+V，撤销、重做，Ctrl+V 再 Esc。保存后组内 12 边 6 面，组外 4 边 1 面，顶面坐标与变换相同且身份不同。DX12 使用 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。截图工具两次报 D3D11CreateDevice failed (0x80004005)，未据此判断画面、自由拖拽或手感。
- M17 集成后离线工作台 517 项通过、46 项忽略，内核 565 项通过、7 项忽略。formo_api 3 项、CLI connected_room 1 项通过。另单独串行运行 part_tests 的 2 项选区和 4 项 DX12 离屏验证，均在同一独显通过。工作区、默认内核、WebAssembly 库和窗口回放示例编译通过，WebAssembly 保留既有 set_scene 未使用警告。
- Windows 单窗口记录 qa-20261222-185549 在第 3 次初始化恢复并通过默认流程。qa-20261222-185920 的 30 步剪贴板回放新增普通组 Ctrl+C、Ctrl+Alt+V、仅副本选中和撤销，直到默认流程第 75 步全部通过。均使用同一 DX12 独显。两个回放窗口均已退出。
- 隔离 desktop_replay 默认流程在同一 DX12 独显通过，覆盖组内剪切取消、跨层粘贴、旋转、斜面、窗洞、普通及带分点的连续墙体、保存重开。记录 qa-20261222-183939 在第 3 次初始化恢复。窗口回放是合成输入，未启用插件和额外大选区分支。确认剪切只在内存测试工程执行。

## 编辑范围内复制粘贴与整组复制

- M12 核对 views/viewport/clipboard.py、tools/paste.py 和快捷键释放事件。原生 Ctrl+C 记录当前文档修订、编辑路径、选中原始元素与预览边。Ctrl+V 单击放置后复用正常复制事务。复制、悬停和 Esc 不写入历史。前视图原先误落到 Y=0，改为通过原参考角点的竖直面。
- M13 复现普通组复制被叶件检查拦截。工作台整批复制及确认重排允许复制由独立网格组成的组，按原层级逐项检查成员、图层、贴图、放置和容量。普通配方、插件、共享定义和受保护成员的限制保留。独立组副本重开后推拉，原件不变。
- 连续建筑已接入粘贴定位图片、续排、封组、复制组、缩排和重开选面。当时只测内存文档及无窗口输入。跨范围放置、原位粘贴和剪切进展见上节。跨文档和系统剪贴板传输仍待补。

## 独立片旋转、转角涂装和路径跟随

- M10 复现 Q 强制要求 Ctrl。独立片直接旋转使用观察到的放置、版本和选区，沿世界轴旋转并检查同一网格内整圈净空。验证第二实例、辅助对象、负角倾转、尺寸、定位失效、邻面和穿越拒绝。未引入 Qt 自动折叠。
- M10b 对带洞、双面定位贴图的独立片复现了预览拒绝。旋转与复制复用 carry_positions，核对每个原始顶点的贴图漂移，隔离未选片。
- M11 对错半边的贴合复制复现了续排失效。单面、整片和多来源都经确认从复制前的历史重排。实测冲突无写入，原操作可重试，撤销、重做和重开后短边仍可选。
- D16e 对照 core/texture.py 的 continuous_maps。B 取样图片后从原始面沿可见软边展开，逐步核对两端图案。验证斜切、预选限制、背面、硬边、孔边和多面共边。D8b 按 core/sweep.py 浅转角的法向范围恢复自动柔化，沿用原始和存储后的几何验证。
- D14b 复现地形起伏只画半径圈。选定地形后按世界坐标逐点计算高程，预览复用提交的存储检查。界面事件核对半径中点的抬高，内核比对每条变动的边。剖切用绑定后的工作台绘图快照复核。
- 连续建筑在前批重开后继续旋转、推拉、跨转角贴图、绘制折线、路径跟随、错边阵列、带贴图旋转和地形起伏。全部来自无窗口输入，未对桌面显示或 Alpha 包作验收。

## 隐藏线和可见侧贴合

- S21 在相交检查中核对隐藏边的实际参与方式。只放行原始和存储坐标下完全一致的端点相接。隐藏边重叠、切分、近点吸合及 T 形接触仍拒绝。可见共边可以紧邻隐藏边选中，双击包括两侧面，关联移动仍检查全部入射线。
- 同一建筑继续复用补面后的轮廓，隐藏一边，沿可见侧贴合复制、续排、确认缩排，核对撤销、重做和重开后的共边。另验独立组和共享定义，失败时不留下前面几份副本。

## 跨网格组件和局部补面

- S18 将外层多选按原网格和句柄一次提交。新组件沿用合并时的精度、边属性和双面贴图检查。仅显式选齐边和面才完整迁入，原件受尺寸或外部引用约束时整批失败。复现了临时预览 ID 无法直接寻址，改用事务别名，验证只读预览与提交一致。
- S19 先复现空洞断一条边后外围面消失，再补齐空洞和相反环向内嵌面的处理。兼容定位可跨共面缝保留。保留的散线仅在同一网格且两端共面时允许穿过该面自身的拾取遮挡检查。移动和其他遮挡仍按原限制。
- S20 在连续建筑重开后复现柱顶吸附使地面双击误选整件。选择时复核首个可见面。以同一项目继续完成跨网格制件、画内框、确认擦边、撤销重做、重开与局部点选。仅工作台无窗口输入，桌面鼠标待验。

## 局部复制和封组保留隐藏边

- S17 对照 MakeGroupCommand 的边标记保留逻辑。可见面的拾取和移动许可分开判断。选区范围计入外圈原顶点，预览线排除隐藏边。在已有组内仅允许分离阵列带入隐藏边。局部封组与组件制作按所选面的实际边界复制，保留未选邻面的共边。关联移动、擦除隐藏边和接合仍受保护。
- hidden_boundary 测四边全隐藏的面、共边、单边恢复和原子拒绝。连续建筑初次使用的绘制点吸附到了柱顶，已移至空地并断言铺砖高度为零，后续从原边端点计算鼠标位置。对比组前后、撤销、重做以及 FM 重开的隐藏标记与同一项目的图片、尺寸和场地。

## 相邻原件的贴图和阵列重排

- S16 用双面定位的矩形贴到转过 90° 的同组成员复现属性冲突。复用组内刚性复制的坐标换算，保留接合目标的局部坐标，重算传入贴图的梯度和偏移。按最大支持图片尺寸核对每个原顶点，容差为半个像素。包含孔边、镜像、双面和 FM 重开。保留原有层、锁定、曲线、相交和标注检查。
- M9 在连续建筑上铺砖时复现接合原件后无法缩排。旧补丁已保存原件，事件合成未区分原件与早前生成的副本。按两个阵列的实际差异报告恢复的原件，选区只跟随本轮复制结果。两次确认重排分别恢复两个原件，检查权限、碰撞、撤销逆事件及重做，原文档只产生一次提交。见[检查表](desktop-interaction-audit.md)。

## 尺寸混选与框选

- D12e 按 tools/select.py 使用可见尺寸线框选。按 tools/move.py 的 gather_dimensions 和 core/history.py 的组合命令复核，只在两个绑定点一起随动时省去偏移更新。预览按实例和原顶点判断，提交时复用内核存储后的端点，复核文字和几何。测试包含不同网格、重叠实例、洞边和连续建筑重开。
- 删除先核对原修订的尺寸行和选区，剩余绑定按压缩后的行号更新，混合操作共用一项事务。工作台无窗口输入和内核结果见 D12e。当前只在文档外层混选尺寸，含尺寸的复制和旋转未开放。

## 线性尺寸编辑

- D12d 对照 core/history.py 的 MoveDimensionsCommand、EditDimensionTextCommand 和 DeleteDimensionsCommand。原生尺寸之前仅绘制，工作台没有保存对应行号，面板也没有收到尺寸。现在先以 FM 原始顺序编号，再按剖切、可见和锁定状态决定能否编辑。文字拾取与显示共用旋转方向和中心。对照 E 擦除发现带散网格时走独立分支，已补齐尺寸拾取、标记及确认。
- 复用 formo_core 的尺寸投影、存储精度检查和可逆行移除。历史只记录变化的文字、坐标或移除行。校验锁层、行号、删除权限、展开后的文本预算与重开。native_dimension_panel 在中英文面板切换自动读数、改字、取消和确认删除。原生编辑限外层工作台独立事务。下一步核对混合选区，特别是已由几何移动带动的尺寸端点。无窗口输入与内核测试见 D12d。

## 引线、辅助对象和几何体混选

- D12c 对照 tools/select.py 和 tools/move.py 的组合命令。视口加选、减选、框选和擦除分别收集引线、辅助对象和几何体。几何移动或辅助对象移动时按世界位移更新所选文字端，保留原锚点。混选复制会拒绝整次操作。删除确认同时绑定会话、修订、选区及引线编号和文字。
- 末尾的 edit_leader 仅允许工作台追加到对应的移动或删除，不开放给插件。document/loose.rs 识别带引线的整件平移，继续校验贴合与重叠。检查引线行、锁定图层、原尺寸引用和删除权限。native_leader_mixed、mixed_leaders 和 continuous_room 使用合成数据与无窗口工作台输入，覆盖中英文按钮、预览、撤销重做与 FM 重开。普通桌面鼠标操作待验。

## 带柔化边的局部复制、交互标注和剖切盒名称

- S15 在散网格、组内和跨成员接触时曾因任一条柔化边返回 join_conflict。topology/join.rs 在原有 split_edge_row 之后按端点映射追踪每一段的柔化状态，遇到共边逐段比对。新旧段的状态冲突时撤回整次复制。保留遮挡、曲线、隐藏边、来源、图层、尺寸和精度检查。scope_input_soft_edge、scoped_soft_seams 和 continuous_room 覆盖 M、Q、跨成员贴合、共同区间切分、缩排、撤销重做、重开与恢复硬边。
- D12b 对照 tools/select.py 的引线框选和 tools/move.py。表中行号只在当前修订有效，移动只改变文字偏移。一次删除核对所有编号和文字，按逆序删除并正序还原。此阶段 edit_leader 限独立工作台事务，后续混选见 D12c，重做删除仍需删除权限。多条标注的移动、删除与重开使用合成数据。Qt 的 _make_copy_builder 没有对引线构造副本。
- D11b 通过右键打开重命名时曾将名称按数值处理，仅保留 18 字并把逗号替换成小数点。名称改用内核的 120 字上限，草稿绑定会话、修订和盒号。egui 在派发 Escape 前可能已清除焦点，原逻辑会把失焦误当提交。drafting.rs 让刚失焦的输入框优先取消。native_section_box_rename 走视口菜单、面板、确认、取消和填充子菜单，复测模型历史和重开。

## 带定位贴图的组内复制和阵列

- S14 用普通工作台输入先复现已定位面在组内复制报接触冲突。沿 `CopyWithin` 和 `RotateWithin` 追到 `topology/join.rs`。沿用原位置和刚性运动，不改变既有接触、焊接和属性冲突规则。只在同一定义内为支持的贴图携带两个仿射行。逐角对照原面环和存储后的纹理坐标，允许的偏差最多为最大支持图像的半个像素。分割后再按存储面验证映射，跨成员合并、软边及未知属性保留原保护。
- scope_input_positioned_array 对同一贴图面分别做 M 平移和 Q 旋转，再续排、确认缩排、撤销重做、重开。rigid_copy_keeps_mirrored_uv 验证镜像放置，孔边十微米的偏差在高密度贴图上会被拒绝。

## 剖切盒拾取和跨窗格菜单

- 用同一组 12 条边绘制与拾取剖切盒。线段经过视图裁剪和透视投影，同距重叠的不同盒框不猜选。已有手柄时盒内右键保持目标。菜单绑定原会话、修订和盒编号，复用既有命令和删除确认。
- native_section_pick_frame 的首次回放未能重选可见框。补上入口后，native_section_menu_crosses 又复现了弹窗跨过分隔线后漏接点击。view_grid.rs 保持菜单归属，复测双视口切换剖切通过。native_section_context_actions 直接按菜单文字位置点击，检查了两种语言、取消删除、框隐藏、历史和 FM 重开。新增用例均为无窗口工作台事件回放。

## 纹理定位、默认材质和边线涂装

- 本轮从 [D16b、D16c](desktop-interaction-audit.md) 独立追踪原生右键、B、材质栏、局部拾取、编辑范围、历史和 FM。先复现内核不能识别定位请求、FM 不保存位置和 Alt 吸取默认后不能还原涂装。提交沿用工作台的拓扑句柄和单次事务。
- [内核测试](../rust/formo_core/tests/material_images.rs)覆盖失效句柄、双面分离、退化梯度、FM 12 重开、错版拒绝和图片移除保护。[输入回放](../rust/formo_workbench/src/selection_input_tests.rs)覆盖两侧和相邻面、两次 Esc、恢复铺贴、第二实例定位、跨网格选边，以及带定位的复制、阵列、封组和确认删除。连续建筑模型重开后拖动外墙红钉，对照图片、尺寸、引线与地形纵断面。DX12 离屏读回验证位移半个铺贴宽度后红蓝交换。未启动桌面客户端。
- 仅支持直接涂装的仿射映射。普通属性请求不得引入任意映射。修改拓扑支撑、合并已定位边界、附着到其他网格等可能破坏位置的操作保留拒绝路径。D16d 恢复共面取样及异面宽高、转角投影。brush_sample 检查跨对象的一步撤销、共边与反面。sampling_uses_world_planes 检查镜像坐标与垂直墙。Alpha 发行范围保持不变。

## 图片材质、选面涂装与离屏读回

- 复核原生材质库、B、Alt、工作台请求与图层权限，沿材质定义追到视口和 FM。材质库此前把所选面的所有者传给整件涂装。现将选面转为按来源网格的属性变更，同笔创建材质与图片。仅选点边、混合整件与局部或来源变化时不会退回整件。删除已存图片有独立确认和修订检查。
- [material_images](../rust/formo_core/tests/material_images.rs) 检查资源事务、预览、像素格式、权限、历史、坏文件和 FM 11。native_texture 验证选中正面、从背面涂相邻面、取样、M 复制、2x 阵列、封组、局部删除确认、撤销及重开。continuous_room 在带有纵断面的建筑上继续涂装外墙。输入使用内存 PNG，另检查 JPEG 与损坏输入。设备读回验证红蓝条纹、背面绿色及替换后像素。
- 见[操作说明](rust-standalone.md#为面添加图片材质)。使用网格局部平铺，图钉编辑见[检查表 D16b](desktop-interaction-audit.md)。未测试系统文件对话框、普通桌面、干净系统或发行构建。Alpha 发行范围不变。

## 地理路径、项目定位与纵断面的无窗口验证

- 从测量选择回调、项目位置表单、地形面板、Y 和 E 追到工作台命令、formo_core、事件、历史及 FM 10。保留独立测量记录与地形引用。编辑只允许工作台单步骤，删除路径与剖面分开确认，重做再次检查。剖面异步结果只交给对应文档、修订与当前路线。
- [site_survey](../rust/formo_core/tests/site_survey.rs) 对照 50 米路线的 4、9 和 14 米高程，南半球地形的 1251 米读数，毫米项目旋转坐标、跨分区拒绝、手动移动原点、校验失败无事件、原测点不随雕刻移动、空白站点、引用与重开。native_survey 验证模拟选择文件、项目位置表单取消、坐标命令、路径点取、定长、移动节点、E 取消、剖面过期拒绝和导出字节。continuous_room 在同一建筑追加剖面后重开。
- 只验证内存输入与离线代码路径。系统文件选择与导出对话框、窗口鼠标和干净 Windows 环境仍待验。未连接地名或底图服务。开发功能不改变 Alpha 范围。

## 地形七工具与等高线的无窗口验证

- 对照 tools/terrain.py、core/terrain_mesh.py、core/terrain_build.py、scripts/workbench_terrain.py 和旧工作台测试。面板与视口继续共用原有控件。新增 formo_core 单步工作台事务，FM 9 保留显示设置和多重分割映射。网格、起伏、测量与等高线建面、散线和辅助点高程、平台、投影均不需要旧服务。
- terrain_tools 验证网格数量、原始软边、预览、失败原子性、地形与来源分离、锁定、整组材质、切分后顶点尺寸从 1 米变为 1.25 米、一次事件、撤销重做与重开。native_terrain 通过面板和视口输入操作七项工具，等高距和显隐走工作台命令。连续建筑加入地形后复核尺寸与引线。
- 地形检查覆盖单个无孔三角网的平面覆盖和方向。投影必须完全落在地形内，隐藏、受保护或带 UV 的面拒绝雕刻。测量导入、坐标定位与纵断面见[检查表 D15](desktop-interaction-audit.md)。未启动真实客户端，Alpha 范围不变。

## 立体文字的无窗口验证

- 对照 core/text3d.py、tools/place_group.py、scripts/workbench_solid_text.py 与 tests/test_text3d_letters.py。原生“绘制”菜单沿用工作台编辑器。预览和提交调用相同的 formo_core 轮廓和贴面算法。文件包含完整字组网格及编辑设置，格式号 8。
- lettering 验证有孔与分离轮廓、斜放、零厚度、预览、重开、原组材质、尺寸保护和替换权限。native_lettering 走中英文对话框、顶面放置、编辑、取消、组内单字上色、撤销与重开。连续建筑测试在外墙增加“A座”，保留引线、尺寸并验证历史及重开后可编辑。
- 并行 part_tests 在 DX12 Microsoft Basic Render Driver 复现 0xc0000005，首次串行重测实际选中 NVIDIA。随后让三个离屏用例串行持有捕获设备，复用桌面选卡和硬件重试路径。FORMO_PART_SOFTWARE=1 两次均显示 Microsoft Basic Render Driver，FORMO_TRACE_NATIVE_ADAPTER 指定 NVIDIA RTX PRO 6000 Blackwell Workstation Edition 一次及默认一次均显示该硬件，四轮各 5 项通过。硬件额外 3 项颜色读回通过。只调整测试环境，未认定驱动根因。
- 更新 Windows GNU 桌面依赖许可清单，执行 scripts/rust_notices.py --desktop --check。未运行真实桌面和输入法，旧 Qt 立体字及部分复杂字体待复核。详见[检查表 D13](desktop-interaction-audit.md)。Alpha 范围不变。

## 引线文字的无窗口验证

- 对照 tools/text.py、tests/test_text.py、core/history.py 和 formats/igz.py。X、画布和面板共用当前文档的编辑入口。工作台单独确认删除，内核检查权限与图层，行号绑定修订。一次操作仅记录一行历史差异。
- native_leader 覆盖边长、洞口净面积、单位和小数点、多行文本、双击、M 拖动与预选、取消、Delete 与 E、旧确认、剖切和图层。leaders 检查预览、事件、拒绝路径、历史和 FM。连续房间追加外墙文字，重开后核对几何和标注。
- [D12](desktop-interaction-audit.md) 仅验证无窗口输入和内核。单条文字使用固定世界锚点。桌面鼠标、输入法和多视口联测待验。Alpha 范围不变。

## 截面和剖切盒的无窗口验证

- 工作台入口沿用工具箱与“截面与标注”。坐标、方向、填充和框线通过 edit_section 提交。删除由独立确认入口绑定会话、版本和目标，重做仍检查删除权限。原生插件不可借用。保存剖切状态需要 FM 格式 7，旧文件没有该状态时沿用原格式。
- 显示投影保持原三角形和边的索引。只在裁剪后的线段上拾取，截出的端点不提供顶点吸附。封口没有选中 ID。近乎平行的线段若两端都在平面外而其中一个落在容差内，限制在该端点，避免把交点外推到模型外。保留数组桥的输入行映射。
- 内核 section_cuts 检查带孔截面面积、尺寸、FM 重开、预览、撤销重做、授权、双重裁剪和容量回滚。工作台 native_section 和 continuous_room 走无窗口事件输入。part_tests 以 DX12 在 NVIDIA RTX PRO 6000 Blackwell Workstation Edition 离屏区分五种填充，关闭填充后可拾取背后的真实面。未启动测试客户端，桌面鼠标、跨窗格捕获和发行包均未验收。
- 限制见[检查表 D11](desktop-interaction-audit.md)。保留未编组和组件源图，不提供分组独立剖切。此次开发未扩大 Alpha 发行范围。

## 实体工具的无窗口验证

[工作台输入](../rust/formo_workbench/src/selection_input_tests.rs)从鼠标选择和编组开始，覆盖六种运算、中英文面板与确认框、预选、选区次序失效、连续合并、Esc、历史和 FM 重开。原先等待首件检查时会漏掉快速点击的第二件。现在只为本次检查暂存一个待选目标，取消和修订变更会清除它。确认绑定到原文档、修订、工具、编辑范围和有序 ID。连续建筑追加立柱封组、画矩形和推拉、切割体封组、相减、缺口与原墙检查、撤销重做、重开后进入结果组。

[事务测试](../rust/formo_core/tests/solid_tools.rs)验证授权、预览不写入、一步提交、撤销重做、共享定义所有者、标注、锁层、正反面材质、柔化与隐藏边、多组和重开继续运算。[几何测试](../rust/formo_core/src/model/topology/solids/tests.rs)覆盖接触、贯穿、空腔、九个旋转角度、体积和存储精度。初版两个错位方盒合并后有 12 个面，去掉原件之间同涂装的共面缝后为 10 个面。凹形斜面曾因入库舍入而无法再次参与运算。用原始角点恢复稳定支承，保留未裁剪顶点，重新读取后再做并集并核对原点位。仍拒绝不可靠净空、非流形、嵌套组、解析曲线、贴图与受保护数据。

本批工作台 428 项通过，44 项忽略。内核 516 项通过，7 项忽略。另跑 part_tests 4 项，其中 2 项为 NVIDIA RTX PRO 6000 Blackwell Workstation Edition 上的 DX12 离屏对比。API 3 项和 CLI connected_room 1 项通过。工具工作区、默认内核、WebAssembly 库及回放示例编译检查通过。WebAssembly 保留原有 set_scene 警告。独立调试构建未启动，未验收普通桌面或发行包。Alpha 范围不变。

## 倒角与圆角的无窗口验证

[工作台输入](../rust/formo_workbench/src/selection_input_tests.rs)经 Shift+F、视口拾取和现有面板进入同一工具。测试预选、先点边再定尺寸、拖动、取消、Ctrl 切换量法、段数、轮廓系数和顶点模式。同帧快拖原来按终点拾取而漏掉棱边，方盒仍只有 12 条边。按实际按下位置取边、松开位置定尺寸后，同帧和跨帧都得到 36 条边。另测跨网格、编辑组、第二个共享实例、历史和 FM 往返。连续建筑给扫掠出的柱子整圈倒角，并核对原墙。

[内核测试](../rust/formo_core/tests/bevel.rs)覆盖普通棱、斜棱柱、三棱交角、预设与自定义截面、锁层、双面涂装和标注。曾漏检完全藏在切除区内的孤线，已按原始及入库精度检查切削范围，保留远处孤线。预览和提交都限制解析曲线与受保护墙体。复杂交汇、自定义截面三棱交角、贴图及无法判清净空的情形仍受限。

本批工作台 425 项通过，44 项忽略。内核 506 项通过，7 项忽略。单独运行的 part_tests 4 项通过，其中 2 项为 NVIDIA RTX PRO 6000 Blackwell Workstation Edition 的 DX12 离屏对比。API 3 项、CLI connected_room 1 项通过。工具工作区、默认内核、WebAssembly 库和回放示例编译检查通过。WebAssembly 保留原有 set_scene 警告。独立调试构建未启动，普通窗口和发行包未验收，Alpha 范围不变。

## 沿路径扫掠截面的无窗口验证

[工作台输入](../rust/formo_workbench/src/selection_input_tests.rs)先验证 W 未能激活。接入预选、手动沿边、Alt 取外圈和拖动松开后，验证预览不改修订、回退、取消、组外隔离及组内提交。连续建筑以外墙竖边为路径新增立柱，检查历史与重开。原生工作台从可编辑拾取源取得站点，不请求旧服务。提交时重新绑定文档修订、编辑范围和原网格句柄，使用一次 `edit_topology` 和已有接触处理。

[内核用例](../rust/formo_core/tests/follow_me.rs)验证预览与提交、直角接缝、带洞截面、原路径边复用、双面材质、锁层、尺寸引用、闭环、穿越截面时的方向、跳边与分支、折返、内侧塌陷和自交。当前只支持独立直边截面和可完整复用的附加棱。曲线截面、旋转体、自动柔化及更复杂的附着未验收。

本批无窗口工作台 420 项通过，44 项忽略。内核 501 项通过，7 项忽略。单独运行的 part_tests 通过 4 项，其中 2 项为 DX12 离屏对比，适配器为 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。API 3 项、CLI connected_room 1 项通过。工具工作区、默认内核、WebAssembly 库与回放示例编译检查通过，WebAssembly 保留原有 set_scene 警告。未启动客户端，未验收真实窗口或发行版。

## 局部复制、阵列、删除与封组的无窗口验证

使用原始选区和修订句柄走 formo_core。M 或 Q 配合 Ctrl 复制，首个副本之后可外排或等分。Delete 和 E 只在具体确认后移除。Ctrl+G 仅在提取和分离范围完全一致时保留共边并封组。已有引用和双面涂装由内核校验。混合完整散网格和局部可以一起封组或确认删除，保留整件 ID 和仍有支承的边。阵列源发生切分时停止沿用原始行号。

连续建筑的工作台输入测试已从墙带、窗和邻墙门洞扩展到相接平台、连续推拉、局部复制、阵列、封组、删除和重开续改。同批补测整件与局部混选、辅助线和点、定北及具体移除确认。跨网格首批副本贴边后可继续阵列。在同一建筑上连续输入 2x、3x 验证只追加缺少的位置。等分阵列支持整数倍细分。在同一建筑上再将 3x 缩回 2x，核对确认前无写入及撤销重做。重排使用一条修订和一条净变更事件，失败时恢复原阵列。共享实例、尺寸、双面材质、图层和 FM 证据见 array_relayout 与 confirmed_array_relayout。普通圆、多边形、分段弧、扇形和自由线的独立轮廓已测编号、重开及封组保护。空选 M 支持辅助对象移动、复制和阵列，已核对边线优先和按下拖动。辅助对象预选支持多选、方向框选、右键、旋转、复制、阵列及删除确认，模型与辅助对象混选支持移动、旋转复制、阵列重排和同批确认删除。连续建筑追加混选复制、重开、推拉及顶面制作组件。单个独立网格可用 G 制作局部组件。保留来源坐标系，组件副本共享定义。追加组内选择、移边、分面、推拉、确认删除和共享组件编辑，核对旋转父组、重开、双面材质和尺寸路径。组内 M 和 Ctrl 复制与阵列使用同一局部拓扑事务。补测跨成员混选、同边多次分割、组件共享、确认后缩排、冲突回滚和 FM 重开。修复 Ctrl 连击加选第二个网格漏边。独立组内支持再封组和解组、空白绘制和闭合、共边移动与复制、局部旋转阵列、整片与局部同批确认移除。连续建筑追加平台副本再封组，逐层进入和退出。regroup 和 array_relayout 验证跨成员引用、双向历史、曲线序号、精度拒绝与缩排后恢复原 ID。组外共面表面不再挡住组内边，遮挡面仍阻止拾取。顶层独立组与共享叶组件可三点调整绘图轴。drawing_axes 覆盖选区、锁定方向、原有标注、已保存的嵌套共享拒绝、撤销重做及 FM 5 重开。连续建筑在平台解组前改轴，再核对共边。精确缩放新增外部推断基点，复用局部几何校验并保留相邻参照物。旋转对象仍沿局部方向缩放，无法精确保存的基点整笔拒绝。本轮增加组和单实例叶组件绝对倍率，按 S 使用当前局部轴。scale_exact 覆盖两个高度平面的存储间距、旋转成员剪切拒绝、嵌套组锁层与材质、组件隔离、尺寸、重置与 FM 6 重开。native_precise_scale 覆盖面板中英文重置按钮和控制柄，连续建筑在解组前补测平台缩放与撤销。多实例共享下的单独缩放仍未迁移。无窗口工作台通过 416 项，内核通过 496 项。DX12 离屏与选区测试在 NVIDIA RTX PRO 6000 Blackwell Workstation Edition 上通过 4 项。此前 Microsoft Basic Render Driver 首次并行报 0xc0000005，随后一次串行与四次并行均通过 4 项，原因未确定。没有运行普通桌面和回放客户端。此处结果不改变 Alpha 发行范围。

## 未编组选择与 M 键的无窗口验证

在基于 `53a04019` 的本地工作区构建 Windows x64 调试版，输出到独立目录。保留已有客户端。本轮未启动或操作桌面窗口，未运行发行包。下面的离屏结果与上一轮原生窗口回放分开记录。

- [工作台输入测试](../rust/formo_workbench/src/selection_input_tests.rs)通过 egui 输入事件驱动视口、快捷键和尺寸框。用 R 贴边画第二个矩形，空格切回选择，单击共边并按 M，输入 `250mm,0,0`。保存 FM 字节、关闭测试文档并重开，重新拾取同一条边，继续移动后撤销。文件往返在内存中完成。
- 同一组测试检查顶点、边和面移动、鼠标落点、拖动、Esc、撤销和重做。立方体顶面连续三次点击得到一面、该面和四边、六面和十二边。仅共用一个角点的两块面支持一起移动。同一网格中不相连的线段保持位置。编组后单击整组选中。
- [视口测试](../rust/formo_workbench/src/viewport_part_tests.rs)检查带孔面的内外圈、连续点击的重置与共享组件隔离。单独运行默认忽略的离屏像素测试，在 DX12 和 NVIDIA RTX PRO 6000 Blackwell Workstation Edition 上比较单击面、双击面、单击边和取消选择前后的像素，确认邻面未被误选。
- 锁定依赖的离线测试中，工作台 `--lib --features standalone,qa-benchmark` 通过 297 项，默认忽略 43 项。内核 `--no-default-features` 通过 463 项，忽略 7 项。`formo_api` 通过 3 项，CLI 的 `connected_room` 示例测试通过 1 项。Rust 工具工作区、`desktop_replay` 示例和 WebAssembly 库编译检查通过。WebAssembly 保留原有 `set_scene` 未使用警告。
- [使用说明](rust-standalone.md#共用点和边)列出当前约束。局部选区供 M 使用。未实现自动折面、局部删除或把部分面抽成新组。整件编组仍使用所在对象。

## 未编组网格接边与视图方块的开发机验证

基于 `53a04019` 的本地工作区，使用 Windows x64 调试构建。复测步骤见[共用点和边](rust-standalone.md#共用点和边)及[视图方块](rust-standalone.md#用视图方块环绕)。本次没有制作或替换 Alpha 候选包，也未做干净系统验收。

- 普通桌面窗口使用 `standalone` 和 `work-plane.fm` 副本。无选区和有选区时均可从方块开始拖动，移出方块仍可环绕，方块随视图旋转，选区不变。从右键菜单由平行投影切到两点透视，再恢复三点透视。后续两点透视俯仰时的焦点校正用 egui 输入测试验证。
- 原生窗口输入回放使用 `standalone,qa-benchmark` 的 `desktop_replay`。从角点向外画相邻矩形，确认一件、两面、六点。Shift+M 点共边中部，输入 `250mm,0,0`，检查共边的 X 坐标依次为 0、0.25、撤销后的 0、重做后的 0.25 米。斜面短边接到长边后可重开推拉。贯通窗、相邻墙落地洞、边界调整及重开续改也通过。早期回放曾暴露斜面转换残差和复制品重叠，另有高负载下漏点的中断。修正转换和独立副本的放置后，完整回放通过。两次窗口验证均使用 DX12 和 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。
- 离线测试使用锁定依赖。内核 `--no-default-features` 通过 463 项，忽略 7 项。工作台 `--lib --features standalone,qa-benchmark` 通过 289 项，忽略 42 项。覆盖尺寸端点、涂装、解组和冲突回滚、共用点边及亚毫米间距。另通过 WebAssembly 库编译检查，保留原有 `set_scene` 未使用警告。
- 同层直边接触可在原事务内接合。已有文件打开时不重建接触。显式批量命令保留输入连接关系。曲线、任意穿面和实体布尔不在本次验证范围。相交或依赖不明确时保留原模型。

## Alpha 集成审查

0.1.0 Alpha 在 M28（`ff618e3c`）冻结功能，面向 Windows x64 离线基础建筑建模。[交付清单](rust-standalone.md#独立候选包复核)列出干净系统、普通发行窗口和解压脚本的不同验收标准。[版本说明](standalone-release.txt)给出使用边界、反馈渠道、许可证和源码对应方式。首个 M4 及后续各次本地预览的实测记录保留在下文。

### 范围与结论

以 `origin/main` 的 `2c714726` 为起点，按生产调用链复核三组风险。核对代码、实际失败和修复后的测试分别留证。独立版不要求移除旧宿主、替换现有发布流水线或扩大全部插件能力。

| 风险与入口 | 复现或判断 | 处理与复验 |
| --- | --- | --- |
| 高，原生 FM、层级与历史 | 深度边界的装配能创建，重读时场景根多占一层 | `b95e19f4` 统一深度计数。[装配测试](../rust/formo_core/tests/assembly.rs)含最深合法层、再加一层拒绝、重开和撤销重做 |
| 高，尺寸与摆放精度 | 4,096,010 mm 位置原先存成 4,096,009.765625 mm。平移原点在 8,192 m 时，0.6 mm 请求实际移动 0.9765625 mm | `1410ff66` 在舍入前比较请求值。[回归](../rust/formo_core/tests/rotation.rs)涵盖默认朝向、局部长度和小位移。首轮扩大检查时又拦住合法的整批移回。经 `aeaf682f` 修正，无损中间平移按最终姿态校验标注和显示。尺寸、显示、解组、变换合计 67 项通过 |
| 高，工程保存与恢复 | 同长度的更新可被旧窗口覆盖。两个独立的恢复存储可同时操作活动副本 | `b5c922e7` 对打开字节记录摘要，仅确认保存成功后刷新。写盘核对内容、文件身份和锁。冲突不动原件和旧备份，另存仍可用。恢复在领取时重验，失败释放，存活期间其他实例不可见。[实现及边界](rust-open-source-reuse.md#独立桌面保存与恢复) |
| 高，真实视口拾取 | 洞口角拖动可能变成整件移动，同对象前方遮挡仍能取到后方手柄。重叠独立面可按三角顺序误选 | `ff618e3c` 收紧真实支承与遮挡，`421f4d3a` 让推拉和偏移拒绝双重目标。[原生拾取测试](../rust/formo_workbench/src/viewport_native.rs)覆盖反序、重合、前后 0.5 mm，并保留单独草图与底面的区别 |
| 中，入口身份与产物 | 原生“关于”曾显示过渡宿主的版本和帮助地址。许可生成遗漏单独的上游声明 | `9d6c722f` 让桌面、CLI 及构建记录共用[产品版本](../rust/standalone-version.txt)，协议号和 FM 数据版本独立。重建锁定依赖的许可并加入 cfg_aliases 的 NOTICES.md，保留上游署名。字体工具 4.68.0 验证全部 30,926 个字符 |
| 边界，SDK 与运行依赖 | [桌面原生文档](../rust/formo_workbench/src/native.rs)与 CLI 均直连 formo_core。交互工具和 Rust WASM 命令由宿主分入口授权，默认不加载，写入另授 | 追踪首次读取、版本检查、失败回滚、撤权、订阅生命周期和历史。过渡服务仍用扩展，验证用的 Python 与发行运行时分列。MCP 的独立会话保存只允许显式给定的新文件 |

### 验证状态

- 本地集成批次 `alpha02full` 使用单客户端串行执行。内核 462 项通过、7 项忽略，Rust 工作区 55 项通过、33 项忽略。两种桌面构建各 271 项通过、42 项忽略。另选编译后插件用例 23 项、迁移和跨入口用例 1,504 项、DX12 轮廓用例 3 项通过。Web 编译检查通过。专项与常规测试可能重叠，忽略项未计入通过数。
- [PR #14](https://github.com/LeoSasion/formo/pull/14) 以 `4998255e` 导入截至本地开发提交 `73f4a1f1` 的同一 Git 树 `cd09a3614dab384f2f951a62fc1fbb6df3ea7932`。本页开发提交号用于对应本地记录。打包范围复核后保留完整代码、构建输入和测试，省去历史基准及截图 ZIP 与过渡宿主的 Linux 转换程序。Windows CI 用 `-Candidate` 检查源码包和二进制包的摘要，产物仅供本地复验。
- 开发机键鼠回放 `replay-95` 在 DX12 第二次初始化后使用 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。独立进程在系统搜索路径下运行，七个 Rust 示例显式加载。已核对建模、历史、保存重开、失效手势、插件查询和取消。回放结果不代替解压后普通用户窗口。
- [打包脚本](../scripts/package_formo_standalone.ps1)的 `-Candidate` 从干净提交生成二进制 ZIP、匹配的源码 ZIP 和外层摘要。新版 Windows 包以 `FORMO.exe` 启动桌面，`tools/formo-cli.exe` 启动 CLI 和 MCP。下文旧包测试记录保留原文件名。`info/BUILD.txt` 标识提交、Git 树和版本，`info/SHA256SUMS` 核对每项内容。[复核脚本](../scripts/test_formo_standalone.ps1)在隔离目录检查 CLI、独立 MCP、样板、故障回滚与指定插件。
- Windows 10 开发虚拟机上没有可用的第二套全新 Windows 环境。测试机已安装开发工具。干净系统的离线普通账户验收保持未签收。现有 PyInstaller 及商店分发仍独立，PR 和主分支检查不发布候选。不得为本轮验收创建发布标签或运行分发工作流。

## M28 接平和交换高低

`34aa98ec` 上，同一外墙三块凸面已为 450、250、200 mm。第三格上推 50、250 或 300 mm 均收到 `pull_depth`。现在在[同一条推拉路径](../rust/formo_core/src/model/topology/pull/terrace/relevel.rs)按实际支承及整列接缝重建变化的高度段，复用静止点与原分界。邻格高度是候选，提交时仍重验接触、净空、权限、标注及涂装。参见[命令](formo-api.md#接平和交换高低)和[插件](formo-plugin-api.md)。

- [内核用例](../rust/formo_core/tests/draw_path/local_pull/partition/terrace/relevel.rs)对照不同拉升次序、斜板、错层、T 形和整圈相交，逐环比较几何。以实际存储的每个角点判断 0.1 mm 最小非零高差。冲突属性、有标注的消失端点、受保护棱及途中孤边须拒绝。
- [同一房间](../tests/test_formo_model_corner.py)和[拆合来源](../tests/test_formo_model_relevel.py)对照 CLI、MCP 与编译后的 Rust 插件，含 `level_face`、越权、版本冲突、预览、提交、历史和 FM 重开。[原生回放](../rust/formo_workbench/src/desktop_replay_room.rs)在门窗调宽、分割和点边移动后，从 200 mm 接至 250 mm，重开接至 450 mm，再升到 550 mm、降到 150 mm。预览取消不落盘。
- 仍在原支承同侧，不能借接平穿过基底或消除无法解释的其他分割。该范围外的增强不进入本版。

### 同一角点的整笔耗时

在 Windows x64 GNU Release 上预建半径 1 m 的径向分区，从 400 mm 将一格降至 325 mm。每次从相同 FM 重新打开，计一条提交请求，另验所有顶面、事件、重开及历史。每组五次，取最快有效整次，保留[全部 40 项原始结果](../benchmarks/results/formo-core-snapshots/terrace-relevel.tsv)。旧版拒绝这些操作，只报绝对成本。

| 分区数 | 回到 400 mm | 越到 475 mm |
| ---: | ---: | ---: |
| 64 | 4.017 ms | 3.709 ms |
| 128 | 10.743 ms | 11.057 ms |
| 256 | 33.550 ms | 36.223 ms |
| 512 | 125.090 ms | 123.405 ms |

```powershell
cargo test --release --locked --no-default-features --manifest-path rust/formo_core/Cargo.toml --test draw_path measure_level_change -- --ignored --nocapture --test-threads=1
```

## 联动与成面发行验证

本地 Windows x64 预览 `dist/FORMO-Rust-5b0523ec.zip` 来自独立干净检出 `5b0523ec1f414f68151e04ee13ef5e27b2933458`，Rust 1.100.1 GNU release。文件大小 57,634,012 字节，SHA-256 `2D4A809468CF9721DB20713C21CF8E54E4CE8684E815DCA181FEDF83181221B5`。共 59 个文件，含 7 个可选 Rust 插件、BUILD 和校验清单。已按[打包脚本](../scripts/package_formo_standalone.ps1)构建并通过[解压验证](../scripts/test_formo_standalone.ps1)。

每行单独解压，用普通工作台窗口通过键鼠操作，逐笔撤销重做、保存、关闭。均未加载插件。PATH 仅含系统目录，实际使用 DX12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。启动采样依次为 77、78、78、78、78 个模块，未发现 Python、PyO3、Qt、子进程或 TCP 连接。开发机隔离运行，全新系统仍待验证。

| 存档 | 输入及动作 | 点 / 边 / 面 | 表面积 m² |
| --- | --- | --- | ---: |
| 斜框.fm | `inclined-wire.fm`，Shift+M 选右外边中点，输入 `250mm,0,0` | 8 / 8 / 0 | 0 |
| 斜板.fm | 重开斜框，用 Shift+J 成面，P 沿法向拉 223.6068 mm | 16 / 24 / 10 | 15.699032 |
| 联动.fm | [上版房间](#共角推拉发行验证)的续改.fm，先选交点取消，再向右移点 50 mm、锁 X 轴移竖边 100 mm | 67 / 112 / 46 | 212.310001 |
| 移面.fm | 重开联动，Shift+M 选 450 mm 的凸面，输入 `0,-50mm,0` | 67 / 112 / 46 | 212.485001 |
| 续推.fm | 重开移面，P 将该面推回 50 mm，M 将窗净宽由 1600 调到 1700 mm，连续两次撤销、两次重做 | 67 / 112 / 46 | 212.050001 |

发行 CLI 对每个存档执行 `read_meshes` 与 `inspect`。斜板保留上下两个带孔环的面，闭合单壳体积约 1.375 m³。房间三份存档逐次仅改动 3、4、8 个预期顶点。逐点核对位置与共用直棱的三段边，全部边表、面环和对象身份与原房间一致，门净宽保持 1050 mm。在 `dist/FORMO-Rust-5b0523ec-checks` 可用 `../FORMO-Rust-5b0523ec/formo.exe run --open 续推.fm 续推.json` 重读，按几何和拓扑对照 `续推.results.json`，重开需使用新会话的修订令牌。

整轮通过内核 451 项、SDK 55 项、额外插件检查 23 项、两种工作台配置各 263 项及单列授权和实际插件检查、Python 集成 1490 项，另验显卡轮廓 3 项。内核无默认特性和 SDK 的 Clippy 零警告，过渡绑定和工作台与上版警告无差异。开发用编译扩展另验源码指纹。

接下来要补相邻凸面同侧接平和改变高低次序。对[原房间](#共角推拉发行验证)的续改.fm 用本版发行 CLI 预览，拾取 (5.5, −0.2, 1.15) m 所在面，再拉 25 mm 成功。拉 50、250、300 mm 均返回 `pull_depth`，现有测试也限制了跨越相邻高度。间隙只剩 0.07 mm 的 49.93 mm 输入仍应拒绝。

## 联动移动和闭合边线成面

[原生移动](../rust/formo_core/src/model/topology/linked.rs)从 `74aac504` 开始在同一编辑图上移动顶点、指定边的两个端点或带孔面的全部环。[工作台](../rust/formo_workbench/src/viewport_native.rs)用 Shift+M 选中原始点、边或面。方向键锁世界轴，输入一个有符号长度或三个世界坐标位移分量。预览只画关联轮廓。实际提交在权威定义上检查几何，不通过时不写文档。[范围和误差](formo-api.md#联动移动点边面)。

原先的闭合线组可直接 `fill_profile`。对 1 m 正方形线组把右边向外移 100 mm 后，编辑历史保存在显式网格。旧命令在第三步返回 `not_wire`。现在用 [`fill_loops`](formo-api.md#闭合边线成面) 显式成面，保留有向边、顶点和历史。混排、孔在前、共线分点、倾斜和竖直面均有对照。开放链、分支、扭曲、自交、已有面、隐藏或软化的边线拒绝。普通 `fill_profile` 和显式建图的原语义保留。

### 复核发现与修正

- [几何验证](../rust/formo_core/tests/draw_path/linked.rs)重放四向交点、三面共边及孤边、带孔面和内部障碍。三角形内顶点靠近对面实边至 0.05 mm 曾漏检，现检查每个三角片内部的原边。由凸转凹时初始剖分会因面环首点而不同，现可用目标剖分回验全程。600 m 处角点位移 0.206 mm，取整前超过共面容差而存储后通过，已补请求终态校验。
- [拾取](../rust/formo_workbench/src/viewport_native.rs)回归覆盖约 12 像素短边、两条重合孤边在鼠标偏移 2 像素时吸附到同一中点，以及 20° 锐角。最后一例点在长边上，`74aac504` 会选短边中点，现比较屏幕间距。测试反序和不同对象。命中后按原始三维点复查重合，拒绝歧义。撤销重做丢弃旧定位并留在联动拾取模式。鼠标锁轴的提交位移再投影到指定轴。
- [真实 Rust 插件及 CLI、MCP](../tests/test_formo_model_linked.py)覆盖三笔移动逐步保存、重开续推、逐点不变检查、原引用、尺寸跟随、边色、正背材质、图层、镜像组件单件或共享修改。直接命令与 MCP 加载 WASM 后落盘结果逐字节一致。无授权、旧句柄与同批二次使用原句柄无事件、无部分更新。预览不写入，成功后逐笔撤销和重做。插件配方和桌面使用同一个内核。

### 窗口输入回放

`replay-93` 使用 DX12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。[普通发行窗口](#联动与成面发行验证)分开验证。

- [连墙房间](../rust/formo_workbench/src/desktop_replay_room.rs)延续偏移拉墙、开窗、相邻墙贴地门、调宽、分割与共角凸起。前视选点 (4, 0, 2.25) m 悬停取消，再移动 50 mm。按右箭头将右侧一段竖边移 100 mm，保存关闭重开。选外凸 450 mm 的面再移出 50 mm，P 推回 50 mm，M 将窗从 1500 调到 1600 mm。地面原分点、原对象、共角三段、7 个洞边手柄和门宽 1000 mm 保留。普通地面 343 步，既有分割地面 298 步。
- [斜板回放](../rust/formo_workbench/src/desktop_replay_inset.rs)共 671 步，附加了[带孔斜线框](../examples/model/inclined-wire.json)的移边、撤销重做和重开。右边外移 250 mm 后，重新选线框用 Shift+J 成面，P 拉 223.6068 mm。保存重开仍为 16 点、24 边、10 面。无界面读回为单闭壳，体积约 1.375 m³。首轮回放曾在已提交后要求工具空闲，与联动连续拾取冲突。已按实际操作加空格退出后再检查。

### 单点联动的整笔开销

在同一份已载入的显式网格上移动内交点 (20, 30, 0) mm，格宽 250 mm。每次从原 FM 独立打开，计时包含原生命令编码、`apply`、扫掠、精度与控制验证、提交和返回结果，计时后逐点核对未选顶点、边、环、单事件及撤销回原文件。排除样本生成、重读文件与桌面绘制。Windows x64 GNU release，Rust 1.100.1，Intel Core Ultra 9 285K。每个规模五次取最快有效整次，见[全部样本，单位 μs](../benchmarks/results/formo-core-snapshots/linked-grid.tsv)。新能力只报绝对成本。该规模下暂不进一步调优。

| 规则网格 | 点 | 边 | 面 | 最快整笔 ms |
| --- | ---: | ---: | ---: | ---: |
| 4 × 4 | 25 | 40 | 16 | 0.098 |
| 16 × 16 | 289 | 544 | 256 | 0.447 |
| 32 × 32 | 1089 | 2112 | 1024 | 1.504 |
| 48 × 48 | 2401 | 4704 | 2304 | 3.445 |

```powershell
cargo test --release --frozen --manifest-path rust/formo_core/Cargo.toml --no-default-features --test draw_path measure_linked_grid -- --ignored --nocapture --test-threads=1
```

## 共角推拉发行验证

Windows x64 本地增强预览 `dist/FORMO-Rust-f9428196.zip`，57,522,063 字节，SHA-256 `285B93F62ED6536629469E16C313D7B7FB1641698D970E22DFD0771778D4D7F3`。[打包](../scripts/package_formo_standalone.ps1)来自干净检出 `f9428196bd2c4c90b0db7a0a4e474d014ea9c489`，Rust 1.100.1，GNU release。57 个文件含校验清单及 7 个可选 Rust 插件。[解压复核](../scripts/test_formo_standalone.ps1)包括原生命令和插件的斜板等高、错层结果。

以下每行是在独立目录解压、启动普通 `formo_workbench.exe`，通过键鼠操作，再以发行 CLI 读取该次保存的 FM。工作台不附加插件，PATH 仅含系统目录。均使用 DX12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。各启动采样依次为 77、78、78、78、78 个模块，未发现 Python、PyO3、Qt、子进程或 TCP 连接。均核对撤销重做后保存关闭。全新系统仍待验。

| 结果 | 输入和操作 | 点 / 边 / 面 | 表面积 m² |
| --- | --- | --- | ---: |
| 立面.fm | 已开窗、开门的 `connected-room.fm`，在同一对象右半立面画七笔贯通线 | 55 / 88 / 34 | 209.980000 |
| 共角.fm | 上一行重开，先拉对角两格 400、250 mm，再拉与两格共边的一格 200 mm | 67 / 112 / 46 | 212.605000 |
| 续改.fm | 共角重开，第一格加 50 mm，窗由 1500 改到 1600 mm，转到相邻墙把门从 1000 改到 1050 mm | 67 / 112 / 46 | 212.310001 |
| 斜面.fm | `inclined-grid.fm`，俯视依次推拉上中、左中及中心格 447.2136、223.6068、335.4102 mm | 28 / 48 / 23 | 31.649621 |
| 续拉.fm | 斜面重开，推拉中心格 55.9017 mm | 28 / 48 / 23 | 31.844499 |

房间的原对象和轴系保留。共角沿深度方向从 0 经 200、250 到 400 mm，续改到 450 mm，每段只有一条边。斜面重开续拉只改四个顶点，原边和面环一致。复验文件在 `dist/FORMO-Rust-f9428196-checks`，在该目录执行 `../FORMO-Rust-f9428196/formo.exe run --open 续改.fm 续改.json`，对照 `续改.results.json` 的几何和拓扑。重开使用新会话的修订令牌。

[回放与内核](#多条接缝共用角点)从早一步的房间状态开始，最终开口尺寸与上表不同。两次回放使用相同显卡和后端。整轮回归通过内核 440 项、SDK 55 项、独立插件 23 项、两种工作台配置各 260 项及额外授权和插件检查、Python 集成 1485 项。另验编译扩展与显卡轮廓，开发依赖与发行运行环境分开统计。

## 多条接缝共用角点

九格从左到右、从上到下记作 A 到 I。旧实现 `4285f1f6` 在平板和[斜板](../examples/model/inclined-grid.json)上都拒绝 B→D 的第二笔，返回 `pull_contact`。D→B 同样失败。B→E→D 和 E→B→D 的第三笔返回 `pull_scope`。原有的 D→F→E 成功。前两块只共一个脚点，后两道接缝的侧壁又落在同一条棱上。直接放宽相邻数会把独立撞到角上的面也当成支承。

`4c9a9bf9` 从有向原边和已落盘的环恢复支承，经[共点邻接](../rust/formo_core/src/model/topology/pull/terrace/fan.rs)逐段核对所有入射侧壁。相邻扇区之间要有实际共边，闭合时首尾用同一端点，开放时两条端边不能重叠。分层接点按高度排序，在[同一编辑中](../rust/formo_core/src/model/topology/pull/terrace/level.rs)复用或拆分一次。只豁免已经证明的接触。独立面、无关接缝和自由边仍参与[实际扫掠](../rust/formo_core/src/model/topology/pull/sweep.rs)。控件会在存储后的网格再次验证。

- [内核用例](../rust/formo_core/tests/draw_path/local_pull/partition/terrace/corner.rs)覆盖 B、D、E 的 6 种次序和 8 组高度、反向边、不同环起点、剪切斜面、非矩形 T 形、四面汇合和中心四边均有接缝。三格等高得到 24 点、42 边、21 面，三种不同高度得到 28 点、48 边、23 面。重开后分别调高、调低，逐段核对共边使用数、顶面和其他分区的位置。原有孤立扇拒绝用例保留。
- 审查中复现了两处误接。开放扇区首尾指向同一射线但端点不同，原先能误认作绕满一圈。另一个样本在 600 m 高处，整圈拟合的高差通过检查，但共角的请求间距只有 0.095 mm，取整后约 0.122 mm。现按两条有限端边和每个接点舍入前后的局部间距拒绝。拒绝不发布事件，预览和执行均保留原 FM。
- [CLI、MCP 和实际 Rust 插件](../tests/test_formo_model_corner.py)沿用 `formo.solid.pull`。同一条 450 mm 竖边依次在 250 mm、150 mm 处拆分，原边引用返回三段，边色和图层完整。原端点仍唯一，尺寸仍为 450 mm。三格等高后从两侧分别升降，静止侧保留顶边与尺寸，侧壁翻转时交换正反面涂装。过期句柄、越权、锁层、后步失败、撤销重做、关闭重开及同输入存档均有对照。
- [连续房间回放](../rust/formo_workbench/src/desktop_replay_room.rs)在 `replay-89` 使用 DX12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。普通地面 278 步，保留既有分割的地面 233 步。沿用 8 × 6 m、厚 200 mm、高 3 m 的同一圈墙和地面，开窗、相邻墙贴地开门、改宽并重开。在外墙右半部用七笔 L 切出 4 × 4 分区。依次将对角两格向外推 400 mm、250 mm，再推共用两侧的第三格 200 mm。重开后第一格加 50 mm，继续用 M 改窗和门，最终净宽 1500 mm 和 1000 mm。两版均核对原对象、地面、七个洞边手柄、每段棱、历史和最终存档。[普通发行窗口](#共角推拉发行验证)另验。

**边界。** 仍要求同一可编辑对象内有可证明的平面支承、完整侧壁和共边。不能依据顶点坐标猜测跨对象连接。已有非零高差重新接平、交换高低、反向穿过支承及在共墙上开内环单列后续。点、边、面联动按同一工程继续验收。

### 高度共用一条棱时的成本

[可复测输入](../rust/formo_core/tests/draw_path/local_pull/partition/terrace/corner.rs)用半径 1 m、高 0.4 m 的等高扇区围绕同一竖边。单列两种成本。第一项为在已有绘图定义上生成全部编辑控件。第二项为一次原生 `apply` 降低一格 75 mm，含请求编码、验证和提交。查询、重建原始样本、读盘及撤销不计入这两个区间。检查每格都有控件、一次事件、几何数量和撤销后的 FM。没有将两项拼为端到端时间。

Windows x64 GNU，Intel Core Ultra 9 285K，Rust 1.100.1。先立基线 `4c9a9bf9`，再测试复用同一不可变网格中相同支承平面的邻接证明。按原脚点索引，缓存的环长度总和不超过一次面角记录总数。避免对本笔已经确认的相邻面重复收集远端豁免。两版交替按 A、B、B、A 顺序，每次每个规模 3 笔。下表均为 6 笔中最快有效整次，单位 ms。[全部原始微秒记录](../benchmarks/results/formo-core-snapshots/shared-corner.tsv)另含增加对照前的 9 笔摸底，单列 `preliminary`。两个指标均为内核结果，不能外推桌面帧率。

| 扇区数 | 控件原值 | 控件复用后 | 耗时节省 | 提交原值 | 提交复用后 | 耗时节省 |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 64 | 8.915 | 2.605 | 70.78% | 11.164 | 3.631 | 67.48% |
| 128 | 42.246 | 8.815 | 79.13% | 47.129 | 10.889 | 76.90% |
| 256 | 174.172 | 32.177 | 81.53% | 202.774 | 38.149 | 81.19% |

```powershell
cargo test --release --frozen --manifest-path rust/formo_core/Cargo.toml --no-default-features --test draw_path measure_shared_spine -- --ignored --nocapture --test-threads=1
```

## 缩放发行验证

Windows x64 本地预览 `dist/FORMO-Rust-d2bd5265.zip`，57,435,855 字节，干净检出 `d2bd52653b2466c42235e37454039390bbb80d57`，SHA-256 `E5AA841FC648994A0D8D316A81FE82ACF89B0AE083F48F3272B050CB2D725C78`。Rust 1.100.1，GNU release，含 7 个可选 Rust 插件。使用[打包脚本](../scripts/package_formo_standalone.ps1)和[独立解压检查](../scripts/test_formo_standalone.ps1)核对构建记录、文件清单、示例、独立命令与插件结果。57 个文件含校验清单。此处固定单件缩放，后续开发中的共角编辑另验。

用普通的 `formo_workbench.exe`，两次均重新解压到独立目录，使用隔离的应用目录和仅含系统目录的 PATH。未向工作台加载额外插件。用窗口键鼠操作，分别验证一步撤销、重做、保存和退出。两次实际启动均记录 DX12 独显 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。启动后一次采样分别有 77 和 78 个模块，均未见 Python、PyO3、Qt、子进程或 TCP 连接。这是开发机隔离运行，全新 Windows 装机仍待验。

| 输入与操作 | 重读的局部长宽厚 | 面积与体积 | 世界原点 |
| --- | --- | --- | --- |
| `inclined-profile.fm` 副本，俯视，S 左上边中柄，`1.25,1.5,2` | 5 × 3 × 0.5 m | 38 m²，7.5 m³ | (1, 3.075, 0.9) m |
| 第二个进程重开前一步结果，S 右面中柄，Ctrl 中心模式，`0.8` | 4 × 3 × 0.5 m | 31 m²，6 m³ | (1.5, 3.075, 0.9) m |

包内 CLI 复核单闭壳、绕向、原对象身份、轴系、原边和面环，世界中心均为 (3.5, 4.125, 2) m，各轴误差小于 0.0001 mm。复验文件存于 `dist/FORMO-Rust-d2bd5265-checks`。在该目录执行 `../FORMO-Rust-d2bd5265/formo.exe run --open 重开中心缩放.fm 重开中心缩放.json`，对照同名 `.results.json` 内的查询结果。重开产生新会话，修订令牌按当前会话读取。

## 单件局部缩放

原生 `scale` 从原模型读取局部框，按指定比例固定锚点，保留文件里的正交摆放。命令、工作台和 [Rust 插件](formo-plugin-api.md#缩放一个独立对象)走同一批处理。缩放保留真实轮廓和显式网格的来源链。共享摆放、容器、非正倍率和会使圆柱变成椭圆的输入拒绝。过渡 Python 宿主始终拒绝该步骤，批内刚建的对象同样处理。

三路只读审查后用实际命令和视口事件复现并修正以下问题。

- 三角形底面原 Y 标注长 1 m。同批先缩放 X 再拉伸时，末点曾改绑到 0.5 m 高处。首次暂存轮廓时沿用原顶点映射，正反向拉伸和重开均保留底点。带孔乱序线框成面后只在已证原环一致时复用原有向边序。
- 远坐标极薄三角面及四面体缩小时曾翻转，逐点误差仍小于 0.05 mm。逐面验证法向，按真实闭壳分别检查有向体积。单根斜线、线内分点和每条非零轴也不得压成同一坐标平面。斜面洞边和推拉面原本能继续操作时，若缩放会丢失控制则整批拒绝。
- 俯视点右柄曾同时改变高度，同帧松开再按下会换到另一端。现在正交视图只提供可见方向并优先完成已开始的拖动。距原点 1 km 的 2.5 mm 短边拖到 125 mm 时，旧倍率 51.225 会得到约 128.06 mm。改从模型读固定点和跨度，按所在视口一像素 0.36 mm 的上界验收。

[内核专项](../rust/formo_core/tests/rotation/scaling.rs)覆盖首次显式引用和紧凑旧句柄、缩放后改高、正反标注和断言失败无历史。另有[斜面推拉](../rust/formo_core/tests/draw_path/local_pull/partition.rs)及[双洞](../rust/formo_core/tests/draw_path/punch/slide.rs)对照。原生 CLI、真实 WASM 命令和 MCP 在同一带图层、材质、尺寸的[斜板](../examples/model/scaled-profile.json)上得到字节相同的 FM。检查预览、越权、过期修订、后步失败、单次撤销重做及保存重开，见[跨入口脚本](../tests/test_formo_model_scaling.py)。

桌面 `replay-88` 使用 DX12 独立显卡 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，现有连墙及插件流程通过。[旋转与工作平面输入序列](../rust/formo_workbench/src/desktop_replay_rotation.rs)共 256 步，末 46 步包含 S、Esc、三轴数值、撤销重做、保存和两次重开。板长 4 m 改成 5 m 后绕中心缩回 4 m，宽 3 m、厚 0.5 m。此处为带输入回放的真实窗口，普通发行包和全新装机另列。

整轮通过原生内核 430 项、SDK 工作区 55 项、已编译插件专项 23 项。两种工作台各 260 项常规及各 2 项授权检查，原生另过 14 个实际插件、工具与观察器场景。常规命令分别忽略 4、33、42 和 42 项，专项有重叠。集成 1,476 项、项目环境扩展 `81d242476cc48099` 冒烟 11 项、DX12 轮廓 3 项通过。Web 检查仍有 `set_scene` 既有警告。工作台和过渡扩展 Clippy 与前次 154 和 89 项一致，SDK 无警告。

## 斜面矩形与旋转发行验证

从独立检出的干净提交 `1348853dd1e3c81e3fd309da29639bd675894213` 构建 Windows x64 GNU release，Rust 1.100.1。包 `dist/FORMO-Rust-1348853d.zip` 为 57,375,297 字节，SHA-256 为 `12AF6317BCD6C0ECDBEF8857F39F5B3C68AF4D07F15C1855B5CB6BAE52B4F54B`。共 54 份内容和 1 份校验清单。按[随包回归脚本](../scripts/test_formo_standalone.ps1)核对版本、配方、7 个可选插件及文件。保留前版基线。此包未含 S 局部缩放。

四次分别解压、逐项校验和启动普通发行窗口，均未加载插件。每个进程只使用系统搜索路径，独立数据目录，无源码或编译环境路径。通过窗口键鼠和数值框完成下表，每项确认后检查 Ctrl+Z、Ctrl+Y 再保存。四个窗口均报告 DX12 独立显卡 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，正常退出 0。模块抽查分别为 77、78、78、78 个，未发现 Python、Qt 模块、子进程或 TCP 连接。首个窗口图像采集工具初始化失败，重新连接采集工具后在原进程完成验证。验证环境为隔离运行的开发机，全新 Windows 仍待独立核验。

| 窗口文件 | 实际操作与随包 CLI 复读结果 |
| --- | --- |
| 斜面绘制.fm | 以 `inclined-sheet.fm` 副本起步，R 在面内按 ↓，捕捉左下角，向左上输入 1250 × 1000 mm。独立新面面积 1.25 m²，原板 8 m²，法向均为 (0, −0.6, 0.8) |
| 斜面续拉.fm | 重开上一步，P 沿新面拉高 250 mm。闭合体积 0.3125 m³，表面积 3.625 m²。随后在原板上锁水平、中心画 1000 × 500 mm，得到 0.5 m² 独立面。原板四角、拓扑和身份未变 |
| 斜向旋转.fm | 重新复制原板，Q 在板内点取中心和参考方向，输入 37.125°。矩阵与绕原法向的旋转对照，每个分量绝对差小于 1e−15，局部四角未变。自由点由鼠标选择，未假定精确中心 |
| 旋转续拉.fm | 重开旋转结果，P 推拉 400 mm。摆放和对象身份保持，单个闭合壳，体积 3.2 m³，表面积 20.8 m² |

复验目录 `dist/FORMO-Rust-1348853d-checks` 含 4 个 FM、4 份同名查询和 4 份响应。在该目录运行 `../FORMO-Rust-1348853d/formo.exe run --open 斜面续拉.fm 斜面续拉.json`，将 `results` 与 `斜面续拉.results.json` 的对应字段比较。四份均已独立重跑，所有结果相同。

## 工作平面与支承面分离

基线 `f7c48911` 的 CLI 对 [工作平面配方](../examples/model/inclined-profile.json) 返回 `invalid_request`。本轮为 `rectangle` 增加可选的 `plane`。通过原有矩形和摆放在最终位置创建，方向和精度检查在提交前完成。未新增网格类型和文件格式。原生入口按已有 FM v1 和 v4 规则保存。未指定平面的旧配方仍可用。

[DX12 桌面回放](../rust/formo_workbench/src/desktop_replay_rotation.rs)共 210 步，其中包含前一阶段 107 步。设备为 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。从空白文件画 4000 × 2000 mm 板，按 Q 绕 X 轴转 30°。按 R 以 ↓ 取参考面，在左下端点向外画 1250 × 1000 mm 独立板。保存、关闭、重开，以 P 拉伸 +250 mm。回到原板内部起笔，改用水平面，中心画 1000 × 500 mm。逐个核对每个角、法向、构件数、源面和存档。按确认逐步撤销重做，比较排除相机差异后的文件字节。

| 阶段审查项 | 复现结果与修正 |
| --- | --- |
| [支承面](../rust/formo_workbench/src/viewport_native.rs) | 面法向 [0, −0.00002, 1]。R 先按 ↑ 再点底边中点，向内输入 1 × 1 m。修正前原板从 1 面变为 2 面。改取实际命中三角形的本地法向和摆放。原板保持 1 面，独立对象使用世界 Z。 |
| [键入尺寸](../rust/formo_workbench/src/tool_values.rs) | 从世界 X = 1.01 m 的端点起笔，不移动鼠标输入 2 × 1 m。修正前新板最小 X 为 −0.99 m，原因是显示坐标略小于原始端点。当前光标和首点均使用精确吸附结果，最小 X 为 1.01 m。两项同一回放先失败，修正后保存重开仍一致。 |
| [换轴预览](../rust/formo_workbench/src/viewport_plane.rs) | 两个法向的投影长度是 0.1 ± 10⁻¹⁰，转成单精度后无法区分。旧预览一个角点在 Z = 1.7424 m，提交却在约 −0.00475 m。预览和正方形推断改用与提交相同的双精度绘图基。两侧四角均复验。 |
| [精度与历史](../rust/formo_core/tests/rotation/plane.rs) | 8192 m 处边长 200 mm 的斜转方板有两个角超差约 0.18 mm，包含先建方盒的整笔命令失败，无事件。相同位置上 200 mm 宽且 X 跨度为零的竖板能建、能存。零轴、近共线、小偏角和极端比例单列验收。 |
| [多端对照](../tests/test_formo_model_workplane.py) | 6 组工作平面，各用 CLI、原生 MCP、编译的 Rust 插件复核权限、冲突、失败不发布、单步历史、重开后的坐标轴和八个角点。过渡宿主拒绝不可表示的斜向请求。另验四个输入方向与两种中心模式下的正反拉伸。 |

对比上轮回放的 FM 中原型、边面、材质和摆放，只在壁龛、单窗和双窗各有 24 个坐标值变化，最大差约 0.000239 mm。以 X = 2.8 m 为例，键入尺寸直接投影后，从 2.8000001907 m 变为 2.7999999523 m。未改动分区拓扑。上述窗口路径为开发构建输入回放。普通发行进程见[发行复验](#斜面矩形与旋转发行验证)，全新 Windows 系统另行核验。

全量回归通过。内核 418 项（另 4 项标记忽略），SDK 与命令 55 项（另 33 项忽略），另跑编译后的插件 23 项。独立和过渡桌面各 257 项（各 42 项忽略），两种宿主各另跑授权 2 项，独立桌面另跑真实插件套件。集成 1,474 项通过。项目环境扩展 `d3e5a83a518bc98f` 另验 11 项。内核与 SDK 的 Clippy 为 0 条警告，桌面 154 条和过渡扩展 89 条均无新增。Web 编译通过，仅余原有 `set_scene` 未使用提示。真实 DX12 下三项轮廓回归通过，设备同上。

## 倾斜法向与远坐标定轴

对照基线 `bf0c505b`。该发行版识别 `"x"`、`"y"`、`"z"`，四个非零向量和零向量均在读请求时被拒绝。新增 [三维方向](formo-api.md#绕任意方向旋转)沿用原有摆放、批量命令和历史。纯轴向旋转继续走原有精确换轴。对斜向单位向量复用 Sculta 的正交参考向量和内核的坐标系合成。没有把旋转烘焙进局部顶点。

| 复核 | 原因与验收 |
| --- | --- |
| [轴、支点和嵌套实例](../rust/formo_core/tests/rotation/direction.rs) | 支点 Z = 32,768,000.8 mm，转 180° 产生的目标 Z = 65,536,001.6 mm。过早量化支点会把 1.6 mm 误差隐藏在通过检查的结果中。现在超差时整批失败。绕 [1, 1, 1] 转 ±120° 的子件不再被约 10⁻¹⁶ m 的舍入残差拦截，120.000001° 的真实细小位移仍受检查。 |
| [原生桌面拾取](../rust/formo_workbench/src/viewport_native.rs) | 距原点 1 km 的局部斜边在 X、Y 上各延伸 10 mm。修复前拖动定轴得到 (0.7074518, 0.7067616, 0)，点选斜面的法向为 (0.7067616, −0.7074518, 0)。两个回归均先失败。现由[只读绘制数据](../rust/formo_core/src/model/document/display.rs)取得命中边的原始端点和局部法向。另验镜像实例、裁剪与共享定义的编辑限制。三个用例均通过。 |
| [按键与指针回放](../rust/formo_workbench/src/desktop_replay_rotation.rs) | 在 DX12、NVIDIA RTX PRO 6000 Blackwell Workstation Edition 上完成 107 步旋转回放。斜板先绕 X 轴转 30°，Q 点选斜面，沿法向再转 37.125°，保存重开，P +400 mm。重开后与[同参配方](../examples/model/directed-rotation.json)的局部网格一致，八个角点各坐标的最大差低于 0.000001 mm。另跑连续墙带、相邻门窗和 625 步分区回放。 |
| [命令与插件](../tests/test_formo_model_rotation.py) | 以独立旋转公式核对三条坐标轴和三个方向向量。原生 CLI、原生 MCP 和编译的 Rust 插件共用同一事务，核验共享、镜像、材质、尺寸、冲突、权限、整批回滚、单步撤销重做与文件重开。 |

[拾取依据](../rust/formo_workbench/src/viewport_rotation.rs)只在当前绘制快照有效。几何和三角索引按定义共享。通过原始端点、中点和局部面法向确定几何基准，普通鼠标指向的自由位置仍受像素和视口投影精度约束。坐标差是同一配方的数值对照，不代表鼠标的定位精度。此轮为本地开发构建及回放，上一发行包未包含本项。

全量回归使用锁定依赖。内核 414 项通过，4 项忽略。SDK 工作区 55 项通过，33 项忽略。另跑 23 项编译 WASM 验证。独立与过渡桌面各 254 项通过，42 项忽略，各补两项授权。独立桌面再验 14 项插件场景和 3 项 DX12 轮廓。原生、模型、插件和过渡宿主集成共 1467 项通过。项目虚拟环境更新后回验 11 项。内核无默认特性与 SDK 的 Clippy 无警告，桌面 154、PyO3 89 项与此前逐条一致。Web 构建检查通过，仍有原有 `set_scene` 未使用提示。

## 三格与旋转发行验证

固定干净提交 `bf0c505bd229668633f693678100176f53c235ba`，Rust 1.100.1，Windows x64 GNU release。本地包 `dist/FORMO-Rust-bf0c505b.zip` 共 57,315,797 字节，SHA-256 为 `2E9FAA0A599976EA246AC67D849506986412B3BF6C3B65753EA16D78045E7E97`。包内 49 份文件与一份清单，解压后[包内检查](../scripts/test_formo_standalone.ps1)通过。七个可选编译插件按需加载，普通窗口未加载插件。此版未包含后续任意方向向量输入。

四个普通 Windows 发行进程分别解压，逐项复查清单，使用随包文件的副本。以窗口键鼠操作、数值框和 Ctrl+Z、Ctrl+Y 确认每一笔，再按 Ctrl+S 保存、关闭。进程均退出 0。真实 DX12 设备均为 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。进程抽查分别有 76、76、77、77 个模块，无 Python 或 Qt 模块、子进程和 TCP 连接。开发机隔离运行，没有验证全新 Windows。

| 模型 | 发行窗口实际操作 | 编辑件点、边、面 | 编辑件表面积（m²） |
| --- | --- | --- | --- |
| 三格接平.fm | [九格斜板](../examples/model/inclined-grid.json)中排左、右、中各 +223.6068 mm | 24、42、21 | 29.789376 |
| 三格续推.fm | 重开接平结果，中 −55.9017、右 +111.8034、左 +55.9017 mm | 28、48、23 | 30.723393 |
| 旋转板件.fm | 在 `flat-panel.fm` 点选平板，Q 取左下角与右下角，轻按 Ctrl，键入 37.125°，再 P +400 mm | 8、12、6 | 20.800000 |
| 副本分区.fm | 重开旋转结果，选中副本顶面，R 画内矩形，P +150 mm | 16、24、11 | 21.189085 |

每笔三格推拉用同一路径的上次命中重新取得面与版本。原生命令和 `formo.solid.pull` 各一次事件，同输入的输出文件完全相同。与桌面对照，场景仅相机和视图有别。逐文件核对九个不同顶面、实际法向高度、保留的左右两块底面、共墙上下段及面积。外部面积复算初次把右格宽度当作左格，按实测 1.25、1.25、2.5 米分段重算，并增加底面位置断言。两个文件均符合预期。

旋转副本和原板的网格与[同参配方](../examples/model/oblique-placement.json)逐点、逐边、逐环一致。另对同一源板用 CLI 和 `formo.example.rotate_instances` 旋转，两个文件完全相同，方向和原点与窗口副本一致。重开续画后两件 ID 不变，三条射线分别命中 550 mm 内顶、400 mm 外顶、0 mm 原板。原板保持 4 点、4 边、1 面。按实际内矩形周长复算新侧壁面积。

四份 FM、查询与结果在 `dist/FORMO-Rust-bf0c505b-checks/`。在该目录用包内 `formo.exe run --open 副本分区.fm 副本分区.json` 复查响应的 `results`，与同名 `.results.json` 对照。

## 斜向摆放与继续绘制

复核基线为 `3c87a8fc`。旋转既有对象只改变摆放。共享组件继续复用同一局部定义，[普通板件的副本](../examples/model/oblique-placement.json)拥有独立几何。摆放保存原点、方向和镜像。斜向摆放使用新的 FM v4 标记。纯轴向摆放保留原有整数方向列和 v1。未改建模协议版本，未引入其他插件运行时。

| 检查 | 输入及先前结果 | 当前验证 |
| --- | --- | --- |
| 公开命令 | X 37.125°、Y −12.5°、Z 45° 和 `rotate_z` 30.5° 在基线均拒绝 | 原生预览均通过，零事件。原版本生成的 49 件共享组件覆盖 48 种精确方向，第一件 X 正反各 90° 后 FM 7,634 字节完全相同 |
| [共用内核](../rust/formo_core/tests/rotation.rs) | 一米方板转 45° 后只取两个对角会漏掉 X 宽度。三角形投影八个包围盒角也会高估 Y 范围 | 读取定义顶点。按方向复用且不把平移混入缓存。同批改高、选择范围、镜像、解析圆柱以及先查副本后查原件均核对 |
| [精度与回滚](../rust/formo_core/src/model/geometry/bounds.rs) | 远坐标下两个相距 7.8125 mm 的实例重叠。两次 0.03 mm 舍入可累计至 0.06 mm。仅看外框漏掉三角形的第三点 | 三种场景预览和写入都以 `precision` 拒绝，事件空、FM 不变。孤边转正和 X 连续两次 45° 可以写入，89.999999° 的实际窄投影不能视为零 |
| [方向合成](../rust/formo_core/src/model/geometry/orientation.rs) | 连续 0.75° 在第 98 步产生 1.0000000000000002 的独立轴分量，下一次读取会拒绝 | 六组输入各含镜像和普通版，正转 500 次再逆转 500 次。12,000 个中间矩阵均可读，反向序列后每个分量误差小于 10⁻¹²。读取时不修正外来矩阵 |
| [旧读取器与文件](../tests/test_formo_model_rotation.py) | 合成的 3 × 5 米箱体旋转 30°，若沿用 v1，旧 Qt 另存后 B 端 `anchors.b` 变空，方向列被截成单精度 | v4 阻止旧读取器打开。新原生入口保留两个端点的路径。改写版本、剪切、缩放或齐次行均拒绝 |
| [CLI、原生 MCP 和真实 WASM](../tests/test_formo_model_rotation.py) | X 37.125°、Y −12.5°、Z 30.00000001°，一对带色共享件，其中一件镜像，带顶点尺寸 | `edit_objects` 和 `formo.example.rotate_instances` 在同一源文件上逐字节一致。检查越权、过期、失败回滚、预览、单步历史、重开后尺寸和顶点捕捉。另验 3.2 米板上 `formo.solid.divide` 复用名义角点，拒绝 0.02 mm 偏移 |
| [原生桌面输入回放](../rust/formo_workbench/src/desktop_replay_rotation.rs) | 4 × 2 米平板。Q 基线与终点松键后同帧再移动，随后撤销直角旋转，轻按 Ctrl 复制，键入 37.125° | 68 步，旋转副本 P 拉高 400 mm。保存、关闭、重开，选中副本顶面 R 画矩形、P 再推高 150 mm。检查 11 面、顶面四点高 550 mm、原板单面、逐步撤销重做，再保存重开。磁盘按原视图核对，历史用相同视图比对 |

三路复核覆盖内核与查询、文件与引用、SDK 与输入。复现后增加 [四角提交、单轴相同的斜面和局部法向拉伸](../rust/formo_workbench/src/native/tests/rotation.rs)。量角器吸附直接传度数，实物端点保留原推断。大角度预览先取余，指针按松键位置提交。原有 768 段圆柱的六组直角及镜像在写入批和后续查询中得到相同 STEP 文本。

已知边界包括斜向 FM 仅供新版原生宿主使用，过渡宿主继续要求轴向摆放。旋转工具仍限世界 X、Y、Z 方向。多种方向交替超过投影缓存容量时可能重复投影，需用真实大型装配检查。无开发工具的全新 Windows 仍须单独实机验证。

回归运行于 Windows x64。原生内核 409 项通过，另 4 项按原标记忽略。SDK 与命令 55 项，实际加载编译后 WASM 的专项 23 项。独立工作台和过渡工作台分别通过 250 项常规检查及 2 项授权检查，另执行独立工作台的 14 项真实插件检查。回放目录为验证区的 `desktop/replay-81`，DX12，NVIDIA RTX PRO 6000 Blackwell Workstation Edition。跨入口与过渡宿主集成首轮未定位桌面测试程序，1,453 项通过，11 项跳过。显式指定同轮生成的测试程序后 1,464 项全部通过。扩展源码指纹 `2cca3c2f4ce7c0df`，项目虚拟环境复核 11 项。Web 目标完成编译检查。Clippy 内核、SDK 均为零警告，桌面与过渡绑定的既有警告数分别为 154、89。各组有交叉，不合计。

同一张显卡的 3 项轮廓测试，前三次分别有 1、3、1 项在创建设备时失败，均为 `0x80004005`，未执行像素断言。首项单独复测第 9 次创建成功，紧接着整组在硬件上通过。保留冷启动不稳定的风险，没有放宽设备要求或将软件结果计作硬件结果。

## 多条独立接缝

[九格斜板](../examples/model/inclined-grid.json)中排从左至右分别取 X = 600、1875、3750 mm，Y = 1500 mm，Z = 4000 mm，向下发射 5000 mm 的射线。每次用同一批里前序操作后的命中重新选面。以 `5e41ff11` 为基线，四组目标高度各六种次序，24 组预览都在第三笔返回 `pull_scope`。本版 24 组都完成，无事件。

| 左、中、右法向高度（毫米） | 次序通过 | 点、边、面 |
| --- | --- | --- |
| 300、400、200 | 6/6 | 28、48、23 |
| 300、200、400 | 6/6 | 28、48、23 |
| 300、300、300 | 6/6 | 24、42、21 |
| 300、300、450 | 6/6 | 26、45、22 |

- **复用和边界。** [有向共边](../rust/formo_core/src/model/topology/pull/terrace/ridge.rs)逐条核对支承、接缝和两侧顶面。原来的侧墙可能在两端各有一个中间点。一次推拉可复用、分开或切分多条彼此独立的接缝。邻格另一端的静止接合只在对应的侧墙检查中获准接触，其余部分仍受扫掠检查。该阶段对多条接缝共用同一角的情况保留拒绝，后续见[共角验收](#多条接缝共用角点)。
- **局部拓扑。** [原生回归](../rust/formo_core/tests/draw_path/local_pull/partition/terrace/row.rs)另测五组高度各六种次序、反向存边、变更环起点、重开后续推、保留中格底面、相交孤边与顶面控件。非矩形用例在斜六边形三个互不相邻的边各接一个三角形。七格长条按三种顺序建成，单独修改中间和两端，远处高度和原连接关系不变。绘制与推拉 128 项通过。
- **三路复核。** [精度反例](../rust/formo_core/tests/draw_path/local_pull/partition/terrace/precision.rs)在新实现中先复现了原有单缝误拒。窄邻格相差 0.008 mm，若用其法向外推到 10 m 宽或 8 m 高，残差会到 0.080 或 0.064 mm。现按已建支承和高侧恢复法向，再验证各环。两种高度各两组初拉和续推都通过。另恢复新接缝的二至三面邻接预筛，避免对高阶非流形扇区逐边遍历所有邻面。未据此申报性能收益。
- **命令及插件。** [三格对照](../tests/test_formo_model_row.py)给两侧共墙、棱、顶边分别设置材质、图层和标注，比较直接 CLI 与原生 MCP 中加载的 Rust 插件。五组高度和方向，每组两笔，逐笔重开，检查预览、授权、冲突整批回滚、旧引用、一次事件、撤销重做和文件逐字节一致。[补测镜像](../tests/test_formo_model_terrace.py)覆盖过渡宿主的单独及共享实例编辑、隐藏和锁层。连同已有接平和单格共 20 项通过。
- **桌面输入。** [斜板序列](../rust/formo_workbench/src/desktop_replay_inset.rs)共 625 步。中排左、右、中各拉 `+223.6068mm`，接平后 24 点 42 边 21 面。保存关闭重开，中、右、左分别输入 `-55.9017mm`、`+111.8034mm`、`+55.9017mm`，28 点 48 边 23 面。逐次检查撤销、重做、拾取、两道接缝和再次重开。包括墙圈和插件在内的完整回放通过，DX12，NVIDIA RTX PRO 6000 Blackwell Workstation Edition。旧发行包 `5e41ff11` 只含单缝。多缝普通发行窗口与全新 Windows 环境另验。
- **整体验证。** 原生内核 398 项、工作区 55 项、编译 WASM 23 项通过。独立和过渡工作台各 246 项常规及各 2 项授权，另跑 14 个原生插件场景。迁移和跨入口 1,457 项、开发环境扩展核对 11 项和同一 DX12 显卡的 3 项轮廓验证通过。Web 编译沿用未使用的 `set_scene` 提示。内核、SDK 的 Clippy 无警告。过渡绑定 89 条、桌面 154 条，均无新增。用 release CLI 复跑上表和四个精度反例，并和编译插件重跑[分区冒烟](../scripts/test_formo_standalone.ps1)，新增的六笔逐次重开，三处高度、面积、对象、事件和 FM 字节全部吻合。

## 共墙推拉发行验证

固定干净检出 `5e41ff11dceb4f717dc14da88538f920e00e7ad8`，Rust 1.100.1，Windows x64 GNU release。本地包 `dist/FORMO-Rust-5e41ff11.zip` 共 57,226,973 字节，SHA-256 为 `BF9B38CA39854EA87D5FB5868C826A3DE58A16E5A1EF1CCECFF00F692A47BECB`。构建机的 Rust 自带 dlltool 缺同目录汇编器，改用验证目录内配套的 MSYS2 UCRT64 Binutils 2.47 工具。离线构建通过，无新增运行依赖。解压、原生命令和七个可选 Rust SDK 示例通过[包内冒烟](../scripts/test_formo_standalone.ps1)。

另四次独立解压，各核过清单中的 46 个文件。普通发行窗口不加载插件，使用[随包斜板](../examples/model/inclined-grid.json)副本，俯视适配，在 P 工具下实际点选顶面并键入距离。每笔均撤销、重做，保存后关闭，四个进程均正常退出。未在程序内启用输入回放。均使用 DX12，NVIDIA RTX PRO 6000 Blackwell Workstation Edition。进程抽查均未见 Python 或 Qt 模块、子进程和 TCP 连接。开发机隔离运行不覆盖全新 Windows，后者仍待验收。

| 进程和文件 | 中心格和右邻格分别输入 | 点、边、面 | 表面积（m²） |
| --- | --- | --- | --- |
| A 共墙高低.fm | 原始九格，+447.2136 和 +223.6068 mm | 24、40、18 | 28.641833 |
| B 重开回落.fm | 重开 A，−111.8034 和 −55.9017 mm | 24、40、18 | 27.770316 |
| C 顶边等高.fm | 原始九格，两次 +223.6068 mm | 22、37、17 | 27.582816 |
| D 分开续推.fm | 重开 C，−55.9017 和 +111.8034 mm | 24、40、18 | 28.189578 |

在同一输入上用原生 CLI 的 `edit_topology` 和已编译插件的 `formo.solid.pull` 重做八笔，每笔一次事件，两条路径的 FM 逐字节一致。与桌面存档对照，四组差异都仅为 `scene.camera` 和 `scene.views`。每组对象身份、网格、涂装、检查和九条射线结果一致。九条射线分别命中九个不同顶面。共墙覆盖两格的公共高度一次，接平处没有零高面。重开再分开后，右侧高于中心。

在 `dist/FORMO-Rust-5e41ff11-checks/` 保存四份普通窗口 FM、同名查询和结果。用包内 `formo.exe run --open 分开续推.fm 分开续推.json` 复测，比较响应的 `results` 与 `分开续推.results.json`。四组均已重跑。

## 相邻分区等高连接

上一阶段的 `3e4a037e` 在[三组接平回归](../rust/formo_core/tests/draw_path/local_pull/partition/terrace/level.rs)都于第二笔返回 `pull_depth`。在[高低分区](#相邻高低分区)同一套 48 个预览中，现有 6 个正向等高、12 个正向高低通过。另 30 个反向组合仍拒绝，事件数均为零。这里的接平指**第二格第一次抬升**，已成高差后再调平涉及折叠段上的引用和涂装，仍拒绝。

- **局部接合。** [共墙判定](../rust/formo_core/src/model/topology/pull/terrace.rs)复用原顶边和两个端点，保留两个面和用户分界。接平时三面共用一条顶边。[从等高分开](../rust/formo_core/src/model/topology/pull/terrace/level.rs)只改动选中的顶面、相连两侧和实际需要分段的共墙。向下会按来源拆原墙和两条棱，上段翻转时交换独立双面涂装。向上只补新段。两种次序、保底、两个三角分区和分开后再次调整都通过。
- **三路复核。** [精度和接触反例](../rust/formo_core/tests/draw_path/local_pull/partition/terrace/precision.rs)新增两组测试，改动前先复现。千米处斜板相同输入 `624.94` mm，恢复高度为 `625` mm，逐轴误差仅 `0.036` 和 `0.048` mm。现在额外证明两端独立落盘后与原顶点完全相同，仍逐轴检查。另两组 `244.20166015625`、`125.04 × √2` mm 同样换序通过。额外反例中单轴误差 `0.056` mm，落在同一点也要拒绝。另复现标称 `200` mm 比旧墙存储值略低，导致错误检查距本格 800 mm 的孤边。扫掠和实际写入现共用一次判定，降至 `180` mm 仍检查会受影响的侧墙。分区专项 31 项通过。
- **跨入口。** [等高样例](../tests/test_formo_model_level.py)在原顶边、两条棱、侧墙和两顶面分别设定图层和涂装，绑定一条尺寸。原生 CLI 与 MCP 中的 Rust 插件分别执行相同操作，每笔检查预览、越权、失败整批、旧句柄、单次事件、撤销重做、保存字节和重开。两个顶面各测上移 85 和下移 65 mm。原顶边、两端点引用仍唯一，尺寸和原边材质位置不变。连同高低和单格专项共 13 项通过。
- **自动输入。** [斜板序列](../rust/formo_workbench/src/desktop_replay_inset.rs)扩展到 546 步，P 依次选中中心与右邻，各拉 `+223.6068mm`，保存关闭重开。两格共墙时为 22 点 37 边 17 面。中心回拉 `55.9017mm`，右邻再抬 `111.8034mm`，为 24 点 40 边 18 面。逐笔撤销重做，重开后复核高度、共墙和可用控件。含墙圈、相邻落地门和插件的完整回放通过。后端 DX12，NVIDIA RTX PRO 6000 Blackwell Workstation Edition 第二次初始化成功。普通发行窗口另记。
- **全套回归。** 原生内核 390 项，Rust 工作区 55 项，另跑编译 WASM 23 项。独立及过渡工作台各 246 项常规、各 2 项授权，另跑 14 个原生插件场景。迁移和跨入口 1,450 项，开发环境扩展核对源码后 11 项，同一 DX12 显卡的轮廓测试 3 项均通过。Web 编译通过，保留原有 `set_scene` 未使用提示。内核与 SDK 的 Clippy 无警告，桌面 154 条、过渡绑定 89 条均无新增。用 release CLI 和编译插件复跑[分区冒烟](../scripts/test_formo_standalone.ps1)，两条路线共八笔高度、面积和两种入口存档均吻合。
- **范围外基线。** 在九格斜板中排沿世界负 Z 向分别拾取三格，每次先读本次命中的面。按从左至右的目标高度（毫米）`300/400/200`、`300/200/400`、`300/300/300`、`300/300/450`，各六种先后次序。24 次预览均在第三笔返回 `pull_scope`，无事件。下一步验证多条互不共点的接缝。

## 相邻高低分区

用 `29cbfb81` 的命令行和[斜板九格](../examples/model/inclined-grid.json)实测。先选中心格或左侧格，共六种有向邻接，第一笔正负两个方向，第二笔按首笔距离的 0.5、1、1.5、−0.5 倍分别预览。此前 48 组全部在第二笔返回 `pull_scope`，没有事件。首轮支持的 12 组是两笔均正拉并有明确高差的情形。等高、跨越或反向组合单列，不能把拒绝计作已实现。

- **内核。** [两圈支承](../rust/formo_core/src/model/topology/pull/terrace.rs)通过有向共边恢复。第二格较低时，在原墙两端拆点并分割墙面。较高时保留原墙，在相邻侧壁接入原顶点，只补高差。两种顺序都不覆盖下段。保留三面共边和自由边一侧的底面。既有 `pull_face`、P、`formo.solid.pull` 均复用这条路径。
- **复核。** 三路只读审查提出的六例均先复现失败再复测。[精度回归](../rust/formo_core/tests/draw_path/local_pull/partition/terrace/precision.rs)包含 512 m 附近宽 125 mm 的斜格、棱上分点横向偏出约 0.056 mm 的操作次序差异、斜向远离的孤边、插入内矩形失去两格续推，以及低台阶抬起和再次调整时高处墙面碰线。支承环判平行，顶面以正向和整圈可证的同一平移判定。新建、重开与再次修改都核对分点到实际棱的距离。共墙相连的两幅侧墙也要检查。与支承面接触的线段先按高度裁剪。暂不支持的矩形插入原子拒绝。
- **补测。** [L 形三格](../rust/formo_core/tests/draw_path/local_pull/partition/terrace.rs)曾在第二笔误报 `pull_contact`。沿两侧实际共边走到端点后，允许第三格从任一侧接入。另验孤立共点拒绝、斜向共边、四面邻格、三角形、反转存边和环起点、保底、两端侧墙与小面或孤边接触、远侧不动。分区专项 25 项通过。
- **正式入口。** [跨入口用例](../tests/test_formo_model_terrace.py)对照原生 CLI、原生 MCP 的直接命令与已编译 Rust 插件。给两条棱和共墙绘制独立的材质和图层，并将尺寸绑到其中一条棱的两个端点。首格较高时，共墙与两条棱的原引用分别返回两个候选，尺寸仍跟随原顶点。反过来时，旧墙不拆。两种顺序各做第二笔、重开和两个顶面的独立调整，拒绝越权、失败整批、旧句柄及会消除高差的调整。每笔比较预览、一次事件、撤销重做和重开，CLI 与插件存档逐字节一致。另验过渡宿主、镜像实例单独和共享编辑、隐藏及锁层。
- **桌面回放。** [斜板序列](../rust/formo_workbench/src/desktop_replay_inset.rs)共 487 步。俯视 P 选中心格，抬高 447.2136 mm，再取右侧抬高 223.6068 mm。重开后依次回拉 111.8034、55.9017 mm。核对两格拾取、法向、可继续推拉、共墙分段、对象身份、撤销重做及再次重开。依次为 16 点 24 边 9 面、20 点 32 边 13 面、24 点 40 边 18 面。后两笔数量不变。含墙圈相邻落地门、移边与插件的完整回放在 DX12、NVIDIA RTX PRO 6000 Blackwell Workstation Edition 通过。这是输入回放。普通发行窗口另记。
- **全套回归。** 原生内核 384 项，Rust 工作区 55 项，另跑已编译 WASM 23 项。独立和过渡工作台各 246 项常规、各 2 项授权。另跑 14 个原生插件场景，迁移与跨入口 1,446 项通过。开发环境扩展核对源码后 11 项通过。同一 DX12 显卡的轮廓测试 3 项通过。Web 目标编译通过，仍有未用的 `set_scene`。内核和 SDK 的 Clippy 无警告，过渡绑定与桌面分别沿用原有的 89 和 154 条。发行冒烟脚本的分区部分在 release CLI 和编译插件上独立重跑，四笔共墙操作的面积、高度和文件一致。

## 多段移边与共点分割发行验证

固定独立检出 `29cbfb81d2b232b61d325119b92f3487747cdc06`，用 Rust 1.100.1 构建 Windows x64 GNU release。包 `dist/FORMO-Rust-29cbfb81.zip` 共 57,157,102 字节，SHA-256 为 `264C72898065E84D44520873ECEA83D6DFF786BF09046232667BBF3280077DBD`。解压、原生命令行与七个可选 SDK 示例冒烟通过。先前预览和 M4 首包保留。

四次分别解压，核对清单内的 46 个文件，依次在普通发行窗口使用样本副本。无插件，俯视适配，每笔撤销、重做，保存后关闭，均退出 0。四次实际后端都是 DX12，NVIDIA RTX PRO 6000 Blackwell Workstation Edition。A 和 D 的适配器在第 4 和第 3 次尝试恢复。进程抽查均未发现 Python 或 Qt 模块、子进程及 TCP 连接。本轮在开发机隔离运行，全新 Windows 仍待验证。

| 窗口与存档 | 实际操作 | 点、边、面 |
| --- | --- | --- |
| A 分界移动.fm | [九格斜板](../examples/model/inclined-grid.json)按 M 拾取中心右边，输入 `+350mm` | 16、24、9 |
| B 重开横移.fm | 从 A 重开，按 M 拾取中心下边，输入 `+223.6068mm`，再用 P 抬升中心同样距离 | 20、32、13 |
| C 共点对角.fm | 原始九格选中对象，按 L，轻按 Ctrl，从左下顶点到右上顶点一笔分开三格 | 16、27、12 |
| D 重开三角.fm | 从 C 重开，按 P 取中心格右下三角，在距离栏输入 `+223.6068mm`，点应用 | 19、33、15 |

包内 CLI 使用 `edit_topology`，编译的 Rust 插件分别用 `formo.solid.move_partition`、`formo.solid.divide` 与 `formo.solid.pull` 重做相同步骤。两种无界面入口每次一条事件，生成的 FM 逐字节一致。四份桌面文件只有 `scene.camera` 和 `scene.views` 与无界面结果不同。四组句柄、网格、属性、检查和每组 12 条射线查询一致。A、B 核对四点横坐标均为 2.85 m，交点沿斜面移动到 y = 1.20 m，z = 0.60 m。C 两个交点各有六条边和六个面，D 各有七条边和七个面，未复制原交点。

复测文件在 `dist/FORMO-Rust-29cbfb81-checks/`。例如执行 `formo.exe run --open 重开三角.fm 重开三角.json`，比较返回的 `results` 与 `重开三角.results.json`。四组均已用包内程序重跑。

## 连续分界移边

用原生发行源码 `696fc723` 在[斜板九格](../examples/model/inclined-grid.json)中心格右边取一点。旧的 `move_opening_edge` 返回 `opening_scope`，`move_partition_edge` 尚未注册。两次都没有事件。新增操作走[分界链](../rust/formo_core/src/model/topology/seam.rs)，用原网格的点、边、面和双向邻接，按每一交点自己的支承计算位移。桌面 M 与[公开插件](../rust/plugins/solids/src/opening.rs)分别收集参数，应用同一事务。带拐角、六向交点、多组重合、含不明确支承的移边不在本阶段范围。

### 审查与实测

- 三路只读复查后，按提交前可复现的坐标补[内核回归](../rust/formo_core/tests/draw_path/seam.rs)。45° 分界第一次向正方向移动 250 mm，落盘后两个轴分量的大小互换，重复操作竟回到距起点不足 0.00002 mm 处。调整平局容差并核对存储方向，两次同号位移与一次 500 mm 相符。微翘板上从不同段发起曾一端通过、一端拒绝，现共用同一个参考平面。
- 原支承点偏差 0.04 mm，或在 1024 m 附近输入 250.04 mm 后发生舍入，都可能让支承边碰到主分界扫掠带外的孤边。现[连同偏转的支承段检查](../rust/formo_core/src/model/topology/seam/sweep.rs)。斜穿到上方的孤边曾被误判为接触，现先把有限段裁到支承面的容差范围。真实接触在提交与预览均拒绝，原文档不动。
- [视口测试](../rust/formo_workbench/src/viewport_native.rs)复现了 15 像素长的边在中点被端点抢先捕捉，同一网格上方 0.5 mm 的薄片也曾漏挡。调整为按指针距离处理边内命中，原交点禁止猜测移动方向，遮挡检查只排除命中段的两个相邻面。空选、单选、受限分界及原洞边回归通过。
- [入口测试](../tests/test_formo_model_seam.py)对照原生 CLI、MCP 和编译后的 Rust 插件。两次移边都重新读取句柄，双面属性、图层、射线和原引用保持正确。标注从 1.25 m 到约 1.60 m，第二笔端点跟随到约 (2.85, 1.20, 0.60) m。拒绝越权、过期和越界，整批失败不改模型。重做保存与命令行输出逐字节一致。镜像共享与单件编辑、不可写图层也在过渡宿主对照。[原生工作台插件](../rust/formo_workbench/src/plugin_native_tests.rs)另核对预览、直接命令、提交、旧句柄和历史。
- **桌面验证。** [斜板序列](../rust/formo_workbench/src/desktop_replay_inset.rs)扩至 428 步。九格斜板在 M 下先预览取消，随后点中心格右边输入 `+350mm`。保存、关闭并重开，点中心格下边输入 `+223.6068mm`。两条分界先后各带动四个顶点，仍为 16 点、24 边、9 面。用 P 点更新后的中心格再输入 `+223.6068mm`，得到 20 点、32 边、13 面。四个交点由四向转为五向。核对三次撤销重做、两次重开、原对象和模型内容。完整回放通过 DX12、NVIDIA RTX PRO 6000 Blackwell Workstation Edition，包括墙圈、落地门和洞边。普通发行进程的验证另记。
- **全套回归。** 原生内核 369 项，Rust 工作区 55 项，编译 WASM 专项 23 项。独立及过渡工作台各 246 项常规、各 2 项授权。另跑原生插件 14 个场景、DX12 轮廓 3 项，迁移和入口套件 1,442 项，开发环境扩展更新后 11 项通过。Clippy 原生内核、SDK 无警告。桌面和过渡绑定警告分别为 154 和 89 条，与上轮逐项相同。Web 编译通过，仍有未使用的 `set_scene`。

## 共面分割穿过已有交点

原生发行源码 `33cd70f0` 使用[九格斜板](../examples/model/inclined-grid.json)，沿三格的对角线取两端原顶点。正向和反向预览均在 `cut_across` 返回 `partition`，没有事件。原来的每对连续面都要有共边，画线只接触点的旁边分区不在桌面的实际穿面序列里。

### 改动及复核

- [交点检查](../rust/formo_core/src/model/topology/edit/span/junction.rs)复用原环的有向邻接，按原顶点沿相反边绕回。检查一圈恰好覆盖所有相连边，各扇区同向共面、可见、没有反角，只有两片经过直线两侧。复用原三维顶点，普通穿缝仍按边拆分。分区推拉共用转角操作。
- 三路只读审查后逐项复现。直线命中共边端点时会漏掉第三面的折角。中心离参考平面 0.004 mm 时，仅在投影上共线的孤边会被误接，实际相差 0.002 mm。第三个样例中一个远角相对两个支承平面的距离分别为 0 和 0.060 mm，画线方向决定能否通过。调整后共边端点也按邻接验证，原交点须和整条线在三维中共线，所有扇区同时对照进出两侧的支承平面。三处错误均有失败断言和修正后的复测。
- [九项内核测试](../rust/formo_core/tests/draw_path/span/junction.rs)覆盖斜面和竖面、换向与换边序、四向到六向、再次穿线到八向、复用原顶点后继续普通拆边、混合三岔和四岔。重叠两圈、孤立共点、折角、缺面、隐藏支承或多余入射边整批拒绝。保留三面共边等合法模型，这类点暂不穿线。精度不明时不自动吸附附近顶点。
- [入口对照](../tests/test_formo_model_junction.py)在原生 CLI、MCP、Rust WASM 插件和过渡宿主核对正反向分割、尺寸、涂装、引用、批内失败、预览、历史和重开。按各自入口能力验证。原生与插件的 FM 字节一致，在原网格 16 点、24 边、9 面上增加三条边和三个面。盲用旧句柄的第二笔整批回滚。重开后推拉中间一格的一个三角形，得到 19 点、33 边、15 面。
- **桌面回放。** [373 步斜面序列](../rust/formo_workbench/src/desktop_replay_inset.rs)使用 L 和 Ctrl 选左下、右上两个原点，复核两个公共交点各连六边六面。保存后关闭并重开。用 P 选中间格右下半个三角形，上拉 223.6068 mm，抬高三个点，原交点各连七边七面。两笔均做撤销、重做和重开。透视、正交及中间有遮挡另作视口测试。整套原生输入回放和墙圈、门窗、插件路径在 DX12、NVIDIA RTX PRO 6000 Blackwell Workstation Edition 上通过。这是桌面输入回放，普通发行窗口的证据按包版本另记。
- **全套回归。** 原生内核 357 项，Rust 工作区 55 项，编译 WASM 专项 23 项。原生与过渡工作台各 243 项常规、各 2 项授权。另跑原生插件 13 个场景、DX12 轮廓 3 项，迁移和入口套件 1,439 项通过。开发环境扩展更新后核对源码指纹，11 项通过。Clippy 原生内核、SDK 无警告，桌面和过渡绑定警告与前轮逐项相同。Web 编译通过，仍提示未用的 `set_scene`。用 release 命令行运行包内的两类分割检查，都和编译插件的文档逐字节相同。

## 九格分区发行验证

`dist/FORMO-Rust-33cd70f0.zip` 来自独立检出 `33cd70f09870a2d94e7c01b29c55db14b055aa76`。Rust 1.100.1，Windows x64 GNU release，57,067,746 字节，SHA-256 为 `72F638E160D6B4A6BA02F7DFC3682EB4AF5B4C63246FA7A92CF792C771ED124E`。命令行解压测试通过，包含七个可选的 SDK 插件。前一版与 M4 初版仍保留。

每次重新解压，核对清单内的 46 个文件，使用样本副本。普通发行窗口未启用插件。实际 DX12 适配器均为 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，依次在第 2、3、1 次尝试启动。开发机隔离运行，启动后抽查均无 Python、Qt 模块、子进程或 TCP 连接。三个窗口都在键鼠输入后依次撤销、重做、保存、关闭，退出码为 0。未在全新 Windows 上测试。

| 窗口与文件 | 从俯视图按 P 拾取与输入 | 点、边、面 |
| --- | --- | --- |
| A 中央抬升.fm | [九格样本](../examples/model/inclined-grid.json)中心，沿法线输入 `+223.6068mm` | 20、32、13 |
| B 重开回拉.fm | 复制 A 的已保存文件，在新进程中拾取原凸台，输入 `-111.8034mm`，四面侧壁复用 | 20、32、13 |
| C 边角分区.fm | 原九格左下角，输入 `+250mm`，自由边所在分区自动保底 | 20、32、14 |

对每一份结果，用包内 CLI 和编译的 `formo.solid.pull` 从原样本重做相同顺序的操作。原生与插件的文件逐字节一致，每次一条提交事件。三次窗口文件仅 `scene.camera` 和 `scene.views` 不同。模型句柄、点边面、属性、面积和九条射线的完整查询相同。按 `(2z − y) / √5` 验证顶面四点沿法线的高度，最大允许差为 0.0005 mm。

独立验证副本在 `dist/FORMO-Rust-33cd70f0-checks/`。执行 `formo.exe run --open 重开回拉.fm 重开回拉.json`，对比返回的 `results` 和 `重开回拉.results.json`。三份均已重跑。

## 分割后局部推拉

在 `217290f7` 保存的斜板上，用九处射线读真面，逐个预览上拉 300 mm，九格都返回 `pull_scope`，没有事件。初始实现要求共用完整孔环。现按[有向共边](../rust/formo_core/src/model/topology/pull/partition.rs)区分完全围合、部分贴边和自由边，结合共点处相连的面核验原始接触。独立角块保底，中心默认不留底。沿[已有侧壁](../rust/formo_core/src/model/topology/pull/extension.rs)回到原始分界，从存储值确认可以继续修改。

### 风险与修正

- **拾取。** 在封闭网格的正反表面各铺九格，旧的无孔短环过滤导致工作台找不到中心分区。复现后改由同一内核判定可用的面。原始边独立挂了锁层、隐层，或有隐藏的支承面和侧壁时不提示推拉。无关面隐藏不影响当前分区。
- **保护引用。** 第三个地面与底部共边时，原有三角形贯通测试曾被续推检查误拒。要保留分割后的控制，外面须能围绕单独内面继续抬高或回拉。现在由内环识别静止的内面和原有侧壁，核对每个相对高度。推内面另按背面判定。继续拉后不能跨过任一支承环。
- **三路复核。** 只读复核分别检查几何、数据、SDK 与桌面路径。主线程重建显式网格，验证续推会移动隐藏顶边或竖边，内面留底会让外围丢失续推能力，新增内壁意外继承背漆与面层。新增断言首先观察到三处失败。随后改为检查动点和受保护边、重建后确认控制可恢复、新内外壁共用正面颜色规则。分界标记在规范化的有序列表中二分查找。极高边数与大量相邻扇区的成本仍需实际模型评估。
- **保真。** [局部反例与对照](../rust/formo_core/tests/draw_path/local_pull/partition.rs)包括两角之间的穿入弦、折回邻面、断开的共点面、斜板、对角分割、隐藏接缝、孤边、软边、侧壁、内面、首次正反拉和保底组合。两次续推后，米制浮点存储在一处造成约 0.000107 mm 的高度差。该处按样例坐标的单精度分辨率与累计舍入验证 0.0005 mm 误差界限，未放宽内核 0.05 mm 的单次保护。

### 分项验证

- **桌面回放。** [333 步斜面输入](../rust/formo_workbench/src/desktop_replay_inset.rs)从单面分出九格，按 P 拾取中心，取消一次再键入 223.6068 mm。重开选当前顶面，键入 −111.8034 mm。以同一对象 ID 比较每步撤销、重做及最后重开的 FM。原 16 点、24 边、9 面变为 20 点、32 边、13 面，第二笔只动四点，交点各连接五边五面。连同原有墙圈、门窗、壁龛和插件整套通过。实际为 DX12，NVIDIA RTX PRO 6000 Blackwell Workstation Edition。
- **原生 CLI、MCP、公开插件和过渡宿主。** [五组入口对照](../tests/test_formo_model_panel_pull.py)按当前句柄和射线选择，核对镜像单件和共享编辑、双面颜色、边材质、图层与 1.25 m 分界尺寸。包括预览、拒绝写入、重复旧句柄、版本冲突、整批回滚、单步历史、保存重开与继续推拉。原生命令与插件文件相同。
- **边界。** 单外环首次起拉，须有唯一的支承关系。当时首次就带孔的直线分区、与相邻凸台合用侧壁和穿过无完整连通背面的网格仍会拒绝。后续已验[相邻高低分区](#相邻高低分区)。原有完整环、墙脚和自由孤边规则单独保留。
- **回归范围。** 原生内核 348 项，Rust 工作区 55 项，另跑编译 WASM 插件用例 23 项。桌面原生、过渡构建各 242 项常规用例，各补 2 项授权检查，原生再跑 13 个插件场景和 3 个 DX12 轮廓测试。迁移与跨入口测试集 1,436 项通过。计数按套件报告，包含交叉验证。Clippy 内核和 SDK 无警告，桌面 154 条、Python 绑定 89 条，与上版逐项对照无新增。Web 目标编译通过，仍有 `set_scene` 未使用警告。开发环境的过渡扩展和本轮内核源码指纹一致。

## 跨分区发行验证

`dist/FORMO-Rust-217290f7.zip` 来自独立检出 `217290f75f0e088a6e85aa620917d56bc77c2fd6`。Windows x64 GNU release，Rust 1.100.1，57,048,110 字节。SHA-256 为 `CFAA3F0E953F492056A4C3B88ACE3BD01F3E5A532B463C506743A416CDEF390A`。含七个可选 Rust 示例插件。独立构建与解压冒烟通过。

普通发行程序每次用新解压目录和样例副本，校验清单内 44 项，分别在窗口中用键鼠输入。三次均未显式加载插件。DX12 分别在第 2、2、3 次适配器尝试成功，实际使用 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。启动后抽查各进程，未见 Python 或 Qt 模块、子进程、TCP 连接。每次测试均做单步撤销、重做、保存和关闭，退出码为 0。这台开发机有工具链，全新 Windows 离线环境仍待验。

| 窗口与文件 | 操作和结果 | 点、边、面 |
| --- | --- | --- |
| A 跨面分割.fm | 对 [span-panels.fm](../examples/model/span-panels.json) 的左右边中点画线，经过两条原接缝 | 12、17、6 |
| B 再次分割.fm | 重开 A，从左列上边中点向下穿过第一笔的分界 | 15、22、8 |
| C 精确距离.fm | 打开 [前版 B](#孔环联动发行验证)，键入 `-163.607mm` 推穿，再将三角孔底边外移 `+190.06578mm` | 26、39、15 |

A、B 各从相同初始模型经原生 CLI 和编译的 `formo.solid.divide` 重做，原生和插件的 FM 字节一致，各笔一个事件。八条垂直射线分别命中六个和八个不同面。C 经编译的 `formo.solid.pull` 与 `formo.solid.resize_opening` 依序重做，沿用原十进制数值，得到封闭、绕序一致的 3.9332376 m³ 斜板。三组网格、属性、对象句柄、检查及射线查询与窗口文件完全相同。逐字段比较 FM 的差异仅有 `scene.camera` 和 `scene.views`。

本机 `dist/FORMO-Rust-217290f7-checks/` 中每个 FM 均附同名查询和期望结果。用包内 `formo.exe run --open 再次分割.fm 再次分割.json` 比较 `results` 和 `再次分割.results.json`，三组均已复核。

## 连续共面区域分割

起点为 `c421f2f6`。对[三分区斜面](../examples/model/span-panels.json)两端取中点，旧 `cut_face` 指定三个原面中的任意一个都报 `edge`，没有事件。保留单面契约，新增 [cut_across](formo-api.md#跨已有分区画直线)。沿原有邻接索引查有向共边，在原始边上只建一个分点，分段复用单面弦、孤边接合、属性继承和来源追踪。工作台以实际可见路径限定面序，插件使用同一修订的两批局部查询，无需把整个模型交给插件。

### 审查与纠正

- **交点与精度。** 斜面上分界点的 Y 为 4/3 时，先逐段求交可能把穿越孤边的十字当成异面线。现按整条分界找原始接触，再分配到子段。检查存储后的实际折线、额外接触和孔洞归属。[内核对照](../rust/formo_core/tests/draw_path/span.rs)含共线原边、隐藏线、垂直面和斜面双孔、缝端已有分点、反向画线及 64 与 65 面边界。
- **编辑连续性。** [五边形凹底](../rust/formo_core/tests/draw_path/punch/extension.rs)的侧面被断开会影响下一次推拉。保留原推拉控制或拒绝整笔分割。核对两端边的相邻面及顶点处可见边，避免受存储起点影响。
- **拾取。** 仅测各段中点时，50 mm 宽的遮挡可挡住接缝、端点或偏心位置。现用原拾取树与[整笔视线裁剪](../rust/formo_core/src/model/topology/intersections/stroke.rs)检查透视和正交视图。另测角点偏移 0.14 mm 的显示三角形，平面距离只在实际覆盖的区间内判断。
- **距离。** [上一发行包](#孔环联动发行验证)的三角孔数值输入曾提前舍入。现保留解析的双精度距离至移边、推拉和偏移命令。视口构造点仍受显示精度限制。补测粗显示单位和 1024.00003 m 的穿透提示。

### 分项验证

- **桌面输入回放。** 294 步[斜面序列](../rust/formo_workbench/src/desktop_replay_inset.rs)包含从同一斜面横竖交错画线、锁轴、取消、撤销重做和重开续画。原对象的面数 1 → 2 → 4 → 6 → 9。最后一笔反向跨过两条缝，形成 16 点、24 边、9 面，四个交点分别连四边四面。首轮新增用例通过，整套在后续第 98 步触及共用的 90 秒上限。改为斜面、开窗、墙圈和后续场景各限 90 秒，仅在前一组完成后重新计时。复跑含原工具、插件、连续墙圈、门窗、文件及历史，全部通过。DX12 在第 4 次适配器尝试成功，NVIDIA RTX PRO 6000 Blackwell Workstation Edition。此项未测性能。
- **CLI、MCP、公开 Rust 插件和过渡宿主。** [同文件对照](../tests/test_formo_model_span.py)核对三处原面、两条接缝、顶点尺寸、双面颜色、镜像共享和单件范围、锁层、权限、拒绝跳面、版本过期及失败整批回滚。三块面分成六块，两个交点各有四个邻面。插件和直接命令写出的 FM 一致。
- **回归范围。** 内核 338、SDK 55、真实 WASM 23，独立和过渡工作台各 240，另跑两组各 2 项授权检查与 13 个插件场景。跨入口 1,431 项均通过。更新项目开发环境扩展前留存副本，再验 11 项。DX12 同一独立显卡的 3 项轮廓测试通过。各组有交叉，不相加。Web 编译保留原 `set_scene` 未用警告。Clippy 内核和 SDK 无警告，桌面 154、过渡绑定 89 条均为既有警告。新增打包检查从实际射线取得三面的顺序，跳过中间面会失败。解压后普通桌面窗口、全新系统另列。
- **边界。** 本次以外环之间的真实共边为依据。若两面仅共顶点，或需要跨折面、重复经过同一面，仍然拒绝。对保存的九格斜板分别在九块面内预览沿法线拉高 300 mm，均返回 `pull_scope`、零事件。下一阶段处理分割后的局部推拉。

## 孔环联动发行验证

本地增强包 `dist/FORMO-Rust-c421f2f6.zip` 来自独立检出 `c421f2f6715365b4c7e6d5348c561f6044af6f18`。Windows x64 GNU release，Rust 1.100.1，56,959,865 字节，SHA-256 为 `19BEE0A8670FAAC57A90A27EE64B19C1AE09759F0145082AAE73342D16581141`。每次解压均核对 BUILD 和 42 项校验和。保留 M4 基线，未对外发布。

普通发行程序未挂载插件。每一步在上一次保存的副本上继续，进程间校验文件摘要。按 Ctrl+1、Shift+Z 俯视取景，鼠标拾取后键入距离，撤销、重做、保存并关闭。使用[斜板样本](../examples/model/sloped-through.json)和[实际操作说明](rust-standalone.md)对应的两条轮廓。

| 进程 | 操作 | 点、边、面 | 七条射线命中数 | 体积 m³ |
| --- | --- | --- | --- | --- |
| A | 三角形推穿，L 形压入 100 mm | 26、39、16 | 0 2 2 2 2 2 2 | 4.3961661 |
| B | L 形回拉 40 mm | 26、39、16 | 0 2 2 2 2 2 2 | 4.5271997 |
| C | 按剩余 163.607 mm 推穿，三角形底边外移 190.06578 mm | 26、39、15 | 0 0 0 2 2 0 2 | 3.9332376 |
| D | L 形内侧边外移 200 mm，复查两孔 | 26、39、15 | 0 0 0 2 2 0 0 | 3.8682376 |

四个进程均为 DX12、NVIDIA RTX PRO 6000 Blackwell Workstation Edition，第二个进程在第二次适配器尝试后成功。抽查模块数 76、77、77、77，均未见 Python 或 Qt 模块、子进程及 TCP 连接。全部正常退出。仍属装有开发工具的 Windows 主机，未验全新系统。

包内 CLI 复验四份文件均封闭且绕序一致。另从原样本依序调用编译的 `formo.solid.pull` 和 `formo.solid.resize_opening`，共六次提交，每次一个事件。第一、二份模型查询完全一致。第三、四份将同一十进制距离分别传给桌面和插件时，坐标单轴最大差为 0.000029803 mm，拓扑指纹随之不同。桌面把米值先转成了 f32。将桌面实际提交值 190.06578624248505 mm 交给插件后，四份完整查询逐字段一致，文件内容仅差 `scene.camera` 和 `scene.views`。数值输入仍须消除提前舍入。原始桌面 FM、查询及结果保存在 `dist/FORMO-Rust-c421f2f6-checks/`，用随包 `formo.exe run --open <名称>.fm <名称>.json` 可复查。

## 斜板孔环联动

基线为 `0549c0b2`。第一项正例在完成三角孔和 L 形孔后的首条移边命令报 `opening_scope`。现有 [move_opening_edge](formo-api.md#沿邻边调整贯通孔) 已能从两侧选边。完整孔环统一走[按原邻边滑动](../rust/formo_core/src/model/topology/opening/slide.rs)的实现，含轴向矩形。墙脚没有完整孔环，仍使用支承条带和分点校验。续推与孔环复用[同一组四边侧壁遍历](../rust/formo_core/src/model/topology/connectivity/strip.rs)及位移精度判据。

### 三路审查与反例

1. **几何。** 1 mm 的短邻边有 0.04 mm 错位时，复用单侧的移动向量会在外移 1000 mm 后偏离对侧支承线约 40 mm。现分别沿四条原邻边计算位置，无法保持同一穿透位移时拒绝。32 m 高程的窄斜孔可按两侧原始孔环复核实际推穿方向。另测凹角、收窄过头、邻孔、附加共点与隐藏孤边。未碰触的孔内孤边保留。[内核反例](../rust/formo_core/tests/draw_path/punch/slide.rs)
2. **引用和权限。** 10 m 深孔两侧支承法向略有差异，曾出现从一侧拾取成功、从背面拾取失败。改为先按有向边找到两侧，再用同一参考面。门洞移动会经过第三张共用面的点。按实际端点核对隐藏的面与边，锁层仍查整个定义。两根门柱分别从墙内和墙外操作，隐藏受影响地面或底部支承面时拒绝，仅隐藏不动的另一侧壁时成功。[地面验证](../rust/formo_core/tests/window_opening/connected.rs)
3. **SDK 和工作台。** 世界取点距锐角顶点 0.15 mm 时，两条边都可能在 0.05 mm 捕捉容差内。原插件会按边序选定一条。现有 [snap_points](formo-api.md#捕捉原始边和顶点) 仍给出最近边，同时在歧义时报告 `multiple_edges`。插件拒绝多候选，优先处理过期句柄。线性和 BVH 两条查询路径均验证。成对孔环里不能滑动的共线分段不得触发整件移动。[视口检查](../rust/formo_workbench/src/viewport_native.rs)另将一侧原边反序，从两侧核对四个端点的预览位置和墙厚。

### 验收证据

- **原生输入回放。** [斜板序列](../rust/formo_workbench/src/desktop_replay_inset.rs)扩至 240 步。两孔贯通保存重开后，三角孔水平边悬停取消、鼠标确认、撤销、按数值确认，再撤销重做。再打开时移 L 形孔内侧边。第一次试验预期 x 为 3.32 m，实际吸附至横长边中点的 x 为 3.30 m。保留该近旁点击，按 200 mm 净增量检验，核对额外两条射线、26 点 39 边 15 面、约 3.8682375 m³、封闭性、方向、原对象及撤销重做后的文件。另跑连续墙带和带分割的门窗。DX12 在 NVIDIA RTX PRO 6000 Blackwell Workstation Edition 上通过，记录启动时第二次适配器尝试成功。
- **CLI、MCP、插件与过渡宿主。** [七项对照](../tests/test_formo_model_slide.py)中，正背拾取得到相同几何，直接命令和编译插件的 FM 一致。三角孔宽度从 1.30 m 变为约 1.43 m，另一标注未动。L 形孔继续改宽后首条标注仍在。镜像的共享与单件范围、原边和动点引用、正反涂装、失败整批回滚、一次撤销重做、过期重试和文件重开分别验证。
- **范围。** 一对完整孔环和单段四边侧壁。端点有多余连接、邻边共线、移动会跨过顶点或无法保留原始引用时拒绝。一般开口接触外环时的融合后置。实际发行包与无开发工具的全新系统分别记录。
- **捕捉复测。** 常规回归曾有 7 项失败。4 个角点用例揭示了提前拒绝多边命中的回归。现按局部存储精度证明命中原顶点后再核对邻接，另测偏离 0.02 mm 的反例。另 2 个 MCP 用例和桌面插件复测过期句柄优先返回 `conflict`，刷新句柄后原位置仍报 `snap`。1 个重合摆放用例分别对比单一摆放和 32 个摆放，保留最近边，跨摆放也报告歧义。对同一组目标的单次探针与批量探针逐字段一致。
- **全套。** 内核 325、SDK 55、另跑编译 WASM 23。工作台独立与过渡构建各 238 项，另跑两组各 2 项授权检查和 13 个实际插件场景。跨入口回归 1,428 项通过。另核验项目环境 11 项及同组 DX12 显卡测试 3 项，Web 目标通过编译，保留 `set_scene` 未使用警告。Clippy 内核与 SDK 无告警，桌面和过渡绑定分别保留 154 和 89 条既有告警。上述数字按测试范围分别统计，有交叉。性能基准与未选用的后端不计入。

## 沿现有侧壁修改深度

以 `bf01c447` 为基线。[首批四项](../rust/formo_core/tests/draw_path/punch/extension.rs)在原路径均被 `pull_scope` 拒绝。现从单环顶面或凹底的每一条边穿过相邻四边形，在同一支承面上取得完整孔环。复用 [SurfaceGraph](../rust/formo_core/src/model/topology/connectivity.rs) 和已有侧壁。支持倾斜、非矩形、凹多边形和重开后再次推拉。每次确认仍只有一步历史。

### 审查后的修正

- **净空。** 回拉时只检查原始支承环到新位置的体积会漏掉旧顶面经过的障碍。现在区分动面实际扫过的区间与保留的侧壁。凹底从 125 mm 回到 165 mm，遇到高度 145 mm 的独立隐藏线就拒绝，继续向下远离则成功。另验 325 mm 的凸台回拉经过 300 mm 的线。
- **精度。** 在高程约 1,026 m 的斜板上，已有位移单轴误差 0.04883 mm，简单取点积会放大到 0.05634 mm。[按轴求出的可行深度区间](../rust/formo_core/src/model/topology/pull/extension.rs)须同时满足每对顶点。保留原始支承方向，另外核对从当前坐标开始的实际增量。
- **属性。** 短推再贯通曾缺失背漆与图层。新建洞壁在有完整背面时沿用一步贯通的继承规则，单独改过的侧壁不被重涂。仅部分遮住轮廓的折返面曾让不同起点产生不同涂装。现在要验证完整投影，轮换三个角都按薄片处理。
- **拾取与权限。** [首击查询](../rust/formo_core/src/model/batch/topology.rs)同时服务矩形和一般轮廓。隐藏侧壁、背面或仅锁住边的图层都不得给出贯通吸附。20 mm 的小三角形中一个角偏离 0.04 mm，旧命中法线会令预览端点偏约 0.25 mm。现分别返回拾取法线与世界运动轴。编译插件与视口按同一轴预览，镜像摆放也复核。

### 实际验证范围

- **桌面输入回放。** [斜板回放](../rust/formo_workbench/src/desktop_replay_inset.rs)走完 194 步。三角形先贯通，L 形下推 100 mm，保存重开后回拉 40 mm，按当前提示贯通。逐次撤销重做，最终重开有 26 点、39 边、15 面。另一组回放保留同一圈墙的地面、窗、相邻门及壁龛。未据此推断普通发行窗口已经验收。
- **CLI、MCP 与插件。** [跨入口回归](../tests/test_formo_model_punch.py)比较一步贯通和先推入再贯通。除单独改漆外，最终网格及面属性相同。底面失效，侧壁与动点可唯一定位。原生 CLI 把尺寸绑定到固定端与动端。过渡宿主只执行几何操作、撤销重做和保存，读取尺寸由原生文档完成。尺寸从 100 mm 变为 60 mm，最后用编译插件贯通后约为 223.607 mm。原绑定路径和固定端不变。
- **范围。** 要求单环、无多余共点的动端与一一对应的直侧壁。不能跨过原支承环或留下小于等于焊接容差的高度。多段侧壁和带孔动面另行处理。全新 Windows、人工体验另验。

用 `cargo test --frozen --manifest-path rust/formo_core/Cargo.toml --no-default-features` 运行内核共 318 项。Rust 工作区 55 项，另有编译插件 23 项。独立与过渡工作台各 236 项，另跑原生插件集成、授权和全流程回放。原生与过渡宿主、Rust 与 WASM 的 pytest 组合 1,421 项。更新过渡扩展（`ad1226c3abaec483`）并复核 11 项。DX12 在 NVIDIA RTX PRO 6000 Blackwell Workstation Edition 实机通过 3 项轮廓检查。无绑定内核与 SDK 的 Clippy 均无警告，工作台及绑定各保留 154、89 条既有警告，对比上次无新增。Web 编译通过，保留 `set_scene` 未使用警告。

## 面内轮廓推到连通对面

以 `79d65a7c` 为几何基线。初跑三项小例，两项把拟穿透的背面当作障碍返回 `pull_contact`，第三项正确拒绝分开的两片。对[同一对象的完整分区](../rust/formo_core/src/model/topology/pull.rs)扩展[净空检查](../rust/formo_core/src/model/topology/pull/sweep.rs)。沿原始共边验证方向、连通性和支承面，逐点确认余量。复用已有侧壁生成、面移除、双面涂装和来源记录。保留旧的矩形触边与洞边控制。工作台只在首次拾取缺少预计算提示时查询一次 `pull_target`，每帧沿用手势内的结果，提交仍按修订核验。

### 三路复核与回归

- **几何方向。** 局部判定最初可绕过原有矩形的拒绝条件。翻转方盒的一张相邻侧面，三角形或矩形都可错误打通。现要求前后支承面的每条边都能找到相反使用记录。三面共边的地面仍可编辑。分离薄片、倾斜相交、另一块待推分区、已有孔和中途孤边均不能充当背面。
- **存储精度。** 以首点定高时，四角高度依次为 0、0.048、0、0.048 mm 的背面会随起点改变结果。现在逐点约束，四种起点均拒绝 `-200.04mm`，均能在 `-199.976mm` 处落到中间高度 0.024 mm。另在 32 m 高处的 1:2 斜板上，90 mm 短边使存储后的三角形法线误差放大。平行性改由两个支承面核对，保留每个角沿实际法线的位移核验。见[九项内核用例](../rust/formo_core/tests/draw_path/punch.rs)。
- **接口与数据。** 射线穿过空洞后，旧句柄此前可能报未命中。现在先核对目标摆放，再区分过期与未命中。目标查询无历史，隐藏背面不给提示。不同次序开孔后仍能改已有窗宽，保留第三方分割、尺寸、层和双面材质。另测先移除局部编号较小的内面，核对后续面索引变化与来源。失败整批无事件，成功一次撤销。

### 入口验收

- **工作台输入回放。** [167 步斜板场景](../rust/formo_workbench/src/desktop_replay_inset.rs)在 DX12、NVIDIA RTX PRO 6000 Blackwell Workstation Edition 上完成。第二块板上依次画出三角形和凹多边形。首次 P 检查提示后取消，再拾取并在接近对面时吸附。另一处使用状态栏原样可输入的距离。包含逐步撤销、重做、保存和重开。[同一墙圈](#同一墙圈的门窗和地面)及原有壁龛回放也通过。
- **CLI、MCP 和插件。** [跨入口用例](../tests/test_formo_model_punch.py)比较单批操作、两轮 MCP 会话和编译的 Rust 插件。镜像组件分别验证单件与共享修改。[样板](../examples/model/sloped-through.json)总投影 20 m²，竖向厚 0.25 m，法向厚约 223.6068 mm。先后扣除 1.105 和 2.93 m² 后，体积 3.99125 m³。26 点、39 边、15 面，封闭且绕向一致，五条竖直射线交点数依次为 0、0、0、2、2。开发构建的包内脚本用即时射线和句柄重选面，按余量推拉与插件 `through=true` 每步输出的 FM 字节一致。
- **回归。** 原生内核 312 项通过，4 项按配置忽略。Rust 工作区 55 项通过，33 项忽略，另跑实际 WASM 专项 23 项。两种桌面配置各 235 项通过、41 项忽略，单独运行插件授权和原生插件套件。Python 宿主、接口与原生进程回归 1413 项通过。过渡扩展 `c506478a55d29612` 安装后复核 11 项。DX12 硬件轮廓专项 3 项通过。Web 目标编译通过，保留原有 `set_scene` 警告。原生核心和 SDK 的 Clippy 零警告。桌面 154 条、绑定 89 条，按源码与上轮对比无新增。
- **边界。** 只贯通被同一背面完整覆盖的内环。一般凹底二次推拉与一般轮廓洞边改宽仍需验证。贴边矩形继续用原来的边界规则。回放与开发构建不替代普通发行窗口或全新系统验收。

### 斜面贯通发行验证

本地包 `dist/FORMO-Rust-bf01c447.zip` 固定提交 `bf01c4476c7825fb035afeb6c40a289bdba94a1b`，在独立检出与构建目录用 Rust 1.100.1 编译 Windows GNU x64 release。共 56,886,958 字节，SHA-256 为 `A2D2E14084CDB47A38131597B199382C23E479EC6B8D580E5B6DE309967F20C8`。两次解压各核验 42 个摘要和清单。含 7 个可选 WASM。随包 [sloped-through.fm 配方](../examples/model/sloped-through.json)创建已画好两个轮廓的斜板。普通发行窗口检验推穿，空白斜面起步的绘制过程见上方输入回放。

- **进程一。** 普通窗口自动化真实键鼠，独立打开样板副本，无插件。俯视适应后按 P 点三角形，提示 `-223.607mm`。Esc 后撤销仍禁用。重选后沿投影方向仅用鼠标移动 11 像素并确认，吸附贯通。一次撤销回到已保存，重做恢复修改，再保存并退出。得到 `斜板初孔.fm`，20 点、27 边、10 面，体积 4.723750076 m³。
- **进程二。** 在另一目录打开上次保存文件的逐字节副本。点 L 形内面，照状态栏输入 `-223.607mm`。此次输入法先确认文本，再回车提交。原孔与凹角仍在。单步撤销、重做、保存并退出。得到 `斜板双孔.fm`，26 点、39 边、15 面，体积 3.991250163 m³。两个进程均在 DX12 和 NVIDIA RTX PRO 6000 Blackwell Workstation Edition 上运行，退出码为 0。
- **复核。** 用随包 CLI 在同一初始文件依次调用编译的 `formo.solid.pull`，每次按最新句柄、射线和 `through=true` 执行。两份模型的网格、属性、对象引用、封闭性、法向和五条射线结果均与桌面相同。FM 内容差异仅为 `scene.camera` 和 `scene.views`。本地 `dist/FORMO-Rust-bf01c447-checks/` 留有两份 FM 与同名查询及结果，执行 `formo.exe run --open 斜板双孔.fm 斜板双孔.json` 可复核 `results`。
- **环境。** 进程搜索路径隔离，未加载 Python 或 Qt 模块，采样时未见子进程或 TCP 连接。开发机仍安装开发环境。全新 Windows 及人工体验未验。本包尚未包含通用凹底续推。

## 多分区按局部环推拉

基线 `612014e0`。先加[八项反例](../rust/formo_core/tests/draw_path/local_pull.rs)，七项在旧实现遇到整体数量约束，无法区分间距安全与存在障碍。用原环、边的有向使用记录和共边连通性判断。预览和确认都调用 [formo_core](../rust/formo_core/src/model/topology/pull.rs)。同一个 [SurfaceGraph](../rust/formo_core/src/model/topology/connectivity.rs) 同时服务局部区域和原有洞口。视口只保存可选面及其环，推拉时仍在命令内按实际有符号距离核验。原始面的索引只在当前快照内有效。

### 增量审查与修正

- **几何。** 已在修改前后分别运行窄三角、翘曲凹面、共缝邻面反例。窄三角在 512 m 附近跨过存储精度分界，每轴误差合格仍会使顶面翻向。凹尖沿推拉方向投影会穿过本面外边，邻面上一个离面 0.038 mm 的凹尖也会越过孔边。现对原面、支承邻面及实际存储顶盖在推拉正交坐标中重查方向、环与孔。用顶盖最大横向偏移的两倍保护非相接边界。三类反例均在写入前拒绝，保留相邻的安全形状。11 项局部推拉用例通过。
- **数据。** 隐藏目标不能写。完整建图后才复核原有洞口控制。200 mm 厚墙上保留待开窗，在其右侧面另画三角并推入 350 mm，重开仍能推穿旧窗。先打通再做同样的侧面编辑，重开后仍能改窗宽。若侧面凹进 1700 mm 会挡住已有开窗路径，返回 `opening_controls`。覆盖仅背面着色、保留底面、异色分区、镜像摆放的单件与定义编辑、同批失败回滚和接缝两端尺寸锚点。
- **工作台。** 混合样例中未限定面号的吸附会把另一块面的移动吸到 −200 mm。原测试复现后，限制为同一对象、同一面并回归原窗板吸附。对原始环两侧 0.05 mm 的推拉起点拒绝，0.2 mm 允许，三角剖分对角线仍可选。见[视口测试](../rust/formo_workbench/src/viewport_native.rs)。
- **插件。** [formo.solid.pull](../rust/plugins/solids/src/pull.rs)使用一次射线查询和一次边界捕捉。保留默认几何射线语义，隐藏的前片也可被查询，写入明确拒绝。实际视口按可见面命中。插件限定到调用者指定的一个摆放，不代替场景遮挡判断。CLI 对已有对象做第二次编辑前，从第一步预览结果重新取句柄。不能沿用旧句柄。
- **验收。** [斜板回放](../rust/formo_workbench/src/desktop_replay_inset.rs)扩展到 90 步。先单独抬升并撤销，再在同一张板上添加不相交的三角形，分别推拉。L 形沿法线抬升 300 mm，保存、关闭和重开，三角形沿法线下压 150 mm，再保存重开。最终 22 点、31 边、12 面。逐步撤销重做检查对象身份和内容。DX12、NVIDIA RTX PRO 6000 Blackwell Workstation Edition。原墙圈回放 177 步、带分割墙脚回放 132 步仍通过。[跨入口对照](../tests/test_formo_model_local_pull.py)核对几何、属性、命中、授权、历史和 FM 重开。运行测试用 Python，原生桌面、CLI、MCP 与 WASM 无此运行依赖。
- **回归。** 原生内核 303 通过、4 忽略，SDK 工作区 55 通过、33 忽略，另测编译后的 WASM 23 项。独立与过渡工作台各 235 通过、41 忽略，另测授权、独立宿主插件和 3 项 DX12 轮廓。跨入口与必需扩展测试 1406 通过。更新项目虚拟环境后核对扩展源码标识 `55bbc5119aae584f` 并重跑 11 项。内核原生模式和 SDK Clippy 零警告，过渡扩展 89、桌面 154，逐条与上个阶段比对无新增。Web 编译检查通过，仍有未使用的 `set_scene`。这些数字包含重叠用例，分别记录。
- **边界。** 本阶段支持完整反向共环和整圈自由边。部分共边、活动环含第三个面、难以证明净空的接触暂拒绝。斜线的投影和高度范围若均重叠，可能保守拒绝实际错开的操作。普通发行程序与全新 Windows 机器分别记账。

### 多分区发行验证

从干净提交 `79d65a7c4d2f7e7f326ce1c32610e4e102c5c1d0` 和独立构建目录生成 `dist/FORMO-Rust-79d65a7c.zip`，56,836,101 字节，SHA-256 为 `717FDE7B339C358703F38B718E4BB5515D0D038490AA0EE7E6C9E68E76EDCA36`。Windows GNU x64，Rust 1.100.1。解压核对 40 个摘要和清单，含 7 个可选 WASM。打包冒烟分别比较原生命令和显式加载的 `formo.solid.inset`、`formo.solid.pull`，两步输出分别逐字节一致。此包止于独立分区推拉。

- 两次普通工作台进程都未加载插件。通过窗口自动化操作键鼠，使用 DX12 和 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。运行时 PATH 隔离，未带 Python 及文档服务，抽查未见 Python、Qt 模块、子进程或 TCP 连接。两次退出码均为 0。第二次曾无法获取前台焦点，重新连接同一窗口后完成。开发机已装工具，全新 Windows 单列待验。
- **首次。** 打开随包 `sloping-sheet.fm` 副本，俯视选中斜板。L 后轻按 Ctrl，拾取六个内点闭合 L 形，再画不相交的三角形。P 抬升 L 形 300 mm，撤销、重做和保存。包内 CLI 读到 19 点、25 边、9 面，面积 25.219464 m²。
- **续编。** 新进程打开同字节副本，恢复俯视构图。拾取三角形，输入 `-150mm`。撤销一次回到保存点，重做再存盘。仍为同一对象，22 点、31 边、12 面，面积 26.118335 m²。逐点检查斜板法向位移。原 19 点、25 边及非目标面未改变。四条开放外边、单一连通面组、无退化面。两份文件各用 7 条射线检查未编辑区和两处分区。
- **跨入口。** 从随包原件重放四次插件命令。距离按桌面实际传入的单精度米换算后，两次 `read_meshes`、`inspect` 与 `cast_rays` 完全相同。FM 内容仅相机和视图不同。若直接提交双精度的 300、−150 mm，个别坐标相差约 0.000060 mm，仍在精度内，不能宣称句柄逐字相同。
- **复核。** 本地 `dist/FORMO-Rust-79d65a7c-checks/` 含两份 FM、查询和 `.results.json`，均已用包内 CLI 再读。进入该目录，运行 `..\FORMO-Rust-79d65a7c\formo.exe run --open 斜板续拉.fm 斜板续拉.json`，比对 `results`。

## 斜面闭合分区与推拉

在 `d26b5cef` 后复核[交互输入](../rust/formo_workbench/src/modeling_tools.rs)、[公开插件](../rust/plugins/solids/src/inset.rs)、[局部轮廓](../rust/formo_core/src/model/topology/edit/inset.rs)和[线段接合](../rust/formo_core/src/model/topology/edit/crossings.rs)。为 `adjacency` 增加可选的 `with_placement`，插件按当前路径一次查询所选面，把世界坐标转回定义。闭合、孔归属、交点、正反面漆与来源由内核统一校验。新增命令不要求插件上传整模。

- **几何与权限。** 隐藏面曾可产生可见新边，现拒绝画入。两组短孤边斜穿目标平面，端点离面分别约 0.061 mm 和 0.031 mm。现按端点距离和线段方向拒绝这两类接合。测试还覆盖凹形、反序、保留直线分点、一根原边按顺序拆成三段，以及大坐标舍入新增接触被拒绝。见[内核测试](../rust/formo_core/tests/draw_path/inset.rs)和[跨入口用例](../tests/test_formo_model_profile_loop.py)。
- **引用与回滚。** 比较 CLI、MCP、WASM 和过渡宿主。私有副本及共享定义两种范围都保留锚点，嵌套镜像下的单件写入不影响同级或原件。遮蔽、旧句柄、越权或后续步骤失败时不发成功事件。重开后比较网格、属性与引用。读取命令只报告定位结果，实际可写性以预览和提交为准。
- **镜像读取。** 初次联测 1,395 项通过，镜像前后比较局部邻接的两项失败。变换改按需返回，保持默认局部读取稳定。保留原断言并增加[镜像前后及撤销重做的显式坐标架对照](../tests/test_formo_model_sections.py)，覆盖 MCP 自有和绑定文档以及检查器插件。
- **桌面。** [斜板回放](../rust/formo_workbench/src/desktop_replay_inset.rs)在按下鼠标后先松 Ctrl 的序列曾停在第 7 步。修正起笔修饰键采集后，50 步通过。检查退回和取消不改文件，重新起笔，锁 X 输入 3000 mm，闭合 L 形并沿斜面法向抬升 300 mm。检查逐步撤销重做、保存关闭、重开与原对象一致。使用 DX12 和 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。原墙圈与墙脚分割回放同时保留。普通发行程序与全新系统另验。
- **复测。** 原生内核 292 项通过、4 项按配置忽略。Rust 工作区 55 项通过、33 项忽略，另跑编译后的 WASM 专项 23 项。独立与过渡工作台各 232 项常规测试通过、41 项忽略，各补跑 2 项入口授权测试。独立程序的插件套件覆盖 13 个实际场景。完整运行 `test_formo_model*`、`test_formo_native*`、`test_formo_rust*`、`test_formo_wasm*` 和扩展一致性检查，合计 1,397 项通过。验包新增步骤已用开发机 release CLI 与实际 WASM 核对。对同一斜板副本，直接分区和插件生成的 FM 字节一致，重开再选面推拉得到 16 点、22 边、8 面，表面积约 25.83773 m²。
- **集成检查。** DX12 硬件轮廓 3 项通过。原生内核和 SDK 工作区 Clippy 零警告。桌面 154 项、过渡绑定 89 项，按文件、源行内容和消息与前一基线对照未新增。Web 编译通过，已有 `set_scene` 未使用提示保留。开发环境先验证 wheel 与内核源码一致并备份现有安装，更新后扩展与尺寸专项 11 项通过。
- **此阶段限制。** 闭合轮廓须在面内，不消费边界。多块独立分区此前会因整体数目限制失去推拉。下一步按局部环分别检查，逐一证明扫过区域可用。

## 分割手势与发行验证

首轮增强包来自干净提交 `2df78fa2ef5823883c90b0d1af97f7abf42e279c`。Windows x64 独立发行 ZIP 共 56,734,181 字节，SHA-256 为 `915B191BEE34C51E89C6781C5D1934B4A3F0C84307F3A35946E63E853B717556`。解压核验 38 份文件，含 7 个可选 Rust 插件。随包的斜面模型经 CLI 直接分割与显式加载 `formo.solid.divide` 保存的 FM 相同。此版起笔需要按住 Ctrl 点外边，实际窗口自动化无法同时保持该键和点击。按住手势的证据来自工作台输入回放。

为允许先放开修饰键再用笔或鼠标点选，原生 L 工具也接受单独轻按 Ctrl。从已有的 [ControlTap](../rust/formo_workbench/src/tool_cursor.rs) 读取未被组合键或点击消耗的一次松开。仅在单选顶层独立对象并尚未下笔时分割，取消与换选区释放状态。沿用相同的可见面拾取、命令和事务。

[连续工程回放](../rust/formo_workbench/src/desktop_replay_room.rs)在增加操作前停在第 103 步，未进入分割。接入后同一 DX12 独显通过普通墙圈 177 步和已有墙脚分点 132 步。第 96 步按住 Ctrl 选边后取消，随后检查轻按进入、Esc 取消、切出再切入。单次分割使修订从 23 到 24，自动退出，撤销、重做再撤销后调整洞口。普通文件改宽前后各复查 37 条射线，两种墙脚文件各复查两组 14 条。窗宽从 1,500 调到 1,400 mm，门宽从 1,000 调到 950 mm。两种桌面配置各复验 230 项和 2 项授权，另验 13 个插件场景和 50 项集成测试。Web 编译通过，工作台静态检查未新增警告。

**轻按 Ctrl 的独立发行验证。** 从干净提交 `d26b5cef39657598872ec71df80e62f8ac9f35f0` 打出 Windows x64 ZIP，56,719,598 字节，SHA-256 为 `913FC8E45E1BF7DA603DE06145BD8D119CFDD0CE1CC8D8C5225C4E2BD63263CC`。解压核验 37 项摘要及清单本身。先后启动三个独立的普通发行进程，均使用 DX12 和 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，分别在第 3、2、2 次尝试取得适配器。窗口由自动化操作，未启用回放功能或插件。抽查时均无 Python 或 Qt 模块、子进程或 TCP 连接，退出码均为 0。这是隔离的开发机测试，全新系统仍待验证。

- **斜面初分与续画。** 打开随包 `join-wires.fm`，俯视取景，选中对象，L 后轻按 Ctrl，在上下边中点分割。一次撤销、重做后另存。新进程打开等字节副本，在右侧子面的两边中点再分割，撤销一次回到保存状态，重做后保存。两次读回依次为 16 点、18 边、3 面和 19 点、24 边、4 面。X = 2 m 处四组交点的接边数为 4、3、2、2，X = 3 m 处两组为 3、4。两次对象 ID 不变，面积均约 21.416408 m²。用包内 CLI 显式加载 `formo.solid.divide` 从每步原件独立执行，逐项核对句柄、拓扑、材质图层和射线。首份文件仅差工作台的相机和视图记录，第二份字节相同。
- **保留分割后改洞宽。** 从随包 `connected-room.fm` 副本出发，正视拾取墙圈，在窗右侧连接墙脚与墙顶中点。保留 X = 4 m 的分割线，用 M 拾取窗右边输入 `-100mm`，右视拾取门右边输入 `-50mm`。三次确认分别撤销重做，再连续撤销三次回到保存点，全部重做后保存。CLI 读回同一个对象、34 点、52 边、19 面，保留五条三面共边和一条地面开边。窗 1400 × 1500 mm、门 950 × 2100 mm、墙厚 200 mm、面积 210.45 m²。39 条射线覆盖两侧墙面、洞口净空和侧壁、地面、门下以及分割线两侧的不同面。此次从已有墙圈继续编辑，从空白操作的证据见[前一发行版](#同一墙圈的-windows-发行程序)。
- **复核。** 本地 `dist/FORMO-Rust-d26b5cef-checks/` 保留三份 FM、同名查询及 `.results.json`。进入该目录，运行 `..\FORMO-Rust-d26b5cef\formo.exe run --open 墙圈分割.fm 墙圈分割.json`，将返回的 `results` 与存档对照。

## 多面对象的分割和孤边接合

本轮继续使用同一份原生文档。桌面按住 Ctrl 用 L 选择两处外边，命令和 Rust 插件使用 `cut_face`。接合只影响本次分界线上的已确认孤边。[斜面配方](../examples/model/join-wires.json)和[墙圈回放](../rust/formo_workbench/src/desktop_replay_room.rs)分别检查接合与已有开洞后的再次编辑。

| 范围 | 输入和判据 | 验证结果 |
|---|---|---|
| 拾取 | 封闭方盒可见的两条下边、低檐外偏 2 像素、离边 0.075 mm 的平行线 | 修复前能切到不可见的底面，或因悬停位置和边序改变结果。现在未锁轴的第二次拾取独立取点，确认两端共同原面和弦中点的首个命中。交换边序仍拒绝歧义。 |
| 局部图 | 斜面带相邻立面及十字、丁字、共线三种接触，另保留一条离面孤边 | 从 13 点、11 边、2 面到 16 点、18 边、3 面。十字交点度数为 4，丁字为 3，共线段沿用原 ID，两子面各 8 个角。拆开的边继承原颜色和层，正反面异色保留。 |
| 精度 | 1,024 m 处间距约 0.061 mm 的交点，两次舍入累计约 0.092 mm，斜向边舍入后覆盖隐藏段，折线绕过原弦后切到隐边 | 四项先证实会错误放行。[内核测试](../rust/formo_core/tests/draw_path.rs)要求两种边序都拒绝且无提交。离开面 0.02 mm 的投影交叉保留独立。 |
| SDK 和数据 | 经过平移的 1,200 mm 边和 16,200 mm 边，镜像实例的单独编辑与共享定义修改 | 复用两次批读。第一批读取吸附和摆放，第二批只要两条局部邻接。原顶点可复用，偏离 0.02 mm 仍拒绝。[6 条尺寸](../tests/test_formo_model_cut_face.py)在重开后保持路径和端点。CLI 直接写入与经 MCP 调用 WASM 插件、撤销重做后保存的 FM 逐字节一致。 |
| 后续编辑 | 带门窗的参数墙顶面，推穿的窗膀，窗旁无关分界 | [有损分割](../tests/test_formo_model_free_window.py)会返回 `opening_scope` 或 `opening_controls`，原厚度或洞宽仍可调整。两种分段的墙面正常切开和重做后保留全部 7 个移边控制。 |
| 实际工作台输入回放 | 单客户端，DX12，NVIDIA RTX PRO 6000 Blackwell Workstation Edition | 普通和已有墙脚分点分别 165、120 步。两者均经过取消、提交、撤销和重做。撤销分界后继续调整窗和门。跨进程查询原墙圈保存文件，改宽前后各 37 条射线核对墙厚、转角和无门槛，面积约 209.98 与 210.45 m²。两份分段墙脚文件另各查 14 条射线及两个原分点。 |

局部原段求交复用 `formo_core` 的有限段谓词。建图仍保留作者给出的连接。按[接合边界](formo-api.md#按外边位置分割面)限制一次最多接合 64 条孤边，暂不穿过其他附面边、孔或多块支承面。工具由宿主核对选择和版本。真实发行窗口、回放、无界面测试与干净系统验收分列。

**复测方式。** 在项目根目录执行以下命令。Rust 用例直接链接同一内核。集成组使用项目测试环境、已编译的 CLI 与插件，桌面回放需空闲的图形客户端。

```powershell
cargo test --frozen --manifest-path rust/formo_core/Cargo.toml --no-default-features --test draw_path
cargo test --frozen --manifest-path rust/formo_workbench/Cargo.toml --features standalone --lib -- cut_ --test-threads=1
python -m pytest -q tests/test_formo_model_cut_face.py tests/test_formo_model_free_window.py
```

[独立打包检查](../scripts/test_formo_standalone.ps1)限制子进程环境。斜面用射线定位原面，在两处檐口捕捉中点，先检查未请求接合时整批拒绝，再比较直接调用与插件保存的文件。另见[桌面操作](rust-standalone.md#代表工程与验收)。

**回归范围。** 原生内核常规组通过 283 项，默认略过 4 项。SDK 工作区通过 55 项，默认略过 33 项，另行指定实装插件组通过 23 项。独立工作台和过渡工作台各通过 230 项，各默认略过 41 项，另验各 2 项入口授权。独立宿主还执行 13 个实装插件场景。Web 目标编译通过，保留原有 `set_scene` 未使用提示。独立内核和 SDK 的 Clippy 均无警告。工作台与过渡绑定各有 154 和 89 条，与上一阶段的文件、代码和诊断逐条相符。独立工作台的轮廓测试在相同 DX12 独显上通过 3 项，其中一次适配器初始化在第二次尝试时恢复。过渡扩展源码指纹 `ca588746f898efb0`，先在隔离目录核对 4 项，更新开发环境后再验 11 项含尺寸引用的用例。开发回归需要 Python，交付程序单独检查。

模型、原生工作台、SDK 和 WASM 集成组在完整环境下通过 1,391 项。末次构建单独复验时，命令未传入工作台测试程序路径，通过 1,380 项，跳过 11 项。随后显式配置两个工作台并补跑相关 6 份测试文件，50 项通过，覆盖全部 11 项。

## 已有分点的局部接合

本阶段保持 `1ec2afcb` 的文件和发行记录。新增能力覆盖一段连续直线上的多条原边。可在已有顶点结束，或把接触端落在不同边的内部。前后两侧独立匹配，保留原有地面分点、边序、引用及属性。详见[接口边界](formo-api.md#矩形接合已有边界)。

- **内核**　[局部用例](../rust/formo_core/tests/window_opening/splits.rs)先在旧实现复现分区误拒与找不到推穿目标，再验证从两侧起笔、接触链跨过多个分点及回滚。沿用有向边、全邻环拆分、同一支承面的截断和来源映射。一个原边分为三段，或两条原边各分为两段。后续仅保留实际有面使用的接触段。会留下无边相连的孤点时拒绝。原有无关孤边不变。
- **三路复核**　部分地坪只与 300 至 700 mm 之间的中段相接。原先向内移 301 mm 会产生局部重叠。现在检查两端经过的完整范围，从任一侧移 299 mm 允许，300、301、500 mm 均拒绝。实际复现同一网格前方 0.15 mm 的遮挡面漏检、异主重合端点因边序而误选，以及对角线分区后的普通角点被拦截。[视口](../rust/formo_workbench/src/viewport_native.rs)按可见原面和邻边核实权限及遮挡，普通角点仍可作独立绘制参考。
- **跨入口**　[对照](../tests/test_formo_model_connected.py)在模型内核、过渡宿主、CLI、MCP 和 Rust WASM 插件间按实际支持的操作比较。两侧分段不同的门窗在插件改宽、回放和重开后，两个固定地面分点的 300 mm 标注不变。另用三种边漆分别核验 2、1、2 个后继的颜色、图层和软隐藏标志，包含反向原边、镜像组件、独立和共享编辑。整批失败无提交。
- **桌面回放**　[脚本](../rust/formo_workbench/src/desktop_replay_room.rs)从空白执行原有 147 步，再从开窗后的同一对象副本出发，用 `snap_points` 和 `split_edge` 在外侧 Y = 1200、内侧 Y = 1500、1800、2100 mm 准备分点。另 102 步使用工作台输入，正反方向起笔，取消、不足深度拒绝、推穿、两次改宽、撤销重做、关闭重开、再改两边。原生输入与造样命令分开计。几何仍是一件对象，留下 34 点、51 边、18 面，地面三段边界，五处三面共边。两份保存结果分别用 14 条射线核对，面积为 209.98 和 210.45 m²。未将回放计作普通发行窗口。
- **验证**　`cargo test --frozen --no-default-features --manifest-path rust/formo_core/Cargo.toml` 通过 275 项，另 4 项忽略。Rust 工作区 54 项通过、33 项忽略，另以已编译 WASM 模块运行 23 项。两种桌面构建各 224 项常规测试通过、41 项忽略，另各跑 2 项授权和原生宿主的 13 个插件场景。模型、原生文件、Rust、WASM 与必需扩展的集成组 1,382 项通过。硬件回放为 DX12、NVIDIA RTX PRO 6000 Blackwell Workstation Edition。Web 目标编译通过，保留原有 `set_scene` 未使用警告。同一适配器的 3 项轮廓回归通过。内核和 SDK 的 Clippy 无警告，工作台和 PyO3 分别保留原有 154 和 89 项。项目测试环境已核对源码指纹 `0e951090703dcbb4`，11 项安装与尺寸检查通过。
- **范围**　接合须由同一面承托全部接触段。跨转角、跨多块支承面、穿透后产生无边相连的孤点、移边越过原分点均拒绝。这一组测试未放开非正交开洞。全新无开发工具的 Windows 安装仍待单独验证。

## 同一墙圈的 Windows 发行程序

本地增强包 `dist/FORMO-Rust-1ec2afcb.zip`，56,567,912 字节，SHA-256 为 `0F91734284CE8B365370FECEFC9188A6461204303B8EBB732A838BA41E4364EE`。在提交 `1ec2afcbb4a216f264ad6a52a8354afbb8c1586a` 的干净副本执行 `./scripts/package_formo_standalone.ps1 -RequireClean -WithPlugins`，使用 rustc 1.100.1 和 `x86_64-pc-windows-gnu`。核对 36 个文件、BUILD 中的完整提交号、35 项清单摘要及使用说明。基线 `64afef6f` 未改。

- **解压验证**　[脚本](../scripts/test_formo_standalone.ps1)启动包内 CLI，重放由[Rust 示例](../rust/formo_cli/examples/connected_room.rs)录制的 `connected-room.json`。从空白生成一件对象和一次提交。在包内 `connected-room.fm` 上重新捕捉门边，原生命令和显式加载的 Rust WASM 插件各自将门宽从 1000 改到 950 mm。另存结果逐字节一致。
- **普通桌面 A**　从另一份解压目录直接打开 `formo_workbench.exe`。通过系统窗口输入键盘和指针，未启用回放构建或插件。俯视 R 吸附原点，输入 8000 × 6000 mm。F 内偏 200 mm，P 拉高 3000 mm。正面在墙上画 1200 × 1500 mm 的窗，P 输入 −200 mm 推穿。转右视，在面内起笔后取消，从墙脚吸附向上画 900 × 2100 mm 门。两次 −100 mm 均被拒，一次撤销即回到分区之前。重做并推穿，M 分别将门、窗加宽 100、300 mm。每次确认后核对撤销重做。等角视图另存 `单件墙圈.fm`，确认保存完成，退出。
- **普通桌面 B**　新解压、新数据目录、新进程打开 A 的文件。M 将门缩窄 1010 mm 被拒，保存状态不变，历史为空。依次收窄门 50 mm、窗 100 mm，各验证一次撤销重做。另存 `重开联动.fm`，确认保存完成，退出。
- **读回两版**　两份文件的唯一对象 ID 一致。鼠标定位的窗左缘 1394.617 mm、窗台 902.485 mm、门左缘 1199.379 mm 保持不变。净宽分别从窗 1500、门 1000 变为窗 1400、门 950 mm，表面积从 209.98 变为 210.45 m²。用包内 CLI 核对两份文件的 32 个角点、49 边、18 面、5 条三面共边和一条地面开边。每份 37 条射线检查内外侧、墙厚、窗台、过梁、侧壁、地面与门下净空。首次补测忘记声明查询单位，修正为 `unit=mm` 后重跑全部射线。本地 `dist/FORMO-Rust-1ec2afcb-checks/` 保留两份 FM、同名查询和结果。在此目录用 `..\FORMO-Rust-1ec2afcb\formo.exe run --open 重开联动.fm 重开联动.json` 可复核后一份。
- **运行条件**　两次均为 DX12、NVIDIA RTX PRO 6000 Blackwell Workstation Edition。进程 PATH 只含 Windows 系统目录。未使用源码、解释器、文档服务或 PyO3。启动及保存后均未观察到 Python、Qt 模块、子进程或 TCP 连接。各自观察到的峰值工作集为 153.2 和 149.7 MiB。两个进程均正常退出。开发机上仍安装着工具链，尚未通过全新 Windows 实机验收。
- **已知限制**　此包仅支持贴合一条未分割的直边。按存储坐标计算，右墙 8 m 和 7.8 m 的差会在贯通提示中显示为 `-199.999809mm`，实测输入 `-200mm` 可正确推穿。基础开放模型不报告封闭体积。完整范围见[接口约定](formo-api.md#矩形接合已有边界)。

后续源码已调整可回填的距离提示。按实际单位重新解析并经过数值框相同的精度转换后，仅允许与原值相同或相差小于 0.0005 mm 的写法。0.002 mm 的厚度差仍保留。模型坐标与贯通容差不变。米、毫米、英尺英寸和小数逗号用例通过，发行包本身未改动。

## 同一墙圈的门窗和地面

在 `3997046b` 的邻接查询上继续验证一个对象。起点为[墙带配方](../examples/model/perimeter-walls.json)，核对矩形 8000 × 6000 mm、内偏 200 mm 和拉高 3000 mm。由当次可见面和原边决定操作，没有拼装四个预设构件。

| 验收入口 | 操作与结果 |
| --- | --- |
| [内核](../rust/formo_core/tests/window_opening/connected.rs) | 正面开窗，下一面从内侧或外侧开落地门。贴边时原边拆为三段，所有邻环同时拆分。贯通后墙外中段消失，墙内中段仍界定原地面。普通平底的支承面可拆成两面，带孔的墙带底面可接成一个环。每次确认核对预览、单事件、撤销、重做、FM 字节和旧引用拒绝。 |
| [原生桌面键鼠回放](../rust/formo_workbench/src/desktop_replay_room.rs) | Windows GNU 开发构建，隔离 PATH，DX12，NVIDIA RTX PRO 6000 Blackwell Workstation Edition。147 个脚本步骤经实际窗口输入，R、F、P 生成周圈，转正视分窗，转右视在墙脚吸附并画门。从门顶向下、从墙脚向上分别成面，验证取消和撤销重做。贴边面推入 100 mm 被拒绝，原修订不变，改为 200 mm 打通。两处 M 分别改宽，逐步撤销重做。保存、关闭、重开，再次改门宽和窗宽。单独核对磁盘与重开内容，比较建模历史时统一相机。 |
| [CLI、MCP 与过渡文档宿主](../tests/test_formo_model_connected.py) | 按射线复查分区后新面，按原边捕捉选门窗边。预览无事件。错误深度、过度缩窄和无写权限均不改变原文档。整批提交一次并可一次撤销。核对正反面、材质层、隐藏和软边、镜像组件、共享定义与仅当前摆放。 |
| [Rust 例子](../rust/formo_cli/examples/connected_room.rs) 与 [WASM 插件](../rust/plugins/solids/src/opening.rs) | 例子在临时原生文档按当前句柄逐步拾取并录制配方。插件只负责捕捉与移边。门脚被消耗的边和内面明确失效，四个尺寸端点仍保留原路径。移边后旧点无法捕捉，旧句柄在新位置写入会冲突。重开后可从门内侧收窄。 |
| 本地发行窗口 | 已通过[本地解压包与跨进程验证](#同一墙圈的-windows-发行程序)。开发回放、CLI 或过渡宿主不计入发行窗口验收。全新无开发工具的 Windows 仍待独立验证。 |

两轮回放（`replay-45`、`replay-46`）各自结束后，另一个 CLI 进程读取保存前后的 `room.fm.bak` 和 `room.fm`。原对象一致，32 点、49 边、18 面。窗、门净宽由 1500、1000 mm 分别变为 1400、950 mm，表面积由 209.98 变为 210.45 m²。每份文件 14 条射线核对双向通孔、贴墙地面、墙厚范围内无门槛、过洞后的边界及两面转角。保留 5 条三面共边和门口的 1 条地面开边，无孤边或退化面。该工程无封闭体积。

最初桌面回放在重开比较时失败。正常保存会记录当前相机，历史检查取的是文档原始视图。改为先验证重开与实际磁盘文件逐字节一致，再以相同视图比较每个模型状态。首轮审查还复现了带门洞的紧凑参数墙失去改厚控件、轻微翘曲孔边进入扫掠区、长边过零时插点漂移、受阻分区占用其他位置及第 256 号面无法拾取。已补针对性验证。高邻接场景复用并查集，6000 个共边面只构建一次连通索引。该用例不用于推算速度提升。

复查中用[内核用例](../rust/formo_core/tests/window_opening/connected.rs)复现了支承面有孔、折返和共点搁板时误放行的情况。现在检查切口及移边经过的每条支承边。相邻地面上的直线分点能沿原线移动，移动会改变另一块面的拐角时整批拒绝。反向输入时拆成两片的支承面各自继承原底面的双面漆。平坦 L 形轮廓仍可分区。

[原生拾取](../rust/formo_workbench/src/viewport_native.rs)在 4096 m 高程用小位移探测内外侧时会丢失精度。现复用面拾取索引，按命中原边和覆盖它的三角形确定内侧。重叠孤边不能因加入顺序不同而改变目标。用另一对象的锁定边作参考可以向外绘制独立矩形，向内分区会被拒绝。确认时按最终绘图平面和中心绘制模式重新判断。

本轮复核在 Windows x64 GNU 工具链上串行执行。可用独立内核的 `cargo test --manifest-path rust/formo_core/Cargo.toml --frozen --no-default-features` 和 `cargo test --manifest-path rust/Cargo.toml --frozen --workspace`，再单列按需启用的用例。桌面使用 `rust/formo_workbench/Cargo.toml`，两种构建均限制单测试线程。

| 范围 | 验收结果 |
| --- | --- |
| 原生内核、Rust 工作区 | 常规分别通过 271、54 项，默认忽略 4、33 项。两组 Clippy 均为 0 警告。用真实 WASM 模块另跑 23 项，未计入速度基准 |
| 原生桌面与过渡桌面 | 各 222 项通过、41 项默认忽略。另跑每端 2 项授权检查，原生插件组覆盖 13 个实际调用场景 |
| 过渡集成 | `tests/test_formo_{model,native,rust,wasm}*.py` 和扩展源码校验共 1379 项通过。开发环境扩展 `eb0b6c8d208d01f6` 另验 11 项来源与标注映射 |
| 视口和静态检查 | 另跑 3 项 DX12 轮廓图形检查，均使用上述 RTX PRO 6000。Web 库编译通过，保留原有未调用的 `set_scene` 提示。桌面及 PyO3 Clippy 分别有 154、89 个既有警告。未将未跑的手动项和专用计时项计为通过 |

## 从原始共边确定局部推拉

以 [`a484adc6` 的失败样例](#连续墙圈的起点)为对照。第一步保留四周余量，验证同一对象中可以跨墙面连续编辑。落地门的接触与合并单列。

- [内核测试](../rust/formo_core/tests/window_opening/connected.rs)从现有墙带配方读取面环。南面推入 80 mm，再推余下的 120 mm。接着从东侧内表面向外推穿，分别从内外两侧调整两处净宽。南窗从 1200 变到 1500 再到 1400 mm，东窗从 900 变到 1000 再到 950 mm。每次预览不写入，正式确认后撤销、重做、保存重开，原始地面与三面共边不变，旧句柄写入失败。
- 局部检查沿有向边识别内面、侧壁和背面。在同一个连通范围内按法线寻找完整覆盖目标区域的相对面，额外检查中间挡面。推拉和移动都复查原始边、孔洞、朝向和边距。独立件与墙圈走同一套操作。一般斜面的面上绘制和任意布尔尚未验收。
- 非矩形山墙反例保留分割边、孤边和另一倾斜面。首次运行误把斜屋顶的包围盒当成实体相交。修正后按实际边段和面截面复核。测试同时拒绝移动到斜屋顶之外、穿越中间三角面、把洞边推过另一张面。无外边进入的面也会检查原始孔环。顶点落在边界时视为接触。
- 本阶段通过 15 项开窗测试、9 项偏移测试、26 项内核单元测试和 113 项相关集成。原生内核所有目标的 Clippy 通过。以上只证明内核与相关接口，桌面连续流程单独验收。

## 壁龛续推与拾取精度

基线 `a70cfe5a` 在[窗与壁龛](../examples/model/window-niche.json)的末次推拉返回 `pull_depth`，没有事件。现在短推保留底面并生成四个侧壁。重新打开时根据当时的环、邻接、位置和朝向确认底面。回拉和续推只移动底面的四个顶点，贯通才移除底面，保留侧壁和相邻洞口。这个版本仍要求完整的正交体块、同方向的洞和至多一个待推内面。不可直接据此推断带地面的墙圈可以开洞。

- [内核用例](../rust/formo_core/tests/window_opening.rs)覆盖六个方向、分段与直接推穿结果对照、重排底面和边表、孔序变化，及异常侧壁失败后仍可重做。[跨入口](../tests/test_formo_model_free_window.py)核对共享与单件、镜像、四个独立侧壁颜色、正反面、图层、边漆、厚度标注、事务、历史和 FM 重开。底面引用打通后报告移除，原面分割产生的歧义消解。
- 第一次[窗口回放](../rust/formo_workbench/src/desktop_replay_window.rs)在壁龛回拉后点中心，误选后方的面。宽 1207 的回归复现了三角剖分对角线的单精度漏选。原生拾取在边界附近用[内核判定](../rust/formo_core/src/model/document/display.rs)先转双精度再做差。即使前景无编辑权限也执行遮挡检查。测试另查边界外一个浮点间隔、真实孔和裁剪，避免放宽命中范围。
- 余厚 124 mm 时，低精度的负向贯通提示原可显示为 `-0.12m`，照输会多留 4 mm。现在由同一单位解析器复查提示，必要时显示毫米值。检查不同小数位、逗号和英制输入后再核对是否贯通。
- 修正后的两次回放均通过。最终回放使用 DX12、NVIDIA RTX PRO 6000 Blackwell Workstation Edition。开窗部分共 153 个阶段，包括右侧 1.4 m 通窗、左侧 0.8 m 壁龛，推入 80 mm、保存重开、回拉 20 mm、捕捉背面打通，再撤销、重做、保存。在窗口关闭后 CLI 分别读备份与结果，原对象 ID 一致，24 点、36 边，面从 15 减到 14，体积从约 1.884 变为 1.740 m³，两次均封闭且朝向一致。另存的双窗文件左窗保持 0.9 m，右窗由 1.4 改为 1.2 m。

集成组 1,371 项通过。内核 259 项、SDK 54 项通过，默认忽略 4 和 33 项。实编 WASM 另验 23 项。原生和过渡桌面各通过常规组 218 项、单列入口授权 2 项。原生宿主另跑 13 个实编插件场景。项目扩展更新后 11 项通过。DX12 轮廓 3 项在同一独显上通过，其中一次初始化在第 3 次尝试恢复。原生内核与 SDK 的 Clippy 无警告。桌面 154 条和过渡绑定 89 条与双窗阶段逐项相同。Web 编译保留已有的 `set_scene` 警告。

### 原生面拾取开销

Windows x64、rustc 1.100.1、release。在同一个[测试程序](../rust/formo_workbench/src/viewport_face_pick_perf.rs)内交替启用和停用原生边界复查。每组重复 6 次，每次在 20 万个三角形的同一索引上完成 384 条射线，各含 128 个内部、未命中和剖分接缝样本。要求命中同一四边形，距离差小于 0.05 mm。索引分配 160,248 字节。建索引、比对和输出在计时外，故障样本单独做正确性回归。

[24 次原始记录](../benchmarks/results/workbench-rust-migration/native-pick-boundaries.tsv)中，按最快有效整批计，紧密排列从 0.3877 到 0.3684 ms，乱序从 88.7152 到 94.0502 ms。后者多 5.335 ms。保留正确性修复，不把两项相加或推算帧率，不再做本项调优。复测命令如下。

```powershell
cargo test --manifest-path rust/formo_workbench/Cargo.toml --release --frozen --features standalone --lib measure_native_boundaries -- --ignored --nocapture --test-threads=1
```

### 双窗与壁龛的 Windows 发行程序

增强预览 `a484adc67424d73f0762f7eae89c040fc1e47046` 来自独立干净签出，未启用 QA。Windows GNU x64、rustc 1.100.1，包内有 7 个默认关闭的 Rust SDK 示例。本地 `dist/FORMO-Rust-a484adc6.zip` 为 56,448,284 字节，SHA-256 为 `2FDC57CD5B0EECD629A8E685650EE19A85761813D632A7723E8FD8EB7D01E357`。清单所列 33 个文件全部匹配，连同清单共 34 个。[同版本脚本](../scripts/test_formo_standalone.ps1)已验收解压后的样板、开窗、双窗、壁龛、越界拒绝、直接命令与实编插件对照。

分别解压两次，以仅含系统目录的 PATH 启动普通工作台。两个进程都使用 DX12、NVIDIA RTX PRO 6000 Blackwell Workstation Edition。第一个进程在第 5 次尝试时完成设备初始化。两次均未启用插件，检查时均无 Python 或 Qt 模块、子进程及 TCP 连接，正常退出。以下是直接操作发行窗口的记录，另设开发机隔离环境，尚待全新无开发工具的 Windows 装机验证。

1. 打开 `window-niche.fm`，P 点左侧底面，输入 `+4mm`。撤销、重做，另存为 `壁龛续推.fm`。再撤销显示未保存且不能继续撤销，重做恢复已保存。
2. 新进程打开副本，历史为空。P 点左侧底面，提示 `-124mm`。输入 `-130mm` 被拒，保存标记和空历史保持原样。重新点面，按提示打通，撤销与重做各一次。M 点新窗右边，输入 `400mm` 会碰到邻窗并被拒，一次撤销就回到已保存状态。重做后输入 `100mm`，撤销、重做并另存为 `贯通改宽.fm`。
3. 窗口退出后用同包 CLI 检查原文件与两份另存文件。原对象 ID 一致，均为单个朝向一致的封闭体，体积依次为 1.9440、1.9488、1.7700 m³。前两个底面深度分别为 80、76 mm。最终左窗正背净宽均为 900 mm，右窗仍为 1200 mm。

该包固定在连续墙圈改造之前，下节的失败用例用于区分这两个版本。

### 连续墙圈的起点

在本节的 release CLI 用[墙带配方](../examples/model/perimeter-walls.json)创建 8 m × 6 m 地面，内偏 200 mm 后拉高 3 m。读取原始环得到 16 点、24 边、11 面。另起两次同输入的批处理，在最南侧面用毫米坐标 `[1400,0,900]` 和 `[2600,0,2400]` 画窗，或在东面用 `[8000,1200,0]` 和 `[8000,2100,2100]` 画门。两次均在第 4 步返回 `opening_exists`，无结果和事件，修订保持初始值。现有判断将墙顶、墙底的环当作同方向开洞的前置条件。后续用[局部拓扑验收](rust-standalone.md#同一圈墙连续编辑)跟踪这两个缺口。

## 同一自由体块连续开窗

以 `75438d0f` 为基线。[双窗配方](../examples/model/two-windows.json)在该版的第 5 步返回 `opening_exists`，整批无事件。新版本不增加对象或另存开窗参数。从当前显式几何检查内外环、对面和每块洞壁。允许同一对平行面上继续画窗，在每个新内面推穿前仍可修改旧洞边。参数墙保留原有尺寸控制。

- [内核](../rust/formo_core/tests/window_opening.rs)验收了从两面交替画到 32 个洞口（264 点、396 边、134 面）和拒绝第 33 个。交换前后面和背面孔序、轮换环起点、逆排边表再保存重开，能改准指定洞口。反转一块洞壁后的对象仍能保存，拒绝联动移边。间距和边距不足时不发布部分结果。
- [桌面回放](../rust/formo_workbench/src/desktop_replay_window.rs)在 DX12、NVIDIA RTX PRO 6000 Blackwell Workstation Edition 上完成 113 个开窗阶段和其余既有流程。单窗原件和备份另存证。重开其副本，R 点两角画左窗，M 试选右窗边并取消，P 输入 `-200mm` 推穿左窗，M 将左窗从 800 改到 900 mm。撤销重做，保存重开，右窗从 1400 缩至 1200 mm，再撤销、重做和保存。每次分别核对四个角、前后两个面和对象 ID。
- 关闭回放后，CLI 读两窗文件与备份。两份都是 24 点、36 边、14 面，朝向一致的单个封闭体。左窗 x 范围均为 [0.2, 1.1] m。右窗从 [1.4, 2.8] m 变为 [1.4, 2.6] m，体积从约 1.71 变为 1.77 m³。另用[两侧视角拾取](../rust/formo_workbench/src/viewport_native.rs)逐一检查八条竖边的来源及移边方向。
- [跨入口回归](../tests/test_formo_model_free_window.py)在第一扇窗已有尺寸时增开第二扇，再添加另一条尺寸。MCP 调用 Rust 插件从正背两侧分别预览、改宽、撤销重做、保存。邻窗尺寸不动，改宽后锚点正确，保存结果与原生直接命令逐字节相同。过渡宿主打开、编辑再保存后由原生宿主核验尺寸。镜像共享、只改一个实例、双面涂装和原参数墙另验。

本轮集成 1,364 项通过。原生内核 256 项、SDK 54 项通过，分别默认忽略 4 和 33 项。单列实编 WASM 23 项。两种桌面各通过常规组 214 项，另各验 2 项授权，独立宿主另验 13 个真实插件场景。DX12 轮廓 3 项、项目环境扩展更新后 11 项通过。内核与 SDK 的 Clippy 无警告，桌面及过渡绑定的 154 和 89 条与单窗阶段相同。Web 编译保留已有的 `set_scene` 警告。

## 从空白体块开窗和调整净宽

### Windows 独立发行程序复核

`75438d0f0ea97d4b825f1feec2a1cfce4cfc30e3` 是单窗版本。全新签出后在 Windows GNU x64 以 rustc 1.100.1 构建 standalone release 和七个可选 Rust 插件，未启用 QA。保留本地 `dist/FORMO-Rust-75438d0f.zip`，56,431,524 字节，SHA-256 为 `9A276BA85B74FA4CBBBC293DD9B32F4925205646022C1A8C09BF4FF2A9631F3C`。清单 29 个文件全部匹配。以同提交的[脚本](../scripts/test_formo_standalone.ps1)重建并复查四墙样板和单窗，直接命令与显式加载插件的开窗移边文件逐字节一致。非法改宽未发布文件。

在同一台开发机分别解压，独立配置与仅含系统路径的环境中，按顺序启动两个普通发行窗口。以系统窗口自动化操作真实控件，不加载插件，不使用内部输入回放。均为 DX12、NVIDIA RTX PRO 6000 Blackwell Workstation Edition，第二次启动在第 3 次尝试恢复 DX12。启动和另存后抽查均未见 Python 或 Qt 模块、子进程或 TCP 连接，两个窗口退出码均为 0。没有据此认定已通过无开发工具的全新 Windows 验收。

1. 从空白用 R、P 画出 4 × 0.2 × 3 m 体块，点长侧面输入 1200 × 1500 mm，按 P 选内面输入 `-200mm`。M 点右竖边，取消后重选并输入 `300mm`。对分割、推穿和移边分别撤销重做，另存为第一份 FM。
2. 另起进程打开第一份 FM，初始撤销、重做不可用。M 在同一侧输入 `-100mm`，一次撤销恢复已保存状态，重做后另存为第二份 FM。包内 CLI 再查两份文件，对象 ID 相同，均为 16 点、24 边、10 面的封闭体。前后内环同时从宽 1500 mm 变为 1400 mm，左边、上下沿和厚度不变。实测体积分别约为 1.949998 和 1.979998 m³。

### 单窗回放与多入口验证

本节记录 `64afef6f` 之后的源码验证。既有墙体的改参数测试和新体块的实际绘制分开验收。[命令说明](formo-api.md#在实体侧面分区和开窗)与[工作台步骤](rust-standalone.md#候选包之后的自由建模)使用同一套内核操作。

- [回放](../rust/formo_workbench/src/desktop_replay_window.rs)在 Windows DX12、NVIDIA RTX PRO 6000 Blackwell Workstation Edition 上运行。独立工作台以 `standalone,qa-benchmark` 启动，运行时 PATH 仅含系统目录。共 65 个开窗阶段，随后运行其余既有桌面流程。真实窗口接收指针和键盘回放，使用内部投影定位和断言，单列于普通发行程序之外。
- 从空白 R 画 4000 × 200 mm，P 拉高 3000 mm。R 在长侧面取消一次，再在同一面内画 1200 × 1500 mm。P 将内面推至对面，M 选右边先取消、再用一次快速拖动扩至 1500 mm。分割、推穿和移边均单步撤销重做。保存关闭后重开，M 输入 `-100mm` 再做撤销、重做和保存。
- 关闭桌面后，原生 CLI 分别读取最后保存和前一次备份。对象 ID 一致，前后两圈的 x 范围从 [1.4, 2.9] m 变为 [1.4, 2.8] m。两次高度均为 [0.9, 2.4] m，前后平面 y 为 0 和 0.2 m。均为 16 点、24 边、10 面的封闭体，体积分别约 1.95 和 1.98 m³。
- [直接内核验证](../rust/formo_core/tests/window_opening.rs)逐一覆盖六个面和对角点次序、错误距离及反向侧面、分割前后的来源、内面被消耗时旧引用失效、拒绝后再重做和保存重开。[跨入口测试](../tests/test_formo_model_free_window.py)检查两侧定位、双面材质、层锁、共享定义、镜像实例、单件独立、绑定尺寸、版本冲突、权限与失败回滚。公开插件一次读取两项有范围的捕捉结果，独立桌面宿主、CLI 和 MCP 对照直接命令，保存结果一致。

### 本轮审查与修正

| 已复现的问题 | 处理与回归 |
| --- | --- |
| 样板北墙也符合一个矩形通孔的外形。早期实现允许移边并使后续改墙厚失效 | [内核入口](../rust/formo_core/src/model/topology.rs)与[拾取提示](../rust/formo_core/src/model/topology/opening.rs)都检查显式图。原参数墙拒绝移边，能改厚至 210 mm、保存重开、继续改到 220 mm |
| 厚度 0.12 mm 的试件只推 0.08 mm 落在深度公差内 | [共用距离校验](../rust/formo_core/src/model/topology/pull.rs)先排除小于等于 0.1 mm 的推拉，再校验对面距离。0.12 mm 完整推穿通过 |
| 毫米角点回读时因舍入，沿边参数接近 1 但并不等于 1 | [插件](../rust/plugins/solids/src/opening.rs)同时查顶点，拒绝角点和距离不清的拾取。旧位置已经没有边和旧引用命中新边分别验证 |
| 两个完全重合的洞口会退回整墙移动。同一帧先松开再按下可能拼出一个反向拖动 | [视口测试](../rust/formo_workbench/src/viewport_native.rs)先复现两项误选。歧义明确拒绝，按事件次序配对。覆盖无选区、单选、多选、复制、同帧双击和松开后的移动 |
| 分区后继续在其他面分割可能使已有开口无法继续操作 | 此次单洞版本拒绝额外分区。第二个洞需分别证明两组环、洞壁、锚点和属性，再开放多洞操作 |

本轮集成 1,360 项通过。原生内核 252 项、SDK 54 项通过，分别忽略 4 和 33 项。实编 WASM 另验 23 项。独立版和过渡桌面各通过常规组 213 项，分别有 40 项默认忽略，另各验 2 项授权，独立宿主单列 13 个真实插件场景。DX12 上的 3 个显卡轮廓用例通过。Web 编译通过，保留 `set_scene` 未使用的警告。Clippy 内核与 SDK 无警告，桌面 154 条和过渡绑定 89 条与前期逐条匹配。项目环境更新对应扩展前保留副本，更新后 11 项安装和标注测试通过。

## M4 Windows x64 独立候选包

`64afef6f0b9aef91813c7e668b5da957158949da` 是本地交付基线，包含 `9f93f0ad` 的外边分割。Windows GNU x64 使用 rustc 1.100.1 与锁定依赖，在单独的浅克隆以 `-RequireClean -WithPlugins` 构建。构建前后核对完整提交和干净工作树。工作区的未提交入口文档未参与打包。未启用 QA 特性，没有外部发布。

- 本地 `dist/FORMO-Rust-64afef6f.zip` 共 56,350,985 字节。SHA-256 为 `B500599E1A527409F34747E6FB93A4B38C78CEEDCAD1D2A001933B91D0FEBAAE`。解压后包括清单在内共 28 个文件，清单内 27 个摘要全部吻合。两个可执行文件分别与单独签出后编译的输出一致。桌面和 CLI 的 24、8 个直接导入模块未见 Python、Qt、PyO3、NumPy 和额外的 MinGW 运行库。
- [包验证脚本](../scripts/test_formo_standalone.ps1)在独立目录从 ZIP 解压。CLI 子进程使用仅含系统目录的 PATH 和独立配置目录。重建和重开楼板、四墙、三柱，核对三条尺寸、图层、用料与柱共享。截断文件在执行前报错，原件不变。先建矩形再误选同一边两次的批次返回 `diagonal`，无事件及输出文件。正确分割得到 6 点、7 边、2 面、48 m²。显式加载交互墙插件的无界面预览得到六面且无事件。
- 已在本机反验脏工作树拒绝构建、错误摘要拒绝解压。[CI 中的 Windows 检查](../.github/workflows/ci.yml)只执行本地构建及命令行验证，不上传安装包。远端任务未触发。无 Python 和开发工具的全新 Windows 装机复测仍待[独立环境](rust-standalone.md#独立候选包复核)，开发机路径隔离、静态检查和窗口回放各自单列。

- 在开发机上先后启动五个解压的普通 release 窗口，分别使用新的配置目录，PATH 仅含系统目录，退出码均为零。UI 自动化驱动实际窗口和系统文件对话框，没有调用回放专用入口。各进程均记录到 DX12 和 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。抽查加载模块未见 Python、Qt 或 PyO3，同一时刻未见子进程及 TCP 连接。抽查不能证明全程断网运行。Python 仅在进程外比较文件和驱动无界面对照。
- 不加载插件，按[样板](../examples/model/standalone-building.json)从空白用面板创建楼板、北窗、南门、两侧墙、三根共享柱、三条尺寸。撤销和重做柱列时三根同时变化。用建模配方提交故意失败的末步，前后对象及尺寸查询完全相同，修订不变，未发布事件。桌面另存重开保留六个锚点，尺寸为 8、6 和 3.2 m。八个摆放、六个定义与随包样板吻合，核对时单独解析新建 ID、锚点证明、项目命名空间和视图。打开截断副本报错，当前已保存工程保留，两个文件摘要不变。
- 第二个进程将柱二独立并改到 3.6 m，单步撤销回到已保存的 3.2 m，重做后另存。另两柱共享的定义未改，六个旧定义原样保留，八个对象 ID 和尺寸端点路径不变。CLI 和 MCP 从同一原件执行同参操作，MCP 另测末步失败、预览、撤销重做。两者落盘字节相同，桌面文件的场景字段亦完全一致。
- 显式加载 `formo_solids.wasm` 的只读进程能定位双天井楼板的两条边，写入返回 `permission`，重查修订与定位结果不变。另一个获准写入的进程预览不发事件，提交结果相同且仅一次变更。旧句柄返回 `conflict`，单步撤销重做后另存。与 CLI 原生命令及插件的差异仅有相机和视图。第五个进程不加载插件，命令不可用，几何仍有 16 点、17 边、两面各一孔，原尺寸仍为 8 m。
- 另用 QA 构建做窗口输入回放，三个 GPU 轮廓场景也在相同 DX12 设备通过。以下结果属于本地源码验收，不计入解压包实测。
- 通过 1,353 项集成、247 项内核、54 项 SDK 和 23 项实编 WASM 测试。两种桌面构建各通过 208 项常规和 2 项权限测试，独立宿主另验 12 项插件用例。内核、SDK 和两个桌面常规组分别忽略 4、33、39、39 项，另验项目单列。Clippy 内核和 SDK 无警告，过渡绑定 89 条，桌面 154 条，改动未新增。Web 编译通过，保留一项未使用方法警告。项目环境装入对应扩展后又通过 11 项安装和标注校验。

## 沿两条原始外边分割面

[公开命令](formo-api.md#按外边位置分割面)把两个方向参数绑定到分割前的同一摆放。拆边、分面、相邻环和来源只重建一次。单面桌面工具沿用 L，按 Ctrl 点击首条外边。预览期间没有文档写入。[公开 Rust 插件](formo-plugin-api.md#按世界坐标分割已有面)读取捕捉落点和句柄，局部操作不必传输整份网格。

- [分区楼板](../examples/model/divide-face.json)从左侧 3 m 分成两面，合计 6 点、7 边、面积 48 m²。[实机保存的双天井轮廓](../tests/data/standalone/painted-profile.fm)在世界 X = 3.5 m 处切分后得到 16 点、17 边、2 面，每面有一个完整孔。合计 37 m²，底边标注仍为 8 m。原面及两条边各指向两个候选。直接 CLI、WASM 命令、原生 MCP 撤销重做后落盘字节相同。
- [跨入口验证](../tests/test_formo_model_cut_face.py)覆盖原生与过渡文档、镜像组件的单件及定义编辑、锁层、孔边相切、非流形共边和孤边。核对原边材质、隐藏与软边标志、正反面涂装。插件只读定位与写权限分开，旧句柄或版本失效时无新历史。
- 审查发现只校验舍入后的插值会将相距 0.075 mm 的两点分开约 0.122 mm，还可能把共线边当成薄面或让贴孔连线离开孔边。[回归用例](../rust/formo_core/tests/draw_path.rs)要求计算位置和存储位置都通过检查。失败不消耗已有重做。
- [桌面回放](../rust/formo_workbench/src/desktop_replay.rs)在 DX12 和 NVIDIA RTX PRO 6000 Blackwell Workstation Edition 上跑到第 119 阶段，分割单独经过 25 步，覆盖首点撤销、Esc、锁 Y 后的可见外边、释放同帧移鼠、撤销重做。原来锁轴推断位置没有对象身份，现另查投影位置的实际边及遮挡。孔边、共面覆盖和隐藏混选受限。目标过远导致浮点坐标无法在 0.05 mm 内复核时拒绝。此项是窗口内事件回放，普通 release 解压实测另列。

## 续画期间保持取景

在 `6f1a1674` 实机手绘时发现，第一段触发空模型自动取景，后续模型范围改变也会缩放画面。加入相同输入的屏幕坐标断言后，修改前首次提交使起点从 (615.0, 502.5) 移到 (393.2, 476.6)。现在原生工作台接收直线提交和续画撤销时，按更新前的范围保留当前视距和目标。打开工程及普通初次取景保持原逻辑。

[真实窗口回放](../rust/formo_workbench/src/desktop_replay.rs)在 DX12 和 NVIDIA RTX PRO 6000 Blackwell Workstation Edition 上通过。首段至闭合期间两个端点的投影每轴偏差不超过 0.5 物理像素，覆盖误点重试、解除锁轴和中途撤销。另测透视、正交俯视、手动缩放和重新取景，主动改变镜头仍然有效。

## 局部拆边精度

原生 `split_edge` 曾只检查偏离直线的距离，沿直线滑动仍会通过。对从 2,048 m 延伸到 2,049 m 的水平边按 0.50011 拆分，原结果 X = 2,048.5 m，与指定位置相差 0.110 mm。4,096 m 处按 0.0012 拆分，偏差约 0.22344 mm。

拆边、续画、偏移、显式推拉共用局部坐标检查，单轴存储偏差必须小于 0.05 mm。原始文件不变。上述位置和负坐标对照拒绝失真输入，可精确表示的中点仍可拆分。预览与正式提交失败后均不留变更，旧重做分支可用。[内核回归](../rust/formo_core/tests/draw_path.rs)与偏移合计 13 项、[过渡宿主与跨入口](../tests/test_formo_model_edit_topology.py)等五组 140 项通过。

## 手绘楼板和偏脊山墙的桌面实测

本地 `FORMO-Rust-6f1a1674.zip` 的 SHA-256 为 `0ED4F9EDD857CD01CECA91447CD3231390912B00149DA0BD0E4AE5A08E96DDD1`。每次重新解压并核验 26 个文件。四个隔离进程按顺序启动并正常退出，均为 DX12，NVIDIA RTX PRO 6000 Blackwell Workstation Edition。启动路径只含 Windows 系统目录，测试时进程模块未发现 Python 或 Qt，抽查无子进程及 TCP 连接。机器安装有开发环境，仍需在未安装 Python 的系统独立验收。

- 第一次从空白工程按 L。第二段撤销后改换落点继续画，点击首点闭合，保存为[四边面](../tests/data/standalone/drawn-profile.fm)。第二次打开副本，P 点面并输入 `+200mm`。一次撤销恢复已保存状态，重做后另存为[楼板](../tests/data/standalone/drawn-floor.fm)。对同一源文件和句柄分别经 CLI、MCP 执行推拉，三份 FM 字节一致。楼板 8 点、12 边、6 面，体积 2.2946754 m³。此版连续画线时镜头会跟随整体范围缩放，需改进。
- 第三次仅加载 `formo_wall.wasm`。公开命令 `formo.example.gable_wall` 可预览，正式提交返回 `permission`，撤销栈为空。第四次只给测试进程增加建模权限。厚度 0.01 mm 在第 3 步返回 `size`，修订仍为 0，无事件和历史。改为 200 mm 后 8 m 宽、3 m 檐高、4.6 m 脊高、脊点 X = 2.5 m 的[偏脊山墙](../tests/data/standalone/gable.fm)一次提交，撤销回到空白，重做后另存。三入口独立创建的对象 ID 不同，定义、拓扑与偏脊位置一致，10 点、15 边、7 面，封闭体积约 6.08 m³。
- [回归测试](../tests/test_formo_model_draw_path.py)用这三个实机样本重放推拉，核对跨入口结果和不加载插件时的几何。两项通过。

## 连续画线和单面推拉

独立工作台 L 从首段开始使用一个对象。后续每次确认对应一次编辑，闭合后 P 可以拉伸独立显式面。[公开步骤](formo-api.md#连续画线与闭合成面)与[山墙插件](formo-plugin-api.md#参数化山墙)支持无界面批处理。

- 三路只读复查后复现并改正以下差异。松开鼠标后的同帧移动不再改变落点。Esc 先解锁方向。误点已有顶点、无效距离或不相关的材质命令被拒时，保留最后成功的折线和重做栈。选区变化、失焦和外部修订刷新会结束旧手势。首段和续段都检查局部、摆放与世界端点误差。普通矩形同时传过期句柄和 `pull_face` 时，两个宿主先判定来源不适用。支持的几何仍校验当前句柄和文档修订。
- [内核用例](../rust/formo_core/tests/draw_path.rs)验证起点、闭合方向、斜向与垂直观察、非法路径及单步回滚。[桌面命令测试](../rust/formo_workbench/src/native/tests.rs)覆盖 96 段、重开折线、局部眼点、回到保存状态和跨入口引用隔离。私有编辑器只缓存当前会话上一笔操作返回的句柄，核对修订和目标后由内核再次验证。插件和公开配方无法使用这份缓存。
- [各入口对照](../tests/test_formo_model_draw_path.py)覆盖双面颜色、镜像共享或单件编辑、锁定边层和默认层、过期引用、单次撤销重做和重开。移动脊点时核对两个顶点的 X = 2.5 m。WASM 山墙插件生成五点轮廓，向背面拉伸得到 10 点、15 边、7 面。几何与[逐段配方](../examples/model/drawn-gable.json)一致。最后一步推拉过薄会使前面的线与面一并回滚。
- 朝向迁移的隔离单元由 `rust-anything` 验证。只做转发的初版涵盖范围不足，改用原版的 Newell 与朝向函数整体作为对照。最终 3,464 条录制、370 条新输入、400 条扰动逐项相同，覆盖原函数 33/33 行。正式路径复用 `formo_core` 的向量和法向实现。过渡宿主 2,042 组朝向最快整次从 27.2275 降至 12.4787 ms。最终扩展另跑六次，最快整次为 28.0726 与 14.1185 ms，分别记录。原生 96 段加 FM 内存编码从 3.6680 至 3.6280 ms，末轮 1.09%，停止调优。[分组口径及原始样本](../benchmarks/results/reuse/sdk-native-drawing-1/README.md)。
- 独立工作台指针与键盘回放通过，后端 DX12，NVIDIA RTX PRO 6000 Blackwell Workstation Edition。包含误点重试、同帧移动、撤销续画、推拉和撤销到空白。仍不自动拼接另一对象或求任意交线。延迟回包期间失焦再恢复时，已确认的两段均保留，旧手势没有复活，两次撤销回到空白。
- 过渡宿主在 78 个相关测试文件中通过 1,357 项。外部 IngePresupuestos 样本缺失跳过 1 项，筛选排除 800 项，保留 8 条 Qt 弃用警告。上述 DX12 显卡另过 3 项轮廓测试。
- 通过 1,340 项集成、242 项内核、54 项 SDK 和 23 项实编 WASM 测试。两种桌面构建各通过 203 项常规和 2 项权限测试，独立宿主另验 12 项插件用例。内核、SDK 和两个桌面常规组分别忽略 4、33、39、39 项，另验项目单列。Clippy 内核和 SDK 无警告，过渡绑定 89 条，桌面 154 条，改动未新增。Web 编译通过，保留一项未使用方法警告。项目环境装入对应扩展后又通过 11 项安装和标注校验。

## 带孔地面旁的内外墙朝向

独立修正已获授权。8 m × 6 m 地面带 1 m 方孔，沿外轮廓偏移 200 mm 后拉起 3 m 墙带。原工具的南侧内墙法向为 −Y。只修过渡工具时，用基线 CLI 保存重开仍为 −Y。两套入口现在都返回朝房间的 +Y，外墙为 −Y。

- [原生推拉](../rust/formo_core/src/model/topology/pull.rs)使用已校验的有向环。邻面带洞不再额外翻转内圈。无需计算邻面的洞数。过渡工具只在扫掠前校正与外环同向的临时孔环，原始孔环不被改写。
- [内核测试](../rust/formo_core/tests/offset.rs)直接从顶点计算侧壁法向，覆盖正负偏移、向上和向下。[20 个新增对照](../tests/test_formo_model_offset.py)增加矩形和 L 形、地面开洞、墙带开洞、两个区域都有洞以及无洞的组合。逐面比较推拉后和保存重开的几何、方向和材质，并验证原工具撤销重做。
- 仅决定新生成的侧面朝向。打开已有工程时不自动翻动用户手工编辑的面。

- 过渡工具另跑 36 个相关测试文件，622 项通过，1 项缓冲偏移检查因离屏环境没有 OpenGL 上下文跳过，保留 59 条警告。独立桌面输入回放和 3 项轮廓测试在 NVIDIA RTX PRO 6000 Blackwell Workstation Edition 上使用 DX12，启动重试一次后成功。两种图形后端分别记录。
- 通过 1,331 项集成、237 项内核、54 项 SDK 和 23 项实编 WASM 测试。两种桌面构建各通过 199 项常规和 2 项权限测试，独立宿主另验 12 项插件用例。内核、SDK 和两个桌面常规组分别忽略 4、33、39、39 项，另验项目单列。Clippy 内核和 SDK 无警告，过渡绑定 89 条，桌面 154 条，改动未新增。Web 编译通过，保留一项未使用方法警告。项目环境装入对应扩展后又通过 11 项安装和标注校验。

### 独立 Windows 包的实际绘制

本地预览包 `d2116cbc`（SHA-256 `007173E9CEB19D4391AE5687920826012D9185EAD6A2E9F72367B05755F6EEF2`）解压校验 24 个文件。以下三个窗口逐个启动后正常退出。均使用 DX12 和 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。三次运行的 PATH 仅有 Windows 系统目录，未发现 Python 或 Qt 模块、子进程或 TCP 连接。系统装有开发用 Python，仍需无解释器装机验收。

1. 空白工程按 R，输入 `8000mm × 6000mm`。F 偏移 `+200mm`，撤销、重做和另存。4 点 4 边 1 面变成 8 点 8 边 2 面，保留面拆分记录。
2. 在新进程重开文件，按 P 选右侧墙带，输入 `+3000mm`。一次撤销回到已保存状态，重做后另存。CLI、MCP 对原文件执行同一条带句柄的 `pull_face`，三份 FM 逐字节一致。16 点 24 边 11 面，原对象 ID 不变。
3. 在 [L 形双天井样板](../tests/data/standalone/painted-profile.fm) 上以同样数值偏移和推拉，撤销重做，取消高亮，环绕并[另存俯视版](../tests/data/standalone/painted-perimeter.fm)。32 点 44 边 15 面。逐面从三个顶点算出侧壁法向，在中点沿正反方向各取 1 cm 的点。6 面正侧位于室外，另 6 面正侧位于房间内，背侧均在墙厚内。两个洞口、8 m 标注及锚点、两条着色边、原面图层和双面颜色保留。新侧壁继承原正面颜色。CLI、MCP 合批输出字节一致。桌面文件额外保存相机和视图，其他字段逐项相等。

自动化截图首次报 `D3D11CreateDevice failed (0x80004005)`，重新连接工具后截图恢复。应用的 DX12 后端和显卡未变。

## 共用边界的偏移和局部推拉

[周边墙](../examples/model/perimeter-walls.json)把 8 m × 6 m 矩形向内偏移 200 mm，拉高外围 3 m。保留同一件和中心面。地面与墙带共用下部的四条边，每边有三个邻面，整件有 16 点、24 边、11 面。不得将其作为封闭实体直接计算体积。范围与引用规则见[命令契约](formo-api.md#偏移和区域推拉)。

| 审查发现 | 修正与证据 |
| --- | --- |
| 默认小转角截平和短边消失可能互相抵消，点数仍相同 | [独立试算和复用决定](rust-open-source-reuse.md)。保留斜接，校核有向支撑线和用户分割。尖角、改变段数、孔洞相切或跨缝、过度偏移均拒绝 |
| 起点为 (1500,1500,0) m、第一边向量为 (5,12,0) m 的斜面偏移 200.71 mm。各坐标误差都小于 0.05 mm，法向误差却约 0.056 mm，原先提交后不能推拉 | 偏移、显示和推拉共用分区检查。[内核用例](../rust/formo_core/tests/offset.rs)在远处整批拒绝，同形面移至局部原点后正反方向均能继续 |
| 带 Ctrl 的中心面在正向推拉时被误翻转，底色与背色互换 | 区分保留中心面与独立墙带。前者原朝向不变，后者按拉伸方向处理两侧材质。对照原工具的有向外环、孔形、属性和边邻接数。旧工具的孔环方向可以与外环相同，显式网格必须反向，因此孔形只比较几何 |
| 切选仍保留旧参考边，松键后同帧跨到中心会把墙带误选成中心 | [桌面回放](../rust/formo_workbench/src/desktop_replay.rs)在改坐标前失败于 `pick wall band`。改用真实松键位置，换选、拒绝和 Esc 均清掉手势。独立显式单面可用 F。油漆仍按整件操作 |
| 权限和来源 | [29 个跨入口用例](../tests/test_formo_model_offset.py)覆盖镜像实例、整份定义和仅当前实例、孔洞、涂装、已有锚点、旧句柄、多候选、失败回滚、保存重开，以及真实 WASM 的读写授权和历史。CLI 与 MCP 在同一源件上保存逐字节相同 |

迁移基线 `6141b3d1` 复现了旧工具在地面有洞时的内墙反向问题。修正与迁移分开验收，见上节。

- 独立 Windows QA 窗口的输入回放使用 DX12，适配器为 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。偏移与区域推拉新增 42 个输入阶段。另用原生宿主测试在重开后选择另一面，并逐条核对界面命令和配方产生的显示边和三角面。

- 通过 1,311 项集成、236 项内核、54 项 SDK 和 23 项实编 WASM 测试。两种桌面构建各通过 199 项常规和 2 项权限测试，独立宿主另验 12 项插件用例。内核、SDK 和两个桌面常规组分别忽略 4、33、39、39 项，另验项目单列。Clippy 内核和 SDK 无警告，过渡绑定 89 条，桌面 154 条，改动未新增。Web 编译通过，保留一项未使用方法警告。项目环境装入对应扩展后又通过 11 项安装和标注校验。

## 着色轮廓成面和正反向拉伸

对照范围是独立 XY 线框和轮廓，含直角转动、镜像和两个天井。已接入[正式内核](../rust/formo_core/src/model/profile.rs)、工作台 P、CLI、MCP 与[公开 WASM 示例](../rust/plugins/wall/src/lib.rs)。读写只用既有 FM 边面属性表、摆放和历史。可直接打开[双天井样板](../tests/data/standalone/painted-profile.fm)，用[配方](../examples/model/pull-down.json)复验。

- [方向对照](../tests/test_formo_model_pull_direction.py)逐一核对原推拉工具与原生文档的面环方向、孔环、逐边漆、正反面和侧壁，含正反向 250 毫米。原先在拉伸后再镜像会交换反向拉伸固定面的两种漆。改为单步指定局部方向，后续改高度仍朝同一侧。对照同批先量测、旋转和镜像、再反拉和改厚与分批重开的结果。
- [成面与复制](../tests/test_formo_model_painted_profiles.py)核对乱序边、固定端尺寸、图层保护、复制和侧壁涂装展开。逐一验证同批内副本与下一批次的几何输入额度。合计 17 个 512 点副本成面走复制额度，下一批拉伸前 16 个已用满 8,192 项几何额度。第 17 个使整批失败，撤销仍返回复制前。
- 三路独立审查后加测带色线框的 `fill_first` 配合 `reverse`。仅授予读取时拒绝执行，预览不发事件，一次提交只发一条事件，一次撤销还原线框。重做后 WASM 和直接执行保存的文件逐字节相同。过渡服务仍限制带局部属性的轮廓。Rust 源码构造 `Step::Extrude` 时需显式传入方向。
- 通过 1,282 项集成、228 项内核、54 项 SDK 和 23 项实编 WASM 测试。两种桌面构建各通过 195 项常规和 2 项权限测试，独立宿主另验 12 项插件用例。内核、SDK 和两个桌面常规组分别忽略 4、33、38、38 项，另验项目单列。Clippy 内核和 SDK 无警告，过渡绑定 89 条，桌面 154 条，改动未新增。Web 编译通过，保留一项未使用方法警告。项目环境装入对应扩展后又通过 11 项安装和标注校验。

### 双面材质的实际显示

`80360716` 本地包核对 23 项摘要后打开双色样板。P 输入 `-250mm`，一次撤销回到已保存状态，重做后另存。两个天井保留，Z 为 2.75 至 3 米，体积 9.25 立方米，28 点、42 边、16 面和一条 8 米标注。随包 CLI 与 MCP 文件逐字节一致。桌面为缺省视图的输入补写实际相机和分屏，其余字段逐项相同。随包方向和涂装专项 18 项通过。

实机却出现正反面颜色相互覆盖。[像素回读](../rust/formo_workbench/src/viewport_contour_tests.rs)用原生桌面读取同一份 FM，在 704×480 视口只改变一侧材质。DX12 的 NVIDIA RTX PRO 6000 Blackwell Workstation Edition 在 0.2 弧度俯视透视时，单改背面竟改变 16,038 个像素。透视插值使面侧标记不再精确等于 2 或 3。给[基本绘制](../rust/formo_workbench/src/viewport.wgsl)和[轮廓遮挡](../rust/formo_workbench/src/viewport_contour_mask.wgsl)的面侧标记指定平坦插值，保留 UV、位置等连续量的插值。

- 硬件 DX12 复测 3 项通过。透视和正交下均从正反两侧观察，改变不可见面颜色均影响 0 像素。改变可见面则分别影响 26,953 和 21,831 个像素。
- 单独切换到 Microsoft Basic Render Driver 的软件 DX12 复测 3 项通过，四种观察条件结果相同。复测命令为 `cargo test --manifest-path rust/formo_workbench/Cargo.toml --features standalone --lib viewport::contours::tests -- --ignored --skip measure_pavilion_ --test-threads=1 --nocapture`。软件测试单设 `FORMO_CONTOUR_SOFTWARE=1`，按实际报告的适配器区分。

修复包 `c8802131` 在新目录核对 23 项摘要。用 DX12 硬件适配器重开上一包保存的文件，面色稳定，两个天井和标注可见。进入编辑把局部高度由 250 调至 375 毫米，撤销返回 250 和原保存点，重做返回 375。再另存后顶面仍在 3 米，底面 2.625 米，体积 13.875 立方米，CLI、MCP 和实际窗口的续改 FM 逐字节一致。随包配方和 18 项专项全部通过。两次窗口启动和另存后均未检测到 Python 或 Qt 模块、直接子进程和 TCP 连接。测试主机安装了 Python，全新系统的安装测试仍待补。

## 编组与解组已有构件

[原生编组](formo-api.md#编组和解组已有构件)仅改变层级，成员保留自己的 ID、几何和图层。解组把父级变换写入子件，保留已有涂装，未涂装子件继承父级纯色。撤销恢复原始局部姿态和排列。只接受首层独立单件。共享实例、多级嵌套、受保护的引用和可能改变圆柱圈号的操作继续拦截。

- [内核回归](../rust/formo_core/tests/regroup.rs)遍历六件的 63 种非空选区，另验旋转、镜像、涂装、尺寸证明和显示容量超限后的回滚。复核发现，离原点 65,536,000 毫米时，局部偏移 5 与 6 毫米的两个原点会舍入到同一位置。现在解组写回世界原点前逐轴检查，误差达到 0.05 毫米就拒绝。无界面执行也做同一检查。
- [跨入口验证](../tests/test_formo_native_regroup.py)先读取两面墙的网格、射线与表面，再编组、重查、保存并解组。原尺寸随路径更新，旧句柄不能改新路径。首次观察器测试把两件编成一组记成顶层增加一件，现按父级变化和实际成员数计算。编组、解组及各自撤销重做共六次，实编 WASM 插件逐条读取的净变化已与顶层数量相符。
- 真实窗口输入回放验证鼠标释放和快捷键同帧不误编组、选中子件几何时命中组、解组和历史遍历的选区更新。使用 DX12 和 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。
- 通过 1,265 项集成、227 项内核、54 项 SDK 和 23 项实编 WASM 测试。两种桌面构建各通过 194 项常规和 2 项权限测试，独立宿主另验 12 项插件用例。内核、SDK 和两个桌面常规组分别忽略 4、33、38、38 项，另验项目单列。Clippy 内核和 SDK 无警告，过渡绑定 89 条，桌面 154 条，改动未新增。Web 编译通过，保留一项未使用方法警告。项目环境装入对应扩展后又通过 11 项安装和标注校验。

### 整组移动、重开解组与单墙续改

`9975a1e7` 的独立包在两个目录各验证 21 项摘要。两次启动和三次另存后采样均未发现 Python 或 Qt 模块、直接子进程及 TCP 连接。两个进程都使用 DX12 和 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，退出码为 0。开发机使用隔离的系统路径，仍需在无 Python 环境复验。

1. 从空白文档新建 8 × 6 米楼板，沿北侧建带窗墙，沿南侧建带门墙，各标注 3.20 米墙高。另存后 Ctrl+A、Ctrl+G，撤销回保存点，重做。按 M 选楼板前角，右方向键锁定 X 轴，输入 `500mm`，撤销重做后另存[编组样板](../tests/data/standalone/grouped-building.fm)。两条标注的 X 坐标从 8 米变为 8.5 米，各自锚点原路径前加同一个父组 ID。
2. 第二个进程打开样板副本，点击南墙选中父组。Ctrl+Shift+G 解组，撤销回保存点，重做后另存。对照第一份编组前的文件，三个对象的原始几何、ID、图层、材质和方向一致，X 平移均增加了 0.5 米。再次选北墙改高至 3.40 米，撤销重做并另存。只有北墙标注随动，南墙仍为 3.20 米。
3. 解组、北墙续改两次另存均与同输入下随包 CLI 和原生 MCP 输出逐字节一致。[原生编组测试](../tests/test_formo_native_regroup.py)加入这份实机样板后，随包复测 4 项通过。

## 确认误画对象后移除

[原生移除](formo-api.md#按明确选区移除构件)只处理明确选中的顶层对象。引用保护覆盖尺寸、插件记录和共享定义。撤销从原位置恢复同一批对象，不重新生成 ID。原有嵌套定义按根 ID 定位，避免移除前一项后引用到错误的行。

- [内核回归](../rust/formo_core/tests/removal.rs)遍历六项的全部 63 个非空子集，检查保留顺序、历史恢复和文件重开。另测[圆柱曲线保护](../rust/formo_core/tests/model.rs)。[跨入口测试](../tests/test_formo_native_removal.py)核对逐项授权、版本冲突、提交后丢失回复、权限消耗、重做与另存。桌面实际窗口的输入回放覆盖混合受限选区、取消确认和中途改选，均未留下额外历史。
- [5,002 项对象的原生 MCP 记录](../benchmarks/results/reuse/sdk-native-removal-1/README.md)中，删除单根副本的最快有效整次调用从 1.5687 毫秒降至 0.5712 毫秒。移除独立楼板从 1.6841 降至 0.6678 毫秒。每组七次，两版各自保存的 FM 逐字节相同。此处只测已打开文件后的调用。
- 通过 1,261 项集成、217 项内核、54 项 SDK 和 23 项编译后的 WASM 测试。两种桌面各通过 193 项常规和 2 项权限测试，原生宿主另验 12 项插件用例。内核、SDK 和两个桌面常规组分别忽略 4、33、38、38 项，另验项目单列。Clippy 内核和 SDK 零警告，过渡绑定 89 条、桌面 154 条，此次变更未新增。Web 编译检查通过，保留一项 `set_scene` 未使用警告。项目环境装入对应的过渡扩展后，又通过 11 项安装和标注校验。

### 删除后继续编辑的窗口复测

`6c4cf175` 的 Windows x64 独立包在两个目录分别核验 21 项摘要。两个真实桌面进程都使用 DX12 和 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。打开与另存后采样，Python 和 Qt 模块、直接子进程和 TCP 连接均为零。系统路径已隔离，未在无 Python 装机环境复验。

1. 打开[双窗样板](../tests/data/standalone/revised-building.fm)的副本。选北墙按 Delete 并确认，引用保护生效，仍显示“已保存”，撤销重做均不可用。选“柱 3”，取消后没有历史。再次确认名称与 ID，提交后从八件变为七件。一次撤销回到保存点，重做后另存。四条标注与原文件一致。
2. 第二次启动读取该输出，选“柱 2”，点“独立此实例并改高”，从 3200 改至 3600 毫米。一次撤销回到原高度和保存点。重做后另存，原柱高度仍为 3200 毫米。验证时一度错误地假定四条尺寸的数值都不应改变。对照端点确认仅第二根柱的标注跟随高度变化，两个端点仍指向原柱 ID，其他三条未变。
3. 两次窗口保存都分别与随包 CLI、MCP 的同操作输出逐字节一致，包括相机与分屏。两个进程都正常退出。将[继续编辑对照](../tests/test_formo_native_removal.py)加入回归后，随包 CLI 复测该文件 7 项通过。

## 原位修改墙体和洞口

独立桌面的“编辑”从选中对象读取真实的局部高度，标准直立墙另外显示长、厚、高和现有洞口。解决了下节 `c6b8d1c4` 总是填入 3600 毫米的问题。只调整既有坐标平面。洞口类型、边界段数及原基面保持不变。桌面、CLI、原生 MCP 和过渡服务用同一条 [`resize_prism` 命令](formo-api.md#调整正交棱柱与墙体洞口)。

- [内核测试](../rust/formo_core/tests/prism.rs)覆盖批内新标注、孔洞与分割边、失败回滚及预算。原检查只在首次编辑已有对象时计数，重复调整同一截面的 512 个角点能超过 8192 的预算。现在每次调整按底面角点扣减。第 17 次拒绝，整批无效。
- [跨入口回归](../tests/test_formo_model_prism.py)覆盖实墙、窗、门及其镜像，还有带边面属性的多孔楼板。核对锁定和隐藏图层、读取权限、预览、版本冲突、历史和保存重开。旧几何句柄失效，撤销后原始边可以再次唯一解析。尺寸随原顶点更新。
- 本次通过 1,254 项集成、208 项内核和 54 项 SDK，另验 23 项编译后的 WASM 调用。两种桌面各通过 191 项常规测试及 2 项权限测试，独立插件另验 12 项。内核、SDK 和两个桌面常规组分别忽略 4、33、38、38 项，另验项目单列。Clippy 内核及 SDK 无警告，过渡绑定 89 条、桌面 154 条，变更行无新增。Web 编译检查通过，有一条未使用方法警告。

### 门窗跨进程复测

`35b3af57` 的 Windows x64 release 包在两个独立目录各验过 21 个文件摘要。两次实机进程均为 DX12 和 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，正常退出。系统路径隔离，分别在打开和另存时采样，未发现 Python 或 Qt 模块、子进程、TCP 连接。尚待无 Python 的装机复测。

1. 从随包的 `standalone-building.fm` 选北墙，标注 Z，按[独立版步骤](rust-standalone.md#启动并复测)修改六项尺寸。一次撤销恢复六项原值，未改动时修改按钮不可用，重做后另存。CLI 从相同的样板 ID 开始执行相同命令，除桌面写入的相机和分屏外，完整 JSON 相同。北墙尺寸为 3.5999999046325684 米，两端仍绑定北墙。沿负 Y 方向的四条射线，在 X/Z 为 (2300,700)、(5450,1500)、(2800,1700)、(3000,3400) 毫米时，命中依次由 “是、否、否、否” 变为 “否、是、否、是”。
2. 第二个进程重开后，楼板 200 毫米、柱 2 高 3200 毫米、西墙长 5600 毫米，北墙保留上一步输入。南墙起距 3400 毫米时，净宽 5000 毫米被拒绝，工程仍在保存点，不能撤销。改为起距 3300、净宽 1400、净高 2300 毫米，一次撤销回到保存点。重做并另存[第二次窗口输出](../tests/data/standalone/revised-building.fm)，包括相机和分屏在内的完整 JSON 与 CLI 一致。
3. 两次另存都用随包 CLI 和原生 MCP 对照测量、拓扑、标注、网格和射线，门窗墙均水密。[自动回归](../tests/test_formo_rust_tools.py)从第二次窗口输出恢复北墙原窗，重开核对南墙不变、四个尺寸原引用及两个洞口。

## 带材质和标注的楼板跨进程复测

`c6b8d1c4` 的 Windows x64 release 本地包在两个独立目录解压，各核对 21 个文件摘要。两次运行均用 DX12 和 NVIDIA RTX PRO 6000 Blackwell Workstation Edition，首进程在第 3 次初始化成功。系统路径隔离，运行中两次采样均未发现 Python 或 Qt 模块、子进程及 TCP 连接。开发机仍装有 Python，这次验证不能代替全新装机验收。

1. 第一窗口从工作台 FM 打开双天井楼板。选取对象，将局部高度由实际 250 改到 325 毫米，把“浅陶”由精确色 `[0.3, 0.5, 0.7]` 改成 `#C34527` 并涂装。撤销一次，选中件材质恢复默认。重做后另存。随包 CLI 执行相同命令，去除桌面记录的相机和分屏后整个 JSON 相等。两个孔、边线层、背面漆、双面及隐藏面均保留。
2. 第二窗口重开，核对材质和色值，加一条 Z 向厚度标注并另存。[原始桌面输出](../tests/data/standalone/courtyard.fm)与前一份工程仅相差尺寸记录。随包 CLI 和原生 MCP 读到 `0.3250000476837158 m`，两端均绑定原楼板。[自动回归](../tests/test_formo_rust_tools.py)还从此文件在 MCP 改到 400 毫米，重新用 CLI 检查标注、属性、机位和图层。
3. 当时的“编辑”页始终填入 3600 毫米作为初值，未读取选中件的局部高度。修改前需手动输入期望值。

## 原生 FM 保存容量

完整回归覆盖 1,246 项集成、204 项原生内核、54 项 SDK，另跑 23 项 WASM 宿主用例。独立桌面与过渡桌面各通过 189 项常规测试和 2 项权限用例，另验 12 项独立插件调用。各组常规测试分别有 4、33、38、38 项标记忽略，另跑的子集已单列。Clippy 原生内核和 SDK 零警告。过渡绑定 89 条，桌面 154 条，本组变更行没有新警告。

`00442215` 将桌面、CLI 和原生 MCP 的输出限制放在 [formo_core 的写入器](../rust/formo_core/src/model/document/output.rs)。输入先检查原始长度，再验证规范化编码与原始数据。工作台的缩进 JSON 可能在这一步变大。后续变更在发布之前检查整个结果，校验与预览沿用相同规则。磁盘空间与写入权限仍须在保存时确认。

| 合成文件与操作 | 修正前 | 当前结果 |
| --- | --- | --- |
| 67,108,860 字节的文件，修改多处引用的纯色 | CLI 成功写出 67,108,998 字节，重新打开失败 | 校验、预览与提交拒绝，未增加事件或破坏重做。回到保存点后输出的 SHA-256 与原文件一致 |
| 同样大小的紧凑输入，声明为缩进格式 | 生成 67,114,177 字节，重新打开失败 | 打开前拒绝安装到会话 |
| 共享柱、带子件的装配、关联尺寸和插件对象引用 | 临时 ID 比正式 ID 短，正式输出多 1 字节时校验仍成功 | 三种动作都拒绝。将固定实例名之外的柱名缩短 1 字节，结果恰好 64 MiB，可保存并重开 |
| 独立桌面，带有大段私有数据的标注文件 | 建模时没计算随后才写入的相机 | 除视图外的内容可占 64 MiB 减 16 KiB。超过时保留原文档，达到边界时可改等长名称，写入主相机和四个窗格，重开仍保留 ID 和构图 |

[CLI 与 MCP 回归](../tests/test_formo_native_save.py)分别核对原文件、输出、历史、字节数与失败时的事件。[桌面文档回归](../rust/formo_workbench/src/native/tests.rs)使用真实 `Projects`、`Capture`、读写器和四分屏数据。该用例在进程内跑，不计作窗口操作。构图预留只适用于独立桌面。加载已有的分屏时，同一份预留只计算一次。

通常按变更记录估算保守上界，连同历史一起切换。超过预算或改动可能改变其他对象的编码时，用正式写入器对待提交状态计数，不保留整份输出。实例独立化、嵌套与共享定义编辑、创建装配、缩进文件的插件数据写入、大文件接近上限时仍可能遍历整模。只读校验跳过写入检查。

## 原生 FM 中已有边面属性的构件

完整复核 `1b7e1fdf` 时，原生内核 203 过、4 忽略，SDK 工作区 54 过、33 忽略，另跑 23 项 WASM 宿主测试。独立和服务桌面各 187 过、38 忽略。另跑原生插件组内 12 项及各自授权测试。CLI、MCP、工作台与插件等 1,244 项集成通过。Clippy 原生内核和 SDK 工作区零警告，过渡绑定仍有 89 条警告。

增量复核发现同一摆放的所有面隐藏后，按原始面数确定拾取会选到轮廓背后的物体。已改用筛选后的实际可见三角面数，点击和右键走同一拾取规则。[回归](../rust/formo_workbench/src/viewport_native.rs)覆盖隐藏面、隐藏面层、锁定轮廓、后方可选面。锁定轮廓不允许穿透误选，轮廓内的空白仍可选中背后物体。独立工作台 188 过、38 忽略。清除一项新测试警告后桌面 Clippy 回到原有 154 条。

[七类输入](../tests/test_formo_model_painted_primitives.py)由工作台生成，覆盖独立墙体、双天井楼板、768 段圆柱、含镜像成员的共享柱、矩形、带孔平面和空间线组。原 CLI 七份均拒绝，加入属性读取后七份均能打开。两种工作台 JSON 和两种颜色精度交叉成 28 项。逐项对照边、面及背面、双面、隐藏、软边、定义、实例、图层、材质和稳定句柄。改组名后的整份输出仅指定名称发生变化。过渡宿主会对无法无损换算为 8 位的颜色发布只读保护，测试单独断言该差异。

- [原生内核](../rust/formo_core/src/model/fm_input.rs)沿用原形状识别与整文件回写校验，复用既有稀疏属性表。显式拓扑变更历史仍只挂在显式图上。未把圆柱、矩形和带洞楼板展开成另一份独立网格。
- 四类实体实际改高，对照规范化 FM 的每个字段，只允许顶面 Z 和已记录的圆柱高度变化。旧层锁定或隐藏、批内改完再锁定、撤销和重做均已核对。本轮尚未验证带属性的平面和线组，后续已扩展到[着色轮廓成面与拉伸](formo-api.md#方向和局部涂装)。
- [内核单测](../rust/formo_core/tests/fm_attributes.rs)再验共享方柱第二件独立、原件不变、子元素图层锁、历史和重开。未知字段、未知图层、不一致的精确色及异常软边拒绝载入。专项集成 190 项通过。

## 连续画线与彩色边

以下对象数对应当时逐段创建独立对象的实现。[当前 L 工具](#连续画线和单面推拉)在同一组内续画。已有构件加两段线共 2 个对象，成功的其他提交仍会结束旧手势。

三路增量审查后在本地复现两类问题。以下实测均为 Windows DX12，NVIDIA RTX PRO 6000 Blackwell Workstation Edition。

- `50dc4b8b` 的[真实窗口回放](../rust/formo_workbench/src/desktop_replay.rs)从一个已存构件开始。L 连画两段，创建纯色并涂装，撤销这次材质提交。修复前旧画笔仍引用不存在的材质，再点一次会错误连线，对象从 3 个增加到 4 个。修复后成功的其他提交使旧锚点失效，首次点击只设新起点，仍为 3 个对象。取消、修订冲突都保留原连线。重做、撤销活动画笔、重建同名材质均未复活旧笔。重复常规连续绘制后可逐段撤销。7 个插件参与的后续回放通过，窗口正常关闭。
- `b7011c35` 将有颜色的原生边保留在模型边绘制路径。带软共边和隐藏边的两个三角面原先生成 4 个技术线顶点，现在为 0，模型边保留 4 条。复用现有标志位，不增加 GPU 顶点或端点缓冲区步长。单独运行 [WGPU 检验](../rust/formo_workbench/src/viewport_edges.rs) `painted_model_edges_obey_visibility_softness_and_selection`，硬边有 220 个红色像素。关闭边线或设置为共面软边的结果等同空白对照，选中时和无材质的选中结果一致。已有轮廓对照覆盖两种目标格式和 1、1.25、1.5 三档缩放。该测试给定相邻法线，未证明所有原生曲面有轮廓数据。
- 独立工作台普通测试 187 过，38 忽略。上方两个 GPU 项另行显式运行，不计入普通通过数。

## 原生 FM 的纯色精度

用过渡工作台写出三份共享构件样本。对同一份文件运行 `formo run --open` 查询 `materials`。独立包 `476f3e15` 能打开整数色板来源的样本，对另外两份都返回退出码 2。新 release CLI 三份均成功，查询结果依次为 `[188,73,52]`、`[76,128,178]` 和 `[0,126,254]`，与工作台一致。后两份源通道为 `[0.3,0.5,0.7]` 和 `[0.5,126.5,253.5] / 255`。

[原生回归](../rust/formo_core/tests/fm_attributes.rs)用共享定义的组、边、面及背面验证保存重开和三轮历史。两个色板显示相同的不同名称可分别保留原通道。调色后故意超出摆放上限，确认整批失败仍保留原文件字节、修订和重做分支。即使小数只差 0.000001，材质引用与定义不一致仍拒绝载入。原生文件属性 5 项、显示准入 10 项通过。新建绑定后运行[颜色](../tests/test_formo_model_color.py)、文件、属性、扩展与桌面样板对照，72 项通过。两种工作台 JSON 都经 CLI 重命名保色和 MCP 插件改色、撤销、保存验证。

当时的复核指出连续画线期间改色、撤销后的画笔、软边着色与保存容量问题。相关修复和复测见上方记录。跨入口对照分别打开同一文件，外部会话桥目前只在服务模式可用。

## 独立材质库的真实窗口回归

`7f88c2f7` 复用工作台材质库、拾色器和 `formo_core` 已有资源及摆放编辑。创建或修改纯色与给选区涂装绑定打开面板时的修订，一起提交。选区中第二件锁定时，两种操作均拒绝，保存结果和历史不变。直接修改资源会影响其全部引用，给部分摆放单独换色应新建材质。第三根共享柱不跟随前两根的单件涂装。改名、贴图和透明度编辑未接入独立面板。

在 Windows GNU release 的三个隔离进程分别完成以下验证。DX12，NVIDIA RTX PRO 6000 Blackwell Workstation Edition。未加载插件，退出码均为 0。

- 从插件建成的[墙体](../tests/data/standalone/wall.fm)开始，选中后按 F3 搜索材质库，新建“蓝釉”并输入 `#175C94`，应用到选区。一次撤销回到空材质表和保存点。重做后保存[首次涂装](../tests/data/standalone/painted.fm)。清空选择，将全工程同名材质改为 `#854D31`，先验取消，再确认、撤销、重做和[另存](../tests/data/standalone/recolored.fm)。三个文件的组 ID、共享定义、机位和分屏一致，只有材质表和组用料变化。
- 新进程打开改色后的文件。历史为空，色值正确。在拾色器按 Esc 原先会同时关闭两层面板。修复后用另一个进程输入未保存的名称和颜色，第一次 Esc 放弃当前色值并保留名称，第二次关闭外层。没有产生历史或脏标记。
- [随仓库回归](../tests/test_formo_rust_tools.py)从上方合成文件出发。CLI 创建并涂装、CLI 和 MCP 调用 `formo.example.recolor`，结果逐字节匹配窗口对应保存，包括机位。另验预览、只读拒绝、冲突和单步历史。50 项颜色、材质事务、工具和过渡宿主测试通过，独立工作台 184 过、37 忽略，Web 检查通过。

## 带公开插件的独立桌面包

从无工作区差异的 `476f3e15` 执行 [Windows 打包脚本](../scripts/package_formo_standalone.ps1) 加 `-WithPlugins`。ZIP 55,650,731 字节，SHA-256 为 `0b7e235351f64958af6ca9fd53a25cc51b0c5cca3de00d84750d342b15066742`。两次解压都逐个复算清单的 21 项。工作台及 CLI 的静态导入未见 Python、Qt、NumPy 或独立 GNU 运行库。仅保留 Windows 和 System32 的搜索路径，另设各自的数据目录，清空 Python 和服务配置。以下均为未启用 QA 的实际解压包。

1. 显式加载七个模块并允许桌面建模。在窗口菜单打开建模配方，执行 `formo.tools.wall`，以 mm 从原点沿 X 建一堵长 3750、高 3000、厚 200 的 SDK Wall。回执只有一个工作台插件事件。实际点撤销回到空白，重做恢复墙体，另存 `发行版-墙.fm` 后关闭程序。
2. 随包 CLI 和 stdio MCP 通过与该 FM 的跨入口对照。再按 [PLUGINS.txt](standalone-plugins.txt) 无界面预览墙体，返回三项结果、零事件。只读列出样板的八个构件，首件经 `formo.solid.inspect` 返回 6 面、12 边，无开口、孤边或非流形边。核对样板字节没改变。
3. 用另一份新解压的工作台打开这堵墙，未指定任何插件。配方窗口确认工具、提供器、文档和视图观察器列表全空。原墙体 ID 保留，历史为空，沿 X 平移 250 mm 后实测范围 0.25 至 4 m。撤销返回保存点。
4. 两次均报告第二次初始化成功，DX12，NVIDIA RTX PRO 6000 Blackwell Workstation Edition。第一进程启动后、另存后和第二进程编辑后分别检查了 76、126 和 77 个模块，均无 Python 或 Qt 模块、子进程及 TCP 连接。二者退出码均为 0。这是开发机的隔离进程实测。无 Python 装机验证、其他显卡和完整 FM 格式尚待验收。

## M5 独立桌面与公开 Rust 插件

本次从 `f2b43a98` 复核到 `3e0314ce`。沿着插件确认、配方执行、工作台刷新、模型事务、FM 和撤销重做的实际调用方检查。七个 WASM 模块共用一个 SDK，桌面在当前工程上执行，CLI 和 MCP 的对照在各自隔离的工程上运行。尚未把外部进程接到独立窗口的活动文档。

| 风险和触发方式 | 修正和验收 |
| --- | --- |
| 高。将标注所在物体移到 Z = 10000 m，随后高度改为 1.0004 m，端点读回 1 m。另有 500000 m 处内部顶点及两件相距 5 mm 的子件在视口中重合 | `b4eb10dc`、`20224999`、`73db2f90` 核对真实端点和可见顶点，按层级保留未舍入的变换用于比对。桌面在打开和发布前检查可显示性，近处同样的编辑和历史操作通过。无界面几何能力不受桌面显示容量限制 |
| 高。重复键可让同一条调用在不同入口解释出不同参数，插件可误用来源或操纵历史 | `a173b76e`、`da62d524` 严格检查授权入口、操作和来源，消息解码拒绝嵌套或转义后的重名。检查插件读写、只读拒绝和交错提交 |
| 高。后台查询返回前切文档，或已提交的服务响应丢失，可能沿用旧对象或误重发 | `10c3fe79`、`628fb991`、`00dbd77f` 绑定会话和修订，调用插件时释放文档锁。提交前复查，提交回执和截短输出分开。服务断回应时先查证再同步，不重放写入。模拟服务提交后断开，原生桌面测试与真实服务测试分别运行 |
| 高。推拉或移动中途执行配方，以及墙体确认排队时打开 F3 搜索 | replay-11 在第 106 阶段发现残留手势。修复后读请求保留手势，写入失效。replay-16 在第 89 阶段确认旧工具仍排队。`3e0314ce` 在进入模态输入时取消待确认工具。replay-17 跑通 0 至 119，取消后可重启、提交、撤销、重做、保存、关闭和重开 |
| 中。选中 8193 根柱后移动其中一根 | [每轮六次窗口实测](../benchmarks/results/reuse/sdk-native-desktop-1/README.md)。`56a069e9` 复用批量查找结果，最快整次从 485.386 降至 461.028 ms，末轮节省 5.02%，已转项。这个规模仍有可见等待 |

使用 Windows x64 GNU release，启用 QA 的回放窗口报告 DX12 和 NVIDIA RTX PRO 6000 Blackwell Workstation Edition。将 replay-17 实际写出的 `wall.fm` 传给 [跨入口测试](../tests/test_formo_rust_tools.py) 的 `FORMO_STANDALONE_WALL_FM`。分别验证对象 ID 和路径，再比较有序网格、拓扑标记与量测。无界面入口用同一个墙体模块构造，MCP 另验只读拒绝、预览、版本冲突、第二步失败回滚、单步撤销重做和保存重开。原文件字节不变。这个测试需要 Python 驱动，独立程序不加载该驱动。

常规 Rust 回归中，内核 198 过、4 忽略，SDK 工作区 54 过、33 忽略，独立和服务桌面各 181 过、37 忽略。再显式运行宿主的 23 个 WASM 用例、独立桌面的 12 个场景和两种桌面下各 2 个授权测试。以上显式用例与忽略清单有重叠。含真实窗口 FM 的开发环境集成测试 1204 过。项目虚拟环境备份旧扩展后安装同源版本，源码标记 `ff3856e6368b57ad`，扩展与标注复测 11 过。Web 编译检查通过，已有 `set_scene` 未使用警告。原生内核和 SDK Clippy 零警告，Python 绑定和桌面检查仍各有 89、154 条警告。

## 独立桌面复核与复制

`f2b43a98` 重新生成独立预览包。使用与上一版相同的工具链和构建模式。此次 ZIP 为 53,600,263 字节，SHA-256 为 `ee9f5ae889dd2929c2a213a464a562a2842a025759f115c74c579b4604e13b6e`。解压后逐项复算，清单 12 项一致。仅保留 Windows 系统路径，清空 Python、Qt 与服务环境配置，隔离数据目录。实际启动桌面打开随包 FM，结构树列出楼板、四墙和三柱，标题为已保存，撤销重做均不可用，退出码 0。DX12，NVIDIA RTX PRO 6000 Blackwell Workstation Edition。检查时 76 个模块中未见 Python 或 Qt，无子进程或 TCP 连接。开发机本身仍装有 Python。

| 复核内容 | 结果 |
| --- | --- |
| 旧预览包对 100 mm 宽物件标注后在同批平移到 X = 1,500,000,000 mm | 可把宽度读成 125 mm。`5e3a2cbd` 在发布前检查最终锚点和标注偏移。本包 CLI 的 validate、preview、apply 均返回 `dimension_precision`。只按改动保存标注端点历史，撤销重做恢复原值 |
| 从中心输入矩形与指定目标目录构建 | `dbd2ec5d` 检查两侧实际位置，覆盖离原点 1024 m 的舍入误差。`7f812824` 确保 CLI 和工作台使用同一显式目标与输出目录，避免误取已有的服务版 |
| 在随包配方末尾复制柱 2，沿 Y 正向移动 1500 mm，绕 Z 转 90°，写入新 FM 后重开 | 随包 CLI 查询 9 个不同 ID，四根柱共享一个定义。副本位于 Y = 4.35 m，保留结构层、混凝土和 90° 朝向。三条标注为 8、6、3.2 m，六个端点路径仍指向原件。CLI 和 MCP 会话用例另验 45° 拒绝、整批回滚和单步历史 |
| 窗口输入回放 | 启用 QA 的独立 release 窗口通过 76 个阶段，包含 M 和 Q 用 Ctrl 复制、只移动最后选中的副本、撤销和重做。与手工建模及未启用 QA 的解压包分开计。独立轮廓推拉保留一个底面 |
| 原生测试 | 内核 193 过、4 忽略，桌面 174 过、32 忽略。Web 编译检查通过，仍有既有的 `set_scene` 未使用警告 |

## Windows 独立桌面交付构建

`7c3fe03e` 使用 `rustc 1.100.1`、`x86_64-pc-windows-gnu`、`standalone` 和 release 配置。未启用 QA。仓库根目录运行 `./scripts/package_formo_standalone.ps1`，解压至两个新的目录。两次逐文件复算 SHA-256，清单的 12 项全部匹配。首次本地包共 53,592,191 字节。新建文档会生成独立标识，重新打包时校验值随之改变。

| 实际操作 | 验收结果 |
| --- | --- |
| 在第一份解压目录运行 `./formo_workbench.exe --open standalone-building.fm` | 打开随包 CLI 生成的样板。结构树搜索“柱 2”，独立并改高到 3600 mm。一次撤销回到已保存，重做后另存“交付版-柱-3600.fm”，正常退出 |
| 在第二份解压目录直接启动，不带参数。在空白文档点“打开工程”选上一步的 FM | 标题正确，撤销与重做为空，另存“重开-3600.fm”。两份均为 21,120 字节，SHA-256 均为 `9a9e359e1ec1216c82035431c3dfa91b04f9c71a977b0364e8e1a70f3caeb12c` |
| 通过同一窗口点“新建”，手工按[操作说明](rust-standalone.md#启动并复测)搭建楼板、带洞南北墙、无洞东西墙和三柱。标注板宽、进深、第二柱高度 | 一次撤销使三柱同时消失，重做后共同恢复。缩放至模型并保存“交付-手建.fm”，正常退出。长面板中的结构树行可能需要搜索或滚动后才可点，按所选构件名核对定位基准 |
| 对照手工建模和随包配方 | 排除新文档的 IFC 命名空间、对象 UID 及其派生的锚点凭据、桌面新增的相机和窗格。核对每条锚点路径对应的对象后，其余场景字段逐项相等。包括 6 个定义、8 个摆放、两层、两材质、两种洞口、共享关系和三条标注 |
| 随包 CLI 重开手建、配方、改柱后三个文件，分别查询 `list_dimensions` | 共 18 个端点均有正确路径，前两者长 8、6、3.2 m，第三份柱高 3.6 m。改柱保留 8 个对象 UID 和原 6 个定义，仅第二根柱转用新增定义。静态文件对照用开发脚本，查询由实际 CLI 执行 |

两次均用系统目录作为运行时搜索路径，隔离用户数据目录。应用报告 DX12、NVIDIA RTX PRO 6000 Blackwell Workstation Edition 独显。保存后各抽查 127 个模块，未见 Python 或 Qt 模块、子进程或 TCP 连接。进程峰值工作集分别为 149.3、154.3 MiB。两个可执行文件均无解释器、Qt、PyO3 或外置 MinGW 运行库导入。开发机安装有 Python，仍需在未安装 Python 的独立系统上复测。未对外发布。

### 从上一轮审查到交付构建

- `90da81a3` 对当前文件按打开时的原路径保存，防止无后缀路径误覆盖相邻 FM。`f3d2cf1b` 保留仅存在于主窗格的锁定机位和不同的顶层机位。桌面回放先暴露了人工改写 JSON 键序影响字节比较，随后改用原生写入比较，主文件与备份一致。`71af3925` 在切换项目后拒收旧保存与恢复结果。
- `5786dda4` 复用实际投影布局校验尺寸，拒绝平行偏距和大坐标不可表示的尺寸位置。`9272daff` 给标注和查询设字节预算，补静态标注图层事件。原生内核当轮 186 项通过、4 项忽略。
- `57e0bd42` 反选取消旧推拉手势，49 阶段窗口回放通过。输入高度只修改新选轮廓。`711a2201` 检查大坐标数值录入的落点精度。桌面当轮 171 项通过、32 项忽略。`753d743e` 将柱列移至进深中线，留出门内通道。工作台 12 项、CLI 与 MCP 会话 3 项通过。各测试集有交集。

## 独立桌面四墙样板和视口回放

在 `e615c40d` 加入只随 `standalone,qa-benchmark` 构建的[桌面回放](../rust/formo_workbench/src/desktop_replay.rs)。Windows release，仅使用系统目录作为运行时搜索路径，独立数据目录，无文档服务。两类验证均在 DX12、NVIDIA RTX PRO 6000 Blackwell Workstation Edition 上串行完成。开发机仍安装了 Python。以下记录对应当时的默认柱列位置和带截屏能力的测试构建。

| 验证方式 | 操作与判据 | 结果 |
| --- | --- | --- |
| 真实窗口和系统文件对话框 | 从未命名项目开始，建楼板、四墙、三柱。北墙带窗，南墙通地。撤销一次移除三根柱，重做恢复。选择楼板标 X、Y，搜索“柱 2”标 Z，缩放至模型，保存 A，退出进程 | 八个根对象，结构、围护两层，混凝土与陶土两种材质。视口显示 8.00、6.00、3.20 m。抽查 127 个模块，无 Python 或 Qt 模块，无子进程或 TCP 连接。工作集 142.6 MiB，抽查时进程峰值 182.5 MiB |
| 第二个桌面进程 | `--open` 重开 A，确认撤销和重做均不可用。搜索“柱 2”，独立并改高至 3600 mm。一次撤销回到已保存，重做后另存 B | 竖向标注与实体信息均为 3.60 m。第二次启动日志显示第 4 次尝试恢复 DX12，仍使用同一独显。两个进程均正常退出 |
| 独立文件核查 | 逐字段比较 A、B 中的相机、图层、材质、8 个 UID、孔洞、原型和标注两端路径。确认窗洞穿过两侧，门洞在前后轮廓中 | 原先 6 份定义未变，只有柱 2 转用新增定义 6。三柱高依次为 3.2、3.6、3.2 m。柱高标注两端仍属于原 UID，更新到新定义。楼板两条标注未变 |
| 进程内合成输入 | 实际窗口在 `raw_input_hook` 接收鼠标、键盘和文本，经过工作台事件分发、拾取与异步保存。矩形 8000 × 6000 mm，清空选择，点选面推拉 200 mm，撤销重做，保存并用内核读回。再连续三点画线，分两次撤销并取消 | FM 原字节重导出一致，ID、边界和保存点一致。原生截图可见已选楼板。首次短路径与长路径不同导致回放启动前拒绝，统一规范路径后重试通过。回放没有验证系统鼠标设备或手动文件对话框 |

本机 `%TEMP%\formo-p0-2c714726\desktop` 的 `m4-c`、`m4-d` 和 `replay-03` 保留 FM、截图、程序及日志。桌面、A、B 和回放程序的 SHA-256 前 16 位依次为 `B1506E03312ADBFB`、`7251E4AEFDCC480D`、`029AA00A41BE73BC`、`F3A73A1BD861262F`。这些试验没有在卸载解释器的独立系统镜像中执行。重放使用以下命令，先关闭已有的测试客户端。在仓库根目录运行，测试数据写入新建的独立目录。

```powershell
cargo build --release --locked --manifest-path rust/formo_workbench/Cargo.toml --features 'standalone,qa-benchmark' --example desktop_replay
if ($LASTEXITCODE) { throw "Build failed" }
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "rust/formo_workbench/target" }
if ($env:CARGO_BUILD_TARGET) { $targetDir = Join-Path $targetDir $env:CARGO_BUILD_TARGET }
$replay = (Resolve-Path -LiteralPath (Join-Path $targetDir "release/examples/desktop_replay.exe")).Path
$dir = New-Item -ItemType Directory -Path (Join-Path $env:TEMP ("formo-replay-" + [guid]::NewGuid()))
$data = New-Item -ItemType Directory -Path (Join-Path $dir.FullName "testdata")
$oldData, $oldShots = $env:FORMO_WORKBENCH_DATA_DIR, $env:FORMO_QA_SCREENSHOTS
Push-Location -LiteralPath $dir.FullName
try {
    $env:FORMO_WORKBENCH_DATA_DIR = $data.FullName
    $env:FORMO_QA_SCREENSHOTS = $dir.FullName
    & $replay
    if ($LASTEXITCODE) { throw "Replay failed" }
} finally {
    Pop-Location
    $env:FORMO_WORKBENCH_DATA_DIR, $env:FORMO_QA_SCREENSHOTS = $oldData, $oldShots
}
```

## 首次独立桌面贯通

在 `b22b0b53` 上叠加独立工作台初版，按[启动说明](rust-standalone.md)构建 release。先做实际桌面操作，再将三路只读复核的必要修复分别收在 `df9c0dcf`、`2731bf4c` 和 `f5a896e5`。以下首次运行数据仅对应修复前的试验程序。

- Windows 单独目录，搜索路径仅含系统目录，移除 Python、PyO3、虚拟环境和 Qt 的进程环境设置，另设测试数据目录。实际 DX12，NVIDIA RTX PRO 6000 Blackwell Workstation Edition。抽样 130 个模块，无 Python 和 Qt 模块，无子进程，检查时无 TCP 连接。记录工作集 157.9 MiB、进程峰值工作集 163.9 MiB。开发机上仍装有 Python。
- 通过真实窗口控件新建楼板、带窗洞墙、三柱、两层和两种材质。撤销一次移除三柱、重做恢复。保存 A，关闭、打开 A，选择第二根柱独立改高，撤销回保存点，重做后另存 B。两文件的 5 个根 ID 相同，原型序列由 `[0,1,2,2,2]` 变为 `[0,1,2,3,2]`。再打开截短文件被拒绝，B 保持打开且已保存。正常关闭退出码 0。
- 试验记录位于本机验证目录 `desktop/m4-b`。初版程序、A、B 的 SHA-256 前 16 位依次为 `39631C6DDFC741E6`、`BCDBAC58918DC3AE`、`02176975B4EC250A`。窗口控件可访问，系统截图未成功，未依此判断画面质量或指针操作。该轮未验证生成新标注、相机写回和干净机器部署。

| 复核问题 | 处理及证据 |
| --- | --- |
| 父组自有几何遗漏，实例展开无上限 | [显示测试](../rust/formo_core/tests/display.rs)覆盖两层混合组共 84 个可见三角面。分别压低摆放、三角面和边数限制，编辑失败不改变原文件、修订、重做或事件。无 Python 特性的内核 177 通过、4 跳过，Clippy 严格检查通过 |
| 非模型拖入可能与保存任务冲突，大文件在判限前读入 | [导入入口](../rust/formo_workbench/src/imports.rs)在调度前拒绝独立版不支持的导入。[文件读取](../rust/formo_workbench/src/api.rs)同时检查文件长度与实际读取量，覆盖启动打开、文件对话框、拖入和恢复 |
| 选中每段线后误停，锁定对象混入选择，改选后沿用旧的推拉 | 由原生手势控制闭合，锁定根保留遮挡和捕捉，孤边组选中根。改选取消旧推拉。[视口回归](../rust/formo_workbench/src/viewport_native.rs)核对根 ID、图层和可选范围，连续鼠标操作另验 |
| 毫米文档按米执行，标注样式缺失，大坐标新墙体偏位 | 覆盖裸输 250 毫米与厘米标注同时生效、尺寸锚点保留。楼板、墙体、洞口和柱列在提交前核对局部值及世界端点，误差不得达到半个焊接间距。独立工作台库测试 164 通过、32 跳过，Clippy 既有告警 156 条，本轮新增行未命中 |
| 后续回归 | `8f37ff04` 使用同一视图快照和原生写入器。通过实际后台备份队列写到隔离恢复目录，重开后镜头、双窗格、锁和分隔比例一致，副本与手动保存字节一致。单独变更相机目标点一个坐标，其余未动字段保留原双精度 |

### 原生尺寸和完整样板

[四墙样板](../examples/model/standalone-building.json)的 8 个根对象分别为楼板、四面墙与三根柱。北墙开窗，南墙门洞连通到地面。三个标注分别绑定楼板长、宽和第二根柱高。

- [命令与文件测试](../rust/formo_core/tests/dimensions.rs)覆盖当批别名、重合组件、镜像嵌套路径、变更根摆放、第二柱独立改高、拒绝过期句柄、失败不发事件和复原重做。
- [真实 CLI 与 MCP](../rust/formo_cli/tests/model_session.rs)按顺序运行。对照授权、端点、偏距、长度、图层、陈旧修订拒绝和整批撤销重做。[独立工作台](../rust/formo_workbench/src/native/tests.rs)分别通过构件参数和完整配方建模，对两份 FM 逐一核对创建顺序、身份引用与锚点，再比较去除各自命名空间、随机 ID 和相关端点证明后的内容。工作台库 167 通过，32 按原标记跳过。
- 以上为内核、独立管道和工作台程序内的证据。四墙手动操作、指针手势及打包实测另记。

## 从 fc663d6b 到 ee6893a0

三路只读复核覆盖工具输入顺序、共享边诊断、带句柄的空间查询和两次 FM 修正。直接调用、冻结版本与发布版均由主线程串行验证。以下两项修正沿用单独授权，文件试验只使用合成数据。

| 风险 | 复现和处置 |
| --- | --- |
| 高，FM 3 边材质错绑 | 用 `0703c586` 依次写出起点横坐标 0.00013、0.00005000000001、0.00001 的边。后两条共用远端，仅第二条有色。旧档保留双精度键，`ee6893a0` 先转单精度后却将颜色移到第三条。已优先核对原键，缺少原键时同时考察本格与邻格。旧档懒读、实建及直接另存均落在第二条。[专项测试](../tests/test_igz_welded_paint.py)还覆盖两条同端点记录的不同焊接结果、未展开材质枚举和重复行空材质 |
| 中高，插件记录被当作边贴图 | [资源遍历](../formats/igz.py)隔离版本化插件记录，并保留旧扩展对自身边列表的约定。真实边图与插件自有同名字段可共存。显式检查有空行的稀疏面表及材料读取器接受的键值对输入。[资源测试](../tests/test_igz_edge_textures.py)覆盖内嵌检查、缺失资源和未知插件记录 |
| 中，交互确认 | 同帧从窗格越界及两次主键释放可能取错确认坐标。先用真实窗格路径复核，在工具纳入独立版前解决。原移动队列计时不代表整帧拾取耗时 |

没有发现共享边分类或带句柄命中缓存的新增阻塞。复核前通过 1,203 项集成、170 项原生内核、51 项工作区、23 项单独运行的 WASM 测试和 151 项桌面常规测试，另跑 2 项桌面插件测试。复核后重新生成发布扩展，指纹 `e56b0440e5eb4d1b`，文件、属性、工作台和插件记录分组通过 400、115、140、90 项。这些组存在交叉，未合计。尚未据此判断独立桌面可用性。

## 从 0ef0e321 到 fc663d6b

三路分别沿宿主取数、模型与历史、SDK 生命周期复核。范围包括异常边材质、工具取消和移动合并、首命中引用。

- **高风险，已修复。** 同帧的键盘输入先于所有指针事件，且帧内只取最后一个坐标。确认时可能落在旧方向。新路径保留原始次序和各自的拾取结果，按原有授权、取消与合并策略交给工具。[双向墙体验证和 216 条队列复测](../benchmarks/results/reuse/sdk-tool-motion-order-check/README.md)覆盖真实插件。
- **重复计算，已修复。** 在工作台将六面体展开为可编辑网格后，以 `cast_rays` 垂直取点，命中距离 2 米。调用跟踪显示不取印记时 `surface`、`_local_points`、`_face_indices` 各一次，取印记时各两次，再查仍各两次。[合并读取后](../benchmarks/results/reuse/sdk-scoped-reads-2/README.md)各一次。跨步印记仍逐次计费。嵌套实例的预览、回滚、历史及原地修改复核通过。

## 从 5b2c6208 到 664a48f5

本阶段复核 FM 的大文件路径、嵌套投影及属性读取。另有单列授权的[重复面边界修正](../benchmarks/results/reuse/sdk-cyclic-1/README.md)。三路只读审查后在本机串行复测。新旧端点均取自独立合成文件。

| 范围 | 证据及处置 |
| --- | --- |
| 原生嵌套定义 | [同批换主后修改嵌套件属性](../tests/test_formo_model_member_forks.py)在原生和绑定 MCP 均通过，另有[已预热空间索引超额回滚](../rust/formo_core/tests/sections.rs)。没有把未提交编辑写入文档缓存。累计短射线建树的候选变慢，[已拒绝](../benchmarks/results/reuse/sdk-ray-replay-1/README.md) |
| SDK 属性读取 | [432 条完整命令和 108 条插件传输记录](../benchmarks/results/reuse/sdk-property-reads-1/README.md)复核通过。插件只读，检查路径和原图预算。按实际交付行及边标记分配回调燃料。授权范围没有扩大 |
| 工作台 FM 直接另存 | **高，既有。** 在 `b53dd639` 与本阶段版本分别构造 1,251 条边，首条有色边端点横坐标 10000.0002。在 2 MiB 解析阈值两侧各跑直接另存、访问边后另存及先规划再访问后另存。直接另存的 JSON 缺少材质，后两条路径保留。对照 10000.25 均保留。原始材质键和焊接后坐标键不一致。已获单独授权并[按实际焊接结果修正](../benchmarks/results/reuse/sdk-welded-paint-1/README.md)，包括跨格和旧二进制块 |
| JSON 边贴图 | **中高，既有。** 两版、两档大小的合成文件中，边材质的贴图没有和面材质一起进入资源遍历。仅内嵌读取未拒绝指向虚构本地文件的字段，缺失的内嵌资源也未按面贴图处理。已获单独授权并[统一边面资源遍历](../benchmarks/results/reuse/sdk-edge-assets-1/README.md)，原生宿主的附件限制不变 |
| 非对象材质回退 | **中，已修复。** [解析器](../rust/formo_core/src/jsondoc.rs)扫描到非对象边材质立即交回普通读取器，避免扫描剩余几何后才在 PyO3 打包时回退。[首尾空值及有效材质复测](../benchmarks/results/reuse/sdk-painted-delegate-1/README.md)覆盖 432 个样本 |

Windows x64，本阶段安装扩展指纹 `4128bfc1b264cb3f`。桌面 144 项及两项真实插件测试、原生内核 168 项、SDK 工作区 51 项、显式运行的真实 WASM 测试 21 项、集成测试 1,195 项通过。上述数字不含复核后补的 3 项组合用例。原生和 SDK Clippy 各 0 条警告，Python 绑定 89 条已有警告，未命中新增行。此处没有把手动性能实验、忽略项或实际 GPU 端验收计入自动回归。

## 从 2c714726 到 fdcbe7d6

三路只读审查覆盖 22 个提交及关联调用路径。主线程复核触发方式，串行运行客户端并修复。此次范围是事件与重试、原生尺寸、嵌套拓扑、局部属性与诊断、插件回调。Python 退出前仍需完整集成审计。

### 复核结果

| 范围 | 实际影响和证据 | 跟进 |
| --- | --- | --- |
| 架构与复用 | 原生入口通过 `Document` 进入共享内核。工作台仍需要活动文档、文件读写、PyO3 和恢复桥。只有[原始环诊断](../rust/formo_core/src/skin.rs)迁入两端共用路径，整体朝向和体积等检查仍有旧宿主依赖 | [大文件解析](../rust/formo_core/src/jsondoc.rs)审查时遇到带漆边会使工作台退回全量 Python JSON 解码。[已接入稀疏数据并测量完整打开与内存](../benchmarks/results/reuse/sdk-painted-fm-1/README.md)。另测纯嵌套网格在[几何诊断](../rust/formo_core/src/model/batch/topology.rs)中的跨请求复用。保留批内暂存隔离 |
| 几何和数据，高 | 命名层的可写组中隐藏或锁定默认层，仍可新建隐含默认层的边面或修改高度。原生和绑定 MCP 均复现 | `77f40224` 核对新几何及独立和共享改高。纯摆放不写原定义。修正[原生测试](../rust/formo_core/tests/model.rs)中允许绕过隐含层的旧预期，增加[显式分层成功和部分未赋层拒绝](../tests/test_formo_model_profile_layers.py)。检查撤销、重做和 FM 重开 |
| SDK 和命令，高 | 工作台为缺少原始版本的带键重试填入当前显示版本，无法确认是否重复提交 | `dcdaa20a` 从[桌面输入](../rust/formo_workbench/src/python_console.rs)到[插件请求](../rust/formo_workbench/src/plugin_recipes.rs)均保留显式原始版本，缺失时拒绝。验证[重复操作](../tests/test_formo_model_operation_ids.py)不二次提交 |
| SDK 和命令，高 | 超长行的合法 JSON 前缀可能作为完整写入执行。MCP 收件箱满时，阻塞的入队会阻止读取后续取消 | `d4509fa1` [整行拒绝](../rust/formo_cli/tests/model_session.rs)，保留后续请求。边界值加 CRLF 仍合法。`6a60437e` [非阻塞排队](../rust/formo_cli/src/session/input.rs)，满 4 槽后返回繁忙。用受控队列验证取消可达、拒绝的写入不会泄漏。[工作台保存等待](../tests/test_formo_model_api.py)实测 7 个并发请求按 ID 匹配，繁忙时以新 ID 重试。验证满队时仍可取消已排队的写入，修订不变。客户端须持续读取响应。完成发布后到达的取消不会撤销事务 |
| SDK 和性能，中 | 带属性的邻接表未计入回调分配，插件读到的字段增多时可能过早耗尽燃料 | [宿主](../rust/formo_plugin_host/src/extension.rs)按实际返回的边面属性行统一计算。单测覆盖空表、稀疏高下标和上限。当前示例邻接命令采用 `Plan`，尚未以独立的大表 `Resume` 来宾做负载验收 |
| 验证缺口 | 原生 CI 未提供桌面测试程序，一组桌面路径默认跳过。部分已编译的来宾测试没有运行 | [工作流](../.github/workflows/ci.yml)按 Cargo 构建记录定位唯一测试程序，串行跑真实来宾，排除手动性能实验。Windows 本机验证了脚本语法、产物提取和 9 项桌面集成。Linux 远端结果需在实际 PR 中确认 |

### 单列的既有行为

- [FM 写出](../rust/formo_core/src/model/fm.rs)按定义分配曲线号。三个共享圆柱中先分离第一个，再保存重开，另两个圆柱的上下环号可由 `[1,2]` 变为 `[3,4]`。避免仅凭环号绑定跨保存引用。独立修正待确认。
- [旧检查器](../plugins/solid_inspector.py)与共享诊断均用顶点集判重。平面点 `(0,0) (4,0) (4,4) (0,4) (1,2)`，两条环 `01234` 和 `01243` 面积分别为 14 和 12，仍被视作同一面。此处描述审查时的基线。经单独授权，[新判据](formo-api.md#按原始边界诊断面与边)核验外环与孔环的循环顺序。

### 复测

工作流中的发布版 CLI、扩展和七个来宾应来自对应源码。桌面与原生库测试使用测试配置。主线程串行运行以下专项及完整建模套件。

```text
cargo test --locked --manifest-path rust/formo_core/Cargo.toml --no-default-features --test model hidden_default_and_new_layers
cargo test --locked --manifest-path rust/Cargo.toml -p formo -- --test-threads=1
python -m pytest -q tests/test_formo_model_profile_layers.py tests/test_formo_model_operation_ids.py tests/test_formo_model_skin.py
```

Windows 本机桌面库 144 项通过，另启用真实插件测试 2 项。内核 165 项、工作区 50 项、另行启用的真实 WASM 来宾 21 项通过。建模和扩展集成 1,185 项通过。桌面、内核和工作区常规运行分别忽略 31、4 和 30 项，包含另跑的测试和手工性能实验。各组不累加。Clippy 原生内核和工作区无警告，Python 绑定编译仍有 89 条既有警告。未测试 GPU 或真实渲染。

## 从 061d909f 到 e4d3fc0e

本次增量范围为 `061d909f..e4d3fc0e` 共 11 个提交，涉及摆放依赖、MCP 外部修订唤醒、尺寸锚点、稀疏边面属性和插件预算。修复提交为 `849b1d0a`。合并基线 `dd3ee084` 尚未包含原生建模 API 和 SDK，合并范围包括本分支的前置迁移。三路独立只读审查以增量为重点，追到此前实现的调用点。主线程复核、复现并统一运行测试。并未对所有前置提交逐行重新审计。

### 三路结论

1. **架构与复用**。原生 [CLI 会话](../rust/formo_cli/src/session.rs) 经 `Document::execute` 进入 [formo_core](../rust/formo_core/src/model/mod.rs)。[工作台插件宿主](../rust/formo_workbench/src/plugin_recipes.rs)及绑定 MCP 经 [授权桥](../scripts/workbench_mcp.py)、[活动文档适配](../scripts/workbench_model_api.py) 和 [PyO3 接口](../rust/formo_core/src/model/bridge.rs) 进入相同批处理器。增量中没有发现第二套建模算法。工作台仍由 Python 管理活动文档、历史、尺寸和文件，原生会话和绑定会话不能对同一文档分别提交。此次复用既有组件、历史、事件日志与预算机制，无新增运行时依赖。
2. **几何和数据**。三个高风险点分别涉及共享组件中的尺寸、仅背面使用的材质、默认层的隐含依赖和写保护。旧路径遗漏会被新的 FM 锚点校验和属性写入放大。局部位置、数组下标或相同网格都无法单独证明子件身份。
3. **SDK 和性能**。新增只读插件沿用按入口授权和累计执行预算。跨两次等待的订阅失效、边面属性事件主题和分离实例的属性复制需要修正。预算拒绝也必须从有效性能样本中排除。

### 已复现或以回归覆盖的风险

| 风险 | 触发与影响 | 处理和验证 |
| --- | --- | --- |
| 高，引用和保存 | 移动组件内子件后，另一摆放的尺寸仍抓住离树的旧对象。恢复快照和普通保存抛出 `Cannot preserve the dimension path` | [复用组件更新路径](../core/component_parts.py)逐级验证旧链、原子件和后继。唯一后继跟随，无法证明时冻结世界位置并记录警告。撤销恢复原端点。对照编辑中的恢复副本和退出、撤销、重做后的 FM 重开 |
| 高，材质数据 | 单独背漆被判作未用，菜单改名后背面仍指向旧名 | [清理判定](../core/purge.py)计入背面。[材质命令](../core/history.py)共用捕获、改名、纯改色和撤销路径。验证背面独占、局部贴图保留、失败重试及原生 CLI 重开 |
| 高，编辑权限 | 自定义层组下的无标记边面漏订默认层。清空层标记可能写入受锁的默认层 | [依赖读取](../rust/formo_core/src/model/batch/dependencies.rs)和工作台延迟及展开网格均计算隐含层。[事务](../rust/formo_core/src/model/batch.rs)检查拓扑修改前后实际使用层。对照原生和绑定 MCP 的锁层失败回滚与解锁后回放 |
| 中，旧会话 | 两次等待之间快速进入并退出组，旧观察器可继续等待 | [桥](../scripts/workbench_mcp.py)和 [CLI 等待器](../rust/formo_cli/src/session/revision.rs)核验私有作用域代次，公开资源保持原字段。覆盖等待中、等待间隙、撤权和重新订阅 |
| 中，增量刷新 | 只修改边面用料或图层时，主题订阅漏掉整笔修改 | [属性差异](../rust/formo_core/src/model/attributes.rs)进入[同一事件](../rust/formo_core/src/model/journal.rs)，不伪造资源表更新。验证赋值、清空、撤销、重做和只切换隐藏状态 |
| 中，失败重试 | 发布末尾失败后，重试可能命中已撤回的摆放缓存 | [回滚](../scripts/workbench_model_api.py)恢复端点并失效摆放缓存。[注入失败后重试](../tests/test_formo_model_dimension_anchors.py)检查新组与实际顶点 |
| 中，复制与预算 | 先编辑共享定义再连续分离实例，待写回的属性表被重复复制 | 对每份待发布属性计入同一 2 MiB 估算上限，避免替换时先复制旧网格。25 个实例、128 个面的大批拒绝且无历史，小批可单步撤销重做 |
| 中，跨入口读回 | 中文资源名内含全角或不换行空格，发布后重读误判为受保护 | [属性适配](../scripts/workbench_mesh_attributes.py)与内核统一控制字符检查，验证层名及材质名保持原样 |
| 测量口径 | 通用汇总可能将稳定拒绝识别为成功 | [汇总脚本](../benchmarks/reuse/summary.py)排除探针，显式标记并排除 `rejected`。复查原生和绑定两组共 18 个预算拒绝样本。保留[原始性能记录](../benchmarks/results/reuse/sdk-attributes-1/README.md)，不将拒绝时间解释为加速 |

### 复测入口

使用同一修订的 release CLI、PyO3 扩展及示例 WASM。变量与构建命令见 [CI 原生建模步骤](../.github/workflows/ci.yml)。在项目根目录按顺序运行，使用单测试客户端。

```text
python -m pytest -q tests/test_formo_model_stage_review.py tests/test_formo_model_notifications.py tests/test_formo_model_dependencies.py
python -m pytest -q tests/test_formo_model_dimension_anchors.py tests/test_formo_model_dimension_files.py tests/test_component_copies_follow_edits.py
python -m pytest -q tests/test_formo_model_attributes.py tests/test_formo_model_attribute_plugin.py tests/test_formo_model_color.py
cargo test --locked --manifest-path rust/formo_core/Cargo.toml --no-default-features -- --test-threads=1
cargo test --locked --manifest-path rust/Cargo.toml --workspace -- --test-threads=1
```

Windows 上[专项回归](../tests/test_formo_model_stage_review.py) 8 项通过。桌面库 143 项通过，31 项忽略。首轮集成检查 173 项通过，1 项既有预期失败。各组包含交叉用例，不累加。未做 GPU 或渲染器验收。此次以数据、授权与恢复正确性为目标，不报告新的性能提升。

### 后续次序与限制

- 优先补复杂嵌套编辑和标注锚点的稳定映射。重复同源子件缺少足够证据时保留静态端点。既有的编辑中实时传播用例 #930 仍为预期失败，退出编辑和恢复副本有单独验收。
- 以真实大文件测量[带漆边 JSON 解码](../rust/formo_core/src/jsondoc.rs)回到[工作台全文件读取](../formats/igz.py)的代价。评估沿用稀疏边表。[纯属性编辑实测](../benchmarks/results/reuse/sdk-attribute-edits-2/README.md)已覆盖建图和共享复用，保留 64 条来源履历的现有语义。接续测量全尺寸端点快照、按层跨语言校验。等次取最快有效整次，末轮收益低于 15% 即转项。
- 在 Python 运行时退出前对文档、授权、文件故障恢复、插件资源、BIM 交换和撤销重做做完整集成审计。保持基础视口离线可用。渲染器与 AI 服务不在本阶段，复杂曲线曲面最后安排。
