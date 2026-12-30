# FORMO 开发与文档导航

[English](locales/en/development.md) · [首页](../README.md) · [开发与贡献](../CONTRIBUTING.md) · [架构](architecture.md)

## 使用和构建

| 要做的事 | 从这里开始 |
| --- | --- |
| 试用 Windows x64 离线桌面版 | [下载 0.1.0 Alpha](https://github.com/LeoSasion/formo/releases/tag/formo-0.1.0-alpha) · [首次使用](standalone-quickstart.txt) · [支持范围、已知限制与反馈](standalone-release.txt) |
| 从源码启动独立桌面 | [无需 Python 的构建](../CONTRIBUTING.md#独立桌面构建) · [四面墙示例](rust-standalone.md#启动并复测) · [核对本地安装包](rust-standalone.md#独立候选包复核) |
| 从命令行建模 | [创建并检查一堵墙](../README.md#运行第一个模型) · [模型示例](../examples/README.md) |
| 使用服务模式或 Web | [配置文档服务](../CONTRIBUTING.md#文档服务环境) · [构建客户端](../rust/formo_workbench/README.md) |
| 查找旧 Qt 功能 | [Qt 客户端](../README.md#qt-客户端) · [内置扩展](plugins.md) · [Qt 扩展源码](../plugins/README.md) · [迁移清单](python-retirement-inventory.md) |

## 开发和验证

| 要做的事 | 从这里开始 |
| --- | --- |
| 修改几何、FM 读写或事务 | [模型 API](formo-api.md) · [行为约定](../rust/RULES.md) · [开源技术复用](rust-open-source-reuse.md) |
| 开发 Rust 插件 | [构建并预览](../CONTRIBUTING.md#开发-rust-插件) · [SDK 约定](formo-plugin-api.md) · [随包插件](standalone-plugins.txt) |
| 复测建模交互 | [代表工程](rust-standalone.md#代表工程与验收) · [桌面交互对照](desktop-interaction-audit.md) · [单客户端测试](../AGENTS.md#interactive-testing) |
| 核对资源来源 | [字体](../resources/fonts/SOURCES.md) · [颜色](../resources/colors/SOURCES.md) · [贴图](../resources/textures/SOURCES.md) · [DWG 转换器](../vendor/libredwg/SOURCES.md) |
| 提交改动前自查 | [测试与持续集成](../CONTRIBUTING.md#测试与持续集成) · [工作台检查](../qa/workbench/README.md) · [性能基线](../benchmarks/reuse/README.md) · [审查要点](../CONTRIBUTING.md#提交前核对) |

发行包以对应标签及随包说明为准。主分支可能含后续修改。[路线图](workbench-rust-migration.md)列出计划，[迁移进展](workbench-rust-migration-progress.md)和[阶段审查](rust-stage-review.md)按当时的版本记录结果。查证时请同时核对提交号、运行方式和图形后端。

## 专题与历史资料

下列页面含旧版实现、设计计划和当时的诊断。确认当前支持范围时，请回到上面的发行说明或对应版本的测试。

| 主题 | 资料 |
| --- | --- |
| 拓扑与捕捉 | [共点网格](halfedge-migration-plan.md) · [吸附诊断](snap-diagnose.md) · [推断与绘制](snap-pipeline-plan.md) · [候选优先级](snap-robustness-plan.md) · [Qt 与 Rust 光标](qt-cursor-inventory.md) |
| 文件与互操作 | [IGZ 曲线](igz-text-curve-ids.md) · [SKP 导入](skp-backend.md) · [OpenSKP](openskp-collaboration.md) · [IFC 计划](iso16739-plan.md) · [SVG 导出](export-svg.md) |
| 旧客户端与工具 | [显示样式](styles.md) · [北向](north.md) · [图纸浏览](sheet-browser-plan.md) · [资源接口实验](resource_api.md) · [最近文件](windows-jump-list.md) |
| 测量与平台问题 | [性能记录](performance-plan.md) · [macOS 辅助功能](macos-accessibility.md) · [macOS 回归](macos-test-failures.md) · [土耳其语验证](turkish-validation.md) |
| 早期版本 | [IngeTrazo 变更记录](../CHANGELOG.md) · [Qt Flatpak 打包](../packaging/flatpak/README.md) · [M273 集成审查](m273-review.md) |
| 历次测量 | [版本性能](../benchmarks/README.md) · [插件首次响应](../benchmarks/results/reuse/sdk-loader-1/README.md) |
