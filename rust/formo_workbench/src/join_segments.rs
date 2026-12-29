use std::sync::mpsc;

use eframe::egui::{self, Align, Color32, Context, RichText, Ui, Vec2};
use serde::Deserialize;
use serde_json::json;

use super::{Tool, Workbench};
use crate::{api, chrome};

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Reason {
    Join,
    Kink,
    Branch,
    Flags,
    Curve,
}

impl Reason {
    pub(crate) fn color(self) -> Color32 {
        match self {
            Self::Join => Color32::from_rgb(88, 141, 105),
            Self::Kink => Color32::from_rgb(193, 79, 72),
            Self::Branch => Color32::from_rgb(221, 128, 39),
            Self::Flags => Color32::from_rgb(136, 94, 161),
            Self::Curve => Color32::from_rgb(62, 116, 170),
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct Mark {
    pub(crate) position: [f32; 3],
    pub(crate) reason: Reason,
}

#[derive(Deserialize)]
struct Preview {
    revision: String,
    points: Vec<Mark>,
}

type Reply = (u64, Result<Preview, String>);

pub(super) struct JoinSegments {
    pub(super) open: bool,
    pending: bool,
    epoch: u64,
    ids: Vec<String>,
    preview: Option<Preview>,
    replies: (mpsc::Sender<Reply>, mpsc::Receiver<Reply>),
}

impl Default for JoinSegments {
    fn default() -> Self {
        Self {
            open: false,
            pending: false,
            epoch: 0,
            ids: Vec::new(),
            preview: None,
            replies: mpsc::channel(),
        }
    }
}

impl JoinSegments {
    pub(super) fn close(&mut self) -> bool {
        let open = std::mem::take(&mut self.open);
        self.epoch += 1;
        self.pending = false;
        self.ids.clear();
        self.preview = None;
        open
    }

    pub(super) fn marks(&self) -> &[Mark] {
        self.preview.as_ref().map_or(&[], |preview| &preview.points)
    }

    fn count(&self, reason: Reason) -> usize {
        self.marks()
            .iter()
            .filter(|point| point.reason == reason)
            .count()
    }
}

impl Workbench {
    fn join_ids(&self) -> impl Iterator<Item = &String> {
        self.selected
            .iter()
            .filter(|id| self.editable_edges.contains(id))
    }

    pub(super) fn can_join_segments(&self) -> bool {
        if self.join_ids().next().is_none() {
            self.editable_edges.len() >= 2
        } else {
            self.join_ids().nth(1).is_some()
        }
    }

    pub(super) fn open_join_segments(&mut self, ctx: &Context) {
        let Some(url) = self.session_url("join-preview") else {
            return;
        };
        let ids: Vec<_> = self.join_ids().cloned().collect();
        self.set_tool(Tool::Select);
        self.camera_open = false;
        self.inspector_open = Some(true);
        self.join_segments.open = true;
        self.join_segments.pending = true;
        self.join_segments.ids = ids;
        let tx = self.join_segments.replies.0.clone();
        let epoch = self.join_segments.epoch;
        let ctx = ctx.clone();
        api::fetch(
            api::json_request(url, json!({"ids":self.join_segments.ids})),
            move |reply| {
                let reply = reply.and_then(|bytes| {
                    serde_json::from_slice(&bytes).map_err(|error| error.to_string())
                });
                let _ = tx.send((epoch, reply));
                ctx.request_repaint();
            },
        );
    }

    pub(super) fn poll_join_segments(&mut self) {
        while let Ok((epoch, reply)) = self.join_segments.replies.1.try_recv() {
            if epoch != self.join_segments.epoch || !self.join_segments.open {
                continue;
            }
            self.join_segments.pending = false;
            match reply {
                Ok(preview) if self.modeling.revision() == Some(&preview.revision) => {
                    self.join_segments.preview = Some(preview);
                }
                Ok(_) => {
                    self.error = Some(
                        self.t(
                            "The model changed. Preview the join again.",
                            "模型已变更，请重新预演合并。",
                        )
                        .into(),
                    );
                }
                Err(error) => self.error = Some(error),
            }
        }
    }

    pub(super) fn apply_join_segments(&mut self, ctx: &Context) {
        if self.join_segments.count(Reason::Join) == 0 || self.busy {
            return;
        }
        if let Some(preview) = self.join_segments.preview.take() {
            let ids = std::mem::take(&mut self.join_segments.ids);
            self.join_segments.close();
            self.edit(
                ctx,
                json!({"op":"join_segments", "revision":preview.revision, "ids":ids}),
            );
        }
    }

    pub(super) fn join_segments_panel(&mut self, ui: &mut Ui) {
        let removed = self.join_segments.count(Reason::Join);
        let kept = self.join_segments.marks().len() - removed;
        let mut accept = false;
        let mut cancel = false;
        egui::TopBottomPanel::bottom("join_segments_footer")
            .frame(
                egui::Frame::new()
                    .fill(chrome::colors(ui).panel)
                    .inner_margin(super::inspector::panel_margin(ui, 16)),
            )
            .show_inside(ui, |ui| {
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    accept = ui
                        .add_enabled(
                            removed > 0 && !self.busy,
                            chrome::dialog_primary(self.t("Join", "合并"))
                                .min_size(Vec2::new(70.0, 36.0)),
                        )
                        .clicked();
                    cancel = ui
                        .add(
                            chrome::dialog_secondary(self.t("Cancel", "取消"))
                                .min_size(Vec2::new(82.0, 36.0)),
                        )
                        .clicked();
                });
            });
        egui::ScrollArea::vertical()
            .id_salt("join_segments_body")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(super::inspector::panel_margin(ui, 20))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 7.0;
                        let muted = chrome::colors(ui).muted;
                        ui.label(
                            RichText::new(self.t("Join segments", "合并线段"))
                                .font(chrome::medium(19.0)),
                        );
                        let scope = if self.join_segments.ids.is_empty() {
                            self.t("Active edit context", "当前编辑上下文")
                        } else {
                            self.t("Selection preview", "选区预演")
                        };
                        ui.colored_label(muted, scope);
                        if self.join_segments.pending {
                            ui.colored_label(
                                muted,
                                self.t("Checking collinear segments…", "正在检查共线线段…"),
                            );
                            return;
                        }
                        if let Some(error) = &self.error {
                            ui.colored_label(ui.visuals().error_fg_color, error);
                            if self.join_segments.preview.is_none() {
                                return;
                            }
                        }
                        ui.label(
                            RichText::new(self.t("Preview", "预演")).font(chrome::medium(16.0)),
                        );
                        for (title, total) in [
                            (self.t("Points to remove", "移除点数"), removed),
                            (self.t("Points to keep", "保留点数"), kept),
                        ] {
                            count_row(ui, None, title, total);
                        }
                        ui.separator();
                        ui.label(
                            RichText::new(self.t("Reasons to keep", "保留原因"))
                                .font(chrome::medium(16.0)),
                        );
                        for (reason, en, zh) in [
                            (Reason::Kink, "Corner", "转角"),
                            (Reason::Branch, "Branch", "分支"),
                            (
                                Reason::Flags,
                                "Soft, hidden or layer differs",
                                "软化、隐藏或图层不同",
                            ),
                            (Reason::Curve, "Part of a curve", "属于曲线"),
                        ] {
                            count_row(
                                ui,
                                Some(reason.color()),
                                self.t(en, zh),
                                self.join_segments.count(reason),
                            );
                        }
                        let hint = if removed != 0 {
                            self.t(
                                "Enter joins the previewed segments. Esc cancels.",
                                "按 Enter 合并预演线段，按 Esc 取消。",
                            )
                        } else {
                            self.t("No collinear segments to join.", "没有可合并的共线线段。")
                        };
                        if self.error.is_none() {
                            ui.colored_label(muted, hint);
                        }
                    });
            });
        if cancel {
            self.join_segments.close();
        }
        if accept {
            self.apply_join_segments(ui.ctx());
        }
    }
}

fn count_row(ui: &mut Ui, dot: Option<Color32>, title: &str, total: usize) {
    ui.horizontal(|ui| {
        if let Some(color) = dot {
            ui.colored_label(color, "●");
        }
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(total.to_string()).font(chrome::medium(16.0)));
            ui.with_layout(egui::Layout::left_to_right(Align::Center), |ui| {
                ui.add(egui::Label::new(title).wrap());
            });
        });
    });
}
