# 任意平面剖切、局部邻接和插件清单

[操作及返回值](../../../../docs/formo-api.md#任意平面剖切与局部邻接) · [场景驱动](../../../reuse/sdk_sections.py) · [原生阶段](../../../../rust/formo_core/tests/sections.rs) · [跨入口回归](../../../../tests/test_formo_model_sections.py) · [验收程序](../../../reuse/check_sections.py) · [最快整次及序号](series.tsv)

2026-12-17，Windows x64、Rust 1.100.1 GNU release、Python 3.14.3，按入口串行。一个半径 1 米、高 2 米、768 段的圆柱定义，两个相距 3 米的摆放。每组预热一次，正式九次，取通过校验的最快整次。52 组共 468 次，其中 315 次为实际入口，135 次为分阶段诊断，18 次为插件清单校准。新增能力没有同等旧路径。此处记录绝对成本。

## 完整调用

[整次样本和工作集](direct.jsonl)含调用、传输及回复解码。创建、建立连接、加载插件、心跳、结果核验和最后一次撤销在计时外。下表单位为毫秒。

| 操作 | 原生管道 | 独立 MCP | 工作台进程内 | 工作台 HTTP | 绑定 MCP | 绑定 MCP 插件 |
|---|---:|---:|---:|---:|---:|---:|
| 两件竖切一次 | 0.8276 | 0.7642 | 0.6087 | 12.1871 | 1.6760 | 2.3700 |
| 两件同时竖切 12 次 | 1.6534 | 1.8537 | 1.0944 | 13.0111 | 3.1032 | 3.8344 |
| 两件水平截面的完整来源 | 12.3733 | 13.8120 | 7.0604 | 22.6262 | 20.9358 | 21.4715 |
| 首件 16 条原边的邻接 | 1.1498 | 1.0797 | 0.7237 | 11.1034 | 1.9033 | 2.6759 |
| 首件 768 边端面的邻接 | 2.1720 | 2.4529 | 0.8844 | 11.9732 | 3.8131 | 4.5792 |

同名场景逐项比较原始引用、路径、方向、几何、印记和结果结构，仅替换每份文档独立生成的摆放和定义 ID。原生命令、工作台命令与两个 MCP 插件入口的结果摘要一致。竖切 12 次和理想圆相比最大面积差 0.000044473 平方米，包含模型本来的分段误差。水平面积对照正 768 边形的最大差为 8.15 × 10⁻⁹ 平方米。边界保留原分段。

绑定 MCP 服务端工作集峰值 107,163,648 字节，原生桥 20,717,568 字节。工作集包含运行时和此前请求，不能归为本步净内存。

## 分阶段诊断

[原生记录](typed.jsonl)分别计量 Rust 类型化 `Document::execute`、整份回执的 JSON 编码和解码。三者按各自最快有效整次列出。编码后的回执必须能逐项还原，同一测试的回执须与预热完全一致。禁用 Python 绑定。时间单位为毫秒。最右列为入口驱动使用紧凑 JSON 编码单项结果的大小，不含消息外壳。

| 操作 | 类型化命令 | 编码 | 解码回 Rust 类型 | 结果字节 |
|---|---:|---:|---:|---:|
| 竖切一次 | 0.3983 | 0.0025 | 0.0109 | 1,806 |
| 竖切 12 次 | 0.9794 | 0.0268 | 0.1673 | 18,339 |
| 水平截面 | 0.7091 | 0.2852 | 2.1167 | 240,725 |
| 16 边 | 0.7339 | 0.0048 | 0.0324 | 3,573 |
| 端面 | 0.6883 | 0.0539 | 0.3157 | 56,335 |

不相加各段最小值，不把入口时间差归结为单一语言边界。完整水平截面含 1,536 个点和 1,536 条弦。只需量值的调用可以考虑小型摘要，并单列语义和计时。

## 清单冷启动

[真实 WASM 校准](manifest-cold.jsonl)每次使用全新 wasmi 引擎和模块。单独运行正式的 2,000 万燃料限制，再用测试专有的 4,000 万上限对照两种生成方式，计时从新模块开始交换 `Describe` 到宿主反序列化结束。两份响应的 45,051 字节逐字节相同，均有 15 个命令。

| 清单生成方式 | WASM 字节 | 线性内存字节 | 冷启动燃料 | 测试校准毫秒 | 正式限制 |
|---|---:|---:|---:|---:|---|
| 运行时生成 | 942,987 | 1,638,400 | 20,378,354 | 8.6616 | 拒绝，`plugin_budget` |
| 构建时生成 | 654,126 | 1,245,184 | 149,753 | 1.3428 | 通过 |

旧配置超出生产上限，不计算正式提速。首次真实发现被拒，未进入建模计时。[排除的首轮校准](excluded/manifest-primed.jsonl)错误地复用执行过拒绝检查的模块，懒编译状态不同，未用于判断。现有执行、内存、权限及清单校验保持原有约束。

## 复测

按[构建说明](../../../reuse/README.md)设置 `FORMO_CLI`、`FORMO_WALL_WASM` 和 `FORMO_INSPECTOR_WASM`，使用同源发行版扩展。以下文件写入新的独立目录，原始记录保留。在已核查的隔离副本构建动态对照时，保留相同的命令列表，改用 `export_plugin!("formo.inspect", Solids, …, Totals)` 的普通配方形式。把对照模块绝对路径赋给 `FORMO_DYNAMIC_INSPECTOR`。正式模块使用 [prebuilt_recipes](../../../../rust/plugins/inspector/src/lib.rs) 和同源 [build.rs](../../../../rust/plugins/inspector/build.rs)。

```powershell
$env:FORMO_AUDIT_RUNS = "9"
$env:RAYON_NUM_THREADS = "1"
$env:OMP_NUM_THREADS = "1"
$dest = Join-Path $env:TEMP ("formo-sections-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $dest
python -B benchmarks/reuse/sdk_sections.py > "$dest/direct.jsonl"
$env:FORMO_SECTIONS_LOG = "$dest/typed.jsonl"
cargo test --release --locked --manifest-path rust/formo_core/Cargo.toml --no-default-features --test sections typed_sections -- --ignored
$env:FORMO_MANIFEST_LOG = "$dest/manifest-cold.jsonl"
cargo test --release --locked --manifest-path rust/Cargo.toml -p formo_plugin_host --lib manifest_cost -- --ignored
python -B benchmarks/reuse/check_sections.py $dest --write
```
