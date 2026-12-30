# 在隔离目录复测 Rust 候选与正式建模接口

[版本和包范围](projects.json) · [源码审计](../../docs/rust-source-audit.md) · [采纳决定](../../docs/rust-open-source-reuse.md) · [测量结果](../results/reuse/README.md)

## 输入和口径

在仓库根目录从 PowerShell 7 执行，使用空的本地实验目录。下例中 `$lab` 只用于实验。已有的主程序、用户文档和其他开发线程的服务都不要关闭。开始前确认没有 FORMO 测试客户端，按[交互规则](../../AGENTS.md#interactive-testing)在一个会话结束后再测下一个。本文各入口均无界面，未对硬件显示性能作出结论。不要与自己的构建、其他测试或测速进程并行。

- Windows 10 19045 x64，Core Ultra 9 285K，20 个逻辑处理器，可见内存约 44.6 GiB。Rust/Cargo 1.100.1，`x86_64-pc-windows-gnu`，LLVM 23.1.5。Node 24.22.3，Python 3.14.3，maturin 1.16.0，PySide6 6.11.3，NumPy 2.5.5，manifold3d 3.5.5，ezdxf 1.4.5，pytest 9.2.0，rust-anything 5.3.1。
- 固定同一项目的版本、构建参数、输入、完整计时边界和次数。一次预热，九次正式样本。只取通过验证的最快完整样本。超短查询在同一次计时内执行固定次数，`calls` 是次数，保留的是整块时间。没有把各个阶段的最低值相加。错误、拒绝、输出变化和无效读数保留在原始记录。用户机器上有其他负载，单个最快值不能消除系统波动。
- 优化保留行为正确且主指标不慢的版本。[汇总程序](summary.py)按原始纳秒复核每项末次有效轮，节省低于 15% 就停止，恰好 15% 可以继续。拒绝候选按 0% 换项，行为、数据或次要验收项失败也可以拒绝。无效样本先重测。试验性原型与新能力的绝对成本不计入优化轮次。详见[规则](../../AGENTS.md#performance-optimization)与[临界值测试](../../tests/test_reuse_evidence.py)。
- Rust 的 `Instant`、Python 的 `perf_counter_ns` 和 Node 的 `hrtime.bigint` 统一记纳秒。Windows 工作集、进程峰值为字节，包含解释器、库、样本和同一进程此前阶段。不同进程分别记录，未将各自峰值相加。跨进程冷启动由父进程计时。不能从父进程内存推断子进程开销。
- 上游测试运行时间仅用于诊断，性能表来自独立探针。上游代码按原仓库固定，不修改产品依赖来测候选。原生参考程序与 FORMO 上下文分开，`sculta_probe` 只在隔离目录加载。图纸、模型、字体、品牌资源、工具二进制和编译缓存均不随证据分发。
- 复测前准备项目 Python 依赖、带 GNU 链接器和 dlltool 的 Rust 工具链。Zig 0.15.2 用于部分上游 C/C++ 构建依赖。本文记录的是本机配置，其他平台的构建和行为需单列。命令出现意外失败时先检查日志。不要用旧文件或缺失的样本补齐。

## 固定源码、依赖和上游测试

在单独的 PowerShell 会话中复测。先解析本项目的 Cargo 输出目录，FORMO 各轮复用同一缓存。外部候选代码、插桩探针和正式构建的编译参数不同，分别放在本次实验目录内，避免互相覆盖。下面给出本机 D 盘的路径，其他机器按[缓存规则](../../AGENTS.md#shared-build-cache-on-windows)选有足够空间的本地盘。测试证据保存在缓存之外。

```powershell
$repo = (Get-Location).Path
$lab = Join-Path 'D:/' ("formo-audit-" + [guid]::NewGuid().ToString('N'))
$cargoTarget = (cargo metadata --locked --no-deps --format-version 1 --manifest-path rust/Cargo.toml | ConvertFrom-Json).target_directory
$env:PYTHONUTF8 = '1'
$env:PYTHONDONTWRITEBYTECODE = '1'
$env:QT_QPA_PLATFORM = 'offscreen'
$env:RAYON_NUM_THREADS = '1'
$env:OMP_NUM_THREADS = '1'
$env:FORMO_AUDIT_RUNS = '9'
$env:CARGO_BUILD_JOBS = '2'
$env:PYTHONPATH = $repo
python -B benchmarks/reuse/audit.py --lab $lab fetch
python -B benchmarks/reuse/audit.py --lab $lab inventory
$env:TEMP = $env:TMP = "$lab/scratch"
New-Item -ItemType Directory -Path "$lab/tools","$lab/probe" | Out-Null
rustc --edition 2024 benchmarks/reuse/zig_win_gnu.rs -o "$lab/tools/zig-win-cc.exe"
$env:CC = "$lab/tools/zig-win-cc.exe"
$env:CXX = "$env:CC c++"
$env:AR = 'zig ar'
python -B benchmarks/reuse/audit.py --lab $lab tests
python -B benchmarks/reuse/suites.py $lab
$env:FORMO_AUDIT_TARGET = "$lab/bench-target"
python -B benchmarks/reuse/audit.py --lab $lab build
```

[audit.py](audit.py) 只从固定提交检出，检查跟踪文件无修改。为 manifold-rust 补齐同级 clipper2-rust 及 gitlink 固定的测试模型。原仓库未跟踪的两个锁文件和七个独立探针的锁文件由[证据目录](../results/reuse/locks)提供。`inventory` 用 Cargo 元数据和 git 跟踪清单核对来源。`tests` 使用 `cargo test --release --locked --no-fail-fast` 加 [各包范围](projects.json) 和 `-- --test-threads=1`。部分上游会自己派发并行任务。已知失败会使该命令返回非零值，须核对各组结果。Windows 的 MinGW 与 Zig 需在 PATH，只有需要 C 编译器的构建才需要设置 CC、CXX 和 AR。

主组的上游和探针用 opt-level 3、16 个代码生成单元、关闭 LTO、无调试信息。Sculta 保留自己的 thin LTO 和单代码生成单元，独立的 Sculta 与两版 Rust Manifold 布尔适配器同用这套 release 配置。FORMO 工作区与扩展沿各自锁文件及 release 配置。不同构建方式和数据表示的绝对成本仅作定位。

本机 Sculta 最初单独检出。工作区命令跳过 `test_10000_fuzzed_modeling_operations_zero_crashes_zero_nans`，另在 `-p sculta-core --test fuzz_invariants` 中以 `--nocapture` 运行该项，复测可以直接跑完整工作区。额外诊断包括只在副本中改动 Windows 不存在的四个 `/tmp` 测试路径，以及以 `RUSTFLAGS=-Ctarget-feature=+fma` 单跑 Sawhorse 的 inference 和 tessellate 两个库。诊断计数独立，未覆盖初始失败。原机使用 `suites.py $lab --sculta-logs <独立日志目录> --diagnostics` 归档这些分开的记录。

## 实验用程序与样本

[项目依赖](../../requirements.txt)中的 Python OpenSKP 另有固定提交，不能用候选 Rust 版本替代。将 [LibreDWG 0.15 的 Win64 包](https://github.com/LibreDWG/libredwg/releases/download/0.15/libredwg-0.15-win64.zip) 的 `dwg2dxf.exe`、`dxf2dwg.exe`、`libredwg-0.dll`、`libiconv-2.dll` 置于 `$lab/tools/libredwg-0.15`。该 zip 的 SHA-256 为 `d1470a554df855d6adc6423e6e6dc564ff1ac64506d552c34816ce6b454e23da`。本机未取得旧版 CI 工具，结果只对这次验证的转换器有效。独立 STEP 检查依赖 `cadquery-ocp-novtk==8.0.1.1.0`，在隔离目录使用，不加入产品运行依赖。

```powershell
git init -q "$lab/src/openskp_py14"
git -C "$lab/src/openskp_py14" fetch --depth=1 --no-tags https://github.com/iamahsanmehmood/openskp.git c0bbeaa62191d776ea25e979555c5d6c464d54fa
git -C "$lab/src/openskp_py14" -c core.autocrlf=false checkout -q --detach FETCH_HEAD
python -m pip install --no-deps --target "$lab/deps" "$lab/src/openskp_py14/packages/python"
python -m pip install --no-deps --target "$lab/occt" cadquery-ocp-novtk==8.0.1.1.0 cadquery-ocp-proxy==8.0.1.1.0
$env:CARGO_TARGET_DIR = "$lab/upstream"
$man = "$lab/src/sculta/Cargo.toml"
cargo build --locked --release --manifest-path $man -p sculta-cli -p sculta-mcp -p sculta-print -p sculta-cad -p sculta-server
cargo build --locked --release --manifest-path $man -p sculta-wasm --target wasm32-unknown-unknown
$env:CARGO_TARGET_DIR = "$lab/probe-target"
cargo build --release --locked --manifest-path benchmarks/sculta/native/Cargo.toml
Copy-Item -LiteralPath "$lab/probe-target/release/sculta_probe.dll" -Destination "$lab/probe/sculta_probe.pyd"
$env:CARGO_TARGET_DIR = $cargoTarget
cargo build --release --locked --manifest-path rust/Cargo.toml -p formo
cargo build --release --locked --manifest-path rust/Cargo.toml -p formo --examples
cargo build --release --locked --manifest-path rust/Cargo.toml -p formo_wall --target wasm32-unknown-unknown
python -m maturin build --locked --release --manifest-path rust/formo_core/Cargo.toml -o "$lab/wheels"
$wheel = Get-ChildItem -LiteralPath "$lab/wheels" -Filter '*.whl' | Select-Object -First 1
python -m zipfile -e $wheel.FullName "$lab/expanded"
$env:FORMO_CLI = "$cargoTarget/release/formo.exe"
$env:FORMO_WALL_WASM = "$cargoTarget/wasm32-unknown-unknown/release/formo_wall.wasm"
$env:PYTHONPATH = "$lab/expanded;$lab/probe;$repo;$lab/deps"
python -B benchmarks/reuse/fixtures.py --lab $lab
python -B benchmarks/reuse/skp_cases.py $lab prepare
python -B benchmarks/reuse/drawing_cases.py $lab prepare
python -B benchmarks/reuse/provenance.py $lab
```

`fixtures.py` 从真实工作台推拉与实体测试生成 17 对环和边属性。`skp_cases.py` 与 `drawing_cases.py` 读取上游和仓库样本，再生成带有已知内容的文档及截断样例。新生成文档可能包含本机时间、布局、随机 ID 或顺序信息。复测时两组必须共用同一批字节。核对当次 [SKP](../results/reuse/inputs/skp.json)、[图纸](../results/reuse/inputs/drawings.json) 和 [来源](../results/reuse/provenance.json)的文件大小、摘要和业务属性。

## 顺序测量

```powershell
$out = "$lab/results"
$sc = "$lab/upstream/release"
python -B benchmarks/reuse/audit.py --lab $lab run sawhorse meshbrep cadr BIMCraft openskp acadrust solidcraft
python -B benchmarks/sculta/compare.py --out "$out/boolean-v2"
python -B benchmarks/sculta/batch.py > "$out/batch.jsonl"
$env:FORMO_AUDIT_STEP = "$out/step"
& "$lab/probe-target/release/formo-sculta-audit.exe" > "$out/sculta.jsonl"
python -B benchmarks/reuse/model_step.py $env:FORMO_CLI "$out/step"
python -B benchmarks/sculta/clients.py $sc "$lab/scratch" > "$out/sculta-clients.jsonl"
node benchmarks/sculta/wasm.mjs "$lab/upstream/wasm32-unknown-unknown/release/sculta_wasm.wasm" > "$out/sculta-wasm.jsonl"
python -B benchmarks/sculta/extensions.py $sc "$out/step" > "$out/sculta-extensions.jsonl"
python -B benchmarks/reuse/skp_cases.py $lab run > "$out/skp-python.jsonl"
python -B benchmarks/reuse/skp_cases.py $lab generated > "$out/skp-generated.jsonl"
python -B benchmarks/reuse/drawing_cases.py $lab run > "$out/drawing-python.jsonl"
python -B benchmarks/reuse/drawing_cases.py $lab verify > "$out/drawing-verify.jsonl"
python -B benchmarks/reuse/drawing_cases.py $lab layers > "$out/drawing-layers.jsonl"
Push-Location $lab
try {
    & "$lab/bench-target/release/audit-acadrust.exe" --audit-proxies > "$out/drawing-proxies.jsonl"
} finally { Pop-Location }
python -B benchmarks/reuse/agent.py > "$out/agent.jsonl"
& "$cargoTarget/release/examples/measure_recipe.exe" > "$out/core.jsonl"
$env:PYTHONPATH = "$lab/occt;$env:PYTHONPATH"
python -B benchmarks/reuse/step_readback.py "$out/step" > "$out/occt.jsonl"
python -B benchmarks/reuse/summary.py $out --only index booleans file_diff batch api
```

各脚本必须在成功退出后再读取结果。PowerShell 中使用 `$LASTEXITCODE` 检查外部程序。`summary.py` 可对已有结果重算时间索引、布尔、切具次序和格式差异表。用 `--dest` 指定新的输出目录。时间索引中的 `stable_positive` 表示输出与同组预热一致且计时为正，错误也会稳定复现。最终放行另看错误类别、属性和几何。首行读取、完整命令、保存回读、跨进程往返和包含服务器的测试各有独立边界。

[命令测量](../sculta/compare.py)的四条路径轮换执行顺序，每个输入和引擎用独立子进程。先确认投影、转换、计算、重建，再分别计完整工作台命令和含绘图快照编码的完整命令。几何摘要归一化环起点，保留方向、孔、面属性、边标志和轮廓分组。另查实体、引用、资源、撤销重做及首轮落盘回读。批量切具测试固定来源编号后只翻转切具顺序。[Agent 测量](agent.py)覆盖真实 Rust 进程、MCP、WASM、本机 HTTP 和工作台桥。版本和凭据不进入记录，运行结束关闭自建的服务。

## 重现原生文件和大网格优化

直接从仓库中的[原始数据](../results/reuse)复算，无需准备上游或启动 FORMO。命令只在目标目录写入六个表格。

```powershell
python -B benchmarks/reuse/summary.py benchmarks/results/reuse --dest "$lab/summary"
```

复测时每版用单独的空目录，按表中提交用 `git archive` 导出源码。使用同版本的工具链和相同 release 参数，分开设置 Cargo 目标目录。基准驱动取自当前仓库。等所有待比版本编译完成再串行测量。

| 名称 | 代码及准备 |
|---|---|
| fm0、fm1、fm2 | 分别取 `18d98890`、`b4ce6702`、`78c8bb60`。分别以 `cargo build --locked --release --manifest-path rust/Cargo.toml -p formo --example measure_fm` 构建，复制到实验目录并按版本命名 |
| live0、large1、large2 | 分别取 `9315a859`、`858b721f`、`59972d4c`。构建、解包各自的 wheel，取同版本的 `scripts/workbench_model_api.py`。每次只加载对应扩展 |
| live1、large3 | 两个未发布实验。从 live0 和 large2 分别应用 [live1](../results/reuse/live1.json) 和 [large3](../results/reuse/large2-large3/candidate.json) 的 `diff` 到各自隔离副本。large3 同时改动 `core/lazy_mesh.py`，从该副本运行驱动 |

```powershell
python -B benchmarks/reuse/fm.py "$out/cases" "$lab/fm0.exe" "$lab/fm1.exe" > "$out/check-fm0-fm1.jsonl"
python -B benchmarks/reuse/fm.py "$out/cases" "$lab/fm1.exe" "$lab/fm2.exe" > "$out/check-fm1-fm2.jsonl"
python -B benchmarks/reuse/read_cases.py "$out/cases" $env:FORMO_CLI "$cargoTarget/release/examples/measure_open.exe" > "$out/read.jsonl"
# 下面举例测量 large2，按表切换 wheel 和适配器后再测配对版本
$env:PYTHONPATH = "$lab/large2/expanded;$repo;$lab/deps"
python -B benchmarks/reuse/live_cases.py --label large2 --adapter "$lab/large2/scripts/workbench_model_api.py" > "$out/large2.jsonl"
```

对 live0 与 live1、live0 与 large1、large1 与 large2、large2 与 large3 分别重复两边。按[现有目录](../results/reuse)将每轮数据各自保存，依次在根目录、`large-scope`、`large1-large2`、`large2-large3`。每轮重新测基准。切换扩展后在新进程确认模块路径。给 `fm.py`、`read_cases.py` 或 `live_cases.py` 加 `--verify-only` 可先核对输出。汇总时不使用 Python 的 `-O` 选项，以保留断言。

## 共享组件

从 `345b5b44` 的接口构建与解包同版 CLI、示例插件和 Python 扩展，使用本目录随附的测量驱动。示例程序[measure_instances.rs](../../rust/formo_cli/examples/measure_instances.rs)与后续提交中的 `instances.py` 需一并放在对应位置。沿用上面的路径设置，运行以下命令。原始对照核对了 5,000 个摆放和一个原型。五入口各自使用新会话，不连接已有编辑器。

```powershell
New-Item -ItemType Directory -Path "$out/shared-1" | Out-Null
& "$cargoTarget/release/examples/measure_instances.exe" > "$out/shared-1/native.jsonl"
python -B benchmarks/reuse/instances.py > "$out/shared-1/agents.jsonl"
python -B benchmarks/reuse/summary.py $out --only index shared
```

## 共享组件的查找

以 `87943439` 的源码为 lookup0，`c0d9dbe0` 为 lookupS，`01320e8f` 为 lookup2。未上线的 lookup1 和 lookup3 分别从 lookup0 和 lookup2 的隔离副本应用 [试验一](../results/reuse/lookup-0-1/candidate.json)和[试验三](../results/reuse/lookup-2-3/candidate.json)的 `diff` 字段得到。每版使用自己的扩展和 `scripts/workbench_model_api.py`，lookupS、2、3 共用同一版 Rust 二进制。四组顺序分别为 0→1、0→S、S→2、2→3，每轮重测两侧。构建 release 后用同一版驱动，沿用前文的 PYTHONPATH、单线程和独占客户端设置。示例中 `$label` 取 `lookupS`，`$pair` 为本轮独立目录，`$src` 指向该版源码。仅前两组运行原生示例，仅后三组另外统计调用。

```powershell
$env:FORMO_AUDIT_RUNS="9"
$adapter="$src/scripts/workbench_model_api.py"
python -B benchmarks/reuse/lookup.py --label $label --adapter $adapter > "$pair/$label.jsonl"
& "$cargoTarget/release/examples/measure_instances.exe" > "$pair/native-$label.jsonl"
python -B benchmarks/reuse/lookup.py --label $label --adapter $adapter --counts 5000 --profile > "$pair/profile-$label.jsonl"
python -B benchmarks/reuse/summary.py $out --only index optimization
```

主项是单次查找最后一个名称，原生示例另计 `shared.find`。小场景、整页、无命中、按原型、组合条件、预览和八次连续查找作为检查项。摘要按文档次序归一化 ID，核对坐标、原型、顺序、版本、无事件、未展开网格及完整返回内容。调用次数单独采集，不参与计时。

## IFC 工作台交付快照

`report0` 取 `f3c38190`，`report1` 取 `93676ad3`，`report2` 取 `ccf4ef66`。各自使用对应 release 扩展和源码。使用当前 [delivery.py](delivery.py) 作为共同驱动，`$src` 指向该版本，`$pair` 为独立的 `report0-report1` 或 `report1-report2` 目录。每组先在两个独立进程核对调用次数和摘要，随后同序另起进程测速。

```powershell
$env:FORMO_AUDIT_RUNS="9"
python -B benchmarks/reuse/delivery.py --source $src --label $label --profile > "$pair/profile-$label.jsonl"
python -B benchmarks/reuse/delivery.py --source $src --label $label > "$pair/$label.jsonl"
python -B benchmarks/reuse/summary.py $out --only index optimization
```

主项 `rooms-26` 是 26×26 个房间的一次 `workbench_delivery.snapshot`，含收集、工程量、字段检查、几何、文档指纹、交付清单和依赖状态。使用固定文档 ID、IFC 命名空间及对象标识，核对版本号不变，校验日期和一次性标识的存在后将这两项排除在报告摘要之外。计时不含准备场景、摘要校验、网络、导出 IFC 和外部 EXPRESS 合规验证。每轮 10 个模型，另有相接、重叠、完全重合、开放面、带洞、平移旋转、混合类别、无房间和旧版项目字段。

## 图层事务

构建 `cd5ef587` 的 CLI、示例插件和 release 扩展。与共享组件使用相同的路径、单线程和客户端设置。计时覆盖一次请求和返回内容解析，验证及恢复初始状态另行执行。各入口在空文档上执行[分层示例](../../examples/model/layers.json)。工作台 HTTP 在完成测试并撤销所有修改后交给绑定 MCP 入口。两个入口共用同一个工作台进程。

```powershell
New-Item -ItemType Directory -Path "$out/layers-1" | Out-Null
$env:FORMO_AUDIT_RUNS="9"
python -B benchmarks/reuse/layer_batches.py > "$out/layers-1/agents.jsonl"
python -B benchmarks/reuse/summary.py $out --only index layers
```

对比预览与提交的全部步骤结果、事件变化、既有实例改层、未知层整批失败、单步撤销重做及后续新墙的活动层。预览与跨进程 ID 按创建顺序归一化，保留每处组件引用。用示例 WASM 再创建同一堵墙，和直接调用比对。

## 共享组件直角旋转

使用 `64106436` 构建 CLI、示例插件和 release 扩展，按图层验证设置路径和单线程环境。准备空的输出目录后执行以下命令。

```powershell
$env:FORMO_AUDIT_RUNS="9"
python -B benchmarks/reuse/turns.py > "$out/turns-1/agents.jsonl"
python -B benchmarks/reuse/summary.py $out --only index layers turns
```

用[转角墙配方](../../examples/model/corner-walls.json)验证共享几何和朝向。各入口还执行绕同一世界点反转、后续非法角度、旋转后检查与选择、从已旋转对象派生 32 个摆放。验证不计入请求延时。修改后逐次撤销、重做和恢复。通过示例 WASM 和直接调用得到的摆放逐个对照。

旧 Qt 单独对照使用 `QT_QPA_PLATFORM=offscreen` 和 `python -B -m pytest -q -p no:cacheprovider tests/test_rotate_verts_preview.py`，先加载 `cd5ef587`，再加载 `64106436` 的同名扩展和工作台适配器。两个版本都使用未改动的 Qt 测试和前端。

## 绑定 MCP 往返

用 `b24e47ea`（第一轮）和 `8fa6323f`（第二轮）分别构建原生 CLI。使用同一 release 扩展、当前仓库的工作台服务和 Python 适配器。预先准备两个空输出目录，`$first` 和 `$second` 分别指定两个原生程序的绝对路径。FORMO_WALL_WASM 沿用前文的环境设置，本对照不加载插件。

```powershell
$env:FORMO_AUDIT_RUNS = "9"
$env:FORMO_CLI = $first
python -B benchmarks/reuse/transport.py > "$out/transport-1/agents.jsonl"
python -B benchmarks/reuse/transport.py --trace "$out/transport-1/segments.jsonl" --reverse > "$out/transport-1/trace.jsonl"
$env:FORMO_CLI = $second
python -B benchmarks/reuse/transport.py --previous $first > "$out/transport-2/agents.jsonl"
python -B benchmarks/reuse/summary.py $out --only index optimization
```

每次运行都使用一份空白文档，先从 Python 客户端直接访问工作台 HTTP，再顺序启动两个 MCP 宿主。两者使用相同的工作台会话、授权、请求与计时客户端。主指标是转角墙十步预览，从序列化完整 JSON-RPC 请求到读回并解析结果。测试使用长驻进程，排除宿主启动、保活与对照断言。除预热一次外各保留九次。逐次对照全部业务返回、版本、ID 与顺序。内存取实际子进程和服务进程的峰值。仅将相同请求的最快有效整次用于判定。

单独诊断时反序运行两种 MCP 宿主，在隔离服务进程内记录 HTTP 处理方法、读正文、执行和写响应的耗时。顺序按实际调用一一对应，包括每组第一条预热。计时记录只含时长，不含地址、凭据或文档内容。汇总脚本按整次样本编号取同一请求的分段，不拼接分段最小值。

## 组件分离

用 `cbe6d688` 构建 CLI、Rust 示例插件与工作台扩展。沿用直角旋转的环境设置。正式版对应 `forks-2`。在 `forks-1` 执行时，工作台还未检查不一致的圆柱来源标记。这两组使用的正常模型有相同的标记。

```powershell
$env:FORMO_AUDIT_RUNS = "9"
python -B benchmarks/reuse/forks.py > "$out/forks-2/agents.jsonl"
python -B benchmarks/reuse/summary.py $out --only index forks
```

[跨入口脚本](forks.py)让 128 个摆放共享一根 768 段圆柱。分离首件和末件后都从提交的文档重新读回，按 ID 检查共享范围、量测与更新名单。随后撤销、重做并检查变更一致性。另查第三步无效引用、批量创建独立定义和插件返回。每组先预热一次，再保留九个请求与响应的完整用时。读回及恢复文档在计时外。

### 分离可编辑几何

[整次命令脚本](fork_cost.py)适用于已安装匹配扩展的每个版本。保留同一个脚本，在隔离目录使用 `cbe6d688`（graph0）、`11c7918d`（graph1）、`58521d6f`（graph2）各自的 release 扩展和 `scripts/workbench_model_api.py`。切换版本时更换进程。原生和 WASM 的代码相同，使用 `cbe6d688` 的产物。分别以 0、1 和 1、2 的顺序做配对，后一个配对重新测量 1。在 `58521d6f` 上用相同环境执行上一节的 `forks.py`，输出目录改为 `forks-3`。

```powershell
$env:FORMO_AUDIT_RUNS = "9"
$env:OMP_NUM_THREADS = "1"
$env:RAYON_NUM_THREADS = "1"
# 每次在匹配版本的环境中传入对应编号及同组目录
python -B benchmarks/reuse/fork_cost.py --label graph1 --adapter scripts/workbench_model_api.py > "$out/graph0-graph1/graph1.jsonl"
python -B benchmarks/reuse/summary.py $out --only index optimization forks
```

每次先放置三个共享组件。主指标是分离中间一根 96 段圆柱的工作台完整命令。计时后核对更新名单、拓扑摘要、软边、曲线、嵌套材质隔离和撤销。另查首件、16 与 248 段、延迟加载的 768 段，以及强制展开后再分离的 768 段。初次单样本试跑保存在 `graph0-graph1/excluded`。

## 多插件会话

使用[双插件脚本](providers.py)。`previous` 取 `708842d3` 上的 CLI，`single` 和 `pair` 均取 `b8d367f2`。三组使用相同建墙插件、相同工作台宿主、相同模型和单线程设置。前两组各只加载建墙插件，后者另加载检查插件。以下命令使用当前 release 主机环境，构建步骤见[插件文档](../../docs/formo-plugin-api.md#编译和执行示例)。

```powershell
$env:FORMO_AUDIT_RUNS = "9"
$env:FORMO_WALL_WASM = (Resolve-Path $guest).Path
$env:FORMO_INSPECTOR_WASM = (Resolve-Path $check).Path
$env:FORMO_CLI = $previousCli
python -B benchmarks/reuse/providers.py > "$out/providers-1/previous.jsonl"
$env:FORMO_CLI = $cli
python -B benchmarks/reuse/providers.py > "$out/providers-1/single.jsonl"
python -B benchmarks/reuse/providers.py --both > "$out/providers-1/pair.jsonl"
python -B benchmarks/reuse/summary.py $out --only index optimization providers
```

`cold.wall` 含每次新进程启动、注册、命令和退出。常驻进程的 `mcp.wall` 和 `bound.wall` 只测请求与响应，恢复文档在计时外。同一文档一次生成 32 个墙体实例，直接配方和插件分别测 32 件检查和 31 对间距，同一会话内比较完整回复，跨会话对比替换稳定 ID 后的结果摘要。预热、检查、读回与关闭均不计入常驻调用。

端到端桌面回归先运行 `cargo test --locked --manifest-path rust/formo_workbench/Cargo.toml --lib --no-run --message-format=json`。将输出里 `compiler-artifact` 对应的库测试程序绝对路径设为 `FORMO_WORKBENCH_TESTS`。在已构建并安装扩展的环境执行 `python -m pytest -q tests/test_formo_wasm_plugins.py tests/test_formo_model_api.py`。配套测试自行启用独立本机服务并在结束后关闭。执行 `cargo test --locked --manifest-path rust/Cargo.toml -p formo_plugin_host --lib registered_plans -- --ignored` 独立检查入口和授权。

## 共享组件的局部修复

[结果与版本](../results/reuse/sdk-components-1/README.md)给出四个本地提交。每版用相同提交的工作台、编译扩展、CLI 和两个模块。按[多插件会话](#多插件会话)构建，`$solids` 指向 `formo_solids.wasm`。只启动驱动负责的测试进程。新结果写入未使用的实验路径，仓库内的原始数据保持不动。

```powershell
$env:FORMO_AUDIT_RUNS = "9"
$env:RAYON_NUM_THREADS = "1"
$env:OMP_NUM_THREADS = "1"
$env:FORMO_CLI = (Resolve-Path $cli).Path
$env:FORMO_WALL_WASM = (Resolve-Path $guest).Path
$env:FORMO_SOLIDS_WASM = (Resolve-Path $solids).Path
$env:FORMO_AUDIT_LABEL = "pairs"
python -B benchmarks/reuse/sdk_components.py > "$lab/pairs.jsonl"
python -B benchmarks/reuse/summary.py benchmarks/results/reuse --only components --dest $lab
```

最后一行核对已收录数据。复测四版时，按表中标签把每版结果各自写入 `$lab/sdk-components-1` 下的同名文件，将最后一行的输入目录改为 `$lab`。每组比较实际角点、未改的实例与分离后的所有权。只把绑定工作台插件整组修正 5,000 个摆放计为主指标。

## 带孔轮廓

[入口驱动](profiles.py)使用 [双天井](../../examples/model/courtyard.json)和同源的规则阵列。先设置本章前面所用的 CLI、两个 WASM、Python 包和单线程变量。每版都在单独环境构建 release CLI、插件和对应的 Python 扩展，用同一份驱动。原生内核示例从本次审计版本复制到对应核验副本相同位置，沿用其依赖。先编译完毕，计时时串行运行。

| 提交 | `--label` | 工作台样本 | 五入口 | 内核样本 |
|---|---|---|---|---|
| `9f308f70` | api24 | current | agents | core |
| `ef637ddf` | api25 | indexed | published | 只改变 Python 绑定 |
| `0172216e` | api27 | sweep | sweep | core-sweep |
| `819baab3` | api28 | bounds | bounds | core-bounds |

以下命令示范末版，在空的验证目录中用表内各行替换输出名和标签。文件环境沿用上述测试设置。切换旧版使用同一提交的 Python 适配器，可显式传 `--adapter`。每版正序和倒序各一次，每次预热后取九个完整样本。两版的首轮交错顺序为 current、倒序 indexed、indexed、倒序 current。后两版依次正序、倒序。

```powershell
cargo build --release --locked --manifest-path rust/formo_core/Cargo.toml --no-default-features --example measure_profile
$env:FORMO_AUDIT_RUNS = "9"
New-Item -ItemType Directory -Force -Path "$out/profiles-1", "$out/slabs-1" | Out-Null
python -B benchmarks/reuse/profiles.py --fixtures | & "$env:CARGO_TARGET_DIR/release/examples/measure_profile.exe" > "$out/profiles-1/core-bounds.jsonl"
python -B benchmarks/reuse/live_cases.py --slabs --label api28 > "$out/slabs-1/bounds.jsonl"
python -B benchmarks/reuse/live_cases.py --slabs --label api28 --reverse > "$out/slabs-1/replay-bounds.jsonl"
python -B benchmarks/reuse/profiles.py > "$out/profiles-1/bounds.jsonl"
python -B benchmarks/reuse/profile_cases.py $cli25 $env:FORMO_CLI > "$out/profiles-1/cases-api28.json"
python -B benchmarks/reuse/summary.py $out --only index optimization profiles
```

`$cli25` 指向未筛选版本。每个进程在启动下一个之前退出。2,048 个固定种子的预览保留名称、ID 关系、边界、面数和拒绝信息。主指标 `slab512.apply` 含原生校验、Python 边界、工作台建模和历史提交。每次都检查撤销、重做、面环、孔和径向关联。`draw` 含生成图形快照，`editable` 含取得可编辑面，两种均单独从全新文档完整计时。原生拉伸和 FORMO 命令使用相同的毫米输入转换为模型精度。两端面表达不同，耗时单列。

## 跨批次拉伸已有轮廓

使用当前的 `lift.py`、`lift_cost.py`、`live_cases.py` 及其脚本依赖。沿用上述 release 环境，匹配 `FORMO_CLI`、`FORMO_WALL_WASM` 与工作台扩展。初版 `77a785c9` 写 `eager.jsonl` 和 `agents.jsonl`。采用版 `a0f6d2db` 如下。在隔离副本上对采用版应用[候选差异](../results/reuse/lift-1/borrow.patch)并重建，使用 `borrow`、`agents-borrow`，去掉倒序开关。三版均各跑一次，每组九次。示例中的汇总命令在备齐三版后执行。

```powershell
$env:FORMO_AUDIT_RUNS = "9"
New-Item -ItemType Directory -Force -Path "$out/lift-1" | Out-Null
python -B benchmarks/reuse/lift_cost.py plans --reverse > "$out/lift-1/plans.jsonl"
python -B benchmarks/reuse/lift.py > "$out/lift-1/agents-plans.jsonl"
python -B benchmarks/reuse/summary.py $out --only index optimization lift
```

初版和第三版为正序。主指标 `many.apply` 计入已有文档中的 32 组原始轮廓校验、拉伸、查询和历史提交。首次编辑与图形快照各自从独立的同内容文档开始。核验旧网格还原和重做后的共享关系在计时外。五入口和两条插件链路另用持久会话，所有计时都保留采样所在进程的峰值信息。

## 已有独立组转组件

在 `63878557` 使用同版 release 扩展、CLI 和插件，沿用 `FORMO_CLI`、`FORMO_WALL_WASM`、单线程设置和上述无界面测试环境。只在基准和候选的前置输入都备齐后运行完整汇总。

```powershell
$env:FORMO_AUDIT_RUNS = "9"
New-Item -ItemType Directory -Force -Path "$out/promote-1" | Out-Null
python -B benchmarks/reuse/promote.py > "$out/promote-1/agents.jsonl"
python -B benchmarks/reuse/component_menu.py menu0 > "$out/promote-1/menu0.jsonl"
python -B benchmarks/reuse/summary.py $out --only promote
```

`promote.py` 在五个入口中分别使用前一事务创建的原件，通过稳定 ID 操作。核对 128 件共享、8 件独立、先拉伸再摆放 32 件并分离首件、最后一步报错四种情况。两条 MCP 链路还检查 Rust 插件的两种摆放选项。计时不含预检和撤销对照，报告按完整批次。测试原生示例文件请依次运行[三步楼板](../../docs/formo-api.md#将现有楼板重复摆放到其他楼层)，使用三个不同的新输出文件。

`component_menu.py` 调用工作台原有的 `Document.command`，请求 `component_make`。输入都是实际组与散边。主指标 `mixed` 使用 32 个独立面组、5,000 条散边和一个活动层。对照有默认图层、单个面组、256 个面组的场景。每次检查选择、原面与网格对象、名称、变换、历史、原型 ID 和散边图层，随后撤销、重做、再次撤销。

在 `26c97999` 和 `e631ebb0` 下分别重建扩展，使用同一个 `component_menu.py`，把上方最后一组菜单命令的标签和文件名依次换成 `menu1` 和 `menu2`。每版的四种场景各 9 次。运行 `python -B benchmarks/reuse/summary.py $out --only index promote optimization` 复核 24 组跨入口结果和 12 组菜单成本。目录包含其他对照时，优化检查也会核对其原始记录。

## 单批重复摆放

[示例输入](../../examples/model/column-grid.json) · [原始结果](../results/reuse/placements-1/) · [性能和停止依据](../results/reuse/README.md#单批重复摆放)

用 `c1a6f2a7`、`dc5780f3`、`051190fe` 的内核、工作台适配器、CLI 和 WASM 模块分别复现 `agents`、`publish1`、`publish2`，按上文设置每一版的扩展、`FORMO_CLI` 和 `FORMO_WALL_WASM`。测试驱动取自当前目录，放入对应版本的源码树，原生探针放入 [CLI examples](../../rust/formo_cli/examples/measure_placements.rs)。设置 `FORMO_AUDIT_RUNS=9`，`RAYON_NUM_THREADS` 与 `OMP_NUM_THREADS` 为 1。先单独编译好再测量。每次都用新输出路径。

```powershell
$c = "$out/placements-1"
New-Item -ItemType Directory -Force -Path $c | Out-Null
$env:FORMO_AUDIT_RUNS = '9'
$version = 'publish2'
cargo build --release --locked --manifest-path rust/Cargo.toml -p formo --example measure_placements
& "$env:CARGO_TARGET_DIR/release/examples/measure_placements.exe" > "$c/native-$version.jsonl"
python -B benchmarks/reuse/placements.py > "$c/$version.jsonl"
python -B benchmarks/reuse/placements.py > "$c/replay-$version.jsonl"
python -B benchmarks/reuse/placement_capacity.py "$lab/probe-column.fm" > "$c/api37.json"
```

- 原生探针只测后两版，逐阶段独立取 9 次。`command` 直接计时从解析请求到返回 JSON 字节，包含 Rust 事务。使用中文示例的名称和图层。预先建原型、JSON 输入构造、保存校验和每件 ID、图层、坐标检查不计入。
- 五入口按 `agents`、`publish1`、`replay-publish1`、`replay-agents`、`publish2`、`replay-publish2` 顺序运行。每个标签 29 组，心跳仅发生在计时外。复测使用上一版相符的 `scripts/workbench_model_api.py`。第一次比较发现 HTTP 波动后增加对称复测，三版同为 18 次，以对应场景最快有效整次为准。主指标为 `live.grid`。桌面 HTTP 和绑定 MCP 共用同一次服务端启动，前一个入口已撤回所有编辑才切换。
- [插件容量](placement_capacity.py)只需在正式版运行一次。使用上述 3 个版本的输出和这一份容量记录即可执行 `python -B benchmarks/reuse/summary.py $out --only index placements optimization`。两份早期燃料诊断是开发阶段的原始试验记录，不参与发布判定。

## 按版本读取变更

用 `9d1f05c1` 的内核、Python 适配器、CLI 和两个 WASM 文件，按[多插件会话](#多插件会话)配置。驱动取自当前目录，使用新文档。原生宿主、工作台内部和工作台服务依次运行。先前的单样本试跑位于 [excluded](../results/reuse/events-1/excluded/)。

```powershell
New-Item -ItemType Directory -Force -Path "$out/events-1" | Out-Null
$env:FORMO_AUDIT_RUNS = '9'
python -B benchmarks/reuse/events.py > "$out/events-1/read.jsonl"
python -B benchmarks/reuse/summary.py $out --only index events
```

`idle`、`latest`、`page`、`bulk`、`all` 分别读取零笔、最后一笔、从第三笔起的 16 笔、含 5,000 件的单笔、全部 20 笔。每次与原事务的事件核对，两个 MCP 入口另在 WASM 命令下复核。`refresh` 一次计时覆盖末笔变化和按 ID 读取对象的两个请求。`list` 一次计时覆盖 51 个分页请求，`gap` 核对另一文档的游标。`samples` 中保存原始值，`count` 按场景表示事件数或对象数。

## 整批撤销和重做

复测 [history_replay.py](history_replay.py) 时依次用 `0f8483d2`、`69c3478a`、`3e180ad8`、`960e05b7` 的内核、命令行及工作台适配器，分别标为 `record`、`shared`、`inverse`、`selection`。最后两版共用同一套原生二进制。沿用[多插件会话](#多插件会话)的单线程环境和单客户端限制。驱动及摘要脚本用当前目录的版本，每一版写到新路径。

```powershell
New-Item -ItemType Directory -Force -Path "$out/history-1" | Out-Null
$env:FORMO_AUDIT_RUNS = '9'
$label = 'record'
python -B benchmarks/reuse/history_replay.py > "$out/history-1/$label.jsonl"
# 集齐四版后运行
python -B benchmarks/reuse/summary.py $out --only index history optimization
```

`one` 回放 768 段的柱原型，`array` 回放 5,000 个摆放，`resources` 回放建层、设活动层、建材质、128 件改层和末件赋材质。每个样本从发送撤销请求到收齐并解析重做结果，含两个完整回复。逐次检查旧 ID、原型、770 个面、列表、资源和同一游标期间的两个事件。核对及清空文档不计时。主指标为 `live.array`。先预热，再对同一事务进行 9 次回放。首次撤销需要建立反向清单，测量仅代表热回放。[试跑原始值](../results/reuse/history-1/excluded/pair.jsonl)单列。

## 按摆放原点选择

按[多插件会话](#多插件会话)配置 release CLI、WASM 示例、匹配的 Python 工作台和扩展。使用 [origins.py](origins.py)。依次取 `6a122f06`、`557edca5` 和 `7fd5dbe8`，标签为 `projection`、`once` 和 `extensions`。最后在 `7fd5dbe8` 的隔离验证副本上用 `git apply` 应用[未采用补丁](../results/reuse/origins-1/axes.patch)，标签为 `axes`。后三版的二进制相同。保持各版本一致的单线程设置和样本数。

```powershell
New-Item -ItemType Directory -Force -Path "$out/origins-1" | Out-Null
$env:FORMO_AUDIT_RUNS = '9'
$label = 'projection'
python -B benchmarks/reuse/origins.py > "$out/origins-1/$label.jsonl"
# 完成四组后复算
python -B benchmarks/reuse/summary.py $out --only index origins optimization
```

每个入口创建一根柱和 5,000 个共享摆放。测量查询一点、同层 500 件分页、移动预览、同点重合回滚、定位后量测和检查。两个 MCP 入口也经真实 WASM 发起最后一项。主指标 `live.shift` 覆盖一次请求的定位、预览移动、再查新旧位置和返回解析。另行执行提交、撤销、重做，核对 5,000 件原始 ID 及最终空文档。预热和[单样本试跑](../results/reuse/origins-1/excluded/one.jsonl)不进入对照。

## 一步编辑多个摆放

沿用[多插件会话](#多插件会话)的单进程、release 设置，命令行和工作台使用各版本自身的适配器及扩展。每一版依次运行下列脚本，全部结束后再核对摘要。以 [bulk_edits.py](bulk_edits.py) 为准。预先创建一根 768 段柱与 5,000 个同网格摆放。每笔提交计到收齐结果，计时外读回对象、检查原有 ID、资源及单步撤销。最后的错误应保留原重做栈和版本。持续会话间关闭自建客户端，共享服务在前一入口撤回编辑后再交给下一个入口。

```powershell
New-Item -ItemType Directory -Force -Path "$out/edits-1" | Out-Null
$env:FORMO_AUDIT_RUNS = '9'
$label = 'ordered'
python -B benchmarks/reuse/bulk_edits.py > "$out/edits-1/$label.jsonl"
# 集齐后核验
python -B benchmarks/reuse/summary.py $out --only index edits optimization
```

- 五入口测同一配方内 128 步平移、128 件显式清单、同层 500 件、全部 5,000 个摆放、500 件跨层及材质的复合写入、后续数量不符而取消的整批。两种 MCP 会话还分别通过真实 WASM 测量 500 和 5,000 件。主指标为 `live.all`。逐步返回和一次返回的内容不同，只对照最终状态和历史。
- [工作台专项测试](../../tests/test_formo_model_bulk.py)另核对 5,000 件每一件的坐标、名称、图层、ID 和原网格，插件与直接命令保存内容逐字节相同。初次[试跑](../results/reuse/edits-1/excluded/initial.jsonl)单列。
- 标签 `ordered`、`slots`、`transfer`、`rows` 分别使用 `d06a7ee5`、`3c1fd53e`、`a6e9f3e9`、`e7ece023` 的扩展与相应脚本。工作台较早版本不能加载不同传输格式的扩展。基准脚本和摘要用当前目录版本。

## 工作台图层菜单

[脚本](layer_menu.py)逐一在空文档、含 32 个独立面组及 5,000 条散边、含 1,026 个图层的文档里激活 East，切回默认层，或新增 North。单次计时包含一次 `Document.command` 和工作台端点的版本递增，止于返回版本。不含网络和画面刷新。用各自版本的 release 扩展和对应工作台，预热一次后各取 9 次。使用当前基准脚本。

```powershell
New-Item -ItemType Directory -Force -Path "$out/layer-menu-1" | Out-Null
$env:FORMO_AUDIT_RUNS = '9'
# 146a67f3
python -B benchmarks/reuse/layer_menu.py prior > "$out/layer-menu-1/prior.jsonl"
# db6e91b9
python -B benchmarks/reuse/layer_menu.py shared --events > "$out/layer-menu-1/shared.jsonl"
python -B benchmarks/reuse/summary.py $out --only index menus
```

计时外核对历史、激活状态、图层序列、全部面与边的引用和标记。接入版额外核对一次提交、一次撤销、一次重做、再次撤销产生的四条有序事件。旧菜单在此位置产生事件缺口，单列其成本，不将差值当成等功能优化。

## 工作台对象菜单

[脚本](group_menu.py)调用工作台实际的单次改层、单件改名、批量改名命令。三种规模分别有 32 个目标和 5,000 条额外的散边、1,000 个目标、2 个目标。所有目标共享同一个底座的几何，底座本身不参加编辑。请求按相反顺序给出 ID，改层时额外重复最后一件，改名时需要清除首尾空白。每次检查目标、未选中对象、位置矩阵、材质、网格、散边、选择、当前层与历史，带事件版还检查四次操作各自的 ID 顺序和版本。计时边界同图层菜单。

```powershell
New-Item -ItemType Directory -Force -Path "$out/group-menu-1" | Out-Null
$env:FORMO_AUDIT_RUNS = '9'
# 对照 db6e91b9
python -B benchmarks/reuse/group_menu.py prior > "$out/group-menu-1/prior.jsonl"
# 在 2233245a、e213d7ea、689f218a 上依次选择 shared、resources、rows
$label = 'shared'
python -B benchmarks/reuse/group_menu.py $label --events > "$out/group-menu-1/$label.jsonl"
python -B benchmarks/reuse/summary.py $out --only index menus optimization
```

首版接入后 1,000 件改层比旧菜单慢。主指标为 `array.layer` 和 `array.many`，分开判定。只比较同样能续读四次事件的版本。单件改名仅作观察，不再单独调速。

## 插件文档记录

版本与对象引用校验见[新版插件存档重测](../results/reuse/sdk-records-1/README.md)。下面的 `--plain` 专供复现历史构建，当前构建直接运行脚本。

[执行脚本](document_data.py)使用同一个共享楼板及一份已有记录，每次同时写入 128 层的楼层表和摆放，另测只读、较大记录写后立即读、写后找不到组件。两种 MCP 再分别用真实楼层插件执行摆放、读取和失败。计时从准备好版本号起，到调用返回完整结果为止。核对所有摆放、读取结果、撤销重做和恢复旧表的步骤放在计时外。重复运行的稳定 ID 按创建顺序映射，核对各入口的摘要。脚本试跑保存在[排除目录](../results/reuse/document-data-1/excluded/preflight.jsonl)。

沿用[多插件配置](#多插件会话)，在 `5c6f695d`、`a95fa1e7`、`838d857e` 分别选用 `json`、`owned`、`snapshot`。用同版的 release 扩展、适配器、CLI 和插件及当前测量脚本。在构建结束后逐个入口运行。主指标为工作台会话 `live.large`，覆盖一个 60,627 字节的记录从修改到读回的整次成本。

```powershell
cargo build --release --locked --manifest-path rust/Cargo.toml --target wasm32-unknown-unknown -p formo_levels
$env:FORMO_LEVELS_WASM = (Resolve-Path "$cargoTarget/wasm32-unknown-unknown/release/formo_levels.wasm").Path
$env:FORMO_AUDIT_RUNS = '9'
$env:RAYON_NUM_THREADS = '1'
New-Item -ItemType Directory -Force -Path "$out/document-data-1" | Out-Null
$label = 'snapshot'
python -B benchmarks/reuse/document_data.py --plain > "$out/document-data-1/$label.jsonl"
# 在备齐三个版本后核对
python -B benchmarks/reuse/summary.py $out --only index records optimization
```

## 按世界包围盒查找构件

[驱动](bounds.py)复用[原点选择测例](origins.py)的十层柱网和校验。用 7,400 毫米水平面定位 500 根柱，用局部短线段定位其中一根。对照同批二次筛选的结果、原地改动、重叠后歧义回滚、量测、拓扑及整层平移。两个 MCP 入口再用真实 WASM 量测和抬高。预览不改历史，计时外实际提交、撤销及重做，并核对整层的 500 个有序 ID。主指标 `live.shift` 为定位、移动预览加新旧范围复查的完整会话请求。查找覆盖实际世界包围盒，不能用原点筛选的旧用例作为提速对照。

分别用 `78274670`、`28927081`、`8fa69623` 的 release 内核、适配器、CLI 和示例 WASM，标签对应 `pages`、`pose`、`tags`。与[多插件会话](#多插件会话)使用相同路径设置。每版共 34 组，首版的[单次试跑](../results/reuse/bounds-1/excluded/preflight.jsonl)仅作联调。

```powershell
New-Item -ItemType Directory -Force -Path "$out/bounds-1" | Out-Null
$env:FORMO_AUDIT_RUNS = '9'
$env:RAYON_NUM_THREADS = '1'
$label = 'tags'
python -B benchmarks/reuse/bounds.py > "$out/bounds-1/$label.jsonl"
# 备齐三版后
python -B benchmarks/reuse/summary.py $out --only index bounds optimization
```

## 镜像摆放

[镜像脚本](mirror.py)复用[批量编辑](bulk_edits.py)的 5,001 个同网格摆放、版本、权限、回滚与历史校验。两版均围绕 X = 1 米镜像。前 128 件逐项和显式批量核对同一有序变更、原型与矩阵。再测一层、全部摆放、混合改层和材质以及数量冲突。两个 MCP 入口额外用真实 WASM 镜像 500 和 5,000 件。计时包括从请求到收到完整事件和结果。计时外核对修改结果并撤销，另有[逐件核对文件和矩阵的测试](../../tests/test_formo_model_mirror.py)。

依照[多插件会话](#多插件会话)重建 `d828b026`（`whole`）和 `c61242ba`（`transforms`）。配置同版 CLI、WASM、工作台和 release 扩展。单次[试运行](../results/reuse/mirror-1/excluded/preflight.jsonl)不计。主指标为 `live.all` 一次提交 5,000 个摆放。

```powershell
New-Item -ItemType Directory -Force -Path "$out/mirror-1" | Out-Null
$env:FORMO_AUDIT_RUNS = '9'
$env:RAYON_NUM_THREADS = '1'
$label = 'transforms'
python -B benchmarks/reuse/mirror.py > "$out/mirror-1/$label.jsonl"
# 备齐两版后
python -B benchmarks/reuse/summary.py $out --only index mirrors optimization
```

## 原生打开工作台文件

用 `8eb3a704` 和 `3974f8ef` 的 release 构建，分别保留 `formo` 和 `examples/measure_open`。对照旧版可用 `688e8abd` 的 CLI。三者共用同一份工作台输入。Python 宿主和对应扩展固定在首个能正确读取工作台文件的版本。新建独立输出目录，保留全部记录。

```powershell
cargo build --release --locked --manifest-path rust/Cargo.toml -p formo --bins --example measure_open
# $previous 是仅支持规范快照的旧版 CLI。$checked 和 $borrowed 指向各自的 release 目录。
$env:FORMO_AUDIT_RUNS = '9'
$env:RAYON_NUM_THREADS = '1'
$cases = "$lab/checked-inputs"
$folder = "$out/workbench-open-1"
New-Item -ItemType Directory -Force -Path $folder | Out-Null
python -B benchmarks/reuse/workbench_files.py $cases "$checked/formo.exe" "$checked/examples/measure_open.exe" --prepare --previous $previous > "$folder/fixtures.jsonl"
python -B benchmarks/reuse/workbench_files.py $cases "$checked/formo.exe" "$checked/examples/measure_open.exe" > "$folder/checked.jsonl"
python -B benchmarks/reuse/workbench_files.py $cases "$borrowed/formo.exe" "$borrowed/examples/measure_open.exe" > "$folder/borrowed.jsonl"
python -B benchmarks/reuse/summary.py $out --only index workbench_open optimization
```

主指标是自动格式 5,001 件阵列的 `column-grid.file_query`。每次对比输入和参考文件 SHA-256、重建后完整编码、查询数量、首个 ID 和材质数。内存打开、含读盘的查询、CLI 端到端、工作台会话打开单计。[业务测试](../../tests/test_formo_model_files.py)另查非默认单位、插件字段、镜像、失败回滚、真实 WASM、MCP 和撤销重做。

## 图层保护和批内筛选

[测量脚本](layer_state.py)共用 [Agent 会话](agent.py) 与 [5,000 件阵列](placements.py)。按顺序在 `8fdd0086`、`3d6e46d1`、`088ef85f` 和最后一版应用[较大分批补丁](../results/reuse/layer-state-1/block.patch)的隔离验证副本上实测。对应文件名为 `controls`、`flags`、`compact`、`block`。使用对应 release 的 CLI、工作台扩展和 WASM，设置 `FORMO_CLI`、`FORMO_WALL_WASM`、`FORMO_LEVELS_WASM`。新建输出目录。

```powershell
New-Item -ItemType Directory -Force -Path "$out/layer-state-1" | Out-Null
$env:FORMO_AUDIT_RUNS = '9'
$env:RAYON_NUM_THREADS = '1'
$label = 'compact'
python -B benchmarks/reuse/layer_state.py > "$out/layer-state-1/$label.jsonl"
# 四份记录备齐后
python -B benchmarks/reuse/summary.py $out --only index layer_state optimization
```

`live.select` 的时间包含两次查询和两次状态切换。共用主指标、相同文档、相同指令和次数，结果中只归一化新建 ID。确认层表、成员、原型、选中组、事件、预览、权限和撤销的[专项测试](../../tests/test_formo_model_layer_state.py)与完整命令计时分开。

## 批量更新材质

[palette.py](palette.py) 在同一个 768 段圆柱的 5,000 个摆放上分配 20 种材质，每种 250 件。使用各版本对应的 Python 工作台、release 扩展、`FORMO_CLI` 与 `FORMO_WALL_WASM`。在独立验证副本中分别运行 `ec8d932d`、`2390b277`、`2b387b70`，输出标签依次为 `separate`、`shared`、`lazy`。

```powershell
New-Item -ItemType Directory -Force -Path "$out/palette-1" | Out-Null
$env:FORMO_AUDIT_RUNS = '9'
$env:RAYON_NUM_THREADS = '1'
$label = 'lazy'
python -B benchmarks/reuse/palette.py > "$out/palette-1/$label.jsonl"
# 三份测量齐全后
python -B benchmarks/reuse/summary.py $out --only index palette optimization
```

主指标是工作台整批 20 色 `live.many`。分别实测一种颜色、全部颜色和第 20 项缺失的响应。建模和分配初始材质、后验查询、撤销以及重做在计时外。比较结果、引用、资源变化、错误步骤与历史。首轮预热不计入九次，延迟构建的首触成本不从这里推算。面、边、容器、组件、文件和失败恢复见[材质测试](../../tests/test_formo_model_color.py)。

## 大材质表的原生文件读写

沿用[真实工作台文件](workbench_files.py)，用 `--palette` 给同一阵列循环分配 1、20、1,000 种纯色材质。生成与核验每个实例、材质表顺序和规范重编码后，再计时。输入使用 `1224023a` 工作台及该版扩展。分别编译该版、`fcf66f32` 与后者加[通道查表补丁](../results/reuse/palette-files-1/channel.patch)的 CLI 和 [measure_open](../../rust/formo_cli/examples/measure_open.rs)，标签依次为 `linear`、`ordered`、`channel`。每次切换版只替换原生程序。

```powershell
cargo build --locked --release --manifest-path rust/Cargo.toml -p formo --bin formo --example measure_open
$dir = "$out/palette-files-1"
New-Item -ItemType Directory -Force -Path $dir | Out-Null
$env:FORMO_AUDIT_RUNS = '9'
$env:RAYON_NUM_THREADS = '1'
$cli = "$cargoTarget/release/formo.exe"
$reader = "$cargoTarget/release/examples/measure_open.exe"
# 在基线生成一次
python -B benchmarks/reuse/workbench_files.py $cases $cli $reader --palette --prepare > "$dir/fixtures.jsonl"
$label = 'linear'
python -B benchmarks/reuse/workbench_files.py $cases $cli $reader --palette > "$dir/$label.jsonl"
# 三份记录齐备后
python -B benchmarks/reuse/summary.py $out --only index palette_files optimization
```

`$cases` 指定新的样本目录。主指标 `catalog.save` 是已打开的千色文档编码至内存的时间，包含几何、所有实例和完整材质表。逐次对比每个字节，开档和写磁盘不在该项内。另列内存重开、读盘查询、启动原生 CLI 和工作台重开查询。

## 工作台选择整组上色

复用[对象菜单基准](group_menu.py)。`7941e8db` 在原菜单测 `prior`，`868d0682` 在统一事务测 `shared`，`51a41d81` 复用组索引和图层检查后测 `layers`。每版搭配对应的 release 扩展。

```powershell
$dir = "$out/paint-menu-1"
New-Item -ItemType Directory -Force $dir | Out-Null
$env:FORMO_AUDIT_RUNS = '9'
$env:RAYON_NUM_THREADS = '1'
# 按版本依次运行
python -B benchmarks/reuse/group_menu.py prior --paint > "$dir/prior.jsonl"
python -B benchmarks/reuse/group_menu.py shared --paint --events > "$dir/shared.jsonl"
python -B benchmarks/reuse/group_menu.py layers --paint --events > "$dir/layers.jsonl"
python -B benchmarks/reuse/summary.py $out --only index menus optimization
```

`array.paint` 给 1,000 个顶层实例逆序上色，请求故意重复第一个 ID。每次核对成员、坐标变换、独立材质字典、活动层和共享面，再撤销、重做和再次撤销。两版统一事务还须按顺序返回四个事件。

## 多构件预览

[`previews.py`](previews.py) 逐次比较 ID 顺序、视角、尺寸和完整 PNG 的摘要。使用 `be518fce` 的 `first` 和 `8c7f5d9d` 的 `reserved`，分别编译并配置同版 release 扩展、CLI、建模及检查插件。两个 MCP 会话都额外执行检查插件。脚本结束会将创建的对象撤销，检查期间版本保持不变。

```powershell
$dir = "$out/previews-1"
New-Item -ItemType Directory -Force $dir | Out-Null
$env:FORMO_AUDIT_RUNS = '9'
$env:RAYON_NUM_THREADS = '1'
$env:FORMO_CLI = "$cargoTarget/release/formo.exe"
$env:FORMO_WALL_WASM = "$cargoTarget/wasm32-unknown-unknown/release/formo_wall.wasm"
$env:FORMO_INSPECTOR_WASM = "$cargoTarget/wasm32-unknown-unknown/release/formo_inspector.wasm"
$label = 'first'
python -B benchmarks/reuse/previews.py > "$dir/$label.jsonl"
# 两版文件齐备后
python -B benchmarks/reuse/summary.py $out --only index previews optimization
```

每组创建一根 48 段柱与 8 × 8 阵列，图像均为 256 像素。主指标 `live.iso` 是工作台按共享定义和原点范围选取 64 根柱并返回轴测 PNG 的完整调用。显式两件的四视图、64 件顶视图和预期数量少一件的拒绝路径分开记录。运行时要使用绝对路径或确保工作目录为仓库根目录。

## 工作台移动共享实例

仍使用[对象菜单基准](group_menu.py)。主指标 `array.move` 在工作台逆序移动 1,000 个实例，混合场景另有 5,000 条未选边和 32 个选中实例。每次只计移动命令，之后对照原矩阵和预期矩阵、材质、图层、选择顺序、相同网格及每次历史动作。输入故意包含重复 ID。按版本配套构建扩展，`8f3512ef` 对应 `prior`，`49e7ea80` 对应 `shared`，`ff323337` 对应 `rows`。

```powershell
$dir = "$out/move-menu-1"
New-Item -ItemType Directory -Force $dir | Out-Null
$env:FORMO_AUDIT_RUNS = '9'
$env:RAYON_NUM_THREADS = '1'
# 各个版本分别运行相应一行
python -B benchmarks/reuse/group_menu.py prior --move > "$dir/prior.jsonl"
python -B benchmarks/reuse/group_menu.py shared --move --events > "$dir/shared.jsonl"
python -B benchmarks/reuse/group_menu.py rows --move --events > "$dir/rows.jsonl"
python -B benchmarks/reuse/summary.py $out --only index menus optimization
```

## 布尔后的有序轮廓恢复

在 `78713030` 和 `64c3a898` 分别使用配套 release 扩展和 Python 源码，Windows x64、Python 3.14.3、`RAYON_NUM_THREADS=1`、`QT_QPA_PLATFORM=offscreen`、`FORMO_AUDIT_RUNS=9`。按原版、迁移版、迁移版、原版顺序各运行一次 `python -B benchmarks/reuse/contours.py`，标准输出分别保存到全新目录的 `contours-1/{prior,walk,replay-walk,replay-prior}.jsonl`。每组保留预热之后 9 个样本。按 `python -B benchmarks/reuse/summary.py <目录> --only contours` 校验 48 项、5 个拒绝案例并生成 `contours.tsv`。主指标为 `dense_768.command`。响应编码与重建为独立的完整样本。

[隔离验证包](../results/reuse/gates/outlinecycles.zip)含 rust-anything 脚手架所需的输入和已复核的算法。新建验证工作区，令 `LAB` 指向该目录，`REPO` 指向项目，`u=$LAB/units/outlinecycles`、`c=$u/rust/outlinecycles-rs`。把 `outlinecycles.py`、`RULES.md` 分别放在 `$u` 和 `$u/rust`，输入和三个辅助脚本放在 `$LAB/units`，将项目根与 `$u` 加入 PYTHONPATH。额外输入可直接用包中的 `outlinecycles-inputs.jsonl`，也可在原版用 `outlinecycles_cases.py` 提取。在新目录依次执行以下命令，record 完成后再将包中的 `src/port.rs` 放入脚手架的同名位置。

```powershell
rust-anything bridge "$u" outlinecycles.py --end-state scaffold --allocator rusty_alloc
rust-anything record "$c" --count 350 --messages --inputs "$env:LAB/units/outlinecycles-inputs.jsonl"
# 在此放入经过复核的 src/port.rs
rust-anything build "$c"
rust-anything diff "$c"
rust-anything gate "$c"
rust-anything fuzz "$c" --cases 650 --seed 614616
rust-anything shadow "$c"
python -B "$env:LAB/units/outlinecycles_shadow_test.py"
```

原始录制保留在独立验证目录，`recording.sha256` 记录其校验值。包中 `observations.jsonl` 只供复查，省去本机输入路径，不用它替代原始录制。正式扩展另验，将原版的 `formats/fuse.py` 原样放到 `$LAB/units/fuse_78713030.py`，用迁移版运行 `python -B "$env:LAB/units/outlinecycles_direct.py"` 和 `python -B -m pytest tests/test_fuse.py`。

## 批量净距检查

[入口脚本](clearances.py)沿用五个隔离会话，在两种 MCP 中同时核对真实 WASM 检查插件。每个会话共享一个 1 m 立方体，在 X、Y 轴按 1.5 m 间隔各摆放 8 个。原型位于阵列之外。按摆放原点和原型筛 64 个对象，在 2,016 对里选出净距不超过 500 mm 的 112 对。用二维格点独立算出每对表面净距，逐个核对对象、顺序、距离、容差、页长及总数。另测显式双选、第二页、全不命中、全部命中和错误件数。检查不修改版本和历史，结束时撤销建模事务。

使用该版配套的 release 扩展、CLI 和 WASM，设置 `FORMO_CLI`、`FORMO_WALL_WASM`、`FORMO_INSPECTOR_WASM`，使用 `RAYON_NUM_THREADS=1`、`FORMO_AUDIT_RUNS=9`、`QT_QPA_PLATFORM=offscreen`。独占测试客户端运行 `python -B benchmarks/reuse/clearances.py`。保留每版标准输出到 `clearances-1/<版本>.jsonl`，主指标为 `live.grid`。首次运行预热，每组再取 9 个完整请求。请求外准备模型并校验结果。用 `python -B benchmarks/reuse/profile_clearances.py` 在独立进程跟踪 `repeated` 与 `rows` 两版的实际宿主调用，另存 `calls-<版本>.jsonl`，不计入速度。运行 `python -B benchmarks/reuse/summary.py <目录> --only clearances` 校验。

版本依次为 `scan`（`6c1b6128`，每对调用一次 Sculta），`bounds`（`350ceb4a`，相对包围盒），`repeated`（`c0cf9a4e`，重复摆放），`rows`（`f98cfea0`，复用筛选结果），`cost`（`edc74e27`，方向相关的量测缓存）。调用跟踪使用 `f98cfea0` 的脚本和对应版本的扩展，均为真实工作台对象。

## 工作台整组旋转

在 `b8d16aa0` 运行 `python -B benchmarks/reuse/group_menu.py prior --rotate`，在 `0a9a3a81` 和[另一种矩阵传输试验](../results/reuse/rotate-menu-1/columns.patch)分别运行 `python -B benchmarks/reuse/group_menu.py shared --rotate --events` 和 `python -B benchmarks/reuse/group_menu.py columns --rotate --events`。保留原始输出至 `rotate-menu-1` 下对应标签的 JSONL 文件。使用对应 release 扩展，设置项目根为 PYTHONPATH、`QT_QPA_PLATFORM=offscreen`、`FORMO_AUDIT_RUNS=9` 和 `RAYON_NUM_THREADS=1`。

一致性检查另跑 `python -B benchmarks/reuse/check_turns.py`，为后两版各保存一份 `check-<标签>.jsonl`。不计时，固定种子 4061145，逐个检查旋转、逆向和重放矩阵，保持共享网格及对象身份。首版未提供对应修订事件，只对两版同等事件能力的 `array.rotate` 使用停止规则。

## 自由边和轴网

使用 `db525a95`（checked）、`c298d198`（ordered）、`dc08222c`（compact）的配套 release CLI、扩展、示例插件和[测量脚本](linework.py)。设置 `FORMO_CLI`、`FORMO_WALL_WASM`、`FORMO_LEVELS_WASM`、`QT_QPA_PLATFORM=offscreen`、`RAYON_NUM_THREADS=1` 和 `FORMO_AUDIT_RUNS=9`。每版独占客户端运行 `python -B benchmarks/reuse/linework.py`，把标准输出保存到 `linework-1/<版本>.jsonl`。三份齐备后执行 `python -B benchmarks/reuse/summary.py <目录> --only linework`。

工作台 `live.grid` 为主指标，包含提交和一次量测。沿两轴各布置 128 个间距 3 m 的站点，形成 508 个顶点和 256 条边。比较五个直接入口与两条真实 WASM 链路。另测单条斜线、4,095 段空间折线、创建盒子后遇到反向重复边的整批回滚。每组 1 次预热，再测 9 次。计时外检查已提交网格、孤边数、版本及原 ID 的撤销、重做和再次撤销。摘要只归一化新分配的对象 ID。

## 按页读取有向边

运行[边查询对照](edge_pages.py)。每版独占客户端，使用对应版本的 release 扩展、CLI 和 WASM，设置 `FORMO_CLI`、`FORMO_WALL_WASM`、`FORMO_INSPECTOR_WASM`、`RAYON_NUM_THREADS=1`、`FORMO_AUDIT_RUNS=9` 和 `QT_QPA_PLATFORM=offscreen`。用 `python -B benchmarks/reuse/edge_pages.py` 将各版输出保留为 `edge-pages-1/<版本>.jsonl`。版本依次为 `5d44e0f0`（rows）、`339d4c3f`（borrow）和 `8fb9bf22`（names）。运行 `python -B benchmarks/reuse/summary.py <目录> --only edge_pages` 复核。

每个会话先建立 768 段圆柱、镜像实例、立方体和 4,095 段折线。主指标 `live.tail` 为工作台读取镜像实例第 2,204 至 2,303 号边的整次调用。另测单盒、一次请求读取 10 页、折线尾页和错误偏移。每组预热 1 次后测 9 次。计时外核对端点、顶点共用、弦长、曲线、隐藏和柔化标记、相邻面数、调用前后的文档版本及撤销。比较各入口的完整结果摘要，仅替换不同文档分配的新对象 ID。

## 既有线框成面和拉伸

首版为 `cf875668`（cycle），候选在首版应用[保留的补丁](../results/reuse/fill-1/indices.patch)（indices）。每版使用配套的 release CLI、扩展与 WASM，设置 `FORMO_CLI`、`FORMO_WALL_WASM`、`QT_QPA_PLATFORM=offscreen`、`RAYON_NUM_THREADS=1` 和 `FORMO_AUDIT_RUNS=9`。独占客户端运行 `python -B benchmarks/reuse/lift.py --fill`，将各版输出保存到 `fill-1/<版本>.jsonl`。用 `python -B benchmarks/reuse/summary.py <目录> --only fill_profiles` 复核。

[测试](lift.py)交替反转边方向，再以 38171 打乱顺序。先创建纯线组，另一次事务成面、拉伸 250 mm、量测并检查。主指标 `live.many` 含工作台处理 32 组带双孔轮廓的完整提交。另测单组、32 孔、512 条边和末步对已拉伸组再次成面触发的回滚。每组预热一次再测九次。计时外核对 ID、图层、材质、体积、文档版本、预览、撤销与重做。

## 资源包与文档库

用 [bundles.py](bundles.py) 在一次性文档中导入 95 份不同的窗框轮廓与一个引用它们的标准层。首版 `ca1cdcec`（catalog），优化版 `dd151947`（checked）。按版本构建 release CLI、扩展及三个 WASM 模块，设置 `FORMO_CLI`、`FORMO_WALL_WASM`、`FORMO_INSPECTOR_WASM`、`FORMO_LEVELS_WASM`、`QT_QPA_PLATFORM=offscreen`、`RAYON_NUM_THREADS=1` 和 `FORMO_AUDIT_RUNS=9`。每版独占客户端，运行 `python -B benchmarks/reuse/bundles.py`，保存标准输出到 `bundles-1/<版本>.jsonl`。运行 `python -B benchmarks/reuse/summary.py <目录> --only bundles` 复查。

主指标 `live.import` 包含空库首次安装的工作台完整调用。另测只检查、同版本全部跳过、末步找不到根资源的几何与资源回滚、按依赖导出。每组预热一次再测九次。计时外检查元数据、原始字节、版本冲突、回滚和撤销重做。固定输入包与原始载荷，只取最快有效整次。

## 批量射线拾取

按版本构建 release CLI、扩展与三个 WASM 模块，设置 `FORMO_CLI`、`FORMO_WALL_WASM`、`FORMO_INSPECTOR_WASM`、`FORMO_LEVELS_WASM`、`QT_QPA_PLATFORM=offscreen`、`RAYON_NUM_THREADS=1` 和 `FORMO_AUDIT_RUNS=9`。四版依次是 `55111a8e`（linear）、`5de361da`（tree）、`0a73482f`（blocks）、`39deee5e`（scratch）。每版独占客户端运行 `python -B benchmarks/reuse/rays.py`，输出到 `rays-1/<版本>.jsonl`。运行 `python -B benchmarks/reuse/summary.py <目录> --only rays` 复核。

[程序](rays.py)在一次性会话创建带孔楼板、地面、768 段圆柱和 64 个共用定义的立方体。主指标 `live.dense` 为工作台向圆柱发出 256 条射线的完整请求，含本批投影、建索引、求交和返回结果。另测一条射线、孔洞四条、共享实例 64 条、第三条方向无效。各组预热一次再测九次，计时外核对文档版本、几何、空命中、错误位置、撤销和完整回包摘要。仅将不同文档的新对象 ID 替换成相同的序号。

## 三维直角摆放

用 [axes.py](axes.py) 复用批量编辑的 5,000 件共享柱网，绕世界 X 轴通过 [1000, −2000, 3000] mm 的直线转 90°。主指标 `live.all` 为工作台完整事务。另测 128 件逐步和显式列表、500 件整层、改层上色再旋转、末项计数不符的回滚。计时后核对全部变更 ID、抽查位置、层、材质、原型与手性，再撤销和重做。首版 `476313f9`（frame）、复用矩阵 `3ef1ec1e`（shared）。同版本 release CLI、扩展和示例插件，设置 `FORMO_CLI`、`FORMO_WALL_WASM`、`QT_QPA_PLATFORM=offscreen`、`RAYON_NUM_THREADS=1` 和 `FORMO_AUDIT_RUNS=9`。独占客户端执行 `python -B benchmarks/reuse/axes.py`，将输出保存到 `axes-1/<版本>.jsonl`。

独立几何检查使用上文的 OCCT 验证环境。运行 `python -B benchmarks/reuse/axis_step.py <release版formo> <新的临时目录>`，输出为 `axis-step/readback.jsonl`。每份 STEP 预热一次，再读九次。检查一个有效实体、曲面类型及数量、体积、质心和无形状容差扩张的包围盒。仅对读回阶段计时。运行 `python -B benchmarks/reuse/summary.py <目录> --only axes` 一起复核命令和读回结果。

## 工作台绕 X 和 Y 轴旋转

使用 `3ef1ec1e` 的工作台与扩展搭配当前测试脚本运行 `python -B benchmarks/reuse/group_menu.py prior --tilt`。改用 `d3880da5` 运行 `python -B benchmarks/reuse/group_menu.py shared --tilt --events`。设置 `PYTHONPATH` 包含项目根和对应的 release 扩展，`QT_QPA_PLATFORM=offscreen`、`FORMO_AUDIT_RUNS=9`、`RAYON_NUM_THREADS=1`。保存结果到 `tilt-menu-1/prior.jsonl` 和 `tilt-menu-1/shared.jsonl`。用 `python -B benchmarks/reuse/check_turns.py --tilt` 另存 `check-shared.jsonl`。运行 `python -B benchmarks/reuse/summary.py <目录> --only menus` 复核。逐个检查实际正逆变换和历史重放，选择中的重复 ID 只执行一次。

## 无界面 MCP 保存

使用同一台 Windows 主机、同一目录所在卷、Rust release、`RAYON_NUM_THREADS=1` 和 `FORMO_AUDIT_RUNS=9`。设置 `FORMO_CLI` 和 `FORMO_WALL_WASM` 分别指向对应版本的原生程序和插件。依次测 `89c9ce63`（staged）、`7bfaa444`（streamed）以及在后者应用 [blocks.patch](../results/reuse/native-save-1/blocks.patch) 的实验版本（blocks）。使用本次的脚本。每次传入全新的私有实验目录，将输出分别保存在 `native-save-1/<版本>.jsonl` 和 `native-save-1/limit-<版本>.jsonl`。示例使用 PowerShell，`$scratch` 为现有的实验根目录。

```powershell
$version = "streamed"
python -B benchmarks/reuse/native_save.py "$scratch/save-$version" $version
python -B benchmarks/reuse/save_limit.py "$scratch/limit-$version" $version
python -B benchmarks/reuse/summary.py benchmarks/results/reuse --only native_save optimization
```

每次均启动新进程，先预热一次。成功场景从发起保存请求到取得解码后的回执计时，同时用外层计时覆盖进程启动、插件加载、查询、实际建模和保存。保存后检查文件长度、稳定 ID、原型数量、摆放顺序与规范化摘要，退出后以另一个原生进程重开并复查末件和图层。仅把每次新建的 IFC 命名空间与对象 ID 替换成位置占位符。超限场景先按 48 批创建 192 根 2,048 段圆柱，再单独测保存拒绝，检查版本、文件和撤销重做。该场景不参与正常保存加速比。

## 已有构件改高

在相同 Windows 环境使用本目录的 `python -B benchmarks/reuse/lift.py --resize`，把输出分别保存在 `height-1/<版本>.jsonl`。依次使用 `160a7be6`（checked）、`2a5c67f6`（shape）、`9467a4c1`（adjacency）、`dbae2812`（reference）的工作台、对应 release 扩展、原生程序与示例 WASM。设置 `PYTHONPATH` 包含仓库根和对应扩展，`FORMO_CLI`、`FORMO_WALL_WASM` 指向构建物，`QT_QPA_PLATFORM=offscreen`、`RAYON_NUM_THREADS=1`、`FORMO_AUDIT_RUNS=9`。保持单一测试客户端。用 `python -B benchmarks/reuse/summary.py benchmarks/results/reuse --only heights optimization` 复核。

先创建带材质和图层的构件。第二个事务逐件执行 `set_height`、`measure` 和 `inspect`，把原高 2 m 改到 250 mm。计时为收到完整响应的单次调用。另核验预览、校验、体积、闭合性、对象身份、版本冲突、撤销与重做。两种 MCP 都另跑等价的 `formo.example.set_heights`。失败样本在 32 件编辑之后追加一次零高度修改，核验所有原有构件和版本。主场景是工作台直连的 8 根独立 768 段圆柱。

## 捕捉原始边和顶点

用本版的 `python -B benchmarks/reuse/snap.py` 依次测 `424237b3`（direct）、`92639a3a`（tree）、`3882fb78`（region），标准输出分别保存在 `snap-1/<版本>.jsonl`。固定 Windows 主机、每版对应的工作台、release CLI 与扩展。设置 `FORMO_CLI`、`FORMO_WALL_WASM` 和 `FORMO_INSPECTOR_WASM`，将扩展目录与项目根加入 `PYTHONPATH`。设置 `FORMO_AUDIT_RUNS=9`、`RAYON_NUM_THREADS=1`、`QT_QPA_PLATFORM=offscreen`。用 `python -B benchmarks/reuse/summary.py benchmarks/results/reuse --only snaps optimization` 核对。

先创建带孔楼板、交叉轴线、768 段圆柱、512 条独立线段和 64 个共享摆放。每组先预热一次，再测从发起单次查询到完整响应解码。除单点外，两个 MCP 入口都另测 WASM 命令。主场景为工作台直连的 256 个探针查询圆柱表面真实分段。每次核对参数、指向的原始边、坐标距离和未命中。仅按创建次序规范化对象 ID，比较全部结果摘要。跨越孔洞、独立交叉、精度、撤销重做、紧贴容差及索引顺序另见[正确性测试](../../tests/test_formo_model_snap.py)。

## 工作台与绑定 MCP 的模型信息

在 Windows 固定 `RAYON_NUM_THREADS=1`、`QT_QPA_PLATFORM=offscreen`、`FORMO_AUDIT_RUNS=9`，设置对应的 `FORMO_CLI`、`FORMO_WALL_WASM`，在 `PYTHONPATH` 中指定各自的 release 扩展与项目根。用当前版 `python -B benchmarks/reuse/takeoff.py` 依次测 `70105d13`（prior）、`5a25a4e8`（rows）、`7046497f`（faces）和 `de12416c`（ordered），输出分别保存在 `takeoff-1/<版本>.jsonl`。只用一份空白测试文档，工作台直连关闭后启动回环服务，绑定的原生 MCP 连接同一服务。

建立带孔楼板、901 个长方体、101 个 128 段圆柱、65 份含 256 条边的折线。除单块板外，各组均为一个共享原型。先实际创建并预热，再测取得完整报告的单次耗时，检查历史与图元计数，撤销还原。MCP 查询为 `query_model`。所有版本逐字段摘要相同，桌面直连和 HTTP 还核对位置和 CSV。用 `python -B benchmarks/reuse/summary.py benchmarks/results/reuse --only takeoff optimization` 核对 432 次。在迁移版用 `python -B benchmarks/reuse/check_takeoff.py <原版的plugins/model_info.py>` 独立比较示例别墅、空模型和 106 个组合场景。

### 统计归约的隔离验证

[rust-anything 5.3.1 验证包](../results/reuse/gates/takeoffrows.zip)记录原版在模型信息中按摆放与面顺序累加的部分。与正式扩展分开验证。先在全新实验根目录下建立 `units/takeoffrows/rust`。把包内的 `takeoffrows.py` 放到 `units/takeoffrows`，把 `RULES.md` 放入其中的 `rust`。将三份辅助脚本和输入放在 `units`，也可以在新的目录里先运行 `takeoffrows_cases.py` 生成输入。令 `LAB` 指向实验根目录，`PYTHONPATH` 包含 `$u`、项目根与对应的正式扩展。

```powershell
$u = "$env:LAB/units/takeoffrows"
$c = "$u/rust/takeoffrows-rs"
rust-anything analyze "$u" --json
rust-anything bridge "$u" takeoffrows.py --end-state scaffold --allocator rusty_alloc
rust-anything record "$c" --count 350 --messages --inputs "$env:LAB/units/takeoffrows-inputs.jsonl"
# 此处把包内 src/port.rs 放到隔离脚手架的同名位置
rust-anything build "$c"
rust-anything diff "$c"
rust-anything gate "$c"
rust-anything fuzz "$c" --cases 700 --seed 161222
rust-anything shadow "$c"
python -B "$env:LAB/units/takeoffrows_shadow_test.py"
python -B "$env:LAB/units/takeoffrows_direct.py"
```

原始录制留在实验目录。包中 `recording.sha256` 对应未改动的录制，`observations.jsonl` 省去本机路径，复测须重新录制。首次 gate 的临时桥接包装位于测试模块之后，Clippy 拒绝。调整顺序后通过 `checked-gate`。影子验证重放同一组扩展语料，不能将它计为额外模型。独立复核范围是有符号 64 位计数和已计算世界面积的顺序归约。正式绑定另测越界、算术溢出、非有限面积及未引用行。

## 汇总选中构件

用本版的 `python -B benchmarks/reuse/totals.py` 依次运行 `ede1a5c7`（direct）和 `f69f5b25`（pages），标准输出写入 `totals-1/<版本>.jsonl`。各自使用同一 Windows 上的 release CLI、工作台和扩展，显式设置 `FORMO_CLI`、`FORMO_WALL_WASM`、`FORMO_INSPECTOR_WASM` 和包含扩展与项目根的 `PYTHONPATH`。固定 `RAYON_NUM_THREADS=1`、`QT_QPA_PLATFORM=offscreen`、`FORMO_AUDIT_RUNS=9`。执行 `python -B benchmarks/reuse/summary.py benchmarks/results/reuse --only totals optimization` 核对。

一次事务创建[带孔楼板与基准线](../../examples/model/summarize.json)、64 面独立墙及[共享柱阵列](../../examples/model/column-grid.json)。每种查询在同一入口先预热一次，再测 9 次完整请求和解码。五入口均测单墙、64 面墙、混合选集、东区 5,000 根柱及第 65 个独立分析对象被拒绝的情况。两个 MCP 入口再经 `formo.inspect.totals` 各测五组。主场景为工作台直连 `live.columns`。核对完整结果摘要、世界范围、逐件加总的分段表面积与体积、原始点边面数量、错误位置和不变的版本。计时外核对撤销。另见[跨宿主测试](../../tests/test_formo_model_totals.py)。

## 整份组件定义改高

在 Windows 上依次切换到 `18318cef`（staged）和 `65e52863`（members）的工作台，均使用前一版本的 release CLI、扩展和插件，Rust 源码相同。设置 `FORMO_CLI`、`FORMO_WALL_WASM`、`RAYON_NUM_THREADS=1`、`QT_QPA_PLATFORM=offscreen`、`FORMO_AUDIT_RUNS=9`，将扩展与对应项目根放入 `PYTHONPATH`。执行本版 `python -B benchmarks/reuse/definition.py`，输出写入 `definition-1/<版本>.jsonl`。用 `python -B benchmarks/reuse/summary.py benchmarks/results/reuse --only definitions optimization` 复核。

先建单墙、64 份双天井楼板或同一份 768 段圆柱的 5,001 个摆放。通过末件的 ID 将整份定义沿局部 +Z 改至 3.5 m。主场景为 `live.columns` 的单次提交及完整回包，每组预热 1 次后测 9 次。两个 MCP 入口另测 `formo.example.set_component_height`。每次计时外核对所有更新 ID、逐件汇总、两端的世界范围、末件属性、撤销、重做及再次撤销。失败对照在改完 64 块板后提供错误件数，要求整个批次不发布结果。另见[分离、权限、文件及提交失败测试](../../tests/test_formo_model_component_height.py)。

## 对象的隐藏和锁定

按顺序构建 `7a4630ec`（flags）、`47ab290d`（delta）、`e83b153e`（fields）和 `e36a991e`（borrow）。设置对应 release 的 `FORMO_CLI`、`FORMO_WALL_WASM`、`PYTHONPATH`（扩展与项目根），以及 `RAYON_NUM_THREADS=1`、`QT_QPA_PLATFORM=offscreen`、`FORMO_AUDIT_RUNS=9`。在 Windows 下将本版 `python -B benchmarks/reuse/object_state.py` 的输出保存到 `object-state-1/<版本>.jsonl`。用 `python -B benchmarks/reuse/summary.py benchmarks/results/reuse --only object_flags optimization` 核对。

先建[柱网](../../examples/model/column-grid.json)，沿用首件和 5,000 个共享摆放，分别隐藏一件、按 ID 锁定 128 件、按位置隐藏一层 500 件、按东区锁定 5,000 件、按自身标记解锁 5,000 件，并在第二个目标受保护时触发拒绝。主场景为工作台直连 `live.lock`。每组预热一次，取九次完整应用与回包中的最快有效样本。每次计时外检查预览、事件全部 ID、首中末件与原件的状态、筛选总数及撤销。另验重做及再次撤销。两个 MCP 入口用 `formo.example.object_state` 重复五个成功场景。见[文件与整批提交测试](../../tests/test_formo_model_object_state.py)。

## 工作台菜单隐藏和锁定

依次检出 `e36a991e`、`078ab577`、`fae1b71e` 对应的工作台和 release 扩展。将它们放入 `PYTHONPATH`，设置 `RAYON_NUM_THREADS=1`、`QT_QPA_PLATFORM=offscreen`、`FORMO_AUDIT_RUNS=9`。用本版脚本在各自环境执行对应行，并单独运行最后一行。保存标准输出到 `flags-menu-1/<版本>.jsonl` 和 `flags-menu-1/check-<版本>.jsonl`。

```sh
python -B benchmarks/reuse/group_menu.py prior --flags
python -B benchmarks/reuse/group_menu.py shared --flags --events
python -B benchmarks/reuse/group_menu.py access --flags --events
python -B benchmarks/reuse/flag_snapshots.py
```

四种命令均选中逆序 ID 并重复第一项。测量工作台命令入口至版本更新的整次耗时，包含权限、历史和变更，排除截图、HTTP 与视口更新。对比共同的对象、几何、材质、选择和历史，已有事件的版本另核对每次回放的版本与 ID 顺序。主场景为 `array.hide`。单独用 cProfile 核对含 5,000 条散边时读取整份网格回滚快照的次数。运行 `python -B benchmarks/reuse/summary.py benchmarks/results/reuse --only menus optimization` 汇总。

## 按层读取嵌套摆放

依次构建 `2aecf179`（nodes）、`1f5b7d78`（packed）的 release CLI、插件及扩展。在 Windows 为每版设置 `FORMO_CLI`、`FORMO_WALL_WASM`、`FORMO_INSPECTOR_WASM`、`PYTHONPATH`（扩展与项目根）、`RAYON_NUM_THREADS=1`、`QT_QPA_PLATFORM=offscreen`、`FORMO_AUDIT_RUNS=9`。令 `FORMO_HIERARCHY_FILE` 指向实验目录内同一个初始不存在的 `.fm`，脚本首次从[双层文件](../../examples/model/assembly.fm)生成 50 层、5,000 根柱的工作台工程。后续沿用同一文件。使用本版 `python -B benchmarks/reuse/hierarchy.py`，将标准输出存入 `hierarchy-1/<版本>.jsonl`，用 `python -B benchmarks/reuse/summary.py benchmarks/results/reuse --only hierarchy optimization` 核对。

主场景是工作台直连 `live.level` 读取最后一层 100 根柱及其完整属性。各组预热 1 次，分别测 9 次单次请求至读完回包。开文件、心跳、Qt `iter_placements` 基准计算和逐项核验放在计时外。每次核对父子 ID、顺序、子件数、组件、材质、图层、锁定、隐藏和两个坐标系。错误场景先改楼名，再传其他楼层的子件 ID，确认整批无结果、无事件且楼名与版本不变。两个 MCP 入口另测四种单页 WASM 查询。[功能回归](../../tests/test_formo_model_hierarchy.py)包括重开、权限、错层、重做和预算。

## 跨层共享组件的文件读写

以 `1f5b7d78` 的 CLI 复现旧版拒绝，使用 `a91c002d` 的工作台及 release 扩展准备样本。针对 `a91c002d`（links）与 `40358318`（direct）分别编译 `cargo build --locked --release --manifest-path rust/Cargo.toml -p formo --bin formo --example measure_open`。将各自的 `formo.exe`、`measure_open.exe` 及对应示例 WASM 放进单独目录。保持相同的工作台、Python 与扩展。用本版脚本执行以下 PowerShell 命令。各输出采用空闲路径，`$cases` 为同一个实验目录，`$dir` 对应 `mixed-files-1`。

```powershell
$env:FORMO_AUDIT_RUNS='9'
$env:RAYON_NUM_THREADS='1'
$env:QT_QPA_PLATFORM='offscreen'
$env:FORMO_WALL_WASM="$links/formo_wall.wasm"
$env:FORMO_CLI="$links/formo.exe"
python -B benchmarks/reuse/mixed_files.py $cases $env:FORMO_CLI "$links/measure_open.exe" --prepare $previous > "$dir/fixtures.jsonl"
python -B benchmarks/reuse/mixed_files.py $cases $env:FORMO_CLI "$links/measure_open.exe" > "$dir/links.jsonl"
$env:FORMO_CLI="$direct/formo.exe"
python -B benchmarks/reuse/mixed_files.py $cases $env:FORMO_CLI "$direct/measure_open.exe" > "$dir/direct.jsonl"
python -B benchmarks/reuse/summary.py benchmarks/results/reuse --only mixed_files optimization
```

生成时用工作台的 `download` 保存，核对每根子柱与顶层实例的原型号。解码工作台原件及原生重编码，要求完整内容相等。每次测量再与已核对的原生输出逐字节比较。主场景 `many.save` 是编码一份含 500 个跨层共享定义的完整文件至内存。其余各项分别为内存重建、读盘至首次查询完成、CLI 新进程往返与工作台打开并查询。每组预热 1 次再测 9 次，包含原始样本和进程内存。[分离及历史](../../tests/test_formo_model_mixed_definitions.py)单独验证。

## 嵌套组的量测与变换

分别构建 `ed2e4df3`（group）、`5a460ec4`（mesh）、`75450d8c`（keys）的 release CLI、示例插件和扩展。沿用[按层读取](#按层读取嵌套摆放)的环境变量与同一对输入文件，运行本版 `python -B benchmarks/reuse/assemblies.py`，输出到 `assembly-move-1/<版本>.jsonl`。用 `python -B benchmarks/reuse/summary.py benchmarks/results/reuse --only assembly_moves optimization` 核对。

在工作台按真实矩阵逐顶点求六根柱和五千根柱的范围，记录父组及末件姿态。每条计时是热会话送入到收到完整回包。计时外检查预览、每次撤销、末次重做、原始文件、更新列表和点边面数。失败配方在有效平移后把整个组移到单精度无法保留现有细节的位置，检查报错步号、未发布事件、未改变的版本和仍可用的重做历史。主场景是工作台同进程整栋绕 X 轴转 90°，其余通路按同条件记录。

## 创建嵌套组

按 `1dbdbd48`（tree）、`c705cc44`（series）、`355b2030`（borrowed）分别编译原生 CLI、工作台扩展、示例 wall 和 levels 插件，均使用 release。设置对应的 `FORMO_CLI`、`FORMO_WALL_WASM`、`FORMO_LEVELS_WASM`、`PYTHONPATH`（扩展及仓库根）、`RAYON_NUM_THREADS=1`、`QT_QPA_PLATFORM=offscreen` 与 `FORMO_AUDIT_RUNS=9`。运行 `python -B benchmarks/reuse/create_assembly.py` 输出至 `assembly-create-1/<版本>.jsonl`，用 `python -B benchmarks/reuse/summary.py benchmarks/results/reuse --only assembly_create optimization` 复核。

先从空白文档创建 0.5 × 0.5 × 3 米的共享柱。计时包含新建整栋、量测、读取楼层首屏和返回结果。两层每层三根，或 50 层每层 10 × 10 根，层高 3.5 米。主指标为工作台同进程的 5,000 根柱。按版本在同一机器顺序执行。每组预热一次，计时之外核对每层世界坐标、末层每件的局部及世界摆放、重做 ID、历史与提交事件。失败批次在建完整栋后尝试改变已共用的定义，核对冲突后仍能重做。只对每轮新分配的对象编号做一致替换，然后比较摘要。

## 按路径检查楼层和子件

分别用 `4f11c0b8`（path）、`44e68c48`（index）、`1ec20abe`（root）、`126a709c`（validated）构建 release CLI、工作台扩展、wall 和 inspector 插件。沿用[层级查询](#按层读取嵌套摆放)的工作台文件和环境变量，固定同一份 `FORMO_HIERARCHY_FILE`，`FORMO_AUDIT_RUNS=9`。运行 `python -B benchmarks/reuse/member_queries.py`，标准输出保存到 `member-path-1/<版本>.jsonl`。用 `python -B benchmarks/reuse/summary.py benchmarks/results/reuse --only member_paths optimization` 核对。

主场景 `live.batch` 在工作台内对最后一层 32 根柱连续发出 64 步量测和拓扑检查，一批提交并读完回复。独立核对组 ID、世界坐标、面边点数、实体、面积、体积。边页逐端点对照原始坐标与矩阵的双精度运算，量测对照工作台的单精度世界范围。另测单柱、整层量测、100 根柱的汇总和 12 条边。错层场景先改楼名、读一根柱，再查错层子件，确认返回失败、无结果、无事件、楼名和版本不变。两种 MCP 加测同一输入的四种插件调用。打开文件、预热、心跳、结果验证与回滚后复查均在计时外。

## 汇总整栋或单层

用 `da781e41`（tree）、`2f70a63c`（source）、`157d9bfb`（tuple）分别构建对应的 release CLI、工作台扩展、wall 与 inspector 插件和工作台代码。沿用[子件查询](#按路径检查楼层和子件)的环境变量、输入文件和地址，`FORMO_AUDIT_RUNS=9`。运行 `python -B benchmarks/reuse/assembly_totals.py`，标准输出存为 `assembly-totals-1/<版本>.jsonl`，再用 `python -B benchmarks/reuse/summary.py benchmarks/results/reuse --only assembly_totals optimization` 复核。

主指标 `live.tower` 为同进程工作台调用一次 `summarize_assembly` 汇总 50 层、5,000 根柱的完整时间。对照组 `floor` 直接统计最后一层，`explicit` 逐件传入同层 100 个地址，两者结果必须完全一致。每个入口另测先改名、再连续汇总整栋两次在第三步超出件数上限的整批失败。MCP 还要核验只读 WASM 调用。每组预热一次，九次测量均从发出请求到取得完整回复。打开文件、心跳、独立的逐顶点坐标计算、件数、表面积与体积校验以及错误后复查在计时外。

## 工作台移动与旋转整栋

分别使用 `bf02dda2`（prior）和 `49034664`（checked）的工作台和 release 扩展。同一份 [assembly_menu.py](assembly_menu.py) 从后者取得。沿用[层级查询](#按层读取嵌套摆放)的文件、环境变量与真实工作台文档，设 `FORMO_AUDIT_RUNS=9`。旧版运行 `python -B benchmarks/reuse/assembly_menu.py`，新版追加 `--unified`。分别保存为 `assembly-menu-1/prior.jsonl` 和 `assembly-menu-1/checked.jsonl`，运行 `python -B benchmarks/reuse/summary.py benchmarks/results/reuse --only assembly_menu optimization`。

主指标 `large.move` 从向工作台发出移动命令到读到新版本。小样本和 X 轴直角旋转另列。每组先预热一次，在计时外对照输入文件、逐件 ID、矩阵、材质、共享网格和逐点计算的世界范围，撤销、重做再撤销。另检查新版通过统一历史发布的事件。本组不含 HTTP 编解码、界面和重绘。

## 按需查询操作与插件参数

用 `60fb01e1`（initial）、`8c2424bd`（schema）、`474af16e`（owned）分别编译 release 的 `formo`。末轮 registry 在隔离的 owned 源码上应用[候选补丁](../results/reuse/discovery-1/registry.patch)。固定同一组 `49034664` 的 wall、inspector、levels 三个 release WASM 文件，四个版本依次运行。设置 `FORMO_CLI`、`FORMO_WALL_WASM`、`FORMO_INSPECTOR_WASM`、`FORMO_LEVELS_WASM`、`FORMO_AUDIT_RUNS=9` 及 `RAYON_NUM_THREADS=1`。运行 `python -B benchmarks/reuse/discovery.py`，标准输出存为 `discovery-1/<版本>.jsonl`。用 `python -B benchmarks/reuse/summary.py benchmarks/results/reuse --only discovery optimization` 复核。

裸会话和三个插件的会话分别测完整目录和精简模式。在已有的本地 MCP 进程中逐组预热一次，计时从发送第一条预编码 JSON-RPC 开始，到解析完最后一条回复结束。主指标 `plugins.compact.intent` 依次请求精简目录、`summarize_assembly` 和 `formo.inspect.totals` 的定义，在同一计时区间完成三次往返。裸会话只有前两项。请求、回复字节均包括换行与 JSON-RPC 外层，计时外逐项对照 CLI 完整目录、递归引用、动作、插件权限、文字块、版本及内容摘要。未计入进程启动、插件初始化或推理。

## 整栋与楼层的图片预览

以 `4ceb7dcd`（views）和 `0b379662`（pair）各自的 release 内核、CLI 和插件复测。沿用[层级查询](#按层读取嵌套摆放)的环境和相同的 50 层文件，固定 `FORMO_HIERARCHY_FILE`、`FORMO_AUDIT_RUNS=9` 与 `RAYON_NUM_THREADS=1`。运行 `python -B benchmarks/reuse/assembly_preview.py`，保存为 `assembly-preview-1/<版本>.jsonl`。计数单独运行后者提交内的同一脚本，添加 `--check-walk`，保存为 `walk-<版本>.jsonl`。用 `python -B benchmarks/reuse/summary.py benchmarks/results/reuse --only assembly_preview optimization` 核验文件摘要、遍历次数和 48 组计时。

主场景 `live.pair` 在工作台对整栋连续调用 `summarize_assembly`、`render_assembly`，同批返回汇总和 256 像素的等轴测 PNG。对照单独预览整栋和最后一层，另有改名后重复请求两张图片的失败批次。每项预热一次。计时包含请求发出至完整回复，含 CPU 渲染与编码。计时外校验输入文件、逐点世界坐标、件数、图像解码、像素差异、PNG 摘要、事件和失败后的原名。两种 MCP 的插件另行计时。

## IFC 稳定对象标识

使用 [ifc_identity.py](ifc_identity.py) 与 [既有交付样本](delivery.py)。在 Windows 以各自的 release 扩展、项目根和相同业务依赖设置 `PYTHONPATH`。设置 `FORMO_AUDIT_RUNS=9`、`QT_QPA_PLATFORM=offscreen`、`RAYON_NUM_THREADS=1`、`OMP_NUM_THREADS=1`。每次单独运行。prior 为 `f0a48fcb`，native 为 `a5c0a0da`，encoder 为同版在隔离副本上应用 [候选差异](../results/reuse/ifc-ids-1/encoder.patch)。采用同一份当前测试脚本。使用历史源码目录时加 `--source <目录>` 并指定对应扩展。

```powershell
$label = "native"
$dir = Join-Path $env:TEMP ([guid]::NewGuid().ToString("N"))
python -B benchmarks/reuse/ifc_identity.py --output $dir --label $label > "$label.jsonl"
python -B benchmarks/reuse/ifc_identity.py --output $dir --label $label --profile > "$label.profile.jsonl"
python -B benchmarks/reuse/summary.py benchmarks/results/reuse --only index optimization
```

`keys` 单独测已收集对象的标识，`snapshot` 包含完整提交审核报告与对象列表，`write` 测普通 IFC4 文件从收集对象到写完。三者独立，主项 `write.rooms-26`。验证时读取全部文件并检查所有根对象标识、唯一性和输入对象覆盖，只归一化两项时钟。快照只排除当天日期与随机数，保留审核指纹。每次文件输出在独立目录。

[隔离验证包](../results/reuse/gates/ifcids.zip)保存 UTF-8 语义键、16 字节 UUID 到压缩字符串这两项的原函数、生成器、门禁与独立双跑材料。用 rust-anything 5.3.1 在新实验目录 `$env:LAB` 下把 `ifcids.py` 放到 `units/ifcids`、规则放入其 `rust`，辅助脚本与 JSONL 放在 `units`。不复制正式模块到桥。

```powershell
$u = "$env:LAB/units/ifcids"
$c = "$u/rust/ifcids-rs"
rust-anything analyze "$u" --json
rust-anything bridge "$u" ifcids.py --end-state scaffold --allocator rusty_alloc
rust-anything record "$c" --count 350 --messages --inputs "$env:LAB/units/ifcids-inputs.jsonl"
# 将验证包中的 Cargo.toml、Cargo.lock 和 src/port.rs 放入生成的 crate
rust-anything build "$c"
rust-anything diff "$c"
rust-anything fuzz "$c" --cases 700 --seed 161226
rust-anything shadow "$c"
rust-anything gate "$c"
$env:RUST_ANYTHING_MODE = "shadow"
python -B "$env:LAB/units/ifcids_shadow_test.py"
```

正式产品只复用通过独立复核的 `compressed` 与 `stable`，在 [formo_core](../../rust/formo_core/src/ifc_ids.rs) 中直接调用。名称解析、语义 JSON、损坏输入、IGZ 往返、重新标注和跨对象引用另见 [应用测试](../../tests/test_ifc_identity.py)。
