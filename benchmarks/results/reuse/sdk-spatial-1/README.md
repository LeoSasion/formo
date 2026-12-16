# 多命中射线和最近表面的实测

[建模协议](../../../../docs/formo-api.md#多命中射线与最近表面) · [五入口驱动](../../../reuse/sdk_spatial.py) · [纯 Rust 用例](../../../../rust/formo_core/tests/spatial.rs) · [核验脚本](../../../reuse/check_spatial.py) · [整次索引](series.tsv) · [逐项变化](comparison.tsv)

## 对照条件

2026-12-17，Windows x64、Rust 1.100.1 GNU release、Python 3.14.3，单客户端依次运行。两版都包含公共边投影修正。对照为 `a46ba56e`，启用按文档复用投影的是 `60e0d179`。每版 59 组完整调用及 5 组 Rust 类型化命令，每组预热一次、正式九次。**128 组共 1,152 次正式样本**，结果稳定且用时为正。最快有效整次以毫秒列出，不合算各段最小值。

- 同一 768 段圆柱的两个摆放，半径 1 m，高 2 m，相距 3 m。16 点交替查询顶面和侧壁。`new-geometry` 在每次计时外把同一定义改为不同高度，再计首次查询。保存包含预热在内每个高度的完整结果摘要。`paint`、`move` 分别改动末件材质、沿世界 Z 移动 125 mm，计量其后首次查询，`restored` 测撤销后的查询。
- 五入口均含输入准备和返回数据解码。工作台进程内调用包括过渡宿主与 PyO3。HTTP 使用本机桌面会话，绑定 MCP 经过原生管道和工作台桥接。打开进程、加载模块、建模准备、状态还原、校验和心跳在计时外。进程内、HTTP、MCP 和原生管道的计时不能相减作为纯转换成本。
- 类型化路径直接计 `Document::execute`，含参数校验、查询和 Rust 回复生成，排除 JSON、建模和结果核验。`first` 每次使用独立新文档，`after64` 先用 64 点建立层次树再测相同 16 点。五入口主场景先做 16 点重复查询，再测 64 点。已建树可以供后续小批次复用，测试顺序见脚本。

## 实测取舍

| 16 点最近面或注明的其他场景 | [对照](consistent.jsonl) | [复用](memo.jsonl) |
|---|---:|---:|
| **绑定 MCP 直接查询，预定主指标** | **2.3321** | **2.1574** |
| 绑定 MCP 调用 Rust 插件 | 2.9738 | 2.5586 |
| 独立 MCP 直接查询 | 1.3502 | 0.9825 |
| 原生 stdio | 1.3341 | 0.9061 |
| 工作台进程内 | 1.0801 | 0.9254 |
| 工作台 HTTP | 11.6481 | 13.7470 |
| 绑定 MCP 首查变更后的新几何 | 1.6018 | 1.5908 |
| 绑定 MCP 单点 | 1.3653 | 1.4517 |
| 绑定 MCP 64 点 | 2.4408 | 2.6378 |
| 绑定 MCP 改色后 | 1.6790 | 1.0249 |
| 绑定 MCP 移动后 | 1.9969 | 0.9559 |
| 绑定 MCP 16 条多命中射线 | 2.1076 | 1.9028 |
| Rust 类型化首次查询 | 0.8920 | 0.8471 |
| Rust 类型化重复查询 | 0.9083 | 0.6625 |
| Rust 类型化已有树后复查 | 0.8979 | 0.0633 |

主指标节省 **7.49%**。保留这轮改动，末轮低于 15%，停止此项调优。HTTP、部分绑定请求变慢。这里的数字只适用于所列工作量和机器负载，不能推断所有入口同时提速。

[原生直接对照](consistent-typed.jsonl)和[原生直接复用](memo-typed.jsonl)分别保存逐点结果。五入口按摆放顺序归一文档内随机 ID，11 类查询的面号、实际路径、等距数、坐标、法线、印记及每个高度的摘要一致。另用[回归用例](../../../../tests/test_formo_model_spatial.py)验证损坏环、原地改点、镜像、独立定义、失败回滚、撤销、重做和文件往返。

绑定 MCP 服务端工作集峰值由 105,971,712 增至 107,343,872 字节，原生桥进程由 18,497,536 增至 18,571,264 字节。数值包含前序操作，不能归为缓存净用量。每个打开的文档最多保留 8 个投影，投影顶点数与面角数合计不超过 65,536。小于 512 的投影和未提交编辑不进入跨请求缓存。原生使用写时复制网格的弱引用，过渡工作台额外保存投影输入的逐项校验数据，避免凭可变数组地址复用。代价为额外内存和比对开销。

## 排除记录

[初次短测](excluded/smoke2.jsonl)对改变高度的墙面错误要求逐位不变，三个入口各一个短测样本未通过。首次试跑在正式计时前因多面同距断言失败；纯 Rust 首次预热因 `5.999999999999999` 与 `6` 的严格比较失败。两次都未产出样本。已改用独立几何检查及逐高度对照，并保留严格的同输入结果比较。[早期五入口](excluded/baseline.jsonl)及[早期原生](excluded/original-typed.jsonl)尚未修正共享棱上的面号差异。早期复用版在新增场景中仍复现同一问题，未进入计时。以上均不参与收益计算。

## 复测

按[环境准备](../../../reuse/README.md)分别编译对应版本的 release CLI、WASM 和工作台扩展。两版使用同一份驱动。配置 `FORMO_CLI`、`FORMO_WALL_WASM`、`FORMO_INSPECTOR_WASM` 指向对应产物，`PYTHONPATH` 优先使用同版扩展。输出使用新的证据目录。把以下 `consistent` 对照名换成 `memo` 复测采纳版。类型化日志路径必须是新文件。

```powershell
$env:FORMO_AUDIT_RUNS = "9"
$env:RAYON_NUM_THREADS = "1"
$env:OMP_NUM_THREADS = "1"
python -B benchmarks/reuse/sdk_spatial.py > consistent.jsonl
$env:FORMO_SPATIAL_LOG = "$PWD/consistent-typed.jsonl"
cargo test --locked --manifest-path rust/formo_core/Cargo.toml --no-default-features --release --test spatial surface_latency -- --ignored --test-threads=1
```

核对仓库证据用 `python -B benchmarks/reuse/check_spatial.py benchmarks/results/reuse/sdk-spatial-1`。可用 `--write` 生成逐项对照表。整次索引用 `python -B benchmarks/reuse/summary.py benchmarks/results/reuse/sdk-spatial-1 --only index` 生成。
