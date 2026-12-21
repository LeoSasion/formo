// SPDX-License-Identifier: GPL-3.0-or-later
//! Reopen attachment-free snapshots using one parser for geometry across
//! hosts. The reconstructed model must also pass a complete encoding check.
mod attributes;
mod display;
use super::{
    batch::name,
    fail,
    geometry::{Cylinder, Point},
    hierarchy::{Container, Pose, MAX_DEPTH},
    Creation, Mesh, Result,
};
use crate::jsondoc::{mesh_blocks, Block};
pub use display::FileView;
pub(super) use display::{Camera, Views};
use formo_api::{Failure, Layer, Object, DEFAULT_LAYER};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub const MAX_NATIVE_FILE_BYTES: usize = 64 * 1024 * 1024;

pub(super) fn unsupported() -> Failure {
    Failure::new(
        "unsupported_document",
        "Cannot preserve this file in the native model. Open it in the workbench.",
    )
}

/// Presentation settings from the workbench are retained with the document.
/// These never change the recipe's length unit or the metre geometry in FM.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DimensionStyle {
    pub decimals: u8,
    pub units: String,
    pub font_size: u8,
    pub color: [u8; 3],
    norma: String,
    base_step_mm: f64,
    pub ends: String,
    pub show_unit: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Units {
    pub length: String,
    pub precision: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    area: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    volume: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    area_precision: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    volume_precision: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle_precision: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decimal: Option<String>,
}

pub(super) struct Workbench {
    pub version: String,
    pub plain: bool,
    pub style: DimensionStyle,
    pub units: Option<Units>,
    pub omit_empty_materials: bool,
    // Workbench curves are assigned at creation, independently of file order.
    pub rims: HashMap<String, [u64; 2]>,
}

pub(super) struct Loaded {
    pub view: FileView,
    pub workbench: Option<Workbench>,
    pub dimensions: Vec<super::dimensions::Dimension>,
    pub repeated_history: bool,
    pub namespace: String,
    pub materials: super::Palette,
    pub layers: Vec<Layer>,
    pub plugin_data: super::data::Records,
    pub active_layer: Option<String>,
    pub objects: Vec<Creation>,
    pub shared: super::hierarchy::Shared,
    pub nested: super::hierarchy::NestedMeshes,
}

#[derive(Deserialize)]
struct File {
    app_version: String,
    igz_format: u8,
    layout: Option<String>,
    scene: Scene,
}

#[derive(Deserialize)]
struct Scene {
    ifc_namespace: String,
    #[serde(default)]
    groups: Vec<Group>,
    #[serde(default)]
    layers: Vec<LayerName>,
    active_layer: Option<String>,
    materials: Option<Vec<Paint>>,
    dimension_style: Option<DimensionStyle>,
    #[serde(default)]
    dimensions: Vec<super::dimensions::Dimension>,
    camera: Option<Box<Camera>>,
    views: Option<Box<Views>>,
    units: Option<Units>,
    #[serde(default)]
    plugin_data: super::data::Records,
    #[serde(default)]
    protos: Vec<Proto>,
}

#[derive(Deserialize)]
struct Proto {
    #[serde(rename = "_njb")]
    block: Option<usize>,
}

#[derive(Deserialize)]
struct LayerName {
    name: String,
    visible: Option<bool>,
    locked: Option<bool>,
}

#[derive(Deserialize)]
struct Paint {
    name: String,
    color: Point,
}

#[derive(Deserialize)]
struct Reference {
    mat: String,
}

#[derive(Deserialize)]
struct Group {
    #[serde(default)]
    children: Vec<Group>,
    uid: String,
    component: bool,
    #[serde(default)]
    hidden: bool,
    #[serde(default)]
    locked: bool,
    name: String,
    xform: [f64; 16],
    material: Option<Reference>,
    layer: Option<String>,
    ext: Option<Extension>,
    proto: usize,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Extension {
    Cylinder {
        #[serde(rename = "formo.cylinder.v1")]
        cylinder: Cylinder,
    },
    MeshRef {
        #[serde(rename = "formo.mesh.v1")]
        mesh: u8,
        #[serde(rename = "formo.topology.ref.v1")]
        reference: usize,
    },
    Mesh {
        #[serde(rename = "formo.mesh.v1")]
        mesh: u8,
        #[serde(rename = "formo.topology.v1", default)]
        history: Vec<formo_api::TopologyChange>,
    },
}

fn identity(text: &str, workbench_group: bool) -> bool {
    // Group.new_uid() in the workbench takes the first 16 hex digits.
    // Native groups and IFC document namespaces use full UUIDs.
    (text.len() == 32 || (workbench_group && text.len() == 16))
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

fn regular_rectangle(block: &Block) -> bool {
    // Preserve the compact template for a canonical rectangle. A general
    // quadrilateral can have a negative origin and a completely different shape.
    if block.counts.as_slice() != [1] || block.flags.len() != 4 || block.pos.len() < 24 {
        return false;
    }
    let (x, y) = (block.pos[3], block.pos[10]);
    x > 0.
        && y > 0.
        // A template cannot reproduce negative zero in a verified anchor.
        && block.pos[..24].iter().all(|v| v.is_sign_positive())
        && block.pos[..24]
            == [
                0., 0., 0., x, 0., 0., x, 0., 0., x, y, 0., x, y, 0., 0., y, 0., 0., y, 0., 0., 0.,
                0.,
            ]
}

/// FM encodes independent edges with explicit endpoints. Recover shared
/// vertex identity only for exactly equal positions, then run the normal
/// weld and edge checks. The full-file proof still checks flags and layers.
type PointIds = HashMap<[u64; 3], usize>;

fn endpoint_graph(pos: &[f64]) -> Result<(formo_api::MeshTopology, PointIds)> {
    use super::linework::MAX_ITEMS;
    let (rows, tail) = pos.as_chunks::<6>();
    if !(1..=MAX_ITEMS).contains(&rows.len()) || !tail.is_empty() {
        return Err(unsupported());
    }
    let mut ids = HashMap::new();
    let mut points = Vec::new();
    let mut edges = Vec::with_capacity(rows.len());
    for row in rows {
        let ends = [[row[0], row[1], row[2]], [row[3], row[4], row[5]]];
        edges.push(ends.map(|p| {
            let key = super::linework::key(p);
            *ids.entry(key).or_insert_with(|| {
                points.push(p);
                points.len() - 1
            })
        }));
        if points.len() > MAX_ITEMS {
            return Err(unsupported());
        }
    }
    Ok((
        formo_api::MeshTopology {
            points,
            edges,
            ..Default::default()
        },
        ids,
    ))
}

fn linework(pos: &[f64]) -> Result<Mesh> {
    let (graph, _) = endpoint_graph(pos)?;
    Mesh::linework(graph.points, Some(graph.edges), 1.)
}

/// Explicit FM meshes are opt-in. An untagged broken prism must not be
/// silently demoted to unstructured geometry on open.
fn explicit(block: &Block) -> Result<Mesh> {
    use super::linework::MAX_ITEMS;
    use crate::index_order::partition_rows;
    if block.flags.len().max(block.counts.len()) > MAX_ITEMS
        || block.sizes.len() > MAX_ITEMS
        || block.curves.iter().any(|&id| id != -1)
    {
        return Err(unsupported());
    }
    let (ends, loops) = block
        .pos
        .split_at_checked(6 * block.flags.len())
        .ok_or_else(unsupported)?;
    let (mut mesh, ids) = endpoint_graph(ends)?;
    let (corners, tail) = loops.as_chunks::<3>();
    if !tail.is_empty() || corners.len() > 3 * MAX_ITEMS {
        return Err(unsupported());
    }
    let rings = partition_rows(corners, &block.sizes, 3).ok_or_else(unsupported)?;
    for face in partition_rows(&rings, &block.counts, 1).ok_or_else(unsupported)? {
        let mut loops = Vec::with_capacity(face.len());
        for ring in face {
            let mut vertices = Vec::with_capacity(ring.len());
            for &p in *ring {
                vertices.push(*ids.get(&super::linework::key(p)).ok_or_else(unsupported)?);
            }
            loops.push(vertices);
        }
        mesh.faces.push(loops);
    }
    for (index, &flags) in block.flags.iter().enumerate() {
        if flags & 1 != 0 {
            mesh.soft.push(index);
        }
        if flags & 2 != 0 {
            mesh.hidden.push(index);
        }
    }
    let result = Mesh::explicit(mesh, 1., &mut Vec::new())?;
    if result.local().edges != block.flags.len() {
        return Err(unsupported());
    }
    Ok(result)
}

fn primitive(block: &Block, ext: Option<Extension>, reader: &Reader<'_>) -> Result<Mesh> {
    let mut mesh = match ext {
        Some(Extension::Mesh { mesh: 1, history }) => {
            super::topology::restore(explicit(block)?, history)?
        }
        Some(Extension::Mesh { .. } | Extension::MeshRef { .. }) => return Err(unsupported()),
        Some(Extension::Cylinder { cylinder }) => shape(block, Some(cylinder))?,
        None => shape(block, None)?,
    };
    // Sparse stamps use the encoded edge and face order. The complete FM
    // round-trip check also verifies that order for reconstructed primitives.
    if !block.attrs.is_empty() || !block.edge_materials.is_empty() || !block.layer_names.is_empty()
    {
        mesh.set_attributes(reader.attributes(block)?);
    }
    Ok(mesh)
}

fn shape(block: &Block, cylinder: Option<Cylinder>) -> Result<Mesh> {
    if block.counts.len() > 1 || cylinder.is_some() {
        return super::prism::candidate(
            block.flags.len(),
            &block.counts,
            &block.sizes,
            cylinder,
            |i| {
                let row = block.pos.get(i * 6..i * 6 + 6)?;
                Some([[row[0], row[1], row[2]], [row[3], row[4], row[5]]])
            },
        );
    }
    if block.counts.is_empty() {
        if block.pos.len() != 6 * block.flags.len() {
            return Err(unsupported());
        }
        return linework(&block.pos);
    }
    if regular_rectangle(block) {
        return Mesh::rectangle(block.pos[3], block.pos[10]);
    }
    // A flat profile can retain shuffled or reversed edges. Recover the
    // directed cycles, then compare all original edges and rings at open.
    let edges = block
        .pos
        .get(..block.flags.len() * 6)
        .ok_or_else(unsupported)?;
    let mut mesh = linework(edges)?;
    mesh.fill_profile()?;
    Ok(mesh)
}

struct Owner {
    id: String,
    mesh: Option<Mesh>,
    root_leaf: bool,
    root: String,
    opposite: Option<String>,
}

struct Reader<'a> {
    source: &'a [u8],
    protos: &'a [Proto],
    blocks: &'a [Block],
    namespace: &'a str,
    layers: &'a HashSet<&'a str>,
    palette: &'a super::Palette,
    workbench: &'a mut Option<Workbench>,
    owners: Vec<Option<Owner>>,
    repeated_history: bool,
    history_refs: bool,
    root: String,
    shared: super::hierarchy::Shared,
}

impl Reader<'_> {
    fn group(&mut self, group: Group, parent: Option<Pose>, depth: usize) -> Result<Creation> {
        let leaf = group.children.is_empty();
        if depth > MAX_DEPTH
            || !identity(&group.uid, self.workbench.is_some())
            || group.uid == self.namespace
            || group
                .layer
                .as_deref()
                .is_some_and(|s| s == DEFAULT_LAYER || !self.layers.contains(s))
        {
            return Err(unsupported());
        }
        let material = group.material.map(|r| r.mat);
        if material
            .as_ref()
            .is_some_and(|key| !self.palette.contains_key(key))
        {
            return Err(unsupported());
        }
        let pose = Pose::read(&group.xform)?;
        let world = match parent {
            Some(p) => p.child(pose)?,
            None => pose,
        };
        let root_leaf = parent.is_none() && leaf;
        // First use declares the next definition. Empty definitions can
        // occur on containers. A standalone leaf still needs real geometry.
        let (mesh, source) = if group.proto == self.owners.len() {
            let block = self.protos.get(group.proto).ok_or_else(unsupported)?.block;
            let mesh = if let Some(index) = block {
                let block = self.blocks.get(index).ok_or_else(unsupported)?;
                let mesh = primitive(block, group.ext, self)?;
                if let Some(meta) = self.workbench.as_mut() {
                    if mesh.source().is_some() {
                        let [a, b, ..] = block.curves.as_slice() else {
                            return Err(unsupported());
                        };
                        if *a < 1 || *b < 1 || a == b {
                            return Err(unsupported());
                        }
                        meta.rims.insert(group.uid.clone(), [*a as u64, *b as u64]);
                    }
                }
                Some(mesh)
            } else if leaf || group.ext.is_some() {
                return Err(unsupported());
            } else {
                None
            };
            if let Some(leaf_mesh) = &mesh {
                world.placed(leaf_mesh.extent())?;
            }
            let source = group.component.then(|| group.uid.clone());
            self.owners.push(source.as_ref().map(|id| Owner {
                id: id.clone(),
                root_leaf,
                mesh: mesh.clone(),
                opposite: None,
                root: if root_leaf {
                    String::new()
                } else {
                    self.root.clone()
                },
            }));
            (mesh, source)
        } else {
            let owner = self
                .owners
                .get_mut(group.proto)
                .and_then(Option::as_mut)
                .filter(|_| group.component)
                .ok_or_else(unsupported)?;
            // A history reference can only point to this very prototype,
            // whose original ordered mesh and transition chain were verified.
            let trail = owner
                .mesh
                .as_ref()
                .and_then(Mesh::history)
                .filter(|v| !v.is_empty());
            match (&group.ext, trail) {
                (Some(Extension::MeshRef { mesh: 1, reference }), Some(_))
                    if *reference == group.proto && !self.repeated_history =>
                {
                    self.history_refs = true
                }
                (Some(Extension::Mesh { mesh: 1, history }), Some(expected))
                    if history == expected.as_ref() && !self.history_refs =>
                {
                    self.repeated_history = true
                }
                (Some(Extension::MeshRef { .. }), _) | (_, Some(_)) => return Err(unsupported()),
                _ => {}
            }
            if let Some(source_mesh) = &owner.mesh {
                world.placed(source_mesh.extent())?;
            } else if leaf {
                return Err(unsupported());
            }
            if owner.root_leaf == root_leaf {
                (None, Some(owner.id.clone()))
            } else if let Some(id) = &owner.opposite {
                (None, Some(id.clone()))
            } else {
                // A real mesh is required for any top-level leaf. Keep an
                // immutable handle at the first use in each scope. Cloning
                // Mesh does not copy its tessellation or analysis caches.
                let mesh = owner.mesh.clone().ok_or_else(unsupported)?;
                let (top, nested, root) = if root_leaf {
                    (&group.uid, &owner.id, &owner.root)
                } else {
                    (&owner.id, &group.uid, &self.root)
                };
                self.shared.insert(
                    top.clone(),
                    super::hierarchy::Embedded {
                        id: nested.clone(),
                        root: root.clone(),
                        original: owner.id.clone(),
                    },
                );
                if let Some(meta) = self.workbench.as_mut() {
                    if let Some(&rims) = meta.rims.get(&owner.id) {
                        meta.rims.insert(group.uid.clone(), rims);
                    }
                }
                owner.opposite = Some(group.uid.clone());
                (Some(mesh), Some(group.uid.clone()))
            }
        };
        let child_count = group.children.len();
        let (container, prototype_id) = if leaf {
            (None, source)
        } else {
            let children = group
                .children
                .into_iter()
                .map(|child| self.group(child, Some(world), depth + 1))
                .collect::<Result<Vec<_>>>()?;
            (Some(Box::new(Container { source, children })), None)
        };
        Ok(Creation {
            object: Object {
                id: group.uid,
                prototype_id,
                name: name(group.name)?,
                layer: group.layer,
                material,
                child_count,
                translation: Some(pose.origin),
                rotation_z: pose.orientation.degrees,
                frame: pose.orientation.frame,
                mirrored: pose.orientation.mirrored,
                hidden: group.hidden,
                locked: group.locked,
                editable: true,
            },
            mesh,
            container,
        })
    }
}

pub(super) fn read(bytes: &[u8]) -> Result<Loaded> {
    if bytes.len() > MAX_NATIVE_FILE_BYTES {
        return fail("limit", "Open files larger than 64 MiB in the workbench.");
    }
    let (text, blocks) = mesh_blocks(bytes).map_err(|_| unsupported())?;
    let File {
        app_version,
        igz_format,
        layout,
        scene,
    } = serde_json::from_slice(&text).map_err(|_| unsupported())?;
    if !matches!(igz_format, 1 | super::fm::RIGID_FORMAT) {
        return Err(unsupported());
    }
    let view = FileView {
        camera: scene.camera,
        views: scene.views,
    };
    if !view.supported() {
        return Err(unsupported());
    }
    let mut workbench = if let Some(style) = scene.dimension_style {
        // Current workbench saves carry a numeric four-part version and
        // explicit drafting preferences. Never relax a native snapshot.
        if app_version.len() > 32
            || app_version.split('.').count() != 4
            || !app_version
                .split('.')
                .all(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
            || !matches!(layout.as_deref(), None | Some("plain-json"))
        {
            return Err(unsupported());
        }
        Some(Workbench {
            version: app_version,
            plain: layout.is_some(),
            style,
            units: scene.units,
            omit_empty_materials: scene.materials.is_none(),
            rims: HashMap::new(),
        })
    } else {
        None
    };
    if !identity(&scene.ifc_namespace, false)
        || !super::data::supported(&scene.plugin_data, workbench.is_some())
        || scene
            .protos
            .iter()
            .filter_map(|p| p.block)
            .ne(0..blocks.len())
    {
        return Err(unsupported());
    }
    let mut layers = Vec::with_capacity(scene.layers.len().max(1));
    for entry in scene.layers {
        layers.push(Layer {
            name: name(entry.name)?,
            visible: entry.visible.unwrap_or(true),
            locked: entry.locked.unwrap_or(false),
        });
    }
    if layers.is_empty() {
        layers.push(Layer::new(DEFAULT_LAYER.into()));
    }
    let names: HashSet<_> = layers.iter().map(|layer| layer.name.as_str()).collect();
    let invalid_layer = |s: &str| s == DEFAULT_LAYER || !names.contains(s);
    if layers[0].name != DEFAULT_LAYER
        || names.len() != layers.len()
        || scene.active_layer.as_deref().is_some_and(invalid_layer)
    {
        return Err(unsupported());
    }
    for dimension in &scene.dimensions {
        dimension.validate_input(&names, |i| blocks.get(scene.protos.get(i)?.block?))?;
    }
    let palette_rows = scene.materials.unwrap_or_default();
    let mut materials = super::Palette::with_capacity(palette_rows.len());
    for paint in palette_rows {
        let key = name(paint.name)?;
        if !paint.color.iter().all(|v| (0.0..=1.0).contains(v))
            || materials.insert(key, paint.color).is_some()
        {
            return Err(unsupported());
        }
    }
    let mut reader = Reader {
        source: bytes,
        protos: &scene.protos,
        blocks: &blocks,
        namespace: &scene.ifc_namespace,
        layers: &names,
        palette: &materials,
        workbench: &mut workbench,
        owners: Vec::with_capacity(scene.protos.len()),
        repeated_history: false,
        history_refs: false,
        root: String::new(),
        shared: Default::default(),
    };
    let objects = scene
        .groups
        .into_iter()
        .map(|g| {
            if !g.children.is_empty() {
                reader.root.clone_from(&g.uid);
            }
            reader.group(g, None, 0)
        })
        .collect::<Result<Vec<_>>>()?;
    if reader.owners.len() != scene.protos.len() {
        return Err(unsupported());
    }
    // Keep the already validated immutable geometry once per shared
    // embedded definition. A marker for an empty container has no mesh.
    let nested = reader
        .owners
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let (id, visible) = if entry.root_leaf {
                (entry.opposite?, Some(entry.id))
            } else {
                (entry.id, entry.opposite)
            };
            Some((
                id,
                super::hierarchy::Nested {
                    mesh: entry.mesh?,
                    visible,
                },
            ))
        })
        .collect();
    Ok(Loaded {
        view,
        nested,
        dimensions: scene.dimensions,
        shared: reader.shared,
        repeated_history: reader.repeated_history,
        workbench,
        namespace: scene.ifc_namespace,
        layers,
        active_layer: scene.active_layer,
        plugin_data: scene.plugin_data,
        materials,
        objects,
    })
}
