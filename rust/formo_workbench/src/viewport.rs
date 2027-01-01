//! One CAD canvas for the native and browser workbench. Model coordinates are
//! in metres, with Z up. The renderer only consumes display geometry.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
use eframe::egui_wgpu::{self, wgpu, wgpu::util::DeviceExt};
use glam::{DVec3, Mat3, Mat4, Quat, Vec3, Vec4};
use serde::{Deserialize, Serialize};
use crate::app::texture_position::{TextureContext, TexturePointer, TexturePreview};
use crate::app::appearance::ModelingAids;

#[cfg(not(target_arch = "wasm32"))]
#[path = "viewport_plugin.rs"]
mod plugin;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use plugin::{ToolProjection, raw_pointer};
#[path = "viewport_texture_position.rs"]
mod texture_placement;
#[cfg(not(target_arch = "wasm32"))]
#[path = "viewport_walkthrough.rs"]
mod walkthrough;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub(crate) struct NavigationPreferences {
    pub chinese: bool,
    pub interface_theme: crate::chrome::InterfaceTheme,
    pub window_temperature_kelvin: u16,
    pub accent: crate::chrome::Accent,
    pub invert_wheel: bool,
    pub invert_orbit_y: bool,
    pub middle_drag_pans: bool,
    pub sidebar_labels: bool,
    pub selection_outline: Option<SelectionOutline>,
}

impl Default for NavigationPreferences {
    fn default() -> Self {
        Self {
            chinese: false,
            interface_theme: crate::chrome::InterfaceTheme::Light,
            window_temperature_kelvin: crate::chrome::NEUTRAL_TEMPERATURE,
            accent: crate::chrome::Accent::default(),
            invert_wheel: false,
            invert_orbit_y: false,
            middle_drag_pans: false,
            sidebar_labels: false,
            selection_outline: None,
        }
    }
}

use crate::{
    app::{
        appearance::{AppearanceRender, FaceMode},
        units::LengthFormat,
    },
    chrome::{CANVAS, DARK_CANVAS, INK, MARKER},
    sketch::{FreehandStroke, InferenceOptions, SketchMode},
};

#[path = "viewport_axis.rs"]
mod axis;
#[path = "viewport_theme.rs"]
mod theme;
use theme::{ModelingInk, dark_workspace};
pub(crate) use axis::{LineInference, LineLocks, ModelAxis};
#[cfg(not(target_arch = "wasm32"))]
#[path = "viewport_line.rs"]
mod line;
#[path = "viewport_boxes.rs"]
mod boxes;
pub(crate) use boxes::{BoxDrag, SectionBoxFrame};
#[path = "viewport_capture.rs"]
mod capture;
#[cfg(not(target_arch = "wasm32"))]
#[path = "viewport_snapshot.rs"]
mod snapshot;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use snapshot::ObservedFrame;
#[path = "viewport_contours.rs"]
mod contours;
#[path = "viewport_guide_circle.rs"]
mod guide_circle;
#[path = "viewport_edges.rs"]
mod edges;
#[cfg(not(target_arch = "wasm32"))]
#[path = "viewport_line_words.rs"]
mod line_words;
#[path = "viewport_edit.rs"]
mod edit;
#[path = "viewport_face_pick.rs"]
mod face_pick;
#[cfg(not(target_arch = "wasm32"))]
#[path = "viewport_bevel.rs"]
mod bevel;
#[path = "viewport_follow_me.rs"]
mod follow_me;
#[path = "viewport_material.rs"]
mod material;
#[path = "viewport_image_trace.rs"]
mod image_trace;
#[path = "viewport_patch.rs"]
mod patch;
#[path = "viewport_pick.rs"]
mod picking;
#[path = "viewport_placement.rs"]
mod placement;
#[path = "viewport_placement_gpu.rs"]
mod placements;
#[path = "viewport_gpu_records.rs"]
mod gpu_records;
#[path = "viewport_preview.rs"]
mod preview;
use picking::{PICK_BLOCK, pick_blocks};
#[path = "viewport_shadow.rs"]
mod shadow;
#[path = "viewport_parts.rs"]
mod parts;
pub(crate) use parts::PartSelection;
#[path = "viewport_shared_faces.rs"]
mod shared_faces;
#[cfg(not(target_arch = "wasm32"))]
#[path="viewport_leaders.rs"]
mod leaders;
#[cfg(not(target_arch="wasm32"))]
pub(crate) use leaders::{LeaderAction,LeaderMeasure};
#[cfg(not(target_arch="wasm32"))]
#[path = "viewport_native.rs"]
mod native;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use native::{CutPick, DivisionSource, PartitionTarget,layer_color};
#[path = "viewport_shared_geometry.rs"]
pub(crate) mod shared_geometry;
#[path = "viewport_watermark.rs"]
mod watermark;
pub(crate) use capture::{CaptureFrame, CaptureSource, CaptureTarget};
pub(crate) use material::decode_surface_png;
use material::{SurfaceAsset, SurfaceDraws};
use watermark::{Watermark, WatermarkDraws, WatermarkPaint, WatermarkSet};
pub(crate) use watermark::{WatermarkLayer, WatermarkLayout, WatermarkPlacement};

const FOV: f32 = 37.0_f32.to_radians();
const CUBE_HALF_SIZE: f32 = 24.0;
const CUBE_HIT_RADIUS: f32 = 42.0;
const ENDPOINT_PICK_RADIUS: f32 = 9.0;
const MAX_CROSSING_CANDIDATES: usize = 12;
const EDGE_PICK_RADIUS: f32 = 6.0;

#[derive(Default, Deserialize)]
pub struct RenderScene {
    #[cfg(not(target_arch="wasm32"))]
    #[serde(skip)]
    outside_fade: u8,
    #[serde(skip)]
    cut_ink: Vec<([[f32; 3]; 2], f32)>,
    #[serde(skip)]
    pat_ink: Vec<([[f32; 3]; 2], [f32; 3])>,
    #[serde(skip)]
    line_patterns: Vec<[f32; 32]>,
    #[cfg(not(target_arch="wasm32"))]
    #[serde(skip)]
    line_words: HashMap<u32, Arc<formo_core::model::lin::Definition>>,
    pub triangles: Vec<Triangle>,
    pub edges: Vec<Edge>,
    #[serde(default)]
    restore_edges: Vec<Edge>,
    #[serde(default)]
    geometry_prototypes: Vec<shared_geometry::Prototype>,
    #[serde(default)]
    prototype_placements: Vec<shared_geometry::Placement>,
    #[serde(default)]
    textures: HashMap<String, SurfaceAsset>,
    #[serde(default)]
    reference_images: Vec<material::ReferenceImage>,
    #[serde(default)]
    watermarks: Vec<Watermark>,
    watermark_background: Option<[f32; 3]>,
    #[serde(default)]
    appearance: Option<AppearanceRender>,
    #[serde(default)]
    groups: Vec<String>,
    #[serde(skip)]
    closed_owners: HashSet<String>,
    #[serde(default)]
    instance_groups: Vec<String>,
    #[serde(default)]
    instance_placements: HashMap<String, [f32; 16]>,
    #[serde(skip)]
    placement_sources: placement::PlacementSources,
    #[serde(default)]
    guides: Vec<Guide>,
    #[serde(default)]
    modeling_aids: ModelingAids,
    #[serde(default)]
    dimensions: Vec<Dimension>,
    #[serde(default)]
    text_labels: Vec<LeaderText>,
    #[serde(default)]
    section_frames: Vec<SectionFrame>,
    #[serde(default)]
    section_boxes: Vec<SectionBoxFrame>,
    #[serde(default)]
    circle_centers: Vec<[f32; 3]>,
    #[serde(default)]
    dimension_ends: DimensionEnds,
    #[serde(default)]
    dimension_ink: DimensionInk,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    dimension_format: Option<Arc<LengthFormat>>,
    #[serde(default)]
    face_outlines: Vec<FaceOutline>,
    #[serde(skip)]
    partitions: HashMap<String, HashMap<usize, PlaneLoops>>,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    edge_controls: HashMap<String, native::EdgeControls>,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pick_sources: Vec<formo_core::model::display::PickSource>,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    locked_sources: HashMap<usize, Arc<str>>,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    editable_sources: HashMap<String, usize>,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    loose_layers: HashMap<String, Arc<[String]>>,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    terrain_brush: terrain::Brush,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    scale_boxes: HashMap<String, formo_core::model::display::ScaleBox>,
    drawing_frame: Option<[[f64; 3]; 4]>,
    #[serde(default)]
    frames: HashMap<String, [[f32; 3]; 3]>,
    pub(crate) camera_home: Option<HomeCamera>,
}

#[cfg(not(target_arch = "wasm32"))]
impl PaneWatermarks {
    pub(crate) fn native(bundle: &formo_api::WatermarkBundle, background: [f32; 3]) -> Self {
        Self::from_stack(&bundle.stack, &bundle.images, background)
    }

    fn from_stack(
        stack: &formo_api::WatermarkStack,
        images: &formo_api::WatermarkImages,
        background: [f32; 3],
    ) -> Self {
        Self {
            watermarks: stack
                .marks
                .iter()
                .filter(|m| stack.visible && m.visible && m.opacity > 0)
                .map(|m| Watermark::native(m, images[&m.image_key].clone()))
                .collect(),
            watermark_background: Some(background),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl RenderScene {
    pub(crate) fn set_saved_appearance(
        &mut self,
        appearance: Option<AppearanceRender>,
        stack: &formo_api::WatermarkStack,
        images: &formo_api::WatermarkImages,
        background: [f32; 3],
    ) {
        let marks = PaneWatermarks::from_stack(stack, images, background);
        self.appearance = appearance;
        self.watermarks = marks.watermarks;
        self.watermark_background = marks.watermark_background;
    }
}

#[derive(Clone, Default, Deserialize)]
pub(crate) struct PaneWatermarks {
    #[serde(default)]
    watermarks: Vec<Watermark>,
    watermark_background: Option<[f32; 3]>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct HomeCamera {
    pub(crate) target: [f32; 3],
    pub(crate) distance: f32,
    yaw: f32,
    pitch: f32,
    pub(crate) fov_deg: f32,
    pub(crate) perspective: bool,
    #[serde(default)]
    pub(crate) roll_deg: f32,
    #[serde(default)]
    pub(crate) frame_aspect: Option<f32>,
    #[serde(flatten)]
    pub(crate) lens: CameraLens,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub(crate) struct CameraLens {
    pub two_point: bool,
    pub shift_x: f32,
    pub shift_y: f32,
    pub pan_shift_x: f32,
    pub pan_shift_y: f32,
    pub clip_near: Option<f32>,
    pub clip_far: Option<f32>,
    pub sensor: Option<[f32; 2]>,
    pub composition_guide: Option<crate::app::composition_guides::CompositionGuide>,
    pub composition_turn: u8,
}

#[cfg(not(target_arch = "wasm32"))]
impl HomeCamera {
    pub(crate) fn orbit(&self) -> formo_core::camera_timeline::Orbit {
        formo_core::camera_timeline::Orbit {
            xyz: self.target.map(f64::from),
            distance: self.distance.into(),
            yaw: self.yaw.into(),
            pitch: self.pitch.into(),
            fov: self.fov_deg.into(),
            perspective: self.perspective,
            two_point: self.lens.two_point,
        }
    }

    pub(crate) fn with_orbit(mut self, orbit: formo_core::camera_timeline::Orbit) -> Self {
        self.target = orbit.xyz.map(|v| v as f32);
        self.distance = orbit.distance as f32;
        self.yaw = orbit.yaw as f32;
        self.pitch = orbit.pitch as f32;
        self.fov_deg = orbit.fov as f32;
        self.perspective = orbit.perspective;
        self.lens.two_point = orbit.two_point;
        self
    }
}

impl HomeCamera {
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn storable(&self) -> bool {
        self.target.iter().all(|x| x.is_finite()) && self.yaw.is_finite() && self.pitch.is_finite()
            && self.distance.is_finite() && self.distance > 0.0 && self.fov_deg > 0.0 && self.fov_deg < 180.0
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn after_loading(&self) -> Self {
        let mut camera = Camera::default();
        camera.apply_home(self);
        Self {
            distance: camera.home_distance.unwrap_or(self.distance),
            pitch: camera.pitch,
            fov_deg: camera.fov.to_degrees(),
            roll_deg: camera.roll.to_degrees(),
            ..*self
        }
    }

    #[cfg(any(test, debug_assertions, feature = "qa-benchmark"))]
    pub(crate) fn orbit_for_benchmark(&mut self, phase: f32) {
        self.yaw += 0.55 * phase.sin();
        self.pitch += 0.1 * phase.sin();
    }
    pub(crate) fn eye(&self) -> [f32; 3] {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.sin_cos();
        (Vec3::from_array(self.target)
            + self.distance * Vec3::new(cos_yaw * cos_pitch, sin_yaw * cos_pitch, sin_pitch))
        .to_array()
    }

    pub(crate) fn place(&mut self, eye: [f32; 3], target: [f32; 3]) {
        let offset = Vec3::from_array(eye) - Vec3::from_array(target);
        let distance = offset.length();
        if distance >= 0.002 && distance.is_finite() {
            self.target = target;
            self.distance = distance;
            self.yaw = offset.y.atan2(offset.x);
            self.pitch = (offset.z / distance).clamp(-1.0, 1.0).asin();
        }
    }
}

#[cfg(any(windows, test))]
impl HomeCamera {
    pub(crate) fn same_framing(&self, other: &Self) -> bool {
        self.perspective == other.perspective
            && self.frame_aspect == other.frame_aspect
            && CameraLens {
                sensor: None,
                composition_guide: None,
                composition_turn: 0,
                ..self.lens
            } == CameraLens {
                sensor: None,
                composition_guide: None,
                composition_turn: 0,
                ..other.lens
            }
            && Vec3::from_array(self.target).abs_diff_eq(Vec3::from_array(other.target), 0.001)
            && [
                self.distance,
                self.yaw,
                self.pitch,
                self.fov_deg,
                self.roll_deg,
            ]
            .into_iter()
            .zip([
                other.distance,
                other.yaw,
                other.pitch,
                other.fov_deg,
                other.roll_deg,
            ])
            .all(|(current, saved)| (current - saved).abs() < 0.001)
    }
}

#[derive(Clone, Default, Deserialize)]
pub struct Triangle {
    /// Includes locked, nested and shared geometry. Pick precision must not
    /// depend on whether a face is eligible for an edit.
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    native_face: bool,
    /// The native face inherits no paint from its face, occurrence or layer.
    #[serde(skip)]
    default_front: bool,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    outside: bool,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pick_key: rotation::PickKey,
    /// Original ordinal in this snapshot, never a persistent identity.
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    source_face: Option<u16>,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    offset_panel: bool,
    /// Editable region, using the same ordinal range as its source face.
    #[serde(skip)]
    region: Option<u16>,
    #[serde(skip)]
    // The low byte selects the shader motif. Alternating masonry uses
    // the next 16 bits for the header origin after UV rebasing.
    section_fill: u32,
    #[serde(skip)]
    section_bond_ratio: f32,
    /// Section-only payload. Each 12-bit field is a full joint width in
    /// units of one repeat. The high byte carries the count across the wall.
    #[serde(skip)]
    section_joints: u32,
    pub points: [[f32; 3]; 3],
    pub color: [u8; 4],
    material_rgba: Option<[f64; 4]>,
    pub object: Option<String>,
    #[serde(default)]
    texture: Option<String>,
    #[serde(default)]
    uv: [[f32; 2]; 3],
    #[serde(default)]
    back: Option<BackMaterial>,
}

#[derive(Clone, Deserialize)]
#[serde(untagged)]
enum BackMaterial {
    Shared(bool),
    /// Use the view's back colour, independent of the front paint and texture.
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    StyleOpacity(f32),
    Paint {
        color: [u8; 4],
        material_rgba: Option<[f64; 4]>,
        texture: Option<String>,
        #[serde(default)]
        uv: [[f32; 2]; 3],
    },
}

impl Edge {
    fn selection_id(&self) -> Option<String> {
        // Standalone linework and visible outlines use the root object.
        // Keep them out of the loose-edge editing paths.
        if self.select_owner { self.object.clone() } else { self.id.clone() }
    }
}

#[derive(Clone, Default, Deserialize)]
pub struct Edge {
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    source_edge: Option<u16>,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pick_key: rotation::PickKey,
    pub points: [[f32; 3]; 2],
    pub object: Option<String>,
    #[serde(skip)]
    select_owner: bool,
    id: Option<String>,
    copy_faces: Option<Box<[String]>>,
    curve: Option<String>,
    #[serde(default)]
    outside: bool,
    outside_fade: Option<u8>,
    #[serde(default)]
    ink: Option<[u8; 3]>,
    // A material follows model-edge visibility, selection and silhouette rules.
    #[serde(skip)]
    material_color: Option<[u8; 3]>,
    #[serde(skip)]
    linetype: formo_api::LineType,
    #[serde(skip)]
    custom_dash: [u32; 2],
    #[serde(default)]
    decorative: bool,
    #[serde(default)]
    section_cut: bool,
    locked_owner: Option<String>,
    #[serde(default)]
    normals: [[f32; 3]; 2],
    #[serde(default)]
    boundary: bool,
    #[serde(default)]
    loose: bool,
    #[serde(default)]
    soft: bool,
    #[serde(default)]
    caps: Option<[bool; 2]>,
}

#[derive(Clone, Deserialize)]
struct Guide {
    #[serde(skip)]
    native_index: Option<usize>,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    layer: Option<String>,
    id: Option<String>,
    kind: GuideKind,
    position: [f32; 3],
    direction: Option<[f32; 3]>,
    origin: Option<[f32; 3]>,
    radius: Option<f32>,
}

type PlaneLoops = Vec<Vec<Vec3>>;

#[derive(Deserialize)]
struct FaceOutline {
    object: String,
    loops: Vec<Vec<[f32; 3]>>,
}

#[derive(Deserialize)]
struct Dimension {
    #[serde(default)]
    id: String,
    #[serde(default)]
    editable: bool,
    anchors: [[f32; 3]; 2],
    line: [[f32; 3]; 2],
    label: String,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    source: Option<Box<leaders::DimensionSource>>,
}

impl Dimension {
    fn index(&self) -> Option<usize> {
        self.id.strip_prefix("dimension:")?.parse().ok()
    }
    fn text_pose(start: Pos2, end: Pos2, font_size: f32) -> (Pos2, Vec2) {
        let along = (end - start).normalized();
        let upright = if along.x < -0.001 || (along.x.abs() < 0.001 && along.y > 0.0) {
            -along
        } else {
            along
        };
        let center = start.lerp(end, 0.5) - upright.rot90() * (font_size * 0.5 + 4.0);
        (center, upright)
    }
    fn segments(&self) -> [[[f32; 3]; 2]; 3] {
        [
            self.line,
            [self.anchors[0], self.line[0]],
            [self.anchors[1], self.line[1]],
        ]
    }
}

#[derive(Deserialize)]
struct LeaderText {
    #[serde(default)]
    id: String,
    #[serde(default)]
    editable: bool,
    anchor: [f32; 3],
    position: [f32; 3],
    text: String,
}

impl LeaderText {
    fn index(&self) -> Option<usize> {
        self.id.strip_prefix("label:")?.parse().ok()
    }
    fn text_origin(&self, frame: Frame, rect: Rect) -> Option<(Pos2, egui::Align2)> {
        self.text_origin_at(frame, rect, Vec3::from_array(self.position))
    }
    fn text_origin_at(&self, frame: Frame, rect: Rect, at: Vec3) -> Option<(Pos2, egui::Align2)> {
        let pixel = frame.screen(rect, at)?;
        let left = frame
            .screen(rect, Vec3::from_array(self.anchor))
            .is_some_and(|origin| origin.x > pixel.x);
        let alignment = if left {
            egui::Align2::RIGHT_BOTTOM
        } else {
            egui::Align2::LEFT_BOTTOM
        };
        Some((
            pixel + Vec2::new(if left { -5.0 } else { 5.0 }, -4.0),
            alignment,
        ))
    }
}

#[derive(Deserialize)]
struct SectionFrame {
    #[serde(skip)]
    uid: u64,
    #[serde(skip)]
    editable: bool,
    point: [f32; 3],
    normal: [f32; 3],
    #[serde(default)]
    symbol: String,
    active: bool,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum DimensionEnds {
    #[default]
    Arrow,
    Tick,
    None,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(default)]
struct DimensionInk {
    font_size: u8,
    color: [u8; 3],
}

impl Default for DimensionInk {
    fn default() -> Self {
        Self {
            font_size: 9,
            color: [45, 55, 75],
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum GuideKind {
    Point,
    Line,
    Circle,
}

#[derive(Clone, Copy)]
pub enum View {
    Perspective,
    Standard(CubeFace),
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SelectionOutline {
    ThroughGeometry,
    #[default]
    VisibleContours,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct DisplayOptions {
    pub edges: bool,
    pub grid: bool,
    pub axes: bool,
    pub monochrome: bool,
    appearance: Option<AppearanceRender>,
}

impl Default for DisplayOptions {
    fn default() -> Self {
        Self {
            edges: true,
            grid: true,
            axes: false,
            monochrome: false,
            appearance: None,
        }
    }
}

impl DisplayOptions {
    fn with_appearance(mut self, appearance: Option<AppearanceRender>) -> Self {
        if let Some(style) = appearance {
            self.edges = style.edges;
            self.grid = style.ground_grid;
            self.axes = style.axes;
            self.monochrome = style.face_mode == FaceMode::Monochrome;
        }
        self.appearance = appearance;
        self
    }

    fn draws_filled_faces(self) -> bool {
        !self
            .appearance
            .is_some_and(|style| style.face_mode == FaceMode::Wireframe)
    }

    fn alpha_rule(self) -> SurfaceAlpha {
        self.appearance.map_or(SurfaceAlpha::Material, |style| {
            if style.xray {
                SurfaceAlpha::Xray
            } else if !style.material_transparency
                || matches!(style.face_mode, FaceMode::HiddenLine | FaceMode::Monochrome)
            {
                SurfaceAlpha::Opaque
            } else {
                SurfaceAlpha::Material
            }
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SurfaceAlpha {
    Material,
    Opaque,
    Xray,
}

#[derive(Default)]
pub struct ViewportResponse {
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) plugin_pointers: Vec<plugin::PointerSample>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) plugin_projection: Option<ToolProjection>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) move_turn: Option<rotation::MoveTurn>,
    pub clicked: bool,
    pub(crate) selection_modifiers: egui::Modifiers,
    pub(crate) selection_position: Option<Pos2>,
    pub(crate) drag_anchor: Option<(Option<String>, PlaneAnchor)>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) section_grab: Option<Result<(u64, PlaneAnchor), ()>>,
    // Empty-selection Delete is a request for review, never a synthetic click.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) hover_delete: Option<BoundaryPick>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) hover_delete_group: Option<String>,
    pub(crate) boundary_pick: Option<BoundaryPick>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) terrain_edge: Option<(String, usize)>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) path_pointer: Option<geopath::PathPointer>,
    pub(crate) transform_released: bool,
    pub object: Option<String>,
    pub box_hits: Option<Vec<String>>,
    pub(crate) box_guides: Vec<(usize,PlaneAnchor)>,
    pub(crate) box_leaders: Vec<usize>,
    pub(crate) box_dimensions: Vec<usize>,
    pub outside_group: bool,
    pub point: Option<ConstructionPoint>,
    pub(crate) anchor: Option<PlaneAnchor>,
    pub(crate) plane_surface: Option<[f64; 3]>,
    pub(crate) plane_edge: Option<[f64; 3]>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) arc_start: Option<ArcStart>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) arc_equal: bool,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) arc_corner: Option<ArcCornerPick>,
    pub(crate) exact_point: bool,
    pub(crate) tape_named_point: bool,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) free_paste_pixel: Option<f32>,
    pub(crate) dial_degrees: Option<f64>,
    pub(crate) lens_changed: bool,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) cut_feature: Option<CutPick>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) cut_requested: bool,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) partition_target: PartitionTarget,
    pub edge: Option<[[f32; 3]; 2]>,
    pub annotation_edge: Option<[[f32; 3]; 2]>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) leader_measure: Option<LeaderMeasure>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) leader_action: Option<LeaderAction>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) dimension_pick: Option<DimensionPick>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) dimension_placement: Option<formo_core::model::display::DimensionPlacement>,
    pub bevel_target: Option<BevelTarget>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) bevel_press: Option<Pos2>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) bevel_pointer: Option<Pos2>,
    pub eye: [f32; 3],
    pub erase_ids: Vec<String>,
    pub(crate) erase_mode: &'static str,
    pub(crate) freehand: Vec<[f32; 3]>,
    pub(crate) section_grip: Option<BoxDrag>,
    pub extrude_height: Option<f64>,
    pub(crate) repeat_pull: bool,
    pub region: Option<u16>,
    pub scale_grip: Option<ScaleGrip>,
    pub scale_factor: Option<[f32; 3]>,
    pub(crate) scale_pivot: Option<[f64; 3]>,
    pub(crate) scale_fraction: Option<[f64; 3]>,
    pub(crate) flip_axis: Option<ModelAxis>,
    pub offset_reference: Option<OffsetReference>,
    pub offset_distance: Option<f32>,
    pub(crate) repeat_offset: bool,
    pub cursor: Option<ViewportCursor>,
    pub context: Option<egui::Response>,
    pub context_target: Option<String>,
    pub(crate) plane_pick: Option<Result<u64, ()>>,
    pub(crate) texture_context: Option<TextureContext>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) reference_pick: Option<(String, formo_core::model::textures::Reference)>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) box_references: Vec<formo_core::model::textures::Reference>,
    pub(crate) texture_pointer: Option<TexturePointer>,
}

#[cfg(not(target_arch="wasm32"))]
pub(crate) struct DimensionPick{
    pub id:String,
    pub vertices:[usize;2],
    pub points:[[f64;3];2],
}

pub(crate) fn dimension_offset(a:Vec3,b:Vec3,at:Vec3)->Vec3{
    let direction=(b-a).normalize_or_zero();
    let displacement=at-a;
    displacement-direction*displacement.dot(direction)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BevelTarget {
    pub id: String,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original: Option<usize>,
    pub end: Option<usize>,
}

#[derive(Clone, Copy, Debug)]
pub struct ConstructionPoint {
    pub position: [f32; 3],
    pub normal: [f32; 3],
}

#[derive(Clone, Copy, Debug)]
pub struct ScaleGrip {
    pub fixed: [f32; 3],
    pub handle: [f32; 3],
    pub center: [f32; 3],
    pub axes: [[f32; 3]; 3],
    direction: [i8; 3],
    corner: bool,
}

impl ScaleGrip {
    pub fn anchor(self, about_center: bool) -> [f32; 3] {
        if about_center {
            self.center
        } else {
            self.fixed
        }
    }

    fn mask(self) -> [bool; 3] {
        self.direction.map(|side| side != 0)
    }

    pub(crate) fn fractions(self, centered: bool) -> [f64; 3] {
        if centered {
            [0.5; 3]
        } else {
            self.direction.map(|side| 0.5 * (1. - f64::from(side)))
        }
    }

    pub(crate) fn axis_mask(self, uniform: bool) -> [bool; 3] {
        self.direction.map(|side| side != 0 || uniform || self.corner)
    }

    pub fn factors<T: Copy + From<f32>>(self, value: T, uniform: bool) -> [T; 3] {
        self.axis_mask(uniform).map(|active| {
            if active {
                value
            } else {
                T::from(1.)
            }
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct OffsetReference {
    /// None keeps the original two-way offset of a standalone profile.
    pub(crate) panel: Option<u16>,
    hit: [f32; 3],
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub inward: [f32; 3],
    edge: [[f32; 3]; 2],
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScalePivotPick {
    Box,
    Inference,
}

#[derive(Debug)]
pub(crate) enum BoundaryPick {
    #[cfg(not(target_arch = "wasm32"))]
    Guides(Vec<(usize, PlaneAnchor)>),
    #[cfg(not(target_arch = "wasm32"))]
    PaintFace(String, usize, bool),
    #[cfg(not(target_arch = "wasm32"))]
    PaintEdge(String, usize),
    #[cfg(not(target_arch="wasm32"))]
    SectionBox(u64),
    #[cfg(not(target_arch = "wasm32"))]
    StyleEdges(std::collections::BTreeMap<String, Vec<usize>>),
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Blocked,
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    ClearParts,
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    IncompatibleParts,
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Edge(String, BoundaryGrip),
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Linked(String, LinkedGrip),
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Selected(Arc<PartSelection>),
}

/// A lightweight outline tied to the first click. Only the engine can
/// authorize the displacement and publish new topology.
#[derive(Clone, Debug)]
pub struct LinkedGrip {
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) folds: Vec<formo_core::model::display::FoldPreview>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) elements: Vec<formo_api::Element>,
    pub(crate) connected: bool,
    pub(crate) index: usize,
    pub(crate) kind: &'static str,
    pub(crate) anchor: PlaneAnchor,
    pub(crate) segments: Vec<([Vec3;2],[bool;2])>,
}

pub(crate) type GuideSelection = std::collections::BTreeMap<usize, (u64, PlaneAnchor)>;

#[derive(Clone, Copy, Default)]
struct MovingGuides<'a> {
    selected: Option<&'a GuideSelection>,
    direct: Option<usize>,
}
impl MovingGuides<'_> {
    fn contains(self, g: &Guide) -> bool {
        g.native_index.is_some_and(|i| {
            self.direct == Some(i) || self.selected.is_some_and(|s| s.contains_key(&i))
        })
    }
}

impl LinkedGrip {
    pub(crate) fn guide(index: usize, anchor: PlaneAnchor) -> Self {
        Self {
            #[cfg(not(target_arch = "wasm32"))]
            elements: vec![],
            #[cfg(not(target_arch = "wasm32"))]
            folds: vec![],
            kind: "guide", index, anchor, connected: false, segments: vec![],
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn moving_bounds(
        &self,
        source: &formo_core::model::display::PickSource,
        faces: &[usize],
    ) -> Option<Bounds> {
        let visible = self.segments.iter().flat_map(|(edge, moving)| {
            edge.iter()
                .copied()
                .zip(*moving)
                .filter_map(|(v, yes)| yes.then_some(v))
        });
        let corners = faces
            .iter()
            .flat_map(|&i| source.face_corners(i))
            .map(|p| Vec3::from_array(p.map(|v| v as f32)));
        edit::bounds_of(visible.chain(corners))
    }

    fn preview(&self, painter:&egui::Painter, frame:Frame, rect:Rect, delta:Vec3, copy:bool, marker: Color32) {
        let stroke = Stroke::new(1.8_f32, marker);
        #[cfg(not(target_arch = "wasm32"))]
        if !copy && !self.connected && delta.length_squared() > 1e-8 {
            for face in &self.folds {
                for crease in face.lines(delta.as_dvec3().to_array()) {
                    let line = crease.map(|p| Vec3::from_array(p.map(|x| x as f32)));
                    draw_path(painter, frame, rect, line, false, stroke);
                }
            }
        }
        for &(edge,moving) in &self.segments {
            if copy && moving!=[true;2] {continue}
            let line: [Vec3;2] = std::array::from_fn(|i| if moving[i] { edge[i] + delta } else { edge[i] });
            draw_path(painter, frame, rect, line, false, stroke);
        }
    }
}

/// One line on a divided surface or the matching rims on a through cut.
/// Rendering uses these positions only until the gesture is committed.
#[derive(Clone, Copy, Debug)]
struct SlidingLine {
    points: [Vec3;2],
    travel: [Vec3;2],
}

impl SlidingLine {
    fn moved(self, distance: f32) -> [Vec3;2] {
        std::array::from_fn(|i| self.points[i] + self.travel[i] * distance)
    }
}

#[derive(Clone, Copy, Debug)]
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
enum BoundaryKind {
    Divider,
    Opening(SlidingLine),
}

#[derive(Clone, Copy, Debug)]
pub struct BoundaryGrip {
    pub(crate) edge: usize,
    anchor: ConstructionPoint,
    // Preserve the resolved point through Ctrl toggles. Only the viewport
    // projection needs a display-space position and the original normal.
    base: Option<PlaneAnchor>,
    line: SlidingLine,
    kind: BoundaryKind,
    #[cfg(not(target_arch = "wasm32"))]
    direction: [f64; 3],
    outward: Vec3,
}

impl BoundaryGrip {
    // Rebase only the distance measurement. The actual boundary lines and
    // constrained motion direction remain tied to the original picked edge.
    pub(crate) fn rebase(&mut self, base: PlaneAnchor) {
        self.base = Some(base);
    }

    pub(crate) fn measurement_base(self) -> Option<PlaneAnchor> {
        self.base
    }

    fn slide_origin(self) -> ConstructionPoint {
        self.base.map_or(self.anchor, |base| ConstructionPoint {
            position: base.display().position,
            ..self.anchor
        })
    }

    pub(crate) fn divider(self) -> bool {
        matches!(self.kind, BoundaryKind::Divider)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn world_delta(self, distance: f64) -> [f64; 3] {
        (glam::DVec3::from_array(self.direction).normalize() * distance).to_array()
    }

    pub(crate) fn distance(self, point: Vec3) -> f32 {
        (point - Vec3::from(self.slide_origin().position)).dot(self.outward)
    }

    fn preview(self, painter:&egui::Painter, frame:Frame, rect:Rect, target:Option<ConstructionPoint>, marker: Color32) {
        let distance = target.map_or(0.0, |p| self.distance(p.position.into()));
        let front = self.line.moved(distance);
        let stroke = Stroke::new(1.8_f32, marker);
        draw_path(painter,frame,rect,front,false,stroke);
        if let BoundaryKind::Opening(second) = self.kind {
            let back = second.moved(distance);
            for edge in [back, [front[0], back[0]], [front[1], back[1]]] {
                draw_path(painter,frame,rect,edge,false,stroke);
            }
        }
    }
}

#[derive(Clone, Copy)]
pub struct PullPreview<'a> {
    pub object: &'a str,
    pub start: ConstructionPoint,
    pub region: Option<u16>,
    #[cfg(not(target_arch = "wasm32"))]
    pub stop: Option<formo_api::PullStop>,
    #[cfg(not(target_arch = "wasm32"))]
    pub levels: &'a [formo_api::PullLevel],
}

#[derive(Clone, Copy)]
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub enum LineDivision<'a> {
    Automatic(&'a String),
    Explicit(&'a String),
}

#[derive(Clone, Copy)]
pub enum ViewportTool<'a> {
    #[cfg(not(target_arch = "wasm32"))]
    GeoPath,
    Select,
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Walkthrough,
    Orbit,
    Pan,
    Zoom,
    ZoomWindow,
    Paint,
    #[cfg(not(target_arch = "wasm32"))]
    PaintEdges,
    FollowMe,
    Rectangle(Option<PlaneAnchor>),
    Line {
        // Pending segments of an interior stroke. Ordinary lines have
        // already been committed and are drawn by the document.
        outline: &'a [ConstructionPoint],
        divide: Option<LineDivision<'a>>,
        start: Option<ConstructionPoint>,
        close: Option<[f32; 3]>,
    },
    Circle(Option<ConstructionPoint>),
    GuideCircle(Option<ConstructionPoint>),
    Polygon {
        center: Option<ConstructionPoint>,
        sides: usize,
    },
    Arc {
        start: Option<ConstructionPoint>,
        through: Option<[f32; 3]>,
        segments: usize,
    },
    Sketch {
        mode: SketchMode,
        start: Option<ConstructionPoint>,
        second: Option<[f32; 3]>,
        segments: usize,
    },
    Freehand,
    Tape {
        start: Option<[f32; 3]>,
        end: Option<[f32; 3]>,
    },
    TapeGuide {
        // Used to establish the native tape plane through the grab point.
        #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
        start: [f32; 3],
        source: [[f32; 3]; 2],
    },
    GuidePoint,
    North(Option<Vec3>),
    Paste([f32; 3]),
    ReferenceImage(Option<ConstructionPoint>),
    #[cfg(not(target_arch = "wasm32"))]
    TerrainHeight,
    #[cfg(not(target_arch = "wasm32"))]
    TerrainSurface,
    #[cfg(not(target_arch = "wasm32"))]
    TerrainGrid([f32; 3]),
    #[cfg(not(target_arch = "wasm32"))]
    TerrainLift([f32; 3]),
    Section {
        axis: Option<[f32; 3]>,
    },
    SectionBox(SectionBoxFrame, Option<BoxDrag>),
    Dimension {
        a: Option<[f32; 3]>,
        b: Option<[f32; 3]>,
        #[cfg(not(target_arch = "wasm32"))]
        pull: Option<formo_core::model::display::DimensionPull>,
        #[cfg(not(target_arch = "wasm32"))]
        fixed_start: Option<[f64; 3]>,
        #[cfg(not(target_arch = "wasm32"))]
        preview: Option<formo_core::model::display::DimensionPlacement>,
    },
    TextLabel {
        anchor: Option<[f64; 3]>,
    },
    Move(Option<ConstructionPoint>),
    MoveBoundary(&'a BoundaryGrip),
    MoveLinked(Option<&'a LinkedGrip>),
    Rotate {
        center: Option<PlaneAnchor>,
        arm: Option<[f64; 3]>,
    },
    Scale {
        grip: Option<ScaleGrip>,
        about_center: bool,
        uniform: bool,
    },
    PreciseScale {
        pick: Option<ScalePivotPick>,
        pivot: Option<[f32; 3]>,
    },
    Flip(Option<ModelAxis>),
    TexturePosition(TexturePreview<'a>),
    Solid {
        first: Option<[f32; 3]>,
        cutter: bool,
    },
    Offset {
        reference: Option<OffsetReference>,
    },
    Bevel {
        vertices: bool,
        targets: &'a [BevelTarget],
        preview: &'a [Vec<[f32; 3]>],
        curves: &'a [Vec<[f32; 3]>],
    },
    Erase(&'a [SitePath]),
    Extrude {
        face: Option<PullPreview<'a>>,
    },
}

#[derive(Clone, Copy)]
pub enum ViewportCursor {
    Tool,
    #[cfg(not(target_arch = "wasm32"))]
    TurnGrip,
    Orbit,
    Pan,
    Orientation,
}

#[derive(Clone)]
pub(crate) struct PhotoBackdrop {
    pub texture: egui::TextureHandle,
    pub image: Arc<egui::ColorImage>,
    pub aspect: f32,
    pub front: bool,
    pub opacity: f32,
    pub show_model: bool,
}

impl PhotoBackdrop {
    fn rect(&self, canvas: Rect) -> Rect {
        let width = canvas.width().min(canvas.height() * self.aspect);
        Rect::from_center_size(canvas.center(), Vec2::new(width, width / self.aspect))
    }

    fn paint(&self, painter: &egui::Painter, rect: Rect) {
        self.paint_image(painter, rect, self.texture.id());
    }

    fn paint_image(&self, painter: &egui::Painter, rect: Rect, id: egui::TextureId) {
        let alpha = if self.front { self.opacity } else { 1.0 };
        painter.image(
            id,
            rect,
            Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)),
            Color32::from_white_alpha((255.0 * alpha.clamp(0.0, 1.0)).round() as u8),
        );
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TransformPreview {
    pub(crate) ids: Arc<[String]>,
    pub(crate) matrix: Mat4,
    pub(crate) copy: bool,
}

impl TransformPreview {
    pub(crate) fn set(current: &mut Option<Self>, ids: &[String], matrix: Mat4, copy: bool) {
        if ids.is_empty() || !matrix.is_finite() {
            *current = None;
            return;
        }
        if let Some(preview) = current.as_mut().filter(|p| p.ids.as_ref() == ids) {
            preview.matrix = matrix;
            preview.copy = copy;
        } else {
            *current = Some(Self {
                ids: ids.into(),
                matrix,
                copy,
            });
        }
    }

    pub(crate) fn rotation(center: PlaneAnchor, degrees: f64) -> Mat4 {
        let pivot = glam::DVec3::from(center.position);
        let axis = glam::DVec3::from(center.normal).normalize_or_zero();
        if axis == glam::DVec3::ZERO {
            return Mat4::IDENTITY;
        }
        // Reduce the typed angle in f64 before making a viewport matrix.
        // Casting complete revolutions to f32 can lose the remaining angle.
        let turns = degrees % 360.;
        let angle = (turns - (turns / 360.).round() * 360.).to_radians();
        (glam::DMat4::from_translation(pivot)
            * glam::DMat4::from_axis_angle(axis, angle)
            * glam::DMat4::from_translation(-pivot)).as_mat4()
    }
}

impl ConstructionPoint {
    pub(crate) fn rotation_angle(self, arm: [f32; 3], target: [f32; 3]) -> f32 {
        let pivot = Vec3::from(self.position);
        let a = Vec3::from(arm) - pivot;
        let b = Vec3::from(target) - pivot;
        Vec3::from(self.normal)
            .normalize_or_zero()
            .dot(a.cross(b))
            .atan2(a.dot(b))
    }
}

impl ScaleGrip {
    pub(crate) fn matrix(self, about_center: bool, factors: [f32; 3]) -> Mat4 {
        let pivot = Vec3::from(self.anchor(about_center));
        let basis = Mat3::from_cols_array_2d(&self.axes);
        let linear = basis * Mat3::from_diagonal(Vec3::from(factors)) * basis.transpose();
        Mat4::from_translation(pivot) * Mat4::from_mat3(linear) * Mat4::from_translation(-pivot)
    }
}

#[path = "viewport_cube_labels.rs"]
mod cube_labels;
#[path = "viewport_dial.rs"]
mod dial;
impl Viewport {
    pub(crate) fn rotated_rectangle_direction(
        &self,
        start: ConstructionPoint,
        second: Option<[f32; 3]>,
        degrees: f64,
    ) -> Option<glam::DVec3> {
        dial::rotated_rectangle_direction(start, second, degrees, self.geometry.drawing_frame)
    }
}
#[path = "viewport_rotation.rs"]
mod rotation;
pub use rotation::PlaneAnchor;
#[path = "viewport_plane.rs"]
mod plane;
pub(crate) use plane::RectangleLock;
#[path = "viewport_north.rs"]
mod north;
#[cfg(not(target_arch = "wasm32"))]
#[path = "viewport_geopath.rs"]
mod geopath;
#[cfg(not(target_arch = "wasm32"))]
#[path = "viewport_terrain.rs"]
mod terrain;
#[cfg(not(target_arch = "wasm32"))]
#[path = "viewport_arc.rs"]
mod arc;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use arc::{ArcStart, Corner as ArcCornerPick};
#[path = "viewport_feedback.rs"]
mod feedback;
pub(crate) use dial::width_baseline;
pub(crate) use feedback::set_typed_value;

pub(crate) type ImagePreview = Arc<std::collections::BTreeMap<usize, [[f32; 3]; 4]>>;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct ReferenceMotion {
    pub materials: Vec<String>,
    pub start: Option<PlaneAnchor>,
    pub target: Option<PlaneAnchor>,
    pub turn: Option<(PlaneAnchor, f64)>,
}

#[derive(Clone, Copy)]
struct NavigationDrag {
    pivot: Vec3,
    last: Pos2,
}

pub struct Viewport {
    cube_labels: cube_labels::Labels,
    slot: usize,
    geometry: Arc<Geometry>,
    camera: Camera,
    pub(crate) locked: bool,
    pane_watermarks: Option<Arc<WatermarkSet>>,
    #[cfg(any(debug_assertions, feature = "qa-benchmark"))]
    pub(crate) paint_count: Option<Arc<std::sync::atomic::AtomicUsize>>,
    photo: Option<PhotoBackdrop>,
    chinese: bool,
    pub(crate) axis_lock: Option<ModelAxis>,
    pub(crate) line_inference: Option<LineInference>,
    pub(crate) line_locks: LineLocks,
    line_reference: Option<glam::DVec3>,
    #[cfg(not(target_arch = "wasm32"))]
    line_points: line::References,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) plugin_input: bool,
    #[cfg(not(target_arch = "wasm32"))]
    recording: snapshot::Recorder,
    pub(crate) plane_hint: Option<[f64; 3]>,
    pub(crate) rectangle_lock: RectangleLock,
    pub(crate) rotated_baseline: Option<f64>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) arc_start: Option<ArcStart>,
    drag_origin: Option<Pos2>,
    #[cfg(not(target_arch = "wasm32"))]
    turn_owner: Option<String>,
    move_drag_base: Option<PlaneAnchor>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) reference_motion: Option<ReferenceMotion>,
    pub(crate) image_preview: Option<ImagePreview>,
    navigation_drag: Option<NavigationDrag>,
    cube_press: bool,
    last_middle_click: Option<(f64, Pos2)>,
    wheel_focus: Option<Vec3>,
    eraser: EraseStroke,
    freehand: FreehandStroke,
    box_start: Option<Pos2>,
    pub(crate) selected_dimensions: Vec<usize>,
    pub(crate) selected_leaders: Vec<usize>,
    scale_drag: Option<(ScaleGrip, Pos2)>,
    ignore_model_release: bool,
    #[cfg(not(target_arch = "wasm32"))]
    line_ctrl_down: bool,
    scale_cage_cache: Option<(Vec<String>, bool, Option<(Bounds, Mat3)>)>,
    last_rect: Rect,
    pub(crate) display: DisplayOptions,
    pub(crate) selection_outline: SelectionOutline,
    length_format: LengthFormat,
    capture: Option<CaptureTarget>,
}

impl Viewport {
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn guide_row(&self, id: &str) -> Option<(usize, [f32; 3], bool, Option<f32>)> {
        let index = id.strip_prefix("guide:")?.parse().ok()?;
        let guide = self.geometry.guides.iter().find(|g| g.id.as_deref() == Some(id))?;
        Some((index, guide.position, guide.direction.is_some(), guide.radius))
    }

    pub(crate) fn modeling_aids(&self) -> ModelingAids {
        self.geometry.modeling_aids
    }

    pub(crate) fn draw_locked_focus(&self, painter: &egui::Painter, focused: &str) {
        let rect = self.last_rect;
        let frame = self.camera.frame(rect, self.geometry.bounds);
        let painter = painter.with_clip_rect(rect);
        let stroke = Stroke::new(1.4_f32, aid_color(self.geometry.modeling_aids.locked));
        for edge in self.geometry.line_segments.iter().filter(|edge| edge.locked_owner.as_deref() == Some(focused)) {
            draw_path(&painter, frame, rect, edge.points.map(Vec3::from_array), false, stroke);
        }
    }

    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        #[cfg(test)]
        if cc.wgpu_render_state.is_none() {
            return Self::empty(1);
        }
        let render = cc
            .wgpu_render_state
            .as_ref()
            .expect("FORMO requires the wgpu renderer");
        let adapter = render.adapter.get_info();
        let allow_equal_strokes = edges::equal_strokes_allowed(&adapter);
        render
            .renderer
            .write()
            .callback_resources
            .insert(ViewportGpus {
                format: render.target_format,
                allow_equal_strokes,
                panes: std::array::from_fn(|_| None),
                shared_faces: shared_faces::DeviceFaces::default(),
            });
        let mut viewport = Self::empty(1);
        viewport.capture = Some(CaptureTarget::for_window(
            render.device.clone(), render.queue.clone(), &adapter,
        ));
        #[cfg(target_arch = "wasm32")]
        {
            viewport.sync_connecting_gpu(render, true);
            // Start command processing before the loading frame reaches the canvas.
            render.queue.submit([]);
        }
        viewport
    }

    pub(crate) fn retain_gpu_panes(render: &egui_wgpu::RenderState, retained: [bool; 4]) {
        if let Some(views) = render
            .renderer
            .write()
            .callback_resources
            .get_mut::<ViewportGpus>()
        {
            views.retain_panes(retained);
        }
    }

    // Start the active pane's pipeline creation while the initial document is in flight.
    pub(crate) fn sync_connecting_gpu(&self, render: &egui_wgpu::RenderState, pending: bool) {
        let mut renderer = render.renderer.write();
        let views: &mut ViewportGpus = renderer
            .callback_resources
            .get_mut()
            .expect("FORMO viewport resources");
        if pending {
            views.pane(self.slot, &render.device);
        } else {
            // A failed connection returns to the empty workspace until the user retries.
            views.panes[self.slot] = None;
        }
    }

    pub(crate) fn empty(slot: usize) -> Self {
        Self::empty_in(slot, Rect::from_min_size(Pos2::ZERO, Vec2::splat(1.0)))
    }

    pub(crate) fn empty_in(slot: usize, last_rect: Rect) -> Self {
        Self {
            slot,
            cube_labels: cube_labels::Labels::default(),
            geometry: Arc::new(Geometry::default()),
            camera: Camera::default(),
            locked: false,
            pane_watermarks: None,
            #[cfg(any(debug_assertions, feature = "qa-benchmark"))]
            paint_count: None,
            photo: None,
            chinese: false,
            axis_lock: None,
            line_inference: None,
            line_locks: LineLocks::default(),
            line_reference: None,
            #[cfg(not(target_arch = "wasm32"))]
            line_points: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            plugin_input: false,
            #[cfg(not(target_arch = "wasm32"))]
            recording: snapshot::Recorder::default(),
            plane_hint: None,
            rectangle_lock: RectangleLock::Free,
            rotated_baseline: None,
            #[cfg(not(target_arch = "wasm32"))]
            arc_start: None,
            drag_origin: None,
            #[cfg(not(target_arch = "wasm32"))]
            turn_owner: None,
            move_drag_base: None,
            #[cfg(not(target_arch = "wasm32"))]
            reference_motion: None,
            image_preview: None,
            navigation_drag: None,
            cube_press: false,
            last_middle_click: None,
            wheel_focus: None,
            eraser: EraseStroke::default(),
            freehand: FreehandStroke::default(),
            box_start: None,
            selected_dimensions: Vec::new(),
            selected_leaders: Vec::new(),
            scale_drag: None,
            ignore_model_release: false,
            #[cfg(not(target_arch = "wasm32"))]
            line_ctrl_down: false,
            scale_cage_cache: None,
            last_rect,
            display: DisplayOptions::default(),
            selection_outline: SelectionOutline::default(),
            length_format: LengthFormat::default(),
            capture: None,
        }
    }

    pub(crate) fn slot(&self) -> usize {
        self.slot
    }

    #[cfg(any(debug_assertions, feature = "qa-benchmark"))]
    pub(crate) fn benchmark_size(&self, pixels_per_point: f32) -> [u32; 2] {
        [
            (self.last_rect.width() * pixels_per_point).round() as u32,
            (self.last_rect.height() * pixels_per_point).round() as u32,
        ]
    }

    pub(crate) fn shows_model(&self) -> bool {
        self.photo.as_ref().is_none_or(|photo| photo.show_model)
    }

    pub(crate) fn standard_view(&self) -> Option<CubeFace> {
        if !self.camera.orthographic {
            return None;
        }
        let direction = self.camera.axes().0;
        self.camera.standard.or_else(|| {
            CubeFace::ALL
                .into_iter()
                .find(|face| (direction - face.properties().0).length_squared() < 1e-5)
        })
    }

    pub(crate) fn rendered_style(&self) -> Option<AppearanceRender> {
        self.display.appearance
    }

    pub(crate) fn face_mode(&self) -> FaceMode {
        self.display
            .appearance
            .map_or(FaceMode::Textures, |appearance| appearance.face_mode)
    }

    pub(crate) fn set_pane_appearance(
        &mut self,
        appearance: Option<&crate::app::appearance::PaneAppearance>,
    ) {
        self.display = DisplayOptions::default()
            .with_appearance(appearance.map_or(self.geometry.appearance, |state| state.render));
        let next = appearance.map(|state| WatermarkSet {
            marks: state.watermarks.watermarks.clone(),
            background: state
                .watermarks
                .watermark_background
                .or(state.render.map(|style| style.background))
                .unwrap_or_default(),
        });
        if self.pane_watermarks.as_deref() != next.as_ref() {
            self.pane_watermarks = next.map(Arc::new);
        }
    }

    fn watermarks(&self) -> &Arc<WatermarkSet> {
        self.pane_watermarks
            .as_ref()
            .unwrap_or(&self.geometry.watermarks)
    }

    pub(crate) fn sync_geometry(&mut self, viewport: &Self) {
        if !Arc::ptr_eq(&self.geometry, &viewport.geometry) {
            self.geometry = Arc::clone(&viewport.geometry);
            self.line_reference = None;
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.line_points = Default::default();
            }
            self.scale_cage_cache = None;
            self.wheel_focus = None;
            self.eraser = EraseStroke::default();
            self.box_start = None;
            self.scale_drag = None;
        }
        self.chinese = viewport.chinese;
        self.length_format = viewport.length_format.clone();
    }

    pub(crate) fn exchange_capture(&mut self, other: &mut Self) {
        std::mem::swap(&mut self.capture, &mut other.capture);
    }

    #[cfg(any(test, not(target_arch = "wasm32")))]
    pub fn set_scene(&mut self, scene: RenderScene) {
        self.set_scene_update(scene, None, false);
    }

    pub(crate) fn set_scene_update(
        &mut self,
        mut scene: RenderScene,
        spans: Option<&[crate::api::GroupSplice]>,
        keep_frame: bool,
    ) {
        #[cfg(not(target_arch = "wasm32"))]
        { self.turn_owner = None; }
        if self.geometry.appearance != scene.appearance {
            self.display = if scene.appearance.is_none() {
                DisplayOptions::default()
            } else {
                self.display.with_appearance(scene.appearance)
            };
        }
        let placement_spans = std::mem::take(&mut scene.placement_sources.spans);
        let spans = spans.or_else(|| {
            scene
                .placement_sources
                .draw_epoch
                .is_some()
                .then_some(placement_spans.as_slice())
        });
        let mut geometry =
            Geometry::with_cache(scene, spans.map(|spans| (self.geometry.as_ref(), spans)));
        if geometry.watermarks == self.geometry.watermarks {
            geometry.watermarks = Arc::clone(&self.geometry.watermarks);
        }
        self.replace_geometry(geometry, keep_frame);
    }

    pub(crate) fn pin_current_frame(&mut self) -> bool {
        if !self.last_rect.is_positive() || !self.last_rect.is_finite() {
            return false;
        }
        // Automatic framing depends on both this pane and the old bounds.
        self.camera.pin_framing(self.last_rect, self.geometry.bounds);
        true
    }

    fn replace_geometry(&mut self, geometry: Geometry, keep_frame: bool) {
        let was_empty = self.geometry.faces.is_empty() && self.geometry.edges.is_empty();
        let keep_frame = keep_frame && self.pin_current_frame();
        self.geometry = Arc::new(geometry);
        self.line_reference = None;
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.line_points = Default::default();
        }
        self.clear_capture_scene();
        self.scale_cage_cache = None;
        self.wheel_focus = None;
        self.eraser = EraseStroke::default();
        self.box_start = None;
        self.scale_drag = None;
        if was_empty && !keep_frame {
            self.fit();
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn selected_wire(&self, selection: &[String]) -> bool {
        self.editable_source(selection)
            .and_then(|slot| self.geometry.pick_sources.get(slot))
            .is_some_and(|source| source.wire_candidate())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn is_open_path(&self, id: &String, n: usize) -> bool {
        self.editable_source(std::slice::from_ref(id))
            .and_then(|slot| self.geometry.pick_sources.get(slot))
            .is_some_and(|source| source.is_open_path(n))
    }

    pub(crate) fn scale_source(&self, selection:&[String])->Option<usize>{
        #[cfg(not(target_arch="wasm32"))]
        if let [id] = selection
            && let Some(b) = self.geometry.scale_boxes.get(id).filter(|b| b.scale_grips)
        {
            return Some(b.slot);
        }
        self.editable_source(selection)
    }

    pub(crate) fn editable_source(&self, selection: &[String]) -> Option<usize> {
        #[cfg(not(target_arch = "wasm32"))]
        if let [id] = selection {
            return self.geometry.editable_sources.get(id).copied();
        }
        #[cfg(target_arch = "wasm32")]
        let _ = selection;
        None
    }

    pub(super) fn has_model_press(&self) -> bool {
        self.drag_origin.is_some() || self.scale_drag.is_some()
    }

    /// A temporary tool has consumed a press before egui reports its click.
    pub(super) fn consume_model_press(&mut self) {
        self.ignore_model_release = true;
        self.cancel_navigation();
    }

    pub(super) fn cancel_selection_box(&mut self) -> bool {
        // Escape can precede the frame where egui recognizes a box drag.
        if self.drag_origin.is_none() || self.cube_press || self.navigation_drag.is_some() {
            return false;
        }
        self.consume_model_press();
        true
    }

    pub(super) fn cancel_model_press(&mut self) {
        self.ignore_model_release |= self.has_model_press();
        self.eraser = EraseStroke::default();
        self.cancel_navigation();
    }

    pub(super) fn cancel_navigation(&mut self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if std::mem::take(&mut self.line_ctrl_down) {
            self.ignore_model_release = true;
        }
        self.scale_drag = None;
        self.box_start = None;
        self.navigation_drag = None;
        self.move_drag_base = None;
        self.drag_origin.take().is_some()
    }

    pub(crate) fn cancel_freehand(&mut self) -> bool {
        let active = self.freehand.plane.is_some();
        self.freehand = FreehandStroke::default();
        active
    }

    pub(crate) fn flip_center(&mut self,selection:&[String])->Option<[f32;3]>{
        Some(self.scale_cage(selection,true)?.0.center().to_array())
    }

    fn scale_cage(&mut self, selection: &[String], world_axes: bool) -> Option<(Bounds, Mat3)> {
        if let Some((ids, world, bounds)) = &self.scale_cage_cache
            && ids.as_slice() == selection && *world == world_axes
        {
            return *bounds;
        }
        // A drag from another selection must never land on this one.
        self.scale_drag = None;
        let bounds = if world_axes {
            self.geometry.selection_bounds(selection, Mat3::IDENTITY).map(|bounds| (bounds, Mat3::IDENTITY))
        } else {
            self.geometry.scale_bounds(selection)
        };
        self.scale_cage_cache = Some((selection.to_vec(), world_axes, bounds));
        bounds
    }

    pub fn fit(&mut self) {
        let bounds = self.geometry.bounds;
        self.camera.target = bounds.center();
        self.camera.zoom = 1.0;
        self.camera.home_distance = None;
        self.drag_origin = None;
        self.move_drag_base = None;
        self.navigation_drag = None;
        self.last_middle_click = None;
        self.wheel_focus = None;
    }

    pub(crate) fn follows_canvas(&self) -> bool {
        self.camera.home_distance.is_none()
    }

    pub(crate) fn toggle_view_lock(&mut self) {
        self.locked = !self.locked;
        if self.locked {
            self.camera.pin_framing(self.last_rect, self.geometry.bounds);
        }
        self.cancel_navigation();
    }

    /// The sample has an authored viewing direction and pivot, but can be
    /// opened on canvases of any shape. Real saved poses use apply_home as-is.
    pub(crate) fn fit_opening_view(&mut self) {
        let bounds = self.geometry.bounds;
        if !self.camera.target.cmpge(bounds.min).all() || !self.camera.target.cmple(bounds.max).all() {
            self.camera.target = bounds.center();
        }
        self.camera.home_distance = None;
        self.camera.zoom = 1.0;
    }

    pub fn set_view(&mut self, view: View) {
        match view {
            View::Perspective => {
                self.camera = Camera::default();
                self.fit();
                if let Some(home) = &self.geometry.camera_home {
                    self.camera.apply_home(home);
                }
            }
            View::Standard(side) => {
                let height = self.camera.height(self.last_rect, self.geometry.bounds);
                self.camera.look_at(side);
                self.camera
                    .keep_height(height);
                self.wheel_focus = None;
            }
        }
    }

    pub(crate) fn set_isometric(&mut self) {
        // Qt OrbitCamera.snap_iso picks the closest diagonal. A near-level
        // walkthrough camera stays above unless it looks up more than 10°.
        let rect = self.last_rect;
        let bounds = self.geometry.bounds;
        let eye = self.camera.axes().0;
        self.camera.pin_framing(rect, bounds);
        self.camera.standard = None;
        let yaw: f32 = if eye.x < 0.0 {
            if eye.y < 0.0 { 225.0 } else { 135.0 }
        } else if eye.y > 0.0 {
            45.0
        } else {
            -45.0
        };
        self.camera.yaw = yaw.to_radians();
        self.camera.pitch = if eye.z < -10.0_f32.to_radians().sin() {
            -std::f32::consts::FRAC_PI_6
        } else {
            std::f32::consts::FRAC_PI_6
        };
        self.wheel_focus = None;
        // A nearby walkthrough pivot can leave the model off screen.
        // Preserve the zoom if the pivot is in the model or its center is visible.
        let target = self.camera.target;
        if !(target.cmpge(bounds.min).all() && target.cmple(bounds.max).all())
            && !self.camera.frame(rect, bounds).screen(rect, bounds.center())
                .is_some_and(|p| rect.contains(p))
        {
            self.fit();
        }
    }

    pub(crate) fn cube_at(&self, point: Pos2) -> bool {
        let rect = self.last_rect;
        OrientationCube::in_rect(rect).is_some_and(|cube| {
            let frame = self.camera.frame(rect, self.geometry.bounds);
            cube.hit(self.camera.cube_frame(frame), point).is_some()
        })
    }

    pub(crate) fn two_point(&self) -> bool {
        self.camera.level_view()
    }

    pub(crate) fn switch_projection(
        &mut self,
        mode: formo_api::viewport::Projection,
        selection: Option<Bounds>,
    ) {
        use formo_api::viewport::Projection;
        let rect = self.last_rect;
        let bounds = self.geometry.bounds;
        let anchor = selection.and_then(|s| {
            let pivot = s.center();
            let pixel = self.camera.frame(rect, bounds).screen(rect, pivot)?;
            rect.contains(pixel).then_some((pivot, pixel))
        });
        match mode {
            Projection::TwoPoint => self.set_two_point(),
            Projection::Orthographic => self.set_projection(false),
            Projection::Perspective => self.set_projection(true),
        }
        let Some((pivot, pixel)) = anchor else { return };
        // Keep axial depth along the orbit camera, even with a shifted
        // two-point lens. Repeated switches must not walk towards the pivot.
        let frame = self.camera.frame(rect, bounds);
        let ray = frame.ray(rect, pixel);
        let axis = self.camera.axes().0;
        if ray.direction.dot(axis) >= -0.05 {
            return;
        }
        if let Some(hit) = ray.plane(pivot, axis) {
            let target = self.camera.target;
            self.camera.target += pivot - hit;
            let pixel_after = self.camera.frame(rect, bounds).screen(rect, pivot);
            if pixel_after.is_none_or(|p| p.distance(pixel) >= 0.5) {
                self.camera.target = target;
            }
        }
    }

    pub(crate) fn set_two_point(&mut self) {
        self.set_projection(true);
        // A vertical view has no horizon. Start from a modest downward or
        // upward angle instead of silently falling back to ordinary perspective.
        let camera = &mut self.camera;
        camera.standard = None;
        camera.roll = 0.;
        if camera.pitch.cos() < 0.2 {
            camera.pitch = 0.35_f32.copysign(camera.pitch);
        }
        camera.lens.two_point = true;
    }

    pub(crate) fn set_projection(&mut self, perspective: bool) {
        let bounds = self.geometry.bounds;
        let height = self.camera.height(self.last_rect, bounds);
        self.camera.orthographic = !perspective;
        self.camera.lens.two_point = false;
        self.camera.keep_height(height);
        self.wheel_focus = None;
    }

    pub(crate) fn perspective(&self) -> bool {
        self.camera.is_perspective()
    }

    pub(crate) fn set_lens_degrees(&mut self, degrees: f32) -> bool {
        let fov = degrees.to_radians();
        if self.locked || !self.perspective() || !(1.0..=120.0).contains(&degrees)
            || self.camera.fov == fov
        {
            return false;
        }
        // Freeze automatic framing at its current distance. Reapplying an
        // entire pose would also reset the exact axes of a standard view.
        if self.camera.home_distance.is_none() {
            let distance = self.camera.distance(self.camera_aspect(), self.geometry.bounds);
            self.camera.home_distance = Some(distance);
            self.camera.zoom = 1.;
        }
        self.camera.fov = fov;
        self.wheel_focus = None;
        true
    }

    pub(crate) fn camera_aspect(&self) -> f32 {
        self.last_rect.aspect_ratio().max(0.001)
    }

    pub(crate) fn camera_viewport_size(&self) -> [f32; 2] {
        [self.last_rect.width(), self.last_rect.height()].map(|value| value.clamp(64.0, 8192.0))
    }

    pub(crate) fn clipping_distances(&self) -> (f32, f32) {
        let bounds = self.geometry.bounds;
        self.camera
            .clipping(self.camera.distance(self.camera_aspect(), bounds), bounds)
    }

    pub(crate) fn has_rect(&self) -> bool {
        self.last_rect.width() > 1.0 && self.last_rect.height() > 1.0
    }

    pub(crate) fn edge_curve_selection(&self, id: &str) -> Option<Vec<String>> {
        if self.geometry.groups.contains(id) || self.geometry.face_outlines.contains_key(id) {
            return None;
        }
        let edges = &self.geometry.line_segments;
        let curve = edges.iter().find(|edge| edge.id.as_deref() == Some(id))?.curve.as_ref()?;
        Some(
            edges
                .iter()
                .filter(|edge| edge.curve.as_ref() == Some(curve))
                .filter_map(|edge| edge.id.clone())
                .collect(),
        )
    }

    #[cfg(windows)]
    pub(crate) fn navigate_ndof(&mut self, rect: Rect, motion: [f32; 6], seconds: f32) -> bool {
        let [right, up, zoom, spin, tilt, roll] = motion;
        if self.locked
            || rect.width() <= 1.0
            || rect.height() <= 1.0
            || seconds <= 0.0
            || motion == [0.0; 6]
        {
            return false;
        }
        let camera = &mut self.camera;
        let bounds = self.geometry.bounds;
        camera.pin_framing(rect, bounds);
        let frame = camera.frame(rect, bounds);
        let pivot = camera.target;
        let height = rect.height();
        if right != 0.0 || up != 0.0 {
            camera.pan(
                rect,
                bounds,
                frame,
                Vec2::new(right, -up) * (height * seconds),
                pivot,
            );
        }
        if zoom != 0.0 {
            camera.zoom_about(rect, bounds, 0.9_f32.powf(-zoom * 8.0 * seconds), None);
        }
        if spin != 0.0 || tilt != 0.0 {
            let frame = camera.frame(rect, bounds);
            camera.orbit(
                rect,
                bounds,
                frame,
                Vec2::new(spin, tilt) * (2.0 * seconds * height / std::f32::consts::PI),
                camera.target,
            );
        }
        if roll != 0.0 && !camera.level_view() {
            let height = camera.height(rect, bounds);
            let half = std::f32::consts::PI;
            camera.roll = (camera.roll + 2.0 * roll * seconds + half).rem_euclid(2.0 * half) - half;
            camera.keep_height(height);
        }
        self.wheel_focus = None;
        true
    }

    pub(crate) fn camera_pose(&self) -> HomeCamera {
        let bounds = self.geometry.bounds;
        // Preserve the exact eye distance used by the frame. Converting it
        // to a height and back can shift an antialiased edge after reopening.
        let distance = if self.camera.is_perspective() || self.camera.home_distance.is_some() {
            self.camera.distance(self.camera_aspect(), bounds)
        } else {
            self.camera.height(self.last_rect, bounds) / (2.0 * (self.camera.fov * 0.5).tan())
        };
        HomeCamera {
            target: self.camera.target.to_array(),
            distance,
            yaw: self.camera.yaw,
            pitch: self.camera.pitch,
            fov_deg: self.camera.fov.to_degrees(),
            perspective: self.perspective(),
            roll_deg: self.camera.roll.to_degrees(),
            frame_aspect: self.camera.frame_aspect,
            lens: self.camera.lens,
        }
    }

    #[cfg(all(not(target_arch = "wasm32"), feature = "qa-benchmark", feature = "standalone"))]
    pub(crate) fn replay_cube_center(&self) -> Option<Pos2> {
        OrientationCube::in_rect(self.last_rect).map(|cube| cube.center)
    }

    #[cfg(all(not(target_arch = "wasm32"), feature = "qa-benchmark", feature = "standalone"))]
    pub(crate) fn replay_position(&self, position: [f32; 3]) -> Option<egui::Pos2> {
        let rect = self.last_rect;
        if rect.width() < 160. || rect.height() < 160. {
            return None;
        }
        let frame = self.camera.frame(rect, self.geometry.bounds);
        frame
            .screen(rect, Vec3::from_array(position))
            .filter(|point| rect.shrink(10.).contains(*point))
    }

    pub(crate) fn apply_pose(&mut self, pose: &HomeCamera) {
        self.camera.apply_home(pose);
        self.wheel_focus = None;
    }

    pub(crate) fn composition_guide(&self) -> (Option<crate::app::composition_guides::CompositionGuide>, u8) {
        (self.camera.lens.composition_guide, self.camera.lens.composition_turn)
    }

    pub(crate) fn set_composition_guide(
        &mut self,
        guide: Option<crate::app::composition_guides::CompositionGuide>,
        turn: u8,
    ) -> bool {
        let lens = &mut self.camera.lens;
        let changed = lens.composition_guide != guide || lens.composition_turn != turn;
        lens.composition_guide = guide;
        lens.composition_turn = turn;
        changed
    }

    #[cfg(windows)]
    pub(crate) fn set_photo_backdrop(&mut self, photo: Option<PhotoBackdrop>) {
        self.photo = photo.filter(|photo| photo.aspect.is_finite() && photo.aspect > 0.0);
    }

    #[cfg(windows)]
    pub(crate) fn paint_matched_model(&self, ui: &egui::Ui, rect: Rect, pose: &HomeCamera) {
        let mut camera = Camera::default();
        camera.apply_home(pose);
        let frame = camera.frame(rect, self.geometry.bounds);
        let display = DisplayOptions {
            grid: false,
            axes: false,
            ..self.display
        };
        ui.painter()
            .with_clip_rect(rect)
            .add(egui_wgpu::Callback::new_paint_callback(
                rect,
                Paint {
                    slot: self.slot,
                    #[cfg(any(debug_assertions, feature = "qa-benchmark"))]
                    paint_count: None,
                    geometry: Arc::clone(&self.geometry),
                    preview: None,
                    part: None,
                    image_preview: self.geometry.facing_preview(frame, None),
                    uniform: Uniform::view(frame, display, 0.0, true),
                    rect,
                    display,
                    contour_groups: Vec::new(),
                    watermarks: None,
                },
            ));
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn align_face(&mut self, id: &str, face: usize) -> bool {
        let scene = &self.geometry;
        if self.locked || !self.shows_model() || !self.has_rect() {
            return false;
        }
        let Some((target, [x, y, z])) = scene.editable_sources.get(id)
            .and_then(|&source| scene.pick_sources.get(source))
            .and_then(|source| source.face_view(face))
        else {
            return false;
        };
        // A section may remove the entire face. Use surviving triangles
        // only to check visibility, then frame the original outer loop.
        let target = Vec3::from_array(target.map(|v| v as f32));
        if !target.is_finite() || !scene.triangles.iter().any(|tri| {
            tri.object.as_deref() == Some(id) && tri.source_face.map(usize::from) == Some(face)
        }) {
            return false;
        }
        let distance = self.camera_pose().distance;
        if !distance.is_finite() || distance <= 0. {
            return false;
        }
        let camera = &mut self.camera;
        camera.target = target;
        camera.home_distance = Some(distance);
        camera.zoom = 1.;
        camera.standard = None;
        camera.lens.two_point = false;
        let horizontal = x.hypot(y);
        if horizontal > 1e-9 {
            camera.yaw = y.atan2(x) as f32;
        }
        camera.pitch = z.atan2(horizontal) as f32;
        self.wheel_focus = None;
        true
    }

    pub(crate) fn align_section(&mut self, point: [f32; 3], normal: [f32; 3]) {
        let mut pose = self.camera_pose();
        pose.target = point;
        pose.perspective = false;
        pose.roll_deg = 0.0;
        pose.frame_aspect = None;
        pose.lens = CameraLens::default();
        pose.pitch = normal[2].clamp(-1.0, 1.0).asin();
        if normal[0].hypot(normal[1]) > 1e-6 {
            pose.yaw = normal[1].atan2(normal[0]);
        }
        self.apply_pose(&pose);
    }

    pub(crate) fn draw_join_marks(
        &self,
        painter: &egui::Painter,
        marks: &[crate::app::join_segments::Mark],
    ) {
        let rect = self.last_rect;
        let frame = self.camera.frame(rect, self.geometry.bounds);
        let painter = painter.with_clip_rect(rect);
        for mark in marks {
            if let Some(pixel) = frame.screen(rect, Vec3::from_array(mark.position))
                && rect.contains(pixel)
            {
                let color = mark.reason.color();
                painter.circle(pixel, 5.0, color, Stroke::new(1.0_f32, color.gamma_multiply(0.65)));
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn draw_terrain_overlay(
        &self,
        painter: &egui::Painter,
        points: &[Option<[f32; 3]>],
        marker: Option<[f32; 3]>,
        ends: Option<(&str, &str)>,
    ) {
        let rect = self.last_rect;
        let frame = self.camera.frame(rect, self.geometry.bounds);
        let painter = painter.with_clip_rect(rect);
        let colors = crate::chrome::context_colors(painter.ctx());
        let color = colors.marker;
        let stroke = Stroke::new(2.0_f32, color);
        for pair in points.windows(2) {
            if let [Some(a), Some(b)] = pair {
                draw_path(
                    &painter,
                    frame,
                    rect,
                    [Vec3::from_array(*a), Vec3::from_array(*b)],
                    false,
                    stroke,
                );
            }
        }
        if let Some((start, end)) = ends {
            for (point, label) in [(points.first(), start), (points.last(), end)] {
                if let Some(Some(point)) = point
                    && let Some(pixel) = frame.screen(rect, Vec3::from_array(*point))
                {
                    painter.circle_filled(pixel, 4.0, color);
                    draw_note_with_colors(&painter, pixel - Vec2::new(0.0, 16.0), label, colors.ink, colors.panel);
                }
            }
        }
        if let Some(point) = marker
            && let Some(pixel) = frame.screen(rect, Vec3::from_array(point))
        {
            painter.circle_filled(pixel, 5.0, color);
            painter.circle_stroke(pixel, 5.0, Stroke::new(1.0_f32, colors.paper));
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn loose_images(&self) -> impl Iterator<Item = &formo_core::model::textures::Reference> {
        self.geometry.reference_images.iter().filter_map(|im| im.source.as_ref())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn contains_picture(&self, id: &str) -> bool {
        self.geometry.reference_images.iter().any(|im| im.owner.as_deref() == Some(id))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn reference_at(&self, pointer: Pos2) -> Option<formo_core::model::textures::Reference> {
        let rect = self.last_rect;
        if !rect.contains(pointer) || self.geometry.reference_images.is_empty() {
            return None;
        }
        let frame = self.camera.frame(rect, self.geometry.bounds);
        self.geometry.reference_under(CursorProjection { frame, rect, pointer })?.source.clone()
    }

    /// A locked face still occludes geometry but has no ordinary selection ID.
    /// Resolve the visible hit first, never the first *locked* hit along the ray.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn locked_face_target(&self, pos: Pos2) -> Option<String> {
        let rect = self.last_rect;
        let g = &self.geometry;
        if g.locked_sources.is_empty()
            || !self.shows_model()
            || !self.display.draws_filled_faces()
            || !rect.contains(pos)
        {
            return None;
        }
        let ray = self.camera.frame(rect, g.bounds).ray(rect, pos);
        let (depth, face) = g.first_hit(ray)?;
        let owner = g.locked_face_owner(face)?;
        // Adjacent triangles of the same placement are harmless. A second
        // owner, a section cap or geometry outside the edit path is ambiguous.
        if g.front_image(ray, Some(depth), false).is_some()
            || g.covers(ray, depth, |other| g.locked_face_owner(other) == Some(owner))
        {
            return None;
        }
        Some(owner.to_owned())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn locked_reference_at(
        &self, pointer: Pos2, writable: impl Fn(&str) -> bool,
    ) -> Option<&formo_core::model::textures::Reference> {
        let rect = self.last_rect;
        if !rect.contains(pointer) || self.geometry.reference_images.is_empty() {
            return None;
        }
        let ray = self.camera.frame(rect, self.geometry.bounds).ray(rect, pointer);
        // A face may completely cover the locked picture. Offer unlock
        // alongside that face's menu without stealing its ordinary click.
        self.geometry.image_hit(ray, |image| image.source.as_ref()
            .is_some_and(|r| r.locked && writable(&r.layer)))?.1.source.as_ref()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn visible_reference(&self, material: &str) -> Option<(&str, &formo_core::model::textures::Reference)> {
        self.geometry.reference_images.iter().find_map(|image| {
            let source = image.source.as_ref()?;
            (source.material == material).then_some((image.texture.as_str(), source))
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn picture_rows<'a>(
        &self, names: impl Iterator<Item = &'a str>,
    ) -> Option<Vec<&formo_core::model::textures::Reference>> {
        names.map(|name| self.visible_reference(name).map(|(_, row)| row)).collect()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn reference_bounds<'a>(
        &self, names: impl Iterator<Item = &'a str>,
    ) -> Option<Bounds> {
        let rows = self.picture_rows(names)?;
        edit::bounds_of(rows.into_iter().flat_map(|row| row.corners()).map(Vec3::from_array))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn picture_box<'a>(
        &self, names: impl Iterator<Item = &'a str>,
    ) -> Option<formo_core::model::textures::ReferenceBox> {
        formo_core::model::textures::ReferenceBox::from_images(self.picture_rows(names)?)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn resized_reference(&self, material: &str, width: f64) -> Option<(f64, bool)> {
        let (texture, row) = self.visible_reference(material)?;
        let pixels = self.geometry.textures.get(texture)?.tile.as_ref()?.pixels;
        let next = row.resized(width, pixels)?;
        Some((next.size()[1], next.corners() != row.corners()))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn draw_selected_reference(&self, painter: &egui::Painter, material: &str) {
        let Some((index, image)) = self.geometry.reference_images.iter().enumerate().find(|(_, im)| {
            im.source.as_ref().is_some_and(|r| r.material == material)
        }) else { return };
        let rect = self.last_rect;
        let selected = self.geometry.selection_ink(crate::chrome::context_colors(painter.ctx()).marker);
        draw_path(&painter.with_clip_rect(rect), self.camera.frame(rect, self.geometry.bounds),
            rect, self.image_preview.as_ref().and_then(|images| images.get(&index)).copied().unwrap_or(image.corners)
                .map(Vec3::from_array), true, Stroke::new(2_f32, selected));
    }

    pub(crate) fn draw_reference_image_frame(
        &self,
        painter: &egui::Painter,
        [origin, u, v]: [Vec3; 3],
    ) {
        let rect = self.last_rect;
        let frame = self.camera.frame(rect, self.geometry.bounds);
        let painter = painter.with_clip_rect(rect);
        let corners = [origin, origin + u, origin + u + v, origin + v];
        let marker = crate::chrome::context_colors(painter.ctx()).marker;
        draw_path(&painter, frame, rect, corners, true, Stroke::new(1.6_f32, marker));
        if let Some(mid) = frame.screen(rect, origin + (u + v) * 0.5) {
            let w = self.length_format.format(f64::from(u.length()));
            let h = self.length_format.format(f64::from(v.length()));
            draw_note(&painter, mid, &format!("{w} × {h}"));
        }
    }

    pub(crate) fn draw_component_preview(
        &self,
        painter: &egui::Painter,
        scene: &RenderScene,
        point: [f32; 3],
    ) {
        if scene.edges.is_empty() {
            self.draw_placement(painter, scene.triangles.iter().map(|t| t.points), point);
        } else {
            self.draw_placement(painter, scene.edges.iter().map(|e| e.points), point);
        }
    }

    pub(crate) fn draw_placement<const N: usize>(
        &self,
        painter: &egui::Painter,
        lines: impl Iterator<Item = [[f32; 3]; N]>,
        point: [f32; 3],
    ) {
        let rect = self.last_rect;
        let frame = self.camera.frame(rect, self.geometry.bounds);
        let painter = painter.with_clip_rect(rect);
        let origin = Vec3::from_array(point);
        let marker = crate::chrome::context_colors(painter.ctx()).marker;
        let outline = Stroke::new(1.0_f32, marker.gamma_multiply(0.65));
        for line in lines {
            draw_path(
                &painter,
                frame,
                rect,
                line.map(|point| Vec3::from_array(point) + origin),
                N > 2,
                outline,
            );
        }
    }

    pub(crate) fn draw_solid_text_preview(
        &self,
        painter: &egui::Painter,
        edges: &[[[f32; 3]; 2]],
        point: [f32; 3],
        normal: Option<[f64; 3]>,
    ) {
        let rect = self.last_rect;
        let frame = self.camera.frame(rect, self.geometry.bounds);
        let painter = painter.with_clip_rect(rect);
        let origin = Vec3::from_array(point);
        #[cfg(not(target_arch = "wasm32"))]
        let rotation = formo_core::model::text3d::frame(normal)
            .map(|frame| {
                Mat3::from_cols_array_2d(&frame.transposed().0.map(|p| p.map(|x| x as f32)))
            })
            .unwrap_or(Mat3::IDENTITY);
        #[cfg(target_arch = "wasm32")]
        let rotation = normal.map_or(Mat3::IDENTITY, |normal| {
            let normal = Vec3::from_array(normal.map(|v|v as f32));
            let hint = if normal.z.abs() > 0.99 { Vec3::Y } else { Vec3::Z };
            let right = hint.cross(normal).try_normalize().unwrap_or(Vec3::X);
            let up = normal.cross(right).normalize_or_zero();
            Mat3::from_cols(right, -normal, up)
        });
        let marker = crate::chrome::context_colors(painter.ctx()).marker;
        let stroke = Stroke::new(1.0_f32, marker.gamma_multiply(0.65));
        for edge in edges {
            draw_path(
                &painter, frame, rect, edge.map(|p| rotation * Vec3::from_array(p) + origin),
                false, stroke,
            );
        }
    }

    pub(crate) fn framing_bounds(
        &self,
        selection: &[String],
        part: Option<&PartSelection>,
        guides: &GuideSelection,
        dimensions: &[usize],
        labels: &[usize],
    ) -> Option<Bounds> {
        let geometry = &self.geometry;
        let model = if selection.is_empty() {
            None
        } else if let Some(p) = part.filter(|p| p.matches(selection)) {
            p.bounds()
        } else {
            geometry.selection_bounds(selection, Mat3::IDENTITY)
        };
        if guides.is_empty() && dimensions.is_empty() && labels.is_empty() {
            return model;
        }
        let guide_points = geometry
            .guides
            .iter()
            .filter(|g| g.id.is_some() && g.native_index.is_some_and(|i| guides.contains_key(&i)))
            .flat_map(|g| {
                // A construction line is infinite. Frame its defining point, never
                // the temporary segment drawn across the current viewport.
                let center = Vec3::from_array(g.position);
                let mut extent = Vec3::ZERO;
                if matches!(g.kind, GuideKind::Circle)
                    && let Some((normal, radius)) = g.direction().zip(g.radius)
                {
                    let u = normal.any_orthonormal_vector() * radius;
                    let v = normal.cross(u);
                    extent = (u * u + v * v).map(f32::sqrt);
                }
                [center - extent, center + extent]
            });
        let lines = geometry
            .dimensions
            .iter()
            .filter(|d| {
                d.editable
                    && d.index()
                        .is_some_and(|i| dimensions.binary_search(&i).is_ok())
            })
            .flat_map(|d| d.anchors.into_iter().chain(d.line));
        let leaders = geometry
            .text_labels
            .iter()
            .filter(|l| l.editable && l.index().is_some_and(|i| labels.binary_search(&i).is_ok()))
            .flat_map(|l| [l.anchor, l.position]);
        let points = model
            .into_iter()
            .flat_map(|b| [b.min, b.max])
            .chain(guide_points)
            .chain(lines.chain(leaders).map(Vec3::from_array));
        edit::bounds_of(points)
    }

    pub(crate) fn fit_bounds(&mut self, bounds: Bounds) {
        let previous_height = self.camera.height(self.last_rect, self.geometry.bounds);
        self.camera.target = bounds.center();
        self.camera.zoom = 1.0;
        self.camera.home_distance = None;
        let height = if bounds.min==bounds.max { previous_height } else { self.camera.height(self.last_rect, bounds) };
        self.camera.keep_height(height);
        self.wheel_focus = None;
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn fit_diagnostic(&mut self, [min, max]: [[f32; 3]; 2]) {
        if self.locked {
            return;
        }
        let min = Vec3::from_array(min);
        let max = Vec3::from_array(max);
        let pad = Vec3::splat(((max - min).length() * 0.75).max(0.05));
        let bounds = Bounds { min: min - pad, max: max + pad };
        self.camera.target = bounds.center();
        self.camera.zoom = 1.0;
        self.camera.home_distance = None;
        let height = self.camera.height(self.last_rect, bounds);
        self.camera.keep_height(height);
        self.wheel_focus = None;
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn draw_diagnostic(&self, painter: &egui::Painter, segments: &[[[f32; 3]; 2]], label: &str) {
        let rect = self.last_rect;
        let frame = self.camera.frame(rect, self.geometry.bounds);
        let painter = painter.with_clip_rect(rect);
        let mut anchor = None;
        let colors = crate::chrome::context_colors(painter.ctx());
        for segment in segments {
            let [a, b] = segment.map(Vec3::from_array);
            draw_path(&painter, frame, rect, [a, b], false, Stroke::new(3.0_f32, colors.marker));
            if anchor.is_none() {
                anchor = frame.screen(rect, a.lerp(b, 0.5)).filter(|point| rect.contains(*point));
            }
        }
        if let Some(point) = anchor {
            painter.circle_filled(point, 4.0, colors.paper);
            painter.circle_stroke(point, 4.0, Stroke::new(1.5_f32, colors.marker));
            let note = point + Vec2::new(36.0, -30.0);
            painter.line_segment([point, note], Stroke::new(1.0_f32, colors.ink));
            draw_note_with_colors(&painter, note, label, colors.ink, colors.panel);
        }
    }

    pub fn set_chinese(&mut self, chinese: bool) {
        self.chinese = chinese;
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn draw_site_marks<'a>(
        &self,
        painter: &egui::Painter,
        marks: impl IntoIterator<Item = (&'a [[f32; 3]], bool, &'a str, Option<&'a str>)>,
        pointer: Option<Pos2>,
        preview_ink: Option<Color32>,
    ) -> bool {
        let mut hit = false;
        let rect = self.last_rect;
        let frame = self.camera.frame(rect, self.geometry.bounds);
        let painter = painter.with_clip_rect(rect);
        let colors = crate::chrome::context_colors(painter.ctx());
        let normal = preview_ink.unwrap_or(Color32::from_rgb(42, 102, 116));
        for (positions, closed, label, id) in marks {
            // Site overlays draw above the model regardless of depth.
            if !hit && let Some(pointer) = pointer {
                let cursor = CursorProjection { frame, rect, pointer };
                let last = positions.first().filter(|_| closed && positions.len() > 2);
                hit = positions.iter().zip(positions.iter().skip(1).chain(last)).any(|(&a, &b)| {
                    cursor.nearest_on_segment([a.into(), b.into()])
                        .is_some_and(|(_, p)| pointer.distance(p) <= EDGE_PICK_RADIUS)
                });
            }
            let marked = id.is_some_and(|id| {
                self.eraser.ids.contains(id) || self.eraser.hovered_path.as_deref() == Some(id)
            });
            let ink = if marked { ERASER_INK } else { normal };
            let stroke = Stroke::new(if marked { 2.0_f32 } else { 1.5 }, ink);
            for segment in positions.windows(2) {
                draw_path(&painter, frame, rect, segment.iter().copied().map(Vec3::from_array), false, stroke);
            }
            if closed && let (Some(first), Some(last)) = (positions.first(), positions.last()) {
                draw_path(&painter, frame, rect, [*last, *first].map(Vec3::from_array), false, stroke);
            }
            for &position in positions {
                if let Some(at) = frame.screen(rect, Vec3::from_array(position)).filter(|at| rect.contains(*at)) {
                    hit |= pointer.is_some_and(|p| p.distance(at) <= EDGE_PICK_RADIUS);
                    painter.circle_filled(at, 3.0, ink);
                }
            }
            if !label.is_empty()
                && let Some(at) = positions.first().and_then(|p| frame.screen(rect, Vec3::from_array(*p)))
                && rect.contains(at)
            {
                let note = draw_note_with_colors(
                    &painter, at + Vec2::new(8.0, -11.0), label, colors.ink, colors.panel,
                );
                hit |= pointer.is_some_and(|p| note.contains(p));
            }
        }
        hit
    }

    pub(crate) fn set_length_format(&mut self, format: LengthFormat) {
        self.length_format = format;
    }

    pub(crate) fn unit_preview_measures(&self, object: Option<&str>) -> (Option<f64>, Option<f64>) {
        let included = |candidate| object.is_none() || candidate == object;
        let faces = self
            .geometry
            .triangles
            .iter()
            .filter(|triangle| included(triangle.object.as_deref()));
        let area: f64 = faces
            .clone()
            .map(|triangle| {
                let [a, b, c] = triangle.points.map(Vec3::from_array);
                f64::from((b - a).cross(c - a).length()) / 2.0
            })
            .sum();
        let points = faces.flat_map(|triangle| triangle.points).chain(
            self.geometry
                .line_segments
                .iter()
                .filter(|edge| {
                    !edge.soft && (included(edge.object.as_deref()) || included(edge.id.as_deref()))
                })
                .flat_map(|edge| edge.points),
        );
        let width = edit::bounds_of(points.map(Vec3::from_array))
            .map(|bounds| f64::from((bounds.max - bounds.min).max_element()));
        (width, (area > 0.0).then_some(area))
    }

    #[cfg(test)]
    fn show(
        &mut self,
        ui: &mut egui::Ui,
        selected: Option<&str>,
        drawing_anchor: Option<[f32; 3]>,
        orbit_tool: bool,
    ) -> ViewportResponse {
        let tool = if orbit_tool {
            ViewportTool::Orbit
        } else if let Some(position) = drawing_anchor {
            ViewportTool::Rectangle(Some(PlaneAnchor {
                position: position.map(f64::from),
                normal: [0.0, 0.0, 1.0],
                x_hint: None,
            }))
        } else {
            ViewportTool::Select
        };
        self.show_selection(
            ui,
            &selected.map(str::to_owned).into_iter().collect::<Vec<_>>(),
            tool,
        )
    }

    fn zoom_focus(&self, frame: Frame, ray: Ray) -> Option<Vec3> {
        self.geometry
            .surface_at(ray)
            .or_else(|| ray.plane(Vec3::ZERO, Vec3::Z))
            .or_else(|| ray.plane(self.camera.target, frame.eye))
    }

    #[cfg(test)]
    pub fn show_selection(
        &mut self,
        ui: &mut egui::Ui,
        selection: &[String],
        tool: ViewportTool<'_>,
    ) -> ViewportResponse {
        self.show_pane(ui, selection, tool, true, false, &mut None, false)
    }

    #[cfg(test)]
    pub(crate) fn show_pane(
        &mut self,
        ui: &mut egui::Ui,
        selection: &[String],
        tool: ViewportTool<'_>,
        input_allowed: bool,
        owns_pointer: bool,
        preview: &mut Option<TransformPreview>,
        copy: bool,
    ) -> ViewportResponse {
        self.show_parts(ui, selection, tool, input_allowed, owns_pointer, preview, copy, &Default::default(), None, None, SectionDisplay::default())
    }

    pub(crate) fn show_parts(
        &mut self,
        ui: &mut egui::Ui,
        selection: &[String],
        tool: ViewportTool<'_>,
        input_allowed: bool,
        owns_pointer: bool,
        preview: &mut Option<TransformPreview>,
        copy: bool,
        selected_guides: &GuideSelection,
        part: Option<&Arc<PartSelection>>,
        rotation_outline: Option<&[[Vec3; 2]]>,
        sections: SectionDisplay<'_>,
    ) -> ViewportResponse {
        let part = part.filter(|p|p.matches(selection));
        // Share M's inference, axis locks and second click, but keep the
        // original selection fixed throughout this local preview.
        let (tool, picking_link, linked) = match tool {
            ViewportTool::MoveLinked(grip) => (
                ViewportTool::Move(grip.map(|g| g.anchor.display())), grip.is_none(), grip,
            ),
            _ => (tool, false, None),
        };
        let orbit_selection = selection;
        // Suppress object tint in P, but keep the selection for the cube pivot.
        #[cfg(not(target_arch = "wasm32"))]
        let selection = if matches!(tool, ViewportTool::Extrude { .. }) && !self.geometry.editable_sources.is_empty() {
            &[][..]
        } else { selection };
        #[cfg(not(target_arch = "wasm32"))]
        let scale_names = self.reference_motion.as_ref()
            .filter(|_| matches!(tool, ViewportTool::Scale { .. }))
            .map(|m| m.materials.as_slice()).unwrap_or_default();
        #[cfg(not(target_arch = "wasm32"))]
        let scale_picture = match scale_names {
            [name] => self.visible_reference(name).map(|(_, row)| row.clone()),
            _ => None,
        };
        #[cfg(not(target_arch = "wasm32"))]
        let picture_box = (scale_names.len() > 1)
            .then(|| self.picture_box(scale_names.iter().map(String::as_str))).flatten();
        #[cfg(not(target_arch = "wasm32"))]
        let picture_cage = scale_picture.as_ref().map(Geometry::picture_bounds).or_else(|| {
            let bounds = picture_box?;
            Some((Bounds {
                min: glam::DVec3::from(bounds.min).as_vec3(),
                max: glam::DVec3::from(bounds.max).as_vec3(),
            }, Mat3::IDENTITY))
        });
        #[cfg(target_arch = "wasm32")]
        let picture_cage: Option<(Bounds, Mat3)> = None;
        let scale_cage = matches!(
            tool, ViewportTool::Scale { .. } | ViewportTool::PreciseScale { .. } | ViewportTool::Flip(_)
        )
            .then(|| picture_cage.or_else(|| self.scale_cage(selection, matches!(tool, ViewportTool::Flip(_)))))
            .flatten();
        let selected = selection.last().map(String::as_str);
        let (canvas, mut response) = ui.allocate_exact_size(
            ui.available_size().max(Vec2::splat(1.0)),
            egui::Sense::click_and_drag(),
        );
        // The context menu, the cube and geometry picking all read this response.
        // Bind them to the same release, keeping egui's fallback for a long touch.
        if response.secondary_clicked() {
            let release = ui.input(|input| input.events.iter().find_map(|event| match event {
                egui::Event::PointerButton {
                    button: egui::PointerButton::Secondary, pressed: false, pos, ..
                } => Some(*pos),
                _ => None,
            }));
            response.interact_pointer_pos = release.or(response.interact_pointer_pos);
        }
        let photo = self.photo.clone();
        let rect = photo.as_ref().map_or(canvas, |photo| photo.rect(canvas));
        self.last_rect = rect;
        let bounds = self.geometry.bounds;
        let cube = OrientationCube::in_rect(rect);
        let (mut frame, mut _matrices) = self.camera.draw_frame(rect, bounds);
        let (focused, positioned, shift, primary_down, middle_down, middle_active) = ui.input(|input| {
            let pointer = &input.pointer;
            (
                input.focused && input_allowed,
                pointer.latest_pos().is_some(),
                input.modifiers.shift,
                pointer.primary_down(),
                pointer.middle_down(),
                pointer.middle_down() || pointer.button_released(egui::PointerButton::Middle),
            )
        });
        let scaling = matches!(tool, ViewportTool::Scale { .. });
        let transforming = !picking_link && !middle_active && (scaling || matches!(tool,
            ViewportTool::Move(_) | ViewportTool::MoveBoundary(_)
                | ViewportTool::Rotate { center: Some(_), .. }
        ));
        let continuing = (scaling && self.scale_drag.is_some())
            || self.drag_origin.is_some() && matches!(tool,
                ViewportTool::Move(Some(_)) | ViewportTool::MoveBoundary(_)
                    | ViewportTool::Rotate { arm: Some(_), .. }
            );
        // One model action per frame. Finish a drag already being previewed
        // at its own release. Otherwise track the newest press and only the
        // release following it. egui's click/stop flags cover the whole frame.
        let mut press_origin = None;
        let mut released = None;
        let mut primary_at_middle = primary_down;
        let mut restarted = false;
        let mut finish_previous = false;
        #[cfg(not(target_arch = "wasm32"))]
        let mut cut_requested = false;
        #[cfg(not(target_arch = "wasm32"))]
        let line_start = focused && positioned && matches!(tool, ViewportTool::Line { start: None, .. });
        let release_modifiers = ui.input(|input| {
            let mut events = input.events.iter();
            while let Some(event) = events.next() {
                let egui::Event::PointerButton { pos, button, pressed, modifiers } = event else { continue };
                #[cfg(not(target_arch = "wasm32"))]
                if line_start && *button == egui::PointerButton::Primary {
                    // A chord begins on mouse-down. Releasing Ctrl before
                    // mouse-up must not silently start an ordinary line.
                    if *pressed {
                        self.line_ctrl_down = modifiers.ctrl && rect.contains(*pos);
                    } else {
                        cut_requested = std::mem::take(&mut self.line_ctrl_down) || modifiers.ctrl;
                    }
                }
                if !matches!(button, egui::PointerButton::Primary | egui::PointerButton::Middle) {
                    continue;
                }
                if !pressed {
                    released = Some((*button, *pos));
                    // One owned gesture per frame. A later click or key change
                    // must not change the release position or its modifiers.
                    if *button == egui::PointerButton::Middle {
                        // Only a primary button already down at release can pan.
                        primary_at_middle = events.find_map(|event| match event {
                            egui::Event::PointerButton {
                                button: egui::PointerButton::Primary, pressed, ..
                            } => Some(!pressed),
                            _ => None,
                        }).unwrap_or(primary_down);
                        // A remaining left release still belongs to the pan, even if
                        // the middle button came up first.
                        finish_previous = primary_down;
                        return *modifiers;
                    }
                    if !middle_active
                        && matches!(tool, ViewportTool::Select | ViewportTool::Orbit | ViewportTool::Zoom)
                    {
                        finish_previous = primary_down;
                        return *modifiers;
                    }
                } else if transforming {
                    if released.is_some() && continuing {
                        finish_previous = true;
                        break;
                    }
                    restarted |= released.take().is_some();
                    press_origin = Some((*button, *pos));
                } else {
                    press_origin.get_or_insert((*button, *pos));
                }
            }
            input.modifiers
        });
        #[cfg(not(target_arch = "wasm32"))]
        if !line_start || !primary_down {
            self.line_ctrl_down = false;
        }
        // PointerGone after a valid release clears hover, but the captured
        // drag still has its endpoint. Earlier interruptions revoke ownership.
        let positioned = positioned || (owns_pointer && released.is_some());
        // A fast drag can arrive entirely between repaints, after egui has
        // already cleared its press origin. Keep the origin through release.
        if !focused || !positioned || press_origin.is_some() {
            self.move_drag_base = None;
        }
        if !focused || !positioned {
            self.drag_origin = None;
            self.navigation_drag = None;
        } else if let Some((_, point)) = press_origin.filter(|(_, point)| rect.contains(*point))
            && (owns_pointer || response.is_pointer_button_down_on() || response.contains_pointer())
        {
            self.cube_press = !middle_active && cube.is_some_and(|c| c.hit(self.camera.cube_frame(frame), point).is_some());
            self.drag_origin = Some(point);
            self.navigation_drag = None;
        }
        if !focused || !positioned || primary_down {
            self.last_middle_click = None;
        }
        let middle = self.drag_origin.is_some() && middle_active;
        let primary = self.drag_origin.is_some()
            && (primary_down
                || released.is_some_and(|(button, _)| button == egui::PointerButton::Primary));
        let on_cube = primary && self.cube_press;
        let zoom_tool = matches!(tool, ViewportTool::Zoom | ViewportTool::ZoomWindow);
        let navigation_prefs = ui
            .data(|state| {
                state.get_temp::<NavigationPreferences>(egui::Id::new("navigation-preferences"))
            })
            .unwrap_or_default();
        let pan = (middle && (primary_at_middle || release_modifiers.shift != navigation_prefs.middle_drag_pans))
            || (release_modifiers.shift
                && primary
                && !middle
                && !zoom_tool
                && !tool.is_planar()
                && !matches!(
                    tool,
                    ViewportTool::Select | ViewportTool::Scale { .. } | ViewportTool::Bevel { .. }
                        | ViewportTool::Walkthrough | ViewportTool::Erase(_)
                ))
            || (primary && matches!(tool, ViewportTool::Pan));
        let drag_zoom = primary && !middle && matches!(tool, ViewportTool::Zoom);
        let mut lens_changed = false;
        let navigation = if on_cube {
            Some(ViewportCursor::Orbit)
        } else if self.locked {
            None
        } else if pan {
            Some(ViewportCursor::Pan)
        } else if drag_zoom {
            Some(ViewportCursor::Tool)
        } else if middle || (primary && matches!(tool, ViewportTool::Orbit)) {
            Some(ViewportCursor::Orbit)
        } else {
            None
        };
        let release_delta = self
            .drag_origin
            .zip(released)
            .and_then(|(origin, (_, end))| {
                if let Some(drag) = self.navigation_drag {
                    // A later move or PointerGone in this frame must not
                    // extend the drag or discard its final segment.
                    Some(end - drag.last)
                } else {
                    let delta = end - origin;
                    (delta.length()
                        > ui.ctx()
                            .options(|options| options.input_options.max_click_dist))
                    .then_some(delta)
                }
            });
        if !self.locked && navigation.is_some() && (response.dragged() || release_delta.is_some())
            && let Some(last) = released.map(|(_, end)| end).or_else(|| ui.input(|i| i.pointer.latest_pos()))
        {
            let pivot = self.navigation_drag.map(|drag| drag.pivot).unwrap_or_else(|| {
                if on_cube {
                    return self.framing_bounds(
                        orbit_selection,
                        part.map(Arc::as_ref),
                        selected_guides,
                        &self.selected_dimensions,
                        &self.selected_leaders,
                    ).map(Bounds::center).unwrap_or_else(|| self.camera.ground_pivot(rect, frame));
                }
                self.drag_origin
                    .filter(|_| !drag_zoom)
                    .and_then(|point| self.geometry.surface_at(frame.ray(rect, point)))
                    .unwrap_or(self.camera.target)
            });
            self.navigation_drag = Some(NavigationDrag { pivot, last });
            let drag = release_delta.unwrap_or_else(|| {
                let drag = response.drag_delta();
                if response.drag_started() {
                    response.total_drag_delta().unwrap_or(drag)
                } else {
                    drag
                }
            });
            if !on_cube && drag_zoom {
                let factor = 0.9_f32.powf(-drag.y * 0.035);
                if release_modifiers.shift {
                    if self.perspective() && drag.y != 0. {
                        // Match ordinary drag magnification at the target depth
                        // by changing the lens while keeping the eye fixed.
                        let half = (self.camera.fov * 0.5).tan() * factor;
                        lens_changed = self.set_lens_degrees((2. * half.atan()).to_degrees().clamp(1., 120.));
                    }
                } else {
                    self.camera.zoom_about(rect, bounds, factor, None);
                }
            } else if !on_cube && pan {
                self.camera.pan(rect, bounds, frame, drag, pivot);
            } else {
                let drag = if navigation_prefs.invert_orbit_y {
                    Vec2::new(drag.x, -drag.y)
                } else {
                    drag
                };
                self.camera.orbit(rect, bounds, frame, drag, pivot);
                self.wheel_focus = None;
            }
            (frame, _matrices) = self.camera.draw_frame(rect, bounds);
        }
        let window_tool = !on_cube && !self.locked && matches!(tool, ViewportTool::ZoomWindow);
        if window_tool {
            if middle_active || !focused || !positioned {
                self.box_start = None;
            } else if press_origin.is_some() {
                self.box_start = self.drag_origin;
            }
        }
        let mut zoom_box = None;
        if window_tool && let Some(start) = self.box_start {
            if let Some((egui::PointerButton::Primary, end)) = released {
                self.box_start = None;
                let area = Rect::from_two_pos(start, end.clamp(rect.min, rect.max));
                if area.width() >= 6.0 && area.height() >= 6.0 {
                    self.camera.pin_framing(rect, bounds);
                    let ray = frame.ray(rect, area.center());
                    if let Some(point) = self.zoom_focus(frame, ray) {
                        self.camera.target = point;
                    }
                    let fraction = (area.width() / rect.width()).max(area.height() / rect.height());
                    self.camera.zoom_about(rect, bounds, fraction.max(0.04), None);
                    self.wheel_focus = None;
                    (frame, _matrices) = self.camera.draw_frame(rect, bounds);
                }
            } else if primary_down {
                zoom_box = response
                    .interact_pointer_pos()
                    .map(|end| Rect::from_two_pos(start, end.clamp(rect.min, rect.max)));
            }
        }
        let cube_dragged = on_cube && self.navigation_drag.is_some();
        let press_point = self.drag_origin.filter(|_| !on_cube);
        if finish_previous || (!primary_down && !middle_down) {
            self.drag_origin = None;
            self.navigation_drag = None;
        }
        let navigation =
            navigation.filter(|_| primary_down || middle_down || release_delta.is_some());
        // Escape/focus loss can precede an egui click event for the button still held down.
        if press_origin.is_some_and(|(button, _)| button == egui::PointerButton::Primary) {
            // The press itself can share a frame with focus or pointer loss.
            self.ignore_model_release = !focused || !positioned;
            if owns_pointer && !on_cube && !middle_active && matches!(tool, ViewportTool::Select)
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            {
                self.consume_model_press();
            }
        }
        let ignore_release = self.ignore_model_release;
        if finish_previous {
            self.ignore_model_release = primary_down;
        } else if !primary_down {
            self.ignore_model_release = false;
        }
        let primary_clicked = focused
            && !middle_active
            && !ignore_release && !cube_dragged
            && (!restarted || released.is_some())
            && response.clicked_by(egui::PointerButton::Primary);
        let primary_release =
            released.filter(|(button, _)| *button == egui::PointerButton::Primary);
        // A click belongs to the release, even if the pointer already moved
        // across a seam or over the view cube in the same input frame.
        let click_position = primary_release.map(|(_, pos)| pos)
            .or_else(|| response.interact_pointer_pos());
        let interaction = if primary_clicked {
            click_position
        } else {
            response.interact_pointer_pos().or_else(|| response.hover_pos())
        };
        let cube_frame = self.camera.cube_frame(frame);
        let cube_face =
            interaction.and_then(|point| cube.and_then(|cube| cube.hit(cube_frame, point)));
        if let Some(side) = cube_face.filter(|_| primary_clicked && !self.locked) {
            let height = self.camera.height(rect, bounds);
            self.camera.look_at(side);
            self.camera.keep_height(height);
            self.wheel_focus = None;
            (frame, _matrices) = self.camera.draw_frame(rect, bounds);
        }
        if !self.locked
            && focused
            && !primary_down
            && response.clicked_by(egui::PointerButton::Middle)
            && let Some((egui::PointerButton::Middle, pointer)) = released
        {
            let time = ui.input(|input| input.time);
            let (delay, distance) = ui.ctx().options(|options| {
                (
                    options.input_options.max_double_click_delay,
                    options.input_options.max_click_dist,
                )
            });
            // Egui counts consecutive clicks across buttons. Pair only this viewport's middle clicks.
            let pair = self.last_middle_click.take().is_some_and(|(when, last)| {
                (time - when) < delay && last.distance(pointer) <= distance
            });
            if pair
                && (response.double_clicked_by(egui::PointerButton::Middle)
                    || response.triple_clicked_by(egui::PointerButton::Middle))
            {
                let ray = frame.ray(rect, pointer);
                self.camera.pin_framing(rect, bounds);
                self.camera
                    .recenter(frame, ray, self.geometry.surface_at(ray));
                self.wheel_focus = None;
                (frame, _matrices) = self.camera.draw_frame(rect, bounds);
            } else {
                self.last_middle_click = Some((time, pointer));
            }
        }

        let cursor = if let Some(navigation) = navigation {
            Some(navigation)
        } else if focused && positioned && response.hovered() {
            Some(if cube_face.is_some() {
                ViewportCursor::Orientation
            } else {
                ViewportCursor::Tool
            })
        } else {
            None
        };

        let wheel = if navigation_prefs.invert_wheel {
            0.004
        } else {
            -0.004
        };
        let zoom_factor =
            ui.input(|input| (wheel * input.smooth_scroll_delta.y).exp() / input.zoom_delta());
        if !self.locked
            && focused
            && zoom_factor != 1.0
            && let Some(pointer) = response.hover_pos()
        {
            let ray = frame.ray(rect, pointer);
            let focus = self
                .wheel_focus
                .filter(|point| {
                    frame
                        .screen(rect, *point)
                        .is_some_and(|pixel| pixel.distance(pointer) < 0.5)
                })
                .or_else(|| self.zoom_focus(frame, ray));
            self.camera.zoom_about(rect, bounds, zoom_factor, focus);
            self.wheel_focus = focus;
            (frame, _matrices) = self.camera.draw_frame(rect, bounds);
        }

        match cursor {
            Some(ViewportCursor::Orbit) => ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing),
            Some(ViewportCursor::Pan) => ui.ctx().set_cursor_icon(egui::CursorIcon::Move),
            Some(ViewportCursor::Orientation) => {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand)
            }
            _ => {}
        }

        let painter = ui.painter().with_clip_rect(rect);
        let inks = ModelingInk::read(ui.ctx());
        let marker = inks.marker();
        ui.painter().rect_filled(canvas, 0.0, if inks.dark { DARK_CANVAS } else { CANVAS });
        let display = if photo.is_some() {
            DisplayOptions {
                grid: false,
                axes: false,
                ..self.display
            }
        } else {
            self.display
        };
        let visible_contours = self.selection_outline == SelectionOutline::VisibleContours
            && selection.len() > 1
            && display.draws_filled_faces()
            && display.alpha_rule() != SurfaceAlpha::Xray
            && !matches!(tool, ViewportTool::Bevel { .. });
        let is_contour_group = |id: &str| visible_contours && self.geometry.groups.contains(id);
        // The GPU mask already draws selected subelements. Never add a
        // whole-owner outline on top, even when the last hit is a group.
        // matches() above ensures the rows have the same order as selection.
        let whole_ids = || {
            selection.iter().enumerate().filter_map(|(i, id)| {
                if let Some(parts) = part {
                    let row = if i == 0 { parts } else { &parts.others[i - 1] };
                    if !row.whole {
                        return None;
                    }
                }
                Some(id.as_str())
            })
        };
        let contour_groups = whole_ids()
            .filter(|id| is_contour_group(id))
            .filter_map(|id| self.geometry.ids.get(id).map(|id| *id as u32))
            .collect();
        let selected_index = selected
            .filter(|id| !is_contour_group(id))
            .and_then(|name| self.geometry.ids.get(name))
            .copied()
            .unwrap_or(0.0);
        let clicked = !zoom_tool
            && !on_cube
            && primary_clicked
            && navigation.is_none()
            && cube_face.is_none()
            && !matches!(
                tool,
                ViewportTool::Orbit | ViewportTool::Pan | ViewportTool::Erase(_)
            );
        let drag_end = primary_release.map(|(_, end)| end).or(interaction);
        // The initial drag defines a plane normal. A later drag sweeps
        // the object from its reference arm instead.
        let dial_press = press_point.filter(|&start| {
            tool.places_dial() && primary && focused && positioned && !middle_active
                && !ignore_release && navigation.is_none() && rect.contains(start)
                && !cube.is_some_and(|cube| cube.hit(cube_frame, start).is_some())
        });
        #[cfg(not(target_arch = "wasm32"))]
        let tracing = matches!(tool, ViewportTool::GeoPath) && owns_pointer && !middle_active;
        #[cfg(target_arch = "wasm32")]
        let tracing = false;
        let model_drag = (transforming || tracing)
            && focused
            && positioned
            && !ignore_release
            && navigation.is_none()
            && (primary_down || primary_release.is_some())
            && press_point.zip(drag_end).is_some_and(|(start, end)| {
                !cube.is_some_and(|cube| cube.hit(cube_frame, start).is_some())
                    && ((!restarted && (response.dragged_by(egui::PointerButton::Primary)
                        || response.drag_stopped_by(egui::PointerButton::Primary)))
                        || start.distance(end)
                            > ui.ctx().options(|o| o.input_options.max_click_dist))
            });
        let transform_drag = transforming && model_drag;
        #[cfg(not(target_arch = "wasm32"))]
        let image_base = self.reference_motion.as_ref().filter(|_| matches!(tool, ViewportTool::Move(None) | ViewportTool::Rotate { center: None, .. }))
            .and_then(|motion| {
                if let Some(name) = motion.materials.first() {
                    return self.geometry.reference_images.iter().find(|im| im.source.as_ref().is_some_and(|r| &r.material == name));
                }
                if self.geometry.reference_images.is_empty() { return None; }
                // A dragged Q axis belongs to the press, even when the release
                // lands on another object.
                let pointer = if transform_drag { press_point } else { dial_press.or(click_position).or(interaction) }?;
                self.geometry.reference_under(CursorProjection { frame, rect, pointer })
            });
        #[cfg(not(target_arch = "wasm32"))]
        let grabbing_image = image_base.is_some();
        #[cfg(target_arch = "wasm32")]
        let grabbing_image = false;
        #[cfg(not(target_arch = "wasm32"))]
        let pick_boundary = |cursor| {
            (!copy).then(|| self.geometry.boundary_pick(cursor, selection)).flatten().or_else(|| {
                if !selection.is_empty() || !(transform_drag || clicked) {
                    return None;
                }
                self.geometry.move_pick(cursor)
            })
        };
        #[cfg(target_arch = "wasm32")]
        let pick_boundary = |_: CursorProjection| None::<BoundaryPick>;
        #[cfg(not(target_arch = "wasm32"))]
        let moving_label = !grabbing_image && !picking_link
            && selected_guides.is_empty()
            && matches!(tool, ViewportTool::Move(None))
            && selection.is_empty()
            && (!self.selected_leaders.is_empty()
                || !self.selected_dimensions.is_empty()
                || transform_drag
                    && press_point.is_some_and(|pointer| {
                        self.geometry
                            .dimension_at(
                                CursorProjection {
                                    frame,
                                    rect,
                                    pointer,
                                },
                                &painter,
                            )
                            .is_some()
                            || self
                                .geometry
                                .leader_at(
                                    CursorProjection {
                                        frame,
                                        rect,
                                        pointer,
                                    },
                                    &painter,
                                )
                                .is_some()
                    }));
        #[cfg(target_arch = "wasm32")]
        let moving_label = false;
        // A right-click can preselect a local target while M still awaits
        // its first base point. Do not grab a different edge under that base.
        let local_move = !picking_link && matches!(tool, ViewportTool::Move(None))
            && (part.is_some_and(|p| p.partial()) || !selected_guides.is_empty() && selection.is_empty());
        let can_pick_boundary = !grabbing_image && !moving_label && !local_move
            && !picking_link
            && matches!(tool, ViewportTool::Move(None))
            && (!copy || selection.is_empty());
        let section_hit = if !grabbing_image && sections.selectable && !moving_label && !picking_link && selection.is_empty()
            && focused && navigation.is_none() && !middle_active
            && selected_guides.is_empty() && photo.as_ref().is_none_or(|photo| photo.show_model)
            && matches!(tool, ViewportTool::Move(None) | ViewportTool::Rotate { center: None, .. })
        {
            press_point.or(interaction).and_then(|pointer| {
                self.geometry.plane_at(CursorProjection { frame, rect, pointer })
            })
        } else { None };
        let section_grab = section_hit.filter(|_| {
            clicked || transform_drag || dial_press.is_some() && primary_release.is_some()
        });
        let pressed_boundary = press_point
            .filter(|_| section_grab.is_none())
            .filter(|_| transform_drag && can_pick_boundary)
            .and_then(|pointer| {
                pick_boundary(CursorProjection {
                    frame,
                    rect,
                    pointer,
                })
            });
        let snapping = InferenceOptions::read(ui);
        // M still accepts a destination click from the selection grip.
        // An explicit drag supplies a different reference, never a new target.
        // Keep it fixed across redraws, axis changes and Ctrl toggles.
        let rebase = transform_drag && part.is_some()
            && matches!(tool, ViewportTool::Move(Some(_)))
            && (self.move_drag_base.is_some() || press_point.zip(drag_end).is_some_and(|(a, b)| {
                a.distance(b) > ui.ctx().options(|o| o.input_options.max_click_dist)
            }));
        let base = if rebase {
            self.move_drag_base.or_else(|| {
                let cursor = CursorProjection { frame, rect, pointer: press_point? };
                let hit = self.geometry.construction_with(cursor, ViewportTool::Move(None), snapping)?;
                Some(self.geometry.resolve_pick(hit))
            })
        } else {
            None
        };
        if self.drag_origin.is_none() {
            self.move_drag_base = None;
        } else if rebase {
            self.move_drag_base = base;
        }
        let drag_anchor = if rebase {
            base.map(|p| (None, p))
        } else if let Some(Ok((_, point))) = section_grab.filter(|_| transform_drag) {
            Some((None, point))
        } else if transform_drag
            && !moving_label
            && pressed_boundary.is_none()
            && matches!(
                tool,
                ViewportTool::Move(None) | ViewportTool::Rotate { arm: None, .. }
            ) {
            press_point.and_then(|pointer| {
                let cursor = CursorProjection {
                    frame,
                    rect,
                    pointer,
                };
                let hit = self.geometry.construction_with(cursor, tool, snapping)?;
                let object = if !grabbing_image && selection.is_empty() {
                    if matches!(tool, ViewportTool::Move(None)) {
                        self.geometry.move_owner(cursor, Some(hit))
                    } else {
                        self.geometry.pick(cursor.ray()).or_else(|| hit.object.map(str::to_owned))
                    }
                } else {
                    None
                };
                Some((object, self.geometry.resolve_pick(hit)))
            })
        } else {
            None
        };
        // Compute the release target on the same construction plane even when the OS
        // delivers press, drag, and release together.
        let pressed_grip = match &pressed_boundary {
            Some(BoundaryPick::Edge(_, grip)) => Some(*grip),
            _ => None,
        };
        let tool = pressed_grip.as_ref().map_or(tool, ViewportTool::MoveBoundary);
        let (tool, linked) = match &pressed_boundary {
            Some(BoundaryPick::Linked(_, grip)) => (
                ViewportTool::Move(Some(grip.anchor.display())), Some(grip),
            ),
            _ => (tool, linked),
        };
        let tool = match (tool, &drag_anchor) {
            (ViewportTool::Move(_), Some((_, anchor))) => ViewportTool::Move(Some(anchor.display())),
            (ViewportTool::Rotate { center, arm: None }, Some((_, anchor))) => {
                ViewportTool::Rotate {
                    center,
                    arm: Some(anchor.position),
                }
            }
            _ => tool,
        };
        let moving_guides = MovingGuides {
            selected: Some(selected_guides),
            direct: linked.filter(|g| g.kind == "guide").map(|g| g.index),
        };
        let excluded_guides = if !copy
            && matches!(
                tool,
                ViewportTool::Move(Some(_))
                    | ViewportTool::MoveBoundary(_)
                    | ViewportTool::Rotate { arm: Some(_), .. }
            ) {
            moving_guides
        } else {
            MovingGuides::default()
        };
        let transform_released = transform_drag && primary_release.is_some();
        let pointer = if !focused || (rebase && base.is_none()) {
            None
        } else if dial_press.is_some() || transform_drag {
            drag_end.map(|end| end.clamp(rect.min, rect.max))
        } else if clicked {
            click_position
        } else {
            response
                .hover_pos()
                .filter(|_| navigation.is_none() && cube_face.is_none())
        };
        let projection = pointer.map(|pointer| CursorProjection {
            frame,
            rect,
            pointer,
        });
        let ray = projection.map(CursorProjection::ray);
        let hover_boundary = projection
            .filter(|_| can_pick_boundary && !transform_drag && section_hit.is_none())
            .and_then(pick_boundary);
        let move_plane = match tool {
            ViewportTool::Move(Some(start)) if self.line_inference.is_some() => {
                Some(axis::move_plane(frame, start))
            }
            _ => None,
        };
        let move_axis = self.axis_lock.or_else(|| match self.line_locks.mark() {
            Some(Inference::Axis(axis)) => Some(axis),
            _ => None,
        });
        let lock = if move_plane.is_some() {
            move_axis
        } else {
            self.axis_lock
        };
        let mut construction = projection
            .filter(|_| !zoom_tool && !matches!(tool, ViewportTool::Bevel { .. }))
            .and_then(|cursor| match (lock, tool) {
                (
                    Some(axis),
                    ViewportTool::Line {
                        start: Some(start),
                        close,
                        ..
                    },
                ) => Some(
                    self.geometry
                        .locked_point_with(cursor, start, close, axis, snapping),
                ),
                // A locked line runs the directional query below. Only the initial
                // Down press needs the free construction hit to acquire a reference.
                (
                    None,
                    ViewportTool::Line {
                        start: Some(_),
                        divide: None | Some(LineDivision::Automatic(_)),
                        ..
                    },
                ) if self.line_locks.direction().is_some() => None,
                (_, ViewportTool::MoveBoundary(grip)) => Some(self.geometry.direction_point_with(
                    cursor,
                    grip.slide_origin(),
                    None,
                    grip.outward,
                    snapping,
                    excluded_guides,
                )),
                (Some(axis), ViewportTool::Move(Some(start))) => {
                    Some(self.geometry.move_axis_point(cursor, start, axis, snapping, excluded_guides))
                }
                (
                    Some(axis),
                    ViewportTool::Sketch {
                        mode: SketchMode::RotatedRectangle,
                        start: Some(start),
                        second,
                        ..
                    },
                ) if !matches!(self.rectangle_lock, RectangleLock::Direction(_)) => {
                    let position = second.unwrap_or(start.position);
                    Some(self.geometry.locked_point_with(
                        cursor,
                        ConstructionPoint { position, ..start },
                        None,
                        axis,
                        snapping,
                    ))
                }
                #[cfg(not(target_arch = "wasm32"))]
                _ if picking_link => self.geometry.linked_hit(cursor, snapping),
                _ => self.geometry.construction_excluding(
                    cursor,
                    tool,
                    snapping,
                    excluded_guides,
                    move_plane,
                ),
            });
        // Before a direct M pick, show the same surface as the first click.
        // Once the anchor is set, retain the wider snaps for destinations.
        #[cfg(not(target_arch = "wasm32"))]
        if can_pick_boundary && selection.is_empty() && !transform_drag
            && hover_boundary.is_none() && !self.geometry.editable_sources.is_empty()
            && let Some((cursor, hit)) = projection.zip(construction)
        {
            construction = self.geometry.selection_hit(cursor, hit);
        }
        if let (Some(plane), Some(cursor), Some(hit)) =
            (move_plane, projection, construction.as_mut())
            && move_axis.is_none()
            && self.line_inference == Some(LineInference::All)
        {
            self.geometry
                .axis_end(cursor, plane, hit, axis::AxisMagnet::Move);
            if let Some(mark @ Inference::Axis(axis)) = hit.inference {
                self.line_locks.inferred = Some(axis::LineLock::Held(
                    self.geometry.drawing_direction(axis).as_vec3(),
                    mark,
                ));
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        let alignment = if focused && self.line_inference == Some(LineInference::All)
            && matches!(tool, ViewportTool::Line { divide: None | Some(LineDivision::Automatic(_)), .. } | ViewportTool::Rectangle(None))
        {
            self.line_points.update(
                &self.geometry, &painter, projection, tool, snapping, self.axis_lock,
                &mut self.line_locks, construction.as_mut(),
            )
        } else {
            self.line_points = Default::default();
            None
        };
        if let (
            Some(mode),
            ViewportTool::Line {
                start: Some(first),
                divide: None | Some(LineDivision::Automatic(_)),
                outline,
                close,
            },
        ) = (self.line_inference, tool)
            && focused
        {
            if self.axis_lock.is_none()
                && let Some(cursor) = projection
            {
                if let Some(hit) = construction {
                    self.line_locks.capture_edge(
                        &self.geometry,
                        hit,
                        first.normal.into(),
                        !outline.is_empty(),
                    );
                }
                if let Some(dir) = self.line_locks.direction() {
                    let mut locked = self.geometry.direction_point_with(
                        cursor,
                        first,
                        close,
                        dir,
                        snapping,
                        MovingGuides::default(),
                    );
                    if matches!(locked.inference, None | Some(Inference::Axis(_))) {
                        locked.inference = self.line_locks.mark();
                    }
                    construction = Some(locked);
                } else if let Some(hit) = construction.as_mut() {
                    #[cfg(not(target_arch = "wasm32"))]
                    let raw = hit.inference.is_none().then_some(hit.point);
                    #[cfg(not(target_arch = "wasm32"))]
                    let face_direction =
                        if mode == LineInference::All && outline.is_empty() && raw.is_some() {
                            self.line_points.face_direction(&self.geometry, cursor)
                        } else {
                            None
                        };
                    #[cfg(target_arch = "wasm32")]
                    let face_direction = None;
                    self.line_locks.inferred = self.geometry.line_end(
                        cursor,
                        first,
                        !outline.is_empty(),
                        mode,
                        &mut self.line_reference,
                        face_direction,
                        hit,
                    );
                    #[cfg(not(target_arch = "wasm32"))]
                    if let Some(raw) = raw {
                        self.line_points.snap(
                            &self.geometry,
                            cursor,
                            first,
                            raw,
                            hit,
                            &mut self.line_locks.inferred,
                        );
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    if mode == LineInference::All && outline.is_empty() && alignment.is_none() {
                        self.geometry.extend_line(
                            cursor,
                            first,
                            snapping,
                            &mut self.line_points,
                            hit,
                            &mut self.line_locks.inferred,
                        );
                    }
                }
            }
        } else {
            self.line_reference = None;
        }
        #[cfg(not(target_arch = "wasm32"))]
        let mut arc_preview = None;
        #[cfg(not(target_arch = "wasm32"))]
        if self.line_inference.is_some()
            && let (Some(cursor), Some(hit)) = (projection, construction.as_mut())
        {
            if display.axes {
                self.geometry.axis_source(cursor, tool, hit);
            }
            if self.plane_hint.is_none() && matches!(tool, ViewportTool::Sketch {
                mode: SketchMode::TwoPointArc, start: None, ..
            }) {
                self.geometry.arc_support(cursor, hit);
            }
            if let ViewportTool::Tape {
                start: Some(start),
                end: None,
            }
            | ViewportTool::TapeGuide { start, .. } = tool
            {
                self.geometry
                    .tape_end(cursor, start, hit, !ui.input(|i| i.modifiers.alt));
            } else if !ui.input(|i| i.modifiers.alt)
                && !matches!(self.rectangle_lock, RectangleLock::Direction(_))
            {
                let bulge = matches!(tool, ViewportTool::Sketch {
                    mode: SketchMode::TwoPointArc, second: Some(_), ..
                });
                if !bulge {
                    self.geometry.shape_end(cursor, tool, hit);
                }
                if let Some(start) = &self.arc_start {
                    arc_preview = start.infer(&self.geometry, cursor, tool, hit, snapping.edge);
                }
                if bulge {
                    self.geometry.shape_end(cursor, tool, hit);
                }
            }
        }
        let mut dial_degrees = None;
        let mut anchor = construction
            .filter(|_| {
                linked.is_some() || local_move
                    || tool.placing_origin()
                    || matches!(
                        tool,
                        ViewportTool::Rotate { .. }
                            | ViewportTool::Rectangle(Some(_))
                            | ViewportTool::Dimension { .. }
                            | ViewportTool::TextLabel { .. }
                            | ViewportTool::GuidePoint
                    )
            })
            .map(|s| self.geometry.resolve_pick(s));
        #[cfg(not(target_arch = "wasm32"))]
        let arc_start = construction.filter(|_| matches!(tool, ViewportTool::Sketch {
            mode: SketchMode::TwoPointArc, start: None, ..
        })).and_then(|hit| ArcStart::pick(&self.geometry, hit));
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(normal) = arc_start.as_ref().and_then(|start| start.normal)
            && self.plane_hint.is_none()
            && construction.is_some_and(|hit| hit.source.face.is_none())
            && let Some(pivot) = anchor.as_mut()
        {
            pivot.normal = normal;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if matches!(
            tool,
            ViewportTool::TerrainGrid(_)
                | ViewportTool::TerrainHeight
                | ViewportTool::TerrainSurface
        ) {
            anchor = construction.map(|hit| self.geometry.resolve_pick(hit));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let (Some(a), Some(p)) = (&alignment, anchor.as_mut()) {
            p.position = a.position.to_array();
        }
        // Reconstruct a snapped translation from the original grip. Its
        // rounded display coordinates must not add a lateral displacement.
        if let (Some(grip), Some(p), Some(plane), Some(hit)) =
            (linked, anchor.as_mut(), move_plane, construction)
            && let Some(axis) = move_axis.or_else(|| match hit.inference {
                Some(Inference::Axis(axis)) => Some(axis),
                _ => None,
            })
        {
            let origin = glam::DVec3::from(base.unwrap_or(grip.anchor).position);
            let dir = self.geometry.drawing_direction(axis);
            let delta = glam::DVec3::from(p.position) - Vec3::from(plane.position).as_dvec3();
            p.position = (origin + dir * dir.dot(delta)).to_array();
        }
        // Guide-point placement (including 3D text) keeps the actual face
        // under the pick, even at a snapped edge. A free point has a
        // construction plane but no supporting face.
        let mut plane_surface = anchor
            .filter(|_| !matches!(tool, ViewportTool::GuidePoint)
                || construction.is_some_and(|hit| hit.source.face.is_some()))
            .map(|p| p.normal);
        let mut drag_axis = None;
        if let Some(cursor) = projection {
            if let Some(press) = dial_press
                && let Some(mut center) = self.geometry.construction_with(
                    CursorProjection { pointer: press, ..cursor }, tool, snapping)
            {
                let mut pivot = self.geometry.resolve_pick(center);
                if self.plane_hint.is_none() && press.distance(cursor.pointer) > 8.0
                    && let Some(target) = anchor
                    && let Some(direction) = (glam::DVec3::from(target.position)
                        - glam::DVec3::from(pivot.position)).try_normalize()
                {
                    drag_axis = Some([Vec3::from(center.point.position), Vec3::from(target.display().position)]);
                    pivot.normal = direction.to_array();
                }
                plane_surface = Some(pivot.normal);
                pivot.normal = self.plane_hint.unwrap_or(pivot.normal);
                anchor = Some(pivot);
                center.point = pivot.display();
                construction = Some(center);
            } else if let Some(hit) = construction.as_mut() {
                if let Some(pivot) = anchor.as_mut().filter(|_| tool.placing_origin()) {
                    pivot.normal = self.plane_hint.unwrap_or(pivot.normal);
                    hit.point.normal = pivot.display().normal;
                    #[cfg(not(target_arch = "wasm32"))]
                    if matches!(tool, ViewportTool::Sketch {
                        mode: SketchMode::RotatedRectangle, start: None, ..
                    }) && matches!(hit.inference, Some(Inference::Face | Inference::FaceCenter))
                        && hit.source.face.is_some()
                    {
                        // Use the same on-plane corner for the gauge and the inset.
                        // A raw ray depth can lie several display ulps off a slope.
                        let raw = Vec3::from(hit.point.position).as_dvec3();
                        if raw.distance(glam::DVec3::from(pivot.position)) < 0.00005 {
                            hit.point.position = pivot.display().position;
                        }
                    }
                }
                let exact = !matches!(hit.inference, None | Some(Inference::Face));
                if let ViewportTool::Sketch {
                    mode: SketchMode::RotatedRectangle, start: Some(start), second, ..
                } = tool
                    && let Some(projected) = self.rectangle_lock.project(
                        second.unwrap_or(start.position), hit.point.position,
                    )
                {
                    // Project the raw point, bypassing the dial's 15° ticks.
                    if Vec3::from(projected).distance_squared(Vec3::from(hit.point.position)) > 1e-12 {
                        hit.inference = None;
                    }
                    hit.point.position = projected;
                } else {
                    (hit.point, dial_degrees) = dial::snap(
                        tool, cursor, hit.point, exact, self.geometry.drawing_frame, self.rotated_baseline,
                    );
                    if !exact && matches!(tool, ViewportTool::Rotate { center: Some(_), .. }) {
                        anchor = Some(hit.point.into());
                    }
                }
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(end) = anchor.as_mut()
                    && matches!(
                        tool,
                        ViewportTool::Dimension { .. } | ViewportTool::TextLabel { .. }
                    )
                {
                    self.geometry.annotation_end(
                        cursor,
                        tool,
                        end,
                        hit,
                        !ui.input(|i| i.modifiers.alt),
                    );
                }
                let force_square = shift || self.rectangle_lock == RectangleLock::Square;
                if let ViewportTool::Rectangle(Some(start)) = tool
                    && (!exact || force_square)
                    && let Some(square) = plane::square(
                        start,
                        anchor.unwrap_or_else(|| hit.point.into()),
                        force_square,
                    )
                {
                    hit.point = square.display();
                    hit.inference = None;
                    anchor = Some(square);
                }
            }
        }
        let clicked = if dial_press.is_some() {
            primary_release.is_some() && !ignore_release && rect.contains(drag_end.unwrap_or_default())
                && (drag_axis.is_some() || clicked || response.drag_stopped())
        } else {
            clicked
        };
        let point = construction.map(|sample| sample.point);
        // Freeze one proposal for this frame. The line, caption and release
        // all use the same endpoints, constraint and inferred cursor.
        #[cfg(not(target_arch = "wasm32"))]
        let mut tool = tool;
        #[cfg(not(target_arch = "wasm32"))]
        let dimension_placement = if let ViewportTool::Dimension {
            a: Some(a),
            b: Some(b),
            pull: Some(pull),
            preview,
            ..
        } = &mut tool
        {
            *preview = point.and_then(|p| pull.placement([*a, *b], p.position));
            *preview
        } else {
            None
        };
        // The visible offset boundary and the click must refer to the same face.
        let offset_candidate = if matches!(tool, ViewportTool::Offset { reference: None }) {
            projection.and_then(|cursor| self.geometry.offset_reference(cursor))
        } else {
            None
        };
        let object = if clicked && !grabbing_image {
            let pick = || {
                if matches!(tool, ViewportTool::Move(None)) && selection.is_empty() {
                    return self.geometry.move_owner(projection?, construction);
                }
                let cursor = projection.filter(|_| matches!(tool, ViewportTool::Select));
                let ray = dial_press.map(|p| frame.ray(rect, p)).or(ray);
                self.geometry.pick_target(cursor, ray)
                    .or_else(|| construction?.object.map(str::to_owned))
            };
            match tool {
                ViewportTool::Offset { .. } => offset_candidate.map(|(id, _)| id.to_owned()),
                ViewportTool::Extrude { face: None } =>
                    construction.and_then(|h| h.object.map(str::to_owned)),
                #[cfg(not(target_arch = "wasm32"))]
                ViewportTool::TerrainHeight => {
                    construction.and_then(|h| h.object.map(str::to_owned))
                }
                _ => pick(),
            }
        } else {
            None
        };
        let context_target = if focused && cube_face.is_none() && response.secondary_clicked() {
            response.interact_pointer_pos().and_then(|pointer| {
                let cursor = CursorProjection {
                    frame,
                    rect,
                    pointer,
                };
                self.geometry.pick_target(Some(cursor), Some(cursor.ray()))
            })
        } else {
            None
        };
        let texture_context = if focused && cube_face.is_none() && response.secondary_clicked() {
            response.interact_pointer_pos().and_then(|screen| {
                let ray = frame.ray(rect, screen);
                let hit = self.geometry.surface(ray)?;
                let id = hit.object?.to_owned();
                if context_target.as_deref() != Some(id.as_str()) {
                    return None;
                }
                let back = Vec3::from_array(hit.point.normal).dot(ray.direction) > 0.0;
                #[cfg(not(target_arch = "wasm32"))]
                let face = hit.source.face.and_then(|t| t.source_face).map(usize::from);
                #[cfg(target_arch = "wasm32")]
                let face = None;
                Some(TextureContext {
                    id,
                    face,
                    back,
                    point: hit.point.position,
                })
            })
        } else {
            None
        };
        let mut scale_grip = None;
        let mut offset_reference = None;
        let mut offset_distance = None;
        let mut scale_factor = None;
        let mut scale_release = false;
        #[cfg(not(target_arch = "wasm32"))]
        let mut scale_drafts = None;
        let mut cage_overlay = None;
        #[cfg(not(target_arch = "wasm32"))]
        let mut turn = None;
        let mut matrix = match (tool, point) {
            (ViewportTool::Move(Some(start)), Some(target)) if linked.is_none() && !local_move => Some(Mat4::from_translation(
                Vec3::from(target.position) - Vec3::from(start.position),
            )),
            (
                ViewportTool::Rotate {
                    center: Some(center),
                    arm: Some(arm),
                },
                Some(target),
            ) => {
                let degrees = dial_degrees.unwrap_or_else(|| center.degrees(arm, anchor.unwrap_or_else(|| target.into()).position));
                #[cfg(not(target_arch = "wasm32"))]
                { turn = Some((center, degrees)); }
                Some(TransformPreview::rotation(center, degrees))
            },
            _ => None,
        };
        if let ViewportTool::Scale {
            grip,
            about_center,
            uniform,
        } = tool
            && let Some((cage, axes)) = scale_cage
        {
            let candidates = self.geometry.scale_handles(cage, axes, frame);
            let cursor = interaction.map(|pointer| CursorProjection {
                frame,
                rect,
                pointer,
            });
            let hovered = cursor.and_then(|cursor| edit::nearest_handle(cursor, &candidates));
            let primary = egui::PointerButton::Primary;
            let press = press_origin.filter(|(button, _)| *button == primary).map(|(_, p)| p);
            let release = primary_release.map(|(_, p)| p);
            let dragged = response.drag_stopped_by(primary);
            if !focused || !positioned || middle_active || ignore_release {
                self.scale_drag = None;
            } else if grip.is_none()
                && let Some(press) = press.filter(|point| rect.contains(*point))
                && (owns_pointer
                    || response.contains_pointer()
                    || response.is_pointer_button_down_on()
                    || dragged)
                && !cube.is_some_and(|cube| cube.hit(cube_frame, press).is_some())
            {
                let cursor = CursorProjection {
                    frame,
                    rect,
                    pointer: press,
                };
                self.scale_drag =
                    edit::nearest_handle(cursor, &candidates).map(|handle| (handle, press));
            }
            let drag_grip = self.scale_drag.map(|(handle, _)| handle);
            let picked = grip.or(drag_grip);
            let quick_drag = self
                .scale_drag
                .zip(release)
                .is_some_and(|((_, start), end)| {
                    end.distance(start)
                        > ui.ctx()
                            .options(|options| options.input_options.max_click_dist)
                });
            let point = release.or(interaction);
            let factors = picked.zip(point).and_then(|(handle, point)| {
                let cursor = CursorProjection {frame, rect, pointer: point};
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(row) = &scale_picture {
                    return Geometry::picture_scale_at(row, handle, cursor, about_center, uniform);
                }
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(bounds) = picture_box {
                    return Geometry::picture_box_scale_at(bounds, handle, cursor, about_center, uniform);
                }
                self.geometry.scale_at(selection, handle, cursor, about_center, uniform)
            });
            scale_release = release.is_some() && (dragged || quick_drag)
                && drag_grip.is_some() && factors.is_some();
            if grip.is_some() || scale_release {
                scale_factor = factors;
            }
            scale_grip = picked.or(hovered);
            let active = picked.zip(factors.filter(|values| {
                values.iter().all(|f| f.is_finite() && f.abs() >= 1e-4)
                    && (picture_cage.is_some() || !self.geometry.native_scale() || values.iter().all(|v| *v > 0.))
                    && (grip.is_some() || primary_down || scale_release)
            }));
            #[cfg(not(target_arch = "wasm32"))]
            let active = if picture_cage.is_some() {
                active.filter(|(handle, values)| {
                    let anchor = handle.fractions(about_center);
                    let factors = values.map(f64::from);
                    let Some(motion) = self.reference_motion.as_ref() else { return false };
                    scale_drafts = motion.materials.iter().map(|name| {
                        let (index, row) = self.geometry.reference_images.iter().enumerate()
                            .find_map(|(i, im)| Some((i, im.source.as_ref().filter(|r| r.material == *name)?)))?;
                        let draft = if let Some(bounds) = picture_box {
                            bounds.scaled(row, anchor, factors)
                        } else {
                            row.scaled([anchor[0],anchor[1]], [factors[0],factors[1]])
                        }.ok()?;
                        Some((index, draft.corners()))
                    }).collect::<Option<std::collections::BTreeMap<_,_>>>();
                    scale_drafts.is_some()
                })
            } else { active };
            if picture_cage.is_none() {
                matrix = active.map(|(handle, values)| handle.matrix(about_center, values));
            }
            cage_overlay = Some((
                cage,
                axes,
                candidates,
                hovered,
                active.map(|(g, f)| (g.anchor(about_center), f)),
            ));
            if finish_previous || !primary_down {
                self.scale_drag = None;
            }
        } else {
            self.scale_drag = None;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if input_allowed {
            self.image_preview = self.reference_motion.as_ref().filter(|_| !copy || picture_cage.is_some()).and_then(|motion| {
                if picture_cage.is_some() { return scale_drafts.map(Arc::new); }
                let images = &self.geometry.reference_images;
                let mut drafts = std::collections::BTreeMap::new();
                let mut add = |name: &str| {
                    let (index, image) = images.iter().enumerate()
                        .find(|(_, im)| im.source.as_ref().is_some_and(|r| r.material == name))?;
                    let row = image.source.as_ref()?;
                    let corners = {
                        let tile = self.geometry.textures.get(&image.texture)?.tile.as_ref()?;
                        let draft = if let ViewportTool::Rotate { .. } = tool {
                            let (center, degrees) = turn.or(motion.turn)?;
                            row.rotated(center.position, formo_api::RotationAxis::Direction(center.normal), degrees, tile).ok()?
                        } else {
                            let start = motion.start.or_else(|| drag_anchor.as_ref().map(|(_, p)| *p))?;
                            let end = anchor.or_else(|| point.map(Into::into)).or(motion.target)?;
                            row.translated(self.linked_delta(start, end).to_array(), tile)?
                        };
                        draft.corners()
                    };
                    drafts.insert(index, corners);
                    Some(())
                };
                if motion.materials.is_empty() {
                    add(&image_base?.source.as_ref()?.material)?;
                } else {
                    for name in &motion.materials { add(name)?; }
                }
                Some(Arc::new(drafts))
            });
        }
        if grabbing_image || input_allowed && self.image_preview.is_some() || rotation_outline.is_some() || (!selected_guides.is_empty() && selection.is_empty()) {
            *preview = None;
        } else if let Some(matrix) = matrix {
            let objects = drag_anchor
                .as_ref()
                .and_then(|(id, _)| id.as_ref())
                .filter(|_| selection.is_empty())
                .map_or(selection, std::slice::from_ref);
            TransformPreview::set(
                preview,
                objects,
                matrix,
                matches!(tool, ViewportTool::Move(_) | ViewportTool::Rotate { .. }) && copy,
            );
        } else if input_allowed && matches!(tool, ViewportTool::Scale { .. }) {
            *preview = None;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.image_preview.is_none() && let Some(p) = preview.as_ref().filter(|p| !p.copy) {
            let pictures: std::collections::BTreeMap<_, _> = self.geometry.reference_images.iter().enumerate()
                .filter(|(_, im)| im.owner.as_ref().is_some_and(|id| p.ids.contains(id)))
                .map(|(i, im)| (i, im.corners.map(|v| p.matrix.transform_point3(Vec3::from_array(v)).to_array())))
                .collect();
            if !pictures.is_empty() { self.image_preview = Some(Arc::new(pictures)); }
        }
        let mut uniform = Uniform::view(frame, display, selected_index, photo.is_some());
        if inks.dark {
            uniform.apply_dark_workspace(display);
        }
        uniform.apply_model_selection(&self.geometry.modeling_aids, inks.accent);
        if let ViewportTool::TexturePosition(draft) = tool
            && let Some(&target) = self.geometry.ids.get(draft.id)
        {
            uniform.texture_position = [
                target,
                if draft.back { 1.0 } else { 0.0 },
                draft.face.map_or(0., |i| (i + 1) as f32),
                0.0,
            ];
            [uniform.texture_u, uniform.texture_v] = draft.uvw;
            uniform.selection[0] = 0.0;
        }
        let visible = sections.overlay.map_or(&self.geometry, |s| &s.0);
        paint_scene(
            self.slot,
            #[cfg(any(debug_assertions, feature = "qa-benchmark"))]
            self.paint_count.clone(),
            ui.painter(),
            canvas,
            rect,
            visible,
            self.watermarks(),
            uniform,
            display,
            photo.as_ref(),
            preview.as_ref(),
            part.filter(|p|p.partial()),
            visible.facing_preview(frame, self.image_preview.clone()),
            contour_groups,
        );
        let selected_ink = self.geometry.selection_ink(marker);
        for image in &self.geometry.reference_images {
            let Some(owner) = &image.owner else { continue };
            let stroke = Stroke::new(2_f32, selected_ink);
            let moving = preview.as_ref().filter(|p| p.ids.contains(owner));
            if selection.contains(owner) && moving.is_none_or(|p| p.copy)
                && let Some(points) = image.displayed(frame, image.corners)
            {
                draw_path(&painter, frame, rect, points.map(Vec3::from_array), true, stroke);
            }
            if let Some(p) = moving {
                let moved = image.corners.map(|v| p.matrix.transform_point3(Vec3::from_array(v)).to_array());
                if let Some(points) = image.displayed(frame, moved) {
                    draw_path(&painter, frame, rect, points.map(Vec3::from_array), true, stroke);
                }
            }
        }
        if let (Some(outline), Some(matrix)) = (rotation_outline, matrix) {
            let line = |edge| draw_path(&painter, frame, rect, edge, false, Stroke::new(1.8_f32, marker));
            if copy || part.is_none() || cfg!(target_arch = "wasm32") {
                for edge in outline {
                    line(edge.map(|p| matrix.transform_point3(p)));
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            if !copy && let (Some(part), Some((center, degrees))) = (part, turn) {
                for owner in part.parts() {
                    for &(edge, moving) in &owner.grip.segments {
                        line(std::array::from_fn(|i| if moving[i] {
                            matrix.transform_point3(edge[i])
                        } else { edge[i] }));
                    }
                    if owner.grip.connected { continue; }
                    for face in &owner.grip.folds {
                        for crease in face.turned(center.position, center.normal, degrees) {
                            line(crease.map(|p| Vec3::from_array(p.map(|x| x as f32))));
                        }
                    }
                }
            }
        }
        let composition_rect = match self.camera.frame_aspect {
            Some(aspect) if photo.is_none() => draw_camera_frame(&painter, rect, aspect),
            _ => rect,
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            let origin = ui.ctx().viewport_rect().min;
            self.recording.record(
                &self.camera,
                frame,
                _matrices,
                snapshot::Regions {
                    pass: ui.ctx().cumulative_pass_nr(),
                    display,
                    pane: canvas,
                    viewport: rect,
                    frame: composition_rect,
                    clip: painter.clip_rect(),
                    dpi: ui.ctx().pixels_per_point(),
                    window_origin: [origin.x, origin.y],
                },
            );
        }
        if let Some(guide) = self.camera.lens.composition_guide {
            crate::app::composition_guides::paint(
                &painter,
                composition_rect,
                guide,
                self.camera.lens.composition_turn,
            );
        }

        let edit_area = self
            .geometry
            .edit_bounds
            .and_then(|bounds| edit::screen_bounds(frame, rect, bounds))
            .map(|area| area.expand(8.0));
        if let Some(area) = edit_area {
            edit::draw_scope(&painter, rect, area);
        }
        if let Some(area) = zoom_box {
            edit::draw_box(&painter, area, true, marker);
        }
        let guide_matrix = match (tool, point) {
            (ViewportTool::Move(Some(start)), Some(p)) => Some(Mat4::from_translation(
                Vec3::from(p.position) - Vec3::from(start.position),
            )),
            (ViewportTool::MoveBoundary(grip), Some(p)) => Some(Mat4::from_translation(
                grip.outward * grip.distance(p.position.into()),
            )),
            (ViewportTool::Rotate { .. }, _) => matrix,
            _ => None,
        };
        visible.draw_guides(
            &painter,
            frame,
            rect,
            uniform.workspace_wire[3] > 0.,
            marker,
            selected_guides,
            guide_matrix.map(|m| (moving_guides, m, copy)),
        );
        let editing_box = match tool {
            ViewportTool::SectionBox(section, drag) if focused && navigation.is_none() => Some((section, drag)),
            _ => None,
        };
        if photo.as_ref().is_none_or(|photo| photo.show_model) {
            visible.draw_annotations_with_box(
                &painter,
                frame,
                rect,
                uniform.workspace_wire[3] > 0.,
                inks.accent,
                editing_box.map(|(section, _)| section.uid),
                sections.selected,
                &self.selected_dimensions,
                &self.selected_leaders,
            );
        }
        #[cfg(not(target_arch="wasm32"))]
        if !copy && !self.selected_dimensions.is_empty()
            && matches!(tool, ViewportTool::Move(Some(_)) | ViewportTool::MoveBoundary(_) | ViewportTool::Rotate { .. })
            && let Some(m) = guide_matrix
        {
            self.preview_dimensions(&painter, frame, rect, selection, part.map(Arc::as_ref), tool, m, marker);
        }
        // A locked frame still consumes the hit above a loose face, but
        // must not display a move or rotation grip.
        if let Some(Ok((id, point))) = section_hit
            && section_grab.is_none() && !copy
            && self.geometry.section_frames.iter().any(|s| s.uid == id && s.editable)
            && let Some(pixel) = frame.screen(rect, point.display().position.into())
        {
            painter.circle_stroke(pixel, 6.0, Stroke::new(2.0_f32, marker));
        }
        for label in visible.text_labels.iter().filter(|l| {
            !self.selected_leaders.is_empty()
                && l.index().is_some_and(|i| self.selected_leaders.binary_search(&i).is_ok())
        }) {
            #[cfg(not(target_arch = "wasm32"))]
            if !copy
                && matches!(tool, ViewportTool::Move(Some(_)) | ViewportTool::MoveBoundary(_))
                && let Some(translation) = guide_matrix
            {
                label.preview_offset(&painter, frame, rect, translation.w_axis.truncate(), marker);
            }
            let ink = selected_ink;
            draw_path(
                &painter,
                frame,
                rect,
                [label.anchor, label.position].map(Vec3::from_array),
                false,
                Stroke::new(2_f32, ink),
            );
            if let Some((pos, align)) = label.text_origin(frame, rect) {
                let layout = painter.layout_no_wrap(
                    label.text.clone(),
                    egui::FontId::proportional(14.),
                    ink,
                );
                painter.rect_stroke(
                    align.anchor_size(pos, layout.size()).expand(3.),
                    2.,
                    Stroke::new(1_f32, ink),
                    egui::StrokeKind::Outside,
                );
            }
        }
        let section_grip = editing_box.and_then(|(section, drag)| {
            let press = press_origin.and_then(|(button, point)| {
                (owns_pointer && button == egui::PointerButton::Primary && rect.contains(point)
                    && !cube.is_some_and(|cube| cube.hit(cube_frame, point).is_some()))
                    .then_some(point)
            });
            let release = primary_release.filter(|_| owns_pointer && !ignore_release).map(|(_, pos)| pos);
            let cursor = if owns_pointer { drag_end } else { pointer };
            let snap = release.or(cursor)
                .and_then(|pointer| self.geometry.edge_at(CursorProjection {frame,rect,pointer}, EdgePick::Snap(None)))
                .filter(|e| e.endpoint)
                .map(|e| e.point);
            section.edit(&painter, frame, rect, [press, cursor, release], drag, snap)
        });
        if let Some(segment) = drag_axis {
            draw_preview_path(&painter, frame, rect, segment, false, inks.preview(1.6, None));
        }
        let tool = match (tool, point) {
            (ViewportTool::Rectangle(Some(start)), Some(end)) if copy =>
                ViewportTool::Rectangle(Some(start.opposite(end.position))),
            _ => tool,
        };
        if let ViewportTool::Sketch { mode: SketchMode::Protractor,
            start: Some(center), second: Some(_), .. } = tool
            && !copy && let Some(end) = point
        {
            let p = Vec3::from(center.position);
            if let Some(direction) = (Vec3::from(end.position) - p).try_normalize() {
                draw_guide_segment(&painter, frame, rect, guide_span(p, direction, frame, bounds), inks.guide());
            }
        }
        if let Some(hit) = construction {
            plane::hover(&painter, frame, rect, tool, hit, copy, &self.geometry, marker);
        }
        let preview_ink = match self
            .line_locks
            .mark()
            .or_else(|| construction.and_then(|s| s.inference))
        {
            Some(Inference::Axis(axis)) => Some(axis.color()),
            #[cfg(not(target_arch = "wasm32"))]
            Some(Inference::HalfCircle) => Some(feedback::HALF_CIRCLE_INK),
            #[cfg(not(target_arch = "wasm32"))]
            Some(Inference::ArcCorner) => Some(arc::CORNER),
            #[cfg(not(target_arch = "wasm32"))]
            Some(Inference::ArcTangent) => Some(arc::TANGENT),
            #[cfg(not(target_arch = "wasm32"))]
            Some(Inference::Through(_) | Inference::FromPair(..) | Inference::Extension(_)) => {
                Some(axis::RELATIVE_INK)
            }
            Some(Inference::Parallel | Inference::Perpendicular | Inference::FaceNormal) => {
                Some(axis::RELATIVE_INK)
            }
            _ => self.axis_lock.map(ModelAxis::color),
        };
        // A circle with a custom segment count uses the polygon preview.
        if (copy || matches!(tool, ViewportTool::GuideCircle(_)))
            && let (ViewportTool::GuideCircle(Some(center)) | ViewportTool::Circle(Some(center))
                | ViewportTool::Polygon { center: Some(center), .. }, Some(rim)) = (tool, point)
        {
            let origin = Vec3::from(center.position);
            let normal = Vec3::from(center.normal).normalize_or_zero();
            let radius = normal.cross(Vec3::from(rim.position) - origin).length();
            draw_guide_circle(&painter, frame, rect, origin, normal, radius, inks.guide());
        } else {
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(preview) = &arc_preview {
                preview.paint(&painter, frame, rect);
            } else {
                draw_tool_preview(&painter, frame, rect, &self.geometry, tool, point, inks, preview_ink, self.rotated_baseline);
            }
            #[cfg(target_arch = "wasm32")]
            draw_tool_preview(&painter, frame, rect, &self.geometry, tool, point, inks, preview_ink, self.rotated_baseline);
        }
        if let ViewportTool::Offset { reference } = tool {
            offset_reference = offset_candidate.map(|(_, anchor)| anchor);
            let active = reference.or(offset_reference);
            if let Some(anchor) = active {
                let outline = offset_candidate.map(|(id, _)| id).or(selected)
                    .and_then(|id| self.geometry.offset_loops(id, anchor.panel));
                if reference.is_some() {
                    offset_distance = point.map(|point| {
                        let shift =
                            Vec3::from_array(point.position) - Vec3::from_array(anchor.position);
                        shift.dot(Vec3::from_array(anchor.inward))
                    });
                }
                draw_offset_preview(
                    &painter,
                    frame,
                    rect,
                    outline.as_deref(),
                    anchor,
                    offset_distance,
                    inks,
                );
            }
        }
        let live_scale = cage_overlay.as_ref().and_then(|(_, _, _, _, active)| active.map(|(_, f)| f));
        if let Some((cage, axes, handles, hovered, active)) = cage_overlay {
            edit::scale_cage(&painter, frame, rect, cage, axes, &handles, hovered, active, marker);
        }
        let texture_pointer = if let ViewportTool::TexturePosition(draft) = tool {
            texture_placement::draw(&painter, frame, rect, draft);
            if focused && navigation.is_none() && !middle_active {
                // The user can release Ctrl or press it again before repaint.
                let free = ui.input(|input| {
                    if primary_release.is_some() {
                        for event in input.events.iter().rev() {
                            if let egui::Event::PointerButton {
                                button: egui::PointerButton::Primary, pressed: false, modifiers, ..
                            } = event {
                                return modifiers.ctrl;
                            }
                        }
                    }
                    input.modifiers.ctrl
                });
                let sample = |pixel, offset| self.geometry.texture_pointer(draft, frame, rect, pixel, free, offset);
                let press = press_origin.and_then(|(button, pixel)| {
                    (button == egui::PointerButton::Primary && rect.contains(pixel)
                        && (owns_pointer || response.contains_pointer() || response.is_pointer_button_down_on())
                        && !cube.is_some_and(|cube| cube.hit(cube_frame, pixel).is_some()))
                        .then_some(pixel)
                }).and_then(|pixel| sample(pixel, None));
                let offset = draft.red_grab_offset.or_else(|| {
                    let pressed = press?;
                    (pressed.pin == Some(0) && draft.lifted.is_none())
                        .then(|| draft.pins[0] - pressed.world)
                });
                let latest = primary_release.map(|(_, pos)| pos)
                    .or(if owns_pointer { interaction } else { pointer })
                    .and_then(|pixel| sample(pixel, offset));
                if let Some(snap) = latest.and_then(|sample| sample.snapped)
                    .and_then(|point| frame.screen(rect, point))
                {
                    painter.circle_stroke(snap, 5.0, Stroke::new(1.5_f32, marker));
                }
                Some(TexturePointer { press, latest, release: primary_release.is_some(), down: primary_down, free })
            } else {
                None
            }
        } else {
            None
        };
        let mut scale_pivot = None;
        let mut scale_fraction = None;
        if let ViewportTool::PreciseScale { pick, pivot } = tool {
            if let Some((cage, axes)) = scale_cage {
                let handles = self.geometry.scale_handles(cage, axes, frame);
                let hovered = (pick == Some(ScalePivotPick::Box))
                    .then(|| projection.and_then(|cursor| edit::nearest_handle(cursor, &handles)))
                    .flatten();
                edit::scale_cage(&painter, frame, rect, cage, axes, &handles, hovered, None, marker);
                if clicked {
                    scale_fraction = hovered.map(|g| g.fractions(false).map(|f| 1. - f));
                    scale_pivot = match pick {
                        Some(ScalePivotPick::Box) => hovered.map(|grip| grip.handle.map(f64::from)),
                        Some(ScalePivotPick::Inference) => construction
                            .filter(|sample| sample.inference.is_some())
                            .map(|sample| self.geometry.resolve_pick(sample).position),
                        None => None,
                    };
                }
            }
            if let Some(pixel) = pivot.and_then(|p| frame.screen(rect, Vec3::from_array(p))) {
                let colors = crate::chrome::colors(ui);
                painter.circle(pixel, 5.0, colors.panel, Stroke::new(1.5_f32, marker));
                let leader = pixel - Vec2::new(0.0, 25.0);
                painter.line_segment(
                    [pixel - Vec2::new(0.0, 5.0), leader],
                    Stroke::new(1.0_f32, marker),
                );
                painter.text(
                    leader - Vec2::new(5.0, 0.0),
                    egui::Align2::RIGHT_CENTER,
                    if self.chinese { "基点" } else { "Pivot" },
                    egui::FontId::proportional(14.0),
                    colors.ink,
                );
            }
        }
        let flip_axis = if let ViewportTool::Flip(locked) = tool
            && let Some((bounds, _)) = scale_cage
        {
            let axes = self.geometry.display_frame().map_or([Vec3::X, Vec3::Y, Vec3::Z], |[_, x, y, z]| {
                [x, y, z].map(Vec3::from_array)
            });
            edit::flip_planes(&painter, frame, rect, bounds, axes, projection, locked)
        } else {
            None
        };
        if let ViewportTool::Solid { first, cutter } = tool {
            let first_label = if cutter {
                if self.chinese { "切割体" } else { "Cutter" }
            } else {
                if self.chinese { "第一个实体" } else { "First solid" }
            };
            let target_label = if cutter {
                if self.chinese { "目标实体" } else { "Target" }
            } else {
                if self.chinese { "下一个实体" } else { "Next solid" }
            };
            let first_badge = first
                .and_then(|point| frame.screen(rect, Vec3::from_array(point)))
                .map(|pixel| draw_solid_pick(&painter, pixel, "1", first_label, true, None));
            if let Some(pixel) = construction
                .filter(|hit| hit.object.is_some_and(|id| {
                    self.geometry.groups.contains(id)
                        && (first.is_none() || !selection.iter().any(|picked| picked == id))
                }))
                .and_then(|hit| frame.screen(rect, Vec3::from_array(hit.point.position)))
            {
                if first.is_some() {
                    draw_solid_pick(&painter, pixel, "2", target_label, false, first_badge);
                } else {
                    draw_solid_pick(&painter, pixel, "1", first_label, false, None);
                }
            } else if let Some(pixel) = pointer {
                let at = solid_feedback_rect(rect, pixel, Vec2::splat(18.0), first_badge).center();
                painter.circle(at, 8.0, crate::chrome::colors(ui).panel, Stroke::new(1.0_f32, marker));
                for dy in [-3., 3.] {
                    let diagonal = Vec2::new(3., dy);
                    painter.line_segment([at - diagonal, at + diagonal], Stroke::new(1.4_f32, marker));
                }
            }
        }
        let mut box_hits = None;
        #[cfg_attr(target_arch="wasm32",allow(unused_mut))]
        let mut box_guides = Vec::new();
        #[cfg(not(target_arch = "wasm32"))]
        let mut box_parts = None;
        #[cfg(not(target_arch = "wasm32"))]
        let mut box_references = Vec::new();
        #[cfg_attr(target_arch = "wasm32",allow(unused_mut))]
        let mut box_leaders = Vec::new();
        #[cfg_attr(target_arch="wasm32",allow(unused_mut))]
        let mut box_dimensions=Vec::new();
        if !on_cube && matches!(tool, ViewportTool::Select) && focused && positioned && !middle_active && !ignore_release {
            let primary_release =
                released.filter(|(button, _)| *button == egui::PointerButton::Primary);
            if response.drag_started_by(egui::PointerButton::Primary) {
                self.box_start = ui
                    .input(|input| input.pointer.press_origin())
                    .or(press_point);
            }
            if self.box_start.is_none() && let Some((start, (_,end)))=press_point.zip(primary_release)
                && start.distance(end)>ui.ctx().options(|o|o.input_options.max_click_dist) {
                self.box_start=Some(start);
            }
            if let (Some(start), Some(end)) = (
                self.box_start,
                primary_release.map(|(_, end)| end).or(interaction),
            ) {
                let end = end.clamp(rect.min, rect.max);
                let crossing = end.x < start.x;
                let area = Rect::from_two_pos(start, end);
                if primary_release.is_some()
                    || response.drag_stopped_by(egui::PointerButton::Primary)
                {
                    let owners = self.geometry.box_select(frame, rect, area, crossing);
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        let mods = release_modifiers;
                        let combining = (mods.ctrl || mods.shift) && part.is_some_and(|p| p.requires_element_rows());
                        let pick = self.geometry.box_parts(frame, rect, area, crossing, &owners, combining);
                        box_guides=self.geometry.box_guides(frame,rect,area,crossing);
                        box_leaders = self.geometry.box_leaders(frame, rect, area, crossing);
                        box_dimensions=self.geometry.box_dimensions(frame,rect,area,crossing);
                        if owners.is_empty() && pick.is_none() && box_guides.is_empty()
                            && box_leaders.is_empty() && box_dimensions.is_empty() {
                            box_references = self.geometry.box_references(frame, rect, area, crossing);
                        }
                        box_parts=if owners.is_empty() && pick.is_none() && (mods.ctrl || mods.shift) {
                            Some(BoundaryPick::Guides(std::mem::take(&mut box_guides)))
                        } else {
                            self.geometry.combine_hits(part.map(Arc::as_ref),selection,pick,&owners,mods)
                        };
                    }
                    box_hits = Some(owners);
                } else if primary_down {
                    edit::draw_box(&painter, area, crossing, marker);
                }
            }
            if finish_previous || !primary_down {
                self.box_start = None;
            }
        } else if !window_tool {
            self.box_start = None;
        }
        if !matches!(tool, ViewportTool::Bevel { .. })
            && preview
                .as_ref()
                .is_none_or(|p| p.copy || p.ids.as_ref() != selection)
        {
            self.geometry.draw_outlines(
                &painter,
                frame,
                rect,
                marker,
                whole_ids().filter(|id| {
                    !is_contour_group(id)
                        && (Some(*id) != selected || id.starts_with("edge-"))
                        && preview
                            .as_ref()
                            .is_none_or(|p| p.copy || !p.ids.iter().any(|moved| moved == id))
                }),
                |p| p,
            );
        }
        // Keep both ends when a complete drag arrives between repaints.
        #[cfg(not(target_arch = "wasm32"))]
        let bevel_press = press_point.filter(|&start| {
            matches!(tool, ViewportTool::Bevel { .. })
                && matches!(cursor, Some(ViewportCursor::Tool))
                && !middle_active
                && !ignore_release
                && press_origin == Some((egui::PointerButton::Primary, start))
        });
        let bevel_target = if let ViewportTool::Bevel {
            vertices,
            targets,
            preview,
            curves,
        } = tool
        {
            #[cfg(not(target_arch = "wasm32"))]
            let service = self.geometry.pick_sources.is_empty();
            #[cfg(target_arch = "wasm32")]
            let service = true;
            let hit = projection
                .filter(|_| service)
                .and_then(|cursor| self.geometry.edge_at(cursor, EdgePick::Bevel));
            let hovered = hit.and_then(|hit| {
                let end = vertices.then(|| {
                    usize::from(
                        hit.point
                            .distance_squared(Vec3::from_array(hit.edge.points[1]))
                            < hit
                                .point
                                .distance_squared(Vec3::from_array(hit.edge.points[0])),
                    )
                });
                Some(BevelTarget {
                    id: hit.edge.id.clone()?,
                    #[cfg(not(target_arch = "wasm32"))]
                    original: None,
                    end,
                })
            });
            #[cfg(not(target_arch = "wasm32"))]
            let hovered = if service {
                hovered
            } else {
                bevel_press
                    .map(|pointer| CursorProjection {
                        frame,
                        rect,
                        pointer,
                    })
                    .or(projection)
                    .and_then(|c| self.geometry.bevel_hit(c, vertices))
            };
            for (points, closed) in preview
                .iter()
                .map(|points| (points, true))
                .chain(curves.iter().map(|points| (points, false)))
            {
                draw_path(
                    &painter,
                    frame,
                    rect,
                    points.iter().copied().map(Vec3::from_array),
                    closed,
                    Stroke::new(1.1_f32, marker.gamma_multiply(0.65)),
                );
            }
            let handle_fill = crate::chrome::colors(ui).panel;
            for target in targets.iter().chain(hovered.iter()) {
                let service = || {
                    self.geometry
                        .line_segments
                        .iter()
                        .find(|edge| edge.id.as_ref() == Some(&target.id))
                        .map(|e| e.points.map(Vec3::from_array))
                };
                #[cfg(not(target_arch = "wasm32"))]
                let points = if let Some(i) = target.original {
                    self.copy_source(&target.id)
                        .and_then(|s| s.edge(i))
                        .map(|e| e.map(|p| Vec3::from_array(p.map(|v| v as f32))))
                } else {
                    service()
                };
                #[cfg(target_arch = "wasm32")]
                let points = service();
                let Some(points) = points else { continue };
                if !vertices {
                    draw_path(
                        &painter,
                        frame,
                        rect,
                        points,
                        false,
                        Stroke::new(1.8_f32, marker),
                    );
                }
                for (index, point) in points.into_iter().enumerate() {
                    if target.end.is_none_or(|end| end == index)
                        && let Some(pixel) = frame.screen(rect, point)
                    {
                        painter.circle(pixel, 3.25, handle_fill, Stroke::new(1.0_f32, marker));
                    }
                }
            }
            hovered
        } else {
            None
        };
        let outside_group = clicked
            && self.geometry.drawing_frame.is_some()
            && object.is_none()
            && pointer.is_some_and(|pos| edit_area.is_none_or(|area| !area.contains(pos)));
        if let Some(part) = part {
            for &(_, point) in part.parts().flat_map(|p|&p.vertices) {
                if let Some(pixel) = frame.screen(rect, point)
                    && self.geometry.visible_at(CursorProjection { frame, rect, pointer: pixel }, point, pixel)
                {
                    painter.circle_filled(pixel, 5., Color32::WHITE);
                    painter.circle_filled(pixel, 3.7, selected_ink);
                }
            }
        }
        if let Some(grip) = linked.filter(|g|g.kind!="guide") {
            let origin = base.unwrap_or(grip.anchor).display().position;
            let delta = point.map_or(Vec3::ZERO, |p| Vec3::from(p.position) - Vec3::from(origin));
            grip.preview(&painter, frame, rect, delta, copy, marker);
        } else if let ViewportTool::MoveBoundary(grip) = tool {
            grip.preview(&painter, frame, rect, point, marker);
        } else if let Some(BoundaryPick::Edge(_, grip)) = &hover_boundary {
            grip.preview(&painter, frame, rect, None, marker);
        }
        let extrude_height = if let ViewportTool::Extrude {
            face: Some(pull),
        } = tool
        {
            let height = projection.and_then(|cursor| {
                let (height, reference) = self.geometry.extrusion_height(cursor, pull, snapping)?;
                construction = reference;
                Some(height)
            });
            if let Some(height) = height {
                self.geometry.draw_extrude_preview(
                    &painter, frame, rect, (pull.object, pull.region), pull.start, height as f32, inks,
                );
            }
            height
        } else {
            None
        };
        let mut freehand = Vec::new();
        if matches!(tool, ViewportTool::Freehand) && focused && owns_pointer && navigation.is_none() {
            if let Some((egui::PointerButton::Primary, press)) = press_origin
                && rect.contains(press)
                && !cube.is_some_and(|cube| cube.hit(cube_frame, press).is_some())
            {
                let ray = frame.ray(rect, press);
                let start = self.geometry.surface(ray).map(|hit| hit.point).or_else(|| {
                    let [origin, _, _, normal] = self.geometry.display_frame()
                        .unwrap_or([Vec3::ZERO.to_array(), Vec3::X.to_array(), Vec3::Y.to_array(), Vec3::Z.to_array()]);
                    ray.plane(Vec3::from_array(origin), Vec3::from_array(normal)).map(|point| {
                        ConstructionPoint { position: point.to_array(), normal }
                    })
                });
                if let Some(start) = start {
                    self.freehand = FreehandStroke::default();
                    self.freehand.plane = Some(start);
                    self.freehand.add(press, Vec3::from_array(start.position));
                }
            }
            if let Some(plane) = self.freehand.plane
                && let Some(pixel) = drag_end.map(|p| p.clamp(rect.min, rect.max))
                && let Some(point) = frame.ray(rect, pixel).plane(
                    Vec3::from_array(plane.position), Vec3::from_array(plane.normal),
                )
            {
                self.freehand.add(pixel, point);
            }
            draw_path(
                &painter, frame, rect, self.freehand.samples.iter().map(|(_, p)| *p), false,
                Stroke::new(1.5_f32, marker),
            );
            if primary_release.is_some() {
                freehand = self.freehand.finish();
            }
        } else if self.freehand.plane.is_some() {
            self.freehand = FreehandStroke::default();
        }
        let erase_ids =
            if let ViewportTool::Erase(paths) = tool
                && focused && positioned && navigation.is_none()
            {
                let start = press_origin.and_then(|(button, point)| {
                    (button == egui::PointerButton::Primary
                        && rect.contains(point)
                        && (owns_pointer
                            || response.is_pointer_button_down_on()
                            || response.contains_pointer())
                        && !cube.is_some_and(|cube| cube.hit(cube_frame, point).is_some()))
                    .then_some(point)
                });
                let cursor = if owns_pointer && (start.is_some() || self.eraser.last.is_some()) {
                    interaction
                        .or_else(|| released.map(|(_, end)| end))
                        .map(|p| p.clamp(rect.min, rect.max))
                } else {
                    interaction.filter(|point| rect.contains(*point) && cube_face.is_none())
                };
                let released =
                    ui.input(|input| input.pointer.button_released(egui::PointerButton::Primary));
                let pointer_down =
                    primary_down && (owns_pointer || response.is_pointer_button_down_on());
                // Latch modifiers on the actual press event. A quick stroke
                // can reach button-up and modifier-up before our next frame.
                if start.is_some() || self.eraser.last.is_none() {
                    self.eraser.mode = ui.input(|i| EraseMode::from_input(i));
                }
                self.eraser.update(
                    &self.geometry,
                    paths,
                    &painter,
                    frame,
                    rect,
                    cursor,
                    pointer_down,
                    start,
                    released,
                    primary_clicked,
                )
            } else {
                self.eraser = EraseStroke::default();
                Vec::new()
            };
        #[cfg(not(target_arch = "wasm32"))]
        let cue = construction.map(|mut h| {
            if let Some(a) = alignment {
                h.inference = Some(a.mark);
            }
            h
        });
        #[cfg(target_arch = "wasm32")]
        let cue = construction;
        feedback::draw(&painter, frame, rect, tool, pointer, cue,
            &self.length_format, self.chinese, extrude_height.map(|h| h as f32), offset_distance,
            live_scale.or(scale_factor), &self.geometry, self.rotated_baseline);
        if let Some(cube) = cube {
            draw_orientation(&painter, self.camera.cube_frame(frame), cube, self.chinese, &mut self.cube_labels);
        }
        let boundary_pick = pressed_boundary.or_else(|| hover_boundary.filter(|_| clicked));
        #[cfg(not(target_arch = "wasm32"))]
        let boundary_pick = if picking_link && clicked {
            Some(projection.zip(construction)
                .and_then(|(cursor,hit)| self.geometry.linked_pick(cursor, selection, hit))
                .unwrap_or(BoundaryPick::Blocked))
        } else { boundary_pick };
        #[cfg(not(target_arch = "wasm32"))]
        let boundary_pick = if clicked && !grabbing_image && matches!(tool, ViewportTool::Rotate { center: None, .. })
            && section_grab.is_none() && selection.is_empty() && selected_guides.is_empty()
            && !self.geometry.editable_sources.is_empty()
        {
            // Dragging the axis can end over a different object. Resolve a single
            // element at the pivot, independent of multi-click and Ctrl state.
            let cursor = dial_press.map(|pointer| CursorProjection { frame, rect, pointer }).or(projection);
            cursor.and_then(|c| self.geometry.part_pick(c, None, ui.input(|i| i.time), 0., 0.))
                .or_else(|| object.as_ref()
                    .filter(|id| self.geometry.editable_sources.contains_key(*id))
                    .map(|_| BoundaryPick::Blocked))
        } else { boundary_pick };
        #[cfg(not(target_arch = "wasm32"))]
        let boundary_pick = if clicked && matches!(tool, ViewportTool::Select)
            && (!self.geometry.editable_sources.is_empty() || !self.geometry.guides.is_empty())
        {
            let modifiers = release_modifiers;
            let (delay, radius) = ui.ctx().options(|o|
                (o.input_options.max_double_click_delay, o.input_options.max_click_dist));
            let previous = part.map(Arc::as_ref);
            let repeated = previous.filter(|p| !modifiers.shift && p.additive == modifiers.ctrl);
            let pick = projection.and_then(|cursor| self.geometry.part_pick(
                cursor, repeated, ui.input(|i| i.time), delay, radius));
            let guide = projection.and_then(|cursor|
                self.geometry.selection_guide(cursor, object.as_deref(), pick.as_ref()));
            if guide.is_some() {
                guide
            } else if pick.is_none() && object.is_none() && (modifiers.ctrl || modifiers.shift) {
                part.cloned().map(BoundaryPick::Selected)
            } else {
                self.geometry.combine_hits(previous, selection, pick, object.as_slice(), modifiers)
            }
        } else { boundary_pick };
        #[cfg(not(target_arch = "wasm32"))]
        let boundary_pick=if box_parts.is_some() {
            box_hits=None;
            box_parts
        } else {boundary_pick};
        #[cfg(not(target_arch="wasm32"))]
        let boundary_pick = if self.eraser.last.is_none() && std::mem::take(&mut self.eraser.blocked) {
            self.eraser.local.clear();
            Some(BoundaryPick::Blocked)
        } else if self.eraser.last.is_none() && !self.eraser.local.is_empty() {
            let mut by_owner = std::collections::BTreeMap::<_, Vec<_>>::new();
            for (id, edge) in std::mem::take(&mut self.eraser.local) {
                by_owner.entry(id).or_default().push(edge);
            }
            if self.eraser.mode != EraseMode::Erase {
                Some(BoundaryPick::StyleEdges(by_owner))
            } else {
                let parts = by_owner.into_iter().map(|(id, edges)| {
                    match self.geometry.edge_selection(&id, edges, vec![], rect.center())? {
                        BoundaryPick::Selected(p) => Some(p),
                        _ => None,
                    }
                }).collect::<Option<Vec<_>>>();
                Some(parts.map_or(BoundaryPick::Blocked, PartSelection::gather))
            }
        } else {
            boundary_pick
        };
        #[cfg(not(target_arch = "wasm32"))]
        let mut reference_pick = if grabbing_image && (clicked || transform_drag) {
            image_base.and_then(|image| Some((image.texture.clone(), image.source.clone()?)))
        } else if clicked && (matches!(tool, ViewportTool::Select)
            || matches!(tool, ViewportTool::Scale { grip: None, .. })
                && scale_grip.is_none() && self.reference_motion.is_some())
            && box_hits.is_none() && !matches!(boundary_pick, Some(BoundaryPick::Linked(_, _)))
            && !self.geometry.reference_images.is_empty()
        {
            projection.and_then(|cursor| self.geometry.reference_under(cursor))
                .and_then(|image| Some((image.texture.clone(), image.source.clone()?)))
        } else {
            None
        };
        #[cfg(not(target_arch = "wasm32"))]
        let boundary_pick = if matches!(tool, ViewportTool::PaintEdges) {
            let edge = projection
                .filter(|_| display.edges)
                .and_then(|c| self.geometry.visible_local_edge(c, EdgePick::LocalEdge))
                .filter(|e| !e.soft);
            if let Some(edge) = edge
                && let [Some(a), Some(b)] =
                    edge.points.map(|p| frame.screen(rect, Vec3::from_array(p)))
            {
                painter.line_segment([a, b], Stroke::new(3_f32, marker));
            }
            clicked.then(|| {
                edge.and_then(|e| {
                    Some(BoundaryPick::PaintEdge(
                        e.object.clone()?,
                        usize::from(e.source_edge?),
                    ))
                })
                .unwrap_or(BoundaryPick::Blocked)
            })
        } else if clicked && matches!(tool, ViewportTool::Paint) {
            ray.and_then(|ray| {
                let face = self.geometry.first_hit(ray);
                if let Some((_, image)) = self.geometry.front_image(ray, face.map(|p| p.0), face.is_some())
                {
                    let Some(source) = &image.source else { return Some(BoundaryPick::Blocked) };
                    reference_pick = Some((image.texture.clone(), source.clone()));
                    return Some(BoundaryPick::Blocked);
                }
                let (_, t) = face?;
                let (id, face) = (t.object.as_ref()?, usize::from(t.source_face?));
                if !self.geometry.editable_sources.contains_key(id) {
                    return Some(BoundaryPick::Blocked);
                }
                let [a, b, c] = t.points.map(Vec3::from_array);
                let side = (b - a).cross(c - a).dot(ray.direction);
                if side == 0. {
                    return Some(BoundaryPick::Blocked);
                }
                Some(BoundaryPick::PaintFace(id.clone(), face, side > 0.))
            })
        } else {
            boundary_pick
        };
        #[cfg(not(target_arch="wasm32"))]
        let boundary_pick=if clicked && matches!(tool,ViewportTool::Select)&&object.is_none()
            && matches!(boundary_pick,None|Some(BoundaryPick::ClearParts))&&box_hits.is_none()
            && !release_modifiers.shift && !release_modifiers.ctrl {
            pointer.and_then(|p|self.section_box_at(p,None)).map(BoundaryPick::SectionBox).or(boundary_pick)
        }else{boundary_pick};
        #[cfg(not(target_arch = "wasm32"))]
        let plane_pick = if sections.selectable && focused && matches!(tool, ViewportTool::Select)
            && cube_face.is_none() && box_hits.is_none()
            && photo.as_ref().is_none_or(|photo| photo.show_model)
            && !self.geometry.section_frames.is_empty()
        {
            if response.secondary_clicked() {
                response.interact_pointer_pos().and_then(|pointer| self.geometry.selectable_plane(
                    CursorProjection { frame, rect, pointer }, &painter, context_target.as_deref()))
            } else if clicked && !release_modifiers.shift && !release_modifiers.ctrl {
                projection.and_then(|cursor| self.geometry.selectable_plane(cursor, &painter, object.as_deref()))
            } else { None }
        } else { None };
        #[cfg(target_arch = "wasm32")]
        let plane_pick = None;
        #[cfg(not(target_arch = "wasm32"))]
        let (hover_delete, hover_delete_group) = if matches!(tool, ViewportTool::Select)
            && focused && response.hovered() && !self.plugin_input
            && selection.is_empty() && selected_guides.is_empty()
            && self.selected_leaders.is_empty() && self.selected_dimensions.is_empty()
            && sections.selected.is_none() && sections.overlay.is_none()
            && self.shows_model() && preview.is_none()
            && !clicked && !ignore_release && !model_drag && box_hits.is_none()
            && navigation.is_none() && cube_face.is_none() && zoom_factor == 1.
            && ui.ctx().data(|d| d.get_temp::<u64>(egui::Id::new("formo-hover-delete")))
                == Some(ui.ctx().cumulative_frame_nr())
            && ui.input(|i| !i.pointer.any_down() && i.smooth_scroll_delta == Vec2::ZERO
                && !i.events.iter().any(|e| matches!(e,
                    egui::Event::PointerButton { .. } | egui::Event::PointerGone
                    | egui::Event::MouseWheel { .. } | egui::Event::Zoom(_))))
            && let Some(cursor) = projection.filter(|c| rect.contains(c.pointer))
            && self.section_box_at(cursor.pointer, None).is_none()
        {
            self.geometry.hover_delete_target(cursor, &painter, display)
        } else {
            (None, None)
        };
        let blocked = matches!(boundary_pick, Some(BoundaryPick::Blocked));
        ViewportResponse {
            #[cfg(not(target_arch = "wasm32"))]
            plugin_pointers: projection.filter(|_| self.plugin_input)
                .map(|cursor| self.tool_samples(ui, cursor, construction, snapping)).unwrap_or_default(),
            #[cfg(not(target_arch = "wasm32"))]
            plugin_projection: projection.filter(|_| self.plugin_input).map(ToolProjection::capture),
            #[cfg(not(target_arch = "wasm32"))]
            move_turn: None,
            clicked: !blocked && (clicked || transform_released) && pointer.is_some() || scale_release,
            selection_modifiers: release_modifiers,
            selection_position: click_position,
            drag_anchor,
            #[cfg(not(target_arch = "wasm32"))]
            section_grab: section_grab.map(|hit| hit.map(|(id, mut grabbed)| {
                // Rotate around the displayed protractor, not the frame normal.
                if tool.places_dial() {
                    grabbed.normal = self.plane_hint.or_else(|| anchor.map(|a| a.normal))
                        .unwrap_or_else(|| frame.eye.as_dvec3().to_array());
                }
                (id, grabbed)
            })),
            #[cfg(not(target_arch = "wasm32"))]
            hover_delete,
            #[cfg(not(target_arch = "wasm32"))]
            hover_delete_group,
            boundary_pick,
            #[cfg(not(target_arch="wasm32"))]
            path_pointer: if matches!(tool, ViewportTool::GeoPath) && focused && !ignore_release
                && !middle_active && navigation.is_none() && cube_face.is_none()
            {
                let pixel = if model_drag { drag_end } else { pointer };
                pixel.filter(|p| rect.contains(*p)).map(|pixel| geopath::PathPointer {
                    pixel,
                    drag_from: press_point.filter(|_| model_drag),
                    dropped: model_drag && primary_release.is_some(),
                })
            } else {
                None
            },
            #[cfg(not(target_arch="wasm32"))]
            terrain_edge: projection.filter(|_| clicked && matches!(tool, ViewportTool::TerrainHeight))
                .and_then(|cursor| self.geometry.terrain_height_edge(cursor, construction?)),
            transform_released: !blocked && transform_released || scale_release,
            box_hits,
            box_guides,
            box_leaders,
            box_dimensions,
            outside_group,
            object,
            point,
            anchor,
            plane_surface,
            plane_edge: construction.filter(|_| tool.placing_origin()).and_then(|hit| self.geometry.plane_edge(hit)),
            #[cfg(not(target_arch = "wasm32"))]
            arc_start: arc_start.filter(|_| clicked).map(|a| a.bind_corners(&self.geometry)),
            #[cfg(not(target_arch = "wasm32"))]
            arc_corner: construction.filter(|_|clicked).and_then(|hit|arc::Corner::pick(self,tool,hit,arc_preview.as_ref(),ui.ctx())),
            #[cfg(not(target_arch = "wasm32"))]
            arc_equal: arc_preview.is_some_and(|p| p.equal),
            dial_degrees,
            lens_changed,
            tape_named_point: self.line_inference.is_some() && construction.is_some_and(|hit|
                matches!(hit.inference, Some(Inference::Endpoint | Inference::Origin | Inference::CircleCenter
                    | Inference::Intersection | Inference::LinearCrossing(_) | Inference::GuidePoint))),
            exact_point: construction.is_some_and(|h| !matches!(h.inference, None | Some(Inference::Face))),
            #[cfg(not(target_arch = "wasm32"))]
            cut_requested,
            #[cfg(not(target_arch = "wasm32"))]
            free_paste_pixel: projection.zip(construction)
                .filter(|(_, hit)| matches!(tool, ViewportTool::Paste(_))
                    && hit.inference.is_none() && hit.object.is_none())
                .map(|(cursor, hit)| cursor.pixel_span(hit.point.position.into())),
            #[cfg(not(target_arch = "wasm32"))]
            cut_feature: projection
                .filter(|_| clicked && matches!(tool, ViewportTool::Line { outline: [], .. }))
                .zip(construction)
                .and_then(|(cursor, hit)| {
                    // A previous cut invalidates its sub-selection. Bind a new
                    // stroke only to an actual editable hit. Locked endpoints
                    // still use the original owner, never the nearest object.
                    let (owners,from) = match tool {
                        ViewportTool::Line { divide: Some(LineDivision::Explicit(id) | LineDivision::Automatic(id)), start: Some(a), .. } =>
                            (std::slice::from_ref(id),Some(a.position)),
                        _ if selection.is_empty() => {
                            let (id,_) = self.geometry.editable_sources.get_key_value(hit.object?)?;
                            (std::slice::from_ref(id),None)
                        },
                        _ => (selection,None),
                    };
                    self.geometry.cut_feature(cursor, hit, owners, self.axis_lock.is_some(), from)
                }),
            #[cfg(not(target_arch = "wasm32"))]
            partition_target: projection.filter(|_| clicked)
                .zip(construction)
                .map(|(cursor, hit)| match tool {
                    ViewportTool::Rectangle(None) => self.geometry.rectangle_target(cursor, hit),
                    ViewportTool::Circle(None) | ViewportTool::GuideCircle(None)
                    | ViewportTool::Polygon { center: None, .. } =>
                        self.geometry.circle_target(cursor, hit),
                    ViewportTool::Sketch {
                        mode: SketchMode::RotatedRectangle,
                        start: None,
                        ..
                    } => {
                        // A prelocked dial changes the drawing normal only.
                        // Resolve the original edge on the surface under the pick.
                        let mut original = hit;
                        if let Some(surface) = plane_surface {
                            original.point.normal = surface.map(|v| v as f32);
                        }
                        self.geometry.rotated_rectangle_target(cursor, original)
                    }
                    ViewportTool::Line { start, outline, .. } if (selection.len() == 1
                        || selection.is_empty() && (!outline.is_empty()
                            || hit.object.is_some_and(|id| self.geometry.editable_sources.contains_key(id))))
                        && (start.is_none() || !outline.is_empty()) =>
                            self.geometry.stroke_target(cursor, hit, outline.is_empty()),
                    _ => PartitionTarget::Free,
                })
                .unwrap_or_default(),
            edge: construction.and_then(|sample| sample.edge),
            #[cfg(not(target_arch="wasm32"))]
            dimension_placement,
            #[cfg(not(target_arch="wasm32"))]
            dimension_pick:projection.filter(|_|clicked && matches!(tool,ViewportTool::Dimension{b:None,..}))
                .zip(construction).and_then(|(cursor,hit)|{
                    let BoundaryPick::Linked(id,grip)=self.geometry.linked_pick(cursor,&[],hit)? else{return None};
                    let source=self.geometry.pick_sources.get(*self.geometry.editable_sources.get(&id)?)?;
                    match grip.kind {
                        "vertex"=>Some(DimensionPick{id,vertices:[grip.index;2],points:[grip.anchor.position;2]}),
                        "edge"=>Some(DimensionPick{id,vertices:source.edge_vertices(grip.index)?,points:source.edge(grip.index)?}),
                        _=>None,
                    }
                }),
            #[cfg(not(target_arch="wasm32"))]
            leader_measure:construction.filter(|_|clicked&&matches!(tool,ViewportTool::TextLabel{anchor:None})).and_then(|hit|self.geometry.leader_measure(hit)),
            #[cfg(not(target_arch="wasm32"))]
            leader_action: projection
                    .filter(|_| {
                        !picking_link
                            && (matches!(tool, ViewportTool::Select)
                                || selection.is_empty() && selected_guides.is_empty())
                    })
                    .and_then(|cursor| self.leader_action(
                        &painter, tool, cursor, press_point, clicked, transform_drag, transform_released, marker,
                    )),
            annotation_edge: construction
                .filter(|sample| matches!(sample.inference, Some(Inference::Edge)))
                .and_then(|sample| sample.edge),
            bevel_target,
            #[cfg(not(target_arch = "wasm32"))]
            bevel_press,
            #[cfg(not(target_arch = "wasm32"))]
            bevel_pointer: primary_release.map(|(_, p)| p).or(pointer).filter(|p| rect.contains(*p)),
            eye: frame.eye_position.to_array(),
            erase_ids,
            erase_mode: self.eraser.mode.name(),
            freehand,
            section_grip,
            // Empty space in an axial view has no direction. Moving to the
            // keyboard or the value field keeps the last actual inference.
            repeat_pull: clicked && response.double_clicked_by(egui::PointerButton::Primary)
                && matches!(tool, ViewportTool::Extrude { face: Some(pull) }
                    if projection.is_some_and(|cursor| {
                        let within = frame.screen(rect, pull.start.position.into()).is_some_and(|at|
                            at.distance(cursor.pointer) <= ui.ctx().options(|o|o.input_options.max_click_dist));
                        within && self.geometry.construction_with(cursor, ViewportTool::Extrude {face:None}, snapping)
                            .is_some_and(|hit|hit.object == Some(pull.object) && hit.region == pull.region)
                    })),
            extrude_height: extrude_height.or_else(|| {
                #[cfg(not(target_arch = "wasm32"))]
                if projection.is_some()
                    && matches!(tool, ViewportTool::Extrude { face: Some(p) } if !p.levels.is_empty())
                {
                    return Some(0.);
                }
                None
            }),
            region: construction.and_then(|hit| hit.region),
            scale_grip,
            scale_factor,
            scale_pivot,
            scale_fraction,
            flip_axis,
            offset_reference,
            offset_distance,
            repeat_offset: clicked && response.double_clicked_by(egui::PointerButton::Primary)
                && matches!(tool, ViewportTool::Offset { reference: Some(anchor) }
                    if projection.is_some_and(|cursor| {
                        frame.screen(rect, anchor.hit.into()).is_some_and(|at|
                            at.distance(cursor.pointer) <= ui.ctx().options(|o| o.input_options.max_click_dist))
                            && self.geometry.offset_reference(cursor).is_some_and(|(id, other)|
                                Some(id) == selected && other.panel == anchor.panel)
                    })),
            cursor,
            context: Some(response),
            context_target,
            plane_pick,
            texture_context,
            #[cfg(not(target_arch = "wasm32"))]
            reference_pick,
            #[cfg(not(target_arch = "wasm32"))]
            box_references,
            texture_pointer,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Bounds {
    min: Vec3,
    max: Vec3,
}

impl Default for Bounds {
    fn default() -> Self {
        Self {
            min: Vec3::new(-5.0, -5.0, 0.0),
            max: Vec3::new(5.0, 5.0, 0.0),
        }
    }
}

impl Bounds {
    fn center(self) -> Vec3 {
        self.min.midpoint(self.max)
    }

    fn corners(self) -> [Vec3; 8] {
        std::array::from_fn(|i| {
            Vec3::new(
                if i & 1 == 0 { self.min.x } else { self.max.x },
                if i & 2 == 0 { self.min.y } else { self.max.y },
                if i & 4 == 0 { self.min.z } else { self.max.z },
            )
        })
    }

    fn radius(self) -> f32 {
        ((self.max - self.min).length() * 0.5).max(0.5)
    }

    fn offsets(self) -> [Vec3; 8] {
        let half = (self.max - self.min) * 0.5;
        [
            half,
            half * Vec3::new(-1.0, 1.0, 1.0),
            half * Vec3::new(1.0, -1.0, 1.0),
            half * Vec3::new(-1.0, -1.0, 1.0),
            half * Vec3::new(1.0, 1.0, -1.0),
            half * Vec3::new(-1.0, 1.0, -1.0),
            half * Vec3::new(1.0, -1.0, -1.0),
            -half,
        ]
    }
}

struct Camera {
    target: Vec3,
    yaw: f32,
    pitch: f32,
    zoom: f32,
    standard: Option<CubeFace>,
    // None tracks the viewport aspect ratio for a full-model overview.
    // Saved poses and manual navigation have an explicit framing distance.
    home_distance: Option<f32>,
    fov: f32,
    orthographic: bool,
    roll: f32,
    frame_aspect: Option<f32>,
    lens: CameraLens,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            target: Vec3::ZERO,
            yaw: -1.04,
            pitch: 0.20,
            zoom: 1.0,
            standard: None,
            home_distance: None,
            fov: FOV,
            orthographic: false,
            roll: 0.0,
            frame_aspect: None,
            lens: CameraLens::default(),
        }
    }
}

impl Camera {
    fn apply_home(&mut self, home: &HomeCamera) {
        *self = Self::default();
        self.target = Vec3::from_array(home.target);
        self.home_distance = Some(home.distance.max(0.002));
        self.yaw = home.yaw;
        self.pitch = if home.pitch.abs() == std::f32::consts::FRAC_PI_2 {
            home.pitch
        } else {
            home.pitch.clamp(-1.5706, 1.5706)
        };
        self.fov = home.fov_deg.clamp(1.0, 170.0).to_radians();
        self.orthographic = !home.perspective;
        self.roll = home.roll_deg.to_radians();
        self.frame_aspect = home.frame_aspect;
        self.lens = home.lens;
        if !home.perspective
            && (home.yaw + std::f32::consts::FRAC_PI_2).abs() < 0.001
            && (home.pitch.abs() - std::f32::consts::FRAC_PI_2).abs() < 0.001
        {
            // Standard plan views have their own up axis. Preserve an
            // exact pole through scene recall and the next FM capture.
            self.standard = Some(if home.pitch.is_sign_positive() {
                CubeFace::Top
            } else {
                CubeFace::Bottom
            });
        }
    }

    fn is_perspective(&self) -> bool {
        !self.orthographic
    }

    fn look_at(&mut self, side: CubeFace) {
        let normal = side.properties().0;
        self.standard = Some(side);
        self.orthographic = true;
        self.roll = 0.0;
        self.frame_aspect = None;
        self.lens.two_point = false;
        self.yaw = if normal.z == 0.0 {
            normal.y.atan2(normal.x)
        } else {
            -std::f32::consts::FRAC_PI_2
        };
        self.pitch = normal.z.asin();
    }

    fn pin_framing(&mut self, rect: Rect, bounds: Bounds) {
        if self.home_distance.is_none() {
            self.keep_height(self.height(rect, bounds));
        }
    }

    fn keep_height(&mut self, height: f32) {
        self.home_distance = Some(height / (2.0 * (self.fov * 0.5).tan() * self.zoom));
    }

    fn cube_frame(&self, mut frame: Frame) -> Frame {
        // In two-point mode the lens keeps verticals parallel. The nav
        // cube still shows the eye's inclination around the pivot.
        if self.level_view() {
            (frame.eye, frame.right, frame.up) = self.axes();
        }
        frame
    }

    fn ground_pivot(&self, rect: Rect, frame: Frame) -> Vec3 {
        // A nearly horizontal ray can put the ground hit kilometres away.
        let ray = frame.ray(rect, rect.center());
        let reach = 20. * self.target.distance(frame.eye_position).max(0.1);
        ray.ground().map(Vec3::from_array)
            .filter(|p| p.distance(self.target) <= reach)
            .unwrap_or(self.target)
    }

    fn orbit(&mut self, rect: Rect, bounds: Bounds, frame: Frame, drag: Vec2, pivot: Vec3) {
        if drag == Vec2::ZERO {
            return;
        }
        let height = self.height(rect, bounds);
        let scale = std::f32::consts::PI / rect.height();
        let old_pitch = self.pitch;
        let level = self.level_view();
        let limit = if level { 78.0_f32 } else { 89.0_f32 }.to_radians();
        self.yaw -= drag.x * scale;
        self.pitch = (self.pitch + drag.y * scale).clamp(-limit, limit);
        self.standard = None;
        self.keep_height(height);
        let (eye, right, up) = self.view_axes();
        let offset = self.target - pivot;
        let mut rotated = eye * frame.eye.dot(offset)
            + right * frame.right.dot(offset)
            + up * frame.up.dot(offset);
        if level {
            // Hold the pivot's projected position as horizontal eye depth
            // and the off-axis vertical shift change with pitch.
            rotated.z += frame.eye.dot(offset) * (self.pitch.tan() - old_pitch.tan());
            rotated *= self.pitch.cos() / old_pitch.cos();
        }
        self.target = pivot + rotated;
    }

    fn pan(&mut self, rect: Rect, bounds: Bounds, frame: Frame, drag: Vec2, pivot: Vec3) {
        if drag == Vec2::ZERO { return; }
        self.pin_framing(rect, bounds);
        if self.level_view() {
            self.lens.pan_shift_x =
                (self.lens.pan_shift_x - drag.x / rect.width()).clamp(-1.0, 1.0);
            self.lens.pan_shift_y =
                (self.lens.pan_shift_y + drag.y / rect.height()).clamp(-1.0, 1.0);
            return;
        }
        let depth = (frame.transform * pivot.extend(1.0)).w;
        let height = if self.is_perspective() && depth > 0.0 {
            2.0 * depth * (self.fov * 0.5).tan()
        } else {
            self.height(rect, bounds)
        };
        self.target += (frame.up * drag.y - frame.right * drag.x) * (height / rect.height());
    }

    fn recenter(&mut self, frame: Frame, ray: Ray, surface: Option<Vec3>) {
        if let Some(point) = surface {
            if self.is_perspective() {
                let depth = (frame.transform * point.extend(1.0)).w;
                if !depth.is_finite() || depth <= 0.0 {
                    return;
                }
                self.home_distance = Some(depth / self.zoom);
            }
            self.target = point;
        } else if let Some(point) = ray.plane(self.target, frame.eye) {
            self.target = point;
        }
    }

    fn zoom_about(&mut self, rect: Rect, bounds: Bounds, factor: f32, focus: Option<Vec3>) {
        self.pin_framing(rect, bounds);
        let zoom = (self.zoom * factor).clamp(0.12, 18.0);
        if let Some(focus) = focus {
            let mut offset = self.target - focus;
            if !self.is_perspective() {
                let (eye, _, _) = self.axes();
                offset -= eye * offset.dot(eye);
            }
            let target = self.target + offset * (zoom / self.zoom - 1.0);
            if target.is_finite() {
                self.target = target;
            }
        }
        self.zoom = zoom;
    }

    fn axes(&self) -> (Vec3, Vec3, Vec3) {
        let (eye, up) = match self.standard {
            // A horizontal face retains the previous azimuth. At either
            // pole world Z is parallel to the eye, so derive up from yaw.
            None if self.pitch.abs() == std::f32::consts::FRAC_PI_2 => {
                let eye = Vec3::Z * self.pitch.signum();
                let right = Vec3::new(-self.yaw.sin(), self.yaw.cos(), 0.);
                (eye, eye.cross(right))
            }
            None => (
                Vec3::new(
                    self.yaw.cos() * self.pitch.cos(),
                    self.yaw.sin() * self.pitch.cos(),
                    self.pitch.sin(),
                ),
                Vec3::Z,
            ),
            Some(CubeFace::Top) => (Vec3::Z, Vec3::Y),
            Some(CubeFace::Bottom) => (Vec3::NEG_Z, Vec3::NEG_Y),
            Some(side) => (side.properties().0, Vec3::Z),
        };
        let up = Quat::from_axis_angle(-eye, self.roll) * up;
        let right = up.cross(eye).normalize();
        (eye, right, eye.cross(right))
    }

    fn level_view(&self) -> bool {
        self.lens.two_point && self.is_perspective() && self.pitch.cos() >= 0.2
    }

    fn view_axes(&self) -> (Vec3, Vec3, Vec3) {
        if self.level_view() {
            let eye = Vec3::new(self.yaw.cos(), self.yaw.sin(), 0.0);
            (eye, Vec3::Z.cross(eye), Vec3::Z)
        } else {
            self.axes()
        }
    }

    fn distance(&self, aspect: f32, bounds: Bounds) -> f32 {
        if let Some(distance) = self.home_distance {
            return distance * self.zoom;
        }
        let (eye, right, up) = self.axes();
        let tangent = (0.5 * self.fov).tan();
        bounds
            .corners()
            .into_iter()
            .map(|corner| {
                let p = corner - self.target;
                let vertical = 1.13 * p.dot(up).abs();
                let horizontal = 1.22 * p.dot(right).abs() / aspect;
                p.dot(eye) + vertical.max(horizontal) / tangent
            })
            .fold(2.0, f32::max)
            * self.zoom
    }

    fn height(&self, rect: Rect, bounds: Bounds) -> f32 {
        let aspect = rect.width() / rect.height();
        if self.is_perspective() || self.home_distance.is_some() {
            return 2.0 * (0.5 * self.fov).tan() * self.distance(aspect, bounds);
        }
        let (_, right, up) = self.axes();
        bounds
            .offsets()
            .iter()
            .map(|p| p.dot(up).abs().max(p.dot(right).abs() / aspect))
            .fold(0.5, f32::max)
            * 2.6
            * self.zoom
    }

    fn frame(&self, rect: Rect, bounds: Bounds) -> Frame {
        self.draw_frame(rect, bounds).0
    }

    fn draw_frame(&self, rect: Rect, bounds: Bounds) -> (Frame, (Mat4, Mat4, f32)) {
        let (eye, right, up) = self.view_axes();
        let aspect = rect.width() / rect.height();
        let distance = if self.is_perspective() || self.home_distance.is_some() {
            self.distance(aspect, bounds)
        } else {
            bounds.radius() * 3.0
        };
        let (near, far) = self.clipping(distance, bounds);
        let eye_position = self.target + self.axes().0 * distance;
        let view = Mat4::look_to_rh(eye_position, -eye, up);
        let mut shift = Vec2::new(self.lens.shift_x, self.lens.shift_y);
        if self.level_view() {
            shift.x += self.lens.pan_shift_x;
            shift.y += self.lens.pan_shift_y - self.pitch.tan() / (2.0 * (0.5 * self.fov).tan());
        }
        let lens_shift = Mat4::from_translation(Vec3::new(-2.0 * shift.x, -2.0 * shift.y, 0.0));
        let projection = if self.is_perspective() {
            Mat4::perspective_rh(self.fov, aspect, near, far)
        } else {
            let h = 0.5 * self.height(rect, bounds);
            let w = h * aspect;
            Mat4::orthographic_rh(-w, w, -h, h, near, far)
        };
        let shifted = lens_shift * projection;
        let frame = Frame {
            eye,
            eye_position,
            right,
            up,
            perspective: self.is_perspective(),
            transform: shifted * view,
            ndc_shift: 2.0 * shift,
            ray_scale: Vec2::new(projection.x_axis.x.recip(), projection.y_axis.y.recip()),
            near,
            clip_length: far - near,
            grid_fade: [
                eye_position.x,
                eye_position.y,
                distance * 0.78,
                distance + bounds.radius() * 0.95,
            ],
        };
        (frame, (view, shifted, far))
    }

    fn clipping(&self, distance: f32, bounds: Bounds) -> (f32, f32) {
        let near = self
            .lens
            .clip_near
            .unwrap_or_else(|| (distance * 0.02).max(0.002));
        let far = self
            .lens
            .clip_far
            .unwrap_or_else(|| distance + bounds.radius() * 48.0)
            .max(near + (near * 0.000001).max(0.001));
        (near, far)
    }
}

#[derive(Clone, Copy)]
struct Frame {
    eye: Vec3,
    eye_position: Vec3,
    right: Vec3,
    up: Vec3,
    perspective: bool,
    transform: Mat4,
    ndc_shift: Vec2,
    ray_scale: Vec2,
    near: f32,
    clip_length: f32,
    grid_fade: [f32; 4],
}

impl Frame {
    fn ray(self, viewport: Rect, pixel: Pos2) -> Ray {
        let x = 2.0 * (pixel.x - viewport.left()) / viewport.width() - 1.0;
        let y = 1.0 - 2.0 * (pixel.y - viewport.top()) / viewport.height();
        // Unproject in the camera basis. Subtracting two nearby world points
        // loses precision when the near plane is close to the eye.
        let offset = (Vec2::new(x, y) + self.ndc_shift) * self.ray_scale;
        let lateral = self.right * offset.x + self.up * offset.y;
        let (origin, direction) = if self.perspective {
            let ray = lateral - self.eye;
            (self.eye_position + ray * self.near, ray.normalize_or_zero())
        } else {
            (self.eye_position + lateral - self.eye * self.near, -self.eye)
        };
        Ray {
            eye_position: self.perspective.then_some(self.eye_position),
            origin,
            direction,
            limit: self.clip_length / direction.dot(-self.eye),
        }
    }

    fn screen(self, viewport: Rect, point: Vec3) -> Option<Pos2> {
        self.project(viewport, point).map(|(position, _)| position)
    }

    fn project(self, viewport: Rect, point: Vec3) -> Option<(Pos2, f32)> {
        Self::project_clip(viewport, self.transform * point.extend(1.0))
    }

    fn project_clip(viewport: Rect, clip: Vec4) -> Option<(Pos2, f32)> {
        if !clip.is_finite() || clip.w <= 0.0 || clip.z < 0.0 || clip.z > clip.w {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        Some((
            Pos2::new(
                viewport.left() + (ndc.x + 1.0) * 0.5 * viewport.width(),
                viewport.top() + (1.0 - ndc.y) * 0.5 * viewport.height(),
            ),
            clip.w,
        ))
    }

    fn project_segment(
        self,
        viewport: Rect,
        [mut a, mut b]: [Vec3; 2],
    ) -> Option<[(Vec3, Pos2, f32); 2]> {
        let mut clip_a = self.transform * a.extend(1.0);
        let mut clip_b = self.transform * b.extend(1.0);
        for far_plane in [false, true] {
            let distance = |clip: Vec4| {
                if far_plane { clip.w - clip.z } else { clip.z }
            };
            let (za, zb) = (distance(clip_a), distance(clip_b));
            if za < 0.0 && zb < 0.0 {
                return None;
            }
            if za < 0.0 {
                let t = (za / (za - zb) + 0.00001).min(1.0);
                a = a.lerp(b, t);
                clip_a = clip_a.lerp(clip_b, t);
            } else if zb < 0.0 {
                let t = (zb / (zb - za) + 0.00001).min(1.0);
                b = b.lerp(a, t);
                clip_b = clip_b.lerp(clip_a, t);
            }
        }
        let (p, w) = Self::project_clip(viewport, clip_a)?;
        let (q, v) = Self::project_clip(viewport, clip_b)?;
        Some([(a, p, w), (b, q, v)])
    }
}

#[derive(Clone, Copy)]
struct Ray {
    eye_position: Option<Vec3>,
    origin: Vec3,
    direction: Vec3,
    limit: f32,
}

impl Ray {
    fn ground(self) -> Option<[f32; 3]> {
        self.plane(Vec3::ZERO, Vec3::Z)
            .map(|point| [point.x, point.y, 0.0])
    }

    fn plane(self, point: Vec3, normal: Vec3) -> Option<Vec3> {
        let alignment = self.direction.dot(normal);
        if alignment.abs() < 0.00001 {
            return None;
        }
        let along = (point - self.origin).dot(normal) / alignment;
        let point = self.origin + self.direction * along;
        (along >= 0.0 && point.is_finite()).then_some(point)
    }

    fn height_along(self, start: ConstructionPoint) -> Option<f32> {
        self.axis_distance(
            Vec3::from_array(start.position),
            Vec3::from_array(start.normal).normalize_or_zero(),
        )
    }

    fn axis_distance(self, start: Vec3, normal: Vec3) -> Option<f32> {
        let cosine = normal.dot(self.direction);
        let denominator = 1.0 - cosine * cosine;
        if denominator < 0.00001 {
            return None;
        }
        let offset = self.origin - start;
        let height = (normal.dot(offset) - cosine * self.direction.dot(offset)) / denominator;
        height.is_finite().then_some(height)
    }

    fn triangle(self, points: [Vec3; 3]) -> Option<f32> {
        self.triangle_with_margin(points, 0.0, false)
    }

    fn face_distance(self, t: &Triangle, points: [Vec3; 3], margin: f32) -> Option<f32> {
        #[cfg(not(target_arch = "wasm32"))]
        let confirm = t.native_face && margin == 0.;
        #[cfg(target_arch = "wasm32")]
        let confirm = {
            let _ = t;
            false
        };
        self.triangle_with_margin(points, margin, confirm)
    }

    fn triangle_with_margin(self, [a, b, c]: [Vec3; 3], margin: f32, confirm: bool) -> Option<f32> {
        let ab = b - a;
        let ac = c - a;
        let cross = self.direction.cross(ac);
        let determinant = ab.dot(cross);
        if determinant.abs() < 1e-8 {
            return None;
        }
        let delta = self.origin - a;
        let u = delta.dot(cross) / determinant;
        // Keep the hot path independent of edge length. Only a near miss
        // needs the bounded tolerance used by the offset tool.
        let band = if margin > 0.0 || confirm { 0.001 } else { 0.0 };
        if !(-band..=1.0 + band).contains(&u) {
            return None;
        }
        let perpendicular = delta.cross(ab);
        let v = self.direction.dot(perpendicular) / determinant;
        let sum = u + v;
        if !(v >= -band && sum <= 1.0 + band) {
            return None;
        }
        // Recheck both sides of a native boundary. A rounded sum of 1
        // can also be a false positive just outside a real edge.
        #[cfg(not(target_arch = "wasm32"))]
        if confirm && (u <= band || v <= band || sum >= 1.0 - band) {
            return formo_core::model::display::confirm_pick(
                self.origin.to_array(),
                self.direction.to_array(),
                self.limit,
                [a.to_array(), b.to_array(), c.to_array()],
            );
        }
        if margin > 0.0 && (u < 0.0 || v < 0.0 || sum > 1.0) {
            let miss = (-u).max(-v).max(sum - 1.0);
            let length_sq = ab.length_squared().max(ac.length_squared());
            if miss * miss * length_sq > margin * margin {
                return None;
            }
        }
        let distance = ac.dot(perpendicular) / determinant;
        (0.0..=self.limit).contains(&distance).then_some(distance)
    }
}

pub(crate) fn rectangle_axes(normal: [f32; 3]) -> [Vec3; 2] {
    let n = Vec3::from_array(normal).normalize_or(Vec3::Z);
    let x = Vec3::X - n * n.x;
    let u = if x.length_squared() >= 0.01 {
        x.normalize()
    } else {
        (Vec3::Y - n * n.y).normalize()
    };
    [u, n.cross(u)]
}

fn rectangle_corners(start: PlaneAnchor, end: Vec3) -> [Vec3; 4] {
    start.outline(end.as_dvec3().to_array()).map(|p| p.as_vec3())
}

fn draw_path(
    painter: &egui::Painter,
    frame: Frame,
    viewport: Rect,
    points: impl IntoIterator<Item = Vec3>,
    closed: bool,
    stroke: Stroke,
) {
    paint_path(painter, frame, viewport, points, closed, stroke, None);
}

fn draw_preview_path(
    painter: &egui::Painter,
    frame: Frame,
    viewport: Rect,
    points: impl IntoIterator<Item = Vec3>,
    closed: bool,
    stroke: theme::PreviewStroke,
) {
    paint_path(painter, frame, viewport, points, closed, stroke.line, stroke.backing);
}

fn paint_path(
    painter: &egui::Painter,
    frame: Frame,
    viewport: Rect,
    points: impl IntoIterator<Item = Vec3>,
    closed: bool,
    stroke: Stroke,
    backing: Option<Stroke>,
) {
    if let Some(points) = points
        .into_iter()
        .map(|point| frame.screen(viewport, point))
        .collect::<Option<Vec<_>>>()
    {
        let line = |points, stroke: Stroke| if closed {
            egui::Shape::closed_line(points, stroke)
        } else {
            egui::Shape::line(points, stroke)
        };
        if let Some(backing) = backing {
            painter.add(line(points.clone(), backing));
        }
        painter.add(line(points, stroke));
    }
}

fn camera_frame_rect(canvas: Rect, aspect: f32) -> Option<Rect> {
    if !aspect.is_finite() || aspect <= 0.0 {
        return None;
    }
    let width = canvas.width().min(canvas.height() * aspect) * 0.89;
    Some(Rect::from_center_size(canvas.center(), Vec2::new(width, width / aspect)))
}

fn draw_camera_frame(painter: &egui::Painter, canvas: Rect, aspect: f32) -> Rect {
    let Some(frame) = camera_frame_rect(canvas, aspect) else {
        return canvas;
    };
    let colors = crate::chrome::context_colors(painter.ctx());
    let shade = Color32::from_black_alpha(28);
    for [left, top, right, bottom] in [
        [canvas.left(), canvas.top(), canvas.right(), frame.top()],
        [
            canvas.left(),
            frame.bottom(),
            canvas.right(),
            canvas.bottom(),
        ],
        [canvas.left(), frame.top(), frame.left(), frame.bottom()],
        [frame.right(), frame.top(), canvas.right(), frame.bottom()],
    ] {
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(left, top), Pos2::new(right, bottom)),
            0,
            shade,
        );
    }
    painter.rect_stroke(
        frame,
        0,
        Stroke::new(1.0_f32, colors.muted),
        egui::StrokeKind::Inside,
    );
    if let Some(label) = crate::app::camera_settings::frame_label(aspect) {
        painter.text(
            frame.left_bottom() + Vec2::new(0.0, 8.0),
            egui::Align2::LEFT_TOP,
            label,
            egui::FontId::proportional(13.0),
            colors.ink,
        );
    }
    frame
}

#[allow(clippy::too_many_arguments)]
fn draw_tool_preview(
    painter: &egui::Painter,
    frame: Frame,
    rect: Rect,
    geometry: &Geometry,
    tool: ViewportTool<'_>,
    point: Option<ConstructionPoint>,
    inks: ModelingInk,
    ink: Option<Color32>,
    baseline: Option<f64>,
) {
    if dial::paint(painter, frame, rect, tool, point, geometry.drawing_frame, baseline) { return; }
    let bounds = geometry.bounds;
    let stroke = inks.preview(1.5, ink);
    if let ViewportTool::Line { outline, .. } = tool && outline.len() >= 2 {
        draw_preview_path(
            painter, frame, rect, outline.iter().map(|p| Vec3::from_array(p.position)),
            false, inks.preview(1.5, None),
        );
    }
    if let ViewportTool::Section { axis } = tool
        && let Some(hit) = point
    {
        let center = Vec3::from_array(hit.position);
        let mut normal = Vec3::from_array(axis.unwrap_or(hit.normal)).normalize_or_zero();
        if normal.dot(frame.eye_position - center) < 0.0 {
            normal = -normal;
        }
        if normal.length_squared() > 0.1 {
            let radius = (bounds.radius() * 0.30).clamp(0.25, 4.0);
            section_frame(painter, frame, rect, center, normal, radius, stroke.line, "");
            draw_preview_path(
                painter,
                frame,
                rect,
                [center, center + normal * radius * 0.5],
                false,
                stroke,
            );
        }
        return;
    }
    let point = point.map(|p| Vec3::from_array(p.position));
    match tool {
        #[cfg(not(target_arch = "wasm32"))]
        ViewportTool::Dimension {
            a: Some(a),
            b: Some(b),
            pull: Some(_),
            preview,
            ..
        } => {
            if let Some(placement) = preview {
                let [start, end] = placement.line.map(|p| glam::DVec3::from_array(p).as_vec3());
                for pair in [[Vec3::from(a), start], [Vec3::from(b), end], [start, end]] {
                    draw_preview_path(painter, frame, rect, pair, false, stroke);
                }
            }
        }
        ViewportTool::Dimension { a: Some(a), b, .. } => {
            if let Some(point) = point {
                let a = Vec3::from_array(a);
                if let Some(b) = b {
                    let b = Vec3::from_array(b);
                    let offset=dimension_offset(a,b,point);
                    for pair in [[a, a + offset], [b, b + offset], [a + offset, b + offset]] {
                        draw_preview_path(painter, frame, rect, pair, false, stroke);
                    }
                } else {
                    draw_preview_path(painter, frame, rect, [a, point], false, stroke);
                }
            }
        }
        ViewportTool::TextLabel {
            anchor: Some(anchor),
        } => {
            if let Some(point) = point {
                draw_preview_path(
                    painter,
                    frame,
                    rect,
                    [glam::DVec3::from(anchor).as_vec3(), point],
                    false,
                    stroke,
                );
            }
        }
        ViewportTool::Rectangle(Some(start)) => {
            if let Some(point) = point {
                draw_preview_path(
                    painter,
                    frame,
                    rect,
                    rectangle_corners(start, point),
                    true,
                    stroke,
                );
            }
        }
        ViewportTool::Circle(Some(start))
        | ViewportTool::Polygon {
            center: Some(start),
            ..
        } => {
            if let Some(point) = point {
                let center = Vec3::from_array(start.position);
                let u = point - center;
                let v = Vec3::from_array(start.normal).cross(u);
                let sides = if let ViewportTool::Polygon { sides, .. } = tool {
                    sides.clamp(3, 720)
                } else {
                    24
                };
                draw_preview_path(
                    painter,
                    frame,
                    rect,
                    radial_points(center, u, v, sides),
                    true,
                    stroke,
                );
                draw_preview_path(painter, frame, rect, [center, point], false, stroke);
            }
        }
        ViewportTool::Arc {
            start: Some(start),
            through,
            segments,
        } => {
            if let Some(point) = point {
                let start = Vec3::from_array(start.position);
                if let Some(through) = through {
                    let sketch = arc_points(start, Vec3::from_array(through), point, segments);
                    draw_preview_path(painter, frame, rect, sketch, false, stroke);
                } else {
                    draw_preview_path(painter, frame, rect, [start, point], false, stroke);
                }
            }
        }
        ViewportTool::Sketch { mode, start: Some(start), second, segments } => {
            if let Some(cursor) = point {
                let origin = Vec3::from_array(start.position);
                if let Some(second) = second.map(Vec3::from_array) {
                    let points = mode.contour(start, second, cursor, segments);
                    if mode == SketchMode::Axes {
                        for (axis, tip) in [ModelAxis::X, ModelAxis::Y, ModelAxis::Z].into_iter().zip(points) {
                            draw_preview_path(painter, frame, rect, [origin, tip], false,
                                      inks.preview(2.0, Some(axis.color())));
                        }
                    } else if mode == SketchMode::Pie {
                        draw_preview_path(painter, frame, rect, std::iter::once(origin).chain(points), true, stroke);
                    } else {
                        draw_preview_path(painter, frame, rect, points, mode == SketchMode::RotatedRectangle, stroke);
                    }
                } else {
                    draw_preview_path(painter, frame, rect, [origin, cursor], false, stroke);
                }
            }
        }
        ViewportTool::Line {
            start: Some(start), ..
        }
        | ViewportTool::Move(Some(start)) => {
            if let Some(point) = point {
                draw_preview_path(
                    painter,
                    frame,
                    rect,
                    [Vec3::from_array(start.position), point],
                    false,
                    stroke,
                );
            }
        }
        ViewportTool::Tape {
            start: Some(start),
            end,
        } => {
            if let Some(end) = end.map(Vec3::from_array).or(point) {
                let start = Vec3::from_array(start);
                draw_preview_path(painter, frame, rect, [start, end], false, stroke);
            }
        }
        ViewportTool::TapeGuide { source, .. } => {
            if let Some(point) = point {
                let [a, b] = source.map(Vec3::from_array);
                let direction = (b - a).normalize_or_zero();
                let foot = a + direction * (point - a).dot(direction);
                draw_preview_path(painter, frame, rect, [foot, point], false, stroke);
                draw_guide_segment(
                    painter,
                    frame,
                    rect,
                    guide_span(point, direction, frame, bounds),
                    inks.guide(),
                );
            }
        }
        ViewportTool::GuidePoint | ViewportTool::Paste(_) => {
            if let Some(pixel) = point.and_then(|point| frame.screen(rect, point)) {
                draw_guide_cross(painter, pixel, inks.guide());
            }
        }
        _ => {}
    }
}

pub(crate) struct SectionOverlay(Arc<Geometry>);

#[derive(Default)]
pub(crate) struct SectionDisplay<'a> {
    pub(crate) overlay: Option<&'a SectionOverlay>,
    pub(crate) selected: Option<u64>,
    pub(crate) selectable: bool,
}

impl Viewport {
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn section_overlay(&self, scene: RenderScene) -> SectionOverlay {
        let mut geometry = Geometry::with_cache(scene, None);
        geometry.bounds = self.geometry.bounds;
        SectionOverlay(Arc::new(geometry))
    }
}

impl Geometry {
    fn aligned_line(&self, frame: Frame, rect: Rect) -> Option<[Pos2; 2]> {
        let mut content = Rect::NOTHING;
        for point in self.bounds.offsets() {
            if let Some(pixel) = frame.screen(rect, self.bounds.center() + point) {
                content.extend_with(pixel);
            }
        }
        if !content.is_positive() || content.bottom() + 38.0 > rect.bottom() {
            return None;
        }
        let y = content.bottom() + 13.0;
        let left = content.left().max(rect.left() + 16.0);
        let right = content.right().min(rect.right() - 16.0);
        Some([Pos2::new(left, y), Pos2::new(right, y)])
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn hover_delete_target(
        &self,
        cursor: CursorProjection,
        painter: &egui::Painter,
        display: DisplayOptions,
    ) -> (Option<BoundaryPick>, Option<String>) {
        let none = (None, None);
        let ray = cursor.ray();
        if self.dimension_at(cursor, painter).is_some()
            || self.leader_at(cursor, painter).is_some()
            || self.plane_at(cursor).is_some()
            || self.guide_at(cursor, None, false).is_some()
            || !self.reference_images.is_empty()
                && self.front_image(ray, self.first_hit(ray).map(|hit| hit.0), false).is_some()
        {
            return none;
        }
        // Never continue a double/triple click. Use the normal single-pick
        // expansion for curves and smooth faces, including visibility checks.
        let object = self.pick_target(Some(cursor), Some(ray));
        if let Some(hit) = self.part_pick(cursor, None, f64::NEG_INFINITY, 0., 0.) {
            if let BoundaryPick::Selected(part) = &hit
                && part.has_geometry() && part.vertices.is_empty()
                && object.as_ref().is_none_or(|id| id == &part.id)
                && match part.grip.kind {
                    "edge" => display.edges,
                    "face" => display.draws_filled_faces(),
                    _ => false,
                }
            {
                return (Some(hit), None);
            }
            return none;
        }

        // A failed local pick is never permission to remove the owner.
        // Require a direct hit on a closed placement in this edit scope.
        let Some(id) = object.filter(|id| self.closed_owners.contains(id)
            && !self.editable_sources.contains_key(id)) else { return none };
        let Some(hit) = self.linked_hit(cursor, InferenceOptions::default())
            .filter(|h| h.object == Some(id.as_str())) else { return none };
        let point = Vec3::from_array(hit.point.position);
        let ray = match hit.inference {
            Some(Inference::Face) if display.draws_filled_faces()
                && hit.source.face.is_some_and(|f| f.native_face) => ray,
            Some(Inference::Edge | Inference::Midpoint) if display.edges
                && self.visible_edge_hit(cursor, EdgePick::Snap(None))
                    .is_some_and(|edge| edge.object.as_ref() == Some(&id)) => {
                let Some(pixel) = cursor.frame.screen(cursor.rect, point) else { return none };
                cursor.frame.ray(cursor.rect, pixel)
            }
            _ => return none,
        };
        let depth = (point - ray.origin).dot(ray.direction);
        if self.covers(ray, depth, |face| face.object.as_ref() == Some(&id)) {
            return none;
        }
        (None, Some(id))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn selectable_plane(
        &self,
        cursor: CursorProjection,
        painter: &egui::Painter,
        object: Option<&str>,
    ) -> Option<Result<u64, ()>> {
        let plane = self.plane_at(cursor)?;
        // Both buttons share Qt's group/visible edge/annotation precedence.
        // A frame still wins over a guide or the interior of a loose face.
        let hit = self.part_pick(cursor, None, f64::NEG_INFINITY, 0., 0.);
        if self.blocks_overlay_pick(object, hit.as_ref())
            || self.dimension_at(cursor, painter).is_some()
            || self.leader_at(cursor, painter).is_some()
        {
            return None;
        }
        Some(plane.map(|(id, _)| id))
    }

    fn plane_at(&self, cursor: CursorProjection) -> Option<Result<(u64, PlaneAnchor), ()>> {
        let CursorProjection {
            rect,
            frame,
            pointer,
        } = cursor;
        if !rect.contains(pointer) {
            return None;
        }
        let mut hits = Vec::new();
        for section in self.section_frames.iter().filter(|s| s.uid != 0) {
            let normal = Vec3::from_array(section.normal).normalize_or_zero();
            let center = Vec3::from_array(section.point);
            let hit = if section.active && frame.eye.dot(normal).abs() > 0.995 {
                self.aligned_line(frame, rect).and_then(|[a, b]| {
                    let p = Pos2::new(pointer.x.clamp(a.x.min(b.x), a.x.max(b.x)), a.y);
                    let anchor = CursorProjection {
                        pointer: p,
                        ..cursor
                    }
                    .ray()
                    .plane(center, normal)?;
                    Some((anchor, p))
                })
            } else {
                let ring = section_corners(center, normal, (self.bounds.radius() * 0.42).max(0.3));
                (0..4)
                    .filter_map(|i| cursor.nearest_on_segment([ring[i], ring[(i + 1) % 4]]))
                    .min_by(|a, b| a.1.distance(pointer).total_cmp(&b.1.distance(pointer)))
            };
            if let Some((world, pixel)) = hit {
                let d = pixel.distance(pointer);
                if d <= 5. {
                    hits.push((
                        d,
                        section.uid,
                        PlaneAnchor {
                            position: world.as_dvec3().to_array(),
                            normal: normal.as_dvec3().to_array(),
                            x_hint: None,
                        },
                    ));
                }
            }
        }
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        let &(d, id, point) = hits.first()?;
        Some(if hits.get(1).is_some_and(|h| h.0 - d <= 0.25) {
            Err(())
        } else {
            Ok((id, point))
        })
    }
}

fn section_corners(center: Vec3, normal: Vec3, radius: f32) -> [Vec3; 4] {
    let (u, v) = normal.any_orthonormal_pair();
    let (u, v) = (u * radius, v * radius * 0.74);
    [
        center - u - v,
        center + u - v,
        center + u + v,
        center - u + v,
    ]
}

fn section_frame(
    painter: &egui::Painter,
    frame: Frame,
    rect: Rect,
    center: Vec3,
    normal: Vec3,
    radius: f32,
    stroke: Stroke,
    symbol: &str,
) {
    let corners = section_corners(center, normal, radius);
    let u = (corners[1] - corners[0]) * 0.5;
    // Edge-on frames can project to a single line. Joining opposing
    // segments as a closed stroke produces unbounded miters or NaNs.
    for i in 0..4 {
        let edge = [corners[i], corners[(i + 1) % 4]];
        if let Some([(_, a, _), (_, b, _)]) = frame.project_segment(rect, edge)
            && a.distance_sq(b) >= 0.00001
        {
            painter.line_segment([a, b], stroke);
        }
    }
    if !symbol.is_empty() {
        for world in [center - u, center + u] {
            if let Some(pixel) = frame.screen(rect, world) {
                draw_note(painter, pixel, symbol);
            }
        }
    }
}

fn radial_points(center: Vec3, u: Vec3, v: Vec3, sides: usize) -> impl Iterator<Item = Vec3> {
    (0..sides).map(move |i| {
        let (s, c) = (i as f32 * std::f32::consts::TAU / sides as f32).sin_cos();
        center + u * c + v * s
    })
}

pub(crate) fn arc_points(start: Vec3, through: Vec3, end: Vec3, segments: usize) -> Vec<Vec3> {
    arc_samples(start.as_dvec3(), through.as_dvec3(), end.as_dvec3(), segments)
        .into_iter()
        .map(|p| p.as_vec3())
        .collect()
}

pub(crate) fn arc_samples(start: DVec3, through: DVec3, end: DVec3, segments: usize) -> Vec<DVec3> {
    let span = through - start;
    let tail = end - start;
    if span.length_squared() < 1e-12 || tail.length_squared() < 1e-12 {
        return Vec::new();
    }
    let normal = span.cross(tail).normalize_or_zero();
    let u = span.normalize();
    let v = normal.cross(u);
    let cy = tail.dot(v);
    if cy.abs() < 1e-8 {
        return vec![start, end];
    }
    let cx = tail.dot(u);
    let x = span.length() * 0.5;
    let y = (cx * cx + cy * cy - 2.0 * x * cx) / (2.0 * cy);
    let radius = x.hypot(y);
    let a = (-y).atan2(-x);
    let midway = (-y).atan2(x);
    let finish = (cy - y).atan2(cx - x);
    let turn = std::f64::consts::TAU;
    let middle = (midway - a).rem_euclid(turn);
    let end_angle = (finish - a).rem_euclid(turn);
    let sweep = if middle <= end_angle {
        end_angle
    } else {
        end_angle - turn
    };
    let segments = segments.clamp(2, 720);
    let center = start + u * x + v * y;
    let mut points = Vec::with_capacity(segments + 1);
    points.push(start);
    for i in 1..segments {
        let (s, c) = (a + sweep * i as f64 / segments as f64).sin_cos();
        points.push(center + (u * c + v * s) * radius);
    }
    points.push(end);
    points
}

fn aid_color(color: [f32; 3]) -> Color32 {
    let [r, g, b] = color.map(|channel| (channel * 255.0).round() as u8);
    Color32::from_rgb(r, g, b)
}

fn guide_span(point: Vec3, direction: Vec3, frame: Frame, bounds: Bounds) -> [Vec3; 2] {
    let center = point + direction * (frame.eye_position - point).dot(direction);
    let length = (bounds.radius() + center.distance(frame.eye_position)) * 32.0;
    [center - direction * length, center + direction * length]
}

fn draw_guide_circle(
    painter: &egui::Painter,
    frame: Frame,
    rect: Rect,
    center: Vec3,
    normal: Vec3,
    radius: f32,
    stroke: Stroke,
) {
    if normal == Vec3::ZERO || !radius.is_finite() || radius <= 0.0 {
        return;
    }
    // Preserve the dash phase across chords, even on small projected circles.
    let u = normal.any_orthonormal_vector() * radius;
    let v = normal.cross(u);
    let mut path = Vec::<Pos2>::with_capacity(65);
    let mut a = center + u;
    for b in radial_points(center, u, v, 64).skip(1).chain(std::iter::once(a)) {
        let segment = frame.project_segment(rect, [a, b])
            .and_then(|[(_, p, _), (_, q, _)]| clip_segment(rect, p, q));
        a = b;
        if let Some([p, q]) = segment {
            if path.last().is_some_and(|last| last.distance_sq(p) > 0.0001) {
                painter.extend(egui::Shape::dashed_line(&path, stroke, 6.0, 4.0));
                path.clear();
            }
            if path.is_empty() {
                path.push(p);
            }
            path.push(q);
        }
    }
    if !path.is_empty() {
        painter.extend(egui::Shape::dashed_line(&path, stroke, 6.0, 4.0));
    }
}

fn draw_guide_segment(
    painter: &egui::Painter,
    frame: Frame,
    rect: Rect,
    points: [Vec3; 2],
    stroke: Stroke,
) {
    if let Some([(_, a, _), (_, b, _)]) = frame.project_segment(rect, points)
        && let Some(segment) = clip_segment(rect, a, b)
    {
        painter.extend(egui::Shape::dashed_line(&segment, stroke, 6.0, 4.0));
    }
}

fn clip_segment(rect: Rect, a: Pos2, b: Pos2) -> Option<[Pos2; 2]> {
    let mut start = 0.0_f32;
    let mut end = 1.0_f32;
    for (origin, delta, min, max) in [
        (a.x, b.x - a.x, rect.left(), rect.right()),
        (a.y, b.y - a.y, rect.top(), rect.bottom()),
    ] {
        if delta.abs() < 0.00001 {
            if origin < min || origin > max {
                return None;
            }
        } else {
            let p = (min - origin) / delta;
            let q = (max - origin) / delta;
            start = start.max(p.min(q));
            end = end.min(p.max(q));
        }
    }
    (start <= end).then(|| [a.lerp(b, start), a.lerp(b, end)])
}

fn draw_guide_cross(painter: &egui::Painter, pixel: Pos2, stroke: Stroke) {
    for axis in [Vec2::new(5.0, 0.0), Vec2::new(0.0, 5.0)] {
        painter.extend(egui::Shape::dashed_line(
            &[pixel - axis, pixel + axis],
            stroke,
            3.0,
            2.0,
        ));
    }
}

fn draw_note(painter: &egui::Painter, point: Pos2, text: &str) -> Rect {
    let colors = crate::chrome::context_colors(painter.ctx());
    draw_note_with_colors(painter, point, text, colors.ink, colors.panel)
}

fn draw_note_with_colors(
    painter: &egui::Painter,
    point: Pos2,
    text: &str,
    ink: Color32,
    panel: Color32,
) -> Rect {
    let text = painter.layout_no_wrap(text.to_owned(), egui::FontId::proportional(13.0), ink);
    let top = point + Vec2::new(10.0, -text.size().y - 4.0);
    let rect = Rect::from_min_size(top, text.size()).expand(3.0);
    painter.rect_filled(rect, 2, panel);
    painter.galley(top, text, ink);
    rect
}

#[derive(Clone, Copy)]
enum Inference {
    Close,
    Endpoint,
    Midpoint,
    Edge,
    Face,
    FaceCenter,
    CircleCenter,
    Quadrant,
    #[cfg(not(target_arch = "wasm32"))]
    HalfCircle,
    #[cfg(not(target_arch = "wasm32"))]
    ArcTangent,
    #[cfg(not(target_arch = "wasm32"))]
    ArcCorner,
    Tangent,
    Origin,
    GuidePoint,
    GuideLine,
    FromPoint(Vec3),
    #[cfg(not(target_arch = "wasm32"))]
    Aligned(Vec3, Vec3),
    #[cfg(not(target_arch = "wasm32"))]
    FromPair(Vec3, Vec3),
    #[cfg(not(target_arch = "wasm32"))]
    Through(Vec3),
    #[cfg(not(target_arch = "wasm32"))]
    Extension(Vec3),
    Intersection,
    LinearCrossing([f64; 3]),
    Axis(ModelAxis),
    #[cfg(not(target_arch = "wasm32"))]
    OnAxis(ModelAxis),
    Parallel,
    Perpendicular,
    FaceNormal,
}

#[derive(Clone, Copy)]
struct ConstructionHit<'a> {
    source: rotation::PickRefs<'a>,
    region: Option<u16>,
    point: ConstructionPoint,
    inference: Option<Inference>,
    object: Option<&'a str>,
    edge: Option<[[f32; 3]; 2]>,
}

// Keep the next pick (including its invalid marker) clear of the last operand.
fn solid_feedback_rect(clip: Rect, point: Pos2, size: Vec2, avoid: Option<Rect>) -> Rect {
    let mut pos = point + Vec2::new(10.0, -size.y - 6.0);
    if pos.x + size.x > clip.right() {
        pos.x = point.x - size.x - 10.0;
    }
    if pos.y < clip.top() {
        pos.y = point.y + 8.0;
    }
    let max = (clip.max - size).max(clip.min);
    let mut area = Rect::from_min_size(pos.clamp(clip.min, max), size);
    if let Some(other) = avoid.filter(|other| other.expand(2.0).intersects(area)) {
        pos.y = if other.bottom() + 4.0 <= max.y {
            other.bottom() + 4.0
        } else {
            other.top() - size.y - 4.0
        };
        area = Rect::from_min_size(pos.clamp(clip.min, max), size);
    }
    area
}

fn draw_solid_pick(
    painter: &egui::Painter,
    point: Pos2,
    step: &str,
    label: &str,
    picked: bool,
    avoid: Option<Rect>,
) -> Rect {
    let font = egui::FontId::proportional(14.0);
    let colors = crate::chrome::context_colors(painter.ctx());
    let label = painter.layout_no_wrap(label.to_owned(), font.clone(), colors.ink);
    let size = Vec2::new(label.size().x + 36.0, 24.0);
    let area = solid_feedback_rect(painter.clip_rect(), point, size, avoid);
    let marker = Rect::from_min_size(area.min, Vec2::splat(24.0));
    let center = marker.center();
    let stroke = if picked { colors.marker } else { colors.muted };
    painter.rect_filled(area, 2.0, colors.panel);
    painter.rect_stroke(marker, 0.0, Stroke::new(1.0_f32, stroke), egui::StrokeKind::Inside);
    painter.text(center, egui::Align2::CENTER_CENTER, step, font, colors.ink);
    let label_origin = marker.right_center() + Vec2::new(6.0, -label.size().y * 0.5);
    painter.galley(label_origin, label, colors.ink);
    area
}

#[test]
fn solid_feedback_does_not_cover_the_previous_pick() {
    let clip = Rect::from_min_max(Pos2::ZERO, Pos2::new(500.0, 350.0));
    for point in [Pos2::new(180., 80.), Pos2::new(490., 345.), Pos2::new(1., 1.)] {
        let first = solid_feedback_rect(clip, point, Vec2::new(110., 24.), None);
        for size in [Vec2::splat(18.), Vec2::new(115., 24.)] {
            let next = solid_feedback_rect(clip, point, size, Some(first));
            assert!(!first.intersects(next));
            assert!(clip.contains_rect(next));
        }
    }
}

fn loop_segments(points: &[Vec3]) -> impl Iterator<Item = [Vec3; 2]> + '_ {
    points
        .iter()
        .copied()
        .zip(points.iter().copied().cycle().skip(1))
        .map(|(a, b)| [a, b])
}

fn convex_offset(points: &[Vec3], normal: Vec3, distance: f32) -> Option<Vec<Vec3>> {
    if points.len() < 3 {
        return None;
    }
    let mut next = Vec::with_capacity(points.len());
    for (i, &point) in points.iter().enumerate() {
        let before = (point - points[(i + points.len() - 1) % points.len()]).normalize_or_zero();
        let after = (points[(i + 1) % points.len()] - point).normalize_or_zero();
        if before.cross(after).dot(normal) <= 0.000001 {
            return None;
        }
        let a = normal.cross(before);
        let b = normal.cross(after);
        let divisor = 1.0 + a.dot(b);
        if divisor <= 0.000001 {
            return None;
        }
        next.push(point + (a + b) * (distance / divisor));
    }
    let stays_ordered = loop_segments(points)
        .zip(loop_segments(&next))
        .all(|([a, b], [p, q])| p.is_finite() && q.is_finite() && (b - a).dot(q - p) > 0.000001);
    stays_ordered.then_some(next)
}

fn draw_offset_preview(
    painter: &egui::Painter,
    frame: Frame,
    rect: Rect,
    loops: Option<&[Vec<Vec3>]>,
    reference: OffsetReference,
    distance: Option<f32>,
    inks: ModelingInk,
) {
    if let Some(loops) = loops {
        let outline = Stroke::new(1.0_f32, inks.marker().gamma_multiply(0.75));
        for boundary in loops {
            draw_path(
                painter,
                frame,
                rect,
                boundary.iter().copied(),
                true,
                outline,
            );
        }
        // The server plans arbitrary contour arrangements. Preview only simple convex offsets.
        if let [outer] = loops
            && let Some(distance) = distance.filter(|value| value.abs() >= 0.000001)
            && (reference.panel.is_none() || distance > 0.)
            && let Some(points) = convex_offset(outer, Vec3::from_array(reference.normal), distance)
        {
            draw_preview_path(
                painter,
                frame,
                rect,
                points,
                true,
                inks.preview(1.5, None),
            );
        }
    }
    draw_preview_path(
        painter,
        frame,
        rect,
        reference.edge.map(Vec3::from_array),
        false,
        inks.preview(2.0, None),
    );
    let origin = Vec3::from_array(reference.position);
    if let Some(distance) = distance {
        let end = origin + Vec3::from_array(reference.inward) * distance;
        draw_preview_path(
            painter,
            frame,
            rect,
            [origin, end],
            false,
            inks.preview(1.5, None),
        );
    } else if let Some(pixel) = frame.screen(rect, origin) {
        painter.circle_filled(pixel, 3.0, inks.marker());
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CubeFace {
    Right,
    Left,
    Back,
    Front,
    Top,
    Bottom,
}

impl CubeFace {
    pub(crate) const ALL: [Self; 6] = [
        Self::Right,
        Self::Left,
        Self::Back,
        Self::Front,
        Self::Top,
        Self::Bottom,
    ];

    pub(crate) fn properties(self) -> (Vec3, &'static str, &'static str, u8) {
        match self {
            Self::Right => (Vec3::X, "Right", "右", 222),
            Self::Left => (Vec3::NEG_X, "Left", "左", 222),
            Self::Back => (Vec3::Y, "Back", "后", 238),
            Self::Front => (Vec3::NEG_Y, "Front", "正面", 238),
            Self::Top => (Vec3::Z, "Top", "顶部", 249),
            Self::Bottom => (Vec3::NEG_Z, "Bottom", "底部", 219),
        }
    }
}

#[derive(Clone, Copy)]
struct OrientationCube {
    center: Pos2,
    scale: f32,
}

impl OrientationCube {
    fn in_rect(rect: Rect) -> Option<Self> {
        if rect.width().min(rect.height()) < CUBE_HIT_RADIUS * 2.0 {
            return None;
        }
        let compact = rect.width() < 960.0;
        let offset = if compact { Vec2::new(-46.0, 42.0) } else { Vec2::new(-62.0, 53.0) };
        let center = rect.shrink(CUBE_HIT_RADIUS).clamp(rect.right_top() + offset);
        Some(Self { center, scale: if compact { 19.0 / CUBE_HALF_SIZE } else { 1.0 } })
    }

    fn hit(self, frame: Frame, pointer: Pos2) -> Option<CubeFace> {
        // The painted face wins at seams. The original larger silhouette
        // remains clickable around the smaller cube.
        let point = self.center + (pointer - self.center) / self.scale;
        cube_hit(frame, self.center, point).or_else(|| {
            (self.scale < 1.0).then(|| cube_hit(frame, self.center, pointer)).flatten()
        })
    }
}

// Inverse eye distance in cube half-sides. Keep the navigation aid independent
// of the model's zoom and lens shift, but follow its projection mode.
fn cube_perspective(frame: Frame) -> f32 {
    if frame.perspective { 0.105 } else { 0.0 }
}

fn cube_project(frame: Frame, center: Pos2, p: Vec3) -> Pos2 {
    let k = cube_perspective(frame);
    let size = CUBE_HALF_SIZE * (1.0 - k * 0.5) / (1.0 - k * frame.eye.dot(p));
    center + size * Vec2::new(frame.right.dot(p), -frame.up.dot(p))
}

fn cube_axes(normal: Vec3) -> (Vec3, Vec3) {
    let right = if normal.z != 0.0 {
        Vec3::X
    } else {
        Vec3::Z.cross(normal)
    };
    (right, normal.cross(right))
}

fn cube_faces(frame: Frame, center: Pos2) -> impl Iterator<Item = (CubeFace, f32, [Pos2; 4])> {
    CubeFace::ALL.into_iter().filter_map(move |side| {
        let normal = side.properties().0;
        // A perspective eye must lie outside the plane of the face.
        let facing = frame.eye.dot(normal) - cube_perspective(frame);
        (facing > 0.001).then(|| {
            let (a, b) = cube_axes(normal);
            let points = [
                normal - a - b,
                normal + a - b,
                normal + a + b,
                normal - a + b,
            ]
            .map(|p| cube_project(frame, center, p));
            (side, facing, points)
        })
    })
}

fn cube_hit(frame: Frame, center: Pos2, pointer: Pos2) -> Option<CubeFace> {
    // Outward faces wind consistently in screen space, even on the underside.
    cube_faces(frame, center).find_map(|(side, _, points)| {
        (0..4)
            .all(|i| {
                let edge = points[(i + 1) % 4] - points[i];
                let delta = pointer - points[i];
                edge.x * delta.y - edge.y * delta.x <= 0.001
            })
            .then_some(side)
    })
}

fn draw_orientation(
    painter: &egui::Painter,
    frame: Frame,
    cube: OrientationCube,
    chinese: bool,
    labels: &mut cube_labels::Labels,
) {
    let dark = (painter.ctx().theme() == egui::Theme::Dark)
        .then(|| crate::chrome::context_colors(painter.ctx()));
    let outline = dark.map_or(Color32::from_gray(66), |palette| palette.muted);
    let ink = dark.map_or(Color32::from_gray(24), |palette| palette.ink);
    for (side, _, points) in cube_faces(frame, cube.center) {
        let points = points.map(|point| cube.center.lerp(point, cube.scale));
        let fill = if dark.is_some() {
            match side {
                CubeFace::Top => Color32::from_gray(74),
                CubeFace::Front | CubeFace::Back => Color32::from_gray(54),
                CubeFace::Right | CubeFace::Left => Color32::from_gray(39),
                CubeFace::Bottom => Color32::from_gray(32),
            }
        } else {
            Color32::from_gray(side.properties().3)
        };
        painter.add(egui::Shape::convex_polygon(
            points.to_vec(),
            fill,
            Stroke::NONE,
        ));
        for i in 0..4 {
            painter.line_segment(
                [points[i], points[(i + 1) % 4]],
                Stroke::new(1.0_f32, outline),
            );
        }
    }
    labels.paint(painter, frame, cube, chinese, ink);
}

#[derive(Clone, Copy, Default, Pod, Zeroable)]
#[repr(C)]
struct Vertex {
    point: [f32; 3],
    color_and_shade: [f32; 4],
    object: f32,
    uv: [f32; 2],
    opacity: f32,
    face_flags: u32,
    side: f32,
}

impl Vertex {
    // Shared with viewport.wgsl. Keep the existing 13-word vertex stride.
    const TEXTURED: u32 = 1;
    const EDITABLE_PLANE: u32 = 2;
    // Bits 2..18 are the face index. Section caps have a separate layout.
    const DEFAULT_FRONT: u32 = 1 << 19;

    const ATTRIBUTES: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4, 2 => Float32, 3 => Float32x2, 4 => Float32, 5 => Uint32, 6 => Float32];

    fn layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &Self::ATTRIBUTES,
        }
    }
}

#[derive(Default)]
struct Geometry {
    bounds: Bounds,
    faces: Vec<Vertex>,
    simple_opaque: bool,
    edges: Vec<edges::ModelEdge>,
    line_patterns: Vec<[f32; 32]>,
    edge_bounds: Option<Bounds>,
    technical_lines: Vec<Vertex>,
    word_vertices: u32,
    #[cfg(not(target_arch = "wasm32"))]
    words: Vec<line_words::Word>,
    #[cfg(not(target_arch="wasm32"))]
    line_words: HashMap<u32, Arc<formo_core::model::lin::Definition>>,
    section_cut_lines: Vec<([[f32; 3]; 2], f32)>,
    grid: Vec<Vertex>,
    axes: Vec<Vertex>,
    edge_pick_blocks: std::sync::OnceLock<Vec<Bounds>>,
    restore_pick_blocks: std::sync::OnceLock<Vec<Bounds>>,
    face_pick_index: std::sync::OnceLock<face_pick::FacePickIndex>,
    triangles: Vec<Triangle>,
    textures: HashMap<String, SurfaceAsset>,
    reference_images: Vec<material::ReferenceImage>,
    image_borders: Vec<Edge>,
    has_figures: bool,
    watermarks: Arc<WatermarkSet>,
    appearance: Option<AppearanceRender>,
    line_segments: Vec<Edge>,
    restore_edges: Vec<Edge>,
    groups: HashSet<String>,
    closed_owners: HashSet<String>,
    instance_groups: HashSet<String>,
    instance_placements: HashMap<String, Mat4>,
    draw_epoch: Arc<()>,
    placement_bases: HashMap<String, Arc<placement::PlacementBasis>>,
    shared_prototypes: Arc<placement::PrototypesByObject>,
    guides: Vec<Guide>,
    modeling_aids: ModelingAids,
    dimensions: Vec<Dimension>,
    text_labels: Vec<LeaderText>,
    section_frames: Vec<SectionFrame>,
    section_boxes: Vec<SectionBoxFrame>,
    circle_centers: Vec<[f32; 3]>,
    dimension_ends: DimensionEnds,
    dimension_ink: DimensionInk,
    #[cfg(not(target_arch = "wasm32"))]
    dimension_format: Option<Arc<LengthFormat>>,
    face_outlines: HashMap<String, PlaneLoops>,
    partitions: HashMap<String, HashMap<usize, PlaneLoops>>,
    #[cfg(not(target_arch = "wasm32"))]
    edge_controls: HashMap<String, native::EdgeControls>,
    #[cfg(not(target_arch = "wasm32"))]
    pick_sources: Vec<formo_core::model::display::PickSource>,
    #[cfg(not(target_arch = "wasm32"))]
    locked_sources: HashMap<usize, Arc<str>>,
    #[cfg(not(target_arch = "wasm32"))]
    editable_sources: HashMap<String, usize>,
    #[cfg(not(target_arch = "wasm32"))]
    loose_layers: Arc<HashMap<String, Arc<[String]>>>,
    #[cfg(not(target_arch = "wasm32"))]
    terrain_brush: terrain::Brush,
    #[cfg(not(target_arch = "wasm32"))]
    scale_boxes: HashMap<String, formo_core::model::display::ScaleBox>,
    ids: HashMap<String, f32>,
    camera_home: Option<HomeCamera>,
    drawing_frame: Option<[[f64; 3]; 4]>,
    frames: HashMap<String, [[f32; 3]; 3]>,
    edit_bounds: Option<Bounds>,
}

// Qt bakes solid colours in two steps. Textures use only the shade step,
// while an unpainted back uses the continuous matte factor.
fn matte_color(color: [u8; 4], material: Option<[f64; 4]>, matte: f32) -> ([f32; 4], f32) {
    let [r, g, b, a] = material.unwrap_or_else(|| color.map(|v| f64::from(v) / 255.0));
    if matte < 0.0 {
        return ([r as f32, g as f32, b as f32, matte], a as f32);
    }
    let shade = (f64::from(matte) * 32.0).round_ties_even() / 32.0;
    let [r, g, b] =
        [r, g, b].map(|v| ((v * shade).min(1.0) * 64.0).round_ties_even() as f32 / 64.0);
    ([r, g, b, matte], a as f32)
}

fn triangle_matte(points: [[f32; 3]; 3], light: Vec3) -> f32 {
    let [a, b, c] = points.map(Vec3::from_array);
    let normal = (b - a).cross(c - a).normalize_or_zero();
    if normal == Vec3::ZERO {
        0.84375
    } else {
        0.62 + 0.38 * normal.dot(light).abs()
    }
}

impl Geometry {
    fn new(scene: RenderScene) -> Self {
        Self::with_cache(scene, None)
    }

    fn with_cache(scene: RenderScene, cache: Option<(&Self, &[crate::api::GroupSplice])>) -> Self {
        let mut geometry = Self {
            faces: Vec::with_capacity(scene.triangles.len() * 3),
            simple_opaque: cache.is_none_or(|(old, _)| old.simple_opaque),
            edges: Vec::with_capacity(scene.edges.len()),
            line_patterns: scene.line_patterns,
            #[cfg(not(target_arch="wasm32"))]
            line_words: scene.line_words,
            ids: cache.map(|(old, _)| old.ids.clone()).unwrap_or_default(),
            ..Self::default()
        };
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        let mut include = |point: [f32; 3]| {
            let point = Vec3::from_array(point);
            min = min.min(point);
            max = max.max(point);
        };
        for image in &scene.reference_images {
            image.corners.into_iter().for_each(&mut include);
            if let Some(foot) = image.foot {
                geometry.has_figures = true;
                let [a,b,_,d] = image.corners.map(Vec3::from_array);
                let base = (a + b) * 0.5;
                let extent = (Vec3::X + Vec3::Y) * a.distance(b) * foot.max(1. - foot);
                include((base - extent).to_array());
                include((base + extent + d - a).to_array());
            }
        }
        geometry.reference_images = scene.reference_images;
        geometry.collect_image_borders();
        geometry.partitions = scene.partitions;
        #[cfg(not(target_arch = "wasm32"))]
        {
            geometry.edge_controls = scene.edge_controls;
            geometry.pick_sources = scene.pick_sources;
            geometry.locked_sources = scene.locked_sources;
            geometry.editable_sources = scene.editable_sources;
            // Group splices and placement-only updates preserve row attributes.
            geometry.loose_layers = match cache {
                Some((old, _)) => Arc::clone(&old.loose_layers),
                None => Arc::new(scene.loose_layers),
            };
            geometry.terrain_brush = scene.terrain_brush;
            geometry.scale_boxes = scene.scale_boxes;
        }
        geometry.face_outlines = scene
            .face_outlines
            .into_iter()
            .map(|face| {
                let loops = face
                    .loops
                    .into_iter()
                    .map(|points| points.into_iter().map(Vec3::from_array).collect())
                    .collect();
                (face.object, loops)
            })
            .collect();
        geometry.instance_groups = scene.instance_groups.into_iter().collect();
        let light = Vec3::new(0.35, 0.25, 1.0).normalize();
        let mut cached_faces = cache.map(|(old, spans)| {
            (
                old,
                patch::previous_indices(old.triangles.len(), spans.iter().map(|s| s.triangles)),
            )
        });
        for triangle in &scene.triangles {
            triangle.points.into_iter().for_each(&mut include);
            if let Some((old, slots)) = &mut cached_faces
                && let Some(Some(index)) = slots.next()
            {
                geometry
                    .faces
                    .extend_from_slice(&old.faces[index * 3..index * 3 + 3]);
                continue;
            }
            let id = object_index(&mut geometry.ids, triangle.object.as_deref());
            let matte = triangle_matte(triangle.points, light);
            // An instance can keep these vertices across rotations. Retain its unlit
            // source colour so the fragment shader can reproduce Qt's two-stage rounding.
            let matte = if triangle
                .object
                .as_ref()
                .is_some_and(|id| geometry.instance_groups.contains(id))
            {
                -matte
            } else {
                matte
            };
            let (mut color_and_shade, opacity) = matte_color(
                triangle.color,
                triangle.material_rgba,
                if triangle.section_fill > 0 {
                    -1.
                } else {
                    matte
                },
            );
            if triangle.section_fill > 0 {
                // Caps are unlit. Encode the ground in their unused shade
                // slot. All RGB8 values plus one are exact integers in f32.
                let [r, g, b, custom] = triangle.color;
                color_and_shade[3] = if custom == 0 {
                    0.
                } else {
                    -(u32::from_le_bytes([r, g, b, 0]) as f32 + 1.)
                };
            }
            geometry.simple_opaque &= opacity >= 1.0
                && triangle.texture.is_none()
                && !matches!(triangle.back, Some(BackMaterial::Paint { .. }));
            let face_flags = if triangle
                .object
                .as_ref()
                .is_some_and(|id| geometry.face_outlines.contains_key(id))
            {
                Vertex::EDITABLE_PLANE
            } else {
                0
            };
            // Keep the original face across material sorting and back-face copies.
            #[cfg(not(target_arch = "wasm32"))]
            // Bits 2..18 hold the original face + 1. The top byte is the
            // display-only wash, shared by both sides of textured faces.
            let face_flags = face_flags
                | (triangle.source_face.map_or(0, |f| u32::from(f) + 1) << 2)
                | if triangle.outside {
                    u32::from(scene.outside_fade) << 24
                } else {
                    0
                };
            // Unpickable caps have no original face and no texture. Keep
            // the upper byte for the context wash and use the flat side
            // varying for the wythe count, leaving model vertices unchanged.
            let face_flags = face_flags | (triangle.section_joints & 0xffffff)
                | if triangle.default_front && triangle.section_fill == 0 {
                    Vertex::DEFAULT_FRONT
                } else {
                    0
                };
            for (point, uv) in triangle.points.into_iter().zip(triangle.uv) {
                geometry.faces.push(Vertex {
                    point,
                    color_and_shade,
                    object: id,
                    uv,
                    // These opaque caps use the same 13-word vertex layout.
                    // A bond ratio or fitted block pitch in mm is >= 1 (opaque).
                    opacity: if triangle.section_bond_ratio >= 1. {
                        triangle.section_bond_ratio
                    } else {
                        opacity
                    },
                    face_flags,
                    side: if triangle.section_fill > 0 {
                        4. + triangle.section_fill as f32
                            + 32. * (triangle.section_joints >> 24) as f32
                    } else {
                        match &triangle.back {
                            #[cfg(not(target_arch = "wasm32"))]
                            Some(BackMaterial::StyleOpacity(a)) => -*a,
                            Some(BackMaterial::Shared(true)) => 1.0,
                            Some(BackMaterial::Paint { .. }) => 2.0,
                            _ => 0.0,
                        }
                    },
                });
            }
        }
        let mut edge_min = Vec3::splat(f32::INFINITY);
        let mut edge_max = Vec3::splat(f32::NEG_INFINITY);
        // Ink strokes have a different vertex layout and are omitted from ModelEdge.
        let mut cached_edges =
            cache
                .filter(|(old, _)| old.technical_lines.is_empty())
                .map(|(old, spans)| {
                    (
                        old,
                        patch::previous_indices(
                            old.line_segments.len(),
                            spans.iter().map(|s| s.edges),
                        ),
                    )
                });
        for edge in &scene.edges {
            let cached_edge = cached_edges
                .as_mut()
                .and_then(|(old, slots)| slots.next().flatten().map(|index| old.edges[index]));
            edge.points.into_iter().for_each(&mut include);
            if edge.section_cut {
                geometry.section_cut_lines.push((edge.points, 1.));
            }
            if let Some([r, g, b]) = edge.ink {
                let id = object_index(
                    &mut geometry.ids,
                    edge.object.as_deref().or(edge.id.as_deref()),
                );
                geometry
                    .technical_lines
                    .extend(edge.points.map(|point| Vertex {
                        point,
                        color_and_shade: [
                            r as f32 / 255.0,
                            g as f32 / 255.0,
                            b as f32 / 255.0,
                            1.0,
                        ],
                        object: id,
                        ..Default::default()
                    }));
            } else {
                geometry.edges.push(cached_edge.unwrap_or_else(|| {
                    let id = object_index(
                        &mut geometry.ids,
                        edge.object.as_deref().or(edge.id.as_deref()),
                    );
                    edges::ModelEdge::new(edge, id)
                }));
                for point in edge.points.map(Vec3::from_array) {
                    edge_min = edge_min.min(point);
                    edge_max = edge_max.max(point);
                }
            }
        }
        if edge_min.is_finite() && edge_max.is_finite() {
            geometry.edge_bounds = Some(Bounds {
                min: edge_min,
                max: edge_max,
            });
        }
        if min.is_finite() && max.is_finite() {
            geometry.bounds = Bounds { min, max };
        }
        geometry.grid = ground_grid(geometry.bounds);
        geometry.axes = world_axes(geometry.bounds, scene.drawing_frame);
        geometry.triangles = scene.triangles;
        geometry.textures = scene.textures;
        geometry.watermarks = Arc::new(WatermarkSet {
            marks: scene.watermarks,
            background: scene
                .watermark_background
                .or(scene.appearance.map(|style| style.background))
                .unwrap_or([0.0; 3]),
        });
        geometry.appearance = scene.appearance;
        geometry.line_segments = scene.edges;
        geometry.restore_edges = scene.restore_edges;
        geometry.draw_epoch = scene.placement_sources.draw_epoch.unwrap_or_default();
        geometry.placement_bases = scene.placement_sources.bases;
        geometry.shared_prototypes = scene.placement_sources.prototypes;
        geometry.instance_placements = scene
            .instance_placements
            .into_iter()
            .map(|(id, matrix)| (id, Mat4::from_cols_array(&matrix)))
            .collect();
        geometry.groups = scene.groups.into_iter().collect();
        geometry.closed_owners = scene.closed_owners;
        geometry.guides = scene.guides;
        geometry.modeling_aids = scene.modeling_aids;
        geometry.dimensions = scene.dimensions;
        geometry.text_labels = scene.text_labels;
        geometry.section_cut_lines.extend(scene.cut_ink);
        for (points, [r, g, b]) in scene.pat_ink {
            geometry.technical_lines.extend(points.map(|point| Vertex {
                point,
                color_and_shade: [r, g, b, 1.],
                ..Default::default()
            }));
        }
        #[cfg(not(target_arch="wasm32"))]
        line_words::append(&mut geometry);
        geometry.section_frames = scene.section_frames;
        geometry.section_boxes = scene.section_boxes;
        geometry.circle_centers = scene.circle_centers;
        geometry.dimension_ends = scene.dimension_ends;
        geometry.dimension_ink = scene.dimension_ink;
        #[cfg(not(target_arch = "wasm32"))]
        {
            geometry.dimension_format = scene.dimension_format;
        }
        geometry.camera_home = scene.camera_home;
        geometry.drawing_frame = scene.drawing_frame;
        geometry.frames = scene.frames;
        if geometry.drawing_frame.is_some() {
            geometry.edit_bounds = edit::bounds_of(
                geometry
                    .triangles
                    .iter()
                    .filter(|t| t.object.is_some())
                    .flat_map(|t| t.points)
                    .chain(
                        geometry
                            .line_segments
                            .iter()
                            .filter(|e| !e.outside && !e.soft)
                            .flat_map(|e| e.points),
                    )
                    .map(Vec3::from_array),
            );
        }
        geometry
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn locked_face_owner(&self, face: &Triangle) -> Option<&str> {
        if !face.native_face || face.outside || face.section_fill != 0 || face.object.is_some() {
            return None;
        }
        self.locked_sources
            .get(&face.pick_key.source_slot()?)
            .map(AsRef::as_ref)
    }

    fn first_hit(&self, ray: Ray) -> Option<(f32, &Triangle)> {
        self.first_hit_with_margin(ray, 0.0)
    }

    fn first_hit_with_margin(&self, ray: Ray, margin: f32) -> Option<(f32, &Triangle)> {
        let index = self.face_pick_index
            .get_or_init(|| face_pick::FacePickIndex::new(&self.triangles));
        if margin == 0.0 && self.face_outlines.is_empty() && self.drawing_frame.is_none() {
            return index.first_hit(&self.triangles, ray);
        }
        index.first_hit_by(
            &self.triangles,
            ray,
            |t, p| ray.face_distance(t, p, margin),
            |id| self.face_outlines.contains_key(id),
            #[cfg(not(target_arch = "wasm32"))]
            |a, b| {
                (margin == 0.
                    && a.outside != b.outside
                    && (a.object.is_some() || b.object.is_some())
                    && self.same_support(a, b))
                .then_some(!a.outside)
            },
            #[cfg(target_arch = "wasm32")]
            |_, _| None,
        )
    }

    // A direct M press must respect a foreground outline, including a
    // locked one. Loose geometry is handled exclusively by move_pick.
    fn move_owner(
        &self,
        cursor: CursorProjection,
        hit: Option<ConstructionHit<'_>>,
    ) -> Option<String> {
        #[cfg(not(target_arch = "wasm32"))]
        if self.drawing_frame.is_some() || !self.pick_sources.is_empty() {
            let target = if let Some(edge) = self.pick_outline(cursor) {
                edge.selection_id()
            } else if let Some(owner) = self.picture_owner(cursor.ray()) {
                Some(owner.to_owned())
            } else if let Some((_, face)) = self.first_hit(cursor.ray()) {
                face.object.clone()
            } else {
                // Just outside a silhouette the ray can miss a visible corner.
                hit?.object.map(str::to_owned)
            }?;
            return (!self.editable_sources.contains_key(&target)).then_some(target);
        }
        self.pick(cursor.ray())
            .or_else(|| hit?.object.map(str::to_owned))
    }

    fn pick_outline(&self, cursor: CursorProjection) -> Option<&Edge> {
        let edge = self.edge_at(cursor, EdgePick::Snap(None))?.edge;
        (edge.select_owner || edge.id.is_some()).then_some(edge)
    }

    fn pick_target(&self, cursor: Option<CursorProjection>, ray: Option<Ray>) -> Option<String> {
        if let Some(edge) = cursor.and_then(|c| self.pick_outline(c)) {
            // A locked outline consumes the hit, just like a locked face.
            return edge.selection_id();
        }
        let ray = ray?;
        self.picture_owner(ray).map(str::to_owned).or_else(|| self.pick(ray))
    }

    fn pick(&self, ray: Ray) -> Option<String> {
        self.first_hit(ray)
            .and_then(|(_, triangle)| triangle.object.clone())
    }

    fn surface_at(&self, ray: Ray) -> Option<Vec3> {
        self.first_hit(ray)
            .map(|(distance, _)| ray.origin + ray.direction * distance)
    }

    #[cfg(test)]
    fn construction(
        &self,
        cursor: CursorProjection,
        tool: ViewportTool<'_>,
    ) -> Option<ConstructionHit<'_>> {
        self.construction_with(cursor, tool, InferenceOptions::default())
    }

    fn construction_with(
        &self,
        cursor: CursorProjection,
        tool: ViewportTool<'_>,
        options: InferenceOptions,
    ) -> Option<ConstructionHit<'_>> {
        self.construction_excluding(cursor, tool, options, MovingGuides::default(), None)
    }

    fn construction_excluding(
        &self,
        cursor: CursorProjection,
        tool: ViewportTool<'_>,
        options: InferenceOptions,
        excluded: MovingGuides<'_>,
        move_plane: Option<ConstructionPoint>,
    ) -> Option<ConstructionHit<'_>> {
        if let ViewportTool::Offset {
            reference: Some(reference),
        } = tool
        {
            let plane = ConstructionPoint {
                position: reference.position,
                normal: reference.normal,
            };
            let snapped = self
                .edge_at(cursor, EdgePick::Snap(Some(plane)))
                .filter(|hit| hit.endpoint);
            let (point, inference) = if let Some(hit) = snapped {
                (hit.point, Some(Inference::Endpoint))
            } else {
                (
                    cursor.ray().plane(
                        Vec3::from_array(reference.position),
                        Vec3::from_array(reference.normal),
                    )?,
                    None,
                )
            };
            return Some(ConstructionHit {
                source: Default::default(),
                region: None,
                point: ConstructionPoint {
                    position: point.to_array(),
                    ..plane
                },
                inference,
                object: None,
                edge: None,
            });
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let ViewportTool::TerrainLift(anchor) = tool {
            let p = Vec3::from(anchor);
            let normal = terrain::lift_normal(cursor.frame.eye)?;
            let point = cursor.ray().plane(p, normal)?;
            return Some(ConstructionHit {
                source: Default::default(),
                point: ConstructionPoint { position: p.with_z(point.z).to_array(), normal: Vec3::Z.to_array() },
                inference: None, object: None, edge: None, region: None,
            });
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let ViewportTool::TerrainHeight = tool {
            let mut hit = self.construction_with(cursor, ViewportTool::GuidePoint, options)?;
            hit.object = match hit.inference {
                Some(Inference::GuidePoint) => self.guide_at(cursor, None, false)?.guide.id.as_deref(),
                Some(Inference::Edge | Inference::Endpoint | Inference::Midpoint) =>
                    hit.source.edge?.id.as_deref(),
                _ => return None,
            };
            return Some(hit);
        }
        let view_plane = |position| ConstructionPoint {
            position,
            normal: cursor
                .frame
                .right
                .cross(cursor.frame.up)
                .normalize_or_zero()
                .to_array(),
        };
        let (plane, close) = match tool {
            #[cfg(not(target_arch = "wasm32"))]
            ViewportTool::TerrainGrid(position) => (
                Some(ConstructionPoint {
                    position,
                    normal: Vec3::Z.to_array(),
                }),
                None,
            ),
            ViewportTool::Sketch {
                mode: SketchMode::Axes,
                ..
            } => (None, None),
            ViewportTool::Sketch {
                mode: SketchMode::RotatedRectangle,
                start: Some(start),
                second: Some(position),
                ..
            } => {
                let normal = (Vec3::from(position) - Vec3::from(start.position)).try_normalize()?;
                (Some(ConstructionPoint { position, normal: normal.to_array() }), None)
            }
            ViewportTool::Rectangle(start) => (start.map(PlaneAnchor::display), None),
            ViewportTool::ReferenceImage(start)
            | ViewportTool::GuideCircle(start)
            | ViewportTool::Circle(start)
            | ViewportTool::Polygon { center: start, .. }
            | ViewportTool::Arc { start, .. }
            | ViewportTool::Sketch { start, .. } => (start, None),
            ViewportTool::Rotate { center, .. } => (center.map(PlaneAnchor::display), None),
            // The first silhouette can snap from outside a sloped face. Its fallback
            // drawing plane must not constrain the next independent boundary pick.
            ViewportTool::Line {
                start,
                close,
                divide,
                ..
            } => (if matches!(divide, Some(LineDivision::Explicit(_))) { None } else { start }, close),
            ViewportTool::Tape { .. }
            | ViewportTool::TapeGuide { .. }
            | ViewportTool::Section { .. }
            | ViewportTool::GuidePoint
            | ViewportTool::Paste(_)
            | ViewportTool::North(_)
            | ViewportTool::PreciseScale {
                pick: Some(ScalePivotPick::Inference),
                ..
            } => (None, None),
            ViewportTool::Dimension { a, b, .. } => (b.and(a).map(view_plane), None),
            ViewportTool::TextLabel { anchor } => {
                (anchor.map(|p| view_plane(p.map(|x| x as f32))), None)
            }
            // Preserve the true depth of visible reference points. Apply
            // the move plane only after all explicit snaps have been tried.
            ViewportTool::Move(_) if move_plane.is_some() => (None, None),
            ViewportTool::Move(start) => (
                start.map(|start| ConstructionPoint {
                    normal: Vec3::Z.to_array(),
                    ..start
                }),
                None,
            ),
            #[cfg(not(target_arch = "wasm32"))]
            ViewportTool::Extrude { face: None } => {
                let ray = cursor.ray();
                let (depth, mut hit) = self.surface_depth(ray)?;
                if hit.object.is_some_and(|id| self.overlapping_profiles(ray, depth, id)) {
                    hit.object = None;
                    hit.region = None;
                    hit.source.face = None;
                } else if let (Some(id), Some(face)) = (hit.object, hit.region)
                    && (self.edge_controls.contains_key(id) || self.partitions.contains_key(id))
                    && (!self.pull_interior(id, face, hit.point.position)
                        || !matches!(self.rectangle_target(cursor, hit),
                            PartitionTarget::Face {face: original, ..} if original == usize::from(face)))
                {
                    // Hover and click must agree at seams and overlapping faces.
                    hit.region = None;
                }
                return Some(hit);
            }
            #[cfg(target_arch = "wasm32")]
            ViewportTool::Extrude { face: None } => return self.surface(cursor.ray()),
            #[cfg(not(target_arch = "wasm32"))]
            ViewportTool::TerrainSurface => return self.surface(cursor.ray()),
            ViewportTool::Paint | ViewportTool::Solid { .. } => {
                return self.surface(cursor.ray());
            }
            _ => return None,
        };
        let ray = cursor.ray();
        let surface = if plane.is_none() && move_plane.is_none() {
            self.trace_surface(ray)
        } else {
            None
        };
        // Ground is the default, with a principal plane for a straight-on elevation.
        // Near the horizon, place on a vertical plane through the copied
        // corner. Using the world origin here changes depth in elevations.
        let paste_plane = if let ViewportTool::Paste(reference) = tool {
            let normal = if ray.direction.z.abs() >= 0.02 {
                Vec3::Z
            } else if ray.direction.x.abs() >= ray.direction.y.abs() {
                Vec3::X
            } else {
                Vec3::Y
            };
            Some((Vec3::from(reference), normal))
        } else {
            None
        };
        let ground = if let Some((anchor, normal)) = paste_plane {
            ray.plane(anchor, normal)
        } else if let Some([origin, _, _, normal]) = self.display_frame() {
            ray.plane(Vec3::from_array(origin), Vec3::from_array(normal))
        } else {
            ray.ground().map(Vec3::from_array)
        };
        let fallback = if let Some((_, normal)) = paste_plane {
            normal
        } else if ground.is_some() {
            self.display_frame()
                .map_or(Vec3::Z, |axes| Vec3::from_array(axes[3]))
        } else if cursor.frame.eye.x.abs() >= cursor.frame.eye.y.abs() {
            Vec3::X
        } else {
            Vec3::Y
        };
        let normal = plane
            .or(move_plane)
            .map(|p| p.normal)
            .or_else(|| surface.map(|s| s.point.normal))
            .unwrap_or(fallback.to_array());
        let make = |position: Vec3, inference, object| ConstructionHit {
            source: surface.map(|s| s.source).unwrap_or_default(),
            region: None,
            point: ConstructionPoint {
                position: position.to_array(),
                normal,
            },
            inference,
            object,
            edge: None,
        };
        if let Some(point) = close.map(Vec3::from_array)
            && cursor
                .frame
                .screen(cursor.rect, point)
                .is_some_and(|p| cursor.pointer.distance(p) <= ENDPOINT_PICK_RADIUS)
        {
            return Some(make(point, Some(Inference::Close), None));
        }
        // Only location input may infer across the edit boundary. In particular,
        // the first click of a transform must still resolve a local owner.
        let location = matches!(
            tool,
            ViewportTool::Rectangle(_)
                | ViewportTool::Line { .. }
                | ViewportTool::Circle(_)
                | ViewportTool::GuideCircle(_)
                | ViewportTool::Polygon { .. }
                | ViewportTool::Arc { .. }
                | ViewportTool::Sketch { .. }
                | ViewportTool::Tape { .. }
                | ViewportTool::TapeGuide { .. }
                | ViewportTool::Move(Some(_))
                | ViewportTool::MoveLinked(Some(_))
        );
        let mode = if location {
            EdgePick::Reference(plane, options)
        } else {
            EdgePick::Construction(plane, options)
        };
        let mut neighbours = Vec::new();
        let edge = self
            .collect_edge_hits(
                cursor,
                mode,
                (!self.guides.is_empty()).then_some(&mut neighbours),
            )
            .into_iter()
            .find(|h| self.visible_at(cursor, h.point, h.pixel));
        let near = |point| {
            plane_matches(point, plane)
                && cursor.frame.screen(cursor.rect, point).is_some_and(|pixel| {
                    pixel.distance(cursor.pointer) <= ENDPOINT_PICK_RADIUS
                        && self.visible_at(cursor, point, pixel)
                })
        };
        let origin = self.drawing_origin();
        // A foreground wire has no surface for the depth test above.
        // Don't grab the origin behind the edge that Tape is pulling from.
        if options.origin
            && near(origin)
            && edge.as_ref().is_none_or(|hit| {
                !hit.endpoint
                    && !(matches!(
                        tool,
                        ViewportTool::Tape { .. } | ViewportTool::TapeGuide { .. }
                    ) && (origin - hit.point).dot(ray.direction) > 0.0001
                        && cursor
                            .frame
                            .screen(cursor.rect, origin)
                            .is_some_and(|p| hit.distance <= p.distance(cursor.pointer) + 0.5))
            })
        {
            return Some(make(origin, Some(Inference::Origin), None));
        }
        if options.endpoint && edge.as_ref().is_none_or(|hit| !hit.endpoint)
            && let Some(base) = self.reference_images.iter().filter(|im| im.foot.is_some()).find_map(|im| {
                let [a,b,_,_] = im.displayed(cursor.frame, im.corners)?.map(Vec3::from_array);
                let base = a.lerp(b, im.foot?);
                near(base).then_some(base)
            })
        {
            return Some(make(base, Some(Inference::Endpoint), None));
        }
        if options.circle_center && edge.as_ref().is_none_or(|hit| !hit.endpoint)
            && let Some(center) = self.circle_centers.iter().copied()
                .chain(self.guides.iter().filter(|g|matches!(g.kind,GuideKind::Circle) && !excluded.contains(g)).map(|g|g.position))
                .map(Vec3::from_array).find(|point| near(*point))
        {
            return Some(make(center, Some(Inference::CircleCenter), None));
        }
        if !self.guides.is_empty()
            && edge.as_ref().is_none_or(|hit| !hit.endpoint)
            && let Some((point, kind)) = self.guide_snap(
                cursor,
                plane,
                tool,
                options,
                edge.as_ref(),
                excluded,
                &neighbours,
            )
        {
            return Some(make(point, Some(kind), None));
        }
        if let Some(guide) = self
            .guide_at_excluding(cursor, plane, false, excluded)
            .filter(|guide| {
                edge.as_ref().is_none_or(|edge| {
                    // Keep endpoints and crossings ahead of sliding guide hits.
                    if edge.endpoint
                        || matches!(edge.inference, Inference::LinearCrossing(_))
                        || matches!(guide.guide.kind, GuideKind::Circle)
                            && !matches!(edge.inference, Inference::Edge)
                    {
                        return false;
                    }
                    matches!(guide.guide.kind, GuideKind::Point) || guide.distance < edge.distance
                })
            })
        {
            let mark = if matches!(guide.guide.kind, GuideKind::Point) {
                Inference::GuidePoint
            } else {
                Inference::GuideLine
            };
            return Some(ConstructionHit {
                edge: guide.edge,
                ..make(guide.point, Some(mark), None)
            });
        }
        if let Some(hit) = edge {
            // Outside geometry supplies a coordinate, never an editable grip or binding.
            if hit.edge.outside {
                return Some(ConstructionHit {
                    source: Default::default(),
                    ..make(hit.point, Some(hit.inference), None)
                });
            }
            return Some(ConstructionHit {
                source: rotation::PickRefs {
                    edge: Some(hit.edge),
                    face: surface.and_then(|s| s.source.face),
                },
                edge: (matches!(hit.inference, Inference::Edge)
                    || matches!(tool, ViewportTool::Tape { .. }) && matches!(hit.inference, Inference::Midpoint)
                    || tool.placing_origin()).then_some(hit.edge.points),
                ..make(hit.point, Some(hit.inference), hit.edge.object.as_deref())
            });
        }
        if options.face_center
            && let Some(id) = surface.and_then(|hit| hit.object)
            && self.face_outlines.contains_key(id)
        {
            let (center, area) = self.triangles.iter()
                .filter(|triangle| triangle.object.as_deref() == Some(id))
                .fold((Vec3::ZERO, 0.0), |(sum, total), triangle| {
                    let [a, b, c] = triangle.points.map(Vec3::from_array);
                    let area = (b - a).cross(c - a).length();
                    (sum + (a + b + c) * (area / 3.0), total + area)
                });
            if area > 0.0 && near(center / area) {
                return Some(make(center / area, Some(Inference::FaceCenter), Some(id)));
            }
        }
        if let Some(plane) = plane.or(move_plane) {
            let origin = Vec3::from(plane.position);
            let axis = Vec3::from(plane.normal);
            // Edge-on, the visible diameter still determines a zero direction
            // for a typed turn. Never infer the sweep angle from hidden depth.
            if matches!(tool, ViewportTool::Rotate { center: Some(_), arm: None })
                && ray.direction.dot(axis).abs() < 0.00001
            {
                let diameter = axis.cross(ray.direction).try_normalize()?;
                let distance = ray.axis_distance(origin, diameter)?;
                return (distance.abs() > 1e-6)
                    .then(|| make(origin + diameter * distance, None, None));
            }
            let point = ray.plane(origin, axis);
            if let ViewportTool::Sketch {
                mode: SketchMode::RotatedRectangle,
                start: Some(start),
                second: Some(_),
                ..
            } = tool
                && (ray.direction.dot(axis).abs() < 0.02 || point.is_none_or(|p| p == ray.origin))
            {
                // As in Qt's _width_cursor, an edge-on second dial has
                // no reliable depth. Read width in the initial plane.
                let p = ray.plane(start.position.into(), start.normal.into())?;
                return Some(make(p - axis * (p - origin).dot(axis), None, None));
            }
            return point.map(|point| make(point, None, None));
        }
        surface.or_else(|| {
            ground
                .or_else(|| ray.plane(paste_plane.map_or(Vec3::ZERO, |p| p.0), fallback))
                .map(|point| make(point, None, None))
        })
    }

    fn surface(&self, ray: Ray) -> Option<ConstructionHit<'_>> {
        self.surface_depth(ray).map(|(_, hit)| hit)
    }

    fn surface_depth(&self, ray: Ray) -> Option<(f32, ConstructionHit<'_>)> {
        let (depth, triangle) = self.first_hit(ray)?;
        if triangle.section_fill != 0 || self.drawing_frame.is_some() && triangle.object.is_none() {
            return None;
        }
        let [a, b, c] = triangle.points.map(Vec3::from_array);
        let mut position = ray.origin + ray.direction * depth;
        // Depth is rounded for ordering. A constant coordinate on all
        // three corners is exact, even when ray reconstruction loses it.
        for axis in 0..3 {
            if a[axis] == b[axis] && a[axis] == c[axis] {
                position[axis] = a[axis];
            }
        }
        Some((depth, ConstructionHit {
            source: rotation::PickRefs {
                edge: None,
                face: Some(triangle),
            },
            region: triangle.region,
            point: ConstructionPoint {
                position: position.to_array(),
                normal: (b - a).cross(c - a).normalize_or_zero().to_array(),
            },
            inference: Some(Inference::Face),
            object: triangle.object.as_deref(),
            edge: None,
        }))
    }

    fn offset_loops(&self, id: &str, panel: Option<u16>) -> Option<std::borrow::Cow<'_, [Vec<Vec3>]>> {
        if let Some(loops) = self.face_boundaries(id, panel) {
            return Some(std::borrow::Cow::Borrowed(loops));
        }
        // A neighbouring edit may disable pulling without changing this
        // face. Read its original ring only on demand, not for every mesh.
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(face) = panel {
            let source = self.pick_sources.get(*self.editable_sources.get(id)?)?;
            let outer = source.face_corners(usize::from(face))
                .map(|p| Vec3::from_array(p.map(|x| x as f32))).collect();
            return Some(std::borrow::Cow::Owned(vec![outer]));
        }
        None
    }

    fn offset_reference(&self, cursor: CursorProjection) -> Option<(&str, OffsetReference)> {
        // After an offset the newly created edge runs through the cursor. Allow
        // for f32 roundoff there so we keep the front face on both wasm and native.
        // Limit tolerance to 0.01 mm and 1/32 of a pixel even at the near plane.
        let frame = cursor.frame;
        let near_scale = if frame.perspective { frame.near } else { 1.0 };
        let pixel = 2.0 * frame.ray_scale.y * near_scale / cursor.rect.height();
        let margin = (pixel / 32.0).min(0.00001);
        let ray = cursor.ray();
        let (depth, face) = self.first_hit_with_margin(ray, margin)?;
        let object = face.object.as_deref()?;
        #[cfg(not(target_arch = "wasm32"))]
        let panel = if face.native_face {
            let index = face.source_face?;
            let slot = *self.editable_sources.get(object)?;
            if face.pick_key.source_slot() != Some(slot)
                || self.front_image(ray, Some(depth), false).is_some()
                || self.pick_sources.get(slot)?.face_attributes(usize::from(index))
                    .is_some_and(|a| a.hidden || a.protected)
            {
                return None;
            }
            if face.offset_panel {
                if self.covers(ray, depth, |t| t.native_face
                    && t.pick_key.source_slot() == Some(slot) && t.source_face == Some(index))
                {
                    return None;
                }
                Some(index)
            } else {
                if index != 0 || self.overlapping_profiles(ray, depth, object) {
                    return None;
                }
                None
            }
        } else {
            None
        };
        #[cfg(target_arch = "wasm32")]
        let panel = None;
        let loops = self.offset_loops(object, panel)?;
        let loop_points = loops.first()?;
        let first = *loop_points.first()?;
        let normal = loop_segments(loop_points)
            .fold(Vec3::ZERO, |normal, [a, b]| {
                normal + (a - first).cross(b - first)
            })
            .normalize_or_zero();
        if normal == Vec3::ZERO {
            return None;
        }
        let hit = ray.origin + ray.direction * depth;
        let (point, edge, direction) = loop_segments(loop_points)
            .filter_map(|[a, b]| {
                let segment = b - a;
                let length = segment.length();
                if length < 0.000001 {
                    return None;
                }
                let direction = segment / length;
                let point = a + direction * (hit - a).dot(direction).clamp(0.0, length);
                Some((point, [a, b], direction))
            })
            .min_by(|a, b| {
                a.0.distance_squared(hit)
                    .total_cmp(&b.0.distance_squared(hit))
            })?;
        Some((
            object,
            OffsetReference {
                panel,
                hit: hit.to_array(),
                position: point.to_array(),
                normal: normal.to_array(),
                inward: normal.cross(direction).to_array(),
                edge: edge.map(|point| point.to_array()),
            },
        ))
    }

    fn pick_edges(&self, cursor: CursorProjection, mode: EdgePick) -> impl Iterator<Item = &Edge> {
        let (lines, index) = if matches!(mode, EdgePick::Restore) {
            (&self.restore_edges, &self.restore_pick_blocks)
        } else {
            (&self.line_segments, &self.edge_pick_blocks)
        };
        let blocks = index.get_or_init(|| pick_blocks(lines, |e| e.points));
        let planes = cursor.pick_planes();
        let borders = if matches!(mode, EdgePick::Construction(..) | EdgePick::Reference(..)) {
            self.image_borders.as_slice()
        } else {
            &[]
        };
        lines
            .chunks(PICK_BLOCK)
            .enumerate()
            .filter(move |(i, _)| blocks.get(*i).is_none_or(|b| b.reaches_cursor(&planes)))
            .flat_map(|(_, chunk)| chunk)
            .chain(borders)
            .filter(move |edge| {
                #[cfg(not(target_arch = "wasm32"))]
                if matches!(mode, EdgePick::Displayed) {
                    // Include the hidden-geometry strokes and competing lines
                    // outside the editing scope. Soft lines have a stroke too.
                    return !edge.soft;
                }
                (!edge.outside || matches!(mode, EdgePick::Reference(..)))
                    && !edge.decorative
                    && !edge.soft
            })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn snap_edge(&self, edge: &Edge) -> formo_core::model::display::SnapLine {
        formo_core::model::display::SnapLine::Edge(self.pick_edge(edge).map(|p| p.to_array()))
    }

    // A section may expose only a subinterval of an original edge.
    #[cfg(not(target_arch = "wasm32"))]
    fn within_clip(edge: &Edge, hit: [f64; 3]) -> bool {
        if edge.caps.is_none() {
            return true;
        }
        let point = glam::DVec3::from(hit).as_vec3();
        let [a, b] = edge.points.map(Vec3::from_array);
        a != b && (point - a).dot(point - b) <= 0.
    }

    fn edge_crossing(&self, a: &Edge, b: &Edge) -> Option<[f64; 3]> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let hit = self.snap_edge(a).crossing(self.snap_edge(b))?;
            (Self::within_clip(a, hit) && Self::within_clip(b, hit)).then_some(hit)
        }
        #[cfg(target_arch = "wasm32")]
        {
            // The web viewer receives display segments only.
            let [start, end] = a.points.map(Vec3::from_array);
            let [p, q] = b.points.map(Vec3::from_array);
            let dir = (end - start).try_normalize()?;
            let t = axis::crossing(start, dir, p, q).filter(|t| (0.0..=1.0).contains(t))?;
            let point = p.lerp(q, t);
            ((point - start).dot(point - end) <= 0.).then_some(point.as_dvec3().to_array())
        }
    }

    fn edge_hits(&self, cursor: CursorProjection, mode: EdgePick) -> Vec<EdgeHit<'_>> {
        self.collect_edge_hits(cursor, mode, None)
    }

    fn edge_snap_points(
        &self,
        edge: &Edge,
        endpoints: bool,
        midpoint: bool,
    ) -> [Option<(Vec3, Inference)>; 3] {
        // Clipping cannot create model vertices or move the midpoint.
        let [a, b] = edge.points.map(Vec3::from_array);
        let caps = edge.caps.unwrap_or([true; 2]);
        let mid = if !midpoint {
            None
        } else if caps == [true; 2] {
            Some(a.midpoint(b))
        } else {
            let [start, end] = self.pick_edge(edge);
            let center = start.midpoint(end).as_vec3();
            ((center - a).dot(center - b) <= 0.).then_some(center)
        };
        [
            (endpoints && caps[0]).then_some((a, Inference::Endpoint)),
            (endpoints && caps[1]).then_some((b, Inference::Endpoint)),
            mid.map(|p| (p, Inference::Midpoint)),
        ]
    }

    fn collect_edge_hits<'a>(
        &'a self,
        cursor: CursorProjection,
        mode: EdgePick,
        neighbours: Option<&mut Vec<&'a Edge>>,
    ) -> Vec<EdgeHit<'a>> {
        let mut hits = Vec::new();
        let (plane, endpoints, midpoint, intersections, on_edge) = match mode {
            EdgePick::Construction(plane, options) | EdgePick::Reference(plane, options) => (
                plane,
                options.endpoint,
                options.midpoint,
                options.intersection,
                options.edge,
            ),
            #[cfg(not(target_arch = "wasm32"))]
            EdgePick::Linked(options) => (None, options.endpoint, options.midpoint, options.intersection, options.edge),
            EdgePick::Snap(plane) => (plane, true, false, false, true),
            _ => (None, false, false, false, true),
        };
        for edge in self.pick_edges(cursor, mode) {
            if matches!(mode, EdgePick::Erase) && self.erase_id(edge).is_none() {
                continue;
            }
            #[cfg(not(target_arch="wasm32"))]
            let original = matches!(mode, EdgePick::Restore)
                && edge.source_edge.is_some()
                && (edge.locked_owner.is_some()
                    || edge.object.as_ref().is_some_and(|id| self.editable_sources.contains_key(id)));
            #[cfg(target_arch="wasm32")]
            let original=false;
            if matches!(mode, EdgePick::Bevel | EdgePick::Soften | EdgePick::Restore)
                && !original && edge.id.is_none()
            {
                continue;
            }
            let points = edge.points.map(Vec3::from_array);
            if endpoints || midpoint {
                let snaps = self.edge_snap_points(edge, endpoints, midpoint);
                for (point, inference) in snaps.into_iter().flatten() {
                    if plane_matches(point, plane)
                        && let Some(pixel) = cursor.frame.screen(cursor.rect, point)
                    {
                        let distance = pixel.distance(cursor.pointer);
                        if distance <= ENDPOINT_PICK_RADIUS {
                            hits.push(EdgeHit {
                                edge,
                                point,
                                pixel,
                                distance,
                                endpoint: matches!(inference, Inference::Endpoint),
                                inference,
                            });
                        }
                    }
                }
            }
            if (on_edge || intersections)
                && let Some((point, pixel)) = cursor.nearest_on_segment(points)
            {
                let distance = pixel.distance(cursor.pointer);
                // An oblique edge can cross the workplane away from the
                // pointer's nearest point. Test the intersection itself below.
                if distance <= EDGE_PICK_RADIUS && (intersections || plane_matches(point, plane)) {
                    hits.push(EdgeHit {
                        edge,
                        point,
                        pixel,
                        distance,
                        endpoint: false,
                        inference: Inference::Edge,
                    });
                }
            }
        }
        if intersections {
            let mut adjacent: Vec<_> = hits
                .iter()
                .filter(|hit| matches!(hit.inference, Inference::Edge))
                .collect();
            adjacent.sort_unstable_by(|a, b| a.distance.total_cmp(&b.distance));
            adjacent.truncate(MAX_CROSSING_CANDIDATES);
            if let Some(out) = neighbours {
                out.extend(adjacent.iter().map(|h| h.edge));
            }
            let mut crossings = Vec::new();
            for (index, a) in adjacent.iter().enumerate() {
                for b in &adjacent[index + 1..] {
                    let Some(world) = self.edge_crossing(a.edge, b.edge) else {
                        continue;
                    };
                    let point = glam::DVec3::from(world).as_vec3();
                    if plane_matches(point, plane)
                        && let Some(pixel) = cursor.frame.screen(cursor.rect, point)
                    {
                        let distance = pixel.distance(cursor.pointer);
                        if distance <= EDGE_PICK_RADIUS {
                            crossings.push(EdgeHit {
                                edge: a.edge,
                                point,
                                pixel,
                                distance,
                                endpoint: false,
                                inference: Inference::LinearCrossing(world),
                            });
                        }
                    }
                }
            }
            hits.extend(crossings);
        }
        if !on_edge || plane.is_some() {
            hits.retain(|hit| {
                !matches!(hit.inference, Inference::Edge)
                    || on_edge && plane_matches(hit.point, plane)
            });
        }
        let rank = |inference| match inference {
            Inference::Endpoint => 0,
            Inference::Intersection | Inference::LinearCrossing(_) => 1,
            Inference::Midpoint => 2,
            _ => 3,
        };
        hits.sort_unstable_by(|a, b| {
            rank(a.inference)
                .cmp(&rank(b.inference))
                .then_with(|| a.distance.total_cmp(&b.distance))
                .then_with(|| {
                    (a.point - cursor.frame.eye_position)
                        .length_squared()
                        .total_cmp(&(b.point - cursor.frame.eye_position).length_squared())
                })
                .then_with(|| a.edge.outside.cmp(&b.edge.outside))
        });
        hits
    }

    fn edge_at(&self, cursor: CursorProjection, mode: EdgePick) -> Option<EdgeHit<'_>> {
        self.edge_hits(cursor, mode).into_iter()
            .find(|candidate| self.visible_at(cursor, candidate.point, candidate.pixel))
    }

    fn visible_at(&self, cursor: CursorProjection, point: Vec3, pixel: Pos2) -> bool {
        self.visible_along(cursor.frame.ray(cursor.rect, pixel), point)
    }

    fn visible_along(&self, ray: Ray, point: Vec3) -> bool {
        let depth = (point - ray.origin).dot(ray.direction);
        let tolerance = (depth.abs() * 0.00002).max(0.0001);
        self.first_hit(ray).is_none_or(|(surface, _)| depth <= surface + tolerance)
            // Picture groups occlude geometry behind them, including flat
            // scans. Keep a tracing edge on the picture plane selectable.
            && self.image_hit(ray, |image| image.owner.is_some())
                .is_none_or(|(picture, _)| depth <= picture + tolerance)
    }

    fn erase_id<'a>(&self, edge: &'a Edge) -> Option<&'a str> {
        edge.id.as_deref().or_else(|| {
            edge.object
                .as_deref()
                .filter(|id| self.groups.contains(*id))
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn erase_edge(
        &self,
        cursor: CursorProjection,
        mode: EraseMode,
    ) -> Option<Result<(String, usize), ()>> {
        let mode = if mode == EraseMode::Restore {
            EdgePick::Restore
        } else {
            EdgePick::LocalEdge
        };
        let edge = self.visible_edge_hit(cursor, mode)?;
        if edge.locked_owner.is_some() {
            return Some(Err(()));
        }
        let id = edge.object.as_ref()?;
        let index = usize::from(edge.source_edge?);
        // A direct mesh can have a writable placement but a protected
        // segment elsewhere in its definition. Never skip that hit and
        // apply just the remainder of the stroke to neighbouring meshes.
        Some(self.editable_sources.contains_key(id).then(|| (id.clone(), index)).ok_or(()))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn terrain_height_edge(
        &self,
        cursor: CursorProjection,
        hit: ConstructionHit<'_>,
    ) -> Option<(String, usize)> {
        // Endpoint and midpoint snaps can outrank a closer contour. Keep the
        // local editability and corner checks, but never retarget the snap.
        let snapped = hit.source.edge?;
        let edge = self.visible_local_edge(cursor, EdgePick::LocalEdge)?;
        if edge.object != snapped.object || edge.source_edge != snapped.source_edge {
            return None;
        }
        Some((edge.object.clone()?, usize::from(edge.source_edge?)))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn visible_local_edge(&self, cursor: CursorProjection, mode: EdgePick) -> Option<&Edge> {
        let edge = self.visible_edge_hit(cursor, mode)?;
        self.editable_sources.get(edge.object.as_ref()?)?;
        edge.source_edge?;
        Some(edge)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn visible_edge_hit(&self, cursor: CursorProjection, mode: EdgePick) -> Option<&Edge> {
        let hits = self.edge_hits(cursor, mode);
        let hit = hits
            .iter()
            .find(|h| self.visible_at(cursor, h.point, h.pixel))?;
        // A corner alone cannot identify which incident edge to edit.
        if hits.iter().any(|other| {
            (hit.edge.object != other.edge.object || hit.edge.source_edge != other.edge.source_edge)
                && hit.point.distance_squared(other.point) <= 0.00005_f32.powi(2)
        }) {
            return None;
        }
        Some(hit.edge)
    }

    fn label_block(
        &self,
        cursor: CursorProjection,
        painter: &egui::Painter,
    ) -> Option<&LeaderText> {
        self.text_labels.iter().rev().find(|label| {
            let Some((pos, align)) = label.text_origin(cursor.frame, cursor.rect) else {
                return false;
            };
            let layout = painter.layout_no_wrap(
                label.text.clone(),
                egui::FontId::proportional(14.0),
                Color32::WHITE,
            );
            align
                .anchor_size(pos, layout.size())
                .contains(cursor.pointer)
        })
    }

    fn eraser_pick(
        &self,
        cursor: CursorProjection,
        mode: EraseMode,
        painter: Option<&egui::Painter>,
    ) -> Option<(&str, Option<&str>)> {
        // Qt gives the drawn text block priority over all geometry. Its
        // leader, like a dimension line, is picked after edges and guides.
        if mode == EraseMode::Erase
            && let Some(painter) = painter
            && let Some(label) = self.label_block(cursor, painter)
        {
            return label.editable.then_some((&label.id, None));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if mode == EraseMode::Erase
            && let Some(painter) = painter
            && let Some(dim) = self.dimension_at(cursor, painter)
        {
            return dim.editable.then_some((&dim.id, None));
        }
        match mode {
            EraseMode::Erase => self.erase_target(cursor),
            EraseMode::Hide => self.erasable_edge_or_group(cursor),
            EraseMode::Soften | EraseMode::Restore => {
                let pick = if mode == EraseMode::Restore { EdgePick::Restore } else { EdgePick::Soften };
                let hit = self.edge_at(cursor, pick)?;
                Some((hit.edge.id.as_deref()?, hit.edge.curve.as_deref()))
            }
        }
    }

    fn erasable_edge_or_group(&self, cursor: CursorProjection) -> Option<(&str, Option<&str>)> {
        if let Some(hit) = self.edge_at(cursor, EdgePick::Erase) {
            return self
                .erase_id(hit.edge)
                .map(|id| (id, hit.edge.curve.as_deref()));
        }
        let (_, triangle) = self.first_hit(cursor.ray())?;
        triangle.object.as_deref().filter(|id| self.groups.contains(*id)).map(|id| (id, None))
    }

    fn erase_target(&self, cursor: CursorProjection) -> Option<(&str, Option<&str>)> {
        if let Some(target) = self.erasable_edge_or_group(cursor) {
            return Some(target);
        }
        if let Some(id) = self.guide_at(cursor, None, true).and_then(|hit| hit.guide.id.as_deref()) {
            return Some((id, None));
        }
        let distance = |line: [[f32; 3]; 2]| {
            let (_, pixel) = cursor.nearest_on_segment(line.map(Vec3::from_array))?;
            let d = pixel.distance(cursor.pointer);
            (d <= EDGE_PICK_RADIUS).then_some(d)
        };
        self.dimensions
            .iter()
            .filter(|dim| dim.editable)
            .filter_map(|dim| {
                dim.segments()
                    .into_iter()
                    .filter_map(distance)
                    .min_by(f32::total_cmp)
                    .map(|d| (d, dim.id.as_str()))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .or_else(|| {
                self.text_labels
                    .iter()
                    .filter(|label| label.editable)
                    .filter_map(|label| {
                        distance([label.anchor, label.position]).map(|d| (d, label.id.as_str()))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
            })
            .map(|(_, id)| (id, None))
    }

    fn guide_at(
        &self,
        cursor: CursorProjection,
        plane: Option<ConstructionPoint>,
        erasable_only: bool,
    ) -> Option<GuideHit<'_>> {
        self.guide_at_excluding(cursor, plane, erasable_only, MovingGuides::default())
    }

    fn guide_at_excluding(
        &self,
        cursor: CursorProjection,
        plane: Option<ConstructionPoint>,
        erasable_only: bool,
        excluded: MovingGuides<'_>,
    ) -> Option<GuideHit<'_>> {
        self.guides
            .iter()
            .filter(|guide| !excluded.contains(guide) && (!erasable_only || guide.id.is_some()))
            .filter_map(|guide| guide.hit(cursor, self.bounds))
            .filter(|hit| plane_matches(hit.point, plane))
            .min_by(|a, b| a.distance.total_cmp(&b.distance))
    }

    pub(super) fn has_annotations(&self) -> bool {
        !self.dimensions.is_empty()
            || !self.text_labels.is_empty()
            || !self.section_frames.is_empty()
            || !self.section_boxes.is_empty()
            || !self.section_cut_lines.is_empty()
    }

    fn selection_ink(&self, fallback: Color32) -> Color32 {
        let aids = self.modeling_aids;
        if aids.selected_explicit { aid_color(aids.selected) } else { fallback }
    }

    pub(super) fn draw_annotations(&self, painter: &egui::Painter, frame: Frame, rect: Rect) {
        self.draw_annotations_with_box(painter, frame, rect, false, None, None, None, &[], &[]);
    }

    fn draw_dimension(
        &self,
        painter: &egui::Painter,
        frame: Frame,
        rect: Rect,
        dimension: &Dimension,
        line: Stroke,
    ) {
        let ink = line.color;
        let font_size = f32::from(self.dimension_ink.font_size) * (4.0 / 3.0);
        let [a, b] = dimension.anchors.map(Vec3::from_array);
        let [start, end] = dimension.line.map(Vec3::from_array);
        for points in [[a, start], [b, end], [start, end]] {
            draw_path(painter, frame, rect, points, false, line);
        }
        if let (Some(start), Some(end)) = (frame.screen(rect, start), frame.screen(rect, end)) {
            let screen = end - start;
            if screen.length_sq() < 1.0 {
                return;
            }
            let along = screen.normalized();
            let across = along.rot90();
            match self.dimension_ends {
                DimensionEnds::Tick => {
                    let tick = (along - across) * 4.0;
                    for at in [start, end] {
                        painter.line_segment([at - tick, at + tick], line);
                    }
                }
                DimensionEnds::Arrow => {
                    for (at, sign) in [(start, 1.0), (end, -1.0)] {
                        let base = at + along * (sign * 8.0);
                        painter.add(egui::Shape::convex_polygon(
                            vec![at, base - across * 2.3, base + across * 2.3],
                            ink,
                            Stroke::NONE,
                        ));
                    }
                }
                DimensionEnds::None => {}
            }
            let (center, upright) = Dimension::text_pose(start, end, font_size);
            let layout = painter.layout_no_wrap(
                dimension.label.clone(),
                egui::FontId::proportional(font_size),
                ink,
            );
            let origin = center - layout.size() * 0.5;
            painter.add(
                egui::epaint::TextShape::new(origin, layout, ink)
                    .with_angle_and_anchor(upright.angle(), egui::Align2::CENTER_CENTER),
            );
        }
    }

    fn draw_annotations_with_box(
        &self,
        painter: &egui::Painter,
        frame: Frame,
        rect: Rect,
        dark_canvas: bool,
        accent: Option<Color32>,
        editing: Option<u64>,
        selected_plane: Option<u64>,
        selected: &[usize],
        selected_leaders: &[usize],
    ) {
        let aids = self.modeling_aids;
        let marker = accent.unwrap_or(MARKER);
        if aids.show_section_cuts && !self.section_cut_lines.is_empty() {
            let color = aid_color(aids.section_cut);
            for (edge, scale) in &self.section_cut_lines {
                let stroke = Stroke::new(aids.section_cut_width * scale, color);
                draw_path(painter, frame, rect, edge.map(Vec3::from_array), false, stroke);
            }
        }
        for section in self
            .section_boxes
            .iter()
            .filter(|section| Some(section.uid) != editing)
        {
            section.paint(painter, frame, rect, marker);
        }
        for section in &self.section_frames {
            let normal = Vec3::from_array(section.normal).normalize_or_zero();
            if normal.length_squared() < 0.1 {
                continue;
            }
            let stroke = if selected_plane == Some(section.uid) {
                Stroke::new(3.0_f32, self.selection_ink(marker))
            } else if section.active {
                Stroke::new(1.0_f32, aid_color(aids.section_active))
            } else {
                Stroke::new(1.0_f32, aid_color(aids.section_inactive))
            };
            if section.active && frame.eye.dot(normal).abs() > 0.995 {
                self.draw_aligned_section(
                    painter,
                    frame,
                    rect,
                    &section.symbol,
                    stroke,
                );
                continue;
            }
            section_frame(
                painter,
                frame,
                rect,
                Vec3::from_array(section.point),
                normal,
                (self.bounds.radius() * 0.42).max(0.3),
                stroke,
                &section.symbol,
            );
        }
        for dimension in &self.dimensions {
            let [r, g, b] = self.dimension_ink.color;
            let marked = !selected.is_empty()
                && dimension
                    .index()
                    .is_some_and(|i| selected.binary_search(&i).is_ok());
            let ink = if marked {
                self.selection_ink(marker)
            } else if dark_canvas && [r, g, b] == DimensionInk::default().color {
                Color32::from_rgb(186, 204, 223)
            } else {
                Color32::from_rgb(r, g, b)
            };
            self.draw_dimension(
                painter,
                frame,
                rect,
                dimension,
                Stroke::new(if marked { 2_f32 } else { 1_f32 }, ink),
            );
        }
        let normal = if dark_canvas { theme::WIRE } else { INK.gamma_multiply(0.88) };
        let selected_text = self.selection_ink(accent.unwrap_or(normal));
        for label in &self.text_labels {
            let marked = !selected_leaders.is_empty()
                && label.index().is_some_and(|i| selected_leaders.binary_search(&i).is_ok());
            let ink = if marked { selected_text } else { normal };
            let line = Stroke::new(1.0_f32, ink);
            let anchor = Vec3::from_array(label.anchor);
            let at = Vec3::from_array(label.position);
            draw_path(painter, frame, rect, [anchor, at], false, line);
            if let Some(pixel) = frame.screen(rect, anchor) {
                painter.circle_filled(pixel, 2.5, ink);
            }
            if let Some((origin, edge)) = label.text_origin(frame, rect) {
                painter.text(
                    origin + Vec2::splat(1.0),
                    edge,
                    &label.text,
                    egui::FontId::proportional(14.0),
                    if dark_canvas { DARK_CANVAS } else { Color32::WHITE },
                );
                painter.text(
                    origin,
                    edge,
                    &label.text,
                    egui::FontId::proportional(14.0),
                    ink,
                );
            }
        }
    }

    fn draw_aligned_section(
        &self,
        painter: &egui::Painter,
        frame: Frame,
        rect: Rect,
        symbol: &str,
        line: Stroke,
    ) {
        if symbol.trim().is_empty() {
            return;
        }
        let Some([a,b]) = self.aligned_line(frame, rect) else { return; };
        let (left, right, y) = (a.x, b.x, a.y);
        painter.line_segment([a,b], line);
        let text = if symbol.contains(['-', '–']) {
            symbol.to_owned()
        } else {
            format!("{symbol}–{symbol}")
        };
        painter.text(
            Pos2::new((left + right) * 0.5, y + 10.0),
            egui::Align2::CENTER_TOP,
            text,
            egui::FontId::proportional(16.0),
            line.color,
        );
    }

    fn draw_guides(
        &self,
        painter: &egui::Painter,
        frame: Frame,
        rect: Rect,
        dark_canvas: bool,
        marker: Color32,
        selected: &GuideSelection,
        motion: Option<(MovingGuides<'_>, Mat4, bool)>,
    ) {
        let guide = self.modeling_aids.guides;
        let ink = if dark_canvas && guide == ModelingAids::default().guides {
            Color32::from_rgb(119, 157, 193)
        } else {
            aid_color(guide)
        };
        let stroke = Stroke::new(1.0_f32, ink);
        for guide in &self.guides {
            let stroke = if guide
                .native_index
                .is_some_and(|id| selected.contains_key(&id))
            {
                Stroke::new(2.0_f32, self.selection_ink(marker))
            } else {
                stroke
            };
            if let Some((_, matrix, copy)) =
                motion.filter(|(targets, _, _)| targets.contains(guide))
            {
                let moved = guide.transformed(matrix);
                moved.draw(
                    painter,
                    frame,
                    rect,
                    self.bounds,
                    Stroke::new(1.8_f32, marker),
                );
                if !copy {
                    continue;
                }
            }
            guide.draw(painter, frame, rect, self.bounds, stroke);
        }
    }

    fn draw_outlines<'a>(
        &self,
        painter: &egui::Painter,
        frame: Frame,
        rect: Rect,
        marker: Color32,
        objects: impl Iterator<Item = &'a str>,
        transform: impl Fn(Vec3) -> Vec3,
    ) {
        let color = self.selection_ink(marker.gamma_multiply(0.72));
        let stroke = Stroke::new(1.4_f32, color);
        let mut wire = HashSet::new();
        for object in objects {
            if let Some(loops) = self.face_outlines.get(object) {
                for boundary in loops {
                    draw_path(
                        painter,
                        frame,
                        rect,
                        boundary.iter().copied().map(&transform),
                        true,
                        stroke,
                    );
                }
            } else {
                wire.insert(object);
            }
        }
        if !wire.is_empty() {
            for edge in self.line_segments.iter().filter(|edge| {
                !edge.soft
                    && (edge.object.as_deref().is_some_and(|id| wire.contains(id))
                        || edge.id.as_deref().is_some_and(|id| wire.contains(id)))
            }) {
                draw_path(
                    painter,
                    frame,
                    rect,
                    edge.points.map(Vec3::from_array).map(&transform),
                    false,
                    stroke,
                );
            }
        }
    }

    fn pull_boundaries(&self, hit: ConstructionHit<'_>) -> Option<&PlaneLoops> {
        let id = hit.object?;
        #[cfg(not(target_arch = "wasm32"))]
        if hit.source.face.is_some_and(|t| t.native_face) && !self.editable_sources.contains_key(id) {
            return None;
        }
        self.face_boundaries(id, hit.region)
    }

    fn face_boundaries(&self, object: &str, region: Option<u16>) -> Option<&PlaneLoops> {
        match region {
            Some(0) if !self.partitions.contains_key(object) => self.face_outlines.get(object),
            Some(i) => self.partitions.get(object)?.get(&usize::from(i)),
            None => self.face_outlines.get(object),
        }
    }

    fn draw_extrude_preview(
        &self,
        painter: &egui::Painter,
        frame: Frame,
        rect: Rect,
        (object, region): (&str, Option<u16>),
        start: ConstructionPoint,
        height: f32,
        inks: ModelingInk,
    ) {
        let lift = Vec3::from_array(start.normal) * height;
        let stroke = inks.preview(1.5, None);
        if region.is_some() {
            if let Some(loops) = self.face_boundaries(object, region) {
                for ring in loops {
                    for [a, b] in loop_segments(ring) {
                        draw_preview_path(painter, frame, rect, [a, a + lift, b + lift, b], false, stroke);
                    }
                }
            }
            return;
        }
        for edge in self.line_segments.iter().filter(|edge| {
            !edge.soft
                && (edge.object.as_deref() == Some(object) || edge.id.as_deref() == Some(object))
        }) {
            let [a, b] = edge.points.map(Vec3::from_array);
            draw_preview_path(
                painter,
                frame,
                rect,
                [a, a + lift, b + lift, b],
                false,
                stroke,
            );
        }
    }
}

fn plane_matches(point: Vec3, plane: Option<ConstructionPoint>) -> bool {
    plane.is_none_or(|plane| {
        (point - Vec3::from_array(plane.position))
            .dot(Vec3::from_array(plane.normal))
            .abs()
            <= 0.0001
    })
}

#[derive(Clone, Copy)]
struct CursorProjection {
    frame: Frame,
    rect: Rect,
    pointer: Pos2,
}

impl CursorProjection {
    fn ray(self) -> Ray {
        self.frame.ray(self.rect, self.pointer)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn pixel_span(self, point: Vec3) -> f32 {
        let depth = if self.frame.perspective {
            (self.frame.eye_position - point).dot(self.frame.eye).max(0.)
        } else {
            1.
        };
        2. * self.frame.ray_scale.y * depth / self.rect.height()
    }

    fn nearest_on_segment(self, points: [Vec3; 2]) -> Option<(Vec3, Pos2)> {
        let [(a, p, pa), (b, q, qa)] = self.frame.project_segment(self.rect, points)?;
        let span = q - p;
        let length_sq = span.length_sq();
        if length_sq < 0.00001 {
            return if pa <= qa { Some((a, p)) } else { Some((b, q)) };
        }
        let t_screen = ((self.pointer - p).dot(span) / length_sq).clamp(0.0, 1.0);
        // Interpolate in reciprocal depth so a projected midpoint is on the ray in perspective.
        let t_world = t_screen * pa / ((1.0 - t_screen) * qa + t_screen * pa);
        Some((a.lerp(b, t_world), p.lerp(q, t_screen)))
    }
}

#[derive(Clone, Copy)]
enum EdgePick {
    #[cfg(not(target_arch = "wasm32"))]
    LocalEdge,
    #[cfg(not(target_arch = "wasm32"))]
    Displayed,
    // Model selection keeps endpoint and midpoint inference but excludes
    // reference borders, which can coincide with a real traced edge.
    #[cfg(not(target_arch = "wasm32"))]
    Linked(InferenceOptions),
    Snap(Option<ConstructionPoint>),
    Construction(Option<ConstructionPoint>, InferenceOptions),
    Reference(Option<ConstructionPoint>, InferenceOptions),
    Erase,
    Soften,
    Restore,
    Bevel,
}

struct EdgeHit<'a> {
    edge: &'a Edge,
    point: Vec3,
    pixel: Pos2,
    distance: f32,
    endpoint: bool,
    inference: Inference,
}

struct GuideHit<'a> {
    guide: &'a Guide,
    point: Vec3,
    distance: f32,
    edge: Option<[[f32; 3]; 2]>,
}

impl Guide {
    fn transformed(&self, matrix: Mat4) -> Self {
        let point = |p: [f32; 3]| matrix.transform_point3(Vec3::from(p)).to_array();
        Self {
            position: point(self.position),
            origin: self.origin.map(point),
            direction: self
                .direction
                .map(|d| matrix.transform_vector3(Vec3::from(d)).to_array()),
            ..self.clone()
        }
    }

    fn direction(&self) -> Option<Vec3> {
        let direction = Vec3::from_array(self.direction?).normalize_or_zero();
        (direction != Vec3::ZERO).then_some(direction)
    }

    fn hit(&self, cursor: CursorProjection, bounds: Bounds) -> Option<GuideHit<'_>> {
        let center = Vec3::from_array(self.position);
        let (point, pixel, radius, edge) = match self.kind {
            GuideKind::Point => (
                center,
                cursor.frame.screen(cursor.rect, center)?,
                ENDPOINT_PICK_RADIUS,
                None,
            ),
            GuideKind::Line => {
                let direction = self.direction()?;
                let (point, pixel) = cursor.nearest_on_segment(guide_span(
                    center,
                    direction,
                    cursor.frame,
                    bounds,
                ))?;
                (
                    point,
                    pixel,
                    EDGE_PICK_RADIUS,
                    Some([self.position, (center + direction).to_array()]),
                )
            }
            GuideKind::Circle => {
                let normal = self.direction()?;
                let raw = cursor.ray().plane(center, normal)? - center;
                let radius = self.radius?;
                if raw.length_squared() < 0.0000000001 || !radius.is_finite() || radius <= 0.0 {
                    return None;
                }
                let point = center + raw.normalize() * radius;
                (
                    point,
                    cursor.frame.screen(cursor.rect, point)?,
                    EDGE_PICK_RADIUS,
                    None,
                )
            }
        };
        let distance = cursor.pointer.distance(pixel);
        (distance <= radius).then_some(GuideHit {
            guide: self,
            point,
            distance,
            edge,
        })
    }

    fn draw(
        &self,
        painter: &egui::Painter,
        frame: Frame,
        rect: Rect,
        bounds: Bounds,
        stroke: Stroke,
    ) {
        let center = Vec3::from_array(self.position);
        match self.kind {
            GuideKind::Point => {
                if let Some(pixel) = frame.screen(rect, center) {
                    draw_guide_cross(painter, pixel, stroke);
                }
                if let Some(origin) = self.origin {
                    draw_guide_segment(
                        painter,
                        frame,
                        rect,
                        [Vec3::from_array(origin), center],
                        stroke,
                    );
                }
            }
            GuideKind::Line => {
                if let Some(direction) = self.direction() {
                    draw_guide_segment(
                        painter,
                        frame,
                        rect,
                        guide_span(center, direction, frame, bounds),
                        stroke,
                    );
                }
            }
            GuideKind::Circle => {
                if let (Some(normal), Some(radius)) = (self.direction(), self.radius) {
                    draw_guide_circle(painter, frame, rect, center, normal, radius, stroke);
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "viewport_eraser_tests.rs"]
mod eraser_tests;

const ERASER_INK: Color32 = Color32::from_rgb(229, 51, 38);

#[derive(Deserialize)]
pub struct SitePath {
    pub(crate) points: Vec<[f32; 3]>,
    pub(crate) closed: bool,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) name: String,
    #[serde(skip)]
    pub(crate) eraser_id: Option<String>,
}

fn site_path_hit(paths: &[SitePath], cursor: CursorProjection) -> Option<&str> {
    // Match draw_site_marks exactly. Paths are overlays, with an implicit
    // closing segment only on closed boundaries and no model depth test.
    let mut best = None;
    let mut distance = EDGE_PICK_RADIUS;
    for path in paths {
        let Some(id) = path.eraser_id.as_deref() else { continue };
        let points = &path.points;
        let close = path.closed && points.len() > 2;
        let ends = points.iter().skip(1).chain(points.first().filter(|_| close));
        for (&a, &b) in points.iter().zip(ends) {
            let [Some(a), Some(b)] = [a, b].map(|p| cursor.frame.screen(cursor.rect, p.into()))
                else { continue };
            let line = b - a;
            let t = ((cursor.pointer - a).dot(line) / line.length_sq().max(1e-12)).clamp(0.0, 1.0);
            let d = cursor.pointer.distance(a + t * line);
            if d < distance {
                best = Some(id);
                distance = d;
            }
        }
    }
    best
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum EraseMode {
    #[default]
    Erase,
    Hide,
    Soften,
    Restore,
}

impl EraseMode {
    fn from_input(input: &egui::InputState) -> Self {
        let mods = input.events.iter().find_map(|event| match event {
            egui::Event::PointerButton { button: egui::PointerButton::Primary,
                pressed: true, modifiers, .. } => Some(*modifiers),
            _ => None,
        }).unwrap_or(input.modifiers);
        match (mods.ctrl, mods.shift) {
            (false, false) => Self::Erase,
            (false, true) => Self::Hide,
            (true, false) => Self::Soften,
            (true, true) => Self::Restore,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Erase => "erase",
            Self::Hide => "hide",
            Self::Soften => "soften",
            Self::Restore => "restore",
        }
    }

}

#[derive(Default)]
struct EraseStroke {
    mode: EraseMode,
    hovered_path: Option<String>,
    last: Option<Pos2>,
    ids: BTreeSet<String>,
    curves: BTreeSet<String>,
    #[cfg(not(target_arch="wasm32"))]
    local:BTreeSet<(String,usize)>,
    #[cfg(not(target_arch = "wasm32"))]
    blocked: bool,
}

impl EraseStroke {
    fn update(
        &mut self,
        geometry: &Geometry,
        paths: &[SitePath],
        painter: &egui::Painter,
        frame: Frame,
        rect: Rect,
        pointer: Option<Pos2>,
        down: bool,
        press: Option<Pos2>,
        released: bool,
        clicked: bool,
    ) -> Vec<String> {
        let mode = self.mode;
        // Native documents bind the dimension format even when there are
        // only annotations and no mesh pick sources.
        #[cfg(not(target_arch = "wasm32"))]
        let native_stroke = !geometry.pick_sources.is_empty()
            || (mode == EraseMode::Erase && geometry.dimension_format.is_some());
        let pick = |pointer| {
            let cursor = CursorProjection {
                frame,
                rect,
                pointer,
            };
            geometry
                .eraser_pick(cursor, mode, Some(painter))
                .or_else(|| {
                    if mode != EraseMode::Erase {
                        return None;
                    }
                    site_path_hit(paths, cursor).map(|id| (id, None))
                })
        };
        self.hovered_path = None;
        if let Some(press) = press {
            self.last = Some(press);
        }
        if let Some(pointer) = pointer.or(press) {
            if clicked || (down || released) && self.last.is_some() {
                let start = self.last.unwrap_or(pointer);
                let steps = (start.distance(pointer) / EDGE_PICK_RADIUS)
                    .ceil()
                    .clamp(1.0, 64.0) as usize;
                let first = usize::from(press.is_none());
                for step in first..=steps {
                    let point = start.lerp(pointer, step as f32 / steps as f32);
                    #[cfg(not(target_arch = "wasm32"))]
                    if native_stroke {
                        let cursor = CursorProjection {
                            frame,
                            rect,
                            pointer: point,
                        };
                        if mode == EraseMode::Erase
                            && let Some(label) = geometry.leader_at(cursor, painter)
                        {
                            if label.editable {
                                self.ids.insert(label.id.clone());
                            } else {
                                self.blocked = true;
                            }
                        } else if mode == EraseMode::Erase
                            && let Some(dim) = geometry.dimension_at(cursor, painter)
                        {
                            if dim.editable {
                                self.ids.insert(dim.id.clone());
                            } else {
                                self.blocked = true;
                            }
                        } else if let Some(hit) = geometry.erase_edge(cursor, mode) {
                            match hit {
                                Err(()) => self.blocked = true,
                                Ok(key) if !self.local.contains(&key) => {
                                    let (id, index) = key;
                                    let Some(source) = geometry.pick_sources.get(geometry.editable_sources[&id]) else {
                                        self.blocked = true;
                                        continue;
                                    };
                                    let edge = formo_api::Element {
                                        kind: formo_api::ElementKind::Edge,
                                        index,
                                    };
                                    // Use the same ordered curve as a single selection click.
                                    // Each subsequent sample on this run is already staged.
                                    if let Some(part) = source.selection(edge, 1)
                                        && (mode != EraseMode::Soften
                                            || part.edges.iter().all(|&i| source.visible_edge_softness(i).is_some()))
                                    {
                                        self.local.extend(
                                            part.edges.into_iter().map(|i| (id.clone(), i)),
                                        );
                                    } else {
                                        self.blocked = true;
                                    }
                                }
                                Ok(_) => {}
                            }
                        } else if mode == EraseMode::Erase
                            && let Some(hit) = geometry.guide_at(cursor, None, true)
                            && let Some(id) = &hit.guide.id
                        {
                            self.ids.insert(id.clone());
                        } else if mode == EraseMode::Erase
                            && let Some(id) = site_path_hit(paths, cursor)
                        {
                            self.ids.insert(id.to_owned());
                        }
                        continue;
                    }
                    if let Some((id, curve)) = pick(point) {
                        self.ids.insert(id.to_owned());
                        if let Some(curve) = curve {
                            self.curves.insert(curve.to_owned());
                        }
                    }
                }
                self.last = Some(pointer);
            }
        }
        if released {
            self.last = None;
            self.curves.clear();
            #[cfg(not(target_arch = "wasm32"))]
            if self.blocked {
                self.ids.clear();
            }
            return std::mem::take(&mut self.ids).into_iter().collect();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if native_stroke {
            let hovered = pointer.filter(|_| !down).and_then(|pointer| {
                geometry.erase_edge(
                    CursorProjection {
                        frame,
                        rect,
                        pointer,
                    },
                    mode,
                ).and_then(Result::ok)
            });
            if mode == EraseMode::Erase {
                let over = pointer
                    .filter(|_| !down && hovered.is_none())
                    .and_then(|pointer| {
                        geometry.guide_at(
                            CursorProjection {
                                frame,
                                rect,
                                pointer,
                            },
                            None,
                            true,
                        )
                    })
                    .and_then(|hit| hit.guide.id.as_deref());
                if hovered.is_none()
                    && over.is_none()
                    && !down
                    && let Some(pointer) = pointer
                {
                    self.hovered_path = site_path_hit(
                        paths,
                        CursorProjection {
                            frame,
                            rect,
                            pointer,
                        },
                    )
                    .map(str::to_owned);
                }
                let over_dimension = pointer
                    .filter(|_| !down)
                    .and_then(|pointer| {
                        geometry.dimension_at(
                            CursorProjection {
                                frame,
                                rect,
                                pointer,
                            },
                            painter,
                        )
                    })
                    .filter(|d| d.editable);
                for dim in geometry.dimensions.iter().filter(|d| {
                    self.ids.contains(&d.id) || over_dimension.is_some_and(|hit| hit.id == d.id)
                }) {
                    geometry.draw_dimension(
                        painter,
                        frame,
                        rect,
                        dim,
                        Stroke::new(2_f32, ERASER_INK),
                    );
                }
                if over.is_some() || !self.ids.is_empty() {
                    for guide in &geometry.guides {
                        if guide
                            .id
                            .as_deref()
                            .is_some_and(|id| Some(id) == over || self.ids.contains(id))
                        {
                            guide.draw(
                                painter,
                                frame,
                                rect,
                                geometry.bounds,
                                Stroke::new(2.0_f32, ERASER_INK),
                            );
                        }
                    }
                }
            }
            for (id, index) in self.local.iter().chain(hovered.iter()) {
                if let Some(points) = geometry
                    .editable_sources
                    .get(id)
                    .and_then(|&i| geometry.pick_sources.get(i))
                    .and_then(|source| source.edge(*index))
                {
                    draw_path(
                        painter,
                        frame,
                        rect,
                        points.map(|p| Vec3::from_array(p.map(|v| v as f32))),
                        false,
                        Stroke::new(2.0_f32, ERASER_INK),
                    );
                }
            }
            return Vec::new();
        }
        let hovered = pointer.filter(|_| !down).and_then(pick);
        if !paths.is_empty() && let Some((id, _)) = hovered {
            self.hovered_path = Some(id.to_owned());
        }
        if self.ids.is_empty() && hovered.is_none() {
            return Vec::new();
        }
        let stroke = Stroke::new(2.0_f32, ERASER_INK);
        let lines = if self.mode == EraseMode::Restore {
            &geometry.restore_edges
        } else {
            &geometry.line_segments
        };
        for edge in lines.iter().filter(|edge| !edge.soft) {
            let id = geometry.erase_id(edge);
            let curve = edge.curve.as_deref();
            if id.is_some_and(|id| {
                self.ids.contains(id) || hovered.is_some_and(|(hovered, _)| id == hovered)
            }) || curve.is_some_and(|curve| {
                self.curves.contains(curve)
                    || hovered.is_some_and(|(_, hovered)| hovered == Some(curve))
            }) {
                draw_path(
                    painter,
                    frame,
                    rect,
                    edge.points.map(Vec3::from_array),
                    false,
                    stroke,
                );
            }
        }
        let marked = |id: &str| self.ids.contains(id) || hovered.is_some_and(|(hovered, _)| id == hovered);
        for guide in &geometry.guides {
            if guide.id.as_deref().is_some_and(marked) {
                guide.draw(painter, frame, rect, geometry.bounds, stroke);
            }
        }
        for dim in geometry.dimensions.iter().filter(|dim| marked(&dim.id)) {
            for segment in dim.segments() {
                draw_path(
                    painter,
                    frame,
                    rect,
                    segment.map(Vec3::from_array),
                    false,
                    stroke,
                );
            }
        }
        for label in geometry
            .text_labels
            .iter()
            .filter(|label| marked(&label.id))
        {
            draw_path(
                painter,
                frame,
                rect,
                [label.anchor, label.position].map(Vec3::from_array),
                false,
                stroke,
            );
            if let Some((origin, align)) = label.text_origin(frame, rect) {
                painter.text(
                    origin,
                    align,
                    &label.text,
                    egui::FontId::proportional(14.0),
                    stroke.color,
                );
            }
        }
        Vec::new()
    }
}

fn object_index(ids: &mut HashMap<String, f32>, id: Option<&str>) -> f32 {
    let Some(id) = id else { return 0.0 };
    if let Some(&index) = ids.get(id) {
        return index;
    }
    let index = (ids.len() + 1) as f32;
    ids.insert(id.to_owned(), index);
    index
}

impl Geometry {
    fn drawing_origin(&self) -> Vec3 {
        self.drawing_frame.map_or(Vec3::ZERO, |axes| glam::DVec3::from(axes[0]).as_vec3())
    }

    fn display_frame(&self) -> Option<[[f32; 3]; 4]> {
        self.drawing_frame.map(|frame| frame.map(|p| p.map(|v| v as f32)))
    }
}

fn world_axes(bounds: Bounds, frame: Option<[[f64; 3]; 4]>) -> Vec<Vertex> {
    let [origin, x, y, z] = frame.map(|a| a.map(|p| glam::DVec3::from(p).as_vec3()))
        .unwrap_or([Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z]);
    let span = bounds.radius() * 3.0;
    [
        (x, [0.76, 0.22, 0.18]),
        (y, [0.22, 0.58, 0.23]),
        (z, [0.18, 0.35, 0.78]),
    ]
    .into_iter()
    .flat_map(|(axis, rgb)| {
        [origin, origin + axis * span].map(|point| Vertex {
            point: point.to_array(),
            color_and_shade: [rgb[0], rgb[1], rgb[2], 1.0],
            object: 0.0,
            ..Default::default()
        })
    })
    .collect()
}

fn ground_grid(bounds: Bounds) -> Vec<Vertex> {
    let step = 10_f32.powf((bounds.radius() / 5.0).log10().round());
    let center = (bounds.center() / step).round() * step;
    let size = 26;
    let span = size as f32 * step;
    let mut vertices = Vec::with_capacity((size * 2 + 1) * 4);
    for i in -(size as i32)..=size as i32 {
        let offset = i as f32 * step;
        let weight = if i % 5 == 0 { 0.875 } else { 0.902 };
        for point in [
            [center.x - span, center.y + offset, 0.0],
            [center.x + span, center.y + offset, 0.0],
            [center.x + offset, center.y - span, 0.0],
            [center.x + offset, center.y + span, 0.0],
        ] {
            vertices.push(Vertex {
                point,
                color_and_shade: [weight, weight, weight - 0.008, 1.0],
                object: -1.0,
                ..Default::default()
            });
        }
    }
    vertices
}

// DX12 binds a dynamic uniform by GPU address. WARP can reuse another pane's
// camera when the camera CBV shares a descriptor table with the storage buffers.
const CAMERA_OFFSETS: &[wgpu::DynamicOffset] = if cfg!(windows) { &[0] } else { &[] };

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct Uniform {
    transform: [[f32; 4]; 4],
    selection: [f32; 4],
    grid_fade: [f32; 4],
    eye_and_fog_start: [f32; 4],
    forward_and_fog_end: [f32; 4],
    fog: [f32; 4],
    background: [f32; 4],
    sky: [f32; 4],
    horizon: [f32; 4],
    ground: [f32; 4],
    front: [f32; 4],
    back: [f32; 4],
    edge: [f32; 4],
    flags: [f32; 4],
    light_transform: [[f32; 4]; 4],
    light: [f32; 4],
    edge_view: [f32; 4],
    edge_style: [f32; 4],
    edge_depth: [f32; 4],
    edge_marker: [f32; 4],
    plane_to_clip: [[f32; 4]; 4],
    preview_transform: [[f32; 4]; 4],
    preview_normal: [[f32; 4]; 4],
    preview_state: [u32; 4],
    placement_count: [u32; 4],
    shadow_ground: [f32; 4],
    texture_u: [f32; 4],
    texture_v: [f32; 4],
    texture_position: [f32; 4],
    model_selection: [f32; 3],
    model_selection_enabled: f32,
    workspace_wire: [f32; 4],
}

fn rgb_with([red, green, blue]: [f32; 3], alpha: f32) -> [f32; 4] {
    [red, green, blue, alpha]
}

impl Uniform {
    fn view(frame: Frame, display: DisplayOptions, selected: f32, transparent: bool) -> Self {
        let mut uniform = Self::zeroed();
        let flag = |value: bool| f32::from(u8::from(value));
        uniform.transform = frame.transform.to_cols_array_2d();
        uniform.edge_view[3] = flag(frame.perspective);
        uniform.selection = [selected, flag(display.monochrome), flag(transparent), 0.0];
        uniform.grid_fade = frame.grid_fade;
        uniform.background = CANVAS.to_normalized_gamma_f32();
        uniform.front = [0.94, 0.93, 0.90, 0.0];
        uniform.back = [0.62, 0.70, 0.78, 0.0];
        uniform.eye_and_fog_start = rgb_with(frame.eye_position.to_array(), 0.0);
        uniform.forward_and_fog_end = rgb_with((-frame.eye).to_array(), 1.0);
        if let Some(style) = display.appearance {
            uniform.background = rgb_with(style.background, 1.0);
            uniform.front = rgb_with(style.front_color, 0.0);
            uniform.back = rgb_with(style.back_color, 0.0);
            uniform.edge = rgb_with(style.edge_color, 1.0);
            uniform.sky = rgb_with(style.sky_color, flag(style.sky));
            uniform.horizon = rgb_with(style.horizon_color.unwrap_or(style.background), 1.0);
            uniform.ground = rgb_with(style.ground_color, flag(style.ground));
            uniform.eye_and_fog_start = rgb_with(frame.eye_position.to_array(), style.fog_start);
            uniform.forward_and_fog_end = rgb_with((-frame.eye).to_array(), style.fog_end);
            uniform.fog = rgb_with(style.fog_color, flag(style.fog_enabled));
            let mode = match style.face_mode {
                FaceMode::Textures => 0.0,
                FaceMode::Shaded => 1.0,
                FaceMode::HiddenLine => 2.0,
                FaceMode::Monochrome => 3.0,
                FaceMode::Wireframe => 4.0,
            };
            uniform.flags = [
                mode,
                flag(style.xray),
                f32::from(style.xray_opacity) / 100.0,
                flag(display.alpha_rule() != SurfaceAlpha::Opaque),
            ];
        } else {
            uniform.flags[3] = 1.0;
        }
        uniform
    }

    fn with_edge_view(mut self, width: f32, height: f32, scale: f32) -> Self {
        self.edge_view[..3].copy_from_slice(&[width.max(1.0), height.max(1.0), scale]);
        self
    }
}

struct DrawBuffer {
    buffer: wgpu::Buffer,
    len: u32,
}

impl DrawBuffer {
    fn new<T: Pod>(device: &wgpu::Device, vertices: &[T]) -> Option<Self> {
        if vertices.is_empty() {
            return None;
        }
        #[cfg(all(test, not(target_arch = "wasm32")))]
        viewport_perf::count_geometry(std::mem::size_of_val(vertices));
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("FORMO mesh or lines"),
            contents: bytemuck::cast_slice(vertices),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        });
        Some(Self {
            buffer,
            len: vertices.len() as u32,
        })
    }

    fn update<T: Pod>(
        target: &mut Option<Self>,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        previous: &[T],
        current: &[T],
    ) {
        let size = std::mem::size_of_val(current) as u64;
        let Some(buffer) = target
            .as_mut()
            .filter(|b| size > 0 && (size..=size.saturating_mul(2)).contains(&b.buffer.size()))
        else {
            *target = Self::new(device, current);
            return;
        };
        buffer.len = current.len() as u32;
        // Coalesce adjacent dirty blocks. Trim unchanged records at either end
        // so moving one isolated primitive writes only its own vertices.
        let stride = std::mem::size_of::<T>();
        let old: &[u8] = bytemuck::cast_slice(previous);
        let new: &[u8] = bytemuck::cast_slice(current);
        let mut first = None;
        let write = |mut begin: usize, mut end: usize| {
            while begin < end && old.get(begin..begin + stride) == Some(&new[begin..begin + stride])
            {
                begin += stride;
            }
            while end > begin && old.get(end - stride..end) == Some(&new[end - stride..end]) {
                end -= stride;
            }
            if begin < end {
                #[cfg(all(test, not(target_arch = "wasm32")))]
                viewport_perf::count_geometry(end - begin);
                queue.write_buffer(&buffer.buffer, begin as u64, &new[begin..end]);
            }
        };
        let block = stride * 64;
        for (index, chunk) in new.chunks(block).enumerate() {
            let pos = index * block;
            if old.get(pos..pos + chunk.len()) == Some(chunk) {
                if let Some(begin) = first.take() {
                    write(begin, pos);
                }
            } else {
                first.get_or_insert(pos);
            }
        }
        if let Some(begin) = first {
            write(begin, new.len());
        }
    }

    fn draw(&self, render: &mut wgpu::RenderPass<'_>) {
        self.draw_range(render, 0..self.len, 1);
    }

    fn draw_range(
        &self,
        render: &mut wgpu::RenderPass<'_>,
        range: std::ops::Range<u32>,
        copies: u32,
    ) {
        render.set_vertex_buffer(0, self.buffer.slice(..));
        render.draw(range, 0..copies);
    }
}

#[derive(Default)]
struct FaceBuffers {
    pages: Vec<Option<DrawBuffer>>,
    page_vertices: usize,
    len: u32,
}

#[cfg(test)]
thread_local! {
    static TEST_FACE_PAGE_BYTES: std::cell::Cell<u64> = const { std::cell::Cell::new(u64::MAX) };
    static TEST_USED_FACE_PAGES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static TEST_FACE_DRAW_COUNTS: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

impl FaceBuffers {
    fn set(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        previous: &[Vertex],
        current: &[Vertex],
    ) {
        let limit = device.limits().max_buffer_size;
        #[cfg(test)]
        let limit = TEST_FACE_PAGE_BYTES.with(|max| limit.min(max.get()));
        let per_triangle = 3 * std::mem::size_of::<Vertex>();
        let per_page = (limit / per_triangle as u64).min(u32::MAX as u64 / 3) as usize * 3;
        assert!(per_page >= 3 && current.len() % 3 == 0);
        let previous = if self.page_vertices == per_page {
            previous
        } else {
            self.pages.clear();
            &[]
        };
        self.page_vertices = per_page;
        self.len = u32::try_from(current.len()).expect("flat face vertex count");
        self.pages
            .resize_with(current.len().div_ceil(per_page), || None);
        #[cfg(test)]
        TEST_USED_FACE_PAGES.with(|observed| observed.set(observed.get().max(self.pages.len())));
        for (i, (target, values)) in self
            .pages
            .iter_mut()
            .zip(current.chunks(per_page))
            .enumerate()
        {
            let begin = (i * per_page).min(previous.len());
            let end = (begin + per_page).min(previous.len());
            DrawBuffer::update(target, device, queue, &previous[begin..end], values);
        }
    }

    fn is_empty(&self) -> bool {
        self.len == 0
    }

    // The caller tracks slot 0 only across consecutive draws of this buffer in this pass.
    fn draw_range(
        &self,
        render: &mut wgpu::RenderPass<'_>,
        range: std::ops::Range<u32>,
        instances: std::ops::Range<u32>,
        bound_page: &mut Option<u32>,
    ) {
        if range.is_empty() {
            return;
        }
        #[cfg(test)]
        TEST_FACE_DRAW_COUNTS.with(|counts| {
            let (ranges, bindings) = counts.get();
            counts.set((ranges + 1, bindings));
        });
        debug_assert!(range.end <= self.len && range.start % 3 == 0 && range.end % 3 == 0);
        let per_page = self.page_vertices as u32;
        let first = range.start / per_page;
        let last = (range.end - 1) / per_page;
        let mut draw_page = |index, instances| {
            let page = self.pages[index as usize].as_ref().unwrap();
            let base = index * per_page;
            if *bound_page != Some(index) {
                render.set_vertex_buffer(0, page.buffer.slice(..));
                *bound_page = Some(index);
                #[cfg(test)]
                TEST_FACE_DRAW_COUNTS.with(|counts| {
                    let (ranges, bindings) = counts.get();
                    counts.set((ranges, bindings + 1));
                });
            }
            render.draw(
                range.start.saturating_sub(base)..(range.end - base).min(page.len),
                instances,
            );
        };
        if first == last {
            draw_page(first, instances);
            return;
        }
        // Match the single-buffer primitive order: one complete instance before
        // the next, including when a batch crosses page boundaries.
        for instance in instances {
            for index in first..=last {
                draw_page(index, instance..instance + 1);
            }
        }
    }
}

struct ModelPipelines {
    shader: wgpu::ShaderModule,
    layout: wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
}

impl ModelPipelines {
    fn create(
        &self,
        device: &wgpu::Device,
        vertex: &str,
        topology: wgpu::PrimitiveTopology,
        depth_write_enabled: bool,
        with_vertices: bool,
    ) -> wgpu::RenderPipeline {
        self.create_biased(device, vertex, topology, depth_write_enabled, with_vertices,
            if depth_write_enabled { 1 } else { 0 })
    }

    fn create_biased(
        &self,
        device: &wgpu::Device,
        vertex: &str,
        topology: wgpu::PrimitiveTopology,
        depth_write_enabled: bool,
        with_vertices: bool,
        bias: i32,
    ) -> wgpu::RenderPipeline {
        let vertex_layout = [Vertex::layout(), shared_faces::FaceInstance::layout()];
        let buffers = if !with_vertices {
            &[][..]
        } else if vertex == "vs_face_shared" {
            &vertex_layout[..]
        } else {
            &vertex_layout[..1]
        };
        let fragment = match (vertex, self.format.is_srgb()) {
            ("vs_backdrop_solid", true) => "fs_backdrop_solid_linear",
            ("vs_backdrop_solid", false) => "fs_backdrop_solid_gamma",
            (_, true) => "fs_linear",
            (_, false) => "fs_gamma",
        };
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("FORMO model"),
            layout: Some(&self.layout),
            vertex: wgpu::VertexState {
                module: &self.shader,
                entry_point: Some(vertex),
                compilation_options: Default::default(),
                buffers,
            },
            primitive: wgpu::PrimitiveState {
                topology,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth24Plus,
                depth_write_enabled,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: Default::default(),
                // Match Qt's glPolygonOffset(1, 1) on filled faces. On a
                // grazing plane a constant line-depth nudge is too small.
                bias: if bias != 0 {
                    wgpu::DepthBiasState {
                        constant: bias,
                        slope_scale: 1.0,
                        clamp: 0.0,
                    }
                } else {
                    Default::default()
                },
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &self.shader,
                entry_point: Some(fragment),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: self.format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview: None,
            cache: None,
        })
    }
}

struct Gpu {
    model_pipelines: ModelPipelines,
    uniform: wgpu::Buffer,
    last_camera: Option<Uniform>,
    bind_layout: wgpu::BindGroupLayout,
    member_records: gpu_records::Records,
    line_records: gpu_records::Records,
    empty_records: gpu_records::Records,
    members: preview::PreviewMembers,
    copies: u32,
    bind: wgpu::BindGroup,
    face_pipeline: Option<wgpu::RenderPipeline>,
    image_pipeline: Option<wgpu::RenderPipeline>,
    transparent_pipeline: Option<wgpu::RenderPipeline>,
    shared_face_pipeline: Option<wgpu::RenderPipeline>,
    line_pipeline: wgpu::RenderPipeline,
    backdrop_pipeline: wgpu::RenderPipeline,
    gradient_backdrop_pipeline: Option<wgpu::RenderPipeline>,
    ground_shadow_pipeline: Option<wgpu::RenderPipeline>,
    uploaded: Option<Arc<Geometry>>,
    draw_base: Option<Arc<Geometry>>,
    placements: placements::Placements,
    surface_alpha: SurfaceAlpha,
    shadows: shadow::Shadows,
    shadow_active: bool,
    opaque_background: bool,
    gradient_background: bool,
    surfaces: SurfaceDraws,
    watermarks: WatermarkDraws,
    edges: edges::ModelEdges,
    contours: Option<contours::VisibleContours>,
    technical_lines: Option<DrawBuffer>,
    word_ranges: Vec<std::ops::Range<u32>>,
    grid: Option<DrawBuffer>,
    axes: Option<DrawBuffer>,
}

impl Gpu {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat, allow_equal_strokes: bool) -> Self {
        let empty_records = gpu_records::Records::new(
            device,
            "FORMO empty viewport data",
            std::mem::size_of::<placements::Pose>(),
        );
        let screen_interpolation = if matches!(empty_records, gpu_records::Records::Texture { .. }) {
            ""
        } else {
            "@interpolate(linear)"
        };
        let edge_shader = include_str!("viewport_edges.wgsl")
            .replace("/* stroke screen interpolation */", screen_interpolation);
        let shader_source = [
            include_str!("viewport.wgsl"),
            &edge_shader,
            empty_records.shader(),
            include_str!("viewport_contour_mask.wgsl"),
        ]
        .join("\n");
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("FORMO model"),
            source: wgpu::ShaderSource::Wgsl(shader_source.into()),
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("FORMO camera"),
            size: std::mem::size_of::<Uniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("FORMO camera"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: !CAMERA_OFFSETS.is_empty(),
                        min_binding_size: None,
                    },
                    count: None,
                },
                empty_records.layout(1),
                empty_records.layout(2),
                wgpu::BindGroupLayoutEntry {
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ..empty_records.layout(3)
                },
            ],
        });
        let placements = placements::Placements::new(&empty_records);
        let bind = preview::bind_camera(
            device,
            &bind_layout,
            &uniform,
            &empty_records,
            &placements.records,
            &empty_records,
        );
        let surfaces = SurfaceDraws::new(device);
        let shadows = shadow::Shadows::new(device, &bind_layout, &shader);
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("FORMO model"),
            bind_group_layouts: &[&bind_layout, &surfaces.layout, &shadows.layout],
            push_constant_ranges: &[],
        });
        let edges =
            edges::ModelEdges::new(device, format, &bind_layout, &shader, allow_equal_strokes);
        let model_pipelines = ModelPipelines {
            shader,
            layout,
            format,
        };
        // Web warms this pipeline while the first document request is in flight.
        let face_pipeline = cfg!(target_arch = "wasm32").then(|| {
            model_pipelines.create(
                device,
                "vs_face",
                wgpu::PrimitiveTopology::TriangleList,
                true,
                true,
            )
        });
        let line_pipeline = model_pipelines.create(
            device,
            "vs_line",
            wgpu::PrimitiveTopology::LineList,
            false,
            true,
        );
        let backdrop_pipeline = model_pipelines.create(
            device,
            "vs_backdrop_solid",
            wgpu::PrimitiveTopology::TriangleList,
            false,
            false,
        );
        Self {
            model_pipelines,
            uniform,
            last_camera: None,
            bind_layout,
            member_records: empty_records.clone(),
            line_records: empty_records.clone(),
            empty_records,
            members: Default::default(),
            copies: 1,
            bind,
            face_pipeline,
            image_pipeline: None,
            transparent_pipeline: None,
            shared_face_pipeline: None,
            line_pipeline,
            backdrop_pipeline,
            gradient_backdrop_pipeline: None,
            ground_shadow_pipeline: None,
            uploaded: None,
            draw_base: None,
            placements,
            surface_alpha: SurfaceAlpha::Material,
            shadows,
            shadow_active: false,
            opaque_background: true,
            gradient_background: false,
            surfaces,
            watermarks: WatermarkDraws::new(format),
            edges,
            contours: None,
            technical_lines: None,
            word_ranges: Vec::new(),
            grid: None,
            axes: None,
        }
    }

    fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        geometry: &Arc<Geometry>,
        uniform: &Uniform,
        display: DisplayOptions,
        preview: Option<&TransformPreview>,
    ) {
        self.prepare_model(device, queue, geometry, uniform, display, preview, None, None);
    }

    fn prepare_model(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        geometry: &Arc<Geometry>,
        uniform: &Uniform,
        display: DisplayOptions,
        preview: Option<&TransformPreview>,
        cache: Option<&mut shared_faces::DeviceFaces>,
        part: Option<&Arc<PartSelection>>,
    ) {
        #[cfg(all(test, not(target_arch = "wasm32")))]
        let bench_start = std::time::Instant::now();
        let changed = self
            .uploaded
            .as_ref()
            .is_none_or(|value| !Arc::ptr_eq(value, geometry));
        let replace_mesh = changed
            && self
                .draw_base
                .as_ref()
                .is_none_or(|base| !Arc::ptr_eq(&base.draw_epoch, &geometry.draw_epoch));
        let base = if replace_mesh {
            geometry
        } else {
            self.draw_base.as_ref().unwrap()
        };
        #[cfg(not(target_arch = "wasm32"))]
        line_words::visible_ranges(base, uniform, display, &mut self.word_ranges);
        let rebound = changed
            && self
                .placements
                .update(device, queue, base, geometry, &self.empty_records);
        let lines_changed = changed
            && self
                .uploaded
                .as_ref()
                .is_none_or(|old| old.line_patterns != geometry.line_patterns);
        if lines_changed {
            let bytes = bytemuck::cast_slice(&geometry.line_patterns);
            if bytes.is_empty() {
                self.line_records = self.empty_records.clone();
            } else {
                if self.line_records == self.empty_records || self.line_records.size() < bytes.len() {
                    self.line_records = gpu_records::Records::new(device, "FORMO line types", bytes.len());
                }
                self.line_records.write(queue, 0, bytes);
            }
        }
        if rebound || lines_changed {
            self.bind = preview::bind_camera(
                device,
                &self.bind_layout,
                &self.uniform,
                &self.member_records,
                &self.placements.records,
                &self.line_records,
            );
        }
        let alpha = display.alpha_rule();
        if replace_mesh || self.surface_alpha != alpha {
            let shared = cache
                .filter(|_| alpha != SurfaceAlpha::Xray)
                .and_then(|cache| cache.acquire(device, base));
            self.surfaces.upload(
                device,
                queue,
                base,
                self.draw_base.as_deref(),
                alpha,
                shared,
            );
            self.surface_alpha = alpha;
        }
        if replace_mesh {
            if geometry.watermarks.marks.is_empty() {
                self.watermarks.clear();
            }
            let previous = self.draw_base.as_deref();
            self.edges.upload(
                device,
                queue,
                previous.map_or(&[], |g| &g.edges),
                &geometry.edges,
            );
            DrawBuffer::update(
                &mut self.technical_lines,
                device,
                queue,
                previous.map_or(&[], |g| &g.technical_lines),
                &geometry.technical_lines,
            );
            self.draw_base = Some(Arc::clone(geometry));
        }
        if changed {
            self.edges.invalidate_markers();
            let previous = self.uploaded.as_deref();
            DrawBuffer::update(
                &mut self.grid,
                device,
                queue,
                previous.map_or(&[], |g| &g.grid),
                &geometry.grid,
            );
            DrawBuffer::update(
                &mut self.axes,
                device,
                queue,
                previous.map_or(&[], |g| &g.axes),
                &geometry.axes,
            );
            self.uploaded = Some(Arc::clone(geometry));
        }
        let mut camera = *uniform;
        camera.placement_count[0] = self.placements.count();
        self.copies = 1;
        if changed {
            self.members.invalidate();
            if self.member_records != self.empty_records {
                self.member_records = self.empty_records.clone();
                self.bind = preview::bind_camera(
                    device,
                    &self.bind_layout,
                    &self.uniform,
                    &self.member_records,
                    &self.placements.records,
                    &self.line_records,
                );
            }
        }
        let upload = if let Some(preview) = preview {
            self.members.prepare(geometry, &preview.ids, preview.copy)
        } else if let Some(part) = part {
            let upload = self.members.select_parts(geometry, part);
            // Y is zero for ordinary whole-object highlighting. Otherwise
            // it is the offset to the stroke mask in the shared records.
            camera.placement_count[1] = self.members.edge_start;
            camera.placement_count[2] = u32::from(!part.others.is_empty());
            upload
        } else {
            false
        };
        if upload {
            let bytes = self.members.bytes();
            if self.member_records == self.empty_records || self.member_records.size() < bytes.len() {
                self.member_records =
                    gpu_records::Records::new(device, "FORMO preview membership", bytes.len());
                self.bind = preview::bind_camera(
                    device,
                    &self.bind_layout,
                    &self.uniform,
                    &self.member_records,
                    &self.placements.records,
                    &self.line_records,
                );
            }
            self.member_records.write(queue, 0, bytes);
        }
        if let Some(preview) = preview {
            camera.preview_transform = preview.matrix.to_cols_array_2d();
            let determinant = preview.matrix.determinant();
            camera.preview_normal = if determinant.abs() > 1e-12 {
                preview.matrix.inverse().transpose()
            } else {
                Mat4::IDENTITY
            }
            .to_cols_array_2d();
            camera.preview_normal[3][3] = determinant.signum();
            self.copies += u32::from(preview.copy);
            camera.preview_state = [
                self.members.single_group,
                self.members.object_count,
                self.members.point_count,
                self.copies,
            ];
        }
        self.surfaces.order_translucent(
            device,
            queue,
            uniform.transform,
            preview,
            &self.members,
            &self.placements,
        );
        if display.draws_filled_faces() {
            if self.surfaces.has_shared_faces() {
                self.shared_face_pipeline.get_or_insert_with(|| {
                    self.model_pipelines.create(
                        device,
                        "vs_face_shared",
                        wgpu::PrimitiveTopology::TriangleList,
                        true,
                        true,
                    )
                });
            } else if self.surfaces.has_opaque_batches() {
                self.face_pipeline.get_or_insert_with(|| {
                    self.model_pipelines.create(
                        device,
                        "vs_face",
                        wgpu::PrimitiveTopology::TriangleList,
                        true,
                        true,
                    )
                });
            }
        }
        if self.surfaces.has_images() {
            // Place the underlay just behind a coplanar opaque face, including
            // its polygon offset. Keep nearer photos visible and never write depth.
            self.image_pipeline.get_or_insert_with(|| {
                self.model_pipelines.create_biased(
                    device, "vs_face", wgpu::PrimitiveTopology::TriangleList, false, true, 3,
                )
            });
        }
        if display.draws_filled_faces() && self.surfaces.has_translucent_batches() {
            self.transparent_pipeline.get_or_insert_with(|| {
                self.model_pipelines.create(
                    device,
                    "vs_face",
                    wgpu::PrimitiveTopology::TriangleList,
                    false,
                    true,
                )
            });
        }
        self.edges
            .prepare(device, queue, geometry, display, &mut camera);
        self.shadow_active = false;
        self.opaque_background = camera.selection[2] < 0.5;
        self.gradient_background = camera.sky[3] >= 0.5 || camera.ground[3] >= 0.5;
        if self.opaque_background && self.gradient_background {
            self.gradient_backdrop_pipeline.get_or_insert_with(|| {
                self.model_pipelines.create(
                    device,
                    "vs_backdrop",
                    wgpu::PrimitiveTopology::TriangleList,
                    false,
                    false,
                )
            });
        }
        if let Some(style) = display.appearance
            && let Some(direction) = style.shadow_vector
        {
            camera.light = [1.0, style.shadow_darkness, 0.0, 0.0];
            self.shadow_active = self
                .shadows
                .prepare(
                    device,
                    queue,
                    geometry,
                    self.draw_base.as_ref().unwrap(),
                    direction,
                    preview,
                    &mut camera,
                    &self.uniform,
                    &self.bind,
                )
                .is_some();
            if self.shadow_active {
                self.ground_shadow_pipeline.get_or_insert_with(|| {
                    self.model_pipelines.create(
                        device,
                        "vs_shadow_ground",
                        wgpu::PrimitiveTopology::TriangleList,
                        false,
                        false,
                    )
                });
            } else {
                camera.light = [0.0; 4];
            }
        } else if changed {
            self.shadows.clear_geometry();
        }
        if self.last_camera.as_ref().map(bytemuck::bytes_of) != Some(bytemuck::bytes_of(&camera)) {
            #[cfg(all(test, not(target_arch = "wasm32")))]
            viewport_perf::UNIFORM_BYTES.fetch_add(
                std::mem::size_of::<Uniform>() as u64,
                std::sync::atomic::Ordering::Relaxed,
            );
            queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&camera));
            self.last_camera = Some(camera);
        }
        #[cfg(all(test, not(target_arch = "wasm32")))]
        viewport_perf::PREPARE_NS.fetch_add(
            bench_start.elapsed().as_nanos() as u64,
            std::sync::atomic::Ordering::Relaxed,
        );
    }

    fn bind_scene(&self, render: &mut wgpu::RenderPass<'_>) {
        render.set_bind_group(0, &self.bind, CAMERA_OFFSETS);
        self.surfaces.clear_texture(render);
        render.set_bind_group(2, &self.shadows.surface, &[]);
    }

    fn paint_backdrop(&self, render: &mut wgpu::RenderPass<'_>) {
        if self.opaque_background {
            let pipeline = if self.gradient_background {
                self.gradient_backdrop_pipeline
                    .as_ref()
                    .expect("prepared gradient backdrop")
            } else {
                &self.backdrop_pipeline
            };
            render.set_pipeline(pipeline);
            self.bind_scene(render);
            render.draw(0..3, 0..1);
        }
    }

    fn paint_model(&self, render: &mut wgpu::RenderPass<'_>, display: DisplayOptions) {
        if let Some(grid) = self.grid.as_ref().filter(|_| display.grid) {
            render.set_pipeline(&self.line_pipeline);
            self.bind_scene(render);
            grid.draw(render);
        }
        if let Some(axes) = self.axes.as_ref().filter(|_| display.axes) {
            render.set_pipeline(&self.line_pipeline);
            self.bind_scene(render);
            axes.draw(render);
        }
        if self.shadow_active {
            render.set_pipeline(
                self.ground_shadow_pipeline
                    .as_ref()
                    .expect("prepared ground shadow pipeline"),
            );
            self.bind_scene(render);
            render.draw(0..6, 0..1);
        }
        if display.draws_filled_faces() {
            if self.surfaces.has_opaque_batches() {
                let pipeline = if self.surfaces.has_shared_faces() {
                    &self.shared_face_pipeline
                } else {
                    &self.face_pipeline
                };
                render.set_pipeline(pipeline.as_ref().expect("prepared opaque face pipeline"));
                self.bind_scene(render);
                self.surfaces.draw_opaque(render, self.copies);
            }
        }
        // Reference images use the depth-tested, non-depth-writing pipeline
        // even in wireframe. They are never members of a transform preview.
        if self.surfaces.has_images() {
            render.set_pipeline(self.image_pipeline.as_ref().expect("prepared image pipeline"));
            self.bind_scene(render);
            self.surfaces.draw_images(render);
        }
        if display.draws_filled_faces() && self.surfaces.has_translucent_batches() {
            render.set_pipeline(
                self.transparent_pipeline
                    .as_ref()
                    .expect("prepared translucent face pipeline"),
            );
            self.bind_scene(render);
            self.surfaces.draw_translucent(render, self.copies);
        }
        self.edges.draw(render, &self.bind, self.copies);
        if let Some(lines) = &self.technical_lines {
            render.set_pipeline(&self.line_pipeline);
            self.bind_scene(render);
            let count = lines.len - self.draw_base.as_ref().map_or(0, |g| g.word_vertices);
            if count > 0 {
                lines.draw_range(render, 0..count, self.copies);
            }
            for span in &self.word_ranges {
                lines.draw_range(render, span.clone(), self.copies);
            }
        }
    }
}

fn paint_scene(
    slot: usize,
    #[cfg(any(debug_assertions, feature = "qa-benchmark"))]
    paint_count: Option<Arc<std::sync::atomic::AtomicUsize>>,
    painter: &egui::Painter,
    canvas: Rect,
    rect: Rect,
    geometry: &Arc<Geometry>,
    watermarks: &Arc<WatermarkSet>,
    uniform: Uniform,
    display: DisplayOptions,
    photo: Option<&PhotoBackdrop>,
    preview: Option<&TransformPreview>,
    part: Option<&Arc<PartSelection>>,
    image_preview: Option<ImagePreview>,
    contour_groups: Vec<u32>,
) {
    let model = painter.with_clip_rect(rect);
    if let Some(photo) = photo.filter(|photo| !photo.front || !photo.show_model) {
        photo.paint(&model, rect);
    }
    if photo.is_some() {
        WatermarkPaint::add_layer(painter, watermarks, canvas, WatermarkLayer::Background);
    }
    if photo.is_none_or(|photo| photo.show_model) {
        model.add(egui_wgpu::Callback::new_paint_callback(
            rect,
            Paint {
                slot,
                #[cfg(any(debug_assertions, feature = "qa-benchmark"))]
                paint_count,
                geometry: Arc::clone(geometry),
                preview: preview.cloned(),
                part: part.cloned(),
                image_preview,
                uniform,
                rect,
                display,
                contour_groups,
                watermarks: (photo.is_none() && !watermarks.marks.is_empty())
                    .then(|| WatermarkPaint::new(watermarks, canvas)),
            },
        ));
    }
    if let Some(photo) = photo.filter(|photo| photo.front && photo.show_model) {
        photo.paint(&model, rect);
    }
    if photo.is_some() {
        WatermarkPaint::add_layer(painter, watermarks, canvas, WatermarkLayer::Foreground);
    }
}

struct Paint {
    slot: usize,
    #[cfg(any(debug_assertions, feature = "qa-benchmark"))]
    paint_count: Option<Arc<std::sync::atomic::AtomicUsize>>,
    geometry: Arc<Geometry>,
    preview: Option<TransformPreview>,
    part: Option<Arc<PartSelection>>,
    image_preview: Option<ImagePreview>,
    uniform: Uniform,
    rect: Rect,
    display: DisplayOptions,
    contour_groups: Vec<u32>,
    watermarks: Option<WatermarkPaint>,
}

struct ViewportGpus {
    format: wgpu::TextureFormat,
    allow_equal_strokes: bool,
    panes: [Option<Gpu>; 4],
    shared_faces: shared_faces::DeviceFaces,
}

impl ViewportGpus {
    fn retain_panes(&mut self, retained: [bool; 4]) {
        for (pane, keep) in self.panes.iter_mut().zip(retained) {
            if !keep {
                *pane = None;
            }
        }
        self.shared_faces.prune();
    }

    fn pane(
        &mut self,
        slot: usize,
        device: &wgpu::Device,
    ) -> (&mut Gpu, &mut shared_faces::DeviceFaces) {
        let format = self.format;
        let allow_equal_strokes = self.allow_equal_strokes;
        let gpu =
            self.panes[slot].get_or_insert_with(|| Gpu::new(device, format, allow_equal_strokes));
        (gpu, &mut self.shared_faces)
    }
}

impl egui_wgpu::CallbackTrait for Paint {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen: &egui_wgpu::ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let views: &mut ViewportGpus = resources.get_mut().expect("FORMO viewport resources");
        let (gpu, shared_faces) = views.pane(self.slot, device);
        let view = egui::PaintCallbackInfo {
            viewport: self.rect,
            clip_rect: self.rect,
            pixels_per_point: screen.pixels_per_point,
            screen_size_px: screen.size_in_pixels,
        }
        .viewport_in_pixels();
        let uniform = self.uniform.with_edge_view(
            view.width_px as f32,
            view.height_px as f32,
            screen.pixels_per_point,
        );
        gpu.prepare_model(
            device,
            queue,
            &self.geometry,
            &uniform,
            self.display,
            self.preview.as_ref(),
            Some(shared_faces),
            self.part.as_ref(),
        );
        gpu.surfaces.preview_images(device, queue, &self.geometry, self.image_preview.clone());
        if !self.contour_groups.is_empty() {
            let mut contours = gpu
                .contours
                .take()
                .unwrap_or_else(|| contours::VisibleContours::new(device, gpu));
            contours.prepare(
                device,
                queue,
                encoder,
                gpu,
                [view.width_px as u32, view.height_px as u32],
                &self.contour_groups,
            );
            gpu.contours = Some(contours);
        }
        if let Some(watermarks) = &self.watermarks {
            watermarks.prepare(device, queue, &mut gpu.watermarks);
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render: &mut wgpu::RenderPass<'static>,
        resources: &egui_wgpu::CallbackResources,
    ) {
        #[cfg(any(debug_assertions, feature = "qa-benchmark"))]
        if let Some(count) = &self.paint_count {
            count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        let views: &ViewportGpus = resources.get().expect("FORMO viewport resources");
        let gpu = views.panes[self.slot].as_ref().expect("prepared viewport");
        let frame = self
            .watermarks
            .as_ref()
            .and_then(|paint| paint.frame(&gpu.watermarks));
        gpu.paint_backdrop(render);
        gpu.watermarks
            .draw(render, frame, WatermarkLayer::Background);
        gpu.paint_model(render, self.display);
        if !self.contour_groups.is_empty()
            && let Some(contours) = &gpu.contours
        {
            contours.paint(render);
        }
        gpu.watermarks
            .draw(render, frame, WatermarkLayer::Foreground);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projects_the_saved_camera_target_to_the_middle_of_the_canvas() {
        let scene: RenderScene = serde_json::from_str(
            r#"{"triangles":[],"edges":[],"camera_home":{"target":[5,2,1.85],
            "distance":16,"yaw":-1.04,"pitch":0.2,"fov_deg":37,"perspective":true}}"#,
        )
        .unwrap();
        let mut camera = Camera::default();
        camera.apply_home(scene.camera_home.as_ref().unwrap());
        let canvas = Rect::from_min_size(Pos2::new(130.0, 90.0), Vec2::new(800.0, 500.0));
        assert_eq!(
            camera.distance(canvas.aspect_ratio(), Bounds::default()),
            16.0
        );
        let frame = camera.frame(canvas, Bounds::default());
        let pixel = frame.screen(canvas, camera.target).unwrap();
        assert!(pixel.distance(canvas.center()) < 0.001);
    }

    #[test]
    fn picking_round_trips_submillimetre_points_with_a_close_near_plane() {
        let rect = Rect::from_min_size(Pos2::new(138.0, 173.0), Vec2::new(958.0, 659.0));
        for (orthographic, two_point) in [(false, false), (false, true), (true, false)] {
            let camera = Camera {
                target: Vec3::new(5.0, 2.0, 1.85),
                home_distance: Some(16.0),
                orthographic,
                roll: 0.17,
                lens: CameraLens {
                    shift_x: 0.08,
                    shift_y: -0.05,
                    clip_near: Some(0.01),
                    clip_far: Some(80.0),
                    two_point,
                    ..Default::default()
                },
                ..Default::default()
            };
            let frame = camera.frame(rect, Bounds::default());
            for point in [Vec3::new(1.083, 0.0, 1.93), Vec3::new(7.35, 0.0, 2.37)] {
                let pixel = frame.screen(rect, point).unwrap();
                let ray = frame.ray(rect, pixel);
                let hit = ray.plane(point, Vec3::Y).unwrap();
                assert!(hit.distance(point) < 0.00001, "{hit:?} vs {point:?}");
                let depth = |p: Vec3| (frame.eye_position - p).dot(frame.eye);
                assert!((depth(ray.origin) - 0.01).abs() < 0.00001);
                assert!((depth(ray.origin + ray.direction * ray.limit) - 80.0).abs() < 0.0001);
            }
        }
    }

    #[test]
    fn saving_a_perspective_view_preserves_the_rendered_eye_distance() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(955.0, 676.0));
        let mut view = Viewport::empty_in(0, rect);
        for i in 1..128 {
            let distance = 6.68 + i as f32 * 0.0001;
            view.camera.home_distance = Some(distance);
            let pose = view.camera_pose();
            assert_eq!(pose.distance, distance);
            view.apply_pose(&pose);
            assert_eq!(view.camera.home_distance, Some(distance));
        }
    }

    #[test]
    fn isometric_snaps_to_the_nearest_corner_and_preserves_detail_zoom() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0));
        let mut viewport = Viewport::empty_in(0, rect);
        for (yaw, pitch, expected_yaw, expected_pitch) in [
            (0.0_f32, 20.0_f32, -45.0, 30.0),
            (10.0, -9.0, 45.0, 30.0),
            (100.0, 20.0, 135.0, 30.0),
            (200.0, -12.0, 225.0, -30.0),
        ] {
            viewport.camera.yaw = yaw.to_radians();
            viewport.camera.pitch = pitch.to_radians();
            viewport.camera.target = Vec3::new(4.0, 1.0, 0.0);
            viewport.camera.home_distance = Some(1.2);
            viewport.set_isometric();
            let pose = viewport.camera_pose();
            assert!((pose.yaw.to_degrees() - expected_yaw).abs() < 0.001);
            assert!((pose.pitch.to_degrees() - expected_pitch).abs() < 0.001);
            assert_eq!(pose.target, [4.0, 1.0, 0.0]);
            assert!((pose.distance - 1.2).abs() < 0.001);
            assert!(pose.perspective);
        }
        viewport.set_view(View::Standard(CubeFace::Top));
        viewport.set_isometric();
        assert!(!viewport.perspective());
        assert!(viewport.standard_view().is_none());
        viewport.camera.target = Vec3::new(0.0, -60.0, 1.6);
        viewport.set_isometric();
        assert_eq!(viewport.camera.target, viewport.geometry.bounds.center());
    }

    #[test]
    fn ground_point_round_trips_through_perspective_and_plan() {
        let canvas = Rect::from_min_size(Pos2::new(130.0, 90.0), Vec2::new(800.0, 500.0));
        let ground = Vec3::new(1.0, -2.0, 0.0);
        for standard in [None, Some(CubeFace::Top)] {
            let mut camera = Camera::default();
            if let Some(side) = standard {
                camera.look_at(side);
            }
            let frame = camera.frame(canvas, Bounds::default());
            let pixel = frame.screen(canvas, ground).unwrap();
            assert!(canvas.contains(pixel));
            let picked = Vec3::from_array(frame.ray(canvas, pixel).ground().unwrap());
            assert!((picked - ground).length() < 0.001);
        }
    }

    #[test]
    fn align_face_pole_preserves_azimuth_and_exact_direction_on_recall() {
        for sign in [-1.0, 1.0] {
            for perspective in [false, true] {
                let mut camera = Camera::default();
                let yaw = 0.42_f32;
                camera.apply_home(&HomeCamera {
                    target: [4., 2., 1.],
                    distance: 8.,
                    yaw,
                    pitch: sign * std::f32::consts::FRAC_PI_2,
                    fov_deg: 45.,
                    perspective,
                    roll_deg: 0.,
                    frame_aspect: None,
                    lens: CameraLens::default(),
                });
                let (eye, right, up) = camera.axes();
                assert_eq!(eye, Vec3::Z * sign);
                assert!(right.distance(Vec3::new(-yaw.sin(), yaw.cos(), 0.)) < 1e-6);
                assert!(up.distance(eye.cross(right)) < 1e-6);
                assert_eq!(camera.is_perspective(), perspective);
            }
        }
    }

    #[test]
    fn a_two_point_lens_keeps_verticals_upright_and_shifts_the_target() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0));
        let mut camera = Camera {
            pitch: 0.4,
            home_distance: Some(10.0),
            lens: CameraLens {
                two_point: true,
                ..CameraLens::default()
            },
            ..Camera::default()
        };
        let bounds = Bounds::default();
        let frame = camera.frame(rect, bounds);
        let base = frame.screen(rect, camera.target).unwrap();
        let top = frame.screen(rect, camera.target + Vec3::Z).unwrap();
        assert!(base.distance(rect.center()) < 0.001);
        assert!((top.x - base.x).abs() < 0.001);
        camera.lens.shift_y = 0.25;
        let shifted = camera
            .frame(rect, bounds)
            .screen(rect, camera.target)
            .unwrap();
        assert!((shifted.y - base.y - rect.height() * 0.25).abs() < 0.001);
        camera.lens.clip_far = Some(5.0);
        assert!(
            camera
                .frame(rect, bounds)
                .screen(rect, camera.target)
                .is_none()
        );
    }

    #[test]
    fn pavilion_stone_has_qt_roof_and_plinth_tones_in_either_winding() {
        let face = |b: Vec3, c: Vec3| Triangle {
            points: [Vec3::ZERO.to_array(), b.to_array(), c.to_array()],
            color: [227, 217, 199, 255],
            material_rgba: Some([0.89, 0.85, 0.78, 1.0]),
            ..Default::default()
        };
        let mesh = Geometry::new(RenderScene {
            triangles: vec![
                face(Vec3::X, Vec3::Y),
                face(Vec3::X, Vec3::Z),
                face(Vec3::Z, Vec3::X),
            ],
            ..Default::default()
        });
        for (triangle, bins) in
            mesh.faces
                .chunks_exact(3)
                .zip([[55, 53, 48], [41, 39, 36], [41, 39, 36]])
        {
            let expected = bins.map(|bin| bin as f32 / 64.0);
            assert_eq!(triangle[0].color_and_shade[..3], expected);
        }
        // Two exact half-bins, and a fractional alpha which must survive the bake.
        let (rgba, opacity) = matte_color([0; 4], Some([0.5 / 64.0, 1.5 / 64.0, 1.0, 0.32]), 1.0);
        assert_eq!(rgba, [0.0, 2.0 / 64.0, 1.0, 1.0]);
        assert_eq!(opacity, 0.32);
    }

    #[test]
    fn a_click_picks_the_closest_object_even_if_a_farther_face_arrived_first() {
        let face = |z, object: &str| Triangle {
            points: [[-1.0, -1.0, z], [1.0, -1.0, z], [0.0, 1.0, z]],
            color: [255; 4],
            object: Some(object.to_owned()),
            ..Triangle::default()
        };
        let geometry = Geometry::new(RenderScene {
            triangles: vec![face(0.0, "floor"), face(2.0, "roof")],
            ..RenderScene::default()
        });
        let ray = Ray {
            eye_position: None,
            origin: Vec3::new(0.0, 0.0, 4.0),
            direction: Vec3::NEG_Z,
            limit: f32::INFINITY,
        };
        assert_eq!(geometry.pick(ray).as_deref(), Some("roof"));
        assert_eq!(geometry.surface_at(ray), Some(Vec3::new(0.0, 0.0, 2.0)));
    }

    #[test]
    fn edge_picking_uses_projected_distance_and_ignores_occluded_edges() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0));
        let edge = |z, id: &str| Edge {
            points: [[-1.0, 0.0, z], [1.0, 0.0, z]],
            object: None,
            id: Some(id.to_owned()),
            curve: None,
            ..Edge::default()
        };
        let geometry = Geometry::new(RenderScene {
            triangles: vec![Triangle {
                points: [[-2.0, -2.0, 1.0], [2.0, -2.0, 1.0], [0.0, 2.0, 1.0]],
                color: [255; 4],
                object: Some("occluder".to_owned()),
                ..Triangle::default()
            }],
            edges: vec![edge(0.0, "covered"), edge(1.0, "visible")],
            ..RenderScene::default()
        });
        let mut top = Camera::default();
        top.look_at(CubeFace::Top);
        let frame = top.frame(rect, geometry.bounds);
        let cursor = CursorProjection {
            frame,
            rect,
            pointer: rect.center() + Vec2::new(0.0, 3.0),
        };
        assert_eq!(geometry.erase_target(cursor), Some(("visible", None)));
        let endpoint = frame.screen(rect, Vec3::new(1.0, 0.0, 1.0)).unwrap();
        let cursor = CursorProjection {
            pointer: endpoint + Vec2::new(3.0, 1.0),
            ..cursor
        };
        let snap = geometry.edge_at(cursor, EdgePick::Snap(None)).unwrap();
        assert!(snap.endpoint);
        assert_eq!(snap.point, Vec3::new(1.0, 0.0, 1.0));

        let frame = Camera::default().frame(rect, Bounds::default());
        let points = [Vec3::new(-2.0, -1.0, 0.0), Vec3::new(3.0, 3.0, 0.0)];
        let [a, b] = points.map(|p| frame.screen(rect, p).unwrap());
        let cursor = CursorProjection {
            frame,
            rect,
            pointer: a.lerp(b, 0.5),
        };
        let (at, pixel) = cursor.nearest_on_segment(points).unwrap();
        assert!(frame.screen(rect, at).unwrap().distance(pixel) < 0.001);
        assert!(at.distance(points[0].midpoint(points[1])) > 0.01);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn terrain_lift_reads_one_vertical_plane_across_the_perspective_view() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800., 500.));
        let mut camera = Camera::default();
        let geometry = Geometry::new(RenderScene::default());
        let pick = |frame: Frame, point: Vec3| {
            let pointer = frame.screen(rect, point).unwrap();
            geometry.construction(CursorProjection { frame, rect, pointer }, ViewportTool::TerrainLift([0.; 3]))
                .map(|hit| hit.point.position)
        };
        let frame = camera.frame(rect, Bounds::default());
        assert!(frame.perspective);
        for side in [-2., 0., 2.] {
            let hit = pick(frame, frame.right * side + Vec3::Z * 0.75).unwrap();
            assert!((Vec3::from(hit) - Vec3::Z * 0.75).length() < 1e-5, "{hit:?}");
        }
        for face in [CubeFace::Top, CubeFace::Bottom] {
            camera.look_at(face);
            let frame = camera.frame(rect, Bounds::default());
            assert!(pick(frame, Vec3::X).is_none());
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn terrain_height_never_retargets_a_snap_to_the_nearer_contour() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800., 500.));
        let mut camera = Camera::default();
        camera.look_at(CubeFace::Top);
        let frame = camera.frame(rect, Bounds::default());
        let pixel = |x, y| rect.center() + Vec2::new(x, y);
        let point = |x, y| frame.ray(rect, pixel(x, y)).ground().unwrap();
        let edge = |index, a, b| Edge {
            points: [a, b],
            object: Some("contours".into()),
            source_edge: Some(index),
            ..Default::default()
        };
        let geometry = Geometry::new(RenderScene {
            edges: vec![
                edge(0, point(35., 33.), point(105., 33.)),
                edge(1, point(-60., 30.), point(110., 30.)),
            ],
            editable_sources: HashMap::from([("contours".into(), 0)]),
            ..Default::default()
        });
        let cursor = CursorProjection { frame, rect, pointer: pixel(35., 30.) };
        let hit = geometry.construction(cursor, ViewportTool::TerrainHeight).unwrap();
        assert_eq!(hit.source.edge.unwrap().source_edge, Some(0));
        assert_eq!(geometry.erase_edge(cursor, EraseMode::Erase), Some(Ok(("contours".into(), 1))));
        assert_eq!(geometry.terrain_height_edge(cursor, hit), None);
        let cursor = CursorProjection { pointer: pixel(35., 33.), ..cursor };
        let hit = geometry.construction(cursor, ViewportTool::TerrainHeight).unwrap();
        assert_eq!(geometry.terrain_height_edge(cursor, hit), Some(("contours".into(), 0)));
    }

    #[test]
    fn rotated_rectangle_in_plan_can_set_width_with_edge_on_dial() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0));
        let mut camera = Camera::default();
        camera.look_at(CubeFace::Top);
        let frame = camera.frame(rect, Bounds::default());
        let cursor = CursorProjection {
            frame, rect,
            pointer: frame.screen(rect, Vec3::new(0.0, 1.5, 0.0)).unwrap(),
        };
        let start = ConstructionPoint { position: [0.; 3], normal: Vec3::Z.to_array() };
        let geometry = Geometry::default();
        let hit = geometry.construction(cursor, ViewportTool::Sketch {
            mode: SketchMode::RotatedRectangle,
            start: Some(start), second: Some([2., 0., 0.]), segments: 12,
        }).unwrap();
        assert!(Vec3::from(hit.point.position).distance(Vec3::new(2., 1.5, 0.)) < 0.001);
    }

    #[test]
    fn guide_circle_snaps_to_the_center_and_erases_only_on_the_rim() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0));
        let mut camera = Camera::default();
        camera.look_at(CubeFace::Top);
        let frame = camera.frame(rect, Bounds::default());
        let scene: RenderScene = serde_json::from_str(
            r#"{"triangles":[],"edges":[],"guides":[
            {"id":"guide-a","kind":"circle","position":[1,1,0],"direction":[0,0,1],"radius":1}]}"#,
        )
        .unwrap();
        let geometry = Geometry::new(scene);
        let cursor = |p| CursorProjection { frame, rect, pointer: frame.screen(rect, p).unwrap() };
        let center = Vec3::new(1.0, 1.0, 0.0);
        let rim = center + Vec3::new(0.6, 0.8, 0.0);
        let hit = geometry.construction(cursor(center), ViewportTool::Circle(None)).unwrap();
        assert!(matches!(hit.inference, Some(Inference::CircleCenter)));
        assert_eq!(geometry.erase_target(cursor(center)), None);
        let hit = geometry.construction(cursor(rim), ViewportTool::Circle(Some(hit.point))).unwrap();
        assert!(matches!(hit.inference, Some(Inference::GuideLine)));
        assert!(Vec3::from(hit.point.position).distance(rim) < 0.001);
        assert_eq!(geometry.erase_target(cursor(rim)), Some(("guide-a", None)));
    }

    #[test]
    fn construction_honors_work_plane_closure_and_guide_sources() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0));
        let mut camera = Camera::default();
        camera.look_at(CubeFace::Top);
        let frame = camera.frame(rect, Bounds::default());
        let scene: RenderScene = serde_json::from_str(
            r#"{"triangles":[],"edges":[],"guides":[
            {"id":"guide-a","kind":"line","position":[0,2,0],"direction":[1,0,0]},
            {"kind":"point","position":[3,3,0]}]}"#,
        )
        .unwrap();
        let geometry = Geometry::new(scene);
        let target = Vec3::new(2.0, 2.0, 0.0);
        let cursor = CursorProjection {
            frame,
            rect,
            pointer: frame.screen(rect, target).unwrap(),
        };
        let hit = geometry
            .construction(
                cursor,
                ViewportTool::Tape {
                    start: None,
                    end: None,
                },
            )
            .unwrap();
        assert_eq!(hit.edge, Some([[0.0, 2.0, 0.0], [1.0, 2.0, 0.0]]));
        assert_eq!(geometry.erase_target(cursor), Some(("guide-a", None)));

        let start = ConstructionPoint {
            position: [0.0, 0.0, 2.0],
            normal: [0.0, 0.0, 1.0],
        };
        let close = [2.0, 2.0, 2.0];
        let hit = geometry
            .construction(
                cursor,
                ViewportTool::Line {
                    outline: &[],
                    divide: None,
                    start: Some(start),
                    close: Some(close),
                },
            )
            .unwrap();
        assert!(matches!(hit.inference, Some(Inference::Close)));
        assert_eq!(hit.point.position, close);
        let hit = geometry
            .construction(cursor, ViewportTool::Circle(Some(start)))
            .unwrap();
        assert!((Vec3::from_array(hit.point.position) - Vec3::from_array(close)).length() < 0.001);

        let vertical = ConstructionPoint {
            position: [4.0, 0.0, 0.0],
            normal: [1.0, 0.0, 0.0],
        };
        assert_eq!(
            rectangle_corners(vertical.into(), Vec3::new(4.0, 1.0, 2.0)),
            [
                Vec3::new(4.0, 0.0, 0.0),
                Vec3::new(4.0, 1.0, 0.0),
                Vec3::new(4.0, 1.0, 2.0),
                Vec3::new(4.0, 0.0, 2.0),
            ]
        );
    }

    #[test]
    fn three_point_arc_keeps_endpoints_and_bends_through_the_middle() {
        for through in [Vec3::Y, Vec3::NEG_Y] {
            let arc = arc_points(Vec3::X, through, Vec3::NEG_X, 16);
            assert_eq!(arc.len(), 17);
            assert_eq!(arc[0], Vec3::X);
            assert_eq!(arc[16], Vec3::NEG_X);
            assert!(arc[8].distance(through) < 0.001);
        }
        assert_eq!(
            arc_points(Vec3::X, Vec3::ZERO, Vec3::NEG_X, 16),
            vec![Vec3::X, Vec3::NEG_X]
        );
    }

    #[test]
    fn scale_corner_keeps_the_opposite_corner_fixed_and_tracks_its_axis() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0));
        let bounds = Bounds {
            min: Vec3::splat(-1.0),
            max: Vec3::splat(1.0),
        };
        let frame = Camera::default().frame(rect, bounds);
        let handles = edit::grips(bounds, Mat3::IDENTITY);
        assert_eq!(handles.len(), 26);
        for (handle, expected) in [
            (Vec3::new(1.0, -1.0, 1.0), Vec3::splat(1.4)),
            (Vec3::new(1.0, 0.0, 0.0), Vec3::new(1.4, 1.0, 1.0)),
        ] {
            let grip = edit::nearest_handle(
                CursorProjection {
                    frame,
                    rect,
                    pointer: frame.screen(rect, handle).unwrap(),
                },
                &handles,
            )
            .unwrap();
            assert_eq!(grip.handle, handle.to_array());
            let fixed = Vec3::from_array(grip.fixed);
            let point = fixed + (handle - fixed) * 1.4;
            let ray = frame.ray(rect, frame.screen(rect, point).unwrap());
            let factors = edit::scale_factors(grip, ray, false, false).unwrap();
            assert!(Vec3::from_array(factors).distance(expected) < 0.001);
        }
    }

    #[test]
    fn coplanar_editable_pick_matches_render_order_and_respects_cover() {
        for reversed in [false, true] {
            let mut scene = RenderScene::default();
            for (id, half, z) in [("host", 1.2, 0.0), ("inset", 0.8, 0.0), ("cover", 0.25, 0.001)] {
                let corners = [[-half, -half, z], [half, -half, z], [half, half, z], [-half, half, z]];
                for tri in [[0, 1, 2], [0, 2, 3]] {
                    scene.triangles.push(Triangle {
                        points: tri.map(|i| corners[i]),
                        object: Some(id.to_owned()),
                        ..Default::default()
                    });
                }
                if id == "inset" {
                    scene.face_outlines.push(FaceOutline {
                        object: id.to_owned(),
                        loops: vec![corners.to_vec()],
                    });
                } else {
                    scene.groups.push(id.to_owned());
                }
            }
            if reversed {
                scene.triangles.reverse();
            }
            let geometry = Geometry::new(scene);
            let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(953.0, 655.0));
            for orthographic in [false, true] {
                let frame = Camera {
                    pitch: 1.1, yaw: -1.04, home_distance: Some(16.0),
                    orthographic, ..Default::default()
                }.frame(rect, geometry.bounds);
                for (x, expected) in [(0.0, "cover"), (0.55, "inset"), (1.0, "host")] {
                    let center = frame.screen(rect, Vec3::new(x, 0.0, 0.0)).unwrap();
                    for dx in -3..=3 {
                        let cursor = CursorProjection {
                            frame, rect, pointer: center + Vec2::new(dx as f32, 0.0),
                        };
                        assert_eq!(geometry.pick(cursor.ray()).as_deref(), Some(expected));
                        assert_eq!(geometry.offset_reference(cursor).map(|r| r.0),
                            (expected == "inset").then_some(expected));
                    }
                }
            }
        }
    }

    #[test]
    fn offset_keeps_the_front_boundary_without_widening_ordinary_picks() {
        let mut scene = RenderScene::default();
        for (id, right, z) in [("glass", 1.0, -0.1), ("frame", -0.000001, 0.0)] {
            let corners = [[-1., -1., z], [right, -1., z], [right, 1., z], [-1., 1., z]];
            for tri in [[0, 1, 2], [0, 2, 3]] {
                scene.triangles.push(Triangle {
                    points: tri.map(|i| corners[i]),
                    object: Some(id.to_owned()),
                    ..Default::default()
                });
            }
            scene.face_outlines.push(FaceOutline {
                object: id.to_owned(),
                loops: vec![corners.to_vec()],
            });
        }
        let geometry = Geometry::new(scene);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0));
        let mut camera = Camera::default();
        camera.look_at(CubeFace::Top);
        camera.home_distance = Some(8.0);
        for orthographic in [false, true] {
            camera.orthographic = orthographic;
            let frame = camera.frame(rect, geometry.bounds);
            let cursor = |dx| CursorProjection {
                frame,
                rect,
                pointer: rect.center() + Vec2::new(dx, 0.0),
            };
            assert_eq!(geometry.pick(cursor(0.0).ray()).as_deref(), Some("glass"));
            for (dx, expected) in [(-1., "frame"), (0., "frame"), (1., "glass")] {
                let (owner, _) = geometry.offset_reference(cursor(dx)).unwrap();
                assert_eq!(owner, expected);
            }
        }
    }

    #[test]
    fn offset_uses_the_real_outer_boundary_and_signed_inward_distance() {
        let a = [-1.0, -1.0, 0.0];
        let b = [1.0, -1.0, 0.0];
        let c = [1.0, 1.0, 0.0];
        let d = [-1.0, 1.0, 0.0];
        let geometry = Geometry::new(RenderScene {
            triangles: [[a, b, c], [a, c, d]]
                .into_iter()
                .map(|points| Triangle {
                    points,
                    color: [255; 4],
                    object: Some("face".to_owned()),
                    ..Triangle::default()
                })
                .collect(),
            face_outlines: vec![FaceOutline {
                object: "face".to_owned(),
                loops: vec![vec![a, b, c, d]],
            }],
            ..RenderScene::default()
        });
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0));
        let mut camera = Camera::default();
        camera.look_at(CubeFace::Top);
        let frame = camera.frame(rect, geometry.bounds);
        let cursor = CursorProjection {
            frame,
            rect,
            pointer: frame.screen(rect, Vec3::new(-0.92, 0.1, 0.0)).unwrap(),
        };
        let (object, anchor) = geometry.offset_reference(cursor).unwrap();
        assert_eq!(object, "face");
        assert_eq!(anchor.inward, Vec3::X.to_array());
        assert!((Vec3::from_array(anchor.position) - Vec3::new(-1.0, 0.1, 0.0)).length() < 0.001);
        for distance in [0.24, -0.36] {
            let target = Vec3::from_array(anchor.position) + Vec3::X * distance;
            let cursor = CursorProjection {
                pointer: frame.screen(rect, target).unwrap(),
                ..cursor
            };
            let point = geometry
                .construction(
                    cursor,
                    ViewportTool::Offset {
                        reference: Some(anchor),
                    },
                )
                .unwrap()
                .point;
            let measured = (Vec3::from_array(point.position) - Vec3::from_array(anchor.position))
                .dot(Vec3::from_array(anchor.inward));
            assert!((measured - distance).abs() < 0.001);
            let contour = [a, b, c, d].map(Vec3::from_array);
            let preview = convex_offset(&contour, Vec3::Z, distance).unwrap();
            assert!(
                (preview[0] - Vec3::new(-1.0 + distance, -1.0 + distance, 0.0)).length() < 0.001
            );
            assert!(convex_offset(&contour, Vec3::Z, 1.1).is_none());
        }
    }

    #[test]
    fn eraser_sweeps_multiple_edges_and_submits_only_on_release() {
        use egui::{Event, Modifiers, PointerButton};
        let geometry = Arc::new(Geometry::new(RenderScene {
            edges: [(-1.0, "left"), (1.0, "right")]
                .into_iter()
                .map(|(x, id)| Edge {
                    points: [[x, -1.0, 0.0], [x, 1.0, 0.0]],
                    object: None,
                    id: Some(id.to_owned()),
                    curve: None,
                    ..Edge::default()
                })
                .collect(),
            ..RenderScene::default()
        }));
        let mut camera = Camera::default();
        camera.look_at(CubeFace::Top);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0));
        let projector = camera.frame(rect, geometry.bounds);
        let p = projector.screen(rect, Vec3::new(-1.0, 0.0, 0.0)).unwrap();
        let q = projector.screen(rect, Vec3::new(1.0, 0.0, 0.0)).unwrap();
        let mut viewport = Viewport {
            cube_labels: cube_labels::Labels::default(),
            slot: 1,
            locked: false,
            pane_watermarks: None,
            #[cfg(any(debug_assertions, feature = "qa-benchmark"))]
            paint_count: None,
            geometry,
            camera,
            photo: None,
            chinese: false,
            axis_lock: None,
            line_inference: None,
            line_locks: LineLocks::default(),
            line_reference: None,
            #[cfg(not(target_arch = "wasm32"))]
            line_points: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            plugin_input: false,
            #[cfg(not(target_arch = "wasm32"))]
            recording: snapshot::Recorder::default(),
            plane_hint: None,
            rectangle_lock: RectangleLock::Free,
            rotated_baseline: None,
            #[cfg(not(target_arch = "wasm32"))]
            arc_start: None,
            drag_origin: None,
            #[cfg(not(target_arch = "wasm32"))]
            turn_owner: None,
            move_drag_base: None,
            #[cfg(not(target_arch = "wasm32"))]
            reference_motion: None,
            image_preview: None,
            navigation_drag: None,
            cube_press: false,
            last_middle_click: None,
            wheel_focus: None,
            eraser: EraseStroke::default(),
            box_start: None,
            freehand: FreehandStroke::default(),
            selected_dimensions: Vec::new(),
            selected_leaders: Vec::new(),
            scale_drag: None,
            ignore_model_release: false,
            #[cfg(not(target_arch = "wasm32"))]
            line_ctrl_down: false,
            scale_cage_cache: None,
            last_rect: rect,
            display: DisplayOptions::default(),
            selection_outline: SelectionOutline::default(),
            length_format: LengthFormat::default(),
            capture: None,
        };
        let ctx = egui::Context::default();
        let mut frame = |events, owns_pointer| {
            let mut ids = Vec::new();
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(rect),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new())
                        .show(ctx, |ui| {
                            ids = viewport
                                .show_pane(
                                    ui,
                                    &[],
                                    ViewportTool::Erase(&[]),
                                    true,
                                    owns_pointer,
                                    &mut None,
                                    false,
                                )
                                .erase_ids;
                        });
                },
            );
            ids
        };
        let button = |position, pressed| Event::PointerButton {
            pos: position,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        assert!(frame(vec![], false).is_empty());
        assert!(frame(vec![button(p, true)], false).is_empty());
        assert!(frame(vec![Event::PointerMoved(q)], false).is_empty());
        assert_eq!(frame(vec![button(q, false)], false), vec!["left", "right"]);
        assert!(frame(vec![], false).is_empty());
        let outside = Pos2::new(rect.right() + 50.0, q.y);
        assert_eq!(
            frame(
                vec![
                    button(p, true),
                    Event::PointerMoved(outside),
                    button(outside, false)
                ],
                true
            ),
            vec!["left", "right"]
        );
        assert!(frame(vec![], false).is_empty());
    }

    #[test]
    fn scale_handle_click_only_arms_and_a_batched_drag_scales_one_axis() {
        use egui::{Event, Modifiers, PointerButton};

        let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0));
        let geometry = Arc::new(Geometry::new(RenderScene {
            triangles: vec![Triangle {
                points: [[-1.0, -1.0, -0.5], [1.0, -1.0, 0.5], [0.0, 1.0, 0.0]],
                color: [255, 255, 255, 255],
                object: Some("part".into()),
                ..Triangle::default()
            }],
            ..RenderScene::default()
        }));
        let camera = Camera::default();
        let projection = camera.frame(canvas, geometry.bounds);
        let start = projection.screen(canvas, Vec3::X).unwrap();
        let end = projection.screen(canvas, Vec3::X * 1.6).unwrap();
        let mut viewport = Viewport {
            cube_labels: cube_labels::Labels::default(),
            slot: 1,
            locked: false,
            pane_watermarks: None,
            #[cfg(any(debug_assertions, feature = "qa-benchmark"))]
            paint_count: None,
            geometry,
            camera,
            photo: None,
            chinese: false,
            axis_lock: None,
            line_inference: None,
            line_locks: LineLocks::default(),
            line_reference: None,
            #[cfg(not(target_arch = "wasm32"))]
            line_points: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            plugin_input: false,
            #[cfg(not(target_arch = "wasm32"))]
            recording: snapshot::Recorder::default(),
            plane_hint: None,
            rectangle_lock: RectangleLock::Free,
            rotated_baseline: None,
            #[cfg(not(target_arch = "wasm32"))]
            arc_start: None,
            drag_origin: None,
            #[cfg(not(target_arch = "wasm32"))]
            turn_owner: None,
            move_drag_base: None,
            #[cfg(not(target_arch = "wasm32"))]
            reference_motion: None,
            image_preview: None,
            navigation_drag: None,
            cube_press: false,
            last_middle_click: None,
            wheel_focus: None,
            eraser: EraseStroke::default(),
            box_start: None,
            freehand: FreehandStroke::default(),
            selected_dimensions: Vec::new(),
            selected_leaders: Vec::new(),
            scale_drag: None,
            ignore_model_release: false,
            #[cfg(not(target_arch = "wasm32"))]
            line_ctrl_down: false,
            scale_cage_cache: None,
            last_rect: canvas,
            display: DisplayOptions::default(),
            selection_outline: SelectionOutline::default(),
            length_format: LengthFormat::default(),
            capture: None,
        };
        let ctx = egui::Context::default();
        let mut step = |events| {
            let mut scale = None;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(canvas),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new())
                        .show(ctx, |ui| {
                            let response = viewport.show_selection(
                                ui,
                                &["part".into()],
                                ViewportTool::Scale {
                                    grip: None,
                                    about_center: false,
                                    uniform: false,
                                },
                            );
                            scale = Some((
                                response.clicked,
                                response.scale_grip,
                                response.scale_factor,
                            ));
                        });
                },
            );
            scale.unwrap()
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        step(vec![]);
        let (clicked, grip, factors) = step(vec![button(start, true), button(start, false)]);
        assert!(clicked && grip.is_some() && factors.is_none());
        let (clicked, _, factors) = step(vec![
            button(start, true),
            Event::PointerMoved(end),
            button(end, false),
        ]);
        assert!(clicked);
        let [x, y, z] = factors.expect("a batched drag commits scaling");
        assert!((x - 1.3).abs() < 0.02);
        assert_eq!([y, z], [1.0, 1.0]);
    }

    #[test]
    fn zoom_keeps_the_point_under_the_cursor_in_perspective_and_parallel_views() {
        let canvas = Rect::from_min_size(Pos2::new(130.0, 90.0), Vec2::new(800.0, 500.0));
        let bounds = Bounds::default();
        let focus = Vec3::new(1.0, -2.0, 1.5);
        for standard in [None, Some(CubeFace::Top), Some(CubeFace::Right)] {
            let mut camera = Camera::default();
            if let Some(side) = standard {
                camera.look_at(side);
            }
            let before = camera.frame(canvas, bounds).screen(canvas, focus).unwrap();
            for factor in [0.8, 1.15] {
                camera.zoom_about(canvas, bounds, factor, Some(focus));
                let after = camera.frame(canvas, bounds).screen(canvas, focus).unwrap();
                assert!(before.distance(after) < 0.001);
            }
        }
    }

    #[test]
    fn orbit_and_pan_hold_the_model_point_grabbed_by_the_pointer() {
        let canvas = Rect::from_min_size(Pos2::new(130.0, 90.0), Vec2::new(800.0, 500.0));
        let bounds = Bounds::default();
        let pivot = Vec3::new(1.0, -2.0, 1.5);
        let drag = Vec2::new(50.0, 40.0);
        let mut camera = Camera::default();
        let before = camera.frame(canvas, bounds);
        camera.orbit(canvas, bounds, before, drag, pivot);
        let orbited = camera.frame(canvas, bounds);
        let pixel = orbited.screen(canvas, pivot).unwrap();
        assert!(pixel.distance(before.screen(canvas, pivot).unwrap()) < 0.001);
        camera.pan(canvas, bounds, orbited, drag, pivot);
        let panned = camera.frame(canvas, bounds).screen(canvas, pivot).unwrap();
        assert!(panned.distance(pixel + drag) < 0.001);
    }

    #[test]
    fn recenter_keeps_the_projection_scale_at_the_clicked_depth() {
        let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0));
        let bounds = Bounds::default();
        for standard in [None, Some(CubeFace::Top)] {
            let mut camera = Camera::default();
            if let Some(face) = standard {
                camera.look_at(face);
            }
            let point = Vec3::new(1.0, -2.0, 1.5);
            let before = camera.frame(canvas, bounds);
            let marker = point + before.right * 0.5;
            let click = before.screen(canvas, point).unwrap();
            let scale = before.screen(canvas, marker).unwrap().distance(click);
            camera.recenter(before, before.ray(canvas, click), Some(point));
            let after = camera.frame(canvas, bounds);
            assert_eq!(before.eye, after.eye);
            assert!(
                after
                    .screen(canvas, point)
                    .unwrap()
                    .distance(canvas.center())
                    < 0.001
            );
            let recentered_scale = after
                .screen(canvas, marker)
                .unwrap()
                .distance(canvas.center());
            assert!((scale - recentered_scale).abs() < 0.001);

            let old_height = camera.height(canvas, bounds);
            camera.recenter(after, after.ray(canvas, click), None);
            assert_eq!(camera.height(canvas, bounds), old_height);
            assert_ne!(camera.target, point);
        }
    }

    #[test]
    fn cube_projection_follows_camera_and_hits_inside_each_corner() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 640.0));
        let cube = OrientationCube::in_rect(rect).unwrap();
        for orthographic in [true, false] {
            let camera = Camera {
                orthographic,
                ..Camera::default()
            };
            let frame = camera.frame(rect, Bounds::default());
            let mut count = 0;
            for (face, _, points) in cube_faces(frame, cube.center) {
                let near = points[1].distance(points[2]);
                let far = points[0].distance(points[3]);
                if face == CubeFace::Front {
                    if orthographic {
                        assert!((near - far).abs() < 0.001);
                    } else {
                        assert!(near > far + 2.0);
                    }
                }
                let middle = cube_project(frame, cube.center, face.properties().0);
                for corner in points {
                    assert_eq!(cube.hit(frame, corner.lerp(middle, 0.01)), Some(face));
                }
                count += 1;
            }
            assert_eq!(count, 3);
        }
    }

    #[test]
    fn native_section_edge_on_outline_stays_inside_its_projected_extent() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(966., 660.));
        let mut camera = Camera::default();
        camera.look_at(CubeFace::Top);
        let frame = camera.frame(rect, Bounds::default());
        let ctx = egui::Context::default();
        for angle in [45_f32, 30., 75., 13., 14.5, 22.5, 89.9] {
            let (s, c) = angle.to_radians().sin_cos();
            let normal = Vec3::new(c, s, 0.);
            let mut extent = Rect::NOTHING;
            for p in section_corners(Vec3::ZERO, normal, 0.42) {
                extent.extend_with(frame.screen(rect, p).unwrap());
            }
            let out = ctx.run(egui::RawInput::default(), |ctx| {
                section_frame(
                    &ctx.debug_painter(),
                    frame,
                    rect,
                    Vec3::ZERO,
                    normal,
                    0.42,
                    Stroke::new(1.0_f32, MARKER),
                    "",
                );
            });
            let mut count = 0;
            for p in ctx.tessellate(out.shapes, out.pixels_per_point) {
                if let egui::epaint::Primitive::Mesh(m) = p.primitive {
                    for v in m.vertices {
                        assert!(
                            extent.expand(3.).contains(v.pos),
                            "{angle} {:?} {extent:?}",
                            v.pos
                        );
                        count += 1;
                    }
                }
            }
            assert!(count > 0);
        }
    }

    #[test]
    fn cube_labels_read_upright_in_standard_views() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(760.0, 640.0));
        let mut camera = Camera::default();
        for face in CubeFace::ALL {
            camera.look_at(face);
            let frame = camera.frame(rect, Bounds::default());
            let (right, up) = cube_axes(face.properties().0);
            assert!(right.dot(frame.right) > 0.999 && up.dot(frame.up) > 0.999);
        }
    }

    #[test]
    fn orientation_hit_uses_the_faces_visible_in_the_camera() {
        let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0));
        let center = Pos2::new(738.0, 53.0);
        let mut camera = Camera::default();
        let frame = camera.frame(canvas, Bounds::default());
        let mut count = 0;
        for (face, _, points) in cube_faces(frame, center) {
            assert_eq!(
                cube_hit(frame, center, points[0].lerp(points[2], 0.5)),
                Some(face)
            );
            count += 1;
        }
        assert_eq!(count, 3);
        assert_eq!(cube_hit(frame, center, center + Vec2::splat(38.0)), None);
        for face in CubeFace::ALL {
            camera.look_at(face);
            let frame = camera.frame(canvas, Bounds::default());
            assert_eq!(cube_hit(frame, center, center), Some(face));
            assert!(!camera.is_perspective());
        }
    }

    fn navigation_viewport(canvas: Rect) -> Viewport {
        Viewport::empty_in(1, canvas)
    }

    #[test]
    fn overview_tracks_the_canvas_while_saved_and_navigated_views_keep_framing() {
        let canvas = |w, h| Rect::from_min_size(Pos2::new(132.0, 173.0), Vec2::new(w, h));
        let wide = canvas(1146.0, 739.0);
        let mid = canvas(646.0, 539.0);
        let narrow = canvas(628.0, 419.0);
        let panel = canvas(326.0, 419.0);
        let bounds = Bounds {
            min: Vec3::new(-0.35, -1.6, 0.0),
            max: Vec3::new(10.35, 6.4, 3.8),
        };
        let mut view = navigation_viewport(wide);
        Arc::get_mut(&mut view.geometry).unwrap().bounds = bounds;
        let mut saved = view.camera_pose();
        saved.target = [5.0, 2.0, 1.85];
        saved.distance = 16.0;
        saved.fov_deg = 37.0;
        view.apply_pose(&saved);
        view.last_rect = panel;
        assert!(saved.same_framing(&view.camera_pose()));
        for mode in 0..3 {
            view.last_rect = wide;
            match mode {
                0 => view.fit_opening_view(),
                1 => view.fit(),
                _ => {
                    view.set_view(View::Standard(CubeFace::Top));
                    view.fit();
                }
            }
            let initial = view.camera_pose();
            for rect in [mid, narrow, panel, narrow, mid, wide] {
                view.last_rect = rect;
                let frame = view.camera.frame(rect, bounds);
                for point in bounds.corners() {
                    let pixel = frame.screen(rect, point).unwrap();
                    assert!(rect.shrink(10.0).contains(pixel), "{mode} {rect:?} {pixel:?}");
                }
            }
            assert!(initial.same_framing(&view.camera_pose()));
            view.toggle_view_lock();
            view.last_rect = panel;
            assert!(!view.follows_canvas());
            assert!(initial.same_framing(&view.camera_pose()));
            view.toggle_view_lock();
        }
        for action in 0..3 {
            view.last_rect = mid;
            view.apply_pose(&saved);
            view.fit();
            let frame = view.camera.frame(mid, bounds);
            let drag = Vec2::new(40.0, -12.0);
            let pivot = bounds.center();
            match action {
                0 => view.camera.pan(mid, bounds, frame, drag, pivot),
                1 => view.camera.zoom_about(mid, bounds, 0.5, Some(pivot)),
                _ => view.camera.orbit(mid, bounds, frame, drag, pivot),
            }
            let manual = view.camera_pose();
            for rect in [panel, wide, mid] {
                view.last_rect = rect;
                assert!(manual.same_framing(&view.camera_pose()));
            }
        }
    }

    #[test]
    fn drawing_keeps_pixels_in_a_plan_or_perspective_until_the_user_reframes() {
        let canvas = Rect::from_min_size(Pos2::new(132., 173.), Vec2::new(920., 630.));
        let drawing = |width| RenderScene {
            edges: vec![Edge {
                points: [[0., 0., 0.], [width, 0., 0.]],
                object: Some("outline".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let pixels = |v: &Viewport| {
            let frame = v.camera.frame(canvas, v.geometry.bounds);
            [Vec3::ZERO, Vec3::X, Vec3::Y].map(|p| frame.screen(canvas, p).unwrap())
        };
        for projection in [View::Perspective, View::Standard(CubeFace::Top)] {
            let mut view = navigation_viewport(canvas);
            view.set_view(projection);
            let original = pixels(&view);
            for width in [1.25, 5.5, 2.75] {
                view.set_scene_update(drawing(width), None, true);
                for (a, b) in pixels(&view).into_iter().zip(original) {
                    assert!(a.distance(b) < 0.01, "{a:?} changed to {b:?}");
                }
            }
            view.camera.zoom_about(canvas, view.geometry.bounds, 0.7, Some(Vec3::X));
            let zoomed = pixels(&view);
            assert_ne!(zoomed, original);
            view.set_scene_update(drawing(3.), None, true);
            assert_eq!(pixels(&view), zoomed);
            view.fit();
            assert!(view.follows_canvas());
            assert_eq!(view.camera.target, view.geometry.bounds.center());
            assert_ne!(pixels(&view), zoomed);
            let mut fresh = navigation_viewport(canvas);
            fresh.set_scene(drawing(3.));
            assert_eq!(fresh.camera.target, fresh.geometry.bounds.center());
            assert!(fresh.follows_canvas());
        }
    }

    #[test]
    fn export_selection_reframes_the_geometry_independently_of_the_previous_pan() {
        let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0));
        let mut view = navigation_viewport(canvas);
        view.set_scene(RenderScene {
            triangles: vec![Triangle {
                points: [[4.0, 0.0, 1.0], [8.0, 0.0, 1.0], [6.0, 2.0, 1.0]],
                object: Some("roof".into()),
                ..Default::default()
            }],
            ..Default::default()
        });
        let ids = ["roof".into()];
        let original = view.capture_source().frame_selection(&ids).unwrap().pose;
        view.camera.target = Vec3::new(-80.0, 75.0, -10.0);
        let panned = view.capture_source().frame_selection(&ids).unwrap().pose;
        assert_eq!(panned.target, [6.0, 1.0, 1.0]);
        assert!(original.same_framing(&panned));
    }

    #[test]
    fn compact_cube_hits_the_painted_faces_and_preserves_edge_targets() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(326.0, 419.0));
        let cube = OrientationCube::in_rect(rect).unwrap();
        let frame = Camera::default().frame(rect, Bounds::default());
        for (face, _, points) in cube_faces(frame, cube.center) {
            let middle = points[0].lerp(points[2], 0.5);
            for corner in points {
                let painted = cube.center.lerp(middle.lerp(corner, 0.85), cube.scale);
                assert_eq!(cube.hit(frame, painted), Some(face));
                assert!(cube.hit(frame, middle.lerp(corner, 0.95)).is_some());
            }
        }
    }

    #[test]
    fn transform_drag_previews_each_sample_and_emits_one_release() {
        use egui::{Event, Modifiers, PointerButton};

        let ctx = egui::Context::default();
        let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0));
        let ids = vec!["first".into(), "second".into()];
        let mut viewport = navigation_viewport(canvas);
        let original = Arc::clone(&viewport.geometry);
        let mut preview = None;
        let step = |viewport: &mut Viewport,
                    preview: &mut Option<TransformPreview>,
                    tool,
                    events,
                    interactive| {
            let mut answer = None;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(canvas),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new())
                        .show(ctx, |ui| {
                            answer = Some(viewport.show_pane(
                                ui,
                                &ids,
                                tool,
                                interactive,
                                interactive,
                                preview,
                                true,
                            ));
                        });
                },
            );
            answer.unwrap()
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        let start = canvas.center();
        let end = start + Vec2::new(65., 19.);
        step(
            &mut viewport,
            &mut preview,
            ViewportTool::Move(None),
            vec![],
            true,
        );
        let press = step(
            &mut viewport,
            &mut preview,
            ViewportTool::Move(None),
            vec![Event::PointerMoved(start), button(start, true)],
            true,
        );
        assert!(!press.clicked);
        let drag = step(
            &mut viewport,
            &mut preview,
            ViewportTool::Move(None),
            vec![Event::PointerMoved(end)],
            true,
        );
        let anchor = drag.drag_anchor.unwrap().1.display();
        let pose = preview.as_ref().unwrap().clone();
        assert!(!drag.clicked && !drag.transform_released && pose.copy);
        assert_eq!(pose.ids.as_ref(), &ids[..]);
        assert_ne!(pose.matrix, Mat4::IDENTITY);
        assert!(Arc::ptr_eq(&viewport.geometry, &original));
        // A pane without pointer ownership uses the active pane's preview unchanged.
        let mut other = navigation_viewport(canvas);
        step(
            &mut other,
            &mut preview,
            ViewportTool::Select,
            vec![],
            false,
        );
        assert_eq!(preview.as_ref(), Some(&pose));
        let active = ViewportTool::Move(Some(anchor));
        let released = step(
            &mut viewport,
            &mut preview,
            active,
            vec![button(start, false)],
            true,
        );
        assert!(released.clicked && released.transform_released);
        assert!(
            preview
                .as_ref()
                .unwrap()
                .matrix
                .abs_diff_eq(Mat4::IDENTITY, 1e-4)
        );
        let next = step(
            &mut viewport,
            &mut preview,
            ViewportTool::Move(None),
            vec![],
            true,
        );
        assert!(!next.clicked && !next.transform_released);

        let center = ConstructionPoint {
            position: [0.; 3],
            normal: [0., 0., 1.],
        };
        // A first drag tilts the instrument only, even if all pointer events
        // arrive in one frame. The next click still needs a reference arm.
        for tool in [ViewportTool::Rotate {center:None, arm:None},
            ViewportTool::Sketch {mode: SketchMode::Protractor, start:None, second:None, segments:24}] {
            let mut dial = navigation_viewport(canvas);
            let mut preview = None;
            step(&mut dial, &mut preview, tool, vec![], true);
            let initial = step(&mut dial, &mut preview, tool, vec![Event::PointerMoved(start)], true);
            let tilt = step(&mut dial, &mut preview, tool,
                vec![button(start,true),Event::PointerMoved(end),button(end,false)],true);
            assert!(tilt.clicked && !tilt.transform_released && tilt.drag_anchor.is_none());
            assert!(preview.is_none());
            let axis = tilt.point.unwrap();
            assert_eq!(axis.position,initial.point.unwrap().position);
            assert!(Vec3::from(axis.normal).is_normalized());
            assert!(axis.normal[2].abs() < 1e-5);
            step(&mut dial,&mut preview,tool,vec![button(start,true)],true);
            dial.cancel_model_press();
            let cancelled = step(&mut dial,&mut preview,tool,
                vec![Event::PointerMoved(end),button(end,false)],true);
            assert!(!cancelled.clicked);
        }
        let rotate = ViewportTool::Rotate {
            center: Some(center.into()),
            arm: None,
        };
        let arm = start + Vec2::new(40., 0.);
        let final_direction = start + Vec2::new(0., 40.);
        let quick = step(
            &mut viewport,
            &mut preview,
            rotate,
            vec![
                button(arm, true),
                Event::PointerMoved(final_direction),
                button(final_direction, false),
            ],
            true,
        );
        assert!(quick.drag_anchor.is_some() && quick.clicked && quick.transform_released);
        let rotation = preview.as_ref().unwrap();
        // This harness requests copy mode for every transform.
        assert!(rotation.copy && rotation.matrix.is_finite());
        assert_eq!(rotation.ids.as_ref(), &ids[..]);
        assert_ne!(rotation.matrix, Mat4::IDENTITY);

        step(
            &mut viewport,
            &mut preview,
            ViewportTool::Move(None),
            vec![button(start, true)],
            true,
        );
        step(
            &mut viewport,
            &mut preview,
            ViewportTool::Move(None),
            vec![Event::PointerMoved(end)],
            true,
        );
        assert!(viewport.has_model_press());
        viewport.cancel_model_press();
        preview = None;
        let cancelled = step(
            &mut viewport,
            &mut preview,
            ViewportTool::Move(None),
            vec![button(end, false)],
            true,
        );
        assert!(!cancelled.clicked && !cancelled.transform_released && preview.is_none());
        step(
            &mut viewport,
            &mut preview,
            ViewportTool::Move(None),
            vec![button(start, true)],
            true,
        );
        viewport.cancel_model_press();
        let short_release = step(
            &mut viewport,
            &mut preview,
            ViewportTool::Move(None),
            vec![button(start, false)],
            true,
        );
        assert!(!short_release.clicked && preview.is_none());
    }

    #[test]
    fn scale_matrix_supports_mirroring_about_a_rotated_grip() {
        let grip = ScaleGrip {
            fixed: [1., 2., 3.],
            handle: [1., 6., 3.],
            center: [1., 4., 3.],
            axes: [[0., 1., 0.], [-1., 0., 0.], [0., 0., 1.]],
            direction: [1, 0, 0],
            corner: false,
        };
        let m = grip.matrix(false, [-2., 1., 1.]);
        assert_eq!(
            m.transform_point3(grip.fixed.into()),
            Vec3::from(grip.fixed)
        );
        assert_eq!(
            m.transform_point3(grip.handle.into()),
            Vec3::new(1., -6., 3.)
        );
        assert_eq!(
            grip.matrix(true, [-1., 1., 1.])
                .transform_point3(grip.handle.into()),
            Vec3::from(grip.fixed)
        );
    }

    #[test]
    fn zoom_gestures_follow_qt_and_only_change_the_camera() {
        use egui::{Event, Modifiers, PointerButton};
        let ctx = egui::Context::default();
        let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0));
        let mut viewport = navigation_viewport(canvas);
        let frame = |viewport: &mut Viewport, tool, events| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(canvas),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new())
                        .show(ctx, |ui| {
                            let response = viewport.show_selection(ui, &[], tool);
                            assert!(!response.clicked && response.box_hits.is_none());
                        });
                },
            );
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        let start = Pos2::new(220.0, 170.0);
        let end = Pos2::new(420.0, 320.0);
        for parallel in [false, true] {
            viewport.fit();
            viewport.set_projection(!parallel);
            let zoom = viewport.camera.zoom;
            let target = viewport.camera.target;
            let view = viewport.camera.frame(canvas, viewport.geometry.bounds);
            let expected = viewport
                .zoom_focus(view, view.ray(canvas, start.lerp(end, 0.5)))
                .unwrap();

            frame(
                &mut viewport,
                ViewportTool::ZoomWindow,
                vec![Event::PointerMoved(end)],
            );
            frame(
                &mut viewport,
                ViewportTool::ZoomWindow,
                vec![button(end, true), Event::PointerMoved(start)],
            );
            assert_eq!(viewport.camera.zoom, zoom);
            assert!(viewport.cancel_navigation());
            frame(
                &mut viewport,
                ViewportTool::ZoomWindow,
                vec![button(start, false)],
            );
            assert_eq!(viewport.camera.target, target);
            let thin = start + Vec2::new(120.0, 5.0);
            frame(
                &mut viewport,
                ViewportTool::ZoomWindow,
                vec![
                    button(start, true),
                    Event::PointerMoved(thin),
                    button(thin, false),
                ],
            );
            assert_eq!(viewport.camera.zoom, zoom);
            frame(
                &mut viewport,
                ViewportTool::ZoomWindow,
                vec![
                    button(end, true),
                    Event::PointerMoved(start),
                    button(start, false),
                ],
            );
            assert!((viewport.camera.zoom - zoom * 0.3).abs() < 1e-5);
            assert!(viewport.camera.target.distance(expected) < 1e-4);

            let zoom = viewport.camera.zoom;
            frame(
                &mut viewport,
                ViewportTool::Zoom,
                vec![
                    button(end, true),
                    Event::PointerMoved(start),
                    button(start, false),
                ],
            );
            assert!((viewport.camera.zoom - zoom * 0.9_f32.powf(5.25)).abs() < 1e-5);
            frame(
                &mut viewport,
                ViewportTool::Zoom,
                vec![
                    button(start, true),
                    Event::PointerMoved(end),
                    button(end, false),
                ],
            );
            assert!((viewport.camera.zoom - zoom).abs() < 1e-5);
            assert!(viewport.camera.target.distance(expected) < 1e-4);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn walkthrough_keeps_the_eye_and_respects_walls_and_floor() {
        let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0));
        let mut viewport = navigation_viewport(canvas);
        let scene = serde_json::from_value(serde_json::json!({
            "triangles": [
                {"points":[[-5,-5,0],[5,-5,0],[5,5,0]],"color":[196,196,196,255]},
                {"points":[[-5,-5,0],[5,5,0],[-5,5,0]],"color":[196,196,196,255]},
                {"points":[[1,-2,0],[1,2,0],[1,2,3]],"color":[196,196,196,255]},
                {"points":[[1,-2,0],[1,2,3],[1,-2,3]],"color":[196,196,196,255]}
            ], "edges":[]
        })).unwrap();
        viewport.set_scene(scene);
        let height = 1.68;
        viewport.walkthrough_place(Vec3::ZERO, Some(Vec3::new(4.0, 0.0, height)), height);
        assert!(Vec3::from_array(viewport.camera_pose().eye()).abs_diff_eq(Vec3::Z * height, 1e-5));
        assert!(viewport.walkthrough_move(Vec3::X * 0.25, height, false, true));
        let stopped = Vec3::from_array(viewport.camera_pose().eye());
        assert!(stopped.abs_diff_eq(Vec3::new(0.25, 0.0, height), 1e-5));
        assert!(!viewport.walkthrough_move(Vec3::X * 0.5, height, false, true));
        assert!(Vec3::from_array(viewport.camera_pose().eye()).abs_diff_eq(stopped, 1e-5));
        assert!(viewport.walkthrough_move(Vec3::X, height, true, true));
        let through = Vec3::from_array(viewport.camera_pose().eye());
        assert!(through.x > 1.0);

        viewport.walkthrough_turn(90.0, -15.0);
        let pose = viewport.camera_pose();
        assert!(pose.perspective);
        assert!(Vec3::from_array(pose.eye()).abs_diff_eq(through, 1e-5));
        let forward = (Vec3::from_array(pose.target) - through).normalize();
        assert!(forward.y < -0.95 && forward.z > 0.2);
        let mut other = navigation_viewport(canvas);
        other.apply_pose(&pose);
        assert!(Vec3::from_array(other.camera_pose().eye()).abs_diff_eq(through, 1e-5));
    }

    #[test]
    fn cube_drags_capture_the_pointer_and_hold_the_selected_or_ground_pivot() {
        use egui::{Event, Modifiers, PointerButton};
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800., 500.));
        let start = OrientationCube::in_rect(rect).unwrap().center;
        let end = start + Vec2::new(-155., 65.);
        for selected in [true, false] {
            let ctx = egui::Context::default();
            let mut v = navigation_viewport(rect);
            v.set_scene(RenderScene {
                edges: vec![Edge {
                    points: [[1., -1., 0.], [1., 1., 1.]],
                    object: Some("part".to_owned()),
                    ..Default::default()
                }],
                ..Default::default()
            });
            v.camera.target = Vec3::new(0., 0., 0.4);
            v.camera.home_distance = Some(10.);
            let ids = if selected {
                vec!["part".to_owned()]
            } else {
                vec![]
            };
            let frame = v.camera.frame(rect, v.geometry.bounds);
            let pivot = if selected {
                Vec3::new(1., 0., 0.5)
            } else {
                Vec3::from(frame.ray(rect, rect.center()).ground().unwrap())
            };
            let step = |v: &mut Viewport, events| {
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(rect),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .frame(egui::Frame::new())
                            .show(ctx, |ui| {
                                let r = v.show_selection(ui, &ids, ViewportTool::Select);
                                assert!(!r.clicked && r.box_hits.is_none());
                            });
                    },
                );
            };
            let button = |pos, pressed| Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            };
            step(&mut v, vec![]);
            step(
                &mut v,
                vec![Event::PointerMoved(start), button(start, true)],
            );
            let yaw = v.camera.yaw;
            step(&mut v, vec![Event::PointerMoved(end)]);
            assert!(v.camera.yaw > yaw);
            assert!(v.navigation_drag.unwrap().pivot.abs_diff_eq(pivot, 0.0001));
            step(&mut v, vec![button(end, false)]);
            let new = v.camera.frame(rect, v.geometry.bounds);
            assert!(
                new.screen(rect, pivot)
                    .unwrap()
                    .distance(frame.screen(rect, pivot).unwrap())
                    < 0.01
            );
            assert!(v.perspective());
            v.set_view(View::Standard(CubeFace::Top));
            v.set_two_point();
            assert!(v.two_point());
            let before = v.camera.frame(rect, v.geometry.bounds);
            v.camera
                .orbit(rect, v.geometry.bounds, before, Vec2::new(20., 70.), pivot);
            let after = v.camera.frame(rect, v.geometry.bounds);
            assert!(
                before
                    .screen(rect, pivot)
                    .unwrap()
                    .distance(after.screen(rect, pivot).unwrap())
                    < 0.01
            );
            assert!(v.camera.cube_frame(after).eye.z > 0.5 && after.eye.z == 0.);
            v.set_projection(true);
            assert!(v.perspective() && !v.two_point());
            v.set_projection(false);
            assert!(!v.perspective());
            v.camera.pitch = 0.;
            let level = v.camera.frame(rect, v.geometry.bounds);
            assert_eq!(v.camera.ground_pivot(rect, level), v.camera.target);
        }
    }

    #[test]
    fn viewport_uses_owned_gestures_and_cancels_navigation_on_pointer_loss() {
        use egui::{CursorIcon, Event, Modifiers, PointerButton};

        let ctx = egui::Context::default();
        let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0));
        let mut viewport = navigation_viewport(canvas);
        let start = canvas.center();
        let end = start + Vec2::new(45.0, 30.0);
        let mut frame = |events, shift, orbit_tool: bool| {
            let mut clicked = false;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(canvas),
                    events,
                    modifiers: Modifiers {
                        shift,
                        ..Modifiers::NONE
                    },
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new())
                        .show(ctx, |ui| {
                            clicked = viewport.show(ui, None, None, orbit_tool).clicked;
                        });
                },
            );
            (
                viewport.camera.yaw,
                viewport.camera.target,
                clicked,
                output.platform_output.cursor_icon,
            )
        };
        let button = |button, pos, pressed| Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        };

        let (initial_yaw, initial_target, _, _) = frame(vec![], false, false);
        frame(
            vec![button(PointerButton::Primary, start, true)],
            false,
            false,
        );
        let (yaw, _, _, _) = frame(vec![Event::PointerMoved(end)], false, false);
        assert_eq!(yaw, initial_yaw);
        let (_, _, clicked, _) = frame(
            vec![button(PointerButton::Primary, end, false)],
            false,
            false,
        );
        assert!(!clicked);

        let (_, _, _, cursor) = frame(
            vec![button(PointerButton::Middle, start, true)],
            false,
            false,
        );
        assert_eq!(cursor, CursorIcon::Grabbing);
        let (yaw, target, clicked, _) = frame(vec![Event::PointerMoved(end)], false, false);
        assert!(yaw < initial_yaw);
        assert_eq!(target, initial_target);
        assert!(!clicked);
        let (_, _, _, cursor) = frame(vec![Event::PointerGone], false, false);
        assert_eq!(cursor, CursorIcon::Default);
        let (returned_yaw, _, _, _) = frame(vec![Event::PointerMoved(start)], false, false);
        assert_eq!(returned_yaw, yaw);
        frame(
            vec![button(PointerButton::Middle, start, false)],
            false,
            false,
        );

        let (_, _, _, cursor) = frame(
            vec![button(PointerButton::Middle, start, true)],
            true,
            false,
        );
        assert_eq!(cursor, CursorIcon::Move);
        let (panned_yaw, target, clicked, _) = frame(vec![Event::PointerMoved(end)], true, false);
        assert_eq!(panned_yaw, yaw);
        assert_ne!(target, initial_target);
        assert!(!clicked);
        frame(vec![button(PointerButton::Middle, end, false)], true, false);

        frame(
            vec![button(PointerButton::Primary, start, true)],
            false,
            true,
        );
        let (orbit_tool_yaw, _, _, _) = frame(vec![Event::PointerMoved(end)], false, true);
        assert!(orbit_tool_yaw < yaw);
        let (_, _, clicked, _) = frame(
            vec![button(PointerButton::Primary, end, false)],
            false,
            true,
        );
        assert!(!clicked);

        frame(
            vec![button(PointerButton::Primary, end, true)],
            false,
            false,
        );
        let (_, _, clicked, _) = frame(
            vec![button(PointerButton::Primary, end, false)],
            false,
            false,
        );
        assert!(clicked);

        let (_, before, _, _) = frame(vec![button(PointerButton::Middle, end, true)], false, false);
        let (_, after_first, clicked, _) = frame(
            vec![button(PointerButton::Middle, end, false)],
            false,
            false,
        );
        assert_eq!(before, after_first);
        assert!(!clicked);
        frame(vec![button(PointerButton::Middle, end, true)], false, false);
        let (yaw, after, clicked, _) = frame(
            vec![button(PointerButton::Middle, end, false)],
            false,
            false,
        );
        assert_eq!(yaw, orbit_tool_yaw);
        assert_ne!(before, after);
        assert!(!clicked);

        let cube_center = Pos2::new(754.0, 42.0);
        let beside_cube = cube_center + Vec2::splat(38.0);
        let (_, _, _, cursor) = frame(vec![Event::PointerMoved(cube_center)], false, false);
        assert_eq!(cursor, CursorIcon::PointingHand);
        frame(
            vec![button(PointerButton::Primary, cube_center, true)],
            false,
            false,
        );
        let (_, _, clicked, _) = frame(
            vec![button(PointerButton::Primary, cube_center, false)],
            false,
            false,
        );
        assert!(!clicked);
        let (_, _, _, cursor) = frame(vec![Event::PointerMoved(beside_cube)], false, false);
        assert_eq!(cursor, CursorIcon::Default);
        frame(
            vec![button(PointerButton::Primary, beside_cube, true)],
            false,
            false,
        );
        let (_, _, clicked, _) = frame(
            vec![button(PointerButton::Primary, beside_cube, false)],
            false,
            false,
        );
        assert!(clicked);

        let (quick_yaw, _, clicked, _) = frame(
            vec![
                button(PointerButton::Primary, start, true),
                Event::PointerMoved(end),
                button(PointerButton::Primary, end, false),
            ],
            false,
            true,
        );
        assert!(quick_yaw < orbit_tool_yaw);
        assert!(!clicked);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "viewport_perf.rs"]
mod viewport_perf;
