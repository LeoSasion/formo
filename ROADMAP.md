# FORMO · 方墨 roadmap

[中文实施路线图](docs/workbench-rust-migration.md) · [进度与证据](docs/workbench-rust-migration-progress.md) · [架构和当前宿主](docs/architecture.md) · [开源复用目录](docs/rust-open-source-reuse.md)

## Current direction

FORMO is an offline 3D modeller for drawing, organising building elements
and deriving quantities. Free geometry remains editable with or without
BIM metadata. Development is moving to one Rust model kernel, one document
and one transaction history per session.

### FORMO 0.1.0 Alpha for Windows x64

Feature work froze at M28 (`ff618e3c`). The release target is an offline,
Python-free Rust desktop for basic architectural modeling. Fix verified
blockers in startup, stability, responsiveness, file integrity, references,
permissions and the primary edit/save workflow. Document safe refusals in
the [release notes](docs/standalone-release.txt). Rank new features and
optional tuning after Alpha using feedback.

Review the full change, pass the PR checks and verify the merge. Build the
[release candidate](docs/locales/en/rust-standalone.md#verify-a-standalone-candidate)
from a clean revision with matching source and checksums. Track extracted
desktop runs, input replay, headless checks and a clean offline Windows test
separately in the [integration log](docs/rust-stage-review.md#alpha-集成审查).
A source merge does not authorize distribution. Confirm the version, channels
and files before any tag, public download or store upload.

### Standalone desktop milestones

[M3 and M4](docs/locales/en/rust-standalone.md) have a local Windows preview.
The packaged desktop and CLI agree on the sample building. Repeat the
[desktop acceptance run](docs/rust-stage-review.md) on a clean machine.
Use the existing workbench and viewport to build a small architectural model
without a Python service, interpreter or PyO3 module. Verify edits, atomic
failure, undo, redo, saving, closing, reopening and continued editing in the
actual application. Keep the service available for unverified workflows.
Prioritize blockers and visible stalls. Defer low-impact optimization.

The local [Windows x64 baseline](docs/rust-stage-review.md#m4-windows-x64-独立候选包) is `64afef6f`. We verified its
checksums, examples and extracted executables. Keep clean-machine acceptance
open until tested independently. Subsequent work on [free modeling](docs/locales/en/rust-standalone.md#draw-a-window-on-a-solid)
now supports multiple rectangular openings in an independent block. A
[viewport replay](rust/formo_workbench/src/desktop_replay_window.rs) draws
the profile, extrudes it, divides a visible side, pushes through, moves a
rim, undoes, redoes and edits after reopening. Track the extracted desktop,
plugin, preset wall and [recipe](examples/model/free-window.json) separately.
The [single-opening package](docs/rust-stage-review.md#windows-独立发行程序复核)
passed the desktop sequence across two processes. The [two-window case](examples/model/two-windows.json)
adds a second opening to the same face and checks each width after reopening.
The [enhanced package](docs/rust-stage-review.md#双窗与壁龛的-windows-发行程序) resumes a
[recessed panel](examples/model/window-niche.json) after reopening.
The [continuous edit](docs/locales/en/rust-standalone.md#edit-one-continuous-perimeter)
now runs in a [desktop input replay](rust/formo_workbench/src/desktop_replay_room.rs).
It raises an offset band, cuts a window and a floor-level passage on adjacent
sides, then adjusts both widths before and after reopening. A
[Rust example](rust/formo_cli/examples/connected_room.rs) records the current
picks for a single atomic recipe. Two fresh processes of the
[Windows preview](docs/rust-stage-review.md#同一墙圈的-windows-发行程序) passed the full sequence.
[Subdivided boundaries](docs/rust-stage-review.md#已有分点的局部接合) also pass desktop replay and cross-host checks.
Reuse straight splits on a visible face, keep the floor segments and stop
linked moves before a fixed vertex. Extend these operations to other profiles
and work planes while protecting object boundaries, layers, paint and dimensions.

Face division now uses original loop adjacency and visible surface picks
on multi-face objects. The [inclined panel](examples/model/join-wires.json)
exercises crossings, T junctions and collinear wires in a single edit. Test
both shared and independent components, mirrored placements, dimension
anchors and failed writes. The [sloped profile](examples/model/raised-profile.json)
combines a closed polygon and a local pull. Check visibility on picked and
typed corners. The [multi-panel checks](docs/rust-stage-review.md#多分区按局部环推拉)
exercise separate lifts and recesses on one object, including sweep
clearance, holes and loose edges. [Local build `79d65a7c`](docs/rust-stage-review.md#多分区发行验证)
passed that sequence across two Windows processes. [Through cuts](docs/rust-stage-review.md#面内轮廓推到连通对面) now support
a single interior loop with a verified, connected opposing face.
[Continued pulls](docs/rust-stage-review.md#沿现有侧壁修改深度) follow the stored
seam when adjusting a raised or recessed cap, even across file reloads.
[Sliding a polygonal opening edge](docs/rust-stage-review.md#斜板孔环联动)
keeps the opposite loop, floor seams and attached dimensions. [Preview `c421f2f6`](docs/rust-stage-review.md#孔环联动发行验证)
passed the sloping panel sequence in four Windows processes. Verify picks
on both skins, interrupted drags and ambiguous snaps.

The [panel stroke](examples/model/span-panels.json) crosses two existing
seams in a single edit. Use the visible path on the desktop or supply the
ordered faces to the shared Rust command. [Input replay](rust/formo_workbench/src/desktop_replay_inset.rs)
divides a single inclined sheet into nine regions, including another
stroke after reopening. [Preview `217290f7`](docs/rust-stage-review.md#跨分区发行验证)
passed both cuts in separate Windows processes. Typed decimal distances
now match the plugin in the inclined opening test.
Preserve explicit batch construction.
[Local pulls](docs/formo-api.md#从已有分割边推拉一个面) can lift a corner, an edge
cell or the center of a divided sheet. The [inclined grid](examples/model/inclined-grid.json)
retains each four-way crossing and can be adjusted after reopening.
[Preview `33cd70f0`](docs/rust-stage-review.md#九格分区发行验证) passed the center lift,
reopening, adjustment and corner lift with a base across three Windows processes.
[Strokes through existing junctions](docs/rust-stage-review.md#共面分割穿过已有交点)
passed desktop input replay, including a triangular lift after reopening.
[Sliding a divider](docs/rust-stage-review.md#连续分界移边) preserves both
crossings, paint and attached dimensions. Input replay covers two slides,
a center lift and reopening. [Preview `29cbfb81`](docs/rust-stage-review.md#多段移边与共点分割发行验证)
passed both workflows across four Windows desktop processes.
[Adjacent pulls](docs/rust-stage-review.md#相邻高低分区) now share the common wall
and preserve independently adjustable heights across a reload.
[A second pull can finish level](docs/rust-stage-review.md#相邻分区等高连接)
with the first and leave both caps editable. [Preview `5e41ff11`](docs/rust-stage-review.md#共墙推拉发行验证)
passed both workflows across four Windows desktop processes.
[Independent seams](docs/rust-stage-review.md#多条独立接缝) support a row of raised panels,
including a middle panel meeting both neighbors and moving separately after
reopening. [Shared corners](docs/rust-stage-review.md#多条接缝共用角点) now cover
diagonal contact, adjoining seams, L and T junctions and further pulls on the
same building after a save. [Linked moves](docs/rust-stage-review.md#联动移动和闭合边线成面)
now cover a vertex, one segment and a raised face on that building. Closed
wire objects can form a face with holes after moving an edge and reopening.
[Preview `5b0523ec`](docs/rust-stage-review.md#联动与成面发行验证) passed five
ordinary Windows sessions. The same room still permits window resizing.
[Fractional rotation](docs/rust-stage-review.md#斜向摆放与继续绘制) around X, Y and Z
now keeps shared geometry, local pulls and attached dimensions intact.
[Preview `bf0c505b`](docs/rust-stage-review.md#三格与旋转发行验证) covers the row and
rotated copy across four ordinary Windows processes.
Retest the [rotated copy](examples/model/oblique-placement.json) after each
transform change. [Directed rotation](examples/model/directed-rotation.json) also
accepts a world vector and keeps the original extrusion direction.
[Work-plane rectangles](examples/model/inclined-profile.json) passed desktop
replay from an empty document through saving and pulling the reopened sheet.
[Preview `1348853d`](docs/rust-stage-review.md#斜面矩形与旋转发行验证) also passed
four separate Windows sessions for drawing, rotating and extruding on a slope.
[Local scaling](docs/rust-stage-review.md#单件局部缩放) passed replay and file checks
for orientation, dimensions and further edits. [Preview `d2bd5265`](docs/rust-stage-review.md#缩放发行验证)
also passed a scale, save and centered resize across two Windows processes.
[Preview `f9428196`](docs/rust-stage-review.md#共角推拉发行验证) passed five ordinary
Windows sessions for shared corners on the connected building and inclined grid.
[M28](docs/formo-api.md#接平和交换高低) lets supported adjoining panels
meet and cross levels while retaining their references and physical finishes.
The [inclined grid](examples/model/inclined-grid.json) and the connected room
remain regression cases. Crossing the original support plane, cutting new
holes in joined step walls, advanced transforms, arrays, nested editing and
advanced UV tools are outside the Alpha commitment.

M5 connects public Rust plugins and modeling recipes to the open native
document. Build the preview with `-WithPlugins` to include seven optional
[SDK examples](docs/standalone-plugins.txt). Loading and write access are
separate opt-ins. Verify richer materials and file fidelity before expanding
the supported project set.

### Foundations for the desktop milestone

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
   shared owners, materials and layers. [Explicit event keys](docs/formo-api.md#按插件命名空间和活动层订阅) can track named plugin records, resource libraries and the active drawing layer. The bound MCP reader now waits for
   Observers receive external edits without blocking the workbench. [MCP cancellation](docs/formo-api.md#取消正在执行的-mcp-工具)
   guards publication. [Trusted entries and replay links](docs/formo-api.md#提交来源与历史关联)
   distinguish an original edit from undo and redo. [Operation IDs](docs/formo-api.md#断线后的提交确认)
   guard the last 64 keyed commits per open document. [Cooperative WASM checks](docs/formo-plugin-api.md#执行中的取消)
   interrupt long observer and command exports. Keep observers read-only and
   protect against observer feedback loops. The [milestone review](docs/rust-stage-review.md)
   covers subscription invalidation, implicit layers, assignment changes,
   desktop retries, message boundaries and cancellation under load.
2. **[Geometry and spatial queries](docs/formo-api.md#空间查询的身份与边界).** Reuse the kernel's shared definitions,
   snapping, sections and indexes. [Ordered hits and nearest surfaces](docs/formo-api.md#多命中射线与最近表面)
   now return occurrence paths and optional mesh handles. [First-hit rays](benchmarks/results/reuse/sdk-ray-handles-1/README.md)
   can return those references without counting occluded faces. [Snaps](docs/formo-api.md#捕捉原始边和顶点) can bind points to original edges and vertices in a nested occurrence. [Plane sections
   and adjacency](docs/formo-api.md#任意平面剖切与局部邻接) expose original graph references. [Scoped properties](docs/formo-api.md#由命中读取局部属性)
   cover the selected and adjacent original edges and faces.
   [Definition-wide property reads](docs/formo-api.md#原始边和面属性) also return
   original edge flags and assignments without sending positions or loops.
   [Skin diagnostics](docs/formo-api.md#按原始边界诊断面与边) identify duplicate faces, internal walls and edge problems once per source.
   [Point classification](docs/formo-api.md#点与实体的关系) reports the relation to each solid.
   [Pairwise intersections](docs/formo-api.md#原边构造线和面求交) retain point contacts, closed spans
   and coplanar regions with holes. [Feature reports](docs/formo-api.md#批量几何特征)
   reuse local analysis per verified definition and orientation. Workbench and native
   [dimension endpoints](docs/formo-api.md#保留尺寸端点) follow supported edits,
   instance forks and history replay. The workbench freezes an endpoint when
   no successor can be proven. Native readers verify version 1 bindings in
   [measured FM files](examples/model/measured.fm) and reject unverified input.
   [Measured profiles](examples/model/measured-slab.fm) retain their original
   boundary vertices during fill and extrusion, including holes and user splits.

### P0 foundations

1. **Public topology editing.** The [Rust SDK](docs/formo-plugin-api.md)
   supports local edits on independent groups, a selected instance or
   [a counted shared definition](examples/model/component-topology.json).
   FM preserves a bounded history of splits, merges and private forks.
   [Sparse edge and face properties](docs/formo-api.md#原始边和面属性) support
   scoped reads, edits and file round trips for named solid paints and layers.
   [Property-only edits](benchmarks/results/reuse/sdk-attribute-edits-2/README.md) share checked geometry
   and spatial projections across revisions.
   [Independent nested leaves](docs/formo-api.md#独立子件拓扑编辑) now preserve their original path.
   [Nested instance edits](docs/formo-api.md#独立编辑一个嵌套组件) also preserve sibling geometry.
   Extend these paths to profile conversions and native dimensions. Preserve
   open surfaces, holes, loose edges, non-manifold junctions and shared definitions.
2. **Custom interactive tools.** Build on the public wall tool. Keep picking,
   inference, numeric input, handles and previews separate from the final
   [model command](docs/formo-api.md). Run the same algorithm from the
   desktop, CLI and MCP. The desktop discards stale confirmations on
   focus loss, session changes, revocation or unload. [Cancellation](benchmarks/results/reuse/sdk-tool-cancel-1/README.md)
   reaches running tool and provider callbacks even when input is queued.
   The [survey grid](rust/plugins/survey/src/lib.rs)
   supplies independent pick and snap candidates through the same event path.
   [Queued movement](benchmarks/results/reuse/sdk-tool-motion-1/README.md)
   can be coalesced only when the tool and all its providers opt in.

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
