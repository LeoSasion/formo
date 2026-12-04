# FORMO Rust workbench

The Windows client and the WASM client share the egui interface and wgpu
viewport. Each client opens an independent document session through a
local HTTP service. The service uses the existing FORMO scene, history,
IGZ format and required `formo_core` Rust extension. The native Qt workspace
and its existing MCP bridge remain available through the regular FORMO entry
point.

## Run from the checkout on Windows

Install the existing FORMO Python environment and Rust extension following
the root README. Use Rust with the `wasm32-unknown-unknown` target and a
`wasm-bindgen-cli` version matching `wasm-bindgen` in this crate's lockfile.

```powershell
rustup target add wasm32-unknown-unknown
./scripts/build_formo_workbench.ps1
./.venv/Scripts/python.exe scripts/formo_workbench.py --port 8765 --web-dir rust/formo_workbench/dist
```

Open `http://127.0.0.1:8765` in a desktop browser with WebGPU. To use the
Windows client, keep the service running and start
`rust/formo_workbench/target/debug/formo_workbench.exe`. Set
`FORMO_WORKBENCH_URL` before launching the native client to use another
local port.

If the Windows GNU linker cannot write under a checkout path that contains
non-ASCII characters, set `$env:CARGO_TARGET_DIR = Join-Path $env:TEMP
'formo-workbench-target'` before building. The script prints the native
binary's location. The GNU target also needs the corresponding MinGW
binutils on PATH. The standard Rust MSVC target uses the Visual Studio
C++ Build Tools.

The sample opens on startup. Open accepts self-contained IGZ files, including
archives with embedded textures. Use Select to pick an object on the canvas or in
the Outliner. Click two ground-plane corners with Rectangle. Choose Extrude,
enter a distance in millimetres, then apply it. Move takes an explicit XYZ
offset. Undo and redo operate on this session. Use the brand menu, the canvas
context menu or F3 to find modeling commands. The right panel has Structure,
Layers, Scenes and Display tabs. Layers and saved scenes travel with the IGZ.
On Windows, Save updates an opened document and Save As chooses a destination.
On the web, Download IGZ writes a copy through the browser.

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
