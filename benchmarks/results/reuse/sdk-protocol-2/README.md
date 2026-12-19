# 插件协议和校验成本

同一台 Windows x64 主机，Rust 1.100.1 GNU，完整 MinGW binutils，锁定版本的 release 构建。基准 `6f746db8` 使用 ABI v1，候选 `20ffc09a` 使用 ABI v2。两组均用一个宿主，预热一次后连续记录九次，表中为最快有效整次毫秒值。每个原始文件包含程序和模块摘要。耗时不含独立编译，未跨阶段取最小值。

| 工作负载 | 旧协议 | 新协议 | 口径 |
|---|---:|---:|---|
| 同载五个插件至首个 MCP 墙体预览 | 46.4928 | 48.5737 | 包含创建进程、读取 WASM、注册、预览和解码结果 |
| 相同进程再次预览墙体 | 0.5039 | 0.5680 | 复用清单与校验器 |
| 按名称读取墙体命令定义 | 47.2378 | 50.5127 | 发现内容已变化，只报告绝对成本 |
| 768 段圆柱，首个诊断命令 | 4.8644 | 4.9744 | 进程和模型在计时前准备好 |
| 768 段圆柱，重复诊断 | 2.9529 | 2.9406 | 包含两次 WASM 调用和一次原图读取 |
| 2,048 段圆柱，首个诊断命令 | 8.1344 | 8.0418 | 含插件输出及客户端解码 |
| 2,048 段圆柱，重复诊断 | 6.2242 | 6.6586 | 与前述重复诊断同口径 |

首个预览的最大进程峰值工作集 17.28 → 20.29 MiB。2,048 段重复诊断的最大进程峰值工作集 14.61 → 17.48 MiB。内存值取包括预热在内的已观测最大值，不代表最短耗时那一次。所有模型结果的摘要相符，清单模式按预期不同。没有业务步骤失败。原始记录见[注册旧版](load-abi1.jsonl)、[注册新版](load-abi2.jsonl)、[诊断旧版](inspect-abi1.jsonl)和[诊断新版](inspect-abi2.jsonl)。

**决定**　保留新协议的类型、版本与提交前校验。完整五模块启动至首个预览增加 2.0809 ms。该变更增加了校验范围，以上数据只作接口迁移的成本记录。没有认定提速或继续调优。

**环境排除**　首次尝试用临时的 Zig dlltool 配置构建新 CLI。虽然链接成功，运行 `--help` 时 Windows 返回 `0xC0000005`。该构建未进入计时。独立校验程序和模型扩展通过。更换为完整 MinGW 工具链后，用同样环境重新构建两版。桌面构建脚本增加本机 CLI 启动检查。这里不能据此判断是哪个具体工具或符号导致故障。

## 复测

在分别固定的两版源码中使用同一 GNU 环境，先编译 CLI 与五个插件。使用新版测试脚本，更换环境变量指向各自构建，顺序执行，保存每次标准输出为独立 JSONL。另见[复测环境](../../../reuse/README.md)。

```powershell
cargo build --release --offline --locked --manifest-path rust/Cargo.toml -p formo
cargo build --release --offline --locked --manifest-path rust/Cargo.toml --target wasm32-unknown-unknown -p formo_wall -p formo_inspector -p formo_levels -p formo_solids -p formo_wall_tool
$env:FORMO_CLI = "$env:CARGO_TARGET_DIR/release/formo.exe"
$plugins = "$env:CARGO_TARGET_DIR/wasm32-unknown-unknown/release"
$env:FORMO_WALL_WASM = "$plugins/formo_wall.wasm"
$env:FORMO_INSPECTOR_WASM = "$plugins/formo_inspector.wasm"
$env:FORMO_LEVELS_WASM = "$plugins/formo_levels.wasm"
$env:FORMO_SOLIDS_WASM = "$plugins/formo_solids.wasm"
$env:FORMO_WALL_TOOL_WASM = "$plugins/formo_wall_tool.wasm"
$env:FORMO_AUDIT_RUNS = '9'
$env:FORMO_AUDIT_ALL_PLUGINS = '1'
$env:FORMO_AUDIT_LABEL = 'load-abi2'
python -B benchmarks/reuse/sdk_loading.py
$env:FORMO_AUDIT_LABEL = 'inspect-abi2'
python -B benchmarks/reuse/sdk_inspection.py
```
