use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
};

use eframe::egui::{self, Align, Align2, Context, FontId, Key, Layout, Rect, RichText, Ui, Vec2};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Workbench;
use crate::{
    api::{self, Request},
    chrome,
};

#[derive(Clone, Deserialize)]
struct Extension {
    id: String,
    name: String,
    summary: String,
    version: String,
    author: String,
    source: Option<String>,
    bundled: bool,
    reviewed: bool,
    installed: bool,
    manual: bool,
    enabled: bool,
    update: bool,
    available: bool,
}

#[derive(Deserialize)]
struct Source {
    kind: String,
    location: String,
    name: String,
}

#[derive(Deserialize)]
struct Snapshot {
    items: Vec<Extension>,
    sources: Vec<Source>,
    errors: Vec<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Reply {
    Snapshot(Snapshot),
    Folder { folder: PathBuf },
}

enum ExtensionEvent {
    Reply(Result<Reply, String>),
    SourceFolder(Option<PathBuf>),
}

pub(super) struct Extensions {
    open: bool,
    installed: bool,
    showing_sources: bool,
    search: String,
    selection: Option<String>,
    confirm: Option<Extension>,
    snapshot: Option<Snapshot>,
    waiting: bool,
    error: Option<String>,
    new_url: String,
    events: (Sender<ExtensionEvent>, Receiver<ExtensionEvent>),
}

impl Default for Extensions {
    fn default() -> Self {
        Self {
            open: false,
            installed: true,
            showing_sources: false,
            search: String::new(),
            selection: None,
            confirm: None,
            snapshot: None,
            waiting: false,
            error: None,
            new_url: String::new(),
            events: mpsc::channel(),
        }
    }
}

impl Workbench {
    pub(super) fn extensions_modal(&self) -> bool {
        self.extensions.open
    }

    pub(super) fn open_extensions(&mut self, ctx: &Context) {
        self.extensions.open = true;
        self.extensions.showing_sources = false;
        self.extensions.confirm = None;
        self.query_extensions(ctx, None);
    }

    fn query_extensions(&mut self, ctx: &Context, action: Option<Value>) {
        if self.extensions.waiting {
            return;
        }
        self.extensions.waiting = true;
        self.extensions.error = None;
        let url = format!(
            "{}/api/extensions?language={}",
            self.endpoint,
            self.t("en", "zh")
        );
        let request = action.map_or_else(
            || Request::get(url.clone()),
            |action| api::json_request(url.clone(), action),
        );
        let tx = self.extensions.events.0.clone();
        let ctx = ctx.clone();
        api::fetch(request, move |result| {
            let reply = result.and_then(|bytes| {
                serde_json::from_slice(&bytes).map_err(|error| error.to_string())
            });
            if tx.send(ExtensionEvent::Reply(reply)).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    pub(super) fn poll_extensions(&mut self, ctx: &Context) {
        while let Ok(event) = self.extensions.events.1.try_recv() {
            self.extensions.waiting = false;
            match event {
                ExtensionEvent::Reply(Ok(Reply::Snapshot(snapshot))) => {
                    self.extensions.snapshot = Some(snapshot);
                }
                ExtensionEvent::Reply(Ok(Reply::Folder { folder })) => {
                    if let Err(error) = open_extension_folder(folder) {
                        self.extensions.error = Some(error.to_string());
                    }
                }
                ExtensionEvent::Reply(Err(error)) => self.extensions.error = Some(error),
                ExtensionEvent::SourceFolder(Some(folder)) => {
                    self.query_extensions(
                        ctx,
                        Some(json!({"op":"source_add", "kind":"folder", "location":folder})),
                    );
                }
                ExtensionEvent::SourceFolder(None) => {}
            }
        }
    }

    fn extension_folder_picker(&mut self, ctx: &Context) {
        self.extensions.waiting = true;
        let tx = self.extensions.events.0.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let selected = api::system_file_dialog()
                .and_then(|dialog| pollster::block_on(dialog.pick_folder()))
                .map(|folder| folder.path().to_owned());
            if tx.send(ExtensionEvent::SourceFolder(selected)).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    pub(super) fn extension_dialog(&mut self, ctx: &Context) {
        if !self.extensions.open {
            return;
        }
        let mut close = ctx.input(|input| input.key_pressed(Key::Escape));
        let mut action = None;
        let mut choose_folder = false;
        chrome::modal(ctx, "extensions", |ui| {
            let width = chrome::dialog_width(ctx, 820.0);
            ui.set_width(width);
            ui.horizontal(|ui| {
                let title = if self.extensions.showing_sources {
                    self.t("Extension Sources", "扩展来源")
                } else {
                    self.t("Extension Manager", "扩展管理")
                };
                ui.heading(title);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close |= self
                        .icon_button(ui, "window_close", self.t("Close", "关闭"), true)
                        .clicked();
                });
            });
            ui.add_space(9.0);
            ui.separator();
            if let Some(item) = self.extensions.confirm.clone() {
                if self.confirm_extension_removal(ui, &item, &mut action) {
                    close = false;
                }
            } else if self.extensions.showing_sources {
                self.extension_sources(ui, &mut action, &mut choose_folder);
            } else {
                self.extension_catalog(ui, width, &mut action);
            }
            if let Some(error) = &self.extensions.error {
                ui.label(RichText::new(error).color(chrome::colors(ui).error));
            }
            if self.extensions.waiting {
                ui.spinner();
            }
            ui.separator();
            ui.allocate_ui_with_layout(
                Vec2::new(width, 42.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    let link = if self.extensions.showing_sources {
                        self.t("Back to Extensions", "返回扩展")
                    } else {
                        self.t("Extension Sources…", "扩展来源…")
                    };
                    if self.extensions.confirm.is_none()
                        && ui
                            .add_enabled(!self.extensions.waiting, chrome::dialog_secondary(link))
                            .clicked()
                    {
                        self.extensions.showing_sources = !self.extensions.showing_sources;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close |= ui
                            .add(chrome::dialog_primary(self.t("Close", "关闭")))
                            .clicked();
                    });
                },
            );
        });
        if close {
            if self.extensions.confirm.take().is_none() {
                self.extensions.open = false;
            }
        }
        if choose_folder {
            self.extension_folder_picker(ctx);
        }
        if let Some(action) = action {
            self.query_extensions(ctx, Some(action));
        }
    }

    fn confirm_extension_removal(
        &mut self,
        ui: &mut Ui,
        item: &Extension,
        action: &mut Option<Value>,
    ) -> bool {
        ui.label(
            RichText::new(self.t("Uninstall Extension", "卸载扩展"))
                .strong()
                .size(18.0),
        );
        ui.label(&item.name);
        ui.label(if item.manual {
            self.t(
                "The manually installed copy will be set aside in the extensions folder.",
                "手动安装的副本将移到扩展文件夹中的备份位置。",
            )
        } else {
            self.t(
                "The managed extension files will be removed.",
                "已管理的扩展文件将被移除。",
            )
        });
        let mut handled = false;
        chrome::dialog_footer(ui, |ui| {
            if ui
                .add(chrome::dialog_primary(self.t("Uninstall", "卸载")))
                .clicked()
            {
                *action = Some(json!({"op":"uninstall", "id":item.id}));
                self.extensions.confirm = None;
                handled = true;
            }
            if ui
                .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                .clicked()
            {
                self.extensions.confirm = None;
                handled = true;
            }
        });
        handled
    }

    fn extension_catalog(&mut self, ui: &mut Ui, width: f32, action: &mut Option<Value>) {
        ui.allocate_ui_with_layout(
            Vec2::new(width, 41.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                for (installed, text) in [
                    (false, self.t("Browse", "浏览")),
                    (true, self.t("Installed", "已安装")),
                ] {
                    let active = self.extensions.installed == installed;
                    if extension_row(ui, Vec2::new(100.0, 39.0), text, "", active) {
                        self.extensions.installed = installed;
                        self.extensions.selection = None;
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.extensions.search)
                            .hint_text(if self.chinese {
                                "搜索扩展…"
                            } else {
                                "Search extensions…"
                            })
                            .desired_width((width * 0.36).min(282.0)),
                    );
                });
            },
        );
        ui.separator();
        let query = self.extensions.search.trim().to_lowercase();
        let items = self
            .extensions
            .snapshot
            .as_ref()
            .map(|snapshot| {
                snapshot
                    .items
                    .iter()
                    .filter(|item| {
                        (!self.extensions.installed || item.installed)
                            && (item.name.to_lowercase().contains(&query)
                                || item.summary.to_lowercase().contains(&query))
                    })
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let selection = self
            .extensions
            .selection
            .as_ref()
            .and_then(|id| items.iter().find(|item| &item.id == id))
            .or_else(|| items.first())
            .cloned();
        let height = (ui.ctx().content_rect().height() - 235.0).clamp(170.0, 350.0);
        ui.horizontal_top(|ui| {
            let left = width * 0.50 - 9.0;
            ui.allocate_ui_with_layout(
                Vec2::new(left, height),
                Layout::top_down(Align::Min),
                |ui| {
                    if items.is_empty() && !self.extensions.waiting {
                        ui.label(
                            RichText::new(
                                self.t("No extensions to display.", "没有可显示的扩展。"),
                            )
                            .color(chrome::colors(ui).muted),
                        );
                    }
                    egui::ScrollArea::vertical()
                        .max_height(height)
                        .id_salt("extension-list")
                        .show(ui, |ui| {
                            for item in &items {
                                let active = selection
                                    .as_ref()
                                    .is_some_and(|selected| selected.id == item.id);
                                let status = if !item.installed {
                                    ""
                                } else if item.enabled {
                                    self.t("Enabled", "已启用")
                                } else {
                                    self.t("Disabled", "已停用")
                                };
                                if extension_row(
                                    ui,
                                    Vec2::new(left - 12.0, 40.0),
                                    &item.name,
                                    status,
                                    active,
                                ) {
                                    self.extensions.selection = Some(item.id.clone());
                                }
                                ui.separator();
                            }
                        });
                },
            );
            let (_, line) = ui.allocate_space(Vec2::new(1.0, height));
            ui.painter().rect_filled(line, 0, chrome::colors(ui).line);
            ui.allocate_ui_with_layout(
                Vec2::new(width - left - 24.0, height),
                Layout::top_down(Align::Min),
                |ui| {
                    if let Some(item) = &selection {
                        self.extension_details(ui, item, action);
                    }
                    if !self.extensions.installed {
                        ui.add_space(9.0);
                        if ui
                            .add_enabled(
                                !self.extensions.waiting,
                                egui::Button::new(self.t("Refresh Catalog", "刷新目录")),
                            )
                            .clicked()
                        {
                            *action = Some(json!({"op":"refresh"}));
                        }
                    }
                },
            );
        });
        if let Some(snapshot) = &self.extensions.snapshot {
            for error in snapshot.errors.iter().take(2) {
                ui.add(egui::Label::new(RichText::new(error).color(chrome::colors(ui).muted)).truncate());
            }
        }
    }

    fn extension_details(&mut self, ui: &mut Ui, item: &Extension, action: &mut Option<Value>) {
        ui.heading(&item.name);
        if !item.summary.is_empty() {
            ui.label(&item.summary);
        }
        ui.add_space(9.0);
        ui.separator();
        egui::Grid::new("extension-metadata")
            .spacing([16.0, 9.0])
            .show(ui, |ui| {
                ui.label(self.t("Source", "来源"));
                let source = if item.manual {
                    self.t("Manually installed", "手动安装")
                } else if item.bundled {
                    self.t("Included with FORMO", "FORMO 内置")
                } else {
                    item.source
                        .as_deref()
                        .unwrap_or(self.t("FORMO Catalog", "FORMO 目录"))
                };
                ui.label(source);
                ui.end_row();
                if !item.author.is_empty() {
                    ui.label(self.t("Author", "作者"));
                    ui.label(&item.author);
                    ui.end_row();
                }
                if !item.version.is_empty() {
                    ui.label(self.t("Version", "版本"));
                    ui.label(&item.version);
                    ui.end_row();
                }
                if item.reviewed {
                    ui.label(self.t("Review", "审核"));
                    ui.label(self.t("Reviewed", "已审核"));
                    ui.end_row();
                }
            });
        ui.add_space(8.0);
        ui.separator();
        let enabled = !self.extensions.waiting;
        ui.horizontal_wrapped(|ui| {
            if item.installed && !item.manual {
                let (op, text) = if item.enabled {
                    ("disable", self.t("Disable", "停用"))
                } else {
                    ("enable", self.t("Enable", "启用"))
                };
                if ui.add_enabled(enabled, egui::Button::new(text)).clicked() {
                    *action = Some(json!({"op":op, "id":item.id}));
                }
            }
            if item.installed
                && ui
                    .add_enabled(enabled, egui::Button::new(self.t("Uninstall", "卸载")))
                    .clicked()
            {
                self.extensions.confirm = Some(item.clone());
            }
            if (!item.installed || item.update) && item.available {
                let label = if item.installed {
                    self.t("Update", "更新")
                } else {
                    self.t("Install", "安装")
                };
                if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                    *action = Some(json!({"op":"install", "id":item.id}));
                }
            }
            if ui
                .add_enabled(
                    enabled,
                    egui::Button::new(self.t("Open Extensions Folder", "查看扩展文件夹"))
                        .frame(false),
                )
                .clicked()
            {
                *action = Some(json!({"op":"folder"}));
            }
        });
        ui.add_space(7.0);
        ui.label(
            RichText::new(self.t(
                "FORMO Qt loads enabled extensions at startup.",
                "FORMO Qt 启动时加载已启用的扩展。",
            ))
            .color(chrome::colors(ui).muted),
        );
    }

    fn extension_sources(
        &mut self,
        ui: &mut Ui,
        action: &mut Option<Value>,
        choose_folder: &mut bool,
    ) {
        ui.label(self.t("FORMO Catalog", "FORMO 目录"));
        ui.separator();
        let enabled = !self.extensions.waiting;
        if let Some(snapshot) = &self.extensions.snapshot {
            egui::ScrollArea::vertical().max_height(205.0).show(ui, |ui| for source in &snapshot.sources {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&source.name).strong()).on_hover_text(&source.location);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add_enabled(enabled, egui::Button::new(self.t("Remove Source", "移除来源"))).clicked() {
                            *action = Some(json!({"op":"source_remove", "kind":source.kind, "location":source.location}));
                        }
                    });
                });
            });
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.extensions.new_url)
                .hint_text(if self.chinese { "HTTPS 目录地址" } else { "HTTPS catalog URL" })
                .desired_width((ui.available_width() - 235.0).clamp(150.0, 380.0)));
            if ui.add_enabled(enabled && !self.extensions.new_url.trim().is_empty(),
                egui::Button::new(self.t("Add Catalog", "添加目录"))).clicked() {
                *action = Some(json!({"op":"source_add", "kind":"catalog", "location":self.extensions.new_url.trim()}));
                self.extensions.new_url.clear();
            }
            *choose_folder = ui.add_enabled(enabled, egui::Button::new(self.t("Add Folder…", "添加文件夹…"))).clicked();
        });
    }
}

fn extension_row(ui: &mut Ui, size: Vec2, text: &str, status: &str, active: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, active, text)
    });
    if active {
        chrome::accent(ui.painter(), rect);
    } else if response.hovered() {
        ui.painter().rect_filled(rect, 0, chrome::colors(ui).line.gamma_multiply(0.5));
    }
    let font = FontId::proportional(16.0);
    let inner = rect.shrink2(Vec2::new(12.0, 0.0));
    let measured = ui.painter().text(
        inner.right_center(),
        Align2::RIGHT_CENTER,
        status,
        font.clone(),
        chrome::colors(ui).muted,
    );
    let title = if status.is_empty() {
        inner
    } else {
        Rect::from_min_max(inner.min, egui::pos2(measured.left(), inner.bottom()))
    };
    ui.painter().with_clip_rect(title).text(
        title.left_center(),
        Align2::LEFT_CENTER,
        text,
        font,
        chrome::colors(ui).ink,
    );
    response.clicked()
}

fn open_extension_folder(path: PathBuf) -> std::io::Result<()> {
    let program = if cfg!(windows) {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program)
        .arg(path)
        .spawn()
        .map(|_| ())
}
