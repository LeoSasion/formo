// SPDX-License-Identifier: GPL-3.0-or-later
//! The inspector, numeric field and pointer all use the same scoped edge ids.
use super::*;
use crate::app::Update;
use formo_api::{BevelOptions, Element, ElementKind, Request, Step, Target, TopologyEdit};
use std::collections::{BTreeMap, BTreeSet};

impl Workbench {
    pub(super) fn changed_native_bevel_mode(&mut self) {
        // An edge contributes both endpoints. A vertex has no unique parent edge.
        let previous = std::mem::take(&mut self.bevel.targets);
        self.bevel.reset_targets();
        if self.bevel.vertex_mode() {
            if self.bevel.shape >= 3 {
                self.bevel.shape = 0;
            }
            self.bevel.targets = if previous.is_empty() {
                self.native_bevel_selection()
            } else {
                previous
            };
        }
    }
    #[cfg(test)]
    pub(in crate::app) fn test_bevel_vertices(&mut self) {
        self.bevel.affect = 1;
        self.changed_native_bevel_mode();
    }
    pub(super) fn native_bevel_selection(&self) -> Vec<BevelTarget> {
        let mut out = Vec::new();
        let Some(parts) = self
            .part_selection
            .as_deref()
            .filter(|p| p.matches(&self.selected))
        else {
            return out;
        };
        for part in parts.parts() {
            let Some(source) = self.viewport.copy_source(&part.id) else {
                return Vec::new();
            };
            let mut edges = part.edges.iter().copied().collect::<BTreeSet<_>>();
            if self.bevel.vertex_mode() {
                edges.extend(source.face_edges(&part.faces, true).unwrap_or_default());
                if !part.vertices.is_empty()
                    && let Some(rows) = source.bevel_vertices()
                {
                    let mut missing = part.vertices.iter().map(|v| v.0).collect::<BTreeSet<_>>();
                    for (i, pair) in rows.iter().enumerate() {
                        for (end, v) in pair.iter().enumerate() {
                            if missing.remove(v) {
                                out.push(BevelTarget {
                                    id: part.id.clone(),
                                    original: Some(i),
                                    end: Some(end),
                                });
                            }
                        }
                    }
                }
            }
            out.extend(edges.into_iter().map(|i| BevelTarget {
                id: part.id.clone(),
                original: Some(i),
                end: None,
            }));
        }
        out
    }

    pub(in crate::app) fn bevel_field(&self) -> (&'static str, String) {
        let (_, en, zh) = MEASURES[self.bevel.measure];
        let label = if self.bevel.vertex_mode() {
            self.t("Distance", "距离")
        } else {
            self.t(en, zh)
        };
        (
            label,
            format!("{} · {}s", self.bevel.amount, self.bevel.segments),
        )
    }
    pub(in crate::app) fn bevel_value(&mut self, ctx: &Context, text: &str) -> bool {
        let text = text.trim();
        if let Some(n) = text.strip_suffix(['s', 'S']) {
            let Ok(n @ 1..=64) = n.trim().parse::<usize>() else {
                return false;
            };
            self.bevel.segments = n;
        } else if let Some(p) = text.strip_suffix(['p', 'P']) {
            let Ok(p) = p.trim().replace(',', ".").parse::<f32>() else {
                return false;
            };
            if !(0. < p && p < 1.) {
                return false;
            }
            self.bevel.shape = 2;
            self.bevel.profile = p;
        } else {
            if !self
                .units
                .document
                .parse_native("length", text)
                .is_some_and(|n| n > 0.0001)
            {
                return false;
            }
            self.bevel.amount = text.into();
            self.apply_bevel(ctx);
        }
        true
    }

    fn bevel_request(
        &self,
        targets: &[BevelTarget],
        preview: bool,
    ) -> Result<(Request, Preview), String> {
        let invalid = self.t(
            "Choose ordinary edges or corners within the active group.",
            "请在当前编辑范围内选择普通棱边或顶点。",
        );
        let b = &self.bevel;
        let size = self
            .units
            .document
            .parse_native("length", &b.amount)
            .filter(|n| *n > 0.0001)
            .ok_or_else(|| self.t("Enter a size above 0.1 mm.", "请输入大于 0.1 毫米的尺寸。"))?;
        use formo_api::{BevelMeasure, BevelPreset, BevelShape};
        let shape = match b.shape {
            3 => Some(BevelShape::Preset(BevelPreset::Steps)),
            4 => Some(BevelShape::Preset(BevelPreset::Supports)),
            5 => Some(BevelShape::Preset(BevelPreset::Cornice)),
            6 => Some(BevelShape::Preset(BevelPreset::Crown)),
            7 => Some(BevelShape::Controls(
                b.points
                    .iter()
                    .map(|&(x, y, smooth)| (x as f64, y as f64, smooth))
                    .collect(),
            )),
            _ => None,
        };
        let options = BevelOptions {
            size,
            segments: b.segments,
            profile: match b.shape {
                1 => 0.25,
                2 => b.profile as f64,
                _ => 0.5,
            },
            measure: [
                BevelMeasure::Radius,
                BevelMeasure::Offset,
                BevelMeasure::Width,
                BevelMeasure::Depth,
            ][b.measure],
            cut: b.corners == 1,
            shape,
        };
        let mut by_owner = BTreeMap::new();
        if targets.len() > 4096 {
            return Err(invalid.into());
        }
        for t in targets {
            by_owner.entry(&t.id).or_insert_with(Vec::new).push(t);
        }
        if by_owner.len() > formo_api::MAX_STEPS {
            return Err(invalid.into());
        }
        let mut request = Request::new(formo_api::Action::Apply);
        request.unit = formo_api::Unit::M;
        let mut drawing = Preview::default();
        for (id, hits) in by_owner {
            let source = self.viewport.copy_source(id).ok_or(invalid)?;
            let mut chosen = BTreeSet::new();
            let kind = if b.vertex_mode() {
                let rows = source.bevel_vertices().ok_or(invalid)?;
                for hit in hits {
                    let row = rows.get(hit.original.ok_or(invalid)?).ok_or(invalid)?;
                    if let Some(end) = hit.end {
                        chosen.insert(*row.get(end).ok_or(invalid)?);
                    } else {
                        chosen.extend(row);
                    }
                }
                ElementKind::Vertex
            } else {
                for hit in hits {
                    chosen.insert(hit.original.ok_or(invalid)?);
                }
                ElementKind::Edge
            };
            let elements = chosen
                .into_iter()
                .map(|index| Element { index, kind })
                .collect::<Vec<_>>();
            if preview {
                let result = source.bevel_preview(&elements, &options).map_err(|e| {
                    self.t(
                        &e.message,
                        match e.code.as_str() {
                            "limit" => "请减少倒角分段数或选区。",
                            "precision" => "倒角精度不足，请调整尺寸或使用较近的局部原点。",
                            _ => "无法完成倒角，请减小尺寸或选择没有分叉和受保护数据的棱边。",
                        },
                    )
                    .to_owned()
                })?;
                drawing.section = result
                    .section
                    .into_iter()
                    .map(|p| p.map(|v| v as f32))
                    .collect();
                drawing.loops.extend(result.loops.into_iter().map(|r| {
                    r.into_iter()
                        .map(|p| p.map(|v| v as f32))
                        .collect::<Vec<_>>()
                }));
            }
            request.steps.push(Step::EditTopology {
                target: Target::Id { id: id.clone() },
                scope: None,
                expected: None,
                edit: TopologyEdit::Bevel {
                    elements,
                    options: options.clone(),
                },
            });
        }
        Ok((request, drawing))
    }
    pub(super) fn preview_native_bevel(&mut self, ctx: &Context) {
        let b = &self.bevel;
        let targets = if b.targets.is_empty() {
            b.hover.as_slice()
        } else {
            &b.targets
        };
        let wanted = b.settings(targets);
        if b.wanted.as_ref() == Some(&wanted) {
            return;
        }
        self.bevel.preview = match self.bevel_request(targets, true) {
            Ok((_, preview)) => preview,
            Err(message) => Preview {
                error: Some(message),
                ..Default::default()
            },
        };
        self.bevel.wanted = Some(wanted);
        ctx.request_repaint();
    }
    pub(super) fn commit_native_bevel(&mut self, ctx: &Context) {
        match self.bevel_request(&self.bevel.targets, false) {
            Ok((request, _)) => {
                self.bevel.sizing = None;
                self.bevel.dragging_size = false;
                self.submit_native(
                    ctx,
                    request,
                    Update::Edited {
                        select_result: false,
                        line: false,
                    },
                );
            }
            Err(message) => self.error = Some(message),
        }
    }
    pub(super) fn accept_native_bevel(&mut self, ctx: &Context, response: ViewportResponse) {
        if self.busy {
            return;
        }
        let press = response.bevel_press;
        let pos = response.bevel_pointer;
        let (add, release, moved) = ctx.input(|i| {
            (
                i.modifiers.shift || i.modifiers.command,
                i.pointer.primary_released(),
                i.pointer.delta().length_sq() > 0.,
            )
        });
        let b = &mut self.bevel;
        b.hover = response.bevel_target;
        let Some(p) =
            pos.filter(|_| matches!(response.cursor, Some(crate::viewport::ViewportCursor::Tool)))
        else {
            if release {
                b.dragging_size = false;
            }
            return;
        };
        if add && response.clicked {
            if let Some(hit) = b.hover.clone() {
                if let Some(i) = b.targets.iter().position(|t| t == &hit) {
                    b.targets.remove(i);
                } else {
                    b.targets.push(hit)
                }
            }
            b.sizing = None;
            b.dragging_size = false;
        } else if !add {
            let mut armed = false;
            if b.sizing.is_none() && (press.is_some() || response.clicked) {
                if b.targets.is_empty()
                    && let Some(hit) = b.hover.clone()
                {
                    b.targets.push(hit);
                }
                if !b.targets.is_empty() {
                    b.sizing = Some(press.unwrap_or(p));
                    b.dragging_size = press.is_some();
                    armed = true;
                }
            }
            if let Some(start) = b.sizing {
                if (moved || release || press.is_some())
                    && p.distance(start) > 3.
                    && let Some(distance) = self.viewport.bevel_size(p, &b.targets, b.vertex_mode())
                {
                    b.amount = format!("{:.6} mm", distance * 1000.);
                }
                let drag = b.dragging_size && release && p.distance(start) > 5.;
                let second = response.clicked && !armed && !b.dragging_size;
                if release {
                    b.dragging_size = false;
                }
                if drag || second {
                    self.apply_bevel(ctx);
                    return;
                }
            }
        }
        self.preview_native_bevel(ctx);
    }
    #[cfg(test)]
    pub(in crate::app) fn bevel_test_state(&self) -> (usize, usize, Option<&str>) {
        (
            self.bevel.targets.len(),
            self.bevel.preview.loops.len(),
            self.bevel.preview.error.as_deref(),
        )
    }
}
