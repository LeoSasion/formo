# FORMO Rust 复用实测

[中文路线图](../../../docs/workbench-rust-migration.md) · [逐项源码审计](../../../docs/rust-source-audit.md) · [复用目录](../../../docs/rust-open-source-reuse.md) · [复测命令](../../reuse/README.md) · [版本、依赖与测试范围](../../reuse/projects.json)

## 范围和计时

2026-12-16，Windows x64，Core Ultra 9 285K，Rust 1.100.1 GNU release，Python 3.14.3。硬件和工具版本见[复测说明](../../reuse/README.md)。全程无界面。预热后每组九次，结果一致、正数的**最快有效整次**计时。短操作标明每个样本含的调用次数。主机仍有其他负载，不能将很小的差异推断为持续提速。各阶段独立计时，不相加。进程工作集及其峰值包括当前进程先前分配。跨进程峰值不相加。

[来源和校验](provenance.json) · [锁文件](locks) · [输入摘要](inputs) · [上游测试逐组结果](upstream.json)

## 上游测试

表中的某个项目可包含多个包及测试二进制。按上游原测试名累计，通过 12,995 项，失败 5 项，忽略 95 项。另有一项隔离运行，未计入主表。文件数为 Git 跟踪的 Rust 文件，包含测试、样例、vendor 和工作区外文件。包数是 Cargo 工作区成员。清单覆盖 117 个包和 11,471 个文件。各项计数不代表已测试所有代码或人工看过所有行。

| 项目与源码清单 | 包 | 文件 | 执行范围 | 通过 | 失败 | 忽略 |
|---|---:|---:|---|---:|---:|---:|
| [Sculta](inventory/sculta.inventory.json) | 8 | 131 | 工作区，另跑压力测试 | 665 | 1 | 0 |
| [Sawhorse](inventory/sawhorse.inventory.json) | 9 | 156 | 工作区 | 1010 | 3 | 18 |
| [manifold-rust](inventory/manifold-rust.inventory.json) | 3 | 187 | 主库和集成 | 1015 | 0 | 14 |
| [OpenSKP](inventory/openskp.inventory.json) | 1 | 163 | Rust 库和集成 | 911 | 1 | 0 |
| [SolidCraft](inventory/solidcraft.inventory.json) | 72 | 8269 | 插件、MCP 服务器 184 项，WASM 运行时 114 项 | 298 | 0 | 0 |
| [BIMCraft](inventory/BIMCraft.inventory.json) | 14 | 1479 | bimcraft-core 库和集成 | 4403 | 0 | 14 |
| [cadr](inventory/cadr.inventory.json) | 8 | 84 | 工作区 | 308 | 0 | 0 |
| [meshbrep](inventory/meshbrep.inventory.json) | 1 | 27 | 工作区 | 61 | 0 | 0 |
| [acadrust](inventory/acadrust.inventory.json) | 1 | 975 | 库和集成 | 4324 | 0 | 49 |

- Sculta 的 `mcp_root_args_reject_unknown_flags` 假设 `/tmp` 存在。仅在诊断副本将该测试的四处路径改成当前目录后，58 项通过。正式依赖保持上游原代码。单列随机建模 11,000 次，9,742 次成功，无 panic 或 NaN。发生网格改变的结果中 5,196/5,301 水密，曲面布尔 646/655 水密，不能仅看崩溃次数。
- Sawhorse 的 BVH 排序对照单独重跑仍报比较器不满足全序。另有三角划分和浮点乘积拆分断言失败。仅在诊断构建加 `-Ctarget-feature=+fma` 后两包共 86 项通过。保留首次失败，未给 FORMO 增加 CPU 特性要求。
- OpenSKP 的 `json_chunk_matches_tinygltf_layout` 在 `tests/glb_test.rs:174` 精确比较 GLB 的 JSON。三个颜色分量的末尾数字不同，例如 `0.21404114048223258` 与 `0.21404114048223255`。另行评估 SKP 的几何和资源。
- manifold-rust 首次未取到 gitlink 里的 C++ 参考模型，17 项失败。补齐固定提交后主表为完整复测。BIMCraft 与插件 WASM 使用隔离的 Zig C 编译环境。以上重试与原始故障均保留在[诊断结果](upstream.json)中，未合入主表计数。
