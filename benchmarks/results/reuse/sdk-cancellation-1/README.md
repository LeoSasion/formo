# MCP 长批次的取消与提交

[协议](../../../../docs/formo-api.md#取消正在执行的-mcp-工具) · [实测脚本](../../../reuse/sdk_cancellation.py) · [原生事务检查](../../../../rust/formo_core/tests/events.rs) · [真实进程回放](../../../../rust/formo_cli/tests/model_session.rs)

Windows x64，Rust 1.100.1 GNU release。单客户端，预热一次，随后每组 9 次。从发送配方到解析随后 `ping` 的回复计时，含传输、执行和回复解码。输入为一根柱和 8,191 个共享摆放。事件页回查、检查 ID 唯一性、列表总数和撤销在计时外。使用 `FORMO_CLI` 指向对应版本的 release 程序，`FORMO_WALL_WASM` 按工作区基准脚本设置。本例不加载插件。

```text
python benchmarks/reuse/sdk_cancellation.py
python benchmarks/reuse/sdk_cancellation.py --control
```

在 `2c714726` 上只运行第一条。新版另加第二条的取消场景。正序首次传入的 `--control` 被 PowerShell 拆成多个参数，只采到了普通提交，故普通提交保留两组完整对照，取消只统计参数正确的一组。

| 普通提交，最快有效整次 | 基线 ms | 可取消版本 ms |
|---|---:|---:|
| 先基线再新版 | [9.3322](baseline.jsonl) | [11.9194](control.jsonl) |
| 先新版再基线 | [13.4502](baseline-reverse.jsonl) | [11.5035](control-reverse.jsonl) |

各 18 次的最快整次为 9.3322 和 11.5035 ms。新版本在这项对照中慢 2.1713 ms，两组顺序下方向不同。这里按新功能验收，未计提速，不继续调优。两个次序的进程峰值见对应 JSONL 的 `process` 行，单位字节。

| 通知延迟 | 取消成功 | 已进入提交 | 最快取消整次 ms |
|---|---:|---:|---:|
| 同次发送 | 9 | 0 | 0.0972 |
| 等待 1 ms | 9 | 0 | 1.7292 |
| 等待 3 ms | 4 | 5 | 4.7529 |

计时含主动等待，无法据此推断内部停止延迟。[全部试次](control-reverse.jsonl)中 `stable` 表示业务结果与预热相同。延迟 3 ms 的 5 次不同结果全部保留，均为提交先开始，每次完整创建 8,192 件、发布一次事件并可一次撤销。取消先到的 22 次均无新增对象或事件，修订未变。主机负载与调度会改变竞态分布。无论哪一方胜出都不能产生部分提交。
