# 仅提供配方的插件首次响应

固定 `bfec1fd1` 的 SDK 源文件作为补丁的起点。三个版本沿用同一个 release CLI 二进制文件，具体 SHA-256 见各记录的第一行。只替换墙体、检查和楼层三个 release WASM。每组预热一次，随后记录九次。主指标从启动 MCP 子进程到读完首条墙体预览结果，含加载和发现。常驻调用与独立 schema 进程单列，进程内存另记，退出耗时不计。校验完整结果摘要、六个面和零事件。

| 组别 | 三个 WASM 总字节 | 首次最快 ms | 常驻最快 ms | schema 最快 ms | 主指标本轮节省 |
|---|---:|---:|---:|---:|---:|
| all | 3,836,425 | 37.8963 | 0.6909 | 39.0799 | 基线 |
| recipe | 2,206,693 | 31.5551 | 0.6803 | 31.5913 | 16.733% |
| plain | 2,117,218 | 31.3167 | 0.5512 | 31.6226 | 0.756%，收口 |

第一轮让纯配方模块忽略模型查询结果。第二轮只在这类模块中生成 Describe 和 Plan 的解码器。第二轮的独立 schema 测试慢 0.0313 ms，主指标仍有小幅改善，保留此版并换项。带回调的模块继续使用完整解码器。

在独立的同版本源码副本中对 all 或 recipe 使用 `git apply benchmarks/results/reuse/sdk-loader-1/<组名>.patch`，plain 用原样源码。按[测量说明](../../../reuse/README.md)构建并设置 `FORMO_CLI`、`FORMO_WALL_WASM`、`FORMO_INSPECTOR_WASM`、`FORMO_LEVELS_WASM`。令 `FORMO_AUDIT_LABEL` 等于组名。执行 `python -B benchmarks/reuse/sdk_loading.py`，每个进程单独运行，标准输出即 JSONL。
