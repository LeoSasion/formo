# P0 发布版专项复跑

在嵌套组件独立编辑接入后复跑。Windows x64 GNU、Rust 1.100.1、Python 3.14.3。原生测试与 WASM 测试串行。13 份记录含 102 组各 9 次有效样本，共 918 次，另保留文档生命周期的 4 次预热。用[验收程序](../../../reuse/check_release_probes.py)检查组数、顺序、稳定标志及预算。只取各组的最快完整样本，不把不同样本的分段最小值相加。

| 测量范围 | 最快整次（毫秒） | 记录 |
|---|---:|---|
| 单次批量执行 12 个截面 | 1.2123 | [sections](sections.jsonl) |
| 执行 128 条穿透求交 | 0.5555 | [intersections](intersections.jsonl) |
| 插件规划 128 条穿透求交 | 4.4676 | [intersection-plan](intersection-plan.jsonl) |
| 批量查询 64 个点的最近表面 | 0.2485 | [spatial](spatial.jsonl) |
| 128 个混合位置分类 | 0.0828 | [containment](containment.jsonl) |
| 文档切换的一组通知 | 1.4003 | [lifecycle](lifecycle.jsonl) |
| 仅观察相机时连续分发 60 次 | 5.6577 | [views](views.jsonl) |
| 16,384 条变更的插件传输 | 11.1182 | [transfer_events](transfer_events.jsonl) |
| 1,024 段圆柱检查回调 | 3.8106 | [transfer_cylinders](transfer_cylinders.jsonl) |
| 56 × 56 方格面板的朝向回调 | 7.3279 | [transfer_alignment](transfer_alignment.jsonl) |
| 一轮墙体工具回放 | 21.8876 | [tool_latency](tool_latency.jsonl) |
| 启用附加拾取和捕捉提供器的一轮回放 | 16.0038 | [tool_latency_providers](tool_latency_providers.jsonl) |

[清单校准](manifest.jsonl)中，19 个命令的动态声明占 28,127,622 燃料，按正式限额 20,000,000 会拒绝加载。仅在校准中允许 40,000,000。正式预生成版本只需 118,279 燃料，返回同样的 62,976 字节，继续使用正常限制。试验版本只在隔离副本去掉 Inspector 注册宏的 `prebuilt_recipes = [...]` 包装，保留其中命令及其他声明。重建后核对第三方依赖版本和校验值与正式锁文件一致。

这些是各自范围内的绝对成本。几何执行、编解码、插件回调与工具回放覆盖的步骤不同。视图测试使用合成状态，不计 GPU 或屏幕延迟。首次采集视图输出时筛选器漏掉 `VIEW_TRIAL` 前缀，未取得样本。修正捕获后完整重跑九轮，不混用旧计时。

## 复测

在仓库根目录使用 release 版 `formo` 和同版 WASM。为每个日志变量分配空目录中的新路径。设置 `RUST_TEST_THREADS=1`、`FORMO_AUDIT_LABEL=forks-1`，并令 `FORMO_CLI`、`FORMO_{SOLIDS,INFO,SURVEY,WALL_TOOL,INSPECTOR,DYNAMIC_INSPECTOR}_WASM` 指向各自的构建产物。最后一个变量指向校准副本。以下命令使用 PowerShell。

```powershell
# FORMO_{SECTIONS,SPATIAL,INTERSECTIONS,CONTAINMENT}_LOG 对应各同名小写文件
cargo test --release --locked --manifest-path rust/formo_core/Cargo.toml --no-default-features --test sections --test spatial -- --ignored
$sdk = @('test','--release','--locked','--manifest-path','rust/Cargo.toml','-p','formo_plugin_host')
# FORMO_PLAN_LOG、FORMO_MANIFEST_LOG 及 FORMO_LIFECYCLE_LOG
cargo @sdk --lib manifest_cost:: -- --ignored
cargo @sdk --test lifecycle measure_document_observers -- --ignored
# 每轮分别设置 FORMO_TRANSFER_LOG 和 FORMO_TOOL_LOG
foreach ($case in 'transfer_cylinders','transfer_alignment','transfer_events') {
    $env:FORMO_TRANSFER_LOG = Join-Path $dest "$case.jsonl"
    cargo @sdk --lib $case -- --ignored
}
$env:FORMO_TOOL_LOG = Join-Path $dest 'tool_latency.jsonl'
cargo @sdk --test tool_replay tool_latency -- --ignored --exact
$env:FORMO_TOOL_LOG = Join-Path $dest 'tool_latency_providers.jsonl'
cargo @sdk --test tool_replay tool_latency_providers -- --ignored
cargo @sdk --test views measure_view_notifications -- --ignored --nocapture |
    Where-Object { $_ -match 'VIEW_TRIAL ' } |
    ForEach-Object { $_ -replace '^.*VIEW_TRIAL ','' } |
    Set-Content -Encoding utf8 -LiteralPath (Join-Path $dest 'views.jsonl')
python -B benchmarks/reuse/check_release_probes.py $dest
```
