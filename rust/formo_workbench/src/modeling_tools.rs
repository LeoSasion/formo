use eframe::egui::{self, Context, Key, Vec2};
use glam::Vec3;
use serde_json::{Value, json};

use super::Workbench;
use crate::chrome;
use crate::sketch::{InferenceOptions, SketchMode};
use crate::viewport::{
    ConstructionPoint, OffsetReference, ScaleGrip, TransformPreview, ViewportResponse, ViewportTool,
};

#[path = "tool_values.rs"]
mod tool_values;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tool {
    Select,
    Line,
    Rectangle,
    Circle,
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
            Self::Circle => ("Circle", "圆", "circle", Some((C, "C"))),
            Self::Polygon => ("Polygon", "多边形", "polygon", None),
            Self::Arc => ("3-Point Arc", "三点圆弧", "arc3", Some((J, "J"))),
            Self::RotatedRectangle => ("Rotated Rectangle", "旋转矩形", "rectangle", None),
            Self::TwoPointArc => ("2-Point Arc", "两点圆弧", "arc3", None),
            Self::CenterArc => ("Center Arc", "圆心弧", "arc3", None),
            Self::Pie => ("Pie", "扇形", "arc3", None),
            Self::Protractor => ("Protractor", "量角器", "rotate", None),
            Self::Freehand => ("Freehand", "自由线", "line", None),
            Self::ChangeAxes => ("Change Axes", "调整绘图轴", "guide_point", None),
            Self::Extrude => ("Extrude", "拉伸", "pushpull", Some((P, "P"))),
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

/// A face, edge or scale cage slot is local to the supplying document
/// and revision. The command layer rechecks topology handles for subelements.
pub(super) struct LocalEdit {
    session: String,
    revision: String,
    id: String,
    index: usize,
}

/// A border snap can also be used as a reference for a separate rectangle.
/// Resolve the choice from the final drawing plane and center mode.
pub(super) struct RectangleBinding {
    source: Option<LocalEdit>,
    support: [f64; 3],
    inward: Option<Vec3>,
}

impl RectangleBinding {
    fn on_support(&self, start: crate::viewport::PlaneAnchor) -> bool {
        let a = glam::DVec3::from(self.support);
        let b = glam::DVec3::from(start.normal);
        a.cross(b).length_squared() < 1e-24
    }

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

#[derive(Default)]
pub(super) enum Gesture {
    #[default]
    Idle,
    Drawing(crate::viewport::PlaneAnchor, Option<RectangleBinding>),
    Arc {
        start: ConstructionPoint,
        through: Option<[f32; 3]>,
    },
    Sketch {
        start: ConstructionPoint,
        second: Option<[f32; 3]>,
    },
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Inset {
        source: LocalEdit,
        points: Vec<ConstructionPoint>,
    },
    Line {
        points: Vec<ConstructionPoint>,
        owner: Option<String>,
    },
    #[cfg(not(target_arch = "wasm32"))]
    Cut {
        session: String,
        base: String,
        id: String,
        start: ConstructionPoint,
        pick: crate::viewport::CutPick,
    },
    Measure {
        start: [f32; 3],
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
    PickLinked,
    MoveLinked {
        source: LocalEdit,
        grip: crate::viewport::LinkedGrip,
    },
    MoveBoundary {
        source: LocalEdit,
        grip: crate::viewport::BoundaryGrip,
    },
    Rotate {
        ids: Vec<String>,
        center: crate::viewport::PlaneAnchor,
        arm: Option<[f64; 3]>,
    },
    Scale { grip: ScaleGrip, source: Option<LocalEdit> },
    Offset {
        id: String,
        reference: OffsetReference,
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

    pub(super) fn drawing_line(&self) -> bool {
        match self {
            Self::Line { .. } | Self::Inset { .. } => true,
            #[cfg(not(target_arch = "wasm32"))]
            Self::Cut { .. } => true,
            _ => false,
        }
    }

    fn matches_selection(&self, selected: &[String]) -> bool {
        match self {
            Self::Drawing(_, Some(RectangleBinding { source: Some(source), .. }))
            | Self::Scale { source: Some(source), .. }
            | Self::MoveLinked { source, .. }
            | Self::MoveBoundary { source, .. } | Self::Inset { source, .. } =>
                selected == std::slice::from_ref(&source.id),
            #[cfg(not(target_arch = "wasm32"))]
            Self::Cut { id, .. } => selected == std::slice::from_ref(id),
            Self::Move { ids, .. } | Self::Rotate { ids, .. } => ids == selected && !ids.is_empty(),
            Self::Line { owner: Some(id), .. } | Self::Extrude { id, .. }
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
        scale_center: bool,
        scale_uniform: bool,
    ) -> ViewportTool<'_> {
        match (tool, gesture) {
            (Tool::Select | Tool::Bevel, _) => ViewportTool::Select,
            (Tool::Line, gesture) => {
                let (points, divide): (&[_], _) = match gesture {
                    Gesture::Line { points, .. } | Gesture::Inset { points, .. } => (points.as_slice(), false),
                    #[cfg(not(target_arch = "wasm32"))]
                    Gesture::Cut { start, .. } => (std::slice::from_ref(start), true),
                    _ => (&[], false),
                };
                ViewportTool::Line {
                    outline: if matches!(gesture, Gesture::Inset { .. }) { points } else { &[] },
                    divide,
                    start: points.last().copied(),
                    close: (points.len() >= 3).then(|| points[0].position),
                }
            }
            (Tool::Rectangle | Tool::Circle | Tool::Polygon, gesture) => {
                let anchor = match gesture {
                    Gesture::Drawing(point, _) => Some(*point),
                    _ => None,
                };
                if tool == Tool::Rectangle {
                    ViewportTool::Rectangle(anchor)
                } else if tool == Tool::Circle && sides == 24 {
                    ViewportTool::Circle(anchor.map(crate::viewport::PlaneAnchor::display))
                } else {
                    ViewportTool::Polygon {
                        center: anchor.map(crate::viewport::PlaneAnchor::display),
                        sides,
                    }
                }
            }
            (Tool::Tape, Gesture::TapeGuide { source, .. }) => {
                ViewportTool::TapeGuide { source: *source }
            }
            (Tool::Tape, Gesture::Measure { start, end }) => ViewportTool::Tape {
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
            (Tool::Move, Gesture::PickLinked) => ViewportTool::MoveLinked(None),
            (Tool::Move, Gesture::MoveLinked { grip, .. }) => ViewportTool::MoveLinked(Some(grip)),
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
                about_center: scale_center,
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
        if self.join_segments.open {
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
            let modifiers = ctx.input(|i| i.modifiers);
            if let Some(hits) = response.box_hits {
                self.select(hits, modifiers);
            } else if response.clicked {
                self.select_picked_entity(response.object, modifiers);
            }
            return;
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
        if self.tool == Tool::Bevel {
            self.accept_bevel(ctx, response);
            return;
        }
        if self.paste_pending {
            if response.clicked && self.paste_reference().is_some()
                && let Some(point) = response.point
            {
                self.paste_pending = false;
                self.edit(ctx, json!({"op":"paste", "point":point.position}));
            }
            return;
        }
        if self.tool.has_plane() && matches!(self.gesture, Gesture::Idle) {
            if response.clicked && self.plane.locked()
                && matches!(self.tool, Tool::Rotate | Tool::Protractor)
                && let Some(center) = response.point
                && self.plane.hint().map(|n| n.map(|v| v as f32)) != Some(center.normal)
            {
                // A dragged axis supersedes the previous arrow lock.
                self.plane = Default::default();
            }
            self.plane.observe(response.plane_surface, response.plane_edge, response.clicked);
        }
        if let Some(point) = response.point {
            self.value_point = Some(response.anchor.unwrap_or_else(|| point.into()));
            self.value_eye = response.eye;
        }
        if let Some(distance) = response.offset_distance {
            self.value_offset = distance;
        }
        if let Some(height) = response.extrude_height {
            self.value_extrusion = height;
        }
        if self.tool == Tool::Erase && !response.erase_ids.is_empty() {
            self.edit(ctx, json!({ "op": "erase", "ids": response.erase_ids, "mode": response.erase_mode }));
        }
        if let Some(hits) = response.box_hits {
            self.group_click = None;
            self.select(hits, ctx.input(|input| input.modifiers));
            return;
        }
        if let Some(pick) = response.boundary_pick {
            if self.tool != Tool::Move || self.alternate_mode || !self.hidden_selection.is_empty() {
                return;
            }
            if matches!(self.gesture, Gesture::PickLinked) {
                if let crate::viewport::BoundaryPick::Linked(id, grip) = pick {
                    let Some(source) = self.bind_pick(&id, grip.index) else { return };
                    self.transform_preview = None;
                    self.value_point = None;
                    self.gesture = Gesture::MoveLinked { source, grip };
                } else {
                    self.error = Some(self.t(
                        "Pick one visible vertex, edge or face on an editable object.",
                        "请在可编辑的独立对象上选取一个可见的顶点、边或面。",
                    ).into());
                }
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
            self.gesture = Gesture::MoveBoundary { source, grip };
            if !response.transform_released {
                return;
            }
        } else if let Some((object, anchor)) = response.drag_anchor {
            self.transform_click(ctx, object, anchor, None);
        }
        if !response.clicked {
            return;
        }
        let point = response.point;
        let object = response.object;
        match self.tool {
            Tool::Freehand => {}
            Tool::Select => {
                let modifiers = ctx.input(|input| input.modifiers);
                if self.double_click_group(
                    ctx,
                    object
                        .as_deref()
                        .filter(|_| !modifiers.ctrl && !modifiers.shift),
                ) {
                    return;
                }
                if response.outside_group && !modifiers.ctrl && !modifiers.shift {
                    self.edit_group(ctx, None);
                } else {
                    self.select_picked_entity(object, modifiers);
                }
            }
            Tool::Line => {
                #[cfg(not(target_arch = "wasm32"))]
                if self.is_native() && (matches!(self.gesture, Gesture::Cut { .. } | Gesture::Inset { .. })
                    || matches!(self.gesture, Gesture::Idle) && (self.alternate_mode || response.cut_requested))
                {
                    if matches!(self.gesture, Gesture::Inset { .. })
                        || matches!(self.gesture, Gesture::Idle)
                            && matches!(response.partition_target, crate::viewport::PartitionTarget::Face { .. })
                    {
                        self.stroke_click(ctx, point, response.partition_target);
                    } else {
                        self.cut_click(ctx, point.zip(response.cut_feature));
                    }
                    return;
                }
                if let Some(point) = point {
                    self.line_click(ctx, point, response.eye);
                }
            }
            Tool::Rectangle | Tool::Circle | Tool::Polygon => {
                if let Some(point) = point {
                    #[cfg(not(target_arch = "wasm32"))]
                    if self.is_native() && self.tool == Tool::Rectangle {
                        use crate::viewport::PartitionTarget;
                        let anchor = response.anchor.unwrap_or_else(|| point.into());
                        if matches!(self.gesture, Gesture::Drawing(..)) {
                            self.native_rectangle(ctx, anchor.position, None);
                            return;
                        }
                        if !matches!(self.gesture, Gesture::Idle) {
                            return;
                        }
                        match response.partition_target {
                            PartitionTarget::Blocked => {
                                self.error = Some(self.t(
                                    "Choose one unobstructed face on an independent object.",
                                    "请在一个可编辑独立对象上选择清晰可见的面。",
                                ).into());
                                return;
                            }
                            PartitionTarget::Face { id, face, support } => {
                                if let Some(source) = self.bind_pick(&id, face) {
                                    self.gesture = Gesture::Drawing(anchor, Some(RectangleBinding {
                                        source: Some(source), inward: None,
                                        support,
                                    }));
                                }
                                return;
                            }
                            PartitionTarget::Border { owner, support, inward } => {
                                let source = owner.and_then(|(id, face)| self.bind_pick(&id, face));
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
                    self.sketch_click(ctx, point);
                }
            }
            Tool::Tape => {
                if let Some(point) = point {
                    self.tape_click(ctx, point.position, response.edge);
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
                if response.transform_released && !self.busy {
                    self.cancel_transform();
                }
            }
            Tool::Scale => {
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
                            let Some(slot) = self.viewport.editable_source(&self.selected) else {
                                self.scale_unavailable();
                                return;
                            };
                            let id = self.selected[0].clone();
                            let Some(pick) = self.bind_pick(&id, slot) else { return };
                            Some(pick)
                        } else { None };
                        self.gesture = Gesture::Scale { grip, source };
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
                if let Gesture::Offset { id, .. } = &self.gesture {
                    if let Some(distance) = response.offset_distance.filter(|d| d.abs() >= 0.0001) {
                        let command = json!({ "op":"offset", "id":id, "distance":distance });
                        self.edit_gesture(ctx, command, Gesture::Idle);
                    }
                } else if let (Some(id), Some(reference)) = (object, response.offset_reference) {
                    self.value_offset = 0.0;
                    self.selected = vec![id.clone()];
                    self.gesture = Gesture::Offset { id, reference };
                } else if self.is_native() {
                    self.error = Some(self.t(
                        "Pick a single visible face to offset. Hide overlapping faces first.",
                        "请选择一个清晰可见的独立面偏移。面重叠时请先隐藏其他对象。",
                    ).to_owned());
                }
            }
            Tool::Extrude => {
                if let Gesture::Extrude { id, .. } = &self.gesture {
                    if let Some(height) = response
                        .extrude_height
                        .filter(|height| height.abs() >= 0.0001)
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
                    self.selected = vec![id.clone()];
                    if profile {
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
                    } else {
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
        if self.gesture.linked() {
            self.reset_model_gesture();
            self.tool = Tool::Select;
            return true;
        }
        if self.transform_preview.is_none()
            && !(self.is_native()
                && matches!(self.gesture, Gesture::Extrude { .. } | Gesture::Offset { .. }
                    | Gesture::Drawing(_, Some(_))))
            && !matches!(
                self.gesture,
                Gesture::Move { .. } | Gesture::MoveBoundary { .. } | Gesture::Rotate { .. } | Gesture::Scale { .. }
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
        self.value_point = None;
        self.value_offset = 0.0;
        self.value_text.clear();
    }

    fn scale_unavailable(&mut self) {
        self.cancel_transform();
        self.error = Some(self.t("Select one visible, unlocked independent group.",
            "缩放时请选择一个可见、未锁定的独立对象。").into());
    }

    pub(super) fn apply_scale(&mut self, ctx: &Context, grip: ScaleGrip, factor: [f64; 3]) {
        let native = self.is_native();
        let preview = factor.map(|v| v as f32);
        if native {
            let slot = self.viewport.editable_source(&self.selected);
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
        let command = if native {
            json!({"op":"scale", "id":self.selected[0], "anchor":grip.fractions(self.alternate_mode),
                "factors":factor})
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
        self.edit_gesture(ctx, command, Gesture::Idle);
    }

    pub(super) fn push_pull(&mut self, ctx: &Context, id: String, height: f64) {
        let keep_base = self.alternate_mode || ctx.input(|input| input.modifiers.ctrl);
        let mut command = json!({ "op":"push_pull", "id":id, "height":height, "keep_base":keep_base });
        if let Gesture::Extrude { region: Some(face), .. } = self.gesture {
            command["region"] = json!(face);
        }
        self.edit_gesture(ctx, command, Gesture::Idle);
    }

    fn bind_pick(&mut self, id: &str, index: usize) -> Option<LocalEdit> {
        let session = self.session.clone()?;
        let revision = self.modeling.revision()?.to_owned();
        self.selected = vec![id.to_owned()];
        self.hidden_selection.clear();
        self.error = None;
        Some(LocalEdit { session, revision, id: id.to_owned(), index })
    }

    pub(super) fn edit_gesture(&mut self, ctx: &Context, command: Value, gesture: Gesture) {
        if self.session.is_some() && !self.busy {
            if let Gesture::Drawing(_, Some(RectangleBinding { source: Some(source), .. }))
                | Gesture::Extrude { source: Some(source), .. }
                | Gesture::Scale { source: Some(source), .. }
                | Gesture::MoveLinked { source, .. }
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
            if self.is_native() && !self.gesture.matches_selection(&self.selected) {
                self.cancel_native_line();
                self.cancel_transform();
                self.error = Some(self.t(
                    "Selection changed. Pick the target again.",
                    "选择已更改，请重新选择操作目标。",
                ).to_owned());
                return;
            }
            self.pending_gesture = Some(gesture);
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
        if let Gesture::Line { points, owner } = &self.gesture {
            if points.len() <= 1 || !self.can_undo {
                self.viewport.axis_lock = None;
                self.gesture = Gesture::Idle;
            } else {
                let next = Gesture::Line {
                    points: points[..points.len() - 1].to_vec(),
                    owner: if points.len() == 2 { None } else { owner.clone() },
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
            self.error = Some(self.t("Select one visible independent object.",
                "分割时请只选中一个可见的独立对象。").into());
            return;
        }
        if let Gesture::Cut { session, base, .. } = &self.gesture
            && (!self.gesture.matches_selection(&self.selected)
                || self.session.as_ref() != Some(session)
                || self.modeling.revision() != Some(base.as_str()))
        {
            self.cancel_native_line();
            self.error = Some(self.t("Selection or model changed. Start the cut again.",
                "选区或模型已更改，请重新分割。").into());
            return;
        }
        let (Some((point, hit)), [selected]) = (snap, self.selected.as_slice()) else {
            self.error = Some(self.t("Start on a visible outer edge or inside the selected face.",
                "请选中一个独立对象，在可见面的外边或面内起笔。").into());
            return;
        };
        if let Gesture::Cut { session, base, id, start, pick } = &self.gesture {
            let faces = hit.path;
            if !faces.first().is_some_and(|f| pick.visible.contains(f))
                || !faces.last().is_some_and(|f| hit.visible.contains(f))
            {
                self.error = Some(self.t("Pick outer edges across consecutive visible coplanar faces.",
                    "请在连续可见的共面区域两侧捕捉外边。").into());
                return;
            }
            let job = crate::native::Job::CutFace {
                session: session.clone(),
                base: base.clone(),
                id: id.clone(),
                faces,
                ends: [(start.position, pick.kind), (point.position, hit.kind)],
            };
            self.pending_gesture = Some(Gesture::Idle);
            self.native_snapshot(ctx, job, crate::api::Update::Edited { select_result: true, line: false });
        } else if let (Some(session), Some(base)) = (&self.session, self.modeling.revision()) {
            self.gesture = Gesture::Cut {
                session: session.clone(),
                base: base.into(),
                id: selected.clone(),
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
            self.error = Some(self.t(
                "Pick a visible point inside the same face.",
                "请在同一可见面的内部选点。",
            ).into());
            return;
        };
        if !self.hidden_selection.is_empty() || self.selected != std::slice::from_ref(&id) {
            self.error = Some(self.t(
                "Choose a face on the selected independent object.",
                "请在已选中的独立对象上选择一个面。",
            ).into());
            return;
        }
        if let Gesture::Inset { source, .. } = &self.gesture {
            if source.id != id || source.index != face {
                self.error = Some(self.t(
                    "Stay on the original face. Esc cancels the outline.",
                    "请在最初的面内继续画线。Esc 取消轮廓。",
                ).into());
                return;
            }
            self.stroke_point(ctx, point);
        } else if matches!(self.gesture, Gesture::Idle)
            && let Some(source) = self.bind_pick(&id, face)
        {
            self.gesture = Gesture::Inset { source, points: vec![point] };
        }
    }

    // Pending points are local to the gesture. Only closing it submits a
    // command. Typed lengths and pointer input use the same validation.
    fn stroke_point(&mut self, ctx: &Context, point: ConstructionPoint) {
        let Gesture::Inset { source, points } = &mut self.gesture else { return };
        if self.session.as_ref() != Some(&source.session)
            || self.modeling.revision() != Some(source.revision.as_str())
            || self.selected != std::slice::from_ref(&source.id)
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
        self.viewport.axis_lock = None;
        self.value_point = None;
        self.error = None;
    }

    fn line_click(&mut self, ctx: &Context, point: ConstructionPoint, eye: [f32; 3]) {
        if self.busy {
            return;
        }
        let Gesture::Line { points, owner } = &self.gesture else {
            self.gesture = Gesture::Line { points: vec![point], owner: None };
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
        }
        let next = if close {
            Gesture::Idle
        } else {
            let mut points = points.clone();
            points.push(point);
            Gesture::Line { points, owner: owner.clone() }
        };
        self.edit_gesture(ctx, command, next);
    }

    /// Resolve the signed diagonal from the original, revision-bound plane.
    /// Keep typed lengths in metres until the kernel checks all four corners.
    #[cfg(not(target_arch = "wasm32"))]
    fn native_rectangle(&mut self, ctx: &Context, cursor: [f64; 3], size: Option<[f64; 2]>) {
        let Gesture::Drawing(start, ref binding) = self.gesture else { return };
        let drawn = formo_core::model::display::sketch_rectangle(
            start.position, cursor, start.normal, size, self.alternate_mode,
        );
        let corners = match drawn {
            Ok(points) => points,
            Err(_) => {
                self.error = Some(self.t(
                    "Check the work plane and both rectangle dimensions.",
                    "请检查工作平面和矩形的两条边长。",
                ).into());
                return;
            }
        };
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
            json!({ "op":"inset_rectangle", "id":source.id, "face":source.index, "corners":corners })
        } else {
            json!({ "op":"rectangle", "start":corners[0], "end":corners[2], "normal":start.normal })
        };
        self.edit_gesture(ctx, command, Gesture::Idle);
    }

    fn shape_click(&mut self, ctx: &Context, point: ConstructionPoint) {
        let Gesture::Drawing(anchor, _) = self.gesture else {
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
            Tool::Circle if self.alternate_mode => "guide_circle",
            Tool::Circle => "circle",
            _ => "polygon",
        };
        let command = json!({ "op":op, "center":anchor.position, "rim":point.position, "normal":anchor.normal,
                    "sides":self.radial_sides() });
        self.edit_gesture(ctx, command, Gesture::Idle);
    }

    fn arc_click(&mut self, ctx: &Context, point: ConstructionPoint) {
        match &mut self.gesture {
            Gesture::Arc {
                start,
                through: Some(through),
            } => {
                let first = Vec3::from_array(*through) - Vec3::from_array(start.position);
                let second = Vec3::from_array(point.position) - Vec3::from_array(start.position);
                if first.cross(second).length_squared() >= 1.0e-16 {
                    let command = json!({ "op":"arc3", "start":start.position, "through":through,
                                          "end":point.position, "segments":self.arc_segments });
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

    pub(super) fn sketch_click(&mut self, ctx: &Context, point: ConstructionPoint) {
        let Some(mode) = self.tool.sketch_mode() else { return };
        let Gesture::Sketch { start, second } = &mut self.gesture else {
            self.gesture = Gesture::Sketch { start: point, second: None };
            self.error = None;
            return;
        };
        let Some(base) = *second else {
            if separation(start.position, point.position) >= 0.0001 {
                *second = Some(point.position);
                if mode == SketchMode::RotatedRectangle {
                    self.plane.rectangle = Default::default();
                    self.value_point = Some(point.into());
                }
            }
            return;
        };
        let origin = Vec3::from_array(start.position);
        let cursor = Vec3::from_array(point.position);
        let command = if mode == SketchMode::Protractor {
            if cursor.distance(origin) < 0.0001 {
                return;
            }
            if self.alternate_mode {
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
            let points = mode.contour(*start, Vec3::from_array(base), cursor, self.arc_segments);
            if points.is_empty() {
                self.error = Some(self.t("Choose a point off the reference line.", "请选择基准线以外的点。").to_owned());
                return;
            }
            let points: Vec<_> = points.into_iter().map(|p| p.to_array()).collect();
            match mode {
                SketchMode::RotatedRectangle => json!({"op":"rotated_rectangle", "points":points}),
                SketchMode::Axes => {
                    let Some(id) = self.selected.first() else { return };
                    json!({"op":"change_axes", "id":id, "origin":start.position, "red":base, "green":points[1]})
                }
                _ => json!({"op":"draw_curve", "points":points,
                           "center":(mode == SketchMode::Pie).then_some(start.position)}),
            }
        };
        self.edit_gesture(ctx, command, Gesture::Idle);
    }

    fn move_boundary(&mut self, ctx: &Context, distance: f64) {
        if !distance.is_finite() || distance.abs() < 0.0001 {
            return;
        }
        if let Gesture::MoveBoundary { source, grip } = &self.gesture {
            if self.alternate_mode {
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

    pub(super) fn move_linked(&mut self, ctx: &Context, delta: [f64;3]) {
        let Gesture::MoveLinked { source, grip } = &self.gesture else { return };
        if self.alternate_mode || glam::DVec3::from(delta).length() <= 0.0001 {
            return;
        }
        let command = json!({"op":"move_element","id":source.id,
            "element":{"kind":grip.kind,"index":source.index}, "delta":delta});
        self.edit_gesture(ctx, command, Gesture::PickLinked);
    }

    fn transform_click(
        &mut self,
        ctx: &Context,
        object: Option<String>,
        pick: crate::viewport::PlaneAnchor,
        dial_degrees: Option<f64>,
    ) {
        let point = pick.display();
        match &mut self.gesture {
            Gesture::PickLinked => {}
            Gesture::MoveLinked { grip, .. } => {
                let mut delta = glam::DVec3::from(pick.position) - glam::DVec3::from(grip.anchor.position);
                if let Some(axis) = self.viewport.axis_lock {
                    let n = axis.direction().as_dvec3();
                    delta = n * n.dot(delta);
                }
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
            Gesture::Rotate { ids, center, arm } => {
                let origin = glam::DVec3::from(center.position);
                let direction = glam::DVec3::from(pick.position) - origin;
                if direction.length() < 0.0001 {
                    return;
                }
                if let Some(arm) = arm {
                    let degrees = dial_degrees.unwrap_or_else(|| center.degrees(*arm, pick.position));
                    if degrees.to_radians().abs() >= 0.00001 {
                        let copy = self.alternate_mode;
                        TransformPreview::set(
                            &mut self.transform_preview,
                            ids,
                            TransformPreview::rotation(*center, degrees),
                            copy,
                        );
                        let command = json!({ "op":"rotate", "ids":ids, "center":center.position,
                                             "axis":center.normal, "angle_deg":degrees, "copy":copy });
                        self.edit_gesture(ctx, command, Gesture::Idle);
                    }
                } else {
                    *arm = Some(pick.position);
                }
            }
            _ => {
                let Some(id) = self.selected.last().cloned().or(object) else {
                    return;
                };
                if self.selected.is_empty() {
                    self.selected = vec![id];
                }
                self.error = None;
                self.gesture = match self.tool {
                    Tool::Move => Gesture::Move {
                        ids: self.selected.clone(),
                        anchor: point,
                    },
                    Tool::Rotate => Gesture::Rotate {
                        ids: self.selected.clone(),
                        center: pick,
                        arm: None,
                    },
                    _ => Gesture::Idle,
                };
            }
        }
    }

    pub(super) fn radial_sides(&self) -> usize {
        match self.tool {
            Tool::Polygon => self.polygon_sides,
            Tool::Arc | Tool::TwoPointArc | Tool::CenterArc | Tool::Pie => self.arc_segments,
            _ => self.circle_sides,
        }
    }

    pub(super) fn change_tape_mode(&mut self) {
        self.tape_mode = self.tape_mode.next();
        if let Gesture::TapeGuide { start, .. } = self.gesture {
            self.gesture = Gesture::Measure { start, end: None };
        }
    }

    fn tape_click(&mut self, ctx: &Context, point: [f32; 3], edge: Option<[[f32; 3]; 2]>) {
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
            Gesture::Measure { start, end: None } if separation(start, point) >= 0.0001 => {
                if self.tape_mode == TapeMode::Points {
                    self.edit_gesture(
                        ctx,
                        json!({ "op":"guide_point", "point":point, "origin":start }),
                        Gesture::Idle,
                    );
                } else {
                    self.gesture = Gesture::Measure {
                        start,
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
                            end: None,
                        }
                    };
            }
        }
    }

    fn paint_click(&mut self, ctx: &Context, object: Option<String>) {
        let Some(id) = object else {
            return;
        };
        let Some(target) = self.objects.iter().find(|object| object.id == id) else {
            return;
        };
        if ctx.input(|input| input.modifiers.alt) {
            self.paint_material = target.material.clone();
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

    pub(super) fn tool_hint(&self, narrow: bool) -> String {
        if self.reference_image.active() {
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
        if self.paste_pending {
            return self
                .t(
                    "Click to place the copied geometry. Esc cancels.",
                    "单击放置复制的几何体。按 Esc 取消。",
                )
                .to_owned();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let (Tool::Extrude, Gesture::Extrude { stop: Some(stop), .. }) = (&self.tool, &self.gesture)
        {
            let (depth, through_only) = (stop.depth_m, stop.through_only);
            let tip = if through_only && self.alternate_mode {
                self.t("Press Ctrl to turn off Keep Base. Push through at", "按 Ctrl 关闭保留底面。贴边分区须推穿，输入")
            } else if through_only {
                self.t("Push the boundary panel to the opposite face or enter", "贴边分区须一次推到背面，或输入")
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
        let pair = match (&self.tool, &self.gesture) {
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
            (Tool::Line, Gesture::Inset { .. }) => (
                "Click inside this face. Return to the start to close. Undo removes a point.",
                "在同一面内点选，点回起点闭合。撤销退回上一个点。",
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
            (Tool::Line, _) if self.is_native() && self.selected.len() == 1 && self.hidden_selection.is_empty() => (
                "Click to draw. Tap Ctrl or hold Ctrl to divide faces.",
                "单击画线。轻按或按住 Ctrl 切换到分割。",
            ),
            (Tool::Line, _) => ("Click the starting point.", "单击直线的起点。"),
            (Tool::Freehand, _) => ("Drag to sketch a curve. Return to the start to close it.", "拖动绘制自由线，回到起点闭合。"),
            (Tool::Rectangle, Gesture::Drawing(..)) if self.plane.rectangle == crate::viewport::RectangleLock::Square =>
                ("Click the opposite corner. ↓ unlocks.", "单击对角，按 ↓ 解锁。"),
            (Tool::Rectangle, Gesture::Drawing(start, Some(binding))) if binding.on_border(*start, self.alternate_mode) => {
                if binding.source.is_some() {
                    ("Draw into the face to divide it or outwards for a separate rectangle.", "向面内画可分区，向面外画可新建独立矩形。")
                } else {
                    ("Reference edge only. Draw outwards for a separate rectangle.", "此边只能作参考，可向面外绘制独立矩形。")
                }
            }
            (Tool::Rectangle, Gesture::Drawing(start, Some(binding))) if binding.inward.is_none() && binding.on_support(*start) =>
                ("Divide this face. Click the opposite corner or enter the dimensions.", "在当前面上分区。单击对角或输入尺寸。"),
            (Tool::Rectangle, Gesture::Drawing(..)) =>
                ("Click the opposite corner. Hold Shift for a square or press ↓ near one to lock.", "单击对角。按住 Shift 绘制正方形，接近正方形时按 ↓ 锁定。"),
            (Tool::Rectangle, _) if self.alternate_mode => ("Click the center. Ctrl switches to corner.", "单击中心，Ctrl 切换为从角点绘制。"),
            (Tool::Rectangle, _) => ("Click the first corner. Ctrl switches to center.", "单击第一个角，Ctrl 切换为从中心绘制。"),
            (Tool::Circle, Gesture::Drawing(..)) if self.alternate_mode =>
                ("Set the guide radius. Ctrl switches to a face.", "指定辅助圆半径。Ctrl 切换为圆面。"),
            (Tool::Circle, Gesture::Drawing(..)) =>
                ("Click the rim. Ctrl switches to a guide.", "单击圆周上的一点。Ctrl 切换为辅助圆。"),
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
            (Tool::ChangeAxes, Gesture::Sketch { second: Some(_), .. }) =>
                ("Click to set the green axis direction.", "单击确定绿轴方向。"),
            (Tool::ChangeAxes, Gesture::Sketch { .. }) =>
                ("Click along the new red axis.", "单击新红轴方向上的点。"),
            (Tool::ChangeAxes, _) => ("Click the new origin.", "单击新原点。"),
            (Tool::RotatedRectangle, Gesture::Sketch { second: Some(_), .. }) =>
                ("Set the width. Hold Shift to keep the angle.", "确定宽度，按住 Shift 固定夹角。"),
            (Tool::RotatedRectangle, Gesture::Sketch { second: None, .. }) =>
                ("Set the base length. Hold Shift to keep the direction.", "确定底边长度，按住 Shift 固定方向。"),
            (Tool::TwoPointArc, Gesture::Sketch { second: None, .. }) =>
                ("Click to set the second point.", "单击确定第二个点。"),
            (Tool::TwoPointArc, Gesture::Sketch { second: Some(_), .. }) =>
                ("Click to set the bulge.", "单击确定圆弧拱高。"),
            (Tool::CenterArc | Tool::Pie | Tool::Protractor, Gesture::Sketch { second: None, .. }) =>
                ("Click to set the reference direction.", "单击确定基准方向。"),
            (Tool::Protractor, Gesture::Sketch { second: Some(_), .. }) if self.alternate_mode =>
                ("Measure only. Ctrl enables guides.", "仅测角，Ctrl 切换为生成辅助线。"),
            (Tool::Protractor, Gesture::Sketch { second: Some(_), .. }) =>
                ("Click to place a guide. Ctrl measures only.", "单击放置辅助线，Ctrl 切换为仅测角。"),
            (Tool::CenterArc | Tool::Pie, Gesture::Sketch { second: Some(_), .. }) =>
                ("Click to set the angle, or enter it below.", "单击确定角度，或在下方输入数值。"),
            (Tool::Protractor, _) => ("Click the vertex or drag to set the axis. Ctrl toggles guides.",
                "单击顶点或拖动定轴，Ctrl 切换辅助线。"),
            (Tool::RotatedRectangle | Tool::TwoPointArc | Tool::CenterArc | Tool::Pie, _) =>
                ("Click the first point.", "单击第一个点。"),
            (Tool::GuidePoint, _) => ("Click to place a guide point.", "单击放置辅助点。"),
            (
                Tool::Tape,
                Gesture::Measure {
                    start,
                    end: Some(end),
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
            (Tool::Tape, Gesture::Measure { .. }) if self.tape_mode == TapeMode::Points => (
                "Click to place a guide point at the measured distance.",
                "单击在测得的位置放置辅助点。",
            ),
            (Tool::Tape, Gesture::Measure { .. }) => (
                "Click the second point to measure the distance.",
                "单击第二个点，测量两点距离。",
            ),
            (Tool::Tape, _) if self.tape_mode == TapeMode::Lines => (
                "Click an edge to pull a guide, or pick two points to measure.",
                "单击边拉出辅助线，也可选取两点测量距离。",
            ),
            (Tool::Tape, _) => ("Click the first point.", "单击起点。"),
            (Tool::Move, Gesture::PickLinked) => (
                "Pick a vertex, edge or face. Esc leaves linked movement.",
                "选取顶点、边或面。Esc 退出联动移动。",
            ),
            (Tool::Move, Gesture::MoveLinked { grip, .. }) => match grip.kind {
                "vertex" => ("Move vertex. Pick a point or enter X,Y,Z.", "移动顶点。单击目标点或输入 X,Y,Z 位移。"),
                "edge" => ("Move edge. Pick a point or enter X,Y,Z.", "移动边。单击目标点或输入 X,Y,Z 位移。"),
                _ => ("Move face and holes. Pick a point or enter X,Y,Z.", "移动面和孔环。单击目标点或输入 X,Y,Z 位移。"),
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
            (Tool::Rotate, Gesture::Rotate { .. }) => (
                "Drag from the reference direction to the final angle, or click the reference.",
                "从参考方向拖动到目标角度，或先单击设定参考方向。",
            ),
            (Tool::Rotate, _) => (
                "Click the center or drag an axis. Shift holds the plane. Arrows lock it.",
                "单击旋转中心或拖动定轴，方向键锁面，Shift 保持当前方向。",
            ),
            (Tool::Scale, Gesture::Scale { .. }) if self.is_native() => (
                "Enter one factor or X,Y,Z. Ctrl toggles the center. Shift toggles uniform scale.",
                "输入一个倍率或局部 X,Y,Z 三个倍率。Ctrl 切换中心缩放，Shift 切换等比。",
            ),
            (Tool::Scale, _) if self.is_native() => (
                "Select one unlocked independent group and pick a grip.",
                "选择一个未锁定的独立对象，单击或拖动缩放手柄。",
            ),
            (Tool::Scale, Gesture::Scale { .. }) => {
                ("Click to set the new size.", "单击确定缩放后的大小。")
            }
            (Tool::Scale, _) => (
                "Select objects and drag a face, edge, or corner grip.",
                "选中对象，拖动面、边或角点控制柄缩放。",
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
            (Tool::Offset, _) => ("Click the face to offset.", "单击要偏移的独立面。"),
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
            (Tool::Extrude, _) if self.is_native() => (
                "Click a profile, a planar region or its raised or recessed face.",
                "单击独立面、共面分区、凸台顶面或凹底进行推拉。",
            ),
            (Tool::Extrude, _) => (
                "Click a loose face to push or pull.",
                "单击要推拉的独立面。",
            ),
            (Tool::Erase, _) => (
                "Click or drag to erase. Shift hides, Ctrl softens, Ctrl+Shift restores edges.",
                "单击或拖动擦除。Shift 隐藏，Ctrl 柔化，Ctrl+Shift 恢复边线。",
            ),
            (Tool::Bevel, _) if self.bevel.vertex_mode() => (
                "Bevel & Fillet · Select corners to preview. Press Enter to apply.",
                "倒角与圆角 · 选择顶点预览，按 Enter 应用。",
            ),
            (Tool::Bevel, _) => (
                "Bevel & Fillet · Select edges to preview. Press Enter to apply.",
                "倒角与圆角 · 选择边线预览，按 Enter 应用。",
            ),
            (Tool::Paint, _) if self.paint_material.is_some() => (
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
            return format!("{degrees:.1}° · {hint}");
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
    let start = PlaneAnchor { position: [0.; 3], normal: [0.,0.,1.] };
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
