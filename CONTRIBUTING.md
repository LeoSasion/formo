# 参与 FORMO · 方墨开发

[English](docs/locales/en/CONTRIBUTING.md) · [项目首页](README.md) · [社区行为准则](CODE_OF_CONDUCT.md) · [开发规则](AGENTS.md)

先找一个能重现目标行为的小例子。如果要报告建模问题，请写清起始几何、单位、选中对象、操作步骤、预期结果和实际结果，并说明撤销与重做后的状态。可附最小配方或去掉敏感信息的 `.fm` 文件。

以下命令均在仓库根目录运行。原生开发需要稳定版 Rust、Cargo、Git 和平台链接器。命令行和插件 SDK 可以独立于文档服务构建。

## 从哪里开始

| 开发任务 | 代码入口 | 相关验证 |
|---|---|---|
| 插件命令、分析器或交互工具 | [公开 SDK](rust/formo_plugin_api/src/lib.rs) 和 [Rust 示例](rust/plugins) | [构建和预览](#开发-rust-插件) |
| 几何、拓扑、模型事务 | [内核](rust/formo_core/src/model) 和 [行为契约](rust/RULES.md) | [内核测试](rust/formo_core/tests) |
| 命令模式、对象引用和错误 | [建模接口](rust/formo_api/src/lib.rs) 和 [查询定义](rust/formo_api/src/discovery.rs) | [建模配方](examples/model) |
| 模块注册、权限和资源限制 | [插件宿主](rust/formo_plugin_host/src) | [工具事件重放](rust/formo_plugin_host/tests/tool_replay.rs)，包含授权和拒绝路径 |
| CLI 或 MCP | [原生宿主](rust/formo_cli/src) | 用相同参数与工作台对照 |
| 桌面或 Web | [工作台](rust/formo_workbench/README.md) 和 [文档服务](scripts/formo_workbench.py) | [交互测试规则](AGENTS.md#interactive-testing) |
| 界面文本 | [语言资源](i18n) | [翻译检查](tests/test_translation_files.py)，保留占位符、空白和标记 |

## 开发 Rust 插件

新插件用 Rust 编写，宿主负责加载选定的 WebAssembly 模块并管理文档会话。先根据需求选接口。

- [`Command`](rust/formo_plugin_api/src/lib.rs) 把输入参数转成一批操作，见[墙体命令](rust/plugins/wall/src/lib.rs)。
- [`Extension`](rust/formo_plugin_api/src/extension.rs) 请求指定范围的模型快照，运行 Rust 算法，返回报告或一批修改，见[实体检查](rust/plugins/solids/src/lib.rs)。
- [`Tool`](rust/formo_plugin_api/src/tool.rs) 在桌面收集交互输入，暂存指针状态和预览图形。确认后交给同一个命令执行，CLI 与 MCP 则可直接传参，见[墙体工具](rust/plugins/wall_tool/src/lib.rs)。

### 编译并预览墙体

```sh
rustup target add wasm32-unknown-unknown
cargo build --locked --manifest-path rust/Cargo.toml --release --target wasm32-unknown-unknown -p formo_wall_tool -p formo_solids -p formo_survey
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/tool-wall.json --plugin rust/target/wasm32-unknown-unknown/release/formo_wall_tool.wasm --command formo.tools.wall
```

[示例输入](examples/model/tool-wall.json)请求预览一面长 3,750 mm 的墙。命令成功后应返回结果，不会保存文件。对照鼠标操作见[桌面交互示例](docs/formo-plugin-api.md#交互式墙体工具)。命令使用 Cargo 默认输出目录，设置过 `CARGO_TARGET_DIR` 时请相应调整模块路径。

### 读取已有网格

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/inspect-topology.json --open examples/model/assembly.fm --plugin rust/target/wasm32-unknown-unknown/release/formo_solids.wasm --command formo.solid.inspect
```

查看返回的 `plugin.data` 与 `plugin.source_revision`。网格下标只在当前快照中有效。引用嵌套成员时应保留实例路径，版本变化后需重新读取。

插件 ABI 与建模协议独立版本化。命令需显式声明执行类型、入口和权限。注册、预算及错误处理见[插件契约](docs/formo-plugin-api.md#协议版本与执行类型)。单位、批内引用、预览、版本冲突见[建模接口](docs/formo-api.md)。示例、日志和提交中不要包含凭据或会话配置。

## 文档服务环境

桌面与 Web 工作台的本地文档服务仍依赖 Python 和已编译的 `formo_core`。建议使用与 [CI](.github/workflows/ci.yml) 一致的 Python 3.12。已有虚拟环境可直接激活，否则按系统创建。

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

修改扩展的 Rust 源码后需要重新构建。接下来可以[启动桌面或 Web 工作台](README.md#启动工作台)。单独核对 [Qt 功能](README.md#qt-客户端)时，使用 `python main.py`。

## 测试与持续集成

按改动范围选择测试。内核、SDK 工作区和工作台分别使用各自的 Cargo 清单，工作区测试不会运行内核与工作台自身的测试集。

```sh
cargo test --locked --manifest-path rust/formo_core/Cargo.toml --no-default-features -- --test-threads=1
cargo test --locked --manifest-path rust/Cargo.toml --workspace -- --test-threads=1
cargo test --locked --manifest-path rust/formo_workbench/Cargo.toml -- --test-threads=1
```

完整的[工具回放](rust/formo_plugin_host/tests/tool_replay.rs)同时测试墙体工具和测量网格提供器。先完成上面的 WASM 构建，再按系统选择一组命令。若自定义了 `CARGO_TARGET_DIR`，请将两个模块路径都改到实际输出目录。

**Windows PowerShell**

```powershell
$env:FORMO_WALL_TOOL_WASM = (Resolve-Path ./rust/target/wasm32-unknown-unknown/release/formo_wall_tool.wasm).Path
$env:FORMO_SURVEY_WASM = (Resolve-Path ./rust/target/wasm32-unknown-unknown/release/formo_survey.wasm).Path
cargo test --locked --manifest-path rust/Cargo.toml -p formo_plugin_host --test tool_replay -- --ignored --skip tool_latency --test-threads=1
```

**POSIX shell**

```sh
export FORMO_WALL_TOOL_WASM="$PWD/rust/target/wasm32-unknown-unknown/release/formo_wall_tool.wasm"
export FORMO_SURVEY_WASM="$PWD/rust/target/wasm32-unknown-unknown/release/formo_survey.wasm"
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
- 保持改动集中，代码注释、提交和合并请求说明使用英文。交代用户可见效果、已运行的检查和已知限制。界面变更可附截图。

贡献采用项目的 [GPL-3.0-or-later 许可证](LICENSE)。
