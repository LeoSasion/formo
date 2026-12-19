# Example projects and recipes

[简体中文](../../../../examples/README.md) · [Overview](../README.md) · [Plugin development](../CONTRIBUTING.md#writing-a-plugin)

## Native Rust CLI

Start with the [wall walkthrough](../README.md#build-and-inspect-a-wall). The [model directory](../../../../examples/model) contains more inputs for the CLI and plugin commands.

| Goal | Files |
|---|---|
| Create, paint and measure a solid in one batch | [Create the wall](../../../../examples/model/wall.json) and [check the saved wall](../../../../examples/model/check-wall.json) |
| Preview the parameters of the interactive tool | [Tool arguments](../../../../examples/model/tool-wall.json) and [Rust implementation](../../../../rust/plugins/wall_tool/src/lib.rs) |
| Inspect a nested component | [Assembly](../../../../examples/model/assembly.fm), [topology query](../../../../examples/model/inspect-topology.json) and [command](../CONTRIBUTING.md#read-an-existing-mesh) |

## Architectural projects

Marco Sumari Tellez modeled these projects for the 2026 renovation of Yanque square in Chichas, Arequipa, Peru. Use **File → Open** in Qt. Compare the sheet views with the PDFs. The files and layers retain their original names.

| Model | What to explore | Drawing |
|---|---|---|
| [Fountain](../../../../examples/pileta-fuente-yanque.igz) | Octagonal base, fluted shaft, two scalloped bowls, 22 repeated instances, sun shadows and a section plane | [PDF](../../../../examples/pileta-fuente-yanque.pdf) |
| [Bench and pergola](../../../../examples/banca-pergola-yanque.igz) | Concrete bench, timber members, five saved scenes, 23 dimensions and 12 leader labels | [PDF](../../../../examples/banca-pergola-yanque.pdf) |
| [Solar streetlight](../../../../examples/luminaria-solar-yanque.igz) | A 4.5 m post, buried footing, reinforcement and a sheet with four views | [PDF](../../../../examples/luminaria-solar-yanque.pdf) |
| [Entrance arch](../../../../examples/arco-yanque.igz) | X-ray and sectional views of reinforcement in the footings, columns, arch and beam, textures and camera-facing images | [PDF](../../../../examples/arco-yanque.pdf) |

## Qt examples

- [Layer example](../../../../examples/capas-prueba.igz) pairs with the [Layers guide](../layers.md). Explore nested folders, the active layer, line types, transparency, locks, non-printing and empty layers, and a legend.
- [House with four scenes](../../../../examples/pestanas-prueba.igz) pairs with [Project tabs, scenes and views](../project-tabs.md).
- [Background automation](../../../../examples/headless-mcp-demo.py) uses the [Qt bridge](../ai-bridge.md#without-a-window) to build a house, export PNG views and save a JSON document with its assets. Rendering requires an OpenGL context.
- [Levels](../../../../examples/extensions/niveles.py) shows floor elevations in parallel elevations and sections and provides snaps at those heights. José Castro Basso (FADU–UDELAR) contributed the idea and first version.

## Credits and licensing

Marco Sumari Tellez created the example project documents, drawings and PDFs in the [examples directory](../../../../examples). They are available under [Creative Commons Attribution 4.0](https://creativecommons.org/licenses/by/4.0/). Credit the source when using, adapting or redistributing them. FORMO code uses the repository's [GPL-3.0-or-later license](../../../../LICENSE).
