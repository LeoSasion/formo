// SPDX-License-Identifier: GPL-3.0-or-later
//! A borrowed, serializable snapshot for both files and in-memory IGZ.
//! Keep the previous field order and JSON number types, including integral
//! matrix entries and floating-point translations.
use super::{geometry::Point, Creation, Mesh, Palette};
use formo_api::Layer;
use serde::{Serialize, Serializer};
use std::collections::HashMap;

/// The explicit topology contract is shared by definitions and references.
pub(super) fn mesh_version(mesh: &Mesh) -> u8 {
    if let Some(pair) = mesh.crossing() {
        pair.mesh_version()
    } else if let Some(r) = mesh.radial().filter(|_| mesh.is_explicit()) {
        if r.height == 0. {
            8
        } else {
            // Version 9 requires every upright seam soft. Older readers
            // must refuse a wall with individual hard seams.
            let wire = mesh.wire();
            if (2 * r.sides as usize..wire.edges.len()).any(|i| wire.flags(i) == 0) {
                11
            } else {
                9
            }
        }
    } else if mesh.wire_circle().is_some() {
        6
    } else if mesh.equator().is_some() {
        4
    } else if mesh.section_circle().is_some() {
        3
    } else if mesh.wire_roles().is_some() {
        2
    } else {
        1
    }
}

// Older readers store placement columns as f32. Opening an oblique
// matrix there can silently detach dimension endpoints on a subsequent
// save. Use the existing version gate only when f64 columns are needed.
pub(super) const RIGID_FORMAT: u8 = 4;
// Older readers must not silently discard a custom drawing frame.
pub(super) const AXES_FORMAT: u8 = 5;
/// Cumulative factors for geometry already scaled in its own local frame.
pub(super) const SCALE_FORMAT: u8 = 6;
pub(super) const SECTION_FORMAT: u8 = 7;
pub(super) const SCENE_FORMAT: u8 = 13;
pub(super) const OBJECT_VISIBILITY_FORMAT: u8 = 14;
pub(super) const VIEW_STYLE_FORMAT: u8 = 15;
pub(super) const ENVIRONMENT_FORMAT: u8 = 16;
pub(super) const AIDS_FORMAT: u8 = 17;
pub(super) const WATERMARK_FORMAT: u8 = 18;
pub(super) const ANIMATION_FORMAT: u8 = 19;
pub(super) const QT_SCENE_FORMAT: u8 = 20;
pub(super) const UNITS_FORMAT: u8 = 21;
pub(super) const DIMENSION_STYLE_FORMAT: u8 = 22;
// An earlier reader would regenerate curve numbers from definition order.
pub(super) const CURVE_FORMAT: u8 = 23;
pub(super) const INSTANCE_SCALE_FORMAT: u8 = 24;
// Older native readers ignore unfamiliar layer fields on save.
pub(super) const HATCH_OPTIONS_FORMAT: u8 = 25;
pub(super) const PAT_FORMAT: u8 = 26;
pub(super) const LINE_FORMAT: u8 = 27;
pub(super) const LIN_FORMAT: u8 = 28;
pub(super) const LINE_COLOR_FORMAT: u8 = 29;
pub(super) const LINE_TEXT_FORMAT: u8 = 30;
pub(super) const KEPT_FORMAT: u8 = 31;
pub(super) const REFERENCE_FORMAT: u8 = 32;
pub(super) const FADED_REFERENCE_FORMAT: u8 = 33;
pub(super) const RESIZED_REFERENCE_FORMAT: u8 = 34;
const STRETCHED_REFERENCE_FORMAT: u8 = 35;
const LOCKED_REFERENCE_FORMAT: u8 = 36;
pub(super) const PICTURE_FORMAT: u8 = 37;
pub(super) const MULTI_PICTURE_FORMAT: u8 = 38;
pub(super) const FACE_ME_FORMAT: u8 = 39;
pub(super) const INITIAL_FIGURE_FORMAT: u8 = 40;
// A layer can silence an active plane. Preserve the full inner file format
// so the existing picture, scene and geometry gates still apply independently.
pub(super) const SECTION_LAYER_FORMAT: u8 = 41;
// Legacy scene UIDs select active sections while keeping live frame visibility.
// A legacy box may also require a different clip order than its native UID.
pub(super) const QT_CUT_FORMAT: u8 = 42;
// Keep the complete previous header inside this gate, including section
// visibility (41/42) and its independent content, scene and base formats.
pub(super) const LAYER_FOLDER_FORMAT: u8 = 43;
// Omitting a nonprinting flag would silently change output. Keep the full
// previous format, including the optional folder header, behind this gate.
pub(super) const LAYER_PRINT_FORMAT: u8 = 44;
// Shared piece sizes affect every layer without its own override. Keep
// them even when no current layer uses the corresponding hatch.
pub(super) const BRICK_LIBRARY_FORMAT: u8 = 45;
// Face opacity also applies without colour by layer. It must never be
// silently flattened into the alpha channel of the optional layer colour.
pub(super) const LAYER_OPACITY_FORMAT: u8 = 46;
// Paper widths are independent of palette colours, face transparency and
// the global screen-space section stroke. Preserve the complete inner file.
pub(super) const LAYER_PEN_FORMAT: u8 = 47;

pub(super) fn qt_cut_minimum(
    book: &super::scenes::Book,
    sections: &[super::cuts::Section],
) -> Option<u8> {
    if book.has_qt_cut_refs() {
        Some(QT_SCENE_FORMAT)
    } else if sections.iter().any(|s| s.after_plane) {
        Some(SECTION_FORMAT)
    } else {
        None
    }
}

// The two plane vectors already carry the size. Older files require them
// to agree with the material tile, including stretched placements.
pub(super) fn reference_format(
    rows: &[super::textures::Reference],
    textures: &super::textures::Library,
) -> Option<u8> {
    if rows.is_empty() {
        None
    } else if rows.iter().any(|r| r.locked) {
        Some(LOCKED_REFERENCE_FORMAT)
    } else if rows.iter().any(|r| textures.get(&r.material).is_some_and(|tile| !r.matches_tile_or_pixels(tile))) {
        Some(STRETCHED_REFERENCE_FORMAT)
    } else if rows.iter().any(|r| textures.get(&r.material).is_some_and(|tile| !r.valid(tile.metres))) {
        Some(RESIZED_REFERENCE_FORMAT)
    } else if rows.iter().any(|r| r.opacity != 100) {
        Some(FADED_REFERENCE_FORMAT)
    } else {
        Some(REFERENCE_FORMAT)
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub(super) enum LineKey {
    Builtin(formo_api::LineType),
    Custom(String),
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub(super) enum HatchKey {
    Builtin(formo_api::HatchPattern),
    Imported(String),
}
pub(super) type CurveTable = std::collections::BTreeMap<String, std::sync::Arc<[u64]>>;

/// File readers and writers must agree even if only an inactive pane is styled.
pub(super) fn style_format(
    book: &super::scenes::Book,
    panes: Option<&super::fm_input::Views>,
) -> Option<u8> {
    if book.edited_dimension_style {
        return Some(DIMENSION_STYLE_FORMAT);
    }
    if book.document_units.is_some() {
        return Some(UNITS_FORMAT);
    }
    if book.has_qt_display() {
        return Some(QT_SCENE_FORMAT);
    }
    if !book.animation.is_default() {
        return Some(ANIMATION_FORMAT);
    }
    if book.has_watermarks() {
        return Some(WATERMARK_FORMAT);
    }
    if !book.aids.is_default() || book.views.iter().any(|v| !v.aids.is_default()) {
        return Some(AIDS_FORMAT);
    }
    book.views
        .iter()
        .filter_map(|v| v.style.as_ref())
        .chain(panes.into_iter().flat_map(|v| v.styles()))
        .map(|s| {
            if s.fog.is_default() && s.shadow.is_default() {
                VIEW_STYLE_FORMAT
            } else {
                ENVIRONMENT_FORMAT
            }
        })
        .max()
}
pub(super) const TEXT_FORMAT: u8 = 8;
pub(super) const SITE_FORMAT: u8 = 10;
pub(super) const POSITION_FORMAT: u8 = 12;
pub(super) const TEXTURE_FORMAT: u8 = 11;
pub(super) const TERRAIN_SPLITS_FORMAT: u8 = 9;
pub(super) fn needs_terrain_format(entry: &Creation) -> bool {
    entry
        .container
        .as_ref()
        .is_some_and(|c| c.terrain.is_some())
        || entry
            .mesh
            .as_ref()
            .and_then(Mesh::history)
            .is_some_and(|trail| {
                trail.iter().any(|step| {
                    step.relations.iter().any(|r| {
                        let limit = if r.source.kind == formo_api::ElementKind::Edge {
                            3
                        } else {
                            2
                        };
                        r.targets.len() > limit
                    })
                })
            })
}

#[derive(Serialize)]
pub(super) struct LayerName<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    folder: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    linetype: Option<LineKey>,
    #[serde(skip_serializing_if = "Option::is_none")]
    lineweight: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cut_weight: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<formo_api::LayerColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hatch_color: Option<formo_api::HatchColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hatch_ground: Option<formo_api::HatchColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hatch_offset: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    brick: Option<formo_api::BrickSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    joints: Option<formo_api::JointStyle>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    mortar: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    hatch: Option<HatchKey>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hatch_angle: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hatch_scale: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hatch_on_paper: Option<bool>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    hatch_cross: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    locked: Option<bool>,
    name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    opacity: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    printable: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    visible: Option<bool>,
}

fn encode_layer(l: &Layer) -> LayerName<'_> {
    LayerName {
        folder: l.folder.as_deref(),
        lineweight: l.lineweight,
        cut_weight: l.cut_weight,
        color: l.color,
        hatch_color: l.hatch.and_then(|h| h.ink),
        hatch_ground: l.hatch.and_then(|h| h.ground),
        hatch_offset: l.hatch.and_then(|h| h.offset_mm),
        brick: l.hatch.and_then(|h| h.brick_mm),
        joints: l.hatch.and_then(|h| h.joints),
        mortar: l.hatch.is_some_and(|h| h.mortar),
        linetype: match &l.lin {
            Some(name) => Some(LineKey::Custom(format!("lin:{name}"))),
            None if l.linetype.continuous() => None,
            None => Some(LineKey::Builtin(l.linetype)),
        },
        hatch: l.hatch.map(|h| match &l.pat {
            Some(name) => HatchKey::Imported(format!("pat:{name}")),
            None => HatchKey::Builtin(h.pattern),
        }),
        hatch_angle: l.hatch.map(|h| h.angle).filter(|&x| x != 0.),
        hatch_on_paper: l.hatch.and_then(|h| h.on_paper),
        hatch_cross: l.hatch.is_some_and(|h| h.cross),
        hatch_scale: l.hatch.map(|h| h.scale).filter(|&x| x != 1.),
        locked: l.locked.then_some(true),
        name: &l.name,
        opacity: (l.opacity != 1.).then_some(l.opacity),
        printable: (!l.printable).then_some(false),
        visible: (!l.visible).then_some(false),
    }
}

pub(super) fn encode_layers<'a>(layers: &'a [Layer], qt_opaque: &[bool]) -> Vec<LayerName<'a>> {
    let mut rows: Vec<_> = layers.iter().map(encode_layer).collect();
    // Qt elided the default before rounding. Only the initial proof of
    // an old file or template reproduces a rounded, explicit 1.0.
    for (row, &explicit) in rows.iter_mut().zip(qt_opaque) {
        if explicit && row.opacity.is_none() {
            row.opacity = Some(1.);
        }
    }
    rows
}

pub(super) struct Presentation<'a> {
    pub bricks: &'a formo_api::BrickLibrary,
    pub initial_figure: Option<&'a str>,
    pub kept: &'a [Creation],
    pub text_labels: &'a [super::leaders::Leader],
    pub sections: &'a [super::cuts::Section],
    pub hatch_patterns: &'a super::pat::Library,
    pub line_types: &'a super::lin::Styles,
    pub named_scenes: &'a super::scenes::Book,
    pub textures: &'a super::textures::Library,
    pub reference_images: &'a [super::textures::Reference],
    pub site: &'a super::survey::Book,
    pub guides: &'a [formo_api::ConstructionGuide],
    pub workbench: Option<&'a super::fm_input::Workbench>,
    pub curves: &'a CurveTable,
    pub view: &'a super::fm_input::FileView,
}

pub(super) fn snapshot<'a>(
    ctx: &'a super::Context,
    tree: &'a super::hierarchy::FileTree<'a>,
    materials: &'a Palette,
    layers: &'a [Layer],
    layer_folders: &'a [formo_api::LayerFolder],
    dimensions: &'a [super::dimensions::Dimension],
    plugin_data: &'a super::data::Records,
    presentation: Presentation<'a>,
) -> impl Serialize + 'a {
    #[derive(Serialize)]
    struct File<'a, G, M, P> {
        app_version: &'a str,
        igz_format: u8,
        #[serde(skip_serializing_if = "Option::is_none")]
        pen_content_format: Option<u8>,
        #[serde(skip_serializing_if = "Option::is_none")]
        opacity_content_format: Option<u8>,
        #[serde(skip_serializing_if = "Option::is_none")]
        brick_content_format: Option<u8>,
        #[serde(skip_serializing_if = "Option::is_none")]
        print_content_format: Option<u8>,
        #[serde(skip_serializing_if = "Option::is_none")]
        layer_content_format: Option<u8>,
        #[serde(skip_serializing_if = "Option::is_none")]
        content_format: Option<u8>,
        #[serde(skip_serializing_if = "Option::is_none")]
        initial_figure: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        scene_format: Option<u8>,
        #[serde(skip_serializing_if = "Option::is_none")]
        base_format: Option<u8>,
        #[serde(skip_serializing_if = "CurveTable::is_empty")]
        curve_ids: &'a CurveTable,
        #[serde(skip_serializing_if = "Option::is_none")]
        layout: Option<&'static str>,
        scene: Scene<'a, G, M, P>,
    }
    #[derive(Serialize)]
    struct Scene<'a, G, M, P> {
        #[serde(skip_serializing_if = "Option::is_none")]
        active_layer: Option<&'a str>,
        #[serde(skip_serializing_if = "formo_api::BrickLibrary::is_empty")]
        bricks: &'a formo_api::BrickLibrary,
        #[serde(skip_serializing_if = "Option::is_none")]
        camera: Option<&'a super::fm_input::Camera>,
        #[serde(skip_serializing_if = "Option::is_none")]
        dimension_style: Option<&'a super::fm_input::DimensionStyle>,
        #[serde(skip_serializing_if = "Option::is_none")]
        native_dimension_style: Option<&'a super::fm_input::DimensionStyle>,
        #[serde(skip_serializing_if = "<[super::dimensions::Dimension]>::is_empty")]
        dimensions: &'a [super::dimensions::Dimension],
        edges: [(); 0],
        faces: [(); 0],
        #[serde(skip_serializing_if = "Option::is_none")]
        groups: Option<G>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        guide_circles: Vec<super::guides::Circle>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        guides: Vec<&'a formo_api::ConstructionGuide>,
        #[serde(skip_serializing_if = "super::pat::Library::is_empty")]
        hatch_patterns: &'a super::pat::Library,
        #[serde(skip_serializing_if = "super::lin::Library::is_empty")]
        line_types: &'a super::lin::Library,
        #[serde(skip_serializing_if = "super::lin::Colors::is_empty")]
        linetype_colors: &'a super::lin::Colors,
        ifc_namespace: &'a str,
        #[serde(skip_serializing_if = "<[formo_api::LayerFolder]>::is_empty")]
        native_layer_folders: &'a [formo_api::LayerFolder],
        #[serde(flatten)]
        legacy_layer_folders: Option<&'a super::fm_input::LegacyLayerFolders>,
        #[serde(skip_serializing_if = "Option::is_none")]
        layers: Option<Vec<LayerName<'a>>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        materials: Option<M>,
        #[serde(skip_serializing_if = "Option::is_none")]
        north_deg: Option<f64>,
        #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
        plugin_data: &'a super::data::Records,
        #[serde(skip_serializing_if = "Option::is_none")]
        protos: Option<P>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        kept_components: Vec<Group<'a>>,
        #[serde(skip_serializing_if = "<[super::cuts::Section]>::is_empty")]
        sections: &'a [super::cuts::Section],
        #[serde(skip_serializing_if = "super::scenes::Book::empty")]
        named_scenes: &'a super::scenes::Book,
        #[serde(flatten)]
        legacy_scenes: Option<&'a super::scenes::qt::Legacy>,
        #[serde(skip_serializing_if = "super::textures::Library::is_empty")]
        material_images: &'a super::textures::Library,
        #[serde(skip_serializing_if = "<[super::textures::Reference]>::is_empty")]
        reference_images: &'a [super::textures::Reference],
        #[serde(skip_serializing_if = "super::survey::Book::empty")]
        site: &'a super::survey::Book,
        #[serde(skip_serializing_if = "<[super::leaders::Leader]>::is_empty")]
        text_labels: &'a [super::leaders::Leader],
        #[serde(skip_serializing_if = "Option::is_none")]
        units: Option<&'a super::fm_input::Units>,
        #[serde(skip_serializing_if = "Option::is_none")]
        views: Option<&'a super::fm_input::Views>,
    }
    type SignedPlacement = (
        i8,
        i8,
        i8,
        i8,
        i8,
        i8,
        i8,
        i8,
        i8,
        i8,
        i8,
        i8,
        f64,
        f64,
        f64,
        i8,
    );
    #[derive(Serialize)]
    #[serde(untagged)]
    enum Placement {
        Signed(SignedPlacement),
        Rigid([f64; 16]),
    }
    #[derive(Serialize)]
    struct Group<'a> {
        #[serde(skip_serializing_if = "Option::is_none")]
        picture: Option<&'a super::textures::Reference>,
        #[serde(skip_serializing_if = "Option::is_none")]
        pictures: Option<&'a [super::textures::Reference]>,
        #[serde(skip_serializing_if = "Option::is_none")]
        axes: Option<[f64; 16]>,
        #[serde(skip_serializing_if = "Option::is_none")]
        scale_factors: Option<[f64; 3]>,
        #[serde(skip_serializing_if = "Option::is_none")]
        instance_scale: Option<[f64; 3]>,
        #[serde(skip_serializing_if = "Option::is_none")]
        text3d: Option<&'a super::text3d::Record>,
        #[serde(skip_serializing_if = "Option::is_none")]
        terrain: Option<super::terrain::Display>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        children: Vec<Group<'a>>,
        component: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        ext: Option<Extension<'a>>,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        hidden: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        layer: Option<&'a str>,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        locked: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        material: Option<Paint<'a>>,
        name: &'a str,
        proto: usize,
        uid: &'a str,
        xform: Placement,
    }
    #[derive(Serialize)]
    struct PaletteEntry<'a> {
        color: Point,
        name: &'a str,
    }
    #[derive(Serialize)]
    #[serde(untagged)]
    enum Extension<'a> {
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
            cylinder: Source,
        },
        Crossing {
            #[serde(rename = "formo.mesh.v1")]
            mesh: u8,
            #[serde(rename = "formo.crossing.v1")]
            crossing: crate::model::topology::join::crossing::Crossing,
            #[serde(rename = "formo.topology.v1")]
            history: &'a [formo_api::TopologyChange],
        },
        Section {
            #[serde(rename = "formo.mesh.v1")]
            mesh: u8,
            #[serde(rename = "formo.equator.v1", skip_serializing_if = "Option::is_none")]
            equator: Option<super::geometry::Radial>,
            #[serde(rename = "formo.section.v1")]
            radial: super::geometry::Radial,
            #[serde(rename = "formo.topology.v1")]
            history: &'a [formo_api::TopologyChange],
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
            #[serde(rename = "formo.topology.v1", skip_serializing_if = "<[_]>::is_empty")]
            history: &'a [formo_api::TopologyChange],
        },
    }
    #[derive(Serialize)]
    struct Source {
        height: f64,
        radius: f64,
        segments: u32,
    }
    // A definition always precedes its siblings in depth-first file order.
    // An empty container definition consumes an index just like any other.
    #[derive(Clone)]
    struct Groups<'a> {
        tree: &'a super::hierarchy::FileTree<'a>,
        shared: HashMap<&'a str, (usize, Option<&'a Mesh>)>,
        materials: &'a Palette,
        next: usize,
    }
    impl<'a> Groups<'a> {
        fn group(&mut self, entry: &'a Creation) -> Group<'a> {
            let object = &entry.object;
            let source = entry.source_id();
            let first = self.tree.defines(entry);
            let (proto, mesh) = if first {
                let proto = self.next;
                self.next += 1;
                let mesh = entry.mesh.as_ref();
                if source.is_some() {
                    self.shared.insert(object.id.as_str(), (proto, mesh));
                }
                (proto, mesh)
            } else {
                let key = source.expect("instance owner");
                // Only the first handle in the other scope has to look
                // through the file alias. Its peers use the same direct
                // lookup as a component shared entirely within one scope.
                if entry.defines_mesh() {
                    let prior = self.shared[self.tree.owner(key)];
                    self.shared.insert(key, prior);
                    prior
                } else {
                    self.shared[key]
                }
            };
            let pose = entry.pose();
            let [x, y, z] = pose.origin;
            let rows = pose.orientation.rows();
            let xform = if let Some([[a, b, c], [d, e, f], [g, h, i]]) = rows.signed() {
                Placement::Signed((a, d, g, 0, b, e, h, 0, c, f, i, 0, x, y, z, 1))
            } else {
                let [[a, b, c], [d, e, f], [g, h, i]] = rows.0;
                Placement::Rigid([a, d, g, 0., b, e, h, 0., c, f, i, 0., x, y, z, 1.])
            };
            let pictures = mesh.filter(|_| first).and_then(Mesh::pictures);
            Group {
                picture: pictures.filter(|rows| rows.len() == 1).map(|rows| &rows[0]),
                pictures: pictures.filter(|rows| rows.len() > 1),
                terrain: entry.container.as_ref().and_then(|c| c.terrain),
                text3d: entry.container.as_ref().and_then(|c| c.text.as_ref()),
                scale_factors: object.scale_factors.as_deref().copied(),
                instance_scale: object.instance_scale.as_deref().copied(),
                axes: object.drawing_axes.as_deref().map(|axes| {
                    let [[a, b, c], [d, e, f], [g, h, i]] = axes.frame.0;
                    let [x, y, z] = axes.origin;
                    [a, d, g, 0., b, e, h, 0., c, f, i, 0., x, y, z, 1.]
                }),
                children: entry
                    .children()
                    .iter()
                    .map(|child| self.group(child))
                    .collect(),
                component: source.is_some(),
                ext: mesh.and_then(|m| {
                    if let Some(segments) = m.stroke_segments() {
                        return Some(Extension::Curve { segments });
                    }
                    if let Some(radial) = m.radial().filter(|_| !m.is_explicit()) {
                        return Some(Extension::Radial { radial });
                    }
                    if m.is_explicit() {
                        // Version 2 requires ordered open curves AND the explicit
                        // transition chain. Version 1 readers reject it.
                        let mesh = mesh_version(m);
                        let history = m.history().map_or(&[][..], |trail| trail.as_slice());
                        return Some(
                            if !first && !history.is_empty() && !self.tree.repeated_history {
                                Extension::MeshRef {
                                    mesh,
                                    reference: proto,
                                }
                            } else if let Some(crossing) = m.crossing() {
                                Extension::Crossing {
                                    mesh,
                                    crossing,
                                    history,
                                }
                            } else if let Some(radial) = m
                                .section_circle()
                                .or_else(|| m.wire_circle())
                                .or_else(|| m.radial())
                            {
                                Extension::Section {
                                    equator: m.equator(),
                                    mesh,
                                    radial,
                                    history,
                                }
                            } else {
                                Extension::Mesh { mesh, history }
                            },
                        );
                    }
                    m.source().map(|c| Extension::Cylinder {
                        cylinder: Source {
                            height: c.height,
                            radius: c.radius,
                            segments: c.segments,
                        },
                    })
                }),
                hidden: object.hidden,
                layer: object.layer.as_deref(),
                locked: object.locked,
                material: object
                    .material
                    .as_deref()
                    .map(|mat| paint(self.materials, mat)),
                name: &object.name,
                proto,
                uid: &object.id,
                xform,
            }
        }
    }
    let objects = tree.roots;
    let mut writer = Groups {
        tree,
        materials,
        shared: HashMap::new(),
        next: 0,
    };
    let groups = objects.iter().map(move |entry| writer.group(entry));
    let Presentation {
        bricks,
        initial_figure: template,
        kept,
        workbench,
        curves,
        view,
        guides,
        sections,
        hatch_patterns,
        line_types: library,
        named_scenes,
        textures,
        reference_images,
        site,
        text_labels,
    } = presentation;
    let plain = workbench.is_some_and(|m| m.plain);
    let include_groups = workbench.is_none() || !objects.is_empty();
    // Unplaced definitions follow all live prototypes. They have no
    // references into the occurrence tree and cannot affect its numbering.
    let mut kept_components = Vec::new();
    if !kept.is_empty() {
        let mut library = Groups {
            tree, materials, shared: HashMap::new(),
            next: super::hierarchy::walk(objects).filter(|c| tree.defines(c)).count(),
        };
        kept_components.extend(kept.iter().map(|entry| library.group(entry)));
    }
    let protos = numbered(tree, kept, workbench, curves)
        .map(move |(row, ids)| Proto(ids, row.mesh.as_ref(), materials));
    let mut igz_format = 1;
    let mut max_pictures = 0;
    let mut face_me = false;
    let mut initial_figure = None;
    let mut scaled_instances = false;
    for entry in super::hierarchy::walk(objects).chain(kept) {
        if let Some(rows) = entry.mesh.as_ref().and_then(Mesh::pictures) {
            max_pictures = max_pictures.max(rows.len());
            let upright = rows.iter().any(|row| row.face_me);
            face_me |= upright;
            if upright && template == Some(entry.object.id.as_str()) {
                initial_figure = template;
            }
        }
        scaled_instances |= entry.object.instance_scale.is_some();
        if entry.container.as_ref().is_some_and(|c| c.text.is_some()) {
            igz_format = igz_format.max(TEXT_FORMAT);
        }
        if needs_terrain_format(entry) {
            igz_format = TERRAIN_SPLITS_FORMAT;
        }
        if entry.object.scale_factors.is_some() {
            igz_format = igz_format.max(SCALE_FORMAT);
        }
        if entry.object.drawing_axes.is_some() {
            igz_format = igz_format.max(AXES_FORMAT);
        }
        if igz_format == 1 && !entry.pose().orientation.aligned() {
            igz_format = RIGID_FORMAT;
        }
    }
    let include_colors = library.has_colors() && !workbench.is_some_and(|w| w.legacy_hatch_options);
    let include_lin = !library.custom.is_empty() && !workbench.is_some_and(|w| w.legacy_hatch_options);
    let line_types = !workbench.is_some_and(|w| w.legacy_hatch_options)
        && layers.iter().any(|l| !l.linetype.continuous());
    let include_pat =
        !hatch_patterns.is_empty() && !workbench.is_some_and(|w| w.legacy_hatch_options);
    let hatch_options = !workbench.is_some_and(|w| w.legacy_hatch_options)
        && layers.iter().any(|l| l.hatch.is_some_and(|h| h.on_paper.is_some() || h.cross));
    let base_format = if let Some(format) = style_format(named_scenes, view.views.as_deref()) {
        format
    } else if named_scenes.captures_objects() {
        OBJECT_VISIBILITY_FORMAT
    } else if !named_scenes.empty() {
        SCENE_FORMAT
    } else if !textures.is_empty()
        && super::hierarchy::walk(objects).chain(kept).any(|entry| {
            entry
                .mesh
                .as_ref()
                .and_then(|m| m.attributes())
                .is_some_and(super::attributes::positioned)
        })
    {
        POSITION_FORMAT
    } else if !textures.is_empty() {
        TEXTURE_FORMAT
    } else if !site.empty() {
        SITE_FORMAT
    } else if sections.is_empty() {
        igz_format
    } else {
        igz_format.max(SECTION_FORMAT)
    };
    let scene_format = if include_lin && library.custom.values().any(|d| d.text.is_some()) {
        LINE_TEXT_FORMAT
    } else if include_colors {
        LINE_COLOR_FORMAT
    } else if include_lin {
        LIN_FORMAT
    } else if line_types {
        LINE_FORMAT
    } else if include_pat {
        PAT_FORMAT
    } else if hatch_options {
        HATCH_OPTIONS_FORMAT
    } else if scaled_instances {
        INSTANCE_SCALE_FORMAT
    } else if curves.is_empty() {
        base_format
    } else {
        CURVE_FORMAT
    };
    let content = if initial_figure.is_some() {
        INITIAL_FIGURE_FORMAT
    } else if face_me {
        FACE_ME_FORMAT
    } else if max_pictures > 1 {
        MULTI_PICTURE_FORMAT
    } else if max_pictures == 1 {
        PICTURE_FORMAT
    } else {
        reference_format(reference_images, textures).unwrap_or(if kept.is_empty() {
            scene_format
        } else {
            KEPT_FORMAT
        })
    };
    let layered = sections.iter().any(|s| s.layer.is_some());
    let qt_cuts = qt_cut_minimum(named_scenes, sections).is_some();
    let inner = if qt_cuts {
        QT_CUT_FORMAT
    } else if layered {
        SECTION_LAYER_FORMAT
    } else {
        content
    };
    let print_content = if layer_folders.is_empty() {
        inner
    } else {
        LAYER_FOLDER_FORMAT
    };
    let unprinted =
        layers.iter().any(|l| !l.printable) && !workbench.is_some_and(|w| w.legacy_print);
    let brick_content = if unprinted {
        LAYER_PRINT_FORMAT
    } else {
        print_content
    };
    let shared_bricks = !bricks.is_empty() && !workbench.is_some_and(|w| w.legacy_bricks);
    let opacity_content = if shared_bricks {
        BRICK_LIBRARY_FORMAT
    } else {
        brick_content
    };
    let qt_opaque = workbench.and_then(|w| w.legacy_opacity.as_deref());
    let has_opacity = qt_opaque.is_none() && layers.iter().any(|l| l.opacity != 1.);
    let pen_content = if has_opacity {
        LAYER_OPACITY_FORMAT
    } else {
        opacity_content
    };
    let has_pens = !workbench.is_some_and(|w| w.legacy_pens)
        && layers
            .iter()
            .any(|l| l.lineweight.is_some() || l.cut_weight.is_some());
    File {
        app_version: workbench.map_or(env!("CARGO_PKG_VERSION"), |m| &m.version),
        initial_figure,
        igz_format: if has_pens {
            LAYER_PEN_FORMAT
        } else {
            pen_content
        },
        pen_content_format: has_pens.then_some(pen_content),
        opacity_content_format: has_opacity.then_some(opacity_content),
        brick_content_format: shared_bricks.then_some(brick_content),
        print_content_format: unprinted.then_some(print_content),
        layer_content_format: (!layer_folders.is_empty()).then_some(inner),
        content_format: (layered || qt_cuts).then_some(content),
        scene_format: (max_pictures > 0 || !kept.is_empty() || !reference_images.is_empty())
            .then_some(scene_format),
        base_format: (include_colors
            || include_lin
            || line_types
            || include_pat
            || hatch_options
            || scaled_instances
            || !curves.is_empty())
        .then_some(base_format),
        curve_ids: curves,
        layout: plain.then_some("plain-json"),
        scene: Scene {
            bricks,
            sections,
            hatch_patterns,
            line_types: &library.custom,
            linetype_colors: &library.colors,
            named_scenes,
            native_layer_folders: layer_folders,
            legacy_layer_folders: workbench.and_then(|w| w.legacy_layer_folders.as_ref()),
            legacy_scenes: workbench.and_then(|w| w.legacy_scenes.as_deref()),
            material_images: textures,
            reference_images,
            site,
            text_labels,
            north_deg: ctx.north_deg.filter(|v| *v != 0.),
            active_layer: ctx.active_layer.as_deref(),
            dimension_style: named_scenes
                .dimension_style
                .as_deref()
                .filter(|_| workbench.is_some()),
            native_dimension_style: named_scenes
                .dimension_style
                .as_deref()
                .filter(|_| workbench.is_none()),
            dimensions,
            camera: view.camera.as_deref(),
            views: view.views.as_deref(),
            units: named_scenes
                .document_units
                .as_ref()
                .or_else(|| workbench.and_then(|m| m.units.as_ref())),
            edges: [],
            faces: [],
            guide_circles: guides
                .iter()
                .filter_map(super::guides::Circle::from_guide)
                .collect(),
            guides: guides.iter().filter(|g| g.radius.is_none()).collect(),
            groups: include_groups.then_some(Rows(groups)),
            ifc_namespace: &ctx.namespace,
            // Omit the implicit Layer 0 for byte-identical legacy snapshots.
            layers: (layers.len() > 1
                || qt_opaque.is_some()
                || layers.first().is_some_and(|l| {
                    !l.writable()
                        || l.opacity != 1.
                        || l.lineweight.is_some()
                        || l.cut_weight.is_some()
                        || !l.printable
                        || !l.linetype.continuous()
                        || l.lin.is_some()
                        || l.hatch.is_some()
                        || l.color.is_some()
                }))
            .then(|| encode_layers(layers, qt_opaque.unwrap_or_default())),
            materials: (!materials.is_empty()
                || !workbench.is_some_and(|m| m.omit_empty_materials))
            .then(|| {
                Rows(
                    materials
                        .iter()
                        .map(|(name, &color)| PaletteEntry { color, name }),
                )
            }),
            plugin_data,
            protos: include_groups.then_some(Rows(protos)),
            kept_components,
        },
    }
}

/// The iterators hold slices, never a cloned scene. Serde borrows the
/// iterator wrapper, so serialize a new cursor over the same records.
struct Rows<I>(I);

impl<I: Iterator + Clone> Serialize for Rows<I>
where
    I::Item: Serialize,
{
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(self.0.clone())
    }
}

// Use exactly the same numbering pass for legacy snapshots and for the
// first transfer of a live run between definitions.
pub(super) fn existing_curves(
    tree: &super::hierarchy::FileTree<'_>,
    kept: &[Creation],
    workbench: Option<&super::fm_input::Workbench>,
) -> CurveTable {
    numbered(tree, kept, workbench, &CurveTable::new())
        .filter_map(|(row, ids)| {
            let count = row.mesh.as_ref()?.curve_count();
            (count > 0).then(|| {
                (
                    row.object.id.clone(),
                    (1..=count).map(|role| ids.get(role)).collect(),
                )
            })
        })
        .collect()
}

fn numbered<'a>(
    tree: &'a super::hierarchy::FileTree<'a>,
    kept: &'a [Creation],
    workbench: Option<&'a super::fm_input::Workbench>,
    curves: &'a CurveTable,
) -> impl Iterator<Item = (&'a Creation, CurveIds<'a>)> + Clone {
    // Preserve workbench rim IDs by definition. For newly forked or added
    // cylinders allocate unused numbers, including when the source IDs are
    // sparse or very large. Native files retain their original numbering.
    // Classic native cylinders keep the original definition-based IDs.
    // Authored curves have a separate range and only count other such
    // curves, so an empty group wrapper cannot renumber the children.
    // A 64 MiB FM cannot contain 2^29 definitions.
    let mut authored = (1_u64 << 30)..;
    let mut fresh = 1_u64..;
    let mut reserved = None;
    // Each extra block fits all u8 roles. The low ranges remain byte-for-byte
    // compatible, even if an earlier definition acquires more curves.
    let mut blocks = workbench.map_or_else(
        || super::fm_input::CurveBlocks::new(std::iter::empty()),
        |meta| meta.blocks.clone(),
    );
    super::hierarchy::walk(tree.roots)
        .filter(|c| tree.defines(c))
        .chain(kept)
        .enumerate()
        .map(move |(i, c)| {
            let mesh = c.mesh.as_ref();
            if let Some(ids) = curves.get(&c.object.id) {
                return (
                    c,
                    CurveIds {
                        pair: [ids[0], ids.get(1).copied().unwrap_or_default()],
                        extra: 0,
                        saved: Some(ids),
                    },
                );
            }
            let mut pair = [2 * i as u64 + 1, 2 * i as u64 + 2];
            let mut extra = 0;
            let mut saved = None;
            if workbench.is_none() && mesh.is_some_and(Mesh::authored_curve) {
                pair = std::array::from_fn(|_| authored.next().expect("available curve ID"));
                extra = blocks.take_block();
            } else if let Some(meta) = workbench.filter(|_| mesh.is_some_and(Mesh::has_rims)) {
                let assigned = meta.rims.get(tree.curve_source(&c.object.id));
                saved = assigned.map(|r| r.ids.as_ref());
                extra = assigned.map_or_else(|| blocks.take_block(), |r| r.extra);
                pair = std::array::from_fn(|index| {
                    if let Some(n) = saved.map(|pair| pair[index]).filter(|n| *n != 0) {
                        return n;
                    }
                    let used = reserved.get_or_insert_with(|| {
                        meta.rims
                            .values()
                            .flat_map(|r| r.ids.iter())
                            .copied()
                            .collect::<std::collections::HashSet<_>>()
                    });
                    fresh
                        .find(|n| !used.contains(n))
                        .expect("available curve ID")
                });
            }
            (c, CurveIds { pair, extra, saved })
        })
}

struct CurveIds<'a> {
    pair: [u64; 2],
    extra: u64,
    saved: Option<&'a [u64]>,
}

impl CurveIds<'_> {
    fn get(&self, role: u8) -> u64 {
        let i = usize::from(role - 1);
        if i < 2 {
            self.pair[i]
        } else {
            self.saved
                .and_then(|ids| ids.get(i))
                .copied()
                .unwrap_or(self.extra + i as u64)
        }
    }
}

struct Proto<'a>(CurveIds<'a>, Option<&'a Mesh>, &'a Palette);

#[derive(Serialize)]
struct Paint<'a> {
    color: Point,
    mat: &'a str,
}

fn paint<'a>(palette: &Palette, mat: &'a str) -> Paint<'a> {
    Paint {
        color: palette[mat],
        mat,
    }
}

#[derive(Serialize)]
struct Edge<'a> {
    a: Point,
    b: Point,
    #[serde(skip_serializing_if = "Option::is_none")]
    curve: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hidden: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    layer: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    material: Option<Paint<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    soft: Option<bool>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Back<'a> {
    Mirror(bool),
    Material(Paint<'a>),
}

#[derive(Serialize)]
struct Face<'a, V, H> {
    #[serde(skip_serializing_if = "Option::is_none")]
    back: Option<Back<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    front_uv: Option<[f64; 8]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    back_uv: Option<[f64; 8]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<Point>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hidden: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    layer: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mat: Option<&'a str>,
    vertices: V,
    #[serde(skip_serializing_if = "Option::is_none")]
    holes: Option<H>,
}

impl Serialize for Proto<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let Some(mesh) = self.1 else {
            let mut block = s.serialize_struct("Proto", 2)?;
            block.serialize_field("edges", &[] as &[Edge])?;
            block.serialize_field("faces", &[] as &[u8])?;
            return block.end();
        };
        // The graph owns sorted sparse names. Expand stamps from the
        // current palette exactly once per file definition, including forks.
        let attrs = mesh.attributes();
        let mut edge_attrs = attrs.into_iter().flat_map(|a| &a.edges).peekable();
        let mut face_attrs = attrs.into_iter().flat_map(|a| &a.faces).peekable();
        let wire = mesh.wire();
        let mesh = &*wire;
        let edges = mesh.edges.iter().enumerate().map(move |(i, &[a, b])| {
            let role = mesh.edge_roles.get(i);
            let attr = edge_attrs.next_if(|a| a.edge == i);
            Edge {
                a: mesh.points[a],
                b: mesh.points[b],
                curve: role.filter(|&&r| r != 0).map(|&r| self.0.get(r)),
                hidden: (mesh.flags(i) & 2 != 0).then_some(true),
                layer: attr.and_then(|a| a.layer.as_deref()),
                material: attr
                    .and_then(|a| a.material.as_deref())
                    .map(|mat| paint(self.2, mat)),
                soft: (mesh.flags(i) & 1 != 0).then_some(true),
            }
        });
        let points = &mesh.points;
        let faces = mesh.faces.iter().enumerate().map(move |(index, indices)| {
            let inner = mesh.holes_at(index);
            let attr = face_attrs.next_if(|a| a.face == index);
            let mat = attr.and_then(|a| a.material.as_deref());
            Face {
                front_uv: attr.and_then(|a| a.texture.as_ref()?.uvw),
                back_uv: attr.and_then(|a| a.back_texture.as_ref()?.uvw),
                back: attr.and_then(|a| {
                    if a.double_sided {
                        Some(Back::Mirror(true))
                    } else {
                        a.back_material
                            .as_deref()
                            .map(|m| Back::Material(paint(self.2, m)))
                    }
                }),
                color: mat.map(|m| self.2[m]),
                hidden: attr.is_some_and(|a| a.hidden).then_some(true),
                layer: attr.and_then(|a| a.layer.as_deref()),
                mat,
                vertices: Rows(indices.iter().map(move |&i| points[i])),
                holes: (!inner.is_empty()).then(|| {
                    Rows(
                        inner
                            .iter()
                            .map(move |r| Rows(r.iter().map(move |&i| points[i]))),
                    )
                }),
            }
        });
        let mut block = s.serialize_struct("Proto", 2)?;
        block.serialize_field("edges", &Rows(edges))?;
        block.serialize_field("faces", &Rows(faces))?;
        block.end()
    }
}
