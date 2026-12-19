# 独立网格的方向修复和交互工具会话

Windows x64 GNU，Rust 1.100.1，wasmi 2.0.6，Python 3.14.3。每组预热一次，测九次，表中只取最快的有效整次，用时均为毫秒。输入、版本和内存取自同组原始记录。[测试环境与其他复用项目](../README.md)单列。

## 业务验收

[测试驱动](../../../reuse/sdk_topology.py)用 `build_mesh` 创建边长 250 毫米的四边形网格，相邻格方向交替。从面 0 出发，真实 [Rust 插件](../../../../rust/plugins/solids/src/align.rs)推导出应翻转的所有面。原生 MCP 与绑定工作台的 MCP 分别测一次批读、一次仅返回方案、一次从读取到成功提交。表格的每项独立计时。提交包含插件计算、传输、校验、事务和回执，计时外逐面检查方向、边序、点位、前 256 项以内的来源、单一事件和撤销后的完整快照。进程启动、构造和复核不在计时内。

| 方格数 | 原生读取 | 原生方案 | 原生提交 | 绑定读取 | 绑定方案 | 绑定提交 |
|---|---:|---:|---:|---:|---:|---:|
| 8 × 8 | 0.2066 | 1.5955 | 1.6533 | 0.9950 | 2.2089 | 3.2325 |
| 32 × 32 | 2.3474 | 3.4679 | 4.5664 | 5.6757 | 6.2082 | 8.2960 |
| 56 × 56 | 7.0050 | 8.1252 | 10.7168 | 13.8926 | 14.6794 | 20.4438 |

[正式预算下的验证](checked.jsonl)共 162 次，全部成功。最大网格含 3,136 个面，修正 1,568 个。该组工作集峰值分别为原生 MCP 20.30 MiB、绑定 MCP 18.94 MiB、工作台服务 105.36 MiB。每个进程单列，含此前分配。

## 末轮收益与失败边界

以 32 × 32 的整次提交为优化指标。对比[原插件](original.jsonl)和[紧凑邻接表](compact.jsonl)，宿主与辅助模块字节相同。基线来自 `dd60f07e` 的算法，复测可在该版宿主选用 `aa72707a` 的 `formo_solids.wasm`。每份记录首行保留构建物摘要。原生 4.8196 → 4.3799，节省 9.123%。绑定 9.3763 → 8.8043，节省 6.100%。均低于 15%，已结束本功能调优。小网格原生 1.6378 → 1.6514，绑定 3.5467 → 3.5489，轻微变慢。

两种插件在旧预算下都不能完成最大网格的方案与提交。合计 72 次 `plugin_budget`，错误后复读原模型未变。它们只计作失败。另存[中断的首轮](excluded/incomplete.jsonl)，原测试要求绑定端错误一定带修订号，实际宿主可在生成模型回执前拒绝。修正为复查未改动的文档与修订后按同次数重测。

[单独传输实验](../../../../rust/formo_plugin_host/src/transfer.rs)仅在测试进程中给 3 亿燃料，看完整调用会消耗多少。最大样本消息 134,728 字节，[原版](transfer-original.jsonl)到[紧凑版](transfer-compact.jsonl)的编码与交换整次 7.8934 → 6.6475，线性内存 2,228,224 → 1,966,080 字节，燃料 72,414,525 → 51,029,032。`unknown` 是未知命令的受控拒绝，用于观察解码成本。生产宿主 `6a47be20` 起按顶点与环角点两者分配总额度，3,249 点和 12,544 个角点对应单次上限 46,615,808 → 54,258,944。四次回调总额保持 8,000 万。上表为修复后的独立验收，旧版失败的组不计算提速率。

## 工具生命周期

[会话 v1](tool-session.jsonl)和[回放程序](../../../../rust/formo_plugin_host/tests/tool_replay.rs)对应 `aa72707a`。新建注册表、激活、选起点、连续移动 64 次、确认并生成三步请求，九次结果相同。最快整次 13.9172，其中激活含加载 5.7115，64 次移动合计 6.3206，最慢一次移动 0.3123，确认和规划 1.0384。这里核对新会话协议的绝对成本，不含 GPU、网络和模型提交。与[旧工具实验](../sdk-tool-1/README.md)分开。

## 复测

在已安装匹配版本 `formo_core` 扩展的开发环境中从仓库根目录执行。确保没有其他测试客户端，输出文件使用新路径。旧宿主对照请分别设置 `FORMO_CLI` 和 `FORMO_SOLIDS_WASM`。正式验收统一使用 `aa72707a`。构建位置随 `CARGO_TARGET_DIR` 调整。

```powershell
$env:RAYON_NUM_THREADS="1"
$env:OMP_NUM_THREADS="1"
$env:FORMO_AUDIT_RUNS="9"
$env:FORMO_AUDIT_LABEL="checked"
cargo build --locked --release --manifest-path rust/Cargo.toml -p formo
cargo build --locked --release --manifest-path rust/Cargo.toml --target wasm32-unknown-unknown -p formo_wall -p formo_solids -p formo_wall_tool
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "rust/target" }
$env:FORMO_CLI=(Resolve-Path "$target/release/formo.exe").Path
$wasm=(Resolve-Path "$target/wasm32-unknown-unknown/release").Path
$env:FORMO_WALL_WASM="$wasm/formo_wall.wasm"
$env:FORMO_SOLIDS_WASM="$wasm/formo_solids.wasm"
$env:FORMO_WALL_TOOL_WASM="$wasm/formo_wall_tool.wasm"
$base=Join-Path $env:TEMP ([guid]::NewGuid().ToString())
python -B benchmarks/reuse/sdk_topology.py > "$base-check.jsonl"
$env:FORMO_TRANSFER_LOG="$base-transfer.jsonl"
cargo test --release --locked --manifest-path rust/Cargo.toml -p formo_plugin_host --lib transfer_alignment -- --ignored --test-threads=1
$env:FORMO_TOOL_LOG="$base-tool.jsonl"
cargo test --release --locked --manifest-path rust/Cargo.toml -p formo_plugin_host --test tool_replay tool_latency -- --ignored --test-threads=1
```
