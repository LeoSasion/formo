# FORMO · 方墨

[简体中文](../../../README.md) · [Documentation](development.md) · [Contributing](CONTRIBUTING.md) · [Examples](examples/README.md)

FORMO is a 3D modeler for architecture and engineering. Sketch edges and faces, push a profile into a solid, reuse components across floors and measure the result. You can also build and inspect models from the command line.

**New plugins use Rust.** The workbench, native CLI, MCP and plugins share the [modeling API](../../formo-api.md). The standalone desktop links the Rust kernel [`formo_core`](../../../rust/formo_core) directly.

| I want to… | Start here |
|---|---|
| Model offline and try the four-wall sample | [Standalone Windows desktop preview](#standalone-windows-desktop-preview) |
| Make a model without opening a window | [Build and inspect a wall](#build-and-inspect-a-wall) |
| Edit in a browser or open a textured project | [Service mode and Web](#service-mode-and-web) |
| Write a command, mesh analyzer or interactive tool | [Rust plugin examples](#rust-plugins) |
| Connect an agent to a document open in service mode | [Workbench MCP](../../formo-api.md#连接正在编辑的文档) |
| Explore a finished model or drawing | [Example projects and sheets](examples/README.md) |
| Find a tool in the original desktop application | [Qt features](#qt-features) |

## Build and inspect a wall

Use a current stable Rust toolchain, Cargo, Git and a linker for your platform. Run these commands in the repository root. The native CLI runs without Python, a window or a GPU. The first build downloads locked dependencies.

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/wall.json --output wall.fm
cargo run --locked --manifest-path rust/Cargo.toml -p formo --release -- run examples/model/check-wall.json --open wall.fm
```

Choose a fresh output path and use the same path for `--open`. The [first recipe](../../../examples/model/wall.json) creates a 4,000 × 200 × 3,000 mm rectangular wall, paints it and inspects it in one batch. The [second recipe](../../../examples/model/check-wall.json) finds the wall by name and material, measures it and selects its top face. Look for `"ok": true` and a `volume_m3` close to 2.4 m³. The example creates a solid group without IFC classification.

The commands below use the Cargo binary name `formo`. From the extracted Windows package root, substitute `.\tools\formo-cli.exe`, for example `.\tools\formo-cli.exe schema`.

- `formo schema` describes built-in operations and parameters. Add `--plugin path.wasm` to include a module’s commands.
- `formo stdio` keeps a document open across requests. Use the observed revision for edits. An accepted edit batch produces one undo step.
- `formo mcp` starts in read-only mode with a headless document. [`formo mcp --workbench`](../../formo-api.md#连接正在编辑的文档) connects to an authorized document in service mode. Modeling and saving have separate grants. External clients cannot yet attach to the standalone desktop.

The CLI accepts a [documented subset of FM files](../../formo-api.md#用原生-rust-打开工作台文件), including [verifiable dimensions](../../formo-api.md#保留尺寸端点). The commands above leave the source untouched.

## Desktop and Web workbench

### Standalone Windows desktop preview

1. Download the Windows x64 application ZIP and its `-SHA256SUMS.txt` file from the [FORMO 0.1.1 Alpha prerelease](https://github.com/LeoSasion/formo/releases/tag/formo-0.1.1-alpha). This build is unsigned.
2. Run `Get-FileHash -Algorithm SHA256` in PowerShell with the ZIP path and compare the digest with the line for that file.
3. Use copies of your projects. Review the [release scope and limits](../../standalone-release.txt) before editing.

Extract the entire Windows x64 preview ZIP to a new folder and start `FORMO.exe` to create a project offline. The desktop uses the Rust kernel directly and requires no Python installation or document service. Older packages used `formo.exe` for the CLI. Windows normally treats both names as the same file, so keep the packages separate.

Open the bundled `examples/standalone-building.fm`. Find “柱 2” in the hierarchy, make it unique and change its height to 3600 mm. Check that both other posts stay at 3200 mm. Undo, redo, save a copy, close it, reopen it and continue editing. See the [quick start](../../standalone-quickstart.txt) and [four-wall walkthrough](rust-standalone.md#run-the-standalone-desktop).

To run from source, use the following command at the repository root. [Building and packaging](CONTRIBUTING.md#standalone-desktop-build) requires a Rust toolchain.

```powershell
cargo run --release --locked --manifest-path rust/formo_workbench/Cargo.toml --features standalone --bin formo_workbench
```

The preview accepts attachment-free FM files up to 64 MiB that it can round-trip without data loss. Keep your originals. Real windows have been tested in isolation on a development machine. [Verification on a clean system without Python](rust-standalone.md#clean-system-acceptance) is still pending.

### Service mode and Web

The browser client and desktop workflows involving textures, attachments or saved scenes still use the local document service. Prepare the [service environment](CONTRIBUTING.md#document-service) first. Open two PowerShell terminals at the repository root. Start the service in the first and leave it running.

```powershell
./.venv/Scripts/python.exe scripts/formo_workbench.py --port 8765
```

Build the service-mode desktop in the second terminal. The script returns the executable path even when Cargo uses a custom target directory.

```powershell
$desktop = ./scripts/build_formo_workbench.ps1 -Target Desktop -Release
& $desktop.Path
```

See the [workbench guide](../../../rust/formo_workbench/README.md) for Web builds, a custom server address, graphics diagnostics and private desktop features.

## Rust plugins

| Example | What to learn |
|---|---|
| [Wall command](../../../rust/plugins/wall/src/lib.rs) | Define arguments and return a batch of modeling steps. |
| [Solid inspection](../../../rust/plugins/solids/src/lib.rs) | Read scoped mesh topology, run a Rust algorithm and return a report. |
| [Interactive wall](../../../rust/plugins/wall_tool/src/lib.rs) | Collect pointer input and exact dimensions on desktop, then run the same command with explicit arguments from CLI or MCP. |
| [Levels](../../../rust/plugins/levels/src/lib.rs) | Place shared components and store plugin data with the document. |

Follow the [build and preview walkthrough](CONTRIBUTING.md#writing-a-plugin) and the [public SDK reference](../../formo-plugin-api.md). Hosts load explicitly selected WebAssembly modules. A plugin can request edits. The host checks permissions and the document revision before committing.

## Qt features

The original Qt desktop remains available during migration. This list describes that client. Native file coverage and workbench tools are documented separately.

![Qt modeling viewport with an architectural model](../../../qa/formo/formo-modeling.png)

- **Draw and edit.** Lines, arcs, circles, rotated rectangles, inference, guides, exact dimensions, Push/Pull, Offset, Follow Me, Fillet, section planes and solid operations.
- **Organize a building.** Groups, component instances, layers, scenes, textures, per-face materials, dimensions and leader text.
- **Navigate and present.** Standard views, walkthroughs, [3D mouse controls](../../spacemouse.md), shadows, display styles, scaled sheets, vector PDF and DXF output.
- **Exchange files.** Open `.fm` and legacy `.igz` projects. Import SketchUp files with [OpenSKP](https://github.com/iamahsanmehmood/openskp), OBJ, STL and COLLADA. Export to OBJ, STL, COLLADA or glTF/GLB. Check [IFC export](../../ifc-export.md) for BIM classifications and quantities.
- **Work with site data.** Georeferencing, terrain, survey points and longitudinal profiles.
- **Inspect and automate.** [Qt extensions](../../plugins.md) include Model Info, Solid Inspector and Blender rendering. The [Qt AI panel and bridge](ai-bridge.md) belong to this client.

[Layers](layers.md) · [Project tabs and scenes](project-tabs.md) · [Sheet composer](composer-plan.md) · [Example drawing sheet](../../images/laminas.jpeg) · [Qt launch instructions](CONTRIBUTING.md#document-service)

## Project

[Architecture](architecture.md) · [Roadmap](../../../ROADMAP.md) · [Open-source reuse](../../rust-open-source-reuse.md) · [Migration progress](../../workbench-rust-migration-progress.md) · [Benchmarks](../../../benchmarks/results/reuse/README.md) · [Code of conduct](CODE_OF_CONDUCT.md)

FORMO is independent of other modeling software vendors. The project is licensed under [GPL-3.0-or-later](../../../LICENSE). See the [third-party notices](../../../rust/THIRD_PARTY.txt) for dependencies and credits.
