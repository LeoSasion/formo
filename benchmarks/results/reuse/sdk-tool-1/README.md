# 交互式墙体工具

用 [真实 release WASM](../../../../rust/plugins/wall_tool/src/lib.rs) 做离线输入回放。Windows x64 GNU、Rust 1.100.1、wasmi 2.0.6。每组一次预热、九次完整测试。每次重新加载注册表，激活、确定起点、连续移动 64 次，每次核对 12 条预览线，再确认并规划同一份三步配方。主指标 `tool.complete` 计至宿主生成正式请求。这里不含图形绘制、HTTP、最终提交和写盘。

| 组别 | WASM 字节 | 最快整次 ms | 同一次的激活 ms | 同一次的 64 次移动合计 ms | 同一次最慢移动 ms | 末轮节省 |
|---|---:|---:|---:|---:|---:|---:|
| full | 1240525 | 60.0455 | 8.9905 | 47.3999 | 1.0736 | 基线 |
| events | 681093 | 46.5664 | 6.4384 | 37.1118 | 0.8599 | 22.448% |
| sparse | 681093 | 43.3332 | 6.2687 | 34.1938 | 0.8465 | 6.943%，收口 |

第一轮只给需要查询数据的插件编译大模型响应解码逻辑。第二轮不发送缺省路径、空修饰键和未命中的可选字段。三组输出的参数和请求完全相同。原始行保留每次移动与确认时间。正式模型、撤销和重做另见[跨入口测试](../../../../tests/test_formo_rust_tools.py)。

在 `df10943f` 对应的独立副本中对 full 和 events 分别应用同名补丁，例如 `git apply benchmarks/results/reuse/sdk-tool-1/full.patch`。sparse 用原代码。执行 `cargo build --release --locked --manifest-path rust/Cargo.toml --target wasm32-unknown-unknown -p formo_wall_tool`。设置 `FORMO_WALL_TOOL_WASM` 为编译文件绝对路径、`FORMO_AUDIT_LABEL` 为组名、`FORMO_TOOL_LOG` 为新 JSONL 文件，再运行 `cargo test --release --locked --manifest-path rust/Cargo.toml -p formo_plugin_host --test tool_replay tool_latency -- --ignored --test-threads=1`。
