# 交互工具的有序输入与可合并移动

[SDK 工具声明](../../../../rust/formo_plugin_api/src/tool.rs) · [提供器声明](../../../../rust/formo_plugin_api/src/provider.rs) · [桌面队列](../../../../rust/formo_workbench/src/plugin_tools.rs) · [验证与计时](../../../../rust/formo_workbench/src/plugin_tool_motion_tests.rs)

原先工具未消费的输入超过 32 条会导致本次交互中止。保留逐条传递作为默认策略。墙体工具与测量网格都允许后续有效位置替代前一位置，宿主才能在等待预览时暂存最新移动。正常逐帧输入没有积压，仍处理每一步。按键、确认、按钮、没有推断点、命中手柄和修饰键改变都划分独立的区间。单测覆盖 4,096 次连续移动后鼠标停住、更新投影但位置不变、失焦、满队列与按键顺序。激活回复到达前和不允许合并的输入仍受原队列上限约束。

## 验收

同一 Windows x64 release 桌面测试程序，使用真实 egui 投影记录和 WASM 插件。启动工作线程并激活，点击起点，经过 24 个不同位置后确认。逐帧组每移动一次等一次预览，突发组在读取回复前连续发送移动和确认。计时从启动交互到收到模型请求，包括线程、队列、回调、配方和结果校验。预先获取输入帧并装载注册表，不含 GPU、绘制、实际提交及网络。表中比较已声明可被替代的预览策略，不能用于要求保存全部中间采样的工具。

| 负载 | 逐条处理（毫秒） | 允许合并（毫秒） | 节省 | 移动预览数 |
| --- | ---: | ---: | ---: | ---: |
| 墙体逐帧 | 6.2994 | 5.6021 | 11.07% | 24 → 24 |
| 墙体突发 | 4.4846 | 2.0965 | 53.25% | 24 → 2 |
| 墙体与网格逐帧 | 9.5650 | 9.5993 | −0.36% | 24 → 24 |
| 墙体与网格突发 | 8.1656 | 2.8967 | 64.53% | 24 → 2 |

对照用 `2f811a72` 的插件，新组用本次插件。每组每项预热一次再记录 9 次，按[旧一](before.jsonl)、[新一](native.jsonl)、[新二](native2.jsonl)、[旧二](before2.jsonl)运行。各版各项 18 次，取最快有效整次。另外交叉验证[仅墙体声明](mixed-wall.jsonl)及[仅测量网格声明](mixed-survey.jsonl)，每种 36 次，未用于表内计时。全部 216 次有效。带网格时缺少任一声明，均逐条传递。相同捕捉条件下，最终端点和完整模型请求逐字段相同。有网格时终点吸附在 `[0.5, 0.5, 0]` 米。两组逐帧变化都小于 15%，结束这部分调优。

## 复测

在两个版本中分别执行第一条命令，将生成的 `formo_wall_tool.wasm` 与 `formo_survey.wasm` 的绝对路径按平台的路径列表分隔符组合成 `FORMO_WASM_PLUGINS`。在新宿主中设 `FORMO_WASM_ALLOW_MODELING=1`。`FORMO_QUEUE_EXPECT` 分别取 `0`、`1`、`wall`、`survey`，表示不声明、两者声明、仅墙体声明、仅网格声明。它只用于测试断言。每次设置独立的 `FORMO_AUDIT_LABEL` 和未用过的 `FORMO_TOOL_LOG` 文件名。

```text
cargo build --release --frozen --manifest-path rust/Cargo.toml --target wasm32-unknown-unknown -p formo_wall_tool -p formo_survey
cargo test --release --frozen --manifest-path rust/formo_workbench/Cargo.toml --lib measure_queued_tool_moves -- --ignored --test-threads=1
```

没有给正式产品增加策略开关。旧宿主严格校验清单，实测加载带新字段的模块时拒绝，需一起更新。新宿主接受不带声明的模块。
