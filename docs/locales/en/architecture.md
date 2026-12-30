# FORMO · 方墨 architecture

[简体中文](../../architecture.md) · [Documentation](development.md)

FORMO uses one authoritative document and history per session. The current
host depends on the entry point. Use the [model contract](../../formo-api.md),
[public Rust SDK](../../formo-plugin-api.md) and [migration tracker](../../workbench-rust-migration-progress.md)
to check which operations are available.

## Execution and ownership

| Boundary | Current implementation | Responsibility |
| --- | --- | --- |
| Model protocol | [formo_api](../../../rust/formo_api/src/lib.rs) | Versioned commands, queries, results, units, object targets, revisions, errors and events. JSON recipes describe data and the transaction boundary. |
| Model kernel | [formo_core](../../../rust/formo_core/src/model/mod.rs) | Validate the requested operations against one document, resolve targets and batch references, stage edits, publish one atomic change and one history entry. A failed batch publishes nothing. |
| Native document | [Document](../../../rust/formo_core/src/model/document.rs) and [FM reader](../../../rust/formo_core/src/model/fm_input.rs) | Own native object IDs, placements, definitions, materials, layers, plugin records, history and file data for supported documents. Reject unsupported files before publishing a partial model. |
| Standalone Rust desktop | [Native project store](../../../rust/formo_workbench/src/native.rs), [command dispatch](../../../rust/formo_workbench/src/plugin_recipes.rs) and [tools](../../../rust/formo_workbench/src/plugin_tools.rs) | The current project owns a native document. Menu edits, recipes, tool confirmations and WASM calls use its revision and history. Observers read committed events. Closing the project retires its session. |
| Service workbench | [Document](../../../scripts/formo_workbench.py), [host adapter](../../../scripts/workbench_model_api.py) and [Rust bridge](../../../rust/formo_core/src/model/bridge.rs) | The transitional Python host owns the open scene and the existing undo stack. The compiled extension runs the shared model planner against that scene. A connected CLI or MCP client addresses that same session. |
| Entry points | [Native CLI and MCP](../../../rust/formo_cli/src), [Rust desktop](../../../rust/formo_workbench/src), [plugin host](../../../rust/formo_plugin_host/src) | Choose a session, enforce its grants, collect arguments and route commands. The desktop owns transient input and rendering state. Headless calls supply explicit arguments. |
| Plugin boundary | [Public Rust SDK](../../../rust/formo_plugin_api/src), [examples](../../../rust/plugins) | Rust plugins provide their own algorithms and tools. The WASM guest receives scoped values and returns data or edits. The host retains the document, permissions and history. |

The [Rust workspace](../../../rust/Cargo.toml) includes the protocol, SDK, plugin host, examples and CLI. Test `formo_core` and the [workbench](../../../rust/formo_workbench/Cargo.toml) separately. Each has its own manifest and lockfile. Both the kernel and SDK depend on `formo_api`. Neither depends on the other. The desktop and CLI link the kernel and plugin host. The Web client accesses a document through the service.

The [message reader](../../../rust/formo_api/src/message.rs) checks input bytes and duplicate keys while parsing JSON. The [MCP host](../../../rust/formo_cli/src/session.rs) reuses the parsed arguments and checks their compact encoding separately. A short exponent can expand during serialization. A raw frame and the model or plugin arguments must each fit within 1 MiB. Entry permissions, revision and cancellation checks still apply. See [request limits](../../formo-api.md#请求大小与解析).

The [native writer](../../../rust/formo_core/src/model/document/output.rs) sets the size limit for a saved snapshot. On open, the kernel checks the complete reconstructed file. Native FM requires an exact byte match. Only the supported Qt dialect permits [equivalent encodings](../../../rust/formo_core/src/jsondoc/proof.rs). Check [release limits](../../standalone-release.txt) before using an older project.

## Events, spatial queries and view state

The [standalone desktop](rust-standalone.md) uses the same journal and geometry queries as other native hosts.
The host validates a write or history replay before publishing its revision.
The [journal](../../../rust/formo_core/src/model/journal.rs) retains one record
per committed revision. The [observer host](../../../rust/formo_plugin_host/src/observer.rs)
delivers filtered pages outside that transaction. The desktop coalesces
wakeups and advances only after successful processing. CLI and MCP consumers
save their own cursors. Native MCP can [subscribe to a revision URI](../../formo-api.md#mcp-修订通知).
These hints can coalesce. Only the journal determines which transactions
are new. [Shared component events](../../formo-api.md#按组件定义追踪变化) derive their
keys from the transaction write set. Both keys survive a change of owner.
[Dependency reads](../../formo-api.md#读取摆放的间接依赖) collect a selection's root,
definition and resource keys before subscribing. The journal compares them
with the committed changes, without expanding a resource edit into all its users.
A bound MCP subscriber waits on an authorized deferred response. The workbench
keeps handling edits and releases stale readers. Entering group edit ends a
top-level subscription even if the user leaves the group before the next
wait. Subscribe again and replay from the last processed revision. A failed delivery leaves the
original reply and history intact. Resume at the last accepted cursor or take a fresh snapshot
after a [journal gap](../../formo-api.md#观察器投递与恢复). Any follow-up edit requires
a new authorized transaction.

The kernel owns [spatial queries](../../formo-api.md#空间查询的身份与边界).
Definitions may share geometry indexes. Each hit still belongs to a specific
occurrence. [Plane sections and adjacency](../../formo-api.md#任意平面剖切与局部邻接)
use original edges and loop order. Both return handles for later checks.
[Point classification](../../formo-api.md#点与实体的关系) distinguishes solid boundaries,
interior, exterior and indeterminate cases per occurrence.
[Pairwise intersections](../../formo-api.md#原边构造线和面求交) use original edges and
face loops, including holes. Use both revision and mesh handles when
referring back to an occurrence.
[Fitted feature reports](../../formo-api.md#批量几何特征) reuse the existing
bounded projection cache. Its geometry proof and orientation determine
reuse. World positions and occurrence references are specific to each query.
The workbench owns screen-space ranking and clipping of pointer
candidates. A bounding box overlap alone cannot establish a geometric hit.

The desktop coalesces [six transient topics](../../formo-plugin-api.md#桌面瞬时观察器)
from the active pane. Each read-only subscription admits one in-flight
call and rechecks the current pane and grants before publishing output.
[Document observers](../../formo-plugin-api.md#桌面文档生命周期) run in a separate authorized
scope. A switch ends the old binding without exposing the next project.
Shutdown never waits for a guest. Save critical data in an authorized
transaction while its document is active.
Saved scenes and undoable appearance changes retain their document history.
The [viewport presentation protocol](../../viewport-presentation.md) now binds images
to the desktop frame in [offline tests](../../../benchmarks/results/reuse/sdk-viewport-1/README.md).
The [continuous session contract](../../viewport-presentation.md#持续视口会话)
keeps one active task and the latest desired view per stream. It discards
stale pixels immediately. Verified scene dependencies can be reused across
camera changes. An unverified revision gap requires a scoped refresh.
The future host will manage temporary buffers,
reusable results and display textures separately. Presenting an image
leaves the camera, document, picking and history unchanged.
Actual presentation, renderer and AI service work is deferred.
Advanced curves and surfaces come last. Preserve current curve identities
and existing analytic data while migrating the main application.

## Rendering and plugin ownership

The workbench owns the built-in viewport, input and picking. The desktop
records camera frames today. The future host will composite accepted results
in that viewport. Modeling must remain available offline if a specialist
renderer is missing or fails.
The [rendering plan](../../render-plugins.md) places specialist rendering behind
the public Rust SDK. A future bundled renderer and third-party plugins share
the same scene access, presentation checks and resource limits. Renderers
may rebuild their own acceleration structures from authorized data.
The document must retain material bindings, lights and versioned plugin records
across provider changes. Switching renderers must leave history unchanged.
The current WASM ABI has no renderer execution kind. The existing Blender
adapter and offline frame tests do not establish provider interchangeability.

## Migration contract

Each migrated operation has one production implementation in `formo_core`.
Native callers link the crate directly. Keep the compiled extension and
required Python dependencies until the remaining live features pass the same
geometry, identity, file, rollback, undo and redo checks in a native session.
Move ownership once per session. Avoid mirroring a writable scene in the
renderer or plugin host. See [mesh ownership](../../workbench-mesh-first.md).

The plugin ABI, command contracts, model protocol and persisted plugin schemas
evolve independently. Unknown requirements must prevent execution. Missing
plugins must leave ordinary geometry and opaque records usable. A name in a
manifest never grants access by itself. Tool previews are temporary. Check
the session, revision and grants again when confirming an edit. The
[SDK acceptance list](../../formo-sdk-acceptance.md) tracks work in progress.

## Earlier Qt client

The sections below describe the existing Qt client for maintenance and
behavior comparisons. New workbench and extension development follows the
Rust interfaces above.

### Rendering pipeline

The 3D viewport uses **QOpenGLWidget** (PySide6) as the Qt-managed surface.
It uses the highest desktop OpenGL version Qt can negotiate, with a minimum
of 3.0. Below 3.3 it uses GLSL 1.30, ordinary edge lines, and non-instanced
component drawing. The screen-space ambient occlusion pass requires 3.3.
Shaders live in `resources/shaders/`.

### Viewport package

`views/viewport/` holds the `Viewport` widget: one class, made of one mixin per job (#901). Import it as `from views.viewport import Viewport`.

| Module | Mixin | Job |
| --- | --- | --- |
| `__init__.py` | `Viewport` | The class, its Qt signals, `__init__`, the document (`set_document`), hover and the projection toggles |
| `interaction.py` | `InteractionMixin` | Input: tools, cursors, navigation, mouse, wheel, keys and focus. |
| `value_input.py` | `ValueInputMixin` | The typed value buffer (VCB): key handling and value parsing. |
| `snapping.py` | `SnappingMixin` | Snapping and inference: candidate edges and points, centres, locks and the snap refresh. |
| `picking.py` | `PickingMixin` | Picking: the pick index, ray hits and the pick_* queries. |
| `occlusion.py` | `OcclusionMixin` | Screen-depth occlusion for the overlay's annotations and the snap. |
| `projection.py` | `ProjectionMixin` | Pixel and world conversions, rays, work planes and depth reads. |
| `group_edit.py` | `GroupEditMixin` | Group-edit context: entering and leaving a group and how the rest of the model draws. |
| `clipboard.py` | `ClipboardMixin` | Copy, cut and the prototype chunks a clip carries. |
| `overlay.py` | `OverlayMixin` | The 2D QPainter overlay: snap indicator, guides, labels, dimensions and text. |
| `sections.py` | `SectionPlaneMixin` | Section planes: clipping, the cut fill and edges, plane frames and picking. |
| `render.py` | `RenderMixin` | Frame rendering: the paintGL passes, shading, previews, hidden ghosts, hover and silhouettes. |
| `instancing.py` | `InstancingMixin` | Instanced component drawing: placements, prototype draw entries, recorded GL passes. |
| `billboards.py` | `BillboardMixin` | Face-me components and billboards: orientation, meshes, drawing and outlines. |
| `chunks.py` | `ChunkCacheMixin` | Mesh-to-GPU chunk caches: edge and face sync, fingerprints, on-disk cache, culling spans. |
| `image_planes.py` | `ImagePlaneMixin` | Image planes: drawing, outlines and picking of placed images. |
| `geo.py` | `GeoMixin` | Geo-referenced content: base-map tiles, terrain, photo mesh, sky and the geo overlays. |
| `shadows.py` | `ShadowMixin` | Sun shadows: the light frustum, the shadow map and the shadow ground. |
| `gl_setup.py` | `GLSetupMixin` | GL context lifecycle: scene FBO, shader programs, buffers, textures and their release. |
| `_support.py` | — | Module-level helpers, constants and flags shared by the viewport mixins. |

Put a new method in the mixin that owns its job. The mixins share one object and its attributes; a narrow interface between them is future work.

Two compatibility rules keep the package usable by earlier tests and callers.

- A method may name the class itself (`Viewport.painting += 1`, `Viewport._paint_frame(self)`): each part that does has a `Viewport = None` placeholder that `__init__.py` sets to the class once it exists, so these read and write the real class and a test that patches `Viewport.X` still reaches them.
- `views.viewport` is still the module the tests and the switches know: a name set on it (`monkeypatch.setattr(views.viewport, "_NO_SNAP_FAST", True)`) is set in every part that holds it, and a name read off it that `__init__.py` does not hold is read live from the part that does.

`scripts/split_viewport.py --check` compares the extracted package with the original `views/viewport.py` from the working tree or Git history. Use it to check the historical split. Later intentional changes can produce differences.

### Scene graph

The scene is a flat list of primitives (edges, faces, groups) managed by
`core/scene.py`. Groups and components provide hierarchy; editing a group
swaps the active mesh context. The topology layer (`core/topology.py`) keeps
the shared-vertex mesh consistent, and the hermeticity guard in Push/Pull
refuses to commit a broken solid.

### Existing extensions

Keep the behavior and file data of tools that still run here when porting
them to the [Rust SDK](../../formo-plugin-api.md). Internal Qt and Python APIs
carry no plugin compatibility guarantee.
