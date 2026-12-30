# Developing FORMO

[简体中文](../../development.md) · [Home](README.md) · [Contributing](CONTRIBUTING.md) · [Architecture](architecture.md)

## Run and build

| Task | Start here |
| --- | --- |
| Try the offline Windows x64 desktop | [Download 0.1.1 Alpha](https://github.com/LeoSasion/formo/releases/tag/formo-0.1.1-alpha) · [Quick start](../../standalone-quickstart.txt) · [Scope, limitations and feedback](../../standalone-release.txt) |
| Build the standalone desktop | [Build without Python](CONTRIBUTING.md#standalone-desktop-build) · [Try the four-wall sample](rust-standalone.md#run-the-standalone-desktop) · [Verify a local ZIP](rust-standalone.md#verify-a-standalone-candidate) |
| Run the native CLI | [Create and inspect a wall](README.md#build-and-inspect-a-wall) · [Examples](examples/README.md) |
| Use service mode or Web | [Set up the document service](CONTRIBUTING.md#document-service) · [Build the client](../../../rust/formo_workbench/README.md) |
| Find a feature of the original Qt client | [Qt features](README.md#qt-features) · [Bundled extensions](../../plugins.md) · [Qt extension sources](../../../plugins/README.md) · [Migration inventory](python-retirement-inventory.md) |

## Develop and verify

| Task | Start here |
| --- | --- |
| Change geometry, FM files or transactions | [Model API](../../formo-api.md) · [Behavior contracts](../../../rust/RULES.md) · [Reuse catalog](../../rust-open-source-reuse.md) |
| Write a Rust plugin | [Build and preview](CONTRIBUTING.md#writing-a-plugin) · [SDK contract](../../formo-plugin-api.md) · [Packaged plugins](../../standalone-plugins.txt) |
| Check modeling interactions | [Sample project](rust-standalone.md#run-the-standalone-desktop) · [Interaction audit](desktop-interaction-audit.md) · [Single-client tests](../../../AGENTS.md#interactive-testing) |
| Check asset sources | [Fonts](../../../resources/fonts/SOURCES.md) · [Colors](../../../resources/colors/SOURCES.md) · [Textures](../../../resources/textures/SOURCES.md) · [DWG converter](../../../vendor/libredwg/SOURCES.md) |
| Prepare a change for review | [Tests and CI](CONTRIBUTING.md#tests-and-ci) · [Workbench checks](../../../qa/workbench/README.md) · [Performance baselines](../../../benchmarks/reuse/README.md) · [Review checklist](CONTRIBUTING.md#review-checklist) |

Use the tag and bundled notes for a particular release. The main branch can contain later changes. The [roadmap](../../workbench-rust-migration.md) describes plans. The [migration tracker](../../workbench-rust-migration-progress.md) and [stage reviews](../../rust-stage-review.md) record results for specific revisions. Check the commit, host and graphics backend when comparing evidence.

## Background and historical references

These pages include earlier implementations, design proposals and investigations. Check the release notes and tests for the revision you use before relying on a feature.

| Topic | References |
| --- | --- |
| Geometry and inference | [Shared vertices](../../halfedge-migration-plan.md) · [Snap diagnostics](../../snap-diagnose.md) · [Inference and drawing](../../snap-pipeline-plan.md) · [Candidate ranking](../../snap-robustness-plan.md) · [Qt and Rust cursors](../../qt-cursor-inventory.md) |
| Files and interoperability | [IGZ curves](../../igz-text-curve-ids.md) · [SKP import](../../skp-backend.md) · [OpenSKP](../../openskp-collaboration.md) · [IFC plan](../../iso16739-plan.md) · [SVG export](../../export-svg.md) |
| Earlier clients and tools | [Styles](../../styles.md) · [North](../../north.md) · [Sheet browser](../../sheet-browser-plan.md) · [Experimental library API](../../resource_api.md) · [Windows recent files](../../windows-jump-list.md) |
| Measurements and platform issues | [Performance notes](../../performance-plan.md) · [macOS accessibility](../../macos-accessibility.md) · [macOS regressions](../../macos-test-failures.md) · [Turkish localization](../../turkish-validation.md) |
| Earlier releases | [IngeTrazo changelog](../../../CHANGELOG.md) · [Qt Flatpak](../../../packaging/flatpak/README.md) · [M273 review](m273-review.md) |
| Benchmark history | [Release measurements](../../../benchmarks/README.md) · [Plugin startup](../../../benchmarks/results/reuse/sdk-loader-1/README.md) |
