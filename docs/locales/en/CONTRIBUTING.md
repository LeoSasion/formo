# Contributing to FORMO · 方墨

[简体中文](../../../CONTRIBUTING.md) · [Project overview](README.md) · [Code of conduct](CODE_OF_CONDUCT.md)

Start with the smallest example that reproduces the behavior you want to change. For a [modeling bug](../../../.github/ISSUE_TEMPLATE/bug_report.md), include the starting geometry, units, selection, steps, expected and actual results, and what happens after undo and redo. A short recipe or an anonymized `.fm` helps others repeat the check. For a [feature request](../../../.github/ISSUE_TEMPLATE/feature_request.md), describe the task you want to complete. Report security issues privately through the [security policy](../../../.github/SECURITY.md).

## Choose a starting point

| Change | Source | Check |
|---|---|---|
| New command, analyzer or tool | [Public SDK](../../../rust/formo_plugin_api/src/lib.rs), [examples](../../../rust/plugins) | [Plugin walkthrough](#writing-a-plugin) |
| Geometry, topology, transactions | [Kernel](../../../rust/formo_core/src/model), [behavior contracts](../../../rust/RULES.md) | [Kernel tests](../../../rust/formo_core/tests) |
| Command schema, references, errors | [Model API](../../../rust/formo_api/src/lib.rs), [discovery](../../../rust/formo_api/src/discovery.rs) | [Modeling recipes](../../../examples/model) |
| Plugin registration, limits, access checks | [Host](../../../rust/formo_plugin_host/src), [tool replay](../../../rust/formo_plugin_host/tests/tool_replay.rs) | Check a denied operation as well as a successful one |
| CLI or MCP | [Native host](../../../rust/formo_cli/src) | Compare the result with the same operation in the workbench |
| Standalone Rust desktop | [Startup](../../../rust/formo_workbench/src/main.rs), [native documents](../../../rust/formo_workbench/src/native.rs) | [Build](#standalone-desktop-build) and [sample acceptance](rust-standalone.md) |
| Service mode or Web | [Workbench](../../../rust/formo_workbench/README.md), [document service](../../../scripts/formo_workbench.py) | [Interactive testing](../../../AGENTS.md#interactive-testing) |
| Localization | [Catalogs](../../../i18n), [translation checks](../../../tests/test_translation_files.py) | Keep placeholders, whitespace and markup intact |

Run the commands below from the checkout root. Native builds need stable Rust, Cargo, Git and a platform linker. The standalone desktop, CLI and Rust SDK build independently of the Python document service.

## Standalone desktop build

Use PowerShell 7.2 or later on Windows to build the desktop and companion CLI. Launch the executable at the path returned by the script. Selecting `-Target Desktop` skips the Web font processing step that uses Python.

```powershell
$desktop = ./scripts/build_formo_workbench.ps1 -Target Desktop -Release -Standalone
& $desktop.Path
```

The script stages the desktop at `standalone/FORMO.exe` and its CLI at `standalone/tools/formo-cli.exe`. This build opens a native document by default. A regular desktop build also accepts `--standalone` to enter the same mode. The standalone window and headless processes own separate documents. External `--workbench` connections require service mode.

The [local Windows x64 packager](../../../scripts/package_formo_standalone.ps1) requires an `x86_64-pc-windows-gnu` host toolchain and matching MinGW linker tools. Run `./scripts/package_formo_standalone.ps1` to create `dist/FORMO-Rust-<short-commit>.zip`. Choose a fresh `-Label` if the output exists. To include seven optional examples, install the `wasm32-unknown-unknown` target and add `-WithPlugins`. Plugins are off by default. See the [activation instructions](../../standalone-plugins.txt).

For a release candidate, follow [candidate verification](rust-standalone.md#verify-a-standalone-candidate) to build from a clean commit with `-Candidate` and check both source and binary ZIP digests. Obtain separate approval for the version, channels and artifacts before distribution.

Follow the [single-client rule](../../../AGENTS.md#interactive-testing) and close the previous test window before repeating the [sample workflow](rust-standalone.md) from the extracted package. Record the commit, package checksum, active graphics backend and adapter. Distinguish isolated runs on a development PC from acceptance on a machine without Python. The Python integration tests below use the development environment.

## Writing a plugin

Rust is the plugin language. Start with one of the public SDK examples. The host loads selected WebAssembly modules and owns the document session.

- Implement [`Command`](../../../rust/formo_plugin_api/src/lib.rs) to turn typed input into modeling steps. See [wall](../../../rust/plugins/wall/src/lib.rs).
- Implement [`Extension`](../../../rust/formo_plugin_api/src/extension.rs) when the algorithm needs model data. Request a scoped snapshot, calculate in Rust and return a report or an edit batch. See [solids](../../../rust/plugins/solids/src/lib.rs).
- Implement [`Tool`](../../../rust/formo_plugin_api/src/tool.rs) alongside a command for desktop interaction. Keep pointer state and preview geometry temporary. Submit the same arguments that CLI or MCP can pass directly. See [wall tool](../../../rust/plugins/wall_tool/src/lib.rs).

### Locate the compiled plugins

Run from the repository root. Let Cargo resolve its output directory once. This honors `.cargo/config.toml` and `CARGO_TARGET_DIR`. Keep this terminal open for the examples and tests below.

PowerShell 7

```powershell
$cargoTarget = (cargo metadata --locked --no-deps --format-version 1 --manifest-path rust/Cargo.toml | ConvertFrom-Json).target_directory
$wasmDir = Join-Path $cargoTarget 'wasm32-unknown-unknown/release'
```

POSIX shell with `jq`. Without `jq`, read `target_directory` from the same metadata and append `/wasm32-unknown-unknown/release`.

```sh
cargoTarget=$(cargo metadata --locked --no-deps --format-version 1 --manifest-path rust/Cargo.toml | jq -er '.target_directory')
wasmDir="$cargoTarget/wasm32-unknown-unknown/release"
```

### Build and preview a wall

```sh
rustup target add wasm32-unknown-unknown
cargo build --locked --manifest-path rust/Cargo.toml --release --target wasm32-unknown-unknown -p formo_wall_tool -p formo_solids -p formo_survey
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/tool-wall.json --plugin "$wasmDir/formo_wall_tool.wasm" --command formo.tools.wall
```

The [input](../../../examples/model/tool-wall.json) requests a preview of a 3,750 mm wall. Expect a successful reply without a saved model. To compare pointer input with these arguments, follow the [desktop tool example](../../formo-plugin-api.md#交互式墙体工具).

### Read an existing mesh

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/inspect-topology.json --open examples/model/assembly.fm --plugin "$wasmDir/formo_solids.wasm" --command formo.solid.inspect
```

Inspect `plugin.data` and `plugin.source_revision`. Geometry indices belong to the returned snapshot. Retain the instance path when referring to a nested member. A different revision needs a fresh read.

The plugin ABI and the modeling protocol have independent versions. The host requires ABI v3 and model protocol v1. Rebuild older plugins with the current Rust SDK. The exported functions are `formo_input_v3` and `formo_call_v3`. Instance axes can include nonuniform scale, so use `Placement::local_point` to convert world points. Use `Changes::top_level_delta()` to count top-level objects when grouping whole objects and selected geometry together.

Declare the execution kind, available entry points and permissions. Use the [SDK contract](../../formo-plugin-api.md#协议版本与执行类型) for registration, permitted entry points, resource budgets and failure handling. The [model API](../../formo-api.md) documents units, batch references, previews and version conflicts. Keep credentials and session configuration out of examples, logs and commits.

## Document service

The service-backed desktop, Web client and related integration tests need Python and the compiled `formo_core` extension. Skip this section for a standalone desktop build or run. Use Python 3.12 as in [CI](../../../.github/workflows/ci.yml). Create a virtual environment if needed, then activate it in your shell.

**Windows PowerShell**

```powershell
py -3.12 -m venv .venv
./.venv/Scripts/Activate.ps1
```

**Linux or macOS**

```sh
python3.12 -m venv .venv
. .venv/bin/activate
```

**In the activated environment**

```sh
python -m pip install -r requirements.txt maturin
maturin develop --release -m rust/formo_core/Cargo.toml
python -c "import formo_core; print(formo_core.__file__)"
```

Rebuild the extension after changing its Rust sources. Follow the [service mode and Web instructions](README.md#service-mode-and-web). For a separate check of [Qt features](README.md#qt-features), start the original client with `python main.py`.

## Tests and CI

Choose the checks that exercise the change. The kernel, workbench and SDK workspace use separate Cargo manifests. A workspace test alone leaves out both the kernel's own tests and the workbench.

```sh
cargo test --locked --manifest-path rust/formo_core/Cargo.toml --no-default-features -- --test-threads=1
cargo test --locked --manifest-path rust/Cargo.toml --workspace -- --test-threads=1
cargo test --locked --manifest-path rust/formo_workbench/Cargo.toml -- --test-threads=1
cargo test --locked --manifest-path rust/formo_workbench/Cargo.toml --features standalone -- --test-threads=1
```

The full [tool replay suite](../../../rust/formo_plugin_host/tests/tool_replay.rs) exercises the wall tool and the survey grid provider together. Build the WASM modules above, then use the commands for your shell. Reuse [the resolved plugin path](#locate-the-compiled-plugins).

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

Replay covers input, picking and snapping providers, permissions and cancellation. Check the real desktop event path separately for interaction changes.

For host integration use the activated environment. Run a focused test first. The batch runner isolates windows and limits memory growth during larger sweeps.

```sh
python -m pytest -q tests/test_formo_model_api.py
python scripts/pytest_batches.py -m "not slow" tests
```

On headless Linux, install Xvfb, xauth and Mesa, then add `--xvfb` before `tests` in the batch command. This runs OpenGL cases in software. Install the CI test dependency `ifcopenshell==0.8.5` to run the independent IFC checks. Those checks skip when it is missing.

[CI](../../../.github/workflows/ci.yml) lists additional test dependencies and the environment variables for the full CLI and WASM integration run. Report skipped tests and unavailable backends. For a graphics check record the adapter and backend that actually rendered the frame. Run one FORMO test client at a time.

## Documentation

Chinese is the primary language for the project guides. English editions live in this directory. When a bilingual page changes, verify both language links, examples, image paths and section anchors. Run commands from the checkout root and resolve Markdown links relative to their page.

## Review checklist

- Check [existing implementations](../../../rust/formo_core/src) and the [reuse catalog](../../rust-open-source-reuse.md) before adding a calculation. Record the reasons for a new dependency and update its notices.
- Keep one production implementation per modeling operation. Reuse the same versioned command and transaction across entry points. Verify preview, cancellation, rejection of stale edits, rollback and a single undo/redo step.
- For geometry changes, include the cases that can change the result, such as open faces, holes, loose edges, shared instances, materials and a save/reopen cycle. Add a regression test for a bug fix.
- Use the [current performance rules](../../../AGENTS.md#performance-optimization) and retain the individual measurements. Keep correctness checks independent of optimization decisions.
- At each major milestone, follow the [stage review rules](../../../AGENTS.md#stage-reviews), trace the production entry points and record reproductions and regression results. Audit the integrated application before retiring the Python runtime.
- Keep changes focused. Use English for code comments, commit messages and [pull requests](../../../.github/PULL_REQUEST_TEMPLATE.md). Describe the user-visible effect, the examples you ran and any remaining limits. Include screenshots for visual changes when useful.

Contributions use the project's [GPL-3.0-or-later license](../../../LICENSE).
