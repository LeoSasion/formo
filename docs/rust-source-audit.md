# Rust 复用审计 · 源码与业务边界

[复用目录](rust-open-source-reuse.md) · [迁移顺序](workbench-rust-migration.md) · [实测表](../benchmarks/results/reuse/README.md) · [复测说明](../benchmarks/reuse/README.md) · [版本和执行包](../benchmarks/reuse/projects.json)

## 审计范围

以固定提交为准。对九个项目的 117 个 Cargo 工作区包做清单，记录直接依赖、源文件和测试属性计数、许可证文件与锁文件摘要。逐条追读下文列出的建模、历史、格式和接口路径，用 release 构建和真实输入复测。清单包括 vendor、测试、示例和工作区外的 Rust 文件，不能等同于逐行人工审阅或全量安全审计。各项目的测试范围见[上游运行记录](../benchmarks/results/reuse/upstream.json)。没有把第三方应用的图形界面、云服务或品牌美术接到 FORMO。

核对一套能力分三步。先确认源数据和接口实际允许的状态，再验证结果，最后比较完整操作。候选算法的内部耗时不能代表用户耗时。重建时缺失面来源、材质、标签、曲线、尺寸或稳定对象引用的样本不能算作替换收益。上游改动时按固定文件和受影响入口重新验收。

## Sculta

**采用范围**　[formo_core 的分析适配](../rust/formo_core/src/model/analysis.rs)直接链接 `sculta-core`。[几何模板](../rust/formo_core/src/model/geometry.rs)复用长方体的面拓扑。[工作台桥](../rust/formo_core/src/model/bridge.rs)借用选中对象的索引数据。原生和工作台共享版本化步骤，不持有第二棵 Sculta 场景树。批次内在局部坐标复用投影，几何变更使相关投影失效。正式依赖只有该内核包及传递依赖。

| 包和路径 | 实际语义与取舍 |
|---|---|
| [mesh](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/mesh.rs#L1263)、[invariants](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/invariants.rs#L83) | `PolyMesh` 用 f64 点、多边形、操作标签和可选曲面。离散网格与曲面参数分别校验。FORMO 顶点量化到 f32，临时分析坐标移到局部原点。原始面带孔时用现有 [facegeom](../rust/formo_core/src/facegeom.rs) 三角化，逐条核对边界及内部边出现次数。完整性查询允许孤边、开口和非流形，单壳、闭合且方向正确时才给实体体积 |
| [间距](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/spatial.rs#L542)、[水平截面](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/spatial.rs#L798)、[BVH4](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/bvh4.rs#L159) | 间距先取三角形最近点，较大输入才建局部空间树。表面接近阈值是尺度的 10⁻¹²，薄重叠判据另用两包围盒最大对角线的 10⁻⁴。4 m 构件重叠 0.05 mm 与刚接触的分类可相同。API 给出阈值和 `contact_or_thin_overlap`。截面只接收内部高度。独立 BVH 建树和窗口查询已有计时，未复制整个编辑场景的索引 |
| [features](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/features.rs#L1320)、[selector](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/selector.rs#L117)、[render](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/render.rs#L1523) | 平面、拟合圆柱、采样厚度只用于检查。方向与极值选面回映原面，命中部分孔洞三角片会拒绝。面序号只在当前状态有效。四视图按需用 CPU 渲染 PNG，不能代替工作台 GPU、材质或工程图验收 |
| [事务](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/scene.rs#L1218)、[实例](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/scene.rs#L1746) | `Arc` 共享、写时复制、检查点和中止能恢复原部件。检查点有容量限制。实测十层 5000 个摆放与一堵可编辑墙，回滚验证同一个墙指针。尝试按 `column_1` 单独变换未成功，不能把批量摆放等同于 FORMO 父子组和可编辑组件实例。保留[原生增量历史](../rust/formo_core/src/model/document.rs)和[现有文档事务](../scripts/workbench_model_api.py)各自唯一的文档归属 |
| [基本体](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/primitives.rs#L53)、[旋转](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/primitives.rs#L468)、[UV](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/uv.rs#L1403) | 把请求分段数截到 128 会丢失 768 段圆柱的编辑语义。高分段使用 meshbrep 创建两圈点，保留两条圆周、N 条平滑接缝及 N+2 个多边形。旋转、拉伸和 LSCM 展开单列成本。未用展开结果覆盖已有正反面 UV、投影和纹理来源 |
| [布尔](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/boolean.rs#L4964)、[批量路径](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/boolean.rs#L6117) | 追踪 `nudge`、来源标记与 lineage，核对方向、孔及材质。11000 次上游混合操作有 9742 次成功，无 panic 或 NaN。产生改变的子集中 5196/5301 闭合，曲面布尔子集 646/655 闭合，两组不能相加。未替换正式布尔 |
| [STEP 输出](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/export.rs#L2759)、[解析曲面](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/step_brep.rs#L363)、[导入分流](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/import.rs#L1403) | 对同一圆柱保留或清空曲面来源，分别核对 STEP 解析面与分片输出。GLB、OBJ、STL 往返只测几何边界，不能据此保证材质、单位或组关系无损 |
| [sculta-cad](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-cad/src/step_import.rs#L124)、[sculta-print](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-print/src/lib.rs#L244) | 独立可选包。STEP 实体统计与实际构网走不同入口，能统计曲面仍可能无法构建实体。分别做严格读入与 OCCT 回读。打印检查使用毫米输出及工艺约束，不用它拒绝合法自由几何 |
| [sculta-lang](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-lang/src/pipeline.rs#L4318)、[sculta-cli](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-cli/src/main.rs)、[sculta-mcp](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-mcp/src/main.rs#L502) | 脚本及原生 CLI、持久 stdio MCP 均实测。工具集中在执行、检查、事务和导出。保留 FORMO 的强类型步骤、批内引用、读写授权与乐观版本。日后简写只编译为同一 `formo_api::Request`，不另设脚本场景 |
| [sculta-server](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-server/src/main.rs#L222)、[sculta-wasm](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-wasm/src/lib.rs#L261) | HTTP 每次新建场景，关闭文件导入，脚本上限 1024 条语句。WASM 以句柄持有状态，编码、复制、求值、取回 JSON 和释放输入计在整次调用内。探针另查成功与末条失败后的场景，不把无状态 HTTP 当作持久会话 |

**维护与许可**　固定开发版提交，`sculta-core` 声明 serde、serde_json、thiserror、smallvec。源码根目录的 [GPL 许可](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/LICENSE)与 [工作区元数据](https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/Cargo.toml)一起审查。升级重点是精度、近似标志、来源字段、WASM 协议和未稳定接口。未搬入上游模型、内置素材或外部应用。

## Sawhorse

[探针](../benchmarks/reuse/sawhorse.rs)从 [FORMO 原始环](../benchmarks/reuse/fixtures.py)构造 `ImportItem`。该投影带边标志和面号，未把 FORMO 材质资源表、IFC 和场景树全部变成 Sawhorse 文档。因此只比较几何、来源编号和上游自身的历史，材质验收见布尔对照。

- [build_item](https://github.com/sawhorse3d/sawhorse/blob/33e84f58dfd69d9b4b906111655eebeba2a13e3e/crates/kernel/src/meshbuild.rs#L937) 分离实体和散网格。孤边样例是一实体加一条散线，开放五面和七面非流形输入分别回到散网格。这三项保留且排除在实体布尔成绩之外。[米制容差](https://github.com/sawhorse3d/sawhorse/blob/33e84f58dfd69d9b4b906111655eebeba2a13e3e/crates/kernel/src/tolerance.rs#L7)规定点合并 10⁻⁵ m、平面 10⁻⁶ m、坐标上限 10⁴ m。10⁶ m 样例在导入即被拒绝，不能直接作为全项目入口。
- [推拉](https://github.com/sawhorse3d/sawhorse/blob/33e84f58dfd69d9b4b906111655eebeba2a13e3e/crates/kernel/src/object.rs#L643)、[拆面](https://github.com/sawhorse3d/sawhorse/blob/33e84f58dfd69d9b4b906111655eebeba2a13e3e/crates/kernel/src/faceops.rs#L253) 与 [文档](https://github.com/sawhorse3d/sawhorse/blob/33e84f58dfd69d9b4b906111655eebeba2a13e3e/crates/kernel/src/document.rs#L196)一起测。矩形拉伸后拆顶面，从 6 面到 7 面，再推拉、撤销和重做，对照模型哈希。批内第二步引用不存在的面时，模型和历史深度均未变。[MCP](https://github.com/sawhorse3d/sawhorse/blob/33e84f58dfd69d9b4b906111655eebeba2a13e3e/crates/mcp/src/tools.rs#L105) 经 [refbatch](https://github.com/sawhorse3d/sawhorse/blob/33e84f58dfd69d9b4b906111655eebeba2a13e3e/crates/kernel/src/refbatch.rs#L257) 填充上一步结果。FORMO 限制引用类型，不用任意 JSON 路径绑定内部数据。
- [combine_parts](https://github.com/sawhorse3d/sawhorse/blob/33e84f58dfd69d9b4b906111655eebeba2a13e3e/crates/kernel/src/boolean.rs#L648) 在副本上捕捉平面、三角化、交给固定的 Rust Manifold 0.16，然后焊接、[重建环](https://github.com/sawhorse3d/sawhorse/blob/33e84f58dfd69d9b4b906111655eebeba2a13e3e/crates/kernel/src/boolean.rs#L356)、抵消薄片并重新验证。焊接后失败时可以尝试原三角形。用户分割边通过显式线段保留。开窗结果 10 面、2 洞环，八窗顺反序均 38 面、16 洞环。另一个带分割线的侧切仍有一条用户边。[重复面 ID](https://github.com/sawhorse3d/sawhorse/blob/33e84f58dfd69d9b4b906111655eebeba2a13e3e/crates/kernel/src/boolean.rs#L274)按共面、质心、面积选一张面继承，其余换号。仅适合生成候选，不能替代带来源的拆合历史。
- [推断场景](https://github.com/sawhorse3d/sawhorse/blob/33e84f58dfd69d9b4b906111655eebeba2a13e3e/crates/inference/src/scene.rs#L527) → [捕捉](https://github.com/sawhorse3d/sawhorse/blob/33e84f58dfd69d9b4b906111655eebeba2a13e3e/crates/inference/src/infer.rs#L291)、[拾取](https://github.com/sawhorse3d/sawhorse/blob/33e84f58dfd69d9b4b906111655eebeba2a13e3e/crates/inference/src/pick.rs#L207) 命中同一顶点。5000 包围盒的查询与直接枚举同为 18 项。[带孔三角化](https://github.com/sawhorse3d/sawhorse/blob/33e84f58dfd69d9b4b906111655eebeba2a13e3e/crates/tessellate/src/lib.rs#L70)得到 8 片。默认构建的两个浮点测试失败，另有 [测试用参照排序](https://github.com/sawhorse3d/sawhorse/blob/33e84f58dfd69d9b4b906111655eebeba2a13e3e/crates/inference/src/bvh.rs#L296)在包含特殊值的比较中失败。启用 FMA 复测两库 86 项通过。这不是默认发布环境的保证。

**决策**　借鉴显式分割边、几何候选匹配和批内引用。保留 FORMO 的 [Mesh](../core/mesh.py)、面来源与现有空间查询。引入其完整 B-Rep、推断场景和另一版布尔会增加同步、精度及维护风险。上游另有[字体、压缩和脚本依赖](https://github.com/sawhorse3d/sawhorse/blob/33e84f58dfd69d9b4b906111655eebeba2a13e3e/docs/THIRD-PARTY.md)，不随探针分发。

## manifold-rust

**现有调用**　[solids.run](../core/solids.py#L466) → [_need_solid](../core/solids.py#L435) 与 [solid_mesh](../rust/formo_core/src/solid_mesh.rs) → 方向、[_register_sources](../core/solids.py#L156)、Mesh64 → Python 绑定的 C++ Manifold → [_loops_from](../core/solids.py#L262) 和 [_group_from_loops](../core/solids.py#L314)。登记来源单独抽出，候选和现状读取相同的前后材质、图层、曲线、隐藏边和平滑信息。对照进程里的替换只用于计量，产品没有引擎选择或双算。

**源码与限制**

- [MeshGL](https://github.com/larsbrubaker/manifold-rust/blob/0ea2b7f52391e499447c3e26a41c5d830b50eed2/src/types_meshgl.rs#L111) 的 `face_id` 按三角形，`run_original_id` 按来源网格，`run_index` 是扁平顶点索引上的分段，另有变换和背面标志。它们不能单独标识跨历史的 FORMO 对象。[两个版本的适配](../benchmarks/sculta/native/src/manifold.rs)使用 f64、显式来源、状态及范围检查。C++ 延迟求值用真实三角形数量强制执行。
- [batch_boolean](https://github.com/larsbrubaker/manifold-rust/blob/0ea2b7f52391e499447c3e26a41c5d830b50eed2/src/manifold_boolean.rs#L64) 左折叠，[布尔分派](https://github.com/larsbrubaker/manifold-rust/blob/0ea2b7f52391e499447c3e26a41c5d830b50eed2/src/boolean3.rs#L603)区分 Exact、Robust 和 Auto。[上游差异](https://github.com/larsbrubaker/manifold-rust/blob/0ea2b7f52391e499447c3e26a41c5d830b50eed2/PORTING_PLAN.md#L32)包括 C++ 的延迟 CSG 树、共面分组、平滑细分次序、薄片和退化面。[稳健引擎待办](https://github.com/larsbrubaker/manifold-rust/blob/0ea2b7f52391e499447c3e26a41c5d830b50eed2/PORTING_PLAN.md#L78)还涉及异常空操作数、巨型输入耗时与取消。文中的性能数字属于上游报告。这里没有拿它们充当本机测量。
- 固定源码需要同级 clipper2-rust 和 C++ 参照网格子模块。首次缺下游模型导致 17 个测试失败，按 gitlink 补齐后 1015 通过、14 忽略。实测 0.19.8 使用注册表归档，与固定提交 160 个 Rust 源文件逐一比对，仅 `src/lib.rs` 少了一项 `forbid(unsafe_code)` 编译约束。0.16.0 单列，见[来源和校验和](../benchmarks/results/reuse/provenance.json)。生产算法为纯 Rust 的候选与 [manifold-csg](https://github.com/zmerlynn/manifold-csg) 的 C++ 绑定分开看。

**决策**　继续沿用正式路径。多切具须逐一比对有向环、孔、切面属性、实例及错误，不能靠体积或单个内核指标放行。下一步按[全命令与来源对照](../benchmarks/results/reuse/README.md)决定适配范围，避免为替换一个算子引入第二份场景。

## cadr

- [BrepModel](https://github.com/ml-rust/cadr/blob/1f5587dcdc16818e7a1b23b121c8b5034360e71a/crates/cadr-brep/src/topology.rs#L185) 采用带代数的实体 ID 和径向共边。[edge_coedges](https://github.com/ml-rust/cadr/blob/1f5587dcdc16818e7a1b23b121c8b5034360e71a/crates/cadr-brep/src/topology.rs#L520) 可存储邻接数 0、1、3 的边，三者均未通过[封闭体检查](https://github.com/ml-rust/cadr/blob/1f5587dcdc16818e7a1b23b121c8b5034360e71a/crates/cadr-brep/src/topology.rs#L1844)。适合把“可编辑”和“可作实体运算”分开。[布尔](https://github.com/ml-rust/cadr/blob/1f5587dcdc16818e7a1b23b121c8b5034360e71a/crates/cadr-brep/src/boolean.rs#L165)先验流形，再分平面有理数和曲面求交、参数域裁剪两条路线。实测仅把两个轴对齐盒转为解析盒，开窗 10 面，体积与 f32 厚度下的期望值一致。
- [实际压印](https://github.com/ml-rust/cadr/blob/1f5587dcdc16818e7a1b23b121c8b5034360e71a/crates/cadr-brep/src/direct_edit.rs#L296)把顶面拆为两面，验证 7 面、15 边、10 点和体积。[引用解析](https://github.com/ml-rust/cadr/blob/1f5587dcdc16818e7a1b23b121c8b5034360e71a/crates/cadr-brep/src/history/resolve.rs#L419)无提示在两个候选中选 7，指定几何或[语义来源](https://github.com/ml-rust/cadr/blob/1f5587dcdc16818e7a1b23b121c8b5034360e71a/crates/cadr-brep/src/history/provenance.rs#L265)会选 8。合面和删除用显式构造的历史记录驱动，能回到原面、区分已删除和历史缺失，未在该试验内执行真实几何合面。对 FORMO，下游写操作遇到多候选必须先消歧。不能把确定的排序当成确定的用户意图。
- [约束](https://github.com/ml-rust/cadr/blob/1f5587dcdc16818e7a1b23b121c8b5034360e71a/crates/cadr-constraints/src/solver.rs#L247)用 numr CPU f64，双距离约束残差约 7.1×10⁻¹⁵，增加矛盾尺寸返回 Inconsistent。[隐藏线](https://github.com/ml-rust/cadr/blob/1f5587dcdc16818e7a1b23b121c8b5034360e71a/crates/cadr-hlr/src/hlr.rs#L114)包含解析来源和离散线段，默认弦差 0.01 模型单位、轮廓采样 32。等轴视图下盒体可见 9、隐藏 3，圆柱产生 48 段。没有用解析模型的结果替代 [FORMO 剖切](../rust/formo_core/src/hlr_section.rs) 的离散边契约。

**决策**　采用来源、候选与歧义的设计原则。暂不直接绑定整套拓扑和数值运行时。组件代数、面 ID 的寿命、历史和几何转换都需要外层适配。若后续做约束，应先以草图输入单独验收，再判断是否值得承担 numr 依赖。

## meshbrep

[已接入的代码](../rust/formo_core/src/model/step.rs)使用注册表精确版本 0.4.0，21 个 Rust 源文件与固定提交一致。[frustum](https://github.com/neoscad/meshbrep/blob/27cfbf86d9b1b862ec5ca0f88438f7bbd2e06208/src/primitives.rs#L212) 生成有来源的圆柱。[reconstruct_located](https://github.com/neoscad/meshbrep/blob/27cfbf86d9b1b862ec5ca0f88438f7bbd2e06208/src/lib.rs#L168) 从标签和三角形重建拓扑、接缝及参数曲线，检查交叉、接触与壳连通。[validate](https://github.com/neoscad/meshbrep/blob/27cfbf86d9b1b862ec5ca0f88438f7bbd2e06208/src/validate.rs#L59) 与度量之后进入 [AP214 写出](https://github.com/neoscad/meshbrep/blob/27cfbf86d9b1b862ec5ca0f88438f7bbd2e06208/src/step.rs#L641)。正式链路只含 Rust 和 libm，OCCT 只在隔离回读使用。

| 样例 | 行为与放行条件 |
|---|---|
| 圆柱与参数 | 96、768 段带解析来源可出 3 张面。同一 96 段输入显式标为分片会得到 98 面。完全缺少表面编号或删去一个三角形则拒绝。实际工作台 768 段环另由探针赋予已知圆柱来源，只验证该受控重建，不据此推断任意网格 |
| 开窗、圆孔、球冠、混合 | 带标记开窗 10 面，圆孔和球冠各 7 面。只给圆孔侧面分片标签时，102 面里 96 面为分片。探针用 Rust Manifold 带标签切割，未把这条布尔路径放进产品 |
| 正式接口 | 默认逐个实际平面重建，内部三角化保留原面和洞环。仅显式 `analytic_cylinder` 可以使用解析参数，逐个对照顶点和有向边界。拒绝参数陈旧、曲面猜测、多个壳、意外分片、校验失败和过大输出。几何检查容差 10⁻⁶ mm，体积相对差上限 10⁻⁷，输出上限 2 MiB。体积分别按当前多边形或请求的解析体计算 |
| 数据边界 | `.fm` 仍保存真实几何和可核查的扩展记录。STEP 只导出单实体几何。未提供任意 STEP 文件导入、材质、图层、IFC 或装配历史互转。回读必须核对实体数、面类型、中心与体积 |

**维护**　模板的点序和接缝属于第三方实现细节，升级必须重跑分段上下限、错标签、反向面、文件往返和外部读取。正式入口拒绝无法证明精度的降级。

## BIMCraft

- [模型](https://github.com/IPedrax/BIMCraft/blob/59b9c9b6265d4d59e5aefaf8dcb5c8f3561a65e1/crates/core/src/model.rs#L49)用毫米，平面容差 1 mm。[楼层](https://github.com/IPedrax/BIMCraft/blob/59b9c9b6265d4d59e5aefaf8dcb5c8f3561a65e1/crates/core/src/model.rs#L295)决定计算高度，[墙](https://github.com/IPedrax/BIMCraft/blob/59b9c9b6265d4d59e5aefaf8dcb5c8f3561a65e1/crates/core/src/model.rs#L479)可跨层。[洞口和房间](https://github.com/IPedrax/BIMCraft/blob/59b9c9b6265d4d59e5aefaf8dcb5c8f3561a65e1/crates/core/src/model.rs#L1216)各有宿主或定位点，[宿主更新](https://github.com/IPedrax/BIMCraft/blob/59b9c9b6265d4d59e5aefaf8dcb5c8f3561a65e1/crates/core/src/hosting.rs#L623)与[命令](https://github.com/IPedrax/BIMCraft/blob/59b9c9b6265d4d59e5aefaf8dcb5c8f3561a65e1/crates/core/src/engine.rs#L722)、[平面图](https://github.com/IPedrax/BIMCraft/blob/59b9c9b6265d4d59e5aefaf8dcb5c8f3561a65e1/crates/core/src/render.rs#L1953)、[IFC](https://github.com/IPedrax/BIMCraft/blob/59b9c9b6265d4d59e5aefaf8dcb5c8f3561a65e1/crates/core/src/ifc.rs#L1593)都使用模型的关系。FORMO 的[显式 BIM 数据](../core/bim.py)和[交付审核](../core/delivery_workflow.py#L269)有自己的几何、标识和验证契约。不能把围合求解时间当作 IfcSpace 审核时间。
- [Rooms](https://github.com/IPedrax/BIMCraft/blob/59b9c9b6265d4d59e5aefaf8dcb5c8f3561a65e1/crates/core/src/rooms.rs#L35) 在一次查询中共享墙索引、平面划分、房间及工程量查询。派生平面的键包括楼层、面积计算边界和默认墙面积规则。[受影响楼层](https://github.com/IPedrax/BIMCraft/blob/59b9c9b6265d4d59e5aefaf8dcb5c8f3561a65e1/crates/core/src/rooms.rs#L284)同时查修改前后两份引用。墙类型或楼层等变化会扩大重算范围。探针的 `shared_false` 逐室调用模型查询，仍可能复用模型的派生平面。冷测在计时外清空派生值，暖测从已求解模型开始，避免把逐室调用误写为全量重建。
- [探针](../benchmarks/reuse/BIMCraft.rs)构造两层各 36 间和单层 676 间。4 m 中线网格按中心、完成面算得 16、13.69 m²，1 m 网格为 1、0.49 m²。内墙平移 100 mm 分别改变 12、52 间，撤销恢复所有房间面积，重做恢复新面积。标注生成图元后撤销。门窗各一，IFC 检查填充和开洞关系数量，未验证外部 EXPRESS 交付。

**决策**　复用按层和边界缓存、按旧新关系失效的思路。暂不接入第二套 BIM 模型。优先让 FORMO 在同一事务内批量读取墙和房间。保留[孤边识别](../rust/formo_core/src/orphan_edges.rs)和原有独立空间，不能把未围合自由几何丢弃。[默认功能](https://github.com/IPedrax/BIMCraft/blob/59b9c9b6265d4d59e5aefaf8dcb5c8f3561a65e1/crates/core/Cargo.toml#L13)含 Apache-2.0 的 LAZ。[NOTICE](https://github.com/IPedrax/BIMCraft/blob/59b9c9b6265d4d59e5aefaf8dcb5c8f3561a65e1/NOTICE) 另列 RVT 与 rvt-rs 来源，本轮没有引入 RVT 读写器。

## OpenSKP

[当前 Python 包](../requirements.txt#L21)固定为 [c0bbeaa6](https://github.com/iamahsanmehmood/openskp/tree/c0bbeaa62191d776ea25e979555c5d6c464d54fa/packages/python)，本机隔离包 1.4.0 的 59 份源码匹配。候选为 1.9.0 的[独立 Rust 包](https://github.com/iamahsanmehmood/openskp/blob/2ab050e6bd2f4c4f47e34554c716ea161d722f57/packages/rust/Cargo.toml)。放弃 Python 扩展点的兼容义务后，仍须保存数据本身。[当前读取](../formats/skp_openskp.py#L2002)用到的[组与组件识别](../formats/openskp_compat.py#L95)、[标签解析](../formats/openskp_compat.py#L255)、[VFF 标注](../formats/openskp_compat.py#L462)、[经典尺寸](../formats/openskp_compat.py#L536)、[锚定文字](../formats/openskp_compat.py#L607)和[旧格式修复](../formats/openskp_compat.py#L671)是对照标准。

| 路径 | 验证结果和约束 |
|---|---|
| [内存解析](https://github.com/iamahsanmehmood/openskp/blob/2ab050e6bd2f4c4f47e34554c716ea161d722f57/packages/rust/src/parser.rs#L17)、[文件打开](https://github.com/iamahsanmehmood/openskp/blob/2ab050e6bd2f4c4f47e34554c716ea161d722f57/packages/rust/src/parser.rs#L59) → [编辑模型](https://github.com/iamahsanmehmood/openskp/blob/2ab050e6bd2f4c4f47e34554c716ea161d722f57/packages/rust/src/internal/build_model.rs#L16) | 对照相同文件。原始坐标用英寸。除局部范围外另核对 13 项矩阵的缩放分量、实例原点、镜像、定义和洞环。两组 FORMO 实例读到的面标签集合与现用适配有差异，中文“结构”变空。另有一个 2019 标签线型样例，Rust 能读而固定 Python 包报错 |
| [实例渲染数据](https://github.com/iamahsanmehmood/openskp/blob/2ab050e6bd2f4c4f47e34554c716ea161d722f57/packages/rust/src/parser.rs#L30) | 单列耗时和数据量。展开后的三角片无法证明可编辑拓扑、反面 UV、场景、标注和隐藏规则正确 |
| [open_existing](https://github.com/iamahsanmehmood/openskp/blob/2ab050e6bd2f4c4f47e34554c716ea161d722f57/packages/rust/src/edit.rs#L1063) → [经典写出](https://github.com/iamahsanmehmood/openskp/blob/2ab050e6bd2f4c4f47e34554c716ea161d722f57/packages/rust/src/create/mod.rs#L2313) | 重放经典文档后再读。2018 场景样例从 3 页变为 0 页，30 条孤边全部消失。4096 个实例样例也丢失孤边。两例没有写入警告。该编辑入口拒绝所测 VFF，需与新建文件区分 |
| [VFF 构建器](https://github.com/iamahsanmehmood/openskp/blob/2ab050e6bd2f4c4f47e34554c716ea161d722f57/packages/rust/src/create_vff/builder.rs#L279)及[写入](https://github.com/iamahsanmehmood/openskp/blob/2ab050e6bd2f4c4f47e34554c716ea161d722f57/packages/rust/src/create_vff/builder.rs#L1792) | 新建经典和 VFF 各两档。相同组件、镜像、孤边、标签、材质、文字、尺寸，VFF 另加场景。分别用 Rust 和 FORMO 交叉读取，不把内部完整性检查当作数据无损 |

**决策**　继续使用已验证的 [FORMO 导入导出](../formats/skp_openskp.py)。先补齐按定义和资源的映射以及可诊断的缺项，再决定是否引入纯 Rust 包。优先保留原文件和可追溯来源。版本升级同时跑[旧读入及适配](../benchmarks/reuse/skp_cases.py)和[原生读写](../benchmarks/reuse/openskp.rs)。本次不分发上游 SKP 样本。

## acadrust

- [原路径](../formats/dwg_bridge.py#L272)启动 LibreDWG，清理[空句柄](../formats/dwg_bridge.py#L154)、[重复句柄](../formats/dwg_bridge.py#L184)后用 ezdxf 读取，[导入](../formats/dxf_in.py)另建 FORMO 几何。对照分别计转换、已有 DXF 的解析、含转换读取和实际落地场景。图纸对象模型和落地场景的耗时、精度边界各自独立。
- [DWG 解码](https://github.com/hakanaktt/acadrust/blob/c8a735f96c6e27c13cb0a7860d3364f8298fa100/src/io/dwg/dwg_reader.rs#L1170)、[DXF 解析](https://github.com/hakanaktt/acadrust/blob/c8a735f96c6e27c13cb0a7860d3364f8298fa100/src/io/dxf/reader.rs#L185) → [诊断](https://github.com/hakanaktt/acadrust/blob/c8a735f96c6e27c13cb0a7860d3364f8298fa100/src/io/read.rs#L104)和[ReadOutcome](https://github.com/hakanaktt/acadrust/blob/c8a735f96c6e27c13cb0a7860d3364f8298fa100/src/io/read.rs#L193) → [DWG 写出](https://github.com/hakanaktt/acadrust/blob/c8a735f96c6e27c13cb0a7860d3364f8298fa100/src/io/dwg/dwg_writer.rs#L192)、[DXF 写出](https://github.com/hakanaktt/acadrust/blob/c8a735f96c6e27c13cb0a7860d3364f8298fa100/src/io/dxf/writer/mod.rs#L345)。[原生探针](../benchmarks/reuse/acadrust.rs)分开测读文件、读内存、写内存和完整读写回读。记录恢复、跳过、忽略、未知对象和代理图形。读取完整标志不能覆盖后续转换引起的丢失。
- [图纸集](../benchmarks/reuse/drawing_cases.py)含 12 个固定上游文件、两版自建 DXF、由旧版 DXF 转出的 DWG 和一个 48 字节截断样例。中文图纸核对毫米单位、4000 长线、450 半径、两段原文、图层、布局、嵌套镜像块、填充和线性尺寸。文字比较先解码 DXF Unicode 转义。截断文件被拒绝。[R13、R14 代理专项复查](../benchmarks/results/reuse/drawing-proxies.jsonl)显示，两种回写都能保留两份图形数据。R14 输入的一条未知对象在 DXF 回读变为扩展代理，原有的 32 字节未知载荷无法按原类型取回。R13 和 R14 的 DXF 代理类与数据也无法逐项对齐。DWG 自回读在这些检查中一致。图形仍存在，属性和原类型仍需独立验证。

**决策**　保留当前生产导入，优先评估只读诊断。图元映射、未知对象保留与第三方独立回读通过前不替换全链。[MPL-2.0](https://github.com/hakanaktt/acadrust/blob/c8a735f96c6e27c13cb0a7860d3364f8298fa100/LICENSE) 和 [ACadSharp 的 MIT 通知](https://github.com/hakanaktt/acadrust/blob/c8a735f96c6e27c13cb0a7860d3364f8298fa100/THIRD_PARTY_NOTICES.md)需要一起维护。上游的 R13/R14、中文编码和关联标注样本应作为变更门槛。

## SolidCraft

[上游 MCP 文档](https://github.com/tangency-labs/solidcraft/blob/e6ac67a307d64e61ff51151fa52d86aae4bb387c/docs/mcp.md) · [实验性插件约定](https://github.com/tangency-labs/solidcraft/blob/e6ac67a307d64e61ff51151fa52d86aae4bb387c/docs/plugin-runtime.md) · [本机测量](../benchmarks/reuse/solidcraft.rs)

| 入口 | 实际路径、验证与取舍 |
|---|---|
| 命令与批次 | [MCP 分发](https://github.com/tangency-labs/solidcraft/blob/e6ac67a307d64e61ff51151fa52d86aae4bb387c/crates/mcp/src/server.rs#L1601) → [批量预检](https://github.com/tangency-labs/solidcraft/blob/e6ac67a307d64e61ff51151fa52d86aae4bb387c/crates/mcp/src/tools.rs#L2825)和[执行](https://github.com/tangency-labs/solidcraft/blob/e6ac67a307d64e61ff51151fa52d86aae4bb387c/crates/mcp/src/tools.rs#L2969) → [Session::execute](https://github.com/tangency-labs/solidcraft/blob/e6ac67a307d64e61ff51151fa52d86aae4bb387c/crates/engine/src/lib.rs#L5559)。用同一组 1、8、32 个墙盒分别直接执行并测量体积、通过 MCP 批量执行再查询。另验第二条失败、预览及成功后撤销。批量失败恢复与成功后单次撤销分开核对 |
| 会话 | [Headless](https://github.com/tangency-labs/solidcraft/blob/e6ac67a307d64e61ff51151fa52d86aae4bb387c/crates/mcp/src/backend.rs#L199) 和[本地调用](https://github.com/tangency-labs/solidcraft/blob/e6ac67a307d64e61ff51151fa52d86aae4bb387c/crates/mcp/src/backend.rs#L431)、[Remote 连接](https://github.com/tangency-labs/solidcraft/blob/e6ac67a307d64e61ff51151fa52d86aae4bb387c/crates/mcp/src/backend/remote.rs#L105)与[请求](https://github.com/tangency-labs/solidcraft/blob/e6ac67a307d64e61ff51151fa52d86aae4bb387c/crates/mcp/src/backend/remote.rs#L420)。用真实客户端连接仅本机可达的独立测试子进程，子进程调用上游无界面后端。保留请求与响应开销，剔除连接建立、进程启动和关闭。未计交互界面、视图重绘和用户项目网络环境 |
| 事务 | 引擎负责[保存检查点](https://github.com/tangency-labs/solidcraft/blob/e6ac67a307d64e61ff51151fa52d86aae4bb387c/crates/engine/src/lib.rs#L6253)、[恢复](https://github.com/tangency-labs/solidcraft/blob/e6ac67a307d64e61ff51151fa52d86aae4bb387c/crates/engine/src/lib.rs#L6286)和[释放](https://github.com/tangency-labs/solidcraft/blob/e6ac67a307d64e61ff51151fa52d86aae4bb387c/crates/engine/src/lib.rs#L6378)。FORMO 保留单一提交边界。每个入口在分发前核对文档、版本和权限，插件也不能单独发布中间几何 |
| 插件 | [WIT 0.2.0](https://github.com/tangency-labs/solidcraft/blob/e6ac67a307d64e61ff51151fa52d86aae4bb387c/crates/craft-plugin/wit/plugin.wit) → [清单](https://github.com/tangency-labs/solidcraft/blob/e6ac67a307d64e61ff51151fa52d86aae4bb387c/crates/craft-plugin/src/lib.rs#L1573) → [宿主](https://github.com/tangency-labs/solidcraft/blob/e6ac67a307d64e61ff51151fa52d86aae4bb387c/crates/craft-plugin/src/lib.rs#L409) → [原生运行时](https://github.com/tangency-labs/solidcraft/blob/e6ac67a307d64e61ff51151fa52d86aae4bb387c/crates/craft-plugin-wasm/src/native.rs#L1268)。文件授权、存储、进度、导入导出和面板可参考。测试借用上游 WAT 样例调用实体命令，覆盖成功和执行中陷阱。计入运行时装载，单列检查点回滚。与 FORMO 由来宾生成配方、宿主统一执行的协议不同 |

**决策**　借鉴按需发现、能力声明和绑定机制。沿用 [Rust SDK](formo-plugin-api.md) 和 `wasmi`，保留显式注册与各入口授权。引入 SolidCraft 会带来独立命令表、文档、宿主和 Wasmtime 维护成本。对早期接口持续核对权限默认值、失败恢复、燃料、内存上限与版本协商。[版权通知](https://github.com/tangency-labs/solidcraft/blob/e6ac67a307d64e61ff51151fa52d86aae4bb387c/NOTICE)、[品牌许可](https://github.com/tangency-labs/solidcraft/blob/e6ac67a307d64e61ff51151fa52d86aae4bb387c/LICENSE-BRAND)和[第三方清单](https://github.com/tangency-labs/solidcraft/blob/e6ac67a307d64e61ff51151fa52d86aae4bb387c/THIRD-PARTY-LICENSES.txt)分别适用。未引入字体、美术、商标或其打包资源。

## 分发边界

- [内核及原生工具通知](../rust/THIRD_PARTY.txt)覆盖两个锁文件中 116 个 registry 包和固定的 sculta-core，包含构建与特定平台依赖。生成时按 Cargo 校验和读取包内许可，对缺漏项按上游提交及 Git blob 校验。[复核脚本](../scripts/rust_notices.py)发现未知项会拒绝生成。原生工具通过 `formo --licenses` 输出，Python 宿主可读取 `formo_core.OPEN_SOURCE_NOTICES`。独立桌面客户端还有单独的依赖树，发版时分别检查。
- FORMO 与所选 Sculta 代码均按 GPL-3.0-or-later 处理。对外提供二进制前按 [GPL 第 4 至 6 条](https://opensource.org/license/gpl-3-0)核对版权和许可文本、改动说明、对应源码及控制构建和安装的脚本，不能用依赖名录代替源码交付。MIT 代码保留[版权及许可声明](https://opensource.org/license/mit)。选用 [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0.html) 时检查第 4 条的许可副本、变更标注、通知与 NOTICE。若采用 [MPL-2.0](https://www.mozilla.org/en-US/MPL/2.0/) 包，复查受覆盖文件、源码可得性和通知。
- 上游测试、探针依赖与正式产品依赖分开。仓库只保存本项目的脚本、输入摘要、测量与判定，复测者按固定来源取得图纸、SKP、参考内核和独立读取器。未对外发布二进制、模型或上游素材。新增外部库、打包方式或再分发计划变化时重新核对实际交付物。
