# 长回调中的取消

[复测脚本](../../../reuse/sdk_callback_cancel.py) · [运行时边界](../../../../docs/formo-plugin-api.md#执行中的取消) · [原生燃料对照](../../../../rust/formo_plugin_host/src/fuel.rs) · [真实插件中断与重试](../../../../rust/formo_plugin_host/tests/observers.rs)

在独立 MCP 进程里用一个批次创建 8,192 个对象，随后撤销。两个修订均保留在日志中。一次调用 `formo.info.activity` 处理完整的 16,384 个变更引用。核对创建与移除顺序、原页、游标、插件统计和零个剩余对象。重复读取不新增修订。

同一 Windows x64 主机，Rust 1.100.1 GNU release，单客户端。设 `FORMO_CLI` 为对应版本的可执行文件，`FORMO_INFO_WASM` 为同一份 Model Info 插件，`FORMO_AUDIT_RUNS=9`，运行 `python benchmarks/reuse/sdk_callback_cancel.py`。每种操作在新进程预热一次再记录 9 次。运行顺序为 [原版](before.jsonl)、[当前](native.jsonl)、[当前复测](native2.jsonl)、[原版复测](before2.jsonl)。原版为 `04deb97e`。共 72 个有效样本，各列取各 18 次中最快的完整一次。

| 从发送工具请求到解码后续 ping 回复 | 原版 ms | 增加检查后 ms | 耗时变化 |
| --- | ---: | ---: | ---: |
| 读完事件页并解码插件结果 | 21.0263 | 22.5408 | 增加 7.20% |
| 发请求后等待 4 ms 再发送取消和 ping | 12.1248 | 4.4548 | 减少 63.26% |

两种场景分别计时。第二行含计划的 4 ms 等待和实际调度差异，不是从收到取消信号起算的保证时限。原版也能抑制取消后的响应。新宿主在运行期间能提前停止，保留同一总燃料上限。进程峰值工作集约 23.6 至 24.4 MiB，含初始化和准备数据。

本轮验证功能和取消表现。完整回调有额外开销，未作为整体提速。[减少复制的后续试验](../sdk-callbacks-2/README.md)也未测得端到端收益，保留本版。独立测试同时验证冷启动、已编译函数、入口翻译超过单片额度、总预算少一单位、取消和卸载后禁止继续调用。
