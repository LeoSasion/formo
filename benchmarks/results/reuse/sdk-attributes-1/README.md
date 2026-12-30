# 共享网格的属性、依赖与插件执行预算

[建模契约](../../../../docs/formo-api.md#原始边和面属性) · [整次脚本](../../../reuse/sdk_attributes.py) · [插件源码](../../../../rust/plugins/solids/src/attributes.rs) · [可运行配方](../../../../examples/model/mesh-attributes.json)

## 测了什么

Windows x64，Core Ultra 9 285K，Rust 1.100.1 GNU release，Python 3.14.3，编译扩展源码标记 `6eefef0e09cc7567`。MCP 通过标准输入输出调用原生 CLI。绑定模式再访问同机临时工作台文档。没有启动图形窗口或新渲染器。客户端串行，先预热一次，各取九次中最快的有效整次，单位为毫秒。计时从 Python 客户端发起请求前到收到并解码答复，含实际传输与宿主执行，建模准备、启动、校验和回收在计时外。

* 每个场景有 64 个摆放，共享一份连排四边形定义。小场景有 32 个面和 97 条边，大场景有 128 个面和 385 条边。所有边都带材质和图层，每个面都有正反面材质。每次检查所有摆放的定义索引、几何数量和属性行，插件按材质位置和图层核对各组下标。
* 纯几何和带属性为两种 `read_meshes` 请求。依赖只读根组、共享来源和资源名称。WASM 列为 `formo.solid.attributes` 的实际命令。编辑列为三次请求合并计一次，第一批修改整个定义第一个面的属性并回读，第二批撤销，第三批核对原有句柄、原图和全部属性。校验每次写入和撤销各发一条事件。
* `a917e123` 的宿主只按几何量分配恢复回调的执行预算，忽略 JSON 头内的属性行。`9b3a2b0a` 每条属性多计 8 个工作量单位，每单位 8,192 燃料，只计宿主实际返回的稀疏表。每次恢复上限仍为 6,000 万，四次恢复共享 8,000 万。插件、原生内核、测试脚本和请求保持一致。

## 整次记录

| 版本与入口 | 面数 | 纯几何 | 带属性 | 依赖 | WASM 分组 | 编辑回读、撤销再核对 | CLI / 工作台峰值 MiB |
|---|---:|---:|---:|---:|---:|---:|---:|
| [原分配，独立](api217-local-32.jsonl) | 32 | 0.8439 | 1.4324 | 0.3212 | 4.1445 | 2.6792 | 19.52 / — |
| [保留版，独立](api218-local-32.jsonl) | 32 | 1.1289 | 1.1700 | 0.2806 | 4.2745 | 3.3087 | 19.68 / — |
| [原分配，绑定](api217-bound-32.jsonl) | 32 | 2.2352 | 3.0419 | 1.4009 | 6.4532 | 8.2094 | 19.84 / 101.22 |
| [保留版，绑定](api218-bound-32.jsonl) | 32 | 2.3628 | 3.4335 | 1.4074 | 7.0915 | 8.4919 | 19.85 / 100.45 |
| [原分配，独立](api217-local-128.jsonl) | 128 | 1.0686 | 2.3969 | 0.2769 | 9 次拒绝 | 5.5185 | 19.49 / — |
| [保留版，独立](api218-local-128.jsonl) | 128 | 1.2140 | 2.4845 | 0.2001 | 5.0303 | 5.8550 | 19.73 / — |
| [原分配，绑定](api217-bound-128.jsonl) | 128 | 3.4197 | 8.3069 | 1.2610 | 9 次拒绝 | 16.3029 | 19.54 / 100.21 |
| [保留版，绑定](api218-bound-128.jsonl) | 128 | 3.2131 | 8.0527 | 1.2296 | 10.2229 | 20.0265 | 19.95 / 100.06 |

正式记录共 40 组 360 次，342 次完成业务操作，18 次返回 `plugin_budget`。保留版 180 次全部通过。每行末尾是该系列结束时的进程峰值工作集，不能解释成单一查询的分配量。原始记录各有一个独立的测量驱动进程工作集。纯几何、属性查询、插件分组的输出和语义不同，不能用差值表示转换开销。

此处解决了 513 条属性的有效查询被拒绝的问题。原分配在该项没有有效耗时。32 面的两项 WASM 成功样本均略慢，绑定大场景的编辑整次也有波动，该编辑路径不调用插件。没有可计的提速，按末轮不足 15% 转项。保留这次正确性修改，不调高总上限。未证明任意 1,024 行都能通过，长名称、纹理映射和输出大小还会消耗资源。

## 复测和排除

使用对应提交的独立构建目录，按[工作台开发说明](../../../../docs/development.md)安装当前 `formo_core`。两组都构建同一版插件并使用相同的临时文档。PowerShell 示例使用默认 Cargo 目标目录，设置过 `CARGO_TARGET_DIR` 时改成对应路径。

```powershell
cargo build --locked --release --manifest-path rust/Cargo.toml -p formo
cargo build --locked --release --target wasm32-unknown-unknown --manifest-path rust/Cargo.toml -p formo_wall -p formo_solids
$cargoTarget = (cargo metadata --locked --no-deps --format-version 1 --manifest-path rust/Cargo.toml | ConvertFrom-Json).target_directory
$env:FORMO_CLI = (Resolve-Path -LiteralPath "$cargoTarget/release/formo.exe").Path
$env:FORMO_WALL_WASM = (Resolve-Path -LiteralPath "$cargoTarget/wasm32-unknown-unknown/release/formo_wall.wasm").Path
$env:FORMO_SOLIDS_WASM = (Resolve-Path -LiteralPath "$cargoTarget/wasm32-unknown-unknown/release/formo_solids.wasm").Path
$env:FORMO_AUDIT_RUNS = "9"
$env:RAYON_NUM_THREADS = "1"
$env:OMP_NUM_THREADS = "1"
foreach ($n in 32,128) {
    python -B benchmarks/reuse/sdk_attributes.py --faces $n
    python -B benchmarks/reuse/sdk_attributes.py --bound --faces $n
}
```

[初次探测](probe.txt)与[复核](probe-n2.txt)在大样本插件预热时中止，后者确认 `plugin_budget`。[选型探测](sizing.txt)在 64 面也复现，32 面可以完成。[绑定小样本](probe-n3.txt)与[原生大样本](probe-128.jsonl)校验脚本。上述探测只有一次重复。首次绑定启动的参数被拆成字符，未产生计时。随后一次绑定大样本的[前三项](incomplete-bound.jsonl)已保留，错误答复中没有可用的修订号，原校验提前退出。修正为在计时外用原修订重新查询，再重跑该整个系列。探测和未完成系列均不参与上表计算。

## 业务回归

* [跨入口](../../../../tests/test_formo_model_attribute_plugin.py)和[属性编辑](../../../../tests/test_formo_model_attributes.py)纳入 1,047 项建模与集成回归。另跑材质、历史和文件相关回归 387 项。这两组均通过。真实 Rust 桌面调度、CLI、独立和绑定 MCP 均使用编译后的 WASM。桌面测试经临时文档对照边和背面材质，撤销后再读原定义。
* 独立内核常规测试 149 项、Rust 工作区 41 项、桌面库常规测试 143 项通过。另启用 20 项需外置插件的宿主测试通过。常规命令默认忽略的性能和专用环境用例没有全部重跑，各组数字分列。
* 工作区和不带 Python 的 `formo_core` 均通过 `cargo clippy --all-targets -- -D warnings`。带 Python 的内核常规编译通过，严格 Clippy 仍有 89 条告警，分布在本轮未改动的 23 个源文件。第三方声明校验通过。
