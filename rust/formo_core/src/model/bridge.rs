// SPDX-License-Identifier: GPL-3.0-or-later
//! Temporary live scene adapter. Pass records directly via PyO3, never a
//! serialized duplicate of the scene. The host publishes one prepared patch.
use super::analysis::{Reuse, Surface};
use super::geometry::Orientation;
use super::{Access, Context, Host, Patch, Result};
use formo_api::{Action, Changes, Failure, Layer, Material, Measurement, Object};
use pyo3::prelude::*;
use pythonize::{depythonize, pythonize};
use serde::de::DeserializeOwned;
use std::cell::OnceCell;
use std::sync::Arc;

/// An opaque handle owned by the existing workbench history slot. No
/// round trip through Python collections when that batch is replayed.
#[pyclass(module = "formo_core")]
struct ModelChanges(super::Receipt);

/// This is state of the open workbench document, never the client or plugin.
#[pyclass(module = "formo_core")]
pub(crate) struct ModelJournal {
    events: super::Journal,
    projections: Reuse<LiveProof>,
}

#[pymethods]
impl ModelJournal {
    #[new]
    fn new() -> Self {
        Self {
            events: Default::default(),
            projections: Default::default(),
        }
    }
}

/// A recipe may ask several questions about the same source rows. Keep
/// just the first requested fields, never any mesh or staged changes.
type Fields = [bool; 6];
type Signed = [[i8; 3]; 3];
type Pose = ([f64; 3], u16, bool, Option<Signed>);
// Ownership, explicit hidden flag, explicit lock. Do not fold in the
// current layer: its state can change while this recipe is being planned.
type PlacementState = (bool, bool, bool);
type LayerRow = (String, Option<String>, PlacementState, Option<String>);
type MenuAttribute = (String, String, Option<String>, Option<String>);
type FlagEdit = (&'static str, bool);
type Row = (
    String,
    String,
    Option<String>,
    Option<String>,
    PlacementState,
    Option<String>,
    Option<Pose>,
    usize,
);

fn flag_row((id, layer, state, owner): LayerRow) -> Row {
    (id, String::new(), layer, None, state, owner, None, 0)
}

fn full_object(
    (id, name, layer, material, (editable, hidden, locked), prototype_id, pose, child_count): Row,
) -> Object {
    let (translation, rotation_z, mirrored, frame) = pose
        .map_or((None, 0, false, None), |(p, angle, mirror, frame)| {
            (Some(p), angle, mirror, frame.map(Into::into))
        });
    Object {
        id,
        name,
        layer,
        material,
        editable,
        hidden,
        locked,
        prototype_id,
        child_count,
        translation,
        instance_scale: None,
        scale_factors: None,
        drawing_axes: None,
        rotation_z,
        mirrored,
        frame,
    }
}

struct Projection {
    fields: Fields,
    rows: Vec<Row>,
}

impl Projection {
    fn covers(&self, fields: Fields) -> bool {
        self.fields
            .iter()
            .zip(fields)
            .all(|(have, need)| *have || !need)
    }
}

fn visit_rows(
    rows: &[Row],
    visit: &mut impl FnMut(super::batch::Candidate<'_>) -> Result<()>,
) -> Result<()> {
    for (id, name, layer, material, (editable, hidden, locked), prototype, origin, child_count) in
        rows
    {
        visit(super::batch::Candidate {
            id,
            name,
            layer: layer.as_deref(),
            material: material.as_deref(),
            editable: *editable,
            hidden: *hidden,
            locked: *locked,
            prototype_id: prototype.as_deref(),
            origin: origin.map(|(p, _, _, _)| p),
            child_count: *child_count,
            orientation: origin
                .map(|(_, degrees, mirrored, frame)| Orientation {
                    degrees,
                    mirrored,
                    frame: frame.map(Into::into),
                    stretch: None,
                })
                .unwrap_or_default(),
            complete: None,
        })?;
    }
    Ok(())
}

/// Two tool offsets, rounded by the live matrix implementation once for
/// the entire gesture. Admit the planned rotation only when the tool's
/// composition and inverse give exactly these same placement origins.
struct MenuTurn {
    forward: Orientation,
    reverse: Orientation,
    offsets: [[f32; 3]; 2],
}

impl MenuTurn {
    fn matches(&self, change: &super::Edit) -> bool {
        let (Some(old), Some(new)) = (change.before.translation, change.after.translation) else {
            return false;
        };
        let forward = self.forward.apply(old);
        let reverse = self.reverse.apply(new);
        (0..3).all(|i| {
            f64::from(forward[i] as f32 + self.offsets[0][i]) == new[i]
                && f64::from(reverse[i] as f32 + self.offsets[1][i]) == old[i]
        })
    }
}

/// A handle into the open workbench. The planner reads only the path
/// and requested records; no child mesh is converted or retained.
pub(super) struct LiveGroup<'py>(Bound<'py, PyAny>);

impl super::hierarchy::Node for LiveGroup<'_> {
    fn labels(&self) -> Result<(Option<String>, Option<String>)> {
        let paint = self.0.getattr("material").map_err(|_| invalid_scene())?;
        let material = if paint.is_none() {
            None
        } else {
            read(paint.call_method1("get", ("mat",)))?
        };
        Ok((read(self.0.getattr("layer"))?, material))
    }

    fn uid(&self) -> Result<std::borrow::Cow<'_, str>> {
        self.0
            .getattr("uid")
            .and_then(|v| v.extract::<String>())
            .map(std::borrow::Cow::Owned)
            .map_err(|_| invalid_scene())
    }

    fn transform(&self) -> Result<super::hierarchy::Pose> {
        let pose = self
            .0
            .getattr(pyo3::intern!(self.0.py(), "xform"))
            .map_err(|_| invalid_scene())?;
        if pose.is_none() {
            return Ok(Default::default());
        }
        let matrix = pose
            .call_method0(pyo3::intern!(self.0.py(), "data"))
            .and_then(|v| v.extract())
            .map_err(|_| invalid_scene())?;
        super::hierarchy::Pose::read(&matrix)
            .and_then(|pose| {
                if pose.orientation.aligned() {
                    Ok(pose)
                } else {
                    Err(invalid_scene())
                }
            })
            .map_err(|_| {
                Failure::new(
                    "placement",
                    "Use axis-aligned parent and child placements with supported origins.",
                )
            })
    }

    fn count(&self) -> Result<usize> {
        self.0
            .getattr(pyo3::intern!(self.0.py(), "children"))
            .and_then(|kids| kids.len())
            .map_err(|_| invalid_scene())
    }

    fn at(&self, index: usize) -> Result<Self> {
        self.0
            .getattr(pyo3::intern!(self.0.py(), "children"))
            .and_then(|kids| kids.get_item(index))
            .map(Self)
            .map_err(|_| invalid_scene())
    }

    fn describe(
        &self,
        local: super::hierarchy::Pose,
        world: super::hierarchy::Pose,
    ) -> Result<formo_api::Child> {
        let group = &self.0;
        let (layer, material) = self.labels()?;
        Ok(formo_api::Child {
            id: self.uid()?.into_owned(),
            name: read(group.getattr("name"))?,
            component: read(group.call_method0("is_component"))?,
            child_count: self.count()?,
            layer,
            material,
            hidden: read(group.getattr("hidden"))?,
            locked: read(group.getattr("locked"))?,
            instance_scale: None,
            scale_factors: None,
            drawing_axes: None,
            local: local.into(),
            world: world.into(),
        })
    }
}

// The map lives for one recipe. Keep a strong reference to each source
// for the lifetime of its identity key, even when a deferred plan is read.
type LocalMeshes<'py> = std::collections::HashMap<usize, (Bound<'py, PyAny>, Option<Measurement>)>;

type SiblingIds = std::collections::HashMap<String, Option<usize>>;

struct Live<'py> {
    checked_members: std::cell::RefCell<std::collections::HashSet<usize>>,
    last_container: std::cell::RefCell<Option<Object>>,
    member_children: std::cell::RefCell<std::collections::HashMap<usize, SiblingIds>>,
    assembly_meshes: std::cell::RefCell<LocalMeshes<'py>>,
    // Bound to this invocation only. The journal can outlive edits that
    // leave the displayed revision unchanged, so never store buffers there.
    surface_inputs: std::cell::RefCell<std::collections::HashMap<String, Bound<'py, PyAny>>>,
    projection: Option<OnceCell<Projection>>,
    // One immutable reference tessellation per live request. Each incoming
    // mesh still has to prove every edge, ring, point and display flag.
    last_cylinder: std::cell::Cell<Option<super::Mesh>>,
    menu_turn: Option<MenuTurn>,
    // The sole step returns IDs and a count. With no other consumer,
    // the host only needs to supply the selected fields and permissions.
    flag_edit: Option<FlagEdit>,
    // One projection of exactly the authorized groups for a single menu step.
    // A general recipe still reads the live objects with all their fields.
    selected: Option<std::collections::HashMap<String, Object>>,
    scene: Bound<'py, PyAny>,
    ctx: Context,
    journal: PyRefMut<'py, ModelJournal>,
}

impl<'py> Live<'py> {
    /// Request only attachment indices of affected placements. No Python
    /// mesh construction or mutation is required during validation.
    fn check_retired(&self, patch: &Patch) -> Result<()> {
        let affected: std::collections::HashSet<_> = patch
            .vertex_maps
            .iter()
            .filter_map(|(id, m)| m.contains(&u16::MAX).then_some(id.as_str()))
            .collect();
        if affected.is_empty() {
            return Ok(());
        }
        let owners = super::dimensions::vertex_owners(patch);
        let ids = owners
            .iter()
            .filter_map(|(id, owner)| affected.contains(owner).then_some(*id))
            .collect::<Vec<_>>();
        let holds: Vec<(String, usize)> = self
            .scene
            .call_method1("held_vertices", (ids,))
            .and_then(|v| v.extract().map_err(PyErr::from))
            .map_err(|_| invalid_scene())?;
        for (id, v) in holds {
            let map = owners
                .get(id.as_str())
                .and_then(|owner| patch.vertex_maps.get(*owner))
                .ok_or_else(invalid_scene)?;
            super::dimensions::transferred_vertex(map, v)?;
        }
        Ok(())
    }

    fn read_graph(
        &self,
        id: &str,
        partitions: Option<&mut Vec<usize>>,
        project: bool,
    ) -> Result<super::topology::Snapshot> {
        let record = self
            .scene
            .call_method1("surface", (id, true, partitions.is_some(), project))
            .map_err(|_| invalid_scene())?;
        if record.is_instance_of::<pyo3::types::PyString>() {
            return super::fail(
                "placement",
                "Read an axis-aligned leaf without managed geometry.",
            );
        }
        if record.is_none() {
            return super::fail(
                "limit",
                "Select a nonempty mesh within the topology budget.",
            );
        }
        let record = if project {
            let (graph, input): (Bound<'py, PyAny>, Bound<'py, PyAny>) =
                record.extract().map_err(|_| invalid_scene())?;
            self.surface_inputs
                .borrow_mut()
                .insert(id.to_owned(), input);
            graph
        } else {
            record
        };
        let (buffers, history, marked): (Bound<'_, PyAny>, Bound<'_, PyAny>, Bound<'_, PyAny>) =
            record.extract().map_err(|_| invalid_scene())?;
        if let Some(output) = partitions {
            *output = marked.extract().map_err(|_| invalid_scene())?;
        }
        let data = graph(&buffers)
            .ok_or_else(|| Failure::new("geometry", "Cannot read this mesh's indexed topology."))?;
        let invalid_history = || Failure::new("topology_history", "Invalid topology record.");
        let history = if history.is_instance_of::<pyo3::types::PyString>() {
            let text = history
                .extract::<std::borrow::Cow<'_, str>>()
                .map_err(|_| invalid_history())?;
            serde_json::from_str(&text).map_err(|_| invalid_history())?
        } else {
            depythonize(&history).map_err(|_| invalid_history())?
        };
        super::topology::Snapshot::live(data, history)
    }

    fn new(scene: Bound<'py, PyAny>) -> PyResult<Self> {
        let ctx = depythonize(&scene.call_method0("context")?)?;
        let journal = scene.getattr("journal")?.extract()?;
        Ok(Self {
            scene,
            ctx,
            journal,
            projection: None,
            last_cylinder: Default::default(),
            checked_members: Default::default(),
            last_container: Default::default(),
            member_children: Default::default(),
            assembly_meshes: Default::default(),
            surface_inputs: Default::default(),
            menu_turn: None,
            flag_edit: None,
            selected: None,
        })
    }

    fn layer_rows(&self, start: usize, end: usize) -> Result<Vec<LayerRow>> {
        let rows: Vec<LayerRow> = self
            .scene
            .call_method1("layer_candidates", (start, end, self.flag_edit.is_some()))
            .and_then(|v| v.extract())
            .map_err(|_| invalid_scene())?;
        if rows.len() != end - start {
            return Err(invalid_scene());
        }
        Ok(rows)
    }

    fn select(&mut self, rows: impl ExactSizeIterator<Item = Row>) -> formo_api::EditTargets {
        let mut selected = std::collections::HashMap::with_capacity(rows.len());
        let targets = rows
            .map(|row| {
                let item = full_object(row);
                let id = item.id.clone();
                selected.insert(id.clone(), item);
                formo_api::Target::Id { id }
            })
            .collect();
        self.selected = Some(selected);
        formo_api::EditTargets::Items(targets)
    }
}

fn invalid_scene() -> Failure {
    Failure::new(
        "document",
        "The live document could not supply this record.",
    )
}

fn read<T: DeserializeOwned>(value: PyResult<Bound<'_, PyAny>>) -> Result<T> {
    let data = value.map_err(|_| invalid_scene())?;
    depythonize(&data).map_err(|_| invalid_scene())
}

/// Package large wires in the indexed array layout already consumed by
/// the workbench. The document remains the owner of its geometry. These
/// buffers belong to the new live mesh, including after undo and redo.
fn planned_mesh<'py>(py: Python<'py>, item: &super::Mesh) -> PyResult<Bound<'py, PyAny>> {
    use crate::mesh_plan::first_rows;
    use numpy::{PyArray1, PyArrayMethods};
    use pyo3::types::PyDict;

    let wire = item.wire();
    let n = wire.points.len();
    let ne = wire.edges.len();
    let nf = wire.faces.len();
    let mut sizes = Vec::<i32>::with_capacity(nf);
    let mut counts = Vec::<i32>::with_capacity(nf);
    let mesh = PyDict::new(py);
    let (positions, refs): (Vec<_>, Vec<i32>) = if nf == 0 {
        // linework::build already ordered, range-checked and weld-checked
        // every endpoint. No file or user-supplied array enters here.
        if wire.explicit.is_none() {
            mesh.set_item("checked_wire", true)?;
        }
        (
            wire.points.iter().map(|p| p.map(|v| v as f32)).collect(),
            wire.edges.iter().flatten().map(|&i| i as i32).collect(),
        )
    } else {
        let mut uses = Vec::<i64>::with_capacity(ne * 4);
        uses.extend(wire.edges.iter().flatten().map(|&i| i as i64));
        for (index, face) in wire.faces.iter().enumerate() {
            let inner = wire.holes_at(index);
            counts.push(1 + inner.len() as i32);
            for ring in std::iter::once(face).chain(inner) {
                sizes.push(ring.len() as i32);
                uses.extend(ring.iter().map(|&i| i as i64));
            }
        }
        let (first, refs) =
            first_rows(&uses, Some(n)).map_err(pyo3::exceptions::PyValueError::new_err)?;
        if first.len() != n || (wire.cylinder.is_some() && wire.edge_roles.len() != ne) {
            return Err(pyo3::exceptions::PyValueError::new_err(
                "Invalid primitive topology.",
            ));
        }
        (
            first
                .into_iter()
                .map(|i| wire.points[uses[i as usize] as usize].map(|v| v as f32))
                .collect(),
            refs,
        )
    };
    mesh.set_item(
        "pos",
        PyArray1::from_vec(py, positions.into_flattened()).reshape([n, 3])?,
    )?;
    mesh.set_item("refs", PyArray1::from_vec(py, refs))?;
    mesh.set_item("sizes", PyArray1::from_vec(py, sizes))?;
    mesh.set_item("counts", PyArray1::from_vec(py, counts))?;
    mesh.set_item("edge_count", ne)?;
    mesh.set_item("face_attr", PyArray1::from_vec(py, vec![-1_i32; nf]))?;
    if let Some(graph) = &wire.explicit {
        mesh.set_item("explicit", PyArray1::from_vec(py, graph.flags.clone()))?;
        if let Some(attributes) = item.attributes() {
            mesh.set_item("attributes", pythonize(py, attributes)?)?;
        }
        if let Some(history) = item.history() {
            mesh.set_item("history", pythonize(py, history.as_ref())?)?;
        }
    }
    if let Some(cylinder) = wire.cylinder {
        mesh.set_item(
            "edge_roles",
            PyArray1::from_vec(py, wire.edge_roles.clone()),
        )?;
        mesh.set_item("cylinder", pythonize(py, &cylinder)?)?;
    }
    Ok(mesh.into_any())
}

/// A homogeneous series can use the existing ordered IDs from Changes.
/// Mixed edits, shape changes and private definitions retain complete records.
fn repeated_placement(patch: &Patch) -> Option<&Object> {
    (patch.created.len() >= 128
        && patch.geometry.is_empty()
        && patch.definitions.is_empty()
        && patch.forks.is_empty())
    .then(|| super::hierarchy::uniform_series(&patch.created))
    .flatten()
}

fn pose_changed(change: &super::Edit) -> bool {
    let (old, item) = (&change.before, &change.after);
    item.translation != old.translation
        || item.rotation_z != old.rotation_z
        || item.mirrored != old.mirrored
        || item.frame != old.frame
}

/// Send a single flag and ordered IDs only when every edited placement
/// changed that flag alone. A mixed recipe must keep its other fields.
fn one_flag(patch: &Patch) -> Option<FlagEdit> {
    let first = patch.edited.first()?;
    let hidden = first.before.hidden != first.after.hidden;
    if (!hidden && first.before.locked == first.after.locked)
        || !patch.geometry.is_empty()
        || !patch.definitions.is_empty()
        || !patch.forks.is_empty()
    {
        return None;
    }
    let flag = if hidden {
        ("hidden", first.after.hidden)
    } else {
        ("locked", first.after.locked)
    };
    patch
        .edited
        .iter()
        .all(|c| {
            let (a, b) = (&c.before, &c.after);
            let changed = if hidden {
                a.hidden != b.hidden && b.hidden == flag.1 && a.locked == b.locked
            } else {
                a.locked != b.locked && b.locked == flag.1 && a.hidden == b.hidden
            };
            changed
                && !c.repaint
                && !pose_changed(c)
                && a.name == b.name
                && a.layer == b.layer
                && a.material == b.material
                && a.prototype_id == b.prototype_id
                && a.editable == b.editable
        })
        .then_some(flag)
}

/// Only the definition and its extension data change. A fork, repaint
/// or any changed placement field must use the complete edit records.
fn topology_members(patch: &Patch) -> bool {
    if patch.edited.len() < 32
        || patch.definitions.len() != 1
        || !patch.geometry.is_empty()
        || !patch.forks.is_empty()
        || !patch.created.is_empty()
    {
        return false;
    }
    let (owner, mesh) = patch.definitions.first_key_value().expect("one definition");
    mesh.history().is_some()
        && patch.edited.iter().all(|c| {
            !c.repaint && c.before == c.after && c.after.prototype_id.as_ref() == Some(owner)
        })
}

fn only_poses(patch: &Patch) -> bool {
    !patch.edited.is_empty()
        && patch.geometry.is_empty()
        && patch.definitions.is_empty()
        && patch.forks.is_empty()
        && patch.edited.iter().all(|c| {
            let (a, b) = (&c.before, &c.after);
            !c.repaint
                && b.translation.is_some()
                && pose_changed(c)
                && a.name == b.name
                && a.layer == b.layer
                && a.prototype_id == b.prototype_id
                && a.hidden == b.hidden
                && a.locked == b.locked
                && a.material == b.material
        })
}

fn live_patch<'py>(
    py: Python<'py>,
    patch: &Patch,
    flag: Option<FlagEdit>,
) -> PyResult<Bound<'py, PyAny>> {
    use pyo3::types::{PyDict, PyList};

    // Small groups cost less as editable records. This is a choice of
    // transport, not a second implementation of the modeling operation.
    let planned = |c: &super::Creation| c.mesh.as_ref().is_some_and(super::Mesh::indexed_transfer);
    let series = repeated_placement(patch);
    if series.is_none()
        && patch.edited.is_empty()
        && patch.geometry.is_empty()
        && patch.definitions.is_empty()
        && patch.plugin_data.is_empty()
        && !patch.created.iter().any(planned)
    {
        return Ok(pythonize(py, patch)?);
    }
    let data = PyDict::new(py);
    let created = PyList::empty(py);
    if let Some(first) = series {
        let origins = PyList::new(
            py,
            patch.created.iter().map(|row| {
                let [x, y, z] = row.object.translation.expect("checked placement");
                (&row.object.id, (x, y, z))
            }),
        )?;
        data.set_item(
            "placements",
            (
                &first.prototype_id,
                &first.name,
                &first.layer,
                first.rotation_z,
                first.mirrored,
                first.frame.and_then(formo_api::Frame::signed),
                origins,
            ),
        )?;
    } else {
        for c in &patch.created {
            created.append(if planned(c) {
                let row = PyDict::new(py);
                row.set_item("object", pythonize(py, &c.object)?)?;
                row.set_item(
                    "mesh",
                    planned_mesh(py, c.mesh.as_ref().expect("planned definition"))?,
                )?;
                row.into_any()
            } else {
                pythonize(py, c)?
            })?;
        }
    }
    data.set_item("created", created)?;
    if !patch.geometry.is_empty() {
        let meshes = PyDict::new(py);
        // An edit transaction may publish many small slabs in one call.
        // Count their original corners once, not each generated wall.
        let bulk = patch.geometry.len() > 1
            && patch
                .geometry
                .values()
                .map(|change| change.before.local().vertices)
                .sum::<usize>()
                >= 128;
        for (id, change) in &patch.geometry {
            let mesh = &change.after;
            meshes.set_item(
                id,
                if bulk || mesh.indexed_transfer() {
                    planned_mesh(py, mesh)?
                } else {
                    pythonize(py, mesh)?
                },
            )?;
        }
        data.set_item("geometry", meshes)?;
        if !patch.member_paths.is_empty() {
            data.set_item("member_paths", pythonize(py, &patch.member_paths)?)?;
        }
    }
    if !patch.definitions.is_empty() {
        // One replacement per final owner. The original source supplies
        // ordered rim IDs and the validated topology of a deferred cylinder.
        let definitions = PyDict::new(py);
        for (owner, mesh) in &patch.definitions {
            let source = patch.forks.sources.get(owner).unwrap_or(owner);
            let data = if mesh.indexed_transfer() {
                planned_mesh(py, mesh)?
            } else {
                pythonize(py, mesh)?
            };
            definitions.set_item(owner, (source, data))?;
        }
        data.set_item("definitions", definitions)?;
    }
    if !patch.vertex_maps.is_empty() {
        let maps = PyDict::new(py);
        for (owner, indices) in &patch.vertex_maps {
            maps.set_item(owner, numpy::PyArray1::from_slice(py, indices.as_slice()))?;
        }
        data.set_item("vertex_maps", maps)?;
    }
    if !patch.forks.is_empty() {
        data.set_item("forks", pythonize(py, &patch.forks)?)?;
    }
    // The workbench already holds the original objects. Only pass the
    // fields needed to publish the planned edit. It retains the exact
    // original transform/paint objects for rollback and for unchanged fields.
    if let Some((field, value)) = flag.or_else(|| one_flag(patch)) {
        let ids = PyList::new(py, patch.edited.iter().map(|c| &c.after.id))?;
        data.set_item("object_state", (field, value, ids))?;
    } else if topology_members(patch) {
        let ids = PyList::new(py, patch.edited.iter().map(|c| &c.after.id))?;
        data.set_item("topology_members", ids)?;
    } else if only_poses(patch) {
        // At most 40 non-upright frames, even for thousands of placements.
        // The host only reads each matrix to construct an independent pose.
        let mut frames = std::collections::HashMap::new();
        for frame in patch.edited.iter().filter_map(|change| change.after.frame) {
            if let std::collections::hash_map::Entry::Vacant(slot) = frames.entry(frame) {
                slot.insert(frame.signed().expect("axis placement").into_pyobject(py)?);
            }
        }
        let poses = PyList::new(
            py,
            patch.edited.iter().map(|change| {
                let item = &change.after;
                let [x, y, z] = item.translation.expect("checked pose");
                (
                    &item.id,
                    (x, y, z),
                    item.rotation_z,
                    item.mirrored,
                    item.frame.as_ref().map(|f| &frames[f]),
                )
            }),
        )?;
        data.set_item("poses", poses)?;
    } else {
        let edited = PyList::new(
            py,
            patch.edited.iter().map(|change| {
                let item = &change.after;
                let moved = pose_changed(change);
                let pose = item.translation.filter(|_| moved).map(|[x, y, z]| {
                    (
                        (x, y, z),
                        item.rotation_z,
                        item.mirrored,
                        item.frame.and_then(formo_api::Frame::signed),
                    )
                });
                (
                    &item.id,
                    &item.name,
                    &item.layer,
                    pose,
                    change.repaint,
                    &item.material,
                    item.prototype_id.as_deref(),
                    item.hidden,
                    item.locked,
                )
            }),
        )?;
        data.set_item("edited", edited)?;
    }
    data.set_item("materials", pythonize(py, &patch.materials)?)?;
    if !patch.colors.is_empty() {
        data.set_item("colors", pythonize(py, &patch.colors)?)?;
    }
    data.set_item("layers", pythonize(py, &patch.layers)?)?;
    if !patch.layer_changes.is_empty() {
        data.set_item("layer_changes", pythonize(py, &patch.layer_changes)?)?;
    }
    data.set_item("active_layer", pythonize(py, &patch.active_layer)?)?;
    if !patch.plugin_data.is_empty() {
        // History stores immutable snapshots. Avoid creating a temporary
        // tree of Python containers just to re-encode it in the host.
        let records = PyDict::new(py);
        for (key, value) in &patch.plugin_data {
            let snapshot = value
                .as_ref()
                .map(serde_json::to_string)
                .transpose()
                .map_err(|_| pyo3::exceptions::PyValueError::new_err("Invalid document data"))?;
            records.set_item(key, snapshot)?;
        }
        data.set_item("plugin_snapshots", records)?;
    }
    Ok(data.into_any())
}

impl<'py> Host for Live<'py> {
    fn context(&self) -> &Context {
        &self.ctx
    }

    fn journal(&self) -> &super::Journal {
        &self.journal.events
    }

    fn journal_mut(&mut self) -> &mut super::Journal {
        &mut self.journal.events
    }

    fn object(&self, id: &str) -> Result<Option<Object>> {
        if let Some(rows) = &self.selected {
            return Ok(rows.get(id).cloned());
        }
        // Child queries usually read the same top-level group repeatedly.
        // Keep only its original row. Batch checks staged edits first and
        // reapplies the current layer policy after obtaining this record.
        if let Some(group) = self.last_container.borrow().as_ref().filter(|r| r.id == id) {
            return Ok(Some(group.clone()));
        }
        let row: Option<Row> = self
            .scene
            .call_method1("object", (id,))
            .and_then(|v| v.extract())
            .map_err(|_| invalid_scene())?;
        let result = row.map(full_object);
        if let Some(group) = result.as_ref().filter(|r| r.child_count != 0) {
            self.last_container.replace(Some(group.clone()));
        }
        Ok(result)
    }

    fn objects(&self, offset: usize, limit: usize) -> Result<(usize, Vec<Object>)> {
        let (total, rows): (usize, Vec<Row>) = self
            .scene
            .call_method1("objects", (offset, limit))
            .and_then(|v| v.extract())
            .map_err(|_| invalid_scene())?;
        Ok((total, rows.into_iter().map(full_object).collect()))
    }

    type Group<'a>
        = LiveGroup<'py>
    where
        Self: 'a;

    fn root_group(&self, id: &str) -> Result<LiveGroup<'py>> {
        let group = self
            .scene
            .getattr("index")
            .and_then(|index| index.get_item(id))
            .map_err(|_| invalid_scene())?;
        Ok(LiveGroup(group))
    }

    fn member_child<'a>(
        &'a self,
        parent: &LiveGroup<'py>,
        key: &str,
        count: usize,
    ) -> Result<LiveGroup<'py>> {
        use super::hierarchy::{self, Node};
        use std::collections::hash_map::Entry;
        // The live tree owns the parent for the lifetime of this plan.
        // Edits are staged separately. Cache only sibling positions, never
        // world transforms, permissions, definitions or objects across plans.
        let mut cache = self.member_children.borrow_mut();
        let siblings = match cache.entry(parent.0.as_ptr() as usize) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let mut names = SiblingIds::with_capacity(count);
                for i in 0..count {
                    names
                        .entry(parent.at(i)?.uid()?.into_owned())
                        .and_modify(|pos| *pos = None)
                        .or_insert(Some(i));
                }
                entry.insert(names)
            }
        };
        let pos = siblings.get(key).ok_or_else(hierarchy::missing)?;
        parent.at(pos.ok_or_else(hierarchy::ambiguous)?)
    }

    fn check_member(&self, group: &LiveGroup<'py>) -> Result<()> {
        // The host tree is immutable throughout planning. Only remember
        // whether this exact placement passes the managed-data check.
        let key = group.0.as_ptr() as usize;
        if self.checked_members.borrow().contains(&key) {
            return Ok(());
        }
        if self
            .scene
            .call_method1("assembly_mesh", (&group.0,))
            .map_err(|_| invalid_scene())?
            .is_none()
        {
            return super::fail(
                "geometry",
                "An ancestor or member has unsupported or managed geometry.",
            );
        }
        self.checked_members.borrow_mut().insert(key);
        Ok(())
    }

    fn mesh_dependencies(
        &self,
        group: &LiveGroup<'py>,
        keys: &mut super::batch::dependencies::Keys,
    ) -> Result<()> {
        let mesh = group.0.getattr("mesh").map_err(|_| invalid_scene())?;
        // The live group tree owns all these meshes for the entire plan.
        if !keys.meshes.insert(mesh.as_ptr() as usize) {
            return Ok(());
        }
        type Labels = (usize, Vec<String>, Vec<String>);
        let labels: Option<Labels> = self
            .scene
            .call_method1(
                pyo3::intern!(self.scene.py(), "mesh_dependency_labels"),
                (mesh, keys.budget.rows),
            )
            .and_then(|r| r.extract())
            .map_err(|_| invalid_scene())?;
        let Some((used, layers, materials)) = labels else {
            return super::fail("limit", "Select fewer mesh resource tags.");
        };
        keys.budget.rows = keys
            .budget
            .rows
            .checked_sub(used)
            .ok_or_else(invalid_scene)?;
        for name in layers {
            keys.layer(&name)?;
        }
        for name in materials {
            keys.material(&name)?;
        }
        Ok(())
    }

    fn check_member_write(&self, group: &LiveGroup<'py>) -> Result<()> {
        let permitted: bool = read(self.scene.call_method1("editable_member", (&group.0,)))?;
        if !permitted {
            return super::fail(
                "protected_mesh",
                "A member is ambiguous or has unsupported metadata.",
            );
        }
        Ok(())
    }

    fn member_source(&self, group: &LiveGroup<'py>) -> Result<super::hierarchy::MemberSource> {
        // This small internal row has a fixed shape on every placement.
        let item: Option<(String, Option<String>)> = self
            .scene
            .call_method1(pyo3::intern!(self.scene.py(), "member_source"), (&group.0,))
            .and_then(|row| row.extract())
            .map_err(|_| invalid_scene())?;
        let Some((embedded, visible)) = item else {
            return super::fail(
                "definition_conflict",
                "A child ID or geometry source is ambiguous.",
            );
        };
        Ok(super::hierarchy::MemberSource {
            embedded,
            visible,
            mesh: None,
        })
    }

    fn assembly_measurement<'a>(
        &'a self,
        root: Self::Group<'a>,
        pose: super::hierarchy::Pose,
        depth: usize,
        budget: &std::cell::Cell<usize>,
        mut include: impl FnMut(
            &Self::Group<'a>,
            super::hierarchy::Pose,
        ) -> Result<Option<super::geometry::Extent>>,
    ) -> Result<Measurement> {
        let member = self
            .scene
            .getattr("assembly_mesh")
            .map_err(|_| invalid_scene())?;
        let mut meshes = self.assembly_meshes.borrow_mut();
        super::hierarchy::measure(root, pose, depth, budget, |child, world| {
            // Check permissions and managed data on every use. Only the
            // local measurement is a property of the mesh itself.
            let mesh = member.call1((&child.0,)).map_err(|_| invalid_scene())?;
            if mesh.is_none() {
                return super::fail(
                    "geometry",
                    "An assembly member has unsupported or managed geometry.",
                );
            }
            let entry = meshes.entry(mesh.as_ptr() as usize);
            let cached = match entry {
                std::collections::hash_map::Entry::Occupied(hit) => hit.into_mut(),
                std::collections::hash_map::Entry::Vacant(slot) => {
                    let bounds: Option<Measurement> =
                        read(self.scene.call_method1("_mesh_measurement", (&mesh,)))?;
                    if bounds.is_none() {
                        for attr in ["vertices", "edges", "faces"] {
                            if mesh
                                .getattr(attr)
                                .and_then(|v| v.len())
                                .map_err(|_| invalid_scene())?
                                != 0
                            {
                                return super::fail(
                                    "geometry",
                                    "An assembly mesh has no measurable points.",
                                );
                            }
                        }
                    }
                    slot.insert((mesh, bounds))
                }
            };
            if cached.1.is_some() {
                if let Some(measurement) = include(child, world)? {
                    return Ok(Some(measurement));
                }
            }
            Ok(cached.1.clone().map(Into::into))
        })
    }

    fn prepare_search(&mut self, steps: &[formo_api::Step]) {
        use formo_api::{ObjectEdit, Step};

        self.flag_edit = match steps {
            [Step::EditObjects {
                edit: ObjectEdit::SetHidden { hidden },
                ..
            }] => Some(("hidden", *hidden)),
            [Step::EditObjects {
                edit: ObjectEdit::SetLocked { locked },
                ..
            }] => Some(("locked", *locked)),
            _ => None,
        };
        self.projection = steps
            .iter()
            .filter(|s| {
                matches!(
                    s,
                    formo_api::Step::FindObjects { .. }
                        | formo_api::Step::SetComponentHeight { .. }
                        | formo_api::Step::CheckClearances {
                            targets: formo_api::ClearanceTargets::Matching { .. },
                            ..
                        }
                        | formo_api::Step::ReadMeshes {
                            targets: formo_api::PreviewTargets::Matching { .. },
                            ..
                        }
                        | formo_api::Step::ReadMeshAttributes {
                            targets: formo_api::PreviewTargets::Matching { .. },
                        }
                        | formo_api::Step::InspectSkin {
                            targets: formo_api::PreviewTargets::Matching { .. },
                        }
                        | formo_api::Step::IntersectElements {
                            targets: Some(formo_api::PreviewTargets::Matching { .. }),
                            ..
                        }
                        | formo_api::Step::IntersectPlanes {
                            targets: formo_api::PreviewTargets::Matching { .. },
                            ..
                        }
                        | formo_api::Step::TraceRays {
                            targets: formo_api::PreviewTargets::Matching { .. },
                            ..
                        }
                        | formo_api::Step::ClassifyPoints {
                            targets: formo_api::PreviewTargets::Matching { .. },
                            ..
                        }
                        | formo_api::Step::NearestSurfaces {
                            targets: formo_api::PreviewTargets::Matching { .. },
                            ..
                        }
                        | formo_api::Step::CastRays {
                            targets: formo_api::PreviewTargets::Matching { .. },
                            ..
                        }
                        | formo_api::Step::SnapPoints {
                            targets: formo_api::PreviewTargets::Matching { .. },
                            ..
                        }
                        | formo_api::Step::RenderSelection {
                            targets: formo_api::PreviewTargets::Matching { .. },
                            ..
                        }
                        | formo_api::Step::SummarizeObjects {
                            targets: formo_api::EditTargets::Matching { .. },
                        }
                        | formo_api::Step::EditObjects {
                            targets: formo_api::EditTargets::Matching { .. },
                            ..
                        }
                )
            })
            .nth(1)
            .map(|_| OnceCell::new());
    }

    fn scan(
        &self,
        budget: usize,
        filter: &formo_api::ObjectFilter,
        limit: usize,
        mut visit: impl FnMut(super::batch::Candidate<'_>) -> Result<()>,
    ) -> Result<usize> {
        const BLOCK: usize = 512;
        let count: usize = self
            .scene
            .call_method0("group_count")
            .and_then(|v| v.extract())
            .map_err(|_| invalid_scene())?;
        super::batch::check_count(count, budget)?;
        if self.flag_edit.is_some()
            && matches!(
                filter,
                formo_api::ObjectFilter {
                    instances_of: None,
                    origin: None,
                    bounds: None,
                    name: None,
                    material: None,
                    layer: _,
                    editable: _,
                    hidden: _,
                    locked: _,
                }
            )
        {
            // Only the flag is written back. Retain the family key for
            // committed events since these rows bypass a full object read.
            for start in (0..count).step_by(BLOCK) {
                for row in self.layer_rows(start, count.min(start + BLOCK))? {
                    let item = full_object(flag_row(row));
                    visit((&item).into())?;
                }
            }
            return Ok(count);
        }
        // A small scene or a request for most of its rows costs less in
        // the original complete pages than in a projection plus N lookups.
        if count <= formo_api::MAX_PAGE || count <= 2 * limit {
            for start in (0..count).step_by(formo_api::MAX_PAGE) {
                let (total, page) = self.objects(start, formo_api::MAX_PAGE)?;
                if total != count || page.len() != (count - start).min(formo_api::MAX_PAGE) {
                    return Err(invalid_scene());
                }
                for item in &page {
                    visit(item.into())?;
                }
            }
            return Ok(count);
        }
        // Count every logical scan against the same recipe budget. Only
        // source data is reusable: the caller reapplies edits on every visit.
        let fields = [
            filter.name.is_some(),
            filter.layer.is_some() || filter.editable.is_some(),
            filter.material.is_some(),
            filter.editable.is_some() || filter.hidden.is_some() || filter.locked.is_some(),
            filter.instances_of.is_some() || filter.bounds.is_some(),
            filter.origin.is_some() || filter.bounds.is_some(),
        ];
        if let Some(rows) = self.projection.as_ref().and_then(OnceCell::get) {
            if rows.covers(fields) && rows.rows.len() == count {
                visit_rows(&rows.rows, &mut visit)?;
                return Ok(count);
            }
        }
        // Include heap strings in the retention limit. If they grow too
        // large, finish the ordinary streaming scan without the projection.
        const MAX_BYTES: usize = 4 * 1024 * 1024;
        let mut bytes = count * std::mem::size_of::<Row>();
        let mut reusable = self
            .projection
            .as_ref()
            .filter(|slot| slot.get().is_none() && bytes <= MAX_BYTES && count <= budget / 2)
            .map(|_| Vec::with_capacity(count));
        for start in (0..count).step_by(BLOCK) {
            let end = count.min(start + BLOCK);
            let rows: Vec<Row> = if fields == [false, true, false, true, false, false] {
                // The source editability mask is independent of staged
                // state. Only ID, layer and intrinsic restrictions cross.
                self.layer_rows(start, end)?
                    .into_iter()
                    .map(flag_row)
                    .collect()
            } else {
                self.scene
                    .call_method1("candidates", (start, end, fields))
                    .and_then(|v| v.extract())
                    .map_err(|_| invalid_scene())?
            };
            if rows.len() != end - start {
                return Err(invalid_scene());
            }
            visit_rows(&rows, &mut visit)?;
            if let Some(saved) = &mut reusable {
                for (id, name, layer, material, _, prototype, _, _) in &rows {
                    bytes += id.capacity()
                        + name.capacity()
                        + layer.as_ref().map_or(0, String::capacity)
                        + material.as_ref().map_or(0, String::capacity)
                        + prototype.as_ref().map_or(0, String::capacity);
                }
                if bytes <= MAX_BYTES {
                    saved.extend(rows);
                } else {
                    reusable = None;
                }
            }
        }
        if let (Some(rows), Some(slot)) = (reusable, &self.projection) {
            let _ = slot.set(Projection { fields, rows });
        }
        Ok(count)
    }

    fn consistent_definition(&self, id: &str) -> Result<bool> {
        read(self.scene.call_method1("consistent_definition", (id,)))
    }

    fn document_data(&self, key: &str) -> Result<Option<serde_json::Value>> {
        let encoded = self
            .scene
            .call_method1("document_data", (key,))
            .map_err(|_| invalid_scene())?;
        if encoded.is_none() {
            return Ok(None);
        }
        let bytes: &[u8] = encoded.extract().map_err(|_| invalid_scene())?;
        serde_json::from_slice(bytes)
            .map(Some)
            .map_err(|_| invalid_scene())
    }

    fn document_data_count(&self) -> Result<usize> {
        self.scene
            .call_method1("document_data_count", (super::data::PREFIX,))
            .and_then(|count| count.extract())
            .map_err(|_| invalid_scene())
    }

    fn layer(&self, name: &str) -> Result<Option<Layer>> {
        read(self.scene.call_method1("layer", (name,)))
    }

    fn layers(&self, offset: usize, limit: usize) -> Result<(usize, Vec<Layer>)> {
        read(self.scene.call_method1("layers", (offset, limit)))
    }

    fn supports_color_edit(&self, name: &str) -> Result<bool> {
        read(self.scene.call_method1("supports_color_edit", (name,)))
    }

    fn material(&self, name: &str) -> Result<Option<Material>> {
        read(self.scene.call_method1("material", (name,)))
    }

    fn materials(&self, offset: usize, limit: usize) -> Result<(usize, Vec<Material>)> {
        read(self.scene.call_method1("materials", (offset, limit)))
    }

    fn can_promote(&self, id: &str) -> Result<bool> {
        read(self.scene.call_method1("can_promote", (id,)))
    }

    fn profile(&self, id: &str, want_wire: bool) -> Result<Option<super::profile::Input>> {
        type Profile = (Vec<[f64; 3]>, Vec<[usize; 2]>, Vec<Vec<usize>>, bool);
        let source = self
            .scene
            .call_method1("profile", (id, want_wire))
            .map_err(|_| invalid_scene())?;
        let record: Option<Profile> = depythonize(&source).map_err(|_| invalid_scene())?;
        let Some((points, edges, rings, measured)) = record else {
            return Ok(None);
        };
        if want_wire {
            if !rings.is_empty() {
                return Ok(None);
            }
            let mut ids = Vec::new();
            let wire = super::linework::ordered(points, Some(edges), 1., &mut ids)?;
            return Ok(Some(super::profile::Input {
                mesh: super::Mesh::from_graph(wire),
                vertices: measured.then_some(ids),
            }));
        }
        let n = points.len();
        if !(3..=super::profile::MAX_CORNERS).contains(&n)
            || edges.len() != n
            || rings.is_empty()
            || rings.len() > super::profile::MAX_HOLES + 1
            || rings.iter().map(Vec::len).sum::<usize>() != n
        {
            return Ok(None);
        }
        // Reject damaged graphs and extra edges. Rebuilding only the face
        // would otherwise discard unrelated information on the same mesh.
        use std::collections::HashSet;
        let key = |[a, b]: [usize; 2]| (a.min(b), a.max(b));
        let mut links = edges.into_iter().map(key).collect::<HashSet<_>>();
        let mut seen = vec![false; n];
        let mut loops = Vec::with_capacity(rings.len());
        for ring in &rings {
            if ring.len() < 3 {
                return Ok(None);
            }
            let mut outline = Vec::with_capacity(ring.len());
            for (&i, &j) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                if i >= n || seen[i] || !links.remove(&key([i, j])) || points[i][2] != 0. {
                    return Ok(None);
                }
                seen[i] = true;
                outline.push([points[i][0], points[i][1]]);
            }
            loops.push(outline);
        }
        let outer = loops.remove(0);
        let negative_z = rings
            .iter()
            .flatten()
            .enumerate()
            .filter_map(|(j, &i)| points[i][2].is_sign_negative().then_some(j));
        let mesh = super::Mesh::stored_profile(outer, loops, negative_z)?;
        // Winding and precision changes are allowed at creation only.
        // Do not silently reverse or snap an existing authored face.
        if !mesh
            .wire()
            .points
            .iter()
            .copied()
            .eq(rings.iter().flatten().map(|&i| points[i]))
        {
            return Ok(None);
        }
        // Polygon construction emits the validated rings in sequence. A
        // workbench profile may still have its original, shuffled wire order.
        let vertices = measured.then(|| {
            let mut ids = vec![0; n];
            for (i, &host) in rings.iter().flatten().enumerate() {
                ids[host] = i as u16;
            }
            ids
        });
        Ok(Some(super::profile::Input { mesh, vertices }))
    }

    fn prism(&self, id: &str, shared: bool) -> Result<Option<super::Mesh>> {
        let record = self
            .scene
            .call_method1("prism", (id, shared))
            .map_err(|_| invalid_scene())?;
        if record.is_instance_of::<pyo3::types::PyString>() {
            return super::fail(
                "definition_conflict",
                "The mesh is also used outside this editable definition.",
            );
        }
        let mesh = ordered_prism(&record, self.last_cylinder.take());
        if let Some(item) = mesh.as_ref().filter(|m| m.source().is_some()) {
            self.last_cylinder.set(Some(item.clone()));
        }
        Ok(mesh)
    }

    fn local_measurement(&self, id: &str) -> Result<super::geometry::Extent> {
        let summary: Option<Measurement> =
            read(self.scene.call_method1("local_measurement", (id,)))?;
        summary.map(Into::into).ok_or_else(|| {
            Failure::new(
                "geometry",
                "Measure a nonempty leaf mesh with a supported axis-aligned placement.",
            )
        })
    }

    fn edges(&self, id: &str, offset: usize, limit: usize) -> Result<super::edges::Page> {
        let record = self
            .scene
            .call_method1("edge_page", (id, offset, limit))
            .map_err(|_| invalid_scene())?;
        if record.is_none() {
            return super::fail(
                "placement",
                "Read an axis-aligned leaf without child objects or managed geometry.",
            );
        }
        if record.is_instance_of::<pyo3::types::PyString>() {
            return super::fail(
                "limit",
                "Choose a group with at most 8192 vertices and 32768 edges.",
            );
        }
        if record.is_instance_of::<pyo3::types::PyTuple>() {
            record.extract().map_err(|_| invalid_scene())
        } else {
            indexed_edges(&record, offset, limit).ok_or_else(invalid_scene)
        }
    }

    fn solid_stamp(&self, name: &str) -> Result<bool> {
        read(self.scene.call_method1("solid_stamp", (name,)))
    }

    fn mesh_attributes(
        &self,
        id: &str,
        scope: Option<&super::attributes::Selection>,
    ) -> Result<formo_api::MeshAttributes> {
        let selected = scope.map(|s| (s.edges.as_slice(), s.faces.as_slice()));
        let data: Option<formo_api::MeshAttributes> =
            read(self.scene.call_method1("mesh_attributes", (id, selected)))?;
        data.ok_or_else(|| Failure::new("limit", "Select fewer attributed elements."))
    }

    fn editable_mesh(
        &self,
        id: &str,
        scope: Option<formo_api::ComponentScope>,
        staged: Option<&super::Mesh>,
        edit: &formo_api::TopologyEdit,
    ) -> Result<Option<super::Mesh>> {
        let sharing = scope.map(|s| matches!(s, formo_api::ComponentScope::Definition { .. }));
        let result = self
            .scene
            .call_method1("editable_topology", (id, sharing))
            .map_err(|_| invalid_scene())?;
        if result.is_instance_of::<pyo3::types::PyString>() {
            return super::fail("definition_conflict", "The definition has other uses.");
        }
        let Some((explicit,)) = result
            .extract::<Option<(bool,)>>()
            .map_err(|_| invalid_scene())?
        else {
            return Ok(None);
        };
        if let Some(mesh) = staged {
            return Ok(Some(mesh.clone()));
        }
        // Rebuilding the indexed graph below would otherwise turn an
        // untagged profile into an explicit mesh before eligibility checks.
        let snapshot = self.topology(id, None)?;
        super::topology::check_source(edit, explicit, &snapshot.graph, false)?;
        let mut mesh = snapshot.editable()?;
        let attrs = self.mesh_attributes(id, None)?;
        if !attrs.is_empty() {
            let n = mesh.local();
            super::attributes::check(&attrs, n.edges, n.faces)?;
            mesh.set_attributes(attrs);
        }
        Ok(Some(mesh))
    }

    fn topology(
        &self,
        id: &str,
        partitions: Option<&mut Vec<usize>>,
    ) -> Result<super::topology::Snapshot> {
        self.read_graph(id, partitions, false)
    }

    fn surface_topology(&self, id: &str) -> Result<super::topology::Snapshot> {
        self.read_graph(id, None, true)
    }

    fn surface(
        &self,
        id: &str,
        orientation: Orientation,
        _member: Option<&super::Mesh>,
    ) -> Result<Arc<Surface>> {
        let record = match self.surface_inputs.borrow().get(id) {
            Some(input) => input.clone(),
            None => self
                .scene
                .call_method1("surface", (id,))
                .map_err(|_| invalid_scene())?,
        };
        if record.is_instance_of::<pyo3::types::PyString>() {
            return Err(Failure::new(
                "placement",
                "Inspect an axis-aligned mesh without children, images or managed openings.",
            ));
        }
        if record.is_none() {
            return Err(Failure::new(
                "limit",
                "Select a nonempty mesh within the analysis budget.",
            ));
        }
        project(&record, id, orientation, &self.journal.projections).ok_or_else(|| {
            Failure::new(
                "geometry",
                "Cannot inspect this mesh without changing its face boundaries.",
            )
        })
    }

    fn check_preview(&mut self, patch: Patch) -> Result<()> {
        self.check_retired(&patch)
    }

    fn commit(
        &mut self,
        patch: Patch,
        receipt: super::Receipt,
    ) -> Result<std::sync::Arc<formo_api::Changes>> {
        let forward = std::sync::Arc::clone(&receipt.forward);
        self.check_retired(&patch)?;
        // Check before packaging or invoking any workbench mutation.
        if self
            .menu_turn
            .as_ref()
            .is_some_and(|turn| !patch.edited.iter().all(|c| turn.matches(c)))
        {
            return Err(Failure::new(
                "precision",
                "The rotation needs the general transform tool.",
            ));
        }
        let py = self.scene.py();
        let data = live_patch(py, &patch, self.flag_edit).map_err(|_| invalid_scene())?;
        let changes = Py::new(py, ModelChanges(receipt)).map_err(|_| invalid_scene())?;
        self.scene
            .call_method1("commit", (data, changes))
            .map_err(|_| {
                Failure::new("commit", "The workbench could not commit the model batch.")
            })?;
        self.ctx.generation += 1;
        Ok(forward)
    }

    fn history(&mut self, action: Action) -> Result<(Arc<Changes>, String)> {
        let undo = action == Action::Undo;
        let changes: Option<PyRefMut<'_, ModelChanges>> = self
            .scene
            .call_method1("history", (undo,))
            .and_then(|value| value.extract().map_err(PyErr::from))
            .map_err(|_| {
                Failure::new(
                    "document",
                    "The workbench could not replay the model batch.",
                )
            })?;
        let mut changes = changes.ok_or_else(|| {
            Failure::new(
                "history",
                "The next history entry is not an available model batch.",
            )
        })?;
        self.ctx.generation += 1;
        Ok(if undo {
            changes.0.undo()
        } else {
            changes.0.redo()
        })
    }
}

/// Trusted menu actions already checked the desktop revision. Pass typed
/// steps to the same planner, without encoding or echoing a JSON recipe.
fn dispatch_menu(mut live: Live<'_>, action: Action, steps: Vec<formo_api::Step>) -> Result<()> {
    let mut request = formo_api::Request::new(action);
    request.base = Some(live.ctx.revision());
    request.steps = steps;
    super::dispatch(
        &mut live,
        Access::OWNER,
        request,
        formo_api::EventOrigin::Menu,
        &super::RequestControl::default(),
        &formo_api::EventSource {
            entry: formo_api::EventEntry::Workbench,
            plugin_command: None,
        },
    )
    .map(|_| ())
}

fn menu(live: Live<'_>, action: Action, steps: Vec<formo_api::Step>) -> PyResult<()> {
    dispatch_menu(live, action, steps)
        .map_err(|failure| pyo3::exceptions::PyValueError::new_err(failure.message))
}

/// A menu color change is the same document-wide resource edit as a recipe.
#[pyfunction]
pub(crate) fn model_material_color(
    scene: Bound<'_, PyAny>,
    name: String,
    rgb: [u8; 3],
) -> PyResult<bool> {
    menu(
        Live::new(scene)?,
        Action::Apply,
        vec![formo_api::Step::SetMaterialColor { name, rgb }],
    )?;
    Ok(true)
}

/// The desktop's explicit activation gesture can also request show and
/// unlock in one transaction. A recipe's ActivateLayer never changes flags.
#[pyfunction]
#[pyo3(signature = (scene,name,activate,visible=None,locked=None))]
pub(crate) fn model_layer(
    scene: Bound<'_, PyAny>,
    name: String,
    activate: bool,
    visible: Option<bool>,
    locked: Option<bool>,
) -> PyResult<bool> {
    use formo_api::Step;

    let mut steps = Vec::new();
    if visible.is_some() || locked.is_some() {
        steps.push(Step::SetLayerState {
            name: name.clone(),
            visible,
            locked,
        });
    }
    if activate {
        steps.push(Step::ActivateLayer { name });
    } else if steps.is_empty() {
        let Ok(name) = super::batch::name(name) else {
            return Ok(false);
        };
        steps.push(Step::DefineLayer { name });
    }
    menu(Live::new(scene)?, Action::Apply, steps)?;
    Ok(true)
}

/// The desktop resolves the selection and document context. Define exactly
/// one attribute operation, with the same limits as all recipe clients.
#[pyfunction]
#[pyo3(signature = (scene, rows, layer=None, names=None, material=None))]
pub(crate) fn model_edit_groups(
    scene: Bound<'_, PyAny>,
    rows: Vec<MenuAttribute>,
    layer: Option<String>,
    names: Option<Vec<String>>,
    material: Option<String>,
) -> PyResult<bool> {
    use formo_api::{ObjectEdit, Step, MAX_OBJECT_EDITS};

    if rows.len() > MAX_OBJECT_EDITS || rows.iter().any(|r| !super::batch::valid_id(&r.0)) {
        return Ok(false);
    }
    let edit = match (layer, names, material) {
        (Some(layer), None, None) => ObjectEdit::AssignLayer { layer },
        (None, None, Some(material)) => ObjectEdit::Paint { material },
        (None, Some(names), None) => {
            let Ok(names) = names
                .into_iter()
                .map(super::batch::name)
                .collect::<Result<Vec<_>>>()
            else {
                return Ok(false);
            };
            ObjectEdit::Rename { names }
        }
        _ => {
            return Err(pyo3::exceptions::PyValueError::new_err(
                "Choose one group attribute.",
            ))
        }
    };
    let mut live = Live::new(scene)?;
    let targets = live.select(rows.into_iter().map(|(id, name, layer, owner)| {
        (id, name, layer, None, (true, false, false), owner, None, 0)
    }));
    menu(
        live,
        Action::Apply,
        vec![Step::EditObjects { targets, edit }],
    )?;
    Ok(true)
}

/// Project the desktop selection to the same fields as a filtered flag edit.
#[pyfunction]
#[pyo3(signature = (scene, rows, hidden=None, locked=None))]
pub(crate) fn model_group_state(
    scene: Bound<'_, PyAny>,
    rows: Vec<LayerRow>,
    hidden: Option<bool>,
    locked: Option<bool>,
) -> PyResult<bool> {
    use formo_api::{ObjectEdit, Step, MAX_OBJECT_EDITS};

    if rows.len() > MAX_OBJECT_EDITS || rows.iter().any(|r| !super::batch::valid_id(&r.0)) {
        return Ok(false);
    }
    let edit = match (hidden, locked) {
        (Some(hidden), None) => ObjectEdit::SetHidden { hidden },
        (None, Some(locked)) => ObjectEdit::SetLocked { locked },
        _ => {
            return Err(pyo3::exceptions::PyValueError::new_err(
                "Choose one group flag.",
            ))
        }
    };
    let mut live = Live::new(scene)?;
    let targets = live.select(rows.into_iter().map(flag_row));
    dispatch_menu(
        live,
        Action::Apply,
        vec![Step::EditObjects { targets, edit }],
    )
    .map_err(|failure| {
        let message = if failure.code == "locked" {
            "Choose an editable object.".to_owned()
        } else {
            failure.message
        };
        pyo3::exceptions::PyValueError::new_err(message)
    })?;
    Ok(true)
}

type MenuPlacement = (String, Option<String>, Option<String>, Pose, usize);

/// Keep general workbench transforms (off-axis or scaled matrices, world-space
/// vertices and managed groups) in their existing command. Only a planning
/// refusal can return control to it. A commit error is always final.
#[pyfunction]
pub(crate) fn model_move_groups(
    scene: Bound<'_, PyAny>,
    rows: Vec<MenuPlacement>,
    delta: [f64; 3],
) -> PyResult<bool> {
    transform_groups(
        scene,
        rows,
        formo_api::ObjectEdit::Translate { delta },
        None,
    )
}

#[pyfunction]
pub(crate) fn model_rotate_groups(
    scene: Bound<'_, PyAny>,
    rows: Vec<MenuPlacement>,
    direction: [f32; 3],
    degrees: i32,
    pivot: [f64; 3],
    offsets: [[f32; 3]; 2],
) -> PyResult<bool> {
    use formo_api::Axis;
    let (axis, sign) = match direction {
        [s, 0., 0.] if s.abs() == 1. => (Axis::X, s),
        [0., s, 0.] if s.abs() == 1. => (Axis::Y, s),
        [0., 0., s] if s.abs() == 1. => (Axis::Z, s),
        _ => return Ok(false),
    };
    let degrees = (degrees.rem_euclid(360) * sign as i32).rem_euclid(360);
    if !matches!(degrees, 90 | 180 | 270) {
        return Ok(false);
    }
    transform_groups(
        scene,
        rows,
        formo_api::ObjectEdit::Rotate {
            axis: axis.into(),
            degrees: f64::from(degrees),
            pivot: Some(pivot),
        },
        Some(MenuTurn {
            forward: Orientation::turn(axis, degrees as u16),
            reverse: Orientation::turn(axis, (360 - degrees) as u16),
            offsets,
        }),
    )
}

fn transform_groups(
    scene: Bound<'_, PyAny>,
    rows: Vec<MenuPlacement>,
    edit: formo_api::ObjectEdit,
    turn: Option<MenuTurn>,
) -> PyResult<bool> {
    use formo_api::{Step, MAX_OBJECT_EDITS};
    if rows.len() > MAX_OBJECT_EDITS || rows.iter().any(|r| !super::batch::valid_id(&r.0)) {
        return Ok(false);
    }
    let mut live = Live::new(scene)?;
    live.menu_turn = turn;
    let has_tree = rows.iter().any(|row| row.4 != 0);
    let targets = live.select(rows.into_iter().map(|(id, layer, owner, pose, children)| {
        (
            id,
            String::new(),
            layer,
            None,
            (true, false, false),
            owner,
            Some(pose),
            children,
        )
    }));
    let steps = vec![Step::EditObjects { targets, edit }];
    match dispatch_menu(live, Action::Apply, steps) {
        Ok(_) => Ok(true),
        Err(failure)
            if matches!(
                failure.code.as_str(),
                "placement" | "geometry" | "range" | "precision"
            ) || (has_tree && failure.code == "limit") =>
        {
            Ok(false)
        }
        Err(failure) => Err(pyo3::exceptions::PyValueError::new_err(failure.message)),
    }
}

/// The workbench menu already resolved a single editable selection.
#[pyfunction]
pub(crate) fn model_promote_group(
    scene: Bound<'_, PyAny>,
    id: String,
    name: String,
) -> PyResult<bool> {
    use formo_api::{Step, Target};

    // Longer workbench names and unsupported placements stay in the
    // broader group command. Once dispatched, a failed edit is final.
    let Ok(name) = super::batch::name(name) else {
        return Ok(false);
    };
    if !super::batch::valid_id(&id) {
        return Ok(false);
    }
    let target = Target::Id { id };
    menu(
        Live::new(scene)?,
        Action::Apply,
        vec![
            Step::MakeComponent {
                target: target.clone(),
            },
            Step::Rename { target, name },
        ],
    )?;
    Ok(true)
}

/// Trusted workbench history action. The menu has selected a model batch
/// at the top of the real document stack. Publish through the same dispatcher
/// without sending a second copy of its event through the menu response.
#[pyfunction]
pub(crate) fn model_replay(scene: Bound<'_, PyAny>, redo: bool) -> PyResult<()> {
    menu(
        Live::new(scene)?,
        if redo { Action::Redo } else { Action::Undo },
        vec![],
    )
}

#[derive(FromPyObject)]
enum DimensionPath {
    Groups(Vec<String>),
    Escaped(String),
}

// Loose and untransformed geometry may have no FM prototype.
type Endpoint = (String, DimensionPath, Option<usize>, usize, u8, [f64; 3]);

fn endpoint_proof(
    ns: uuid::Uuid,
    (side, path, proto, edge, end, local): Endpoint,
) -> Option<String> {
    use super::dimensions::proof::stamp;
    use serde_json::value::RawValue;
    const DEPTH: usize = super::hierarchy::MAX_DEPTH + 1;
    if !matches!(side.as_str(), "a" | "b") || end > 1 {
        return None;
    }
    let address = (proto, edge, end);
    match path {
        DimensionPath::Groups(ids) if ids.len() <= DEPTH && !ids.iter().any(String::is_empty) => {
            stamp(ns, &side, &ids, address, local)
        }
        // Old JSON can contain a lone surrogate that Rust str cannot hold.
        // Retain its canonical ASCII spelling, only inside a path of strings.
        DimensionPath::Escaped(text) if text.is_ascii() => {
            let ids: Vec<&RawValue> = serde_json::from_str(&text).ok()?;
            if ids.len() > DEPTH
                || ids
                    .iter()
                    .any(|s| !s.get().starts_with('"') || s.get().len() <= 2)
            {
                return None;
            }
            stamp(ns, &side, &ids, address, local)
        }
        _ => None,
    }
}

/// A batch contains only resolved addresses, never a document or mesh.
#[pyfunction]
pub(crate) fn model_dimension_proofs(
    namespace: &[u8],
    rows: &Bound<'_, pyo3::types::PyList>,
) -> PyResult<Vec<Option<String>>> {
    use pyo3::exceptions::PyValueError;
    let namespace = uuid::Uuid::from_slice(namespace)
        .map_err(|_| PyValueError::new_err("Invalid dimension namespace"))?;
    if rows.len() > 512 {
        return Err(PyValueError::new_err(
            "At most 512 dimension endpoints per batch",
        ));
    }
    rows.iter()
        .map(|item| Ok(endpoint_proof(namespace, item.extract()?)))
        .collect()
}

/// This adapter exchanges only the exact signed axes supported by the live host.
#[pyfunction]
pub(crate) fn model_orientation(matrix: [f64; 16]) -> Option<(u16, bool, Option<Signed>)> {
    Orientation::read(&matrix).filter(|o| o.aligned()).map(|o| {
        (
            o.degrees,
            o.mirrored,
            o.frame.and_then(formo_api::Frame::signed),
        )
    })
}

#[pyfunction]
pub(crate) fn model_request<'py>(
    scene: Bound<'py, PyAny>,
    request: &[u8],
    allow_edit: bool,
) -> PyResult<Bound<'py, PyAny>> {
    let py = scene.py();
    let mut live = Live::new(scene)?;
    let access = if allow_edit {
        Access::OWNER
    } else {
        Access::READ
    };
    // The live owner is issued by the workbench. Never forward its value or
    // trust a remote claim about a particular registered guest or transport.
    let entry = if live.scene.getattr("owner")?.is_none() {
        formo_api::EventEntry::Workbench
    } else {
        formo_api::EventEntry::Bridge
    };
    let mut reply = super::execute_json(&mut live, access, request, entry);
    // The two large paged results can each repeat their field names up to
    // 1024 times. Leave envelope, errors and all other outcomes to serde.
    enum Rows {
        Edges(Vec<formo_api::EdgeInfo>),
        Children(Vec<formo_api::Child>),
    }
    let mut pages = Vec::new();
    for (i, result) in reply.results.iter_mut().enumerate() {
        let rows = match result {
            formo_api::Outcome::Edges { items, .. } if !items.is_empty() => {
                Rows::Edges(std::mem::take(items))
            }
            formo_api::Outcome::Children { items, .. } if !items.is_empty() => {
                Rows::Children(std::mem::take(items))
            }
            _ => continue,
        };
        pages.push((i, rows));
    }
    let answer = pythonize(py, &reply)?;
    if !pages.is_empty() {
        let results = answer.get_item("results")?;
        for (i, rows) in pages {
            let list = results.get_item(i)?.get_item("items")?;
            let output = list.cast::<pyo3::types::PyList>()?;
            match rows {
                Rows::Edges(edges) => append_edges(py, output, edges)?,
                Rows::Children(children) => append_children(py, output, children)?,
            }
        }
    }
    Ok(answer)
}

fn append_children<'py>(
    py: Python<'py>,
    output: &Bound<'py, pyo3::types::PyList>,
    children: Vec<formo_api::Child>,
) -> PyResult<()> {
    use pyo3::types::{PyDict, PyListMethods, PyTuple};
    // Only the 48 signed axis frames can recur. They contain nothing but
    // immutable integers and tuples. Each placement and row gets its own dict.
    let mut frames = std::collections::HashMap::new();
    let mut pose = |formo_api::Placement {
                        origin: [x, y, z],
                        frame,
                    }|
     -> PyResult<Bound<'py, PyDict>> {
        let result = PyDict::new(py);
        result.set_item(pyo3::intern!(py, "origin"), (x, y, z))?;
        let axes: &Bound<'py, PyTuple> = match frames.entry(frame) {
            std::collections::hash_map::Entry::Occupied(saved) => saved.into_mut(),
            std::collections::hash_map::Entry::Vacant(slot) => {
                let [[a, b, c], [d, e, f], [g, h, i]] = frame.signed().expect("axis placement");
                slot.insert(((a, b, c), (d, e, f), (g, h, i)).into_pyobject(py)?)
            }
        };
        result.set_item(pyo3::intern!(py, "frame"), axes)?;
        Ok(result)
    };
    for formo_api::Child {
        id,
        name,
        component,
        child_count,
        layer,
        material,
        hidden,
        locked,
        instance_scale: _,
        scale_factors: _,
        drawing_axes: _,
        local,
        world,
    } in children
    {
        let row = PyDict::new(py);
        row.set_item(pyo3::intern!(py, "id"), id)?;
        row.set_item(pyo3::intern!(py, "name"), name)?;
        row.set_item(pyo3::intern!(py, "component"), component)?;
        row.set_item(pyo3::intern!(py, "child_count"), child_count)?;
        row.set_item(pyo3::intern!(py, "layer"), layer)?;
        row.set_item(pyo3::intern!(py, "material"), material)?;
        row.set_item(pyo3::intern!(py, "hidden"), hidden)?;
        row.set_item(pyo3::intern!(py, "locked"), locked)?;
        row.set_item(pyo3::intern!(py, "local"), pose(local)?)?;
        row.set_item(pyo3::intern!(py, "world"), pose(world)?)?;
        output.append(row)?;
    }
    Ok(())
}

fn append_edges<'py>(
    py: Python<'py>,
    output: &Bound<'py, pyo3::types::PyList>,
    edges: Vec<formo_api::EdgeInfo>,
) -> PyResult<()> {
    use pyo3::types::{PyDict, PyDictMethods, PyListMethods};
    // Exhaustively unpack the row to catch additions to the wire format.
    let keys = [
        "index", "vertices", "start", "end", "length_m", "faces", "soft", "hidden", "curved",
    ]
    .map(|name| pyo3::types::PyString::intern(py, name));
    for formo_api::EdgeInfo {
        index,
        vertices: [a, b],
        start: [x, y, z],
        end: [u, v, w],
        length_m,
        faces,
        soft,
        hidden,
        curved,
    } in edges
    {
        let row = PyDict::new(py);
        row.set_item(&keys[0], index)?;
        row.set_item(&keys[1], (a, b))?;
        row.set_item(&keys[2], (x, y, z))?;
        row.set_item(&keys[3], (u, v, w))?;
        row.set_item(&keys[4], length_m)?;
        row.set_item(&keys[5], faces)?;
        row.set_item(&keys[6], soft)?;
        row.set_item(&keys[7], hidden)?;
        row.set_item(&keys[8], curved)?;
        output.append(row)?;
    }
    Ok(())
}

#[pyfunction]
pub(crate) fn model_schema(py: Python<'_>) -> PyResult<Bound<'_, PyAny>> {
    Ok(pythonize(py, &formo_api::request_schema())?)
}

/// Read only this page from the authoritative cached plan. All arrays
/// remain owned by the mesh. No per-row Python containers or copies of
/// the vertex table are needed to project the endpoints.
fn indexed_edges(
    record: &Bound<'_, PyAny>,
    offset: usize,
    limit: usize,
) -> Option<super::edges::Page> {
    use numpy::{PyReadonlyArray1, PyReadonlyArray2, PyUntypedArrayMethods};
    use pyo3::types::{PyList, PyListMethods};
    let points: PyReadonlyArray2<'_, f64> = record.getattr("pos").ok()?.extract().ok()?;
    let pairs: PyReadonlyArray2<'_, i64> = record.getattr("edges").ok()?.extract().ok()?;
    let start: PyReadonlyArray1<'_, i64> = record.getattr("ef_start").ok()?.extract().ok()?;
    let soft: PyReadonlyArray1<'_, bool> = record.getattr("soft").ok()?.extract().ok()?;
    let hidden: PyReadonlyArray1<'_, bool> = record.getattr("hidden").ok()?.extract().ok()?;
    let curves = record.getattr("curve").ok()?.cast_into::<PyList>().ok()?;
    let total = pairs.shape()[0];
    if points.shape()[1] != 3
        || pairs.shape()[1] != 2
        || total > 32768
        || points.shape()[0] > 8192
        || start.len() != total + 1
        || soft.len() != total
        || hidden.len() != total
        || curves.len() != total
    {
        return None;
    }
    let points = points.as_slice().ok()?.as_chunks::<3>().0;
    let pairs = pairs.as_slice().ok()?.as_chunks::<2>().0;
    let start = start.as_slice().ok()?;
    let soft = soft.as_slice().ok()?;
    let hidden = hidden.as_slice().ok()?;
    let end = total.min(offset + limit);
    let mut rows = Vec::with_capacity(end.saturating_sub(offset));
    for i in offset..end {
        let [a, b] = pairs[i].map(|x| x as usize);
        let faces = usize::try_from(start[i + 1].checked_sub(start[i])?).ok()?;
        rows.push((
            [a, b],
            [*points.get(a)?, *points.get(b)?],
            faces,
            soft[i],
            hidden[i],
            !curves.get_item(i).ok()?.is_none(),
        ));
    }
    Some((total, rows))
}

/// The FM reader proves an entire re-encoding. For a live edit compare the
/// affected mesh directly, without serializing the scene or realizing a plan.
fn ordered_prism(record: &Bound<'_, PyAny>, previous: Option<super::Mesh>) -> Option<super::Mesh> {
    use numpy::{PyReadonlyArray1, PyReadonlyArray2, PyUntypedArrayMethods};
    type Source<'py> = (
        PyReadonlyArray2<'py, f64>,
        PyReadonlyArray2<'py, i64>,
        PyReadonlyArray1<'py, i64>,
        PyReadonlyArray1<'py, i64>,
        PyReadonlyArray1<'py, i64>,
        PyReadonlyArray1<'py, bool>,
        Vec<Option<i64>>,
        Bound<'py, PyAny>,
    );
    let (points, edges, corners, sizes, counts, soft, curves, tag): Source<'_> =
        record.extract().ok()?;
    if points.shape()[1] != 3
        || points.shape()[0] > 4096
        || edges.shape()[1] != 2
        || edges.shape()[0] > 6144
        || counts.len() > 2050
        || corners.len() > 32768
        || sizes.len() > 2114
    {
        return None;
    }
    let points = points.as_slice().ok()?.as_chunks::<3>().0;
    let edges = edges.as_slice().ok()?.as_chunks::<2>().0;
    let sizes = sizes.as_slice().ok()?;
    let counts = counts.as_slice().ok()?;
    let corners = corners.as_slice().ok()?;
    let soft = soft.as_slice().ok()?;
    if soft.len() != edges.len() || curves.len() != edges.len() {
        return None;
    }
    let cylinder: Option<super::geometry::Cylinder> = depythonize(&tag).ok()?;
    let mesh = match previous {
        Some(last) if cylinder.is_some() && last.source() == cylinder => last,
        _ => super::prism::candidate(edges.len(), counts, sizes, cylinder, |i| {
            let &[a, b] = edges.get(i)?;
            Some([*points.get(a as usize)?, *points.get(b as usize)?])
        })
        .ok()?,
    };
    let wire = mesh.wire();
    if points.len() != wire.points.len()
        || edges.len() != wire.edges.len()
        || counts.len() != wire.faces.len()
    {
        return None;
    }
    let rims = if cylinder.is_some() {
        let (a, b) = (curves[0]?, curves[1]?);
        if a <= 0 || b <= 0 || a == b {
            return None;
        }
        [None, Some(a), Some(b)]
    } else {
        [None; 3]
    };
    // Both the planned and eager host assign vertices by first edge use.
    // Reject reordered or stray vertices, even at coincident coordinates.
    let mut order = vec![-1_i64; points.len()];
    let mut next = 0;
    for (i, expected) in wire.edges.iter().enumerate() {
        for (&v, &id) in expected.iter().zip(&edges[i]) {
            if order[v] == -1 {
                order[v] = next;
                next += 1;
            }
            if order[v] != id || wire.points[v] != *points.get(id as usize)? {
                return None;
            }
        }
        let role = wire.edge_roles.get(i).copied();
        if soft[i] != (role == Some(0)) || curves[i] != rims[role.unwrap_or(0) as usize] {
            return None;
        }
    }
    if next as usize != order.len() {
        return None;
    }
    let mut sizes = sizes.iter();
    let mut corners = corners.iter();
    for (i, indices) in wire.faces.iter().enumerate() {
        let holes = wire.holes_at(i);
        if counts[i] != (1 + holes.len()) as i64 {
            return None;
        }
        for ring in std::iter::once(indices).chain(holes) {
            if *sizes.next()? != ring.len() as i64
                || !ring.iter().all(|&v| corners.next() == Some(&order[v]))
            {
                return None;
            }
        }
    }
    (sizes.next().is_none() && corners.next().is_none()).then_some(mesh)
}

/// Preserve the original editable graph including isolated edges and holes.
/// Borrow the workbench plan, then copy only this definition into the reply.
fn graph(record: &Bound<'_, PyAny>) -> Option<formo_api::MeshTopology> {
    use crate::mesh_plan::partition_rows;
    use numpy::{PyReadonlyArray1, PyReadonlyArray2, PyUntypedArrayMethods};
    use pyo3::types::{PyList, PyListMethods};

    type Buffers<'py> = (
        PyReadonlyArray2<'py, f64>,
        PyReadonlyArray1<'py, i64>,
        PyReadonlyArray1<'py, i64>,
        PyReadonlyArray1<'py, i64>,
        PyReadonlyArray2<'py, i64>,
        PyReadonlyArray1<'py, bool>,
        PyReadonlyArray1<'py, bool>,
        Bound<'py, PyList>,
    );
    let (points, corners, sizes, counts, edges, soft, hidden, curves): Buffers<'_> =
        record.extract().ok()?;
    let ne = edges.shape()[0];
    if points.shape()[1] != 3
        || points.shape()[0] > 8192
        || edges.shape()[1] != 2
        || ne > 32768
        || counts.len() > 8192
        || corners.len() > 32768
        || soft.len() != ne
        || hidden.len() != ne
        || curves.len() != ne
    {
        return None;
    }
    let rings = partition_rows(corners.as_slice().ok()?, sizes.as_slice().ok()?, 3)?;
    let faces = partition_rows(&rings, counts.as_slice().ok()?, 1)?;
    let flags = |items: &[bool]| {
        items
            .iter()
            .enumerate()
            .filter_map(|(index, &value)| value.then_some(index))
            .collect()
    };
    // Negative or out-of-range references are rejected with the same checks
    // used for native definitions before any of these indices are consumed.
    Some(formo_api::MeshTopology {
        points: points.as_slice().ok()?.as_chunks::<3>().0.to_vec(),
        edges: edges
            .as_slice()
            .ok()?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| pair.map(|i| i as usize))
            .collect(),
        faces: faces
            .into_iter()
            .map(|face| {
                face.iter()
                    .map(|ring| ring.iter().map(|&i| i as usize).collect())
                    .collect()
            })
            .collect(),
        soft: flags(soft.as_slice().ok()?),
        hidden: flags(hidden.as_slice().ok()?),
        curved: curves
            .iter()
            .enumerate()
            .filter_map(|(i, v)| (!v.is_none()).then_some(i))
            .collect(),
    })
}

// Workbench buffers can be changed in place, including outside the model
// command dispatcher. Compare every input used to build the projection.
// No borrowed NumPy slices, mesh objects or workbench handles survive a call.
struct LiveProof {
    xyz: Box<[[u64; 3]]>,
    corners: Box<[i64]>,
    sizes: Box<[i64]>,
    counts: Box<[i64]>,
    loose: usize,
    hypot: Option<String>,
    cylinder: Option<super::geometry::Cylinder>,
}

/// Existing FORMO ring projection handles holes. A holed face must retain
/// every boundary edge exactly once. Reject incomplete triangulations.
fn project(
    record: &Bound<'_, PyAny>,
    id: &str,
    orientation: Orientation,
    reuse: &Reuse<LiveProof>,
) -> Option<Arc<Surface>> {
    use crate::facegeom::{self, V3};
    use crate::mesh_plan::partition_rows;
    use numpy::{PyReadonlyArray1, PyReadonlyArray2, PyUntypedArrayMethods};
    use sculta_core::{math::Vec3, PolyMesh};
    type Buffers<'py> = (
        PyReadonlyArray2<'py, f64>,
        PyReadonlyArray1<'py, i64>,
        PyReadonlyArray1<'py, i64>,
        PyReadonlyArray1<'py, i64>,
        usize,
        Option<String>,
        Bound<'py, PyAny>,
    );
    let (points, corners, sizes, counts, loose, hypot, source): Buffers<'_> =
        record.extract().ok()?;
    if points.shape()[1] != 3
        || points.shape()[0] > 8192
        || counts.len() > 8192
        || corners.len() > 32768
    {
        return None;
    }
    let points = points.as_slice().ok()?.as_chunks::<3>().0;
    let corners = corners.as_slice().ok()?;
    let sizes = sizes.as_slice().ok()?;
    let counts = counts.as_slice().ok()?;
    let cylinder = depythonize(&source).ok();
    if let Some(cached) = reuse.find(id, orientation, |key| {
        key.loose == loose
            && key.hypot == hypot
            && key.cylinder == cylinder
            && key.xyz.len() == points.len()
            && key.counts.as_ref() == counts
            && key.sizes.as_ref() == sizes
            && key.corners.as_ref() == corners
            && key
                .xyz
                .iter()
                .zip(points)
                .all(|(saved, p)| *saved == p.map(f64::to_bits))
    }) {
        return Some(cached);
    }
    let mut mesh = PolyMesh::new();
    let origin = Vec3::from_array(*points.first()?);
    for &p in points {
        if p.iter().any(|v| !v.is_finite() || v.abs() > 1e9) {
            return None;
        }
        mesh.add_vert(Vec3::from_array(p) - origin);
    }
    let mut ids = Vec::with_capacity(corners.len());
    for &index in corners {
        let index = u32::try_from(index).ok()?;
        if index as usize >= points.len() {
            return None;
        }
        ids.push(index);
    }
    let rings = partition_rows(&ids, sizes, 3)?;
    let faces = partition_rows(&rings, counts, 1)?;
    let has_holes = rings.len() > faces.len();
    let xyz = if has_holes {
        points
            .iter()
            .map(|&[x, y, z]| V3(x as f32, y as f32, z as f32))
            .collect::<Vec<_>>()
    } else {
        vec![]
    };
    let mut holed = std::collections::HashMap::new();
    let mut triangles = 0_usize;
    let mut seen = vec![0; points.len()];
    for (index, face) in faces.iter().enumerate() {
        let source = (index + 1) as u32;
        let count: usize = face.iter().map(|r| r.len()).sum();
        triangles += count + 2 * (face.len() - 1) - 2;
        if count > 2048 || triangles > 8192 {
            return None;
        }
        for &ring in *face {
            for &v in ring {
                if seen[v as usize] == source {
                    return None;
                }
                seen[v as usize] = source;
            }
        }
        if face.len() == 1 {
            mesh.add_face(
                face[0].iter().map(|&i| i as usize).collect::<Vec<_>>(),
                source,
                None,
            );
        } else {
            let h = crate::hypot_of(hypot.as_ref()?).ok()?;
            let n = facegeom::loop_normal(face[0].iter().map(|&i| xyz[i as usize]), h);
            let pieces = facegeom::triangles(&xyz, face, n, h);
            let alternate;
            let triangles = if super::analysis::intact(face, pieces.as_slice()) {
                pieces.as_slice()
            } else {
                alternate = super::profile::recover_xy(points, face)?;
                &alternate
            };
            let data = super::analysis::add_holed_face(
                &mut mesh,
                source,
                face[0].iter().map(|&i| i as usize),
                face.len() - 1,
                triangles.iter().map(|t| t.map(|i| i as usize)),
            );
            holed.insert(source, data);
        }
    }
    let data = Surface::new(mesh, origin, loose, holed, cylinder).oriented(orientation);
    reuse.insert(id, &data, || LiveProof {
        xyz: points.iter().map(|p| p.map(f64::to_bits)).collect(),
        corners: corners.into(),
        sizes: sizes.into(),
        counts: counts.into(),
        loose,
        hypot,
        cylinder,
    });
    Some(data)
}
