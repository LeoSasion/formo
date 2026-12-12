# Scene scale baseline

The benchmark generates an IGZ, opens it through FORMO's normal local session
endpoint, fits the main viewport, and drives 120 steady Move hover inputs
through egui. Opening the session and hovering leave modeling history empty.
Run only one FORMO client at a time and close prior test clients and servers
before the benchmark. Keep platform runs separate when interpreting timings.

| Fixture | Placed or source tiles | Workbench root objects |
| --- | ---: | ---: |
| `small` | scale | scale separate meshes |
| `large` | scale | up to 8 meshes, each containing many tiles |
| `shared` | scale | scale components referencing one IGZ prototype |
| `multilevel` | scale | up to 10 layered storey objects, with nested placements |

Each source tile has two exported triangles and four hard edges. Roots and
nested placements are tracked separately, so a 10,000-tile multilevel fixture
does not stand in for a 10,000-root object picking test. The generated geometry
is synthetic. It complements a real saved building fixture.

## Run

Use the project's required native extension and an independent output
directory. A staged build leaves the production checkout and its binaries
alone.

```powershell
$python = '.venv/Scripts/python.exe'
$probe = 'benchmarks/workbench/ui'
$stage = Join-Path $env:TEMP 'formo-scene-scale-trace'
$result = Join-Path $env:TEMP 'formo-scene-scale-results'
$env:CARGO_TARGET_DIR = Join-Path $stage 'target'
$env:CARGO_BUILD_TARGET = ((rustc -vV | Select-String '^host: ').Line -split ' ')[1]
$env:CARGO_PROFILE_DEV_DEBUG = '0'
& $python "$probe/scene_scale_build.py" . $stage
& "$stage/scripts/build_formo_workbench.ps1" -Target Both
$exe = Join-Path $env:CARGO_TARGET_DIR "$env:CARGO_BUILD_TARGET/debug/formo_workbench.exe"
$web = Join-Path $stage 'rust/formo_workbench/dist'
& $python "$probe/scene_scale_run.py" run --native $exe --web-dir $web --output $result
```

Use `--expect-core-source-hash` with the installed engine's reported hash to
hold the server implementation constant. Use `--adapter` for a named desktop
adapter and set `FORMO_BROWSER` and `FORMO_PLAYWRIGHT_MODULE` for browser
runs where needed. On Windows, `FORMO_TRACE_GPU_LUID` selects the matching
WDDM adapter for the process sampler.

The default matrix covers 1,000 and 10,000 source tiles. Increase with
`--counts 100000` and select a single case and platform for the first large
trial. The listener opens the fixture as the configured demo, using the regular
server snapshot path. At 100,000 distinct roots that path may allocate an
expanded world triangle and edge payload in both processes. Use the case's
10,000-root working set and available system commit to choose whether to run,
and keep a separate output directory and explicit timeout. A run that fails
or exceeds its time budget keeps the logs and completed earlier cases.

## Reproduce the integrated renderer comparison

The integrated control already supports the compact prototype snapshot and CPU
placement updates. It still uses expanded GPU faces and the earlier face
picker. The control source is `faces-control/rust/formo_workbench/` inside
[`workbench-shared-prototype-gpu-evidence.zip`](../../results/workbench-shared-prototype-gpu-evidence.zip).
Use one Python server, native core, and generated IGZ for both editions. The
frozen `dc8a40c71703` checkout is the earlier end-to-end baseline. It predates
the compact snapshot and gives a different session response size.

For the archived integrated comparison, run the commands from a clean export
of `16ca1274` with the matching `formo_core` source hash `3f45855bcff866b0`.
That commit contains the server and benchmark tools for this stage. To measure
the renderer after a subsequent merge, use a clean export of the selected
revision and its matching native extension. Record it as a new series. The
pair runner reads `scripts/formo_workbench.py` from the checkout containing the
runner, so the revision of that checkout determines the server for both arms.

From that clean repository root, stage the candidate and copy the archived
control inputs over a separate stage. The other build and asset inputs come
from the repository. Set `FORMO_BROWSER` and `FORMO_PLAYWRIGHT_MODULE` for
your browser setup and `FORMO_TRACE_GPU_LUID` to the measured WDDM adapter.

```powershell
$python = '.venv/Scripts/python.exe'
$probe = 'benchmarks/workbench/ui'
$replay = Join-Path $env:TEMP ('formo-scene-replay-' + [guid]::NewGuid())
$control = Join-Path $replay 'control'
$candidate = Join-Path $replay 'candidate'
$archive = Join-Path $replay 'archive'
Expand-Archive -LiteralPath 'benchmarks/results/workbench-shared-prototype-gpu-evidence.zip' -DestinationPath $archive
& $python -B "$probe/scene_scale_build.py" . $candidate
$archivedCrate = Join-Path $archive 'faces-control/rust/formo_workbench'
$controlCrate = Join-Path $control 'rust/formo_workbench'
$candidateCrate = Join-Path $candidate 'rust/formo_workbench'
New-Item -ItemType Directory -Path $controlCrate | Out-Null
Copy-Item -LiteralPath "$candidate/resources", "$candidate/scripts" -Destination $control -Recurse
Copy-Item -LiteralPath "$candidateCrate/assets", "$candidateCrate/index.html" -Destination $controlCrate -Recurse
Copy-Item -LiteralPath "$archivedCrate/src", "$archivedCrate/Cargo.toml", "$archivedCrate/Cargo.lock" -Destination $controlCrate -Recurse
New-Item -ItemType Directory -Path "$controlCrate/src/appearance" -Force | Out-Null
foreach ($file in 'editor.rs', 'library.rs', 'mix.rs', 'watermarks.rs') {
    Copy-Item -LiteralPath "$candidateCrate/src/appearance/$file" -Destination "$controlCrate/src/appearance"
}
$env:CARGO_BUILD_TARGET = ((rustc -vV | Select-String '^host: ').Line -split ' ')[1]
$env:CARGO_PROFILE_DEV_DEBUG = '0'
foreach ($build in $control, $candidate) {
    $env:CARGO_TARGET_DIR = Join-Path $build 'target'
    & "$build/scripts/build_formo_workbench.ps1" -Target Both
}
$baseWeb = Join-Path $controlCrate 'dist'
$candidateWeb = Join-Path $candidate 'rust/formo_workbench/dist'
$baseExe = Join-Path $control "target/$env:CARGO_BUILD_TARGET/debug/formo_workbench.exe"
$candidateExe = Join-Path $candidate "target/$env:CARGO_BUILD_TARGET/debug/formo_workbench.exe"
$core = '3f45855bcff866b0'
& $python -B "$probe/scene_scale_pair.py" shared 100000 2 "$replay/web" --base $baseWeb --candidate $candidateWeb --expect-core-source-hash $core
& $python -B "$probe/scene_scale_pair.py" shared 100000 2 "$replay/gpu" --base $baseWeb --candidate $candidateWeb --expect-core-source-hash $core --gpu-timestamps
& $python -B "$probe/scene_scale_pair.py" shared 10000 6 "$replay/warp" --kind desktop --adapter 'Microsoft Basic Render Driver' --base $baseExe --candidate $candidateExe --expect-core-source-hash $core
```

For the independent meshes, substitute `small 10000` and use a new output
directory. `scene_scale_pair.py` runs pairs in AB, BA order and records the
fixture and build fingerprints in `manifest.json`. Only complete pairs with
matching session response sizes are listed there. Each trial keeps its raw
samples in `result.json`, along with separate client and server logs. Browser
and build versions for the historical measurements are in the evidence
archives. For historical artifact identification, the control WebAssembly SHA
begins `1e6fc497` and the WARP desktop executable SHA begins `e47f231c`.

## Isolate WARP hover latency

Build the desktop scene-scale probe before any renderer change and place that
stage at `<scratch>/original/`. Use its executable twice for attribution, with
six independent launch pairs alternating AB, BA on the same WARP adapter.
The shared-face isolation switch affects the probe. Each trial records how
many sampled prepares used shared faces.

```powershell
$scratch = Join-Path $env:TEMP 'formo-warp-diagnosis'
$original = Join-Path $scratch 'original'
$env:CARGO_TARGET_DIR = Join-Path $scratch 'target-original'
$env:CARGO_BUILD_TARGET = ((rustc -vV | Select-String '^host: ').Line -split ' ')[1]
$env:CARGO_PROFILE_DEV_DEBUG = '0'
& $python -B "$probe/scene_scale_build.py" . $original
$originalExe = & "$original/scripts/build_formo_workbench.ps1" -Target Desktop
$beforeExe = Join-Path $original 'scene-scale.exe'
Copy-Item -LiteralPath ([string]$originalExe) -Destination $beforeExe
$warp = @('--kind', 'desktop', '--adapter', 'Microsoft Basic Render Driver', '--expect-core-source-hash', '3f45855bcff866b0')
& $python -B "$probe/scene_scale_pair.py" shared 10000 6 "$scratch/isolation" --base $beforeExe --candidate $beforeExe --isolate-gpu-shared-faces @warp
```

The surface diagnosis uses a separate instrumented executable and holds
shared faces and synchronized DX12 acquisition on in both arms. Its four
AB/BA pairs compare requested maximum frame latency 2 versus 1. Extract
`prepare_surface_diagnosis.py`, `prepare_surface_frame_latency.py`, and
`run_surface_frame_latency.py` from the `surface_diagnosis/` directory of the
[raw evidence bundle](../../results/workbench-warp-shared-faces-evidence.zip)
into `$diagnostics`.
Run the following from the repository root with the original stage and the
locked `egui-wgpu` 0.33.3 dependency available to Cargo. The separate
`rejected_surface_diagnosis/` directory preserves the `dontwait` attempt that
failed during client shutdown. Its timings are excluded from the scoring.

```powershell
& $python -B "$diagnostics/prepare_surface_diagnosis.py" $scratch
& $python -B "$diagnostics/prepare_surface_frame_latency.py" $scratch
$stage = Join-Path $scratch 'surface-probe-verified'
$env:CARGO_TARGET_DIR = Join-Path $scratch 'target-surface'
$surfaceExe = & "$stage/scripts/build_formo_workbench.ps1" -Target Desktop
Copy-Item -LiteralPath ([string]$surfaceExe) -Destination (Join-Path $stage 'scene-scale-sync.exe')
& $python -B "$diagnostics/run_surface_frame_latency.py" $scratch
& $python -B "$probe/summarize_warp_shared_faces.py" --isolation "$scratch/isolation" --surface-diagnosis "$scratch/surface-diagnosis-sync" --output "$scratch/warp-report"
```

The primary measurement is the nearest-rank p95 from each process's 120
input-to-CPU-paint-callback durations. Compare the two p95s within each launch
pair and report the median difference, each pair's direction, and the range.
Use frame interval and CPU frame time to help interpret the result. Surface
acquire, queue submit, and present timings cover the CPU sides of those API
calls. The callback time excluding acquisition subtracts the two timings
from each matching input before computing a percentile. The submit and present
samples describe the previous frame. Pooled percentiles describe the observed
input distribution. Independent evidence comes from the paired launches. The
earlier integrated WARP comparison used different client builds and remains a
separate cohort. These traces measure CPU callbacks and API calls. Measuring
physical presentation requires a separate signal.

If the data support a production repair, compare the old and repaired default
builds in another six-pair series and pass its directory via `--repair`. Use
`--repair-shared-prepares 120` if the repaired build still uses shared faces.

## Timing boundaries

- `frame_interval_ms` and `eframe_cpu_ms` measure the interactive frame
  interval and eframe's CPU time. `constructor_ms` measures the Move
  construction query. `face_query_ms` measures each nearest-face query,
  including any additional ray queries used to check edge and point occlusion.
  The CPU trace uses nearest-rank p50 and p95 and preserves the raw samples.
- `first_geometry_drawbuffer_bytes` and the steady hover upload counter
  count tracked geometry buffer writes in prepare. The same-snapshot cache hit
  rate uses all measured prepares as its denominator.
- Windows `resources.csv` records per-phase process tree working set and
  hardware-local WDDM VRAM, sampled about every 0.5 s. Unavailable data remains
  blank. This is client-side allocation residency.
- Run Web alone with `--web-gpu-timestamps` in a separate output directory
  to read hardware render-pass timings. A requested GPU trial requires
  timestamp-query support, successful readback, and at least as many finite
  hover `egui_render` durations as recorded pointer inputs. The native
  offscreen GPU suite can time desktop passes independently. Browser timestamps
  cover raw passes made during the marked hover phase, including warmup. Paint
  callback duration measures CPU recording work.
- Each trial records both expected and actual primitive counts, wire bytes,
  adapter, raw timing samples and fixture SHA-256. The verifier allows
  heartbeat, retire and capability traffic during a successful open.
