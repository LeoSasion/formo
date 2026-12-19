# 工作台仍需的 Python 界面模块与 Qt 数学

[路线图](../../../docs/workbench-rust-migration.md) · [功能归属](domains.md) · [实际原生调用](native-trace.tsv)

服务保留了原界面目录中的复制粘贴、进入组编辑、对象树、贴图目录、组件缩略图及图纸导出等功能。工作台运行这些代码时可以完全没有旧界面窗口。直接删除目录会影响现有命令。

## 静态依赖

扫描服务入口及同级 34 个 `workbench_*.py` 文件。位置按文件和行号去重，名称按语法树中的导入项计。顶层导入、局部或条件导入分别保存在[完整表格](service-imports.tsv)。只计算这 35 个文件直接导入的模块。

| 所依赖的包 | 基线位置 | 末版位置 | 末版涉及的服务文件 | 末版导入项 |
|---|---:|---:|---:|---:|
| views | 21 | 21 | 13 | 31 |
| PySide6 | 51 | 51 | 21 | 94 |

## 旧界面目录中的共享逻辑

2,564 个服务端追踪样本中，629 个观测到从项目的非界面代码直接进入 `views.*`。排除 `views` 内部再调用，记录 24 种调用位置、目标与阶段的组合。[所有调用者与行号](service-views.tsv)。

| 目标模块 | 不同函数 | 调用次数 | 入口名示例 |
|---|---:|---:|---|
| views.viewport._support | 4 | 2,204 | `(empty)`、`<root>`、`animation_settings`、`annotation_style`、`appearance_set` |
| views.viewport.group_edit | 4 | 113 | `download`、`enter_group`、`group_reparent`、`leave_all_groups`、`leave_group` |
| views.outliner | 2 | 11 | `bim_select`、`group_reparent`、`materials`、`outliner_pick_group`、`redo` |
| views.viewport.clipboard | 2 | 8 | `copy`、`cut` |
| views.component_thumbs | 1 | 2 | `component-thumbnail`、`solid-text-preview` |
| views.composer | 1 | 1 | `export-vector` |
| views.svg_export | 1 | 1 | `export-vector` |

## Qt 调用

1,946 个样本观测到 PySide6 绑定方法。下表按调用次数列出前 12 项，同一个样本可以调用同一方法多次。[完整分布](service-qt.tsv)中还记录了关联的服务入口。

| Qt 方法 | 次数 | 涉及样本 |
|---|---:|---:|
| QVector3D.toTuple | 3,549,734 | 1,821 |
| QMatrix4x4.map | 747,180 | 315 |
| QVector3D.length | 427,944 | 944 |
| QVector3D.y | 362,584 | 1,113 |
| QVector3D.x | 362,355 | 1,113 |
| QVector3D.z | 361,740 | 1,121 |
| QVector3D.normalized | 358,115 | 891 |
| QMatrix4x4.determinant | 65,993 | 175 |
| QMatrix4x4.mapVector | 3,344 | 280 |
| QMatrix4x4.data | 3,055 | 366 |
| QSettings.value | 2,081 | 292 |
| QVector3D.lengthSquared | 1,327 | 70 |

这些是工作台测试和补充回放的观测次数，不能代表用户的操作频率。服务端的 HTTP、命令和独立快照都可能构成样本，返回错误的请求也在统计内。这里只统计 CPython `c_call` 可见且接收对象类型来自 PySide6 的方法。构造器、部分静态函数、运算符、属性访问以及内部 C++ 工作可能不产生这类事件。未观测到的入口不据此删除。

## 分离顺序

1. 先复用连续坐标、变换和面环，减少重复的向量读写。已有原生公式须通过所装 Qt 的舍入核验。按[普通构建的时间](workloads.md)与[跨界测量](flow-costs.md)选取新范围。

2. 为剪贴板的模型副本、组编辑会话、位姿和选择定义明确的输入输出，再让 `formo_core` 管理可逆变更。核对资源共享、逐层进入退出、跨文档粘贴和失败撤销。系统剪贴板和文件对话框继续由宿主提供。

3. 图纸排版、字体、缩略图和外部编码器先保留宿主接口。相同相机、相同渲染后端和适配器的图像测试另行验收。本审计未改旧界面。
