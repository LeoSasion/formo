// SPDX-License-Identifier: GPL-3.0-or-later
//! Hit the painted label before the model behind it. Drag the floating
//! text in its own view plane, keeping the pointer's offset from the text.
use super::{
    ConstructionHit, CursorProjection, EdgePick, Geometry, LeaderText, Viewport, ViewportTool,
    draw_path,
};
use eframe::egui::{self, Color32, Pos2, Stroke};
use glam::Vec3;

#[derive(Clone, Copy)]
pub(crate) enum LeaderMeasure {
    Length(f64),
    Area(f64),
}

pub(super) struct DimensionSource {
    pub(super) original: [[f64; 3]; 3],
    pub(super) targets: [Option<(String, usize)>; 2],
    pub(super) text: Option<String>,
    pub(super) format: std::sync::Arc<crate::app::units::LengthFormat>,
    pub(super) axis: Option<String>,
}

pub(crate) enum LeaderAction {
    SelectDimension(usize),
    MoveDimension(usize, [f64; 3]),
    Select(usize),
    Move(usize, [f64; 3]),
    Blocked,
}

impl Geometry {
    pub(super) fn leader_measure(&self, hit: ConstructionHit<'_>) -> Option<LeaderMeasure> {
        if let Some(edge) = hit.source.edge {
            let [a, b] = self.pick_edge(edge);
            return Some(LeaderMeasure::Length(a.distance(b)));
        }
        let face = hit.source.face?;
        let (source, index) = face.pick_key.source(self)?;
        source.net_area(index).map(LeaderMeasure::Area)
    }

    pub(super) fn box_dimensions(
        &self,
        frame: super::Frame,
        rect: egui::Rect,
        area: egui::Rect,
        crossing: bool,
    ) -> Vec<usize> {
        self.dimensions
            .iter()
            .filter(|d| d.editable)
            .filter_map(|d| {
                let [Some(a), Some(b)] = d.line.map(|p| frame.screen(rect, Vec3::from_array(p)))
                else {
                    return None;
                };
                let hit = if crossing {
                    super::clip_segment(area, a, b).is_some()
                } else {
                    area.contains(a) && area.contains(b)
                };
                if hit { d.index() } else { None }
            })
            .collect()
    }

    pub(super) fn box_leaders(
        &self,
        frame: super::Frame,
        rect: egui::Rect,
        area: egui::Rect,
        crossing: bool,
    ) -> Vec<usize> {
        self.text_labels
            .iter()
            .filter(|l| l.editable)
            .filter_map(|l| {
                let end = frame.screen(rect, l.position.into())?;
                let anchor = frame.screen(rect, l.anchor.into());
                let hit = if crossing {
                    area.contains(end)
                        || anchor.is_some_and(|p| super::clip_segment(area, p, end).is_some())
                } else {
                    area.contains(end) && anchor.is_none_or(|p| area.contains(p))
                };
                if hit { l.index() } else { None }
            })
            .collect()
    }

    pub(super) fn dimension_at(
        &self,
        cursor: CursorProjection,
        painter: &egui::Painter,
    ) -> Option<&super::Dimension> {
        if self.dimensions.is_empty() {
            return None;
        }
        let font_size = f32::from(self.dimension_ink.font_size) * (4. / 3.);
        for dim in self.dimensions.iter().rev().filter(|d| d.source.is_some()) {
            let [Some(a), Some(b)] = dim
                .line
                .map(|p| cursor.frame.screen(cursor.rect, Vec3::from_array(p)))
            else {
                continue;
            };
            if a.distance_sq(b) < 1. {
                continue;
            }
            let (center, upright) = super::Dimension::text_pose(a, b, font_size);
            let offset = cursor.pointer - center;
            let layout = painter.layout_no_wrap(
                dim.label.clone(),
                egui::FontId::proportional(font_size),
                egui::Color32::WHITE,
            );
            let half = layout.size() * 0.5;
            if offset.dot(upright).abs() <= half.x && offset.dot(upright.rot90()).abs() <= half.y {
                return Some(dim);
            }
        }
        if self.edge_at(cursor, EdgePick::Snap(None)).is_some()
            || self.guide_at(cursor, None, false).is_some()
        {
            return None;
        }
        self.dimensions
            .iter()
            .rev()
            .filter(|d| d.source.is_some())
            .filter_map(|d| {
                let dist = d
                    .segments()
                    .into_iter()
                    .filter_map(|s| cursor.nearest_on_segment(s.map(Vec3::from_array)))
                    .map(|(_, p)| cursor.pointer.distance(p))
                    .min_by(f32::total_cmp)?;
                (dist <= super::EDGE_PICK_RADIUS).then_some((dist, d))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, d)| d)
    }

    pub(super) fn leader_at(
        &self,
        cursor: CursorProjection,
        painter: &egui::Painter,
    ) -> Option<&LeaderText> {
        if self.text_labels.is_empty() {
            return None;
        }
        self.label_block(cursor, painter).or_else(|| {
            if self.edge_at(cursor, EdgePick::Snap(None)).is_some()
                || self.guide_at(cursor, None, false).is_some()
            {
                return None;
            }
            self.text_labels
                .iter()
                .rev()
                // As for the text block, callers need the hit to reject
                // the whole gesture if the leader is protected.
                .find(|l| {
                    cursor
                        .nearest_on_segment([l.anchor, l.position].map(Vec3::from_array))
                        .is_some_and(|(_, p)| p.distance(cursor.pointer) <= super::EDGE_PICK_RADIUS)
                })
        })
    }
}

impl super::Dimension {
    fn preview_move(&self, delta: [f64; 3], ends: [Option<[f64; 3]>; 2]) -> Option<Self> {
        use formo_core::model::display::DimensionLine;
        let src = self.source.as_ref()?;
        let mut original = src.original;
        for (i, d) in ends.iter().enumerate() {
            if let Some(d) = d {
                original[i] = std::array::from_fn(|k| f64::from((original[i][k] + d[k]) as f32));
            }
        }
        let bound = src.targets.each_ref().map(Option::is_some);
        let [a, b, offset] = if ends.iter().all(Option::is_some) {
            original
        } else {
            DimensionLine::moved_on_axis(original, bound, delta, src.axis.as_deref()).ok()?
        };
        let layout = DimensionLine {
            anchors: [a, b],
            offset,
            axis: src.axis.clone(),
            text: None,
            layer: None,
        };
        let (line, metres) = layout.layout();
        let value = src.format.format(metres);
        let label = src
            .text
            .as_deref()
            .filter(|s| !s.is_empty())
            .map_or_else(|| value.clone(), |s| s.replace("<>", &value));
        let display = |p: [f64; 3]| p.map(|v| v as f32);
        Some(Self {
            id: String::new(),
            editable: false,
            anchors: [a, b].map(display),
            line: line.map(display),
            label,
            source: None,
        })
    }
}

impl LeaderText {
    pub(super) fn preview_offset(
        &self,
        painter: &egui::Painter,
        frame: super::Frame,
        rect: egui::Rect,
        delta: Vec3,
        marker: Color32,
    ) {
        let end = Vec3::from_array(self.position) + delta;
        draw_path(
            painter,
            frame,
            rect,
            [Vec3::from_array(self.anchor), end],
            false,
            Stroke::new(1.5_f32, marker),
        );
        if let Some((at, align)) = self.text_origin_at(frame, rect, end) {
            painter.text(
                at,
                align,
                &self.text,
                egui::FontId::proportional(14.),
                marker,
            );
        }
    }
}

impl Viewport {
    pub(super) fn preview_dimensions(
        &self,
        painter: &egui::Painter,
        frame: super::Frame,
        rect: egui::Rect,
        selection: &[String],
        part: Option<&super::PartSelection>,
        tool: ViewportTool<'_>,
        motion: glam::Mat4,
        marker: Color32,
    ) {
        // Q changes bound endpoints only. Its pivot translation must never
        // shift a free endpoint or slide the dimension line.
        let rotating = matches!(tool, ViewportTool::Rotate { .. });
        let translation = if rotating { Vec3::ZERO } else { motion.w_axis.truncate() };
        let delta = translation.as_dvec3().to_array();
        for dimension in &self.geometry.dimensions {
            if !dimension
                .index()
                .is_some_and(|i| self.selected_dimensions.binary_search(&i).is_ok())
            {
                continue;
            }
            let Some(src) = &dimension.source else {
                continue;
            };
            let ends = std::array::from_fn(|i| {
                let (root, vertex) = src.targets[i].as_ref()?;
                if !selection.contains(root) {
                    return None;
                }
                if let ViewportTool::MoveBoundary(grip) = tool {
                    let distance = translation.dot(grip.outward);
                    let endpoint = Vec3::from_array(dimension.anchors[i]);
                    let travel = |line: super::SlidingLine| {
                        line.points
                            .iter()
                            .position(|p| *p == endpoint)
                            .map(|j| (line.travel[j] * distance).as_dvec3().to_array())
                    };
                    return travel(grip.line).or_else(|| match grip.kind {
                        super::BoundaryKind::Opening(back) => travel(back),
                        _ => None,
                    });
                }
                if let Some(parts) = part.filter(|p| p.partial()) {
                    let owner = parts.parts().find(|p| &p.id == root)?;
                    if !owner.whole {
                        let source = self
                            .geometry
                            .pick_sources
                            .get(*self.geometry.editable_sources.get(root)?)?;
                        let mask = owner.dimension_vertices.get_or_init(|| {
                            source
                                .selection_vertices(&owner.elements())
                                .unwrap_or_default()
                        });
                        if !mask.get(*vertex).copied().unwrap_or(false) {
                            return None;
                        }
                    }
                }
                if rotating {
                    let point = Vec3::from_array(dimension.anchors[i]);
                    return Some((motion.transform_point3(point) - point).as_dvec3().to_array());
                }
                Some(delta)
            });
            if rotating && ends.iter().all(Option::is_none) {
                continue;
            }
            if let Some(preview) = dimension.preview_move(delta, ends) {
                self.geometry.draw_dimension(
                    painter,
                    frame,
                    rect,
                    &preview,
                    Stroke::new(2_f32, marker),
                );
            }
        }
    }

    pub(crate) fn context_annotation(&self, response: &egui::Response) -> Option<LeaderAction> {
        let pointer = response.interact_pointer_pos()?;
        let rect = self.last_rect;
        let frame = self.camera.frame(rect, self.geometry.bounds);
        // Match left-click priority, including blocked dimensions and leader text over faces.
        self.leader_action(
            &response.ctx.layer_painter(response.layer_id),
            ViewportTool::Select,
            CursorProjection { frame, rect, pointer },
            None, true, false, false,
            crate::chrome::context_colors(&response.ctx).marker,
        )
    }

    pub(super) fn leader_action(
        &self,
        painter: &egui::Painter,
        tool: ViewportTool<'_>,
        cursor: CursorProjection,
        press: Option<Pos2>,
        clicked: bool,
        drag: bool,
        released: bool,
        marker: Color32,
    ) -> Option<LeaderAction> {
        if self.geometry.text_labels.is_empty() && self.geometry.dimensions.is_empty() {
            return None;
        }
        let moving = matches!(tool, ViewportTool::Move(None));
        if !moving && !matches!(tool, ViewportTool::Select) {
            return None;
        }
        if !clicked
            && !drag
            && (!moving || self.selected_leaders.is_empty() && self.selected_dimensions.is_empty())
        {
            return None;
        }
        let start = CursorProjection {
            pointer: press.filter(|_| drag).unwrap_or(cursor.pointer),
            ..cursor
        };
        let selected = moving && !self.selected_leaders.is_empty();
        let dimensions_selected = moving && !self.selected_dimensions.is_empty();
        let grabbed_dimension = if selected
            && dimensions_selected
            && drag
            && self.geometry.label_block(start, painter).is_none()
        {
            self.geometry.dimension_at(start, painter).filter(|d| {
                d.index()
                    .is_some_and(|i| self.selected_dimensions.binary_search(&i).is_ok())
            })
        } else {
            None
        };
        if grabbed_dimension.is_some()
            || !selected
                && (dimensions_selected || self.geometry.label_block(start, painter).is_none())
        {
            let marked = |d: &super::Dimension| {
                d.index()
                    .is_some_and(|i| self.selected_dimensions.binary_search(&i).is_ok())
            };
            let hit = if dimensions_selected {
                grabbed_dimension.or_else(|| self.geometry.dimensions.iter().find(|d| marked(d)))
            } else {
                self.geometry.dimension_at(start, painter)
            };
            if let Some(dim) = hit {
                let Some(index) = dim.index().filter(|_| dim.editable) else {
                    return Some(LeaderAction::Blocked);
                };
                if !moving || !dimensions_selected && !drag {
                    return clicked.then_some(LeaderAction::SelectDimension(index));
                }
                let [a, b] = dim.line.map(Vec3::from_array);
                let at = a.lerp(b, 0.5);
                let point = |c: CursorProjection| c.ray().plane(at, c.frame.eye);
                if let Some((p, q)) = point(cursor).zip(if drag { point(start) } else { Some(at) })
                {
                    let delta = (p - q).as_dvec3().to_array();
                    for d in self.geometry.dimensions.iter().filter(|d| {
                        if dimensions_selected {
                            marked(d)
                        } else {
                            d.index() == Some(index)
                        }
                    }) {
                        if let Some(preview) = d.preview_move(delta, [None; 2]) {
                            self.geometry.draw_dimension(
                                painter,
                                cursor.frame,
                                cursor.rect,
                                &preview,
                                Stroke::new(2_f32, marker),
                            );
                        }
                    }
                    if selected {
                        for l in self.geometry.text_labels.iter().filter(|l| {
                            l.index()
                                .is_some_and(|i| self.selected_leaders.binary_search(&i).is_ok())
                        }) {
                            l.preview_offset(painter, cursor.frame, cursor.rect, p - q, marker);
                        }
                    }
                    if (released || clicked) && p.distance(q) > 0.00005 {
                        return Some(LeaderAction::MoveDimension(index, delta));
                    }
                }
                return Some(LeaderAction::Blocked);
            }
            if dimensions_selected {
                return Some(LeaderAction::Blocked);
            }
        }
        let is_selected = |l: &LeaderText| {
            l.editable
                && l.index()
                    .is_some_and(|i| self.selected_leaders.binary_search(&i).is_ok())
        };
        let label = if selected {
            let hit = drag
                .then(|| self.geometry.leader_at(start, painter))
                .flatten()
                .filter(|l| is_selected(l));
            let Some(label) =
                hit.or_else(|| self.geometry.text_labels.iter().find(|l| is_selected(l)))
            else {
                return Some(LeaderAction::Blocked);
            };
            label
        } else {
            self.geometry.leader_at(start, painter)?
        };
        let index = label.index()?;
        if !label.editable {
            return Some(LeaderAction::Blocked);
        }
        if !moving || !selected && !drag {
            return clicked.then_some(LeaderAction::Select(index));
        }
        let original = Vec3::from_array(label.position);
        let intersect = |c: CursorProjection| c.ray().plane(original, c.frame.eye);
        let delta = intersect(cursor)
            .zip(if drag {
                intersect(start)
            } else {
                Some(original)
            })
            .map(|(p, q)| p - q);
        if let Some(delta) = delta {
            let mut preview_count = 0;
            for label in self.geometry.text_labels.iter().filter(|l| {
                if selected {
                    is_selected(l)
                } else {
                    l.index() == Some(index)
                }
            }) {
                preview_count += 1;
                label.preview_offset(painter, cursor.frame, cursor.rect, delta, marker);
            }
            if dimensions_selected {
                self.preview_dimensions(
                    painter,
                    cursor.frame,
                    cursor.rect,
                    &[],
                    None,
                    tool,
                    glam::Mat4::from_translation(delta),
                    marker,
                );
            }
            if selected && preview_count != self.selected_leaders.len() {
                return Some(LeaderAction::Blocked);
            }
            if (released || clicked) && delta.length() > 0.00005 {
                return Some(LeaderAction::Move(index, delta.as_dvec3().to_array()));
            }
        }
        // A failed projection or a drag over a model edge cannot transfer
        // the action from the picked annotation to the underlying mesh.
        Some(LeaderAction::Blocked)
    }
}
