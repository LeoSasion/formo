# File inventory before Python retirement

[简体中文](../../python-retirement-inventory.md) · [Retirement audit and acceptance cases](legacy-retirement-review.md)

**No removal has been approved.** The inventory covers all 1,891 Git-tracked `.py` files at `e717d0e4`. Directory counts include descendants. They define review scope only. Do not remove whole directories of code, data or tests based on this table.

## Candidate for user review

- **One file pending confirmation.** `analysis/__init__.py` contains only a package description and license header. A search found no direct Python import of this top-level package in the repository. The Flatpak manifest excludes its directory. Removal could break external `import analysis` calls. Confirm that this import path can retire and approve the file separately. The native analysis code under `rust/formo_core/src/model/analysis` is unrelated.
- **Keep two files.** `materials/__init__.py` and `styles/__init__.py` also contain only descriptions, but `packaging/flatpak/com.formo.FORMO.yml` explicitly copies both packages. First update packaging, check third-party imports and test an installation. Keep materials, presets and style assets.

Static search cannot rule out dynamic imports and user extensions. After each remaining group passes acceptance, list exact paths, callers and replacement entry points at the then-current commit and obtain separate confirmation.

## All Python source files

| Scope | Files | Why keep them and when to reconsider |
| --- | ---: | --- |
| The three package markers above | 3 | Decide individually based on dependencies. |
| `main.py`, `core/`, `views/`, `tools/` | 259 | 1, 115, 105 and 38 respectively. Qt opening, sheets, history, recovery, components and tools share these entry points. Verify dirty document switches, cancellation, rollback, recovery and continued editing after reopening in native windows. |
| `formats/`, `georef/` | 44 | 30 and 14 respectively. Keep IGZ, legacy projects, interchange and survey workflows. Test copies for both face finishes, holes, loose edges, textures and sidecars. Safe refusal prevents loss. Projects relying on unsupported data still need the legacy path. |
| `plugins/`, `resources/blender/render_scene.py` | 8 | Seven package files and one Blender script. Legacy extension loading, console, AI bridge, model information, solid inspection and external rendering still have callers. Verify Rust plugin grants, invalidation across projects, single-step undo and real backend operation separately. |
| `scripts/formo_workbench.py` and `scripts/workbench_*.py` excluding `workbench_web_fonts.py` | 36 | Document service and 35 modules. Check sheets, imports, exports, surveys and extensions in Web and service modes. Retain the service startup check in `tests/test_formo_workbench.py`. |
| `scripts/formo_mcp.py` | 1 | The old stdio client connects to the Qt bridge, headless host and workbench service. It ships through `formo.spec`. Test document binding, permissions, saving and reconnection for `formo mcp` and `formo mcp --workbench` separately and migrate client configurations. |
| Remaining `scripts/` files | 24 | Fonts, notices, test batching, icon generation, benchmarks and platform checks. Replace individual build and test callers and keep useful standalone developer tools. |
| `examples/`, `docs/examples/resource_api_demo.py` | 7 | Six examples and one documentation demo. First migrate guides, extension examples and reproducible inputs. `formo.spec` scans imports in `examples/extensions/`. |
| `tests/` | 1,344 | Keep regressions, including the 93 cross-entry files explicitly exercised by CI. Map each file to Rust tests covering failure states, original data, references and history. |
| `benchmarks/` | 165 | Preserve reproduction scripts and raw samples. Includes 123 in `reuse/`, 36 in `workbench/`, four in `sculta/` and two top-level scripts. |

## Rust bindings and dependencies

- **Legacy host.** `core/_native.py` loads compiled `formo_core`. The default `python` feature in `rust/formo_core/Cargo.toml` enables PyO3, NumPy, pythonize, Rayon and serde_json raw_value. The feature gates inclusion of `src/python.rs` in `src/lib.rs`. The former declares 69 modules. `src/model/mod.rs` separately gates `src/model/bridge.rs`. In the kernel, 63 Rust source files mention PyO3 directly and 18 contain a Python feature condition. The sets overlap. Separate shared computation from bindings first and retain native modeling, tests and third-party notices.
- **Native paths.** `rust/Cargo.toml` and `rust/formo_workbench/Cargo.toml` disable default kernel features. At baseline, `rust/formo_workbench/src/about.rs` reads `core/branding.py` and `core/version.py` at compile time. Benchmark preparation and `tests/test_workbench_trace.py` also require both files. This change removes both compile inputs for standalone builds. Other builds still read `core/version.py`. Check source inclusion separately from interpreter loading. Retain `rust/formo_workbench/src/python_console.rs` for native plugins, events and edit paths.
- **Independent benchmark.** The Cargo manifest, lockfile, `src/lib.rs` and `src/manifold.rs` under `benchmarks/sculta/native/` use PyO3 and NumPy for the `sculta_probe` measurement extension. Revisit after replacement measurements and reproducibility checks.
- **Environment and packaging.** `requirements.txt` lists PySide6, NumPy, openskp, ezdxf, manifold3d, platform dependencies and pytest. `requirements-delivery.txt` adds ifcopenshell and pypdf for optional IFC/PDF checks. Keep `scripts/build_native.sh`, `scripts/install_desktop.sh`, `scripts/release_check.sh`, `formo.spec`, AppImage, macOS and Flatpak entry points under `packaging/`, and CI and legacy build jobs in `.github/workflows/`. maturin builds the extension and PyInstaller freezes the old application. Verify replacement artifacts per platform first.
- **Development tools.** The Web path of `scripts/build_formo_workbench.ps1` runs `scripts/workbench_web_fonts.py`. CI verifies fonts. `scripts/rust_notices.py` generates notices and `scripts/package_formo_standalone.ps1` checks dependencies and notices. Retain `pytest.ini` and `scripts/pytest_batches.py` until equivalent tests run in CI.

## Rechecking scope

Run from the repository root to list the exact paths at baseline. The last command covers only Rust sources that mention PyO3 directly. Check new commits, dynamic imports and package manifests before each batch.

```powershell
git ls-tree -r --name-only e717d0e4 | Select-String '\.py$'
git grep -l 'feature = "python"' e717d0e4 -- 'rust/formo_core/src/*.rs'
git grep -il pyo3 e717d0e4 -- 'rust/formo_core/src/*.rs' 'benchmarks/sculta/native/src/*.rs'
```
