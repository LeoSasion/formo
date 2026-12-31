use eframe::egui::{self, Context, Key, RichText, Ui, Vec2};
use glam::Vec3;
use serde_json::json;

use super::{DrawnProfile, Gesture, TapeMode, Tool, Workbench};
#[cfg(not(target_arch = "wasm32"))]
use super::ScaleTarget;
use crate::app::units::ValueTarget;
use crate::viewport::ConstructionPoint;

type ValueField = (&'static str, String);

#[cfg(not(target_arch = "wasm32"))]
fn segment_fits(start: glam::DVec3, delta: glam::DVec3) -> bool {
    delta.length() >= 0.0001
        && start
            .to_array()
            .into_iter()
            .zip(delta.to_array())
            .all(|(a, d)| formo_core::model::display::placement_fits(a, d))
}

impl Workbench {
    pub(super) fn retyping_line(&self) -> bool {
        self.tool == Tool::Line
            && self.last_drawing.as_ref().is_some_and(|(base, drawing)| {
                matches!(drawing, DrawnProfile::Segment(_))
                    && self.modeling.revision() == Some(base.as_str())
            })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn revise_segment(&mut self, ctx: &Context, values: &[f64]) -> bool {
        let (Some(session), Some((base, DrawnProfile::Segment(mut segment)))) =
            (self.session.clone(), self.last_drawing.clone())
        else {
            return false;
        };
        let start = Vec3::from(segment.start).as_dvec3();
        let delta = match values {
            [length] => (Vec3::from(segment.end).as_dvec3() - start).normalize_or_zero() * *length,
            [x, y, z] => glam::DVec3::new(*x, *y, *z),
            _ => return false,
        };
        if self.busy || !segment_fits(start, delta) {
            return false;
        }
        let end = start + delta;
        let origin = Vec3::from(segment.origin).as_dvec3();
        let next = match &self.gesture {
            Gesture::Line { points, owner, .. }
                if !segment.closed && points.len() >= 2 && owner.is_some() =>
            {
                let mut points = points.clone();
                let close = points.len() >= 4 && end.distance(origin) < 0.0001;
                segment.closed = close;
                if close {
                    Gesture::Idle
                } else {
                    points.last_mut().unwrap().position = end.as_vec3().to_array();
                    Gesture::Line {
                        points,
                        owner: owner.clone(),
                        #[cfg(not(target_arch = "wasm32"))]
                        candidate: None,
                        traced: None,
                    }
                }
            }
            Gesture::Idle if segment.closed => Gesture::Idle,
            _ => return false,
        };
        let value = if let Some(source) = &segment.division {
            let Some(value) = self
                .viewport
                .revised_division(source, segment.start, end.to_array())
            else {
                self.error = Some(
                    self.t(
                        "End the division on a visible edge of the original sheet.",
                        "请将分割线终点落在原有面的可见边上。",
                    )
                    .into(),
                );
                return false;
            };
            value
        } else {
            formo_core::model::ProfileValue::Line {
                origin: origin.to_array(),
                start: start.to_array(),
                end: end.to_array(),
                eye: segment.eye.map(f64::from),
            }
        };
        segment.end = end.as_vec3().to_array();
        self.pending_segment = Some(segment);
        self.pending_gesture = Some(next);
        self.native_snapshot(
            ctx,
            crate::native::Job::ReviseProfile {
                session,
                path: self.python_console.edit_ids.clone(),
                base,
                value,
            },
            crate::api::Update::Edited {
                select_result: true,
                line: true,
            },
        );
        true
    }

    fn current_arc(&self) -> Option<(crate::sketch::ArcChord, f64)> {
        if self.tool != Tool::TwoPointArc {
            return None;
        }
        match &self.gesture {
            Gesture::Sketch {
                start,
                second: Some(end),
            } => {
                let chord = crate::sketch::ArcChord::new(
                    *start,
                    self.plane
                        .typed_arc_end
                        .unwrap_or_else(|| Vec3::from(*end).as_dvec3()),
                );
                let bulge = self
                    .value_point
                    .map_or(0., |p| chord.bulge(p.display().position));
                Some((chord, bulge))
            }
            Gesture::Idle => match self.last_drawing.as_ref()? {
                (revision, DrawnProfile::TwoPointArc { chord, bulge, .. })
                    if self.modeling.revision() == Some(revision.as_str()) =>
                {
                    Some((*chord, *bulge))
                }
                _ => None,
            },
            _ => None,
        }
    }

    pub(in crate::app) fn arc_value_label(&self, text: &str) -> Option<&'static str> {
        if self.tool != Tool::TwoPointArc {
            return None;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if !text.ends_with(['s', 'S'])
            && self.plane.arc_corner.is_some()
            && matches!(
                self.gesture,
                Gesture::Sketch {
                    second: Some(_),
                    ..
                }
            )
        {
            return Some(self.t("Radius", "半径"));
        }
        Some(if text.ends_with(['r', 'R']) {
            self.t("Radius", "半径")
        } else if text.ends_with(['s', 'S']) {
            self.t("Segments", "段数")
        } else {
            self.t("Bulge", "弓高")
        })
    }

    pub(super) fn retyping_profile(&self) -> bool {
        matches!(self.tool, Tool::Circle | Tool::Polygon)
            && !self.alternate_mode
            && matches!(self.gesture, Gesture::Idle)
            && self.last_drawing.as_ref().is_some_and(|(r, profile)| {
                matches!(profile, DrawnProfile::Circle(_) | DrawnProfile::Polygon(_))
                    && self.modeling.revision() == Some(r.as_str())
            })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn motion_profile(
        &self,
        cmd: &serde_json::Value,
        next: &Gesture,
    ) -> Option<DrawnProfile> {
        if !self.is_native()
            || cmd["copy"] == true
            || !matches!(self.tool, Tool::Move | Tool::Rotate)
        {
            return None;
        }
        let amount = match (self.tool, cmd["op"].as_str()?) {
            (
                Tool::Move,
                "move_element" | "move" | "move_parts" | "move_guide" | "dimension_move"
                | "label_move_many",
            ) => {
                let delta = serde_json::from_value::<[f64; 3]>(cmd["delta"].clone()).ok()?;
                glam::DVec3::from(delta).length()
            }
            (Tool::Move, "move_partition_edge" | "move_opening_edge") => {
                cmd["distance"].as_f64()?
            }
            (Tool::Rotate, "rotate" | "rotate_guide") => cmd["angle_deg"].as_f64()?.abs(),
            _ => return None,
        };
        let mut ids: Vec<String> = if let Some(ids) = cmd["ids"].as_array() {
            ids.iter()
                .map(|id| id.as_str().map(str::to_owned))
                .collect::<Option<_>>()?
        } else if let Some(parts) = cmd["parts"].as_object() {
            let mut ids: Vec<_> = parts.keys().cloned().collect();
            if let Some(placements) = cmd["placements"].as_array() {
                for id in placements {
                    ids.push(id.as_str()?.to_owned());
                }
            }
            ids
        } else if matches!(
            cmd["op"].as_str(),
            Some("move_guide" | "rotate_guide" | "dimension_move" | "label_move_many")
        ) {
            Vec::new()
        } else {
            vec![cmd["id"].as_str()?.to_owned()]
        };
        ids.sort_unstable();
        Some(DrawnProfile::Motion {
            ids,
            tool: self.tool,
            amount,
            move_base: self.active_move_origin(),
            linked: matches!(next, Gesture::PickLinked),
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn last_motion(&self) -> Option<(&[String], f64)> {
        let (
            base,
            DrawnProfile::Motion {
                ids, tool, amount, ..
            },
        ) = self.last_drawing.as_ref()?
        else {
            return None;
        };
        (*tool == self.tool
            && matches!(self.gesture, Gesture::Idle | Gesture::PickLinked)
            && self.modeling.revision() == Some(base.as_str()))
        .then_some((ids, *amount))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn revise_profile(&mut self, ctx: &Context, value: formo_core::model::ProfileValue) -> bool {
        let (Some(session), Some((base, mut profile))) =
            (self.session.clone(), self.last_drawing.clone())
        else {
            return false;
        };
        if self.busy
            || self.modeling.revision() != Some(base.as_str())
            || !(matches!(self.gesture, Gesture::Idle) || self.last_motion().is_some())
        {
            return false;
        }
        if let (
            DrawnProfile::Circle(r) | DrawnProfile::Polygon(r),
            formo_core::model::ProfileValue::Radius(radius),
        ) = (&mut profile, &value)
        {
            *r = *radius;
        }
        if let DrawnProfile::Motion { amount, .. } = &mut profile {
            *amount = match &value {
                formo_core::model::ProfileValue::Move { distance, .. }
                | formo_core::model::ProfileValue::MoveSelection { distance, .. } => *distance,
                formo_core::model::ProfileValue::MoveVector { delta, .. } => {
                    glam::DVec3::from(*delta).length()
                }
                formo_core::model::ProfileValue::Turn { angle, .. }
                | formo_core::model::ProfileValue::TurnSelection { angle, .. } => *angle,
                _ => return false,
            };
        }
        let sides = match &value {
            formo_core::model::ProfileValue::Sides(n) => Some(*n as usize),
            formo_core::model::ProfileValue::OpenCurve(points) => points.len().checked_sub(1),
            _ => None,
        };
        self.commit_revision(ctx, base, session, profile, sides, value)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn retype_rectangle(&mut self, ctx: &Context, values: &[f64]) -> bool {
        use formo_core::model::{ProfileValue, display};
        let (Some(session), Some((base, DrawnProfile::Rectangle(mut rect)))) =
            (self.session.clone(), self.last_drawing.clone())
        else {
            return false;
        };
        if self.busy
            || self.modeling.revision() != Some(base.as_str())
            || !matches!(self.gesture, Gesture::Idle)
        {
            return false;
        }
        match values {
            [w, h] => rect.size = [*w, *h],
            [v] if rect.square => rect.size = [*v; 2],
            [v] if rect.live_side.is_some() => rect.size[rect.live_side.unwrap()] = *v,
            _ => return false,
        }
        if rect.size.iter().any(|&d| d <= 0. || !d.is_finite()) {
            return false;
        }
        let a = rect.start;
        let Ok(corners) = display::sketch_rectangle_on_plane(
            a.position,
            rect.cursor,
            formo_api::WorkPlane {
                normal: a.normal,
                x_hint: a.x_hint,
            },
            Some(rect.size),
            rect.centered,
        ) else {
            return false;
        };
        let value = if let Some((id, face)) = &rect.inset {
            let Some(p) = self
                .objects
                .iter()
                .find(|o| &o.id == id && o.editable && !o.hidden && !o.locked)
                .and_then(|o| o.placement.as_ref())
            else {
                return false;
            };
            ProfileValue::Inset(Box::new(display::rectangle_edit(p, *face, corners)))
        } else {
            let Ok(formo_api::Step::Rectangle { origin, size, .. }) =
                crate::native::rectangle(corners[0], corners[2], a.normal, a.x_hint)
            else {
                return false;
            };
            ProfileValue::Rectangle { origin, size }
        };
        self.commit_revision(
            ctx,
            base,
            session,
            DrawnProfile::Rectangle(rect),
            None,
            value,
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn commit_revision(
        &mut self,
        ctx: &Context,
        base: String,
        session: String,
        profile: DrawnProfile,
        sides: Option<usize>,
        value: formo_core::model::ProfileValue,
    ) -> bool {
        // Revising a local edge must not select its entire owner.
        let select_result = !matches!(profile, DrawnProfile::Motion { .. } | DrawnProfile::Terrain { .. })
            && !matches!(&profile, DrawnProfile::Scale(spec) if matches!(spec.target, ScaleTarget::Pictures(_)));
        self.pending_gesture = Some(Gesture::ProfileCommitted(profile, sides));
        self.native_snapshot(
            ctx,
            crate::native::Job::ReviseProfile {
                session,
                path: self.python_console.edit_ids.clone(),
                base,
                value,
            },
            crate::api::Update::Edited {
                select_result,
                line: false,
            },
        );
        true
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn last_scale_grip(&self) -> Option<&super::ScaleInput> {
        let (base, DrawnProfile::Scale(spec)) = self.last_drawing.as_ref()? else {
            return None;
        };
        let images = self.reference_selection();
        let same = match &spec.target {
            ScaleTarget::Pictures(names) => self.selected.is_empty() && images.iter().all(|p| self.can_edit_reference(p))
                && images.iter().map(|p| &p.material).eq(names),
            ScaleTarget::Object(id) => self.selected == std::slice::from_ref(id) && images.is_empty(),
        };
        (same
            && self.hidden_selection.is_empty()
            && self.edit_path.is_empty()
            && self.modeling.revision() == Some(base.as_str()))
        .then_some(spec)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn rectangle_readout(&self) -> Option<ValueField> {
        let [w, h] = match &self.gesture {
            Gesture::Drawing(start, _) => {
                let end = self.value_point.as_ref().unwrap_or(start);
                let corners = formo_core::model::display::sketch_rectangle_on_plane(
                    start.position,
                    end.position,
                    formo_api::WorkPlane {
                        normal: start.normal,
                        x_hint: start.x_hint,
                    },
                    None,
                    self.alternate_mode,
                );
                let Ok(corners) = corners else {
                    return Some((self.t("Size", "尺寸"), String::new()));
                };
                super::RectangleInput::dimensions(corners)
            }
            Gesture::Idle => {
                let (base, DrawnProfile::Rectangle(rect)) = self.last_drawing.as_ref()? else {
                    return None;
                };
                if self.modeling.revision() != Some(base.as_str()) {
                    return None;
                }
                rect.size
            }
            _ => return None,
        };
        let format = &self.units.document.length;
        if matches!(self.gesture, Gesture::Drawing(..))
            && self.plane.rectangle == crate::viewport::RectangleLock::Square
        {
            return Some((self.t("Side", "边长"), format.format(w)));
        }
        Some((
            self.t("Size", "尺寸"),
            format!("{} × {}", format.format(w), format.format(h)),
        ))
    }

    pub(in crate::app) fn value_label(&self) -> Option<ValueField> {
        if self.is_native() && self.tool == Tool::Zoom {
            return Some((self.t("Lens", "镜头"), self.zoom_lens_readout()));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some((_, amount)) = self.last_motion() {
            let format = &self.units.document.length;
            return Some(if self.tool == Tool::Rotate {
                (self.t("Angle", "角度"), format.angle(amount))
            } else {
                (self.t("Distance", "距离"), format.format(amount))
            });
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(crate::viewport::ViewportTool::SectionBox(_, Some(grip))) =
            self.annotation_viewport_tool()
            && self.is_native()
        {
            return Some((
                self.t("Distance", "距离"),
                self.units.length(grip.displacement().abs()),
            ));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(array) = &self.array_seed {
            let seed = &array.command;
            let format = &self.units.document.length;
            let span = seed["array"].as_i64().is_some_and(|n| n < 0);
            if let Some(angle) = seed["angle_deg"].as_f64() {
                let label = if span {
                    self.t("Total angle", "总角度")
                } else {
                    self.t("Angle", "角度")
                };
                let sign = match array.direction {
                    Some(crate::app::CopyDirection::Angular(sign)) => sign,
                    _ => 1.,
                };
                return Some((label, format.angle(angle * sign)));
            }
            if let Ok(delta) = serde_json::from_value::<[f64; 3]>(seed["delta"].clone()) {
                let label = if span {
                    self.t("Span", "总跨度")
                } else {
                    self.t("Spacing", "间距")
                };
                let delta = glam::DVec3::from(delta);
                let distance = match array.direction {
                    Some(crate::app::CopyDirection::Linear(dir)) => {
                        delta.length().copysign(dir.dot(delta))
                    }
                    _ => delta.length(),
                };
                return Some((label, format.format(distance)));
            }
            return Some((self.t("Array", "阵列"), "3x · 3/".into()));
        }
        if self.reference_image.sizing() {
            if self.reference_image.face_me { return Some((self.t("Height", "高度"), self.units.length(1.75))); }
            return Some((self.t("Width", "宽度"), self.units.length(1.0)));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.tracing_path() && self.path_started() {
            return Some((self.t("Length", "长度"), self.trace_readout()));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.terrain_viewport_tool().is_some() || self.recent_terrain_build().is_some() {
            return self.sculpt_value();
        }
        if self.north.active {
            return Some((self.t("Angle", "角度"), format!("{:.1}°", self.north.degrees)));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() && self.tool == Tool::Bevel {
            return Some(self.bevel_field());
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.tool == Tool::Rectangle && self.is_native() {
            return self.rectangle_readout();
        }
        Some(match (&self.tool, &self.gesture) {
            (Tool::Tape, Gesture::TapeGuide { source, .. }) if self.is_native() => {
                let [a, b] = source.map(Vec3::from);
                let distance = self.value_point.map_or(0., |p| {
                    crate::viewport::dimension_offset(a, b, p.display().position.into()).length()
                });
                (self.t("Offset", "偏移"), self.units.length(distance))
            }
            (
                Tool::Tape,
                Gesture::Measure {
                    start,
                    end: None,
                    from_point,
                },
            ) if self.is_native()
                && (self.tape_mode == TapeMode::Points
                    || self.tape_mode == TapeMode::Lines && *from_point) =>
            {
                let distance = self.value_point.map_or(0., |p| {
                    Vec3::from(*start).distance(p.display().position.into())
                });
                (self.t("Distance", "距离"), self.units.length(distance))
            }
            (Tool::Extrude, Gesture::Extrude { .. }) => (
                self.t("Distance", "距离"),
                self.units.document.length.format(self.value_extrusion),
            ),
            (Tool::Extrude, _) => (
                self.t("Distance", "距离"),
                self.last_pull.map(|d| self.units.document.length.format(d)).unwrap_or_default(),
            ),
            (Tool::Line, _) if self.retyping_line() => {
                let (_, DrawnProfile::Segment(segment)) = self.last_drawing.as_ref()? else {
                    return None;
                };
                let distance = Vec3::from(segment.start).distance(segment.end.into());
                (self.t("Length", "长度"), self.units.length(distance))
            }
            (Tool::Line, Gesture::Line { points, .. } | Gesture::Inset { points, .. }) => {
                let start = Vec3::from(points.last()?.position);
                let distance = self.value_point.map_or(0., |p| start.distance(p.display().position.into()));
                (self.t("Length", "长度"), self.units.length(distance))
            }
            (Tool::Move, Gesture::MoveLinked { grip, .. } | Gesture::MoveGuide { grip, .. } | Gesture::MoveSection { grip, .. } | Gesture::MoveReference { grip, .. }) => {
                let distance = self.value_point.map_or(0., |p| {
                    self.viewport.linked_delta(grip.anchor, p).length()
                });
                (self.t("Displacement", "位移"), self.units.document.length.format(distance))
            }
            (Tool::Move, Gesture::Move { anchor, .. }) => {
                let distance = self.value_point.map_or(0., |p| {
                    Vec3::from(p.display().position).distance(anchor.position.into())
                });
                (self.t("Distance", "距离"), self.units.length(distance))
            }
            (Tool::Move, Gesture::MoveBoundary { grip, .. }) => {
                let distance = self.value_point.map_or(0., |p| grip.distance(p.display().position.into()));
                (self.t("Distance", "距离"), self.units.length(distance))
            }
            (Tool::Rectangle, Gesture::Drawing(..))
                if self.plane.rectangle == crate::viewport::RectangleLock::Square =>
                    (self.t("Side", "边长"), self.units.length(1.0)),
            (Tool::Rectangle, Gesture::Drawing(..)) => (
                self.t("Size", "尺寸"),
                format!("{} × {}", self.units.length(1.0), self.units.length(0.6)),
            ),
            (Tool::Circle | Tool::Polygon | Tool::GuideCircle, Gesture::Drawing(center, _)) => {
                let radius = self.value_point.map_or(0., |p| {
                    center.display().radius_at(p.display().position.into())
                });
                (self.t("Radius", "半径"), self.units.length(radius))
            }
            (Tool::Circle | Tool::Polygon, Gesture::Idle) if self.retyping_profile() => {
                let (_, DrawnProfile::Circle(r) | DrawnProfile::Polygon(r)) =
                    self.last_drawing.as_ref()?
                else {
                    return None;
                };
                (self.t("Radius", "半径"), self.units.document.length.format(*r))
            }
            (Tool::Circle | Tool::Polygon, _) => {
                (self.t("Sides", "边数"), format!("{}s", self.radial_sides()))
            }
            (
                Tool::Rotate,
                Gesture::Rotate {
                    arm: Some(_),
                    preview_angle,
                    ..
                },
            ) => {
                let angle = self.units.document.length.angle(preview_angle.unwrap_or(0.));
                (self.t("Angle", "角度"), angle)
            }
            (
                Tool::CenterArc | Tool::Pie | Tool::Protractor,
                Gesture::Sketch {
                    start,
                    second: Some(arm),
                },
            ) => {
                let angle = self.value_point.map_or_else(
                    || self.units.angle_hint().to_owned(),
                    |p| {
                        self.units.document.length.angle(f64::from(
                            start
                                .rotation_angle(*arm, p.display().position)
                                .to_degrees(),
                        ))
                    },
                );
                (self.t("Angle", "角度"), angle)
            }
            (Tool::TwoPointArc, Gesture::Sketch { second: None, .. }) =>
                (self.t("Chord length", "弦长"), self.units.length(1.0)),
            (Tool::TwoPointArc, _) => {
                #[cfg(not(target_arch = "wasm32"))]
                if matches!(
                    self.gesture,
                    Gesture::Sketch {
                        second: Some(_),
                        ..
                    }
                ) && let Some(radius) = self.plane.arc_corner.as_ref().and_then(|c| c.radius())
                {
                    return Some((
                        self.arc_value_label(self.value_text.trim())?,
                        self.units.length(radius as f32),
                    ));
                }
                if let Some((_, height)) = self.current_arc() {
                    (
                        self.arc_value_label(self.value_text.trim())?,
                        self.units.length(height.abs() as f32),
                    )
                } else {
                    (
                        self.t("Segments", "段数"),
                        format!("{}s", self.radial_sides()),
                    )
                }
            }
            (
                Tool::RotatedRectangle,
                Gesture::Sketch {
                    second: Some(_), ..
                },
            ) => (self.t("Width", "宽度"), self.units.length(1.0)),
            (Tool::RotatedRectangle, Gesture::Sketch { second: None, .. }) => {
                (self.t("Length", "长度"), self.units.length(1.0))
            }
            (Tool::Arc | Tool::CenterArc | Tool::Pie, _) => (
                self.t("Segments", "段数"),
                format!("{}s", self.radial_sides()),
            ),
            #[cfg(not(target_arch = "wasm32"))]
            (Tool::Scale, Gesture::Idle) if self.last_scale_grip().is_some() => {
                (self.t("Scale", "缩放"), "1.5 / 2m".into())
            }
            #[cfg(not(target_arch = "wasm32"))]
            (Tool::Scale, Gesture::Scale { grip, .. }) if self.is_native() => {
                let label = match grip.axis_mask(self.scale_uniform) {
                    [true, false, false] => self.t("X Scale", "X 缩放"),
                    [false, true, false] => self.t("Y Scale", "Y 缩放"),
                    [false, false, true] => self.t("Z Scale", "Z 缩放"),
                    [true, true, false] => self.t("XY Scale", "XY 缩放"),
                    [false, true, true] => self.t("YZ Scale", "YZ 缩放"),
                    [true, false, true] => self.t("XZ Scale", "XZ 缩放"),
                    _ => self.t("Scale", "缩放"),
                };
                (label, "1.5 / 2m".into())
            }
            (Tool::Scale, Gesture::Scale { .. }) => (self.t("Factor", "比例"), "1.5".into()),
            (Tool::Offset, Gesture::Offset { .. }) => {
                (self.t("Offset", "偏移"), self.units.length(self.value_offset))
            }
            (Tool::Offset, _) if self.last_offset.is_some() => (
                self.t("Offset", "偏移"),
                self.last_offset.map(|d| self.units.document.length.format(d)).unwrap_or_default(),
            ),
            _ => return None,
        })
    }

    pub(in crate::app) fn value_field_id() -> egui::Id {
        egui::Id::new("workbench-tool-value")
    }

    // Parsing, previewing and setting defaults do not submit a model edit.
    // Only the matching accepted snapshot can promote this to a readout.
    pub(in crate::app) fn remember_value(
        &mut self,
        before: u64,
        label: &'static str,
        text: String,
    ) {
        if self.is_native() && self.busy && !self.modeling.accepts(before) {
            self.pending_value = Some((self.modeling.current_request(), label, text));
        }
    }

    // Route even the first frame through TextEdit. Suffixes, cursor keys,
    // corrections and Enter must keep their order, without tool shortcuts.
    pub(in crate::app) fn take_value_input(
        &mut self,
        input: &mut egui::InputState,
    ) -> Option<Vec<egui::Event>> {
        if input.key_pressed(Key::Escape) {
            return None;
        }
        let start = input.events.iter().position(|event| {
            matches!(event, egui::Event::Text(text) if text.starts_with(|ch: char| {
                ch.is_ascii_digit() || matches!(ch, '-' | '+' | '.')
                    || self.is_native() && ch == '='
                    || self.tool == Tool::Zoom && ch == ','
                    || self.is_native() && self.tool == Tool::Move && matches!(ch, '[' | '<' | '［' | '＜')
                    || self.array_seed.is_some() && matches!(ch, 'x' | 'X' | '*' | '/' | '×')
            }))
        })?;
        self.value_label()?;
        if self.value_invalid {
            self.value_text.clear();
            self.value_invalid = false;
            self.error = None;
        }
        self.value_focus = true;
        Some(input.events.split_off(start))
    }

    pub(in crate::app) fn value_control(
        &mut self,
        ui: &mut Ui,
        label: &'static str,
        placeholder: &str,
    ) {
        let apply_text = self.t("Apply", "应用");
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            let name = label;
            let colors = crate::chrome::colors(ui);
            let label = ui.add(
                egui::Label::new(RichText::new(label).size(16.0).color(colors.muted)).truncate(),
            );
            let apply_width = 55.;
            let input_width = (ui.available_width() - apply_width - ui.spacing().item_spacing.x)
                .max(80.);
            let starting = std::mem::take(&mut self.value_focus);
            if starting && !self.value_invalid {
                ui.memory_mut(|m| m.request_focus(Self::value_field_id()));
            }
            let response = ui
                .add_enabled_ui(!self.busy, |ui| {
                    let hint = if self.confirmed_value.is_some() {
                        RichText::new(placeholder).color(colors.ink)
                    } else {
                        RichText::new(placeholder).color(colors.muted)
                    };
                    ui.add_sized(
                        [input_width, 34.0],
                        egui::TextEdit::singleline(&mut self.value_text)
                            .id(Self::value_field_id())
                            .hint_text(hint)
                            .margin(Vec2::new(8.0, 7.0)),
                    )
                })
                .inner
                .labelled_by(label.id);
            // A Windows IME can turn "x" or "mm" into a candidate and
            // consume Enter. Only the measurements field needs literal keys.
            #[cfg(windows)]
            if self.is_native() && response.has_focus() {
                ui.output_mut(|output| output.ime = None);
            }
            if !placeholder.is_empty() && self.value_text.is_empty()
                && (self.confirmed_value.is_some() || self.tool == Tool::Rectangle)
            {
                response.clone().on_hover_text(placeholder);
            }
            if self.is_native() && self.tool == Tool::RotatedRectangle {
                response.clone().on_hover_text(self.t(
                    "Enter a length along the preview, or length;angle (1500mm;30), then width;angle (500mm;90). The width angle is in degrees from the temporary baseline when set.",
                    "输入单个长度沿预览方向绘制，或先输入长度;角度（1500mm;30），再输入宽度;角度（500mm;90）。设置临时基线后，宽度角从基线起算，单位为度。",
                ));
            }
            #[cfg(not(target_arch = "wasm32"))]
            if self.is_native() && self.tool == Tool::Move && self.move_origin().is_some() {
                response.clone().on_hover_text(self.t(
                    "[X,Y,Z] places the base at world coordinates. <X,Y,Z> or X,Y,Z gives a displacement. Use semicolons with decimal commas.",
                    "[X,Y,Z] 指定基点的世界坐标，<X,Y,Z> 或 X,Y,Z 输入相对位移。小数用逗号时，请用分号分隔。",
                ));
            }
            if response.changed() && self.value_invalid {
                self.value_invalid = false;
                self.error = None;
            }
            if self.value_invalid {
                ui.painter().rect_stroke(
                    response.rect,
                    2,
                    (1.0_f32, ui.visuals().error_fg_color),
                    egui::StrokeKind::Inside,
                );
            }
            let apply = ui.add_enabled(
                !self.busy && !self.value_text.trim().is_empty(),
                egui::Button::new(apply_text).min_size(Vec2::new(apply_width, 34.0)),
            );
            let focus = |invalid: bool, text: &str| {
                response.request_focus();
                if invalid
                    && let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), response.id)
                {
                    let end = egui::text::CCursor::new(text.chars().count());
                    let range = if text.trim_start().starts_with('=') {
                        egui::text::CCursorRange::one(end)
                    } else {
                        egui::text::CCursorRange::two(egui::text::CCursor::new(0), end)
                    };
                    state.cursor.set_char_range(Some(range));
                    state.store(ui.ctx(), response.id);
                }
            };
            // Focus acquired and surrendered in a single frame does not
            // count as lost_focus() against the previous frame.
            let enter = ui.input(|input| input.key_pressed(Key::Enter))
                && (response.lost_focus() || starting && !self.value_invalid && !response.has_focus());
            if starting && self.value_invalid {
                focus(true, &self.value_text);
            }
            // egui schedules arrow navigation from the raw input before
            // keyboard() routes axis locks and before the new field gets
            // its cursor filter. Keep those keys from also focusing Apply.
            if response.has_focus() && (starting || ui.input(|i| {
                i.key_pressed(Key::ArrowLeft) || i.key_pressed(Key::ArrowRight)
            })) {
                ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
            }
            if response.lost_focus()
                && ui.input(|i| i.key_pressed(Key::Escape))
                && (self.is_native() || self.north.active
                    || matches!(self.tool, Tool::Line | Tool::Move | Tool::Zoom)
                    || self.value_text.trim_start().starts_with('='))
            {
                self.value_text.clear();
                self.value_invalid = false;
                self.error = None;
            }
            if (apply.clicked() || enter) && !self.busy && !self.value_text.trim().is_empty()
                && ui.input(|input| self.uninterrupted_input(input))
            {
                let text = std::mem::take(&mut self.value_text);
                self.error = None;
                self.value_invalid = false;
                if self.is_native() && self.tool == Tool::Zoom {
                    if let Err(message) = self.apply_zoom_lens(&text) {
                        self.value_text = text;
                        self.value_invalid = true;
                        focus(true, &self.value_text);
                        self.error = Some(message.to_owned());
                    }
                    return;
                }
                let request = self.modeling.current_request();
                let name = if self.array_seed.is_some()
                    && !text.trim_start().starts_with('=')
                    && (text.contains(['x', 'X', '*', '×'])
                        || text.trim().starts_with('/')
                        || text.trim().ends_with('/'))
                {
                    self.t("Array", "阵列")
                } else {
                    self.arc_value_label(text.trim()).unwrap_or(name)
                };
                if self.apply_value(ui.ctx(), &text) {
                    #[cfg(not(target_arch = "wasm32"))]
                    let text = if self.tool == Tool::Scale && text.trim_start().starts_with('=') {
                        self.units.document.scale_readout(&text).unwrap_or(text)
                    } else if self.last_motion().is_some() {
                        let kind = if self.tool == Tool::Rotate { "angle" } else { "length" };
                        self.units.document.typed_text(kind, &text)
                    } else {
                        text
                    };
                    self.remember_value(request, name, text.trim().to_owned());
                } else {
                    self.value_text = text;
                    self.value_invalid = true;
                    focus(true, &self.value_text);
                    if self.error.is_none()
                        || self.tool != Tool::RotatedRectangle && !self.drawing_surface_circle()
                    {
                        self.error = Some(
                            self.t("Check the value and try again.", "请检查输入数值后重试。")
                                .to_owned(),
                        );
                    }
                }
            }
        });
    }

    pub(in crate::app) fn tape_mode_control(&mut self, ui: &mut Ui) {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mode = match self.tape_mode {
                TapeMode::Lines => self.t("Guide lines", "辅助线"),
                TapeMode::Points => self.t("Guide points", "辅助点"),
                TapeMode::Distance => self.t("Measure only", "仅测量"),
            };
            let response = ui
                .add_enabled(
                    !self.busy,
                    egui::Button::new(mode)
                        .min_size(Vec2::new(118.0, 34.0))
                        .frame_when_inactive(false),
                )
                .on_hover_text(self.t(
                    "Switch between guide lines, guide points and measuring (Ctrl).",
                    "切换辅助线、辅助点和仅测量（Ctrl）。",
                ));
            if response.clicked() {
                self.change_tape_mode();
            }
        });
    }

    fn linear_target(&mut self, start: ConstructionPoint, length: f32) -> Option<ConstructionPoint> {
        let locked = self.viewport.axis_lock.map(|axis| glam::DVec3::from(self.viewport.drawing_direction(axis)).as_vec3())
            .or_else(|| self.line_locks.direction());
        let delta = if let Some(dir) = locked {
            let origin = Vec3::from_array(start.position);
            let negative = self
                .value_point
                .is_some_and(|p| (Vec3::from_array(p.display().position) - origin).dot(dir) < 0.0);
            dir * if negative { -length } else { length }
        } else {
            distance_delta(start, self.value_point.map(|p| p.display()), length)
        };
        self.typed_endpoint(start, delta, false)
    }

    fn typed_endpoint(&mut self, start: ConstructionPoint, delta: Vec3, centered: bool) -> Option<ConstructionPoint> {
        if !input_fits(self.is_native(), start, delta, centered) {
            self.error = Some(self.t(
                "Use a nearer origin to keep the entered length within 0.1 mm.",
                "此位置无法保证输入长度的 0.1 毫米精度。请使用较近的局部原点。",
            ).to_owned());
            return None;
        }
        Some(offset_point(start, delta))
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn grip_input(
        &self,
        grip: crate::viewport::ScaleGrip,
        extent: [f64; 3],
        uniform: bool,
        text: &str,
    ) -> Option<[f64; 3]> {
        let image = !self.reference_selection().is_empty();
        let comma = self.units.document.decimal_comma();
        // Keep the original explicit X,Y,Z form. A semicolon also works
        // with decimal commas and separates lengths with their own units.
        let explicit = text.contains([';', '；', '×', 'x', 'X']);
        let split_comma = !explicit && !text.trim_start().starts_with('=') && (!comma || text.matches(',').count() == 2);
        let fields: Vec<_> = text
            .split(|c| matches!(c, ';' | '；' | '×' | 'x' | 'X' | '，') || split_comma && c == ',')
            .take(4)
            .map(str::trim)
            .collect();
        if fields.len() > 3 || self.current_reference().is_some() && fields.len() > 2 {
            return None;
        }
        let mut entries = fields.into_iter().map(|field| {
            self.units.document.scale_entry(&crate::app::units::calculation_field(text, field))
        }).peekable();
        let absolute = entries.peek()?.as_ref()?.measured;
        let mut values = Vec::new();
        for entry in entries {
            let entry = entry?;
            if entry.measured != absolute {
                return None;
            }
            let value = entry.number;
            if value == 0. || value < 0. && (!image || absolute) || absolute && !formo_core::model::display::placement_fits(0., value) {
                return None;
            }
            values.push(value);
        }
        if !absolute && let [x, y, z] = values.as_slice() {
            return Some([*x, *y, *z]);
        }
        let mask = grip.axis_mask(uniform);
        let mut axes = (0..3).filter(|&i| mask[i] && extent[i] > 1e-5);
        let factor = |v: f64, i: usize| if absolute { v / extent[i] } else { v };
        if let [scalar] = values.as_slice() {
            // Shift adds proportional axes. A single length still measures
            // the picked side, even if another local axis comes first.
            let picked = grip.axis_mask(false);
            let i = axes.find(|&i| picked[i])?;
            return Some(grip.factors(factor(*scalar, i), uniform));
        }
        let mut result = [1.; 3];
        for value in values {
            let i = axes.next()?;
            result[i] = factor(value, i);
        }
        axes.next().is_none().then_some(result)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn active_move_origin(&self) -> Option<[f64; 3]> {
        match &self.gesture {
            Gesture::MoveLinked { grip, .. } | Gesture::MoveGuide { grip, .. } | Gesture::MoveReference { grip, .. } => {
                Some(grip.anchor.position)
            }
            Gesture::Move { anchor, .. } => Some(anchor.position.map(f64::from)),
            _ => None,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn move_origin(&self) -> Option<[f64; 3]> {
        if self.last_motion().is_some()
            && let Some((_, DrawnProfile::Motion { move_base, .. })) = &self.last_drawing
        {
            return *move_base;
        }
        match &self.gesture {
            Gesture::Idle => self.array_seed.as_ref().and_then(|seed| {
                if seed.pasted
                    || !matches!(seed.direction, Some(crate::app::CopyDirection::Linear(_)))
                {
                    return None;
                }
                seed.move_base
            }),
            _ => self.active_move_origin(),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn change_array(
        &mut self,
        ctx: &Context,
        text: &str,
        mut cmd: serde_json::Value,
        next: i64,
    ) -> bool {
        let Some(array) = &self.array_seed else {
            return false;
        };
        let seed = &array.command;
        let old = seed["array"].as_i64().unwrap_or(1);
        let respaced = cmd["delta"] != seed["delta"] || cmd["angle_deg"] != seed["angle_deg"];
        if old == next && !respaced {
            return true;
        }
        let replacement = array.rebuild
            || respaced
            || old != 1
                && (old.signum() != next.signum()
                    || next.abs() < old.abs()
                    || old < 0 && next % old != 0);
        cmd["array"] = json!(next);
        cmd["include_first"] = json!(replacement);
        let body = cmd.as_object_mut().expect("native copy command");
        body.remove("array_from");
        if replacement {
            body.remove("first_copy_revision");
            if body.remove("whole_before_weld").is_some() {
                body.remove("placements");
                body.remove("parts");
            }
            if next == 1 {
                body.remove("array");
            }
            self.request_array_replacement(cmd, text);
        } else {
            if old != 1 {
                cmd["array_from"] = json!(old);
            }
            if array.frozen.is_some() {
                self.continue_paste_array(ctx, cmd, None);
            } else {
                self.edit_gesture(ctx, cmd, Gesture::Idle);
            }
        }
        true
    }

    fn apply_value(&mut self, ctx: &Context, text: &str) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native()
            && self.tool == Tool::Move
            && let Some(open @ ('[' | '<' | '［' | '＜')) = text.trim().chars().next()
        {
            let close = match open {
                '[' => ']',
                '［' => '］',
                '<' => '>',
                _ => '＞',
            };
            let Some(body) = text
                .trim()
                .strip_prefix(open)
                .and_then(|s| s.strip_suffix(close))
            else {
                return false;
            };
            if self.move_origin().is_none()
                || body.contains(['[', ']', '<', '>', '［', '］', '＜', '＞'])
            {
                return false;
            }
            let separator = if body.contains([';', '；']) {
                [';', '；']
            } else {
                [',', '，']
            };
            let fields: Vec<_> = body.split(separator).take(4).map(str::trim).collect();
            if fields.len() != 3 || fields.iter().any(|s| s.is_empty()) {
                return false;
            }
            self.parse_measurements(ctx, ValueTarget::Tool, "length", text.into(), &fields);
            return true;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some((ids, _)) = self.last_motion() {
            use formo_core::model::ProfileValue;
            let units = &self.units.document;
            let input = if self.tool == Tool::Rotate {
                let Some(angle) = units
                    .parse_native("angle", text)
                    .map(f64::to_degrees)
                    .filter(|a| a.is_finite() && *a != 0.)
                else {
                    return false;
                };
                match ids {
                    [id] => ProfileValue::Turn {
                        id: id.clone(),
                        angle,
                    },
                    _ => ProfileValue::TurnSelection {
                        ids: ids.to_vec(),
                        angle,
                    },
                }
            } else {
                let Some(distance) = units
                    .parse_native("length", text)
                    .filter(|d| d.abs() >= 0.0001)
                else {
                    return false;
                };
                match ids {
                    [id] => ProfileValue::Move {
                        id: id.clone(),
                        distance,
                    },
                    _ => ProfileValue::MoveSelection {
                        ids: ids.to_vec(),
                        distance,
                    },
                }
            };
            return self.revise_profile(ctx, input);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some((id, face, start, dir)) = self.box_distance() {
            let Some(d) = self.units.document.parse_native("length", text) else {
                return false;
            };
            self.edit(
                ctx,
                json!({"op":"section_box_edit","id":id,"face":face,"value":start+dir*d}),
            );
            return true;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() && self.tool == Tool::Bevel {
            return self.bevel_value(ctx, text);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native()
            && self.tool == Tool::Move
            && self.alternate_mode
            && !text.trim_start().starts_with('=')
            && let Some((count, spacing)) = text.trim().split_once(['x', 'X', '*', '×'])
        {
            let Ok(n @ 2..=128) = count.trim().parse::<u32>() else {
                return false;
            };
            let Some(step) = self
                .units
                .document
                .parse_native("length", spacing)
                .filter(|d| *d > 0.0001)
            else {
                return false;
            };
            let Some(start) = self.move_origin() else { return false };
            let axis = if let Some(axis) = self.viewport.axis_lock {
                glam::DVec3::from(self.viewport.drawing_direction(axis))
            } else {
                let Some(toward) = self.value_point else {
                    return false;
                };
                let Some(dir) =
                    (glam::DVec3::from(toward.position) - glam::DVec3::from(start)).try_normalize()
                else {
                    return false;
                };
                dir
            };
            let Some(mut cmd) = self.move_copy_command((axis * step).to_array()) else {
                return false;
            };
            cmd["array"] = json!(n);
            cmd["include_first"] = json!(true);
            self.edit_gesture(ctx, cmd, Gesture::Idle);
            return true;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(array) = &self.array_seed {
            let seed = &array.command;
            let text = text.trim();
            use crate::app::CopyDirection;
            let old = seed["array"].as_i64().unwrap_or(1);
            let mut cmd = seed.clone();
            let (next, spacing) = if text.starts_with('=') {
                (old, Some(text))
            } else if let Some((n, step)) = text.split_once(['x', 'X', '*', '×'])
                && !n.trim().is_empty()
                && !step.trim().is_empty()
            {
                let Ok(n @ 1..=128) = n.trim().parse::<i64>() else {
                    return false;
                };
                (n, Some(step))
            } else if let Some((digits, sign)) =
                ['x', 'X', '*', '×', '/'].into_iter().find_map(|op| {
                    text.strip_suffix(op)
                        .or_else(|| text.strip_prefix(op))
                        .map(|s| (s, if op == '/' { -1 } else { 1 }))
                })
            {
                let Ok(n @ 1..=129) = digits.trim().parse::<i64>() else {
                    return false;
                };
                (if n == 1 { 1 } else { n * sign }, None)
            } else {
                // A scalar revises the original copy. In division mode this
                // is the entire span, not the distance between neighbours.
                (old, Some(text))
            };
            if let Some(step) = spacing {
                let units = &self.units.document;
                match array.direction {
                    Some(CopyDirection::Linear(dir)) => {
                        let Some(d) = units
                            .parse_native("length", step)
                            .filter(|d| d.abs() > 0.0001)
                        else {
                            return false;
                        };
                        cmd["delta"] = json!((dir * d).to_array());
                    }
                    Some(CopyDirection::Angular(sign)) => {
                        let Some(angle) = units
                            .parse_native("angle", step)
                            .map(f64::to_degrees)
                            .filter(|d| d.is_finite() && *d != 0.)
                        else {
                            return false;
                        };
                        cmd["angle_deg"] = json!(sign * angle);
                    }
                    None => return false,
                }
            }
            return self.change_array(ctx, text, cmd, next);
        }
        if self.reference_image.sizing() {
            if let Some((w, h)) = measure_pair(text) {
                self.parse_measurements(ctx, ValueTarget::Tool, "length", text.to_owned(), &[w,h]);
            } else {
                self.parse_measurements(ctx, ValueTarget::Tool, "length", text.to_owned(), &[text]);
            }
            return true;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.tracing_path()
            || matches!(
                self.gesture,
                Gesture::MoveLinked { .. } | Gesture::MoveGuide { .. } | Gesture::MoveSection { .. } | Gesture::MoveReference { .. }
            )
            || self.is_native() && matches!(self.gesture, Gesture::Move { .. })
        {
            let mut parts = text.split([';', '；']).collect::<Vec<_>>();
            if parts.len() == 1 && !text.trim_start().starts_with('=') && text.matches(',').count() == 2 {
                parts = text.split(',').collect();
            }
            if !matches!(parts.len(), 1 | 3) { return false; }
            self.parse_measurements(ctx, ValueTarget::Tool, "length", text.into(), &parts);
            return true;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.sculpt_value().is_some() {
            if let Some((a,b)) = measure_pair(text) {
                self.parse_measurements(ctx, ValueTarget::Tool, "length", text.to_owned(), &[a,b]);
            } else {
                self.parse_measurements(ctx, ValueTarget::Tool, "length", text.to_owned(), &[text]);
            }
            return true;
        }
        if self.north.active {
            return self.apply_north_value(ctx, text);
        }
        let text = text.trim();
        if self.retyping_line()
            || (self.is_native() && self.tool == Tool::Line && matches!(self.gesture, Gesture::Line { .. }))
        {
            let separator = if text.contains([';', '；']) {
                [';', '；']
            } else {
                [',', '，']
            };
            let fields: Vec<_> = text.split(separator).collect();
            if fields.len() == 3 && (!text.starts_with('=') || text.contains([';', '；'])) {
                self.parse_measurements(ctx, ValueTarget::Tool, "length", text.to_owned(), &fields);
            } else {
                self.parse_measurements(ctx, ValueTarget::Tool, "length", text.to_owned(), &[text]);
            }
            return true;
        }
        if self.current_arc().is_some() && !text.ends_with(['s', 'S']) {
            let distance = text.strip_suffix(['r', 'R']).unwrap_or(text).trim();
            self.parse_measurements(ctx, ValueTarget::Tool, "length", text.to_owned(), &[distance]);
            return true;
        }
        if self.retyping_profile() && !text.ends_with(['s', 'S']) {
            self.parse_measurements(ctx, ValueTarget::Tool, "length", text.to_owned(), &[text]);
            return true;
        }
        let arc = matches!(self.tool, Tool::Arc | Tool::TwoPointArc | Tool::CenterArc | Tool::Pie);
        if arc || matches!(self.tool, Tool::Circle | Tool::Polygon) {
            let segments = text.strip_suffix(['s', 'S']).or_else(|| {
                (self.tool == Tool::Arc || matches!(self.gesture, Gesture::Idle)).then_some(text)
            });
            if let Some(segments) = segments {
                let inset = self.drawing_surface_circle();
                let minimum = if inset { 12 } else if arc { 2 } else { 3 };
                let maximum = match (self.is_native(), self.tool) {
                    _ if inset => 256,
                    (true, Tool::Pie) => 510,
                    (true, Tool::Circle | Tool::Polygon) => 512,
                    _ => 720,
                };
                let Some(sides) = segments
                    .trim()
                    .parse::<usize>()
                    .ok()
                    .filter(|n| (minimum..=maximum).contains(n))
                else {
                    if inset {
                        self.error = Some(self.t(
                            "Use 12–256 segments for a circle on a face. Try 24s.",
                            "面内圆需 12–256 段，试试输入 24s。",
                        ).into());
                    }
                    return false;
                };
                #[cfg(not(target_arch = "wasm32"))]
                if self.retyping_profile() {
                    return self
                        .revise_profile(ctx, formo_core::model::ProfileValue::Sides(sides as u32));
                }
                #[cfg(not(target_arch = "wasm32"))]
                if self.tool == Tool::TwoPointArc
                    && matches!(self.gesture, Gesture::Idle)
                    && let Some((_, DrawnProfile::Fillet { corner: c, keep_stubs })) =
                        self.last_drawing.as_ref()
                {
                    let Some((points, _)) = c.distance.and_then(|d| c.source.sample(d, sides))
                    else {
                        return false;
                    };
                    if !self.viewport.visible_fillet(c, &points, *keep_stubs) {
                        return false;
                    }
                    let value = if *keep_stubs {
                        formo_core::model::ProfileValue::OpenCurve(points)
                    } else {
                        formo_core::model::ProfileValue::Sides(sides as u32)
                    };
                    return self.revise_profile(ctx, value);
                }
                if matches!(self.gesture, Gesture::Idle)
                    && let Some((chord, bulge)) = self.current_arc()
                {
                    return self.submit_arc(ctx, chord, bulge, sides);
                }
                match self.tool {
                    Tool::Circle => self.circle_sides = sides,
                    Tool::Polygon => self.polygon_sides = sides,
                    _ => self.arc_segments = sides,
                }
                return true;
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.tool == Tool::Scale
            && matches!(self.gesture, Gesture::Idle)
            && let Some(spec) = self.last_scale_grip()
        {
            let Some(f) = self.grip_input(spec.grip, spec.spans, spec.uniform, text) else {
                return false;
            };
            use formo_core::model::ProfileValue;
            let value = match &spec.target {
                ScaleTarget::Pictures(names) => match names.as_slice() {
                    [one] => ProfileValue::ScaleReference { material: one.clone(), factors: [f[0], f[1]] },
                    _ => ProfileValue::ScaleReferences { materials: names.clone(), factors: f },
                },
                ScaleTarget::Object(id) => ProfileValue::Scale {
                    id: id.clone(), factors: std::array::from_fn(|i| spec.original_scale[i] * f[i]),
                },
            };
            return self.revise_profile(ctx, value);
        }
        if let (Tool::Scale, Gesture::Scale { grip, .. }) = (&self.tool, &self.gesture) {
            #[cfg(not(target_arch = "wasm32"))]
            if self.is_native() {
                let Some(extent) = self.reference_spans()
                    .or_else(|| self.viewport.native_scale_spans(&self.selected)) else {
                    return false;
                };
                let Some(factor) = self.grip_input(*grip, extent, self.scale_uniform, text) else {
                    return false;
                };
                self.apply_scale(ctx, *grip, factor);
                return true;
            }
            let values: Option<Vec<_>> = text.split([',', '×', 'x', '，']).map(number).collect();
            let Some(values) = values else {
                return false;
            };
            let factor = match values.as_slice() {
                [value] => grip.factors(*value, self.scale_uniform),
                [x, y, z] => [*x, *y, *z],
                _ => return false,
            };
            if !self.is_native() && factor.iter().any(|v| v.abs() < 1e-4) {
                return false;
            }
            self.apply_scale(ctx, *grip, factor);
            return true;
        }
        match (&self.tool, &self.gesture) {
            #[cfg(not(target_arch = "wasm32"))]
            (Tool::RotatedRectangle, Gesture::Sketch { .. })
                if self.is_native() && text.contains([';', '；']) =>
            {
                // A pair mixes units. Sending both fields through the length
                // parser would also scale the angle in a millimetre document.
                if self.busy || self.session.is_none() {
                    return false;
                }
                let Some((side, angle)) = text.split_once([';', '；']) else {
                    return false;
                };
                let units = &self.units.document;
                let Some(side) = units.parse_native("length", side) else {
                    return false;
                };
                let Ok(angle) = crate::native::calculation::parse(
                    "angle_degrees",
                    &crate::app::units::calculation_field(text, angle.trim()),
                    1.,
                    units.decimal_comma(),
                ) else {
                    return false;
                };
                return self.finish_tool_value(ctx, text, &[side, angle.number]);
            }
            #[cfg(not(target_arch = "wasm32"))]
            (Tool::Rectangle, Gesture::Idle) if self.last_drawing.is_some() => {
                if let Some((w, h)) = measure_pair(text) {
                    self.parse_measurements(
                        ctx,
                        ValueTarget::Tool,
                        "length",
                        text.to_owned(),
                        &[w, h],
                    );
                } else {
                    self.parse_measurements(
                        ctx,
                        ValueTarget::Tool,
                        "length",
                        text.to_owned(),
                        &[text],
                    );
                }
            }
            (Tool::Rectangle, Gesture::Drawing(..)) => {
                let square = self.plane.rectangle == crate::viewport::RectangleLock::Square;
                #[cfg(not(target_arch = "wasm32"))]
                if self.is_native()
                    && !square
                    && self.plane.live_side.is_some()
                    && measure_pair(text).is_none()
                {
                    self.parse_measurements(
                        ctx,
                        ValueTarget::Tool,
                        "length",
                        text.to_owned(),
                        &[text],
                    );
                    return true;
                }
                let Some((width, depth)) =
                    measure_pair(text).or_else(|| square.then_some((text, text)))
                else {
                    return false;
                };
                self.parse_measurements(
                    ctx,
                    ValueTarget::Tool,
                    "length",
                    text.to_owned(),
                    &[width, depth],
                );
            }
            (Tool::Rotate, Gesture::Rotate { arm: Some(_), .. })
            | (
                Tool::CenterArc | Tool::Pie | Tool::Protractor,
                Gesture::Sketch {
                    second: Some(_), ..
                },
            ) => {
                self.parse_measurements(ctx, ValueTarget::Tool, "angle", text.to_owned(), &[text]);
            }
            (Tool::Tape, Gesture::TapeGuide { .. } | Gesture::Measure { end: None, .. })
            | (Tool::Extrude, _)
            | (Tool::Line, Gesture::Line { .. } | Gesture::Inset { .. })
            | (Tool::RotatedRectangle, Gesture::Sketch { .. })
            | (Tool::TwoPointArc, Gesture::Sketch { second: None, .. })
            | (Tool::Circle | Tool::Polygon | Tool::GuideCircle, Gesture::Drawing(..))
            | (Tool::Move, Gesture::Move { .. } | Gesture::MoveBoundary { .. })
            | (Tool::Offset, Gesture::Offset { .. }) => {
                self.parse_measurements(ctx, ValueTarget::Tool, "length", text.to_owned(), &[text]);
            }
            _ => return false,
        }
        true
    }

    pub(in crate::app) fn finish_tool_value(
        &mut self,
        ctx: &Context,
        text: &str,
        values: &[f64],
    ) -> bool {
        // Resolve a bracketed target once. Revisions use the original base,
        // even after a weld has replaced both the selection and its owner.
        #[cfg(not(target_arch = "wasm32"))]
        let delta;
        #[cfg(not(target_arch = "wasm32"))]
        let values = if self.tool == Tool::Move
            && text.trim_start().starts_with(['[', '［', '<', '＜'])
        {
            let (Some(origin), [x, y, z]) = (self.move_origin(), values) else {
                return false;
            };
            let input = [*x, *y, *z];
            delta = if text.trim_start().starts_with(['[', '［']) {
                std::array::from_fn(|i| input[i] - origin[i])
            } else {
                input
            };
            if glam::DVec3::from(delta).length() <= 0.0001
                || !(0..3).all(|i| formo_core::model::display::placement_fits(origin[i], delta[i]))
            {
                return false;
            }
            if let Some((ids, _)) = self.last_motion() {
                return self.revise_profile(
                    ctx,
                    formo_core::model::ProfileValue::MoveVector { ids: ids.to_vec(), delta },
                );
            }
            if let Some(array) = &self.array_seed {
                let mut cmd = array.command.clone();
                let count = cmd["array"].as_i64().unwrap_or(1);
                cmd["delta"] = json!(delta);
                return self.change_array(ctx, text, cmd, count);
            }
            &delta[..]
        } else {
            values
        };
        let Some(&entered) = values.first() else {
            return false;
        };
        if values.iter().any(|&v| !(v as f32).is_finite()) {
            return false;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.retyping_line() {
            return self.revise_segment(ctx, values);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.retyping_profile() {
            return entered > 0.
                && self.revise_profile(ctx, formo_core::model::ProfileValue::Radius(entered));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.tool == Tool::Rectangle && matches!(self.gesture, Gesture::Idle) {
            return self.retype_rectangle(ctx, values);
        }
        if let Some((chord, previous)) = self.current_arc() {
            #[cfg(not(target_arch = "wasm32"))]
            if matches!(
                self.gesture,
                Gesture::Sketch {
                    second: Some(_),
                    ..
                }
            ) && let Some(mut corner) = self.plane.arc_corner.clone()
            {
                let (Some(d), Some(r)) = (corner.distance, corner.radius()) else {
                    return false;
                };
                // Similar tangent triangles preserve the original support angle.
                corner.distance = Some(d * (entered / r));
                return self.round_corner(ctx, corner, ctx.input(|i| i.modifiers.alt));
            }
            let amount = if text.ends_with(['r', 'R']) {
                let Some(height) = chord.minor_bulge(entered) else {
                    self.error = Some(self.t(
                        "The radius must be at least half the chord length.",
                        "半径不能小于弦长的一半。",
                    ).to_owned());
                    return false;
                };
                height
            } else {
                entered
            };
            let bulge = if previous < 0. && !text.starts_with('+') { -amount } else { amount };
            return self.submit_arc(ctx, chord, bulge, self.arc_segments);
        }
        // Only viewport construction and overlays use single precision.
        #[cfg(not(target_arch = "wasm32"))]
        let viewport_values = || values.iter().map(|&x| x as f32).collect::<Vec<_>>();
        if self.reference_image.sizing() {
            return self.finish_reference_image(ctx, values);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.tracing_path() { return self.trace_length(&viewport_values()); }
        let value = entered as f32;
        #[cfg(not(target_arch = "wasm32"))]
        if self.sculpt_value().is_some() {
            return self.finish_sculpt_value(ctx, values);
        }
        match (&self.tool, &self.gesture) {
            (Tool::Tape, gesture) if self.is_native() && self.tape_mode.guides() => {
                let Some(cursor) = self.value_point else {
                    return false;
                };
                if entered.abs() < 0.0001 {
                    return false;
                }
                let point = cursor.position;
                let command = match gesture {
                    Gesture::TapeGuide { source: [a, b], .. } => {
                        json!({"op":"guide_line","start":a,"end":b,"point":point,"distance":entered})
                    }
                    Gesture::Measure {
                        start,
                        end: None,
                        from_point,
                    } if self.tape_mode == TapeMode::Points || *from_point => {
                        json!({"op":"guide_point","origin":start,"point":point,"distance":entered})
                    }
                    _ => return false,
                };
                self.edit_gesture(ctx, command, Gesture::Idle);
            }
            (Tool::Extrude, gesture) => {
                let mut height = entered;
                if height.abs() < 0.0001 {
                    return false;
                }
                #[cfg(not(target_arch = "wasm32"))]
                if matches!(gesture, Gesture::Idle)
                    && let Some((base, DrawnProfile::Pull(previous))) = self.last_drawing.clone()
                {
                    let Some(session) = self.session.clone() else {
                        return false;
                    };
                    if self.busy
                        || self.modeling.revision() != Some(base.as_str())
                        || self.edit_instances.is_some()
                    {
                        return false;
                    }
                    let distance = previous.signum() * entered;
                    return self.commit_revision(
                        ctx,
                        base,
                        session,
                        DrawnProfile::Pull(distance),
                        None,
                        formo_core::model::ProfileValue::Pull(distance),
                    );
                }
                let id = match gesture {
                    Gesture::Extrude { id, .. } => id.clone(),
                    _ => match self.selected.last().filter(|id| {
                        self.objects
                            .iter()
                            .any(|object| &object.id == *id && object.can_extrude())
                    }) {
                        Some(id) => id.clone(),
                        None => return false,
                    },
                };
                if matches!(gesture, Gesture::Extrude { .. })
                    && height > 0.0
                    && self.value_extrusion < 0.0
                    && !text.starts_with('+')
                {
                    height = -height;
                }
                self.push_pull(ctx, id, height);
            }
            #[cfg(not(target_arch = "wasm32"))]
            (Tool::Line, Gesture::Line { points, .. }) if self.is_native() && values.len() == 3 => {
                let start = *points.last().expect("a line gesture has a start");
                let origin = Vec3::from(start.position).as_dvec3();
                let delta = glam::DVec3::from_slice(values);
                if !segment_fits(origin, delta) {
                    return false;
                }
                let point = ConstructionPoint {
                    position: (origin + delta).as_vec3().to_array(),
                    ..start
                };
                self.measured_line(ctx, point);
            }
            (Tool::Line, Gesture::Line { points, .. } | Gesture::Inset { points, .. }) => {
                if value.abs() < 0.0001 {
                    return false;
                }
                let start = *points.last().expect("a line gesture has a start");
                let Some(point) = self.linear_target(start, value) else { return false; };
                if matches!(self.gesture, Gesture::Inset { .. }) {
                    #[cfg(not(target_arch = "wasm32"))]
                    if let Gesture::Inset { source, .. } = &self.gesture
                        && !self.viewport.visible_stroke_point(&source.id, source.index, point.position)
                    {
                        self.error = Some(self.t(
                            "The endpoint must be visible inside the original face.",
                            "请让输入长度的终点落在原面的可见区域内。",
                        ).into());
                        return false;
                    }
                    self.stroke_point(ctx, point);
                } else {
                    self.measured_line(ctx, point);
                }
            }
            (Tool::Rectangle, Gesture::Drawing(start, _)) => {
                let [w, h] = match values {
                    &[w, h] => [w, h],
                    #[cfg(not(target_arch = "wasm32"))]
                    &[side] if self.is_native() => {
                        let (Some(axis), Some(cursor)) = (self.plane.live_side, self.value_point)
                        else {
                            return false;
                        };
                        let Ok(frame) = formo_core::model::work_plane(formo_api::WorkPlane {
                            normal: start.normal,
                            x_hint: start.x_hint,
                        }) else {
                            return false;
                        };
                        let d = frame.transposed().apply(std::array::from_fn(|i| {
                            cursor.position[i] - start.position[i]
                        }));
                        let mut size = [0.; 2];
                        size[axis] = side;
                        size[1 - axis] =
                            d[1 - axis].abs() * if self.alternate_mode { 2. } else { 1. };
                        size
                    }
                    _ => return false,
                };
                if !(w > 0. && h > 0. && w.is_finite() && h.is_finite()) {
                    return false;
                }
                #[cfg(not(target_arch = "wasm32"))]
                if self.is_native() {
                    let cursor = self.value_point.map_or(start.position, |p| p.position);
                    self.native_rectangle(ctx, cursor, Some([w, h]));
                    return true;
                }
                let (w, h) = (w as f32, h as f32);
                let start = start.display();
                let [u, v] = crate::viewport::rectangle_axes(start.normal);
                let origin = Vec3::from_array(start.position);
                let offset = self.value_point.map_or(Vec3::ZERO, |point| {
                    Vec3::from_array(point.display().position) - origin
                });
                let sx = if offset.dot(u) < 0.0 { -w } else { w };
                let sy = if offset.dot(v) < 0.0 { -h } else { h };
                let delta = (u * sx + v * sy) * if self.alternate_mode { 0.5 } else { 1.0 };
                let Some(point) = self.typed_endpoint(start, delta, self.alternate_mode) else {
                    return false;
                };
                self.shape_click(ctx, point);
            }
            (Tool::GuideCircle | Tool::Circle, Gesture::Drawing(start, _))
                if self.tool == Tool::GuideCircle || self.is_native() && self.alternate_mode =>
            {
                if entered < 0.0001 {
                    return false;
                }
                let command = json!({"op":"guide_circle", "center":start.position, "normal":start.normal, "radius":entered});
                self.edit_gesture(ctx, command, Gesture::Idle);
            }
            (Tool::Circle | Tool::Polygon, Gesture::Drawing(start, _)) => {
                if value <= 0.0 {
                    return false;
                }
                if self.is_native() {
                    let rim = self.value_point.map_or(start.position, |p| p.position);
                    #[cfg(not(target_arch = "wasm32"))]
                    if self.tool == Tool::Circle && matches!(self.gesture, Gesture::Drawing(_, Some(_))) {
                        return self.finish_surface_circle(ctx, rim, Some(entered));
                    }
                    let op = if self.tool == Tool::Circle {
                        "circle"
                    } else {
                        "polygon"
                    };
                    let command = json!({"op":op, "center":start.position, "normal":start.normal,
                                         "rim":rim, "radius":entered, "sides":self.radial_sides()});
                    self.submit_radial(ctx, command, entered);
                } else {
                    self.shape_click(
                        ctx,
                        at_distance(
                            start.display(),
                            self.value_point.map(|p| p.display()),
                            value,
                        ),
                    );
                }
            }
            (Tool::Move, Gesture::MoveLinked { grip, .. } | Gesture::MoveGuide { grip, .. } | Gesture::MoveSection { grip, .. } | Gesture::MoveReference { grip, .. }) => {
                let delta = match values {
                    [x,y,z] => [*x,*y,*z],
                    [distance] => {
                        let axis = if let Some(axis) = self.viewport.axis_lock {
                            glam::DVec3::from(self.viewport.drawing_direction(axis))
                        } else {
                            let Some(p) = self.value_point else { return false };
                            (glam::DVec3::from(p.position) - glam::DVec3::from(grip.anchor.position)).normalize_or_zero()
                        };
                        (axis * *distance).to_array()
                    }
                    _ => return false,
                };
                if glam::DVec3::from(delta).length() <= 0.0001 { return false; }
                self.move_linked(ctx, delta);
            }
            (Tool::Move, Gesture::MoveBoundary { .. }) => {
                if entered.abs() < 0.0001 {
                    return false;
                }
                self.move_boundary(ctx, entered);
            }
            (Tool::Move, Gesture::Move { ids, .. }) if values.len() == 3 => {
                if glam::DVec3::from_slice(values).length() <= 0.0001 {
                    return false;
                }
                self.edit_gesture(
                    ctx,
                    json!({"op":"move","ids":ids,"delta":values,"copy":self.alternate_mode}),
                    Gesture::Idle,
                );
            }
            (Tool::Move, Gesture::Move { anchor, .. }) => {
                if value.abs() < 0.0001 {
                    return false;
                }
                let Some(point) = self.linear_target(*anchor, value) else { return false; };
                self.transform_click(ctx, None, point.into(), None);
            }
            (Tool::Rotate, Gesture::Rotate { arm: Some(_), preview_angle, .. }) => {
                let mut angle_deg = entered.to_degrees();
                // A bare magnitude follows the preview. Explicit signs and formulas
                // still specify a signed angle about the chosen axis.
                if preview_angle.is_some_and(|a| a.to_radians() <= -0.00001)
                    && angle_deg > 0.
                    && !text.trim_start().starts_with(['+', '='])
                {
                    angle_deg = -angle_deg;
                }
                if angle_deg == 0.0 || !angle_deg.is_finite() {
                    return false;
                }
                self.finish_rotation(ctx, angle_deg);
            }
            (Tool::Offset, Gesture::Offset { .. }) => {
                let mut distance = entered;
                if distance.abs() < 0.0001 {
                    return false;
                }
                if distance.is_sign_positive() && self.value_offset < 0.0 && !text.starts_with('+')
                {
                    distance = -distance;
                }
                self.commit_offset(ctx, distance);
            }
            (Tool::CenterArc | Tool::Pie | Tool::Protractor, Gesture::Sketch { start, second: Some(base) }) => {
                if value.abs() < 0.00001 || value.abs() > std::f32::consts::PI {
                    return false;
                }
                let origin = Vec3::from_array(start.position);
                if matches!(self.tool, Tool::CenterArc | Tool::Pie) {
                    let points = crate::sketch::center_arc(
                        *start,
                        Vec3::from_array(*base),
                        entered,
                        self.radial_sides(),
                    );
                    if points.is_empty() {
                        return false;
                    }
                    let center = (self.tool == Tool::Pie).then_some(start.position);
                    self.edit_gesture(
                        ctx,
                        json!({"op":"draw_curve","points":points,"center":center}),
                        Gesture::Idle,
                    );
                    return true;
                }
                let radial = Vec3::from_array(*base) - origin;
                let point = origin + glam::Quat::from_axis_angle(Vec3::from_array(start.normal), value) * radial;
                self.sketch_click(ctx, ConstructionPoint { position: point.to_array(), ..*start });
            }
            (Tool::TwoPointArc, Gesture::Sketch { start, second: None }) => {
                if entered < 0.0001 {
                    return false;
                }
                // The displayed endpoint alone can round a legal half-circle
                // into a radius smaller than half the requested chord.
                let origin = Vec3::from(start.position).as_dvec3();
                let normal = Vec3::from(start.normal).as_dvec3().normalize_or_zero();
                let toward = self.value_point.map_or(glam::DVec3::ZERO, |p| glam::DVec3::from(p.position) - origin);
                let direction = (toward - normal * toward.dot(normal))
                    .normalize_or(crate::viewport::rectangle_axes(start.normal)[0].as_dvec3().normalize());
                let delta = direction * entered;
                let target = origin + delta;
                let displayed = target.as_vec3().as_dvec3();
                if !displayed.is_finite()
                    || (displayed.distance(origin) as f32) < 0.0001
                    || displayed.distance(target) >= 0.00005
                    || (displayed.distance(origin) - entered).abs() >= 0.00005
                {
                    self.error = Some(self.t(
                        "The chord length cannot be stored within 0.05 mm.",
                        "弦长无法保证 0.05 毫米精度。",
                    ).to_owned());
                    return false;
                }
                let end = ConstructionPoint { position: displayed.as_vec3().to_array(), ..*start };
                self.sketch_click(ctx, end);
                self.plane.typed_arc_end = Some(target);
            }
            (Tool::RotatedRectangle, Gesture::Sketch { start, second }) => {
                if value.abs() <= 0.0001 || values.len() > 2 {
                    return false;
                }
                let (start, second) = (*start, *second);
                let origin = Vec3::from(start.position);
                let base = second.map(Vec3::from).unwrap_or(origin);
                let cursor = self.value_point.map(|p| p.display());
                // The temporary zero only changes the second dial. Keep the
                // physical tilt for the support and stored-precision checks.
                let angle = values.get(1).map(|&degrees| {
                    match (second, self.plane.rotated_baseline) {
                        (Some(_), Some(zero)) => zero + degrees % 360.,
                        _ => degrees,
                    }
                });
                let direction = if let Some(degrees) = angle {
                    if second.is_some() && entered < 0. {
                        return false;
                    }
                    let Some(d) = self.viewport.rotated_rectangle_direction(start, second, degrees) else {
                        return false;
                    };
                    d
                } else if second.is_some() {
                    let axis = (base - origin).normalize_or_zero();
                    let flat = Vec3::from(start.normal).cross(axis).normalize_or_zero();
                    // A signed scalar still follows the cursor. An explicit
                    // '+' keeps the existing flat-width shortcut.
                    cursor.filter(|_| !text.starts_with('+')).map_or(flat, |contact| {
                        let offset = Vec3::from(contact.position) - origin.midpoint(base);
                        (offset - axis * offset.dot(axis)).normalize_or(flat)
                    }).as_dvec3()
                } else {
                    let Some(d) = cursor
                        .and_then(|p| (Vec3::from(p.position) - origin).as_dvec3().try_normalize())
                        .or_else(|| self.viewport.rotated_rectangle_direction(start, None, 0.))
                    else {
                        return false;
                    };
                    d
                };
                let Some(direction) = direction.try_normalize() else {
                    return false;
                };
                let delta = direction * entered;
                let end = (base.as_dvec3() + delta).as_vec3();
                #[cfg(not(target_arch = "wasm32"))]
                if self.is_native()
                    && (!formo_core::model::display::placement_fits(0., entered)
                        || !rotated_side_fits(start, second, end, delta))
                {
                    self.error = Some(self.t(
                        "The side length and direction cannot be stored within 0.05 mm. Try a nearer origin.",
                        "边长和方向无法保证 0.05 毫米精度，请在更靠近原点的位置绘制。",
                    ).into());
                    return false;
                }
                self.plane.typed_sides[usize::from(second.is_some())] = Some(entered);
                #[cfg(not(target_arch = "wasm32"))]
                if second.is_some() {
                    self.plane.rotated_tilt = angle;
                } else {
                    self.plane.rotated_bearing = values.get(1).map(|_| direction.to_array());
                }
                self.sketch_click(ctx, ConstructionPoint { position: end.to_array(), ..start });
                // Keep a refused width selected so the next entry corrects
                // the same base instead of starting another rectangle.
                if self.is_native() && second.is_some() && !self.busy && self.error.is_some() {
                    return false;
                }
            }
            _ => return false,
        }
        true
    }
}

// Check the actual displayed displacement, including the width projected
// perpendicular to the base, before advancing either dial or storing a side.
#[cfg(not(target_arch = "wasm32"))]
fn rotated_side_fits(
    start: ConstructionPoint,
    second: Option<[f32; 3]>,
    end: Vec3,
    delta: glam::DVec3,
) -> bool {
    let fits = |a: Vec3, b: Vec3| {
        segment_fits(a.as_dvec3(), delta)
            && a.distance(b) > 0.0001
            && (b.as_dvec3() - a.as_dvec3()).distance(delta) < 0.00005
    };
    let Some(base) = second else {
        return fits(start.position.into(), end);
    };
    let corners = crate::sketch::SketchMode::RotatedRectangle.contour(start, base.into(), end, 4);
    matches!(corners.as_slice(), [a, b, c, d] if fits(*a, *d) && fits(*b, *c))
}

fn number(text: &str) -> Option<f64> {
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}

fn measure_pair(text: &str) -> Option<(&str, &str)> {
    if text.trim_start().starts_with('=') {
        return text.split_once([';', '；']).or_else(|| text.split_once(", "));
    }
    text.split_once(['x', 'X', '×', ';', '；'])
        .or_else(|| text.split_once([',', '，']))
}

// Check the requested displacement before adding it to large f32 world
// coordinates. A centered rectangle must preserve both opposite corners.
#[cfg(not(target_arch = "wasm32"))]
fn input_fits(native: bool, start: ConstructionPoint, delta: Vec3, centered: bool) -> bool {
    use formo_core::model::display::placement_fits;
    !native || start.position.into_iter().zip(delta.to_array()).all(|(base, offset)| {
        placement_fits(base.into(), offset.into())
            && (!centered || placement_fits(base.into(), -f64::from(offset)))
    })
}

#[cfg(target_arch = "wasm32")]
fn input_fits(_: bool, _: ConstructionPoint, _: Vec3, _: bool) -> bool { true }

fn offset_point(start: ConstructionPoint, delta: Vec3) -> ConstructionPoint {
    ConstructionPoint {
        position: (Vec3::from_array(start.position) + delta).to_array(),
        ..start
    }
}

fn distance_delta(
    start: ConstructionPoint,
    toward: Option<ConstructionPoint>,
    length: f32,
) -> Vec3 {
    let origin = Vec3::from_array(start.position);
    let direction = toward.map_or(Vec3::ZERO, |end| Vec3::from_array(end.position) - origin);
    direction.normalize_or(crate::viewport::rectangle_axes(start.normal)[0]) * length
}

fn at_distance(
    start: ConstructionPoint,
    toward: Option<ConstructionPoint>,
    length: f32,
) -> ConstructionPoint {
    offset_point(start, distance_delta(start, toward, length))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn typed_offsets_are_checked_before_adding_the_model_origin() {
        let start = ConstructionPoint {position: [8192., 0., 0.], normal: [0., 0., 1.]};
        assert!(!input_fits(true, start, Vec3::new(0.2, 3., 0.), false));
        assert!(!input_fits(true, start, Vec3::new(0.1, 1.5, 0.), true));
        assert!(!input_fits(true, start, distance_delta(start, None, 0.2), false));
        assert!(input_fits(true, start, Vec3::new(0.25, 3., 0.), false));
        assert!(input_fits(true, start, Vec3::new(0.125, 1.5, 0.), true));
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn centered_input_uses_the_validated_half_extents_on_both_sides() {
        let center = ConstructionPoint { position: [1024., 0., 0.], normal: [0., 0., 1.] };
        let half = Vec3::new(-2.00017, 3., 0.) * 0.5;
        assert!(input_fits(true, center, half, true));
        let end = offset_point(center, half);
        let opposite = offset_point(center, -half);
        let error = |corner: ConstructionPoint| {
            (f64::from(corner.position[0]) - f64::from(end.position[0]) - 2.00017).abs()
        };
        assert!(error(center.rectangle_start(end.position, true)) > 0.0001);
        assert!(error(opposite) < 0.0001);
    }

    #[test]
    fn measure_pairs_prefer_an_explicit_separator_over_decimal_commas() {
        assert_eq!(measure_pair("1,25 × 2,50"), Some(("1,25 ", " 2,50")));
        assert_eq!(measure_pair("2ft;3ft"), Some(("2ft", "3ft")));
        assert_eq!(measure_pair("100,600"), Some(("100", "600")));
    }
}
