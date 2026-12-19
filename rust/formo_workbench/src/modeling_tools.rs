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

#[derive(Default)]
pub(super) enum Gesture {
    #[default]
    Idle,
    Drawing(ConstructionPoint),
    Arc {
        start: ConstructionPoint,
        through: Option<[f32; 3]>,
    },
    Sketch {
        start: ConstructionPoint,
        second: Option<[f32; 3]>,
    },
    Line(Vec<ConstructionPoint>),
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
    Rotate {
        ids: Vec<String>,
        center: ConstructionPoint,
        arm: Option<[f32; 3]>,
    },
    Scale(ScaleGrip),
    Offset {
        id: String,
        reference: OffsetReference,
    },
    Extrude {
        id: String,
        anchor: ConstructionPoint,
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
                let points = match gesture {
                    Gesture::Line(points) => points.as_slice(),
                    _ => &[],
                };
                ViewportTool::Line {
                    start: points.last().copied(),
                    close: (points.len() >= 3).then(|| points[0].position),
                }
            }
            (Tool::Rectangle | Tool::Circle | Tool::Polygon, gesture) => {
                let anchor = match gesture {
                    Gesture::Drawing(point) => Some(*point),
                    _ => None,
                };
                if tool == Tool::Rectangle {
                    ViewportTool::Rectangle(anchor)
                } else if tool == Tool::Circle && sides == 24 {
                    ViewportTool::Circle(anchor)
                } else {
                    ViewportTool::Polygon {
                        center: anchor,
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
            (Tool::Move, Gesture::Move { anchor, .. }) => ViewportTool::Move(Some(*anchor)),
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
                    Gesture::Scale(grip) => Some(*grip),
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
            (Tool::Extrude, Gesture::Extrude { id, anchor }) => ViewportTool::Extrude {
                face: Some((id, *anchor)),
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
                && self.plane.hint() != Some(center.normal)
            {
                // A dragged axis supersedes the previous arrow lock.
                self.plane = Default::default();
            }
            self.plane.observe(response.plane_surface, response.edge, response.clicked);
        }
        if let Some(point) = response.point {
            self.value_point = Some(point);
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
        if let Some((object, anchor)) = response.drag_anchor {
            self.transform_click(ctx, object, anchor);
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
                if let Some(point) = point {
                    self.line_click(ctx, point, response.eye);
                }
            }
            Tool::Rectangle | Tool::Circle | Tool::Polygon => {
                if let Some(point) = point {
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
                    self.transform_click(ctx, object, point);
                }
                if response.transform_released && !self.busy {
                    self.cancel_transform();
                }
            }
            Tool::Scale => {
                if let Some(grip) = response.scale_grip {
                    if let Some(factors) = response.scale_factor {
                        self.apply_scale(ctx, grip, factors);
                        if response.transform_released && !self.busy {
                            self.cancel_transform();
                        }
                    } else if !self.selected.is_empty() {
                        self.gesture = Gesture::Scale(grip);
                    }
                } else if !matches!(self.gesture, Gesture::Scale(_)) {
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
                } else if let (Some(id), Some(anchor)) = (object, point) {
                    let loose_face = self
                        .objects
                        .iter()
                        .any(|object| object.id == id && object.kind == "face");
                    self.selected = vec![id.clone()];
                    if loose_face {
                        self.value_extrusion = 0.0;
                        self.gesture = Gesture::Extrude { id, anchor };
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

    pub(super) fn cancel_transform(&mut self) -> bool {
        if self.transform_preview.is_none()
            && !matches!(
                self.gesture,
                Gesture::Move { .. } | Gesture::Rotate { .. } | Gesture::Scale(_)
            )
            && !(matches!(self.tool, Tool::Move | Tool::Rotate | Tool::Scale | Tool::Erase)
                && self.viewport.has_model_press())
        {
            return false;
        }
        self.clear_single_use_mode();
        self.transform_preview = None;
        self.gesture = Gesture::Idle;
        self.plane = Default::default();
        self.viewport.cancel_model_press();
        self.viewport.axis_lock = None;
        self.value_point = None;
        self.value_text.clear();
        true
    }

    pub(super) fn apply_scale(&mut self, ctx: &Context, grip: ScaleGrip, factor: [f32; 3]) {
        if self.selected.is_empty()
            || !factor.iter().all(|v| v.is_finite() && v.abs() >= 1e-4)
            || factor.iter().all(|v| (v - 1.0).abs() < 1e-5)
        {
            return;
        }
        let center = grip.anchor(self.alternate_mode);
        TransformPreview::set(
            &mut self.transform_preview,
            &self.selected,
            grip.matrix(self.alternate_mode, factor),
            false,
        );
        self.edit_gesture(ctx, json!({"op":"scale", "ids":self.selected, "center":center, "axes":grip.axes, "factor":factor}), Gesture::Idle);
    }

    pub(super) fn push_pull(&mut self, ctx: &Context, id: String, height: f32) {
        let keep_base = self.alternate_mode || ctx.input(|input| input.modifiers.ctrl);
        self.edit_gesture(
            ctx,
            json!({ "op":"push_pull", "id":id, "height":height, "keep_base":keep_base }),
            Gesture::Idle,
        );
    }

    pub(super) fn edit_gesture(&mut self, ctx: &Context, command: Value, gesture: Gesture) {
        if self.session.is_some() && !self.busy {
            self.pending_gesture = Some(gesture);
            self.edit(ctx, command);
        }
    }

    pub(super) fn undo(&mut self, ctx: &Context) {
        if let Gesture::Line(points) = &self.gesture {
            if points.len() <= 1 || !self.can_undo {
                self.viewport.axis_lock = None;
                self.gesture = Gesture::Idle;
            } else {
                let next = points[..points.len() - 1].to_vec();
                self.edit_gesture(ctx, json!({ "op": "undo" }), Gesture::Line(next));
            }
        } else if self.can_undo {
            self.edit_gesture(ctx, json!({ "op": "undo" }), Gesture::Idle);
        }
    }

    fn line_click(&mut self, ctx: &Context, point: ConstructionPoint, eye: [f32; 3]) {
        let Gesture::Line(points) = &self.gesture else {
            self.gesture = Gesture::Line(vec![point]);
            self.error = None;
            return;
        };
        let start = points.last().expect("a line gesture has a start").position;
        if separation(start, point.position) < 0.0001 {
            return;
        }
        let mut next = Gesture::Idle;
        if points.len() < 3 || separation(points[0].position, point.position) >= 0.0001 {
            let mut points = points.clone();
            points.push(point);
            next = Gesture::Line(points);
        }
        self.edit_gesture(
            ctx,
            json!({ "op":"line", "start":start, "end":point.position, "eye":eye }),
            next,
        );
    }

    fn shape_click(&mut self, ctx: &Context, point: ConstructionPoint) {
        let Gesture::Drawing(anchor) = self.gesture else {
            self.gesture = Gesture::Drawing(point);
            self.error = None;
            return;
        };
        if separation(anchor.position, point.position) < 0.0001 {
            return;
        }
        let command = if self.tool == Tool::Rectangle {
            let corner = anchor.rectangle_start(point.position, self.alternate_mode);
            json!({ "op":"rectangle", "start":corner.position, "end":point.position, "normal":anchor.normal })
        } else {
            let op = match self.tool {
                Tool::Circle if self.alternate_mode => "guide_circle",
                Tool::Circle => "circle",
                _ => "polygon",
            };
            json!({ "op":op, "center":anchor.position, "rim":point.position, "normal":anchor.normal,
                    "sides":self.radial_sides() })
        };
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
                    self.value_point = Some(point);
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

    fn transform_click(&mut self, ctx: &Context, object: Option<String>, point: ConstructionPoint) {
        match &mut self.gesture {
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
                let origin = Vec3::from_array(center.position);
                let direction = Vec3::from_array(point.position) - origin;
                if direction.length() < 0.0001 {
                    return;
                }
                if let Some(arm) = arm {
                    let radians = center.rotation_angle(*arm, point.position);
                    if radians.abs() >= 0.00001 {
                        let copy = self.alternate_mode;
                        TransformPreview::set(
                            &mut self.transform_preview,
                            ids,
                            TransformPreview::rotation(*center, radians),
                            copy,
                        );
                        let command = json!({ "op":"rotate", "ids":ids, "center":center.position,
                                             "axis":center.normal, "angle_deg":radians.to_degrees(), "copy":copy });
                        self.edit_gesture(ctx, command, Gesture::Idle);
                    }
                } else {
                    *arm = Some(point.position);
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
                        center: point,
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
        let pair = match (&self.tool, &self.gesture) {
            (Tool::Select, _) if narrow => (
                "Click to select. Middle-drag to orbit, scroll to zoom.",
                "单击选中，中键环绕，滚轮缩放。",
            ),
            (Tool::Select, _) => (
                "Click to select. Middle-drag to orbit, Shift+middle-drag to pan, scroll to zoom.",
                "单击选中。中键拖动环绕，Shift+中键拖动平移，滚轮缩放。",
            ),
            (Tool::Line, Gesture::Line(_)) if self.viewport.axis_lock.is_some() => (
                "Click the next point. Esc unlocks the axis.",
                "单击下一个点。Esc 解除锁轴。",
            ),
            (Tool::Line, Gesture::Line(_)) => (
                "Click the next point. Esc ends the chain.",
                "单击下一个点。Esc 结束连续绘制。",
            ),
            (Tool::Line, _) => ("Click the starting point.", "单击直线的起点。"),
            (Tool::Freehand, _) => ("Drag to sketch a curve. Return to the start to close it.", "拖动绘制自由线，回到起点闭合。"),
            (Tool::Rectangle, Gesture::Drawing(_)) if self.plane.rectangle == crate::viewport::RectangleLock::Square =>
                ("Click the opposite corner. ↓ unlocks.", "单击对角，按 ↓ 解锁。"),
            (Tool::Rectangle, Gesture::Drawing(_)) =>
                ("Click the opposite corner. Hold Shift for a square or press ↓ near one to lock.", "单击对角。按住 Shift 绘制正方形，接近正方形时按 ↓ 锁定。"),
            (Tool::Rectangle, _) if self.alternate_mode => ("Click the center. Ctrl switches to corner.", "单击中心，Ctrl 切换为从角点绘制。"),
            (Tool::Rectangle, _) => ("Click the first corner. Ctrl switches to center.", "单击第一个角，Ctrl 切换为从中心绘制。"),
            (Tool::Circle, Gesture::Drawing(_)) if self.alternate_mode =>
                ("Set the guide radius. Ctrl switches to a face.", "指定辅助圆半径。Ctrl 切换为圆面。"),
            (Tool::Circle, Gesture::Drawing(_)) =>
                ("Click the rim. Ctrl switches to a guide.", "单击圆周上的一点。Ctrl 切换为辅助圆。"),
            (Tool::Circle, _) if self.alternate_mode =>
                ("Click the guide center. Ctrl switches to a face.", "单击辅助圆圆心。Ctrl 切换为圆面。"),
            (Tool::Circle, _) =>
                ("Click the center. Ctrl switches to a guide.", "单击圆心。Ctrl 切换为辅助圆。"),
            (Tool::Polygon, Gesture::Drawing(_)) => {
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
            (Tool::Scale, Gesture::Scale(_)) => {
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
            (Tool::Extrude, Gesture::Extrude { .. }) => (
                "Move the pointer, then click or enter a distance.",
                "移动指针预览推拉，单击确认或输入距离。",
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
