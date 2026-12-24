# Workbench release checks

The [CI workflow](../../.github/workflows/ci.yml) runs the default locked
Rust tests on Windows and builds a release Web bundle on Ubuntu. Hardware
tests and benchmarks marked `#[ignore]` stay out of the default suite.
Download the complete `formo-workbench-web` artifact within seven days.
Keep the generated `snippets` directory alongside the JS and WASM files.

## Browser acceptance

Use the Python environment with `formo_core` installed, Node.js and a
WebGPU-capable browser. Close other FORMO clients and stop old test services.
From the repository root, run the service against the extracted artifact
from the same revision, or [build locally](../../rust/formo_workbench/README.md).

```powershell
./scripts/build_formo_workbench.ps1 -Target Web -Release
./.venv/Scripts/python.exe scripts/formo_workbench.py --port 8765 --web-dir rust/formo_workbench/dist
```

In a second PowerShell window, use a fresh output directory. The Node
packages are only used for this local check.

```powershell
$tools = Join-Path $env:TEMP 'formo-release-tools'
npm install --prefix $tools playwright@1.62.1 pngjs@7.0.0
$env:NODE_PATH = Join-Path $tools 'node_modules'
$env:FORMO_BROWSER = 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe'
$out = Join-Path $env:TEMP ('formo-release-' + [guid]::NewGuid())
node qa/workbench/release.cjs http://127.0.0.1:8765 $out
```

Stop the service after the script exits. It closes the first browser before
launching the second. After the hardware WebGPU check, a fresh page simulates
`requestAdapter()` returning null. It must recover with WebGL 2, report the
WebGPU error and create exactly one document session. The separate WebGL 2
run hides `navigator.gpu` before navigation
to trigger the ordinary fallback. Both runs check the canvas context and
renderer, use the actual file picker and downloads, and save viewport images,
the PNG, the edited project and `result.json` per backend.

On Windows, the runner checks Chromium's GPU status before it opens a document.
If the GPU process started with SwiftShader and WebGPU is unavailable in
software, it closes that browser and starts a fresh one, up to five attempts
in total. Each backend's report records the renderer and driver on every
attempt. The check requires identifiable adapter metadata from the active
canvas, an explicit non-fallback status on WebGPU and no software renderer.
Run `node --test qa/workbench/graphics-adapter.test.cjs` to check those rules
without launching a browser. The save test dismisses the first confirmation
and checks that edits stay dirty. It then verifies the second download before
clicking **File saved** and reopening the file. Inspect `data-renderer`
and `data-renderer-fallback` on
`#formo` to see the active renderer and any startup error. For persistent
software rendering, inspect `edge://gpu` for D3D11 initialization failures.

The script uses the English 1500 × 900 layout at 1× scale. If controls move,
check the first Outliner row, Export PNG and File saved coordinates. For a manual check,
open `examples/banca-pergola-yanque.igz`, delete Group 1, undo, redo, export
the current view at 1920 × 1080, then download the resulting `.fm`.
Dismiss the confirmation with Escape and verify that the document still
has unsaved edits. Save again, verify the file, confirm and reopen it.
Expect 9 → 8 → 9 → 8 → 8 objects and empty history on reopen. Compare
viewport pixels within each backend and geometry across both. The geometry
comparison excludes the saved camera and regenerated picking IDs for loose
edges, guides and annotations. The check also keeps the pointer stationary
while testing Alt sampling, Ctrl copy and Escape cancellation. Keep
the exported images for visual review as rasterization can vary by backend.
