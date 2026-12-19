# 共享组件的增量通知与批量几何特征

[按组件订阅](../../../../docs/formo-api.md#按组件定义追踪变化) · [查询契约](../../../../docs/formo-api.md#批量几何特征) · [公开配方](../../../../examples/model/feature-reports.json) · [测试](../../../../tests/test_formo_model_definitions.py) · [实测脚本](../../../reuse/sdk_definitions.py) · [核验程序](../../../reuse/check_definitions.py) · [整次耗时和样本序号](series.tsv)

## 口径

Windows x64，Core Ultra 9 285K，Rust 1.100.1 GNU release，Python 3.14.3。单客户端，无窗口或图形后端。每组预热一次后测九次完整调用，取最快有效整次。主项为独立原生 MCP 通过公开 Inspector WASM 读取八个共享摆放的特征。进程与文件不重启。请求发出、插件规划、模型执行、回复传输和调用方解码都计入。本表不计建模、首次提取与启动时间。首次提取另测。

构造半径 800 毫米、高 2,500 毫米、768 段的圆柱，沿 X 轴每隔 4 米放置一件。一件和八件各查一次不带印记的特征，另测八件带印记。检查每件圆柱的面数、半径、高度、世界中心、上下两个平面、路径、定义和印记。摘要只归一化随机身份。每个宿主内要求所有版本和直接、插件路径的特征结果摘要完全一致。工作台重读时先将网格移动到首个顶点附近，独立文档直接使用原始局部坐标。两者浮点尾数可能不同，分开核验，不能把不同宿主的摘要混为同一基线。

| 版本 | 公开插件查询八件，毫秒 | 决策 |
|---|---:|---|
| [逐件提取](extract.jsonl) · `c8e4d8fa` | 71.6743 | 复用原始投影，每次仍执行 Sculta 特征提取 |
| [复用同方向特征](reuse.jsonl) · `091bebf3` | 1.0942 | 验证共享网格和朝向后复用局部提取结果。节省 98.4734%，继续 |
| [只保留公开字段](compact.jsonl) · `183ded5a` | 0.9871 | 缓存紧凑局部报告，每件重算世界坐标和路径。节省 9.7880%，采用并停止本项调优 |

复用现有投影的容量限制，每份打开文档最多保留八个大型投影，总量受 65,536 个投影顶点与面角点限制。投影小于 512 个工作单位时不跨请求保留。每次换向清除上一朝向的局部报告。不同网格、暂存编辑和分离后的新几何沿用宿主原有的核验与失效路径。逻辑读取额度仍逐件扣减。

## 首次提取和编辑后失效

[首次读取脚本](../../../reuse/sdk_first_features.py)每次在同一进程中新建一组八件，建模在计时外。`fresh` 从未读过这一组。测 `resized` 时先查原始高度，再从第三件把全部八件改高至 4 米。只计从发出首次读取到收到并解码结果。每次确认八件分别返回 2.5 米或 4 米。保留首次取值的摘要用于和重复读取对照。

| Inspector 的一次完整读取 | 逐件提取，毫秒 | 紧凑缓存，毫秒 |
|---|---:|---:|
| 独立 MCP，新建后首次 | [75.2682](extract-first.jsonl) | [11.4409](compact-first.jsonl) |
| 独立 MCP，改高后首次 | 74.9016 | 11.3079 |
| 绑定工作台，新建后首次 | [74.5712](extract-first-bound.jsonl) | [12.0597](compact-first-bound.jsonl) |
| 绑定工作台，改高后首次 | 74.6855 | 12.1118 |
| 绑定工作台，重复读取 | [71.7717](extract-bound.jsonl) | [1.6208](compact-bound.jsonl) |

首次读也能在一条命令内共享提取结果。计时中的直接配方同样走 MCP。紧凑缓存下八件直接配方 0.2718 毫秒，插件 0.9871 毫秒。带印记的直接配方末轮由 0.4184 变成 0.4460 毫秒。两条路径都含传输、校验和解码，不能用差值推算内核耗时。

## 组件订阅

Model Info 回读一笔新建和十六笔更名，匹配组件定义时返回全部十七笔，按非原型摆放 ID 查询时为空，两个游标均前进至最新修订。完整对照页的操作、对象、定义标记和顺序，空页跳过插件执行。独立 MCP 的非空页由 1.1500 经 1.1922 变成 1.2733 毫秒，空页从 0.0842 变成 0.1116 毫秒。绑定工作台非空页从 2.5146 变成 1.8100 毫秒，空页从 1.1505 变成 0.6059 毫秒。各版都有相同订阅功能。这些是辅助观测，无法据此判断增加过滤条件本身的成本。

上述重复查询与订阅进程的峰值工作集以字节计。原生独立进程从 22,028,288 变为 21,778,432，绑定的原生进程从 20,475,904 变为 20,508,672，工作台服务从 105,713,664 变为 105,738,240。记录包括进程基础占用，不把各进程不同时间的峰值相加。各条记录的 `before` 与 `after` 是调用方读数，`process` 行单列被测进程。

## 回放修正后的复验

`db9e34ef` 将组件定义键和对象资源引用分别限制在 16,384 条。早期把两者合计，导致一次放置 8,192 件并撤销后首笔记录过早失效。[原始容量用例](../../../../rust/formo_core/tests/model.rs)现在同时检查前后两笔各保留同一个组件键。日志仍按整笔淘汰。插件输入与输出上限各 1 MiB，燃料总上限仍为 120,663,296。超过插件消息上限时仍需缩小页或改读授权快照。

[独立 MCP](verified.jsonl)和[绑定工作台](verified-bound.jsonl)连同[独立首次读取](verified-first.jsonl)和[绑定首次读取](verified-first-bound.jsonl)共复验 20 组，只做验收，不计为新一轮调优。八件的重复查询、首次查询、改高后首次查询在独立 MCP 分别为 0.9515、11.3736、11.1771 毫秒，在绑定工作台分别为 1.7492、11.8688、11.9199 毫秒。复验中的十七笔事件回放分别耗时 1.3366、2.2271 毫秒。四版合计 68 组、612 个整次样本均通过核验。

[建模回归](../../../../tests/test_formo_model_definitions.py)覆盖 5,001 件共用一个组件键、首件独立、嵌套和镜像、无效读取导致整批回滚、单步历史以及带孔面保存重开。对照暂存几何和工作台重读后的几何时，因投影原点改变，浮点估计允许绝对与相对误差各 `1e-12`，对象、路径与其他字段严格核对。平面区域可能合并多张面，面积中心可能落在孔内。圆柱拟合和采样厚度用于分析，不能据此直接定位可编辑面。

Windows 单客户端串行验证使用 [CI 构建参数](../../../../.github/workflows/ci.yml)。无 Python 的内核 144 项，Rust 工作区常规 39 项，单独加载 WASM 的插件宿主 20 项，工作台常规 143 项，桌面插件清单和授权另测 1 项。另用发布版扩展、CLI、WASM 和桌面库测试程序运行建模与相关回归共 965 项。真实桌面插件会话测试包含在这组回归中。常规 Rust 命令中默认忽略的独立跑分和指定图形设备用例未计入。此处不评估渲染性能。

```powershell
$cases = @(Get-ChildItem tests -Filter 'test_formo_model_*.py' | ForEach-Object FullName)
$cases += @('tests/test_formo_wasm_plugins.py tests/test_formo_rust_sdk.py tests/test_formo_rust_align.py tests/test_formo_rust_tools.py tests/test_formo_native_save.py tests/test_required_rust_engine.py tests/test_intersect_faces.py tests/test_intersect_native.py tests/test_intersect_reports_failure.py tests/test_intersection_snap_pairs.py tests/test_lock_line_intersections.py tests/test_snap_intersection.py' -split ' ')
python -B -m pytest -q -rs --tb=short @cases
```

复现回归时需按 CI 设置七个 WASM 模块和 CLI 路径。将 `FORMO_WORKBENCH_TESTS` 指向 `cargo test --locked --manifest-path rust/formo_workbench/Cargo.toml --lib --no-run` 生成的库测试程序，确保引用同一版 `formo_core` 扩展。

## 复测

按[构建说明](../../../reuse/README.md)在隔离目录用锁定依赖依次构建上述四版的 release CLI、对应 Python 扩展、Wall、Inspector 和 Model Info WASM。让 `FORMO_CLI`、`FORMO_WALL_WASM`、`FORMO_INSPECTOR_WASM`、`FORMO_INFO_WASM` 和 `PYTHONPATH` 指向同一版本的产物及项目。在当前仓库使用同一组测量脚本，`$dest` 指向空的证据目录，`$tag` 依次为 extract、reuse、compact、verified。每个版本单独运行，禁止与其他测试客户端并行。

```powershell
$env:FORMO_AUDIT_RUNS = '9'
$env:RAYON_NUM_THREADS = '1'
$env:OMP_NUM_THREADS = '1'
python -B benchmarks/reuse/sdk_definitions.py | Set-Content "$dest/$tag.jsonl" -Encoding ascii
if ($tag -ne 'reuse') {
    python -B benchmarks/reuse/sdk_definitions.py --bound | Set-Content "$dest/$tag-bound.jsonl" -Encoding ascii
    python -B benchmarks/reuse/sdk_first_features.py | Set-Content "$dest/$tag-first.jsonl" -Encoding ascii
    python -B benchmarks/reuse/sdk_first_features.py --bound | Set-Content "$dest/$tag-first-bound.jsonl" -Encoding ascii
}
```

四版完成后执行 `python -B benchmarks/reuse/check_definitions.py $dest --write` 复算。只核验仓库已有数据时，将 `$dest` 设为本页目录并省略 `--write`。
