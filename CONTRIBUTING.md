# 参与 FORMO · 方墨开发

[English](docs/locales/en/CONTRIBUTING.md) · [项目首页](README.md) · [社区行为准则](CODE_OF_CONDUCT.md) · [开发规则](AGENTS.md)

先找一个能重现目标行为的小例子。提交[建模问题](.github/ISSUE_TEMPLATE/bug_report.md)时，请写清起始几何、单位、选中对象、操作步骤、预期结果和实际结果，并说明撤销与重做后的状态。可附最小配方或去掉敏感信息的 `.fm` 文件。提出[功能建议](.github/ISSUE_TEMPLATE/feature_request.md)时，说明希望完成的操作。安全问题请按[安全政策](.github/SECURITY.md)私下报告。

以下命令均在仓库根目录运行。原生开发需要稳定版 Rust、Cargo、Git 和平台链接器。独立桌面、命令行和插件 SDK 都可以脱离 Python 文档服务构建。

## 从哪里开始

| 开发任务 | 代码入口 | 相关验证 |
|---|---|---|
| 插件命令、分析器或交互工具 | [公开 SDK](rust/formo_plugin_api/src/lib.rs) 和 [Rust 示例](rust/plugins) | [构建和预览](#开发-rust-插件) |
| 几何、拓扑、模型事务 | [内核](rust/formo_core/src/model) 和 [行为契约](rust/RULES.md) | [内核测试](rust/formo_core/tests) |
| 命令模式、对象引用和错误 | [建模接口](rust/formo_api/src/lib.rs) 和 [查询定义](rust/formo_api/src/discovery.rs) | [建模配方](examples/model) |
| 模块注册、权限和资源限制 | [插件宿主](rust/formo_plugin_host/src) | [工具事件重放](rust/formo_plugin_host/tests/tool_replay.rs)，包含授权和拒绝路径 |
| CLI 或 MCP | [原生宿主](rust/formo_cli/src) | 用相同参数与工作台对照 |
| 独立 Rust 桌面 | [启动入口](rust/formo_workbench/src/main.rs) 和 [原生文档](rust/formo_workbench/src/native.rs) | [独立桌面构建](#独立桌面构建)与[样板验收](docs/rust-standalone.md#代表工程与验收) |
| 服务模式桌面或 Web | [工作台](rust/formo_workbench/README.md) 和 [文档服务](scripts/formo_workbench.py) | [交互测试规则](AGENTS.md#interactive-testing) |
| 界面文本 | [语言资源](i18n) | [翻译检查](tests/test_translation_files.py)，保留占位符、空白和标记 |

## 独立桌面构建

在 Windows 上使用 PowerShell 7.2 或更新版本构建桌面和配套 CLI，使用脚本返回的实际路径启动窗口。指定 `-Target Desktop` 可跳过 Web 的 Python 字体处理步骤。

```powershell
$desktop = ./scripts/build_formo_workbench.ps1 -Target Desktop -Release -Standalone
& $desktop.Path
```

脚本将桌面入口放在 `standalone/FORMO.exe`，配套命令行放在 `standalone/tools/formo-cli.exe`。独立构建默认打开原生文档。常规桌面构建也可加 `--standalone` 进入同一路径。独立窗口与无界面进程各自持有文档，外部 `--workbench` 连接仅适用于服务模式。

[Windows x64 本地打包脚本](scripts/package_formo_standalone.ps1)要求 `x86_64-pc-windows-gnu` 主机工具链和对应的 MinGW 链接工具。运行 `./scripts/package_formo_standalone.ps1` 生成 `dist/FORMO-Rust-<提交短号>.zip`。已有同名产物时用新的 `-Label`。附带七个示例插件需安装 `wasm32-unknown-unknown` 目标并加 `-WithPlugins`，插件默认关闭，见[启用说明](docs/standalone-plugins.txt)。

制作候选包时，从干净提交按[独立候选包复核](docs/rust-standalone.md#独立候选包复核)执行 `-Candidate` 构建，核对源码和二进制 ZIP 的摘要。对外发布需另行确认版本、渠道和产物。

按[单客户端规则](AGENTS.md#interactive-testing)关闭上一次测试窗口后，再从解压目录按[代表工程](docs/rust-standalone.md#代表工程与验收)复测。记录提交、包校验值、实际图形后端和适配器。区分开发机隔离测试和无 Python 系统验收。下文的 Python 集成测试在开发环境中运行。

## 开发 Rust 插件

新插件用 Rust 编写，宿主负责加载选定的 WebAssembly 模块并管理文档会话。先根据需求选接口。

- [`Command`](rust/formo_plugin_api/src/lib.rs) 把输入参数转成一批操作，见[墙体命令](rust/plugins/wall/src/lib.rs)。
- [`Extension`](rust/formo_plugin_api/src/extension.rs) 请求指定范围的模型快照，运行 Rust 算法，返回报告或一批修改，见[实体检查](rust/plugins/solids/src/lib.rs)。
- [`Tool`](rust/formo_plugin_api/src/tool.rs) 在桌面收集交互输入，暂存指针状态和预览图形。确认后交给同一个命令执行，CLI 与 MCP 则可直接传参，见[墙体工具](rust/plugins/wall_tool/src/lib.rs)。

### 定位插件输出目录

在仓库根目录运行。让 Cargo 解析一次实际输出目录，自动沿用项目的 `.cargo/config.toml` 或 `CARGO_TARGET_DIR`。后面的示例与测试都使用这个终端。

PowerShell 7

```powershell
$cargoTarget = (cargo metadata --locked --no-deps --format-version 1 --manifest-path rust/Cargo.toml | ConvertFrom-Json).target_directory
$wasmDir = Join-Path $cargoTarget 'wasm32-unknown-unknown/release'
```

POSIX shell 可用 `jq` 提取路径。没有 `jq` 时，读取同一命令输出中的 `target_directory`，在末尾接上 `/wasm32-unknown-unknown/release`。

```sh
cargoTarget=$(cargo metadata --locked --no-deps --format-version 1 --manifest-path rust/Cargo.toml | jq -er '.target_directory')
wasmDir="$cargoTarget/wasm32-unknown-unknown/release"
```

### 编译并预览墙体

```sh
rustup target add wasm32-unknown-unknown
cargo build --locked --manifest-path rust/Cargo.toml --release --target wasm32-unknown-unknown -p formo_wall_tool -p formo_solids -p formo_survey
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/tool-wall.json --plugin "$wasmDir/formo_wall_tool.wasm" --command formo.tools.wall
```

[示例输入](examples/model/tool-wall.json)请求预览一面长 3,750 mm 的墙。命令成功后应返回结果，不会保存文件。对照鼠标操作见[桌面交互示例](docs/formo-plugin-api.md#交互式墙体工具)。

### 读取已有网格

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/inspect-topology.json --open examples/model/assembly.fm --plugin "$wasmDir/formo_solids.wasm" --command formo.solid.inspect
```

查看返回的 `plugin.data` 与 `plugin.source_revision`。网格下标只在当前快照中有效。引用嵌套成员时应保留实例路径，版本变化后需重新读取。

插件 ABI 与建模协议独立版本化。当前宿主要求 ABI v3 和模型协议 v1。请用当前 Rust SDK 重编译旧版插件。导出函数为 `formo_input_v3` 和 `formo_call_v3`。实例坐标轴可能包含缩放，请用 `Placement::local_point` 转换世界点。混合编组请用 `Changes::top_level_delta()` 统计顶层净变化。

命令需显式声明执行类型、入口和权限。注册、预算及错误处理见[插件契约](docs/formo-plugin-api.md#协议版本与执行类型)。单位、批内引用、预览、版本冲突见[建模接口](docs/formo-api.md)。示例、日志和提交中不要包含凭据或会话配置。

## 文档服务环境

服务模式桌面、Web 和相关集成测试需要 Python 和已编译的 `formo_core` 扩展。仅构建或运行独立桌面可跳过本节。建议使用与 [CI](.github/workflows/ci.yml) 一致的 Python 3.12。已有虚拟环境可直接激活，否则按系统创建。

**Windows PowerShell**

```powershell
py -3.12 -m venv .venv
./.venv/Scripts/Activate.ps1
```

**Linux 或 macOS**

```sh
python3.12 -m venv .venv
. .venv/bin/activate
```

**在已激活的环境中安装并验证**

```sh
python -m pip install -r requirements.txt maturin
maturin develop --release -m rust/formo_core/Cargo.toml
python -c "import formo_core; print(formo_core.__file__)"
```

修改扩展的 Rust 源码后需要重新构建。接下来可以[启动服务模式桌面或 Web](README.md#服务模式桌面与-web)。单独核对 [Qt 功能](README.md#qt-客户端)时，使用 `python main.py`。

## 测试与持续集成

按改动范围选择测试。内核、SDK 工作区和工作台分别使用各自的 Cargo 清单，工作区测试不会运行内核与工作台自身的测试集。

```sh
cargo test --locked --manifest-path rust/formo_core/Cargo.toml --no-default-features -- --test-threads=1
cargo test --locked --manifest-path rust/Cargo.toml --workspace -- --test-threads=1
cargo test --locked --manifest-path rust/formo_workbench/Cargo.toml -- --test-threads=1
cargo test --locked --manifest-path rust/formo_workbench/Cargo.toml --features standalone -- --test-threads=1
```

完整的[工具回放](rust/formo_plugin_host/tests/tool_replay.rs)同时测试墙体工具和测量网格提供器。先完成上面的 WASM 构建，再按系统选择一组命令。沿用[插件输出目录](#定位插件输出目录)中的变量。

**Windows PowerShell**

```powershell
$env:FORMO_WALL_TOOL_WASM = (Resolve-Path -LiteralPath "$wasmDir/formo_wall_tool.wasm").Path
$env:FORMO_SURVEY_WASM = (Resolve-Path -LiteralPath "$wasmDir/formo_survey.wasm").Path
cargo test --locked --manifest-path rust/Cargo.toml -p formo_plugin_host --test tool_replay -- --ignored --skip tool_latency --test-threads=1
```

**POSIX shell**

```sh
export FORMO_WALL_TOOL_WASM="$wasmDir/formo_wall_tool.wasm"
export FORMO_SURVEY_WASM="$wasmDir/formo_survey.wasm"
cargo test --locked --manifest-path rust/Cargo.toml -p formo_plugin_host --test tool_replay -- --ignored --skip tool_latency --test-threads=1
```

回放覆盖输入、拾取与捕捉提供器、授权和取消。涉及交互的改动还需在桌面验证真实事件路径。

宿主集成测试在已激活的虚拟环境中运行。可以先检查相关文件，再用分批脚本隔离窗口、控制内存占用。

```sh
python -m pytest -q tests/test_formo_model_api.py
python scripts/pytest_batches.py -m "not slow" tests
```

Linux 无显示设备时，安装 Xvfb、xauth 和 Mesa 后，在批量测试命令的 `tests` 前添加 `--xvfb`。该模式对 OpenGL 用例使用软件渲染。要运行独立 IFC 校验，按 CI 安装测试依赖 `ifcopenshell==0.8.5`，否则相关用例会跳过。

完整 CLI 和 WASM 集成所需的额外依赖及环境变量见 [CI 配置](.github/workflows/ci.yml)。报告跳过项和不可用的后端。图形测试记录实际渲染的后端和适配器。同一时间只运行一个 FORMO 测试客户端。

## 维护中英文文档

项目入口和双语手册以中文为主，英文集中在 [`docs/locales/en/`](docs/locales/en/README.md)。更新双语页面时同步检查相互链接、示例命令、图片路径和标题锚点。命令从仓库根目录执行，文档链接从各自页面的目录解析。

## 提交前核对

- 新增计算前查阅[内核现有实现](rust/formo_core/src)与[复用目录](docs/rust-open-source-reuse.md)，记录新依赖的选用原因，更新第三方声明。
- 每项正式建模操作保留一套实现，各入口共用命令和事务。核对预览、取消、过期版本拒绝、失败回滚与单步撤销重做。
- 几何改动要覆盖相关的开放面、孔洞、孤边、共享实例、材质和文件往返。修复问题时补充回归用例。
- 按[现行性能规则](AGENTS.md#performance-optimization)保留每个样本。正确性验收独立于优化停止条件。
- 大阶段结束后按[阶段审查规则](AGENTS.md#stage-reviews)追踪真实入口，记录复现与回归结论。退出 Python 运行时前完成集成审计。
- 保持改动集中，代码注释、提交和[合并请求说明](.github/PULL_REQUEST_TEMPLATE.md)使用英文。交代用户可见效果、已运行的检查和已知限制。界面变更可附截图。

贡献采用项目的 [GPL-3.0-or-later 许可证](LICENSE)。
