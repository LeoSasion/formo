# Windows 工作集、显存与 Web 堆采样

使用本目录 README 的 `prepare_trace.py` 为各源码版本生成桌面和 Web 程序，分别保存可执行文件、wasm-bindgen dist 和对应 Python handler。原版与 v2 使用各自冻结的二进制。新一轮桌面和 Web 测量在一个 Windows 启动周期内完成。采样器枚举该次启动的硬件 LUID，记录同一客户端 PID 在所有适配器上的节点累计运行时间和显存。候选设备须有实际节点运行和正值本地显存。如果多个 LUID 在两阶段都给出同一进程的相同 local/nonlocal 读数，结果同时列出这些标识，仅取其中一个值。若活跃设备余额不同，保留所有分项并中止汇总。指定路径应指向安装的 Playwright 和真实浏览器。

```powershell
$env:FORMO_BROWSER = 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe'
$env:FORMO_PLAYWRIGHT_MODULE = '<path-to-playwright>'
& .venv/Scripts/python.exe benchmarks/workbench/ui/memory_series.py --repo . `
    --pre-native "$pre/formo_workbench.exe" --v2-native "$v2/formo_workbench.exe" `
    --pre-web "$pre/dist" --v2-web "$v2/dist" `
    --pre-server "$pre/formo_workbench.py" --v2-server "$v2/formo_workbench.py" `
    --output "$env:TEMP/formo-memory-series"
```

每次只打开一个客户端与自己的临时端口服务器，按 pre/v2、v2/pre、pre/v2 三轮顺序启动独立进程。设置 `--candidate-native`、`--candidate-web` 和 `--candidate-server` 可每轮加入候选版本，并按三种顺序轮换。`--rounds 1` 可先完成一轮，随后移除该选项在相同输出目录收集全部三轮。各轮只可复用同一源码和启动周期下已成功的试次。

程序在成功创建 session 后执行 New，空文档静置 4.5 秒，再打开 Courtyard Pavilion 并静置 4.5 秒。采样器在各阶段开始后 1.65 秒读取进程内存。浏览器启用 WebGPU，使用 1500 × 880、设备像素比 1 的单页和全新的浏览器配置目录。系统和驱动缓存保持在原状态。客户端程序保存于各 trial 的独立目录，最终输出带实际适配器记录。桌面和浏览器都跑完后续属性面板及 100 次输入，桌面通过 finish_close 退出，Web 确认得到最终 trace 后由 Playwright 正常关闭。每个试次的 `memory.json` 保留分进程原始数据，`both-summary.json` 提供按阶段的中位数、范围，以及同一进程内 loaded − blank 的中位数和范围。

* `working_set` 为进程当前驻留字节数，`private_bytes` 为 Windows `PROCESS_MEMORY_COUNTERS_EX.PrivateUsage` 私有提交量。按进程树相加驻留量时，同一共享页可能出现多次。桌面主程序、控制台宿主和 Python 服务分别记录。Web 按 CDP 报告的 browser、GPU、renderer、utility 进程分组。
* `committed_va`、`reserved_va` 按 VirtualQueryEx 的 MEM_PRIVATE、MEM_IMAGE、MEM_MAPPED 分类。各类已提交区域的总跨度与进程私有提交量是不同的计量口径。`resident_bytes` 将 QueryWorkingSet 返回的实际驻留页与同次枚举的虚拟内存区间匹配，区分可共享、已观察到共享计数大于 1、不可共享页。按共享位可识别已发生写时复制的映像页。进程仍在运行，工作集总数与分组查询允许短暂页级差异。仅在单一映射内取得的模块名参与 `top_named_image_mapped_resident` 的前 12 项，完整分类保留全部页。
* `wddm` 对选中 LUID、原生主 PID 或 CDP GPU PID 调用 D3DKMTQueryVideoMemoryInfo。local/nonlocal 分别记录。WebGPU 拦截记录资源类型、标签、已创建数、显式销毁数、WeakRef 可达数及可按描述符计算的有效字节。GPU 内部对齐、池、交换链、驱动缓存和管线机器码由驱动计入；WebGPU 未提供管线显存尺寸，未知格式的纹理尺寸也保留为未知。WeakRef 仍可达的描述符只反映 JS 包装对象生命周期。浏览器的 WASM 线性内存取实际模块导出的 memory.buffer.byteLength，JS 堆字段来自页面 CDP Runtime.getHeapUsage。二者均不可与进程私有提交量直接相加。
* 对新的样本集合，在命令行把各 `memory.json` 文件传给 `summarize_memory.py --output result.json`。使用完整的原始试次做对比，检查 `unmatched_pages`、WDDM 状态以及实际 CPU/GPU PID。新进程启动和同客户端载模的增量分别列报。

实际桌面 allocator 探针在各阶段开始 650 ms 后等待已提交的设备任务，并通过 `device.generate_allocator_report()` 记录带标签的分配和保留块、CPU Geometry 的行数与数组容量。读取发生在独立工作线程，采样器自动设置 `FORMO_ALLOC_LOG` 至该试次目录。三版插桩源码、WGSL 与构建说明见验收目录内的 [resource-attribution.zip](../../../build/acceptance/workbench-modeling/resource-attribution.zip)。

需要辨别 Chromium 私有提交来源时，请在新的输出目录单独设置 `FORMO_MEMORY_INFRA=1` 后运行 `memory_attribution.py --client web`。空窗和载模之外，程序在完成提交及交互轨迹后继续静置约 5.2 秒再测一次；`page_uptime_ms` 为实际页面年龄。CDP 的详细内存转储关闭 deterministic 模式，保留各次 dump ID、PID、allocator 节点、ownership graph 和进程总量，输出 `chromium-memory-infra.json.gz`。诊断数据应与未启用 tracing 的主试次分别统计。不同 Chromium 子系统可通过同一底层分配器持有内存，解释 `size` 时避免跨层重复计算。[Chromium MemoryInfra](https://chromium.googlesource.com/chromium/src/+/main/docs/memory-infra/README.md)

对同一检出中不同阶段的 Python 服务计量时，`--pre-core`、`--v2-core`、`--candidate-core` 可分别指定冻结的局部 `core` 目录，例如保留当时的 `_native.py`、`orient.py`。其余模块来自 `--repo`。单试次运行使用 `--core-overlay`，采样器写出实际 Python 版本、Rust engine source hash 及两份 Python 模块的 SHA256。

详细分类可直接从已归档的两个诊断重算。

```powershell
$dumps = Join-Path $env:TEMP 'formo-chromium-dumps'
Expand-Archive -LiteralPath benchmarks/results/workbench-startup-chromium.zip -DestinationPath $dumps
& .venv/Scripts/python.exe benchmarks/workbench/ui/summarize_chromium.py "$dumps/pre" "$dumps/v2" --output "$dumps/classification.json"
```

## Web 载模后的静置与重绘

使用同一模型，轮换三个版本的运行顺序，每次启动全新浏览器进程。独立诊断构建在载模后保持静止 18 秒，在第 12 秒请求一次重绘。`measure_settled_vram.py` 的 `--web-dir` 指向对应版本的诊断 dist，`--server-source` 与 `--frozen-core` 指向同版 Python handler 与核心模块，`--version` 和 `--output` 为每个独立试次指定标签与输出路径。采样器关联 CDP 返回的 GPU PID，将 WDDM 读数与 WebGPU 资源创建和释放、实际绘制时刻对齐。三版冻结源码、构建和运行命令、原始样本及汇总脚本随结果归档。[静置与重绘复现包](../../results/workbench-settled-vram.zip)

## 68 组模型首次加载

用独立的 Web 诊断构建记录几何准备和首次绘制标记，关闭自动拖动，确保浏览器只发一条创建会话的 API 请求。优化前后均使用同一 68 组场景、相同的浏览器和工具链。性能计分应关闭本采样器。

```powershell
& .venv/Scripts/python.exe benchmarks/workbench/ui/measure_open_memory.py `
    --web-dir '<诊断构建>/rust/formo_workbench/dist' --output '<新的试次目录>'
& .venv/Scripts/python.exe benchmarks/workbench/ui/summarize_open_memory.py `
    --output '<汇总.json>' --luid '<固定显卡 LUID>' 'before=<优化前试次>' 'after=<优化后试次>'
```

每个试次从导航开始打开模型，记录响应字节、WASM 线性内存、精确模式下读回的 JS 堆、Rust 主要几何数组容量和可达 WebGPU 资源描述符。JS 端在首次模型提交后等待同一队列完成回调，并在之后静置约 4.5 秒。Windows 采样目标间隔为 25 ms，记录 Chrome DevTools Protocol 标识的各子进程工作集、私有提交量和 GPU 子进程的 WDDM 本地与非本地显存。阶段读数为距阶段标记 45 ms 内最近的 OS 实测，原始数据保留实际时间差。进程树工作集会重复计入共享页。JS 堆、WASM、GPU 描述符及 WDDM 分别用各自的口径列报。

用 `win_gpu.py` 查看本次开机的 LUID，指定与页面实际 WebGPU 设备对应的固定 LUID。采样保存所有 LUID，汇总仅使用指定 LUID，且要求该设备在所有试次中都报告 GPU 节点运行和正值本地显存。
