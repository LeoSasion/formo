# 连续画线的朝向与几何读取

Windows 10 x64，Rust 1.100.1 GNU release，Python 3.14.3，PySide6 6.11.3。两组各自交替执行，按相同次数中最快的有效整次计。全部样本有效。时钟为本机墙钟，未扣除调度等待。两组操作、测试边界和数量不同，不能相加或换算成帧率。

| 工作负载 | 对照 | 候选 | 最快有效整次 | 节省 |
| --- | --- | --- | ---: | ---: |
| [过渡宿主朝向](orientation.jsonl)，各六次 | Python | 生产扩展含转换 | 27.2275 → 12.4787 ms | 54.17% |
| [原生 96 段](native.jsonl)，各八次 | 逐段读取目标网格 | 复用本次修订的上个编辑句柄 | 3.6680 → 3.6280 ms | 1.09% |

## 朝向

[复测脚本](../../../reuse/sdk_native_drawing.py)生成 2,042 组向量。包括三个主平面、正反方向、3 至 512 个点、近临界倾角、退化环、大坐标以及随机样本，固定种子 204405。预热一次。两版共用同一批 `QVector3D`，计时只包住每组调用并收集轮廓。逐次比较完整对象身份和顺序。原版来自 `4e28d5ca` 的 `core/edits.py`，扩展源码指纹 `979ed19c454bed7e`，算术检测为 `msvc`。后续验证版格式化过绑定并调整其他调用处。该项只证明在过渡宿主里的朝向判断成本，独立桌面直接链接 Rust。

[交付扩展复测](recheck.jsonl)使用指纹 `484bd895a19d3dc4`，两版各六次，2,042 组输入与初测逐项相同。最快整次 28.0726 → 14.1185 ms，节省 49.71%。这组复测单独计，未混用两批样本的最小值。

在仓库根目录使用已安装对应开发扩展的环境运行。基准来自本仓库的固定提交。输出写入新目录。

```powershell
$trial = New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))
git show 4e28d5ca:core/edits.py | Set-Content -Encoding utf8 -LiteralPath "$trial/old_edits.py"
python -B -m benchmarks.reuse.sdk_native_drawing "$trial/old_edits.py" "$trial/orientation.jsonl"
```

临时 `rust-anything` 单元与上述正式绑定分开验收。完整函数单元覆盖 33/33 行，3,464 条录制、370 条新输入和 400 条扰动输入完全一致，留出种子 8601。隔离桥的计时不作为正式路径的证据。

## 原生画线

[原生桌面测试](../../../../rust/formo_workbench/src/native/tests.rs)从新文档开始，按真实桌面命令构建半径 4 米的 96 段轮廓。首段后每次确认一个端点，最后一段闭合。整个计时包括参数转换、修订检查、目标读取、模型事务、工作台快照和 FM 内存编码。启动、重开验证、写盘、操作系统输入和 GPU 绘制在计时外。核对原对象 ID、96 条边、94 个三角形、重开后原始文件字节。两种构建都先运行一次完整用例做正确性检查。正式测试各八个新进程，交替先后顺序。表中只相差 0.0400 ms，不据此宣称用户能感知加速。按末轮低于 15% 的规则结束调优。

对照在本次实现的提交前构建，每段续画按 `read_meshes` 读选中对象。同树加上 `Project.last_edit`、匹配修订和路径、事件后清空这三处逻辑再构建候选。两份测试程序的 SHA-256 和逐次输出见原始记录。复测当前版可运行以下命令。

```powershell
cargo test --manifest-path rust/formo_workbench/Cargo.toml --locked --release --lib --features standalone,qa-benchmark native::tests::drawing_beyond_the_lineage_window_retains_every_edge_and_can_reopen -- --exact --test-threads=1 --nocapture
```
