//! One CAD canvas for the native and browser workbench. Model coordinates are
//! in metres, with Z up. The renderer only consumes display geometry.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
use eframe::egui_wgpu::{self, wgpu, wgpu::util::DeviceExt};
use glam::{Mat3, Mat4, Quat, Vec3, Vec4};
use serde::{Deserialize, Serialize};

use crate::{
    app::{
        appearance::{AppearanceRender, FaceMode},
        units::LengthFormat,
    },
    chrome::{CANVAS, INK, MARKER, PANEL},
};

#[path = "viewport_axis.rs"]
mod axis;
pub(crate) use axis::ModelAxis;
#[path = "viewport_capture.rs"]
mod capture;
#[path = "viewport_edges.rs"]
mod edges;
#[path = "viewport_edit.rs"]
mod edit;
#[path = "viewport_face_pick.rs"]
mod face_pick;
#[path = "viewport_material.rs"]
mod material;
#[path = "viewport_patch.rs"]
mod patch;
#[path = "viewport_pick.rs"]
mod picking;
#[path = "viewport_placement.rs"]
mod placement;
#[path = "viewport_placement_gpu.rs"]
mod placements;
#[path = "viewport_preview.rs"]
mod preview;
use picking::{PICK_BLOCK, pick_blocks};
#[path = "viewport_shared_faces.rs"]
mod shared_faces;
#[path = "viewport_shared_geometry.rs"]
pub(crate) mod shared_geometry;
#[path = "viewport_shadow.rs"]
mod shadow;
#[path = "viewport_watermark.rs"]
mod watermark;
pub(crate) use capture::{CaptureFrame, CaptureSource, CaptureTarget};
pub(crate) use material::decode_surface_png;
use material::{SurfaceAsset, SurfaceDraws};
use watermark::{Watermark, WatermarkDraws, WatermarkPaint, WatermarkSet};
pub(crate) use watermark::{WatermarkLayer, WatermarkPlacement};

const FOV: f32 = 37.0_f32.to_radians();
const CUBE_HALF_SIZE: f32 = 24.0;
const CUBE_HIT_RADIUS: f32 = 42.0;
const ENDPOINT_PICK_RADIUS: f32 = 9.0;
const EDGE_PICK_RADIUS: f32 = 6.0;

#[derive(Default, Deserialize)]
pub struct RenderScene {
    pub triangles: Vec<Triangle>,
    pub edges: Vec<Edge>,
    #[serde(default)]
    geometry_prototypes: Vec<shared_geometry::Prototype>,
    #[serde(default)]
    prototype_placements: Vec<shared_geometry::Placement>,
    #[serde(default)]
    textures: HashMap<String, SurfaceAsset>,
    #[serde(default)]
    watermarks: Vec<Watermark>,
    watermark_background: Option<[f32; 3]>,
    #[serde(default)]
    appearance: Option<AppearanceRender>,
    #[serde(default)]
    groups: Vec<String>,
    #[serde(default)]
    instance_groups: Vec<String>,
    #[serde(default)]
    instance_placements: HashMap<String, [f32; 16]>,
    #[serde(skip)]
    placement_sources: placement::PlacementSources,
    #[serde(default)]
    guides: Vec<Guide>,
    #[serde(default)]
    dimensions: Vec<Dimension>,
    #[serde(default)]
    text_labels: Vec<LeaderText>,
    #[serde(default)]
    section_frames: Vec<SectionFrame>,
    #[serde(default)]
    dimension_ends: DimensionEnds,
    #[serde(default)]
    face_outlines: Vec<FaceOutline>,
    drawing_frame: Option<[[f32; 3]; 4]>,
    #[serde(default)]
    frames: HashMap<String, [[f32; 3]; 3]>,
    camera_home: Option<HomeCamera>,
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
}

impl HomeCamera {
    #[cfg(debug_assertions)]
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

#[cfg(windows)]
impl HomeCamera {
    pub(crate) fn same_framing(&self, other: &Self) -> bool {
        self.perspective == other.perspective
            && self.frame_aspect == other.frame_aspect
            && CameraLens {
                sensor: None,
                ..self.lens
            } == CameraLens {
                sensor: None,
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
    Paint {
        color: [u8; 4],
        material_rgba: Option<[f64; 4]>,
        texture: Option<String>,
        #[serde(default)]
        uv: [[f32; 2]; 3],
    },
}

#[derive(Clone, Default, Deserialize)]
pub struct Edge {
    pub points: [[f32; 3]; 2],
    pub object: Option<String>,
    id: Option<String>,
    copy_faces: Option<Box<[String]>>,
    curve: Option<String>,
    #[serde(default)]
    outside: bool,
    #[serde(default)]
    ink: Option<[u8; 3]>,
    #[serde(default)]
    decorative: bool,
    #[serde(default)]
    normals: [[f32; 3]; 2],
    #[serde(default)]
    boundary: bool,
    #[serde(default)]
    soft: bool,
    #[serde(default)]
    caps: Option<[bool; 2]>,
}

#[derive(Deserialize)]
struct Guide {
    id: Option<String>,
    kind: GuideKind,
    position: [f32; 3],
    direction: Option<[f32; 3]>,
    origin: Option<[f32; 3]>,
    radius: Option<f32>,
}

#[derive(Deserialize)]
struct FaceOutline {
    object: String,
    loops: Vec<Vec<[f32; 3]>>,
}

#[derive(Deserialize)]
struct Dimension {
    anchors: [[f32; 3]; 2],
    line: [[f32; 3]; 2],
    label: String,
}

#[derive(Deserialize)]
struct LeaderText {
    anchor: [f32; 3],
    position: [f32; 3],
    text: String,
}

#[derive(Deserialize)]
struct SectionFrame {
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
        !self.appearance.is_some_and(|style| style.face_mode == FaceMode::Wireframe)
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
    pub clicked: bool,
    pub(crate) drag_anchor: Option<(Option<String>, ConstructionPoint)>,
    pub(crate) transform_released: bool,
    pub object: Option<String>,
    pub box_hits: Option<Vec<String>>,
    pub outside_group: bool,
    pub point: Option<ConstructionPoint>,
    pub edge: Option<[[f32; 3]; 2]>,
    pub annotation_edge: Option<[[f32; 3]; 2]>,
    pub bevel_target: Option<BevelTarget>,
    pub eye: [f32; 3],
    pub erase_ids: Vec<String>,
    pub extrude_height: Option<f32>,
    pub scale_grip: Option<ScaleGrip>,
    pub scale_factor: Option<[f32; 3]>,
    pub offset_reference: Option<OffsetReference>,
    pub offset_distance: Option<f32>,
    pub cursor: Option<ViewportCursor>,
    pub context: Option<egui::Response>,
    pub context_target: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BevelTarget {
    pub id: String,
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
    mask: [bool; 3],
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

    pub fn factors(self, value: f32, uniform: bool) -> [f32; 3] {
        self.mask.map(|active| {
            if active || uniform || self.corner {
                value
            } else {
                1.0
            }
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct OffsetReference {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub inward: [f32; 3],
    edge: [[f32; 3]; 2],
}

#[derive(Clone, Copy)]
pub enum ViewportTool<'a> {
    Select,
    Orbit,
    Pan,
    Zoom,
    ZoomWindow,
    Paint,
    Rectangle(Option<ConstructionPoint>),
    Line {
        start: Option<ConstructionPoint>,
        close: Option<[f32; 3]>,
    },
    Circle(Option<ConstructionPoint>),
    Polygon {
        center: Option<ConstructionPoint>,
        sides: usize,
    },
    Arc {
        start: Option<ConstructionPoint>,
        through: Option<[f32; 3]>,
        segments: usize,
    },
    Tape {
        start: Option<[f32; 3]>,
        end: Option<[f32; 3]>,
    },
    TapeGuide {
        source: [[f32; 3]; 2],
    },
    GuidePoint,
    Section {
        axis: Option<[f32; 3]>,
    },
    Dimension {
        a: Option<[f32; 3]>,
        b: Option<[f32; 3]>,
    },
    TextLabel {
        anchor: Option<[f32; 3]>,
    },
    Move(Option<ConstructionPoint>),
    Rotate {
        center: Option<ConstructionPoint>,
        arm: Option<[f32; 3]>,
    },
    Scale {
        grip: Option<ScaleGrip>,
        about_center: bool,
        uniform: bool,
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
    Erase,
    Extrude {
        face: Option<(&'a str, ConstructionPoint)>,
    },
}

#[derive(Clone, Copy)]
pub enum ViewportCursor {
    Tool,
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

    pub(crate) fn rotation(center: ConstructionPoint, radians: f32) -> Mat4 {
        let pivot = Vec3::from(center.position);
        let axis = Vec3::from(center.normal).normalize_or_zero();
        if axis == Vec3::ZERO {
            return Mat4::IDENTITY;
        }
        Mat4::from_translation(pivot)
            * Mat4::from_axis_angle(axis, radians)
            * Mat4::from_translation(-pivot)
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

pub struct Viewport {
    slot: usize,
    geometry: Arc<Geometry>,
    camera: Camera,
    pub(crate) locked: bool,
    pane_watermarks: Option<Arc<WatermarkSet>>,
    #[cfg(debug_assertions)]
    pub(crate) paint_count: Option<Arc<std::sync::atomic::AtomicUsize>>,
    photo: Option<PhotoBackdrop>,
    chinese: bool,
    pub(crate) axis_lock: Option<ModelAxis>,
    drag_origin: Option<Pos2>,
    drag_pivot: Option<Vec3>,
    last_middle_click: Option<(f64, Pos2)>,
    wheel_focus: Option<Vec3>,
    eraser: EraseStroke,
    box_start: Option<Pos2>,
    scale_drag: Option<(ScaleGrip, Pos2)>,
    ignore_model_release: bool,
    scale_cage_cache: Option<(Vec<String>, Option<(Bounds, Mat3)>)>,
    last_rect: Rect,
    pub(crate) display: DisplayOptions,
    length_format: LengthFormat,
    capture: Option<CaptureTarget>,
}

impl Viewport {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let render = cc
            .wgpu_render_state
            .as_ref()
            .expect("FORMO requires the wgpu renderer");
        let allow_equal_strokes = edges::equal_strokes_allowed(&render.adapter.get_info());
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
        viewport.capture = Some(
            CaptureTarget::new(render.device.clone(), render.queue.clone())
                .with_equal_strokes(allow_equal_strokes),
        );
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
        Self {
            slot,
            geometry: Arc::new(Geometry::default()),
            camera: Camera::default(),
            locked: false,
            pane_watermarks: None,
            #[cfg(debug_assertions)]
            paint_count: None,
            photo: None,
            chinese: false,
            axis_lock: None,
            drag_origin: None,
            drag_pivot: None,
            last_middle_click: None,
            wheel_focus: None,
            eraser: EraseStroke::default(),
            box_start: None,
            scale_drag: None,
            ignore_model_release: false,
            scale_cage_cache: None,
            last_rect: Rect::from_min_size(Pos2::ZERO, Vec2::splat(1.0)),
            display: DisplayOptions::default(),
            length_format: LengthFormat::default(),
            capture: None,
        }
    }

    pub(crate) fn slot(&self) -> usize {
        self.slot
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

    pub fn set_scene(&mut self, scene: RenderScene) {
        self.set_scene_update(scene, None);
    }

    pub(crate) fn set_scene_update(
        &mut self,
        mut scene: RenderScene,
        spans: Option<&[crate::api::GroupSplice]>,
    ) {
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
        self.replace_geometry(geometry);
    }

    fn replace_geometry(&mut self, geometry: Geometry) {
        let was_empty = self.geometry.faces.is_empty() && self.geometry.edges.is_empty();
        self.geometry = Arc::new(geometry);
        self.clear_capture_scene();
        self.scale_cage_cache = None;
        self.wheel_focus = None;
        self.eraser = EraseStroke::default();
        self.box_start = None;
        self.scale_drag = None;
        if was_empty {
            self.fit();
        }
    }

    pub(super) fn has_model_press(&self) -> bool {
        self.drag_origin.is_some() || self.scale_drag.is_some()
    }

    pub(super) fn cancel_model_press(&mut self) {
        self.ignore_model_release |= self.has_model_press();
        self.cancel_navigation();
    }

    pub(super) fn cancel_navigation(&mut self) -> bool {
        self.scale_drag = None;
        self.box_start = None;
        self.drag_pivot = None;
        self.drag_origin.take().is_some()
    }

    fn scale_cage(&mut self, selection: &[String]) -> Option<(Bounds, Mat3)> {
        if let Some((ids, bounds)) = &self.scale_cage_cache
            && ids.as_slice() == selection
        {
            return *bounds;
        }
        let bounds = self.geometry.scale_bounds(selection);
        self.scale_cage_cache = Some((selection.to_vec(), bounds));
        bounds
    }

    pub fn fit(&mut self) {
        let bounds = self.geometry.bounds;
        self.camera.target = bounds.center();
        self.camera.zoom = 1.0;
        self.camera.home_distance = None;
        self.drag_origin = None;
        self.drag_pivot = None;
        self.last_middle_click = None;
        self.wheel_focus = None;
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
                    .keep_height(self.last_rect, self.geometry.bounds, height);
                self.wheel_focus = None;
            }
        }
    }

    pub(crate) fn set_projection(&mut self, perspective: bool) {
        let bounds = self.geometry.bounds;
        let height = self.camera.height(self.last_rect, bounds);
        self.camera.orthographic = !perspective;
        self.camera.lens.two_point = false;
        self.camera.keep_height(self.last_rect, bounds, height);
        self.wheel_focus = None;
    }

    pub(crate) fn perspective(&self) -> bool {
        self.camera.is_perspective()
    }

    pub(crate) fn camera_aspect(&self) -> f32 {
        self.last_rect.aspect_ratio().max(0.001)
    }

    pub(crate) fn clipping_distances(&self) -> (f32, f32) {
        let bounds = self.geometry.bounds;
        self.camera
            .clipping(self.camera.distance(self.camera_aspect(), bounds), bounds)
    }

    pub(crate) fn has_rect(&self) -> bool {
        self.last_rect.width() > 1.0 && self.last_rect.height() > 1.0
    }

    pub(crate) fn camera_pose(&self) -> HomeCamera {
        let bounds = self.geometry.bounds;
        let distance =
            self.camera.height(self.last_rect, bounds) / (2.0 * (self.camera.fov * 0.5).tan());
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

    pub(crate) fn apply_pose(&mut self, pose: &HomeCamera) {
        self.camera.apply_home(pose);
        self.wheel_focus = None;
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
                    #[cfg(debug_assertions)]
                    paint_count: None,
                    geometry: Arc::clone(&self.geometry),
                    preview: None,
                    uniform: Uniform::view(frame, display, 0.0, true),
                    rect,
                    display,
                    watermarks: None,
                },
            ));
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
        let color = Color32::from_rgb(173, 59, 24);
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
                    draw_note(&painter, pixel - Vec2::new(0.0, 16.0), label);
                }
            }
        }
        if let Some(point) = marker
            && let Some(pixel) = frame.screen(rect, Vec3::from_array(point))
        {
            painter.circle_filled(pixel, 5.0, color);
            painter.circle_stroke(pixel, 5.0, Stroke::new(1.0_f32, Color32::WHITE));
        }
    }

    pub(crate) fn draw_component_preview(
        &self,
        painter: &egui::Painter,
        scene: &RenderScene,
        point: [f32; 3],
    ) {
        let rect = self.last_rect;
        let frame = self.camera.frame(rect, self.geometry.bounds);
        let painter = painter.with_clip_rect(rect);
        let origin = Vec3::from_array(point);
        let outline = Stroke::new(1.0_f32, MARKER.gamma_multiply(0.65));
        for edge in &scene.edges {
            draw_path(
                &painter,
                frame,
                rect,
                edge.points.map(|point| Vec3::from_array(point) + origin),
                false,
                outline,
            );
        }
        if scene.edges.is_empty() {
            for face in &scene.triangles {
                draw_path(
                    &painter,
                    frame,
                    rect,
                    face.points.map(|point| Vec3::from_array(point) + origin),
                    true,
                    outline,
                );
            }
        }
    }

    pub(crate) fn fit_selection(&mut self, selection: &[String]) {
        let geometry = &self.geometry;
        let selected = |id: Option<&str>| id.is_some_and(|id| selection.iter().any(|s| s == id));
        let points = geometry
            .triangles
            .iter()
            .filter(|tri| selected(tri.object.as_deref()))
            .flat_map(|tri| tri.points)
            .chain(
                geometry
                    .line_segments
                    .iter()
                    .filter(|edge| {
                        !edge.soft
                            && (selected(edge.object.as_deref()) || selected(edge.id.as_deref()))
                    })
                    .flat_map(|edge| edge.points),
            );
        if let Some(bounds) = edit::bounds_of(points.map(Vec3::from_array)) {
            self.camera.target = bounds.center();
            self.camera.zoom = 1.0;
            self.camera.home_distance = None;
            let height = self.camera.height(self.last_rect, bounds);
            self.camera.home_distance = Some(height / (2.0 * (self.camera.fov * 0.5).tan()));
            self.wheel_focus = None;
        }
    }

    pub fn set_chinese(&mut self, chinese: bool) {
        self.chinese = chinese;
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
            ViewportTool::Rectangle(Some(ConstructionPoint {
                position,
                normal: [0.0, 0.0, 1.0],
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
        let scale_cage = matches!(tool, ViewportTool::Scale { .. })
            .then(|| self.scale_cage(selection))
            .flatten();
        let selected = selection.last().map(String::as_str);
        let (canvas, response) = ui.allocate_exact_size(
            ui.available_size().max(Vec2::splat(1.0)),
            egui::Sense::click_and_drag(),
        );
        let photo = self.photo.clone();
        let rect = photo.as_ref().map_or(canvas, |photo| photo.rect(canvas));
        self.last_rect = rect;
        let bounds = self.geometry.bounds;
        let cube = (rect.width().min(rect.height()) >= 2.0 * CUBE_HIT_RADIUS).then(|| {
            Pos2::new(
                (rect.right() - 62.0).max(rect.left() + CUBE_HIT_RADIUS),
                (rect.top() + 53.0).min(rect.bottom() - CUBE_HIT_RADIUS),
            )
        });
        let mut frame = self.camera.frame(rect, bounds);
        let (focused, positioned, press_origin, shift, primary_down, middle_down, middle_active) =
            ui.input(|input| {
                let pointer = &input.pointer;
                (
                    input.focused && input_allowed,
                    pointer.latest_pos().is_some(),
                    input.events.iter().find_map(|event| match event {
                        egui::Event::PointerButton {
                            pos,
                            button,
                            pressed: true,
                            ..
                        } if matches!(
                            button,
                            egui::PointerButton::Primary | egui::PointerButton::Middle
                        ) =>
                        {
                            Some((*button, *pos))
                        }
                        _ => None,
                    }),
                    input.modifiers.shift,
                    pointer.primary_down(),
                    pointer.middle_down(),
                    pointer.middle_down() || pointer.button_released(egui::PointerButton::Middle),
                )
            });
        // A fast drag can arrive entirely between repaints, after egui has
        // already cleared its press origin. Keep the origin through release.
        if !focused || !positioned {
            self.drag_origin = None;
            self.drag_pivot = None;
        } else if let Some((_, point)) = press_origin.filter(|(_, point)| rect.contains(*point))
            && (owns_pointer || response.is_pointer_button_down_on() || response.contains_pointer())
        {
            self.drag_origin = Some(point);
            self.drag_pivot = None;
        }
        let released = ui.input(|input| {
            input.events.iter().rev().find_map(|event| match event {
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: false,
                    ..
                } if matches!(
                    button,
                    egui::PointerButton::Primary | egui::PointerButton::Middle
                ) =>
                {
                    Some((*button, *pos))
                }
                _ => None,
            })
        });
        if !focused || !positioned || primary_down {
            self.last_middle_click = None;
        }
        let middle = self.drag_origin.is_some() && middle_active;
        let primary = self.drag_origin.is_some()
            && (primary_down
                || released.is_some_and(|(button, _)| button == egui::PointerButton::Primary));
        let zoom_tool = matches!(tool, ViewportTool::Zoom | ViewportTool::ZoomWindow);
        let pan = (middle && primary_down)
            || (shift
                && (middle
                    || primary
                        && !zoom_tool
                        && !matches!(
                            tool,
                            ViewportTool::Select
                                | ViewportTool::Scale { .. }
                                | ViewportTool::Bevel { .. }
                        )))
            || (primary && matches!(tool, ViewportTool::Pan));
        let drag_zoom = primary && !middle && matches!(tool, ViewportTool::Zoom);
        let navigation = if self.locked {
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
                if self.drag_pivot.is_some() {
                    Some(ui.input(|input| input.pointer.delta()))
                } else {
                    let delta = end - origin;
                    (delta.length()
                        > ui.ctx()
                            .options(|options| options.input_options.max_click_dist))
                    .then_some(delta)
                }
            });
        if navigation.is_some() && (response.dragged() || release_delta.is_some()) {
            let pivot = *self.drag_pivot.get_or_insert_with(|| {
                self.drag_origin
                    .filter(|_| !drag_zoom)
                    .and_then(|point| self.geometry.surface_at(frame.ray(rect, point)))
                    .unwrap_or(self.camera.target)
            });
            let drag = release_delta.unwrap_or_else(|| {
                let drag = response.drag_delta();
                if response.drag_started() {
                    response.total_drag_delta().unwrap_or(drag)
                } else {
                    drag
                }
            });
            if drag_zoom {
                self.camera.zoom_about(0.9_f32.powf(-drag.y * 0.035), None);
            } else if pan {
                self.camera.pan(rect, bounds, frame, drag, pivot);
            } else {
                self.camera.orbit(rect, bounds, frame, drag, pivot);
            }
            frame = self.camera.frame(rect, bounds);
        }
        let window_tool = !self.locked && matches!(tool, ViewportTool::ZoomWindow);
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
                    let ray = frame.ray(rect, area.center());
                    if let Some(point) = self.zoom_focus(frame, ray) {
                        self.camera.target = point;
                    }
                    let fraction = (area.width() / rect.width()).max(area.height() / rect.height());
                    self.camera.zoom_about(fraction.max(0.04), None);
                    self.wheel_focus = None;
                    frame = self.camera.frame(rect, bounds);
                }
            } else if primary_down {
                zoom_box = response
                    .interact_pointer_pos()
                    .map(|end| Rect::from_two_pos(start, end.clamp(rect.min, rect.max)));
            }
        }
        let press_point = self.drag_origin;
        if !primary_down && !middle_down {
            self.drag_origin = None;
            self.drag_pivot = None;
        }
        let navigation =
            navigation.filter(|_| primary_down || middle_down || release_delta.is_some());
        let interaction = response
            .interact_pointer_pos()
            .or_else(|| response.hover_pos());
        let cube_face =
            interaction.and_then(|point| cube.and_then(|center| cube_hit(frame, center, point)));
        // Escape/focus loss can precede an egui click event for the button still held down.
        if press_origin.is_some_and(|(button, _)| button == egui::PointerButton::Primary) {
            self.ignore_model_release = false;
        }
        let ignore_release = self.ignore_model_release;
        if !primary_down {
            self.ignore_model_release = false;
        }
        let primary_clicked = focused
            && !middle_active
            && !ignore_release
            && response.clicked_by(egui::PointerButton::Primary);
        if let Some(side) = cube_face.filter(|_| primary_clicked && !self.locked) {
            let height = self.camera.height(rect, bounds);
            self.camera.look_at(side);
            self.camera.keep_height(rect, bounds, height);
            self.wheel_focus = None;
            frame = self.camera.frame(rect, bounds);
        }
        if !self.locked
            && focused
            && !primary_down
            && response.clicked_by(egui::PointerButton::Middle)
            && let Some(pointer) = interaction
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
                self.camera
                    .recenter(frame, ray, self.geometry.surface_at(ray));
                self.wheel_focus = None;
                frame = self.camera.frame(rect, bounds);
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

        let zoom_factor =
            ui.input(|input| (-0.004 * input.smooth_scroll_delta.y).exp() / input.zoom_delta());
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
            self.camera.zoom_about(zoom_factor, focus);
            self.wheel_focus = focus;
            frame = self.camera.frame(rect, bounds);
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
        ui.painter().rect_filled(canvas, 0.0, CANVAS);
        let selected_index = selected
            .and_then(|name| self.geometry.ids.get(name))
            .copied()
            .unwrap_or(0.0);
        let display = if photo.is_some() {
            DisplayOptions {
                grid: false,
                axes: false,
                ..self.display
            }
        } else {
            self.display
        };
        let clicked = !zoom_tool
            && primary_clicked
            && navigation.is_none()
            && cube_face.is_none()
            && !matches!(
                tool,
                ViewportTool::Orbit | ViewportTool::Pan | ViewportTool::Erase
            );
        let primary_release =
            released.filter(|(button, _)| *button == egui::PointerButton::Primary);
        let drag_end = primary_release.map(|(_, end)| end).or(interaction);
        let transform_drag = focused
            && positioned
            && !middle_active
            && navigation.is_none()
            && (primary_down || primary_release.is_some())
            && matches!(
                tool,
                ViewportTool::Move(_)
                    | ViewportTool::Rotate {
                        center: Some(_),
                        ..
                    }
            )
            && press_point.zip(drag_end).is_some_and(|(start, end)| {
                !cube.is_some_and(|center| cube_hit(frame, center, start).is_some())
                    && (response.dragged_by(egui::PointerButton::Primary)
                        || response.drag_stopped_by(egui::PointerButton::Primary)
                        || start.distance(end)
                            > ui.ctx().options(|o| o.input_options.max_click_dist))
            });
        let drag_anchor = if transform_drag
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
                let hit = self.geometry.construction(cursor, tool)?;
                let object = if selection.is_empty() {
                    self.geometry
                        .pick(cursor.ray())
                        .or_else(|| hit.object.map(str::to_owned))
                } else {
                    None
                };
                Some((object, hit.point))
            })
        } else {
            None
        };
        // Compute the release target on the same construction plane even when the OS
        // delivers press, drag, and release together.
        let tool = match (tool, &drag_anchor) {
            (ViewportTool::Move(None), Some((_, anchor))) => ViewportTool::Move(Some(*anchor)),
            (ViewportTool::Rotate { center, arm: None }, Some((_, anchor))) => {
                ViewportTool::Rotate {
                    center,
                    arm: Some(anchor.position),
                }
            }
            _ => tool,
        };
        let transform_released = transform_drag && primary_release.is_some();
        let pointer = if !focused {
            None
        } else if transform_drag {
            drag_end.map(|end| end.clamp(rect.min, rect.max))
        } else if clicked {
            response.interact_pointer_pos()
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
        let construction = projection
            .filter(|_| !zoom_tool && !matches!(tool, ViewportTool::Bevel { .. }))
            .and_then(|cursor| match (self.axis_lock, tool) {
                (
                    Some(axis),
                    ViewportTool::Line {
                        start: Some(start),
                        close,
                    },
                ) => Some(self.geometry.locked_point(cursor, start, close, axis)),
                (Some(axis), ViewportTool::Move(Some(start))) => {
                    Some(self.geometry.locked_point(cursor, start, None, axis))
                }
                _ => self.geometry.construction(cursor, tool),
            });
        let point = construction.map(|sample| sample.point);
        let object = if clicked {
            projection
                .filter(|_| matches!(tool, ViewportTool::Select))
                .and_then(|cursor| self.geometry.edge_at(cursor, EdgePick::Snap(None)))
                .and_then(|hit| hit.edge.id.clone())
                .or_else(|| ray.and_then(|ray| self.geometry.pick(ray)))
                .or_else(|| construction.and_then(|sample| sample.object.map(str::to_owned)))
        } else {
            None
        };
        let context_target = if focused && response.secondary_clicked() {
            response.interact_pointer_pos().and_then(|pointer| {
                let cursor = CursorProjection {
                    frame,
                    rect,
                    pointer,
                };
                self.geometry
                    .edge_at(cursor, EdgePick::Snap(None))
                    .and_then(|hit| hit.edge.id.clone())
                    .or_else(|| self.geometry.pick(cursor.ray()))
            })
        } else {
            None
        };
        let mut scale_grip = None;
        let mut offset_reference = None;
        let mut offset_distance = None;
        let mut scale_factor = None;
        let mut scale_release = false;
        let mut cage_overlay = None;
        let mut matrix = match (tool, point) {
            (ViewportTool::Move(Some(start)), Some(target)) => Some(Mat4::from_translation(
                Vec3::from(target.position) - Vec3::from(start.position),
            )),
            (
                ViewportTool::Rotate {
                    center: Some(center),
                    arm: Some(arm),
                },
                Some(target),
            ) => Some(TransformPreview::rotation(
                center,
                center.rotation_angle(arm, target.position),
            )),
            _ => None,
        };
        if let ViewportTool::Scale {
            grip,
            about_center,
            uniform,
        } = tool
            && let Some((cage, axes)) = scale_cage
        {
            let candidates = edit::grips(cage, axes);
            let cursor = interaction.map(|pointer| CursorProjection {
                frame,
                rect,
                pointer,
            });
            let hovered = cursor.and_then(|cursor| edit::nearest_handle(cursor, &candidates));
            let primary = egui::PointerButton::Primary;
            let (press, release) = ui.input(|input| {
                let pointer_event = |pressed| {
                    input.events.iter().rev().find_map(|event| match event {
                        egui::Event::PointerButton {
                            pos,
                            button,
                            pressed: down,
                            ..
                        } if *button == primary && *down == pressed => Some(*pos),
                        _ => None,
                    })
                };
                (pointer_event(true), pointer_event(false))
            });
            let dragged = response.drag_stopped_by(primary);
            if !focused || !positioned || middle_active {
                self.scale_drag = None;
            } else if grip.is_none()
                && let Some(press) = press.filter(|point| rect.contains(*point))
                && (owns_pointer
                    || response.contains_pointer()
                    || response.is_pointer_button_down_on()
                    || dragged)
                && !cube.is_some_and(|center| cube_hit(frame, center, press).is_some())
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
                edit::scale_factors(handle, frame.ray(rect, point), about_center, uniform)
            });
            scale_release = (dragged || quick_drag) && drag_grip.is_some() && factors.is_some();
            if grip.is_some() || scale_release {
                scale_factor = factors;
            }
            scale_grip = picked.or(hovered);
            let active = picked.zip(factors.filter(|values| {
                values.iter().all(|f| f.is_finite() && f.abs() >= 1e-4)
                    && (grip.is_some() || primary_down || scale_release)
            }));
            matrix = active.map(|(handle, values)| handle.matrix(about_center, values));
            cage_overlay = Some((
                cage,
                axes,
                candidates,
                hovered,
                active.map(|(g, f)| (g.anchor(about_center), f)),
            ));
            if !primary_down {
                self.scale_drag = None;
            }
        } else {
            self.scale_drag = None;
        }
        if let Some(matrix) = matrix {
            let objects = drag_anchor
                .as_ref()
                .and_then(|(id, _)| id.as_ref())
                .filter(|_| selection.is_empty())
                .map_or(selection, std::slice::from_ref);
            TransformPreview::set(
                preview,
                objects,
                matrix,
                matches!(tool, ViewportTool::Move(_)) && copy,
            );
        } else if input_allowed && matches!(tool, ViewportTool::Scale { .. }) {
            *preview = None;
        }
        paint_scene(
            self.slot,
            #[cfg(debug_assertions)]
            self.paint_count.clone(),
            ui.painter(),
            canvas,
            rect,
            &self.geometry,
            self.watermarks(),
            Uniform::view(frame, display, selected_index, photo.is_some()),
            display,
            photo.as_ref(),
            preview.as_ref(),
        );
        if photo.is_none()
            && let Some(aspect) = self.camera.frame_aspect
        {
            draw_camera_frame(&painter, rect, aspect);
        }

        if let Some(area) = zoom_box {
            edit::draw_box(&painter, area, true);
        }
        self.geometry.draw_guides(&painter, frame, rect);
        if photo.as_ref().is_none_or(|photo| photo.show_model) {
            self.geometry.draw_annotations(&painter, frame, rect);
        }
        draw_tool_preview(
            &painter,
            frame,
            rect,
            bounds,
            tool,
            point,
            self.axis_lock,
            &self.length_format,
        );
        if let ViewportTool::Offset { reference } = tool {
            let candidate = if reference.is_none() {
                projection.and_then(|cursor| self.geometry.offset_reference(cursor))
            } else {
                None
            };
            offset_reference = candidate.map(|(_, anchor)| anchor);
            let outline = candidate
                .and_then(|(object, _)| self.geometry.face_outlines.get(object))
                .or_else(|| selected.and_then(|object| self.geometry.face_outlines.get(object)))
                .map(Vec::as_slice);
            let active = reference.or(offset_reference);
            if let Some(anchor) = active {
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
                    outline,
                    anchor,
                    offset_distance,
                    &self.length_format,
                );
            }
        }
        if let Some((cage, axes, handles, hovered, active)) = cage_overlay {
            edit::scale_cage(&painter, frame, rect, cage, axes, &handles, hovered, active);
        }
        let mut box_hits = None;
        if matches!(tool, ViewportTool::Select) && focused && positioned && !middle_active {
            let primary_release =
                released.filter(|(button, _)| *button == egui::PointerButton::Primary);
            if response.drag_started_by(egui::PointerButton::Primary) {
                self.box_start = ui
                    .input(|input| input.pointer.press_origin())
                    .or(self.drag_origin);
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
                    box_hits = Some(self.geometry.box_select(frame, rect, area, crossing));
                } else if primary_down {
                    edit::draw_box(&painter, area, crossing);
                }
            }
            if !primary_down {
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
                selection.iter().map(String::as_str).filter(|id| {
                    (Some(*id) != selected || id.starts_with("edge-"))
                        && preview
                            .as_ref()
                            .is_none_or(|p| p.copy || !p.ids.iter().any(|moved| moved == id))
                }),
                |p| p,
            );
        }
        let bevel_target = if let ViewportTool::Bevel {
            vertices,
            targets,
            preview,
            curves,
        } = tool
        {
            let hit = projection.and_then(|cursor| self.geometry.edge_at(cursor, EdgePick::Bevel));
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
                    end,
                })
            });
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
                    Stroke::new(1.1_f32, MARKER.gamma_multiply(0.65)),
                );
            }
            for target in targets.iter().chain(hovered.iter()) {
                let Some(edge) = self
                    .geometry
                    .line_segments
                    .iter()
                    .find(|edge| edge.id.as_ref() == Some(&target.id))
                else {
                    continue;
                };
                let points = edge.points.map(Vec3::from_array);
                if !vertices {
                    draw_path(
                        &painter,
                        frame,
                        rect,
                        points,
                        false,
                        Stroke::new(1.8_f32, MARKER),
                    );
                }
                for (index, point) in points.into_iter().enumerate() {
                    if target.end.is_none_or(|end| end == index)
                        && let Some(pixel) = frame.screen(rect, point)
                    {
                        painter.circle(pixel, 3.25, PANEL, Stroke::new(1.0_f32, MARKER));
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
            && pointer.is_some_and(|pos| {
                self.geometry
                    .edit_bounds
                    .and_then(|bounds| edit::screen_bounds(frame, rect, bounds))
                    .is_none_or(|area| !area.expand(8.0).contains(pos))
            });
        if let Some(sample) = construction {
            draw_inference(&painter, frame, rect, sample, self.chinese);
        }
        let extrude_height = if let ViewportTool::Extrude {
            face: Some((object, start)),
        } = tool
        {
            let height = ray.and_then(|ray| ray.height_along(start));
            if let Some(height) = height {
                self.geometry
                    .draw_extrude_preview(&painter, frame, rect, object, start, height);
            }
            height
        } else {
            None
        };
        let erase_ids =
            if matches!(tool, ViewportTool::Erase) && focused && positioned && navigation.is_none()
            {
                let start = press_origin.and_then(|(button, point)| {
                    (button == egui::PointerButton::Primary
                        && rect.contains(point)
                        && (owns_pointer
                            || response.is_pointer_button_down_on()
                            || response.contains_pointer())
                        && !cube.is_some_and(|center| cube_hit(frame, center, point).is_some()))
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
                self.eraser.update(
                    &self.geometry,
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
        if let Some(center) = cube {
            draw_orientation(&painter, frame, center, self.chinese);
        }
        ViewportResponse {
            clicked: (clicked || transform_released) && pointer.is_some() || scale_release,
            drag_anchor,
            transform_released: transform_released || scale_release,
            box_hits,
            outside_group,
            object,
            point,
            edge: construction.and_then(|sample| sample.edge),
            annotation_edge: construction
                .filter(|sample| matches!(sample.inference, Some(Inference::Edge)))
                .and_then(|sample| sample.edge),
            bevel_target,
            eye: frame.eye_position.to_array(),
            erase_ids,
            extrude_height,
            scale_grip,
            scale_factor,
            offset_reference,
            offset_distance,
            cursor,
            context: Some(response),
            context_target,
        }
    }
}

#[derive(Clone, Copy)]
struct Bounds {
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
        self.pitch = home.pitch.clamp(-1.5706, 1.5706);
        self.fov = home.fov_deg.clamp(1.0, 170.0).to_radians();
        self.orthographic = !home.perspective;
        self.roll = home.roll_deg.to_radians();
        self.frame_aspect = home.frame_aspect;
        self.lens = home.lens;
        if !home.perspective
            && (home.yaw + std::f32::consts::FRAC_PI_2).abs() < 0.001
            && (home.pitch.abs() - std::f32::consts::FRAC_PI_2).abs() < 0.001
        {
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

    fn keep_height(&mut self, rect: Rect, bounds: Bounds, height: f32) {
        self.zoom = (self.zoom * height / self.height(rect, bounds)).clamp(0.12, 18.0);
    }

    fn orbit(&mut self, rect: Rect, bounds: Bounds, frame: Frame, drag: Vec2, pivot: Vec3) {
        if drag == Vec2::ZERO {
            return;
        }
        let height = self.height(rect, bounds);
        let scale = std::f32::consts::PI / rect.height();
        let limit = 89.0_f32.to_radians();
        self.yaw -= drag.x * scale;
        self.pitch = (self.pitch + drag.y * scale).clamp(-limit, limit);
        self.standard = None;
        self.keep_height(rect, bounds, height);
        let (eye, right, up) = self.view_axes();
        let offset = self.target - pivot;
        self.target = pivot
            + eye * frame.eye.dot(offset)
            + right * frame.right.dot(offset)
            + up * frame.up.dot(offset);
    }

    fn pan(&mut self, rect: Rect, bounds: Bounds, frame: Frame, drag: Vec2, pivot: Vec3) {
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

    fn zoom_about(&mut self, factor: f32, focus: Option<Vec3>) {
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
            .offsets()
            .iter()
            .map(|p| p.dot(eye) + 1.13 * p.dot(up).abs().max(p.dot(right).abs() / aspect) / tangent)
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
        Frame {
            eye,
            eye_position,
            right,
            up,
            perspective: self.is_perspective(),
            transform: lens_shift * projection * view,
            clip_length: far - near,
            grid_fade: [
                eye_position.x,
                eye_position.y,
                distance * 0.78,
                distance + bounds.radius() * 0.95,
            ],
        }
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
    clip_length: f32,
    grid_fade: [f32; 4],
}

impl Frame {
    fn ray(self, viewport: Rect, pixel: Pos2) -> Ray {
        let x = 2.0 * (pixel.x - viewport.left()) / viewport.width() - 1.0;
        let y = 1.0 - 2.0 * (pixel.y - viewport.top()) / viewport.height();
        let inverse = self.transform.inverse();
        let origin = inverse.project_point3(Vec3::new(x, y, 0.0));
        let middle = inverse.project_point3(Vec3::new(x, y, 0.5));
        let direction = (middle - origin).normalize_or_zero();
        Ray {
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

    fn triangle(self, [a, b, c]: [Vec3; 3]) -> Option<f32> {
        let ab = b - a;
        let ac = c - a;
        let cross = self.direction.cross(ac);
        let determinant = ab.dot(cross);
        if determinant.abs() < 1e-8 {
            return None;
        }
        let delta = self.origin - a;
        let u = delta.dot(cross) / determinant;
        if !(0.0..=1.0).contains(&u) {
            return None;
        }
        let perpendicular = delta.cross(ab);
        let v = self.direction.dot(perpendicular) / determinant;
        let distance = ac.dot(perpendicular) / determinant;
        (v >= 0.0 && u + v <= 1.0 && (0.0..=self.limit).contains(&distance)).then_some(distance)
    }
}

fn rectangle_corners(start: ConstructionPoint, end: Vec3) -> [Vec3; 4] {
    let center = Vec3::from_array(start.position);
    let normal = Vec3::from_array(start.normal).normalize_or_zero();
    let mut u = Vec3::X - normal * normal.x;
    if u.length() < 0.1 {
        u = Vec3::Y - normal * normal.y;
    }
    let u = u.normalize_or_zero();
    let v = normal.cross(u);
    let span = end - center;
    let du = u * span.dot(u);
    let dv = v * span.dot(v);
    [center, center + du, center + du + dv, center + dv]
}

fn draw_path(
    painter: &egui::Painter,
    frame: Frame,
    viewport: Rect,
    points: impl IntoIterator<Item = Vec3>,
    closed: bool,
    stroke: Stroke,
) {
    if let Some(points) = points
        .into_iter()
        .map(|point| frame.screen(viewport, point))
        .collect::<Option<Vec<_>>>()
    {
        let line = if closed {
            egui::Shape::closed_line(points, stroke)
        } else {
            egui::Shape::line(points, stroke)
        };
        painter.add(line);
    }
}

fn draw_camera_frame(painter: &egui::Painter, canvas: Rect, aspect: f32) {
    if !aspect.is_finite() || aspect <= 0.0 {
        return;
    }
    let width = canvas.width().min(canvas.height() * aspect) * 0.89;
    let frame = Rect::from_center_size(canvas.center(), Vec2::new(width, width / aspect));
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
        Stroke::new(1.0_f32, crate::chrome::MUTED),
        egui::StrokeKind::Inside,
    );
    if let Some(label) = crate::app::camera_settings::frame_label(aspect) {
        painter.text(
            frame.left_bottom() + Vec2::new(0.0, 8.0),
            egui::Align2::LEFT_TOP,
            label,
            egui::FontId::proportional(13.0),
            INK,
        );
    }
}

fn draw_tool_preview(
    painter: &egui::Painter,
    frame: Frame,
    rect: Rect,
    bounds: Bounds,
    tool: ViewportTool<'_>,
    point: Option<ConstructionPoint>,
    axis: Option<ModelAxis>,
    units: &LengthFormat,
) {
    let stroke = Stroke::new(1.5_f32, axis.map_or(MARKER, ModelAxis::color));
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
            section_frame(painter, frame, rect, center, normal, radius, stroke, "");
            draw_path(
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
        ViewportTool::Dimension { a: Some(a), b } => {
            if let Some(point) = point {
                let a = Vec3::from_array(a);
                if let Some(b) = b {
                    let b = Vec3::from_array(b);
                    let direction = (b - a).normalize_or_zero();
                    let displacement = point - a;
                    let offset = displacement - direction * displacement.dot(direction);
                    for pair in [[a, a + offset], [b, b + offset], [a + offset, b + offset]] {
                        draw_path(painter, frame, rect, pair, false, stroke);
                    }
                } else {
                    draw_path(painter, frame, rect, [a, point], false, stroke);
                }
            }
        }
        ViewportTool::TextLabel {
            anchor: Some(anchor),
        } => {
            if let Some(point) = point {
                draw_path(
                    painter,
                    frame,
                    rect,
                    [Vec3::from_array(anchor), point],
                    false,
                    stroke,
                );
            }
        }
        ViewportTool::Rectangle(Some(start)) => {
            if let Some(point) = point {
                draw_path(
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
                draw_path(
                    painter,
                    frame,
                    rect,
                    radial_points(center, u, v, sides),
                    true,
                    stroke,
                );
                draw_path(painter, frame, rect, [center, point], false, stroke);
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
                    draw_path(painter, frame, rect, sketch, false, stroke);
                } else {
                    draw_path(painter, frame, rect, [start, point], false, stroke);
                }
            }
        }
        ViewportTool::Line {
            start: Some(start), ..
        }
        | ViewportTool::Move(Some(start)) => {
            if let Some(point) = point {
                draw_path(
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
                draw_path(painter, frame, rect, [start, end], false, stroke);
                if let Some(mid) = frame.screen(rect, start.midpoint(end)) {
                    draw_note(
                        painter,
                        mid,
                        &units.format(f64::from((end - start).length())),
                    );
                }
            }
        }
        ViewportTool::Rotate {
            center: Some(start),
            arm,
        } => {
            let center = Vec3::from_array(start.position);
            if let Some(point) = point {
                draw_path(painter, frame, rect, [center, point], false, stroke);
                if let Some(arm) = arm {
                    let u = Vec3::from_array(arm) - center;
                    let v = Vec3::from_array(start.normal).cross(u);
                    let offset = point - center;
                    let angle = v.dot(offset).atan2(u.dot(offset));
                    let arc = (0..=24).map(|i| {
                        let (s, c) = (angle * i as f32 / 24.0).sin_cos();
                        center + (u * c + v * s) * 0.65
                    });
                    draw_path(painter, frame, rect, arc, false, stroke);
                }
            }
            if let Some(arm) = arm {
                draw_path(
                    painter,
                    frame,
                    rect,
                    [center, Vec3::from_array(arm)],
                    false,
                    stroke,
                );
            }
        }
        ViewportTool::TapeGuide { source } => {
            if let Some(point) = point {
                let [a, b] = source.map(Vec3::from_array);
                let direction = (b - a).normalize_or_zero();
                let foot = a + direction * (point - a).dot(direction);
                draw_path(painter, frame, rect, [foot, point], false, stroke);
                draw_guide_segment(
                    painter,
                    frame,
                    rect,
                    guide_span(point, direction, frame, bounds),
                    guide_stroke(),
                );
                if let Some(mid) = frame.screen(rect, foot.midpoint(point)) {
                    draw_note(
                        painter,
                        mid,
                        &units.format(f64::from((point - foot).length())),
                    );
                }
            }
        }
        ViewportTool::GuidePoint => {
            if let Some(pixel) = point.and_then(|point| frame.screen(rect, point)) {
                draw_guide_cross(painter, pixel, guide_stroke());
            }
        }
        _ => {}
    }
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
    let (u, v) = normal.any_orthonormal_pair();
    let (u, v) = (u * radius, v * radius * 0.74);
    let corners = [
        center - u - v,
        center + u - v,
        center + u + v,
        center - u + v,
    ];
    draw_path(painter, frame, rect, corners, true, stroke);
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

fn arc_points(start: Vec3, through: Vec3, end: Vec3, segments: usize) -> Vec<Vec3> {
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
    let turn = std::f32::consts::TAU;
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
        let (s, c) = (a + sweep * i as f32 / segments as f32).sin_cos();
        points.push(center + (u * c + v * s) * radius);
    }
    points.push(end);
    points
}

fn guide_stroke() -> Stroke {
    Stroke::new(1.0_f32, Color32::from_rgb(70, 90, 120))
}

fn guide_span(point: Vec3, direction: Vec3, frame: Frame, bounds: Bounds) -> [Vec3; 2] {
    let center = point + direction * (frame.eye_position - point).dot(direction);
    let length = (bounds.radius() + center.distance(frame.eye_position)) * 32.0;
    [center - direction * length, center + direction * length]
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

fn draw_note(painter: &egui::Painter, point: Pos2, text: &str) {
    let text = painter.layout_no_wrap(text.to_owned(), egui::FontId::proportional(13.0), INK);
    let top = point + Vec2::new(10.0, -text.size().y - 4.0);
    painter.rect_filled(Rect::from_min_size(top, text.size()).expand(3.0), 2, PANEL);
    painter.galley(top, text, INK);
}

#[derive(Clone, Copy)]
enum Inference {
    Close,
    Endpoint,
    Edge,
    Face,
    GuidePoint,
    GuideLine,
    FromPoint(Vec3),
    Intersection,
    Axis(ModelAxis),
}

#[derive(Clone, Copy)]
struct ConstructionHit<'a> {
    point: ConstructionPoint,
    inference: Option<Inference>,
    object: Option<&'a str>,
    edge: Option<[[f32; 3]; 2]>,
}

fn draw_inference(
    painter: &egui::Painter,
    frame: Frame,
    rect: Rect,
    hit: ConstructionHit<'_>,
    chinese: bool,
) {
    let Some(inference) = hit.inference else {
        return;
    };
    if let Some(point) = frame.screen(rect, Vec3::from_array(hit.point.position)) {
        if let Inference::FromPoint(reference) = inference
            && let Some(source) = frame.screen(rect, reference)
            && source.distance(point) > 1.0
        {
            painter.extend(egui::Shape::dashed_line(
                &[source, point],
                Stroke::new(1.0_f32, MARKER),
                4.0,
                3.0,
            ));
        }
        let (english, mandarin, color) = match inference {
            Inference::FromPoint(_) => ("From Point", "参考点对齐", MARKER),
            Inference::Intersection => ("Intersection", "交点", Color32::from_rgb(27, 107, 51)),
            Inference::Axis(axis) => (axis.name(), axis.name(), axis.color()),
            Inference::Close => ("Close", "闭合", MARKER),
            Inference::Endpoint => ("Endpoint", "端点", Color32::from_rgb(27, 107, 51)),
            Inference::Edge => ("On Edge", "在边线上", Color32::from_rgb(173, 35, 42)),
            Inference::Face => ("On Face", "在面上", Color32::from_rgb(39, 82, 154)),
            Inference::GuidePoint => ("Guide Point", "辅助点", Color32::from_rgb(70, 90, 120)),
            Inference::GuideLine => ("On Guide", "在辅助线上", Color32::from_rgb(70, 90, 120)),
        };
        let stroke = Stroke::new(1.5_f32, color);
        if matches!(inference, Inference::Close | Inference::Face) {
            painter.circle_stroke(point, 4.5, stroke);
        } else {
            painter.rect_stroke(
                Rect::from_center_size(point, Vec2::splat(7.0)),
                0,
                stroke,
                egui::StrokeKind::Inside,
            );
        }
        draw_note(painter, point, if chinese { mandarin } else { english });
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
    units: &LengthFormat,
) {
    if let Some(loops) = loops {
        let outline = Stroke::new(1.0_f32, MARKER.gamma_multiply(0.75));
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
            && let Some(points) = convex_offset(outer, Vec3::from_array(reference.normal), distance)
        {
            draw_path(
                painter,
                frame,
                rect,
                points,
                true,
                Stroke::new(1.5_f32, MARKER),
            );
        }
    }
    draw_path(
        painter,
        frame,
        rect,
        reference.edge.map(Vec3::from_array),
        false,
        Stroke::new(2.0_f32, MARKER),
    );
    let origin = Vec3::from_array(reference.position);
    if let Some(distance) = distance {
        let end = origin + Vec3::from_array(reference.inward) * distance;
        draw_path(
            painter,
            frame,
            rect,
            [origin, end],
            false,
            Stroke::new(1.5_f32, MARKER),
        );
        if let Some(pixel) = frame.screen(rect, end) {
            let label = units.format(f64::from(distance));
            let sign = if label.starts_with('-') { "" } else { "+" };
            draw_note(painter, pixel, &format!("{sign}{label}"));
        }
    } else if let Some(pixel) = frame.screen(rect, origin) {
        painter.circle_filled(pixel, 3.0, MARKER);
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

fn cube_faces(frame: Frame, center: Pos2) -> impl Iterator<Item = (CubeFace, f32, [Pos2; 4])> {
    let project =
        move |p: Vec3| center + CUBE_HALF_SIZE * Vec2::new(frame.right.dot(p), -frame.up.dot(p));
    CubeFace::ALL.into_iter().filter_map(move |side| {
        let normal = side.properties().0;
        let facing = frame.eye.dot(normal);
        (facing > 0.01).then(|| {
            let (a, b) = if normal.z != 0.0 {
                (Vec3::X, Vec3::Y)
            } else {
                (Vec3::Z.cross(normal), Vec3::Z)
            };
            let points = [
                normal - a - b,
                normal + a - b,
                normal + a + b,
                normal - a + b,
            ]
            .map(project);
            (side, facing, points)
        })
    })
}

fn cube_hit(frame: Frame, center: Pos2, pointer: Pos2) -> Option<CubeFace> {
    let cross = |a: Vec2, b: Vec2| a.x * b.y - a.y * b.x;
    cube_faces(frame, center).find_map(|(side, _, [origin, right, _, up])| {
        let a = right - origin;
        let b = up - origin;
        let offset = pointer - origin;
        let area = cross(a, b);
        let u = cross(offset, b) / area;
        let v = cross(a, offset) / area;
        ((0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v)).then_some(side)
    })
}

fn draw_orientation(painter: &egui::Painter, frame: Frame, center: Pos2, chinese: bool) {
    for (side, facing, points) in cube_faces(frame, center) {
        let (_, english, mandarin, gray) = side.properties();
        painter.add(egui::Shape::convex_polygon(
            points.to_vec(),
            Color32::from_gray(gray),
            Stroke::new(1.0_f32, Color32::from_gray(66)),
        ));
        if facing > 0.35 {
            painter.text(
                points[0].lerp(points[2], 0.5),
                egui::Align2::CENTER_CENTER,
                if chinese { mandarin } else { english },
                egui::FontId::proportional(9.0),
                Color32::from_gray(28),
            );
        }
    }
}

#[derive(Clone, Copy, Default, Pod, Zeroable)]
#[repr(C)]
struct Vertex {
    point: [f32; 3],
    color_and_shade: [f32; 4],
    object: f32,
    uv: [f32; 2],
    opacity: f32,
    texture: f32,
    side: f32,
}

impl Vertex {
    const ATTRIBUTES: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4, 2 => Float32, 3 => Float32x2, 4 => Float32, 5 => Float32, 6 => Float32];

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
    edge_bounds: Option<Bounds>,
    technical_lines: Vec<Vertex>,
    grid: Vec<Vertex>,
    axes: Vec<Vertex>,
    edge_pick_blocks: std::sync::OnceLock<Vec<Bounds>>,
    face_pick_index: std::sync::OnceLock<face_pick::FacePickIndex>,
    triangles: Vec<Triangle>,
    textures: HashMap<String, SurfaceAsset>,
    watermarks: Arc<WatermarkSet>,
    appearance: Option<AppearanceRender>,
    line_segments: Vec<Edge>,
    groups: HashSet<String>,
    instance_groups: HashSet<String>,
    instance_placements: HashMap<String, Mat4>,
    draw_epoch: Arc<()>,
    placement_bases: HashMap<String, Arc<placement::PlacementBasis>>,
    shared_prototypes: Arc<placement::PrototypesByObject>,
    guides: Vec<Guide>,
    dimensions: Vec<Dimension>,
    text_labels: Vec<LeaderText>,
    section_frames: Vec<SectionFrame>,
    dimension_ends: DimensionEnds,
    face_outlines: HashMap<String, Vec<Vec<Vec3>>>,
    ids: HashMap<String, f32>,
    camera_home: Option<HomeCamera>,
    drawing_frame: Option<[[f32; 3]; 4]>,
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
            let (color_and_shade, opacity) =
                matte_color(triangle.color, triangle.material_rgba, matte);
            geometry.simple_opaque &= opacity >= 1.0
                && triangle.texture.is_none()
                && !matches!(triangle.back, Some(BackMaterial::Paint { .. }));
            for (point, uv) in triangle.points.into_iter().zip(triangle.uv) {
                geometry.faces.push(Vertex {
                    point,
                    color_and_shade,
                    object: id,
                    uv,
                    opacity,
                    texture: 0.0,
                    side: match &triangle.back {
                        Some(BackMaterial::Shared(true)) => 1.0,
                        Some(BackMaterial::Paint { .. }) => 2.0,
                        _ => 0.0,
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
        geometry.axes = world_axes(geometry.bounds);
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
        geometry.draw_epoch = scene.placement_sources.draw_epoch.unwrap_or_default();
        geometry.placement_bases = scene.placement_sources.bases;
        geometry.shared_prototypes = scene.placement_sources.prototypes;
        geometry.instance_placements = scene
            .instance_placements
            .into_iter()
            .map(|(id, matrix)| (id, Mat4::from_cols_array(&matrix)))
            .collect();
        geometry.groups = scene.groups.into_iter().collect();
        geometry.guides = scene.guides;
        geometry.dimensions = scene.dimensions;
        geometry.text_labels = scene.text_labels;
        geometry.section_frames = scene.section_frames;
        geometry.dimension_ends = scene.dimension_ends;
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

    fn first_hit(&self, ray: Ray) -> Option<(f32, &Triangle)> {
        self.face_pick_index
            .get_or_init(|| face_pick::FacePickIndex::new(&self.triangles))
            .first_hit(&self.triangles, ray)
    }

    fn pick(&self, ray: Ray) -> Option<String> {
        self.first_hit(ray)
            .and_then(|(_, triangle)| triangle.object.clone())
    }

    fn surface_at(&self, ray: Ray) -> Option<Vec3> {
        self.first_hit(ray)
            .map(|(distance, _)| ray.origin + ray.direction * distance)
    }

    fn construction(
        &self,
        cursor: CursorProjection,
        tool: ViewportTool<'_>,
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
                point: ConstructionPoint {
                    position: point.to_array(),
                    ..plane
                },
                inference,
                object: None,
                edge: None,
            });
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
            ViewportTool::Rectangle(start)
            | ViewportTool::Circle(start)
            | ViewportTool::Polygon { center: start, .. }
            | ViewportTool::Arc { start, .. }
            | ViewportTool::Rotate { center: start, .. } => (start, None),
            ViewportTool::Line { start, close } => (start, close),
            ViewportTool::Tape { .. }
            | ViewportTool::TapeGuide { .. }
            | ViewportTool::Section { .. }
            | ViewportTool::GuidePoint => (None, None),
            ViewportTool::Dimension { a, b } => (b.and(a).map(view_plane), None),
            ViewportTool::TextLabel { anchor } => (anchor.map(view_plane), None),
            ViewportTool::Move(start) => (
                start.map(|start| ConstructionPoint {
                    normal: Vec3::Z.to_array(),
                    ..start
                }),
                None,
            ),
            ViewportTool::Paint | ViewportTool::Extrude { face: None } => {
                return self.surface(cursor.ray());
            }
            _ => return None,
        };
        let ray = cursor.ray();
        let surface = if plane.is_none() {
            self.surface(ray)
        } else {
            None
        };
        // Ground is the default, with a principal plane for a straight-on elevation.
        let ground = if let Some([origin, _, _, normal]) = self.drawing_frame {
            ray.plane(Vec3::from_array(origin), Vec3::from_array(normal))
        } else {
            ray.ground().map(Vec3::from_array)
        };
        let fallback = if ground.is_some() {
            self.drawing_frame
                .map_or(Vec3::Z, |axes| Vec3::from_array(axes[3]))
        } else if cursor.frame.eye.x.abs() >= cursor.frame.eye.y.abs() {
            Vec3::X
        } else {
            Vec3::Y
        };
        let normal = plane
            .map(|p| p.normal)
            .or_else(|| surface.map(|s| s.point.normal))
            .unwrap_or(fallback.to_array());
        let make = |position: Vec3, inference, object| ConstructionHit {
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
        let edge = self.edge_at(cursor, EdgePick::Snap(plane));
        if let Some(guide) = self.guide_at(cursor, plane, false).filter(|guide| {
            edge.as_ref().is_none_or(|edge| {
                (matches!(guide.guide.kind, GuideKind::Point) && !edge.endpoint)
                    || guide.distance < edge.distance
            })
        }) {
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
            let inference = if hit.endpoint {
                Inference::Endpoint
            } else {
                Inference::Edge
            };
            return Some(ConstructionHit {
                edge: (!hit.endpoint).then_some(hit.edge.points),
                ..make(hit.point, Some(inference), hit.edge.object.as_deref())
            });
        }
        if let Some(plane) = plane {
            return ray
                .plane(
                    Vec3::from_array(plane.position),
                    Vec3::from_array(plane.normal),
                )
                .map(|point| make(point, None, None));
        }
        surface.or_else(|| {
            ground
                .or_else(|| ray.plane(Vec3::ZERO, fallback))
                .map(|point| make(point, None, None))
        })
    }

    fn surface(&self, ray: Ray) -> Option<ConstructionHit<'_>> {
        let (depth, triangle) = self.first_hit(ray)?;
        if self.drawing_frame.is_some() && triangle.object.is_none() {
            return None;
        }
        let [a, b, c] = triangle.points.map(Vec3::from_array);
        Some(ConstructionHit {
            point: ConstructionPoint {
                position: (ray.origin + ray.direction * depth).to_array(),
                normal: (b - a).cross(c - a).normalize_or_zero().to_array(),
            },
            inference: Some(Inference::Face),
            object: triangle.object.as_deref(),
            edge: None,
        })
    }

    fn offset_reference(&self, cursor: CursorProjection) -> Option<(&str, OffsetReference)> {
        let face = self.surface(cursor.ray())?;
        let object = face.object?;
        let loop_points = self.face_outlines.get(object)?.first()?;
        let first = *loop_points.first()?;
        let normal = loop_segments(loop_points)
            .fold(Vec3::ZERO, |normal, [a, b]| {
                normal + (a - first).cross(b - first)
            })
            .normalize_or_zero();
        if normal == Vec3::ZERO {
            return None;
        }
        let hit = Vec3::from_array(face.point.position);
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
                position: point.to_array(),
                normal: normal.to_array(),
                inward: normal.cross(direction).to_array(),
                edge: edge.map(|point| point.to_array()),
            },
        ))
    }

    fn edge_at(&self, cursor: CursorProjection, mode: EdgePick) -> Option<EdgeHit<'_>> {
        let mut hits = Vec::new();
        let blocks = self
            .edge_pick_blocks
            .get_or_init(|| pick_blocks(&self.line_segments, |e| e.points));
        let planes = cursor.pick_planes();
        for edge in self
            .line_segments
            .chunks(PICK_BLOCK)
            .enumerate()
            .filter(|(i, _)| blocks.get(*i).is_none_or(|b| b.reaches_cursor(&planes)))
            .flat_map(|(_, chunk)| chunk)
            .filter(|edge| !edge.outside && !edge.decorative && !edge.soft)
        {
            if matches!(mode, EdgePick::Erase) && self.erase_id(edge).is_none() {
                continue;
            }
            if matches!(mode, EdgePick::Bevel) && edge.id.is_none() {
                continue;
            }
            let points = edge.points.map(Vec3::from_array);
            if let EdgePick::Snap(plane) = mode {
                for point in points {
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
                                endpoint: true,
                            });
                        }
                    }
                }
            }
            if let Some((point, pixel)) = cursor.nearest_on_segment(points) {
                let distance = pixel.distance(cursor.pointer);
                let matches_plane = match mode {
                    EdgePick::Snap(plane) => plane_matches(point, plane),
                    EdgePick::Erase | EdgePick::Bevel => true,
                };
                if distance <= EDGE_PICK_RADIUS && matches_plane {
                    hits.push(EdgeHit {
                        edge,
                        point,
                        pixel,
                        distance,
                        endpoint: false,
                    });
                }
            }
        }
        hits.sort_unstable_by(|a, b| {
            b.endpoint
                .cmp(&a.endpoint)
                .then_with(|| a.distance.total_cmp(&b.distance))
                .then_with(|| {
                    (a.point - cursor.frame.eye_position)
                        .length_squared()
                        .total_cmp(&(b.point - cursor.frame.eye_position).length_squared())
                })
        });
        hits.into_iter()
            .find(|candidate| self.visible_at(cursor, candidate.point, candidate.pixel))
    }

    fn visible_at(&self, cursor: CursorProjection, point: Vec3, pixel: Pos2) -> bool {
        let ray = cursor.frame.ray(cursor.rect, pixel);
        let depth = (point - ray.origin).dot(ray.direction);
        self.first_hit(ray)
            .is_none_or(|(surface, _)| depth <= surface + (depth.abs() * 0.00002).max(0.0001))
    }

    fn erase_id<'a>(&self, edge: &'a Edge) -> Option<&'a str> {
        edge.id.as_deref().or_else(|| {
            edge.object
                .as_deref()
                .filter(|id| self.groups.contains(*id))
        })
    }

    fn erase_target(&self, cursor: CursorProjection) -> Option<(&str, Option<&str>)> {
        if let Some(hit) = self.edge_at(cursor, EdgePick::Erase) {
            return self
                .erase_id(hit.edge)
                .map(|id| (id, hit.edge.curve.as_deref()));
        }
        self.guide_at(cursor, None, true)
            .and_then(|hit| hit.guide.id.as_deref())
            .or_else(|| {
                self.first_hit(cursor.ray()).and_then(|(_, triangle)| {
                    triangle
                        .object
                        .as_deref()
                        .filter(|id| self.groups.contains(*id))
                })
            })
            .map(|id| (id, None))
    }

    fn guide_at(
        &self,
        cursor: CursorProjection,
        plane: Option<ConstructionPoint>,
        erasable_only: bool,
    ) -> Option<GuideHit<'_>> {
        self.guides
            .iter()
            .filter(|guide| !erasable_only || guide.id.is_some())
            .filter_map(|guide| guide.hit(cursor, self.bounds))
            .filter(|hit| plane_matches(hit.point, plane))
            .min_by(|a, b| a.distance.total_cmp(&b.distance))
    }

    pub(super) fn has_annotations(&self) -> bool {
        !self.dimensions.is_empty()
            || !self.text_labels.is_empty()
            || !self.section_frames.is_empty()
    }

    pub(super) fn draw_annotations(&self, painter: &egui::Painter, frame: Frame, rect: Rect) {
        let ink = INK.gamma_multiply(0.88);
        let line = Stroke::new(1.0_f32, ink);
        for section in &self.section_frames {
            let normal = Vec3::from_array(section.normal).normalize_or_zero();
            if normal.length_squared() < 0.1 {
                continue;
            }
            if section.active && frame.eye.dot(normal).abs() > 0.995 {
                self.draw_aligned_section(painter, frame, rect, &section.symbol, line);
                continue;
            }
            let color = if section.active {
                MARKER
            } else {
                INK.gamma_multiply(0.55)
            };
            section_frame(
                painter,
                frame,
                rect,
                Vec3::from_array(section.point),
                normal,
                (self.bounds.radius() * 0.42).max(0.3),
                Stroke::new(1.0_f32, color),
                &section.symbol,
            );
        }
        for dimension in &self.dimensions {
            let [a, b] = dimension.anchors.map(Vec3::from_array);
            let [start, end] = dimension.line.map(Vec3::from_array);
            for points in [[a, start], [b, end], [start, end]] {
                draw_path(painter, frame, rect, points, false, line);
            }
            if let (Some(start), Some(end)) = (frame.screen(rect, start), frame.screen(rect, end)) {
                let screen = end - start;
                if screen.length_sq() < 1.0 {
                    continue;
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
                let upright = if along.x < -0.001 || (along.x.abs() < 0.001 && along.y > 0.0) {
                    -along
                } else {
                    along
                };
                let center = start.lerp(end, 0.5) - upright.rot90() * 11.0;
                let layout = painter.layout_no_wrap(
                    dimension.label.clone(),
                    egui::FontId::proportional(14.0),
                    ink,
                );
                let origin = center - layout.size() * 0.5;
                painter.add(
                    egui::epaint::TextShape::new(origin, layout, ink)
                        .with_angle_and_anchor(upright.angle(), egui::Align2::CENTER_CENTER),
                );
            }
        }
        for label in &self.text_labels {
            let anchor = Vec3::from_array(label.anchor);
            let at = Vec3::from_array(label.position);
            draw_path(painter, frame, rect, [anchor, at], false, line);
            if let Some(pixel) = frame.screen(rect, anchor) {
                painter.circle_filled(pixel, 2.5, ink);
            }
            if let Some(pixel) = frame.screen(rect, at) {
                let to_left = frame
                    .screen(rect, anchor)
                    .is_some_and(|origin| origin.x > pixel.x);
                let edge = if to_left {
                    egui::Align2::RIGHT_BOTTOM
                } else {
                    egui::Align2::LEFT_BOTTOM
                };
                let shift = Vec2::new(if to_left { -5.0 } else { 5.0 }, -4.0);
                painter.text(
                    pixel + shift + Vec2::splat(1.0),
                    edge,
                    &label.text,
                    egui::FontId::proportional(14.0),
                    Color32::WHITE,
                );
                painter.text(
                    pixel + shift,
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
        let mut content = Rect::NOTHING;
        for point in self.bounds.offsets() {
            if let Some(pixel) = frame.screen(rect, self.bounds.center() + point) {
                content.extend_with(pixel);
            }
        }
        if !content.is_positive() || content.bottom() + 38.0 > rect.bottom() {
            return;
        }
        let y = content.bottom() + 13.0;
        let left = content.left().max(rect.left() + 16.0);
        let right = content.right().min(rect.right() - 16.0);
        painter.line_segment([Pos2::new(left, y), Pos2::new(right, y)], line);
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

    fn draw_guides(&self, painter: &egui::Painter, frame: Frame, rect: Rect) {
        for guide in &self.guides {
            guide.draw(painter, frame, rect, self.bounds, guide_stroke());
        }
    }

    fn draw_outlines<'a>(
        &self,
        painter: &egui::Painter,
        frame: Frame,
        rect: Rect,
        objects: impl Iterator<Item = &'a str>,
        transform: impl Fn(Vec3) -> Vec3,
    ) {
        let stroke = Stroke::new(1.4_f32, MARKER.gamma_multiply(0.72));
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

    fn draw_extrude_preview(
        &self,
        painter: &egui::Painter,
        frame: Frame,
        rect: Rect,
        object: &str,
        start: ConstructionPoint,
        height: f32,
    ) {
        let lift = Vec3::from_array(start.normal) * height;
        let stroke = Stroke::new(1.5_f32, MARKER);
        for edge in self.line_segments.iter().filter(|edge| {
            !edge.soft
                && (edge.object.as_deref() == Some(object) || edge.id.as_deref() == Some(object))
        }) {
            let [a, b] = edge.points.map(Vec3::from_array);
            draw_path(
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
    Snap(Option<ConstructionPoint>),
    Erase,
    Bevel,
}

struct EdgeHit<'a> {
    edge: &'a Edge,
    point: Vec3,
    pixel: Pos2,
    distance: f32,
    endpoint: bool,
}

struct GuideHit<'a> {
    guide: &'a Guide,
    point: Vec3,
    distance: f32,
    edge: Option<[[f32; 3]; 2]>,
}

impl Guide {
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
                    let u = normal.any_orthonormal_vector() * radius;
                    let v = normal.cross(u);
                    let points: Vec<_> = radial_points(center, u, v, 48).collect();
                    for i in 0..points.len() {
                        draw_guide_segment(
                            painter,
                            frame,
                            rect,
                            [points[i], points[(i + 1) % points.len()]],
                            stroke,
                        );
                    }
                }
            }
        }
    }
}

#[derive(Default)]
struct EraseStroke {
    last: Option<Pos2>,
    ids: BTreeSet<String>,
    curves: BTreeSet<String>,
}

impl EraseStroke {
    fn update(
        &mut self,
        geometry: &Geometry,
        painter: &egui::Painter,
        frame: Frame,
        rect: Rect,
        pointer: Option<Pos2>,
        down: bool,
        press: Option<Pos2>,
        released: bool,
        clicked: bool,
    ) -> Vec<String> {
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
                    if let Some((id, curve)) = geometry.erase_target(CursorProjection {
                        frame,
                        rect,
                        pointer: point,
                    }) {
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
            return std::mem::take(&mut self.ids).into_iter().collect();
        }
        let hovered = if !down {
            pointer.and_then(|pointer| {
                geometry.erase_target(CursorProjection {
                    frame,
                    rect,
                    pointer,
                })
            })
        } else {
            None
        };
        if self.ids.is_empty() && hovered.is_none() {
            return Vec::new();
        }
        let stroke = Stroke::new(2.0_f32, MARKER);
        for edge in geometry.line_segments.iter().filter(|edge| !edge.soft) {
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
        for guide in &geometry.guides {
            if guide.id.as_deref().is_some_and(|id| {
                self.ids.contains(id) || hovered.is_some_and(|(hovered, _)| id == hovered)
            }) {
                guide.draw(painter, frame, rect, geometry.bounds, stroke);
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

fn world_axes(bounds: Bounds) -> Vec<Vertex> {
    let span = bounds.radius() * 3.0;
    [
        (Vec3::X, [0.76, 0.22, 0.18]),
        (Vec3::Y, [0.22, 0.58, 0.23]),
        (Vec3::Z, [0.18, 0.35, 0.78]),
    ]
    .into_iter()
    .flat_map(|(axis, rgb)| {
        [Vec3::ZERO, axis * span].map(|point| Vertex {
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
        self.pages.resize_with(current.len().div_ceil(per_page), || None);
        #[cfg(test)]
        TEST_USED_FACE_PAGES.with(|observed| observed.set(observed.get().max(self.pages.len())));
        for (i, (target, values)) in self.pages.iter_mut().zip(current.chunks(per_page)).enumerate() {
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
                bias: if depth_write_enabled {
                    wgpu::DepthBiasState {
                        constant: 1,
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
    member_buffer: wgpu::Buffer,
    empty_storage: wgpu::Buffer,
    members: preview::PreviewMembers,
    copies: u32,
    bind: wgpu::BindGroup,
    face_pipeline: Option<wgpu::RenderPipeline>,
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
    technical_lines: Option<DrawBuffer>,
    grid: Option<DrawBuffer>,
    axes: Option<DrawBuffer>,
}

impl Gpu {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat, allow_equal_strokes: bool) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("FORMO model"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("viewport.wgsl"),
                    "\n",
                    include_str!("viewport_edges.wgsl")
                )
                .into(),
            ),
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
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        // Both read-only shader arrays need a valid binding when their count is zero.
        let empty_storage = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("FORMO empty viewport storage"),
            size: std::mem::size_of::<placements::Pose>() as u64,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let placements = placements::Placements::new(&empty_storage);
        let bind = preview::bind_camera(
            device,
            &bind_layout,
            &uniform,
            &empty_storage,
            &placements.buffer,
        );
        let surfaces = SurfaceDraws::new(device);
        let shadows = shadow::Shadows::new(device, &bind_layout, &shader);
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("FORMO model"),
            bind_group_layouts: &[&bind_layout, &surfaces.layout, &shadows.layout],
            push_constant_ranges: &[],
        });
        let edges = edges::ModelEdges::new(device, format, &bind_layout, &shader, allow_equal_strokes);
        let model_pipelines = ModelPipelines { shader, layout, format };
        // Web warms this pipeline while the first document request is in flight.
        let face_pipeline = cfg!(target_arch = "wasm32").then(|| {
            model_pipelines.create(
                device, "vs_face", wgpu::PrimitiveTopology::TriangleList, true, true,
            )
        });
        let line_pipeline = model_pipelines.create(
            device, "vs_line", wgpu::PrimitiveTopology::LineList, false, true,
        );
        let backdrop_pipeline = model_pipelines.create(
            device, "vs_backdrop_solid", wgpu::PrimitiveTopology::TriangleList, false, false,
        );
        Self {
            model_pipelines,
            uniform,
            last_camera: None,
            bind_layout,
            member_buffer: empty_storage.clone(),
            empty_storage,
            members: Default::default(),
            copies: 1,
            bind,
            face_pipeline,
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
            technical_lines: None,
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
        self.prepare_model(device, queue, geometry, uniform, display, preview, None);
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
        let rebound = changed
            && self
                .placements
                .update(device, queue, base, geometry, &self.empty_storage);
        if rebound {
            self.bind = preview::bind_camera(
                device,
                &self.bind_layout,
                &self.uniform,
                &self.member_buffer,
                &self.placements.buffer,
            );
        }
        let alpha = display.alpha_rule();
        if replace_mesh || self.surface_alpha != alpha {
            let shared = cache
                .filter(|_| alpha != SurfaceAlpha::Xray)
                .and_then(|cache| cache.acquire(device, base));
            self.surfaces
                .upload(device, queue, base, self.draw_base.as_deref(), alpha, shared);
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
            if self.member_buffer != self.empty_storage {
                self.member_buffer = self.empty_storage.clone();
                self.bind = preview::bind_camera(
                    device,
                    &self.bind_layout,
                    &self.uniform,
                    &self.member_buffer,
                    &self.placements.buffer,
                );
            }
        }
        if let Some(preview) = preview {
            if self.members.prepare(geometry, &preview.ids, preview.copy) {
                let bytes = self.members.bytes();
                if self.member_buffer == self.empty_storage
                    || self.member_buffer.size() < bytes.len() as u64
                {
                    self.member_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("FORMO preview membership"),
                        size: bytes.len() as u64,
                        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                    self.bind = preview::bind_camera(
                        device,
                        &self.bind_layout,
                        &self.uniform,
                        &self.member_buffer,
                        &self.placements.buffer,
                    );
                }
                queue.write_buffer(&self.member_buffer, 0, bytes);
            }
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
                        device, "vs_face_shared", wgpu::PrimitiveTopology::TriangleList, true, true,
                    )
                });
            } else if self.surfaces.has_opaque_batches() {
                self.face_pipeline.get_or_insert_with(|| {
                    self.model_pipelines.create(
                        device, "vs_face", wgpu::PrimitiveTopology::TriangleList, true, true,
                    )
                });
            }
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
                    device, "vs_backdrop", wgpu::PrimitiveTopology::TriangleList, false, false,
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
                self.gradient_backdrop_pipeline.as_ref().expect("prepared gradient backdrop")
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
            if self.surfaces.has_translucent_batches() {
                render.set_pipeline(
                    self.transparent_pipeline
                        .as_ref()
                        .expect("prepared translucent face pipeline"),
                );
                self.bind_scene(render);
                self.surfaces.draw_translucent(render, self.copies);
            }
        }
        self.edges.draw(render, &self.bind, self.copies);
        if let Some(lines) = &self.technical_lines {
            render.set_pipeline(&self.line_pipeline);
            self.bind_scene(render);
            lines.draw_range(render, 0..lines.len, self.copies);
        }
    }
}

fn paint_scene(
    slot: usize,
    #[cfg(debug_assertions)] paint_count: Option<Arc<std::sync::atomic::AtomicUsize>>,
    painter: &egui::Painter,
    canvas: Rect,
    rect: Rect,
    geometry: &Arc<Geometry>,
    watermarks: &Arc<WatermarkSet>,
    uniform: Uniform,
    display: DisplayOptions,
    photo: Option<&PhotoBackdrop>,
    preview: Option<&TransformPreview>,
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
                #[cfg(debug_assertions)]
                paint_count,
                geometry: Arc::clone(geometry),
                preview: preview.cloned(),
                uniform,
                rect,
                display,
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
    #[cfg(debug_assertions)]
    paint_count: Option<Arc<std::sync::atomic::AtomicUsize>>,
    geometry: Arc<Geometry>,
    preview: Option<TransformPreview>,
    uniform: Uniform,
    rect: Rect,
    display: DisplayOptions,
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

    fn pane(&mut self, slot: usize, device: &wgpu::Device) -> (&mut Gpu, &mut shared_faces::DeviceFaces) {
        let format = self.format;
        let allow_equal_strokes = self.allow_equal_strokes;
        let gpu = self.panes[slot].get_or_insert_with(|| Gpu::new(device, format, allow_equal_strokes));
        (gpu, &mut self.shared_faces)
    }
}

impl egui_wgpu::CallbackTrait for Paint {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen: &egui_wgpu::ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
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
        );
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
        #[cfg(debug_assertions)]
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
            rectangle_corners(vertical, Vec3::new(4.0, 1.0, 2.0)),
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
            slot: 1,
            locked: false,
            pane_watermarks: None,
            #[cfg(debug_assertions)]
            paint_count: None,
            geometry,
            camera,
            photo: None,
            chinese: false,
            axis_lock: None,
            drag_origin: None,
            drag_pivot: None,
            last_middle_click: None,
            wheel_focus: None,
            eraser: EraseStroke::default(),
            box_start: None,
            scale_drag: None,
            ignore_model_release: false,
            scale_cage_cache: None,
            last_rect: rect,
            display: DisplayOptions::default(),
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
                                    ViewportTool::Erase,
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
            slot: 1,
            locked: false,
            pane_watermarks: None,
            #[cfg(debug_assertions)]
            paint_count: None,
            geometry,
            camera,
            photo: None,
            chinese: false,
            axis_lock: None,
            drag_origin: None,
            drag_pivot: None,
            last_middle_click: None,
            wheel_focus: None,
            eraser: EraseStroke::default(),
            box_start: None,
            scale_drag: None,
            ignore_model_release: false,
            scale_cage_cache: None,
            last_rect: canvas,
            display: DisplayOptions::default(),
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
                camera.zoom_about(factor, Some(focus));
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
        Viewport {
            slot: 1,
            locked: false,
            pane_watermarks: None,
            #[cfg(debug_assertions)]
            paint_count: None,
            geometry: Arc::new(Geometry::default()),
            camera: Camera::default(),
            photo: None,
            chinese: false,
            axis_lock: None,
            drag_origin: None,
            drag_pivot: None,
            last_middle_click: None,
            wheel_focus: None,
            eraser: EraseStroke::default(),
            box_start: None,
            scale_drag: None,
            ignore_model_release: false,
            scale_cage_cache: None,
            last_rect: canvas,
            display: DisplayOptions::default(),
            length_format: LengthFormat::default(),
            capture: None,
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
        let anchor = drag.drag_anchor.unwrap().1;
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
        let rotate = ViewportTool::Rotate {
            center: Some(center),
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
        assert!(!rotation.copy && rotation.matrix.is_finite());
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
            mask: [true, false, false],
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

        let cube_center = Pos2::new(738.0, 53.0);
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
