# 桌面文档生命周期验收

[SDK 与权限](../../../../docs/formo-plugin-api.md#桌面文档生命周期) · [Model Info](../../../../rust/plugins/model_info/src/lib.rs) · [真实 WASM 测试与计时](../../../../rust/formo_plugin_host/tests/lifecycle.rs) · [桌面通道](../../../../rust/formo_workbench/src/plugin_lifecycle.rs) · [联测入口](../../../../tests/test_formo_model_observers.py) · [全部样本](trials.jsonl)

2026-12-17，Windows x64、Rust 1.100.1 GNU release、wasmi。一个独立进程按序测试，预热一轮，正式九轮。每轮只加载一次同一份已编译的 `formo_model_info.wasm`，各建四个独立实例。每次从创建订阅开始计时，送入 `attached`，把原文档的显示版本从 `r0` 换到 `r560`，再送入结束阶段，计至释放实例为止。核对两个回复的键、阶段和插件自定义状态。36 次正式订阅、72 次通知通过。没有同等旧实现，记录绝对耗时。

| 结束阶段 | 最快订阅全程毫秒 | 原始轮次 |
|---|---:|---:|
| 切换项目 `switched` | 1.0139 | 4 |
| 关闭 `closed` | 0.5055 | 4 |
| 同会话替换 `replaced` | 0.5564 | 4 |
| 离开顶层 `left_root` | 0.5027 | 6 |

每轮固定先运行切换，首次执行的额外开销会落在该位置，不能据此比较不同结束原因的代价。独立的模块加载阶段最快 8.5910 毫秒，在正式第 1 轮。每轮四行的 `load_ns` 代表同一次加载。两类最小值不相加。这里没有计入桌面线程排队、项目文件 I/O、图形绘制或操作系统关闭窗口的时间。

另外以真实桌面命令入口和临时工作台服务验证插件发现、旧绑定隔离、过滤后结束、取消、尚未确认、名字及权限错配、工作线程释放和卸载，检查文档修订与事件页保持不变。路由测试以已确认的状态重放，未执行真实关机。关闭路径不等待异步通知完成，进程退出时允许来不及送达。首次联测的两个 CLI 用例因构建过程中宿主和 WASM 的模式说明不同而在加载阶段被拒。统一构建后 60 项定向回归通过，未放松校验。

## 复测

从同一份源码构建，使用新的输出路径。命令从仓库根目录运行。

```powershell
cargo build --locked --release --manifest-path rust/Cargo.toml -p formo_model_info --target wasm32-unknown-unknown
$cargoTarget = (cargo metadata --locked --no-deps --format-version 1 --manifest-path rust/Cargo.toml | ConvertFrom-Json).target_directory
$env:FORMO_INFO_WASM = (Resolve-Path -LiteralPath "$cargoTarget/wasm32-unknown-unknown/release/formo_model_info.wasm").Path
$env:FORMO_LIFECYCLE_LOG = Join-Path $env:TEMP ("formo-lifecycle-" + [guid]::NewGuid() + ".jsonl")
cargo test --release --locked --manifest-path rust/Cargo.toml -p formo_plugin_host --test lifecycle -- --ignored --test-threads=1
```

如已配置 Cargo 输出目录，按实际目录指定模块路径。可在本记录目录执行以下代码复核正式轮次、通知数量、加载次数和最快值，或将文件路径替换为新记录。

```python
import json
from pathlib import Path
records=[json.loads(line) for line in Path("trials.jsonl").read_text(encoding="utf8").splitlines()]
phases=["switched","closed","replaced","left_root"]
assert len(records)==40
for i in range(10):
    batch=records[4*i:4*i+4]
    assert [r["end"] for r in batch]==phases
    assert len({r["load_ns"] for r in batch})==1
    assert all(r["trial"]==i and r["warmup"]==(i==0) and r["stable"]
               and r["notifications"]==2 and min(r["pair_ns"],r["load_ns"])>0 for r in batch)
for phase in phases:
    print(phase, min((r["pair_ns"],r["trial"]) for r in records if r["end"]==phase and not r["warmup"]))
print("load", min((r["load_ns"],r["trial"]) for r in records[4::4]))
```
