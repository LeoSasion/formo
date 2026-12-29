use std::{sync::mpsc, time::Duration};

use eframe::egui::{self, Context, Pos2, Rect, RichText, Stroke, Ui, Vec2};
use serde::Deserialize;
use serde_json::{Value, json};

#[cfg(not(target_arch = "wasm32"))]
#[path = "native_bevel.rs"]
mod native;
use super::{Tool, Workbench, inspector::field_row};
use crate::{
    api,
    chrome,
    viewport::{BevelTarget, ViewportResponse, ViewportTool},
};

const AFFECT: [(&str, &str, &str); 2] =
    [("edges", "Edges", "边线"), ("vertices", "Vertices", "顶点")];
const MEASURES: [(&str, &str, &str); 4] = [
    ("radius", "Radius", "半径"),
    ("offset", "Offset", "偏移"),
    ("width", "Width", "宽度"),
    ("depth", "Depth", "深度"),
];
const PROFILES: [(&str, &str, &str); 8] = [
    ("round", "Round", "圆弧"),
    ("flat", "Flat (chamfer)", "平面倒角"),
    ("value", "Curve (value 0–1)", "曲线（数值 0–1）"),
    ("steps", "Steps", "台阶"),
    ("supports", "Round with supports", "带支撑的圆弧"),
    ("cornice", "Cornice", "檐口"),
    ("crown", "Crown moulding", "冠饰线脚"),
    ("custom", "Custom", "自定义"),
];
const CORNERS: [(&str, &str, &str); 2] = [("round", "Fill", "填充"), ("cut", "Cut off", "切平")];

#[derive(Deserialize, Default)]
struct Preview {
    section: Vec<[f32; 2]>,
    loops: Vec<Vec<[f32; 3]>>,
    #[serde(default)]
    curves: Vec<Vec<[f32; 3]>>,
    error: Option<String>,
}

type PreviewResult = (Value, Result<Preview, String>);

pub(super) struct Bevel {
    affect: usize,
    measure: usize,
    shape: usize,
    corners: usize,
    amount: String,
    segments: usize,
    profile: f32,
    points: Vec<(f32, f32, bool)>,
    smooth: bool,
    active_point: Option<usize>,
    dragging: Option<usize>,
    targets: Vec<BevelTarget>,
    hover: Option<BevelTarget>,
    preview: Preview,
    wanted: Option<Value>,
    preview_at: f64,
    reply: (mpsc::Sender<PreviewResult>, mpsc::Receiver<PreviewResult>),
    pending: bool,
    submitted: bool,
    sizing: Option<Pos2>,
    dragging_size: bool,
}

impl Default for Bevel {
    fn default() -> Self {
        let mut points = vec![(1.0, 0.0, false)];
        for i in 1..4 {
            let angle = std::f32::consts::FRAC_PI_8 * i as f32;
            points.push((angle.cos(), angle.sin(), true));
        }
        points.push((0.0, 1.0, false));
        Self {
            affect: 0,
            measure: 0,
            shape: 0,
            corners: 0,
            amount: "25 mm".into(),
            segments: 8,
            profile: 0.5,
            points,
            smooth: true,
            active_point: None,
            dragging: None,
            targets: Vec::new(),
            hover: None,
            preview: Preview::default(),
            wanted: None,
            preview_at: 0.0,
            reply: mpsc::channel(),
            pending: false,
            submitted: false,
            sizing: None,
            dragging_size: false,
        }
    }
}

impl Bevel {
    pub(super) fn clear_hover(&mut self) {
        self.hover = None;
    }
    pub(super) fn reset_targets(&mut self) {
        self.targets.clear();
        self.sizing = None;
        self.dragging_size = false;
        self.hover = None;
        self.wanted = None;
        self.preview = Preview::default();
    }

    pub(super) fn invalidate(&mut self, exists: impl Fn(&str) -> bool) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.targets.iter().any(|t| t.original.is_some()) {
            self.reset_targets();
            return;
        }
        self.targets.retain(|target| exists(&target.id));
        self.hover = None;
        self.wanted = None;
        self.preview.loops.clear();
        self.preview.curves.clear();
    }

    pub(super) fn vertex_mode(&self) -> bool {
        self.affect == 1
    }

    fn profile_options(&mut self) -> &'static [(&'static str, &'static str, &'static str)] {
        let profiles = if self.vertex_mode() { &PROFILES[..3] } else { &PROFILES[..] };
        // The mode picker updates before the rest of the panel in the same frame.
        if self.shape >= profiles.len() {
            self.shape = 0;
            self.preview.section.clear();
        }
        profiles
    }

    pub(super) fn step_measure(&mut self) {
        if !self.vertex_mode() {
            self.measure = (self.measure + 1) % MEASURES.len();
        }
    }

    fn settings(&self, targets: &[BevelTarget]) -> Value {
        let (profile, shape) = match self.shape {
            1 => (0.25, Value::Null),
            2 => (self.profile, Value::Null),
            3..=6 => (0.5, json!(PROFILES[self.shape].0)),
            7 => (0.5, json!(self.points)),
            _ => (0.5, Value::Null),
        };
        json!({
            "targets": targets,
            "amount": self.amount,
            "affect": AFFECT[self.affect].0,
            "measure": MEASURES[self.measure].0,
            "segments": self.segments,
            "profile": profile,
            "shape": shape,
            "corners": CORNERS[self.corners].0,
        })
    }

    pub(super) fn viewport_tool(&self) -> ViewportTool<'_> {
        ViewportTool::Bevel {
            vertices: self.vertex_mode(),
            targets: &self.targets,
            preview: &self.preview.loops,
            curves: &self.preview.curves,
        }
    }

    fn editor(&mut self, ui: &mut Ui, chinese: bool, just_opened: bool) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            let side = (ui.available_width() - 136.0).clamp(88.0, 154.0);
            let (box_rect, response) =
                ui.allocate_exact_size(Vec2::splat(side), egui::Sense::click_and_drag());
            if just_opened && box_rect.bottom() > ui.clip_rect().bottom() {
                response.scroll_to_me(Some(egui::Align::Center));
            }
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Other,
                    true,
                    if chinese {
                        "倒角截面编辑器"
                    } else {
                        "Bevel section editor"
                    },
                )
            });
            let graph = box_rect.shrink(11.0);
            let screen = |x: f32, y: f32| {
                Pos2::new(
                    graph.left() + x * graph.width(),
                    graph.bottom() - y * graph.height(),
                )
            };
            let unit = |p: Pos2| {
                let p = p.clamp(graph.min, graph.max);
                Pos2::new(
                    (p.x - graph.left()) / graph.width(),
                    (graph.bottom() - p.y) / graph.height(),
                )
            };
            let pointer = response.interact_pointer_pos();
            let hit = |pointer: Pos2| {
                self.points
                    .iter()
                    .enumerate()
                    .filter_map(|(i, &(x, y, _))| {
                        let distance = pointer.distance(screen(x, y));
                        (distance <= 8.0).then_some((i, distance))
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(i, _)| i)
            };
            let editable = |i| i > 0 && i < self.points.len() - 1;
            if response.drag_started_by(egui::PointerButton::Primary) {
                self.dragging = response
                    .ctx
                    .input(|i| {
                        i.pointer.press_origin().or_else(|| {
                            i.events.iter().find_map(|event| match event {
                                egui::Event::PointerButton {
                                    button: egui::PointerButton::Primary,
                                    pressed: true,
                                    pos,
                                    ..
                                } if box_rect.contains(*pos) => Some(*pos),
                                _ => None,
                            })
                        })
                    })
                    .or(pointer)
                    .and_then(hit)
                    .filter(|i| editable(*i));
                self.active_point = self.dragging;
            }
            if response.clicked() {
                self.active_point = pointer.and_then(hit).filter(|i| editable(*i));
            }
            if response.secondary_clicked() {
                if let Some(i) = pointer.and_then(hit).filter(|i| editable(*i)) {
                    self.points.remove(i);
                    self.active_point = None;
                }
            } else if response.double_clicked() {
                if let Some(p) = pointer {
                    match hit(p) {
                        Some(i) if editable(i) => {
                            self.points[i].2 = !self.points[i].2;
                            self.active_point = Some(i);
                        }
                        None if self.points.len() < 64 => {
                            let p = unit(p);
                            let i = self
                                .points
                                .windows(2)
                                .enumerate()
                                .min_by(|(_, a), (_, b)| {
                                    let distance = |ends: &[(f32, f32, bool)]| {
                                        let a = Pos2::new(ends[0].0, ends[0].1);
                                        let b = Pos2::new(ends[1].0, ends[1].1);
                                        let edge = b - a;
                                        let fraction = ((p - a).dot(edge)
                                            / edge.length_sq().max(1e-12))
                                        .clamp(0.0, 1.0);
                                        p.distance_sq(a + fraction * edge)
                                    };
                                    distance(a).total_cmp(&distance(b))
                                })
                                .map_or(1, |(i, _)| i + 1);
                            let smooth = self.smooth != ui.input(|input| input.modifiers.shift);
                            self.points.insert(i, (p.x, p.y, smooth));
                            self.active_point = Some(i);
                        }
                        _ => {}
                    }
                }
            }
            let drag_point = if response.drag_stopped_by(egui::PointerButton::Primary) {
                ui.input(|input| {
                    input.events.iter().find_map(|event| match event {
                        egui::Event::PointerButton {
                            button: egui::PointerButton::Primary,
                            pressed: false,
                            pos,
                            ..
                        } => Some(*pos),
                        _ => None,
                    })
                })
                .or(pointer)
            } else if response.dragged_by(egui::PointerButton::Primary) {
                pointer
            } else {
                None
            };
            if let (Some(i), Some(pointer)) = (self.dragging, drag_point) {
                let p = unit(pointer);
                self.points[i].0 = p.x;
                self.points[i].1 = p.y;
            }
            if !ui.input(|input| input.pointer.primary_down()) {
                self.dragging = None;
            }
            let painter = ui.painter().with_clip_rect(box_rect);
            let colors = chrome::colors(ui);
            painter.rect_filled(box_rect, 0, colors.paper);
            painter.rect_stroke(
                box_rect,
                0,
                Stroke::new(1.0_f32, colors.line),
                egui::StrokeKind::Inside,
            );
            for i in 1..4 {
                let k = i as f32 / 4.0;
                painter.line_segment(
                    [screen(k, 0.0), screen(k, 1.0)],
                    Stroke::new(0.75_f32, colors.line),
                );
                painter.line_segment(
                    [screen(0.0, k), screen(1.0, k)],
                    Stroke::new(0.75_f32, colors.line),
                );
            }
            // Triangles cover each piece to the interior corner, as in the section preview.
            let section: Vec<_> = if self.preview.section.is_empty() || self.dragging.is_some() {
                self.points.iter().map(|&(x, y, _)| screen(x, y)).collect()
            } else {
                self.preview
                    .section
                    .iter()
                    .map(|&[x, y]| screen(x, y))
                    .collect()
            };
            let mut fill = egui::Mesh::default();
            let interior = screen(0.0, 0.0);
            for edge in section.windows(2) {
                let index = fill.vertices.len() as u32;
                for p in [interior, edge[0], edge[1]] {
                    fill.colored_vertex(p, colors.active);
                }
                fill.add_triangle(index, index + 1, index + 2);
            }
            painter.add(egui::Shape::mesh(fill));
            painter.add(egui::Shape::line(section, Stroke::new(2.0_f32, colors.ink)));
            for (i, &(x, y, smooth)) in self.points.iter().enumerate() {
                let p = screen(x, y);
                let color = if Some(i) == self.active_point {
                    colors.marker
                } else {
                    colors.ink
                };
                if smooth {
                    painter.circle(p, 4.0, colors.panel, Stroke::new(1.5_f32, color));
                } else {
                    painter.rect_filled(Rect::from_center_size(p, Vec2::splat(6.0)), 0, color);
                }
            }
            response.on_hover_text(if chinese {
                "双击添加点或切换点类型，右键删除。"
            } else {
                "Double-click to add a point or change its type. Right-click to remove it."
            });
            ui.vertical(|ui| {
                ui.add_space(40.0);
                for (value, en, zh) in [
                    (true, "Smooth point", "平滑点"),
                    (false, "Corner point", "尖角点"),
                ] {
                    let label = if chinese { zh } else { en };
                    let current = self.active_point.map_or(self.smooth, |i| self.points[i].2);
                    if chrome::menu_row(ui, label, "", current == value, true).clicked() {
                        self.smooth = value;
                        if let Some(i) = self.active_point {
                            self.points[i].2 = value;
                        }
                    }
                }
            });
        });
    }
}

impl Workbench {
    pub(super) fn start_bevel(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            self.bevel.targets = self.native_bevel_selection();
            return;
        }
        self.bevel.targets = bevel_selection(
            &self.selected,
            &self.editable_edges,
            &self.objects,
            self.bevel.vertex_mode(),
        );
    }

    pub(super) fn accept_bevel(&mut self, ctx: &Context, response: ViewportResponse) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            self.accept_native_bevel(ctx, response);
            return;
        }
        self.bevel.hover = response.bevel_target.clone();
        if !response.clicked {
            return;
        }
        let additive = ctx.input(|input| input.modifiers.shift || input.modifiers.command);
        let targets = &mut self.bevel.targets;
        if !additive {
            targets.clear();
        }
        if let Some(target) = response.bevel_target {
            if let Some(index) = targets.iter().position(|picked| *picked == target) {
                targets.remove(index);
            } else {
                targets.push(target);
            }
        }
        self.error = None;
    }

    pub(super) fn apply_bevel(&mut self, ctx: &Context) {
        if self.busy || self.bevel.targets.is_empty() {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            self.commit_native_bevel(ctx);
            return;
        }
        let mut command = self.bevel.settings(&self.bevel.targets);
        command["op"] = json!("bevel");
        self.edit(ctx, command);
    }

    pub(super) fn poll_bevel(&mut self, ctx: &Context) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            if self.tool == Tool::Bevel && !self.busy {
                self.preview_native_bevel(ctx);
            }
            return;
        }
        let Some(url) = self.session_url("bevel-preview") else {
            return;
        };
        if self.tool == Tool::Bevel && !self.busy {
            let targets = if self.bevel.targets.is_empty() {
                self.bevel.hover.as_slice()
            } else {
                &self.bevel.targets
            };
            let now = ctx.input(|input| input.time);
            let wanted = self.bevel.settings(targets);
            if self.bevel.wanted.as_ref() != Some(&wanted) {
                self.bevel.wanted = Some(wanted);
                self.bevel.preview_at = now + 0.065;
                self.bevel.preview.loops.clear();
                self.bevel.preview.curves.clear();
                self.bevel.preview.error = None;
                self.bevel.submitted = false;
            }
            if !self.bevel.pending && !self.bevel.submitted {
                if now < self.bevel.preview_at {
                    ctx.request_repaint_after(Duration::from_secs_f64(self.bevel.preview_at - now));
                } else {
                    let args = self.bevel.wanted.clone().unwrap();
                    let request = api::json_request(url, args.clone());
                    let tx = self.bevel.reply.0.clone();
                    let ctx = ctx.clone();
                    self.bevel.pending = true;
                    self.bevel.submitted = true;
                    api::fetch(request, move |result| {
                        let result = result.and_then(|bytes| {
                            serde_json::from_slice(&bytes).map_err(|error| error.to_string())
                        });
                        let _ = tx.send((args, result));
                        ctx.request_repaint();
                    });
                }
            }
        }
        if let Ok((args, result)) = self.bevel.reply.1.try_recv() {
            self.bevel.pending = false;
            if self.bevel.wanted.as_ref() == Some(&args) && !self.busy && self.tool == Tool::Bevel {
                match result {
                    Ok(preview) => self.bevel.preview = preview,
                    Err(error) => self.bevel.preview.error = Some(error),
                }
            }
            ctx.request_repaint();
        }
    }

    pub(super) fn bevel_panel(&mut self, ui: &mut Ui) {
        let chinese = self.chinese;
        let t = |en, zh| if chinese { zh } else { en };
        let title = t("Bevel & Fillet", "倒角与圆角");
        let mut cancel = false;
        let mut apply = false;
        let native = self.is_native();
        #[cfg(not(target_arch = "wasm32"))]
        let old_affect = self.bevel.affect;
        super::inspector::settings_header(
            ui,
            title,
            t("Close", "关闭"),
            self.icons.image("window_close", 16.0),
            &mut cancel,
        );
        egui::TopBottomPanel::bottom("bevel_actions")
            .show_separator_line(false)
            .frame(egui::Frame::new().inner_margin(super::inspector::panel_margin(ui, 16)))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    cancel |= ui
                        .add(
                            chrome::dialog_secondary(t("Cancel", "取消"))
                                .min_size(Vec2::new(54.0, 38.0)),
                        )
                        .clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        apply = ui
                            .add_enabled(
                                !self.busy && !self.bevel.targets.is_empty(),
                                chrome::dialog_primary(t("Apply", "应用"))
                                    .min_size(Vec2::new(84.0, 38.0)),
                            )
                            .clicked();
                    });
                });
            });
        egui::ScrollArea::vertical()
            .id_salt("bevel_profile_controls")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(super::inspector::panel_margin(ui, 20))
                    .show(ui, |ui| {
                        let b = &mut self.bevel;
                        ui.spacing_mut().item_spacing.y = 9.0;
                        let targets = b.targets.len();
                        let selection = if targets == 0 {
                            t("Select an edge or corner", "选择一条边或一个顶点").to_owned()
                        } else if chinese {
                            let entity = if b.vertex_mode() { "项" } else { "条边" };
                            format!("已选择 {targets} {entity}")
                        } else {
                            let entity = match (b.vertex_mode(), targets) {
                                (true, 1) => "target",
                                (true, _) => "targets",
                                (false, 1) => "edge",
                                (false, _) => "edges",
                            };
                            format!("{targets} {entity} selected")
                        };
                        ui.label(
                            RichText::new(self.edit_path.last().map_or_else(
                                || selection.clone(),
                                |name| format!("{name} · {selection}"),
                            ))
                            .color(chrome::colors(ui).muted),
                        );
                        ui.add_space(12.0);
                        let previous_affect = b.affect;
                        option_row(ui, t("Affect", "作用于"), &mut b.affect, &AFFECT, chinese);
                        if !native && b.affect != previous_affect {
                            b.hover = None;
                            let mut seen = std::collections::HashSet::new();
                            for target in &mut b.targets {
                                target.end = None;
                            }
                            b.targets.retain(|target| {
                                (b.affect == 1 || self.editable_edges.contains(&target.id))
                                    && seen.insert(target.id.clone())
                            });
                            if b.targets.is_empty() {
                                b.targets = bevel_selection(
                                    &self.selected,
                                    &self.editable_edges,
                                    &self.objects,
                                    b.vertex_mode(),
                                );
                            }
                        }
                        if !b.vertex_mode() {
                            option_row(
                                ui,
                                t("Size as", "尺寸方式"),
                                &mut b.measure,
                                &MEASURES,
                                chinese,
                            );
                        }
                        let amount = if b.vertex_mode() {
                            t("Distance", "距离")
                        } else {
                            let (_, en, zh) = MEASURES[b.measure];
                            t(en, zh)
                        };
                        field_row(ui, amount, |ui| {
                            let response = ui.add(chrome::dialog_input(
                                egui::TextEdit::singleline(&mut b.amount)
                                    .frame(false)
                                    .char_limit(150)
                                    .id_salt("bevel_amount"),
                            ));
                            if response.lost_focus()
                                && ui.input(|input| input.key_pressed(egui::Key::Enter))
                            {
                                apply = true;
                            }
                        });
                        field_row(ui, t("Segments", "分段"), |ui| {
                            ui.add(
                                egui::DragValue::new(&mut b.segments)
                                    .range(1..=64)
                                    .speed(0.1),
                            );
                        });
                        ui.add_space(7.0);
                        ui.separator();
                        ui.add_space(7.0);
                        ui.label(
                            RichText::new(t("Section profile", "截面轮廓"))
                                .font(chrome::medium(16.0)),
                        );
                        let profiles = b.profile_options();
                        let previous_shape = b.shape;
                        option_row(ui, t("Profile", "轮廓"), &mut b.shape, profiles, chinese);
                        if b.shape != previous_shape {
                            b.preview.section.clear();
                        }
                        if b.shape == 2 {
                            field_row(ui, t("Profile value", "轮廓值"), |ui| {
                                ui.add(
                                    egui::DragValue::new(&mut b.profile)
                                        .range(0.01..=0.99)
                                        .fixed_decimals(2)
                                        .speed(0.01),
                                );
                            });
                        } else if b.shape == 7 {
                            b.editor(ui, chinese, b.shape != previous_shape);
                        }
                        if !b.vertex_mode() {
                            option_row(ui, t("Corners", "转角"), &mut b.corners, &CORNERS, chinese);
                        }
                        if let Some(error) = &b.preview.error {
                            ui.colored_label(ui.visuals().error_fg_color, error);
                        }
                    });
            });
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() && old_affect != self.bevel.affect {
            self.changed_native_bevel_mode();
        }
        if cancel {
            self.set_tool(Tool::Select);
        } else if apply {
            self.apply_bevel(ui.ctx());
        }
    }
}

fn bevel_selection(
    selected: &[String],
    editable_edges: &[String],
    objects: &[api::Object],
    vertices: bool,
) -> Vec<BevelTarget> {
    selected
        .iter()
        .filter(|id| {
            editable_edges.contains(id)
                || (vertices
                    && objects.iter().any(|object| {
                        object.id == **id
                            && object.kind == "face"
                            && object.editable
                            && !object.hidden
                    }))
        })
        .map(|id| BevelTarget {
            id: id.clone(),
            #[cfg(not(target_arch = "wasm32"))]
            original: None,
            end: None,
        })
        .collect()
}

fn option_row(
    ui: &mut Ui,
    label: &str,
    active: &mut usize,
    options: &[(&str, &str, &str)],
    chinese: bool,
) {
    field_row(ui, label, |ui| {
        let (_, en, zh) = options[*active];
        chrome::combo_box(label)
            .width(ui.available_width())
            .selected_text(if chinese { zh } else { en })
            .show_ui(ui, |ui| {
                for (i, &(_, en, zh)) in options.iter().enumerate() {
                    chrome::combo_option(ui, active, i, if chinese { zh } else { en });
                }
            });
    });
}

#[test]
fn custom_bevel_preview_uses_theme_fill_without_moving_control_points() {
    let ctx = egui::Context::default();
    chrome::setup(&ctx);
    let mut bevel = Bevel {
        active_point: Some(1),
        ..Default::default()
    };
    let mut positions = None;
    for theme in [chrome::InterfaceTheme::Light, chrome::InterfaceTheme::Dark] {
        theme.apply(&ctx);
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| bevel.editor(ui, false, false));
        });
        let colors = chrome::context_colors(&ctx);
        let vertices = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Mesh(mesh) => Some(&mesh.vertices),
                _ => None,
            })
            .unwrap();
        assert_eq!(vertices.len(), (bevel.points.len() - 1) * 3);
        assert!(vertices.iter().all(|v| v.color == colors.active));
        assert!(output.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Circle(c) if c.stroke.color == colors.marker)
        }));
        let points = vertices.iter().map(|v| v.pos).collect::<Vec<_>>();
        if let Some(previous) = positions.replace(points.clone()) {
            assert_eq!(points, previous);
        }
    }
}

#[test]
fn switching_to_vertices_resolves_the_profile_before_drawing_the_picker() {
    for shape in 0..PROFILES.len() {
        let mut bevel = Bevel { shape, ..Default::default() };
        assert_eq!(bevel.profile_options()[shape], PROFILES[shape]);
        bevel.affect = 1;
        let choices = bevel.profile_options();
        assert_eq!(choices.len(), 3);
        assert_eq!(choices[bevel.shape], PROFILES[if shape < 3 { shape } else { 0 }]);
    }
}
