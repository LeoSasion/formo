# 工具与独立提供器回放

[原始 18 次](projected.jsonl) · [测量和完整回放](../../../../rust/formo_plugin_host/tests/tool_replay.rs) · [真实视口事件](../../../../rust/formo_workbench/src/plugin_tools.rs) · [使用方法](../../../../docs/formo-plugin-api.md#独立拾取与捕捉提供器)

Windows x64 GNU，Rust 1.100.1 release。进程内预装同一对 Rust WASM 模块。分别在未启用和显式启用测量网格时激活一个新工具，点击起点、连续移动 64 次、确认并生成待提交的请求。输入点都在网格上，采用每米 100 逻辑像素的固定投影。核验启用时的测站信息、每帧 12 段临时线、最终尺寸、参数和建模请求。单组预热一次，九次正式记录。

| 功能 | 最快完整会话 ms | 样本序号 | 该次激活 ms | 该次最慢移动 ms |
|---|---:|---:|---:|---:|
| 只启用墙体工具 | 7.4759 | 2 | 0.6285 | 0.1577 |
| 增加独立拾取和捕捉 | 13.0089 | 6 | 1.1803 | 0.2487 |

新能力报告绝对开销。激活和逐次移动是同一完整样本的细分，未拼接分项最低值。计时包含激活实例、插件计算、跨实例序列化、候选检查、工具预览和规划。未计入磁盘加载与模块编译、图形绘制、实际模型提交或网络。另一组[跨入口回归](../../../../tests/test_formo_rust_tools.py)使用真实 egui 输入和相机投影，点偏离测站时检查吸附、未提交状态、正式提交、撤销重做和卸载。

根据[构建说明](../../../../docs/formo-plugin-api.md#编译和执行示例)生成模块。将 `FORMO_WALL_TOOL_WASM` 和 `FORMO_SURVEY_WASM` 设为绝对路径，`FORMO_TOOL_LOG` 设为尚不存在的实验文件。关闭其他测试客户端后运行以下命令。

```sh
cargo test --release --locked --manifest-path rust/Cargo.toml -p formo_plugin_host --test tool_replay -- --ignored --exact independent::tool_latency_providers --test-threads=1
```
