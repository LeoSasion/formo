# Workbench mesh-first boundaries

The Workbench supports direct editing of polygonal building models. Each
session has one [document and history owner](architecture.md#execution-and-ownership).
In a connected session the live server still owns the scene. In a native
session the Rust document owns it. The desktop retains transient input,
render and pick data derived from an accepted revision. The target is a
native Rust document for all sessions. Retire each live dependency after
its geometry, file and history behavior has a verified replacement.

## Live workbench ownership and identity

| Data | Current owner and identity | Boundary |
| --- | --- | --- |
| Scene placement | `Group.uid`, transform, parent context, layer, display overrides | A placement can reference the same Python Mesh as another placement. Document revisions order edits. Selection belongs to the interaction state. |
| Editable mesh | Shared vertices, edges, polygon rings, inner rings, face and corner attributes in `core.mesh` | Group and face selection resolve through the current edit context. Keep original polygon and corner data through undo and redo. |
| Topology query | Dense indexed rings and per-edge incidence used by `formo_core` planners | Support loose edges, boundary edges, multiple incident faces, and holes. Add operation-scoped adjacency only where an edit benchmark identifies repeated traversal. |
| Surface and solid | Editable faces and surface patches are open by default. Closed oriented meshes can also satisfy the solid-operation contract. | Run the existing Manifold3D conversion and validation at the solid command boundary. Preserve face provenance and material mapping on reconstruction. |
| Render mesh and pick data | Snapshot triangles, visible edges, face references, and material inputs | Derived from the editable mesh. A triangle ordinal is meaningful within its snapshot. An exposed editable face carries its face ID. A root placement can use the group ID as the owner of its rendered triangles. |
| Component attributes | Group instance plus optional existing classification and properties | Wall, slab, column, beam, door, and window use the current classification metadata. Measurements can be derived from geometry. Tool-specific generators keep their own parameters, as 3D Text and Windowizer do today. |

The main boundaries are implemented by [Group](../core/group.py),
[editable Mesh](../core/mesh.py), [the Workbench document and snapshot](../scripts/formo_workbench.py),
[the lazy edit plan](../core/lazy_mesh.py), [Rust topology operations](../rust/formo_core/src/mesh_plan.rs),
[the solid adapter](../core/solids.py), and [building attributes](../core/bim.py).
The Workbench renderer consumes the snapshot in
[Viewport](../rust/formo_workbench/src/viewport.rs). The edit command carries
entity IDs through the [API client](../rust/formo_workbench/src/api.rs) and
the server resolves them in the active document context.

The shared-prototype protocol identifies definitions within their full snapshot
and places them by stable instance ID. CPU reference identity follows the
retained prototype through pose acknowledgements. Topology, corner attributes
and material changes use the existing geometry splice or full snapshot path.
This permits placement-only updates to reuse the shared local source. Asset
generations and durable subelement IDs require explicit provenance through
splits, merges and history replay. The [public SDK](formo-plugin-api.md)
currently exposes revision-local array indices for mesh reads. Keep them
scoped to their document, version, instance path and definition. On an
ambiguous match surface a conflict before changing linked data.

## Implementation references

- Blender BMesh models disk, radial, and face-loop incidence. A radial list is
  a useful reference for FORMO's walls, shared boundaries, and open surfaces.
  Its use here is architectural reference. Blender's source is GPL-licensed.
  [BMesh internals](https://developer.blender.org/docs/features/objects/mesh/bmesh/)
  · [Blender licensing](https://www.blender.org/about/license/)
- OpenMesh's directed halfedge pair and array handles provide a compact
  model for polygon traversal. FORMO already uses dense data for Rust
  planners. A pair with one face per direction would need different
  incidence storage for edges shared by more than two editable faces.
  [OpenMesh halfedges](https://www.graphics.rwth-aachen.de/media/openmesh_static/Documentations/OpenMesh-10.0-Documentation/a06147.html)
  · [OpenMesh design paper](https://www.graphics.rwth-aachen.de/media/papers/openmesh1.pdf)
  · [OpenMesh licensing FAQ](https://www.graphics.rwth-aachen.de/software/openmesh/faqs/)
- Manifold3D's closed triangle mesh contract matches the existing solid
  operations. FORMO already adapts editable input and reconstructs the
  result across this boundary. Reconsider the conversion or kernel only
  when separate input validation, conversion, Boolean, and reconstruction
  measurements identify a reproducible bottleneck.
  [Manifold API](https://manifoldcad.org/docs/html/classmanifold_1_1_manifold.html)
  · [Manifold implementation and license](https://github.com/elalish/manifold)
- Standalone Rust BVH provides an SAH builder and ray/AABB traversal. Parry
  packages BVH and triangle queries within a broader collision library.
  Embree is a reference for mature ray and instance acceleration. FORMO
  can compare those builders with its own ordering and occlusion policy
  before considering a dependency. Native and wasm cost, construction
  latency, index memory, and picking parity all matter to this choice.
  [Rust BVH](https://github.com/svenstaro/bvh) · [Parry](https://github.com/dimforge/parry)
  · [Embree](https://github.com/RenderKit/embree)

Truck and MonsterTruck can be evaluated when precise surfaces or CAD
interchange becomes a defined product requirement.

## Render performance priorities

The [scene-scale baseline](../benchmarks/results/workbench-scene-scale-real-baseline.md)
separates session and first geometry from steady input. At 100,000 objects,
the isolated RTX hover pass p50 was 0.208 ms for both shared and independent
small meshes, while initial session and construction cost seconds. This
makes first load and shared upload volume the priorities for this fixture.
The [desktop WARP results](../benchmarks/results/workbench-scene-scale-baseline.md)
describe software rendering and expose a different draw cost.

The [Qt instance code](../views/viewport/instancing.py) and
[Qt render code](../views/viewport/render.py) show conservative bounds,
instanced drawing and per-view visibility. Use the camera-inside-building
and cut-plane cases for a future Workbench culling benchmark. Verify that
any draw optimization keeps picking, shadows, preview and exports coherent.
Consider batching only where submission or material-switch cost appears,
LOD where primitive counts constrain an accepted appearance, and chunking
or paced upload where measured startup work can be presented incrementally.
Each changes when or how geometry appears, so each needs its own timing
and correctness gate.
