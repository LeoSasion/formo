# 批量求交与 Inspector 配方开销

[求交接口](../../../../docs/formo-api.md#原边构造线和面求交) · [带孔楼板](../../../../examples/model/intersections.json) · [请求与断言](../../../reuse/sdk_intersections.py) · [原生阶段](../../../../rust/formo_core/tests/sections.rs) · [校验脚本](../../../reuse/check_intersections.py) · [180 组最快值和样本序号](series.tsv)

## 哪一轮进入正式实现

用一个 768 段圆柱的两个摆放，半径 1 米、高 2 米，中心相距 3 米。主项是绑定真实工作台的 MCP 直接提交 128 对底面和垂直构造线，返回 128 个世界坐标交点。每次取同一修订，复核命中的摆放和共享定义、输出坐标与结果摘要，查询不得产生历史。每组预热后测九个完整操作，取最快有效整次。Windows x64，Core Ultra 9 285K，Rust 1.100.1 GNU release，Python 3.14.3。无图形窗口。

| 版本 | 主项最快毫秒 | 采用决定 |
|---|---:|---|
| [shared](shared.jsonl) · `f2f7ceb1` | 4.5579 | 按当前步骤和摆放复用选中面的平面检查 |
| [parity](parity.jsonl) · `4cf0e5ea` | 2.8771 | 相邻边复用端点符号，轴对齐构造线简化方向测试。节省 36.8766%，采用并继续一轮 |
| [blocks](blocks.jsonl) · [候选差异](blocks.patch) | 2.9744 | 每 32 个角点缓存范围。候选比上一版慢，保留 parity。末轮认可收益 0%，停止 |

七条路径、六个场景和三版共 1,134 个整次样本，检查结果一致。另有 486 个独立阶段样本。以下只列主场景，单位为毫秒。

| 调用路径 | shared | parity | blocks |
|---|---:|---:|---:|
| 原生常驻 stdio | 2.1737 | 1.2546 | 1.1787 |
| 原生 MCP | 2.3352 | 1.3894 | 1.3001 |
| 原生 MCP 加 Inspector | 4.9681 | 3.9898 | 3.7316 |
| 工作台进程内 | 2.2660 | 0.9604 | 0.7840 |
| 工作台本机 HTTP | 14.4661 | 16.4936 | 2.2541 |
| 绑定工作台的 MCP | 4.5579 | 2.8771 | 2.9744 |
| 绑定工作台的 MCP 加 Inspector | 7.3403 | 5.4765 | 5.0347 |

本机 HTTP 单独测试波动明显，采用版较初版变慢。16 条共面弦在独立 MCP 插件路径也从 1.5831 增至 1.6981 毫秒。只对预定主项作取舍。其余场景包括单线穿面、底面与自身重合、两个不重叠底面及 128 对纯构造线。重合校验全部 768 个角点和面积，弦按分段半径核对。单元测试还覆盖 [193 边环上所有角点](../../../../rust/formo_core/tests/intersections.rs)。

分阶段复测使用同一 Rust 命令接口，见 [shared](shared-typed.jsonl)、[parity](parity-typed.jsonl)、[blocks](blocks-typed.jsonl)。主场景 `typed.execute` 分别为 2.0179、0.4744、0.3861 毫秒。采用版解码 0.0814、编码 0.0100 毫秒。各阶段独立采样，不把最快值相加，也不从不同进程的最快值相减来推断转换成本。采用版绑定 MCP 进程峰值工作集 18,919,424 字节，工作台服务进程 104,996,864 字节，包含此前请求分配。

## 插件预算

[第一次尝试](excluded/baseline.jsonl)在 128 对构造线上触发 [plugin_budget](excluded/failure.txt)。[调整解码后的探索记录](excluded/direct.jsonl)使用了尚未限定为 128 对的插件，不纳入正式系列。两个校准模块均保留当时的 256 对声明。宿主对每个输入先用正式 2,000 万燃料验证，再用独立模块在测试上限 8,000 万下核对输出、燃料及线性内存。每组九次，见[校准表](fuel.tsv)、[中间参数树](value-fuel.jsonl)和[借用 JSON 片段](raw-fuel.jsonl)。

128 对构造线从 23,900,070 降至 17,655,331 燃料，线性内存从 1,441,792 降至 1,245,184 字节。256 对构造线和穿面仍分别消耗 34,622,843 和 25,498,818 燃料。超额案例只能用于定预算。公开 Inspector 每次至多 128 对，直接命令每批至多 256 对。输入长度、目标数、角点和结果预算仍生效。

## 复测

按[构建说明](../../../reuse/README.md)在隔离工作区依次构建 shared、parity、blocks 的发布版 CLI、对应扩展和相同的 Wall 与 Inspector。blocks 在 parity 上应用 `git apply --unidiff-zero blocks.patch`。切换每版的 `FORMO_CLI`、`FORMO_WALL_WASM`、`FORMO_INSPECTOR_WASM` 和模块搜索路径。使用空的证据目录，`$stage` 取三个版本名，`$dest` 是该目录的绝对路径。按顺序执行，最后用当前校验器和两份校准日志复算。

```powershell
$env:FORMO_AUDIT_RUNS = '9'
$env:RAYON_NUM_THREADS = '1'
$env:OMP_NUM_THREADS = '1'
python -B benchmarks/reuse/sdk_intersections.py | Set-Content "$dest/$stage.jsonl" -Encoding ascii
$env:FORMO_INTERSECTIONS_LOG = "$dest/$stage-typed.jsonl"
cargo test --no-default-features --locked --release --manifest-path rust/formo_core/Cargo.toml --test sections typed_intersections -- --ignored --test-threads=1
python -B benchmarks/reuse/check_intersections.py $dest --write
```

校准从 `f2f7ceb1` 的 Inspector 还原 `IntersectionsArgs.pairs` 的最大值 256 和描述开头 `Intersect pairs`。raw 使用该版 SDK，value 在独立副本使用 `85b728d0` 的 `formo_plugin_api` 解码器与依赖声明，保留新增的求交类型导出。分别重编 WASM。宿主固定在 `f2f7ceb1`，令 `FORMO_INSPECTOR_WASM` 指向对应模块，`FORMO_PLAN_LOG` 指向未使用的日志路径，执行 `cargo test --locked --release --manifest-path rust/Cargo.toml -p formo_plugin_host --lib intersection_plan_cost -- --ignored --test-threads=1`。校准器逐项比较原始输入及返回参数。

[robust 1.2.0](robusttest.txt) 通过 10 项，[i_overlay 9.1.0](iOverlayA.txt) 指定五组通过 585 项。分别在各自产物对应的上游源目录复测。前者执行 `rustc --edition=2021 --test -O src/lib.rs -o "$dest/robust-tests.exe"`，再运行该文件并传入 `--test-threads=1`。后者执行 `cargo test --locked --release --lib --test overlay_tests --test edge_overlay_tests --test fill_rule_tests --test vector_hole_binding_tests -- --test-threads=1`。上游用例与 FORMO 的业务核对单独计数。
