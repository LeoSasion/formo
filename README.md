# FORMO · 方墨

[Bahasa Indonesia](README.id.md) · [Español](#en-español)

**A free 3D modeler for architecture, engineering and 3D design — draw as if by hand, built natively for Linux.**

![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)
![Status: usable](https://img.shields.io/badge/status-usable%20·%200.3.x-brightgreen)
![Platform: Linux · Windows · macOS](https://img.shields.io/badge/platform-Linux%20%7C%20Windows%20%7C%20macOS-informational)

FORMO · 方墨 brings *push/pull* modeling to Linux — where there is
almost no native CAD for civil engineers and architects, and for anyone who
designs in 3D (furniture, objects, scenes, models). It is freeform at the
core (draw anything, like sketching by hand) with an **optional BIM tagging
layer** planned on top: mark geometry as `IfcWall` / `IfcSlab` / `IfcColumn`,
export to IFC, and close the loop **model → tag → quantity takeoff → budget**
with its sister project [IngePresupuestos](https://ingepresupuestos.com).

![FORMO · 方墨 viewport](qa/formo/formo-modeling.png)


## Status

**Usable — real work gets done in it today.** Draw, extrude, edit, paint,
dimension and annotate; open `.skp` files from 2013 to 2026; tag BIM classes and export IFC quantities; georeference and
import survey data. FORMO · 方墨 is developed by dogfooding on real engineering
projects, backed by ~2,000 automated tests, and its geometry engine refuses
to commit a broken solid (the hermeticity guard) — your quantities stay
honest. It is still a 0.x: the file format and plugin API may evolve between
minor versions, and rough edges exist — please
[report them](https://github.com/ingelibre/ingetrazo/issues).

## Run from source

Install the Rust toolchain and activate a Python virtual environment first.

```bash
python -m pip install -r requirements.txt maturin
maturin develop --release -m rust/formo_core/Cargo.toml
python main.py
```

## What works today

- **Viewport** — Z-up camera that orbits around the point under the cursor,
  grid, colored axes, perspective ↔ parallel and two-point perspective,
  standard views, zoom-extents, hidden-line removal, real-sun shadows. Right-click
  a face and choose **Align View** to look along its normal, including inside
  an open group or component (two-point perspective switches to perspective).
- **Walkthrough** — Position Camera, Walk and Look Around at eye height.
- **SpaceMouse navigation** — pan, zoom and orbit with a 3Dconnexion 3D
  mouse on Linux (`spacenavd`), Windows and macOS (3DxWare, with a HIDAPI
  fallback). Lost connections are retried automatically; navigation pauses
  while a modal dialog is open on macOS. See [setup](docs/spacemouse.md).
  Preferences ▸ 3D Mouse controls speed, per-axis inversion and rotation
  lock. Input is released when another application takes focus. The camera
  stays upright
  (no roll), and either of the first two buttons fits the model in view.
- **Drawing tools** — Line, Rectangle, Rotated Rectangle, Circle, Polygon,
  Arc (2-point) and 3-Point Arc, with inferencing, snapping, axis locks and a
  Value Control Box (type exact lengths/coordinates, `200,100` or `200;100`
  for two values), plus Freehand, Pie, 3D Text and images. **Repeat the last
  command** with Shift+R or from the right-click menu.
- **Push/Pull** — robust, watertight extrude / recess / step / through-hole,
  solid-aware, with a **BIM-grade hermeticity guard** (never commits a broken
  solid — the difference that makes the geometry valid for quantity takeoff).
- **Offset** — walls with real thickness from a face outline.
- **Follow Me** and **Fillet** — sweep a profile along a path; round a corner.
- **Move, Scale, Flip** — with snap, inference and exact measured input.
- **Tape Measure & guides** — guide points and lines that every tool snaps
  to, Push/Pull included (stop a face exactly at a guide's height).
- **Eraser, Hide/Unhide, Invert Selection, Intersect Faces.**
- **Solid tools** — Outer Shell, Union, Subtract, Trim, Intersect, Split.
- **Section planes** — live cuts with section fill.
- **Groups & components** — isolate geometry, move / explode / edit as a
  unit, and **copy/paste** with a solid, textured preview under the cursor;
  pasted component copies share their definition. **Paste in Place**
  (Ctrl+Alt+V) drops the copy exactly where it was taken — the way to move
  things into and out of groups without shifting them.
- **Rotate & Protractor** — plane inference with
  axis-coloured disc, 15° tick snapping near it, slope input as rise:run
  (`3:12`), rotate-a-copy (Ctrl), fold-axis by dragging, and angled guide
  lines that feed the snap engine; a click snapped to a point rotates by the
  exact angle to it.
- **Display styles** — Default, Architectural (textures on white), Shaded,
  Hidden line, Monochrome, Wireframe and X-ray; scenes remember their
  style and the sheet composer renders each viewport in any of them.
- **Curved solids** — soft edges: smooth cylinders, curved-surface
  selection, view-dependent profile/silhouette edges.
- **Materials** — solid color per face and **textures**
  (planar projection with real-world tile size), applied with a Paint tool —
  with a **named material registry**: paint keeps identity, edit-and-restamp
  updates every use, Model Info reports quantities per material, and exports
  carry the real names.
- **Dimensions & leader texts** — static annotations with hidden-line
  occlusion and styles; texts select by their glyphs, move with the anchor
  pinned, and edit on double-click. Both come in from `.skp` files.
- **Side tray** — Entity info, Layers, Scenes, Materials (213 RAL colours and
  a textured library at real size), **Components** (scale figures, furniture,
  trees, vehicles, your own face-me PNGs), Dimension style.
- **`.skp` import** — open `.skp` files natively (double-click too), every
  era from classic 2013–2020 to current 2021+, with materials, textures,
  per-side face materials, translucency, layers, scenes, dimensions and
  leader texts. Pure Python and offline — powered by
  [OpenSKP](https://github.com/iamahsanmehmood/openskp) (see
  [Acknowledgements](#acknowledgements)). There is no `.skp` export: to take
  a model to another program, export COLLADA `.dae`, OBJ or glTF.
- **Files** — native `.fm` save/open, with legacy `.igz` support (self-contained: textures travel inside
the document), **import STL (with principal-plane or advanced all-surface
  coplanar merging), OBJ
  and COLLADA `.dae`**, **export STL, OBJ,
  COLLADA and glTF/GLB** (glTF with PBR materials and geolocation; STL
  goes to a slicer as is — dedicated 3D-printing tools are planned for the
  future).
- **Layers & Scenes** — visibility/lock tags (plans emerge from one model)
  and saved views (camera + per-layer visibility), both imported from `.skp`.
- **BIM tagging + IFC export** — tag freeform geometry with IFC classes
  (walls, slabs, columns, ...); tagged objects export to `.ifc` with honest
  quantities (areas always; volumes only when the object is watertight) —
  the bridge to [IngePresupuestos](https://ingepresupuestos.com) quantity
  takeoff.
- **Geo-referencing** — UTM datum, web basemap tiles, 3D terrain (DEM),
  traced geo-paths with a live longitudinal profile, survey-point CSV import
  (total station / GPS), and photogrammetric mesh import (WebODM / ODM).
- **Sheet composer** — scaled viewports of the model on paper sheets (each
  in any display style), exact vector hidden-line rendering with three pen
  weights and section poché, numbered view titles, section marks (where
  «Corte A-A» was taken), model-anchored dimensions (chains with a stacked
  total, level marks that read the point's height), detail callouts,
  title block, vector PDF export, DXF with one layer per line class.
- **Rust modeling commands and plugins** — use the [v1 API](docs/formo-api.md)
  for headless recipes, CLI, MCP and workbench transactions. Start new
  plugin commands with the [Rust WASM SDK](docs/formo-plugin-api.md).
- **Legacy desktop extensions** — the Python host still discovers tools
  in the plugins folder during migration. Reference plugins ship
  with the app: **Model Info** (model statistics), a **Python Console**
  (live scripting over the open document, undo-integrated), **Solid
  Inspector**, and two AI plugins — an in-app **AI Assistant** (chat that
  models for you; Groq/Claude/GPT/Gemini/OpenRouter/DeepSeek/local Ollama)
  and an **AI Bridge** (drive the live document from Claude Code/Desktop
  or any MCP client: Python recipes, or named tools for clients that allow
  no code — scene info, layers, scenes, camera, selection, materials,
  sheet renders, open/save/import/export). Every AI action is one
  transactional undo step. The bridge also runs **without a window**
  (`formo --headless --ai-bridge --open Casa.fm`, or for short
  `formo --server Casa.fm`) for automation, and documents can be saved
  as **plain JSON** for clean Git diffs — see
  [docs/ai-bridge.md](docs/ai-bridge.md). The [Python reference](docs/plugins.md)
  documents existing extensions. Its APIs and dynamic overrides have no
  compatibility guarantee.
- **Undo/redo** — every edit is a single atomic step (console scripts
  included).

![Sheet composer: a real ornamental-fountain sheet — front view, 3D, plan and section at 1:40, with dimensions, labels, a reference photo and the title block](docs/images/laminas.jpeg)

## Planned

Contour lines from terrain · reference axes, room labels and numbered
legends on sheets · DWG/DXF (with [IngeCAD](https://ingecad.org)) ·
IFC import · extension manager UI · Flathub packaging.

## Why FORMO · 方墨

There was no good native 3D modeller for the civil engineer who works on
Linux: the usual tools have no Linux build, or are hard to learn. FORMO · 方墨 is
that missing tool: Linux-first, in Spanish, free software, and designed around the real workflow
of *tracing over a georeferenced site and tagging what you draw for takeoff*.

## Stack

Deliberately minimal — heavy dependencies arrive only when a feature needs them.

| Layer | What we use |
|-------|-------------|
| UI | **PySide6 6.11** (Qt 6) |
| Modeling core | The Python host loads the compiled `formo_core` extension. Native Rust hosts link the same crate directly. Building from source requires the Rust toolchain. |
| 3D rendering | Qt's bundled OpenGL (`QOpenGLShaderProgram` / `QOpenGLBuffer` / VAO), GLSL 3.30 Core |
| 3D math | `QMatrix4x4` / `QVector3D` (QtGui) — **no NumPy** |
| Vertex packing | `array` (Python stdlib) |
| Snapping / inference | custom (`core/snap.py`) |
| Tests | pytest |

## Quick start (developers)

```bash
python3 -m venv venv
source venv/bin/activate          # Linux / macOS
# .\venv\Scripts\activate         # Windows
python -m pip install -r requirements.txt maturin
maturin develop --release -m rust/formo_core/Cargo.toml
python main.py
```

Developed on **Python 3.14** (3.11+ should work). Run the tests with
`python scripts/pytest_batches.py -m "not slow" tests` (see
[CONTRIBUTING.md](CONTRIBUTING.md#tests-and-ci)).

## Contributing

Contributors from anywhere are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md)
and [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md). All code, comments and commit
messages are in **English**; the UI speaks Spanish, English, Brazilian
Portuguese, Simplified Chinese, Italian, Indonesian, French, German, Polish,
Russian, Vietnamese, Lao, Thai, Japanese, Korean, Ukrainian, Arabic, Bulgarian,
Traditional Chinese and Turkish (translations are one
JSON file each under `i18n/`).

Turkish users can start with the skippable workspace guide; layouts remain
available under Window > Workspace. See [Turkish localization](docs/turkish-localization.md)
for the IFC display-label boundary, scope and validation evidence.

## License

[GPL-3.0-or-later](LICENSE) — the same copyleft family as Blender, FreeCAD and
PrusaSlicer. You are free to use, study, modify and redistribute FORMO · 方墨,
provided derivative works stay under the same license.

## En español

**FORMO · 方墨** (se lee *in-je-TRA-so*: *inge*niería + *trazo*) es un
modelador 3D libre para arquitectura,
ingeniería y diseño 3D, **hecho nativo para Linux** — donde casi no
hay CAD para nuestra carrera ni para quien diseña en 3D. Es freeform en el núcleo (trazás lo que quieras,
como dibujando a mano) con una capa **BIM opcional** planeada encima: taggeás la
geometría como `IfcWall` / `IfcSlab` / `IfcColumn`, exportás a IFC y cerrás el
loop **modelar → taggear → metrar → presupuestar** junto a
[IngePresupuestos](https://ingepresupuestos.com).

**Ya funciona de punta a punta:** dibujás (línea, rectángulo, círculo, arco,
polígono), extruís con push/pull hermético grado-BIM, hacés muros con espesor
(offset), movés, agrupás, pintás con colores y texturas, acotás, y exportás a
STL/OBJ. **Abre archivos `.skp` de forma nativa** (con doble clic),
de cualquier época (clásico 2013–2020 y actual 2021+), gracias a
[OpenSKP](https://github.com/iamahsanmehmood/openskp). En
desarrollo temprano, respaldado por ~870 tests. Software libre GPL-3.0, hecho
en Perú. Más en [docs/](docs/).

---

*FORMO · 方墨 is an independent project, written from scratch and not affiliated
with any other software vendor; the file formats it reads belong to their
respective owners. FORMO · 方墨 es un proyecto independiente, escrito desde cero y
sin relación con otros fabricantes de software; los formatos de archivo que lee
pertenecen a sus respectivos dueños.*
