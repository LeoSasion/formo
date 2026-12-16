# 版本化楼层表与模型事务

[驱动](../../../reuse/document_data.py) · [原始样本](checked.jsonl) · [各组最快整次与结果摘要](../sdk-records.tsv) · [插件代码](../../../../rust/plugins/levels/src/schedule.rs) · [文件、中断和回滚测试](../../../../tests/test_formo_record_versions.py)

## 结果

`51a20305`，Windows x64 GNU，Rust 1.100.1 release，Python 3.14.3。每组预热一次、测九次，取核对成功的最快整次。表内单位为毫秒，包含各入口发出请求至收到回执，进程启动、获取修订和验收步骤在计时外。原生 MCP 与绑定工作台的 MCP 分别测直接配方和实际 Rust WASM 插件。当前插件要读回旧版数据、核对类型、生成并校验方案。旧实验的未版本化数据没有覆盖这些语义。此处只报告绝对成本。

| 入口 | 升级 128 层 | 更新表并摆放 128 件 | 读表 | 写后读 60,627 字节 | 拒绝失效来源 |
|---|---:|---:|---:|---:|---:|
| 原生 stdio | 0.4445 | 0.5930 | 0.3064 | 0.9323 | 0.3886 |
| 原生 MCP | 0.4988 | 0.7354 | 0.3711 | 1.3557 | 0.5102 |
| 原生 MCP 插件 | 1.9337 | 3.6890 | 0.9313 | — | 3.4460 |
| 工作台内核接口 | 0.5547 | 1.0153 | 0.2270 | 0.6835 | 0.2918 |
| 工作台 HTTP | 15.6662 | 13.3019 | 13.6084 | 15.1344 | 17.0683 |
| 绑定 MCP | 1.7466 | 2.5177 | 1.3879 | 3.0506 | 1.6450 |
| 绑定 MCP 插件 | 3.8830 | 6.1670 | 1.9424 | — | 5.1744 |

33 组共 297 次，含 63 次按预期拒绝并确认原表、几何与历史未被覆盖。每笔成功升级或摆放都复查对应的来源、完整楼层表与撤销结果。逐件核对名称、稳定引用、共享定义和坐标。大记录由建模命令直接管理。拒绝耗时单列。HTTP 测试进程与 MCP 的网络实现不同，保留实际波动。进程工作集峰值为 stdio 6.55 MiB、原生 MCP 19.03 MiB、绑定 MCP 18.22 MiB，工作台服务在 HTTP 和绑定两段结束时分别为 99.30 和 100.00 MiB。原始记录中的 Python 测量进程还含测试数据，不能将各进程峰值相加。

[首轮完整样本](excluded/guarded.jsonl)中，大记录的摘要还含各文档独立生成的来源 ID。修正驱动，先复核真实引用，再按创建顺序统一摘要中的 ID。等次数全部重测，五个业务用例各自在所有适用入口的摘要一致。

## 复测

使用与上述提交相同的 CLI、工作台扩展和插件。按[多插件构建步骤](../../../reuse/README.md#多插件会话)设置 `FORMO_CLI`、`FORMO_WALL_WASM`、`FORMO_LEVELS_WASM` 的绝对路径，停止其他测试客户端。以下命令在仓库根目录执行，验证当前收录的全部样本并生成独立测量文件。

```powershell
$env:FORMO_AUDIT_RUNS='9'
$env:RAYON_NUM_THREADS='1'
$env:OMP_NUM_THREADS='1'
$dest=Join-Path $env:TEMP ([guid]::NewGuid().ToString()+'.jsonl')
python -B benchmarks/reuse/document_data.py > $dest
python -B benchmarks/reuse/summary.py benchmarks/results/reuse --only index records
```
