# 移除单个误画对象的原生 MCP 对照

Windows x64，Rust 1.100.1 GNU release，Python 3.14.3 只驱动客户端。相同源文件 760,609 字节，含一块楼板、一根定义柱和 5,000 个共享柱副本。桌面可显示的规模，不测绘图。每个操作独立启动 MCP，打开同一文件，加载墙体示例，读取修订，单独确认一个 ID 后提交。计时从客户端发起建模调用到收到并解码整条回复，不含启动、打开、验证、撤销重做、保存或重新绘制。

| 移除一个对象 | [逐次精算](before.jsonl) | [沿用容量上界](after.jsonl) | 最快有效整次节省 | 进程峰值工作集，前后 MiB |
| --- | ---: | ---: | ---: | ---: |
| 中间的柱副本 | 1.5687 ms | 0.5712 ms | 63.588% | 14.63 / 14.43 |
| 第一项独立楼板 | 1.6841 ms | 0.6678 ms | 60.347% | 14.60 / 14.41 |

每格 1 次预热、7 次正式运行。四组均无失败，保留所有样本。只比较相同操作。峰值取正式运行中收到回复时观察到的进程启动以来最高工作集，包含启动和读取文件。所有运行检查唯一事件、单步撤销重做和另存后的对象顺序。计时前后使用同一输入。每一对输出文件逐字节相等，原文件不变。每次只节省约 1 毫秒，停止调优。

## 复测

在同一份 `remove_objects` 实现上编译两份原生 CLI。基线仅把 [`next_fm_bound`](../../../../rust/formo_core/src/model/document/output.rs) 对 `patch.removal.is_some()` 的返回改为 `usize::MAX`，触发向计数器完整编码。正式实现保留原上界。移除独占一笔事务，拒绝转移所有权、破坏引用和改变存量曲线编号。原型序号只可能减小，锚点证明长度固定。若预留值已超限，仍按原写入器精算。

两次使用相同的 [驱动](../../../reuse/sdk_native_removal.py)、输入目录和 release 插件，只切换 `FORMO_CLI` 到相应可执行文件，顺序为 before、after。下列命令在仓库根目录执行，`$bench` 取新的测试目录，后一次复用同一目录。驱动保留原输入和每个另存，测试名不可重复。

```powershell
$env:FORMO_AUDIT_RUNS = '7'
$env:FORMO_WALL_WASM = $wallWasm
$env:FORMO_CLI = $beforeCli
python -B benchmarks/reuse/sdk_native_removal.py $bench before
$env:FORMO_CLI = $afterCli
python -B benchmarks/reuse/sdk_native_removal.py $bench after
```

实测 CLI 的 SHA-256 前缀分别为 `482b77581df5f36d`、`0305b1a6ff977553`。新建样板会生成新的文档与对象 ID，独立复测只在同一批内比较摘要。
