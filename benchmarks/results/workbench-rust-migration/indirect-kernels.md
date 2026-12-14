# 动态取得的原生函数

[迁移路线图](../../../docs/workbench-rust-migration.md) · [静态位置](native-current.tsv) · [补充调用](host-gap.md) · [两版调用记录](indirect-kernels.json) · [验证程序](../../workbench/indirect_kernels.py)

按直接属性名观察的四组记录覆盖 170 个入口。再从静态清单中取出与导出同名的 28 处字符串，一共涉及 24 个名字。通过语法树确认，25 处出现在 `hasattr`，2 处是 `getattr`，还有 1 处传给 [`_pick_native`](../../../views/viewport/_support.py#L518) 检查能力。检查一个名字存在并不表示本次实际执行了函数。

## 两处经由局部变量的调用

在独立进程内按扩展函数的对象身份记录调用与返回，只执行 Python 的工具或校准函数。没有创建窗口或 Qt 应用对象，也没有执行图形后端。原版和验收版的两组结果一致。

| 调用路径 | 实际条件 | 每版观测 |
|---|---|---|
| [框选准备](../../../tools/select.py#L411) → [局部函数 classify](../../../tools/select.py#L424) → `marquee_box_sides` | 使用内置投影方法，NumPy 错误模式均为警告或忽略。同一单位矩阵复用两次。把无效值改为抛错后不使用分类函数 | 各调用并返回 2 次。三个方盒依次在选框内、外、跨界，结果为 `[1,-1,0]`。扩大至整幅后为 `[1,1,1]` |
| [查找包围盒函数](../../../core/_native.py#L114) → [校准](../../../core/_native.py#L169) → `qt_world_boxes` | 直接调用共享校准函数。比对支持标记、Qt 矩阵逐角变换后的上下界字节以及不支持的输入 | 各调用并返回 1 次，本机通过校准。早前的静态清单命中的是[旧视图调用的同名 Python 包装函数](../../../views/viewport/instancing.py#L873) |

加入这两项，观察到的不同原生函数及类合计 **172 / 201**。两项都是原有入口。这个数字包括建模测试、人工构造的控制输入和一次能力校准。工作台分派与 250 项性能样本仍合计 142 个，不能用前一数字代替。

## 其余四个没有直接属性引用的名字

| 名字 | 应用中实际路径 | 测试对照 |
|---|---|---|
| `earcut` | [同名 Python 函数](../../../core/triangulate.py#L95)使用返回行列表的 `earcut_rows` | [直接比较数组接口](../../../tests/test_earcut_rust.py#L25) |
| `erase_face_rows` | [擦除命令](../../../core/history.py#L1195)构造可复用的 `EraseFaceQuery` | [批次相符性](../../../tests/test_erase_batches.py#L30) |
| `qt_vector_probe` | [实际向量校准](../../../core/_native.py#L100)使用 `qt_matching_hypot` | [单种算法对照](../../../tests/test_hypot_msvc.py#L68) |
| `occlusion_span` | [检查名字是否存在](../../../views/viewport/_support.py#L693)后，旧视图的批处理使用 [`occlusion_span_rows`](../../../views/viewport/occlusion.py#L443) 等路径 | [对照遮挡结果](../../../tests/test_occluded_many.py#L120) |

余下 25 个入口在[首轮补查](extra-kernels.md)中仅有旧视图的直接引用。本次不改动旧视图，不据此移除任何接口。字符串拼接、动态注册和第三方插件也可能产生这里没有覆盖的调用。

## 如何复核

在项目根目录的开发环境运行 `python benchmarks/workbench/indirect_kernels.py`，输出当前扩展的调用及静态字符串位置。另按[复现包](../workbench-rust-migration-evidence.zip)的说明还原两版，分别用 `--source` 指向带有匹配扩展的源码目录。每次都使用新进程，避免校准状态和模块缓存干扰。
