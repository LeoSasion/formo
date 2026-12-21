# 工具、捕捉和确认的协作取消

[交互回放](../../../../rust/formo_plugin_host/tests/tool_replay.rs) · [桌面队列](../../../../rust/formo_workbench/src/plugin_tools.rs) · [燃料检查](../../../../rust/formo_plugin_host/src/fuel.rs) · [跨入口验证](../../../../tests/test_formo_rust_tools.py)

桌面中止交互时，独立的取消信号可在输入队列已满时生效。启动、指针提供器、工具回调和确认后的配方生成共用宿主管理的检查。模块状态和授权在执行期间可以改变。交给引擎前仍须申请分发许可。没有新增 WASM 导入，执行总预算不变。

## 成本和边界

在同一台 Windows x64 主机上依次测试 `e38b073e` 和修改后的 release 宿主。用同一份墙体和测量网格 WASM，每次点击起点、移动 64 次、确认并生成请求。每次移动都检验 12 条预览边。参数与整份模型请求相同。无窗口回放覆盖内置的模块状态检查，未包含实际桌面授权锁、排队、绘制、提交和网络。下列数据只表示正常完成一整次工具交互的成本，不表示取消延迟。

| 负载 | 修改前（毫秒） | 修改后（毫秒） | 增加 |
| --- | ---: | ---: | ---: |
| 包含读取及注册墙体模块 | 17.0220 | 17.6374 | 3.62% |
| 复用注册表，单工具 | 7.1707 | 7.5752 | 5.64% |
| 复用注册表，同时启用独立拾取与捕捉 | 12.8679 | 13.7322 | 6.72% |

每组 1 次预热、9 次记录，两组共 18 次，三项两版共 108 次有效样本。取每个负载每版最快完整样本。保留在途取消及撤权检查，本项无加速收益，停止调优。

## 复测

在两个构建目录分别设置 `FORMO_WALL_TOOL_WASM` 和 `FORMO_SURVEY_WASM` 指向同一对 release 插件。设置 `FORMO_AUDIT_LABEL` 为本组名，运行以下两个测试前分别设置 `FORMO_TOOL_LOG` 为新的结果文件。输出包含各次的激活时长和每帧处理时长。

```text
cargo test --frozen --release --manifest-path rust/Cargo.toml -p formo_plugin_host --test tool_replay tool_latency -- --exact --ignored --test-threads=1
cargo test --frozen --release --manifest-path rust/Cargo.toml -p formo_plugin_host --test tool_replay independent::tool_latency_providers -- --exact --ignored --test-threads=1
```

| 顺序 | 含注册 | 复用注册表 |
| --- | --- | --- |
| 旧一 | [墙体](before-tool.jsonl) | [对照与捕捉](before-inputs.jsonl) |
| 新一 | [墙体](native-tool.jsonl) | [对照与捕捉](native-inputs.jsonl) |
| 新二 | [墙体](native2-tool.jsonl) | [对照与捕捉](native2-inputs.jsonl) |
| 旧二 | [墙体](before2-tool.jsonl) | [对照与捕捉](before2-inputs.jsonl) |

非计时回归在启动、工具事件、配方生成和捕捉投影期间分别令宿主检查失败，确认工具不再返回可提交请求，之前的预览与手柄清空。桌面测试包含焦点丢失、关闭、待处理确认、满队列及启动后立即释放。取消检查是协作式的，长指令、模块装载和初始化仍可能延迟响应。
