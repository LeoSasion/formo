use std::sync::mpsc;

use eframe::egui::{self, Align, Align2, Context, FontId, RichText, Ui, Vec2};
use serde::Deserialize;
use serde_json::json;

use super::{Tool, Workbench};
use crate::api;
use crate::chrome::{self, INK, MARKER, MUTED, PANEL};
use crate::viewport::{ViewportResponse, ViewportTool};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Operation {
    OuterShell,
    Union,
    Subtract,
    Trim,
    Intersect,
    Split,
}

impl Operation {
    const ALL: [Self; 6] = [
        Self::OuterShell,
        Self::Union,
        Self::Subtract,
        Self::Trim,
        Self::Intersect,
        Self::Split,
    ];

    pub(super) fn label(self) -> (&'static str, &'static str) {
        match self {
            Self::OuterShell => ("Outer Shell", "外壳"),
            Self::Union => ("Union", "并集"),
            Self::Subtract => ("Subtract", "相减"),
            Self::Trim => ("Trim", "修剪"),
            Self::Intersect => ("Intersect", "相交"),
            Self::Split => ("Split", "分割"),
        }
    }

    fn request(self) -> &'static str {
        match self {
            Self::OuterShell => "outer_shell",
            Self::Union => "union",
            Self::Subtract => "subtract",
            Self::Trim => "trim",
            Self::Intersect => "intersect",
            Self::Split => "split",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::OuterShell => "outer_shell",
            Self::Union => "solid_union",
            Self::Subtract => "solid_subtract",
            Self::Trim => "solid_trim",
            Self::Intersect => "solid_intersect",
            Self::Split => "solid_split",
        }
    }

    fn ordered(self) -> bool {
        matches!(self, Self::Subtract | Self::Trim)
    }

    fn chains(self) -> bool {
        matches!(self, Self::OuterShell | Self::Union)
    }

    fn accepts_preselection(self, count: usize) -> bool {
        match self {
            Self::Subtract | Self::Trim => false,
            Self::Split => count == 2,
            _ => count >= 2,
        }
    }
}

struct Pick {
    id: String,
    point: [f32; 3],
}

#[derive(Deserialize)]
struct Check {
    valid: bool,
    revision: String,
}

type Reply = (u64, Pick, Result<Check, String>);

enum Completion {
    Close,
    Repeat,
    Chain,
}

pub(super) struct SolidTools {
    pub(super) available: bool,
    mode: Option<Operation>,
    first: Option<Pick>,
    checking: bool,
    ticket: u64,
    result_pending: Option<Completion>,
    replies: (mpsc::Sender<Reply>, mpsc::Receiver<Reply>),
}

impl Default for SolidTools {
    fn default() -> Self {
        Self {
            available: false,
            mode: None,
            first: None,
            checking: false,
            ticket: 0,
            result_pending: None,
            replies: mpsc::channel(),
        }
    }
}

impl SolidTools {
    pub(super) fn is_open(&self) -> bool {
        self.mode.is_some()
    }

    pub(super) fn close(&mut self) {
        self.clear_pick();
        self.mode = None;
        self.result_pending = None;
    }

    fn clear_pick(&mut self) {
        self.first = None;
        self.checking = false;
        self.ticket += 1;
    }
}

impl Workbench {
    pub(super) fn open_solid_tools(&mut self, ctx: &Context, mode: Operation, preselect: bool) {
        let groups = || {
            self.selected.iter().all(|id| {
                self.objects
                    .iter()
                    .any(|object| object.id == *id && object.kind == "group" && object.editable)
            })
        };
        let start = preselect
            && !self.solid_tools.is_open()
            && mode.accepts_preselection(self.selected.len())
            && groups();
        self.set_tool(Tool::Select);
        self.camera_open = false;
        self.inspector_open = Some(true);
        self.solid_tools.mode = Some(mode);
        if start {
            self.apply_solid_operation(ctx, mode, self.selected.clone(), Completion::Close);
        } else {
            self.selected.clear();
            self.hidden_selection.clear();
            self.focused_object = None;
        }
    }

    pub(super) fn cancel_solid_tools(&mut self) -> bool {
        if !self.solid_tools.is_open() {
            return false;
        }
        if self.solid_tools.first.is_some() || self.solid_tools.checking {
            self.solid_tools.clear_pick();
            self.selected.clear();
        } else {
            self.solid_tools.close();
        }
        self.error = None;
        true
    }

    pub(super) fn invalidate_solid_pick(&mut self) {
        if self.solid_tools.first.as_ref().is_some_and(|pick| {
            !self
                .objects
                .iter()
                .any(|object| object.id == pick.id && object.editable)
        }) {
            self.solid_tools.clear_pick();
        }
    }

    pub(super) fn solid_viewport_tool(&self) -> Option<ViewportTool<'static>> {
        let tools = &self.solid_tools;
        Some(ViewportTool::Solid {
            first: tools.first.as_ref().map(|pick| pick.point),
            cutter: tools.mode?.ordered(),
        })
    }

    pub(super) fn accept_solid_viewport(
        &mut self,
        ctx: &Context,
        response: &ViewportResponse,
    ) -> bool {
        let Some(mode) = self.solid_tools.mode else {
            return false;
        };
        if !response.clicked || self.solid_tools.checking {
            return true;
        }
        let Some(id) = response.object.as_ref() else {
            return true;
        };
        let Some(object) = self
            .objects
            .iter()
            .find(|o| o.id == *id && o.kind == "group" && o.editable)
        else {
            self.error = Some(
                self.t(
                    "Choose a closed solid group or component.",
                    "请选择封闭的实体组或组件。",
                )
                .into(),
            );
            return true;
        };
        self.error = None;
        if let Some(first) = &self.solid_tools.first {
            if first.id != *id {
                self.apply_solid_operation(
                    ctx,
                    mode,
                    vec![first.id.clone(), id.clone()],
                    if mode.chains() {
                        Completion::Chain
                    } else {
                        Completion::Repeat
                    },
                );
            }
        } else if let Some(url) = self.session_url("solid-check")
            && let Some(point) = response
                .point
                .map(|point| point.position)
                .or_else(|| center(object.bounds))
        {
            let tx = self.solid_tools.replies.0.clone();
            let ticket = self.solid_tools.ticket;
            let pick = Pick {
                id: id.clone(),
                point,
            };
            let ctx = ctx.clone();
            self.solid_tools.checking = true;
            api::fetch(api::json_request(url, json!({"id": id})), move |result| {
                let result = result.and_then(|bytes| {
                    serde_json::from_slice(&bytes).map_err(|error| error.to_string())
                });
                let _ = tx.send((ticket, pick, result));
                ctx.request_repaint();
            });
        }
        true
    }

    pub(super) fn poll_solid_check(&mut self) {
        while let Ok((ticket, pick, result)) = self.solid_tools.replies.1.try_recv() {
            if ticket != self.solid_tools.ticket || !self.solid_tools.is_open() {
                continue;
            }
            self.solid_tools.checking = false;
            if self.busy {
                continue;
            }
            match result {
                Ok(check) if Some(check.revision.as_str()) != self.modeling.revision() => {}
                Ok(check) if check.valid => {
                    self.selected = vec![pick.id.clone()];
                    self.solid_tools.first = Some(pick);
                }
                Ok(_) => {
                    self.error = Some(
                        self.t(
                            "Choose a closed solid group or component.",
                            "请选择封闭的实体组或组件。",
                        )
                        .into(),
                    );
                }
                Err(error) => self.error = Some(error),
            }
        }
    }

    fn apply_solid_operation(
        &mut self,
        ctx: &Context,
        mode: Operation,
        ids: Vec<String>,
        completion: Completion,
    ) {
        self.solid_tools.result_pending = Some(completion);
        self.edit(
            ctx,
            json!({"op":"solid_operation", "operation":mode.request(), "ids":ids}),
        );
    }

    pub(super) fn solid_operation_finished(&mut self, success: bool) {
        let Some(completion) = self.solid_tools.result_pending.take() else {
            return;
        };
        self.solid_tools.clear_pick();
        if success && matches!(completion, Completion::Chain) {
            self.solid_tools.first = self.selected.first().and_then(|id| {
                let object = self.objects.iter().find(|object| object.id == *id)?;
                Some(Pick {
                    id: id.clone(),
                    point: center(object.bounds)?,
                })
            });
        } else if success && matches!(completion, Completion::Close) {
            self.solid_tools.close();
        } else if !success {
            self.selected.clear();
            if self.chinese {
                let localized = match self.error.as_deref() {
                    Some("The two solids do not overlap.") => Some("两个实体没有相交。"),
                    Some("The operation leaves nothing.") => Some("布尔操作没有剩余实体。"),
                    Some("Choose closed solid groups or components.") => {
                        Some("请选择封闭的实体组或组件。")
                    }
                    Some("A selected solid has geometry the operation cannot read.") => {
                        Some("选中的实体包含无法处理的几何。")
                    }
                    _ => None,
                };
                if let Some(message) = localized {
                    self.error = Some(message.into());
                }
            }
        }
    }

    pub(super) fn solid_hint(&self) -> Option<&str> {
        let mode = self.solid_tools.mode?;
        Some(if self.solid_tools.checking {
            self.t("Checking the solid…", "正在检查实体…")
        } else if mode.ordered() && self.solid_tools.first.is_some() {
            self.t(
                "Cutter selected. Click the target solid. Esc cancels.",
                "已选切割体。单击目标实体，按 Esc 取消。",
            )
        } else if mode.ordered() {
            self.t(
                "Click the cutter, then the target solid.",
                "先单击切割体，再单击目标实体。",
            )
        } else if self.solid_tools.first.is_some() {
            self.t(
                "Click the next closed solid. Esc cancels.",
                "单击下一个封闭实体，按 Esc 取消。",
            )
        } else {
            self.t("Click the first closed solid.", "单击第一个封闭实体。")
        })
    }

    pub(super) fn solid_panel(&mut self, ui: &mut Ui) {
        let Some(mode) = self.solid_tools.mode else {
            return;
        };
        let active = self.solid_tools.first.is_some();
        let awaiting = self.solid_tools.checking;
        let (en, zh) = mode.label();
        let selected = self.t(en, zh);
        egui::TopBottomPanel::bottom("solid_tools_footer")
            .frame(
                egui::Frame::new()
                    .fill(PANEL)
                    .inner_margin(egui::Margin::symmetric(16, 10)),
            )
            .show_inside(ui, |ui| {
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    let label = if active || awaiting {
                        self.t("Cancel pick", "取消拾取")
                    } else {
                        self.t("Close", "关闭")
                    };
                    if ui
                        .add_enabled(
                            !self.busy,
                            egui::Button::new(label).min_size(Vec2::new(82.0, 36.0)),
                        )
                        .clicked()
                    {
                        self.cancel_solid_tools();
                    }
                });
            });
        egui::ScrollArea::vertical()
            .id_salt("solid_tools_controls")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin::same(20))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 7.0;
                        ui.label(RichText::new(self.t("Solid tools", "实体工具")).size(22.0));
                        ui.label(RichText::new(selected).color(MUTED));
                        ui.add_space(5.0);
                        ui.label(RichText::new(self.t("Operation", "运算")).size(17.0));
                        let width = (ui.available_width() - 8.0) / 2.0;
                        for row in Operation::ALL.chunks_exact(2) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                for &operation in row {
                                    let (en, zh) = operation.label();
                                    let label = self.t(en, zh);
                                    let (area, response) = ui.allocate_exact_size(
                                        Vec2::new(width, 40.0),
                                        egui::Sense::click(),
                                    );
                                    let enabled = !self.busy;
                                    response.widget_info(|| {
                                        egui::WidgetInfo::selected(
                                            egui::WidgetType::Button,
                                            enabled,
                                            operation == mode,
                                            label,
                                        )
                                    });
                                    ui.painter().add(chrome::horizontal_control_background(&response, area, operation == mode));
                                    if let Some(icon) = self.icons.image(operation.icon(), 20.0) {
                                        icon.paint_at(
                                            ui,
                                            egui::Rect::from_center_size(
                                                area.left_center() + Vec2::X * 18.0,
                                                Vec2::splat(20.0),
                                            ),
                                        );
                                    }
                                    ui.painter().text(
                                        area.left_center() + Vec2::X * 36.0,
                                        Align2::LEFT_CENTER,
                                        label,
                                        FontId::proportional(14.0),
                                        INK,
                                    );
                                    if enabled && response.clicked() && operation != mode {
                                        self.open_solid_tools(ui.ctx(), operation, false);
                                    }
                                }
                            });
                        }
                        ui.add_space(9.0);
                        ui.separator();
                        ui.label(RichText::new(self.t("Pick order", "拾取顺序")).size(17.0));
                        let labels = if mode.ordered() {
                            [self.t("Cutter", "切割体"), self.t("Target", "目标实体")]
                        } else {
                            [
                                self.t("First solid", "第一个实体"),
                                self.t("Second solid", "第二个实体"),
                            ]
                        };
                        for (index, label) in labels.into_iter().enumerate() {
                            let (_, area) =
                                ui.allocate_space(Vec2::new(ui.available_width(), 34.0));
                            let next = usize::from(active);
                            if index == next {
                                chrome::accent(ui.painter(), area);
                            }
                            let status = if index < next {
                                self.t("Selected", "已选")
                            } else if index == next {
                                self.t("Awaiting pick", "待拾取")
                            } else {
                                ""
                            };
                            ui.painter().text(
                                area.left_center() + Vec2::X * 10.0,
                                Align2::LEFT_CENTER,
                                format!("{}   {label}", index + 1),
                                FontId::proportional(15.0),
                                INK,
                            );
                            ui.painter().text(
                                area.right_center() - Vec2::X * 9.0,
                                Align2::RIGHT_CENTER,
                                status,
                                FontId::proportional(13.0),
                                MUTED,
                            );
                        }
                        ui.add_space(10.0);
                        if let Some(error) = &self.error {
                            ui.label(RichText::new(error).color(MARKER));
                        } else if let Some(hint) = self.solid_hint() {
                            ui.label(RichText::new(hint).color(MUTED));
                        }
                    });
            });
    }
}

fn center(bounds: Option<[[f32; 3]; 2]>) -> Option<[f32; 3]> {
    let [lo, hi] = bounds?;
    Some(std::array::from_fn(|axis| (lo[axis] + hi[axis]) * 0.5))
}
