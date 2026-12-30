# FORMO Rust workbench

[独立桌面启动与验收](../../docs/rust-standalone.md) · [服务模式与 Web](../../README.md#服务模式桌面与-web) · [English walkthrough](../../docs/locales/en/rust-standalone.md)

The Windows and Web clients share the egui interface and wgpu viewport.
The standalone Windows preview keeps a [native document](src/native.rs)
in the desktop process. The Web client and the desktop in service mode use
a local HTTP service with Python and the compiled `formo_core` extension.
The original Qt client has a [separate entry point](../../docs/locales/en/CONTRIBUTING.md#document-service).

## Run from the checkout on Windows

### Standalone desktop

From the repository root, use PowerShell 7.2 or later with Rust and a Windows linker. The script
returns the path to `standalone/FORMO.exe` with the CLI in `standalone/tools/formo-cli.exe`.

```powershell
$desktop = ./scripts/build_formo_workbench.ps1 -Target Desktop -Release -Standalone
& $desktop.Path
```

The desktop starts with a blank project. A regular desktop build also
accepts `--standalone`. Passing `--open project.fm` selects the native host
in either build. No Python process, PyO3 extension or local service is required.
For a [packaged preview](../../docs/locales/en/CONTRIBUTING.md#standalone-desktop-build),
extract the whole ZIP into a fresh folder. Start `FORMO.exe` and open
`examples/standalone-building.fm`. Use `tools/formo-cli.exe` for CLI and MCP.
The preview supports a [subset of attachment-free FM files](../../docs/formo-api.md#用原生-rust-打开工作台文件)
up to 64 MiB. Keep the originals. The CLI and MCP can open separate files.
They cannot attach to a running standalone desktop.

### Desktop in service mode and Web

For the desktop alone, follow [the service-mode instructions](../../docs/locales/en/README.md#service-mode-and-web).
To build both clients, prepare the [Python service environment](../../docs/locales/en/CONTRIBUTING.md#document-service).
The Web build also needs the `wasm32-unknown-unknown` target and a
`wasm-bindgen-cli` version matching `wasm-bindgen` in this crate's lockfile.

```powershell
./.venv/Scripts/python.exe -m pip install fonttools==4.68.0
rustup target add wasm32-unknown-unknown
$desktop = ./scripts/build_formo_workbench.ps1
$desktop.Path
./.venv/Scripts/python.exe scripts/formo_workbench.py --port 8765 --web-dir rust/formo_workbench/dist
```

The Web build regenerates the embedded Medium UI font and writes optional
title glyphs into `rust/formo_workbench/dist/fonts/`. Keep the Web files together.
The browser fetches only the glyph ranges needed by custom titles. The bundled
Regular face keeps those titles readable while the files load. Desktop builds
use the full original fonts and do not require fontTools.

Open `http://127.0.0.1:8765` in a desktop browser with WebGPU or WebGL 2.
The Web workbench prefers WebGPU and switches to WebGL 2 automatically if
WebGPU cannot start, including on Windows systems where the browser uses
software WebGL. Both paths run the same modeling commands and renderer.
If neither graphics path is available, the startup page shows diagnostics
and offers a retry. To switch to the service-backed Windows client, close
the browser test tab and keep the service running. In a second terminal, run the
desktop executable at the path printed above. Set
`FORMO_WORKBENCH_URL` before launching the service-backed client to use another
local port.

## Graphics backends

On Windows the native client keeps the first working DX12 device. If only
software rendering is available, it releases those adapters and probes
hardware directly through DXGI. A transient failure gets up to seven further
attempts within an eight-second budget, excluding time spent inside the last
driver call. Normal starts and software-only hosts have no added wait.
For the Windows contour tests, set `FORMO_TRACE_NATIVE_ADAPTER` to the full
GPU name to require that hardware. Use `FORMO_CONTOUR_SOFTWARE=1` separately
for software coverage. The test output identifies the actual renderer.

On the Web, a failure before WebGPU adapter selection gets one retry after
250 ms, before the first document request. If that fails too, the workbench
tries WebGL 2. Browsers with no WebGPU API skip the retry.

If a device or context is lost while the browser is open, the workbench tries
a fresh canvas and another graphics backend against the same live document
session. Geometry, undo history and the dirty marker survive a renderer
restart. The active camera is rebuilt from the document. The error screen can
download the model directly while the local document service remains available.

## Private tools in desktop service mode

The desktop AI Assistant and Python Console require a private document service
with a shared per-launch secret. Run the service without `--web-dir`, and set
the same `FORMO_WORKBENCH_DESKTOP_TOKEN` in the service and native client's
environment. For example, set the variables below in one PowerShell window,
then start both processes from that window's environment.

```powershell
$env:FORMO_WORKBENCH_DESKTOP_TOKEN = [guid]::NewGuid().ToString('N') + [guid]::NewGuid().ToString('N')
$env:FORMO_WORKBENCH_URL = 'http://127.0.0.1:8765'
$desktop = ./scripts/build_formo_workbench.ps1 -Target Desktop
Start-Process ./.venv/Scripts/python.exe -ArgumentList 'scripts/formo_workbench.py', '--port', '8765'
& $desktop.Path
```

AI Assistant sends the conversation and explicitly attached image to the chosen
provider. Each named provider uses its own saved key or environment variable.
The Python Console runs local Python against the current document. Undo tracks
model edits such as mesh changes, group and layer properties, and sheet items.
Python variables and external effects such as file writes survive undo and
failed commands. The two tools are independent of the Local
MCP Connection. The service-backed workbench's MCP config is issued on demand for the
active document and can be revoked from its connection dialog.

The service-mode build script places the native `formo` CLI next to `formo_workbench.exe`. Copying
the configuration selects `formo mcp --workbench` with separate
`--allow-modeling` and `--allow-save` grants for the selected permissions.
The service rechecks them on each request. Copy the configuration again and
restart the client to grant additional permissions. Keep the connection
configuration private. Development builds without the companion CLI still
use the service-provided command. See the [model API](../../docs/formo-api.md).

## Web deployment

For a Web release, build with `./scripts/build_formo_workbench.ps1 -Target Web -Release`.
Use only `rust/formo_workbench/dist/` as the Web root. The repository-level
`dist/` holds local desktop packages and must stay outside the Web root.
Serve the Web client and modeling API over HTTPS on the same origin. Start a separate
service with `--web-dir rust/formo_workbench/dist --public-origin https://formo.example.com`, and
forward requests from your HTTPS reverse proxy to its loopback listener.
Preserve the public `Host` and `Origin` headers. Public mode creates Web-only
sessions and rejects the desktop client header. Serve the WASM file as
`application/wasm`. Test one WebGPU session and one WebGL 2 session before
publishing, including opening a model, editing and undoing, exporting PNG,
and downloading and reopening a .fm project. Software WebGL performance depends on
the model size and the CPU.

## Viewport and benchmark settings

The General preferences control sidebar captions and the outline for a
multiple selection of groups. The visible contour option uses model depth
and keeps the ordinary material colors inside each contour. The mode that
includes occluded edges keeps the existing through-geometry outline.
Visible contours are the default after comparing both modes on Windows
DX12, browser WebGPU, and Edge WebGL 2.

To compare both modes on the Courtyard Pavilion demo, build with
`-Release -Benchmark`. Start the desktop executable with
`FORMO_OUTLINE_BENCHMARK=1` and optionally set `FORMO_BENCHMARK_OUTPUT` to
a JSON file. For the browser, open `/?benchmark_outlines=1` and read the
`data-outline-benchmark` attribute on the workbench canvas when it appears.
For a shorter check, use `/?benchmark_outlines=short` to collect 40 frames
per round after 12 warm-up frames. Keep the browser in the foreground for
the timed run.
Use the same window size, pixel ratio, and model on both clients. Each
mode has four alternating runs with 30 warm-up frames and 180 samples
per run. Run a second desktop pass with
`FORMO_OUTLINE_BENCHMARK_UNCAPPED=1` to request unsynchronized
presentation. Browser frame intervals still follow the browser's refresh
schedule. The JSON contains raw frame times, the adapter, and the
measured canvas dimensions. Ordinary builds have no benchmark control.
For a native QA build, set `FORMO_QA_SCREENSHOTS` to an existing directory
and press F8 to save the current workbench window as PNG. Set
`FORMO_QA_COMPACT=1` to start that build at 700 × 500. Leave the screenshot
setting unset during timed runs.

If the Windows GNU linker has trouble with a non-ASCII checkout path,
use an ASCII-only build directory in this checkout's local `.cargo/config.toml`.
Reuse an existing [shared cache](../../AGENTS.md#shared-build-cache-on-windows).
The script returns the executable path. The GNU target needs the corresponding MinGW
binutils on PATH. The standard Rust MSVC target uses the Visual Studio
C++ Build Tools.

## Editing a service-backed project

The service opens a sample on startup. Open accepts self-contained .fm and .igz files, including
archives with embedded textures. Use Select to pick an object on the canvas or in
the Outliner. Click two ground-plane corners with Rectangle. Choose Extrude,
enter a distance in millimetres, then apply it. Move takes an explicit XYZ
offset. Undo and redo operate on this session. Use the brand menu, the canvas
context menu or F3 to find modeling commands. The right panel has Structure,
Layers, Scenes and Display tabs. Layers and saved scenes travel with the project.
On Windows, Save updates an opened document and Save As chooses a destination.
On the web, Download .fm writes a copy through the browser.

## Design reference

The approved bilingual FORMO modeling homepage supplies the paper-white
surfaces, fine dividers, fixed tool rail, and dark ink. Use the existing
glyph library and bundled Inter and Source Han Sans fonts. Selection uses the
Canopy row's pale orange fill and thin leading stripe. In Materials, the
treatment wraps only the material name. New workbench panels inherit these
rules from the homepage.

The caption, commands, scene strip and status bar are 62, 64, 47 and 48
logical pixels high. The tool rail is 139 px in English and 131 px in Chinese.
Its buttons retain their width as the window narrows. The inspector uses the
desktop's 300–400 px width range plus its splitter, 35 px object rows, and
56 px material tiles on a single row. Below 900 px of window width, the
inspector defaults to closed and can be opened from the caption.

`assets/brand.otf` is a renamed wordmark subset of the bundled Source Han Serif.
Its [SIL Open Font License](../../resources/fonts/Source-Han-Serif-OFL.txt)
applies to the subset.
