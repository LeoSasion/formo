# Rust 迁移阶段审查

本次增量范围为 `061d909f..e4d3fc0e` 共 11 个提交，涉及摆放依赖、MCP 外部修订唤醒、尺寸锚点、稀疏边面属性和插件预算。修复提交为 `849b1d0a`。合并基线 `dd3ee084` 尚未包含原生建模 API 和 SDK，合并范围包括本分支的前置迁移。三路独立只读审查以增量为重点，追到此前实现的调用点。主线程复核、复现并统一运行测试。并未对所有前置提交逐行重新审计。

## 三路结论

1. **架构与复用**。原生 [CLI 会话](../rust/formo_cli/src/session.rs) 经 `Document::execute` 进入 [formo_core](../rust/formo_core/src/model/mod.rs)。[工作台插件宿主](../rust/formo_workbench/src/plugin_recipes.rs)及绑定 MCP 经 [授权桥](../scripts/workbench_mcp.py)、[活动文档适配](../scripts/workbench_model_api.py) 和 [PyO3 接口](../rust/formo_core/src/model/bridge.rs) 进入相同批处理器。增量中没有发现第二套建模算法。工作台仍由 Python 管理活动文档、历史、尺寸和文件，原生会话和绑定会话不能对同一文档分别提交。此次复用既有组件、历史、事件日志与预算机制，无新增运行时依赖。
2. **几何和数据**。三个高风险点分别涉及共享组件中的尺寸、仅背面使用的材质、默认层的隐含依赖和写保护。旧路径遗漏会被新的 FM 锚点校验和属性写入放大。局部位置、数组下标或相同网格都无法单独证明子件身份。
3. **SDK 和性能**。新增只读插件沿用按入口授权和累计执行预算。跨两次等待的订阅失效、边面属性事件主题和分离实例的属性复制需要修正。预算拒绝也必须从有效性能样本中排除。

## 已复现或以回归覆盖的风险

| 风险 | 触发与影响 | 处理和验证 |
| --- | --- | --- |
| 高，引用和保存 | 移动组件内子件后，另一摆放的尺寸仍抓住离树的旧对象。恢复快照和普通保存抛出 `Cannot preserve the dimension path` | [复用组件更新路径](../core/component_parts.py)逐级验证旧链、原子件和后继。唯一后继跟随，无法证明时冻结世界位置并记录警告。撤销恢复原端点。对照编辑中的恢复副本和退出、撤销、重做后的 FM 重开 |
| 高，材质数据 | 单独背漆被判作未用，菜单改名后背面仍指向旧名 | [清理判定](../core/purge.py)计入背面。[材质命令](../core/history.py)共用捕获、改名、纯改色和撤销路径。验证背面独占、局部贴图保留、失败重试及原生 CLI 重开 |
| 高，编辑权限 | 自定义层组下的无标记边面漏订默认层。清空层标记可能写入受锁的默认层 | [依赖读取](../rust/formo_core/src/model/batch/dependencies.rs)和工作台延迟及展开网格均计算隐含层。[事务](../rust/formo_core/src/model/batch.rs)检查拓扑修改前后实际使用层。对照原生和绑定 MCP 的锁层失败回滚与解锁后回放 |
| 中，旧会话 | 两次等待之间快速进入并退出组，旧观察器可继续等待 | [桥](../scripts/workbench_mcp.py)和 [CLI 等待器](../rust/formo_cli/src/session/revision.rs)核验私有作用域代次，公开资源保持原字段。覆盖等待中、等待间隙、撤权和重新订阅 |
| 中，增量刷新 | 只修改边面用料或图层时，主题订阅漏掉整笔修改 | [属性差异](../rust/formo_core/src/model/attributes.rs)进入[同一事件](../rust/formo_core/src/model/journal.rs)，不伪造资源表更新。验证赋值、清空、撤销、重做和只切换隐藏状态 |
| 中，失败重试 | 发布末尾失败后，重试可能命中已撤回的摆放缓存 | [回滚](../scripts/workbench_model_api.py)恢复端点并失效摆放缓存。[注入失败后重试](../tests/test_formo_model_dimension_anchors.py)检查新组与实际顶点 |
| 中，复制与预算 | 先编辑共享定义再连续分离实例，待写回的属性表被重复复制 | 对每份待发布属性计入同一 2 MiB 估算上限，避免替换时先复制旧网格。25 个实例、128 个面的大批拒绝且无历史，小批可单步撤销重做 |
| 中，跨入口读回 | 中文资源名内含全角或不换行空格，发布后重读误判为受保护 | [属性适配](../scripts/workbench_mesh_attributes.py)与内核统一控制字符检查，验证层名及材质名保持原样 |
| 测量口径 | 通用汇总可能将稳定拒绝识别为成功 | [汇总脚本](../benchmarks/reuse/summary.py)排除探针，显式标记并排除 `rejected`。复查原生和绑定两组共 18 个预算拒绝样本。保留[原始性能记录](../benchmarks/results/reuse/sdk-attributes-1/README.md)，不将拒绝时间解释为加速 |

## 复测入口

使用同一修订的 release CLI、PyO3 扩展及示例 WASM。变量与构建命令见 [CI 原生建模步骤](../.github/workflows/ci.yml)。在项目根目录按顺序运行，使用单测试客户端。

```text
python -m pytest -q tests/test_formo_model_stage_review.py tests/test_formo_model_notifications.py tests/test_formo_model_dependencies.py
python -m pytest -q tests/test_formo_model_dimension_anchors.py tests/test_formo_model_dimension_files.py tests/test_component_copies_follow_edits.py
python -m pytest -q tests/test_formo_model_attributes.py tests/test_formo_model_attribute_plugin.py tests/test_formo_model_color.py
cargo test --locked --manifest-path rust/formo_core/Cargo.toml --no-default-features -- --test-threads=1
cargo test --locked --manifest-path rust/Cargo.toml --workspace -- --test-threads=1
```

Windows 上[专项回归](../tests/test_formo_model_stage_review.py) 8 项通过。桌面库 143 项通过，31 项忽略。首轮集成检查 173 项通过，1 项既有预期失败。各组包含交叉用例，不累加。未做 GPU 或渲染器验收。此次以数据、授权与恢复正确性为目标，不报告新的性能提升。

## 后续次序与限制

- 优先补复杂嵌套编辑和标注锚点的稳定映射。重复同源子件缺少足够证据时保留静态端点。既有的编辑中实时传播用例 #930 仍为预期失败，退出编辑和恢复副本有单独验收。
- 以真实大文件测量[带漆边 JSON 解码](../rust/formo_core/src/jsondoc.rs)回到[工作台全文件读取](../formats/igz.py)的代价。评估沿用稀疏边表。测量[纯属性编辑](../rust/formo_core/src/model/topology/lineage.rs)重建目标网格和占用 64 条拓扑履历的成本，以及全尺寸端点快照、按层跨语言校验。等次取最快有效整次，末轮收益低于 15% 即转项。
- 在 Python 运行时退出前对文档、授权、文件故障恢复、插件资源、BIM 交换和撤销重做做完整集成审计。保持基础视口离线可用。渲染器与 AI 服务不在本阶段，复杂曲线曲面最后安排。
