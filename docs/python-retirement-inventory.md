# Python 退役前的文件清单

[English](locales/en/python-retirement-inventory.md) · [退役审计与验收场景](legacy-retirement-review.md)

**当前没有获准删除的文件。** 本清单以 `e717d0e4` 为基线，覆盖 Git 跟踪的 1,891 个 `.py` 文件。表中目录递归统计，仅用于界定核查范围。不能据此整目录移除代码、数据或测试。

## 先交用户确认的候选

- **待确认一项**　`analysis/__init__.py` 只有包说明与许可头。未发现仓库内直接导入该顶层包的 Python 代码，Flatpak 清单也排除了该目录。移除会令外部 `import analysis` 可能失败。先确认不需要保留这一路径，再单独批准该文件。它与 `rust/formo_core/src/model/analysis` 下的原生分析逻辑无关。
- **先保留两项**　`materials/__init__.py`、`styles/__init__.py` 也只有说明，但 `packaging/flatpak/com.formo.FORMO.yml` 将两个包列为复制输入。须先更改对应打包步骤、核对外部扩展导入并试装。不要连带移除材质、预设或样式资源。

静态搜索无法证明用户扩展和动态加载器没有依赖。其余各批须在对应验收通过后按当时的提交重新列出具体路径、调用方和替代入口，分别请求确认。

## 全部 Python 源文件

| 范围 | 文件数 | 保留依据与放行条件 |
| --- | ---: | --- |
| 上述三个包标记 | 3 | 按各自依赖单独决定。 |
| `main.py`、`core/`、`views/`、`tools/` | 259 | 分别为 1、115、105、38。Qt 打开、图纸、历史、恢复、组件和工具共享这些入口。须在原生窗口验证脏文档切换、取消、失败回滚、恢复与重开后的续改。 |
| `formats/`、`georef/` | 44 | 分别为 30、14。保留 IGZ、旧项目、交换格式和测绘入口。须以原件副本验证两侧材质、孔环、游离边、纹理和侧车文件。拒绝不支持的数据可防止丢失，依赖这些数据的项目仍需旧入口。 |
| `plugins/`、`resources/blender/render_scene.py` | 8 | 七个包内文件和一个 Blender 脚本。旧扩展加载、控制台、AI 桥、模型信息、实体检查与外部渲染仍有调用者。分别验证 Rust 插件授权、跨项目失效、单次撤销及真实后端。 |
| `scripts/formo_workbench.py` 和 `scripts/workbench_*.py` 中除 `workbench_web_fonts.py` 外的文件 | 36 | 文档服务及 35 个模块。核对 Web 和服务模式的图纸、导入、导出、测绘及扩展，保留 `tests/test_formo_workbench.py` 的服务启动检查。 |
| `scripts/formo_mcp.py` | 1 | 旧 stdio 客户端连接 Qt 桥、无窗口宿主和工作台服务，`formo.spec` 也会打包。分别验收 `formo mcp` 与 `formo mcp --workbench` 的文档绑定、授权、保存和重连，迁移旧客户端配置。 |
| `scripts/` 其余脚本 | 24 | 含字体、声明、测试分批、图标生成、基准和平台检查。逐个替换构建与测试调用方，保留仍可独立运行的开发工具。 |
| `examples/`、`docs/examples/resource_api_demo.py` | 7 | 六个示例和一个文档演示。先迁移用户文档、扩展示例与可复现输入。`formo.spec` 扫描 `examples/extensions/` 的导入。 |
| `tests/` | 1,344 | 保留现有回归，包括 CI 专门执行的 93 个跨入口文件。等效 Rust 用例必须验证失败路径、原件、引用和历史，再逐文件对照。 |
| `benchmarks/` | 165 | 保留复现脚本与原始样本。包括 `reuse/` 123、`workbench/` 36、`sculta/` 4 和两个根目录脚本。 |

## Rust 绑定与依赖

- **旧宿主**　`core/_native.py` 加载编译的 `formo_core`。`rust/formo_core/Cargo.toml` 默认启用 `python`，涉及 PyO3、NumPy、pythonize、Rayon 和 serde_json 的 raw_value。`src/lib.rs` 按特性包含 `src/python.rs`，后者声明 69 个模块。`src/model/mod.rs` 另行控制 `src/model/bridge.rs`。内核 63 个 Rust 源文件直接提及 PyO3，18 个文件含 Python 特性条件，集合有交集。先拆分共享计算和绑定，保留无 Python 的模型、测试和第三方声明。
- **原生路径**　`rust/Cargo.toml` 和 `rust/formo_workbench/Cargo.toml` 禁用了内核默认特性。基线的 `rust/formo_workbench/src/about.rs` 编译时读取 `core/branding.py`、`core/version.py`，基准准备和 `tests/test_workbench_trace.py` 也需要两文件。本轮独立版已去掉这两处编译输入，非独立版仍读取 `core/version.py`。编译时取文本与加载解释器应分别核查。保留 `rust/formo_workbench/src/python_console.rs`，它还管理原生插件、事件和编辑路径。
- **独立基准**　`benchmarks/sculta/native/` 的 Cargo 清单、锁文件和 `src/lib.rs`、`src/manifold.rs` 使用 PyO3 与 NumPy 生成测量用的 `sculta_probe`。只有完成替代测量与可复现性核对后再讨论退役。
- **环境与打包**　`requirements.txt` 包含 PySide6、NumPy、openskp、ezdxf、manifold3d、平台依赖和 pytest。`requirements-delivery.txt` 为可选的 IFC/PDF 校验提供 ifcopenshell 和 pypdf。保留 `scripts/build_native.sh`、`scripts/install_desktop.sh`、`scripts/release_check.sh`、`formo.spec`、`packaging/` 的 AppImage、macOS 和 Flatpak 入口，以及 `.github/workflows/` 中的 CI 与旧构建任务。maturin 构建扩展，PyInstaller 冻结旧应用。先验证各平台替代产物。
- **仍有开发用途**　`scripts/build_formo_workbench.ps1` 的 Web 路径调用 `scripts/workbench_web_fonts.py`，CI 校验字体。`scripts/rust_notices.py` 用于生成声明，`scripts/package_formo_standalone.ps1` 检查依赖与声明。保留 `pytest.ini` 和 `scripts/pytest_batches.py`，直至替代回归进入 CI。

## 复核范围

在仓库根目录按基线输出精确路径。最后一条只列出直接提及 PyO3 的 Rust 源文件。每批变更前还须检查新提交、动态导入和打包清单。

```powershell
git ls-tree -r --name-only e717d0e4 | Select-String '\.py$'
git grep -l 'feature = "python"' e717d0e4 -- 'rust/formo_core/src/*.rs'
git grep -il pyo3 e717d0e4 -- 'rust/formo_core/src/*.rs' 'benchmarks/sculta/native/src/*.rs'
```
