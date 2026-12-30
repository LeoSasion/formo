# FORMO · 方墨

[English](docs/locales/en/README.md) · [文档导航](docs/development.md) · [开发与贡献](CONTRIBUTING.md) · [示例工程](examples/README.md)

方墨是一款面向建筑与工程设计的三维建模软件。你可以从线和面开始，推拉出墙体，在楼层间复用组件，再量测面积与体积。需要重复建模或批量检查时，可以直接运行 Rust 命令行。

| 你想做什么 | 从哪里开始 |
|---|---|
| 离线建模，试用四墙建筑样板 | [Windows 独立桌面预览版](#windows-独立桌面预览版) |
| 不开窗口，创建并量测一面墙 | [运行第一个模型](#运行第一个模型) |
| 在浏览器中编辑，或打开含贴图的工程 | [服务模式桌面与 Web](#服务模式桌面与-web) |
| 开发命令、几何分析插件或交互工具 | [Rust 插件](#rust-插件) |
| 让 AI 操作服务模式中打开的文档 | [连接工作台 MCP](docs/formo-api.md#连接正在编辑的文档) |
| 查找原有桌面功能 | [Qt 客户端](#qt-客户端) |

## 运行第一个模型

准备稳定版 Rust、Cargo、Git 和系统链接器，在仓库根目录运行以下两条命令。首次构建会下载锁定的依赖。原生命令行直接链接 [`formo_core`](rust/formo_core)，无需 Python、窗口或显卡。

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/wall.json --output wall.fm
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/check-wall.json --open wall.fm
```

请使用尚不存在的输出路径。更换文件名时，两条命令中的 `wall.fm` 要一致。

1. [创建墙体](examples/model/wall.json)用毫米指定尺寸，在一次事务里生成长 4,000、厚 200、高 3,000 的墙体，赋予砖红色材质并检查几何。它是普通实体组，尚未添加 IFC 分类。
2. [重新检查](examples/model/check-wall.json)按名称和材质找到墙体，量测并选出顶面。检查回复中的 `ok` 是否为 `true`，以及 `volume_m3` 是否接近 **2.4 立方米**。

下表中的 `formo` 是源码构建的命令行程序。在 Windows 独立包根目录运行时，请将 `formo` 换成 `.\tools\formo-cli.exe`，例如 `.\tools\formo-cli.exe schema`。

| 命令 | 用途 |
|---|---|
| `formo schema` | 查看内置操作和参数。用 `--plugin 路径.wasm` 加载模块后可查看其命令 |
| `formo stdio` | 在同一文档中连续发送请求。编辑时传入读取到的版本，成功的一批修改可一次撤销 |
| `formo mcp` | 启动默认只读的无界面会话。[`formo mcp --workbench`](docs/formo-api.md#连接正在编辑的文档)可连接服务模式中的授权文档，建模与保存分别授权。独立桌面暂不支持外部进程附着 |

命令行的 `--open` 读取[受支持的 FM 文件](docs/formo-api.md#用原生-rust-打开工作台文件)，包括[可验证的尺寸标注](docs/formo-api.md#保留尺寸端点)。上面的命令不会写回原文件。

## 启动工作台

### Windows 独立桌面预览版

1. 打开 [FORMO 0.1.1 Alpha 预发布页](https://github.com/LeoSasion/formo/releases/tag/formo-0.1.1-alpha)，下载 Windows x64 程序 ZIP 和同名的 `-SHA256SUMS.txt`。程序未签名。用 PowerShell 的 `Get-FileHash -Algorithm SHA256` 核对程序包对应的一行。
2. 完整解压到新文件夹，双击根目录的 `FORMO.exe`。独立桌面直接使用 Rust 内核，无需 Python 或文档服务。旧包里的 `formo.exe` 是命令行程序，Windows 默认不区分文件名大小写，请勿覆盖解压。
3. 请用工程副本试做。先看[发行范围和已知限制](docs/standalone-release.txt)，再按[快速入门](docs/standalone-quickstart.txt)操作。

打开随包的 `examples/standalone-building.fm`，在结构树搜索“柱 2”，将它独立并改高至 3600 mm。确认其余两根柱仍为 3200 mm，试用撤销、重做，再另存、关闭、重开并继续编辑。也可以[从空白工程搭建四墙样板](docs/rust-standalone.md#启动并复测)。

从源码启动时，在仓库根目录运行以下命令。[构建与打包](CONTRIBUTING.md#独立桌面构建)需要 Rust 工具链。

```powershell
cargo run --release --locked --manifest-path rust/formo_workbench/Cargo.toml --features standalone --bin formo_workbench
```

预览版支持可无损往返的无附件 FM 子集，文件上限为 64 MiB。请保留原件。已在开发机隔离环境验证实际窗口，未安装 Python 的全新系统仍待[独立验收](docs/rust-standalone.md#全新系统验收)。

### 服务模式桌面与 Web

Web 客户端以及需要处理贴图、附件或已保存场景的桌面工作流仍使用本地文档服务。先按[文档服务环境](CONTRIBUTING.md#文档服务环境)安装依赖并编译扩展。

在仓库根目录打开两个 PowerShell 终端。先在第一个终端启动服务，并保持运行。

```powershell
./.venv/Scripts/python.exe scripts/formo_workbench.py --port 8765
```

在第二个终端构建服务模式桌面，使用脚本返回的路径启动。这样也适用于自定义的 Cargo 输出目录。

```powershell
$desktop = ./scripts/build_formo_workbench.ps1 -Target Desktop -Release
& $desktop.Path
```

Web 构建、自定义端口、图形后端诊断和桌面专用功能见[工作台指南](rust/formo_workbench/README.md)。

## Rust 插件

新插件统一用 Rust 编写。宿主加载明确指定的 WebAssembly 模块。插件可以读取授权范围内的数据、运行自定义算法和提交编辑请求。宿主检查权限与文档版本，并通过[统一建模接口](docs/formo-api.md)提交事务。

| 示例 | 可以学到什么 |
|---|---|
| [墙体命令](rust/plugins/wall/src/lib.rs) | 将有类型的参数转成一批建模操作 |
| [几何检查](rust/plugins/solids/src/lib.rs) | 读取拓扑，计算并返回诊断报告 |
| [交互墙体](rust/plugins/wall_tool/src/lib.rs) | 在桌面采集指针位置和精确尺寸，通过 CLI 和 MCP 传参执行同一命令 |
| [楼层](rust/plugins/levels/src/lib.rs) | 放置共享组件，在项目中保存插件数据 |

从[编译并预览插件](CONTRIBUTING.md#开发-rust-插件)开始。更完整的例子见[公开 SDK](docs/formo-plugin-api.md)。

## Qt 客户端

下列功能属于原有 Qt 桌面客户端。工作台和无界面命令行的支持范围分别见各自文档。

![Qt 客户端中的建筑模型](qa/formo/formo-modeling.png)

- **绘制与编辑**支持线、弧、圆、旋转矩形、捕捉、辅助线、精确尺寸、推拉、偏移、路径扫掠、圆角、剖切与实体操作。
- **组织模型**可使用组、共享组件、[图层](docs/layers.md)、[项目标签和场景](docs/project-tabs.md)、材质、贴图、尺寸和引线文字。
- **查看与出图**支持标准视图、漫游、[三维鼠标](docs/spacemouse.md)、阴影、显示样式、[按比例排版](docs/composer-plan.md)、矢量 PDF 和 DXF。
- **文件交换**可打开 `.fm` 和旧版 `.igz`，通过 [OpenSKP](https://github.com/iamahsanmehmood/openskp) 导入 SketchUp 文件，导入 OBJ、STL 和 COLLADA，导出 OBJ、STL、COLLADA 和 glTF/GLB。
- **场地与工程量**支持地理定位、地形、测量点、纵断面、BIM 分类和 [IFC 导出](docs/ifc-export.md)。
- **检查与自动化**包括[模型信息、实体检查与 Blender 渲染](docs/plugins.md)，以及 [Qt 的 AI 面板与本地桥](docs/ai-bridge.md)。

[图纸示例](docs/images/laminas.jpeg) · [启动 Qt 客户端](CONTRIBUTING.md#文档服务环境)

## 项目资料

[项目架构](docs/architecture.md) · [项目路线图](ROADMAP.md) · [开源技术复用目录](docs/rust-open-source-reuse.md) · [迁移进展](docs/workbench-rust-migration-progress.md) · [性能实测](benchmarks/results/reuse/README.md) · [行为准则](CODE_OF_CONDUCT.md)

方墨是独立项目，采用 [GPL-3.0-or-later](LICENSE) 许可证。依赖与归属见[第三方声明](rust/THIRD_PARTY.txt)。
