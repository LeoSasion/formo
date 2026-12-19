# 从模型提交到观察器读完变更

[资源契约](../../../../docs/formo-api.md#mcp-修订通知) · [订阅实现](../../../../rust/formo_cli/src/session/revision.rs) · [回归](../../../../tests/test_formo_model_notifications.py) · [实测](../../../reuse/sdk_notifications.py) · [校验](../../../reuse/check_notifications.py)

## 实测

每次原子提交两个长方体，等待 `notifications/resources/updated`，再经原生 MCP 调用公开 Rust 插件 `formo.info.activity` 读完该事件。计时从发出提交到取得完整插件结果。确认只收到目标 URI，回放条目与原始操作的事件相同，插件报告一个事务、净增两件，游标等于提交修订。每组预热一次后测九次，取最快有效整次。三版共 81 个正式样本。下表单位为毫秒。

| 路径 | [轮询](poll.jsonl) | [提交后唤醒](wake.jsonl) | [复用传输客户端](reader.jsonl) |
|---|---:|---:|---:|
| 主项，绑定工作台的同一 MCP 发起提交 | 205.5296 | 2.5641 | 2.4639 |
| 工作台另一入口提交，MCP 空闲订阅 | 204.5136 | 205.8050 | 204.5823 |
| 独立原生 MCP 自有文档 | 1.0565 | 1.0864 | 0.9779 |

第一轮让确认过的本进程写入在回复发出后唤醒后台读取，节省 98.7524%。线程在发送提示前通过工作台再次检查绑定。第二轮只复用本线程的 HTTP 客户端，仍逐次读取连接信息并核对授权，节省 3.9078%。采用后按末轮低于 15% 停止。独立入口的第一轮有变慢。

外部编辑仍由订阅线程每次闲置 250 毫秒后检查。该测例的请求间隔包含上一次回放、垃圾回收及刷新授权等准备步骤，计时起点落在轮询周期内。不能用这个最快值推断交互延迟上限。记录中的 `before`、`after` 是测试驱动的工作集，单独标记 `server` 的行是工作台服务，单位为字节。未分离 CLI 进程的订阅增量内存。[先导测试](probe.jsonl)只有外部和本地两条路径，没有计入正式对照。

## 复测

Windows x64，Core Ultra 9 285K，Rust 1.100.1 GNU release，Python 3.14.3。按[构建说明](../../../reuse/README.md)依次使用 `a6f33509`、`d78d6ec8`、`14205d54` 的 CLI。复用同一工作台及 `formo_core` 扩展、Wall 和 Model Info WASM。三版计时使用 `a6f33509` 的测试驱动和 stdio 测试助手。之后助手增加异步响应分流以覆盖写入和通知交错。测试需安装项目测试依赖。每次只运行一个客户端。设置 `FORMO_CLI`、`FORMO_WALL_WASM`、`FORMO_INFO_WASM` 为对应文件路径。由脚本启动私有本机服务并申请临时授权。日志只记录数量、主题、用时和内存。

```powershell
$env:FORMO_AUDIT_RUNS = '9'
$env:RAYON_NUM_THREADS = '1'
$env:OMP_NUM_THREADS = '1'
python -B benchmarks/reuse/sdk_notifications.py | Set-Content "$dest/$stage.jsonl" -Encoding ascii
python -B benchmarks/reuse/check_notifications.py $dest
```

`$stage` 依次取 `poll`、`wake`、`reader`。使用独立的新目录 `$dest`，三版记录齐全后执行校验。功能回归执行 `python -m pytest -q tests/test_formo_model_notifications.py tests/test_formo_model_observers.py tests/test_formo_model_events.py`。
