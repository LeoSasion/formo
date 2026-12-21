# 共享定义的边面诊断

[协议](../../../../docs/formo-api.md#按原始边界诊断面与边) · [原始边界实现](../../../../rust/formo_core/src/model/topology/diagnosis.rs) · [插件](../../../../rust/plugins/solids/src/lib.rs) · [跨入口和回滚](../../../../tests/test_formo_model_skin.py)

## 完整调用

在同一 Windows x64 主机上使用 Rust 1.100.1 GNU release 和 Python 3.14.3 计时。每次只有一个 FORMO 客户端。基线为 `43d51b6a`，分别使用对应版本的 CLI 和 WASM。每次调用 `formo.solid.inspect`，从请求编码到接收及解码 MCP 回复。先创建一个真实圆柱。首次指同一进程第一次调用该插件，进程启动和创建模型在计时外。复查在同一进程内进行。检查修订、原始边面数、摆放、空的问题列表和归一对象 ID 后的数据摘要。全部 10 组的摘要与原版一致。

每种操作每组预热一次后各测 9 次，顺序为[原版](before.jsonl)、[迁移版](native.jsonl)、[迁移版复测](native2.jsonl)、[原版复测](before2.jsonl)。共 360 个有效样本。每格取该版本 18 次中最快的完整一次，单位毫秒。主场景为同会话复查最高分段数的圆柱。

| 分段数 | 原版首次 | 迁移版首次 | 首次节省 | 原版复查 | 迁移版复查 | 复查节省 |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 16 | 3.6842 | 3.6344 | 1.35% | 1.5171 | 1.4187 | 6.49% |
| 256 | 4.2329 | 3.7836 | 10.61% | 2.1257 | 1.5669 | 26.29% |
| 768 | 6.0930 | 3.9834 | 34.62% | 3.6389 | 1.7860 | 50.92% |
| 1,024 | 6.6187 | 4.1906 | 36.69% | 4.3347 | 1.9535 | 54.93% |
| 2,048 | 9.2695 | 4.6216 | 50.14% | 6.4412 | 2.3773 | 63.09% |

2,048 段的进程峰值工作集在原版最高 19.75 MiB，迁移版最高 19.69 MiB，包含建模和插件加载。此差异不足以说明常驻内存下降。早先的[完整网格传输](../sdk-transfer-3/README.md)仍用于需要点、环和邻接的自定义算法。

## 输入与运行边界

[实际传输记录](transfer.jsonl)另有 144 个有效样本。8 个规模各测 9 次完整网格和诊断数据。前者用未知命令只解码网格，后者调用真实 `inspect`。用相同长度的命令名与同一包装比较输入字节数，两路处理内容不同，不能比较耗时。2,048 段时完整网格载荷 163,518 字节，诊断载荷 657 字节。该规模下诊断包装和导出函数执行合计最快 0.5582 毫秒，线性内存 1,245,184 字节。这里不含宿主的几何计算、进程传输和输出验证，不与其他阶段相加。该独立实验使用更高的观测上限，正式授权和预算由上面的完整调用验证。

[大列表回归](../../../../tests/test_formo_model_skin.py)使用 5 个独立定义，每个有 8,191 条孤边。首个候选按普通回调计费，单个列表就报 `plugin_budget`。修正为按实际传输的问题下标借用已有预算，单次和总上限不变。与基线一样，当前插件一次能检查两个这样的定义。三个触及执行上限。五个定义原版先触及输入字节限制，本版触及执行上限。直接 `inspect_skin` 可一次读完 40,955 条边。插件分成两份双定义加一份单定义，合并后与直接结果一致，失败和重试期间没有事件或写入。

[双房间例子](../../../../examples/model/inspect-skin.json)、孔洞、自由边、开放面、非流形、显式隔断、共享镜像、嵌套路径、延迟网格、版本冲突、末步失败、撤销重做和文件重开单独验收。标记为隔断的面是活动工作台的数据，原生文件没有增加该字段。回归不将其当成永久标注。方向一致性、全局朝向和体积是不同判定。

## 复测

分别构建对应版本。设置 `FORMO_CLI`、`FORMO_SOLIDS_WASM` 和 `FORMO_WALL_WASM` 为该版本产物的绝对路径。在仓库根目录以现有测试环境运行[完整命令脚本](../../../reuse/sdk_inspection.py)。本版的[传输实验](../../../../rust/formo_plugin_host/src/transfer.rs)另用一个全新日志路径。

```powershell
$env:FORMO_AUDIT_RUNS = '9'
$env:FORMO_AUDIT_LABEL = 'native'
python -B -u benchmarks/reuse/sdk_inspection.py
$env:FORMO_TRANSFER_LOG = Join-Path $env:TEMP 'formo-inspect-skin-transfer.jsonl'
$env:FORMO_AUDIT_LABEL = 'inspect_skin'
cargo test --release --locked --manifest-path rust/Cargo.toml -p formo_plugin_host --lib transfer_cylinders -- --ignored --test-threads=1
```
