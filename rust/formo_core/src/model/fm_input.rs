// SPDX-License-Identifier: GPL-3.0-or-later
//! Reopen attachment-free snapshots using one parser for geometry across
//! hosts. The reconstructed model must also pass a complete encoding check.
mod attributes;
mod display;
use super::{
    batch::name,
    fail,
    fm::{
        BRICK_LIBRARY_FORMAT, LAYER_FOLDER_FORMAT, LAYER_OPACITY_FORMAT, LAYER_PEN_FORMAT,
        LAYER_PRINT_FORMAT, QT_CUT_FORMAT, SECTION_FORMAT, SECTION_LAYER_FORMAT,
    },
    geometry::{Cylinder, Point},
    hierarchy::{Container, Pose, MAX_DEPTH},
    Creation, Mesh, Result,
};
use crate::jsondoc::{mesh_blocks, Block};
pub use display::FileView;
pub(super) use display::{Camera, Lens, Views};
use formo_api::{Failure, Layer, LayerFolder, Object, DEFAULT_LAYER};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

pub const MAX_NATIVE_FILE_BYTES: usize = 64 * 1024 * 1024;

pub(super) fn unsupported() -> Failure {
    Failure::new(
        "unsupported_document",
        "Cannot preserve this file in the native model. Open it in the workbench.",
    )
}

/// Presentation settings from the workbench are retained with the document.
/// These never change the recipe's length unit or the metre geometry in FM.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DimensionStyle {
    pub decimals: u8,
    pub units: String,
    pub font_size: u8,
    pub color: [u8; 3],
    norma: String,
    pub base_step_mm: f64,
    pub ends: String,
    pub show_unit: bool,
}

impl DimensionStyle {
    pub fn initial(units: Option<&Units>) -> Self {
        Self {
            units: units.map_or("m", |u| &u.length).to_owned(),
            decimals: units.map_or(2, |u| u.precision),
            font_size: 9,
            color: [45, 55, 75],
            norma: "iso".into(),
            base_step_mm: 8.,
            ends: "arrow".into(),
            show_unit: true,
        }
    }

    pub(super) fn supported(&self) -> bool {
        Units::LENGTHS.contains(&self.units.as_str())
            && self.decimals <= 6
            && (6..=28).contains(&self.font_size)
            && (1.0..=60.0).contains(&self.base_step_mm)
            && matches!(self.ends.as_str(), "arrow" | "tick" | "none")
    }
}

pub use formo_api::DocumentUnits as Units;

/// Reserve one disjoint range per curve-bearing definition, not per edge.
/// Imported IDs can be sparse. Assign their ranges once at open, so moving
/// an imported definition cannot renumber a later addition to its outline.
#[derive(Clone)]
pub(super) struct RimIds {
    pub ids: Arc<[u64]>,
    pub extra: u64,
}

#[derive(Clone)]
pub(super) struct CurveBlocks {
    next: u64,
    occupied: Arc<HashSet<u64>>,
}

impl CurveBlocks {
    pub fn new(existing: impl Iterator<Item = u64>) -> Self {
        let next = 1_u64 << 31;
        let occupied = existing
            .filter(|&id| id >= next)
            .map(|n| n & !255)
            .collect();
        Self {
            next,
            occupied: Arc::new(occupied),
        }
    }

    pub fn take_block(&mut self) -> u64 {
        // Even at one range per input byte the 64 MiB file bound keeps
        // these numbers below the exact integer limit of JSON doubles.
        while self.occupied.contains(&self.next) {
            self.next += 256;
        }
        let start = self.next;
        self.next += 256;
        start
    }
}

// Preserve missing vs empty tables until the original Qt encoding passes
// the document proof. The native table always contains every named folder.
#[derive(Serialize)]
pub(super) struct LegacyLayerFolders {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) layer_folders: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) layer_folder_parents: Option<BTreeMap<String, String>>,
}

impl LegacyLayerFolders {
    pub(super) fn convert(self, layers: &[Layer]) -> Result<Vec<LayerFolder>> {
        let mut names = self.layer_folders.unwrap_or_default();
        let mut parents = self.layer_folder_parents.unwrap_or_default();
        // Qt folders_of appends implicit folders on the first layer that
        // mentions them. Parent links alone do not declare either endpoint.
        let mut seen: HashSet<&str> = names.iter().map(String::as_str).collect();
        let mut implicit = Vec::new();
        for folder in layers.iter().filter_map(|l| l.folder.as_deref()) {
            if seen.insert(folder) {
                if seen.len() > super::layer_folders::MAX_FOLDERS {
                    return Err(unsupported());
                }
                implicit.push(folder.to_owned());
            }
        }
        names.extend(implicit);
        let folders: Vec<_> = names
            .into_iter()
            .map(|name| LayerFolder {
                parent: parents.remove(&name),
                name,
            })
            .collect();
        if !parents.is_empty() {
            return Err(unsupported());
        }
        super::layer_folders::validate(&folders, layers).map_err(|_| unsupported())?;
        Ok(folders)
    }
}

pub(super) struct Workbench {
    // Only populated while reproducing the source for the open proof.
    pub legacy_pens: bool,
    pub legacy_opacity: Option<Vec<bool>>,
    pub legacy_bricks: bool,
    pub legacy_print: bool,
    pub legacy_hatch_options: bool,
    pub legacy_layer_folders: Option<LegacyLayerFolders>,
    pub legacy_scenes: Option<Box<super::scenes::qt::Legacy>>,
    pub version: String,
    pub plain: bool,
    pub units: Option<Units>,
    pub omit_empty_materials: bool,
    // Workbench curves are assigned at creation, independently of file order.
    pub rims: HashMap<String, RimIds>,
    pub blocks: CurveBlocks,
}

pub(super) struct Loaded {
    pub bricks: formo_api::BrickLibrary,
    pub initial_figure: Option<String>,
    pub view: FileView,
    pub workbench: Option<Workbench>,
    pub curves: super::fm::CurveTable,
    pub dimensions: Vec<super::dimensions::Dimension>,
    pub repeated_history: bool,
    pub namespace: String,
    pub materials: super::Palette,
    pub layers: Vec<Layer>,
    pub layer_folders: Vec<LayerFolder>,
    pub hatch_patterns: super::pat::Library,
    pub line_types: super::lin::Styles,
    pub plugin_data: super::data::Records,
    pub active_layer: Option<String>,
    pub north_deg: f64,
    pub guides: Vec<formo_api::ConstructionGuide>,
    pub sections: Vec<super::cuts::Section>,
    pub named_scenes: super::scenes::Book,
    pub textures: super::textures::Library,
    pub reference_images: Vec<super::textures::Reference>,
    pub site: super::survey::Book,
    pub text_labels: Vec<super::leaders::Leader>,
    pub objects: Vec<Creation>,
    pub kept: Vec<Creation>,
    pub shared: super::hierarchy::Shared,
    pub nested: super::hierarchy::NestedMeshes,
}

#[derive(Deserialize)]
struct File {
    initial_figure: Option<String>,
    app_version: String,
    igz_format: u8,
    pen_content_format: Option<u8>,
    opacity_content_format: Option<u8>,
    brick_content_format: Option<u8>,
    print_content_format: Option<u8>,
    layer_content_format: Option<u8>,
    content_format: Option<u8>,
    scene_format: Option<u8>,
    base_format: Option<u8>,
    #[serde(default)]
    curve_ids: super::fm::CurveTable,
    layout: Option<String>,
    scene: Scene,
}

#[derive(Deserialize)]
struct Scene {
    #[serde(default)]
    bricks: formo_api::BrickLibrary,
    #[serde(default)]
    hatch_patterns: super::pat::Library,
    #[serde(default)]
    line_types: super::lin::Library,
    #[serde(default)]
    linetype_colors: super::lin::Colors,
    section_planes: Option<Vec<super::cuts::qt::Plane>>,
    section_boxes: Option<Vec<super::cuts::qt::BoxCut>>,
    section_view: Option<super::scenes::qt::SectionView>,
    saved_views: Option<Vec<super::scenes::qt::Saved>>,
    display_style: Option<super::scenes::qt::Style>,
    shadows: Option<super::scenes::qt::Shadows>,
    scene_folders: Option<Vec<String>>,
    scene_folder_parents: Option<std::collections::BTreeMap<String, String>>,
    scene_animation: Option<super::scenes::qt::Timing>,
    ifc_namespace: String,
    #[serde(default)]
    groups: Vec<Group>,
    #[serde(default)]
    kept_components: Vec<Group>,
    #[serde(default)]
    layers: Vec<LayerName>,
    native_layer_folders: Option<Vec<LayerFolder>>,
    layer_folders: Option<Vec<String>>,
    layer_folder_parents: Option<BTreeMap<String, String>>,
    active_layer: Option<String>,
    #[serde(default)]
    north_deg: f64,
    #[serde(default)]
    guides: Vec<formo_api::ConstructionGuide>,
    #[serde(default)]
    sections: Vec<super::cuts::Section>,
    #[serde(default)]
    named_scenes: super::scenes::Book,
    #[serde(default)]
    site: super::survey::Book,
    #[serde(default)]
    material_images: super::textures::Library,
    #[serde(default)]
    reference_images: Vec<super::textures::Reference>,
    #[serde(default)]
    text_labels: Vec<super::leaders::Leader>,
    #[serde(default)]
    guide_circles: Vec<super::guides::Circle>,
    materials: Option<Vec<Paint>>,
    dimension_style: Option<DimensionStyle>,
    native_dimension_style: Option<DimensionStyle>,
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
pub(super) struct LayerName {
    folder: Option<String>,
    #[serde(default)]
    linetype: Option<super::fm::LineKey>,
    lineweight: Option<f64>,
    cut_weight: Option<f64>,
    color: Option<formo_api::LayerColor>,
    hatch_color: Option<formo_api::HatchColor>,
    hatch_ground: Option<formo_api::HatchColor>,
    hatch_offset: Option<[f64; 2]>,
    brick: Option<formo_api::BrickSize>,
    joints: Option<formo_api::JointStyle>,
    #[serde(default)]
    mortar: bool,
    hatch: Option<super::fm::HatchKey>,
    hatch_angle: Option<f64>,
    hatch_scale: Option<f64>,
    hatch_on_paper: Option<bool>,
    #[serde(default)]
    hatch_cross: bool,
    name: String,
    visible: Option<bool>,
    locked: Option<bool>,
    opacity: Option<f64>,
    printable: Option<bool>,
}

pub(super) fn qt_opaque(layers: &[LayerName]) -> Vec<bool> {
    layers.iter().map(|l| l.opacity == Some(1.)).collect()
}

pub(super) fn decode_layer(
    entry: LayerName,
    line_types: &super::lin::Library,
    hatch_patterns: &super::pat::Library,
) -> Result<Layer> {
    let opacity = entry.opacity.unwrap_or(1.);
    if !Layer::valid_opacity(opacity)
        || entry.lineweight.is_some_and(|mm| !Layer::valid_pen_mm(mm))
        || entry.cut_weight.is_some_and(|mm| !Layer::valid_pen_mm(mm))
        || entry.printable == Some(true)
        || entry
            .color
            .is_some_and(|color| !color.rgba().into_iter().all(|c| (0.0..=1.0).contains(&c)))
    {
        return Err(unsupported());
    }
    let (linetype, lin) = match entry.linetype {
        Some(super::fm::LineKey::Custom(s)) => {
            let key = s
                .strip_prefix("lin:")
                .filter(|k| line_types.contains_key(*k))
                .ok_or_else(unsupported)?;
            (formo_api::LineType::Continuous, Some(key.to_owned()))
        }
        Some(super::fm::LineKey::Builtin(kind)) => (kind, None),
        None => (formo_api::LineType::Continuous, None),
    };
    let (pattern, pat) = match entry.hatch {
        Some(super::fm::HatchKey::Imported(s)) => {
            let key = s
                .strip_prefix("pat:")
                .filter(|k| hatch_patterns.contains_key(*k))
                .ok_or_else(unsupported)?;
            (Some(formo_api::HatchPattern::Pat), Some(key.to_owned()))
        }
        Some(super::fm::HatchKey::Builtin(formo_api::HatchPattern::Pat)) => {
            return Err(unsupported())
        }
        Some(super::fm::HatchKey::Builtin(pattern)) => (Some(pattern), None),
        None => (None, None),
    };
    Ok(Layer {
        name: name(entry.name)?,
        folder: entry.folder,
        pat,
        linetype,
        lin,
        visible: entry.visible.unwrap_or(true),
        locked: entry.locked.unwrap_or(false),
        lineweight: entry.lineweight,
        cut_weight: entry.cut_weight,
        opacity,
        printable: entry.printable.unwrap_or(true),
        color: entry.color,
        hatch: match pattern {
            None if entry.brick.is_some()
                || entry.joints.is_some()
                || entry.mortar
                || entry.hatch_on_paper.is_some()
                || entry.hatch_cross =>
            {
                return Err(unsupported());
            }
            Some(pattern) => super::cuts::checked_hatch(formo_api::LayerHatch {
                pattern,
                on_paper: entry.hatch_on_paper,
                cross: entry.hatch_cross,
                ink: entry.hatch_color,
                ground: entry.hatch_ground,
                offset_mm: entry.hatch_offset,
                brick_mm: entry.brick,
                joints: entry.joints,
                mortar: entry.mortar,
                angle: entry.hatch_angle.unwrap_or(0.),
                scale: entry.hatch_scale.unwrap_or(1.),
            })
            .map_err(|_| unsupported())?,
            None => None,
        },
    })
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
    picture: Option<super::textures::Reference>,
    pictures: Option<Vec<super::textures::Reference>>,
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
    axes: Option<[f64; 16]>,
    scale_factors: Option<[f64; 3]>,
    instance_scale: Option<[f64; 3]>,
    text3d: Option<super::text3d::Record>,
    terrain: Option<super::terrain::Display>,
    material: Option<Reference>,
    layer: Option<String>,
    ext: Option<Extension>,
    proto: usize,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Extension {
    Curve {
        #[serde(rename = "formo.curve.v1")]
        segments: usize,
    },
    Radial {
        #[serde(rename = "formo.radial.v1")]
        radial: super::geometry::Radial,
    },
    Cylinder {
        #[serde(rename = "formo.cylinder.v1")]
        cylinder: Cylinder,
    },
    Crossing {
        #[serde(rename = "formo.mesh.v1")]
        mesh: u8,
        #[serde(rename = "formo.crossing.v1")]
        crossing: crate::model::topology::join::crossing::Crossing,
        #[serde(rename = "formo.topology.v1")]
        history: Vec<formo_api::TopologyChange>,
    },
    Section {
        #[serde(rename = "formo.mesh.v1")]
        mesh: u8,
        #[serde(rename = "formo.equator.v1", default)]
        equator: Option<super::geometry::Radial>,
        #[serde(rename = "formo.section.v1")]
        radial: super::geometry::Radial,
        #[serde(rename = "formo.topology.v1")]
        history: Vec<formo_api::TopologyChange>,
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

// Straight rows can precede the first curve. Allocate by first use, never
// by the numeric size of a sparse ID from a workbench file.
fn wire_slots(block: &Block) -> Result<(Arc<[u64]>, Vec<u8>)> {
    if block.curves.len() > super::linework::MAX_ITEMS {
        return Err(unsupported());
    }
    let mut ids = Vec::new();
    let mut slots = HashMap::new();
    let mut roles = Vec::with_capacity(block.curves.len());
    for &value in &block.curves {
        if value == -1 {
            roles.push(0);
            continue;
        }
        if value <= 0 {
            return Err(unsupported());
        }
        let id = value as u64;
        let slot = if let Some(&slot) = slots.get(&id) {
            slot
        } else {
            let slot = u8::try_from(ids.len() + 1).map_err(|_| unsupported())?;
            slots.insert(id, slot);
            ids.push(id);
            slot
        };
        roles.push(slot);
    }
    // The original first pair retains its allocation order, including
    // a reserved position for the second rim of an unraised profile.
    if ids.len() < 2 {
        ids.resize(2, 0);
    }
    Ok((ids.into(), roles))
}

#[cfg(test)]
mod wire_slot_tests {
    use super::*;

    #[test]
    fn all_u8_curve_numbers_are_distinct_and_never_wrap_to_straight() {
        let mut block = Block::default();
        for slot in 1..=255 {
            block
                .curves
                .extend([-1, slot * 1_000_000_000, slot * 1_000_000_000]);
        }
        let (ids, roles) = wire_slots(&block).unwrap();
        assert_eq!(ids.len(), 255);
        assert_eq!(roles[0..3], [0, 1, 1]);
        assert_eq!(roles[762..], [0, 255, 255]);
        assert_eq!(Mesh::next_curve_role(&roles[..762]).unwrap(), 255);
        assert_eq!(
            Mesh::next_curve_role(&roles).unwrap_err().code,
            "wire_capacity"
        );
        block.curves.push(1);
        assert!(wire_slots(&block).is_err());
        block.curves.pop();
        block.curves[0] = 0;
        assert!(wire_slots(&block).is_err());
    }

    #[test]
    fn curve_blocks_skip_sparse_reservations_and_clones_start_at_the_same_address() {
        let start = 1_u64 << 31;
        let mut blocks =
            CurveBlocks::new([1, start, start + 255, start + 513, i64::MAX as u64].into_iter());
        assert_eq!(blocks.take_block(), start + 256);
        let mut writer = blocks.clone();
        assert_eq!(writer.take_block(), start + 768);
        assert_eq!(blocks.take_block(), start + 768);
        assert_eq!(blocks.take_block(), start + 1024);
    }
}

enum CircleSource {
    Crossing(crate::model::topology::join::crossing::Crossing),
    Flat(super::geometry::Radial, bool),
    Raised(super::geometry::Radial),
    Section(super::geometry::Radial, Option<super::geometry::Radial>),
}

/// Explicit FM meshes are opt-in. An untagged broken prism must not be
/// silently demoted to unstructured geometry on open.
fn explicit(block: &Block, roles: Option<Vec<u8>>, circle: Option<CircleSource>) -> Result<Mesh> {
    use super::linework::MAX_ITEMS;
    use crate::index_order::partition_rows;
    if block.flags.len().max(block.counts.len()) > MAX_ITEMS
        || block.sizes.len() > MAX_ITEMS
        || (roles.is_none() && block.curves.iter().any(|&id| id != -1))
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
    let mut result = Mesh::explicit(mesh, 1., &mut Vec::new())?;
    if let Some(roles) = roles {
        if let Some(source) = circle {
            match source {
                CircleSource::Crossing(c) => result.tag_crossing(c)?,
                CircleSource::Flat(r, filled) => result.tag_flat_circle(r, filled)?,
                CircleSource::Raised(r) => result.tag_round_pull(r)?,
                CircleSource::Section(r, e) => result.tag_section(r, e)?,
            }
            if result.wire().edge_roles != roles {
                return Err(unsupported());
            }
        } else {
            result.tag_wire(roles)?;
        }
    }
    if result.local().edges != block.flags.len() {
        return Err(unsupported());
    }
    Ok(result)
}

fn primitive(
    block: &Block,
    ext: Option<Extension>,
    reader: &Reader<'_>,
) -> Result<(Mesh, Option<Arc<[u64]>>)> {
    let mut assigned = None;
    let mut mesh = match ext {
        Some(Extension::Mesh { mesh: 1, history }) => {
            super::topology::restore(explicit(block, None, None)?, history)?
        }
        Some(Extension::Mesh { mesh: 2, history }) if !history.is_empty() => {
            let (ids, roles) = wire_slots(block)?;
            assigned = Some(ids);
            super::topology::restore(explicit(block, Some(roles), None)?, history)?
        }
        Some(Extension::Crossing {
            mesh,
            crossing,
            history,
        }) if !history.is_empty() && mesh == crossing.mesh_version() => {
            let (ids, roles) = wire_slots(block)?;
            assigned = Some(ids);
            super::topology::restore(
                explicit(block, Some(roles), Some(CircleSource::Crossing(crossing)))?,
                history,
            )?
        }
        Some(Extension::Section {
            mesh,
            equator,
            radial,
            history,
        }) if !history.is_empty()
            && matches!(
                (mesh, equator),
                (3, None) | (4, Some(_)) | (6 | 8 | 9 | 11, None)
            ) =>
        {
            let (ids, roles) = wire_slots(block)?;
            assigned = Some(ids);
            let tagged = explicit(
                block,
                Some(roles),
                Some(if matches!(mesh, 9 | 11) {
                    CircleSource::Raised(radial)
                } else if matches!(mesh, 6 | 8) {
                    CircleSource::Flat(radial, mesh == 8)
                } else {
                    CircleSource::Section(radial, equator)
                }),
            )?;
            if super::fm::mesh_version(&tagged) != mesh {
                return Err(unsupported());
            }
            super::topology::restore(tagged, history)?
        }
        Some(
            Extension::Mesh { .. }
            | Extension::MeshRef { .. }
            | Extension::Section { .. }
            | Extension::Crossing { .. },
        ) => return Err(unsupported()),
        Some(Extension::Curve { segments }) => {
            let mut mesh = if block.counts.len() == 1 {
                // A closed stroke may also match the compact rectangular
                // primitive. Keep its authored edge sequence in either case.
                let edges = block
                    .pos
                    .get(..6 * block.flags.len())
                    .ok_or_else(unsupported)?;
                Mesh::polygon(
                    edges.chunks_exact(6).map(|e| [e[0], e[1]]).collect(),
                    vec![],
                    1.,
                )?
            } else {
                shape(block, None)?
            };
            mesh.tag_stroke(segments)?;
            mesh
        }
        Some(Extension::Radial { radial }) => {
            let mesh = Mesh::regular_profile(radial)?;
            if mesh.radial() != Some(radial) {
                return Err(unsupported());
            }
            mesh
        }
        Some(Extension::Cylinder { cylinder }) => shape(block, Some(cylinder))?,
        None => shape(block, None)?,
    };
    // Sparse stamps use the encoded edge and face order. The complete FM
    // round-trip check also verifies that order for reconstructed primitives.
    if !block.attrs.is_empty() || !block.edge_materials.is_empty() || !block.layer_names.is_empty()
    {
        let attrs = reader.attributes(block)?;
        if super::attributes::positioned(&attrs) {
            let wire = mesh.wire();
            for row in &attrs.faces {
                for uv in [&row.texture, &row.back_texture]
                    .into_iter()
                    .filter_map(|m| m.as_ref()?.uvw)
                {
                    let ring = wire.faces.get(row.face).ok_or_else(unsupported)?;
                    super::textures::validate(&wire.points, ring, uv).map_err(|_| unsupported())?;
                }
            }
        }
        mesh.set_attributes(attrs);
    }
    Ok((mesh, assigned))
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
    axes: Option<Box<formo_api::Placement>>,
    mesh: Option<Mesh>,
    root_leaf: bool,
    root: String,
    opposite: Option<String>,
}

struct Reader<'a> {
    picture_library: Option<&'a super::textures::Library>,
    max_pictures: usize,
    face_me: bool,
    texture_source: Option<&'a super::textures::Library>,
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
        let pictures = match (group.picture, group.pictures) {
            (None, None) => None,
            (Some(picture), None) => Some(vec![picture]),
            (None, Some(rows)) if (2..=super::textures::Reference::MAX_COUNT).contains(&rows.len()) => Some(rows),
            _ => return Err(unsupported()),
        };
        if let Some(images) = &pictures {
            let mut names = HashSet::new();
            let figure = images.iter().any(|p| p.face_me);
            self.face_me |= figure;
            if !leaf || group.proto != self.owners.len() || group.ext.is_some()
                || (figure && (images.len() != 1 || !self.picture_library.and_then(|l| l.get(&images[0].material))
                    .is_some_and(|t| images[0].valid_figure(t.metres, t.pixels))))
                || (!figure && ((images.len() == 1 && images[0].origin != [0.; 3])
                    || images[0].origin.iter().any(|v| v.abs() >= 0.00005)))
                || images.iter().any(|picture| picture.locked
                    || !names.insert(&picture.material)
                    || !self.layers.contains(picture.layer.as_str())
                    || !self.picture_library.and_then(|l| l.get(&picture.material))
                        .is_some_and(|tile| picture.valid_for_tile(tile)))
            {
                return Err(unsupported());
            }
            self.max_pictures = self.max_pictures.max(images.len());
        }
        if group
            .terrain
            .is_some_and(|t| leaf || !t.valid() || group.text3d.is_some())
            || group.text3d.as_ref().is_some_and(|t| leaf || !t.valid())
        {
            return Err(unsupported());
        }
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
        let mut pose = Pose::read(&group.xform)?;
        if let Some(scale) = group.instance_scale {
            if !leaf || !group.component || scale == [1.;3]
                || !scale.iter().all(|v| (1e-9..=1e7).contains(v)) {
                return Err(unsupported());
            }
            pose.orientation.stretch = Some(scale.map(f64::to_bits));
        }
        if group
            .scale_factors
            .is_some_and(|a| a == [1.; 3] || a.iter().any(|v| !v.is_finite() || *v <= 0.))
        {
            return Err(unsupported());
        }
        let drawing_axes = group
            .axes
            .map(|matrix| -> Result<_> {
                let frame = super::geometry::Orientation::read(&matrix)
                    .ok_or_else(unsupported)?
                    .rows();
                let origin = [matrix[12], matrix[13], matrix[14]];
                super::geometry::precise_point(origin, "Invalid local drawing origin.")?;
                Ok(Box::new(formo_api::Placement { frame, origin }))
            })
            .transpose()?;
        if let (Some(axes), Some(scale)) = (&drawing_axes, group.instance_scale) {
            super::batch::scaling::in_child(axes.frame, scale).map_err(|_| unsupported())?;
        }
        let world = match parent {
            Some(p) => p.child(pose)?,
            None => pose,
        };
        let root_leaf = parent.is_none() && leaf;
        // First use declares the next definition. Empty definitions can
        // occur on containers. A standalone leaf still needs real geometry.
        let (mesh, source) = if group.proto == self.owners.len() {
            let block = self.protos.get(group.proto).ok_or_else(unsupported)?.block;
            let mesh = if let Some(images) = pictures {
                if block.is_some() { return Err(unsupported()); }
                Some(Mesh::from_pictures(images))
            } else if let Some(index) = block {
                let block = self.blocks.get(index).ok_or_else(unsupported)?;
                let (mesh, assigned) = primitive(block, group.ext, self)?;
                if let Some(meta) = self.workbench.as_mut() {
                    if let Some(ids) = assigned {
                        meta.rims.insert(
                            group.uid.clone(),
                            RimIds {
                                ids,
                                extra: meta.blocks.take_block(),
                            },
                        );
                    } else if mesh.has_rims() {
                        let a = *block.curves.first().ok_or_else(unsupported)?;
                        let b = if mesh.is_solid() {
                            *block
                                .curves
                                .get(1)
                                .filter(|&&v| v > 0 && v != a)
                                .ok_or_else(unsupported)?
                        } else {
                            0
                        };
                        if a < 1 {
                            return Err(unsupported());
                        }
                        meta.rims.insert(
                            group.uid.clone(),
                            RimIds {
                                ids: Arc::from([a as u64, b as u64]),
                                extra: meta.blocks.take_block(),
                            },
                        );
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
                axes: drawing_axes.clone(),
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
                .filter(|owner| group.component && owner.axes == drawing_axes)
                .ok_or_else(unsupported)?;
            // A history reference can only point to this very prototype,
            // whose original ordered mesh and transition chain were verified.
            let trail = owner
                .mesh
                .as_ref()
                .and_then(Mesh::history)
                .filter(|v| !v.is_empty());
            let section = owner.mesh.as_ref().and_then(|m| {
                m.section_circle()
                    .or_else(|| m.wire_circle())
                    .or_else(|| m.radial().filter(|_| m.is_explicit()))
            });
            let disk = owner.mesh.as_ref().and_then(Mesh::equator);
            let crossed = owner.mesh.as_ref().and_then(Mesh::crossing);
            let version = owner.mesh.as_ref().map_or(1, super::fm::mesh_version);
            match (&group.ext, trail) {
                (Some(Extension::MeshRef { mesh, reference }), Some(_))
                    if *mesh == version && *reference == group.proto && !self.repeated_history =>
                {
                    self.history_refs = true
                }
                (Some(Extension::Mesh { mesh, history }), Some(expected))
                    if crossed.is_none()
                        && section.is_none()
                        && *mesh == version
                        && history == expected.as_ref()
                        && !self.history_refs =>
                {
                    self.repeated_history = true
                }
                (
                    Some(Extension::Section {
                        mesh,
                        equator,
                        radial,
                        history,
                    }),
                    Some(expected),
                ) if *mesh == version
                    && *equator == disk
                    && Some(*radial) == section
                    && history == expected.as_ref()
                    && !self.history_refs =>
                {
                    self.repeated_history = true
                }
                (
                    Some(Extension::Crossing {
                        mesh,
                        crossing,
                        history,
                    }),
                    Some(expected),
                ) if *mesh == version
                    && Some(*crossing) == crossed
                    && history == expected.as_ref()
                    && !self.history_refs =>
                {
                    self.repeated_history = true;
                }
                (
                    Some(
                        Extension::MeshRef { .. }
                        | Extension::Section { .. }
                        | Extension::Crossing { .. },
                    ),
                    _,
                )
                | (_, Some(_)) => return Err(unsupported()),
                _ => {}
            }
            if let Some(source_mesh) = &owner.mesh {
                if source_mesh.pictures().is_some() && (!leaf || group.ext.is_some()) {
                    return Err(unsupported());
                }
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
                    if let Some(rims) = meta.rims.get(&owner.id).cloned() {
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
            (
                Some(Box::new(Container {
                    source,
                    children,
                    terrain: group.terrain,
                    text: group.text3d,
                })),
                None,
            )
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
                scale_factors: group.scale_factors.map(Box::new),
                instance_scale: group.instance_scale.map(Box::new),
                drawing_axes,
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
        initial_figure,
        app_version,
        igz_format,
        pen_content_format,
        opacity_content_format,
        brick_content_format,
        print_content_format,
        layer_content_format,
        content_format,
        scene_format,
        base_format,
        curve_ids,
        layout,
        mut scene,
    } = serde_json::from_slice(&text).map_err(|_| unsupported())?;
    // Check the outer dialect before unwrapping native content formats.
    // A legacy table cannot replace or augment a native table.
    let outer = igz_format;
    let legacy_v1 = outer == 1
        && scene.dimension_style.is_some()
        && scene.sections.is_empty()
        && scene.named_scenes.empty();
    let has_pens = scene
        .layers
        .iter()
        .any(|l| l.lineweight.is_some() || l.cut_weight.is_some());
    let legacy_pens = legacy_v1 && has_pens;
    let opacity_format = match (outer, pen_content_format, has_pens) {
        (LAYER_PEN_FORMAT, Some(inner), true) if (1..LAYER_PEN_FORMAT).contains(&inner) => inner,
        (1, None, true) if legacy_v1 => 1,
        (version, None, false) if version < LAYER_PEN_FORMAT => version,
        _ => return Err(unsupported()),
    };
    let has_opacity = scene.layers.iter().any(|l| l.opacity.is_some());
    let legacy_opacity = (legacy_v1 && has_opacity).then(|| qt_opaque(&scene.layers));
    let brick_format = match (opacity_format, opacity_content_format, has_opacity) {
        (LAYER_OPACITY_FORMAT, Some(inner), true)
            if (1..LAYER_OPACITY_FORMAT).contains(&inner)
                && !scene.layers.iter().any(|l| l.opacity == Some(1.)) =>
        {
            inner
        }
        (1, None, true) if legacy_v1 => 1,
        (version, None, false) if version < LAYER_OPACITY_FORMAT => version,
        _ => return Err(unsupported()),
    };
    let legacy_bricks = legacy_v1 && !scene.bricks.is_empty();
    let print_format = match (brick_format, brick_content_format, scene.bricks.is_empty()) {
        (BRICK_LIBRARY_FORMAT, Some(inner), false) if (1..BRICK_LIBRARY_FORMAT).contains(&inner) => {
            inner
        }
        (1, None, false) if legacy_v1 => 1,
        (version, None, true) if version < BRICK_LIBRARY_FORMAT => version,
        _ => return Err(unsupported()),
    };
    let unprinted = scene.layers.iter().any(|l| l.printable == Some(false));
    let legacy_print = legacy_v1 && unprinted;
    let folder_format = match (print_format, print_content_format, unprinted) {
        (LAYER_PRINT_FORMAT, Some(inner), true) if (1..LAYER_PRINT_FORMAT).contains(&inner) => inner,
        (1, None, true) if legacy_v1 => 1,
        (version, None, false) if version < LAYER_PRINT_FORMAT => version,
        _ => return Err(unsupported()),
    };
    let legacy_folders = scene.layer_folders.is_some()
        || scene.layer_folder_parents.is_some()
        || (folder_format != LAYER_FOLDER_FORMAT && scene.layers.iter().any(|l| l.folder.is_some()));
    if legacy_folders
        && (!legacy_v1
            || scene.layer_folders.as_ref().map_or(0, Vec::len) > super::layer_folders::MAX_FOLDERS
            || scene.layer_folder_parents.as_ref().map_or(0, BTreeMap::len)
                > super::layer_folders::MAX_FOLDERS)
    {
        return Err(unsupported());
    }
    let legacy_cuts = scene.section_planes.is_some()
        || scene.section_boxes.is_some()
        || scene.section_view.is_some();
    if legacy_cuts
        && (!legacy_v1
            || scene.section_planes.as_ref().map_or(0, Vec::len)
                + scene.section_boxes.as_ref().map_or(0, Vec::len)
                > super::cuts::MAX_SECTIONS)
    {
        return Err(unsupported());
    }
    let (igz_format, layer_folders) = match (
        folder_format,
        layer_content_format,
        scene.native_layer_folders,
    ) {
        (LAYER_FOLDER_FORMAT, Some(inner), Some(rows))
            if (1..LAYER_FOLDER_FORMAT).contains(&inner)
                && !rows.is_empty()
                && rows.len() <= super::layer_folders::MAX_FOLDERS =>
        {
            (inner, rows)
        }
        (version, None, None) if version < LAYER_FOLDER_FORMAT => (version, Vec::new()),
        _ => return Err(unsupported()),
    };
    let layered = scene.sections.iter().any(|s| s.layer.is_some());
    let minimum = super::fm::qt_cut_minimum(&scene.named_scenes, &scene.sections);
    let igz_format = match (igz_format, content_format, layered, minimum) {
        (QT_CUT_FORMAT, Some(inner), _, Some(min))
            if (min..SECTION_LAYER_FORMAT).contains(&inner) =>
        {
            inner
        }
        (SECTION_LAYER_FORMAT, Some(inner), true, None)
            if (SECTION_FORMAT..SECTION_LAYER_FORMAT).contains(&inner) =>
        {
            inner
        }
        (version, None, false, None) if version < SECTION_LAYER_FORMAT => version,
        _ => return Err(unsupported()),
    };
    let marked = igz_format == super::fm::INITIAL_FIGURE_FORMAT;
    if marked != initial_figure.is_some() {
        return Err(unsupported());
    }
    let figures = marked || igz_format == super::fm::FACE_ME_FORMAT;
    let grouped_pictures = figures || matches!(igz_format, super::fm::PICTURE_FORMAT | super::fm::MULTI_PICTURE_FORMAT);
    let multiple = igz_format == super::fm::MULTI_PICTURE_FORMAT;
    let igz_format = match (igz_format, scene_format, scene.kept_components.is_empty()) {
        (_, Some(format), _) if grouped_pictures && format < super::fm::KEPT_FORMAT => format,
        (version, Some(format), _) if format < super::fm::KEPT_FORMAT
            && Some(version) == super::fm::reference_format(&scene.reference_images, &scene.material_images) => format,
        _ if !scene.reference_images.is_empty() => return Err(unsupported()),
        (super::fm::KEPT_FORMAT, Some(format), false) if format < super::fm::KEPT_FORMAT => format,
        (format, None, true) if format < super::fm::KEPT_FORMAT => format,
        _ => return Err(unsupported()),
    };
    super::pat::validate(&scene.hatch_patterns).map_err(|_| unsupported())?;
    let line_format = igz_format == super::fm::LINE_FORMAT;
    super::lin::validate(&scene.line_types).map_err(|_| unsupported())?;
    if scene
        .linetype_colors
        .values()
        .any(|&rgb| !super::lin::valid_color(rgb))
    {
        return Err(unsupported());
    }
    let colored = !scene.linetype_colors.is_empty()
        || scene.line_types.values().any(|def| def.color.is_some());
    let words = scene.line_types.values().any(|d| d.text.is_some());
    let text_format = igz_format == super::fm::LINE_TEXT_FORMAT;
    let color_format = igz_format == super::fm::LINE_COLOR_FORMAT;
    let lin_format = text_format || color_format || igz_format == super::fm::LIN_FORMAT;
    let custom = !scene.line_types.is_empty();
    let line_types = colored || custom || scene.layers.iter().any(|l| l.linetype.is_some());
    if (text_format && !words)
        || (color_format && (!colored || words))
        || (lin_format && !text_format && !color_format && (!custom || colored || words))
        || (line_format && (!line_types || custom || colored)) {
        return Err(unsupported());
    }
    let pat_format = igz_format == super::fm::PAT_FORMAT;
    if pat_format && (scene.hatch_patterns.is_empty() || line_types) {
        return Err(unsupported());
    }
    let hatch_options = igz_format == super::fm::HATCH_OPTIONS_FORMAT;
    let explicit_options = scene.layers.iter().any(|l| l.hatch_on_paper.is_some() || l.hatch_cross);
    if hatch_options && (line_types || !explicit_options || !scene.hatch_patterns.is_empty()) {
        return Err(unsupported());
    }
    let scaled_instances = igz_format == super::fm::INSTANCE_SCALE_FORMAT;
    let igz_format = match (igz_format, base_format, curve_ids.is_empty()) {
        (
            super::fm::LINE_TEXT_FORMAT
            | super::fm::LINE_COLOR_FORMAT
            | super::fm::LIN_FORMAT
            | super::fm::LINE_FORMAT
            | super::fm::PAT_FORMAT
            | super::fm::HATCH_OPTIONS_FORMAT
            | super::fm::INSTANCE_SCALE_FORMAT,
            Some(base),
            _,
        ) => base,
        (super::fm::CURVE_FORMAT, Some(base), false) => base,
        (n, None, true) => n,
        _ => return Err(unsupported()),
    };
    if !matches!(
        igz_format,
        1 | super::fm::RIGID_FORMAT
            | super::fm::AXES_FORMAT
            | super::fm::SCALE_FORMAT
            | super::fm::SECTION_FORMAT
            | super::fm::TEXT_FORMAT
            | super::fm::TERRAIN_SPLITS_FORMAT
            | super::fm::SITE_FORMAT
            | super::fm::TEXTURE_FORMAT
            | super::fm::POSITION_FORMAT
            | super::fm::SCENE_FORMAT
            | super::fm::OBJECT_VISIBILITY_FORMAT
            | super::fm::VIEW_STYLE_FORMAT
            | super::fm::ENVIRONMENT_FORMAT
            | super::fm::AIDS_FORMAT
            | super::fm::WATERMARK_FORMAT
            | super::fm::ANIMATION_FORMAT
            | super::fm::QT_SCENE_FORMAT
            | super::fm::UNITS_FORMAT
            | super::fm::DIMENSION_STYLE_FORMAT
    ) {
        return Err(unsupported());
    }
    if igz_format < super::fm::SITE_FORMAT && !scene.site.empty() {
        return Err(unsupported());
    }
    if igz_format == super::fm::UNITS_FORMAT {
        let units = scene.units.take().ok_or_else(unsupported)?;
        if scene
            .dimension_style
            .as_ref()
            .is_some_and(|s| s.units != units.length || s.decimals != units.precision)
        {
            return Err(unsupported());
        }
        scene.named_scenes.document_units = Some(units);
    }
    // A Qt style is also the marker for the legacy reader. A native style
    // must never enable its more permissive identity or encoding rules.
    let qt = scene.dimension_style.is_some();
    let edited = igz_format == super::fm::DIMENSION_STYLE_FORMAT;
    if scene.native_dimension_style.is_some() && (!edited || qt) {
        return Err(unsupported());
    }
    if edited {
        scene.named_scenes.document_units = scene.units.take();
    }
    scene.named_scenes.dimension_style = scene
        .dimension_style
        .or(scene.native_dimension_style)
        .map(std::sync::Arc::new);
    scene.named_scenes.edited_dimension_style = edited;
    let style_format = super::fm::style_format(&scene.named_scenes, scene.views.as_deref());
    if (igz_format >= super::fm::VIEW_STYLE_FORMAT).then_some(igz_format) != style_format
        || (style_format.is_none()
            && ((igz_format >= super::fm::SCENE_FORMAT) == scene.named_scenes.empty()
                || (igz_format == super::fm::OBJECT_VISIBILITY_FORMAT)
                    != scene.named_scenes.captures_objects()))
    {
        return Err(unsupported());
    }
    scene.site.validate()?;
    super::cuts::validate(&scene.sections).map_err(|_| unsupported())?;
    let view = FileView {
        camera: scene.camera,
        views: scene.views,
    };
    if !view.supported() {
        return Err(unsupported());
    }
    let mut workbench = if qt {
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
        let legacy = super::scenes::qt::Legacy {
            section_planes: scene.section_planes,
            section_boxes: scene.section_boxes,
            section_view: scene.section_view,
            saved_views: scene.saved_views,
            display_style: scene.display_style,
            shadows: scene.shadows,
            scene_folders: scene.scene_folders,
            scene_folder_parents: scene.scene_folder_parents,
            scene_animation: scene.scene_animation,
        };
        let legacy_hatch_options = (line_types || explicit_options || !scene.hatch_patterns.is_empty())
            && !lin_format
            && !line_format
            && !hatch_options
            && !pat_format;
        if (legacy.present() && (outer != 1 || !scene.named_scenes.empty()))
            || (outer >= LAYER_PRINT_FORMAT && legacy_hatch_options)
        {
            return Err(unsupported());
        }
        Some(Workbench {
            legacy_pens,
            legacy_opacity,
            legacy_bricks,
            legacy_print,
            legacy_layer_folders: legacy_folders.then_some(LegacyLayerFolders {
                layer_folders: scene.layer_folders,
                layer_folder_parents: scene.layer_folder_parents,
            }),
            legacy_hatch_options,
            legacy_scenes: legacy.present().then(|| Box::new(legacy)),
            version: app_version,
            plain: layout.is_some(),
            units: scene.units,
            omit_empty_materials: scene.materials.is_none(),
            rims: HashMap::new(),
            blocks: CurveBlocks::new(
                blocks
                    .iter()
                    .flat_map(|b| b.curves.iter())
                    .filter_map(|&n| u64::try_from(n).ok()),
            ),
        })
    } else {
        None
    };
    if !(-180.0 < scene.north_deg && scene.north_deg <= 180.0)
        || !identity(&scene.ifc_namespace, false)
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
        layers.push(decode_layer(entry, &scene.line_types, &scene.hatch_patterns)?);
    }
    if layers.is_empty() {
        layers.push(Layer::new(DEFAULT_LAYER.into()));
    }
    if !legacy_folders {
        super::layer_folders::validate(&layer_folders, &layers).map_err(|_| unsupported())?;
    }
    let names: HashSet<_> = layers.iter().map(|layer| layer.name.as_str()).collect();
    let invalid_layer = |s: &str| s == DEFAULT_LAYER || !names.contains(s);
    if layers[0].name != DEFAULT_LAYER
        || names.len() != layers.len()
        || scene.active_layer.as_deref().is_some_and(invalid_layer)
        || scene
            .sections
            .iter()
            .any(|s| s.layer.as_deref().is_some_and(invalid_layer))
    {
        return Err(unsupported());
    }
    if scene.guides.len() + scene.guide_circles.len() > super::guides::MAX_ROWS
        || scene.guides.iter().any(|g| g.radius.is_some())
    {
        return Err(unsupported());
    }
    scene.guides.extend(
        scene
            .guide_circles
            .into_iter()
            .map(super::guides::Circle::into_guide),
    );
    if scene
        .guides
        .iter()
        .any(|g| g.layer.as_deref().is_some_and(invalid_layer) || !super::guides::valid(g))
    {
        return Err(unsupported());
    }
    super::leaders::validate(&scene.text_labels, invalid_layer).map_err(|_| unsupported())?;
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
    let mut placed = HashSet::new();
    if scene.reference_images.len() > super::textures::Reference::MAX_COUNT
        || scene.reference_images.iter().any(|row| {
            row.face_me || !names.contains(row.layer.as_str()) || !placed.insert(&row.material)
                || !scene.material_images.get(&row.material).is_some_and(|t| row.valid_for_tile(t))
        })
    {
        return Err(unsupported());
    }
    if !scene.material_images.is_empty()
        && (igz_format < super::fm::TEXTURE_FORMAT
            || scene
                .material_images
                .iter()
                .any(|(name, _)| !materials.contains_key(name)))
    {
        return Err(unsupported());
    }
    super::watermarks::validate_images(&scene.named_scenes.watermarks.images)
        .map_err(|_| unsupported())?;
    scene
        .named_scenes
        .validate(&scene.sections, &layers)
        .map_err(|_| unsupported())?;
    if workbench.is_some() && !scene.kept_components.is_empty() {
        return Err(unsupported());
    }
    let mut reader = Reader {
        picture_library: grouped_pictures.then_some(&scene.material_images),
        max_pictures: 0,
        face_me: false,
        texture_source: (igz_format >= super::fm::POSITION_FORMAT)
            .then_some(&scene.material_images),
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
    let mut kept = Vec::new();
    for group in scene.kept_components {
        // A retained mesh can carry the same baked factors as a live one.
        // Require the scale-aware base format and the normal group checks.
        if !group.children.is_empty() || !group.component || group.proto != reader.owners.len()
            || (group.scale_factors.is_some() && igz_format < super::fm::SCALE_FORMAT)
        {
            return Err(unsupported());
        }
        let row = reader.group(group, None, 0)?;
        if !super::document::valid_template(&row) {
            return Err(unsupported());
        }
        kept.push(row);
    }
    if initial_figure.as_deref().is_some_and(|id| {
        !super::hierarchy::walk(&objects).any(|row| row.object.id == id
            && row.mesh.as_ref().and_then(|mesh| mesh.pictures())
                .is_some_and(|images| matches!(images, [image] if image.face_me)))
    }) {
        return Err(unsupported());
    }
    if grouped_pictures != (reader.max_pictures > 0) || reader.face_me != figures
        || (!figures && multiple != (reader.max_pictures > 1)) {
        return Err(unsupported());
    }
    if !lin_format
        && !line_format
        && !pat_format
        && !hatch_options
        && scaled_instances
            != super::hierarchy::walk(&objects).any(|row| row.object.instance_scale.is_some())
    {
        return Err(unsupported());
    }
    if scene.named_scenes.without_retired(&objects).is_some() {
        return Err(unsupported());
    }
    if igz_format < super::fm::TERRAIN_SPLITS_FORMAT
        && super::hierarchy::walk(&objects).any(super::fm::needs_terrain_format)
    {
        return Err(unsupported());
    }
    if super::hierarchy::walk(&objects).any(|e| {
        e.container
            .as_ref()
            .and_then(|c| c.terrain)
            .and_then(|d| d.survey)
            .is_some_and(|i| i >= scene.site.surveys.len())
    }) {
        return Err(unsupported());
    }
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
        bricks: scene.bricks,
        initial_figure,
        hatch_patterns: scene.hatch_patterns,
        line_types: super::lin::Styles {
            custom: scene.line_types,
            colors: scene.linetype_colors,
        },
        curves: curve_ids,
        view,
        nested,
        dimensions: scene.dimensions,
        shared: reader.shared,
        repeated_history: reader.repeated_history,
        workbench,
        namespace: scene.ifc_namespace,
        layers,
        layer_folders,
        north_deg: scene.north_deg,
        guides: scene.guides,
        sections: scene.sections,
        named_scenes: scene.named_scenes,
        reference_images: scene.reference_images,
        textures: scene.material_images,
        site: scene.site,
        text_labels: scene.text_labels,
        active_layer: scene.active_layer,
        plugin_data: scene.plugin_data,
        materials,
        kept,
        objects,
    })
}
