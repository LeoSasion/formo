# Windows 下的三套解释器与 IFC 依赖复查

[返回验收](README.md) · [复现环境](reproduction.md) · [删除修复后的主测试](erase.md) · [NumPy 兼容修复](runtime-checks.md) · [原版与迁移版的性能比较](runtime-312.md)

工作区交付版 `E145k` 使用同一份 Windows x86_64 的 abi3 扩展，指纹为 `0dcb80c6754ee592`。本次将另外两套解释器的回归范围从 119 个文件扩展到与主环境相同的 571 个。三个环境都分别检查了未配备和已配备 IFC 独立校验库的情况。**配置相同时，三个解释器在每一批的通过数、跳过原因、预期失败和未选数都一致。**

## 六次回归各自的结果

| Python | NumPy | IfcOpenShell、pypdf | 通过 | 跳过 | 预期失败 | 未选 |
|---|---|---|---:|---:|---:|---:|
| 3.14.3 | 2.5.5 | 未配置 | 7,508 | 85 | 1 | 801 |
| 3.14.3 | 2.5.5 | 已配置 | 7,593 | 12 | 1 | 801 |
| 3.12.10 | 2.5.5 | 未配置 | 7,508 | 85 | 1 | 801 |
| 3.12.10 | 2.5.5 | 已配置 | 7,593 | 12 | 1 | 801 |
| 3.11.9 | 1.26.4 | 未配置 | 7,508 | 85 | 1 | 801 |
| 3.11.9 | 1.26.4 | 已配置 | 7,593 | 12 | 1 | 801 |

每行包含 20 批串行测试。各行高度重叠，不累计计数。3.14 已配置一行来自[主环境原始批次](erase/test-batches.tsv)，其余五行另行执行。3.12 已配置一行报告完整重跑结果，第一次的 20 批中有一项超时，经过及原始结果在下方单列。选择范围为工作台服务和共用建模代码，未运行完整旧界面测试。按 `not slow` 筛选的范围外另做的千次拓扑随机测试不在表内。部分批次同时有其他计算任务在运行。秒数只用于排查测试进程耗时，不用于解释器、语言或算法的性能排序。

[120 个进程的返回码与结果](runtime-batches.tsv) · [pytest 终端输出](runtime-output.txt) · [全部跳过位置与条数](runtime-skips.tsv)。终端输出统一了换行和本地目录名。保留原始警告，例如捕捉测试向边索引传入非有限数时的 NumPy 警告。

### 为什么少了 85 个通过，却只多了 73 个跳过

未配置时不提供 IfcOpenShell 和 pypdf，已配置时使用 IfcOpenShell 0.9.0.post1 与 pypdf 6.21.4。**额外跳过的原因全部指向 IfcOpenShell**。八个文件中，有六个文件在单个用例运行时才检查依赖，涉及 71 个用例。另两个在收集时检查，pytest 将整个文件报为一次跳过。

- [所有者与时间记录](../../../tests/test_ifc_owner_history.py#L15)选择了 10 个用例。缺少依赖时只显示一个跳过。
- [IFC 实体与几何校验](../../../tests/test_ifc_validation.py#L19)选择了 4 个用例。缺少依赖时也只显示一个跳过。

因此未配置时增加的跳过数是 71 + 2，恢复后增加的通过数是 71 + 10 + 4。已配置的 12 项跳过仍涉及平台目录权限、glibc、同级工程、图形上下文或外部工具。预期失败为编辑共享组件时其他实例要等退出编辑才同步的[已知用例](../../../tests/test_component_copies_follow_edits.py)。

### 工作台图纸预览的两种失败

**3.12 首次配齐依赖时有一项失败。** [工作台图纸用例](../../../tests/test_workbench_sheets.py#L308)先检查栅格绘图能力，再实际预览、出图、移动对象、撤销和切换矢量模式。首次回归在[请求 PNG](../../../tests/test_workbench_sheets.py#L332)时超过了[单个请求 15 秒](../../../tests/test_formo_workbench.py#L918)的限制。该次 20 批合计 7,592 通过、1 失败、12 跳过、1 预期失败、801 未选。第 0 批结束 610 秒后，仍有一个属于该测试的无窗口栅格子进程，父进程已经退出。核实了路径、参数和启动时段后，单独结束这个测试进程。

另在 Python 3.12.10 上按交付版、原版、原版、交付版、交付版、原版的顺序，用新进程运行同一用例。原版三次通过，交付版两次通过。另一次交付版在[检查栅格能力](../../../tests/test_workbench_sheets.py#L330)时得到不可用，尚未发出 PNG 请求。这与首轮的超时分开记录。两版对单个 HTTP 请求都保留 15 秒限制。工作台就绪文件的[读取重试](../../../tests/test_formo_workbench.py#L898)发生在请求之前。整套 20 批从头复跑后全部批次退出码为零，没有修改门限、用例或渲染实现。

[栅格进程及原始失败记录](runtime-raster.json)来自各次 pytest 隔离目录中本批最后一份 [OpenGL 报告](../../../views/viewport/gl_setup.py#L55)。测试宿主使用 offscreen，工作台在 Windows 上另外启动[隐藏的图纸进程](../../../scripts/workbench_sheets.py#L525)。报告标记为 `windows`、`compatibility` 和 `software=yes`。实际渲染器为 VMware, Inc. 的 Gallium 0.4 on llvmpipe（LLVM 3.6，256 bits），OpenGL 3.0 Mesa 11.2.2。属于软件兼容路径，未验证硬件显卡。报告只表明上下文已读到这些信息，不能证明每一个请求都完成了绘制。

为单独检查[能力检测](../../../scripts/workbench_sheets.py#L535)，再用 24 个全新的 Python 3.12.10 进程调用同一个 `raster_available()`。按原版、交付版、交付版、原版的次序重复六轮，逐个关闭后切换。只在父进程记录对 `Popen.wait` 的调用，保留原有的 8 秒限时和返回值。原版 12/12 可用、0 次超时、12 份上下文报告。交付版 12/12 可用、0 次超时、12 份上下文报告。这是独立的探测结果，不能由此确定先前 HTTP 请求超时的原因。记录保留原始失败，没有延长限时或修改旧界面。

### 交付工具单独验证

为每个解释器另行配置 [DWG 与 PDF 校验器](runtime-checks.md)，对比 `dd3ee084` 和 `E145k`。在每种解释器中分别验证两次 DWG 往返和四份工作台交付包。每份包检查 IFC4X3、两份 PDF/A 和 21 项质量结果。两版对同一源工程的重新读取结果一致，故意触发交付拒绝时保留原档。不同批次的文件名、检查项和版本可以对照，[交付记录](runtime-deliveries.json)中保留原始文件摘要。独立生成的工程含生成时间和独立标识，不能要求几个 ZIP 的整体字节相同。

使用 LibreDWG 0.15、veraPDF 1.30.4 和 Temurin 21.0.13.1。未验证 Windows 打包配置锁定的 LibreDWG 版本。这项补测仅针对两个实际操作，不把其他跳过项算成通过，也不改变主表。

## 如何核对

先按[复现指引](reproduction.md)准备开发环境、已安装的扩展和单独解压的实验目录。开发版 OpenSKP 使用 `c0bbeaa6`。共同依赖包括 pytest 9.2.0、PySide6 6.11.3、Shapely 2.2.0、manifold3d 3.5.5、ezdxf 1.4.5 和独立构建的缩略图测试库。不同 Python 版本使用各自匹配的二进制依赖。切换测试环境前先关闭当前测试客户端。

在解压目录中，将 `$repo` 指向交付工作区。在具备 IFC 校验依赖的环境中运行以下命令。它会把每一批的计数与归档的主环境对照。

```powershell
python post_suite.py --repo $repo --out local-with-ifc
python -m pytest -q --collect-only -m 'not slow' "$repo/tests/test_ifc_owner_history.py" "$repo/tests/test_ifc_validation.py"
```

若另用没有这两项依赖的环境，从同一个归档选择测试。用以下命令取得原始计数，并和[未配置的逐批记录](runtime-batches.tsv)核对。两个配置的通过数不同，不能直接拿已配置的通过数作参考。下面只读取选择表和启动测试，日志写在新目录中。

```powershell
@'
import json, sys
from collections import Counter
from pathlib import Path
import post_suite as checks

repo = Path(sys.argv[1]).resolve()
out = Path("local-without-ifc")
suites = json.loads(Path("validation/end_suite/suites.json").read_bytes())
checks.run(repo, [*suites, checks.EXTRA], out)
records = [json.loads(line) for line in (out / "results.jsonl").read_bytes().splitlines()]
assert len(records) == 20 and all(item["code"] == 0 for item in records)
total = Counter()
for i in range(20):
    total.update(checks.stats(out / f"batch-{i:02d}.log"))
print(total)
'@ | python - $repo
```

准备好[实际交付工具](runtime-checks.md)后，在已重建 `A` 和 `E145k` 的解压目录运行 `python delivery_check.py E145k --repo $repo --out local-delivery.json`。命令会验证转换器和测试文件摘要，生成独立交付结果。该项需要 IFC、pypdf、DWG 和 PDF 校验依赖。
