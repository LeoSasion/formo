# FORMO · 方墨 roadmap

[中文实施路线图](docs/workbench-rust-migration.md) · [进度与证据](docs/workbench-rust-migration-progress.md) · [架构和当前宿主](docs/architecture.md) · [开源复用目录](docs/rust-open-source-reuse.md)

## Current direction

FORMO is an offline 3D modeller for drawing, organising building elements
and deriving quantities. Free geometry remains editable with or without
BIM metadata. Development is moving to one Rust model kernel, one document
and one transaction history per session.

### Immediate priorities

1. **[Committed events and subscriptions](docs/formo-api.md#观察器投递与恢复).** The [revision journal](docs/formo-api.md#按版本读取已提交的变更)
   supports scoped reads, bounded replay and explicit gaps. The desktop
   runs [read-only Rust observers](docs/formo-plugin-api.md#只读模型观察器) off the
   transaction path. CLI and MCP clients can query the same pages. The
   desktop delivers [six transient topics](docs/formo-plugin-api.md#桌面瞬时观察器)
   from the active pane. [Document observers](docs/formo-plugin-api.md#桌面文档生命周期)
   receive scoped attachment and end notifications. Native MCP clients can
   [subscribe to revision hints](docs/formo-api.md#mcp-修订通知) and replay changes.
   [Definition filters](docs/formo-api.md#按组件定义追踪变化) cover geometry, membership and placement changes.
   [Scoped dependency keys](docs/formo-api.md#读取摆放的间接依赖) cover ancestor placements,
   shared owners, materials and layers. The bound MCP reader now waits for
   external edits without blocking the workbench. Check cancellation and
   recovery during long-running work. The [milestone review](docs/rust-stage-review.md)
   covers subscription invalidation, implicit layers and assignment changes.
2. **[Geometry and spatial queries](docs/formo-api.md#空间查询的身份与边界).** Reuse the kernel's shared definitions,
   snapping, sections and indexes. [Ordered hits and nearest surfaces](docs/formo-api.md#多命中射线与最近表面)
   now return occurrence paths and optional mesh handles. [Plane sections
   and adjacency](docs/formo-api.md#任意平面剖切与局部邻接) expose original graph references.
   [Point classification](docs/formo-api.md#点与实体的关系) reports the relation to each solid.
   [Pairwise intersections](docs/formo-api.md#原边构造线和面求交) retain point contacts, closed spans
   and coplanar regions with holes. [Feature reports](docs/formo-api.md#批量几何特征)
   reuse local analysis per verified definition and orientation. Workbench
   [dimension endpoints](docs/formo-api.md#保留尺寸端点) follow supported edits,
   instance forks, history replay and verified FM snapshots. A shared part
   with no provable successor keeps its dimension endpoint fixed. Native
   standalone documents still reject dimensions.

### P0 foundations

1. **Public topology editing.** The [Rust SDK](docs/formo-plugin-api.md)
   supports local edits on independent groups, a selected instance or
   [a counted shared definition](examples/model/component-topology.json).
   FM preserves a bounded history of splits, merges and private forks.
   [Sparse edge and face properties](docs/formo-api.md#原始边和面属性) support
   scoped reads, edits and file round trips for named solid paints and layers.
   Extend these paths to nested edits, profile conversions and native dimensions. Preserve
   open surfaces, holes, loose edges, non-manifold junctions and shared definitions.
2. **Custom interactive tools.** Build on the public wall tool. Keep picking,
   inference, numeric input, handles and previews separate from the final
   [model command](docs/formo-api.md). Run the same algorithm from the
   desktop, CLI and MCP. The desktop discards stale confirmations on
   focus loss, session changes, revocation or unload. The [survey grid](rust/plugins/survey/src/lib.rs)
   supplies independent pick and snap candidates through the same event path.

Both priorities depend on explicit execution contracts, scoped grants,
bounded plugin work and recoverable data migrations. Official extensions
and external developers use the same public Rust interfaces. JSON carries
ordered data and transactions. Rust is the only plugin language. The live
Python host still supports features in transition. Retire these dependencies
as the native path passes behavior, file, history and performance checks.
There is no separate modeling language on the roadmap.

### Next work

- [Viewport image types](docs/viewport-presentation.md) now have [offline framing and resource tests](benchmarks/results/reuse/sdk-viewport-1/README.md).
  The [continuous session](docs/viewport-presentation.md#持续视口会话) now coalesces camera updates
  and checks scene reuse, frame order and resource limits [offline](benchmarks/results/reuse/sdk-stream-1/README.md).
  Keep actual capture and compositing separate from this milestone. Defer renderer development,
  external AI services, UI work and specialist solar analysis.
- Keep the basic modeling viewport built in. Plan [replaceable Rust render plugins](docs/render-plugins.md)
  with shared material and lighting data. Verify provider changes and failure recovery
  offline before implementing an official renderer through the public SDK.
- Leave advanced curves and surfaces until the main project is complete.
  Protect existing curve identities, arcs, paths and analytic data throughout.
- Extend the [tested versioned records](docs/formo-api.md#版本化记录与依赖)
  and [recovery cases](tests/test_formo_record_versions.py) to background
  cancellation and file write failures. Expand the tools, analysis and service
  APIs against the [existing functionality checklist](docs/formo-plugin-api.md#按旧功能推进).
- Continue native document support, incremental reads, resource management
  and multi-part BIM and exchange workflows. Reuse verified crates through
  `formo_core`. The [source audit](docs/rust-source-audit.md) records adoption limits.
- Measure each change on the same inputs and build profile. Follow the
  [performance rules](AGENTS.md#performance-optimization) for equal trial
  counts, fastest valid whole samples and the last-round 15% threshold.
  Finish correctness and compatibility verification independently.

## Historical product notes

These are earlier release notes and issue references from the 0.5.8
roadmap, proposed by Félix ([#364](https://github.com/ingelibre/ingetrazo/issues/364)).
They document feature requests and past measurements. They do not set
current release dates, architecture, plugin contracts or priorities.

### Version 0.5.8

See the [release notes and downloads](https://github.com/ingelibre/ingetrazo/releases/tag/v0.5.8). The main changes:

- **Extension Manager** inside the app: browse the catalog, install, update, disable and uninstall.
- **Units** for the whole document (metric and imperial), chosen at startup and in a units panel.
- **Model Browser** (outliner): nest groups by dragging, lock and isolate them, manage section planes ([#490](https://github.com/ingelibre/ingetrazo/issues/490), [#549](https://github.com/ingelibre/ingetrazo/issues/549)). *Views and sheets* in the sheet composer; Solid Inspector that repairs problems one by one.
- **Performance:** drawing inside big groups, push/pull and terrain work several times faster.
- **Push/Pull** shows the real result while you drag, also when pushing inwards.
- Many inference and tool fixes, French, German, Chinese, Polish, Indonesian and more translations.
- **Large models** are saved in a new format that opens 3× faster and is a third of the size; older versions can't open it, so share big models with people who have updated.

### Earlier performance goals

The 0.5.8 plan compared these estimates against the targets of that period. Current [measured series](benchmarks/results/reuse/README.md) specify the operation and environment.

| What you do | 0.5.8 estimate | Target |
|---|---|---|
| Draw or edit inside a large group | ~0.7 s per edit | under 0.15 s |
| A normal push/pull | 0.6–1.3 s | under 0.3 s |
| Push/pull on terrain | 16–24 s | 1–3 s |
| Push/pull of one very large face (hundreds of m²) | minutes | seconds |
| Open a model with millions of faces | tens of seconds and several GB of memory | a fraction of that |

### Earlier requests by area

**Geometry engine (coplanar faces):** faces on the same plane that should merge sometimes end up stacked or rebuilt wrongly — [#356](https://github.com/ingelibre/ingetrazo/issues/356), [#519](https://github.com/ingelibre/ingetrazo/issues/519), [#537](https://github.com/ingelibre/ingetrazo/issues/537), [#538](https://github.com/ingelibre/ingetrazo/issues/538).

**Drawing and inference fixes:**
[#539](https://github.com/ingelibre/ingetrazo/issues/539) (snaps to geometry removed by Undo/New) · [#540](https://github.com/ingelibre/ingetrazo/issues/540) (arrow lock after a typed length) · [#543](https://github.com/ingelibre/ingetrazo/issues/543) and [#545](https://github.com/ingelibre/ingetrazo/issues/545) (rectangle plane) · [#544](https://github.com/ingelibre/ingetrazo/issues/544) (a rule beats *On edge*) · [#546](https://github.com/ingelibre/ingetrazo/issues/546) (*On axis* inference) · [#389](https://github.com/ingelibre/ingetrazo/issues/389) (long thin rectangles) · [#407](https://github.com/ingelibre/ingetrazo/issues/407) (push/pull and the origin) · [#384](https://github.com/ingelibre/ingetrazo/issues/384) (section marker snaps)

**Tools:** [#541](https://github.com/ingelibre/ingetrazo/issues/541) (Intersect Faces with everything selected) · [#542](https://github.com/ingelibre/ingetrazo/issues/542) (`x5` multiplier) · [#305](https://github.com/ingelibre/ingetrazo/issues/305) (`Ns` rebuilds the last circle) · [#254](https://github.com/ingelibre/ingetrazo/issues/254) (dimension consistency) · [#408](https://github.com/ingelibre/ingetrazo/issues/408) (paint bucket / materials tab) · [#426](https://github.com/ingelibre/ingetrazo/issues/426) / [#429](https://github.com/ingelibre/ingetrazo/issues/429) (imported images on faces) · [#420](https://github.com/ingelibre/ingetrazo/issues/420) (very small pieces) · merge coplanar faces ([#488](https://github.com/ingelibre/ingetrazo/issues/488)) · move a single vertex ([#311](https://github.com/ingelibre/ingetrazo/issues/311), [#531](https://github.com/ingelibre/ingetrazo/issues/531)) · join line segments ([#372](https://github.com/ingelibre/ingetrazo/issues/372)) · smooth shading across soft edges ([#131](https://github.com/ingelibre/ingetrazo/issues/131), [#347](https://github.com/ingelibre/ingetrazo/issues/347)) · totals for a multiple selection in Entity Info ([#274](https://github.com/ingelibre/ingetrazo/issues/274), PR [#524](https://github.com/ingelibre/ingetrazo/issues/524)) · texture position and size on faces ([#318](https://github.com/ingelibre/ingetrazo/issues/318), [#460](https://github.com/ingelibre/ingetrazo/issues/460), [#447](https://github.com/ingelibre/ingetrazo/issues/447))

**Navigation:** choose which mouse button orbits and which pans ([#231](https://github.com/ingelibre/ingetrazo/issues/231), [#373](https://github.com/ingelibre/ingetrazo/issues/373), [#422](https://github.com/ingelibre/ingetrazo/issues/422); PRs [#467](https://github.com/ingelibre/ingetrazo/issues/467), [#525](https://github.com/ingelibre/ingetrazo/issues/525)), field of view ([#526](https://github.com/ingelibre/ingetrazo/issues/526)), orbit around the selection ([#381](https://github.com/ingelibre/ingetrazo/issues/381)), previous / next view ([#282](https://github.com/ingelibre/ingetrazo/issues/282)), trackpad pinch-to-zoom on macOS ([#248](https://github.com/ingelibre/ingetrazo/issues/248), [#453](https://github.com/ingelibre/ingetrazo/issues/453)).

**File exchange:** STL exported at the wrong scale ([#513](https://github.com/ingelibre/ingetrazo/issues/513)), DWG import that freezes ([#401](https://github.com/ingelibre/ingetrazo/issues/401), [#491](https://github.com/ingelibre/ingetrazo/issues/491)), DXF export ([#428](https://github.com/ingelibre/ingetrazo/issues/428)), sheets and elevations to DWG/DXF ([#88](https://github.com/ingelibre/ingetrazo/issues/88), [#118](https://github.com/ingelibre/ingetrazo/issues/118)).

**Sheets:** [#260](https://github.com/ingelibre/ingetrazo/issues/260) (lines and ground line) · units of sheet dimensions ([#403](https://github.com/ingelibre/ingetrazo/issues/403), PR [#405](https://github.com/ingelibre/ingetrazo/issues/405)) · section line weights ([#195](https://github.com/ingelibre/ingetrazo/issues/195)) · sections with a limited depth, in the viewport and on sheets ([#451](https://github.com/ingelibre/ingetrazo/issues/451)) · composer navigation like the model view ([#83](https://github.com/ingelibre/ingetrazo/issues/83)).

**Layers:** colour by layer ([#120](https://github.com/ingelibre/ingetrazo/issues/120), PR [#442](https://github.com/ingelibre/ingetrazo/issues/442)), multi-select and sorting in the Layers panel ([#281](https://github.com/ingelibre/ingetrazo/issues/281)), an optional active layer ([#302](https://github.com/ingelibre/ingetrazo/issues/302)) — reviewed together with the interface contest.

**AI assistant:** provider fixes ([#517](https://github.com/ingelibre/ingetrazo/issues/517)), more settings ([#339](https://github.com/ingelibre/ingetrazo/issues/339)) and a way to turn it off completely for people who don't use it ([#456](https://github.com/ingelibre/ingetrazo/issues/456)).

### BIM by discipline

The core stays a free-form modeller for everyone; BIM is an **optional layer of tags** on top of what you draw, and it feeds IFC and quantity take-off. The order matters:

1. **One common BIM API for extensions** — how a wall, a slab or a window is tagged, which properties it carries and how its quantities are computed. Any extension that tags this way gets correct IFC and take-off for free, so tools from different authors fit together instead of each inventing its own. The resource-library work in PR [#412](https://github.com/ingelibre/ingetrazo/issues/412) is a starting point.
2. **A small project from end to end** — a real little house (walls, a slab, a door, a window) going all the way from FORMO · 方墨 to IFC to a correct budget in IngePresupuestos. It proves the idea and shows what the API is missing.
3. **Structures** ([#204](https://github.com/ingelibre/ingetrazo/issues/204)): grids, columns, beams, slabs, concrete and steel quantities, and reinforcement as IfcReinforcingBar ([#495](https://github.com/ingelibre/ingetrazo/issues/495)).
4. **Architecture** (walls, openings, slabs, roofs, stairs) and **doors and windows** as discipline tools built on that API — community extensions are very welcome here, and some are already exploring it (PR [#430](https://github.com/ingelibre/ingetrazo/issues/430), to be published in the catalog). MEP systems ([#307](https://github.com/ingelibre/ingetrazo/issues/307)) and levels / floor plans ([#310](https://github.com/ingelibre/ingetrazo/issues/310)) fit best as extensions on the same API.
5. **Common building blocks** extensions keep asking for: section hatches by material or layer, plan views tied to levels, an API for curves and soft edges.

### Rendering

The 0.5.8 workflow prepared scenes for the user's Blender installation.
The Render tab offered Cycles and EEVEE, daylight from the Shadows panel,
overcast and night settings, point lights, spotlights, material finishes
and a live draft that followed the camera. The viewport supported sun
shadows by place, date and time. The [current plan](docs/render-plugins.md)
allows multiple rendering providers.

The original rendering requests included the following features.

- **Render materials** ([#194](https://github.com/ingelibre/ingetrazo/issues/194)): reflection, metalness, transparency, relief and own light (emission) per material, starting from today's finishes.
- **Render lights as model objects** ([#205](https://github.com/ingelibre/ingetrazo/issues/205)): selecting and deleting them already works; moving them with Move (M) is next.
- **Where images go** ([#244](https://github.com/ingelibre/ingetrazo/issues/244)): choose the output folder before rendering and open it from the app.
- **Image export with a transparent background**, keeping the shadows ([#100](https://github.com/ingelibre/ingetrazo/issues/100)) — for presentation boards.

Good candidates for **extensions** ([#225](https://github.com/ingelibre/ingetrazo/issues/225), [#331](https://github.com/ingelibre/ingetrazo/issues/331)): batch renders from the scenes, walkthrough videos, 360° panoramas, other render engines.

### Interface

The **interface contest** ([#299](https://github.com/ingelibre/ingetrazo/issues/299)) takes proposals until **15 November**; voting runs **16–30 November**, and the winning ideas are implemented after that. Until then the known interface is kept stable — changes to menus, toolbars and panels go through discussion first.

### Platforms

- **Windows:** code signing in progress, so the installer and the installed program stop being flagged by antivirus software ([#162](https://github.com/ingelibre/ingetrazo/issues/162)).
- **macOS:** builds for Apple Silicon and Intel; signing needs an Apple developer account, until then a guide for the first launch (Gatekeeper) on the website ([#317](https://github.com/ingelibre/ingetrazo/issues/317)).
- **Linux:** Flatpak (updates itself), AppImage, tarball and Snap.
- **Updates:** a notice inside the app when a new version is out, for Windows, macOS and AppImage ([#250](https://github.com/ingelibre/ingetrazo/issues/250)).
- **Known problems we are working on:** Flatpak not starting on some systems because of fonts ([#279](https://github.com/ingelibre/ingetrazo/issues/279), [#499](https://github.com/ingelibre/ingetrazo/issues/499)) · a broken display on some NVIDIA laptop GPUs ([#406](https://github.com/ingelibre/ingetrazo/issues/406)) · tooltips on HiDPI screens ([#444](https://github.com/ingelibre/ingetrazo/issues/444)) · Linux ARM64 builds ([#127](https://github.com/ingelibre/ingetrazo/issues/127)).

### Ideas without a date

Point clouds ([#421](https://github.com/ingelibre/ingetrazo/issues/421)) · SubD tools — a community extension is on its way ([#388](https://github.com/ingelibre/ingetrazo/issues/388)) · steel profiles and steel framing ([#397](https://github.com/ingelibre/ingetrazo/issues/397)) · contour lines · easier blue-axis inference in every camera position · composer: grid bubbles, numbered tags with a legend table, room labels, vertical title block · booleans · broader STEP export beyond current native coverage ([#532](https://github.com/ingelibre/ingetrazo/issues/532)) · IFC import ([#129](https://github.com/ingelibre/ingetrazo/issues/129)) · more formats for the current headless CLI ([#303](https://github.com/ingelibre/ingetrazo/issues/303)) · Windows Explorer thumbnails for .igz ([#522](https://github.com/ingelibre/ingetrazo/issues/522)) · a start window with recent files · a 3D/AR viewer from GLB ([#396](https://github.com/ingelibre/ingetrazo/issues/396)).

### Former exclusions

- **Mobile / iPad app:** FORMO · 方墨 needs desktop OpenGL and mouse-and-keyboard. A community web version ([#390](https://github.com/ingelibre/ingetrazo/issues/390)) is being explored independently.
- **Kernel rewrite.** This exclusion was superseded by the production Rust migration above.
- **Running plugins written for other modellers:** not planned. The most-requested tools from those plugin lists (bounding box, bend, unfold, components from groups) become built-in tools or extensions instead.
