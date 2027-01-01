use eframe::egui::{self, Context, Key, Vec2};
use glam::Vec3;
use serde_json::{Value, json};

use super::Workbench;
use crate::chrome;
use crate::sketch::{ArcChord, InferenceOptions, SketchMode};
use crate::viewport::{
    ConstructionPoint, OffsetReference, ScaleGrip, TransformPreview, ViewportResponse, ViewportTool,
};

#[path = "tool_values.rs"]
mod tool_values;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Tool {
    Select,
    Line,
    Rectangle,
    Circle,
    GuideCircle,
    Polygon,
    Arc,
    RotatedRectangle,
    TwoPointArc,
    CenterArc,
    Pie,
    Protractor,
    Freehand,
    ChangeAxes,
    Extrude,
    Move,
    Rotate,
    Scale,
    Flip,
    Offset,
    Bevel,
    Erase,
    Paint,
    Tape,
    GuidePoint,
    Orbit,
    Pan,
    Zoom,
    ZoomWindow,
}

impl Tool {
    pub(super) const RAIL: [Self; 8] = [
        Self::Select,
        Self::Line,
        Self::Rectangle,
        Self::Extrude,
        Self::Move,
        Self::Rotate,
        Self::Tape,
        Self::Orbit,
    ];

    fn info(
        self,
    ) -> (
        &'static str,
        &'static str,
        &'static str,
        Option<(Key, &'static str)>,
    ) {
        use Key::*;
        match self {
            Self::Select => ("Select", "选择", "select", Some((Space, "Space"))),
            Self::Line => ("Line", "直线", "line", Some((L, "L"))),
            Self::Rectangle => ("Rectangle", "矩形", "rectangle", Some((R, "R"))),
            Self::GuideCircle => ("Guide Circle", "辅助圆", "guide_circle", None),
            Self::Circle => ("Circle", "圆", "circle", Some((C, "C"))),
            Self::Polygon => ("Polygon", "多边形", "polygon", None),
            Self::Arc => ("3-Point Arc", "三点圆弧", "arc3", Some((J, "J"))),
            Self::RotatedRectangle => ("Rotated Rectangle", "旋转矩形", "rotated_rect", None),
            Self::TwoPointArc => ("2-Point Arc", "两点圆弧", "arc", None),
            Self::CenterArc => ("Center Arc", "圆心弧", "center_arc", None),
            Self::Pie => ("Pie", "扇形", "pie", None),
            Self::Protractor => ("Protractor", "量角器", "protractor", None),
            Self::Freehand => ("Freehand", "自由线", "freehand", None),
            Self::ChangeAxes => ("Change Axes", "调整绘图轴", "axes", None),
            Self::Extrude => ("Push/Pull", "推拉", "pushpull", Some((P, "P"))),
            Self::Move => ("Move", "移动", "move", Some((M, "M"))),
            Self::Rotate => ("Rotate", "旋转", "rotate", Some((Q, "Q"))),
            Self::Scale => ("Scale", "缩放", "scale", Some((S, "S"))),
            Self::Flip => ("Flip", "翻转", "flip", None),
            Self::Offset => ("Offset", "偏移", "offset", Some((F, "F"))),
            Self::Bevel => ("Bevel & Fillet", "倒角与圆角", "fillet", None),
            Self::Erase => ("Eraser", "橡皮擦", "eraser", Some((E, "E"))),
            Self::Paint => ("Paint", "材质", "paint", Some((B, "B"))),
            Self::Tape => ("Measure", "测量", "tape", Some((T, "T"))),
            Self::GuidePoint => ("Guide Point", "辅助点", "guide_point", None),
            Self::Orbit => ("Orbit", "环绕", "orbit", Some((O, "O"))),
            Self::Zoom => ("Zoom", "视图缩放", "zoom", Some((Z, "Z"))),
            Self::ZoomWindow => ("Zoom Window", "窗口缩放", "zoom_window", None),
            Self::Pan => ("Pan", "平移", "pan", Some((H, "H"))),
        }
    }

    pub(super) fn label(self, chinese: bool) -> &'static str {
        let (english, chinese_label, ..) = self.info();
        if chinese { chinese_label } else { english }
    }

    pub(super) fn icon(self) -> &'static str {
        self.info().2
    }

    pub(super) fn shortcut_key(self) -> Option<Key> {
        self.info().3.map(|(key, _)| key)
    }

    pub(super) fn sketch_mode(self) -> Option<SketchMode> {
        Some(match self {
            Self::RotatedRectangle => SketchMode::RotatedRectangle,
            Self::TwoPointArc => SketchMode::TwoPointArc,
            Self::CenterArc => SketchMode::CenterArc,
            Self::Pie => SketchMode::Pie,
            Self::Protractor => SketchMode::Protractor,
            Self::ChangeAxes => SketchMode::Axes,
            _ => return None,
        })
    }
}

#[path = "drawing_plane.rs"]
mod drawing_plane;
pub(super) use drawing_plane::DrawingPlane;
#[cfg(not(target_arch = "wasm32"))]
#[path = "rotated_support.rs"]
mod rotated_support;

/// A face, edge or scale cage slot is local to the supplying document
/// and revision. The command layer rechecks topology handles for subelements.
pub(super) struct LocalEdit {
    session: String,
    revision: String,
    id: String,
    index: usize,
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) enum RotationTarget {
    Parts(RotationSelection),
    Image(Vec<super::reference_image::SelectedReference>),
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) struct RotationSelection {
    session: String,
    revision: String,
    part: std::sync::Arc<crate::viewport::PartSelection>,
}

/// A drawing support is temporary, and must never become a preselection
/// for the next tool if the user cancels or interrupts the drawing.
#[cfg(not(target_arch = "wasm32"))]
struct DrawingSupport {
    id: String,
    index: usize,
    rows: super::actions::RowTargets,
}

#[cfg(not(target_arch = "wasm32"))]
impl DrawingSupport {
    fn capture(app: &Workbench, id: String, index: usize) -> Box<Self> {
        Box::new(Self { id, index, rows: super::actions::RowTargets::capture(app) })
    }
}

/// A border snap can also be used as a reference for a separate rectangle.
/// Resolve the choice from the final drawing plane and center mode.
pub(super) struct RectangleBinding {
    #[cfg(not(target_arch = "wasm32"))]
    source: Option<Box<DrawingSupport>>,
    support: [f64; 3],
    inward: Option<Vec3>,
}

impl RectangleBinding {
    fn on_support(&self, start: crate::viewport::PlaneAnchor) -> bool {
        let a = glam::DVec3::from(self.support);
        let b = glam::DVec3::from(start.normal);
        a.cross(b).length_squared() < 1e-24
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn on_border(&self, start: crate::viewport::PlaneAnchor, center: bool) -> bool {
        self.inward.is_some() && !center && self.on_support(start)
    }

    #[cfg(any(test, not(target_arch = "wasm32")))]
    fn divides(&self, start: crate::viewport::PlaneAnchor, end: [f64; 3], center: bool) -> bool {
        self.on_support(start) && self.inward.is_none_or(|inward| {
            !center && inward.as_dvec3().dot(glam::DVec3::from(end) - glam::DVec3::from(start.position)) > 0.
        })
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
pub(super) struct RectangleInput {
    start: crate::viewport::PlaneAnchor,
    cursor: [f64; 3],
    size: [f64; 2],
    centered: bool,
    square: bool,
    live_side: Option<usize>,
    inset: Option<(String, usize)>,
}

#[cfg(not(target_arch = "wasm32"))]
impl RectangleInput {
    fn dimensions(corners: [[f64; 3]; 4]) -> [f64; 2] {
        [1, 3].map(|i| glam::DVec3::from(corners[0]).distance(glam::DVec3::from(corners[i])))
    }
}

#[derive(Clone)]
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(super) struct SegmentInput {
    #[cfg(not(target_arch = "wasm32"))]
    pub division: Option<crate::viewport::DivisionSource>,
    pub origin: [f32; 3],
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub eye: [f32; 3],
    pub closed: bool,
    pub pointer: Option<egui::Pos2>,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
pub(super) enum ScaleTarget {
    Object(String),
    Pictures(Vec<String>),
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
pub(super) struct ScaleInput {
    pub target: ScaleTarget,
    pub grip: ScaleGrip,
    pub uniform: bool,
    pub spans: [f64; 3],
    pub original_scale: [f64; 3],
}

#[derive(Clone)]
pub(super) enum DrawnProfile {
    #[cfg(not(target_arch = "wasm32"))]
    Scale(Box<ScaleInput>),
    #[cfg(not(target_arch = "wasm32"))]
    Terrain { contours: bool, size: f64 },
    #[cfg(not(target_arch = "wasm32"))]
    Motion {
        ids: Vec<String>,
        tool: Tool,
        amount: f64,
        move_base: Option<[f64; 3]>,
        linked: bool,
    },
    Pull(f64),
    Segment(SegmentInput),
    #[cfg(not(target_arch = "wasm32"))]
    Fillet {
        corner: Box<crate::viewport::ArcCornerPick>,
        keep_stubs: bool,
    },
    #[cfg(not(target_arch = "wasm32"))]
    Rectangle(Box<RectangleInput>),
    Circle(f64),
    Polygon(f64),
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    TwoPointArc {
        chord: ArcChord,
        bulge: f64,
        #[cfg(not(target_arch = "wasm32"))]
        surface: Option<String>,
    },
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) struct LineCutStart {
    session: String,
    base: String,
    preselected: bool,
    pick: crate::viewport::CutPick,
}

#[path = "section_motion.rs"]
mod section_motion;

#[derive(Default)]
pub(super) enum Gesture {
    #[default]
    Idle,
    Drawing(crate::viewport::PlaneAnchor, Option<RectangleBinding>),
    Arc {
        start: ConstructionPoint,
        through: Option<[f32; 3]>,
    },
    ChangeAxes {
        source: LocalEdit,
        instances: Option<usize>,
        origin: crate::viewport::PlaneAnchor,
        red: Option<[f64; 3]>,
    },
    Sketch {
        start: ConstructionPoint,
        second: Option<[f32; 3]>,
    },
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Inset {
        preselected: bool,
        source: LocalEdit,
        points: Vec<ConstructionPoint>,
    },
    Line {
        points: Vec<ConstructionPoint>,
        owner: Option<String>,
        #[cfg(not(target_arch = "wasm32"))]
        candidate: Option<Box<LineCutStart>>,
        // An endpoint left by a committed seam is already an undo step.
        traced: Option<String>,
    },
    #[cfg(not(target_arch = "wasm32"))]
    Cut {
        session: String,
        base: String,
        preselected: bool,
        start: ConstructionPoint,
        pick: crate::viewport::CutPick,
    },
    Measure {
        start: [f32; 3],
        from_point: bool,
        end: Option<[f32; 3]>,
    },
    TapeGuide {
        source: [[f32; 3]; 2],
        start: [f32; 3],
    },
    Move {
        ids: Vec<String>,
        anchor: ConstructionPoint,
    },
    // Pending only. A failed request never advances the repeat distance.
    ScaleCommitted,
    OffsetCommitted(f64),
    #[cfg(not(target_arch = "wasm32"))]
    ReferenceUnlocked(String),
    #[cfg(not(target_arch = "wasm32"))]
    PictureReleased(std::collections::HashSet<String>),
    ProfileCommitted(DrawnProfile, Option<usize>),
    CopyCommitted(super::ArraySeed),
    PickLinked,
    MoveLinked {
        source: LocalEdit,
        grip: crate::viewport::LinkedGrip,
    },
    MoveGuide {
        source: LocalEdit,
        grip: crate::viewport::LinkedGrip,
    },
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    MoveReference {
        grip: crate::viewport::LinkedGrip,
        revision: String,
    },
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    MoveSection {
        motion: Box<section_motion::Motion>,
        grip: crate::viewport::LinkedGrip,
    },
    MoveBoundary {
        source: LocalEdit,
        grip: crate::viewport::BoundaryGrip,
    },
    Rotate {
        section: Option<Box<section_motion::Motion>>,
        ids: Vec<String>,
        center: crate::viewport::PlaneAnchor,
        arm: Option<[f64; 3]>,
        preview_angle: Option<f64>,
        outline: Option<Vec<[Vec3; 2]>>,
        #[cfg(not(target_arch = "wasm32"))]
        selection: Option<RotationTarget>,
        #[cfg(not(target_arch = "wasm32"))]
        rows: Option<Box<super::actions::RowTargets>>,
    },
    Scale {
        grip: ScaleGrip,
        source: Option<LocalEdit>,
        #[cfg(not(target_arch = "wasm32"))]
        image: Option<Vec<super::reference_image::SelectedReference>>,
    },
    Offset {
        id: String,
        reference: OffsetReference,
        source: Option<LocalEdit>,
        #[cfg(not(target_arch = "wasm32"))]
        path: Vec<String>,
    },
    Extrude {
        id: String,
        anchor: ConstructionPoint,
        region: Option<u16>,
        source: Option<LocalEdit>,
        #[cfg(not(target_arch = "wasm32"))]
        stop: Option<formo_api::PullStop>,
        #[cfg(not(target_arch = "wasm32"))]
        levels: Vec<formo_api::PullLevel>,
    },
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum TapeMode {
    #[default]
    Lines,
    Points,
    Distance,
}

impl TapeMode {
    fn next(self) -> Self {
        match self {
            Self::Lines => Self::Points,
            Self::Points => Self::Distance,
            Self::Distance => Self::Lines,
        }
    }

    pub(super) fn guides(self) -> bool {
        self != Self::Distance
    }
}

impl Gesture {
    pub(super) fn linked(&self) -> bool {
        matches!(self, Self::PickLinked | Self::MoveLinked { .. })
    }

    pub(super) fn moving_freely(&self) -> bool {
        matches!(
            self,
            Self::Move { .. } | Self::MoveLinked { .. } | Self::MoveGuide { .. } | Self::MoveSection { .. } | Self::MoveReference { .. }
        )
    }

    pub(super) fn drawing_line(&self) -> bool {
        match self {
            Self::Line { .. } | Self::Inset { .. } => true,
            #[cfg(not(target_arch = "wasm32"))]
            Self::Cut { .. } => true,
            _ => false,
        }
    }

    fn matches_selection(&self, app: &Workbench) -> bool {
        let selected = app.selected.as_slice();
        match self {
            Self::MoveGuide { .. } => selected.is_empty(),
            // The support was picked on a visible face. An unchanged hidden
            // outliner row belongs to the saved selection, never to the edit.
            #[cfg(not(target_arch = "wasm32"))]
            Self::Drawing(
                _,
                Some(RectangleBinding {
                    source: Some(source),
                    ..
                }),
            ) => source.rows.same_drawing_selection(app),
            Self::ChangeAxes { source, .. }
            | Self::Scale {
                source: Some(source),
                ..
            }
            | Self::MoveLinked { source, .. }
            | Self::MoveBoundary { source, .. }
            | Self::Inset {
                source,
                preselected: true,
                ..
            } => selected == std::slice::from_ref(&source.id),
            Self::Inset {
                preselected: false, ..
            } => selected.is_empty(),
            #[cfg(not(target_arch = "wasm32"))]
            Self::Cut {
                preselected, pick, ..
            } => {
                if *preselected {
                    selected == std::slice::from_ref(&pick.owner)
                } else {
                    selected.is_empty()
                }
            }
            Self::Move { ids, .. } | Self::Rotate { ids, .. } => ids == selected && !ids.is_empty(),
            Self::Line {
                owner: Some(id), ..
            }
            | Self::Extrude { id, .. }
            | Self::Offset { id, .. } => selected == std::slice::from_ref(id),
            _ => true,
        }
    }
}

impl Workbench {
    pub(super) fn drawing_panel(&mut self, ui: &mut egui::Ui) {
        use super::Action;
        ui.add_space(14.0);
        ui.label(egui::RichText::new(self.t("Drawing and Snapping", "绘制与捕捉")).size(22.0));
        ui.label(self.tool.label(self.chinese));
        ui.add_space(12.0);
        ui.label(self.t("Arcs", "圆弧"));
        egui::Grid::new("drawing arcs")
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                for (index, tool) in [Tool::TwoPointArc, Tool::Arc, Tool::CenterArc, Tool::Pie].into_iter().enumerate() {
                    let label = tool.label(self.chinese);
                    let clicked = ui.allocate_ui(Vec2::new(116.0, 36.0), |ui| {
                        ui.set_width(116.0);
                        chrome::menu_row(ui, label, "", self.tool == tool, !self.busy).clicked()
                    }).inner;
                    if clicked {
                        self.run(ui.ctx(), Action::Tool(tool));
                    }
                    if index % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
        ui.add_space(12.0);
        ui.separator();
        ui.add_space(12.0);
        ui.label(self.t("Inference points", "捕捉点"));
        let mut options = InferenceOptions::read(ui);
        for (active, label) in [
            (&mut options.endpoint, self.t("Endpoint", "端点")),
            (&mut options.midpoint, self.t("Midpoint", "中点")),
            (&mut options.intersection, self.t("Intersection", "交点")),
            (&mut options.edge, self.t("On edge", "边上")),
            (&mut options.face_center, self.t("Face center", "面中心")),
            (&mut options.circle_center, self.t("Circle center", "圆心")),
            (&mut options.origin, self.t("Origin", "原点")),
        ] {
            ui.add_space(7.0);
            ui.checkbox(active, label);
        }
        options.write(ui);
    }

    pub(super) fn view_tool(
        tool: Tool,
        gesture: &Gesture,
        sides: usize,
        alternate: bool,
        scale_uniform: bool,
    ) -> ViewportTool<'_> {
        match (tool, gesture) {
            (Tool::Select | Tool::Bevel, _) => ViewportTool::Select,
            (Tool::Line, gesture) => {
                let (points, divide): (&[_], _) = match gesture {
                    #[cfg(not(target_arch = "wasm32"))]
                    Gesture::Line { points, candidate: Some(c), .. } => (
                        points.as_slice(), Some(crate::viewport::LineDivision::Automatic(&c.pick.owner)),
                    ),
                    Gesture::Line { points, .. } | Gesture::Inset { points, .. } => {
                        (points.as_slice(), None)
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    Gesture::Cut { start, pick, .. } => {
                        (std::slice::from_ref(start), Some(crate::viewport::LineDivision::Explicit(&pick.owner)))
                    }
                    _ => (&[], None),
                };
                ViewportTool::Line {
                    outline: if matches!(gesture, Gesture::Inset { .. }) {
                        points
                    } else {
                        &[]
                    },
                    divide,
                    start: points.last().copied(),
                    close: (points.len() >= 3).then(|| points[0].position),
                }
            }
            (Tool::Rectangle | Tool::Circle | Tool::GuideCircle | Tool::Polygon, gesture) => {
                let anchor = match gesture {
                    Gesture::Drawing(point, _) => Some(*point),
                    _ => None,
                };
                if tool == Tool::Rectangle {
                    ViewportTool::Rectangle(anchor)
                } else if tool == Tool::GuideCircle || tool == Tool::Circle && alternate {
                    ViewportTool::GuideCircle(anchor.map(crate::viewport::PlaneAnchor::display))
                } else if tool == Tool::Circle && sides == 24 {
                    ViewportTool::Circle(anchor.map(crate::viewport::PlaneAnchor::display))
                } else {
                    ViewportTool::Polygon {
                        center: anchor.map(crate::viewport::PlaneAnchor::display),
                        sides,
                    }
                }
            }
            (Tool::Tape, Gesture::TapeGuide { start, source }) => ViewportTool::TapeGuide {
                start: *start,
                source: *source,
            },
            (Tool::Tape, Gesture::Measure { start, end, .. }) => ViewportTool::Tape {
                start: Some(*start),
                end: *end,
            },
            (Tool::Tape, _) => ViewportTool::Tape {
                start: None,
                end: None,
            },
            (Tool::GuidePoint, _) => ViewportTool::GuidePoint,
            (Tool::Freehand, _) => ViewportTool::Freehand,
            (Tool::Arc, Gesture::Arc { start, through }) => ViewportTool::Arc {
                start: Some(*start),
                through: *through,
                segments: sides,
            },
            (Tool::Arc, _) => ViewportTool::Arc {
                start: None,
                through: None,
                segments: sides,
            },
            (Tool::RotatedRectangle | Tool::TwoPointArc | Tool::CenterArc | Tool::Pie
                | Tool::Protractor | Tool::ChangeAxes, gesture) => {
                let (start, second) = match gesture {
                    Gesture::ChangeAxes { origin, red, .. } => {
                        (Some(origin.display()), red.map(|p| p.map(|v| v as f32)))
                    }
                    Gesture::Sketch { start, second } => (Some(*start), *second),
                    _ => (None, None),
                };
                ViewportTool::Sketch {
                    mode: tool.sketch_mode().expect("sketch tool"),
                    start,
                    second,
                    segments: sides,
                }
            }
            (Tool::Move, Gesture::MoveReference { grip, .. }) => ViewportTool::Move(Some(grip.anchor.display())),
            (Tool::Move, Gesture::PickLinked) => ViewportTool::MoveLinked(None),
            (Tool::Move, Gesture::MoveLinked { grip, .. } | Gesture::MoveGuide { grip, .. } | Gesture::MoveSection { grip, .. }) => {
                ViewportTool::MoveLinked(Some(grip))
            }
            (Tool::Move, Gesture::Move { anchor, .. }) => ViewportTool::Move(Some(*anchor)),
            (Tool::Move, Gesture::MoveBoundary { grip, .. }) => ViewportTool::MoveBoundary(grip),
            (Tool::Move, _) => ViewportTool::Move(None),
            (Tool::Rotate, Gesture::Rotate { center, arm, .. }) => ViewportTool::Rotate {
                center: Some(*center),
                arm: *arm,
            },
            (Tool::Rotate, _) => ViewportTool::Rotate {
                center: None,
                arm: None,
            },
            (Tool::Scale, gesture) => ViewportTool::Scale {
                grip: match gesture {
                    Gesture::Scale { grip, .. } => Some(*grip),
                    _ => None,
                },
                about_center: alternate,
                uniform: scale_uniform,
            },
            (Tool::Flip, _) => ViewportTool::Flip(None),
            (Tool::Offset, Gesture::Offset { reference, .. }) => ViewportTool::Offset {
                reference: Some(*reference),
            },
            (Tool::Offset, _) => ViewportTool::Offset { reference: None },
            (Tool::Extrude, Gesture::Extrude {
                id, anchor, region,
                #[cfg(not(target_arch = "wasm32"))]
                stop,
                #[cfg(not(target_arch = "wasm32"))]
                levels,
                ..
            }) => ViewportTool::Extrude {
                face: Some(crate::viewport::PullPreview {
                    object: id,
                    start: *anchor,
                    region: *region,
                    #[cfg(not(target_arch = "wasm32"))]
                    stop: *stop,
                    #[cfg(not(target_arch = "wasm32"))]
                    levels,
                }),
            },
            (Tool::Extrude, _) => ViewportTool::Extrude { face: None },
            (Tool::Erase, _) => ViewportTool::Erase(&[]),
            (Tool::Paint, _) => ViewportTool::Paint,
            (Tool::Orbit, _) => ViewportTool::Orbit,
            (Tool::Pan, _) => ViewportTool::Pan,
            (Tool::Zoom, _) => ViewportTool::Zoom,
            (Tool::ZoomWindow, _) => ViewportTool::ZoomWindow,
        }
    }

    pub(super) fn accept_viewport(&mut self, ctx: &Context, response: ViewportResponse) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.plugin_tool_active() {
            self.plugin_pointer(ctx, response);
            return;
        }
        if self.follow_me.is_some() {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.walkthrough.open() {
            return;
        }
        if self.join_segments.open || self.part_copy_blocked {
            return;
        }
        if self.confirm.is_some() || self.tools_open || self.dialog.is_some() {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.tracing_path() { return; }
        if self.reference_image.active() {
            if !self.busy { self.accept_reference_image(ctx, &response); }
            return;
        }
        if self.north.active {
            if !self.busy { self.accept_north(ctx, &response); }
            return;
        }
        if self.tool == Tool::Freehand {
            if !response.freehand.is_empty() {
                self.edit_gesture(ctx, json!({"op":"draw_curve", "points":response.freehand}), Gesture::Idle);
            }
            return;
        }
        if self.busy {
            if self.tool != Tool::Select || self.precise_scale.is_some() || self.solid_tools.is_open()
                || self.texture_position.open()
            {
                return;
            }
            let modifiers = response.selection_modifiers;
            if let Some(hits) = response.box_hits {
                self.select(hits, modifiers);
            } else if response.clicked {
                self.select_picked_entity(response.object, modifiers);
            }
            return;
        }
        if response.clicked {
            if matches!(self.tool, Tool::Move | Tool::Rotate) {
                self.last_drawing = None;
            }
            self.confirmed_value = None;
        }
        if self.precise_scale_viewport(&response) {
            return;
        }
        if self.accept_solid_viewport(ctx, &response) {
            return;
        }
        if self.texture_position_viewport(ctx, &response) {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.accept_terrain_placement(ctx, &response) {
            return;
        }
        if self.accept_annotation_placement(ctx, &response)
            || self.accept_component_placement(ctx, &response)
            || self.accept_solid_text_placement(ctx, &response)
        {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.gesture.section_motion().is_some_and(|motion| !motion.valid(self)) {
            self.cancel_transform();
            self.error = Some(self.t("Pick the section again.", "请重新选取剖面。").into());
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.grab_reference(ctx, &response) { return; }
        #[cfg(not(target_arch = "wasm32"))]
        if self.grab_section(ctx, &response) { return; }
        #[cfg(not(target_arch = "wasm32"))]
        if response.clicked && let Some(turn) = response.move_turn {
            if !self.objects.iter().any(|o| o.id == turn.id && o.editable && !o.hidden && !o.locked) {
                return;
            }
            let copy = self.alternate_mode;
            self.set_tool(Tool::Rotate);
            self.rotating_from_move = true;
            self.alternate_mode = copy;
            self.selected = vec![turn.id];
            self.gesture = Gesture::Rotate {
                section: None,
                ids: self.selected.clone(),
                rows: self.rotation_rows(),
                center: turn.center,
                arm: Some(turn.arm),
                preview_angle: None,
                outline: None,
                selection: None,
            };
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.accept_leader(ctx, &response) {
            return;
        }
        if self.tool == Tool::Bevel {
            self.accept_bevel(ctx, response);
            return;
        }
        if self.paste_pending {
            #[cfg(not(target_arch = "wasm32"))]
            if self.is_native() {
                self.place_native_clip(ctx, &response);
                return;
            }
            if response.clicked
                && self.paste_reference().is_some()
                && let Some(point) = response.point
            {
                self.paste_pending = false;
                self.edit(ctx, json!({"op":"paste", "point":point.position}));
            }
            return;
        }
        // A request lasts only for this keyboard frame. Resolve it in the
        // pointed pane, using the same visible hit as the ordinary first click.
        if self.tape_hover_requested
            && self.tool == Tool::Tape
            && self.tape_mode == TapeMode::Lines
            && matches!(self.gesture, Gesture::Idle)
            && !response.clicked
            && !response.tape_named_point
            && ctx.input(|i| i.focused && !i.pointer.any_down() && !i.pointer.any_released())
            && let (Some(point), Some(source)) = (response.point, response.edge)
        {
            self.gesture = Gesture::TapeGuide {
                start: point.position,
                source,
            };
            ctx.request_repaint();
            return;
        }
        if self.tool.has_plane() && matches!(self.gesture, Gesture::Idle) {
            if response.clicked
                && self.plane.locked()
                && matches!(self.tool, Tool::Rotate | Tool::Protractor)
                && let Some(center) = response.point
                && self.plane.hint(&self.viewport).map(|n| n.map(|v| v as f32))
                    != Some(center.normal)
            {
                // A dragged axis supersedes the previous arrow lock.
                self.plane = Default::default();
            }
            self.plane.observe(response.plane_surface, response.plane_edge, response.clicked);
        }
        if let Some(point) = response.point {
            if let Some((_, DrawnProfile::Segment(segment))) = &self.last_drawing
                && !segment.closed
                && ctx
                    .pointer_hover_pos()
                    .is_some_and(|pos| segment.pointer.is_none_or(|p| pos.distance(p) > 1.))
            {
                self.last_drawing = None;
                self.confirmed_value = None;
            }
            let anchor = response.anchor.unwrap_or_else(|| point.into());
            #[cfg(not(target_arch = "wasm32"))]
            if self.is_native()
                && self.tool == Tool::Rectangle
                && let Gesture::Drawing(start, _) = self.gesture
                && let Ok(frame) = formo_core::model::work_plane(formo_api::WorkPlane {
                    normal: start.normal,
                    x_hint: start.x_hint,
                })
            {
                let prev = self.value_point.unwrap_or(start).position;
                let d = frame
                    .transposed()
                    .apply(std::array::from_fn(|i| anchor.position[i] - prev[i]));
                for i in 0..2 {
                    if d[i].abs() > 1e-6 && d[i].abs() > 2. * d[1 - i].abs() {
                        self.plane.live_side = Some(i);
                    }
                }
            }
            if let Gesture::Rotate { center, arm: Some(arm), preview_angle, .. } = &mut self.gesture
                // A stationary click near a grip need not be exactly on its axis.
                && (preview_angle.is_some() || ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO))
            {
                *preview_angle = Some(response.dial_degrees
                    .unwrap_or_else(|| center.degrees(*arm, anchor.position)));
            }
            self.value_point = Some(anchor);
            self.value_eye = response.eye;
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.preview_section(ctx, &response);
        if let Some(distance) = response.offset_distance {
            self.value_offset = distance;
        }
        if let Some(height) = response.extrude_height {
            self.value_extrusion = height;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.tool == Tool::Erase && self.is_native() {
            let mut labels = Vec::new();
            let mut dimensions = Vec::new();
            let mut others = Vec::new();
            for id in response.erase_ids {
                if let Some(i) = id
                    .strip_prefix("label:")
                    .and_then(|s| s.parse::<usize>().ok())
                {
                    labels.push(i);
                } else if let Some(i) = id
                    .strip_prefix("dimension:")
                    .and_then(|s| s.parse::<usize>().ok())
                {
                    dimensions.push(i);
                } else {
                    others.push(id);
                }
            }
            labels.sort_unstable();
            dimensions.sort_unstable();
            match response.boundary_pick {
                None if !others.is_empty() && labels.is_empty() && dimensions.is_empty() => {
                    self.request_guide_removal(&others, false);
                }
                None if others.is_empty() && !labels.is_empty() && dimensions.is_empty() => {
                    self.remove_labels(labels)
                }
                None if others.is_empty() && labels.is_empty() && !dimensions.is_empty() => {
                    self.remove_dimensions(dimensions)
                }
                picked @ (Some(crate::viewport::BoundaryPick::Selected(_)) | None)
                    if picked.is_some() || !labels.is_empty() || !dimensions.is_empty() =>
                {
                    let mut guides = crate::viewport::GuideSelection::new();
                    for id in &others {
                        let Some((index, position, _, _)) = self.viewport.guide_row(id) else {
                            return;
                        };
                        let anchor = ConstructionPoint {
                            position,
                            normal: Vec3::Z.to_array(),
                        }
                        .into();
                        guides.insert(index, (0, anchor));
                    }
                    if let Some(crate::viewport::BoundaryPick::Selected(part)) = picked {
                        self.select(part.ids(), egui::Modifiers::NONE);
                        self.part_selection = Some(part);
                    } else {
                        self.select([], egui::Modifiers::NONE);
                    }
                    self.selected_guides = guides;
                    self.annotations.selected_dimensions = dimensions;
                    self.annotations.selected_labels = labels;
                    self.request_removal();
                }
                Some(crate::viewport::BoundaryPick::StyleEdges(edges)) => {
                    self.edit_gesture(
                        ctx,
                        json!({"op":"style_edges","edges":edges,"style":response.erase_mode}),
                        Gesture::Idle,
                    );
                }
                Some(_) => {
                    self.error = Some(
                        self.t(
                            "Choose unambiguous visible edges in editable meshes.",
                            "请划过可编辑网格上能够明确识别的可见边。",
                        )
                        .into(),
                    )
                }
                None => {}
            }
            return;
        }
        if self.tool == Tool::Erase && !response.erase_ids.is_empty() {
            self.edit(ctx, json!({ "op": "erase", "ids": response.erase_ids, "mode": response.erase_mode }));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.tool == Tool::Select && self.edit_path.is_empty() {
            let mods = response.selection_modifiers;
            if !response.box_references.is_empty() {
                self.select_references(&response.box_references, mods);
                return;
            }
            if (mods.ctrl || mods.shift) && !self.reference_selection().is_empty()
                && (response.clicked || response.box_hits.is_some() || response.boundary_pick.is_some())
                && response.reference_pick.is_none()
            {
                // Keep pictures selected on an empty modifier click or an unsupported mixed selection.
                return;
            }
        }
        if let Some(hits) = response.box_hits {
            self.group_click = None;
            let mods = response.selection_modifiers;
            let guides = self.combine_guides(&response.box_guides, mods);
            let dimensions = self.combine_dimensions(&response.box_dimensions, mods);
            let labels = self.combine_labels(&response.box_leaders, mods);
            self.select(hits, mods);
            self.annotations.selected_dimensions = dimensions;
            self.annotations.selected_labels = labels;
            self.selected_guides = guides;
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.tool == Tool::Select && response.clicked && let Some(pick) = response.plane_pick {
            match pick {
                Ok(id) => self.click_plane_frame(ctx, id, response.selection_position),
                Err(()) => self.error = Some(self.t("Pick a single section frame.","请单击一条没有重叠的剖面框线。").into()),
            }
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if matches!(self.tool, Tool::Select | Tool::Scale) && response.clicked && let Some((_, image)) = &response.reference_pick {
            self.select_reference(image, response.selection_modifiers);
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.tool == Tool::Paint && let Some((asset, image)) = response.reference_pick {
            if self.sampling_paint(ctx) && self.materials.iter().any(|m| {
                m.name == image.material && m.texture.as_ref() == Some(&asset)
            }) {
                self.paint_sample = Some((asset, image.sample()));
                self.paint_material = Some(image.material);
                self.paint_default = false;
                self.paint_sample_press = false;
                self.paint_sample_armed = false;
                self.error = None;
            }
            return;
        }
        if let Some(pick) = response.boundary_pick {
            #[cfg(not(target_arch = "wasm32"))]
            if let crate::viewport::BoundaryPick::SectionBox(id) = pick
                && self.is_native()
                && self.edit_path.is_empty()
            {
                self.select_section_box(id);
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            if let crate::viewport::BoundaryPick::PaintFace(id, face, back) = pick {
                self.paint_elements(ctx, &id, face, Some(back));
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            if let crate::viewport::BoundaryPick::PaintEdge(id, index) = pick {
                self.paint_elements(ctx, &id, index, None);
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            if self.tool == Tool::Rotate && self.is_native() {
                let crate::viewport::BoundaryPick::Selected(part) = pick else {
                    self.error = Some(self.t(
                        "Pick a visible edge or face to rotate.",
                        "请选择清晰可见的边或面进行旋转。",
                    ).into());
                    return;
                };
                if !self.selected.is_empty() || !self.hidden_selection.is_empty()
                    || !matches!(self.gesture, Gesture::Idle)
                {
                    return;
                }
                if part.grip.kind == "vertex" {
                    self.error = Some(self.t(
                        "Select the geometry first to rotate about a vertex.",
                        "要绕顶点旋转，请先选择要转动的几何。",
                    ).into());
                    return;
                }
                if let Some(pivot) = response.anchor.or_else(|| response.point.map(Into::into)) {
                    // Selecting through the normal selection tool would cancel
                    // the current plane lock and the pending Ctrl copy.
                    self.selected = part.ids();
                    self.part_selection = Some(part);
                    self.transform_click(ctx, None, pivot, None);
                }
                return;
            }
            if self.tool == Tool::Select {
                self.group_click = None;
                let mods = response.selection_modifiers;
                let dimensions = self.combine_dimensions(&response.box_dimensions, mods);
                let labels = self.combine_labels(&response.box_leaders, mods);
                #[cfg(not(target_arch = "wasm32"))]
                if self.is_native() {
                    let single;
                    let guides = match &pick {
                        crate::viewport::BoundaryPick::Linked(_, grip) if grip.kind == "guide" => {
                            single = [(grip.index, grip.anchor)];
                            Some(single.as_slice())
                        }
                        crate::viewport::BoundaryPick::Guides(hits) => Some(hits.as_slice()),
                        _ => None,
                    };
                    if let Some(guides) = guides {
                        let selected = self.combine_guides(guides, mods);
                        if !mods.ctrl && !mods.shift {
                            self.select([], egui::Modifiers::NONE);
                        }
                        self.selected_guides = selected;
                        self.annotations.selected_dimensions = dimensions;
                        self.annotations.selected_labels = labels;
                        self.error = None;
                        return;
                    }
                }
                let guides = self.combine_guides(&response.box_guides, mods);
                use crate::viewport::BoundaryPick;
                let modifying = mods.ctrl || mods.shift;
                let parts = match pick {
                    BoundaryPick::ClearParts => None,
                    BoundaryPick::Selected(part) => Some(part),
                    BoundaryPick::IncompatibleParts => {
                        self.error = Some(
                            self.t(
                                "Select loose geometry or whole objects separately.",
                                "请分别选取未编组几何或完整对象。",
                            )
                            .into(),
                        );
                        return;
                    }
                    _ => {
                        if !modifying {
                            self.select(None, egui::Modifiers::NONE);
                        }
                        self.error = Some(
                            self.t(
                                "Pick one visible vertex, edge or face.",
                                "此处无法唯一确定选区，请点一个清晰可见的顶点、边或面。",
                            )
                            .into(),
                        );
                        return;
                    }
                };
                if self.replace_visible_parts(parts, modifying) {
                    self.selected_guides = guides;
                    self.annotations.selected_dimensions = dimensions;
                    self.annotations.selected_labels = labels;
                }
                return;
            }
            if self.tool != Tool::Move || !self.hidden_selection.is_empty() {
                return;
            }
            if matches!(self.gesture, Gesture::PickLinked)
                || matches!(pick, crate::viewport::BoundaryPick::Linked(..))
            {
                if let crate::viewport::BoundaryPick::Linked(id, grip) = pick {
                    if self.alternate_mode && grip.kind == "vertex" {
                        self.error = Some(
                            self.t("Select an edge or face to copy.", "请选择边或面进行复制。")
                                .into(),
                        );
                        return;
                    }
                    self.array_seed = None;
                    self.transform_preview = None;
                    self.value_point = None;
                    if grip.kind == "guide" {
                        if !self.is_native() || !self.selected.is_empty() {
                            return;
                        }
                        let (Some(session), Some(revision)) =
                            (self.session.clone(), self.modeling.revision())
                        else {
                            return;
                        };
                        let source = LocalEdit {
                            session,
                            revision: revision.to_owned(),
                            id,
                            index: grip.index,
                        };
                        self.gesture = Gesture::MoveGuide { source, grip };
                    } else {
                        let Some(source) = self.bind_pick(&id, grip.index) else {
                            return;
                        };
                        self.gesture = Gesture::MoveLinked { source, grip };
                    }
                    if response.transform_released
                        && let Some(anchor) = response.anchor
                    {
                        self.transform_click(ctx, None, anchor, None);
                    }
                } else {
                    self.error = Some(self.t(
                        "Pick one visible vertex, edge or face on an editable object.",
                        "请在可编辑的独立对象上选取一个可见的顶点、边或面。",
                    ).into());
                }
                return;
            }
            if self.alternate_mode {
                return;
            }
            let crate::viewport::BoundaryPick::Edge(id, grip) = pick else {
                self.error = Some(self.t(
                    "Pick a visible, editable divider or opening edge.",
                    "请选择可见、可编辑的分界线或洞边。",
                ).into());
                return;
            };
            let Some(source) = self.bind_pick(&id, grip.edge) else { return };
            self.transform_preview = None;
            self.viewport.axis_lock = None;
            #[cfg(not(target_arch = "wasm32"))]
            if self.is_native() {
                self.part_selection = self.viewport.boundary_selection(&id, grip);
            }
            self.gesture = Gesture::MoveBoundary { source, grip };
            if !response.transform_released {
                return;
            }
        } else if let Some((object, anchor)) = response.drag_anchor {
            match &mut self.gesture {
                // A drag with preselected geometry changes the reference only.
                // Its release below is the sole opportunity to commit.
                Gesture::MoveLinked { grip, .. } => grip.anchor = anchor,
                Gesture::Move { anchor: start, .. } => *start = anchor.display(),
                _ => self.transform_click(ctx, object, anchor, None),
            }
        }
        if !response.clicked {
            return;
        }
        let point = response.point;
        let object = response.object;
        match self.tool {
            Tool::Freehand => {}
            Tool::Select => {
                let modifiers = response.selection_modifiers;
                if self.double_click_group_at(
                    ctx,
                    object
                        .as_deref()
                        .filter(|_| !modifiers.ctrl && !modifiers.shift),
                    response.selection_position,
                ) {
                    return;
                }
                if response.outside_group && !modifiers.ctrl && !modifiers.shift {
                    self.edit_group(ctx, None);
                } else {
                    let guides = self.combine_guides(&[], modifiers);
                    let dimensions = self.combine_dimensions(&[], modifiers);
                    let labels = self.combine_labels(&[], modifiers);
                    self.select_picked_entity(object, modifiers);
                    self.annotations.selected_dimensions = dimensions;
                    self.annotations.selected_labels = labels;
                    self.selected_guides = guides;
                }
            }
            Tool::Line => {
                self.last_drawing = None;
                #[cfg(not(target_arch = "wasm32"))]
                if point.is_some_and(|p| self.trace_soft_line(ctx, p)) {
                    return;
                }
                if self.line_locks.has_start_reference()
                    && matches!(self.gesture, Gesture::Idle)
                    && point.is_some()
                {
                    self.line_locks.release();
                }
                #[cfg(not(target_arch = "wasm32"))]
                if self.is_native()
                    && (matches!(self.gesture, Gesture::Cut { .. } | Gesture::Inset { .. })
                        || matches!(self.gesture, Gesture::Idle)
                            && (self.alternate_mode
                                || response.cut_requested
                                || !self.edit_path.is_empty()
                                    && (self.edit_instances.is_some()
                                        || !self.selected.is_empty()
                                            && !matches!(
                                                response.partition_target,
                                                crate::viewport::PartitionTarget::Free
                                            ))))
                {
                    if matches!(self.gesture, Gesture::Inset { .. })
                        || matches!(self.gesture, Gesture::Idle)
                            && matches!(
                                response.partition_target,
                                crate::viewport::PartitionTarget::Face { .. }
                            )
                    {
                        self.stroke_click(ctx, point, response.partition_target);
                    } else {
                        self.cut_click(ctx, point.zip(response.cut_feature));
                    }
                    return;
                }
                if let Some(point) = point {
                    #[cfg(not(target_arch = "wasm32"))]
                    if let Some(hit) = response.cut_feature && self.try_line_division(ctx, point, hit) {
                        return;
                    }
                    self.line_click(ctx, point, response.eye);
                }
            }
            Tool::Rectangle | Tool::Circle | Tool::GuideCircle | Tool::Polygon => {
                if let Some(point) = point {
                    #[cfg(not(target_arch = "wasm32"))]
                    if self.is_native() && self.tool == Tool::Circle {
                        let anchor = response.anchor.unwrap_or_else(|| point.into());
                        if matches!(self.gesture, Gesture::Idle) {
                            self.begin_circle(anchor, response.partition_target, response.plane_surface);
                            return;
                        }
                        if !self.alternate_mode && matches!(self.gesture, Gesture::Drawing(_, Some(_))) {
                            self.finish_surface_circle(ctx, anchor.position, None);
                            return;
                        }
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    if self.is_native() && self.tool == Tool::Rectangle {
                        use crate::viewport::PartitionTarget;
                        let mut anchor = response.anchor.unwrap_or_else(|| point.into());
                        if matches!(self.gesture, Gesture::Drawing(..)) {
                            self.native_rectangle(ctx, anchor.position, None);
                            return;
                        }
                        if !matches!(self.gesture, Gesture::Idle) {
                            return;
                        }
                        self.last_drawing = None;
                        self.plane.live_side = None;
                        self.viewport.orient_rectangle(&mut anchor);
                        match response.partition_target {
                            PartitionTarget::Blocked => {
                                self.error = Some(self.t(
                                    "Choose one unobstructed face on an independent object.",
                                    "请在一个可编辑独立对象上选择清晰可见的面。",
                                ).into());
                                return;
                            }
                            PartitionTarget::Face { id, face, support } => {
                                self.error = None;
                                self.gesture = Gesture::Drawing(anchor, Some(RectangleBinding {
                                    source: Some(DrawingSupport::capture(self, id, face)),
                                    inward: None, support,
                                }));
                                return;
                            }
                            PartitionTarget::Border { owner, support, inward } => {
                                let source = owner.map(|(id, face)| DrawingSupport::capture(self, id, face));
                                self.error = None;
                                self.gesture = Gesture::Drawing(anchor, Some(RectangleBinding {
                                    source, support, inward: Some(inward),
                                }));
                                return;
                            }
                            PartitionTarget::Free => {
                                self.gesture = Gesture::Drawing(anchor, None);
                                self.error = None;
                                return;
                            }
                        }
                    }
                    self.shape_click(ctx, point);
                }
            }
            Tool::Arc => {
                if let Some(point) = point {
                    self.arc_click(ctx, point);
                }
            }
            Tool::RotatedRectangle | Tool::TwoPointArc | Tool::CenterArc | Tool::Pie
                | Tool::Protractor | Tool::ChangeAxes => {
                if let Some(point) = point {
                    if self.tool == Tool::ChangeAxes && self.is_native() {
                        self.axes_click(ctx, response.anchor.unwrap_or_else(|| point.into()));
                    } else {
                        #[cfg(not(target_arch = "wasm32"))]
                        if self.tool == Tool::RotatedRectangle && self.is_native()
                            && matches!(self.gesture, Gesture::Idle)
                        {
                            self.plane.rotated_start = rotated_support::RotatedStart::capture(
                                self, response.anchor.unwrap_or_else(|| point.into()),
                                response.plane_surface, response.partition_target,
                            );
                            self.plane.rotated_tilt = None;
                            self.plane.rotated_bearing = None;
                        }
                        #[cfg(not(target_arch = "wasm32"))]
                        if self.tool == Tool::TwoPointArc {
                            if matches!(self.gesture, Gesture::Idle) {
                                self.plane.arc_start = response.arc_start;
                                self.plane.arc_corner =
                                    response.arc_corner.and_then(|mut corner| {
                                        let (base, DrawnProfile::Fillet { corner: last, .. }) =
                                            self.last_drawing.as_ref()?
                                        else {
                                            return None;
                                        };
                                        if self.modeling.revision() != Some(base.as_str()) {
                                            return None;
                                        }
                                        corner.distance = last.distance;
                                        Some(corner)
                                    });
                            } else if let Some(corner) = self.plane.arc_corner.take()
                                && self.edit_instances.is_none()
                                && corner.double(&self.viewport, ctx)
                            {
                                self.round_corner(ctx, corner, ctx.input(|i| i.modifiers.alt));
                                return;
                            } else if matches!(self.gesture, Gesture::Sketch { second: None, .. }) {
                                self.plane.arc_corner = response.arc_corner;
                                if let Some(start) = self.plane.arc_start.as_mut() {
                                    start.equal = response.arc_equal;
                                }
                            }
                        }
                        self.sketch_click(ctx, point);
                    }
                }
            }
            Tool::Tape => {
                if let Some(point) = point {
                    self.tape_click(
                        ctx,
                        point.position,
                        response.edge,
                        response.tape_named_point,
                    );
                }
            }
            Tool::GuidePoint => {
                if let Some(point) = point {
                    self.edit(ctx, json!({ "op":"guide_point", "point":point.position }));
                }
            }
            Tool::Move | Tool::Rotate => {
                if let Some(point) = point {
                    self.transform_click(ctx, object, response.anchor.unwrap_or_else(|| point.into()), response.dial_degrees);
                }
                if response.transform_released && !self.busy && !self.part_copy_blocked {
                    self.cancel_transform();
                }
            }
            Tool::Scale => {
                self.last_drawing = None;
                if let Some(grip) = response.scale_grip {
                    if let Some(factors) = response.scale_factor {
                        self.apply_scale(ctx, grip, factors.map(f64::from));
                        if response.transform_released && !self.busy {
                            self.cancel_transform();
                        }
                    } else if !self.selected.is_empty() {
                        let source = if self.is_native() {
                            if !self.hidden_selection.is_empty() {
                                self.scale_unavailable();
                                return;
                            }
                            let Some(slot) = self.viewport.scale_source(&self.selected) else {
                                self.scale_unavailable();
                                return;
                            };
                            let id = self.selected[0].clone();
                            let Some(pick) = self.bind_pick(&id, slot) else { return };
                            Some(pick)
                        } else { None };
                        self.gesture = Gesture::Scale {
                            grip, source,
                            #[cfg(not(target_arch = "wasm32"))]
                            image: None,
                        };
                    } else {
                        #[cfg(not(target_arch = "wasm32"))]
                        if !self.reference_selection().is_empty()
                            && self.reference_selection().iter().all(|p| self.can_edit_reference(p))
                        {
                            self.gesture = Gesture::Scale {
                                grip, source: None, image: Some(self.reference_selection().to_vec()),
                            };
                        }
                    }
                } else if !matches!(self.gesture, Gesture::Scale { .. }) {
                    self.select(object, ctx.input(|input| input.modifiers));
                }
            }
            Tool::Flip => {
                if let Some(axis) = response.flip_axis {
                    let copy = self.alternate_mode;
                    self.flip_selection(ctx, axis, copy);
                }
            }
            Tool::Offset => {
                if let Gesture::Offset { .. } = &self.gesture {
                    // Unlike P, a stationary second click can measure a
                    // nonzero gap to the nearest edge. Repeat takes priority.
                    let distance = if self.is_native() && response.repeat_offset {
                        self.last_offset
                    } else {
                        response.offset_distance.map(f64::from)
                    };
                    if let Some(distance) = distance.filter(|d| d.abs() >= 0.0001) {
                        self.commit_offset(ctx, distance);
                    }
                } else if let (Some(id), Some(reference)) = (object, response.offset_reference) {
                    let source = if self.is_native() {
                        #[cfg(not(target_arch = "wasm32"))]
                        if !self.viewport.offset_target_visible(&id, reference, None) {
                            self.error = Some(self.t(
                                "Pick a visible, editable face with a clear convex boundary.",
                                "请选择边界清晰、可编辑的可见凸面。",
                            ).into());
                            return;
                        }
                        self.begin_selection_change();
                        let Some(binding) = self.bind_pick(&id, usize::from(reference.panel.unwrap_or(0))) else {
                            return;
                        };
                        Some(binding)
                    } else {
                        self.selected = vec![id.clone()];
                        None
                    };
                    self.value_offset = 0.0;
                    self.gesture = Gesture::Offset {
                        id, reference, source,
                        #[cfg(not(target_arch = "wasm32"))]
                        path: self.python_console.edit_ids.clone(),
                    };
                } else if self.is_native() {
                    self.error = Some(self.t(
                        "Pick an editable profile or a visible straight-sided face without holes.",
                        "请选择可编辑的独立面，或没有孔洞的可见直边面。",
                    ).to_owned());
                }
            }
            Tool::Extrude => {
                self.last_drawing = None;
                if let Gesture::Extrude { id, .. } = &self.gesture {
                    if let Some(height) = response
                        .extrude_height
                        .filter(|height| height.abs() >= 0.0001)
                        .or_else(|| self.last_pull.filter(|_| response.repeat_pull))
                    {
                        self.push_pull(ctx, id.clone(), height);
                    }
                } else if self.is_native() && object.is_none() && point.is_some() {
                    self.error = Some(self.t(
                        "Pick one editable face. Hide overlapping faces first.",
                        "请选择唯一可编辑的面。面重叠时请先隐藏其他对象。",
                    ).to_owned());
                } else if let (Some(id), Some(anchor)) = (object, point) {
                    let profile = self
                        .objects
                        .iter()
                        .any(|object| object.id == id && (object.can_extrude()
                            || (object.editable && response.region.is_some())));
                    if profile {
                        self.selected = vec![id.clone()];
                        self.value_extrusion = 0.0;
                        let source = if self.is_native() && let Some(face) = response.region {
                            let Some(binding) = self.bind_pick(&id, usize::from(face)) else { return };
                            Some(binding)
                        } else { None };
                        #[cfg(not(target_arch = "wasm32"))]
                        let (anchor, stop, levels) = if let Some(s) = &source {
                            let Some(probe) = self.native.as_ref().and_then(|projects| {
                                projects.pull_probe(&s.session, &s.revision, &s.id, s.index)
                            }) else {
                                self.error = Some(self.t(
                                    "The face could not be read. Pick it again.",
                                    "暂时无法读取该面，请重新拾取。",
                                ).to_owned());
                                return;
                            };
                            (ConstructionPoint { normal: probe.normal, ..anchor }, probe.stop, probe.levels)
                        } else {
                            (anchor, None, Vec::new())
                        };
                        self.gesture = Gesture::Extrude {
                            id, anchor, region: response.region, source,
                            #[cfg(not(target_arch = "wasm32"))]
                            stop,
                            #[cfg(not(target_arch = "wasm32"))]
                            levels,
                        };
                    } else if self.is_native() {
                        self.error = Some(self.t(
                            "Click inside a highlighted face. Avoid edges, overlaps and groups.",
                            "请点高亮轮廓内的面，避开边线、重叠面和组。",
                        ).to_owned());
                    } else {
                        self.selected = vec![id];
                        self.error = Some(
                            self.t(
                                "Choose a loose face to push or pull.",
                                "选择一个独立面进行推拉。",
                            )
                            .to_owned(),
                        );
                    }
                }
            }
            Tool::Paint => self.paint_click(ctx, object),
            Tool::Bevel | Tool::Erase | Tool::Orbit | Tool::Pan | Tool::Zoom | Tool::ZoomWindow => {
            }
        }
    }

    // A rejected command leaves the last committed segment usable. An actual
    // change of focus or selection ends the chain, including in-flight anchors.
    pub(super) fn cancel_native_line(&mut self) {
        if self.is_native() && self.tool == Tool::Line {
            self.clear_single_use_mode();
        }
        if self.is_native() && self.gesture.drawing_line() {
            self.pending_gesture = None;
            self.reset_model_gesture();
        }
    }

    pub(super) fn cancel_transform(&mut self) -> bool {
        if self.array_seed.take().is_some() {
            self.value_text.clear();
            return true;
        }
        if self.gesture.linked() {
            if self.part_selection.is_none() && matches!(self.gesture, Gesture::MoveLinked { .. }) {
                self.selected.clear();
            }
            self.reset_model_gesture();
            self.tool = Tool::Select;
            return true;
        }
        if self.transform_preview.is_none()
            && !(self.is_native()
                && matches!(
                    self.gesture,
                    Gesture::Extrude { .. } | Gesture::Offset { .. } | Gesture::Drawing(_, Some(_))
                ))
            && !matches!(
                self.gesture,
                Gesture::Move { .. }
                    | Gesture::MoveGuide { .. }
                    | Gesture::MoveSection { .. }
                    | Gesture::MoveReference { .. }
                    | Gesture::MoveBoundary { .. }
                    | Gesture::Rotate { .. }
                    | Gesture::Scale { .. }
            )
            && !(matches!(self.tool, Tool::Move | Tool::Rotate | Tool::Scale | Tool::Erase)
                && self.viewport.has_model_press())
        {
            return false;
        }
        self.reset_model_gesture();
        true
    }

    fn reset_model_gesture(&mut self) {
        self.clear_single_use_mode();
        self.transform_preview = None;
        self.gesture = Gesture::Idle;
        self.plane = Default::default();
        self.viewport.cancel_model_press();
        self.viewport.axis_lock = None;
        self.line_locks.release();
        self.value_point = None;
        self.value_offset = 0.0;
        self.value_text.clear();
    }

    fn scale_unavailable(&mut self) {
        self.cancel_transform();
        self.error = Some(self.t("Select one visible, unlocked object or component instance.",
            "请选择一个可见、未锁定的对象或组件实例。").into());
    }

    pub(super) fn apply_scale(&mut self, ctx: &Context, grip: ScaleGrip, factor: [f64; 3]) {
        #[cfg(not(target_arch = "wasm32"))]
        if !self.reference_selection().is_empty() || matches!(self.gesture, Gesture::Scale { image: Some(_), .. }) {
            return self.scale_reference(ctx, grip, factor);
        }
        let native = self.is_native();
        let preview = factor.map(|v| v as f32);
        if native {
            let slot = self.viewport.scale_source(&self.selected);
            if slot.is_none() || !self.hidden_selection.is_empty()
                || matches!(&self.gesture, Gesture::Scale { source: Some(source), .. }
                    if Some(source.index) != slot)
            {
                self.scale_unavailable();
                return;
            }
            if !preview.iter().all(|v| v.is_finite() && *v > 0.) {
                self.error = Some(self.t("Enter positive scale factors.", "请输入正数倍率。").into());
                return;
            }
            if factor == [1.; 3] { return; }
        } else if self.selected.is_empty()
            || !preview.iter().all(|v| v.is_finite() && v.abs() >= 1e-4)
            || preview.iter().all(|v| (v - 1.0).abs() < 1e-5)
        {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        let mut original_scale = [1.; 3];
        let command = if native {
            let id = &self.selected[0];
            let anchor = grip.fractions(self.alternate_mode);
            if self.viewport.editable_source(&self.selected).is_some() {
                json!({"op":"scale","id":id,"anchor":anchor,"factors":factor})
            } else {
                let Some(row) = self.objects.iter().find(|o| &o.id == id) else {
                    return;
                };
                let current = row.scale.unwrap_or([1.; 3]);
                #[cfg(not(target_arch = "wasm32"))]
                {
                    original_scale = current;
                }
                let factors: [f64; 3] = std::array::from_fn(|i| factor[i] * current[i]);
                json!({"op":"scale_exact","id":id,"anchor":anchor,"factors":factors})
            }
        } else {
            json!({"op":"scale", "ids":self.selected, "center":grip.anchor(self.alternate_mode),
                "axes":grip.axes, "factor":preview})
        };
        TransformPreview::set(
            &mut self.transform_preview,
            &self.selected,
            grip.matrix(self.alternate_mode, preview),
            false,
        );
        #[cfg(not(target_arch = "wasm32"))]
        if native
            && self.edit_path.is_empty()
            && let Some(spans) = self.viewport.native_scale_spans(&self.selected)
        {
            let id = self.selected[0].clone();
            let profile = DrawnProfile::Scale(Box::new(ScaleInput {
                target: ScaleTarget::Object(id),
                grip,
                spans,
                uniform: self.scale_uniform,
                original_scale,
            }));
            self.edit_gesture(ctx, command, Gesture::ProfileCommitted(profile, None));
            return;
        }
        self.edit_gesture(ctx, command, Gesture::Idle);
    }

    pub(super) fn commit_offset(&mut self, ctx: &Context, distance: f64) {
        let Gesture::Offset { id, reference, .. } = &self.gesture else { return };
        let mut command = json!({ "op":"offset", "id":id, "distance":distance });
        let next = if self.is_native() {
            if reference.panel.is_some() && distance <= 0. {
                self.error = Some(self.t(
                    "Offset inward on this face. Only standalone profiles can expand outward.",
                    "此面仅支持向内偏移。向外偏移需选择独立面。",
                ).into());
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            if !matches!(&self.gesture, Gesture::Offset { path, .. } if path == &self.python_console.edit_ids)
                || !self.viewport.offset_target_visible(id, *reference, Some(distance))
            {
                self.cancel_transform();
                self.error = Some(self.t(
                    "Pick the face again. The entire offset must fit inside the same visible face.",
                    "请重新拾取面，确保偏移轮廓完整落在同一可见面内。",
                ).into());
                return;
            }
            command["face"] = json!(reference.panel.unwrap_or(0));
            Gesture::OffsetCommitted(distance)
        } else {
            Gesture::Idle
        };
        self.edit_gesture(ctx, command, next);
    }

    pub(super) fn push_pull(&mut self, ctx: &Context, id: String, height: f64) {
        let keep_base = self.alternate_mode || ctx.input(|input| input.modifiers.ctrl);
        let mut command = json!({ "op":"push_pull", "id":id, "height":height, "keep_base":keep_base });
        if let Gesture::Extrude { region: Some(face), .. } = self.gesture {
            command["region"] = json!(face);
        }
        let next = if self.is_native() {
            Gesture::ProfileCommitted(DrawnProfile::Pull(height), None)
        } else {
            Gesture::Idle
        };
        self.edit_gesture(ctx, command, next);
    }

    fn combine_guides(
        &self,
        hits: &[(usize, crate::viewport::PlaneAnchor)],
        mods: egui::Modifiers,
    ) -> crate::viewport::GuideSelection {
        let mut selected = if mods.shift || mods.ctrl {
            self.selected_guides.clone()
        } else {
            Default::default()
        };
        let order = selected.values().map(|&(n, _)| n).max().unwrap_or(0) + 1;
        for &(index, anchor) in hits {
            if mods.shift && (mods.ctrl || selected.contains_key(&index)) {
                selected.remove(&index);
            } else {
                selected.insert(index, (order, anchor));
            }
        }
        selected
    }

    fn part_copy_warning(&self) -> &'static str {
        self.t(
            "Each vertex must belong to a selected edge or face. Press Ctrl to stop copying.",
            "复制时，每个顶点都须属于已选边或面。按 Ctrl 切回原件。",
        )
    }

    pub(super) fn clear_part_copy_warning(&mut self) {
        if std::mem::take(&mut self.part_copy_blocked)
            && self.error.as_deref() == Some(self.part_copy_warning())
        {
            self.error = None;
        }
    }

    // Resolve topology on Ctrl and again at submission, never in the per-frame hint.
    fn check_part_copy(&mut self) -> bool {
        let valid = match self.part_selection.as_deref() {
            Some(parts) => parts.matches(&self.selected) && self.viewport.can_copy_parts(parts),
            None => !matches!(&self.gesture, Gesture::MoveLinked { grip, .. } if grip.kind == "vertex"),
        };
        if self.part_copy_blocked || !valid {
            self.part_copy_blocked = true;
            self.transform_preview = None;
            self.error = Some(self.part_copy_warning().into());
            return false;
        }
        true
    }

    pub(super) fn toggle_part_copy(&mut self, linked: bool) {
        if !self.alternate_mode && self.part_copy_blocked {
            // The rejected toggle left the original grip and its anchor intact.
            self.clear_part_copy_warning();
            return;
        }
        if self.alternate_mode && self.array_seed.is_none() && !self.check_part_copy() {
            return;
        }
        if !linked || self.part_selection.is_none() {
            return;
        }
        let (source, anchor) = match &self.gesture {
            Gesture::MoveLinked { source, grip } => (source, Some(grip.anchor)),
            Gesture::MoveBoundary { source, grip } => (source, grip.measurement_base()),
            _ => return,
        };
        if self.session.as_ref() != Some(&source.session)
            || self.modeling.revision() != Some(source.revision.as_str())
            || !self.hidden_selection.is_empty()
            || !self.part_selection.as_ref().is_some_and(|p| p.id == source.id && p.matches(&self.selected))
        {
            self.cancel_transform();
            self.error = Some(self.t("Model changed. Pick the target again.",
                "模型已更改，请重新选择操作目标。").into());
            return;
        }
        self.start_selected_move();
        if let Some(anchor) = anchor {
            match &mut self.gesture {
                Gesture::MoveLinked { grip, .. } => grip.anchor = anchor,
                Gesture::MoveBoundary { grip, .. } => grip.rebase(anchor),
                _ => {}
            }
        }
    }

    pub(super) fn start_selected_move(&mut self) {
        if let Some((&index, &(_, anchor))) = self
            .selected_guides
            .iter()
            .max_by_key(|(_, (order, _))| *order)
            && self.selected.is_empty()
            && self.hidden_selection.is_empty()
            && let (Some(session), Some(revision)) =
                (self.session.clone(), self.modeling.revision())
        {
            let source = LocalEdit {
                session,
                revision: revision.to_owned(),
                id: format!("guide:{index}"),
                index,
            };
            let grip = crate::viewport::LinkedGrip::guide(index, anchor);
            self.gesture = Gesture::MoveGuide { source, grip };
            return;
        }
        let Some(part) = self.part_selection.clone() else {
            return;
        };
        if !part.matches(&self.selected) || !self.hidden_selection.is_empty() {
            self.part_selection = None;
            return;
        }
        let Some(source) = self.bind_pick(&part.id, part.grip.index) else {
            return;
        };
        self.selected = part.ids();
        self.gesture = if let Some(grip) = part
            .opening
            .filter(|_| part.others.is_empty() && !self.alternate_mode)
        {
            Gesture::MoveBoundary { source, grip }
        } else if !part.partial() {
            Gesture::Move {
                ids: self.selected.clone(),
                anchor: part.grip.anchor.display(),
            }
        } else {
            let grip = part.grip.clone();
            #[cfg(not(target_arch = "wasm32"))]
            let grip = if self.alternate_mode {
                let Some(outline) = self.viewport.copy_grip(&part) else {
                    self.cancel_transform();
                    return;
                };
                outline
            } else {
                grip
            };
            #[cfg(not(target_arch = "wasm32"))]
            let grip = {
                let mut grip = grip;
                for p in &part.others {
                    if self.alternate_mode {
                        let Some(outline) = self.viewport.copy_grip(p) else {
                            self.cancel_transform();
                            return;
                        };
                        grip.segments.extend(outline.segments);
                    } else {
                        grip.folds.extend_from_slice(&p.grip.folds);
                        grip.segments.extend_from_slice(&p.grip.segments);
                    }
                }
                grip
            };
            Gesture::MoveLinked { source, grip }
        };
    }

    fn bind_pick(&mut self, id: &str, index: usize) -> Option<LocalEdit> {
        let session = self.session.clone()?;
        let revision = self.modeling.revision()?.to_owned();
        if self
            .part_selection
            .as_ref()
            .is_some_and(|part| part.id != id)
        {
            self.part_selection = None;
        }
        self.selected = vec![id.to_owned()];
        self.hidden_selection.clear();
        self.error = None;
        Some(LocalEdit { session, revision, id: id.to_owned(), index })
    }

    pub(super) fn edit_gesture(&mut self, ctx: &Context, command: Value, gesture: Gesture) {
        if self.session.is_some() && !self.busy {
            if matches!(command["op"].as_str(), Some("move" | "rotate"))
                && let Some(hint) = self.hidden_motion_hint()
            {
                self.cancel_transform();
                self.error = Some(hint.into());
                return;
            }
            if let Gesture::Extrude { source: Some(source), .. }
                | Gesture::Offset { source: Some(source), .. }
                | Gesture::Scale { source: Some(source), .. }
                | Gesture::MoveLinked { source, .. }
                | Gesture::MoveGuide { source, .. }
                | Gesture::ChangeAxes { source, .. }
                | Gesture::MoveBoundary { source, .. } = &self.gesture
                && (self.session.as_ref() != Some(&source.session)
                    || self.modeling.revision() != Some(source.revision.as_str())
                    || !self.hidden_selection.is_empty())
            {
                self.cancel_transform();
                self.error = Some(self.t("Model changed. Pick the target again.",
                    "模型已更改，请重新选择操作目标。").into());
                return;
            }
            let matches = if let Some(motion) = self.gesture.section_motion() {
                motion.valid(self) && command["op"] == "section_motion"
                    && command["edit"]["id"].as_u64() == Some(motion.id)
            } else if let Gesture::Rotate { ids, .. } = &self.gesture
                && ids.is_empty()
            {
                command["op"] == "rotate_guide"
                    && !self.selected_guides.is_empty()
                    && self.selected.is_empty()
                    && self.hidden_selection.is_empty()
            } else if let Gesture::MoveLinked { source, .. } = &self.gesture
                && let Some(part) = &self.part_selection
            {
                source.id == part.id && part.matches(&self.selected)
            } else {
                self.gesture.matches_selection(self)
            };
            if self.is_native() && !matches {
                self.cancel_native_line();
                self.cancel_transform();
                self.error = Some(self.t(
                    "Selection changed. Pick the target again.",
                    "选择已更改，请重新选择操作目标。",
                ).to_owned());
                return;
            }
            // Later array edits repeat the validated seed, not the new selection.
            if self.is_native() && command["copy"] == true
                && matches!(self.gesture,
                    Gesture::MoveLinked { .. } | Gesture::Move { .. } | Gesture::Rotate { .. })
                && matches!(command["op"].as_str(), Some("move" | "rotate"))
                && !self.check_part_copy()
            {
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            let command = if self.is_native()
                && (!self.selected_guides.is_empty() && !self.selected.is_empty()
                    || !self.annotations.selected_labels.is_empty()
                    || !self.annotations.selected_dimensions.is_empty())
                && matches!(
                    command["op"].as_str(),
                    Some(
                        "move"
                            | "rotate"
                            | "move_parts"
                            | "move_element"
                            | "move_opening_edge"
                            | "move_partition_edge"
                            | "move_guide"
                            | "rotate_guide"
                    )
                ) {
                let mut command = command;
                // Array continuation must keep its original guide rows even
                // when the newly placed copies are now selected.
                if !self.selected_guides.is_empty() && !self.selected.is_empty()
                    && command.get("first_copy_revision").is_none()
                {
                    command["guide_indices"] =
                        json!(self.selected_guides.keys().copied().collect::<Vec<_>>());
                }
                if self.has_selected_annotations() {
                    let rotating = matches!(command["op"].as_str(), Some("rotate" | "rotate_guide"));
                    if rotating && (!self.project_rows_editable()
                        || !matches!(self.gesture, Gesture::Rotate { rows: Some(_), .. }))
                    {
                        self.error = Some(self.t(
                            "Review the selection before rotating.",
                            "旋转前请重新核对选区。",
                        ).into());
                        return;
                    }
                    if command["copy"] == true {
                        // M and Q copy the picked geometry and guides only. The original
                        // annotations are retained separately for the first undo.
                        let ready = match command["op"].as_str() {
                            Some("move" | "rotate") => self.can_copy_native(),
                            Some("move_guide" | "rotate_guide") => self.selected.is_empty()
                                && !self.selected_guides.is_empty()
                                && self.project_rows_editable(),
                            _ => false,
                        };
                        if !ready || command.get("first_copy_revision").is_some() {
                            self.error = Some(self.t(
                                "Review the geometry, guides and annotations before copying.",
                                "复制前请重新核对几何体、辅助对象和标注。",
                            ).into());
                            return;
                        }
                    } else if !rotating {
                        if !self.annotations.selected_labels.is_empty() {
                            command["label_indices"] = json!(self.annotations.selected_labels);
                        }
                        if !self.annotations.selected_dimensions.is_empty() {
                            command["dimension_indices"] = json!(self.annotations.selected_dimensions);
                        }
                    }
                }
                if let Gesture::MoveBoundary { grip, .. } = &self.gesture
                    && let Some(distance) = command["distance"].as_f64()
                {
                    command["delta"] = json!(grip.world_delta(distance));
                }
                command
            } else {
                command
            };
            #[cfg(not(target_arch = "wasm32"))]
            if !self.edit_path.is_empty()
                && command["copy"] == true
                && (command.get("placements").is_some()
                    || matches!(command["op"].as_str(), Some("move" | "rotate"))
                        && !self.local_selection()
                        && self.editable_child_selection(formo_api::MAX_STEPS))
            {
                self.copy_closed_members(ctx, &command);
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            let gesture = if let Some(profile) = self.motion_profile(&command, &gesture) {
                Gesture::ProfileCommitted(profile, None)
            } else {
                gesture
            };
            self.pending_gesture = Some(
                if self.is_native()
                    && command["copy"] == true
                    && matches!(
                        command["op"].as_str(),
                        Some("move" | "rotate" | "move_guide" | "rotate_guide")
                    )
                {
                    Gesture::CopyCommitted(self.copy_seed(command.clone()))
                } else {
                    gesture
                },
            );
            self.edit(ctx, command);
        }
    }

    pub(super) fn undo(&mut self, ctx: &Context) {
        #[cfg(not(target_arch = "wasm32"))]
        if matches!(self.gesture, Gesture::Cut { .. }) {
            self.cancel_native_line();
            self.error = None;
            return;
        }
        if let Gesture::Inset { points, .. } = &mut self.gesture {
            points.pop();
            if points.is_empty() {
                self.cancel_native_line();
            } else {
                self.viewport.axis_lock = None;
                self.value_point = None;
                self.value_text.clear();
            }
            self.error = None;
            return;
        }
        if let Gesture::Line { points, owner, traced, .. } = &self.gesture {
            if traced.is_some() && self.can_undo {
                self.edit_gesture(ctx, json!({ "op": "undo" }), Gesture::Idle);
            } else if points.len() <= 1 || !self.can_undo {
                self.viewport.axis_lock = None;
                self.gesture = Gesture::Idle;
            } else {
                let next = Gesture::Line {
                    points: points[..points.len() - 1].to_vec(),
                    owner: if points.len() == 2 { None } else { owner.clone() },
                    traced: None,
                    #[cfg(not(target_arch = "wasm32"))]
                    candidate: None,
                };
                self.edit_gesture(ctx, json!({ "op": "undo" }), next);
            }
        } else if self.can_undo {
            self.edit_gesture(ctx, json!({ "op": "undo" }), Gesture::Idle);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn cut_click(
        &mut self,
        ctx: &Context,
        snap: Option<(ConstructionPoint, crate::viewport::CutPick)>,
    ) {
        if self.busy {
            return;
        }
        if !self.hidden_selection.is_empty() {
            self.cancel_native_line();
            self.error = Some(
                self.t(
                    "Select one visible independent object.",
                    "分割时请只选中一个可见的独立对象。",
                )
                .into(),
            );
            return;
        }
        if let Gesture::Cut { session, base, .. } = &self.gesture
            && (!self.gesture.matches_selection(self)
                || self.session.as_ref() != Some(session)
                || self.modeling.revision() != Some(base.as_str()))
        {
            self.cancel_native_line();
            self.error = Some(
                self.t(
                    "Selection or model changed. Start the cut again.",
                    "选区或模型已更改，请重新分割。",
                )
                .into(),
            );
            return;
        }
        let Some((point, hit)) = snap.filter(|(_, hit)| {
            self.selected.is_empty() || self.selected == std::slice::from_ref(&hit.owner)
        }) else {
            self.error = Some(
                self.t(
                    "Start on a visible outer edge or inside one editable face.",
                    "请在可编辑面的可见外边或面内起笔。",
                )
                .into(),
            );
            return;
        };
        if let Gesture::Cut {
            session,
            base,
            start,
            pick,
            ..
        } = &self.gesture
        {
            let faces = hit.path;
            if pick.owner != hit.owner
                || !faces.first().is_some_and(|f| pick.visible.contains(f))
                || !faces.last().is_some_and(|f| hit.visible.contains(f))
            {
                self.error = Some(
                    self.t(
                        "Pick outer edges across consecutive visible coplanar faces.",
                        "请在连续可见的共面区域两侧捕捉外边。",
                    )
                    .into(),
                );
                return;
            }
            self.pending_segment = Some(SegmentInput {
                division: Some(self.viewport.division_source(pick)),
                origin: start.position,
                start: start.position,
                end: point.position,
                eye: self.value_eye,
                closed: true,
                pointer: ctx.pointer_hover_pos(),
            });
            let job = crate::native::Job::CutFace {
                path: self.python_console.edit_ids.clone(),
                session: session.clone(),
                base: base.clone(),
                id: pick.owner.clone(),
                faces,
                ends: [(start.position, pick.kind), (point.position, hit.kind)],
            };
            self.pending_gesture = Some(Gesture::Idle);
            self.native_snapshot(
                ctx,
                job,
                crate::api::Update::Edited {
                    select_result: true,
                    line: self.pending_segment.is_some(),
                },
            );
        } else if let (Some(session), Some(base)) = (&self.session, self.modeling.revision()) {
            self.gesture = Gesture::Cut {
                session: session.clone(),
                base: base.into(),
                preselected: !self.selected.is_empty(),
                start: point,
                pick: hit,
            };
            self.error = None;
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn stroke_click(
        &mut self,
        ctx: &Context,
        point: Option<ConstructionPoint>,
        target: crate::viewport::PartitionTarget,
    ) {
        use crate::viewport::PartitionTarget;
        let (Some(point), PartitionTarget::Face { id, face, .. }) = (point, target) else {
            self.error = Some(
                self.t(
                    "Pick a visible point inside the same face.",
                    "请在同一可见面的内部选点。",
                )
                .into(),
            );
            return;
        };
        if !self.hidden_selection.is_empty()
            || !self.selected.is_empty() && self.selected != std::slice::from_ref(&id)
        {
            self.error = Some(
                self.t(
                    "Choose a face on the selected independent object.",
                    "请在已选中的独立对象上选择一个面。",
                )
                .into(),
            );
            return;
        }
        if let Gesture::Inset { source, .. } = &self.gesture {
            if source.id != id || source.index != face {
                self.error = Some(
                    self.t(
                        "Stay on the original face. Esc cancels the outline.",
                        "请在最初的面内继续画线。Esc 取消轮廓。",
                    )
                    .into(),
                );
                return;
            }
            self.stroke_point(ctx, point);
        } else if matches!(self.gesture, Gesture::Idle)
            && let (Some(session), Some(revision)) =
                (self.session.clone(), self.modeling.revision())
        {
            let source = LocalEdit {
                session,
                revision: revision.to_owned(),
                id,
                index: face,
            };
            self.gesture = Gesture::Inset {
                source,
                preselected: !self.selected.is_empty(),
                points: vec![point],
            };
            self.error = None;
        }
    }

    // Pending points are local to the gesture. Only closing it submits a
    // command. Typed lengths and pointer input use the same validation.
    fn stroke_point(&mut self, ctx: &Context, point: ConstructionPoint) {
        let current = self.gesture.matches_selection(self);
        let Gesture::Inset { source, points, .. } = &mut self.gesture else {
            return;
        };
        if self.session.as_ref() != Some(&source.session)
            || self.modeling.revision() != Some(source.revision.as_str())
            || !current
            || !self.hidden_selection.is_empty()
        {
            self.cancel_native_line();
            self.error = Some(self.t(
                "Selection or model changed. Draw the outline again.",
                "选择或模型已更改，请重新绘制轮廓。",
            ).into());
            return;
        }
        let first = points[0];
        let offset = Vec3::from(point.position) - Vec3::from(first.position);
        if offset.dot(Vec3::from(first.normal)).abs() >= 0.00005 {
            self.error = Some(self.t(
                "Keep the stroke on the original plane. Check the axis lock.",
                "请在原平面内绘制，检查是否锁定了其他方向。",
            ).into());
            return;
        }
        if points.len() >= 3 && point.position == first.position {
            let path: Vec<_> = points.iter().map(|p| p.position).collect();
            let command = json!({"op":"inset_loop","id":source.id,"face":source.index,"points":path});
            self.edit_gesture(ctx, command, Gesture::Idle);
            return;
        }
        if points.len() >= 256 || points.iter().any(|p| separation(p.position, point.position) <= 0.0001) {
            self.error = Some(self.t(
                "Use up to 256 distinct corners. Return to the first to close.",
                "最多绘制 256 个不重合的角点，点回起点闭合。",
            ).into());
            return;
        }
        points.push(ConstructionPoint { normal: first.normal, ..point });
        self.line_locks.release_held();
        self.viewport.axis_lock = None;
        self.value_point = None;
        self.error = None;
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn trace_soft_line(&mut self, ctx: &Context, end: ConstructionPoint) -> bool {
        if !self.is_native()
            || self.busy
            || !self.hidden_selection.is_empty()
            || self.alternate_mode
            || !self.viewport.modeling_aids().show_hidden_geometry
        {
            return false;
        }
        let (start, binding) = match &self.gesture {
            Gesture::Line {
                points, candidate, ..
            } => (
                *points.last().expect("line start"),
                candidate
                    .as_ref()
                    .map(|c| (&c.session, &c.base, &c.pick.owner)),
            ),
            Gesture::Cut {
                session,
                base,
                start,
                pick,
                ..
            } => (*start, Some((session, base, &pick.owner))),
            _ => return false,
        };
        let Some((id, edges)) = self
            .viewport
            .traced_soft_edges([start.position, end.position])
        else {
            return false;
        };
        if binding.is_some_and(|(session, base, owner)| {
            self.session.as_ref() != Some(session)
                || self.modeling.revision() != Some(base.as_str())
                || owner != &id
        }) || !self.selected.is_empty() && self.selected != std::slice::from_ref(&id)
        {
            self.cancel_native_line();
            self.error = Some(
                self.t(
                    "Pick the seam again in the current selection.",
                    "请在当前选区重新拾取接缝。",
                )
                .into(),
            );
            return true;
        }
        self.edit_gesture(
            ctx,
            json!({"op":"style_edges","style":"restore","edges":{(id.as_str()):edges}}),
            // Continue from the endpoint without claiming a new wire.
            Gesture::Line {
                points: vec![end],
                owner: None,
                traced: Some(id),
                candidate: None,
            },
        );
        true
    }

    // A loose stroke can weld into an existing boundary. Only the new
    // revision can identify the resulting vertex and its visible faces.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn bind_continued_division(&mut self) {
        if let Gesture::Line {
            points,
            owner,
            traced,
            candidate,
        } = &mut self.gesture
            && candidate.is_none()
            && let Some(id) = owner.as_ref().or(traced.as_ref())
            && let Some(point) = points.last()
            && let (Some(session), Some(base)) = (&self.session, self.modeling.revision())
            && let Some(pick) = self.viewport.measured_boundary(id, None, point.position)
            && pick.kind == formo_api::SnapFeature::Vertex
        {
            *candidate = Some(Box::new(LineCutStart {
                session: session.clone(),
                base: base.to_owned(),
                preselected: !self.selected.is_empty(),
                pick,
            }));
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn try_line_division(
        &mut self,
        ctx: &Context,
        point: ConstructionPoint,
        hit: crate::viewport::CutPick,
    ) -> bool {
        if self.is_native() && !self.busy && self.hidden_selection.is_empty() {
            // A boundary is also a valid start for a loose line.
            // Defer the decision until the entire span is visible.
            if matches!(self.gesture, Gesture::Idle)
                && let (Some(session), Some(base)) = (&self.session, self.modeling.revision())
            {
                self.gesture = Gesture::Line {
                    points: vec![point],
                    owner: None,
                    traced: None,
                    candidate: Some(Box::new(LineCutStart {
                        session: session.clone(),
                        base: base.into(),
                        preselected: !self.selected.is_empty(),
                        pick: hit,
                    })),
                };
                self.error = None;
                return true;
            }
            if let Gesture::Line {
                points, candidate, ..
            } = &mut self.gesture
                && candidate.as_ref().is_some_and(|c| {
                    c.pick.owner == hit.owner
                        && hit.path.first().is_some_and(|f| c.pick.visible.contains(f))
                })
                && let Some(c) = candidate.take()
            {
                self.gesture = Gesture::Cut {
                    session: c.session,
                    base: c.base,
                    preselected: c.preselected,
                    start: *points.last().expect("line start"),
                    pick: c.pick,
                };
                self.cut_click(ctx, Some((point, hit)));
                return true;
            }
        }
        false
    }

    fn measured_line(&mut self, ctx: &Context, point: ConstructionPoint) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.trace_soft_line(ctx, point) {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Gesture::Line {
            points,
            candidate: Some(c),
            ..
        } = &self.gesture
            && let Some(hit) = self.viewport.measured_boundary(
                &c.pick.owner,
                Some(points.last().expect("line start").position),
                point.position,
            )
            && self.try_line_division(ctx, point, hit)
        {
            return;
        }
        self.line_click(ctx, point, self.value_eye);
    }

    fn line_click(&mut self, ctx: &Context, point: ConstructionPoint, eye: [f32; 3]) {
        if self.busy {
            return;
        }
        let Gesture::Line { points, owner, .. } = &self.gesture else {
            self.gesture = Gesture::Line {
                points: vec![point], owner: None,
                traced: None,
                #[cfg(not(target_arch = "wasm32"))]
                candidate: None,
            };
            self.error = None;
            return;
        };
        let start = points.last().expect("a line gesture has a start").position;
        if separation(start, point.position) < 0.0001 {
            return;
        }
        let first = points[0].position;
        let close = points.len() >= 3 && separation(first, point.position) < 0.0001;
        let mut command = json!({ "op":"line", "start":start, "end":point.position, "eye":eye });
        if let Some(id) = owner {
            command["id"] = json!(id);
            command["origin"] = json!(first);
            command["close"] = json!(close);
            #[cfg(not(target_arch = "wasm32"))]
            if self.is_native() && !self.viewport.is_open_path(id, points.len()) {
                // Once joined, the in-progress chain is only part of a mesh.
                // Reuse its existing intervals when closing the drawn loop.
                command["attached"] = json!(true);
                if close {
                    command["path"] = json!(points.iter().map(|p| p.position).collect::<Vec<_>>());
                }
            }
        }
        let next = if close {
            Gesture::Idle
        } else {
            let mut points = points.clone();
            points.push(point);
            Gesture::Line {
                points, owner: owner.clone(),
                traced: None,
                #[cfg(not(target_arch = "wasm32"))]
                candidate: None,
            }
        };
        self.edit_gesture(ctx, command, next);
        if self.is_native() && self.pending_gesture.is_some() {
            self.pending_segment = Some(SegmentInput {
                #[cfg(not(target_arch = "wasm32"))]
                division: None,
                origin: first,
                start,
                end: if close { first } else { point.position },
                eye,
                closed: close,
                pointer: ctx.pointer_hover_pos(),
            });
        }
    }

    /// Resolve the signed diagonal from the original, revision-bound plane.
    /// Keep typed lengths in metres until the kernel checks all four corners.
    #[cfg(not(target_arch = "wasm32"))]
    fn native_rectangle(&mut self, ctx: &Context, cursor: [f64; 3], size: Option<[f64; 2]>) {
        let Gesture::Drawing(start, ref binding) = self.gesture else { return };
        let drawn = formo_core::model::display::sketch_rectangle_on_plane(
            start.position,
            cursor,
            formo_api::WorkPlane {
                normal: start.normal,
                x_hint: start.x_hint,
            },
            size,
            self.alternate_mode,
        );
        let corners = match drawn {
            Ok(points) => points,
            Err(_) => {
                self.error = Some(
                    self.t(
                        "Check the work plane and both rectangle dimensions.",
                        "请检查工作平面和矩形的两条边长。",
                    )
                    .into(),
                );
                return;
            }
        };
        let mut inset = None;
        let command = if let Some(binding) = binding
            && binding.divides(start, corners[2], self.alternate_mode)
        {
            let Some(source) = &binding.source else {
                self.reset_model_gesture();
                self.error = Some(self.t(
                    "Reference edge only. Draw outwards or choose an editable face.",
                    "此边只能作参考。请向面外绘制，或选择可编辑的面。",
                ).into());
                return;
            };
            inset = Some((source.id.clone(), source.index));
            json!({ "op":"inset_rectangle", "id":source.id, "face":source.index, "corners":corners })
        } else {
            json!({ "op":"rectangle", "start":corners[0], "end":corners[2], "normal":start.normal,"x_hint":start.x_hint })
        };
        let size = size.unwrap_or_else(|| RectangleInput::dimensions(corners));
        let profile = DrawnProfile::Rectangle(Box::new(RectangleInput {
            start,
            cursor,
            size,
            inset,
            centered: self.alternate_mode,
            live_side: self.plane.live_side,
            square: self.plane.rectangle == crate::viewport::RectangleLock::Square
                || ctx.input(|i| i.modifiers.shift),
        }));
        self.edit_gesture(ctx, command, Gesture::ProfileCommitted(profile, None));
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn begin_circle(
        &mut self,
        anchor: crate::viewport::PlaneAnchor,
        target: crate::viewport::PartitionTarget,
        surface: Option<[f64; 3]>,
    ) {
        use crate::viewport::PartitionTarget;
        self.last_drawing = None;
        self.error = None;
        let support = surface.unwrap_or(anchor.normal);
        let binding = match target {
            PartitionTarget::Free => None,
            // A prelocked perpendicular circle can cross an existing disk,
            // including a disk used as a reference outside the edit scope.
            _ if self.plane.locked()
                && glam::DVec3::from(support).dot(anchor.normal.into()).abs() < 1e-12
                && self.viewport.has_radial_center(anchor.position) =>
            {
                Some(RectangleBinding { source: None, support, inward: None })
            }
            PartitionTarget::Face { id, face, support } if self.edit_path.is_empty() => {
                let source = DrawingSupport::capture(self, id, face);
                Some(RectangleBinding { source: Some(source), support, inward: None })
            }
            // A guide can use a read-only reference. Switching back to a
            // solid circle must not turn that reference into a free disk.
            _ if self.alternate_mode => Some(RectangleBinding {
                source: None, support, inward: None,
            }),
            _ => {
                self.error = Some(self.t(
                    "Choose an unobstructed face on an editable, ungrouped plate.",
                    "请在未编组、可编辑的板件上选择无遮挡的面。",
                ).into());
                return;
            }
        };
        self.gesture = Gesture::Drawing(anchor, binding);
    }

    // The free-disk segment setting survives tool and document switches.
    // Restrict it only while cutting the actual picked support.
    fn drawing_surface_circle(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.tool == Tool::Circle && !self.alternate_mode && self.is_native()
                && matches!(&self.gesture, Gesture::Drawing(start, Some(binding))
                    if binding.source.is_some() && binding.on_support(*start))
        }
        #[cfg(target_arch = "wasm32")]
        {
            false
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn finish_surface_circle(&mut self, ctx: &Context, rim: [f64; 3], typed: Option<f64>) -> bool {
        let Gesture::Drawing(start, Some(ref binding)) = self.gesture else { return false };
        let sides = self.radial_sides();
        // Never retry a failed inset or an unlocked crossing as a free disk.
        if binding.source.is_none() && self.plane.locked()
            && glam::DVec3::from(binding.support).dot(start.normal.into()).abs() < 1e-12
            && self.viewport.has_radial_center(start.position)
        {
            let radius = typed.unwrap_or_else(|| f64::from(
                start.display().radius_at(Vec3::from_array(rim.map(|v| v as f32)))
            ));
            let command = json!({"op":"circle", "center":start.position, "normal":start.normal,
                "rim":rim, "radius":typed, "sides":sides});
            self.submit_radial(ctx, command, radius);
            return true;
        }
        let Some(source) = binding.source.as_ref().filter(|_| self.edit_path.is_empty()) else {
            self.error = Some(self.t(
                "Pick the center again on an editable plate.",
                "请重新在可编辑的板件上指定圆心。",
            ).into());
            return false;
        };
        let visible = binding.on_support(start) && self.objects.iter()
            .find(|o| o.id == source.id && o.editable && !o.hidden && !o.locked)
            .and_then(|o| o.placement.as_ref())
            .is_some_and(|placement| {
                let Ok(formo_api::TopologyEdit::InsetCircle { face, points }) =
                    formo_core::model::display::circle_edit(
                        placement, source.index, start.position, start.normal, rim, typed, sides as u32,
                    ) else { return false };
                face == source.index && self.viewport.visible_circle_inset(
                    &source.id, face, start.position, placement, &points,
                )
            });
        if !visible {
            self.error = Some(self.t(
                "Keep the whole circle visible inside the picked plate face. Use 12–256 segments.",
                "圆周须完整可见且位于原板面内，请使用 12 至 256 段。",
            ).into());
            return false;
        }
        let command = json!({"op":"inset_circle", "id":source.id, "face":source.index,
            "center":start.position, "normal":start.normal, "rim":rim, "radius":typed, "sides":sides});
        self.edit_gesture(ctx, command, Gesture::Idle);
        true
    }

    fn shape_click(&mut self, ctx: &Context, point: ConstructionPoint) {
        let Gesture::Drawing(anchor, _) = self.gesture else {
            self.last_drawing = None;
            self.gesture = Gesture::Drawing(point.into(), None);
            self.error = None;
            return;
        };
        let anchor = anchor.display();
        if separation(anchor.position, point.position) < 0.0001 {
            return;
        }
        if self.tool == Tool::Rectangle {
            let corner = anchor.rectangle_start(point.position, self.alternate_mode);
            let command = json!({ "op":"rectangle", "start":corner.position, "end":point.position, "normal":corner.normal });
            return self.edit_gesture(ctx, command, Gesture::Idle);
        }
        let op = match self.tool {
            Tool::GuideCircle => "guide_circle",
            Tool::Circle if self.alternate_mode => "guide_circle",
            Tool::Circle => "circle",
            _ => "polygon",
        };
        let command = json!({ "op":op, "center":anchor.position, "rim":point.position, "normal":anchor.normal,
                    "sides":self.radial_sides() });
        if self.is_native() && op != "guide_circle" {
            let radius = anchor.radius_at(point.position.into());
            self.submit_radial(ctx, command, f64::from(radius));
        } else {
            self.edit_gesture(ctx, command, Gesture::Idle);
        }
    }

    fn submit_radial(&mut self, ctx: &Context, command: Value, radius: f64) {
        let profile = if self.tool == Tool::Circle {
            DrawnProfile::Circle(radius)
        } else {
            DrawnProfile::Polygon(radius)
        };
        let gesture = Gesture::ProfileCommitted(profile, Some(self.radial_sides()));
        self.edit_gesture(ctx, command, gesture);
    }

    fn arc_click(&mut self, ctx: &Context, point: ConstructionPoint) {
        let native = self.is_native();
        match &mut self.gesture {
            Gesture::Arc {
                start,
                through: Some(through),
            } => {
                let first = Vec3::from_array(*through) - Vec3::from_array(start.position);
                let second = Vec3::from_array(point.position) - Vec3::from_array(start.position);
                if first.cross(second).length_squared() >= 1.0e-16 {
                    let command = if native {
                        let points = crate::viewport::arc_points(
                            Vec3::from_array(start.position),
                            Vec3::from_array(*through),
                            Vec3::from_array(point.position),
                            self.arc_segments,
                        );
                        if points.len() < 3 {
                            return;
                        }
                        json!({"op":"draw_curve","points":points.into_iter().map(|p|p.to_array()).collect::<Vec<_>>()})
                    } else {
                        json!({ "op":"arc3", "start":start.position, "through":through,
                                  "end":point.position, "segments":self.arc_segments })
                    };
                    self.edit_gesture(ctx, command, Gesture::Idle);
                }
            }
            Gesture::Arc { start, through } => {
                if separation(start.position, point.position) >= 0.0001 {
                    *through = Some(point.position);
                }
            }
            _ => {
                self.gesture = Gesture::Arc {
                    start: point,
                    through: None,
                };
            }
        }
    }

    fn axes_click(&mut self, ctx: &Context, point: crate::viewport::PlaneAnchor) {
        let Gesture::ChangeAxes {
            source,
            instances,
            origin,
            red,
        } = &mut self.gesture
        else {
            let Some((id, instances)) = self.axes_target() else {
                return;
            };
            let id = id.to_owned();
            let Some(source) = self.bind_pick(&id, 0) else {
                return;
            };
            self.gesture = Gesture::ChangeAxes {
                source,
                instances,
                origin: point,
                red: None,
            };
            return;
        };
        let Some(x) = *red else {
            if glam::DVec3::from(origin.position).distance(point.position.into()) >= 0.0001 {
                *red = Some(point.position);
            }
            return;
        };
        let command = json!({"op":"change_axes","id":source.id,"instances":instances,
            "origin":origin.position,"red":x,"green":point.position});
        self.edit_gesture(ctx, command, Gesture::Idle);
    }

    pub(super) fn sketch_click(&mut self, ctx: &Context, point: ConstructionPoint) {
        let Some(mode) = self.tool.sketch_mode() else { return };
        #[cfg(not(target_arch = "wasm32"))]
        let native = self.is_native();
        let measuring=self.alternate_mode;
        let segments = self.radial_sides();
        let Gesture::Sketch { start, second } = &mut self.gesture else {
            self.last_drawing = None;
            self.plane.typed_sides = [None; 2];
            self.plane.typed_arc_end = None;
            self.gesture = Gesture::Sketch { start: point, second: None };
            self.error = None;
            return;
        };
        let Some(base) = *second else {
            if separation(start.position, point.position) >= 0.0001 {
                *second = Some(point.position);
                if mode == SketchMode::RotatedRectangle {
                    self.plane.rectangle = Default::default();
                    self.plane.rotated_pinned = false;
                    self.plane.cancel_rotated_alt();
                    self.viewport.axis_lock = None;
                    self.value_point = Some(point.into());
                }
            }
            return;
        };
        if mode == SketchMode::TwoPointArc {
            let chord = ArcChord::new(*start, self.plane.typed_arc_end.unwrap_or_else(|| Vec3::from(base).as_dvec3()));
            self.submit_arc(ctx, chord, chord.bulge(point.position), segments);
            return;
        }
        let origin = Vec3::from_array(start.position);
        let cursor = Vec3::from_array(point.position);
        let command = if mode == SketchMode::Protractor {
            if cursor.distance(origin) < 0.0001 {
                return;
            }
            if measuring {
                let degrees = start.rotation_angle(base, point.position).to_degrees();
                self.gesture = Gesture::Idle;
                self.plane = Default::default();
                self.plane.last_angle = Some(degrees);
                self.value_point = None;
                self.value_text.clear();
                return;
            }
            json!({"op":"guide_line", "start":start.position, "end":point.position, "point":start.position})
        } else {
            let points = mode.contour(*start, Vec3::from_array(base), cursor, segments);
            if points.is_empty() {
                self.plane.typed_sides[1] = None;
                #[cfg(not(target_arch = "wasm32"))]
                { self.plane.rotated_tilt = None; }
                self.error = Some(self.t("Choose a point off the reference line.", "请选择基准线以外的点。").to_owned());
                return;
            }
            let points: Vec<_> = points.into_iter().map(|p| p.to_array()).collect();
            match mode {
                #[cfg(not(target_arch = "wasm32"))]
                SketchMode::RotatedRectangle if native => {
                    let typed = [self.plane.typed_sides[0], self.plane.typed_sides[1].take()];
                    let tilt = self.plane.rotated_tilt.take();
                    let normal = start.normal;
                    match self.rotated_command(&points, normal, typed, tilt) {
                        Ok(command) => command,
                        Err(message) => {
                            self.error = Some(message);
                            return;
                        }
                    }
                }
                SketchMode::RotatedRectangle => json!({"op":"rotated_rectangle", "points":points}),
                SketchMode::Axes => {
                    let Some(id) = self.selected.first() else {
                        return;
                    };
                    json!({"op":"change_axes", "id":id, "origin":start.position, "red":base, "green":points[1]})
                }
                _ => json!({"op":"draw_curve", "points":points,
                           "center":(mode == SketchMode::Pie).then_some(start.position)}),
            }
        };
        self.edit_gesture(ctx, command, Gesture::Idle);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn round_corner(
        &mut self,
        ctx: &Context,
        corner: crate::viewport::ArcCornerPick,
        keep: bool,
    ) -> bool {
        if !corner.current(&self.viewport) {
            return false;
        }
        let Some(distance) = corner.distance else {
            return false;
        };
        let segments = self.arc_segments;
        let Some((points, _)) = corner.source.sample(distance, segments) else {
            let reason = if corner.source.already_rounded() {
                self.t(
                    "Choose a larger radius with both tangent points on the remaining straight edges.",
                    "请增大原圆角半径，并让两个切点落在剩余的直边上。",
                )
            } else {
                self.t(
                    "The fillet must fit on both edges.",
                    "圆角必须落在两条边的长度范围内。",
                )
            };
            self.error = Some(reason.into());
            return false;
        };
        if !self.viewport.visible_arc(&corner.id, &points, false) {
            self.error = Some(
                self.t(
                    "Keep the arc on one visible face.",
                    "请让整条弧落在同一个可见面内。",
                )
                .into(),
            );
            return false;
        }
        let keep = keep || corner.source.already_rounded();
        let command = if keep {
            json!({"op":"draw_curve","surface":corner.id,"points":points,"center":null})
        } else {
            json!({"op":"round_corner","id":corner.id,"edges":corner.source.edges,
                "distance":distance,"segments":segments})
        };
        let profile = DrawnProfile::Fillet {
            corner: Box::new(corner),
            keep_stubs: keep,
        };
        self.edit_gesture(ctx, command, Gesture::ProfileCommitted(profile, Some(segments)));
        true
    }

    fn submit_arc(&mut self, ctx: &Context, chord: ArcChord, bulge: f64, segments: usize) -> bool {
        let points = chord.points(bulge, segments);
        if points.is_empty() {
            self.error = Some(
                self.t(
                    "Choose a bulge of at least 0.1 mm.",
                    "弓高至少需要 0.1 毫米。",
                )
                .to_owned(),
            );
            return false;
        }
        #[cfg(not(target_arch = "wasm32"))]
        let surface = {
            let revising = matches!(self.gesture, Gesture::Idle);
            let support = if revising {
                Ok(self.last_drawing.as_ref().and_then(|(_, p)| match p {
                    DrawnProfile::TwoPointArc { surface, .. } => surface.clone(),
                    _ => None,
                }))
            } else {
                self.plane
                    .arc_start
                    .as_ref()
                    .map_or(Ok(None), |a| a.surface(&self.viewport))
            };
            match support {
                Ok(None) => None,
                Ok(Some(id)) if self.viewport.visible_arc(&id, &points, revising) => Some(id),
                _ => {
                    self.error = Some(
                        self.t(
                            "Keep the arc on connected visible faces in one plane.",
                            "请让整条弧落在相连且共面的可见面内。",
                        )
                        .into(),
                    );
                    return false;
                }
            }
        };
        let profile = DrawnProfile::TwoPointArc {
            chord,
            bulge,
            #[cfg(not(target_arch = "wasm32"))]
            surface: surface.clone(),
        };
        #[cfg(not(target_arch = "wasm32"))]
        if matches!(self.gesture, Gesture::Idle) {
            let (Some(session), Some((base, DrawnProfile::TwoPointArc { .. }))) =
                (self.session.clone(), self.last_drawing.clone())
            else {
                return false;
            };
            if self.busy || self.modeling.revision() != Some(base.as_str()) {
                return false;
            }
            return self.commit_revision(
                ctx,
                base,
                session,
                profile,
                Some(segments),
                formo_core::model::ProfileValue::OpenCurve(points),
            );
        }
        let next = if self.is_native() {
            Gesture::ProfileCommitted(profile, Some(segments))
        } else {
            Gesture::Idle
        };
        let command = json!({"op":"draw_curve", "points":points, "center":null});
        #[cfg(not(target_arch = "wasm32"))]
        let command = if let Some(id) = surface {
            let mut bound = command;
            bound["surface"] = json!(id);
            bound
        } else {
            command
        };
        self.edit_gesture(ctx, command, next);
        true
    }

    fn move_boundary(&mut self, ctx: &Context, distance: f64) {
        if !distance.is_finite() || distance.abs() < 0.0001 {
            return;
        }
        if let Gesture::MoveBoundary { source, grip } = &self.gesture {
            if self.alternate_mode {
                if self.part_copy_blocked {
                    self.error = Some(self.part_copy_warning().into());
                    return;
                }
                self.cancel_transform();
                self.error = Some(self.t("A shared boundary cannot be copied.", "共用边界不能单独复制。").into());
                return;
            }
            let op = if grip.divider() { "move_partition_edge" } else { "move_opening_edge" };
            let command = json!({ "op":op, "id":source.id,
                "edge":source.index, "distance":distance });
            self.edit_gesture(ctx, command, Gesture::Idle);
        }
    }

    fn guide_move_command(&self, index: usize, delta: [f64; 3]) -> Value {
        let indices = if self.selected_guides.is_empty() {
            vec![index]
        } else {
            self.selected_guides.keys().copied().collect()
        };
        json!({"op":"move_guide","indices":indices,"delta":delta,"copy":self.alternate_mode})
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn move_copy_command(&self, delta: [f64; 3]) -> Option<Value> {
        if let Some(part) = self
            .part_selection
            .as_deref()
            .filter(|p| p.partial() && !p.others.is_empty())
        {
            let mut cmd = part.motion_targets();
            cmd["op"] = json!("move");
            cmd["copy"] = json!(true);
            cmd["ids"] = json!(part.ids());
            cmd["delta"] = json!(delta);
            return Some(cmd);
        }
        match &self.gesture {
            Gesture::MoveGuide { source, .. } => Some(self.guide_move_command(source.index, delta)),
            Gesture::Move { ids, .. } => {
                Some(json!({"op":"move","copy":true,"ids":ids,"delta":delta}))
            }
            Gesture::MoveLinked { source, grip } => {
                let elements = self.part_selection.as_ref().map_or_else(
                    || json!([{"kind":grip.kind,"index":source.index}]),
                    |part| json!(part.elements()),
                );
                Some(
                    json!({"op":"move","copy":true,"elements":elements,"id":source.id,"delta":delta}),
                )
            }
            _ => None,
        }
    }

    pub(super) fn move_linked(&mut self, ctx: &Context, delta: [f64;3]) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Gesture::MoveReference { revision, .. } = &self.gesture {
            return self.move_reference(ctx, &revision.clone(), delta);
        }
        if let Gesture::MoveSection { motion, .. } = &self.gesture {
            if glam::DVec3::from(delta).length() >= 0.0001 {
                let edit = formo_api::SectionEdit::Translate { id: motion.id, delta };
                self.edit_gesture(ctx, json!({"op":"section_motion","edit":edit}), Gesture::Idle);
            }
            return;
        }
        if let Gesture::MoveGuide { source, .. } = &self.gesture {
            if glam::DVec3::from(delta).length() >= 0.0001 {
                self.edit_gesture(
                    ctx,
                    self.guide_move_command(source.index, delta),
                    Gesture::Idle,
                );
            }
            return;
        }
        let Gesture::MoveLinked { source, grip } = &self.gesture else { return };
        if glam::DVec3::from(delta).length() <= 0.0001 {return}
        #[cfg(not(target_arch = "wasm32"))]
        if self.alternate_mode && self.is_native() {
            if let Some(cmd) = self.move_copy_command(delta) {
                self.edit_gesture(ctx, cmd, Gesture::Idle);
            }
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(part) = self
            .part_selection
            .as_deref()
            .filter(|p| p.partial() && !p.others.is_empty())
        {
            let mut cmd = part.motion_targets();
            cmd["op"] = json!("move_parts");
            cmd["fold"] = json!(true);
            cmd["delta"] = json!(delta);
            self.edit_gesture(ctx, cmd, Gesture::PickLinked);
            return;
        }
        let command = json!({"op":"move_element","id":source.id,
            "element":{"kind":grip.kind,"index":source.index}, "delta":delta, "connected":grip.connected});
        #[cfg(not(target_arch = "wasm32"))]
        let command = {
            let mut command = command;
            if self.is_native() {
                command["fold"] = json!(true);
            }
            if !grip.elements.is_empty() {
                command["elements"] = json!(grip.elements);
            }
            command
        };
        self.edit_gesture(ctx, command, Gesture::PickLinked);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn rotation_rows(&self) -> Option<Box<super::actions::RowTargets>> {
        self.has_selected_annotations().then(|| Box::new(super::actions::RowTargets::capture(self)))
    }

    fn finish_rotation(&mut self, ctx: &Context, degrees: f64) {
        let Gesture::Rotate {
            ids,
            center,
            outline,
            #[cfg(not(target_arch = "wasm32"))]
            selection,
            #[cfg(not(target_arch = "wasm32"))]
            rows,
            ..
        } = &self.gesture
        else {
            return;
        };
        #[cfg(not(target_arch = "wasm32"))]
        if rows.is_some() != self.has_selected_annotations()
            || rows.as_ref().is_some_and(|r| !r.current(self, ctx, super::Action::Tool(Tool::Rotate)))
        {
            self.cancel_transform();
            self.error = Some(self.t(
                "Selection changed. Pick the rotation center again.",
                "选区已改变，请重新选择旋转中心。",
            ).into());
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(RotationTarget::Image(image)) = selection {
            return self.rotate_reference(ctx, image.clone(), *center, degrees);
        }
        if let Some(motion) = self.gesture.section_motion() {
            let edit = motion.rotation(*center, degrees);
            self.edit_gesture(ctx, json!({"op":"section_motion","edit":edit}), Gesture::Idle);
            return;
        }
        let copy = self.alternate_mode;
        if ids.is_empty() && !self.selected_guides.is_empty() {
            let indices = self.selected_guides.keys().copied().collect::<Vec<_>>();
            let command = json!({"op":"rotate_guide","indices":indices,"center":center.position,
                "axis":center.normal,"angle_deg":degrees,"copy":copy});
            self.edit_gesture(ctx, command, Gesture::Idle);
            return;
        }
        let command = json!({ "op":"rotate", "ids":ids, "center":center.position,
            "axis":center.normal, "angle_deg":degrees, "copy":copy });
        #[cfg(not(target_arch = "wasm32"))]
        let mut command = command;
        if outline.is_some() || self.local_selection() {
            #[cfg(target_arch = "wasm32")]
            return;
            #[cfg(not(target_arch = "wasm32"))]
            {
                let Some(bound) = selection.as_ref().and_then(|target| match target {
                    RotationTarget::Parts(bound) => Some(bound),
                    RotationTarget::Image(_) => None,
                }).filter(|s| {
                    self.session.as_ref() == Some(&s.session)
                        && self.modeling.revision() == Some(s.revision.as_str())
                        && s.part.matches(ids)
                        && self
                            .part_selection
                            .as_ref()
                            .is_some_and(|p| std::sync::Arc::ptr_eq(&s.part, p))
                }) else {
                    self.cancel_transform();
                    self.error = Some(
                        self.t(
                            "Selection changed. Pick the rotation center again.",
                            "选区已改变，请重新选择旋转中心。",
                        )
                        .to_owned(),
                    );
                    return;
                };
                let mut targets = bound.part.motion_targets();
                command["parts"] = targets["parts"].take();
                if let Some(placements) = targets.get_mut("placements") {
                    command["placements"] = placements.take();
                }
            }
        } else {
            TransformPreview::set(
                &mut self.transform_preview,
                ids,
                TransformPreview::rotation(*center, degrees),
                copy,
            );
        }
        self.edit_gesture(ctx, command, Gesture::Idle);
    }

    fn transform_click(
        &mut self,
        ctx: &Context,
        object: Option<String>,
        pick: crate::viewport::PlaneAnchor,
        dial_degrees: Option<f64>,
    ) {
        if let Some(hint) = self.hidden_motion_hint() {
            self.error = Some(hint.into());
            return;
        }
        self.array_seed = None;
        self.last_drawing = None;
        let point = pick.display();
        // A context pick made after entering M selects the target only.
        // Bind it exactly like a preselection, using this first left click
        // as the base. A failed local binding must never move its owner.
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() && self.tool == Tool::Move && matches!(self.gesture, Gesture::Idle)
            && (self.part_selection.as_ref().is_some_and(|p| p.partial())
                || self.selected.is_empty() && !self.selected_guides.is_empty())
        {
            if self.alternate_mode && !self.check_part_copy() {
                return;
            }
            if self.part_selection.as_ref().is_none_or(|p| p.matches(&self.selected)) {
                self.start_selected_move();
            }
            match &mut self.gesture {
                Gesture::MoveLinked { grip, .. } | Gesture::MoveGuide { grip, .. } => grip.anchor = pick,
                Gesture::MoveBoundary { grip, .. } => grip.rebase(pick),
                _ => {
                    self.error = Some(self.t("Model changed. Pick the target again.",
                        "模型已更改，请重新选择操作目标。").into());
                }
            }
            return;
        }
        match &mut self.gesture {
            Gesture::PickLinked => {}
            Gesture::MoveLinked { grip, .. } | Gesture::MoveGuide { grip, .. } | Gesture::MoveSection { grip, .. } | Gesture::MoveReference { grip, .. } => {
                let delta = self.viewport.linked_delta(grip.anchor, pick);
                self.move_linked(ctx, delta.to_array());
            }
            Gesture::MoveBoundary { grip, .. } => {
                let distance = grip.distance(point.position.into());
                self.move_boundary(ctx, f64::from(distance));
            }
            Gesture::Move { ids, anchor } => {
                let delta = Vec3::from_array(point.position) - Vec3::from_array(anchor.position);
                if delta.length() >= 0.0001 {
                    let copy = self.alternate_mode;
                    TransformPreview::set(
                        &mut self.transform_preview,
                        ids,
                        glam::Mat4::from_translation(delta),
                        copy,
                    );
                    let command =
                        json!({ "op":"move", "ids":ids, "delta":delta.to_array(), "copy":copy });
                    self.edit_gesture(ctx, command, Gesture::Idle);
                }
            }
            Gesture::Rotate { center, arm, .. } => {
                let origin = glam::DVec3::from(center.position);
                let direction = glam::DVec3::from(pick.position) - origin;
                if direction.length() < 0.0001 {
                    return;
                }
                if let Some(arm) = arm {
                    let degrees = dial_degrees.unwrap_or_else(|| center.degrees(*arm, pick.position));
                    if degrees.to_radians().abs() >= 0.00001 {
                        self.finish_rotation(ctx, degrees);
                    }
                } else {
                    *arm = Some(pick.position);
                }
            }
            _ => {
                if self.tool == Tool::Rotate
                    && !self.selected_guides.is_empty()
                    && self.selected.is_empty()
                {
                    self.gesture = Gesture::Rotate {
                        section: None,
                        ids: vec![],
                        #[cfg(not(target_arch = "wasm32"))]
                        rows: self.rotation_rows(),
                        center: pick,
                        arm: None,
                        preview_angle: None,
                        outline: None,
                        #[cfg(not(target_arch = "wasm32"))]
                        selection: None,
                    };
                    return;
                }
                let Some(id) = self.selected.last().cloned().or(object) else {
                    return;
                };
                if self.selected.is_empty() {
                    #[cfg(not(target_arch = "wasm32"))]
                    if self.tool == Tool::Rotate && self.is_native()
                        && (!self.hidden_selection.is_empty()
                            || !self.edit_path.is_empty() && !self.editable_closed_child(&id)
                            || !self.objects.iter().any(|o| o.id == id && o.editable && !o.hidden && !o.locked))
                    {
                        return;
                    }
                    self.selected = vec![id];
                }
                self.error = None;
                self.gesture = match self.tool {
                    Tool::Move => Gesture::Move {
                        ids: self.selected.clone(),
                        anchor: point,
                    },
                    Tool::Rotate => {
                        #[cfg(target_arch = "wasm32")]
                        let outline = None;
                        #[cfg(not(target_arch = "wasm32"))]
                        let (outline, selection) =
                            if let Some(p) = self.part_selection.as_ref().filter(|p| p.partial()) {
                                let (Some(session), Some(revision)) =
                                    (&self.session, self.modeling.revision())
                                else {
                                    return;
                                };
                                let selection = RotationSelection {
                                    session: session.clone(),
                                    revision: revision.to_owned(),
                                    part: p.clone(),
                                };
                                let mut lines = Vec::new();
                                for owner in p.parts() {
                                    let Some(grip) = self.viewport.copy_grip(owner) else {
                                        return;
                                    };
                                    lines.extend(grip.segments.into_iter().map(|(edge, _)| edge));
                                }
                                (Some(lines), Some(RotationTarget::Parts(selection)))
                            } else {
                                (None, None)
                            };
                        Gesture::Rotate {
                            section: None,
                            #[cfg(not(target_arch = "wasm32"))]
                            selection,
                            #[cfg(not(target_arch = "wasm32"))]
                            rows: self.rotation_rows(),
                            ids: self.selected.clone(),
                            center: pick,
                            arm: None,
                            preview_angle: None,
                            outline,
                        }
                    }
                    _ => Gesture::Idle,
                };
            }
        }
    }

    pub(super) fn radial_sides(&self) -> usize {
        match self.tool {
            Tool::Polygon => self.polygon_sides,
            Tool::Pie if self.is_native() => self.arc_segments.min(510),
            Tool::Arc | Tool::TwoPointArc | Tool::CenterArc | Tool::Pie => self.arc_segments,
            _ => self.circle_sides,
        }
    }

    pub(super) fn change_tape_mode(&mut self) {
        self.tape_mode = self.tape_mode.next();
        if let Gesture::TapeGuide { start, .. } = self.gesture {
            self.gesture = Gesture::Measure {
                start,
                end: None,
                from_point: false,
            };
        }
    }

    fn tape_click(
        &mut self,
        ctx: &Context,
        point: [f32; 3],
        edge: Option<[[f32; 3]; 2]>,
        named: bool,
    ) {
        match self.gesture {
            Gesture::TapeGuide {
                source: [start, end],
                ..
            } => {
                let axis = (Vec3::from_array(end) - Vec3::from_array(start)).normalize_or_zero();
                let delta = Vec3::from_array(point) - Vec3::from_array(start);
                if delta.cross(axis).length() >= 0.0001 {
                    self.edit_gesture(
                        ctx,
                        json!({ "op":"guide_line", "start":start, "end":end, "point":point }),
                        Gesture::Idle,
                    );
                }
            }
            Gesture::Measure {
                start,
                end: None,
                from_point,
            } if separation(start, point) >= 0.0001 => {
                if self.tape_mode == TapeMode::Points
                    || self.tape_mode == TapeMode::Lines && from_point && !named
                {
                    self.edit_gesture(
                        ctx,
                        json!({ "op":"guide_point", "point":point, "origin":start }),
                        Gesture::Idle,
                    );
                } else {
                    self.gesture = Gesture::Measure {
                        start,
                        from_point,
                        end: Some(point),
                    };
                }
            }
            Gesture::Measure { end: None, .. } => {}
            _ => {
                self.gesture =
                    if let Some(source) = edge.filter(|_| self.tape_mode == TapeMode::Lines) {
                        Gesture::TapeGuide {
                            source,
                            start: point,
                        }
                    } else {
                        Gesture::Measure {
                            start: point,
                            from_point: named,
                            end: None,
                        }
                    };
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn paint_elements(&mut self, ctx: &Context, id: &str, index: usize, side: Option<bool>) {
        let sample = self.sampling_paint(ctx);
        self.paint_sample_press = false;
        if !sample && !self.paint_default && self.paint_material.is_none() {
            return;
        }
        let selected = self.part_selection.as_ref().filter(|p| {
            !sample
                && p.partial()
                && p.matches(&self.selected)
                && p.parts().any(|part| {
                    part.id == id
                        && if side.is_some() {
                            part.faces.contains(&index)
                        } else {
                            part.edges.contains(&index)
                        }
                })
        });
        let elements = if let Some(selection) = selected {
            selection
                .parts()
                .filter_map(|p| {
                    let indices = if side.is_some() { &p.faces } else { &p.edges };
                    (!indices.is_empty()).then_some((p.id.as_str(), indices.as_slice()))
                })
                .collect::<Vec<_>>()
        } else {
            vec![(id, std::slice::from_ref(&index))]
        };
        let mut wrapped = None;
        if !sample
            && side.is_some()
            && !self.paint_default
            && let Some(name) = &self.paint_material
            && let Some(asset) = self
                .materials
                .iter()
                .find(|m| &m.name == name)
                .and_then(|m| m.texture.as_deref())
            && let Some(session) = &self.session
            && let Some(tile) = self
                .native
                .as_ref()
                .and_then(|n| n.material_image(session, asset))
            && let Some(source) = self.viewport.copy_source(id)
        {
            let sample = self
                .paint_sample
                .as_ref()
                .filter(|(key, _)| key == asset)
                .map(|(_, p)| p);
            let limit = selected.and_then(|p| {
                p.parts()
                    .find(|part| part.id == id)
                    .map(|part| part.faces.as_slice())
            });
            let Some(maps) = source
                .paint_mapping(sample, &tile, index)
                .and_then(|m| source.wrap_texture(index, limit, m))
            else {
                self.error = Some(
                    self.t(
                        "Cannot wrap this surface. Check the soft edges and protected faces.",
                        "无法沿柔化边连续贴图，请检查共边和受保护的面。",
                    )
                    .into(),
                );
                return;
            };
            if sample.is_some() || maps.len() > 1 {
                wrapped = Some((name, tile, sample, maps));
            }
        }
        if let (Some(back), Some((name, tile, pattern, mut maps))) = (side, wrapped) {
            use formo_api::{Action, Request, Step, Target, TopologyEdit};
            let mut request = Request::new(Action::Apply);
            let seed_owner = id;
            for (id, indices) in elements {
                let Some(source) = self.viewport.copy_source(id) else {
                    return;
                };
                let mut placements = Vec::new();
                let surface;
                let indices = if id == seed_owner && selected.is_none() {
                    surface = maps.keys().copied().collect::<Vec<_>>();
                    surface.as_slice()
                } else {
                    indices
                };
                for &face in indices {
                    let map = if id == seed_owner {
                        maps.remove(&face)
                    } else {
                        None
                    };
                    let Some(uv) = map.or_else(|| source.paint_mapping(pattern, &tile, face))
                    else {
                        return;
                    };
                    if let Some(row) = source.face_attributes(face) {
                        let old = if back {
                            row.back_texture.as_ref()
                        } else {
                            row.texture.as_ref()
                        };
                        if pattern.and_then(|p| p.reference_opacity).is_none()
                            && row.paints(None)[usize::from(back)] == Some(name)
                            && old.and_then(|m| m.uvw) == Some(uv)
                        {
                            continue;
                        }
                    }
                    placements.push((face, uv));
                }
                if !placements.is_empty() {
                    placements.sort_unstable_by_key(|p| p.0);
                    request.steps.push(Step::EditTopology {
                        target: Target::Id { id: id.into() },
                        scope: None,
                        expected: None,
                        edit: TopologyEdit::PaintSample {
                            material: name.clone(),
                            reference_opacity: pattern.and_then(|p| p.reference_opacity),
                            back,
                            placements,
                        },
                    });
                }
            }
            if !request.steps.is_empty() {
                self.submit_native(
                    ctx,
                    request,
                    crate::api::Update::Edited {
                        select_result: false,
                        line: false,
                    },
                );
            }
            return;
        }
        let mut changes = std::collections::BTreeMap::new();
        for (id, indices) in elements {
            let Some(owner) = self.objects.iter().find(|o| o.id == id && o.editable) else {
                return;
            };
            let Some(source) = self.viewport.copy_source(id) else {
                return;
            };
            let mut changed = formo_api::MeshAttributes::default();
            for &i in indices {
                if let Some(back) = side {
                    let Some(mut row) = self.viewport.painted_face(id, i) else {
                        return;
                    };
                    if sample {
                        self.paint_sample_armed = false;
                        self.paint_material =
                            row.paints(owner.material.as_ref())[usize::from(back)].cloned();
                        self.paint_default = self.paint_material.is_none();
                        self.paint_sample = source.texture_sample(i, back).and_then(|pattern| {
                            let material = self
                                .materials
                                .iter()
                                .find(|m| Some(&m.name) == self.paint_material.as_ref())?;
                            Some((material.texture.clone()?, pattern))
                        });
                        return;
                    }
                    let edited = if let Some(paint) = self.paint_material.as_ref() {
                        super::materials::paint_side(&mut row, owner.material.as_ref(), back, paint)
                    } else {
                        let before = row.clone();
                        if row.double_sided {
                            row.back_material = row.material.clone();
                            row.double_sided = false;
                        }
                        if back {
                            row.back_material = None;
                            row.back_texture = None;
                        } else {
                            row.material = None;
                            row.texture = None;
                        }
                        let opposite = usize::from(!back);
                        if row.paints(owner.material.as_ref())[opposite]
                            != before.paints(owner.material.as_ref())[opposite]
                        {
                            self.error = Some(
                                self.t(
                                    "Resetting this paint would change the opposite side.",
                                    "恢复默认材质会改变另一侧，已取消涂装。",
                                )
                                .into(),
                            );
                            return;
                        }
                        row != before
                    };
                    if edited {
                        changed.faces.push(row);
                    }
                } else {
                    if source.visible_edge_softness(i) != Some(false) {
                        return;
                    }
                    let mut row =
                        source
                            .edge_attributes(i)
                            .cloned()
                            .unwrap_or(formo_api::EdgeAttributes {
                                edge: i,
                                ..Default::default()
                            });
                    if sample {
                        self.paint_sample_armed = false;
                        self.paint_sample = None;
                        self.paint_material = row.material;
                        self.paint_default = self.paint_material.is_none();
                        return;
                    }
                    if row.material != self.paint_material {
                        row.material = self.paint_material.clone();
                        changed.edges.push(row);
                    }
                }
            }
            if !changed.is_empty() {
                changes.insert(id, changed);
            }
        }
        if !changes.is_empty() {
            self.edit_gesture(
                ctx,
                json!({"op":"paint_elements","changes":changes}),
                Gesture::Idle,
            );
        }
    }

    pub(super) fn sampling_paint(&self, ctx: &Context) -> bool {
        self.paint_sample_armed || self.paint_sample_press || ctx.input(|i| i.modifiers.alt)
    }

    fn paint_click(&mut self, ctx: &Context, object: Option<String>) {
        let Some(id) = object else {
            return;
        };
        let Some(target) = self.objects.iter().find(|object| object.id == id) else {
            return;
        };
        if self.sampling_paint(ctx) {
            self.paint_sample_press = false;
            self.paint_sample_armed = false;
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.paint_sample = None;
            }
            self.paint_material = target.material.clone();
            self.paint_default = self.is_native() && self.paint_material.is_none();
            return;
        }
        if self.is_native()
            && self.paint_default
            && self.paint_material.is_none()
            && target.material.is_some()
            && target.editable
        {
            self.edit(ctx, json!({"op":"clear_material","id":id}));
            return;
        }
        if let Some(material) = &self.paint_material {
            self.selected = vec![id.clone()];
            if target.material.as_deref() != Some(material) {
                self.edit(
                    ctx,
                    json!({ "op":"apply_material", "id":id, "material":material }),
                );
            }
        }
    }

    pub(super) fn hidden_motion_hint(&self) -> Option<&'static str> {
        (matches!(self.tool, Tool::Move | Tool::Rotate) && !self.hidden_selection.is_empty())
            .then(|| self.t(
                "Show hidden objects or remove them from the selection first.",
                "请先显示隐藏对象，或将其移出选区。",
            ))
    }

    pub(super) fn tool_hint(&self, ctx: &Context, narrow: bool) -> String {
        if self.drawing_surface_circle() && !(12..=256).contains(&self.circle_sides) {
            let count = self.circle_sides;
            return if self.chinese {
                format!("当前 {count} 段。面内圆需 12–256 段，输入 24s 调整。")
            } else {
                format!("{count} segments. A circle on a face needs 12–256. Type 24s to adjust.")
            };
        }
        if let Some(hint) = self.hidden_motion_hint() {
            return hint.into();
        }
        if self.part_copy_blocked {
            return self.part_copy_warning().into();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(hint) = self.starter_hint() {
            return hint.into();
        }
        if self.paste_pending {
            return self
                .t(
                    "Click to place the copied geometry. Esc cancels.",
                    "单击放置复制的几何体。按 Esc 取消。",
                )
                .to_owned();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.last_motion().is_some() {
            if self.rotating_from_move && self.tool == Tool::Rotate {
                return self.t("Enter a new angle, or click to move again. Esc ends angle input.", "输入新角度，或单击继续移动。Esc 结束角度输入。").into();
            }
            return if self.tool == Tool::Rotate {
                self.t("Enter a new angle from the original reference. Esc finishes.", "输入相对原始参考方向的新角度，Esc 结束修改。")
            } else {
                self.t("Enter a new distance from the original position. Esc finishes.", "输入相对原位置的新距离，Esc 结束修改。")
            }.into();
        }
        let key = |tool| self.shortcuts.first_label(super::Action::Tool(tool), ctx);
        let move_tip = |vertex: bool| {
            let binding = key(Tool::Move);
            if binding.is_empty() {
                self.t(". Use the Move tool.", "，使用移动工具。").to_owned()
            } else if self.chinese {
                let verb = if vertex { "联动移动" } else { "移动" };
                format!("，按 {binding} {verb}。")
            } else {
                format!(". Press {binding} to move.")
            }
        };
        if self.tool == Tool::Select
            && self.array_seed.is_none()
            && let Some(text) = self.selection_hint_text()
        {
            let exit = if self.edit_path.is_empty() {
                ""
            } else {
                self.t(" Esc exits the current edit.", "Esc 退出当前编辑。")
            };
            return format!("{}{text}{}{exit}", self.t("Selected ", "已选 "), move_tip(false));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.tool == Tool::Move && self.array_seed.is_none()
            && matches!(self.gesture, Gesture::Idle) && self.viewport.has_turn_grips()
        {
            return self.t(
                "Drag to move. Click a + on a group to rotate it.",
                "拖动可移动。单击组上的加号可旋转。",
            ).into();
        }
        if self.array_seed.is_none() && self.is_native()
            && !self.edit_path.is_empty()
            && matches!(self.gesture, Gesture::Idle)
            && (self.edit_instances.is_some() || !matches!(self.tool, Tool::Line | Tool::Rectangle))
        {
            match self.tool {
                Tool::Select => {
                    return self
                        .t(
                            "Select geometry. Click outside or press Esc to exit.",
                            "选择内部几何。单击范围外或按 Esc 退出。",
                        )
                        .into();
                }
                Tool::Line => {
                    return self
                        .t(
                            "Pick a boundary to divide a face.",
                            "从面边界开始画分割线。",
                        )
                        .into();
                }
                Tool::Rectangle => {
                    return self
                        .t("Draw a rectangle on a face.", "在已有面上画矩形。")
                        .into();
                }
                Tool::Move => {
                    return self
                        .t(
                            "Pick geometry to move. Ctrl copies edges and faces.",
                            "选择几何移动，按 Ctrl 复制边或面。",
                        )
                        .into();
                }
                _ => {}
            }
        }
        if let Some(array) = &self.array_seed {
            #[cfg(not(target_arch = "wasm32"))]
            if array.rebuild {
                return self.t(
                    "Source edges changed. Enter a new value or count to review the replacement.",
                    "原边界已改变。输入新数值或阵列数量后，核对并确认从原选区重新排列。",
                ).into();
            }
            let seed = &array.command;
            if let Some(n) = seed["array"].as_i64() {
                return if n < 0 {
                    self.t(
                        "Change the total span or angle. Use 3/ to divide or 3x to extend.",
                        "输入总跨度或总角度，3/ 三等分，3x 改为外排。",
                    )
                } else {
                    self.t(
                        "Change the spacing or angle. Use 3x to extend or 3/ to divide.",
                        "输入间距或角度，3x 外排三份，3/ 改为等分。",
                    )
                }
                .into();
            }
            return if seed["angle_deg"].is_number() {
                self.t(
                    "Enter an angle. Negative reverses the turn. 3x copies, 3/ divides.",
                    "输入角度，负数反向旋转。3x 外排三份，3/ 三等分。",
                )
            } else {
                self.t(
                    "Enter a distance. Negative reverses direction. 3x copies, 3/ divides.",
                    "输入距离，负数反向移动。3x 外排三份，3/ 三等分。",
                )
            }
            .into();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.reference_selection().len() > 1 {
            let images = self.reference_selection();
            let hint = if images.iter().any(|p| !self.can_edit_reference(p)) {
                self.t("A selected image is on a locked layer.", "所选图片中有图片位于锁定图层。")
            } else if matches!(self.tool, Tool::Move | Tool::Rotate) && self.alternate_mode {
                self.t("Turn off copy mode to transform images.", "请关闭复制模式再变换图片。")
            } else if self.tool == Tool::Rotate {
                match self.gesture {
                    Gesture::Rotate { arm: Some(_), .. } => self.t("Pick the final direction or enter an angle.", "指定旋转方向或输入角度。"),
                    Gesture::Rotate { .. } => self.t("Pick a starting direction.", "指定起始方向。"),
                    _ => self.t("Pick a shared center or drag to set the axis.", "指定共同旋转中心，或拖动设置转轴。"),
                }
            } else if self.tool == Tool::Scale {
                if matches!(self.gesture, Gesture::Scale { .. }) {
                    self.t("Pick a destination or enter a factor or total length.", "指定目标点，或输入倍率或整体长度。")
                } else {
                    self.t("Drag a shared grip. Ctrl toggles center. Shift toggles uniform.", "拖动共同缩放框。Ctrl 切换中心，Shift 切换等比。")
                }
            } else if matches!(self.gesture, Gesture::MoveReference { .. }) {
                self.t("Pick the destination or enter a distance. Esc cancels.", "指定目标点或输入距离，Esc 取消移动。")
            } else if self.tool == Tool::Move {
                self.t("Pick a base point or drag to move the selection.", "指定基点或拖动选中的图片。")
            } else {
                let transform = |tool: Tool, verb: &str| {
                    let binding = key(tool);
                    if binding.is_empty() {
                        tool.label(self.chinese).to_owned()
                    } else {
                        format!("{binding} {}", self.t(verb, tool.label(true)))
                    }
                };
                let moving = transform(Tool::Move, "moves");
                let rotating = transform(Tool::Rotate, "rotates");
                let scaling = transform(Tool::Scale, "scales");
                let n = images.len();
                return if self.chinese {
                    format!("{n} 张图片   {moving}，{rotating}，{scaling}，Esc 取消选择。")
                } else {
                    format!("{n} images   {moving}, {rotating}, {scaling}. Esc deselects.")
                };
            };
            return format!("{} {}   {hint}", images.len(), self.t("images", "张图片"));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(image) = self.current_reference() {
            let hint = if self.tool == Tool::Rotate && self.can_edit_reference(image) {
                if self.alternate_mode {
                    self.t("Image copying is unavailable. Turn off copy mode.", "暂不支持复制图片，请关闭复制模式。")
                } else {
                    match self.gesture {
                        Gesture::Rotate { arm: Some(_), .. } => self.t("Pick the final direction or enter an angle.", "指定旋转方向或输入角度。"),
                        Gesture::Rotate { .. } => self.t("Pick a starting direction.", "指定起始方向。"),
                        _ => self.t("Pick the center or drag to set the axis.", "指定旋转中心，或拖动设置转轴。"),
                    }
                }
            } else if self.tool == Tool::Scale && self.can_edit_reference(image) {
                if matches!(self.gesture, Gesture::Scale { .. }) {
                    self.t("Pick the destination or enter a factor or length. Negative factors mirror.",
                        "指定目标点，或输入倍率或长度。负倍率可镜像。")
                } else {
                    self.t("Drag a corner for proportions or a side to stretch. Ctrl toggles center. Shift toggles uniform.",
                        "拖角点等比缩放，拖边中点拉伸。Ctrl 切换中心，Shift 切换等比。")
                }
            } else if self.tool == Tool::Move && self.can_edit_reference(image) {
                if self.alternate_mode {
                    self.t("Image copying is unavailable. Turn off copy mode.", "暂不支持复制图片，请关闭复制模式。")
                } else if matches!(self.gesture, Gesture::MoveReference { .. }) {
                    self.t("Pick the destination or enter a distance. Esc cancels.", "指定目标点或输入距离，Esc 取消移动。")
                } else {
                    self.t("Pick a base point or drag the image.", "指定基点或拖动图片。")
                }
            } else if self.can_edit_reference(image) {
                self.t("Right-click for image options. Delete reviews removal. Esc deselects.", "右键查看图片选项，Delete 核对删除，Esc 取消选择。")
            } else {
                self.t("Image on a locked layer.", "图片所在图层已锁定。")
            };
            return format!("{} · {}%   {hint}", image.material, image.opacity);
        }
        if self.reference_image.active() {
            if let Some(height) = self.reference_image.figure_height() {
                return format!("{} · {} · {}",self.t("Scale figure","比例人物"),self.units.length(height as f32),
                    self.t("Click to place. Esc cancels.","单击放置，Esc 取消。"));
            }
            if self.reference_image.face_me {
                return if self.reference_image.sizing() {
                    self.t("Pick a distance for the height or enter a height.", "点取一段距离作为高度，或直接输入高度。")
                } else {
                    self.t("Click the base of the camera-facing picture.", "单击指定朝向相机图片的落脚点。")
                }.into();
            }
            return if self.reference_image.sizing() {
                self.t("Set the width or enter a size. Shift releases the aspect ratio.", "指定宽度或输入尺寸。按住 Shift 解除比例锁定。")
            } else {
                self.t("Click the first corner of the reference image.", "单击放置参考图片的第一个角点。")
            }.into();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.tracing_path() { return self.trace_hint().to_owned(); }
        if let Some(hint) = self.follow_me_hint() {
            return hint.to_owned();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(hint) = self.walkthrough_hint() {
            return hint.to_owned();
        }
        if self.join_segments.open {
            return self.t("Green points will be removed. Corners and branches are kept.",
                          "绿色点将被移除，转角和分支保留。").to_owned();
        }
        if let Some(hint) = self.texture_position_hint() {
            return hint.to_owned();
        }
        if let Some(hint) = self.solid_hint() {
            return hint.to_owned();
        }
        if let Some(hint) = self.precise_scale_hint() {
            return hint.to_owned();
        }
        if self.camera_open {
            return self
                .t(
                    "Camera settings · Adjust the lens and frame for the current view.",
                    "相机设置 · 调整当前视图的镜头与画幅。",
                )
                .to_owned();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(hint) = self.terrain_hint() {
            return hint.into();
        }
        if let Some(hint) = self.annotation_hint() {
            return hint.into();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.model_insert_active() {
            return self.t("Click to place the model origin. Esc cancels.",
                          "单击放置模型原点。按 Esc 取消。").into();
        }
        if self.component_placement_active() {
            return self
                .t(
                    "Click in the model to place the component. Esc cancels.",
                    "单击模型放置组件。按 Esc 取消。",
                )
                .to_owned();
        }
        if self.solid_text_placement() {
            return self.t(
                "Click a surface or the work plane to place the text. Esc cancels.",
                "单击模型表面或工作平面放置文字。按 Esc 取消。",
            ).to_owned();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let (Tool::Extrude, Gesture::Extrude { stop: Some(stop), .. }) = (&self.tool, &self.gesture)
        {
            let (depth, through_only) = (stop.depth_m, stop.through_only);
            let tip = if through_only && self.alternate_mode {
                self.t("Press Ctrl to turn off Keep Base. Push through at", "按 Ctrl 关闭保留底面。贴边分区或圆孔须推穿，输入")
            } else if through_only {
                self.t("Push the panel or disk to the opposite face or enter", "贴边分区或圆孔须一次推到背面，或输入")
            } else if self.alternate_mode {
                self.t("Ctrl turns off Keep Base. Push inwards, or open through at", "按 Ctrl 关闭保留底面。向内推凹，打通请输入")
            } else {
                self.t("Push inwards to recess. Push through at", "向内推凹。推到背面打通，或输入")
            };
            return match self.units.document.through_input(depth) {
                Some(input) => format!("{tip} {input}"),
                None => self.t("The remaining depth exceeds the tool's precision.",
                    "工具精度不足以准确输入剩余厚度。").to_owned(),
            };
        }
        if (self.tool == Tool::Line && self.gesture.drawing_line()
            || self.tool == Tool::Move && self.gesture.moving_freely())
            && let Some(label) = self.line_locks.label(self.chinese)
        {
            return label.into();
        }
        if self.tool == Tool::Move
            && self.gesture.moving_freely()
            && self.line_inference == crate::viewport::LineInference::Off
            && self.viewport.axis_lock.is_none()
        {
            return self
                .t(
                    "Axis inference off. Tap Alt to restore it.",
                    "已关闭轴向吸附。轻按 Alt 恢复。",
                )
                .to_owned();
        }
        let pair = match (&self.tool, &self.gesture) {
            (Tool::Select, _) if self.part_selection.is_some() => {
                let part = self.part_selection.as_ref().unwrap();
                let tip = move_tip(part.vertex().is_some());
                if !part.vertices.is_empty() && part.vertex().is_none() {
                    return if self.chinese {
                        format!(
                            "已选 {} 个点、{} 条边、{} 个面{tip}",
                            part.vertices.len(),
                            part.edges.len(),
                            part.faces.len()
                        )
                    } else {
                        format!(
                            "Selected vertices {}, edges {}, faces {}{tip}",
                            part.vertices.len(),
                            part.edges.len(),
                            part.faces.len()
                        )
                    };
                }
                if part.vertex().is_some() {
                    return format!("{}{tip}", self.t("Vertex selected", "已选顶点"));
                }
                return if self.chinese {
                    format!(
                        "已选 {} 个面、{} 条边{tip}",
                        part.faces.len(),
                        part.edges.len()
                    )
                } else {
                    let faces = if part.faces.len() == 1 {
                        "face"
                    } else {
                        "faces"
                    };
                    let edges = if part.edges.len() == 1 {
                        "edge"
                    } else {
                        "edges"
                    };
                    format!(
                        "{} {faces}, {} {edges} selected{tip}",
                        part.faces.len(),
                        part.edges.len()
                    )
                };
            }
            (Tool::Select, _) if self.is_native() => {
                let binding = key(Tool::Move);
                let hint = self.t(
                    "Double-click a face or edge for its neighbors. Triple-click for connected geometry.",
                    "单击选点、边或面，双击选面和周边或边和邻面，三击选相连几何。",
                );
                return if binding.is_empty() {
                    hint.into()
                } else if self.chinese {
                    format!("{}，按 {binding} 移动。", hint.trim_end_matches('。'))
                } else {
                    format!("{hint} {binding} moves.")
                };
            }
            (Tool::Select, _) if narrow => (
                "Click to select. Middle-drag to orbit, scroll to zoom.",
                "单击选中，中键环绕，滚轮缩放。",
            ),
            (Tool::Select, _) => (
                "Click to select. Middle-drag to orbit, Shift+middle-drag to pan, scroll to zoom.",
                "单击选中。中键拖动环绕，Shift+中键拖动平移，滚轮缩放。",
            ),
            (Tool::Line, gesture) if gesture.drawing_line() && self.viewport.axis_lock.is_some() => (
                "Click the next point. Esc unlocks the axis.",
                "单击下一个点。Esc 解除锁轴。",
            ),
            (Tool::Line, Gesture::Line { .. } | Gesture::Inset { .. })
                if self.line_inference == crate::viewport::LineInference::Off => (
                "Linear inference off. Tap Alt for parallel and perpendicular.",
                "已关闭线性推断。轻按 Alt 仅启用平行和垂直推断。",
            ),
            (Tool::Line, Gesture::Line { .. } | Gesture::Inset { .. })
                if self.line_inference == crate::viewport::LineInference::Relative => (
                "Hover an edge for parallel or perpendicular. Tap Alt for all.",
                "悬停在边上参考平行或垂直方向。轻按 Alt 恢复全部推断。",
            ),
            (Tool::Line, Gesture::Inset { .. }) => (
                "Click inside this face. Return to the start to close. Undo removes a point.",
                "在同一面内点选，点回起点闭合。撤销退回上一个点。",
            ),
            #[cfg(not(target_arch = "wasm32"))]
            (Tool::Line, Gesture::Idle) if self.retyping_line()
                && matches!(&self.last_drawing, Some((_, DrawnProfile::Segment(s))) if s.division.is_some()) => (
                "Type a length or displacement to end the division on an existing edge.",
                "输入长度或位移，将分割线终点移到原有边上。",
            ),
            (Tool::Line, Gesture::Idle) if self.retyping_line() => (
                "Type a length to revise the closing edge or click to start again.",
                "输入长度修改闭合边，或单击另起一条线。",
            ),
            (Tool::Line, Gesture::Line { .. }) if self.retyping_line() => (
                "Type a length to revise the last segment. Move the pointer to continue. Esc ends.",
                "输入长度修改上一段。移动鼠标继续画线，Esc 结束。",
            ),
            (Tool::Line, Gesture::Line { .. }) if self.is_native() => (
                "Click next point. Shift holds direction. Down locks an edge. Alt cycles inference. Esc ends.",
                "单击下一点。Shift 保持方向，↓ 锁参考边，Alt 切换推断，Esc 结束。",
            ),
            (Tool::Line, Gesture::Line { .. }) => (
                "Click the next point. Esc ends the chain.",
                "单击下一个点。Esc 结束连续绘制。",
            ),
            #[cfg(not(target_arch = "wasm32"))]
            (Tool::Line, Gesture::Cut { .. }) => (
                "Click another outer edge across visible coplanar faces. Esc cancels.",
                "单击另一条外边，可跨连续共面区域分割。Esc 取消。",
            ),
            (Tool::Line, Gesture::Idle) if self.is_native() && self.alternate_mode => (
                "Click an outer edge to split or start a closed outline inside a face. Esc cancels.",
                "点外边分割，或在面内起笔画闭合轮廓。Esc 取消。",
            ),
            #[cfg(not(target_arch = "wasm32"))]
            (Tool::Line, Gesture::Idle)
                if self.is_native() && self.viewport.modeling_aids().show_hidden_geometry => (
                "Trace a soft seam from end to end to harden it. Ctrl starts a cut.",
                "沿柔化接缝从端点画到端点可恢复硬边。按 Ctrl 开始分割。",
            ),
            (Tool::Line, _) if self.is_native() => (
                "Draw between outer edges to split faces. Ctrl starts a dedicated cut or closed outline.",
                "连接两条外边可直接分面。按 Ctrl 可专门分割或在面内画闭合轮廓。",
            ),
            (Tool::Line, _) => ("Click the starting point.", "单击直线的起点。"),
            (Tool::Freehand, _) => ("Drag to sketch a curve. Return to the start to close it.", "拖动绘制自由线，回到起点闭合。"),
            (Tool::Rectangle, Gesture::Drawing(..)) if self.plane.rectangle == crate::viewport::RectangleLock::Square =>
                ("Click the opposite corner. ↓ unlocks.", "单击对角，按 ↓ 解锁。"),
            #[cfg(not(target_arch = "wasm32"))]
            (Tool::Rectangle, Gesture::Drawing(start, Some(binding))) if binding.on_border(*start, self.alternate_mode) => {
                if binding.source.is_some() {
                    ("Draw into the face to divide it or outwards for a separate rectangle.", "向面内画可分区，向面外画可新建独立矩形。")
                } else {
                    ("Reference edge only. Draw outwards for a separate rectangle.", "此边只能作参考，可向面外绘制独立矩形。")
                }
            }
            (Tool::Rectangle, Gesture::Drawing(start, Some(binding)))
                if binding.inward.is_none() && binding.on_support(*start) =>
            {
                (
                    "Divide this face. Click the opposite corner or enter the dimensions.",
                    "在当前面上分区。单击对角或输入尺寸。",
                )
            }
            (Tool::Rectangle, Gesture::Drawing(..)) => (
                "Click the opposite corner. Hold Shift for a square or press ↓ near one to lock.",
                "单击对角。按住 Shift 绘制正方形，接近正方形时按 ↓ 锁定。",
            ),
            (Tool::Rectangle, _) if self.alternate_mode => (
                "Click the center. Ctrl switches to corner.",
                "单击中心，Ctrl 切换为从角点绘制。",
            ),
            #[cfg(not(target_arch = "wasm32"))]
            (Tool::Rectangle, Gesture::Idle) if self.last_drawing.is_some() => (
                "Type new dimensions or click to start another rectangle.",
                "输入新尺寸，或单击开始绘制下一个矩形。",
            ),
            (Tool::Rectangle, _) => (
                "Click the first corner. Ctrl switches to center.",
                "单击第一个角，Ctrl 切换为从中心绘制。",
            ),
            (Tool::GuideCircle, Gesture::Drawing(..)) => (
                "Pick the rim or type the guide radius.",
                "点击圆周或输入辅助圆半径。",
            ),
            (Tool::GuideCircle, _) => ("Pick the guide center.", "单击放置辅助圆圆心。"),
            (Tool::Circle, Gesture::Drawing(..)) if self.alternate_mode => (
                "Set the guide radius. Ctrl switches to a face.",
                "指定辅助圆半径。Ctrl 切换为圆面。",
            ),
            (Tool::Circle, _) if self.drawing_surface_circle() => (
                "Pick the rim inside the face or type the radius. Ctrl switches to a guide.",
                "在面内指定圆周或输入半径。Ctrl 切换为辅助圆。",
            ),
            (Tool::Circle, Gesture::Drawing(..)) => (
                "Click the rim. Ctrl switches to a guide.",
                "单击圆周上的一点。Ctrl 切换为辅助圆。",
            ),
            #[cfg(not(target_arch = "wasm32"))]
            (Tool::TwoPointArc, Gesture::Idle)
                if matches!(self.last_drawing, Some((_, DrawnProfile::Fillet { .. }))) =>
            {
                (
                    "Double-click another corner to repeat the setback. Type 12s for segments.",
                    "双击另一个角重复沿边距离。输入 12s 修改段数。",
                )
            }
            (Tool::TwoPointArc, Gesture::Idle) if self.last_drawing.is_some() => (
                "Type a bulge, 1mR for radius or 12s for segments. Click to start another arc.",
                "输入弓高、1mR 改半径或 12s 改段数。单击下一段的起点。",
            ),
            (Tool::Circle | Tool::Polygon, Gesture::Idle) if self.retyping_profile() => (
                "Type a new radius or 12s for sides. Click the next center to continue.",
                "输入新半径或用 12s 修改边数。单击新圆心继续绘制。",
            ),
            (Tool::Circle, _) if self.alternate_mode =>
                ("Click the guide center. Ctrl switches to a face.", "单击辅助圆圆心。Ctrl 切换为圆面。"),
            (Tool::Circle, _) =>
                ("Click the center. Ctrl switches to a guide.", "单击圆心。Ctrl 切换为辅助圆。"),
            (Tool::Polygon, Gesture::Drawing(..)) => {
                ("Click a point to set the radius.", "单击确定多边形的半径。")
            }
            (Tool::Polygon, _) => ("Click the center of the polygon.", "单击多边形的中心。"),
            (
                Tool::Arc,
                Gesture::Arc {
                    through: Some(_), ..
                },
            ) => ("Click the end of the arc.", "单击圆弧的终点。"),
            (Tool::Arc, Gesture::Arc { .. }) => (
                "Click a point the arc passes through.",
                "单击圆弧经过的一点。",
            ),
            (Tool::Arc, _) => ("Click the start of the arc.", "单击圆弧的起点。"),
            (Tool::ChangeAxes, Gesture::Sketch { second: Some(_), .. } | Gesture::ChangeAxes { red: Some(_), .. }) =>
                ("Click to set the green axis direction.", "单击确定绿轴方向。"),
            (Tool::ChangeAxes, Gesture::Sketch { .. } | Gesture::ChangeAxes { .. }) =>
                ("Click along the new red axis.", "单击新红轴方向上的点。"),
            (Tool::ChangeAxes, _) => ("Click the new origin.", "单击新原点。"),
            (Tool::RotatedRectangle, Gesture::Sketch { second: Some(_), .. }) if self.is_native() =>
                ("Click or enter width;angle (500mm;90). Shift holds the angle. Tap Alt to set or clear zero.",
                 "单击或输入宽度;角度（500mm;90）。按住 Shift 固定夹角，轻按 Alt 设置或清除临时基线。"),
            (Tool::RotatedRectangle, Gesture::Sketch { second: None, .. }) if self.is_native() =>
                ("Click or enter length;angle (1500mm;30). Shift holds direction. Tap Alt to pin the plane, then use arrows.",
                 "单击或输入长度;角度（1500mm;30）。按住 Shift 固定方向，轻按 Alt 锁面后用方向键对齐。"),
            (Tool::RotatedRectangle, Gesture::Sketch { second: Some(_), .. }) =>
                ("Set the width. Hold Shift to keep the angle.", "确定宽度，按住 Shift 固定夹角。"),
            (Tool::RotatedRectangle, Gesture::Sketch { second: None, .. }) =>
                ("Set the base length. Hold Shift to keep the direction.", "确定底边长度，按住 Shift 固定方向。"),
            (Tool::TwoPointArc, Gesture::Sketch { second: None, .. }) =>
                ("Click the endpoint or type the chord length.", "单击终点或输入弦长。"),
            #[cfg(not(target_arch = "wasm32"))]
            (
                Tool::TwoPointArc,
                Gesture::Sketch {
                    second: Some(_), ..
                },
            ) if self.plane.arc_corner.is_some() => {
                if self.plane.arc_corner.as_ref().is_some_and(|c| c.source.already_rounded()) {
                    (
                        "Double-click the magenta point or type a larger radius. The original arc stays in place.",
                        "双击洋红色点或输入更大的半径，原弧保留。",
                    )
                } else {
                    (
                        "Type a fillet radius. Double-click the magenta point to trim, or hold Alt to keep both stubs.",
                        "输入圆角半径。双击洋红色点裁角，按住 Alt 保留两段短边。",
                    )
                }
            }
            (
                Tool::TwoPointArc,
                Gesture::Sketch {
                    second: Some(_), ..
                },
            ) => (
                "Click or type the bulge. Add R for radius.",
                "单击或输入弓高。输入半径时在末尾加 R。",
            ),
            (
                Tool::CenterArc | Tool::Pie | Tool::Protractor,
                Gesture::Sketch { second: None, .. },
            ) => (
                "Click to set the reference direction.",
                "单击确定基准方向。",
            ),
            (
                Tool::Protractor,
                Gesture::Sketch {
                    second: Some(_), ..
                },
            ) if self.alternate_mode => (
                "Measure only. Ctrl enables guides.",
                "仅测角，Ctrl 切换为生成辅助线。",
            ),
            (
                Tool::Protractor,
                Gesture::Sketch {
                    second: Some(_), ..
                },
            ) => (
                "Click to place a guide. Ctrl measures only.",
                "单击放置辅助线，Ctrl 切换为仅测角。",
            ),
            (
                Tool::CenterArc | Tool::Pie,
                Gesture::Sketch {
                    second: Some(_), ..
                },
            ) => (
                "Click to set the angle, or enter it below.",
                "单击确定角度，或在下方输入数值。",
            ),
            (Tool::Protractor, _) => (
                "Click the vertex or drag to set the axis. Ctrl toggles guides.",
                "单击顶点或拖动定轴，Ctrl 切换辅助线。",
            ),
            (Tool::RotatedRectangle | Tool::TwoPointArc | Tool::CenterArc | Tool::Pie, _) => {
                ("Click the first point.", "单击第一个点。")
            }
            (Tool::GuidePoint, _) => ("Click to place a guide point.", "单击放置辅助点。"),
            (
                Tool::Tape,
                Gesture::Measure {
                    start,
                    end: Some(end),
                    ..
                },
            ) => {
                return format!(
                    "{} {}",
                    self.t("Distance", "距离"),
                    self.units.length(separation(*start, *end))
                );
            }
            (Tool::Tape, Gesture::TapeGuide { .. }) => (
                "Click to place a parallel guide line.",
                "单击放置平行辅助线。",
            ),
            (
                Tool::Tape,
                Gesture::Measure {
                    from_point: true, ..
                },
            ) if self.tape_mode == TapeMode::Lines => (
                "Pick another endpoint to measure, or click in space to place a guide point.",
                "点另一端点测距，或在空白处单击放置辅助点。",
            ),
            (Tool::Tape, Gesture::Measure { .. }) if self.tape_mode == TapeMode::Points => (
                "Click to place a guide point at the measured distance.",
                "单击在测得的位置放置辅助点。",
            ),
            (Tool::Tape, Gesture::Measure { .. }) => (
                "Click the second point to measure the distance.",
                "单击第二个点，测量两点距离。",
            ),
            (Tool::Tape, _) if self.tape_mode == TapeMode::Lines => (
                "Click an edge or a visible axis to pull a parallel guide.",
                "单击边或可见坐标轴拉出平行辅助线。",
            ),
            (Tool::Tape, _) => ("Click the first point.", "单击起点。"),
            (Tool::Move, Gesture::PickLinked) => (
                "Pick a vertex, edge or face. Esc leaves linked movement.",
                "选取顶点、边或面。Esc 退出联动移动。",
            ),
            #[cfg(not(target_arch = "wasm32"))]
            (Tool::Move, Gesture::MoveGuide { .. }) if self.alternate_mode => (
                "Place a copy of this guide or enter a displacement.",
                "放置辅助对象副本或输入位移。",
            ),
            (Tool::Move, Gesture::MoveGuide { .. }) => (
                "Move this guide. Press Ctrl to copy.",
                "移动辅助对象，按 Ctrl 复制。",
            ),
            #[cfg(not(target_arch = "wasm32"))]
            (Tool::Move | Tool::Rotate, _) if self.gesture.section_preview_failed() => (
                "Section preview unavailable. Adjust the position or press Esc.",
                "无法预览剖面，请调整位置或按 Esc 取消。",
            ),
            (Tool::Rotate, Gesture::Rotate { section: Some(_), arm: None, .. }) => (
                "Pick a reference direction for the section. Esc cancels.",
                "选取剖面旋转的参考方向。Esc 取消。",
            ),
            (Tool::Move, Gesture::MoveSection { .. }) => (
                "Move the section plane. Click or enter a displacement. Esc cancels.",
                "移动剖面，单击落位或输入位移。Esc 取消。",
            ),
            (Tool::Rotate, Gesture::Rotate { section: Some(_), arm: Some(_), .. }) => (
                "Click or enter the angle to rotate the section. Esc cancels.",
                "单击或输入角度旋转剖面。Esc 取消。",
            ),
            (Tool::Move, Gesture::MoveLinked { .. } | Gesture::Move { .. })
                if self.part_selection.is_some() && self.alternate_mode => (
                "Copy to a point, drag from a new base or enter X,Y,Z. Ctrl switches to Move.",
                "单击落点复制，或从新基点拖动。可输入 X,Y,Z 位移，Ctrl 切回移动。",
            ),
            (Tool::Move, Gesture::MoveLinked { .. } | Gesture::Move { .. })
                if self.part_selection.as_ref().is_some_and(|p| p.parts().all(|row| row.closed() || row.has_geometry())) => (
                "Move to a point, drag from a new base or enter X,Y,Z. Ctrl copies.",
                "单击落点移动，或从新基点拖动。可输入 X,Y,Z 位移，Ctrl 复制。",
            ),
            (Tool::Move, Gesture::MoveLinked { .. }) if self.alternate_mode => (
                "Copy edges and faces. Pick a destination or enter X,Y,Z. Ctrl moves instead.",
                "复制边和面。单击目标点或输入 X,Y,Z 位移，Ctrl 切回移动。",
            ),
            #[cfg(not(target_arch = "wasm32"))]
            (Tool::Move, Gesture::MoveLinked { grip, .. }) if !grip.elements.is_empty() => (
                "Move selection. Pick a destination or enter X,Y,Z.",
                "移动选区。单击目标点或输入 X,Y,Z 位移。",
            ),
            (Tool::Move, Gesture::MoveLinked { grip, .. }) if grip.connected => (
                "Move connected geometry. Pick a point or enter X,Y,Z.",
                "移动相连几何。单击目标点或输入 X,Y,Z 位移。",
            ),
            (Tool::Move, Gesture::MoveLinked { grip, .. }) => match grip.kind {
                "vertex" => ("Move vertex. Pick a point or enter X,Y,Z.", "移动顶点。单击目标点或输入 X,Y,Z 位移。"),
                "edge" => ("Move edge. Pick a point or enter X,Y,Z.", "移动边。单击目标点或输入 X,Y,Z 位移，Ctrl 复制。"),
                _ => ("Move face and holes. Pick a point or enter X,Y,Z.", "移动面和孔环。单击目标点或输入 X,Y,Z 位移，Ctrl 复制。"),
            },
            (Tool::Move, Gesture::MoveBoundary { grip, .. }) if grip.divider() => (
                "Slide the straight divider or enter a signed distance.",
                "沿支承边移动整条分界线，或输入带正负号的距离。",
            ),
            (Tool::Move, Gesture::MoveBoundary { .. }) => (
                "Move perpendicular to the edge or enter a distance. Use + to enlarge and − to shrink.",
                "沿垂直于洞边的方向移动，或输入距离。正数扩大，负数缩小。",
            ),
            (Tool::Move, Gesture::Move { .. }) if self.alternate_mode => (
                "Click to place the copy. Ctrl switches to move.",
                "单击放置副本。Ctrl 切回移动。",
            ),
            (Tool::Move, Gesture::Move { .. }) => (
                "Click to place the object. Ctrl switches to copy.",
                "单击放置对象。Ctrl 切换复制。",
            ),
            (Tool::Move, _) => (
                "Drag an object, or click its start and destination.",
                "拖动对象，或依次单击基点和目标点。",
            ),
            (Tool::Rotate, Gesture::Idle) if self.part_selection.is_some() && self.alternate_mode => (
                "Pick a center to rotate a copy. Ctrl switches to the original.",
                "点选旋转中心以旋转副本。Ctrl 切回原件。",
            ),
            (Tool::Rotate, Gesture::Idle) if self.local_selection() && !self.alternate_mode => (
                "Pick a center and reference. Rotate an island or fold along a shared axis edge. Ctrl copies.",
                "点中心和基准方向，旋转连通片或沿平行坐标轴的共边折起。Ctrl 复制。",
            ),
            (Tool::Rotate, Gesture::Rotate { arm: Some(_), .. }) if self.is_native() => {
                if self.alternate_mode {
                    ("Click or enter an angle to rotate a copy. Ctrl toggles copy.", "单击或输入角度旋转副本，Ctrl 切换复制。")
                } else {
                    ("Click or enter an angle to rotate. Ctrl toggles copy.", "单击或输入角度旋转，Ctrl 切换复制。")
                }
            }
            (Tool::Rotate, Gesture::Rotate { arm: Some(_), .. }) => {
                if self.alternate_mode {
                    ("Click to rotate a copy. Ctrl toggles copy.", "单击旋转副本，Ctrl 切换复制。")
                } else {
                    ("Click to rotate. Ctrl toggles copy.", "单击确定角度，Ctrl 切换复制。")
                }
            }
            (Tool::Rotate, Gesture::Rotate { .. }) if self.part_selection.is_some() && self.alternate_mode => (
                "Pick a reference direction for the copy. Ctrl switches to the original.",
                "指定副本的基准方向。Ctrl 切回原件。",
            ),
            (Tool::Rotate, Gesture::Rotate { .. }) => (
                "Drag from the reference direction to the final angle, or click the reference.",
                "从参考方向拖动到目标角度，或先单击设定参考方向。",
            ),
            (Tool::Rotate, _) if self.is_native() && self.selected.is_empty() && self.selected_guides.is_empty() => (
                "Click an edge, face or group to set the pivot. Drag to set the axis.",
                "点边、面或组设置旋转中心。拖动可定轴。",
            ),
            (Tool::Rotate, _) => (
                "Click the center or drag an axis. Shift holds the plane. Arrows lock it.",
                "单击旋转中心或拖动定轴，方向键锁面，Shift 保持当前方向。",
            ),
            (Tool::Scale, Gesture::Scale { .. }) if self.is_native() => (
                "Enter factors or sizes with units. Use semicolons between axes. Ctrl toggles center, Shift uniform.",
                "输入倍率或带单位的尺寸，多轴用分号分隔。Ctrl 切换中心，Shift 切换等比。",
            ),
            #[cfg(not(target_arch = "wasm32"))]
            (Tool::Scale, Gesture::Idle) if self.last_scale_grip().is_some() => (
                "Type a factor or size to revise the last scale. Pick a grip to start a new scale.",
                "输入新倍率或目标尺寸可修正上次缩放。选择手柄可开始下一次缩放。",
            ),
            (Tool::Scale, _) if self.geometry_and_guides() => (
                "Pick a grip to scale the object. Guides stay in place.",
                "选择手柄缩放对象，辅助对象保留在原位。",
            ),
            (Tool::Scale, _) if self.is_native() => (
                "Select an unlocked object or component instance and pick a grip.",
                "选择一个未锁定的对象或组件实例，单击或拖动缩放手柄。",
            ),
            (Tool::Scale, Gesture::Scale { .. }) => {
                ("Click to set the new size.", "单击确定缩放后的大小。")
            }
            (Tool::Scale, _) => (
                "Select objects and drag a face, edge, or corner grip.",
                "选中对象，拖动面、边或角点控制柄缩放。",
            ),
            (Tool::Flip, _) if self.geometry_and_guides() && self.alternate_mode => (
                "Pick a plane to flip a copy. Guides stay in place.",
                "单击平面翻转副本，辅助对象保留在原位。",
            ),
            (Tool::Flip, _) if self.geometry_and_guides() => (
                "Pick a plane to flip the object. Guides stay in place. Ctrl toggles copy.",
                "单击平面翻转对象，辅助对象保留在原位。按 Ctrl 切换复制。",
            ),
            (Tool::Flip, _) if self.alternate_mode => (
                "Click a plane to flip a copy. Ctrl switches to the original.",
                "单击平面翻转副本。按 Ctrl 切回原对象。",
            ),
            (Tool::Flip, _) => (
                "Click a plane to flip. Arrow keys pick a plane; Ctrl switches to copy.",
                "单击平面翻转。方向键选择平面，按 Ctrl 切换复制。",
            ),
            (Tool::Offset, Gesture::Offset { .. }) => (
                "Move the pointer to set the offset, then click or enter a distance.",
                "移动指针设定偏移量，再单击确认或输入距离。",
            ),
            (Tool::Offset, _) if self.last_offset.is_some() => (
                "Click a face to offset, or double-click to repeat the last distance.",
                "单击面开始偏移，或双击面重复上次距离。",
            ),
            (Tool::Offset, _) => ("Click the face to offset.", "单击要偏移的面。"),
            (Tool::Extrude, Gesture::Extrude { .. }) if self.alternate_mode => (
                "Keep the base. Click or enter a distance to apply.",
                "保留底面。单击确认或输入距离。",
            ),
            #[cfg(not(target_arch = "wasm32"))]
            (Tool::Extrude, Gesture::Extrude { levels, .. }) if !levels.is_empty() => (
                "Click an adjoining face to match its level, or enter a distance.",
                "单击邻面接平，或输入推拉距离。",
            ),
            (Tool::Extrude, Gesture::Extrude { .. }) => (
                "Move the pointer, then click or enter a distance.",
                "移动指针预览推拉，单击确认或输入距离。",
            ),
            (Tool::Extrude, Gesture::Idle) if self.last_drawing.is_some() => (
                "Type a new total distance. Click for a new pull or double-click to repeat.",
                "输入总距离修改上次推拉。单击开始新推拉，双击重复上次距离。",
            ),
            (Tool::Extrude, _) if self.last_pull.is_some() => (
                "Click a face to pull. Double-click to repeat the last distance.",
                "单击面开始推拉，双击面重复上次推拉距离。",
            ),
            (Tool::Extrude, _) if self.is_native() => (
                "Hover to highlight a face, then click inside it. No preselection needed.",
                "悬停查看面轮廓，单击面内开始推拉。无需预选对象。",
            ),
            (Tool::Extrude, _) => (
                "Click a loose face to push or pull.",
                "单击要推拉的独立面。",
            ),
            (Tool::Erase, _) if self.is_native() => (
                "Sweep edges or guides separately and confirm. Shift hides, Ctrl softens, Ctrl+Shift restores.",
                "分开划过边和辅助对象，松开后确认。Shift 隐藏，Ctrl 柔化，Ctrl+Shift 恢复。",
            ),
            (Tool::Erase, _) => (
                "Click or drag to erase. Shift hides, Ctrl softens, Ctrl+Shift restores edges.",
                "单击或拖动擦除。Shift 隐藏，Ctrl 柔化，Ctrl+Shift 恢复边线。",
            ),
            (Tool::Bevel, _) if self.is_native() && self.bevel.vertex_mode() => (
                "Pick a corner, move and click or type a distance. 4s sets segments, 0.5p sets profile.",
                "点选顶点，移动后单击或输入距离。4s 设置分段，0.5p 设置轮廓。",
            ),
            (Tool::Bevel, _) if self.is_native() => (
                "Pick an edge, move and click or type a size. Ctrl cycles measures. 1s makes a chamfer.",
                "点选棱边，移动后单击或输入尺寸。Ctrl 切换尺寸方式，1s 为平面倒角。",
            ),
            (Tool::Bevel, _) if self.bevel.vertex_mode() => (
                "Bevel & Fillet · Select corners to preview. Press Enter to apply.",
                "倒角与圆角 · 选择顶点预览，按 Enter 应用。",
            ),
            (Tool::Bevel, _) => (
                "Bevel & Fillet · Select edges to preview. Press Enter to apply.",
                "倒角与圆角 · 选择边线预览，按 Enter 应用。",
            ),
            (Tool::Paint, _) if self.paint_sample_armed && self.paint_edges => (
                "Eyedropper · Click an edge to sample. Alt or Esc cancels.",
                "吸管 · 单击边线取样，按 Alt 或 Esc 取消。",
            ),
            (Tool::Paint, _) if self.paint_sample_armed => (
                "Eyedropper · Click a surface to sample. Alt or Esc cancels.",
                "吸管 · 单击表面取样，按 Alt 或 Esc 取消。",
            ),
            (Tool::Paint, _) if self.paint_edges => (
                "Edges only · Click to paint or Alt-click to sample. Choose Default to reset.",
                "仅边线 · 单击涂装，Alt 单击取样，选默认材质可还原。",
            ),
            (Tool::Paint, _) if self.is_native() => (
                "Choose a material and click to paint. Tap Alt for the eyedropper or hold Alt to sample.",
                "选取材质后单击涂刷。轻按 Alt 启用吸管，按住 Alt 可连续取样。",
            ),
            (Tool::Paint, _) if self.paint_material.is_some() || self.paint_default => (
                "Click to paint. Hold Alt and click to sample a material.",
                "单击涂刷。按住 Alt 单击可吸取材质。",
            ),
            (Tool::Paint, _) => (
                "Choose a material or hold Alt and click to sample one.",
                "选取材质，或按住 Alt 单击吸取材质。",
            ),
            (Tool::Orbit, _) => (
                "Left-drag to orbit, Shift+left-drag to pan, scroll to zoom.",
                "左键拖动环绕，Shift+左键拖动平移，滚轮缩放。",
            ),
            (Tool::Zoom, _) if self.is_native() => (
                "Drag to zoom. In perspective, Shift-drag or type 35mm or 60deg to change the lens.",
                "上下拖动缩放。透视下按住 Shift 拖动调整镜头，也可输入 35mm 或 60deg。",
            ),
            (Tool::Zoom, _) => (
                "Drag up to zoom in or down to zoom out.",
                "向上拖动拉近，向下拖动拉远。",
            ),
            (Tool::ZoomWindow, _) => (
                "Drag a box around the area to enlarge.",
                "拖框放大框内区域。",
            ),
            (Tool::Pan, _) => ("Left-drag to pan.", "左键拖动平移。"),
        };
        let hint = self.t(pair.0, pair.1);
        if let Some(degrees) = self.plane.last_angle {
            return format!(
                "{} · {hint}",
                self.units.document.length.angle(f64::from(degrees))
            );
        }
        if let Some(label) = self.plane.label(self.chinese) {
            return format!("{label} · {hint}");
        }
        if let Some(axis) = self.viewport.axis_lock {
            let name = axis.name();
            if self.chinese {
                format!("锁定 {name} 轴 · {hint}")
            } else {
                format!("{name} locked · {hint}")
            }
        } else {
            hint.to_owned()
        }
    }
}

fn separation(a: [f32; 3], b: [f32; 3]) -> f32 {
    Vec3::from_array(a).distance(Vec3::from_array(b))
}

#[test]
fn opening_border_uses_final_plane_and_corner_mode() {
    use crate::viewport::PlaneAnchor;
    let start = PlaneAnchor { position: [0.; 3], normal: [0.,0.,1.], x_hint:None };
    let bound = RectangleBinding { source: None, support: start.normal, inward: Some(Vec3::Y) };
    let other = PlaneAnchor { normal: [1.,0.,0.], ..start };
    assert!(bound.divides(start, [1.,2.,0.], false));
    assert!(!bound.divides(start, [1.,-2.,0.], false));
    assert!(!bound.divides(start, [1.,2.,0.], true));
    assert!(!bound.divides(other, [0.,2.,3.], false));
    // An interior pick is just a positional reference after a change of plane.
    let interior = RectangleBinding { inward: None, ..bound };
    assert!(interior.divides(start, [1.,2.,0.], true));
    assert!(!interior.divides(other, [0.,2.,3.], false));
    assert!(!interior.divides(PlaneAnchor { normal: [5e-7,0.,1.], ..start }, [1.,2.,0.], false));
}

#[test]
fn customizable_tools_have_distinct_visible_rail_icons() {
    let ctx = Context::default();
    let icons = chrome::Icons::new(&ctx);
    let textures = ctx.tex_manager().write().take_delta();
    let mut masks = Vec::new();
    for action in super::actions::actions() {
        let super::Action::Tool(tool) = action else {
            continue;
        };
        let image = icons
            .rail_image(tool.icon())
            .unwrap_or_else(|| panic!("missing {tool:?}"));
        let texture = image.load_for_size(&ctx, Vec2::splat(48.0)).unwrap();
        let (_, upload) = textures
            .set
            .iter()
            .find(|(id, _)| Some(*id) == texture.texture_id())
            .unwrap();
        let egui::ImageData::Color(mask) = &upload.image;
        assert!(
            mask.pixels.iter().any(|pixel| pixel.a() > 0),
            "blank {tool:?}"
        );
        assert!(!masks.contains(&mask), "duplicate artwork for {tool:?}");
        masks.push(mask);
    }
    assert!(masks.len() > Tool::RAIL.len());
}
