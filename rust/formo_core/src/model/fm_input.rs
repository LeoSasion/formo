// SPDX-License-Identifier: GPL-3.0-or-later
//! Reopen native, attachment-free snapshots. One parser for mesh blocks across
//! hosts. Metadata below only proposes a model. The complete canonical encoding
//! must still match before Document::from_fm returns it to any caller.
use super::{
    batch::name,
    fail,
    geometry::{self, Cylinder, Point},
    Creation, Mesh, Result,
};
use crate::jsondoc::{mesh_blocks, Block};
use formo_api::{Failure, Layer, Material, Object, DEFAULT_LAYER};
use serde::Deserialize;
use std::collections::HashSet;

pub const MAX_NATIVE_FILE_BYTES: usize = 64 * 1024 * 1024;

pub(super) fn unsupported() -> Failure {
    Failure::new(
        "unsupported_document",
        "Expected an unchanged native FORMO snapshot. Open general documents in the workbench.",
    )
}

pub(super) struct Loaded {
    pub namespace: String,
    pub materials: Vec<Material>,
    pub layers: Vec<Layer>,
    pub active_layer: Option<String>,
    pub objects: Vec<Creation>,
}

#[derive(Deserialize)]
struct File {
    scene: Scene,
}

#[derive(Deserialize)]
struct Scene {
    ifc_namespace: String,
    groups: Vec<Group>,
    #[serde(default)]
    layers: Vec<LayerName>,
    active_layer: Option<String>,
    materials: Vec<Paint>,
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

fn primitive(block: &Block, ext: Option<Extension>) -> Result<Mesh> {
    if let Some(Extension { cylinder: c }) = ext {
        // Check counts before allocating a tessellation from untrusted metadata.
        if !(3..=2048).contains(&c.segments) || block.counts.len() != c.segments as usize + 2 {
            return Err(unsupported());
        }
        return Mesh::cylinder(c.radius, c.height, c.segments);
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
    let File { scene } = serde_json::from_slice(&text).map_err(|_| unsupported())?;
    if !identity(&scene.ifc_namespace)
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
        layers.push(Layer::new(name(entry.name)?));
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
    let mut palette = HashSet::new();
    let mut materials = Vec::with_capacity(scene.materials.len());
    for paint in scene.materials {
        let key = name(paint.name)?;
        if !palette.insert(key.clone()) {
            return Err(unsupported());
        }
        // export_fm equality also checks the unrounded channel values.
        materials.push(Material {
            name: key,
            rgb: Some(paint.color.map(|v| (v * 255.).round() as u8)),
        });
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
        if material.as_ref().is_some_and(|key| !palette.contains(key)) {
            return Err(unsupported());
        }
        let x = group.xform;
        let rotation_z = geometry::heading(&x).ok_or_else(unsupported)?;
        let translation = geometry::point([x[12], x[13], x[14]])?;
        // A first use must declare the next definition. Subsequent uses
        // may only refer to a component already validated in this file.
        let (mesh, prototype_id) = if group.proto == owners.len() {
            let block = blocks.get(group.proto).ok_or_else(unsupported)?;
            let mesh = primitive(block, group.ext)?;
            let local = mesh.local();
            let id = group.component.then(|| group.uid.clone());
            owners.push(id.clone().map(|uid| (uid, local.clone())));
            geometry::placed(local, translation, rotation_z)?;
            (Some(mesh), id)
        } else {
            let (owner, local) = owners
                .get(group.proto)
                .and_then(Option::as_ref)
                .filter(|_| group.component)
                .ok_or_else(unsupported)?;
            geometry::placed(local.clone(), translation, rotation_z)?;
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
                rotation_z,
                editable: true,
            },
            mesh,
        });
    }
    if owners.len() != blocks.len() {
        return Err(unsupported());
    }
    Ok(Loaded {
        namespace: scene.ifc_namespace,
        layers,
        active_layer: scene.active_layer,
        materials,
        objects,
    })
}
