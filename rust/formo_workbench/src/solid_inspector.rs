use std::sync::mpsc::{self, Receiver, Sender};

use eframe::egui::{self, Align2, Context, FontId, RichText, Sense, Ui, Vec2};
use serde::Deserialize;
use serde_json::json;

use super::{Panel, Workbench};
use crate::{
    api,
    chrome::{self, INK, MUTED},
};

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Open,
    Stray,
    Over,
    Internal,
    Reversed,
}

impl Kind {
    const ALL: [Self; 5] = [
        Self::Open,
        Self::Stray,
        Self::Over,
        Self::Internal,
        Self::Reversed,
    ];

    fn label(self) -> (&'static str, &'static str) {
        match self {
            Self::Open => ("Open border", "开放边"),
            Self::Stray => ("Stray edge", "游离边"),
            Self::Over => ("Overconnected edge", "多重连接边"),
            Self::Internal => ("Internal face", "内部面"),
            Self::Reversed => ("Reversed face", "反向面"),
        }
    }

    fn detail(self) -> (&'static str, &'static str) {
        match self {
            Self::Open => (
                "These edges surround an opening in the mesh.",
                "这些边围成网格中的开口。",
            ),
            Self::Stray => (
                "This edge has no adjacent face and can be removed.",
                "该边没有相邻面，可单独移除。",
            ),
            Self::Over => (
                "More than two faces share these edges.",
                "超过两个面共用这些边。",
            ),
            Self::Internal => (
                "This face is a duplicate or an internal partition.",
                "该面是重复面或内部隔面。",
            ),
            Self::Reversed => (
                "This face points into the solid.",
                "该面的法线指向实体内部。",
            ),
        }
    }
}

#[derive(Deserialize)]
struct Row {
    id: String,
    name: String,
    count: usize,
    sound: bool,
    empty: bool,
    repairable: bool,
}

#[derive(Deserialize)]
struct Issue {
    kind: Kind,
    repairable: bool,
    blocked: Option<String>,
}

#[derive(Clone, Deserialize)]
struct Geometry {
    bounds: Option<[[f32; 3]; 2]>,
    segments: Vec<[[f32; 3]; 2]>,
    selection: Vec<String>,
}

#[derive(Deserialize)]
struct Report {
    rows: Vec<Row>,
    row: String,
    index: usize,
    issues: Vec<Issue>,
    geometry: Geometry,
}

type Reply = (u64, Result<Report, String>);

pub(super) struct SolidInspector {
    report: Option<Report>,
    selection: (Option<String>, usize),
    revision: Option<String>,
    waiting: bool,
    focus: bool,
    sequence: u64,
    error: Option<String>,
    reply: (Sender<Reply>, Receiver<Reply>),
}

impl Default for SolidInspector {
    fn default() -> Self {
        Self {
            report: None,
            selection: (None, 0),
            revision: None,
            waiting: false,
            focus: true,
            sequence: 0,
            error: None,
            reply: mpsc::channel(),
        }
    }
}

impl SolidInspector {
    fn choose(&mut self, row: Option<String>, index: usize, focus: bool) {
        self.selection = (row, index);
        self.revision = None;
        self.sequence += 1;
        self.focus = focus;
        self.error = None;
    }
}

impl Workbench {
    pub(super) fn open_solid_inspector(&mut self) {
        self.solid_inspector.choose(None, 0, true);
    }

    pub(super) fn poll_solid_inspector(&mut self, ctx: &Context) {
        let active = self.panel == Panel::SolidInspector && self.inspector_visible(ctx);
        let mut focused = None;
        while let Ok((seq, answer)) = self.solid_inspector.reply.1.try_recv() {
            if seq != self.solid_inspector.sequence {
                continue;
            }
            self.solid_inspector.waiting = false;
            match answer {
                Ok(report) => {
                    self.solid_inspector.selection = (Some(report.row.clone()), report.index);
                    if active && std::mem::take(&mut self.solid_inspector.focus) {
                        focused = Some(report.geometry.clone());
                    }
                    self.solid_inspector.report = Some(report);
                }
                Err(error) => self.solid_inspector.error = Some(error),
            }
        }
        if let Some(geometry) = focused {
            let picked: Vec<_> = geometry
                .selection
                .into_iter()
                .filter(|id| {
                    self.objects
                        .iter()
                        .any(|object| object.id == *id && object.editable)
                        || self.editable_edges.contains(id)
                })
                .collect();
            if !picked.is_empty() {
                self.select(picked, egui::Modifiers::NONE);
            }
            if let Some(bounds) = geometry.bounds {
                self.viewport.fit_diagnostic(bounds);
            }
        }
        let revision = self.modeling.revision();
        if !active
            || self.busy
            || revision.is_none()
            || self.solid_inspector.revision.as_deref() == revision
        {
            return;
        }
        let (row, index) = &self.solid_inspector.selection;
        let mut route = format!("solid-inspector?index={index}");
        if let Some(row) = row {
            route.push_str("&row=");
            route.push_str(&urlencoding::encode(row));
        } else if let Some(id) = self.selected.last() {
            route.push_str("&preferred=");
            route.push_str(&urlencoding::encode(id));
        }
        let Some(url) = self.session_url(&route) else {
            return;
        };
        self.solid_inspector.waiting = true;
        self.solid_inspector.revision = revision.map(str::to_owned);
        self.solid_inspector.sequence += 1;
        let sequence = self.solid_inspector.sequence;
        let tx = self.solid_inspector.reply.0.clone();
        let ctx = ctx.clone();
        api::fetch(api::Request::get(url), move |result| {
            let result = result.and_then(|bytes| {
                serde_json::from_slice(&bytes).map_err(|error| error.to_string())
            });
            let _ = tx.send((sequence, result));
            ctx.request_repaint();
        });
    }

    pub(super) fn solid_inspector_panel(&mut self, ui: &mut Ui) {
        self.panel_heading(ui, self.t("Solid Inspector", "实体诊断"));
        if let Some(error) = &self.solid_inspector.error {
            ui.label(RichText::new(error).color(chrome::MARKER));
        }
        if self.solid_inspector.waiting {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(self.t("Inspecting…", "正在检查…"));
            });
        }
        let mut pick = None;
        if let Some(report) = self.solid_inspector.report.as_ref() {
            let enabled = !self.busy && !self.solid_inspector.waiting;
            ui.label(RichText::new(self.t("Objects inspected", "检查对象")).strong());
            for row in &report.rows {
                let name = if row.id == "active" {
                    if row.name.is_empty() {
                        self.t("Loose geometry", "散置几何").into()
                    } else {
                        format!("{} {}", self.t("Open group", "打开的组"), row.name)
                    }
                } else {
                    row.name.clone()
                };
                let summary = if row.empty {
                    self.t("Empty", "空").into()
                } else if row.sound {
                    self.t("Watertight", "封闭实体").into()
                } else if self.chinese {
                    format!("{} 处问题", row.count)
                } else {
                    format!("{} problems", row.count)
                };
                if ui
                    .add_enabled_ui(enabled, |ui| {
                        report_row(ui, &name, &summary, row.id == report.row)
                    })
                    .inner
                    .clicked()
                {
                    pick = Some((Some(row.id.clone()), 0));
                }
            }
            ui.add_space(9.0);
            ui.separator();
            if let Some(issue) = report.issues.get(report.index) {
                ui.label(RichText::new(self.t("Problems", "问题")).strong());
                for kind in Kind::ALL {
                    let matches = report
                        .issues
                        .iter()
                        .enumerate()
                        .filter(|(_, item)| item.kind == kind);
                    let count = matches.clone().count();
                    let (en, zh) = kind.label();
                    if ui
                        .add_enabled_ui(enabled && count > 0, |ui| {
                            report_row(ui, self.t(en, zh), &count.to_string(), kind == issue.kind)
                        })
                        .inner
                        .clicked()
                        && let Some((index, _)) = matches.into_iter().next()
                    {
                        pick = Some((Some(report.row.clone()), index));
                    }
                }
                ui.add_space(9.0);
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(RichText::new(self.t("Current problem", "当前问题")).strong());
                    ui.label(format!("{} / {}", report.index + 1, report.issues.len()));
                });
                let (en, zh) = issue.kind.detail();
                ui.label(self.t(en, zh));
                if let Some(reason) = issue.blocked.as_deref() {
                    let message = match reason {
                        "protected" => self.t(
                            "Show and unlock this object before repairing it.",
                            "显示并解锁此对象后可修复。",
                        ),
                        "branched" => self.t(
                            "Draw the faces manually to close this branching hole.",
                            "此开口有分叉，请手动画面封闭。",
                        ),
                        "non_planar" => self.t(
                            "Draw the faces manually to close this non-planar hole.",
                            "此开口不共面，请手动画面封闭。",
                        ),
                        _ => self.t(
                            "Separate the solids or remove a face manually.",
                            "请拆开实体或手动移除一个面。",
                        ),
                    };
                    ui.label(RichText::new(message).color(MUTED));
                }
                ui.horizontal_wrapped(|ui| {
                    let count = report.issues.len();
                    if ui
                        .add_enabled(
                            enabled && count > 1,
                            egui::Button::new(self.t("‹ Previous", "‹ 上一处")),
                        )
                        .clicked()
                    {
                        pick = Some((Some(report.row.clone()), (report.index + count - 1) % count));
                    }
                    if ui
                        .add_enabled(
                            enabled && count > 1,
                            egui::Button::new(self.t("Next ›", "下一处 ›")),
                        )
                        .clicked()
                    {
                        pick = Some((Some(report.row.clone()), (report.index + 1) % count));
                    }
                    if ui
                        .add_enabled(enabled, egui::Button::new(self.t("Locate", "定位")))
                        .clicked()
                    {
                        pick = Some((Some(report.row.clone()), report.index));
                    }
                });
            } else {
                ui.label(self.t("No problems in this object.", "此对象没有问题。"));
            }
        } else if !self.solid_inspector.waiting && self.session.is_none() {
            ui.label(self.t("Open a document to inspect solids.", "打开文档后检查实体。"));
        }
        if ui
            .add_enabled(
                !self.busy && self.session.is_some(),
                egui::Button::new(self.t("Reinspect", "重新检查")),
            )
            .clicked()
        {
            let current = self.solid_inspector.selection.clone();
            pick = Some(current);
        }
        if let Some((row, index)) = pick {
            self.solid_inspector.choose(row, index, true);
            ui.ctx().request_repaint();
        }
    }

    pub(super) fn solid_inspector_footer(&mut self, ui: &mut Ui) {
        let Some(report) = &self.solid_inspector.report else {
            return;
        };
        let enabled = !self.busy
            && !self.solid_inspector.waiting
            && self.solid_inspector.revision.as_deref() == self.modeling.revision();
        let any = report.rows.iter().any(|row| row.repairable);
        let current = report
            .issues
            .get(report.index)
            .is_some_and(|issue| issue.repairable);
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    enabled && any,
                    chrome::dialog_secondary(self.t("Repair All", "修复全部")),
                )
                .clicked()
            {
                action = Some(json!({"op":"solid_inspector_repair", "all":true}));
            }
            if ui
                .add_enabled(
                    enabled && current,
                    chrome::dialog_primary(self.t("Repair Current", "修复当前项")),
                )
                .clicked()
            {
                action = Some(
                    json!({"op":"solid_inspector_repair", "row":report.row, "index":report.index}),
                );
            }
        });
        if let Some(command) = action {
            self.solid_inspector.focus = true;
            self.edit(ui.ctx(), command);
        }
    }

    pub(super) fn draw_solid_inspector(&self, ui: &Ui, active: bool) {
        if !active
            || self.panel != Panel::SolidInspector
            || !self.inspector_visible(ui.ctx())
            || self.solid_inspector.waiting
            || self.solid_inspector.error.is_some()
        {
            return;
        }
        if let Some(report) = &self.solid_inspector.report
            && let Some(issue) = report.issues.get(report.index)
            && self.solid_inspector.revision.as_deref() == self.modeling.revision()
        {
            let (en, zh) = issue.kind.label();
            self.viewport
                .draw_diagnostic(ui.painter(), &report.geometry.segments, self.t(en, zh));
        }
    }
}

fn report_row(ui: &mut Ui, label: &str, summary: &str, selected: bool) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
    chrome::paint_control(ui, &response, rect, selected);
    let painter = ui.painter();
    let font = FontId::proportional(14.0);
    let summary_width = painter
        .layout_no_wrap(summary.to_owned(), font.clone(), MUTED)
        .size()
        .x;
    let right = rect.right_center() - Vec2::new(9.0, 0.0);
    painter.text(right, Align2::RIGHT_CENTER, summary, font.clone(), MUTED);
    let left = rect.left_center() + Vec2::new(10.0, 0.0);
    let mut name = egui::text::LayoutJob::simple(
        label.to_owned(),
        font,
        INK,
        (right.x - left.x - summary_width - 8.0).max(1.0),
    );
    name.wrap.max_rows = 1;
    let galley = painter.layout_job(name);
    painter.galley(left - Vec2::new(0.0, galley.size().y * 0.5), galley, INK);
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            label,
        )
    });
    response
}
