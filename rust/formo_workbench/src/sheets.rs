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
    chrome::{self, INK, LINE, MARKER, MUTED, PAPER},
};

#[derive(Clone, Deserialize)]
pub(crate) struct SheetSummary {
    id: String,
    name: String,
    #[serde(default)]
    number: Option<String>,
    paper: String,
    landscape: bool,
    margin: f32,
    size: [f32; 2],
    border: bool,
    #[serde(default = "sheet_included")]
    print_in_all: bool,
    #[serde(default = "sheet_included")]
    included: bool,
    items: Vec<SheetItem>,
    paper_options: Vec<String>,
    scales: Vec<(f32, String)>,
}

impl SheetSummary {
    pub(crate) fn number_and_title(&self) -> (&str, &str) {
        let name = self.name.trim();
        // A new sheet's name doubles as the number until a title block is filled in.
        let prefix = name.split_whitespace().next().unwrap_or_default();
        let number = self
            .number
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| {
                if prefix.split_once('-').is_some_and(|(a, b)| {
                    !a.is_empty()
                        && a.chars().all(|c| c.is_ascii_alphabetic())
                        && !b.is_empty()
                        && b.chars().all(|c| c.is_ascii_digit())
                }) {
                    prefix
                } else {
                    ""
                }
            });
        let title = name
            .strip_prefix(number)
            .filter(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
            .unwrap_or(name)
            .trim();
        (number, title)
    }

    fn tab_label(&self) -> String {
        let (number, title) = self.number_and_title();
        if number.is_empty() || title.is_empty() {
            self.name.clone()
        } else {
            format!("{number}   {title}")
        }
    }
}

fn sheet_included() -> bool {
    true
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
    #[serde(default)]
    measured: String,
    text_style: Option<TextStyle>,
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

impl SheetItem {
    fn measurable(&self) -> bool {
        self.kind == "frame"
            && !self.hidden
            && !self.perspective
            && self.problem.as_deref() != Some("missing_scene")
    }
}

#[derive(Clone, serde::Serialize, Deserialize)]
struct TextStyle {
    family: String,
    size_pt: f32,
    bold: bool,
    italic: bool,
    underline: bool,
    color: String,
    align: String,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            family: "Sans Serif".into(),
            size_pt: 14.0,
            bold: false,
            italic: false,
            underline: false,
            color: "#1E242C".into(),
            align: "left".into(),
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Tool {
    #[default]
    Select,
    View,
    Dimension,
    Baseline,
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
        style: TextStyle,
    },
    EditText {
        item: String,
        automatic: bool,
        text: String,
        measured: Option<String>,
        style: Option<TextStyle>,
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

struct SheetPreview<T> {
    full: T,
    compact: T,
}

enum Reply {
    Preview(PreviewKey, Result<SheetPreview<egui::ColorImage>, String>),
    SetPreview(PreviewKey, Result<egui::ColorImage, String>),
    Exported(Result<Option<String>, String>),
    #[cfg(windows)]
    Capabilities(Result<SheetCapabilities, String>),
    #[cfg(windows)]
    Printed(Result<PrintStatus, String>),
}

#[cfg(windows)]
#[derive(Deserialize)]
struct SheetCapabilities {
    raster: bool,
    #[serde(default)]
    print: bool,
}

#[cfg(windows)]
#[derive(Deserialize)]
struct PrintStatus {
    state: String,
    error: Option<String>,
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
    preview: Option<(PreviewKey, SheetPreview<egui::TextureHandle>)>,
    requested: Option<PreviewKey>,
    preview_error: Option<String>,
    exporting: bool,
    notice: Option<String>,
    raster: bool,
    #[cfg(windows)]
    capabilities_checked: bool,
    #[cfg(windows)]
    system_print_available: bool,
    #[cfg(windows)]
    system_printing: bool,
    #[cfg(windows)]
    print_poll_at: f64,
    #[cfg(windows)]
    print_request: bool,
    new_item: bool,
    new_sheet: bool,
    print_set: bool,
    set_thumbnails: bool,
    set_preview_pending: bool,
    set_previews: std::collections::HashMap<String, Option<egui::TextureHandle>>,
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
            capabilities_checked: false,
            #[cfg(windows)]
            system_print_available: false,
            #[cfg(windows)]
            system_printing: false,
            #[cfg(windows)]
            print_poll_at: 0.0,
            #[cfg(windows)]
            print_request: false,
            new_item: false,
            new_sheet: false,
            print_set: false,
            set_thumbnails: false,
            set_preview_pending: false,
            set_previews: Default::default(),
            replies: mpsc::channel(),
        }
    }
}

impl Sheets {
    pub(super) fn document_saved(&mut self, old_name: &str, new_name: &str) {
        // Title blocks may display the file name even without a model edit.
        if old_name != new_name {
            self.invalidate_preview();
        }
    }

    pub(super) fn invalidate_preview(&mut self) {
        self.revision += 1;
        // Hit testing already uses the new item bounds. Never show the old
        // drawing while the next preview loads or if it cannot be rendered.
        self.preview = None;
        self.requested = None;
        self.preview_error = None;
        self.set_previews.clear();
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

    fn measurement_frame<'a>(&'a self, hit: Option<&'a SheetItem>) -> Option<&'a SheetItem> {
        // A direct hit on an unusable frame cannot borrow another frame's scale.
        hit.filter(|item| item.kind == "frame")
            .or_else(|| self.selected())
            .filter(|item| item.measurable())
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
        #[cfg(windows)]
        if self.sheets.system_printing {
            return true;
        }
        self.sheets.dialog.is_some() || self.sheets.print_set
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
        // Even if the frame and its bounds survived undo, its saved view
        // may have changed. A pick or drag belongs to the old projection.
        if state.first_point.is_some() || state.drag.is_some() {
            state.tool(Tool::Select);
        }
        if replaced {
            state.active = false;
            state.sheet = None;
            state.selected = None;
            state.source = None;
            state.dialog = None;
            state.print_set = false;
            state.tool(Tool::Select);
            state.fit();
        }
        let new_sheet = std::mem::take(&mut state.new_sheet);
        let new_item = std::mem::take(&mut state.new_item);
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
    fn probe_sheet_capabilities(&mut self, ctx: &Context) {
        if self.sheets.capabilities_checked {
            return;
        }
        let Some(url) = self.session_url("sheet-capabilities") else {
            return;
        };
        self.sheets.capabilities_checked = true;
        let sender = self.sheets.replies.0.clone();
        let ctx = ctx.clone();
        api::fetch(api::Request::get(url), move |result| {
            if sender
                .send(Reply::Capabilities(result.and_then(super::delivery::decode)))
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
                let size = size.map(|v| v as usize);
                Ok(SheetPreview {
                    full: egui::ColorImage::from_rgba_unmultiplied(size, &rgba),
                    // At 760 px with the inspector open, the page is only 292 px wide.
                    // Keep the reduced image below twice that width to avoid skipping strokes.
                    compact: sheet_thumbnail(size, &rgba, [480, 480]),
                })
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
            self.sheet_export_unavailable();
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
        api::fetch(api::Request::get(query), self.sheet_export_receiver(ctx, name, format));
    }

    fn sheet_export_unavailable(&mut self) {
        self.sheets.notice = None;
        self.error = Some(self.t(
            "Sheet export requires the document service. No file was written.",
            "图纸导出需要文档服务，未写入文件。",
        ).into());
    }

    fn sheet_export_receiver(
        &mut self,
        ctx: &Context,
        name: String,
        format: Format,
    ) -> impl FnOnce(Result<Vec<u8>, String>) + Send + 'static {
        self.sheets.exporting = true;
        self.sheets.notice = None;
        self.error = None;
        let sender = self.sheets.replies.0.clone();
        let ctx = ctx.clone();
        let protected = self.export_protected_paths();
        move |result| match result {
            Ok(bytes) => api::save_artifact(
                name,
                None,
                format.label(),
                format.extension(),
                bytes,
                protected,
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
        }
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
                                SheetPreview {
                                    full: ctx.load_texture("sheet-paper", image.full, egui::TextureOptions::LINEAR),
                                    compact: ctx.load_texture("sheet-compact", image.compact, egui::TextureOptions::LINEAR),
                                },
                            ));
                        }
                        Err(error) => self.sheets.preview_error = Some(error),
                    }
                }
                Reply::Preview(..) => (),
                Reply::SetPreview(key, result) => {
                    self.sheets.set_preview_pending = false;
                    if key.0 == self.sheets.revision {
                        let texture = result.ok().map(|image| {
                            ctx.load_texture("sheet-set-thumbnail", image, egui::TextureOptions::LINEAR)
                        });
                        self.sheets.set_previews.insert(key.1, texture);
                    }
                }
                #[cfg(windows)]
                Reply::Capabilities(result) => {
                    if let Ok(caps) = result {
                        self.sheets.raster = caps.raster;
                        self.sheets.system_print_available = caps.print;
                    }
                }
                #[cfg(windows)]
                Reply::Printed(result) => {
                    self.sheets.print_request = false;
                    match result {
                        Ok(status) if status.state == "pending" => {
                            self.sheets.print_poll_at = ctx.input(|input| input.time) + 0.5;
                        }
                        result => {
                            self.sheets.system_printing = false;
                            self.sheets.notice = match result {
                                Ok(status) if status.state == "done" =>
                                    Some(self.t("Sheet set sent to the printer.", "图纸集已发送到打印机。").into()),
                                Ok(status) if status.state == "cancelled" =>
                                    Some(self.t("Printing cancelled.", "已取消打印。").into()),
                                Ok(status) => status.error.or_else(|| Some(self.t("Printing could not be completed.", "无法完成打印。").into())),
                                Err(error) => Some(error),
                            };
                            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                        }
                    }
                }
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
        #[cfg(windows)]
        if self.sheets.system_printing && !self.sheets.print_request {
            let now = ctx.input(|input| input.time);
            if now >= self.sheets.print_poll_at {
                self.request_system_print(ctx, false);
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(self.sheets.print_poll_at - now));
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
                            | Action::Preferences
                            | Action::Shortcuts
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
        #[cfg(windows)]
        self.probe_sheet_capabilities(ctx);
        let sheet = self.sheets.current().cloned();
        if let Some(sheet) = &sheet {
            if self.sheet_can_export(sheet, Format::Pdf) {
                self.request_sheet_preview(ctx, &sheet.id);
            }
        }
        self.sheet_bottom(ctx);
        self.sheet_rail(ctx, sheet.is_some());
        self.sheet_tools(ctx, sheet.is_some());
        if self.inspector_visible(ctx) {
            self.sheet_sidebar(ctx, sheet.as_ref());
        }
        egui::TopBottomPanel::top("sheet-tabs")
            .exact_height(chrome::VIEW_STRIP_HEIGHT)
            .frame(chrome::strip(ctx).fill(chrome::context_colors(ctx).panel).inner_margin(egui::Margin {
                left: 6,
                ..egui::Margin::ZERO
            }))
            .show(ctx, |ui| self.sheet_tabs(ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(if ctx.theme() == egui::Theme::Dark {
                chrome::context_colors(ctx).field
            } else {
                Color32::from_rgb(230, 228, 224)
            }))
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
        self.print_set_dialog(ctx);
        true
    }

    fn sheet_tabs(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        let (size, inset) = super::strip_typography(width);
        let active = self
            .sheets
            .sheets
            .iter()
            .position(|s| self.sheets.sheet.as_ref() == Some(&s.id));
        let tabs: Vec<_> = self
            .sheets
            .sheets
            .iter()
            .enumerate()
            .map(|(index, sheet)| {
                let font = if Some(index) == active {
                    chrome::medium(size)
                } else {
                    FontId::proportional(size)
                };
                (sheet.tab_label(), font)
            })
            .collect();
        let ideal: Vec<_> = tabs
            .iter()
            .map(|(name, font)| {
                let text = ui.painter().layout_no_wrap(name.clone(), font.clone(), chrome::colors(ui).ink);
                // Allow for rounding on both edges of the button's inner text rect.
                (text.size().x.ceil() + 2.0 * (inset + 1.0)).clamp(80.0, 260.0)
            })
            .collect();
        let (visible, overflow) = super::scene_tab_widths(&ideal, active, width);
        let mut picked = None;
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (index, width) in visible.into_iter().enumerate().filter(|(_, w)| *w > 0.0) {
                let (label, font) = &tabs[index];
                let selected = Some(index) == active;
                let paper = ui.painter().add(egui::Shape::Noop);
                let tab = ui
                    .push_id(&self.sheets.sheets[index].id, |ui| {
                        ui.spacing_mut().button_padding.x = inset;
                        ui.add_sized(
                            [width, chrome::VIEW_STRIP_HEIGHT],
                            egui::Button::new(RichText::new(label).font(font.clone()))
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE)
                                .truncate(),
                        )
                    })
                    .inner;
                ui.painter().set(
                    paper,
                    chrome::horizontal_control_background(&tab, tab.rect, selected),
                );
                tab.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::SelectableLabel,
                        tab.enabled(),
                        selected,
                        label,
                    )
                });
                if tab.on_hover_text(label).clicked() {
                    picked = Some(index);
                }
            }
            if !overflow.is_empty() {
                let more =
                    self.icon_button(ui, "panel_options", self.t("More sheets", "更多图纸"), true);
                chrome::menu(&more).show(|ui| {
                    ui.set_width((ui.ctx().content_rect().width() - 36.0).clamp(190.0, 360.0));
                    egui::ScrollArea::vertical()
                        .max_height(chrome::menu_list_height(
                            ui.ctx().content_rect().height() * 0.5,
                        ))
                        .show(ui, |ui| {
                            for index in overflow {
                                let label = &tabs[index].0;
                                let row =
                                    chrome::menu_row(ui, label, "", Some(index) == active, true);
                                if row.gained_focus() {
                                    row.scroll_to_me(None);
                                }
                                if row.on_hover_text(label).clicked() {
                                    picked = Some(index);
                                    ui.close();
                                }
                            }
                        });
                });
                ui.add_space(4.0);
            }
            if self
                .icon_button(
                    ui,
                    "plus",
                    self.t("New sheet", "新建图纸"),
                    !self.busy && self.session.is_some(),
                )
                .clicked()
            {
                self.new_sheet(ui.ctx());
            }
        });
        if let Some(index) = picked {
            self.sheets
                .select_sheet(self.sheets.sheets[index].id.clone());
            ui.ctx().request_repaint();
        }
    }

    fn request_set_thumbnail(&mut self, ctx: &Context) {
        if self.sheets.set_preview_pending || self.busy {
            return;
        }
        let Some(sheet) = self.sheets.sheets.iter().find(|sheet| !self.sheets.set_previews.contains_key(&sheet.id)) else {
            return;
        };
        let Some(url) = self.sheet_endpoint("sheet-preview", &sheet.id) else { return };
        let key = (self.sheets.revision, sheet.id.clone(), self.chinese);
        let sender = self.sheets.replies.0.clone();
        let ctx = ctx.clone();
        self.sheets.set_preview_pending = true;
        api::fetch(api::Request::get(url), move |r| {
            let image = r.and_then(|bytes| {
                let (size, rgba) = crate::viewport::decode_surface_png(&bytes)?;
                Ok(sheet_thumbnail(size.map(|n| n as usize), &rgba, [172, 136]))
            });
            if sender.send(Reply::SetPreview(key, image)).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    fn print_set_dialog(&mut self, ctx: &Context) {
        if !self.sheets.print_set {
            return;
        }
        if self.sheets.set_thumbnails {
            self.request_set_thumbnail(ctx);
        }
        let mut finish = false;
        let mut export = false;
        #[cfg(windows)]
        let mut print = false;
        #[cfg(windows)]
        let printing = self.sheets.system_printing;
        #[cfg(not(windows))]
        let printing = false;
        let width = chrome::dialog_width(ctx, 618.0);
        let mut picked = None;
        let mut edit = None;
        let response = chrome::modal_inset(ctx, "print-set", 25, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.horizontal(|ui| {
                ui.heading(self.t("Sheet set", "图纸集"));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    finish = ui
                        .add_enabled(
                            !printing,
                            egui::Button::new(RichText::new("×").size(26.0))
                                .frame_when_inactive(false)
                                .min_size(Vec2::splat(32.0)),
                        )
                        .on_hover_text(self.t("Close", "关闭"))
                        .clicked();
                });
            });
            ui.add_space(22.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (thumbnails, icon, label) in [
                    (true, "scenes_thumbs", self.t("Thumbnails", "缩略图")),
                    (false, "scenes_list", self.t("List", "列表")),
                ] {
                    let selected = self.sheets.set_thumbnails == thumbnails;
                    let bg = ui.painter().add(egui::Shape::Noop);
                    let button = if let Some(image) = self.icons.image(icon, 20.0) {
                        egui::Button::image_and_text(image, label)
                    } else {
                        egui::Button::new(label)
                    };
                    // Frameless buttons omit egui's normal horizontal padding.
                    let caption = ui.painter().layout_no_wrap(
                        label.to_owned(),
                        FontId::proportional(16.0),
                        chrome::colors(ui).ink,
                    );
                    let width = (caption.size().x + 20.0 + 8.0 + 32.0).max(88.0);
                    let tab = ui.add(button.frame(false).min_size(Vec2::new(width, 41.0)));
                    ui.painter().set(
                        bg,
                        chrome::horizontal_control_background(&tab, tab.rect, selected),
                    );
                    tab.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::SelectableLabel,
                            true,
                            selected,
                            label,
                        )
                    });
                    if tab.clicked() {
                        self.sheets.set_thumbnails = thumbnails;
                    }
                }
            });
            ui.add_space(16.0);
            let thumbnails = self.sheets.set_thumbnails;
            let row_height = if thumbnails { 86.0 } else { 57.0 };
            let number_x = if thumbnails { 175.0 } else { 104.0 };
            let title_x = number_x + 92.0;
            let (_, header) = ui.allocate_space(Vec2::new(width, 40.0));
            for (x, align, title) in [
                (31.0, Align2::CENTER_CENTER, self.t("Include", "纳入打印")),
                (number_x, Align2::LEFT_CENTER, self.t("Sheet", "图号")),
                (
                    title_x,
                    Align2::LEFT_CENTER,
                    self.t("Drawing title", "图名"),
                ),
                (width - 54.0, Align2::CENTER_CENTER, self.t("Order", "顺序")),
            ] {
                ui.painter().text(
                    header.left_center() + Vec2::X * x,
                    align,
                    title,
                    FontId::proportional(14.0),
                    chrome::colors(ui).muted,
                );
            }
            ui.painter().hline(
                header.x_range(),
                header.bottom(),
                Stroke::new(1.0_f32, chrome::colors(ui).line),
            );
            let notice = self.error.as_ref().or(self.sheets.notice.as_ref());
            let max_height = (ctx.content_rect().height()
                - if notice.is_some() { 370.0 } else { 338.0 })
            .max(row_height);
            egui::ScrollArea::vertical()
                .max_height(max_height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for (index, sheet) in self.sheets.sheets.iter().enumerate() {
                        let (_, row) =
                            ui.allocate_space(Vec2::new(ui.available_width(), row_height));
                        let mut controls =
                            ui.new_child(egui::UiBuilder::new().id_salt(&sheet.id).max_rect(row));
                        if self.busy || printing {
                            controls.disable();
                        }
                        if index > 0 {
                            ui.painter().hline(
                                row.x_range(),
                                row.top(),
                                Stroke::new(1.0_f32, chrome::colors(ui).line),
                            );
                        }
                        let check = Rect::from_center_size(
                            row.left_center() + Vec2::X * 31.0,
                            Vec2::splat(34.0),
                        );
                        let mut enabled = sheet.print_in_all;
                        let include = self.t("Include in print set", "纳入打印");
                        let response = controls
                            .scope_builder(
                                egui::UiBuilder::new().max_rect(check).layout(
                                    Layout::centered_and_justified(egui::Direction::TopDown),
                                ),
                                |ui| {
                                    sheet_check_style(ui, enabled);
                                    ui.add(egui::Checkbox::without_text(&mut enabled))
                                },
                            )
                            .inner;
                        response.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::WidgetType::Checkbox,
                                response.enabled(),
                                enabled,
                                include,
                            )
                        });
                        if response.on_hover_text(include).changed() {
                            edit = Some(
                                json!({"op":"sheet_print", "sheet":sheet.id, "enabled":enabled}),
                            );
                        }
                        let title_area = Rect::from_min_max(
                            row.left_top() + Vec2::X * 65.0,
                            row.right_bottom() - Vec2::X * 105.0,
                        );
                        let name = controls.interact(
                            title_area,
                            controls.id().with("sheet"),
                            Sense::click(),
                        );
                        let label = sheet.tab_label();
                        let selected = self.sheets.sheet.as_ref() == Some(&sheet.id);
                        name.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::WidgetType::SelectableLabel,
                                name.enabled(),
                                selected,
                                &label,
                            )
                        });
                        chrome::paint_control(ui, &name, title_area, selected);
                        if name.on_hover_text(label).clicked() {
                            picked = Some(sheet.id.clone());
                        }
                        if thumbnails {
                            let rect = Rect::from_center_size(
                                row.left_center() + Vec2::X * 117.0,
                                Vec2::new(86.0, 68.0),
                            );
                            match self.sheets.set_previews.get(&sheet.id) {
                                Some(Some(texture)) => {
                                    let size = texture.size_vec2();
                                    let fit =
                                        size * (rect.width() / size.x).min(rect.height() / size.y);
                                    ui.painter().image(
                                        texture.id(),
                                        Rect::from_center_size(rect.center(), fit),
                                        Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)),
                                        Color32::WHITE,
                                    );
                                }
                                Some(None) => {
                                    ui.painter().text(
                                        rect.center(),
                                        Align2::CENTER_CENTER,
                                        self.t("Unavailable", "暂无预览"),
                                        FontId::proportional(13.0),
                                        chrome::colors(ui).muted,
                                    );
                                }
                                None => egui::Spinner::new().paint_at(
                                    ui,
                                    Rect::from_center_size(rect.center(), Vec2::splat(20.0)),
                                ),
                            }
                        }
                        let (number, title) = sheet.number_and_title();
                        for (x, width, text) in [
                            (number_x, title_x - number_x - 8.0, number),
                            (
                                title_x,
                                title_area.right() - row.left() - title_x - 4.0,
                                title,
                            ),
                        ] {
                            let rect = Rect::from_min_size(
                                row.left_top() + Vec2::X * x,
                                Vec2::new(width.max(1.0), row_height),
                            );
                            let painter = ui.painter().with_clip_rect(rect);
                            painter.text(
                                rect.left_center(),
                                Align2::LEFT_CENTER,
                                text,
                                FontId::proportional(17.0),
                                chrome::colors(ui).ink,
                            );
                        }
                        for (up, offset, label) in [
                            (true, 76.0, self.t("Move up", "上移")),
                            (false, 32.0, self.t("Move down", "下移")),
                        ] {
                            let target = if up {
                                index.checked_sub(1)
                            } else {
                                (index + 1 < self.sheets.sheets.len()).then_some(index + 1)
                            };
                            let rect = Rect::from_center_size(
                                row.right_center() - Vec2::X * offset,
                                Vec2::splat(36.0),
                            );
                            let mut cell =
                                controls.new_child(egui::UiBuilder::new().max_rect(rect));
                            if target.is_none() {
                                cell.disable();
                            }
                            let button = if let Some(image) = self.icons.image("chevron_down", 20.0)
                            {
                                egui::Button::image(if up {
                                    image.rotate(std::f32::consts::PI, Vec2::splat(0.5))
                                } else {
                                    image
                                })
                            } else {
                                egui::Button::new(if up { "↑" } else { "↓" })
                            };
                            let arrow = cell.place(rect, button.frame_when_inactive(false));
                            arrow.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::WidgetType::Button,
                                    arrow.enabled(),
                                    label,
                                )
                            });
                            if arrow.on_hover_text(label).clicked()
                                && let Some(target) = target
                            {
                                edit = Some(
                                    json!({"op":"sheet_move", "sheet":sheet.id, "index":target}),
                                );
                            }
                        }
                    }
                });
            if let Some(message) = notice {
                ui.add(egui::Label::new(message).truncate())
                    .on_hover_text(message);
            }
            ui.add_space(25.0);
            ui.separator();
            ui.add_space(5.0);
            chrome::dialog_actions(ui, |ui| {
                let ready = !self.busy
                    && !self.sheets.exporting
                    && !printing
                    && self.sheets.sheets.iter().any(|sheet| sheet.included);
                export = ui
                    .add_enabled(
                        ready,
                        chrome::dialog_primary(self.t("Export set PDF", "导出图纸集 PDF"))
                            .min_size(Vec2::new(150.0, 40.0)),
                    )
                    .clicked();
                #[cfg(windows)]
                if self.sheets.system_print_available {
                    print = ui
                        .add_enabled(
                            ready,
                            chrome::dialog_secondary(self.t("Print set…", "打印整套…")),
                        )
                        .clicked();
                }
                finish |= ui
                    .add_enabled(!printing, chrome::dialog_secondary(self.t("Close", "关闭")))
                    .clicked();
            });
        });
        if let Some(id) = picked {
            self.sheets.select_sheet(id);
        }
        if let Some(edit) = edit {
            self.edit(ctx, edit);
        }
        #[cfg(windows)]
        if print {
            self.request_system_print(ctx, true);
        }
        if export {
            self.export_print_set(ctx);
        }
        if !printing && (finish || response.should_close()) {
            self.sheets.print_set = false;
        }
    }

    #[cfg(windows)]
    fn request_system_print(&mut self, ctx: &Context, start: bool) {
        let Some(url) = self.session_url("sheet-system-print") else { return };
        let request = if start {
            self.sheets.system_printing = true;
            self.sheets.notice = Some(self.t("Opening system print dialog…", "正在打开系统打印对话框…").into());
            api::json_request(url, json!({
                "owner": self.caption.hwnd(),
                "lang": self.t("en", "zh-CN"),
                "raster": self.sheets.raster,
            }))
        } else {
            api::Request::get(url)
        };
        self.sheets.print_request = true;
        let sender = self.sheets.replies.0.clone();
        let ctx = ctx.clone();
        api::fetch(request, move |result| {
            let result = result.and_then(super::delivery::decode);
            if sender.send(Reply::Printed(result)).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    fn export_print_set(&mut self, ctx: &Context) {
        let Some(url) = self.session_url("sheet-export-set") else {
            self.sheet_export_unavailable();
            return;
        };
        let raster = u8::from(self.sheets.raster);
        let url = format!("{url}?lang={}&raster={raster}", self.t("en", "zh-CN"));
        let name = std::path::Path::new(&self.document_name).with_extension("pdf")
            .file_name().and_then(|part| part.to_str()).unwrap_or("FORMO.pdf").to_owned();
        api::fetch(api::Request::get(url), self.sheet_export_receiver(ctx, name, Format::Pdf));
    }

    fn sheet_bottom(&mut self, ctx: &Context) {
        egui::TopBottomPanel::bottom("sheet-workbench-bottom")
            .exact_height(chrome::STATUS_HEIGHT)
            .frame(chrome::strip(ctx).inner_margin(egui::Margin::symmetric(12, 0)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let narrow = chrome::narrow_workspace(chrome::layout_width(ctx));
                    let font = FontId::proportional(if narrow { 15.0 } else { 16.0 });
                    let set = self.t("Sheet set", "图纸集");
                    let toggle = self.sheet_footer_button(ui, set, Some("sheet_pages"), &font);
                    if toggle.clicked() {
                        self.sheets.print_set = true;
                    }
                    ui.separator();
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let percent = self.sheets.paper_scale / (96.0 / 25.4) * 100.0;
                        let fit = self.t("Fit page", "适合页面");
                        let fitted = self.sheets.zoom == 1.0 && self.sheets.pan == Vec2::ZERO;
                        let zoom = if fitted || percent <= 0.0 {
                            fit.to_owned()
                        } else {
                            format!("{percent:.0}%")
                        };
                        let zoom_button = self.sheet_footer_button(ui, &zoom, None, &font);
                        chrome::menu(&zoom_button).width(156.0).show(|ui| {
                            if chrome::menu_row(ui, fit, "", fitted, true).clicked() {
                                self.sheets.fit();
                                ui.close();
                            }
                            let base = percent / self.sheets.zoom;
                            for value in [25, 50, 75, 100, 150, 200] {
                                let label = format!("{value}%");
                                if chrome::menu_row(ui, &label, "", zoom == label, base > 0.0)
                                    .clicked()
                                {
                                    self.sheets.zoom = (value as f32 / base).clamp(0.2, 8.0);
                                    ui.close();
                                }
                            }
                        });
                        let hint = match self.sheets.tool {
                            Tool::View => {
                                self.t("Click the page to add a view.", "单击图纸放置视图。")
                            }
                            Tool::Dimension | Tool::Baseline => self.t(
                                "Click a dimension point. Esc cancels.",
                                "单击标注点，Esc 取消。",
                            ),
                            Tool::Text => {
                                self.t("Click the page to add text.", "单击图纸放置文字。")
                            }
                            Tool::Pan => self.t("Drag to pan the page.", "拖动平移图纸。"),
                            Tool::Zoom => self.t("Click the page to zoom in.", "单击放大图纸。"),
                            Tool::Select if self.sheets.current().is_none() => {
                                self.t("Add a sheet to get started.", "新建图纸开始编排。")
                            }
                            Tool::Select if ctx.content_rect().width() < chrome::COMPACT_WIDTH => {
                                self.t("Drag to position the view.", "拖动调整视图位置。")
                            }
                            Tool::Select => self.t(
                                "Drag to position the view. Press Esc to exit the current tool.",
                                "拖动调整视图位置。按 Esc 退出当前工具。",
                            ),
                        };
                        let message = self
                            .error
                            .as_deref()
                            .or(self.sheets.notice.as_deref())
                            .unwrap_or(hint);
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(egui::Label::new(RichText::new(message).font(font)).truncate())
                                .on_hover_text(message);
                        });
                    });
                });
            });
    }

    fn sheet_footer_button(
        &self,
        ui: &mut Ui,
        label: &str,
        icon: Option<&str>,
        font: &FontId,
    ) -> egui::Response {
        let text = ui
            .painter()
            .layout_no_wrap(label.to_owned(), font.clone(), chrome::colors(ui).ink);
        let inset = if icon.is_some() { 36.0 } else { 8.0 };
        let (rect, response) = ui.allocate_exact_size(
            Vec2::new(inset + text.size().x + 34.0, 36.0),
            Sense::click(),
        );
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
        chrome::paint_control(ui, &response, rect, false);
        if let Some(image) = icon.and_then(|name| self.icons.image(name, 20.0)) {
            image.paint_at(
                ui,
                Rect::from_center_size(rect.left_center() + Vec2::X * 16.0, Vec2::splat(20.0)),
            );
        }
        ui.painter().galley(
            rect.left_center() + Vec2::new(inset, -text.size().y / 2.0),
            text,
            chrome::colors(ui).ink,
        );
        if let Some(arrow) = self.icons.image("chevron_down", 16.0) {
            arrow.paint_at(
                ui,
                Rect::from_center_size(rect.right_center() - Vec2::X * 17.0, Vec2::splat(16.0)),
            );
        }
        response
    }

    fn sheet_tools(&mut self, ctx: &Context, has_sheet: bool) {
        egui::TopBottomPanel::top("sheet-workbench-top")
            .exact_height(chrome::COMMAND_HEIGHT)
            .frame(chrome::strip(ctx))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let width = self.common_commands(ui, ctx);
                    if self.command_button(
                        ui,
                        "zoom_extents",
                        self.t("Fit page", "适合页面"),
                        has_sheet,
                        width,
                        "",
                    ) {
                        self.sheets.fit();
                    }
                    if self.command_button(
                        ui,
                        "sheet_layout",
                        self.t("Sheet settings", "图纸设置"),
                        has_sheet,
                        width,
                        "",
                    ) {
                        self.sheets.page = Page::Sheet;
                        self.inspector_open = Some(true);
                    }
                    if self.command_button(
                        ui,
                        "print_preview",
                        self.t("Print preview", "打印预览"),
                        has_sheet,
                        width,
                        "",
                    ) {
                        self.sheets.set_thumbnails = true;
                        self.sheets.print_set = true;
                    }
                });
            });
    }

    fn sheet_rail(&mut self, ctx: &Context, has_sheet: bool) {
        let rail = chrome::RailLayout::new(
            chrome::layout_width(ctx),
            self.imports.navigation.sidebar_labels,
        );
        egui::SidePanel::left("sheet-workbench-rail")
            .exact_width(rail.width())
            .resizable(false)
            .frame(chrome::strip(ctx).fill(chrome::context_colors(ctx).panel).inner_margin(rail.margin))
            .show(ctx, |ui| {
                let tools = [
                    (Tool::Select, "select", self.t("Select", "选择")),
                    (Tool::View, "sheet_views", self.t("Add view", "插入视图")),
                    (Tool::Dimension, "dimension", self.t("Dimension", "标注")),
                    (Tool::Text, "text", self.t("Text", "文字")),
                    (Tool::Pan, "pan", self.t("Pan", "平移")),
                    (Tool::Zoom, "zoom", self.t("Zoom", "缩放")),
                ];
                ui.spacing_mut().item_spacing.y = 3.0;
                chrome::tool_rail(ui, "sheet-tools", tools.len(), self.chinese, rail, |ui| {
                    for (tool, icon, label) in tools {
                        let selected = self.sheets.tool == tool;
                        let enabled = has_sheet && (tool != Tool::View || !self.views.is_empty());
                        let button = ui.add_enabled(
                            enabled,
                            egui::Button::new("")
                                .frame(false)
                                .min_size(Vec2::splat(rail.tile)),
                        );
                        button.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::WidgetType::SelectableLabel,
                                enabled,
                                selected,
                                label,
                            )
                        });
                        chrome::paint_sidebar_tool(
                            ui,
                            &button,
                            selected,
                            &self.icons,
                            icon,
                            rail.labels.then(|| {
                                let size = if tool == Tool::Dimension && !self.chinese {
                                    16.0
                                } else {
                                    18.0
                                };
                                (label, FontId::proportional(size))
                            }),
                        );
                        if chrome::sidebar_hint(button, label, !rail.labels).clicked() {
                            self.sheets.tool(tool);
                            if tool == Tool::View {
                                self.sheets.page = Page::View;
                                if self.sheets.source.is_none() {
                                    self.sheets.source = self
                                        .current_view
                                        .clone()
                                        .or_else(|| self.views.first().map(|view| view.id.clone()));
                                }
                            }
                        }
                    }
                });
            });
    }

    fn sheet_sidebar(&mut self, ctx: &Context, sheet: Option<&SheetSummary>) {
        let window_width = ctx.content_rect().width();
        let width = chrome::inspector_width(window_width);
        let wide = width >= 396.0;
        let inset = if wide { 20 } else { 15 };
        egui::SidePanel::right("sheet-workbench-sidebar")
            .exact_width(width)
            .resizable(false)
            .frame(chrome::strip(ctx).fill(chrome::context_colors(ctx).panel))
            .show(ctx, |ui| {
                let show_labels =
                    chrome::inspector_labels(window_width, self.imports.navigation.sidebar_labels);
                let areas = [
                    (Page::Sheet, "sheet_pages", self.t("Sheet", "图纸")),
                    (Page::View, "sheet_views", self.t("View", "视图")),
                    (Page::Objects, "sheet_items", self.t("Objects", "对象")),
                ];
                let height = chrome::VIEW_STRIP_HEIGHT;
                let icon_size = if show_labels {
                    chrome::SIDEBAR_TAB_ICON
                } else {
                    chrome::SIDEBAR_TAB_LARGE_ICON
                };
                ui.spacing_mut().item_spacing.y = 0.0;
                let (_, strip) = ui.allocate_space(Vec2::new(ui.available_width(), height));
                let more_width = 34.0;
                let cell = (strip.width() - more_width) / areas.len() as f32;
                for (index, (page, icon, label)) in areas.into_iter().enumerate() {
                    let rect = Rect::from_min_size(
                        strip.left_top() + Vec2::X * (index as f32 * cell),
                        Vec2::new(cell, height),
                    );
                    let text = ui.painter().layout_no_wrap(
                        label.to_owned(),
                        FontId::proportional(14.0),
                        chrome::colors(ui).ink,
                    );
                    let padding = (cell - icon_size - 8.0 - text.size().x) * 0.5;
                    if chrome::sidebar_tab(
                        ui,
                        rect,
                        ui.id().with(("sheet panel tab", index)),
                        self.icons.image(icon, icon_size),
                        label,
                        self.sheets.page == page,
                        show_labels.then_some(padding.max(4.0)),
                    )
                    .clicked()
                    {
                        self.sheets.page = page;
                    }
                }
                let more_rect = Rect::from_min_size(
                    strip.right_top() - Vec2::X * more_width,
                    Vec2::new(more_width, height),
                );
                let more = ui
                    .scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(more_rect)
                            .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
                        |ui| {
                            self.icon_button(
                                ui,
                                "panel_options",
                                self.t("Sheet options", "图纸选项"),
                                true,
                            )
                        },
                    )
                    .inner;
                chrome::menu(&more).show(|ui| {
                    if chrome::menu_row(
                        ui,
                        self.t("New sheet", "新建图纸"),
                        "",
                        false,
                        !self.busy && self.session.is_some(),
                    )
                    .clicked()
                    {
                        self.new_sheet(ctx);
                        ui.close();
                    }
                    if chrome::menu_row(
                        ui,
                        self.t("Sheet set…", "图纸集…"),
                        "",
                        false,
                        sheet.is_some(),
                    )
                    .clicked()
                    {
                        self.sheets.print_set = true;
                        ui.close();
                    }
                    if chrome::menu_row(ui, self.t("Hide panel", "收起面板"), "", false, true)
                        .clicked()
                    {
                        self.inspector_open = Some(false);
                        ui.close();
                    }
                });
                ui.painter().hline(
                    strip.x_range(),
                    strip.bottom() - 0.5,
                    Stroke::new(1.0_f32, chrome::colors(ui).line),
                );
                let Some(sheet) = sheet else {
                    return;
                };
                egui::TopBottomPanel::bottom("sheet-export")
                    .exact_height(78.0)
                    .show_separator_line(false)
                    .frame(egui::Frame::new().fill(chrome::colors(ui).panel).inner_margin(egui::Margin {
                        left: inset,
                        right: inset - 6,
                        ..egui::Margin::ZERO
                    }))
                    .show_inside(ui, |ui| {
                        let body = ui.max_rect();
                        ui.painter().hline(
                            body.x_range(),
                            body.top() + 0.5,
                            Stroke::new(1.0_f32, chrome::colors(ui).line),
                        );
                        ui.horizontal_centered(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            let size = Vec2::new(ui.available_width() - 46.0, 43.0);
                            let enabled = !self.busy && !self.sheets.exporting;
                            let pdf = ui.add_enabled(
                                enabled && self.sheet_can_export(sheet, Format::Pdf),
                                egui::Button::new(
                                    RichText::new(self.t("Export PDF", "导出 PDF"))
                                        .font(chrome::medium(17.0))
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
                                self.t("Export options", "导出选项"),
                                enabled,
                            );
                            chrome::menu(&more)
                                .width(250.0)
                                .show(|ui| self.sheet_export_menu(ui));
                        });
                    });
                // Keep the scroll clip inside the body, away from the fixed PDF footer.
                ui.visuals_mut().clip_rect_margin = 0.0;
                egui::ScrollArea::vertical()
                    .id_salt(("sheet-page", self.sheets.page as u8))
                    .max_height((ui.available_height() - 8.0).max(1.0))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .inner_margin(egui::Margin::symmetric(inset, if wide { 14 } else { 8 }))
                            .show(ui, |ui| {
                                let size = if wide { 17.0 } else { 16.0 };
                                let style = ui.style_mut();
                                style.spacing.item_spacing = Vec2::new(8.0, 4.0);
                                for role in [egui::TextStyle::Body, egui::TextStyle::Button] {
                                    style.text_styles.insert(role, FontId::proportional(size));
                                }
                                style.text_styles.insert(
                                    egui::TextStyle::Heading,
                                    chrome::medium(if wide { 20.0 } else { 18.0 }),
                                );
                                match self.sheets.page {
                                    Page::Sheet => self.sheet_properties(ui, sheet),
                                    Page::View => self.sheet_view_properties(ui, sheet, wide),
                                    Page::Objects => self.sheet_objects(ui, sheet),
                                }
                            });
                    });
            });
    }

    pub(super) fn sheet_export_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(232.0);
        for (format, label) in [
            (Format::Pdf, self.t("Export PDF", "导出 PDF")),
            (Format::Svg, self.t("Export sheet SVG", "导出图纸 SVG")),
            (
                Format::Dxf,
                self.t("Export selected view DXF", "导出选中视图 DXF"),
            ),
        ] {
            let enabled = !self.busy
                && !self.sheets.exporting
                && self.sheets.current().is_some_and(|sheet| self.sheet_can_export(sheet, format));
            if chrome::menu_row(ui, label, "", false, enabled).clicked() {
                ui.close();
                self.export_sheet(ui.ctx(), format);
                break;
            }
        }
    }

    fn sheet_can_export(&self, sheet: &SheetSummary, format: Format) -> bool {
        if format == Format::Dxf {
            return self.sheets.selected().is_some_and(SheetItem::measurable);
        }
        self.sheets.raster
            || !sheet
                .items
                .iter()
                .any(|item| !item.hidden && item.problem.as_deref() == Some("raster"))
    }

    fn sheet_properties(&mut self, ui: &mut Ui, sheet: &SheetSummary) {
        ui.heading(self.t("Sheet settings", "图纸设置"));
        ui.add_space(8.0);
        let mut paper = sheet.paper.clone();
        let mut landscape = sheet.landscape;
        let mut margin = sheet.margin;
        let mut border = sheet.border;
        let mut margin_finished = false;
        ui.add_enabled_ui(!self.busy, |ui| {
            sheet_form_style(ui);
            super::inspector::field_row(ui, self.t("Name", "图名"), |ui| {
                if ui
                    .add_sized(
                        [ui.available_width(), 32.0],
                        egui::Button::new(&sheet.name).frame(false).truncate(),
                    )
                    .on_hover_text(format!("{} · {}", sheet.name, self.t("Rename…", "重命名…")))
                    .clicked()
                {
                    self.sheets.dialog = Some(Dialog::Name {
                        text: sheet.name.clone(),
                    });
                }
            });
            super::inspector::field_row(ui, self.t("Paper", "图幅"), |ui| {
                chrome::combo_box("paper-size")
                    .width(ui.available_width())
                    .selected_text(&paper)
                    .show_ui(ui, |ui| {
                        for choice in &sheet.paper_options {
                            chrome::combo_option(ui, &mut paper, choice.clone(), choice);
                        }
                    });
            });
            super::inspector::field_row(ui, self.t("Orientation", "方向"), |ui| {
                chrome::combo_box("paper-orientation")
                    .width(ui.available_width())
                    .selected_text(self.sheet_orientation(landscape))
                    .show_ui(ui, |ui| {
                        for value in [true, false] {
                            chrome::combo_option(
                                ui,
                                &mut landscape,
                                value,
                                self.sheet_orientation(value),
                            );
                        }
                    });
            });
            super::inspector::field_row(ui, self.t("Margin", "页边距"), |ui| {
                margin_finished = ui
                    .add(
                        egui::DragValue::new(&mut margin)
                            .range(0.0..=60.0)
                            .suffix(" mm")
                            .speed(0.1)
                            .update_while_editing(false),
                    )
                    .changed();
            });
            ui.add_space(8.0);
            sheet_checkbox(ui, &mut border, self.t("Show page border", "显示图纸边框"));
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

    fn sheet_orientation(&self, landscape: bool) -> &'static str {
        if landscape {
            self.t("Landscape", "横向")
        } else {
            self.t("Portrait", "纵向")
        }
    }

    fn sheet_summary(&mut self, ui: &mut Ui, sheet: &SheetSummary, wide: bool) {
        ui.add_space(if wide { 16.0 } else { 10.0 });
        ui.separator();
        ui.add_space(if wide { 9.0 } else { 6.0 });
        let mut paper = (sheet.paper.clone(), sheet.landscape);
        let id = ui.make_persistent_id(("sheet-summary", wide));
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, wide)
            .show_header(ui, |ui| {
                ui.heading(self.t("Sheet", "图纸"));
            })
            .body_unindented(|ui| {
                if wide {
                    ui.add_space(15.0);
                }
                sheet_form_style(ui);
                super::inspector::field_row(ui, self.t("Number", "图号"), |ui| {
                    let (number, _) = sheet.number_and_title();
                    ui.add_space(8.0);
                    ui.add(
                        egui::Label::new(if number.is_empty() { "—" } else { number }).truncate(),
                    )
                    .on_hover_text(&sheet.name);
                });
                super::inspector::field_row(ui, self.t("Paper", "图幅"), |ui| {
                    ui.add_enabled_ui(!self.busy, |ui| {
                        chrome::combo_box("paper-size-orientation")
                            .width(ui.available_width())
                            .selected_text(format!(
                                "{}   {}",
                                paper.0,
                                self.sheet_orientation(paper.1)
                            ))
                            .show_ui(ui, |ui| {
                                for size in &sheet.paper_options {
                                    for landscape in [true, false] {
                                        let label = format!(
                                            "{size}   {}",
                                            self.sheet_orientation(landscape)
                                        );
                                        chrome::combo_option(
                                            ui,
                                            &mut paper,
                                            (size.clone(), landscape),
                                            label,
                                        );
                                    }
                                }
                            });
                    });
                });
            });
        if paper.0 != sheet.paper || paper.1 != sheet.landscape {
            self.sheet_edit(
                ui.ctx(),
                "sheet_settings",
                json!({"paper":paper.0, "landscape":paper.1}),
            );
        }
    }

    fn sheet_view_properties(&mut self, ui: &mut Ui, sheet: &SheetSummary, wide: bool) {
        ui.heading(self.t("View properties", "视图属性"));
        ui.add_space(if wide { 23.0 } else { 11.0 });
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
            self.sheet_summary(ui, sheet, wide);
            return;
        }
        let Some(item) = selected else {
            ui.label(
                RichText::new(self.t("Select a view on this sheet.", "选择图纸中的视图。"))
                    .color(chrome::colors(ui).muted),
            );
            self.sheet_summary(ui, sheet, wide);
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
            sheet_form_style(ui);
            super::inspector::field_row(ui, self.t("Source", "来源"), |ui| {
                self.sheet_scene_choice(ui, "edit-view-source", &mut source, &item.source_label);
            });
            super::inspector::field_row(ui, self.t("Scale", "比例"), |ui| {
                ui.add_enabled_ui(!item.perspective, |ui| {
                    chrome::combo_box("sheet-view-scale")
                        .width(ui.available_width())
                        .selected_text(&item.scale_label)
                        .show_ui(ui, |ui| {
                            for (n, label) in &sheet.scales {
                                chrome::combo_option(ui, &mut scale, *n, label);
                            }
                            if chrome::menu_row(
                                ui,
                                self.t("Custom scale…", "自定义比例…"),
                                "",
                                false,
                                true,
                            )
                            .clicked()
                            {
                                custom = true;
                                ui.close();
                            }
                        });
                });
            });
            super::inspector::field_row(ui, self.t("Lines", "线型"), |ui| {
                let mono = self.t("Monochrome", "黑白");
                let by_layer = self.t("By layer", "按图层");
                chrome::combo_box("sheet-view-lines")
                    .width(ui.available_width())
                    .selected_text(if colours { by_layer } else { mono })
                    .show_ui(ui, |ui| {
                        chrome::combo_option(ui, &mut colours, false, mono);
                        chrome::combo_option(ui, &mut colours, true, by_layer);
                    });
            });
            super::inspector::field_row(ui, self.t("Rotation", "旋转"), |ui| {
                ui.add(
                    egui::DragValue::new(&mut rotation)
                        .range(-360.0..=360.0)
                        .suffix("°")
                        .update_while_editing(false),
                );
            });
            let narrow = chrome::narrow_workspace(chrome::layout_width(ui.ctx()));
            let mut position_fields = |ui: &mut Ui| {
                for (axis, label) in [
                    self.t("Position X", "水平位置"),
                    self.t("Position Y", "垂直位置"),
                ]
                .into_iter()
                .enumerate()
                {
                    super::inspector::field_row(ui, label, |ui| {
                        ui.add(
                            egui::DragValue::new(&mut origin[axis])
                                .range(0.0..=sheet.size[axis])
                                .clamp_existing_to_range(false)
                                .speed(0.1)
                                .suffix(" mm")
                                .update_while_editing(false),
                        );
                    });
                }
            };
            if !narrow {
                position_fields(ui);
            }
            ui.add_space(10.0);
            sheet_checkbox(
                ui,
                &mut annotations,
                self.t("Show model annotations", "显示模型标注"),
            );
            if narrow {
                ui.add_space(6.0);
                ui.separator();
                egui::CollapsingHeader::new(
                    RichText::new(self.t("Position", "位置")).font(chrome::medium(18.0)),
                )
                .id_salt("sheet-view-position")
                .show_unindented(ui, position_fields);
            }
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
        self.sheet_summary(ui, sheet, wide);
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
            .width(ui.available_width())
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
                    ui.spacing_mut().button_padding.x = 4.0;
                    if sheet_object_row(ui, text, selected, (ui.available_width() - 84.0).max(75.0))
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
                automatic: item.kind == "dimension" && item.text.is_empty(),
                measured: (item.kind == "dimension").then_some(item.measured),
                text: item.text,
                style: (item.kind == "text").then(|| item.text_style.unwrap_or_default()),
            });
        }
        if let Some(item) = self.sheets.selected()
            .filter(|item| item.kind == "dimension" && !item.hidden && !item.locked)
            .cloned()
            && ui.add_enabled(!self.busy, egui::Button::new(self.t("Continue Baseline", "继续基线标注"))).clicked()
        {
            self.sheets.tool(Tool::Baseline);
            self.sheets.first_point = Some((item.id, item.origin));
            self.sheets.notice = Some(self.t("Click the next dimension point. Esc cancels.", "单击下一个标注点，Esc 取消。").into());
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
        let body = canvas.shrink(if canvas.width() > 820.0 { 28.0 } else { 16.0 });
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
        let drew_preview = if let Some((key, preview)) = &self.sheets.preview
            && key.0 == self.sheets.revision
            && key.1 == sheet.id
            && key.2 == self.chinese
        {
            let paper_pixels = page.width() * ui.ctx().pixels_per_point();
            let texture = if paper_pixels < preview.full.size_vec2().x * 0.38 {
                &preview.compact
            } else {
                &preview.full
            };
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
        match self.sheets.dialog.as_ref() {
            Some(Dialog::Text { point, text, style }) => {
                let rect = Rect::from_min_size(
                    page.min + egui::vec2(point[0], point[1]) * page_scale,
                    egui::vec2(80.0, 8.0) * page_scale,
                );
                sheet_text_preview(&painter, rect, page_scale, text, style);
            }
            Some(Dialog::EditText {
                item,
                text,
                style: Some(style),
                ..
            }) => {
                if let Some(item) = sheet.items.iter().find(|row| row.id == *item) {
                    sheet_text_preview(
                        &painter,
                        item_rect(item, page, page_scale),
                        page_scale,
                        text,
                        style,
                    );
                }
            }
            _ => {}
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
            if response.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            } else if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
            self.sheets.pan += response.drag_delta();
            return;
        }
        if self.sheets.tool == Tool::Select {
            self.sheet_drag(ui, &response, sheet, page, page_scale, &painter);
        } else if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(match self.sheets.tool {
                Tool::Zoom if ui.input(|i| i.modifiers.shift) => egui::CursorIcon::ZoomOut,
                Tool::Zoom => egui::CursorIcon::ZoomIn,
                _ => egui::CursorIcon::Crosshair,
            });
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
                } else if let Some(frame) = self.sheets.measurement_frame(hit) {
                    self.sheets.first_point = Some((frame.id.clone(), point));
                } else {
                    self.sheets.notice = Some(
                        self.t("Choose a scaled view first.", "请先选择一个有比例的视图。")
                            .into(),
                    );
                }
            }
            Tool::Baseline => {
                if let Some((item, _)) = self.sheets.first_point.take() {
                    self.sheets.new_item = true;
                    self.sheets.tool(Tool::Select);
                    self.sheet_edit(ui.ctx(), "sheet_add_baseline", json!({"item":item,"point":point}));
                }
            }
            Tool::Text => {
                self.sheets.dialog = Some(Dialog::Text {
                    point,
                    text: String::new(),
                    style: TextStyle::default(),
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
        let hit = |point| sheet_drag_target(sheet, self.sheets.selected.as_deref(), page, scale, point);
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(press) = ui.input(|input| input.pointer.press_origin())
            && let Some((item, corner)) = hit(press)
        {
            self.sheets.selected = Some(item.id.clone());
            self.sheets.drag = Some(Drag { item: item.clone(), start: press, corner });
        } else if self.sheets.drag.is_none()
            && let Some((_, corner)) = response.hover_pos().and_then(hit)
        {
            ui.ctx().set_cursor_icon(sheet_drag_cursor(corner));
        }
        let Some(drag) = &self.sheets.drag else {
            return;
        };
        ui.ctx().set_cursor_icon(sheet_drag_cursor(drag.corner));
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
        let (title, placeholder, multiline, text, style, dimension) = match &mut dialog {
            Dialog::Text { text, style, .. } => (
                self.t("Sheet Text", "图纸文字"),
                self.t("Enter text…", "输入文字…"),
                true,
                text,
                Some(style),
                None,
            ),
            Dialog::EditText {
                automatic,
                text,
                style,
                measured,
                ..
            } => (
                if measured.is_some() {
                    self.t("Dimension text", "尺寸文字")
                } else {
                    self.t("Edit Sheet Text", "编辑图纸文字")
                },
                self.t("Enter text…", "输入文字…"),
                true,
                text,
                style.as_mut(),
                measured.as_deref().map(|value| (automatic, value)),
            ),
            Dialog::Scale { text, .. } => (
                self.t("Custom View Scale", "自定义视图比例"),
                "1:50",
                false,
                text,
                None,
                None,
            ),
            Dialog::Name { text } => (
                self.t("Rename Sheet", "重命名图纸"),
                "",
                false,
                text,
                None,
                None,
            ),
        };
        let mut add = false;
        let mut cancel = false;
        let modal = chrome::modal(ctx, "sheet-text", |ui| {
            ui.set_width(chrome::dialog_width(ctx, 396.0));
            chrome::dialog_title(ui, title);
            let mut automatic = false;
            if let Some((setting, value)) = dimension {
                ui.checkbox(
                    setting,
                    self.t("Automatically display measured value", "自动显示测量值"),
                );
                if *setting {
                    ui.label(RichText::new(value).color(chrome::colors(ui).muted));
                    automatic = true;
                }
            }
            let shortcut = if multiline && !automatic {
                let response = chrome::multiline_text(ui, text, placeholder);
                response.has_focus() && chrome::apply_multiline(ctx)
            } else if !multiline {
                ui.add(chrome::dialog_input(
                    egui::TextEdit::singleline(text).hint_text(placeholder),
                ));
                false
            } else {
                false
            };
            if let Some(style) = style {
                text_style_fields(ui, style, self.chinese);
            }
            if multiline && !automatic {
                ui.label(
                    RichText::new(self.t(
                        "Enter for a new line · Ctrl+Enter to apply",
                        "Enter 换行 · Ctrl+Enter 应用",
                    ))
                    .color(chrome::colors(ui).muted),
                );
            }
            chrome::dialog_actions(ui, |ui| {
                let valid = automatic || !text.trim().is_empty();
                add = (shortcut && valid)
                    || ui
                        .add_enabled(valid, chrome::dialog_primary(self.t("Apply", "应用")))
                        .clicked();
                cancel = ui
                    .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                    .clicked();
            });
        });
        if add {
            match dialog {
                Dialog::Text { point, text, style } => {
                    self.sheets.new_item = true;
                    self.sheets.tool(Tool::Select);
                    self.sheet_edit(
                        ctx,
                        "sheet_add_text",
                        json!({"text":text,"point":point,"text_style":style}),
                    );
                }
                Dialog::EditText {
                    item,
                    text,
                    automatic,
                    style,
                    ..
                } => {
                    let mut fields =
                        json!({"item":item,"text":if automatic { "" } else { text.trim() }});
                    if let Some(style) = style {
                        fields["text_style"] = json!(style);
                    }
                    self.sheet_edit(ctx, "sheet_edit_item", fields);
                }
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

fn text_style_fields(ui: &mut Ui, style: &mut TextStyle, chinese: bool) {
    let t = |en, zh| if chinese { zh } else { en };
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(t("Font", "字体"));
            let label = if style.family == "Source Han Sans SC" {
                t("Source Han Sans", "思源黑体")
            } else {
                &style.family
            }
            .to_owned();
            chrome::combo_box("sheet-text-font")
                .width((ui.available_width() - 99.0).max(85.0))
                .selected_text(label)
                .show_ui(ui, |ui| {
                    for (family, name) in [
                        ("Source Han Sans SC", t("Source Han Sans", "思源黑体")),
                        ("Sans Serif", t("Sans Serif", "无衬线")),
                        ("Serif", t("Serif", "衬线")),
                        ("Monospace", t("Monospace", "等宽")),
                    ] {
                        chrome::combo_option(ui, &mut style.family, family.to_owned(), name);
                    }
                });
        });
        ui.vertical(|ui| {
            ui.label(t("Size", "字号"));
            ui.add(
                egui::DragValue::new(&mut style.size_pt)
                    .range(4.0..=180.0)
                    .suffix(" pt"),
            );
        });
    });
    ui.horizontal_wrapped(|ui| {
        for (label, name, value) in [
            ("B", t("Bold", "粗体"), &mut style.bold),
            ("I", t("Italic", "斜体"), &mut style.italic),
            ("U", t("Underline", "下划线"), &mut style.underline),
        ] {
            if chrome::state_button(ui, label, *value)
                .on_hover_text(name)
                .clicked()
            {
                *value = !*value;
            }
        }
        ui.separator();
        for (key, label, name) in [
            ("left", "≡", t("Left", "左对齐")),
            ("center", "↔", t("Center", "居中")),
            ("right", "☰", t("Right", "右对齐")),
        ] {
            if ui
                .push_id(key, |ui| {
                    chrome::state_button(ui, label, style.align == key)
                        .on_hover_text(name)
                        .clicked()
                })
                .inner
            {
                style.align = key.to_owned();
            }
        }
    });
    let mut rgb = chrome::parse_color_hex(&style.color).unwrap_or([38, 35, 31]);
    super::inspector::field_row(ui, t("Text color", "文字颜色"), |ui| {
        if chrome::color_edit(ui, &mut rgb, None, t("Text color", "文字颜色"), chinese).changed()
        {
            style.color = chrome::color_hex(rgb);
        }
    });
}

fn sheet_text_preview(
    painter: &egui::Painter,
    rect: Rect,
    scale: f32,
    text: &str,
    style: &TextStyle,
) {
    if text.trim().is_empty() {
        return;
    }
    let [r, g, b] = chrome::parse_color_hex(&style.color).unwrap_or([38, 35, 31]);
    let color = Color32::from_rgb(r, g, b);
    let font = if style.bold {
        chrome::document_bold_family()
    } else if style.family == "Monospace" {
        egui::FontFamily::Monospace
    } else {
        egui::FontFamily::Proportional
    };
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = rect.width();
    job.halign = match style.align.as_str() {
        "center" => Align::Center,
        "right" => Align::Max,
        _ => Align::Min,
    };
    job.append(
        text,
        0.0,
        egui::TextFormat {
            font_id: FontId::new((style.size_pt * 25.4 / 72.0 * scale).max(6.0), font),
            color,
            italics: style.italic,
            underline: if style.underline {
                Stroke::new(1.0_f32, color)
            } else {
                Stroke::NONE
            },
            ..Default::default()
        },
    );
    let galley = painter.layout_job(job);
    let x = match style.align.as_str() {
        "center" => rect.center().x,
        "right" => rect.right(),
        _ => rect.left(),
    };
    let box_rect = Rect::from_min_size(
        rect.min,
        Vec2::new(rect.width(), galley.size().y.max(rect.height())),
    );
    painter.rect_filled(box_rect, 0.0, Color32::WHITE);
    painter.galley(egui::pos2(x, rect.top()), galley, color);
    selection_outline(painter, box_rect, true);
}

fn sheet_check_style(ui: &mut Ui, checked: bool) {
    ui.spacing_mut().icon_width = 15.0;
    ui.spacing_mut().icon_width_inner = 9.0;
    let colors = chrome::colors(ui);
    let field = &mut ui.visuals_mut().widgets.inactive;
    field.corner_radius = 0.into();
    field.bg_fill = if checked { colors.ink } else { colors.paper };
    field.bg_stroke = Stroke::new(1.0_f32, if checked { colors.ink } else { colors.muted });
    field.fg_stroke = Stroke::new(1.5_f32, colors.paper);
}

fn sheet_checkbox(ui: &mut Ui, value: &mut bool, label: &str) {
    ui.scope(|ui| {
        sheet_check_style(ui, *value);
        ui.checkbox(value, RichText::new(label).color(chrome::colors(ui).ink));
    });
}

fn sheet_form_style(ui: &mut Ui) {
    let wide = ui.available_width() > 300.0;
    let colors = chrome::colors(ui);
    let style = ui.style_mut();
    style.spacing.item_spacing = if wide {
        Vec2::new(15.0, 9.0)
    } else {
        Vec2::new(4.0, 3.0)
    };
    style.spacing.button_padding.x = 8.0;
    style.spacing.icon_spacing = 10.0;
    style.drag_value_text_style = egui::TextStyle::Body;
    let field = &mut style.visuals.widgets.inactive;
    field.weak_bg_fill = colors.panel;
    field.bg_fill = colors.panel;
    field.bg_stroke = Stroke::NONE;
}

fn sheet_object_row(ui: &mut Ui, label: &str, selected: bool, width: f32) -> egui::Response {
    let bg = ui.painter().add(egui::Shape::Noop);
    let response = ui.add_sized(
        [width, 36.0],
        egui::Button::new(label).frame(false).truncate(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, label)
    });
    ui.painter().set(
        bg,
        chrome::control_background(&response, response.rect, selected),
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

fn sheet_drag_cursor(corner: Option<[bool; 2]>) -> egui::CursorIcon {
    match corner {
        Some([x, y]) if x == y => egui::CursorIcon::ResizeNwSe,
        Some(_) => egui::CursorIcon::ResizeNeSw,
        None => egui::CursorIcon::Move,
    }
}

// Share the exact hit region for hover and press. A selected corner can
// extend beyond the frame and has priority over overlapping sheet items.
fn sheet_drag_target<'a>(
    sheet: &'a SheetSummary, selected: Option<&str>, page: Rect, scale: f32, point: Pos2,
) -> Option<(&'a SheetItem, Option<[bool; 2]>)> {
    if let Some(id) = selected
        && let Some(item) = sheet.items.iter().find(|i| i.id == id && !i.hidden && !i.locked && i.kind == "frame")
        && let Some((corner, _)) = corners(item_rect(item, page, scale))
            .into_iter()
            .find(|(_, p)| point.distance(*p) <= 8.0)
    {
        return Some((item, Some(corner)));
    }
    sheet.items.iter().rev()
        .find(|i| !i.hidden && !i.locked && item_rect(i, page, scale).contains(point))
        .map(|item| (item, None))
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

// A page is mostly paper. Sampling just one pixel per texel loses thin drawing
// lines. Preserve the darkest sample in each block when shrinking the page.
fn sheet_thumbnail([width, height]: [usize; 2], rgba: &[u8], limit: [usize; 2]) -> egui::ColorImage {
    let block = width.div_ceil(limit[0]).max(height.div_ceil(limit[1])).max(1);
    let size = [width.div_ceil(block), height.div_ceil(block)];
    let mut image = egui::ColorImage::filled(size, Color32::WHITE);
    for (y, row) in rgba.chunks_exact(width * 4).enumerate() {
        let offset = y / block * size[0];
        for (x, span) in row.chunks(block * 4).enumerate() {
            let pixel = &mut image.pixels[offset + x];
            let mut minimum = u16::from(pixel.r()) + u16::from(pixel.g()) + u16::from(pixel.b());
            for color in span.chunks_exact(4) {
                let value = u16::from(color[0]) + u16::from(color[1]) + u16::from(color[2]);
                if color[3] != 0 && value < minimum {
                    *pixel = Color32::from_rgb(color[0], color[1], color[2]);
                    minimum = value;
                }
            }
        }
    }
    image
}

#[cfg(test)]
mod tests {
    use super::{SheetSummary, Sheets};

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn sheet_set_requires_service_and_page_failure_clears_prior_success() {
        let ctx = super::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = super::Workbench::build(&cc, "native:".into()).unwrap();
        app.native = Some(Default::default());
        app.session = Some("project".into());
        app.sheets.notice = Some("Exported".into());
        app.export_print_set(&ctx);
        assert!(!app.sheets.exporting && app.sheets.notice.is_none() && app.error.is_some());

        // Simulate the document service failing before it can return a
        // complete set. No save dialog or successful export may follow.
        app.sheets.notice = Some("Exported".into());
        let receive = app.sheet_export_receiver(&ctx, "set.pdf".into(), super::Format::Pdf);
        receive(Err("page 2 failed".into()));
        app.poll_sheets(&ctx);
        assert_eq!(app.error.as_deref(), Some("page 2 failed"));
        assert!(!app.sheets.exporting && app.sheets.notice.is_none());
    }

    #[test]
    fn same_size_sheet_history_cancels_old_picks_drags_and_late_replies() {
        use super::{Context, Drag, Pos2, Reply, Tool, Workbench};

        let ctx = Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = Workbench::build(&cc, "native:".into()).unwrap();
        let mut sheet: SheetSummary = serde_json::from_value(serde_json::json!({
            "id":"sheet", "name":"A", "paper":"A3", "landscape":true,
            "margin":10, "size":[420,297], "border":true,
            "items":[{"id":"B","label":"B","kind":"frame","bounds":[5,5,80,40],
                "origin":[5,5],"hidden":false,"locked":false,"source":"camera-1"}],
            "paper_options":["A3"], "scales":[]
        })).unwrap();
        app.load_sheets(vec![sheet.clone()], true);
        app.open_sheets();
        app.sheets.selected = Some("B".into());
        let key = (app.sheets.revision, sheet.id.clone(), app.chinese);
        app.sheets.requested = Some(key.clone());
        app.sheets.set_previews.insert(sheet.id.clone(), None);
        app.sheets.tool(Tool::Dimension);
        app.sheets.first_point = Some(("B".into(), [10., 12.]));
        sheet.items[0].source = Some("camera-2".into());
        app.load_sheets(vec![sheet.clone()], false);
        assert!(app.sheets.tool == Tool::Select);
        assert!(app.sheets.first_point.is_none());
        assert_eq!(app.sheets.selected().unwrap().source.as_deref(), Some("camera-2"));
        app.sheets.requested = Some((app.sheets.revision, sheet.id.clone(), app.chinese));
        app.sheets.replies.0.send(Reply::Preview(key.clone(), Err("old".into()))).unwrap();
        app.sheets.replies.0.send(Reply::SetPreview(key, Err("old".into()))).unwrap();
        app.poll_sheets(&ctx);
        assert!(app.sheets.preview_error.is_none());
        assert!(app.sheets.set_previews.is_empty());
        app.sheets.drag = Some(Drag {
            item: sheet.items[0].clone(),
            start: Pos2::ZERO,
            corner: None,
        });
        sheet.items[0].source = Some("camera-1".into());
        app.load_sheets(vec![sheet.clone()], false);
        assert!(app.sheets.drag.is_none());
        assert_eq!(app.sheets.measurement_frame(None).unwrap().id, "B");
        let mut other = sheet.items[0].clone();
        other.id = "C".into();
        other.perspective = true;
        assert!(app.sheets.measurement_frame(Some(&other)).is_none());
        other.perspective = false;
        other.problem = Some("missing_scene".into());
        assert!(app.sheets.measurement_frame(Some(&other)).is_none());
        sheet.items[0].hidden = true;
        app.load_sheets(vec![sheet], false);
        assert!(app.sheets.measurement_frame(None).is_none());
    }

    #[test]
    fn sheet_thumbnail_preserves_single_pixel_lines() {
        let mut rgba = vec![255; 420 * 297 * 4];
        for row in rgba.chunks_exact_mut(420 * 4) {
            row[12..15].fill(0);
        }
        let image = super::sheet_thumbnail([420, 297], &rgba, [172, 136]);
        assert_eq!(image.size, [140, 99]);
        assert!(image.pixels.chunks_exact(140).all(|row| row[1] == super::Color32::BLACK && row[0] == super::Color32::WHITE));
    }

    #[test]
    fn sheet_tabs_use_title_block_numbers_without_duplicating_legacy_names() {
        let mut sheet: SheetSummary = serde_json::from_value(serde_json::json!({
            "id": "a", "name": "A-01", "paper": "A3", "landscape": true,
            "margin": 10.0, "size": [420, 297], "border": true,
            "items": [], "paper_options": ["A3"], "scales": []
        }))
        .unwrap();
        assert_eq!(sheet.number_and_title(), ("A-01", ""));
        assert_eq!(sheet.tab_label(), "A-01");
        sheet.name = "A-01 平面与立面".into();
        assert_eq!(sheet.number_and_title(), ("A-01", "平面与立面"));
        sheet.number = Some("A-01".into());
        assert_eq!(sheet.tab_label(), "A-01   平面与立面");
        sheet.name = "Ground floor".into();
        assert_eq!(sheet.tab_label(), "A-01   Ground floor");
        sheet.number = Some(String::new());
        assert_eq!(sheet.number_and_title(), ("", "Ground floor"));
        assert_eq!(sheet.tab_label(), "Ground floor");
    }

    #[test]
    fn save_as_expires_title_block_previews_only_when_the_name_changes() {
        let mut sheets = Sheets::default();
        let key = (sheets.revision, String::from("sheet-1"), false);
        sheets.requested = Some(key.clone());
        sheets.set_previews.insert(key.1.clone(), None);
        sheets.document_saved("A.fm", "A.fm");
        assert_eq!(sheets.requested.as_ref(), Some(&key));
        assert!(!sheets.set_previews.is_empty());
        sheets.document_saved("A.fm", "B.fm");
        assert_ne!(sheets.revision, key.0);
        assert!(sheets.requested.is_none());
        assert!(sheets.set_previews.is_empty());
    }

    #[test]
    fn same_sheet_edit_drops_rendered_pixels_before_any_new_reply() {
        use eframe::egui;

        let mut sheets = Sheets::default();
        let id = String::from("sheet-1");
        sheets.select_sheet(id.clone());
        let key = (sheets.revision, id.clone(), false);
        let texture = egui::Context::default().load_texture(
            "previous-sheet",
            egui::ColorImage::filled([1, 1], egui::Color32::BLACK),
            egui::TextureOptions::LINEAR,
        );
        sheets.requested = Some(key.clone());
        sheets.preview = Some((
            key,
            super::SheetPreview {
                full: texture.clone(),
                compact: texture,
            },
        ));
        sheets.invalidate_preview();
        assert_eq!(sheets.sheet.as_ref(), Some(&id));
        assert!(sheets.preview.is_none());
        assert!(sheets.requested.is_none());
    }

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
