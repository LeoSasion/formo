# 高分段网格进入 Rust 插件

采用 [Postcard](https://docs.rs/postcard/1.1.3/postcard/) 1.1.3 发送网格，保留外部的 JSON 数据契约。固定 Windows x64 GNU、Rust 1.100.1、release、wasmi 2.0.6 与同一份 CLI 输入。每组预热一次、九次整轮，按正确且稳定的最快整次比较。所有用时单位为 ms。

| 768 段圆柱 | 输入字节 | 解码后返回未知命令 | 诊断完整回调 | 诊断燃料 | 线性内存字节 | 末次收益 |
|---|---:|---:|---:|---:|---:|---:|
| JSON，BTreeMap | 127407 | 5.7485 | 6.9811 | 78445454 | 1900544 | 基线 |
| Postcard，BTreeMap | 61000 | 1.0418 | 2.5368 | 19488778 | 1376256 | 63.662% |
| Postcard，HashMap | 61000 | 1.0817 | 2.3008 | 15921436 | 1376256 | 9.303%，换项 |

主指标 `inspect.768` 从宿主编码本次快照开始，包含新建 WASM 实例、复制、解码、诊断及解析响应。输入准备、内核建模和编译不计入。对照 `unknown` 也完整接收及释放快照，只跳过算法。各阶段见原始 `samples`，没有拼接各阶段最快成绩。小样本 16 段在第二轮由 0.5075 变成 0.5139，128 段由 0.7784 变成 0.8472。最终算法按输入边序输出，哈希表不决定结果顺序。

### 实际调用

[正式宿主的 MCP 记录](../sdk-inspection-1/release.jsonl)覆盖 16、256、768、1024、2048 段，逐次记录子进程内存。计时从编码请求到解析回答完成，启动、建模、结果断言和退出不计。首次系列每次新建进程，常驻系列复用同一会话。插件首次调用与常驻的 768 段分别为 5.0392 和 3.0936，2048 段为 8.1787 和 6.3942。此处报告绝对成本。原先的 2000 万燃料在 256 段已不足，不能把失败与成功比较为提速。新宿主四次回调共用 8000 万燃料，按已返回的点数分配。当次上限 6000 万，不影响普通配方。插件内存上限仍为 16 MiB。

### 复测

1. 在独立源码副本用 `cargo build --locked --release --manifest-path rust/Cargo.toml -p formo` 和 `cargo build --locked --release --manifest-path rust/Cargo.toml --target wasm32-unknown-unknown -p formo_solids -p formo_wall`。基线用 `bfec1fd1`，另外两组用 `66a65b04`，其中 postcard 组把 `rust/plugins/solids/src/lib.rs` 还原成基线版本的 BTreeMap。组名为 json、postcard、hashed。
2. 逐组设置 `FORMO_AUDIT_LABEL`、`FORMO_SOLIDS_WASM` 和指向新输出文件的 `FORMO_TRANSFER_LOG`，`FORMO_CLI` 固定为基线。用 `66a65b04` 的[隔离测量程序](../../../../rust/formo_plugin_host/src/transfer.rs)运行 `cargo test --release --locked --manifest-path rust/Cargo.toml -p formo_plugin_host --lib transfer_cylinders -- --ignored --test-threads=1`。仅该隔离测试给 3 亿燃料，以便三组都能测出完整工作量。每个 `transfer` 对象记录预热，`samples` 记录九次。内存是调用结束时线性内存，未当作进程峰值。最初的测试误将预热的燃料消耗当作结果，第一项即中断，无可用样本。修正校验后[校准数据](excluded/calibration.jsonl)独立保留，改用统一驱动重跑三组。
3. 正式宿主改用 `66a65b04` 的 CLI、墙体和诊断模块，设置 `FORMO_CLI`、`FORMO_WALL_WASM`、`FORMO_SOLIDS_WASM` 和 `FORMO_AUDIT_LABEL=release`，运行 `python -B benchmarks/reuse/sdk_inspection.py`。各输入输出哈希和逐次内存见原始 JSONL。执行 `python -B benchmarks/reuse/summary.py benchmarks/results/reuse` 重建索引和门槛判定。

| 隔离组文件 | SHA-256 |
|---|---|
| CLI | `298A5BAF677695E9D09E85526F143CDA3FCE32D97C0EB9AA0DB6679BAACA7031` |
| json | `E513366B7ECD01E7B4CF167E97FEFA7352B1AAC6F484490EAD009984D3432187` |
| postcard | `0D4F269883866ADC11A41DD92AAC848BA3F76D958A4D94E8B2FFF6812BDABFE1` |
| hashed | `6CB4AB0E3BA91CA9FBE84CD15740A4F5A14D88F18F400BF358353249C42F02AC` |
