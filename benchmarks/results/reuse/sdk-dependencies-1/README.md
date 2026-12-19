# 按摆放读取间接依赖和工作台外部修订通知

[公开协议](../../../../docs/formo-api.md#读取摆放的间接依赖) · [工作台回放测试](../../../../tests/test_formo_model_dependencies.py) · [通知测试](../../../../tests/test_formo_model_notifications.py) · [整次样本索引](series.tsv) · [复算脚本](../../../reuse/check_dependencies.py)

## 外部编辑到读取完成

Windows x64，Core Ultra 9 285K，Rust 1.100.1 GNU release，Python 3.14.3。单客户端串行运行。预热一次后记录九次，比较最快有效整次，单位为毫秒。每次提交两个盒子，收到只含 URI 的提示，随后由公开 Model Info WASM 回读完整的一笔。核对修订、事件内容、事务数量、对象数和净变化。计时从提交前开始，至观察器回复在驱动内解码完成。建连、初次订阅、鉴权续期和验证在计时外。通知本身不推进游标。

主项是[通知脚本](../../../reuse/sdk_notifications.py)的 `workbench.commit_notice_observe`，工作台直接提交，另一进程内已绑定的 MCP 等待。另两列分别是绑定的同一 MCP 发起提交和独立进程内文档。三个入口各计完整调用，不能拼接不同试次的耗时。

| 版本 | 工作台外部写入 | 绑定 MCP 写入 | 独立文档 | 主项末轮决策 |
|---|---:|---:|---:|---|
| [轮询](poll.jsonl) | 206.7047 | 2.9960 | 1.1650 | 对照 |
| [有界等待](wait.jsonl) | 17.4462 | 2.8053 | 1.1662 | 节省 91.5598%，保留 |
| [只给等待连接即时发送](nodelay.jsonl) | 2.6395 | 2.6894 | 1.1471 | 节省 84.8706%，保留 |
| [扩至其余 MCP 回复](transport.jsonl) | 16.8860 | 2.6858 | 1.1083 | 主项变慢，撤回，按 0% 停止 |

保留版的外部写入第 2 次最快，另外 8 次为 16.8251 至 18.4385 毫秒。2.6395 毫秒只代表本组最快一次。初版等待的独立文档测量略慢。无真实窗口调度、绘制或网络服务，不据此承诺帧率或延迟上限。工作台只保留最多 16 个待响应连接。按授权复核后发一个字节的提示，慢读、取消或断开不影响已完成的提交。名额不足时在订阅成功前拒绝。另见[实现](../../../../scripts/workbench_mcp.py)及[订阅线程](../../../../rust/formo_cli/src/session/revision.rs)。

### 版本对照

四组都用 `43953394` 的内核、SDK 和 Model Info。首次尝试用旧 CLI 直接载入新 WASM，宿主拒绝了不同的协议模式，未建立订阅、无计时样本。随后使用相同的 SDK 和 WASM 重新构建轮询对照。实际测量的旧 CLI 取自 `061d909f`，其余 Rust 源码取自 `43953394`，等价于该提交的完整 Rust 工作区。轮询与等待两版都用 `2d1f71b3` 的工作台服务。等待版 CLI 来自 `2d1f71b3`。后两组复用该 CLI，工作台服务分别用 `a96f7f03` 和在独立验证副本中从该提交应用[未采用的补丁](transport.patch)。所有组均使用同一份新版测试驱动。

## 按范围读取和筛选

[依赖脚本](../../../reuse/sdk_dependencies.py)创建一个带材质的顶层原型和一栋 50 层、每层 100 个摆放的装配。叶件与原型共用几何，但材质与层归属独立。检查所有 ID、资源名、输出顺序、未写历史、一步查询与插件调用的一致性。叶件和整树均只需要一个根、一个定义和一个图层键。另测顶层原型加嵌套叶件的组合范围。作用域不含网格。没有等义的旧版命令，表中是新增能力的绝对成本。

| 最快整次，毫秒 | [独立 MCP](keys.jsonl) | [绑定工作台](keys-bound.jsonl) |
|---|---:|---:|
| 嵌套叶件，直接配方 | 0.1886 | 0.8319 |
| 嵌套叶件，Inspector | 0.8555 | 1.5839 |
| 整棵装配，直接配方 | 0.7907 | 5.3582 |
| 整棵装配，Inspector | 1.4844 | 6.1063 |
| 组合范围，Inspector | 0.8720 | 1.6118 |
| Model Info，命中 16 笔 | 1.1657 | 1.7988 |
| Model Info，命中 8 笔 | 0.9941 | 1.6684 |
| Model Info，空页 | 0.1695 | 0.7831 |

连续交替改色与锁层 16 次，材质库和图层修改都不扩展直接更新的对象 ID。组合范围匹配 16 笔，装配自身仅匹配 8 笔图层变化，无关层返回空页。逐笔对照原提交、当前游标、页尾和插件统计。空页不调用插件。发布版单独进程的峰值工作集为 22,556,672 字节，绑定时原生进程 21,131,264 字节，工作台服务 109,998,080 字节。各记录的 `before` 和 `after` 表示驱动读数，单独的 `process` 行给出被测进程，不合并各进程峰值。

## 复测

遵循[构建说明](../../../reuse/README.md)，按上文版本分别在隔离目录用锁定依赖编译原生 CLI、WASM 和 Python 扩展。令 `FORMO_CLI` 指向待测 CLI，`FORMO_WALL_WASM`、`FORMO_INFO_WASM` 和 `FORMO_INSPECTOR_WASM` 指向同一 SDK 构建的模块，`PYTHONPATH` 包含对应扩展、项目和测量依赖。用本目录所在提交的驱动与测试助手。设置空证据目录的绝对路径 `$dest`。每个版本在对应服务工作区单独执行，`$stage` 依次取 poll、wait、nodelay、transport。

```powershell
$env:FORMO_AUDIT_RUNS = '9'
$env:RAYON_NUM_THREADS = '1'
$env:OMP_NUM_THREADS = '1'
python -B benchmarks/reuse/sdk_notifications.py | Set-Content "$dest/$stage.jsonl" -Encoding ascii
if ($stage -eq 'wait') {
    python -B benchmarks/reuse/sdk_dependencies.py | Set-Content "$dest/keys.jsonl" -Encoding ascii
    python -B benchmarks/reuse/sdk_dependencies.py --bound | Set-Content "$dest/keys-bound.jsonl" -Encoding ascii
}
```

六份记录齐全后执行 `python -B benchmarks/reuse/check_dependencies.py $dest --write`。复算已有证据时把 `$dest` 设为本目录并省略 `--write`。合计 30 组、270 个整次样本。当前测试命令为 `python -B -m pytest -q tests/test_formo_model_notifications.py tests/test_formo_model_dependencies.py tests/test_formo_model_definitions.py tests/test_formo_model_menu.py tests/test_formo_model_object_state.py`。
