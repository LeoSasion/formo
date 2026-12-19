# 示例工程与建模配方

[English](../docs/locales/en/examples/README.md) · [项目首页](../README.md) · [插件开发](../CONTRIBUTING.md#开发-rust-插件)

## Rust 命令行

运行[第一个模型](../README.md#运行第一个模型)可以从空文档创建墙体并检查尺寸。更多输入见 [model](model)。下面几个例子分别适合验证三类行为。

| 目的 | 输入 |
|---|---|
| 在同一批事务内创建、赋材质和量测 | [创建墙体](model/wall.json)与[重开检查](model/check-wall.json) |
| 预览墙体交互工具的提交参数 | [墙体工具](model/tool-wall.json)和 [Rust 插件](../rust/plugins/wall_tool/src/lib.rs) |
| 在楼层内定位构件并诊断网格 | [楼栋](model/assembly.fm)、[拓扑查询](model/inspect-topology.json)和[运行步骤](../CONTRIBUTING.md#读取已有网格) |

## 建筑项目

Marco Sumari Tellez 于 2026 年为秘鲁阿雷基帕 Chichas 区 Yanque 广场改造绘制了以下四个项目。用 Qt 客户端的“文件 → 打开”加载工程，在图纸排版器中查看视图，可与相邻的 PDF 对照。文件名和图层名沿用项目原文。

| 项目 | 观察重点 | 图纸 |
|---|---|---|
| [广场喷泉](pileta-fuente-yanque.igz) | 八角基座、带凹槽的柱身、两层波浪形水盘、22 个重复实例、日照阴影和剖切 | [PDF](pileta-fuente-yanque.pdf) |
| [座椅与木廊架](banca-pergola-yanque.igz) | 混凝土座椅、木构件、5 个场景、23 处尺寸和 12 条引线标注 | [PDF](banca-pergola-yanque.pdf) |
| [太阳能路灯](luminaria-solar-yanque.igz) | 高 4.5 m 的灯杆、基础、钢筋、灯具与四视图 | [PDF](luminaria-solar-yanque.pdf) |
| [入口拱门](arco-yanque.igz) | 以 X 光模式和剖面检查基础、柱、分段拱和梁内钢筋，查看贴图及朝向相机的图像 | [PDF](arco-yanque.pdf) |

## Qt 功能示例

- [图层示例](capas-prueba.igz)包含嵌套文件夹、活动层、线型、透明度、锁定层、不打印层、空图层和图例，配合[图层手册](../docs/layers.md)使用。
- [多视图住宅](pestanas-prueba.igz)保存了四个场景，可练习[项目标签、场景和视口布局](../docs/project-tabs.md)。
- [无窗口自动化](headless-mcp-demo.py)通过 [Qt 桥](../docs/ai-bridge.md#无窗口运行)创建住宅、导出 PNG，保存 JSON 和配套资源。渲染图像仍需 OpenGL 环境。
- [楼层标高](extensions/niveles.py)在平行投影的立面和剖面中绘制辅助线，并让光标吸附至相应标高。原始创意和初版由 José Castro Basso（FADU–UDELAR）提供。

## 署名和许可

本目录的示例工程、图纸和 PDF 由 Marco Sumari Tellez 创作，按 [知识共享署名 4.0](https://creativecommons.org/licenses/by/4.0/) 发布。使用、改编和分发时请注明来源。FORMO 代码采用仓库的 [GPL-3.0-or-later](../LICENSE) 许可证。
