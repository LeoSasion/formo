# 两个 Rust 包如何共用建模规则

[路线图](../../../docs/workbench-rust-migration.md) · [实际调用](kernel-map.md) · [功能边界](domains.md) · [验证](validation.md)

新建模算法优先放进 [formo_core](../../../rust/formo_core/Cargo.toml)。目前它生成 Python 进程加载的动态库，绑定 PyO3 和 NumPy。[formo_workbench](../../../rust/formo_workbench/Cargo.toml) 生成桌面客户端和 WebAssembly 客户端，不能直接把 Python 扩展当作浏览器依赖。两端都出现了 Rust 代码，仍需按输入精度、状态归属和故障处理决定是否共用。

## 已逐项核对的两条路径

| 规则 | 实际调用 | 同输入核对 | 下一步 |
|---|---|---|---|
| 实时长度文字 | [服务端](../../../scripts/formo_workbench.py)通过 [length_format](../../../core/units.py)下发参数，[照片参考尺寸](../../../scripts/workbench_photo.py)使用 `fmt_len_with`，分数英寸经 [inch_parts](../../../rust/formo_core/src/units.rs)。[客户端](../../../rust/formo_workbench/src/units.rs)在光标移动时用 `LengthFormat::format` 本地排字 | 12 种长度制式 × 7 档小数位 × 点和逗号 × 512 个输入。86,016 个标签逐字符一致 | 低风险。优先共用参数和测试样本。若以后提取纯 Rust 模块，可先共用分数化简。保留取整顺序、符号、进位和小数分隔符。客户端无需每帧请求服务端 |
| 共享几何的纯平移 | [Document._prototype_candidates](../../../scripts/formo_workbench.py)筛选共享对象，[translation](../../../rust/formo_workbench/src/viewport_shared_geometry.rs)在接收时核对矩阵和位移 | 1,024 份单精度矩阵中 340 份通过，684 份被排除。两端判断一致，接受的三轴位移逐位相同 | 低风险。可共用列主序矩阵的纯判定。服务端仍需查权限、共享数量、材质和子节点。客户端仍要独立验证收到的矩阵及数组范围 |

证据包 `cross_client.py` 取出基线客户端，在隔离副本的两个模块中追加测试入口，使用真实类型、反序列化和计算方法。分别由基线和末版的工作台生成相同输入与结果，再送入客户端。文件 `reports/cross-client.json` 逐设置记录输入和输出摘要，附客户端源码摘要。没有启动界面或测量图形帧率。

- 长度采用客户端真实的单精度输入，再提升到双精度。覆盖正负零、无穷和非数、极小值、换英尺与分数进位、小数中点附近的相邻浮点数、分布在多个数量级的数值。样本含重复的边界，不能据此推断所有双精度或任意精度输入都可共用同一表示。
- 矩阵比较使用两个合法、同网格的组件。逐列扰动矩阵，并加入非有限值、最小正非正规数、负零和接近 1 的单精度数。只核对这种对象的纯平移资格。旋转、镜像和缩放仍可走其他几何路径。

## 需要保留不同职责的计算

| 表面上相似的代码 | 决定与理由 |
|---|---|
| [客户端放置补丁](../../../rust/formo_workbench/src/viewport_placement.rs)与[模型变换](../../../rust/formo_core/src/weld.rs) | 客户端更新显示坐标和实例姿态。服务端确定焊点、镜像绕序、历史和可编辑性。共享的是有序坐标及姿态约定，客户端缓存不能替代文档提交 |
| [视口选取](../../../rust/formo_workbench/src/viewport_pick.rs)与[捕捉](../../../rust/formo_core/src/snap.rs) | 屏幕候选的包围盒裁剪和光标距离有像素、相机和延迟约束。精确接触、投影和切割涉及建模容差。先用相机、单位和容差固定的对照样本验证，再决定是否抽取公共算术 |
| [拖动贴图定位点](../../../rust/formo_workbench/src/texture_position.rs)与[模型贴图](../../../rust/formo_core/src/texture.rs) | 屏幕拖动需要连续反馈，模型重算要保证镜像、裁切、用户映射及保存结果一致。保留本地草稿。内容提交和文档回滚仍由服务端处理 |
| [路径预览请求](../../../rust/formo_workbench/src/follow_me.rs)与[生成几何](../../../scripts/workbench_followme.py) | 预览和提交都会调用 `_plan`。普通路径共用[截面投影内核](../../../rust/formo_core/src/sweep.rs)，[预览](../../../core/sweep.py)只返回可画的环，提交要焊接并写入网格。若量到连续预览的重复成本，优先在文档版本内复用截面坐标。提交必须重新检查路径、权限和当前版本 |

## 实施次序

1. 让每条权威建模规则在 `formo_core` 中有一个实现，PyO3 只转换输入、错误和结果。优先采用已经验证的批量顶点、面、环、索引及稳定序号。用[跨语言计时](flow-costs.md)确认瓶颈是否真的在转换。
2. 两端确实需要同一算法且样本覆盖足够时，在现有内核的构建边界内隔离无 Python、Qt 和 NumPy 依赖的纯 Rust 代码。先跑原生和 WebAssembly 构建及同一套协议测试，再让客户端引用。当前工作未改动客户端和发布依赖。
3. 迁移文档所有权前，用[命令与历史](../../../core/history.py)逐项核对目标身份、共享定义、重做分支和失败后文件成员。协议变更另测整条开档、首帧和保存链路，不能用单次函数的耗时替代。
