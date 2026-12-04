
# Workbench 交互采样

桌面和 Web 使用同一条 egui 原始输入轨迹。程序打开 Courtyard Pavilion，选择 Canopy 并激活 Move。第一次单击确定起点，随后输入 100 次指针移动，在目标点按下并释放鼠标提交一次移动。空文档、模型载入、属性面板打开和提交后分别静置 4.5 秒。采样使用独立的客户端构建目录和临时项目存储。

## Web 首帧前的确认耗时

68 组模型的常规计分使用 `--group-release`。同一批的每次试验都新开一个浏览器进程。设置 `FORMO_TRACE_RESOURCE_ENDS=1` 可在计时结束后读回会话和前三笔命令的 Resource Timing，核对从导航开始的耗时。

独立分段构建在 `prepare_trace.py` 的 `--group-release` 后加 `--first-paint`。运行时设置 `FORMO_TRACE_FIRST_PAINT=1`，收集页面单调时钟上的网络请求、Rust 解码与投递、UI 收件应用、视口 prepare/paint、浏览器动画帧及 WebGPU API 调用。按单进程保存结果后，用 `summarize_first_paint.py <样本目录> <输出.json>` 验证首两笔每条瀑布的区段之和等于原始确认时长。浏览器任务、Rust 绘制和 GPU API 等明细是同一时段内的重叠观察值。

在同一诊断运行中设置 `FORMO_FIRST_PAINT_SERVER_TIMING=1` 可进一步拆出服务端命令执行、局部几何导出、JSON 编码和响应写入耗时。这些值都包含在请求往返内。常规计分关闭这些探针。

需要核对浏览器 GPU 服务时，单独设置 `FORMO_TRACE_SCHEDULING_DIR` 保存 CDP 压缩轨迹，并运行 `summarize_webgpu_schedule.py <样本目录> <轨迹目录> <输出.json>`。该模式记录队列完成回调。首次顶点上传可用独立的 `--first-paint --first-upload` 构建和 `FORMO_TRACE_FIRST_UPLOAD=1` 查看绘制缓冲初始化字节数、映射、拷贝、解除映射及写入。含 CDP、队列观察或映射钩子的样本仅用于归因。

## 在 Windows 上复现

68 组模型的打开、首次拖动和峰值内存专项使用独立的冷启动与文件选择器轨迹。构建步骤、原始采样、重算命令和候选实现见 [Web 载模验收](../../results/workbench-web-model-open.md)。

准备项目的 Python 环境、与检出版本匹配的 formo_core 扩展、桌面和 wasm Rust 工具链、匹配 Cargo.lock 的 wasm-bindgen，以及 Node.js 和 Playwright。在项目根目录执行以下命令。设置 FORMO_PLAYWRIGHT_MODULE 可以使用已有的 Playwright 安装，FORMO_BROWSER 可以指定 Chromium 或 Edge 可执行文件。

```powershell
$traceDir = Join-Path $env:TEMP 'formo-ui-trace'
$env:CARGO_TARGET_DIR = Join-Path $traceDir 'target'
$env:CARGO_BUILD_TARGET = ((rustc -vV | Select-String '^host: ').Line -split ' ')[1]
$env:CARGO_PROFILE_DEV_DEBUG = '0'
$python = '.venv/Scripts/python.exe'
& $python benchmarks/workbench/ui/prepare_trace.py . $traceDir
& "$traceDir/scripts/build_formo_workbench.ps1"

$exe = Join-Path $env:CARGO_TARGET_DIR "$env:CARGO_BUILD_TARGET/debug/formo_workbench.exe"
$web = Join-Path $traceDir 'rust/formo_workbench/dist'
& $python benchmarks/workbench/ui/run_clients.py --repo . --native $exe --web-dir $web --output "$traceDir/results"
```

运行前关闭已有的 FORMO 测试实例和服务。run_clients.py 先启动本地服务和桌面客户端，记录结果并关闭两者，然后启动独立服务和一个 WebGPU 浏览器。对改动前后的检出分别执行，保持模型、编译配置、窗口尺寸、显示环境、采样探针和 formo_core 的版本一致。prepare_trace.py 的 --source 可读取保存的客户端 src 目录，服务端仍须使用匹配该版本的检出。

## 指标

- native.log 的 FORMO_TRACE_RESULT 以及 web-trace.json 包含启动后首帧到会话可用的耗时、模型载入、一次 Move、事件驱动的静置采样和应用命令数。
- input_to_paint_callback_ms 从注入指针事件计到 wgpu 绘制回调开始，在 CPU 上计时。frame_interval_ms 是相邻 egui 更新的间隔，eframe_cpu_ms 来自 eframe 的 CPU 使用时间。静置间隔包含事件循环的等待和阶段结束时的定时唤醒。
- prepare_cpu_ms 包括 CPU 发起 GPU 更新和准备绘制的时间。geometry_cache_misses 统计当前视口 GPU 缓存观察到几何快照代际变化的次数。单次缓存代际变化可能只需局部写入。
- 如需测量浏览器实际 Render Pass 的 GPU 时间，可在单独一轮设置 `FORMO_TRACE_GPU_TIMESTAMPS=1`。支持 WebGPU timestamp-query 的设备会将各阶段的 pass 名称和时间写入 web-trace.json 的 gputime。常规 CPU、帧间隔和内存采样使用关闭探针的结果。
- native-http.log、web-http.log 保存服务请求和时间；web-trace.json 同时记录浏览器实际发起的业务请求。恢复备份可以在桌面正式提交之后异步产生一次下载。
- native-os.csv 和 web-os.csv 每约 0.5 秒记录测试进程树的工作集、CPU、最忙 GPU 节点和专用显存。CPU 以一个逻辑核心为 100%。桌面 GPU 指标取渲染窗口的主进程，Web GPU 指标取 CDP 标识的 GPU 子进程，CPU 和工作集均取整棵树。GPU 利用率由所选适配器每个节点的进程运行时间增量计算，显存为该范围内的本地内存用量。启动、进程切换或查询失败可能产生空值。每行附带实际查询的 LUID、设备号、进程显存明细。web-trace.json 的 processes 可用于核对 Chromium 的 GPU 子进程。

64 位 Windows 可用以下命令列出 DXGI 适配器。仅有一块硬件适配器时，采样器会自动选择它。多适配器环境请将所选硬件的 LUID 写入 `FORMO_TRACE_GPU_LUID` 后执行 run_clients.py；可同时用 `FORMO_TRACE_GPU_CHECK_LUIDS=1` 逐一记录其他硬件适配器，检查相应进程的节点活动和本地内存。各 LUID 的统计单独保存。采样机上的 PDH 只公布软件适配器，实机使用 D3DKMT 的逐进程查询。[Microsoft WDDM 显存查询](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/d3dkmthk/ns-d3dkmthk-_d3dkmt_queryvideomemoryinfo)

```powershell
& $python benchmarks/workbench/ui/win_gpu.py
```

## 单独测量编解码和 UI 应用

在另一个临时目录使用 prepare_trace.py 的 `--protocol` 选项，再按上面的方式构建并运行。这个探针加载同一示例，等待每个服务端确认后再发出下一条 Move，共 16 条。连续两次平移方向相反，距离均为 0.125 米。原始结果保存在 native.log 和 web-trace.json 的 timings 中。

`sample=0` 对应会话初始化，1–16 对应正式命令。`request_encode` 测量 Rust 将命令 JSON 写入请求字节，`snapshot_decode` 测量 Rust 将确认响应字节反序列化为 Snapshot。`ui_apply_snapshot` 计入 UI 应用快照的耗时，外层的 `ui_receive_apply` 还包括接收事件、合并几何补丁和应用后的处理。两者的计时范围重叠。每条记录带有 UI 线程标志，编解码记录还包含实际字节数。浏览器时钟粒度可能使较短操作显示为零毫秒。

以下命令从当前检出运行。将 `FORMO_BEFORE_REPO` 指向保存的改动前检出，各检出均应有可以加载其服务端的 Python 环境。保留上面的 Rust target 和编译配置。

```powershell
$probe = (Resolve-Path benchmarks/workbench/ui).Path
$out = Join-Path $env:TEMP 'formo-protocol-comparison'
$repos = @{before = $env:FORMO_BEFORE_REPO; after = (Get-Location).Path}
foreach ($stage in @('before', 'after')) {
    $repo = $repos[$stage]
    $py = Join-Path $repo '.venv/Scripts/python.exe'
    $build = Join-Path $out $stage
    $env:CARGO_TARGET_DIR = Join-Path $build 'target'
    & $py "$probe/prepare_trace.py" $repo $build --protocol
    & "$build/scripts/build_formo_workbench.ps1"
    $exe = Join-Path $env:CARGO_TARGET_DIR "$env:CARGO_BUILD_TARGET/debug/formo_workbench.exe"
    & $py "$probe/run_clients.py" --repo $repo --native $exe --web-dir "$build/rust/formo_workbench/dist" --output "$build/results"
}
& $python "$probe/summarize_protocol.py" --before "$out/before/results" --after "$out/after/results" --output "$out/protocol.json"
```

汇总文件保留四组原始样本，并用最近秩法计算 p50 和 p95。核对每组的 adapter 字段后再比较同一硬件的结果。

### 普通三组和大型全组移动

对待测版本运行 `prepare_trace.py` 时使用 `--group-moves`，然后构建生成的独立检出。在 `measure_group_moves.py` 中指定这个版本的桌面探针、Web 目录和服务端源码。工具依次启动桌面和 Web，各自打开 4 组和 68 组的 Pavilion 文档。普通模型连续移动前三组 16 次，大型模型先移动 Canopy 8 次、再移动全部 68 组 8 次。相邻两次移动方向相反。每次等工作台收到并应用前一次确认后再发下一条命令。

```powershell
& $python "$probe/prepare_trace.py" $repo $build --group-moves
& "$build/scripts/build_formo_workbench.ps1"
$exe = Join-Path $env:CARGO_TARGET_DIR "$env:CARGO_BUILD_TARGET/debug/formo_workbench.exe"
& $python "$probe/measure_group_moves.py" --native $exe --web-dir "$build/rust/formo_workbench/dist" --server-source "$repo/scripts/formo_workbench.py" --frozen-core "$repo/core" --output "$build/group-moves.json"
```

可用 `FORMO_TRACE_NATIVE_ADAPTER` 指定可呈现窗口的目标适配器名称。输出中的 `transport` 从分派 HTTP 请求计到取得完整字节，`snapshot_decode` 为 Rust 解码正文，`ui_receive_apply` 计入 UI 处理确认，`submit_to_ui_ready` 从提交计到工作台在更新循环中应用确认。原始记录包含模型 SHA-256、逐次选择的组数、响应大小和适配器信息。

要测大型模型松手至确认，将构建选项换成 `--group-release`，并在上面的 `measure_group_moves.py` 命令也添加 `--group-release`。同一个大型文档完成 16 条固定位移后，工作台选择全部 68 组，在主视口执行 8 次往返的按下、拖动、释放。原始 `release_to_ui_ready` 从 egui 收到释放输入计至此次确认应用完成，`pointer_command` 记录实际提交的世界坐标位移。每次释放前检查尚未发送本次命令。汇总时分别报告固定编辑的提交时延和指针手势的释放时延。

## 真实组件提交回归

在独立构建目录将 prepare_trace.py 的选项改为 `--instances`，按同样步骤构建后运行 run_clients.py。桌面与 Web 均从组件库放置两把 Bench，再通过工作台移动、旋转及镜像第一个实例，随后撤销并重做镜像。在包含 native.log 和 web-trace.json 的结果目录上执行以下校验。

```powershell
& $python benchmarks/workbench/ui/verify_instances.py "$traceDir/results"
```

校验器逐次比较 UI 中两个实例的包围盒，并检查五个变换或历史确认各自只更新目标实例，接收的新增三角形和边均为零。原始日志包含工作台处理的全部确认及 Undo/Redo 状态。
