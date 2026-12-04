use std::sync::mpsc::{self, Receiver, Sender};

use eframe::egui::{
    self, Align, Align2, Color32, Context, FontId, Key, Layout, Pos2, Rect, RichText, Sense,
    Stroke, Ui, Vec2,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Action, Workbench};
use crate::{
    api,
    chrome::{self, INK, LINE, MARKER, MUTED, PANEL, PAPER},
};

#[derive(Clone, Deserialize)]
pub(crate) struct SheetSummary {
    id: String,
    name: String,
    paper: String,
    landscape: bool,
    margin: f32,
    size: [f32; 2],
    border: bool,
    items: Vec<SheetItem>,
    paper_options: Vec<String>,
    scales: Vec<(f32, String)>,
}

#[derive(Clone, Deserialize)]
struct SheetItem {
    id: String,
    kind: String,
    label: String,
    bounds: [f32; 4],
    origin: [f32; 2],
    hidden: bool,
    locked: bool,
    #[serde(default)]
    text: String,
    source: Option<String>,
    #[serde(default)]
    source_label: String,
    #[serde(default)]
    scale: f32,
    #[serde(default)]
    scale_label: String,
    #[serde(default)]
    layer_colours: bool,
    #[serde(default)]
    annotations: bool,
    #[serde(default)]
    rotation: f32,
    #[serde(default)]
    perspective: bool,
    problem: Option<String>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Tool {
    #[default]
    Select,
    View,
    Dimension,
    Text,
    Pan,
    Zoom,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Page {
    Sheet,
    #[default]
    View,
    Objects,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    Pdf,
    Svg,
    Dxf,
}

impl Format {
    fn extension(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Svg => "svg",
            Self::Dxf => "dxf",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Pdf => "PDF",
            Self::Svg => "SVG",
            Self::Dxf => "DXF",
        }
    }
}

enum Dialog {
    Text {
        point: [f32; 2],
        text: String,
    },
    EditText {
        item: String,
        automatic: bool,
        text: String,
    },
    Scale {
        item: String,
        text: String,
    },
    Name {
        text: String,
    },
}

#[derive(Clone)]
struct Drag {
    item: SheetItem,
    start: Pos2,
    corner: Option<[bool; 2]>,
}

type PreviewKey = (u64, String, bool);

enum Reply {
    Preview(PreviewKey, Result<egui::ColorImage, String>),
    Exported(Result<Option<String>, String>),
    #[cfg(windows)]
    Raster(Result<SheetCapabilities, String>),
}

#[cfg(windows)]
#[derive(Deserialize)]
struct SheetCapabilities {
    raster: bool,
}

pub(super) struct Sheets {
    active: bool,
    sheets: Vec<SheetSummary>,
    sheet: Option<String>,
    selected: Option<String>,
    page: Page,
    tool: Tool,
    source: Option<String>,
    first_point: Option<(String, [f32; 2])>,
    drag: Option<Drag>,
    dialog: Option<Dialog>,
    zoom: f32,
    pan: Vec2,
    paper_scale: f32,
    revision: u64,
    preview: Option<(PreviewKey, egui::TextureHandle)>,
    requested: Option<PreviewKey>,
    preview_error: Option<String>,
    exporting: bool,
    notice: Option<String>,
    raster: bool,
    #[cfg(windows)]
    raster_checked: bool,
    new_item: bool,
    new_sheet: bool,
    replies: (Sender<Reply>, Receiver<Reply>),
}

impl Default for Sheets {
    fn default() -> Self {
        Self {
            active: false,
            sheets: Vec::new(),
            sheet: None,
            selected: None,
            page: Page::default(),
            tool: Tool::default(),
            source: None,
            first_point: None,
            drag: None,
            dialog: None,
            zoom: 1.0,
            pan: Vec2::ZERO,
            paper_scale: 0.0,
            revision: 0,
            preview: None,
            requested: None,
            preview_error: None,
            exporting: false,
            notice: None,
            raster: false,
            #[cfg(windows)]
            raster_checked: false,
            new_item: false,
            new_sheet: false,
            replies: mpsc::channel(),
        }
    }
}

impl Sheets {
    pub(super) fn invalidate_preview(&mut self) {
        self.revision += 1;
        self.requested = None;
        self.preview_error = None;
    }

    fn current(&self) -> Option<&SheetSummary> {
        self.sheets
            .iter()
            .find(|sheet| self.sheet.as_deref() == Some(&sheet.id))
    }

    fn selected(&self) -> Option<&SheetItem> {
        self.current()?
            .items
            .iter()
            .find(|item| self.selected.as_deref() == Some(&item.id))
    }

    fn fit(&mut self) {
        self.zoom = 1.0;
        self.pan = Vec2::ZERO;
    }

    fn tool(&mut self, tool: Tool) {
        self.tool = tool;
        self.first_point = None;
        self.drag = None;
        self.notice = None;
    }

    fn select_sheet(&mut self, id: String) {
        self.active = true;
        if self.sheet.as_deref() != Some(&id) {
            self.sheet = Some(id);
            self.selected = None;
            self.tool(Tool::Select);
            self.fit();
            self.preview = None;
            self.requested = None;
            self.preview_error = None;
        }
    }
}

impl Workbench {
    pub(super) fn sheets_active(&self) -> bool {
        self.sheets.active
    }

    pub(super) fn sheets_modal(&self) -> bool {
        self.sheets.dialog.is_some()
    }

    pub(super) fn open_sheets(&mut self) {
        self.sheets.active = true;
        if self.sheets.current().is_none()
            && let Some(sheet) = self.sheets.sheets.first()
        {
            self.sheets.select_sheet(sheet.id.clone());
        }
    }

    pub(super) fn close_sheets(&mut self) {
        self.sheets.active = false;
        self.sheets.dialog = None;
        self.sheets.tool(Tool::Select);
    }

    pub(super) fn load_sheets(&mut self, sheets: Vec<SheetSummary>, replaced: bool) {
        let state = &mut self.sheets;
        state.invalidate_preview();
        if replaced {
            state.active = false;
            state.sheet = None;
            state.selected = None;
            state.source = None;
            state.preview = None;
            state.dialog = None;
            state.tool(Tool::Select);
            state.fit();
        }
        let new_sheet = std::mem::take(&mut state.new_sheet);
        let new_item = std::mem::take(&mut state.new_item);
        if let Some(previous) = state.current()
            && sheets
                .iter()
                .any(|sheet| sheet.id == previous.id && sheet.size != previous.size)
        {
            state.preview = None;
        }
        let next = if new_sheet && sheets.len() > state.sheets.len() {
            sheets.last().map(|sheet| sheet.id.clone())
        } else if state.active
            && !sheets
                .iter()
                .any(|sheet| Some(&sheet.id) == state.sheet.as_ref())
        {
            sheets.first().map(|sheet| sheet.id.clone())
        } else {
            state.sheet.clone()
        };
        state.sheets = sheets;
        if let Some(id) = next {
            if state.active {
                state.select_sheet(id);
            } else {
                state.sheet = Some(id);
            }
        } else {
            state.sheet = None;
        }
        if new_item {
            state.selected = state
                .current()
                .and_then(|sheet| sheet.items.last())
                .map(|i| i.id.clone());
            state.page = if state.selected().is_some_and(|item| item.kind == "frame") {
                Page::View
            } else {
                Page::Objects
            };
        } else if state.selected().is_none() {
            state.selected = None;
        }
    }

    fn sheet_endpoint(&self, operation: &str, sheet: &str) -> Option<String> {
        self.session_url(operation).map(|url| {
            let raster = if self.sheets.raster { "&raster=1" } else { "" };
            format!("{url}?sheet={sheet}&lang={}{raster}", self.t("en", "zh-CN"))
        })
    }

    #[cfg(windows)]
    fn probe_sheet_raster(&mut self, ctx: &Context) {
        if self.sheets.raster_checked {
            return;
        }
        let Some(url) = self.session_url("sheet-capabilities") else {
            return;
        };
        self.sheets.raster_checked = true;
        let sender = self.sheets.replies.0.clone();
        let ctx = ctx.clone();
        api::fetch(api::Request::get(url), move |result| {
            if sender
                .send(Reply::Raster(result.and_then(super::delivery::decode)))
                .is_ok()
            {
                ctx.request_repaint();
            }
        });
    }

    fn request_sheet_preview(&mut self, ctx: &Context, id: &str) {
        let Some(url) = self.sheet_endpoint("sheet-preview", id) else {
            return;
        };
        let state = &mut self.sheets;
        let key = (state.revision, id.to_owned(), self.chinese);
        if state.requested.as_ref() == Some(&key) || self.busy {
            return;
        }
        state.requested = Some(key.clone());
        let sender = state.replies.0.clone();
        let ctx = ctx.clone();
        api::fetch(api::Request::get(url), move |result| {
            let decoded = result.and_then(|bytes| {
                let (size, rgba) = crate::viewport::decode_surface_png(&bytes)?;
                Ok(egui::ColorImage::from_rgba_unmultiplied(
                    size.map(|v| v as usize),
                    &rgba,
                ))
            });
            if sender.send(Reply::Preview(key, decoded)).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    fn export_sheet(&mut self, ctx: &Context, format: Format) {
        let Some(sheet) = self.sheets.current() else {
            return;
        };
        if self.sheets.exporting || !self.sheet_can_export(sheet, format) {
            return;
        }
        let Some(url) = self.sheet_endpoint("sheet-export", &sheet.id) else {
            return;
        };
        let mut query = format!("{url}&format={}", format.extension());
        if format == Format::Dxf
            && let Some(frame) = self.sheets.selected()
        {
            query.push_str(&format!("&frame={}", frame.id));
        }
        let file_stem: String = sheet
            .name
            .chars()
            .map(|ch| {
                if matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
                    || ch.is_control()
                {
                    '_'
                } else {
                    ch
                }
            })
            .collect();
        let name = format!("{file_stem}.{}", format.extension());
        self.sheets.exporting = true;
        self.sheets.notice = None;
        self.error = None;
        let sender = self.sheets.replies.0.clone();
        let ctx = ctx.clone();
        api::fetch(api::Request::get(query), move |result| match result {
            Ok(bytes) => api::save_artifact(
                name,
                None,
                format.label(),
                format.extension(),
                bytes,
                move |saved| {
                    let result = saved.map(|path| path.map(|path| path.display().to_string()));
                    if sender.send(Reply::Exported(result)).is_ok() {
                        ctx.request_repaint();
                    }
                },
            ),
            Err(error) => {
                if sender.send(Reply::Exported(Err(error))).is_ok() {
                    ctx.request_repaint();
                }
            }
        });
    }

    pub(super) fn poll_sheets(&mut self, ctx: &Context) {
        while let Ok(reply) = self.sheets.replies.1.try_recv() {
            match reply {
                Reply::Preview(key, result) if self.sheets.requested.as_ref() == Some(&key) => {
                    match result {
                        Ok(image) => {
                            self.sheets.preview_error = None;
                            self.sheets.preview = Some((
                                key,
                                ctx.load_texture(
                                    "sheet-paper",
                                    image,
                                    egui::TextureOptions::LINEAR,
                                ),
                            ));
                        }
                        Err(error) => self.sheets.preview_error = Some(error),
                    }
                }
                Reply::Preview(..) => (),
                #[cfg(windows)]
                Reply::Raster(result) => self.sheets.raster = result.is_ok_and(|caps| caps.raster),
                Reply::Exported(result) => {
                    self.sheets.exporting = false;
                    match result {
                        Ok(Some(path)) => {
                            self.sheets.notice =
                                Some(format!("{} {path}", self.t("Exported", "已导出")))
                        }
                        Ok(None) => (),
                        Err(error) => self.error = Some(error),
                    }
                }
            }
        }
    }

    pub(super) fn sheet_keyboard(&mut self, ctx: &Context) -> bool {
        if !self.sheets.active {
            return false;
        }
        if self.busy
            || self.confirm.is_some()
            || self.tools_open
            || self.sheets_modal()
            || self.dialog.is_some()
            || self.delivery.modal()
            || ctx
                .memory(|memory| memory.focused())
                .is_some_and(|id| egui::TextEdit::load_state(ctx, id).is_some())
        {
            return true;
        }
        enum KeyAction {
            Workbench(Action),
            Cancel,
        }
        let os = ctx.os();
        let action = ctx.input_mut(|input| {
            if input.consume_key(egui::Modifiers::NONE, Key::Escape) {
                return Some(KeyAction::Cancel);
            }
            self.shortcuts
                .consume(input, os, |action| {
                    matches!(
                        action,
                        Action::SaveAs
                            | Action::Save
                            | Action::Open
                            | Action::New
                            | Action::Redo
                            | Action::Undo
                            | Action::Delete
                            | Action::FitModel
                    )
                })
                .map(KeyAction::Workbench)
        });
        match action {
            Some(KeyAction::Workbench(Action::FitModel)) => self.sheets.fit(),
            Some(KeyAction::Workbench(action)) => self.run(ctx, action),
            Some(KeyAction::Cancel) => self.sheets.tool(Tool::Select),
            None => (),
        }
        true
    }

    fn sheet_edit(&mut self, ctx: &Context, op: &str, fields: Value) {
        if self.busy {
            return;
        }
        let Some(sheet) = self.sheets.current() else {
            return;
        };
        let mut command = fields;
        command["op"] = json!(op);
        command["sheet"] = json!(sheet.id);
        self.edit(ctx, command);
    }

    fn new_sheet(&mut self, ctx: &Context) {
        if !self.busy && self.session.is_some() {
            self.sheets.new_sheet = true;
            self.edit(ctx, json!({"op":"sheet_add"}));
        }
    }

    pub(super) fn sheet_item_deletable(&self) -> bool {
        !self.busy && self.sheets.selected().is_some_and(|item| !item.locked)
    }

    pub(super) fn remove_sheet_item(&mut self, ctx: &Context) {
        if let Some(item) = self.sheets.selected().filter(|item| !item.locked) {
            self.sheet_edit(ctx, "sheet_remove_item", json!({"item":item.id}));
        }
    }

    pub(super) fn sheet_workspace(&mut self, ctx: &Context) -> bool {
        if !self.sheets.active {
            return false;
        }
        let sheet = self.sheets.current().cloned();
        if let Some(sheet) = &sheet {
            #[cfg(windows)]
            if sheet
                .items
                .iter()
                .any(|item| !item.hidden && item.problem.as_deref() == Some("raster"))
            {
                self.probe_sheet_raster(ctx);
            }
            if self.sheet_can_export(sheet, Format::Pdf) {
                self.request_sheet_preview(ctx, &sheet.id);
            }
        }
        self.sheet_bottom(ctx);
        self.sheet_tools(ctx, sheet.is_some());
        self.sheet_rail(ctx, sheet.is_some());
        if self.inspector_visible(ctx) {
            self.sheet_sidebar(ctx, sheet.as_ref());
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::from_rgb(226, 224, 221)))
            .show(ctx, |ui| {
                if let Some(sheet) = &sheet {
                    self.sheet_canvas(ui, sheet);
                } else {
                    ui.centered_and_justified(|ui| {
                        if ui
                            .add_enabled(
                                !self.busy,
                                egui::Button::new(self.t("New Sheet", "新建图纸")),
                            )
                            .clicked()
                        {
                            self.new_sheet(ui.ctx());
                        }
                    });
                }
            });
        self.sheet_dialog(ctx);
        true
    }

    pub(super) fn sheet_tabs(&mut self, ui: &mut Ui) {
        if sheet_tab(ui, self.t("Model", "模型"), !self.sheets.active, 69.0).clicked() {
            self.close_sheets();
        }
        let tabs: Vec<_> = self
            .sheets
            .sheets
            .iter()
            .map(|sheet| (sheet.id.clone(), sheet.name.clone()))
            .collect();
        for (id, name) in tabs {
            let active = self.sheets.active && self.sheets.sheet.as_deref() == Some(&id);
            if sheet_tab(ui, &name, active, 64.0).clicked() {
                self.sheets.select_sheet(id);
            }
        }
        if self
            .icon_button(
                ui,
                "plus",
                self.t("New Sheet", "新建图纸"),
                !self.busy && self.session.is_some(),
            )
            .clicked()
        {
            self.open_sheets();
            self.new_sheet(ui.ctx());
        }
    }

    fn sheet_bottom(&mut self, ctx: &Context) {
        egui::TopBottomPanel::bottom("sheet-workbench-bottom")
            .exact_height(chrome::STATUS_HEIGHT)
            .frame(chrome::strip().inner_margin(egui::Margin::symmetric(10, 0)))
            .show(ctx, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let percent = self.sheets.paper_scale / (96.0 / 25.4) * 100.0;
                    let zoom = if percent > 0.0 {
                        format!("{percent:.0}%")
                    } else {
                        "—".into()
                    };
                    chrome::combo_box("sheet-workbench-zoom")
                        .selected_text(zoom)
                        .width(72.0)
                        .show_ui(ui, |ui| {
                            if ui.button(self.t("Fit Page", "适合页面")).clicked() {
                                self.sheets.fit();
                                ui.close();
                            }
                            let base = percent / self.sheets.zoom;
                            for percent in [25, 50, 75, 100, 150, 200] {
                                if ui.button(format!("{percent}%")).clicked() && base > 0.0 {
                                    self.sheets.zoom = (percent as f32 / base).clamp(0.2, 8.0);
                                    ui.close();
                                }
                            }
                        });
                    if let Some(message) = self.error.as_ref().or(self.sheets.notice.as_ref()) {
                        ui.add(egui::Label::new(RichText::new(message).color(MUTED)).truncate());
                    }
                    let area = ui.available_rect_before_wrap();
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(area)
                            .layout(Layout::left_to_right(Align::Center)),
                        |ui| {
                            egui::ScrollArea::horizontal()
                                .scroll_bar_visibility(
                                    egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                                )
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| self.sheet_tabs(ui));
                                });
                        },
                    );
                });
            });
    }

    fn sheet_tools(&mut self, ctx: &Context, has_sheet: bool) {
        egui::TopBottomPanel::top("sheet-workbench-top")
            .exact_height(chrome::COMMAND_HEIGHT)
            .frame(chrome::strip().inner_margin(egui::Margin::symmetric(12, 0)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.add_space(chrome::rail_width(self.chinese));
                    if self
                        .icon_button(ui, "new_file", self.t("New Sheet", "新建图纸"), !self.busy)
                        .clicked()
                    {
                        self.new_sheet(ctx);
                    }
                    for (action, icon) in [(Action::Undo, "undo"), (Action::Redo, "redo")] {
                        if self
                            .icon_button(ui, icon, action.label(self), self.enabled(action, ctx))
                            .clicked()
                        {
                            self.run(ctx, action);
                        }
                    }
                    if self
                        .icon_button(
                            ui,
                            "sheet_layout",
                            self.t("Sheet Properties", "图纸属性"),
                            has_sheet,
                        )
                        .clicked()
                    {
                        self.sheets.page = Page::Sheet;
                        self.inspector_open = Some(true);
                    }
                    if self
                        .icon_button(
                            ui,
                            "zoom_extents",
                            self.t("Fit Page", "适合页面"),
                            has_sheet,
                        )
                        .clicked()
                    {
                        self.sheets.fit();
                    }
                });
            });
    }

    fn sheet_rail(&mut self, ctx: &Context, has_sheet: bool) {
        egui::SidePanel::left("sheet-workbench-rail")
            .exact_width(chrome::rail_width(self.chinese))
            .resizable(false)
            .frame(
                chrome::strip()
                    .fill(PANEL)
                    .inner_margin(egui::Margin::symmetric(chrome::RAIL_INSET, 10)),
            )
            .show(ctx, |ui| {
                let tools = [
                    (Tool::Select, "select", self.t("Select", "选择")),
                    (Tool::View, "sheet_views", self.t("Insert View", "插入视图")),
                    (Tool::Dimension, "dimension", self.t("Dimension", "标注")),
                    (Tool::Text, "text", self.t("Text", "文字")),
                    (Tool::Pan, "pan", self.t("Pan", "平移")),
                    (Tool::Zoom, "zoom", self.t("Zoom", "缩放")),
                ];
                egui::ScrollArea::vertical()
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        for (tool, icon, label) in tools {
                            let selected = self.sheets.tool == tool;
                            let enabled =
                                has_sheet && (tool != Tool::View || !self.views.is_empty());
                            let button = ui.add_enabled(
                                enabled,
                                egui::Button::new("")
                                    .frame(false)
                                    .min_size(Vec2::new(ui.available_width(), 86.0)),
                            );
                            button.widget_info(|| {
                                egui::WidgetInfo::selected(
                                    egui::WidgetType::SelectableLabel,
                                    enabled,
                                    selected,
                                    label,
                                )
                            });
                            if selected {
                                chrome::accent(ui.painter(), button.rect);
                            } else if button.hovered() || button.has_focus() {
                                ui.painter().rect_filled(button.rect, 0, LINE);
                            }
                            if let Some(icon) = self.icons.image(icon, 39.0) {
                                icon.paint_at(
                                    ui,
                                    Rect::from_center_size(
                                        button.rect.center_top() + egui::vec2(0.0, 27.0),
                                        Vec2::splat(39.0),
                                    ),
                                );
                            }
                            ui.painter().text(
                                button.rect.center_bottom() - egui::vec2(0.0, 17.0),
                                Align2::CENTER_CENTER,
                                label,
                                FontId::new(15.0, chrome::heading_family()),
                                if enabled { INK } else { MUTED },
                            );
                            if button.clicked() {
                                self.sheets.tool(tool);
                                if tool == Tool::View {
                                    self.sheets.page = Page::View;
                                    if self.sheets.source.is_none() {
                                        self.sheets.source =
                                            self.current_view.clone().or_else(|| {
                                                self.views.first().map(|view| view.id.clone())
                                            });
                                    }
                                }
                            }
                        }
                    });
            });
    }

    fn sheet_sidebar(&mut self, ctx: &Context, sheet: Option<&SheetSummary>) {
        egui::SidePanel::right("sheet-workbench-sidebar")
            .exact_width(chrome::inspector_width(ctx.content_rect().width()))
            .resizable(false)
            .frame(chrome::strip().fill(PANEL))
            .show(ctx, |ui| {
                let areas = [
                    (Page::Sheet, self.t("Sheet", "图纸")),
                    (Page::View, self.t("View", "视图")),
                    (Page::Objects, self.t("Objects", "对象")),
                ];
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for (page, label) in areas {
                        if sheet_tab(ui, label, self.sheets.page == page, 82.0).clicked() {
                            self.sheets.page = page;
                        }
                    }
                });
                ui.separator();
                let Some(sheet) = sheet else {
                    return;
                };
                egui::TopBottomPanel::bottom("sheet-export")
                    .exact_height(61.0)
                    .show_separator_line(false)
                    .frame(
                        egui::Frame::new()
                            .fill(PANEL)
                            .inner_margin(egui::Margin::symmetric(12, 4)),
                    )
                    .show_inside(ui, |ui| {
                        ui.horizontal_centered(|ui| {
                            let size = Vec2::new((ui.available_width() - 47.0).max(110.0), 42.0);
                            let pdf = ui.add_enabled(
                                !self.busy
                                    && !self.sheets.exporting
                                    && self.sheet_can_export(sheet, Format::Pdf),
                                egui::Button::new(
                                    RichText::new(self.t("Export PDF", "导出 PDF"))
                                        .color(Color32::WHITE),
                                )
                                .fill(INK)
                                .min_size(size),
                            );
                            if pdf.clicked() {
                                self.export_sheet(ctx, Format::Pdf);
                            }
                            let more = self.icon_button(
                                ui,
                                "panel_options",
                                self.t("Other Formats", "其他格式"),
                                !self.sheets.exporting,
                            );
                            chrome::menu(&more).show(|ui| {
                                for (format, label) in [
                                    (Format::Svg, self.t("Export Sheet SVG", "导出图纸 SVG")),
                                    (
                                        Format::Dxf,
                                        self.t("Export Selected View DXF", "导出选中视图 DXF"),
                                    ),
                                ] {
                                    if ui
                                        .add_enabled(
                                            self.sheet_can_export(sheet, format),
                                            egui::Button::new(label),
                                        )
                                        .clicked()
                                    {
                                        ui.close();
                                        self.export_sheet(ctx, format);
                                    }
                                }
                            });
                        });
                    });
                egui::ScrollArea::vertical().show(ui, |ui| {
                    egui::Frame::new()
                        .inner_margin(egui::Margin::same(15))
                        .show(ui, |ui| match self.sheets.page {
                            Page::Sheet => self.sheet_properties(ui, sheet),
                            Page::View => self.sheet_view_properties(ui),
                            Page::Objects => self.sheet_objects(ui, sheet),
                        });
                });
            });
    }

    fn sheet_can_export(&self, sheet: &SheetSummary, format: Format) -> bool {
        if format == Format::Dxf {
            return self.sheets.selected().is_some_and(|item| {
                item.kind == "frame"
                    && !item.hidden
                    && !item.perspective
                    && item.problem.as_deref() != Some("missing_scene")
            });
        }
        self.sheets.raster
            || !sheet
                .items
                .iter()
                .any(|item| !item.hidden && item.problem.as_deref() == Some("raster"))
    }

    fn sheet_properties(&mut self, ui: &mut Ui, sheet: &SheetSummary) {
        ui.heading(self.t("Sheet Properties", "图纸属性"));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(&sheet.name).strong());
            if ui
                .add_enabled(
                    !self.busy,
                    egui::Button::new(self.t("Rename…", "重命名…")).frame(false),
                )
                .clicked()
            {
                self.sheets.dialog = Some(Dialog::Name {
                    text: sheet.name.clone(),
                });
            }
        });
        let mut paper = sheet.paper.clone();
        let mut landscape = sheet.landscape;
        let mut margin = sheet.margin;
        let mut border = sheet.border;
        let mut margin_finished = false;
        ui.add_enabled_ui(!self.busy, |ui| {
            egui::Grid::new("sheet-paper-form")
                .spacing(Vec2::new(16.0, 9.0))
                .show(ui, |ui| {
                    ui.label(self.t("Paper", "纸张"));
                    chrome::combo_box("paper-size")
                        .selected_text(&paper)
                        .show_ui(ui, |ui| {
                            for choice in &sheet.paper_options {
                                chrome::combo_option(ui, &mut paper, choice.clone(), choice);
                            }
                        });
                    ui.end_row();
                    ui.label(self.t("Orientation", "方向"));
                    chrome::combo_box("paper-orientation")
                        .selected_text(if landscape {
                            self.t("Landscape", "横向")
                        } else {
                            self.t("Portrait", "纵向")
                        })
                        .show_ui(ui, |ui| {
                            chrome::combo_option(
                                ui,
                                &mut landscape,
                                true,
                                self.t("Landscape", "横向"),
                            );
                            chrome::combo_option(
                                ui,
                                &mut landscape,
                                false,
                                self.t("Portrait", "纵向"),
                            );
                        });
                    ui.end_row();
                    ui.label(self.t("Margin", "页边距"));
                    let response = ui.add(
                        egui::DragValue::new(&mut margin)
                            .range(0.0..=60.0)
                            .suffix(" mm")
                            .update_while_editing(false),
                    );
                    margin_finished = response.changed();
                    ui.end_row();
                });
            ui.checkbox(&mut border, self.t("Show Page Border", "显示图纸边框"));
        });
        if paper != sheet.paper
            || landscape != sheet.landscape
            || margin_finished
            || border != sheet.border
        {
            self.sheet_edit(
                ui.ctx(),
                "sheet_settings",
                json!({"paper":paper,"landscape":landscape,"margin":margin,"border":border}),
            );
        }
    }

    fn sheet_view_properties(&mut self, ui: &mut Ui) {
        ui.heading(self.t("View Properties", "视图属性"));
        ui.add_space(10.0);
        let selected = self
            .sheets
            .selected()
            .filter(|v| v.kind == "frame")
            .cloned();
        if self.sheets.tool == Tool::View {
            ui.label(self.t(
                "Choose a saved scene. Click the paper to place its view.",
                "选择已保存的场景，然后单击图纸放置视图。",
            ));
            let mut source = self.sheets.source.clone();
            self.sheet_scene_choice(ui, "place-view-source", &mut source, "");
            self.sheets.source = source;
            return;
        }
        let Some(item) = selected else {
            ui.label(
                RichText::new(self.t("Select a view on this sheet.", "选择图纸中的视图。"))
                    .color(MUTED),
            );
            return;
        };
        let mut changes = json!({"item":item.id});
        let mut source = item.source.clone();
        let mut scale = item.scale;
        let mut annotations = item.annotations;
        let mut colours = item.layer_colours;
        let mut rotation = item.rotation;
        let mut origin = item.origin;
        let mut vector = false;
        let mut custom = false;
        ui.add_enabled_ui(!self.busy && !item.locked, |ui| {
            egui::Grid::new("sheet-view-form")
                .spacing(Vec2::new(13.0, 10.0))
                .show(ui, |ui| {
                    ui.label(self.t("Source", "来源"));
                    self.sheet_scene_choice(
                        ui,
                        "edit-view-source",
                        &mut source,
                        &item.source_label,
                    );
                    ui.end_row();
                    ui.label(self.t("Scale", "比例"));
                    ui.add_enabled_ui(!item.perspective, |ui| {
                        chrome::combo_box("sheet-view-scale")
                            .selected_text(&item.scale_label)
                            .show_ui(ui, |ui| {
                                if let Some(sheet) = self.sheets.current() {
                                    for (n, label) in &sheet.scales {
                                        chrome::combo_option(ui, &mut scale, *n, label);
                                    }
                                }
                                if ui.button(self.t("Custom Scale…", "自定义比例…")).clicked()
                                {
                                    custom = true;
                                    ui.close();
                                }
                            });
                    });
                    ui.end_row();
                    ui.label(self.t("Lines", "线型"));
                    chrome::combo_box("sheet-view-lines")
                        .selected_text(if colours {
                            self.t("By Layer", "按图层")
                        } else {
                            self.t("Monochrome", "黑白")
                        })
                        .show_ui(ui, |ui| {
                            chrome::combo_option(
                                ui,
                                &mut colours,
                                false,
                                self.t("Monochrome", "黑白"),
                            );
                            chrome::combo_option(
                                ui,
                                &mut colours,
                                true,
                                self.t("By Layer", "按图层"),
                            );
                        });
                    ui.end_row();
                    ui.label(self.t("Rotation", "旋转"));
                    ui.add(
                        egui::DragValue::new(&mut rotation)
                            .range(-360.0..=360.0)
                            .suffix("°")
                            .update_while_editing(false),
                    );
                    ui.end_row();
                    ui.label(self.t("Position", "位置"));
                    ui.horizontal(|ui| {
                        let size = self
                            .sheets
                            .current()
                            .map_or([420.0, 297.0], |sheet| sheet.size);
                        for axis in 0..2 {
                            ui.add(
                                egui::DragValue::new(&mut origin[axis])
                                    .range(0.0..=size[axis])
                                    .prefix(if axis == 0 { "X " } else { "Y " })
                                    .suffix(" mm")
                                    .update_while_editing(false),
                            );
                        }
                    });
                    ui.end_row();
                });
            ui.checkbox(
                &mut annotations,
                self.t("Show Model Annotations", "显示模型标注"),
            );
            if item.problem.as_deref() == Some("raster") {
                vector = ui
                    .button(self.t("Convert to Parallel Vector", "转换为平行矢量"))
                    .clicked();
            }
        });
        if custom {
            self.sheets.dialog = Some(Dialog::Scale {
                item: item.id.clone(),
                text: item.scale_label.clone(),
            });
        }
        if source != item.source
            && let Some(source) = source
        {
            changes["view"] = json!(source);
        }
        if scale != item.scale {
            changes["scale"] = json!(scale);
        }
        if rotation != item.rotation {
            changes["rotation"] = json!(rotation);
        }
        if origin != item.origin {
            changes["point"] = json!(origin);
        }
        if annotations != item.annotations {
            changes["annotations"] = json!(annotations);
        }
        if colours != item.layer_colours {
            changes["layer_colours"] = json!(colours);
        }
        if vector {
            changes["vector"] = json!(true);
        }
        if changes.as_object().is_some_and(|obj| obj.len() > 1) {
            self.sheet_edit(ui.ctx(), "sheet_edit_item", changes);
        }
        if let Some(sheet) = self.sheets.current() {
            ui.separator();
            ui.label(format!(
                "{}   {} {}",
                self.t("Sheet", "图纸"),
                sheet.paper,
                if sheet.landscape {
                    self.t("Landscape", "横向")
                } else {
                    self.t("Portrait", "纵向")
                }
            ));
        }
    }

    fn sheet_scene_choice(
        &self,
        ui: &mut Ui,
        id: &str,
        source: &mut Option<String>,
        fallback: &str,
    ) {
        let current = self
            .views
            .iter()
            .find(|v| source.as_deref() == Some(&v.id))
            .map_or(
                if fallback.is_empty() {
                    self.t("Choose Scene", "选择场景")
                } else {
                    fallback
                },
                |v| v.name.as_str(),
            );
        chrome::combo_box(id)
            .selected_text(current)
            .truncate()
            .width(165.0)
            .show_ui(ui, |ui| {
                for view in &self.views {
                    chrome::combo_option(ui, source, Some(view.id.clone()), &view.name);
                }
            });
    }

    fn sheet_objects(&mut self, ui: &mut Ui, sheet: &SheetSummary) {
        ui.heading(self.t("Sheet Objects", "图纸对象"));
        ui.add_space(8.0);
        for item in &sheet.items {
            ui.push_id(&item.id, |ui| {
                ui.horizontal(|ui| {
                    let selected = self.sheets.selected.as_deref() == Some(&item.id);
                    let text = if !item.label.is_empty() {
                        &item.label
                    } else {
                        match item.kind.as_str() {
                            "title_block" => self.t("Title Block", "标题栏"),
                            "dimension" => self.t("Dimension", "标注"),
                            "text" => self.t("Text", "文字"),
                            _ => self.t("Sheet Object", "图纸对象"),
                        }
                    };
                    if sheet_tab(ui, text, selected, (ui.available_width() - 70.0).max(75.0))
                        .clicked()
                    {
                        self.sheets.selected = Some(item.id.clone());
                    }
                    let visible_icon = if item.hidden {
                        "tree-inherited_eye_off"
                    } else {
                        "tree-eye"
                    };
                    if self
                        .icon_button(
                            ui,
                            visible_icon,
                            self.t("Toggle Visibility", "切换可见性"),
                            !self.busy,
                        )
                        .clicked()
                    {
                        self.sheet_edit(
                            ui.ctx(),
                            "sheet_edit_item",
                            json!({"item":item.id,"hidden":!item.hidden}),
                        );
                    }
                    let lock_icon = if item.locked {
                        "tree-lock"
                    } else {
                        "tree-lock_open"
                    };
                    if self
                        .icon_button(ui, lock_icon, self.t("Toggle Lock", "切换锁定"), !self.busy)
                        .clicked()
                    {
                        self.sheet_edit(
                            ui.ctx(),
                            "sheet_edit_item",
                            json!({"item":item.id,"locked":!item.locked}),
                        );
                    }
                });
            });
        }
        ui.add_space(10.0);
        if let Some(item) = self
            .sheets
            .selected()
            .filter(|item| matches!(item.kind.as_str(), "text" | "dimension"))
            .cloned()
            && ui
                .add_enabled(
                    !self.busy && !item.locked,
                    egui::Button::new(self.t("Edit Text…", "编辑文字…")),
                )
                .clicked()
        {
            self.sheets.dialog = Some(Dialog::EditText {
                item: item.id,
                automatic: item.kind == "dimension",
                text: item.text,
            });
        }
        let removable = self.sheet_item_deletable();
        if ui
            .add_enabled(
                removable,
                egui::Button::new(self.t("Delete Selected", "删除所选对象")),
            )
            .clicked()
        {
            self.remove_sheet_item(ui.ctx());
        }
    }

    fn sheet_canvas(&mut self, ui: &mut Ui, sheet: &SheetSummary) {
        let (canvas, response) = ui.allocate_exact_size(
            ui.available_size().max(Vec2::splat(1.0)),
            Sense::click_and_drag(),
        );
        let body = canvas.shrink(29.0);
        let mm = Vec2::new(sheet.size[0], sheet.size[1]);
        let fit = (body.width() / mm.x).min(body.height() / mm.y).max(0.05);
        let page_scale = fit * self.sheets.zoom;
        self.sheets.paper_scale = page_scale;
        let page = Rect::from_center_size(body.center() + self.sheets.pan, mm * page_scale);
        let painter = ui.painter().with_clip_rect(canvas);
        painter.rect_filled(
            page.translate(Vec2::new(1.0, 3.0)),
            0,
            Color32::from_black_alpha(28),
        );
        painter.rect_filled(page, 0, Color32::WHITE);
        let drew_preview = if let Some((key, texture)) = &self.sheets.preview
            && key.1 == sheet.id
        {
            painter.image(
                texture.id(),
                page,
                Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
            true
        } else {
            false
        };
        painter.rect_stroke(
            page,
            0,
            Stroke::new(1.0_f32, LINE),
            egui::StrokeKind::Inside,
        );
        if !drew_preview {
            let reason = self.sheets.preview_error.as_deref().or_else(|| (!self.sheet_can_export(sheet, Format::Pdf))
                .then(|| self.t("Convert the raster or perspective view to parallel vector for sheet preview.", "将光栅或透视视图转换为平行矢量后可预览。")));
            if let Some(reason) = reason {
                painter.text(
                    page.center(),
                    Align2::CENTER_CENTER,
                    reason,
                    FontId::proportional(14.0),
                    MUTED,
                );
                for item in &sheet.items {
                    if !item.hidden && item.kind == "frame" {
                        let rect = item_rect(item, page, page_scale);
                        painter.rect_stroke(
                            rect,
                            0,
                            Stroke::new(1.0_f32, LINE),
                            egui::StrokeKind::Inside,
                        );
                        painter.text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            &item.label,
                            FontId::proportional(13.0),
                            MUTED,
                        );
                    }
                }
            } else {
                egui::Spinner::new()
                    .paint_at(ui, Rect::from_center_size(page.center(), Vec2::splat(25.0)));
            }
        }
        if let Some(item) = self.sheets.selected().filter(|item| !item.hidden) {
            let rect = item_rect(item, page, page_scale);
            selection_outline(&painter, rect, item.kind == "frame" && !item.locked);
        }
        if let Some((_, start)) = self.sheets.first_point.as_ref() {
            let from = page.left_top() + egui::vec2(start[0], start[1]) * page_scale;
            if let Some(to) = response.hover_pos() {
                painter.line_segment(
                    [from, to.clamp(page.min, page.max)],
                    Stroke::new(1.25_f32, MARKER),
                );
            }
        }
        if self.busy
            || self.tools_open
            || self.document_modal()
            || self.delivery.modal()
            || self.confirm.is_some()
        {
            return;
        }
        if response.hovered() {
            let scroll = ui.input(|input| input.smooth_scroll_delta.y);
            if scroll != 0.0 {
                self.sheets.zoom = (self.sheets.zoom * (scroll * 0.005).exp()).clamp(0.2, 8.0);
            }
        }
        if self.sheets.tool == Tool::Pan || response.dragged_by(egui::PointerButton::Middle) {
            self.sheets.pan += response.drag_delta();
            return;
        }
        if self.sheets.tool == Tool::Select {
            self.sheet_drag(ui, &response, sheet, page, page_scale, &painter);
        }
        let Some(click) = response
            .interact_pointer_pos()
            .filter(|point| response.clicked() && page.contains(*point))
        else {
            return;
        };
        let point = page_point(click, page, page_scale, sheet.size);
        let hit = sheet
            .items
            .iter()
            .rev()
            .find(|item| !item.hidden && item_rect(item, page, page_scale).contains(click));
        match self.sheets.tool {
            Tool::Select => {
                self.sheets.selected = hit.map(|item| item.id.clone());
                if hit.is_some_and(|item| item.kind == "frame") {
                    self.sheets.page = Page::View;
                }
            }
            Tool::View => {
                if let Some(source) = self.sheets.source.clone() {
                    self.sheets.new_item = true;
                    self.sheets.tool(Tool::Select);
                    self.sheet_edit(
                        ui.ctx(),
                        "sheet_place",
                        json!({"view":source,"point":point}),
                    );
                }
            }
            Tool::Dimension => {
                if let Some((item, first)) = self.sheets.first_point.take() {
                    self.sheets.new_item = true;
                    self.sheets.tool(Tool::Select);
                    self.sheet_edit(
                        ui.ctx(),
                        "sheet_add_dimension",
                        json!({"item":item,"points":[first,point]}),
                    );
                } else if let Some(frame) = hit
                    .filter(|item| item.kind == "frame" && !item.perspective)
                    .or_else(|| {
                        self.sheets
                            .selected()
                            .filter(|item| item.kind == "frame" && !item.perspective)
                    })
                {
                    self.sheets.first_point = Some((frame.id.clone(), point));
                } else {
                    self.sheets.notice = Some(
                        self.t("Choose a scaled view first.", "请先选择一个有比例的视图。")
                            .into(),
                    );
                }
            }
            Tool::Text => {
                self.sheets.dialog = Some(Dialog::Text {
                    point,
                    text: String::new(),
                })
            }
            Tool::Zoom => {
                let shift = ui.input(|input| input.modifiers.shift);
                self.sheets.zoom =
                    (self.sheets.zoom * if shift { 0.8 } else { 1.25 }).clamp(0.2, 8.0);
            }
            Tool::Pan => (),
        }
    }

    fn sheet_drag(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        sheet: &SheetSummary,
        page: Rect,
        scale: f32,
        painter: &egui::Painter,
    ) {
        if response.drag_started_by(egui::PointerButton::Primary) {
            let press = ui.input(|input| input.pointer.press_origin());
            if let Some(press) = press {
                let handle = self
                    .sheets
                    .selected()
                    .filter(|item| item.kind == "frame" && !item.hidden && !item.locked)
                    .and_then(|item| {
                        let rect = item_rect(item, page, scale);
                        corners(rect)
                            .into_iter()
                            .find(|(_, position)| press.distance(*position) <= 8.0)
                            .map(|(corner, _)| (item.clone(), Some(corner)))
                    });
                let hit = handle.or_else(|| {
                    sheet
                        .items
                        .iter()
                        .rev()
                        .find(|item| {
                            !item.hidden
                                && !item.locked
                                && item_rect(item, page, scale).contains(press)
                        })
                        .cloned()
                        .map(|item| (item, None))
                });
                if let Some((item, corner)) = hit {
                    self.sheets.selected = Some(item.id.clone());
                    self.sheets.drag = Some(Drag {
                        item,
                        start: press,
                        corner,
                    });
                }
            }
        }
        let Some(drag) = &self.sheets.drag else {
            return;
        };
        let mouse = response
            .interact_pointer_pos()
            .or_else(|| ui.input(|i| i.pointer.latest_pos()));
        let Some(mouse) = mouse else {
            return;
        };
        let new = dragged_rect(drag, mouse, page, scale);
        selection_outline(painter, new, drag.corner.is_some());
        if response.drag_stopped_by(egui::PointerButton::Primary) {
            let drag = self.sheets.drag.take().unwrap();
            let original = item_rect(&drag.item, page, scale);
            let mut data = json!({"item":drag.item.id});
            if drag.corner.is_some() {
                data["point"] = json!(page_point(new.min, page, scale, sheet.size));
                data["size"] = json!([new.width() / scale, new.height() / scale]);
            } else {
                let delta = (new.min - original.min) / scale;
                let moved = [drag.item.origin[0] + delta.x, drag.item.origin[1] + delta.y];
                data["point"] = json!([
                    moved[0].clamp(0.0, sheet.size[0]),
                    moved[1].clamp(0.0, sheet.size[1])
                ]);
            }
            self.sheet_edit(ui.ctx(), "sheet_edit_item", data);
        }
    }

    fn sheet_dialog(&mut self, ctx: &Context) {
        let Some(mut dialog) = self.sheets.dialog.take() else {
            return;
        };
        let (title, placeholder, multiline, allow_empty, text) = match &mut dialog {
            Dialog::Text { text, .. } => (
                self.t("Sheet Text", "图纸文字"),
                self.t("Enter text…", "输入文字…"),
                true,
                false,
                text,
            ),
            Dialog::EditText {
                automatic, text, ..
            } => (
                self.t("Edit Sheet Text", "编辑图纸文字"),
                if *automatic {
                    self.t("Automatic distance", "自动显示距离")
                } else {
                    self.t("Enter text…", "输入文字…")
                },
                true,
                *automatic,
                text,
            ),
            Dialog::Scale { text, .. } => (
                self.t("Custom View Scale", "自定义视图比例"),
                "1:50",
                false,
                false,
                text,
            ),
            Dialog::Name { text } => (self.t("Rename Sheet", "重命名图纸"), "", false, false, text),
        };
        let mut add = false;
        let mut cancel = false;
        let modal = chrome::modal(ctx, "sheet-text", |ui| {
            ui.set_width(chrome::dialog_width(ctx, 396.0));
            chrome::dialog_title(ui, title);
            let input = if multiline {
                egui::TextEdit::multiline(text).desired_rows(3)
            } else {
                egui::TextEdit::singleline(text)
            };
            ui.add(chrome::dialog_input(input.hint_text(placeholder)));
            chrome::dialog_actions(ui, |ui| {
                add = ui
                    .add_enabled(
                        allow_empty || !text.trim().is_empty(),
                        chrome::dialog_primary(self.t("Apply", "应用")),
                    )
                    .clicked();
                cancel = ui
                    .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                    .clicked();
            });
        });
        if add {
            match dialog {
                Dialog::Text { point, text } => {
                    self.sheets.new_item = true;
                    self.sheets.tool(Tool::Select);
                    self.sheet_edit(ctx, "sheet_add_text", json!({"text":text,"point":point}));
                }
                Dialog::EditText { item, text, .. } => self.sheet_edit(
                    ctx,
                    "sheet_edit_item",
                    json!({"item":item,"text":text.trim()}),
                ),
                Dialog::Scale { item, text } => self.sheet_edit(
                    ctx,
                    "sheet_edit_item",
                    json!({"item":item,"scale_text":text}),
                ),
                Dialog::Name { text } => {
                    self.sheet_edit(ctx, "sheet_settings", json!({"name":text}))
                }
            }
        } else if !cancel && !modal.should_close() {
            self.sheets.dialog = Some(dialog);
        }
    }
}

fn sheet_tab(ui: &mut Ui, label: &str, selected: bool, width: f32) -> egui::Response {
    let response = ui.add(
        egui::Button::new("")
            .min_size(Vec2::new(width, 36.0))
            .frame(false),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, label)
    });
    if selected {
        chrome::accent(ui.painter(), response.rect);
    } else if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(response.rect, 0, LINE);
    } else {
        ui.painter().rect_stroke(
            response.rect,
            2,
            Stroke::new(1.0_f32, LINE),
            egui::StrokeKind::Inside,
        );
    }
    ui.painter().with_clip_rect(response.rect.shrink(4.0)).text(
        response.rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(15.0),
        INK,
    );
    response.on_hover_text(label)
}

fn item_rect(item: &SheetItem, page: Rect, scale: f32) -> Rect {
    let [x, y, w, h] = item.bounds;
    Rect::from_min_size(
        page.min + egui::vec2(x, y) * scale,
        egui::vec2(w, h) * scale,
    )
}

fn page_point(point: Pos2, page: Rect, scale: f32, size: [f32; 2]) -> [f32; 2] {
    let mm = (point - page.min) / scale;
    [mm.x.clamp(0.0, size[0]), mm.y.clamp(0.0, size[1])]
}

fn corners(rect: Rect) -> [([bool; 2], Pos2); 4] {
    [
        ([false, false], rect.left_top()),
        ([true, false], rect.right_top()),
        ([false, true], rect.left_bottom()),
        ([true, true], rect.right_bottom()),
    ]
}

fn selection_outline(painter: &egui::Painter, rect: Rect, handles: bool) {
    let line = Stroke::new(1.0_f32, MARKER.gamma_multiply(0.72));
    painter.rect_stroke(rect, 0, line, egui::StrokeKind::Inside);
    if handles {
        for (_, pos) in corners(rect) {
            painter.rect(
                Rect::from_center_size(pos, Vec2::splat(7.0)),
                0,
                PAPER,
                line,
                egui::StrokeKind::Inside,
            );
        }
    }
}

fn dragged_rect(drag: &Drag, mouse: Pos2, page: Rect, scale: f32) -> Rect {
    let source = item_rect(&drag.item, page, scale);
    let delta = mouse - drag.start;
    if let Some([right, bottom]) = drag.corner {
        let limit = 10.0 * scale;
        let mut rect = source;
        if right {
            rect.max.x = (source.max.x + delta.x)
                .max(source.min.x + limit)
                .min(page.max.x);
        } else {
            rect.min.x = (source.min.x + delta.x)
                .min(source.max.x - limit)
                .max(page.min.x);
        }
        if bottom {
            rect.max.y = (source.max.y + delta.y)
                .max(source.min.y + limit)
                .min(page.max.y);
        } else {
            rect.min.y = (source.min.y + delta.y)
                .min(source.max.y - limit)
                .max(page.min.y);
        }
        rect
    } else {
        let low = page.min - source.min;
        let high = (page.max - source.max).max(low);
        source.translate(delta.clamp(low, high))
    }
}

#[cfg(test)]
mod tests {
    use super::Sheets;

    #[test]
    fn model_change_while_sheet_is_closed_expires_its_preview_request() {
        let mut sheets = Sheets::default();
        let id = String::from("sheet-1");
        sheets.select_sheet(id.clone());
        let previous = (sheets.revision, id.clone(), false);
        sheets.requested = Some(previous.clone());
        sheets.active = false;

        sheets.invalidate_preview();
        sheets.select_sheet(id.clone());
        assert!(sheets.requested.is_none());
        assert_ne!((sheets.revision, id, false), previous);
    }
}
