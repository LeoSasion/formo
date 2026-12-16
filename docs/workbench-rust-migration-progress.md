# FORMO 的 Rust 迁移进展与后续优先级

[首轮审计与路线图](workbench-rust-migration.md) · [按功能查服务端入口](../benchmarks/results/workbench-rust-migration/domains.md) · [对照方法与环境](../benchmarks/results/formo-core-snapshots/recovery.md#对照怎么读) · [编译内核](../rust/formo_core/src/lib.rs)

[当前分工与调用证据](../benchmarks/results/formo-core-snapshots/coverage.md) · [62 组后续优先级](../benchmarks/results/formo-core-snapshots/features.tsv) · [212 个服务端入口](../benchmarks/results/formo-core-snapshots/routes.tsv) · [250 个输入的调用关系](../benchmarks/results/formo-core-snapshots/live.md) · [历史数据按最快值复算](../benchmarks/results/formo-core-snapshots/historical-fast.md)

## 统一接口和复用审计

[正式协议](formo-api.md) · [插件契约](formo-plugin-api.md) · [复用目录](rust-open-source-reuse.md) · [九项源码审计](rust-source-audit.md) · [完整实测](../benchmarks/results/reuse/README.md)

- `b5875fd6` 打通顶层矩形、长方体、批内拉伸、平移、改名、材料、查询、量测、版本与历史。`18d98890` 加入带分段圆柱、拓扑检查、截面、间距、特征、语义选面、预览图和受控 STEP 导出。`9315a859` 支持原生重开规范快照、唯一条件查找和只读插件。其余工作台命令仍走各自现有入口。
- `b4ce6702`、`78c8bb60` 优化原生文件写出，末轮 13.173% 后换项。`858b721f`、`59972d4c` 复用已有的延迟网格，按类型传输大圆柱，后续跳过焊接方案首次可编辑变慢，计零并换项。[同期对照](../benchmarks/results/reuse/optimization.tsv)与[复测方法](../benchmarks/reuse/README.md)区分采用、未发布和拒绝的实现。
- `924ed1cd` 收录 938 组计时索引、68 组逐阶段布尔和原始数据。五类入口核对结果、引用、冲突、批次失败、撤销和重做。首组回归在 185 个 Python 测试文件中通过 2,348 项，跳过 3 项。Rust 工作台 131 项通过、21 项忽略。另查项目环境 256 项通过，和前述测试有重叠。上游失败与软件预览的边界见实测页。
- `345b5b44` 支持显式共享原型、从任一摆放继续创建、按原型查找和 WASM 批量摆放。5,000 根柱只编码一个 770 面网格。[跨入口对照](../benchmarks/results/reuse/README.md#显式共享组件)新增 34 组正式计时。14 个原生建模测试通过，44 个组件及相关测试文件 495 项通过，4 项跳过（缩略图模块与 OpenGL 上下文），1 项原有预期失败（#930）。原六个文件对照和 21 组快照、几何与历史未变。
- `c0d9dbe0`、`01320e8f` 让 Rust 直接检查借用的元数据，工作台按需返回查找页与原型。5,000 件按名称查询末次采纳从 5.9539 降到 0.9687 毫秒，随后缓存原型编号拖慢单次查找，计零换项。[196 组对照和调用次数](../benchmarks/results/reuse/README.md#共享组件查找)涵盖未上线的试验。55 项接口集成测试通过。
- `93676ad3`、`ccf4ef66` 复用当次工程量和 Rust 房间包围盒。[IFC 交付快照](../benchmarks/results/reuse/README.md#ifc-交付快照)末轮节省 4.456%，按规则换项。33 个相关文件 374 项通过，缺少独立 veraPDF 和 IngePresupuestos 环境的 4 项跳过。计时未包含外部交付验证。
- `cd5ef587` 将建层、切换活动层、给单个摆放分层和分页查询纳入同批事务。[图层验证](../benchmarks/results/reuse/README.md#图层事务)新增 27 组，计时总索引为 1,235 组。16 项原生建模测试、4 项宿主与 SDK 测试、60 项 Python 接口及相关测试通过。扩展回归 56 个文件 1,243 项通过、3 项因无 OpenGL 上下文跳过、1 项原有预期失败。套件有重叠。
- `64106436` 支持绕 Z 轴按 90° 的整数倍旋转摆放，可指定世界坐标枢轴。共享原型、来源、选择、截面、间距、STEP 与重开均检查朝向。[跨入口验证](../benchmarks/results/reuse/README.md#共享组件直角旋转)新增 27 组，索引累计 1,262 组。18 项原生建模、4 项宿主与 SDK、66 项接口及相关测试通过。扩大回归后，旧 Qt 的 10 项顶点预览失败在改动前后完全相同，离屏视口未建立有效 OpenGL 上下文。
- `b24e47ea`、`8fa6323f` 将工作台信息、摘要查询、场景列表、当前文件保存与建模一并交给原生绑定 MCP。建模和保存分别授权，工作台仍掌管当前文档和保存队列。[完整预览往返](../benchmarks/results/reuse/README.md#绑定-mcp-往返)首轮节省 97.103%，末轮节省 3.542%，已换项。索引累计 1,307 组。工作台 132 过、21 忽略。71 个宿主相关测试文件中 725 过、2 跳过（Windows 无 POSIX 信号、缺独立 veraPDF）。保存队列用真实服务测试，文件完成回执由测试模拟。首次混用 Zig dlltool 的桌面测试未能启动，改回配套 GNU 工具后测试及双程序构建通过。硬件检查在独显 DX12 上验证启动和绘制。
- `cbe6d688` 支持 `make_unique` 和插件独立摆放。[组件分离](../benchmarks/results/reuse/README.md#组件分离)两份记录各 22 组，五入口的几何、分组和撤销重做一致。原生与工作台都保留摆放 ID 和名字，需要改名可追加 `rename`。每批最多复制 131,072 个顶点、边和面记录。6 个规范文件、6 个旧文件重开和 21 组工作台对照与前版一致。
- `11c7918d`、`58521d6f` 用内核绑定[直接构造一份独立的可编辑网格](../benchmarks/results/reuse/README.md#分离可编辑几何)，96 段圆柱分离首轮节省 90.773%，末轮 7.369%，已换项。五入口再验 22 组，计时索引累计 1,409 组。20 项内核、6 项原生宿主和 SDK 测试通过。工作台和文件相关 81 个测试文件中 903 项通过、10 项跳过（缩略图模块和 OpenGL 上下文）、1 项原有预期失败。原生工作区及无 Python 内核的严格 Clippy 通过。含 Python 绑定的全库严格检查未通过，按源码定位扣除注册语句造成的一行偏移，与 `cbe6d688` 的 90 条告警逐条相同。
- `b8d367f2` 让桌面工作台、CLI 和 MCP 共享一个 Rust 插件宿主。两个实际 WASM 模块共五个命令，新增批量拓扑检查和间距查询。[单插件对照](../benchmarks/results/reuse/README.md#多插件会话)节省 7.452%，已换项。索引累计 1,426 组。修正调试版执行清单时的栈溢出后，Rust 工作区 10 项常规测试和 1 项真实注册测试通过。桌面常规测试 133 项通过、23 项忽略，其中两项真实插件测试另行通过。82 项 Python 集成及相关测试通过，含桌面库经 HTTP 调用独立工作台，和上述真实插件测试有交集。原生桌面与 CLI 配套构建通过，依赖公告验证一致。
- `9f308f70` 加入[多边形、孔和拉伸](formo-api.md#带孔轮廓)，`ef637ddf`、`0172216e`、`819baab3` 分别复用索引传输、筛选相交与焊接候选、复用局部范围。512 角点楼板[工作台提交](../benchmarks/results/reuse/README.md#带孔轮廓和楼板)从 10.5933 降到 0.6271 ms，末次 0.350% 后换项。2,048 份预览结果与错误完全一致。原生建模 24 项、工作区 10 项通过。82 个 Python 文件 1,053 项通过，10 项因 OpenGL 或缩略图组件不可用跳过，2 条警告。6 份规范文件、6 份快照重开和 21 项工作台结果与既有路径一致。跨轮次测试有交集，计时索引累计 1,818 组。
- `77a785c9` 支持[按原 ID 拉伸已有水平面](formo-api.md#接着编辑已有轮廓)。`a0f6d2db` 批量复用已有网格发布方式，32 件[提交用时](../benchmarks/results/reuse/README.md#跨批次拉伸已有轮廓)从 6.7438 降至 1.9258 ms。再试数组直读，1.9316 ms，撤回按 0% 换项。三版 144 组计时与摘要复核通过，索引累计 1,962 组。采用版的 26 项原生建模、10 项工作区测试及不含 Python 的严格 Clippy 通过。6 份文件逐字节相同，6 份旧文件重开、21 项工作台检查与原结果一致。
- `63878557` 让独立组转为共享组件，原 ID、材质、自由边和位置不变。先拉伸再分离也使用本次拉伸后的几何。插件可显式选择转换。[三次独立进程生成的楼板](formo-api.md#将现有楼板重复摆放到其他楼层)重开为三个对象、一个网格。工作台原菜单在 `26c97999`、`e631ebb0` 接入统一事务和直传参数。[主场景](../benchmarks/results/reuse/README.md#工作台创建组件菜单) 10.2676 → 0.3071 → 0.2724 ms，末次 11.299% 换项。无散边单组仍比旧路径多 0.1111 ms。索引累计 1,998 组，`d4e06949` 已用纳秒复核每轮规则。
- 上阶段 184 个 Python 文件在运行中遇到源码更新，2,783 项通过，73 项因 OpenGL 和缩略图组件不可用跳过，1 项预期失败，2 项失败，2 条警告。指纹检查对照 `819baab3`、`a0f6d2db` 各自对应源码重跑各 4 项通过。旧 Qt [混合缩放预览](../tests/test_scale_groups_preview.py#L204)在两版和本版均失败，离屏窗口无有效 OpenGL 上下文、着色器不可用，几何检查为真。[视口入口](../views/viewport/render.py#L1887)保留该保护，未修改旧界面。另用匹配源码和扩展跑 26 个相关文件，418 项通过、1 项预期失败。Rust 建模 27 项和工作区 10 项、真实注册 1 项、桌面常规 133 项通过。桌面 23 项忽略中另测实际插件；注册、权限和 Python 宿主联动通过。纯 Rust 内核、工作区严格 Clippy 和 6 + 6 + 21 项历史对照通过。
- `c1a6f2a7` 支持有序坐标和世界轴阵列。`dc5780f3`、`051190fe` 共用变更 ID 和摆放信息，取消范围结果中多余的单件克隆。[五入口及原生分段](../benchmarks/results/reuse/README.md#单批重复摆放)共 190 组，主指标工作台一次提交 5,000 件从 19.1747 降至 13.1982、12.7388 ms，末次 3.481% 后换项。HTTP 最快值仍高于首版。31 项原生建模测试、10 项工作区测试、桌面 133 项常规测试通过。另跑真实插件，27 文件 425 项通过，1 项已知预期失败。索引共 2,188 组。
- `9d1f05c1` 提供 `changes_since` 和只读 WASM 命令 `formo.inspect.changes`。[50 组事件查询](../benchmarks/results/reuse/README.md#按版本读取变更)核对 5,001 件文档的分页、重开、超限、引用与失败。34 项原生建模测试、10 项工作区测试、桌面 133 项常规测试通过，真实插件另跑。28 文件 427 项通过、1 项已知预期失败。索引共 2,238 组。
- `0f8483d2` 将工作台菜单对建模批次的回放接入统一事件。`69c3478a`、`3e180ad8`、`960e05b7` 分别共享变更清单、按弱引用复用反向记录、跳过对空选择的遍历。[完整撤销再重做 5,000 件](../benchmarks/results/reuse/README.md#整批撤销和重做)从 0.9282 降至 0.3192 ms，末轮 11.652% 后换项，索引累计 2,298 组。工作台文档回调失败仍返回 `document`，无可用历史返回 `history`。首测有两项错误码不符，修正后 28 个 Python 文件 431 项通过、1 项预期失败。原生建模 34 项、历史 3 项、工作区常规 10 项及纯 Rust 严格 Clippy 通过，包含历史满额淘汰和反向 ID 释放。6 份规范文件、6 次重开与 21 项工作台对照一致。桌面常规 133 项通过、23 项忽略，另测真实 WASM 注册、授权与桌面联动通过。
- `6a122f06` 支持[按摆放原点定位、分页和编辑](formo-api.md#按世界坐标查找构件)。同名、同点多件需要先消除歧义。原生文件重开后可继续按原 ID 编辑，只读 WASM 与直接检查结果一致。`557edca5`、`7fd5dbe8` 在一次配方中复用源字段、避免无关扩展读取。[工作台定位、移动预览、复查](../benchmarks/results/reuse/README.md#按摆放原点选择)从 13.0450 到 5.1300 再到 3.9252 ms。矩阵判断试验 4.0102，撤回后按 0% 换项。索引累计 2,406 组。原生建模、历史和原点选择共 39 项，工作区常规 10 项及纯 Rust 严格 Clippy 通过。桌面常规 133 项通过、23 项忽略，真实插件另测通过。29 个 Python 测试文件 442 项通过、1 项预期失败。6 份文件、6 次重开和 21 项工作台对照一致。
- `d06a7ee5` 支持[整批编辑构件](formo-api.md#编辑一组构件)，按 ID 清单或预计匹配数量执行一次事务。`3c1fd53e`、`a6e9f3e9`、`e7ece023` 索引待写对象、去除冗余传输并共用读取字段。[5,000 件工作台平移](../benchmarks/results/reuse/README.md#一步编辑多个摆放)从 75.3713 降至 42.5456、34.0534、33.3533 ms，末轮 2.056% 后换项，同层 500 件及混合编辑末轮变慢。索引累计 2,542 组。原生建模及专项共 45 项、工作区常规 10 项、纯 Rust 严格 Clippy 和桌面 133 项通过。桌面 23 项忽略中另测实际插件。注册测试初测遗留旧数量断言，`2d3ad78b` 修正受限入口对照，重跑注册和桌面联动通过。30 个 Python 测试文件 446 项通过、1 项预期失败。6 份规范文件、6 次重开、21 项工作台对照一致。
- `db6e91b9` 接入[工作台普通图层的新增、激活与撤销重做](formo-api.md#给构件分层)。专项 159 项通过。[三种场景 18 组计时](../benchmarks/results/reuse/README.md#工作台图层菜单)核对同一菜单和新事件，索引共 2,560 组。1,026 层时激活从 0.2163 降至 0.1594 ms，5,000 条散边时从 0.0831 增至 0.1364 ms。保留可续读事件的功能，转做对象菜单。
- `2233245a` 支持[菜单改名与给组分层](formo-api.md#工作台对象菜单)。6 项通过改写 Python 命令内部实现检查旧历史行为的用例，改为直接构造原命令并保留断言。另按正式菜单核对无几何访问、权限、回滚、事件、文件及原对象。`e213d7ea`、`689f218a` 复用资源查询与已授权的组字段。[1,000 件改层](../benchmarks/results/reuse/README.md#工作台对象菜单)从 3.5158 到 2.3254、2.2339 ms，仍比无事件版本多 0.6048 ms。1,000 件改名从 2.5179 到 1.9015、1.7804 ms。末轮分别为 3.935% 和 6.369%，均已换项。共 2,596 组计时。原生 45 项、工作区常规 10 项、纯 Rust 严格 Clippy、6 份规范文件和 6 次重开、21 项工作台对照通过。Rust 桌面常规 133 项通过、23 项忽略，真实插件另测通过。40 个 Python 文件 544 项通过、1 项预期失败。
- `5c6f695d` 支持[插件公开文档记录](formo-api.md#随文档保存插件数据)和[楼层表插件](formo-plugin-api.md#保存楼层表和楼板)。正式入口共享记录权限、版本、预览、整批回滚与历史，CLI 和工作台能读回同一张表。`a95fa1e7`、`838d857e` 复用不可变快照，[工作台大记录写后读](../benchmarks/results/reuse/README.md#插件文档记录)由 0.8067 降至 0.4975、0.4533 ms，末次 8.884% 后换项。绑定 MCP 同项由 3.3102 增至 3.5362 ms。累计 2,674 组。原生 50 项、工作区常规 11 项、纯 Rust 严格 Clippy、6 份规范文件与 6 次重开、21 项工作台对照通过。桌面常规 133 项通过、24 项忽略，另测真实 WASM 注册、权限及桌面联动。43 个 Python 文件 570 项通过、1 项预期失败。
- `78274670` 接入[按世界包围盒查找和编辑构件](formo-api.md#按世界包围盒选择)。先用普通对象页验证，再由 `28927081` 复用摆放字段、`8fa69623` 减少判断圆柱来源时的集合分配。[工作台定位、移动预览和复查](../benchmarks/results/reuse/README.md#按世界包围盒查找构件)从 32.4006 到 6.2954、5.7978 ms，末轮 7.904% 后换项。绑定 MCP 同项从 34.8653 到 8.4816 ms。累计 2,776 组。原生 53 项、工作区常规 11 项及纯 Rust 严格 Clippy 通过。首轮检查提示枚举大小差距，已缩小可选条件的常驻空间。首轮脚本比较元组和列表不一致，改按完整 JSON 核对。6 份规范文件、6 次重开与 21 项工作台对照通过，常规桌面 133 项通过、24 项忽略，真实插件另测。43 个 Python 文件 579 项通过、1 项预期失败。
- `d828b026` 支持[镜像摆放](formo-api.md#镜像摆放)。原生 CLI 与 Rust 插件镜像 500 根柱保存的 FM 逐字节一致，工作台对照全部 5,001 个变换、材质与共享引用。已验证八种朝向、两孔楼板、窗洞、769 段圆柱及失败整批回滚。反射后 AP214 复算 9.25 m³ 的体积差约 5×10⁻¹⁵ m³，单独按双精度误差核对。`c61242ba` 减少未改变的属性传输，[工作台提交 5,000 件镜像](../benchmarks/results/reuse/README.md#镜像摆放)由 32.7406 到 31.8564 ms，末轮 2.701% 后换项。含 2,844 组计时。原生 57 项、工作区常规 11 项、纯 Rust 严格 Clippy、6 份规范文件和 6 次重开、21 项工作台对照通过。常规桌面 133 项通过、24 项忽略，真实插件另测。44 个 Python 文件 598 项通过、1 项预期失败。
- `8eb3a704` 支持[用原生 Rust 打开工作台保存的格式 1 文件](formo-api.md#用原生-rust-打开工作台文件)，保留共享实例、曲线编号、单位、标注设置和默认相机。`3974f8ef` 复用输入字符串。[5,001 件阵列文件读取并查询](../benchmarks/results/reuse/README.md#原生打开工作台文件)由 27.5442 到 23.8548 ms，末次节省 13.394% 后换项。峰值工作集从 23,916,544 到 30,384,128 字节。索引累计 2,892 组。内核 60 项、工作区常规 11 项、纯 Rust 严格 Clippy、6 份规范文件和 6 次重开、21 项宿主对照通过。桌面 133 项通过、24 项忽略，真实插件另测通过。46 个 Python 测试文件 621 项通过、1 项预期失败。
- `8fdd0086` 让桌面菜单、CLI、MCP 和 Rust 插件通过[统一图层事务](formo-api.md#保护图层和批量复核)切换可见性和锁定。`3d6e46d1` 分离组本身与所在图层的锁定信息，`088ef85f` 只传筛选所需的三列。5,001 件[图层保护和批内筛选](../benchmarks/results/reuse/README.md#图层保护和批内筛选)从 3.5155 降至 1.8035、1.4875 ms。末轮扩大传输批次为 1.5165 ms，撤回并按 0% 停止。桌面测试直接调用 `formo.levels.lock_layers` 核对事件和状态。50 个文件回归有 686 项通过、1 项预期失败。
- `ec8d932d` 接入[工作台菜单与 Rust 材质事务](formo-api.md#改变全模型的同名材质)和 `formo.example.recolor`。`2390b277` 让 20 色共用一次引用遍历，`2b387b70` 让没有用料的网格保持延迟加载。[5,000 个实例的完整批次](../benchmarks/results/reuse/README.md#批量更新材质)从 20.7020 降至 7.9867、7.5172 ms，末次 5.879% 后换项。62 个文件回归有 806 项通过、1 项预期失败。材质改名、带纹理编辑及改变透明度仍由工作台处理。
- `1224023a` 固定含 1、20、1,000 色的 5,001 件工作台模型。`fcf66f32` 让原生文档、文件校验、分页和历史[共用有序材质表](rust-open-source-reuse.md#已有与优先审计组)。[千色编码](../benchmarks/results/reuse/README.md#大材质表的原生文件读写)从 5.8220 降到 2.9122 ms，随后 3.6646 ms 的通道表试验已撤回。末轮计 0%，停止该项优化。
- `868d0682`、`51a41d81` 将工作台顶层整组上色接入统一 `edit_objects`，复用同层状态并逐件检查对象、父组锁定。混选面、边或在子组内编辑仍走原有命令。1,000 件带事件从 6.7132 到 5.9127 ms，末轮 11.924% 换项。旧菜单为 6.2569 ms，2 件从旧菜单 0.0896 到新版 0.1635 ms。[整组上色](../benchmarks/results/reuse/README.md#工作台选择整组上色)新增 81 个样本。62 个文件 814 项通过、1 项预期失败，另验桌面插件、文件重开和宿主。
- `be518fce`、`8c7f5d9d` 把 [多构件预览](formo-api.md#多构件预览) 接入工作台、CLI、MCP 及只读检查插件。支持 1 至 64 件和七种视角，按输入或筛选顺序返回 ID。64 根柱的工作台轴测从 7.4107 到 7.0713 ms，末轮 4.580% 换项。绑定 MCP 从 8.0514 到 8.5446 ms。[新增 432 个完整样本](../benchmarks/results/reuse/README.md#多构件预览)。63 个文件 820 项通过、1 项预期失败。Rust 工作台 133 项通过、24 项忽略，另测真实插件、PNG 解码和工作台的增量事件。
- `49e7ea80`、`ff323337` 将[工作台的摆放移动](formo-api.md#工作台对象菜单)接入 `edit_objects`。一次传入授权的实例、图层、原型和变换。含开洞联动、编辑子组、混合几何和不支持的摆放保留原命令。1,000 件从旧菜单 9.5631 到统一事务 7.4576 再到 7.1413 ms，末轮 4.241% 换项。2 件从旧菜单 0.1751 到新版 0.2450 ms。[新增 81 个样本](../benchmarks/results/reuse/README.md#工作台移动共享实例)。72 个文件 994 项通过、1 项预期失败，另验桌面插件、文件重开和宿主。
- `64c3a898` 将[有序边界和孔环追踪](../rust/formo_core/src/contours.rs)接入 `formo_core`。保留原始角点、同面积环序和不规则面。隔离验证 3,303 条，正式绑定直接对照 1,600 次。109 个测试文件 1,407 通过、1 项预期失败。高分段布尔命令 52.6928 → 50.7298 ms，末次节省 3.725% 后换项。12 个成功场景的完整命令一半提速，另一半退化，[原始样本及失败路径](../benchmarks/results/reuse/README.md#布尔后的有序轮廓恢复)分别列出。
- `6c1b6128` 至 `edc74e27` 增加 [check_clearances](formo-api.md#批量净距检查) 和只读 `formo.inspect.clearances`。保留 Sculta 单对判断，复用相同原型的投影、相对位置与筛选结果。64 件构件、2,016 对、112 对命中，工作台首屏 2.2789 → 0.3886 ms，末次节省 2.386% 后换项。五入口、真实插件、页序、无副作用和回滚见[1,620 个原始样本及调用记录](../benchmarks/results/reuse/README.md#批量净距检查)。 77 个测试文件 1,078 通过、1 项预期失败，桌面 133 通过、24 忽略，真实桌面插件另验。原生内核和工作区严格 Clippy 均通过。
- `0a9a3a81` 工作台[竖轴直角旋转](../benchmarks/results/reuse/README.md#工作台整组旋转)在正反矩阵与原工具一致时接入统一事务。1,000 件旋转从原工具 12.9828 ms 到 7.7167 ms，另测直接传矩阵 11.5200 ms 已撤回，末轮记零。保留 2 件小选区变慢和精度限制。发布版回归 85 个文件 1,198 项通过、1 项因 OpenGL 跳过、1 项预期失败，桌面另 6 项通过。
- `db525a95`、`c298d198`、`dc08222c` 已交付[纯线组、折线与轴网](../benchmarks/results/reuse/README.md#自由边和轴网)。自由边与轮廓共用焊点规则，原生、工作台和插件按同一索引和文件顺序验收。三版 594 个样本，工作台 256 条轴线从 0.6267 降至 0.5124 ms，末次 2.918% 后停止，HTTP 和绑定链路波动另列。发布回归 86 个文件 1,223 项通过、1 项因 OpenGL 跳过、1 项预期失败，桌面另 6 项通过。
- `5d44e0f0`、`339d4c3f`、`8fb9bf22` 已交付[分页读取有向边](../benchmarks/results/reuse/README.md#按页读取有向边)，包含端点与编号、相邻面数和显示属性。三版共 783 个样本，工作台镜像圆柱末页 0.2599 → 0.2142 → 0.1998 ms，末轮 6.723% 后转项。小盒和 HTTP 多页调用较慢。发布回归 87 个文件 1,236 项通过、1 项因 OpenGL 跳过、1 项预期失败，桌面另 6 项通过。
- `cf875668` [线框成面](formo-api.md#线框成面)和插件的 `fill_first` 可保留方向、孔和用户分段。96 种乱序边、发布中断回滚、两种宿主保存重开通过。[594 次对照](../benchmarks/results/reuse/README.md#既有线框成面和拉伸)中工作台 32 组最快 2.1931 ms，索引候选 2.3672 ms，保留首版。88 个文件 1,257 项通过，OpenGL 上下文缺失跳过 1 项，预期失败 1 项。另有 6 项桌面检查通过。
- `ca1cdcec` 加入[插件资源库与 `.iglib` 交换](formo-api.md#插件资源库与资源包)，与几何和公开记录共享一个事务，跨插件只检查。`dd151947` 首次安装复用依赖图。[558 次对照](../benchmarks/results/reuse/README.md#资源包与文档库)中工作台 96 项安装由 0.7686 到 0.7660 ms，末次收益 0.338% 后转项。32 组随机依赖、128 层引用、冲突和中断恢复通过。91 个测试文件 1,288 项通过、1 项 OpenGL 跳过、1 项预期失败。另有 6 项桌面检查通过。
- `55111a8e` 至 `39deee5e` 已接通[批量射线拾取](formo-api.md#用射线拾取面)。Sculta 负责候选遍历，FORMO 保留源面、孔环和实例顺序。[1,188 次实测](../benchmarks/results/reuse/README.md#批量射线拾取)中工作台 256 条射线从 2.4492 降至 0.7895 ms，末轮节省 4.696% 后转项。共享小立方体阵列仍比首版慢。
- `476313f9`、`3ef1ec1e` 已支持[三轴摆放](formo-api.md#绕三条坐标轴旋转)，48 种正交方向、2,304 种方向切换、轴向镜像和世界支点。5,000 件工作台事务节省 6.538% 后转项，绑定 MCP 较慢。[612 次命令与 234 次独立 STEP 读回](../benchmarks/results/reuse/README.md#三维直角摆放)均通过。
- `d3880da5` 为可精确复现的 X、Y 轴直角旋转接入同一事务，已有菜单和配方共用方向与支点校验。保留原工具单精度往返条件，1,152 组正向、逆向和重放结果一致。[完整耗时](../benchmarks/results/reuse/README.md#工作台绕-x-和-y-轴旋转)中 1,000 件较快，2 件较慢。
- `89c9ce63`、`7bfaa444` 为原生 MCP 接入按版本保存新文件，建模授权与文件写出分开。CLI 与 MCP 共用流式编码和同目录禁止覆盖的写出路径。5,001 件完整保存从 5.4829 降到 4.6327 ms，扩大缓冲后反而变慢，保留 128 KiB。超限拒绝时进程峰值从 621.13 降到 83.38 MB。[复测与限制](../benchmarks/results/reuse/README.md#无界面-mcp-保存)
- `160a7be6`、`2a5c67f6`、`9467a4c1`、`dbae2812` 串起[已有独立构件改高](formo-api.md#改变已有构件的高度)和插件批量改高。复用规则体的分析投影、已核实的邻接与同批圆柱参照。[四版实测](../benchmarks/results/reuse/README.md#已有构件改高)共 1,692 次。8 根 768 段圆柱改高并检查，工作台直连 16.1231 → 5.8790 → 4.5208 → 4.1477 ms。末轮 8.253% 后转项。101 个文件共 1,464 项通过、1 项缺 OpenGL 跳过、1 项预期失败。桌面插件另 6 项通过。
- `424237b3`、`92639a3a`、`3882fb78` 实现[世界坐标捕捉](formo-api.md#捕捉原始边和顶点)和 `formo.inspect.snap`，复用布尔边的投影和 Sculta BVH4。4,096 个探针结果对照公开原边穷举。三版[1,080 次完整请求](../benchmarks/results/reuse/README.md#捕捉原始边和顶点)，工作台一次捕捉 256 点从 4.1120 到 0.5792、0.5256 ms，末轮 9.254% 后转项。桌面插件 6 项通过。另测 102 个文件，1,481 项通过、1 项缺 OpenGL 跳过、1 项预期失败。
- `5a25a4e8`、`7046497f`、`de12416c` [工作台与绑定 MCP 的模型信息](../benchmarks/results/reuse/README.md#工作台与绑定-mcp-的模型信息)复用实例几何、继承材质与有序面积归并。108 份完整报告和 CSV 与旧版一致。101 个共享圆柱在工作台用时 127.4357 → 1.1647 ms，末轮节省 8.41% 后停止，单楼板增加 0.0603 ms。正式扩展安装后 108 个文件 1520 通过、1 跳过、1 预期失败，另有 6 项桌面验证通过。
- `ede1a5c7`、`f69f5b25` [汇总选中构件](../benchmarks/results/reuse/README.md#汇总选中构件)接入 `summarize_objects` 和只读 `formo.inspect.totals`。5,000 根共享圆柱工作台直连 12.4631 → 11.2523 ms，首轮节省 9.715% 后停止。630 次完整结果与拒绝摘要一致。正式安装核对、6 份 FM、21 项宿主和 6 项桌面验证通过。109 个文件 1529 通过、1 跳过、1 预期失败。
- `18318cef`、`65e52863` [整份组件定义改高](../benchmarks/results/reuse/README.md#整份组件定义改高)保留稳定引用、孔、分段、拆分顺序及单次撤销。5,001 件直连 26.2177 → 22.9523 ms，首轮节省 12.455% 后停止。468 次提交或预期拒绝均过对照。110 个文件 1556 通过、1 跳过、1 预期失败，另有 6 项桌面验证通过。
- `7a4630ec`、`47ab290d`、`e83b153e`、`e36a991e` [对象的隐藏和锁定](../benchmarks/results/reuse/README.md#对象的隐藏和锁定)按摆放独立存储，兼顾图层保护和批内查询。工作台锁定 5,000 件从 24.6249 到 5.4051 ms，末次 13.730% 后转项。1,440 次对照包含两种 MCP 插件入口和整批拒绝。
- `078ab577`、`fae1b71e` [工作台菜单隐藏和锁定](../benchmarks/results/reuse/README.md#工作台菜单隐藏和锁定)共用 Rust 事务。含散边模型的整网格快照次数每次从 1 降为 0。128 种权限组合一致，1,000 件隐藏末轮 8.043% 后转项。`816054f8` 修复了 Windows 测试管道阻塞。内核 87 项、工作区 12 项、6 份文件重开和 21 项宿主检查通过，桌面插件测试复跑两轮各 6 项通过。工作台与 Python 宿主 113 个文件中 1,624 项通过、1 项缺少 OpenGL 跳过、1 项预期失败、1 条警告。
- 已支持[工作台嵌套组的原生读写、逐层查询和坐标合成](formo-api.md#读取嵌套组和世界坐标)，含空容器、共享网格、16 位组 ID 和只读 WASM。两版[684 次完整观测](../benchmarks/results/reuse/README.md#按层读取嵌套摆放)的字段与工作台逐项核对，直读一层 100 件从 0.3673 降到 0.3220 ms，末次节省 12.333% 后转项。正式扩展 `1f5b7d78` 已核对安装，Rust 内核 90 项、接口与插件 12 项、真实宿主 21 项和 6 个原生文件通过。桌面插件 6 项通过，114 个文件回归 1,629 项通过，另有 1 项 OpenGL 跳过、1 项预期失败与 1 条警告。
- [顶层和嵌套组件共用定义](formo-api.md#顶层和嵌套组件共用定义)已通过同源引用、按件分离、改高保护、撤销重做与整份文件比较。旧版拒绝的四个工作台文件可原生读写。[360 次完整观测](../benchmarks/results/reuse/README.md#跨层共享组件的文件读写)中，500 份独立定义的保存从 3.1067 降到 3.0211 ms，末次节省 2.755% 后转项。已安装 `40358318` 的扩展并核对，115 文件回归 1,639 项通过，另有 1 项 OpenGL 跳过、1 项预期失败和 1 条警告，桌面插件 6 项通过。
- `ed2e4df3`、`5a460ec4`、`75450d8c` 贯通[嵌套组量测及整栋变换](formo-api.md#量测和移动整栋)。[1,107 次记录](../benchmarks/results/reuse/README.md#嵌套组的量测与变换)核对五入口的整栋范围、局部与世界坐标及撤销重做。工作台旋转 5,000 件从 5.4370 降至 3.2890、2.9568 毫秒，末次节省 10.100% 后转项。六件小组从 0.2743 增至 0.3107 毫秒。项目扩展已核对，原生建模 93 项通过，桌面工作台 133 项通过、24 项忽略，其中插件另以真实 WASM 验证。115 个 Python 测试文件 1,651 项通过，缺少 OpenGL 上下文跳过 1 项，另有 1 项预期失败、1 条警告。
- `1dbdbd48`、`c705cc44`、`355b2030` 支持[从现有组件创建嵌套组](formo-api.md#从组件创建嵌套组)和 [Rust 楼层插件](formo-plugin-api.md#按标高生成整栋)。[五入口与插件 513 次记录](../benchmarks/results/reuse/README.md#创建嵌套组)核对 50 层、5,000 根柱的共享几何、局部和世界坐标、冲突后重做。工作台整批从 16.9397 降至 13.0090、12.3309 毫秒，末次节省 5.213% 后换项。原生建模 97 项通过，工作台 133 项通过、24 项忽略，另跑真实 WASM、桌面端 6 项及宿主回读。116 个 Python 测试文件 1,671 项通过，1 项因缺少 OpenGL 上下文跳过，另有 1 项预期失败和 1 条警告。
- `4f11c0b8` 至 `126a709c` [按路径检查楼层和子件](../benchmarks/results/reuse/README.md#按路径检查楼层和子件)支持已提交的楼层与叶件、世界摆放、拓扑、原始边、射线、捕捉、汇总、净距、预览和 STEP。工作台同批读取 32 根柱子 1.4590 → 0.6967 → 0.5738 → 0.5493 ms，末轮 4.270% 停止。1,368 个有效整次核对结果一致，342 个重复版本样本单列。已安装扩展并通过 99 项核心、12 项工作区、两套严格静态检查、6 份文件及 21 项宿主对照。桌面 133 项通过、24 项忽略，另以真实插件验证。117 个文件 1,686 通过、1 项缺 OpenGL 上下文跳过、1 预期失败、1 警告。
- `da781e41` 至 `157d9bfb` [汇总整栋或单层](../benchmarks/results/reuse/README.md#汇总整栋或单层)已贯通五入口和只读 WASM 命令。5,000 根柱子工作台同进程 6.2207 → 5.2412 → 4.9198 ms，末轮 6.132% 停止。702 次核对通过，安装版通过 101 项原生内核、12 项工作区、严格静态检查、6 份文件、21 项宿主对照和真实插件。118 个文件 1,702 项通过，另有 1 项缺 OpenGL 上下文跳过、1 项预期失败和 1 条警告。
- [整栋工作台变换](../benchmarks/results/reuse/README.md#工作台移动与旋转整栋)已与配方共用事务。混选楼栋和顶层叶件时只记录根 ID，子件身份与局部矩阵保持。主场景 3.0512 → 2.6341 毫秒，末次节省 13.670% 后停止。
- [按需获取单个操作和插件定义](formo-api.md#按需查询操作与插件参数)已接入原生 CLI 和两种 MCP 会话。三个插件的完整目录 118,560 字节，精简目录及两项定义合计 31,321 字节。[三次往返](../benchmarks/results/reuse/README.md#按需查询操作与插件参数)保留 0.4097 毫秒版，末轮变慢已回退。
- [整栋与单层图片预览](formo-api.md#预览整栋或单层)共用 Sculta CPU 渲染和当前组装件遍历。5,000 件[汇总再预览](../benchmarks/results/reuse/README.md#整栋与楼层的图片预览)从 47.0916 降至 41.6887 毫秒，末次 11.473%，转到后续功能。
- 后续按[最新路线图](workbench-rust-migration.md)执行。下文为各阶段当时的对照和安装版本，不用于指定当前依赖或停止规则。


- `bfec1fd1` 至 `103bd619` 已让 Rust 插件读回局部真实几何、返回自定义诊断、提交成面修复，并让交互墙体工具和无界面命令共用参数与建模步骤。参见[查询传输](../benchmarks/results/reuse/sdk-transfer-3/README.md)与[输入回放](../benchmarks/results/reuse/sdk-tool-1/README.md)。末轮分别节省 9.303% 和 6.943%，均已换项。
- `455f3cfa` 对齐架构、入口和长期规则。`6f746db8` 加入[显式网格构建](formo-api.md#显式批量构建)。覆盖三面共边、孤边、倾斜面、孔洞、分割边、组件分离、失败回滚和双向 FM 往返。定向 252 项通过。145 文件回归通过 2,093 项、跳过 5 项、预期失败 1 项。外部 veraPDF、IngePresupuestos 和 OpenGL 环境未覆盖。

- `20ffc09a` 把 [WASM 协议升级到 v2](formo-plugin-api.md#协议版本与执行类型)，建模请求仍为 v1。5 个模块共 29 条普通配方、2 条查询扩展和 1 个交互工具。普通命令、插件诊断及交互的 205 项定向回归通过。真实燃料耗尽与输入长度拒绝分别返回 `plugin_budget` 和 `limit`。[五插件首个预览](../benchmarks/results/reuse/sdk-protocol-2/README.md)增加 2.0809 ms，记录成本后换项。

## 早期工作台性能与修复记录

阶段代码 `e0a1b813` 复用[多层共享组件的绘图和选择范围](../benchmarks/results/formo-core-snapshots/floors.md)。5,000 个摆放对象首次打开从 177.1082 降至 76.5174 毫秒，节省 56.80%。初始回复、隐藏一层、撤销和重做合计节省 66.69%。混合旋转、镜像与独立材质的对照慢 7.21%。扩展指纹为 `ec168df3b01e0d7a`。

`e67e2a2a` 对[保存视图和组件预览](../benchmarks/results/formo-core-snapshots/views.md)复用内核几何编码器。128 个共享放置的完整 GET 从 38.4027 降至 31.4441 毫秒，节省 18.12%。重开方格的视图回复节省 46.13%。单个放置多用 0.0477 毫秒，小组件多用 0.0145 毫秒。扩展指纹为 `40a7140aa35b0fde`。

`897a6439` 让[批量选区只按不同图层向内核核对权限](../benchmarks/results/formo-core-snapshots/targets.md)。在 96 × 96 方格上选择半区时，13,872 次逐对象查找缩为一批一行。首次权限检查、删除提交和含撤销重做的整次请求分别节省 68.06%、19.32% 和 3.49%。稀疏选区多用 0.066 毫秒。扩展指纹仍为 `b54b3009181d6fa6`。

[空外环查询实验](../benchmarks/results/formo-core-snapshots/freepoints.md)省去 9,264 次无结果的查找，但半区删除提交慢 3.10%。保留 `897a6439`，本轮计零收益。

`ea3ecd98` 让 [IGZ 延迟网格直接使用 32 位边和角点索引](../benchmarks/results/formo-core-snapshots/planindices.md)，扩展指纹为 `b54b3009181d6fa6`。一万个小对象省去两万个临时数组，打开到首份回复节省 1.79%。八组二进制网格的索引和完整打开分别节省 17.83% 和 4.32%。800 个使用 64 位索引的小对象完整打开慢 2.61 毫秒。

`7207b2db` 单独修正了[独立高分段圆柱在拼接时丢失侧壁及平滑标记](../benchmarks/results/formo-core-snapshots/cylinder.md)，扩展指纹为 `8d4daeaac6153390`。768 段在 12 次进程重启验证中均保留 770 个面和 2,304 条边，支持后续拉长、缩短、撤销、重做和重开。修复前后几何不同的用例不计提速。

`ceca4517` 在 [绘制和开洞时由 Rust 建立范围索引](../benchmarks/results/formo-core-snapshots/planbounds.md)，扩展指纹为 `c25f883c818fa0d5`。64 × 64 建索引并查询节省 41.83%，一个洞和六个洞的完整会话分别节省 5.53% 和 5.75%。最小开洞场景的提交慢 0.3881 毫秒。

`14933b8f` 让 [推拉前的轮廓细分](../benchmarks/results/formo-core-snapshots/rimpoints.md)复用 `formo_core` 的空间索引，扩展指纹为 `129488f2df4a4dc4`。512 段圆首次推拉节省 8.59%，推拉和撤销连做八次节省 10.23%。64 段圆首次推拉慢 1.94 毫秒，连续编辑节省 2.13%。原版也会复现的 768 段圆柱丢面已从性能统计中排除，见后续[单独修复](../benchmarks/results/formo-core-snapshots/cylinder.md)。

`e2e9ca0e` 在 [formo_core 内串联平面拆边与闭环](../benchmarks/results/formo-core-snapshots/arrangement.md)，扩展指纹为 `d7cc412e09eb83c9`。对起点和采用版各取 24 次中的最快完整样本，64 × 64 求面节省 4.21%，同规模画线、撤销和重做含回复节省 4.19%。第二轮附加角度缓存未采用。

`64b5fd49` 让[活动面的范围](../benchmarks/results/formo-core-snapshots/bounds.md)复用原生三角化输入，扩展指纹为 `3eda25e8009d814e`。四个触发场景的最快完整耗时降低 3.38% 至 7.98%。15 × 15 未触发，最快值慢 1.26%。

`5e3ff490` 让 `formo_core` 直接装配[活动边](../benchmarks/results/formo-core-snapshots/wire.md)，扩展指纹为 `84194b210b8c8ee9`。同一批 12 组完整请求的最快耗时从 1,089.58 降至 970.40 毫秒，节省 10.94%。

以下调用审计以 `2b90a90e` 为起点，必需扩展 `formo_core` 的指纹为 `2988fb7fe53e6eb5`。本阶段新增 33 个公开函数或类，专项测试已逐一观测到实际调用。62 个功能组中，54 组已有部分计算进入 Rust，4 组主要职责仍在 Python，4 组保留宿主适配。按完整职责统计，尚无一组脱离工作台的文档或服务层独立运行。

[后续优先级](../benchmarks/results/formo-core-snapshots/features.tsv)按剩余收益与实施风险排序。首项已复用同一回复的端点、选择身份、编码缓存和外环坐标。角点再复用的额外实验在材质场景略慢，保留前一版。局部绘制已经减少邻接表的重复传递。接下来是删除、推拉和变换，需要同时保证编辑身份、材质、历史和失败恢复。[原始帧核对](../benchmarks/results/formo-core-snapshots/coverage.md#没有输出指纹的输入如何核对)单列了三角划分与选择顺序的差异。

## 迁移的边界

早期的[工作台服务](../scripts/formo_workbench.py)持有文档、对象及其身份、编辑上下文和历史栈。当前 Python 宿主继续依赖已编译的 `formo_core`，原生宿主直接链接同一内核。按[最新计划](workbench-rust-migration.md)逐步迁移文档和事务。保留正式模型语义、文件数据和实际依赖。Python 插件接口和非正式动态覆盖不再列为兼容目标。客户端视觉设计、旧 Qt 界面、协议传输和显卡绘制不在早期计时内。

本页接续首轮的 `E145k`。首轮固定的统计包括 144 条文档命令、68 个会话动作与 62 个功能组。原始表格的“部分”表示组内已有原生计算，“尚未”表示该组主要职责仍归宿主。以完整功能组、单一算法、客户端三个不同尺度核对，避免把调用了一次 Rust 的功能误算成整项迁移完成。

## 已执行的迁移顺序和依据

| 顺序 | 用户操作和实际路径 | 收益与实施风险 | 进展与依据 |
|---|---|---|---|
| P0 | 故障恢复、活动层、材质与删除后的撤销重做 | 数据正确性优先，风险高 | [四项独立修复](workbench-rust-migration.md#四项独立修复)已落地。另复核 [11 个慢输入、组件边图层和离屏退出](../benchmarks/results/formo-core-snapshots/recovery.md)，独立修复 [IFC 大文档审核指纹](../benchmarks/results/formo-core-snapshots/fingerprint-fix.md) |
| P1 | 打开工程、读模型、进组、画线与撤销 | 高频大场景收益高，风险中 | [工作台只读几何](../benchmarks/results/formo-core-snapshots/snapshots.md)直接复用有序坐标和拓扑，安全条件不成立时按实际文档读取 |
| P1 | 保存 IGZ 工程、去重 IFC 属性和顶点 | 大型二进制工程收益高，格式与插件兼容风险中高 | [保存与重开](../benchmarks/results/formo-core-snapshots/storage.md)复用首次出现的属性和顶点索引。两轮边信息试验在常见输入上变慢，保留 S211a |
| P2 | 剖切、矢量图、图层及填充 | 大量可见或被裁掉的摆放收益高，次序风险中高 | [剖切](../benchmarks/results/formo-core-snapshots/sections.md)、[矢量收集](../benchmarks/results/formo-core-snapshots/vectors.md)、[可编辑网格](../benchmarks/results/formo-core-snapshots/editable.md)、[排线](../benchmarks/results/formo-core-snapshots/vector-cuts.md)和 [DXF 文件输出](../benchmarks/results/formo-core-snapshots/dxf-output.md)使用相同的建模内核 |
| P3 | 文件导出 | 大模型收益高，风险取决于变换、焊点和材质 | [STL 摆放与文件回读](../benchmarks/results/formo-core-snapshots/stl.md)在导出时省去重建可编辑网格的步骤。[GLB 与 OBJ](../benchmarks/results/formo-core-snapshots/painted.md)复用分块角点和三角形索引，继续合并[纹理投影与 OBJ 索引](../benchmarks/results/formo-core-snapshots/uv.md) |
| P4 | 局部编辑与历史 | 连续编辑收益高，对象身份和回滚风险很高 | [删除事务和外环](../benchmarks/results/formo-core-snapshots/erase.md)沿用文档的唯一提交入口。[平面修复](../benchmarks/results/formo-core-snapshots/flat.md)复用同次编辑的法线，分别核对命令时间与含快照的时间。[连续编辑回复](../benchmarks/results/formo-core-snapshots/edit-replies.md)复用可见性和投影结果，列出小场景退化 |
| P5 | IFC 交付与审核 | 高密度房间和重复实体收益高，误报或漏报风险高 | [空间配对和重复判断](../benchmarks/results/formo-core-snapshots/ifc-checks.md)保留实体求交、报告顺序和自定义数值行为。[交付快照](../benchmarks/results/formo-core-snapshots/delivery.md)复用一次测量，[审核指纹](../benchmarks/results/formo-core-snapshots/review.md)保留原有附件校验 |
| P6 | 批量改名、相机计划、轻量设置和宿主服务 | 批量条件下有收益，单字段通常很低 | [批量改名](../benchmarks/results/formo-core-snapshots/rename.md)复用图层权限，跳过无关的几何快照。[相机计划](../benchmarks/results/formo-core-snapshots/camera.md)批量插值，保留实时静帧的原有时钟 |

## 最快有效整次耗时

自保存阶段复验起，同一输入、版本、预热与重复次数下取最快的一次完整操作。慢样本留档，不做平均。多步操作先按单次执行汇总，再取最短时间。调用追踪及编译与正式计时分开。

[保存 IGZ 的 14 组对照](../benchmarks/results/formo-core-snapshots/storage-fast.tsv)中，E209a → S211a 的 1,296 个房间从 27.8776 降到 15.3946 毫秒，2,916 个房间从 57.4896 降到 29.4447 毫秒，分别节省 44.78% 和 48.78%。仍走 JSON 的 576 个房间慢 0.26%。[后两轮试验](../benchmarks/results/formo-core-snapshots/storage-final.tsv)在密集层和曲线上节省约 11%，普通房间和稀疏输入都变慢。两轮均未采用，计入的节省为 0%。

[79 组阶段最快值](../benchmarks/results/formo-core-snapshots/stage-fast.tsv)和[61 个两轮窗口](../benchmarks/results/formo-core-snapshots/windows-fast.tsv)已从原始记录复算。5 个历史窗口按最快值计算会落在 8% 的另一侧。下方保留原始阶段决策的历史口径。

## 早期各阶段的历史中位数

以下各行在同一组机器、release 构建、操作和输入下独立配对。时间均为 P50，单位为毫秒，数据表另列 P95 和内存。各行基线不同，不能跨行相加。进程内请求从读入请求体或命令开始，到工作台产生实际输出为止。七次回复包括进入组、局部编辑、撤销、重做和退出，不包括开档。标有“快照与通用编码”的删除行只计入命令、文档快照与通用 JSON 编码，未经过同步请求处理器。

| 操作 | 对照版本 | 起点 → 末版 | 节省 | 配对数 |
|---|---|---:|---:|---:|
| [十万个独立组的七次回复](../benchmarks/results/formo-core-snapshots/snapshots.md#十万组验收) | L152c → H156d | 24,706 → 10,654 | 56.88% | 8 |
| [十万个共享实例的七次回复](../benchmarks/results/formo-core-snapshots/snapshots.md#十万组验收) | L152c → H156d | 18,379 → 4,922 | 73.22% | 8 |
| [十万个独立组的中部剖切回复](../benchmarks/results/formo-core-snapshots/sections.md#十万组和普通网格的复测) | H156d → C157d | 2,646 → 1,553 | 41.31% | 6 |
| [十万个共享实例的带层矢量收集](../benchmarks/results/formo-core-snapshots/template-control-scale.tsv) | C157d → B173e | 1,455.798 → 278.845 | 80.85% | 6 |
| [一万个共享实例导出 STL](../benchmarks/results/formo-core-snapshots/stl-control.tsv) | F163i → B173e | 239.816 → 15.441 | 93.56% | 10 |
| [一万个延迟组首次导出 STL](../benchmarks/results/formo-core-snapshots/stl.md#首次导出和重复导出) | B173e → T174d | 230.578 → 53.274 | 76.90% | 12 |
| [8 个大网格首次导出 STL](../benchmarks/results/formo-core-snapshots/stl-large-repeat.tsv) | B173e → T174d | 103.939 → 9.226 | 91.12% | 26 |
| [普通网格导出 GLB 18,432 个三角形](../benchmarks/results/formo-core-snapshots/paint-final-steps.tsv) | S177a → M177f | 77.747 → 53.480 | 31.21% | 10 |
| [同规模网格导出 OBJ](../benchmarks/results/formo-core-snapshots/paint-controls.tsv) | S177a → M177f | 79.569 → 61.132 | 23.17% | 14 |
| [贴图网格导出 GLB](../benchmarks/results/formo-core-snapshots/paint-textures.tsv) | S177a → M177f | 22.106 → 22.386 | −1.27% | 24 |
| [56 × 56 单面删除链，含撤销和重做](../benchmarks/results/formo-core-snapshots/erase-guard.tsv) | S177a → E180a | 128.945 → 87.100 | 32.45% | 10 |
| [同一删除链，含快照与通用编码](../benchmarks/results/formo-core-snapshots/erase-guard.tsv) | S177a → E180a | 1,895.797 → 1,855.918 | 2.10% | 10 |
| [36 × 36 平面删除链](../benchmarks/results/formo-core-snapshots/flat-final.tsv) | D181x → D185a | 424.994 → 116.124 | 72.68% | 16 |
| [同一平面删除链，含快照与通用编码](../benchmarks/results/formo-core-snapshots/flat-final.tsv) | D181x → D185a | 1,086.710 → 792.910 | 27.04% | 16 |
| [跨 96 个图层给一万个组改名、撤销和重做](../benchmarks/results/formo-core-snapshots/rename-integrated.tsv) | D185a → R185b | 55.250 → 22.405 | 59.45% | 16 |
| [6,400 面文档有活动层，只改两组，含撤销和重做](../benchmarks/results/formo-core-snapshots/rename-integrated.tsv) | D185a → R185b | 64.037 → 5.652 | 91.17% | 16 |
| [普通 DXF 剖切排线，含文件编码](../benchmarks/results/formo-core-snapshots/dxf-integrated.tsv) | R185b → J189a | 60.309 → 17.975 | 70.19% | 14 |
| [多图层 DXF 剖切排线](../benchmarks/results/formo-core-snapshots/dxf-integrated.tsv) | R185b → J189a | 90.497 → 65.695 | 27.41% | 14 |
| [48 个视图生成 6,920 帧的相机计划](../benchmarks/results/formo-core-snapshots/camera-integrated.tsv) | J189b → P193a | 19.225 → 8.396 | 56.33% | 20 |
| [2,400 次转场实时取样](../benchmarks/results/formo-core-snapshots/camera-integrated.tsv) | J189b → P193a | 3.571 → 3.255 | 8.83% | 20 |
| [6,000 次静帧实时取样，沿用原逻辑](../benchmarks/results/formo-core-snapshots/camera-integrated.tsv) | J189b → P193a | 1.220 → 1.258 | −3.08% | 20 |
| [OBJ 全贴图导出 48 × 48](../benchmarks/results/formo-core-snapshots/uv-joined.tsv) | V195a → U196a | 72.670 → 44.391 | 38.91% | 16 |
| [OBJ 混合材质导出 48 × 48](../benchmarks/results/formo-core-snapshots/uv-joined.tsv) | V195a → U196a | 50.931 → 43.671 | 14.25% | 16 |
| [GLB 全贴图导出 64 × 64](../benchmarks/results/formo-core-snapshots/uv-joined.tsv) | V195a → U196a | 80.545 → 61.279 | 23.92% | 16 |
| [144 个房间的几何检查](../benchmarks/results/formo-core-snapshots/ifc-joined.tsv) | U196a → I198b | 96.404 → 10.429 | 89.18% | 14 |
| [144 个摆放房间，先合入空间与签名检查](../benchmarks/results/formo-core-snapshots/ifc-joined.tsv) | U196a → I198b | 151.517 → 66.316 | 56.23% | 14 |
| [144 个摆放房间，含对象列表和审核指纹的合并复测](../benchmarks/results/formo-core-snapshots/report-scope.tsv) | U196a → D207a | 162.794 → 39.865 | 75.51% | 14 |
| [81 个普通房间，含对象列表和审核指纹](../benchmarks/results/formo-core-snapshots/report-scope.tsv) | U196a → D207a | 60.778 → 14.851 | 75.57% | 14 |
| [676 个房间的审核指纹](../benchmarks/results/formo-core-snapshots/review-joined.tsv) | W201a → F202a | 74.592 → 28.637 | 61.61% | 14 |
| [441 个摆放对象的审核指纹](../benchmarks/results/formo-core-snapshots/review-joined.tsv) | W201a → F202a | 61.503 → 28.658 | 53.40% | 14 |
| [56 × 56 连续八次删除、撤销、重做，含 24 份回复](../benchmarks/results/formo-core-snapshots/edit-scope.tsv) | R185b → E209a | 1,699.042 → 1,142.930 | 32.73% | 16 |
| [9 × 9 同一编辑链](../benchmarks/results/formo-core-snapshots/edit-scope.tsv) | R185b → E209a | 71.326 → 72.610 | −1.80% | 16 |
| [普通剖切排线再测](../benchmarks/results/formo-core-snapshots/editable-hatch-repeat.tsv) | Q162c → B173e | 58.803 → 60.120 | −2.24% | 24 |

这些数据记录对应阶段的取舍。后续若发现插件回调或非标准输入差异，相关旧计时保留为历史记录，再单独复查新版本。设置类命令、第三方服务和客户端耗时未混入各行节省比例。

## 保留哪些证据

- 每项按同一操作、规模、预热和重复次数对照，保留原始样本、失败与排除原因。只用各组最快有效整次耗时。按[现行规则](../AGENTS.md#performance-optimization)，末次有效优化节省低于 15% 就保留最近验收版并换功能。拒绝的候选记零，无效计时重测。正确性修复和复验独立完成。
- 单元迁移先用 rust-anything 记录、逐例对照、检查错误和留出样本，再在实际的 `formo_core` 绑定中对照真实文件、命令或回复。单元桥接用时与用户操作耗时分开记录。
- 阶段清理仅在用户明确确认的具体范围内进行。验证版本可重建、内容摘要一致且不再需要运行后，才移除获批的临时副本。用户文档、开发环境、原始测量和复验所需的源码保留。
