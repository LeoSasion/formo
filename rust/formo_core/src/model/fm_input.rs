// SPDX-License-Identifier: GPL-3.0-or-later
//! Reopen attachment-free snapshots using one parser for geometry across
//! hosts. The reconstructed model must also pass a complete encoding check.
mod display;
use super::{
    batch::name,
    fail,
    geometry::{self, Cylinder, Point},
    Creation, Mesh, Result,
};
use crate::jsondoc::{mesh_blocks, Block};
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
pub(super) struct DimensionStyle {
    decimals: u8,
    units: String,
    font_size: u8,
    color: [u8; 3],
    norma: String,
    base_step_mm: f64,
    ends: String,
    show_unit: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Units {
    length: String,
    precision: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    area: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    volume: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    angle: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    area_precision: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    volume_precision: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    angle_precision: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    decimal: Option<String>,
}

pub(super) struct Workbench {
    pub version: String,
    pub plain: bool,
    pub style: DimensionStyle,
    pub camera: Option<Box<Camera>>,
    pub views: Option<Box<Views>>,
    pub units: Option<Units>,
    pub omit_empty_materials: bool,
    // Workbench curves are assigned at creation, independently of file order.
    pub rims: HashMap<String, [u64; 2]>,
}

pub(super) struct Loaded {
    pub workbench: Option<Workbench>,
    pub namespace: String,
    pub materials: super::Palette,
    pub layers: Vec<Layer>,
    pub plugin_data: super::data::Records,
    pub active_layer: Option<String>,
    pub objects: Vec<Creation>,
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
    block: usize,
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
    uid: String,
    component: bool,
    name: String,
    xform: [f64; 16],
    material: Option<Reference>,
    layer: Option<String>,
    ext: Option<Extension>,
    proto: usize,
}

#[derive(Deserialize)]
struct Extension {
    #[serde(rename = "formo.cylinder.v1")]
    cylinder: Cylinder,
}

fn identity(text: &str) -> bool {
    text.len() == 32
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

// Profiles serialize only real edges and face loops. Recover XY from the
// first endpoint of each base edge. A prism orders bottom, top and upright
// edges per segment. The caller still verifies the complete encoding.
fn profile(block: &Block) -> Result<Mesh> {
    use super::profile::{MAX_CORNERS, MAX_HOLES};
    let rings = *block.counts.first().ok_or_else(unsupported)? as usize;
    if !(1..=MAX_HOLES + 1).contains(&rings) {
        return Err(unsupported());
    }
    let sizes = block.sizes.get(..rings).ok_or_else(unsupported)?;
    let n = sizes.iter().sum::<i64>() as usize;
    let flat = block.counts.len() == 1;
    let stride = if flat { 1 } else { 3 };
    if !(3..=MAX_CORNERS).contains(&n)
        || n * stride != block.flags.len()
        || (!flat && block.counts.len() != n + 2)
    {
        return Err(unsupported());
    }
    let edges = block.pos.get(..n * stride * 6).ok_or_else(unsupported)?;
    if flat {
        // Recover the same face even for shuffled or reversed edges. The
        // encoding proof compares all rings, attributes and original edges.
        let mut mesh = linework(edges)?;
        mesh.fill_profile()?;
        return Ok(mesh);
    }
    let mut base = edges.chunks_exact(stride * 6).map(|row| [row[0], row[1]]);
    let mut rings = sizes
        .iter()
        .map(|&len| base.by_ref().take(len as usize).collect());
    let outer = rings.next().ok_or_else(unsupported)?;
    let mut mesh = Mesh::polygon(outer, rings.collect(), 1.)?;
    mesh.extrude(edges[8])?;
    Ok(mesh)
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
        && block.pos[..24]
            == [
                0., 0., 0., x, 0., 0., x, 0., 0., x, y, 0., x, y, 0., 0., y, 0., 0., y, 0., 0., 0.,
                0.,
            ]
}

/// FM encodes independent edges with explicit endpoints. Recover shared
/// vertex identity only for exactly equal positions, then run the normal
/// weld and edge checks. The full-file proof still checks flags and layers.
fn linework(pos: &[f64]) -> Result<Mesh> {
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
    Mesh::linework(points, Some(edges), 1.)
}

fn primitive(block: &Block, ext: Option<Extension>) -> Result<Mesh> {
    if let Some(Extension { cylinder: c }) = ext {
        // Check counts before allocating a tessellation from untrusted metadata.
        if !(3..=2048).contains(&c.segments) || block.counts.len() != c.segments as usize + 2 {
            return Err(unsupported());
        }
        return Mesh::cylinder(c.radius, c.height, c.segments);
    }
    if block.counts.is_empty() {
        if block.pos.len() != 6 * block.flags.len() {
            return Err(unsupported());
        }
        return linework(&block.pos);
    }
    // The existing box template starts at its top. Profile prisms
    // start at their base. A mismatch anywhere else fails the encoding check.
    if !regular_rectangle(block)
        && !(block.counts.len() == 6 && block.pos.get(2).is_some_and(|&z| z > 0.))
    {
        return profile(block);
    }
    let mut extent = [0_f64; 3];
    for point in block.pos.as_chunks::<3>().0 {
        for (i, &v) in point.iter().enumerate() {
            extent[i] = extent[i].max(v);
        }
    }
    let [x, y, z] = extent;
    match block.counts.len() {
        1 => Mesh::rectangle(x, y),
        6 => Mesh::cuboid(x, y, z),
        _ => Err(unsupported()),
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
    if igz_format != 1 {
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
            || scene.camera.as_ref().is_some_and(|c| !c.supported())
            || scene.views.as_ref().is_some_and(|v| !v.supported())
        {
            return Err(unsupported());
        }
        Some(Workbench {
            version: app_version,
            plain: layout.is_some(),
            style,
            camera: scene.camera,
            views: scene.views,
            units: scene.units,
            omit_empty_materials: scene.materials.is_none(),
            rims: HashMap::new(),
        })
    } else {
        None
    };
    if !identity(&scene.ifc_namespace)
        || !super::data::supported(&scene.plugin_data)
        || scene.groups.len() < blocks.len()
        || scene.protos.len() != blocks.len()
        || scene
            .protos
            .iter()
            .enumerate()
            .any(|(i, proto)| proto.block != i)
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
    let palette_rows = scene.materials.unwrap_or_default();
    let mut materials = super::Palette::with_capacity(palette_rows.len());
    for paint in palette_rows {
        let key = name(paint.name)?;
        // export_fm equality also checks the unrounded channel values.
        let rgb = paint.color.map(|v| (v * 255.).round() as u8);
        if materials.insert(key, Some(rgb)).is_some() {
            return Err(unsupported());
        }
    }
    let mut objects = Vec::with_capacity(scene.groups.len());
    let mut owners = Vec::with_capacity(blocks.len());
    for group in scene.groups {
        if !identity(&group.uid) || group.uid == scene.ifc_namespace {
            return Err(unsupported());
        }
        if group.layer.as_deref().is_some_and(invalid_layer) {
            return Err(unsupported());
        }
        let material = group.material.map(|r| r.mat);
        if material
            .as_ref()
            .is_some_and(|key| !materials.contains_key(key))
        {
            return Err(unsupported());
        }
        let x = group.xform;
        let orientation = geometry::Orientation::read(&x).ok_or_else(unsupported)?;
        let translation = geometry::point([x[12], x[13], x[14]])?;
        // A first use must declare the next definition. Subsequent uses
        // may only refer to a component already validated in this file.
        let (mesh, prototype_id) = if group.proto == owners.len() {
            let block = blocks.get(group.proto).ok_or_else(unsupported)?;
            let mesh = primitive(block, group.ext)?;
            if let Some(meta) = &mut workbench {
                if mesh.source().is_some() {
                    // Bottom and top are the first two edges. The complete
                    // proof checks all remaining edges, flags and rim IDs.
                    let [a, b, ..] = block.curves.as_slice() else {
                        return Err(unsupported());
                    };
                    if *a < 1 || *b < 1 || a == b {
                        return Err(unsupported());
                    }
                    meta.rims.insert(group.uid.clone(), [*a as u64, *b as u64]);
                }
            }
            let local = mesh.local();
            let id = group.component.then(|| group.uid.clone());
            owners.push(id.clone().map(|uid| (uid, local.clone())));
            geometry::placed(local, translation, orientation)?;
            (Some(mesh), id)
        } else {
            let (owner, local) = owners
                .get(group.proto)
                .and_then(Option::as_ref)
                .filter(|_| group.component)
                .ok_or_else(unsupported)?;
            geometry::placed(local.clone(), translation, orientation)?;
            (None, Some(owner.clone()))
        };
        objects.push(Creation {
            object: Object {
                id: group.uid,
                prototype_id,
                name: name(group.name)?,
                layer: group.layer,
                material,
                translation: Some(translation),
                rotation_z: orientation.degrees,
                frame: orientation.frame,
                mirrored: orientation.mirrored,
                editable: true,
            },
            mesh,
        });
    }
    if owners.len() != blocks.len() {
        return Err(unsupported());
    }
    Ok(Loaded {
        workbench,
        namespace: scene.ifc_namespace,
        layers,
        active_layer: scene.active_layer,
        plugin_data: scene.plugin_data,
        materials,
        objects,
    })
}
