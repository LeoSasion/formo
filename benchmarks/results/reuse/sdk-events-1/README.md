# 已提交事件的过滤与 Rust 观察器

[查询契约](../../../../docs/formo-api.md#观察器投递与恢复) · [Model Info 示例](../../../../rust/plugins/model_info/src/lib.rs) · [驱动](../../../reuse/sdk_events.py) · [整次索引](series.tsv)

Windows x64 GNU，Rust 1.100.1 release，Python 3.14.3。每组预热 1 次，再测 9 次，取结果与次序正确的最快整次。每次只运行一个测试客户端。下列 MCP 时间从构造请求、管道写入至客户端收到并解码 JSON 回复，包含原生 MCP、显式启用的 WASM 和绑定时的本机工作台服务。命令发现、建模准备、进程启动、桌面等待下一帧和 50 ms 调度间隔不在计时内。

## 测到的边界

在柱体和 5,000 个共享摆放上执行 16 次改名、1 次撤销和 1 次重做。共 20 笔事务。每组核对实际事件、`next`、`more`、文档修订与插件输出。单页查询返回完整事件，Model Info 另外统计去重对象数、净增减、主题和撤销重做次数。两种操作的返回内容不同，直接查询的时间不能当作插件优化基线。

- [初测](initial.jsonl)的普通 2,000 万燃料不足。两个入口的 `bulk` 和 `all` 共 4 组 36 次均返回 `plugin_budget`。这些报错不算有效提速。索引中的 `stable_positive` 只描述结果重复、计时为正，须同时排除 `explicit_error` 列中的失败。
- [分段测量](event-transfer.jsonl)使用[专用测试](../../../../rust/formo_plugin_host/src/transfer.rs)，把一个含 32 字节 ID 的事务交给同版访客。诊断实例临时放宽燃料以量出真实开销。5,000 个引用最快整次 3.5437 ms，其中编码 0.0970 ms、解释器交换与结果解码 3.4466 ms，消耗 32,082,652 燃料。16,384 个引用最快 10.9126 ms，用 104,045,833 燃料、2,818,048 字节线性内存。各分段取自同一整次，不包含文档读取和 MCP。
- [预算修正](checked.jsonl)由宿主按实际日志记录增加预算，单页封顶 120,663,296，保留 1 MiB 双向包限制和 16 MiB 线性内存上限。空页不调插件。只读观察器拒绝写入，过期游标及版本冲突明确报错。预期拒绝各 2 个入口 × 9 次，单版 54 次。修正及后续复测各 270 次均符合预期。
- [预分配](reserve.jsonl)仅调整示例插件，按单页最大一笔事务的对象引用数预留去重集合。预选主指标为绑定工作台、查询全部 20 笔并运行观察器。最快整次节省 **7.86%**，保留该版，按末轮低于 15% 停止。单笔大事务、独立 MCP 等次要指标更慢，未改代码的直接查询也有波动。不能据此声称所有场景提速。

| 操作 | 预算修正 ms | 预分配 ms |
|---|---:|---:|
| 绑定工作台，20 笔及插件统计 | 9.2447 | 8.5185 |
| 绑定工作台，5,000 件的单笔及插件统计 | 7.7767 | 8.7024 |
| 绑定工作台，筛选最近 16 次改名并统计 | 1.9104 | 2.5013 |
| 绑定工作台，直接查询 20 笔 | 4.8894 | 5.1454 |
| 独立 MCP，20 笔及插件统计 | 7.2310 | 8.4015 |
| 独立 MCP，直接查询 20 笔 | 2.5591 | 3.9309 |

预分配版进程峰值工作集为独立 MCP 19,992,576 字节、绑定 MCP 18,108,416 字节、工作台服务 109,604,864 字节，均为进程累计峰值，不能相加作为观察器的增量内存。单笔消息太大时插件仍会拒绝。缩短分页不会拆开事务。

## 复测

以 `0ecf2f83` 为预算修正版本。使用该提交的工作台、编译扩展、CLI 和同版模块。预分配版本见本页所在提交的示例源文件。初测使用预算修正前的固定 `CALL_FUEL`，记录只供定位失败。[构建和环境变量](../../../reuse/README.md#多插件会话)另见测试说明。使用新的输出位置，开启空闲的本地测试环境并确保没有其他 FORMO 客户端。

```powershell
$cargoTarget = (cargo metadata --locked --no-deps --format-version 1 --manifest-path rust/Cargo.toml | ConvertFrom-Json).target_directory
$env:FORMO_INFO_WASM = (Resolve-Path -LiteralPath "$cargoTarget/wasm32-unknown-unknown/release/formo_model_info.wasm").Path
$env:FORMO_AUDIT_RUNS = "9"
$env:RAYON_NUM_THREADS = "1"
$env:OMP_NUM_THREADS = "1"
$env:FORMO_TRANSFER_LOG = Join-Path $lab "event-transfer.jsonl"
cargo test --locked --release --manifest-path rust/Cargo.toml -p formo_plugin_host --lib transfer_events -- --ignored --test-threads=1
python -B benchmarks/reuse/sdk_events.py > (Join-Path $lab "reserve.jsonl")
python -B benchmarks/reuse/summary.py $lab --only index
```
