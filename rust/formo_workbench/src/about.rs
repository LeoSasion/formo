use std::{sync::mpsc, time::Duration};

use eframe::egui::{self, Align, Context, FontId, Layout, RichText, Ui};
use serde::Deserialize;

use super::Workbench;
use crate::{api, chrome};

#[cfg(not(feature = "standalone"))]
const VERSION_SOURCE: &str = include_str!("../../../core/version.py");
// The desktop build must be possible from a checkout without the Qt host.
const APP_NAME: &str = "FORMO · 方墨";
const COPYRIGHT: &str = "Copyright © 2026 Marco Sumari Tellez and IngeTrazo contributors.";
const STANDALONE_VERSION: &str = include_str!("../../standalone-version.txt");
const STANDALONE_DOCS: &str = "https://github.com/LeoSasion/formo/blob/main/docs/rust-standalone.md";
const STANDALONE_RELEASE: &str = "https://github.com/LeoSasion/formo/blob/main/docs/standalone-release.txt";

#[cfg(not(feature = "standalone"))]
fn constant(source: &'static str, key: &str) -> &'static str {
    source
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(" = ")?;
            (name == key).then(|| value.trim_matches('"'))
        })
        .expect("FORMO shared identity constant")
}

#[cfg(feature = "standalone")]
fn service_version() -> &'static str {
    // An explicitly connected service supplies its own version on reply.
    "—"
}

#[cfg(not(feature = "standalone"))]
fn service_version() -> &'static str {
    constant(VERSION_SOURCE, "__version__")
}

#[derive(Default, Deserialize)]
struct Runtime {
    engine: String,
    qt: String,
    pyside: String,
    python: String,
    #[serde(default)]
    os: String,
    #[serde(default)]
    build: String,
}

#[derive(Deserialize)]
struct Identity {
    version: String,
    docs: String,
    releases: String,
    copyright: String,
    update_available: bool,
    runtime: Runtime,
}

#[derive(Deserialize)]
struct Update {
    state: String,
    version: Option<String>,
    date: Option<String>,
    notes: Option<String>,
    url: Option<String>,
    error: Option<String>,
}

enum Reply {
    Identity(Result<Identity, String>),
    Update(Result<Update, String>),
}

pub(super) struct About {
    open: bool,
    updates: bool,
    identity: Option<Identity>,
    identity_requested: bool,
    backend: String,
    adapter: String,
    update: Option<Result<Update, String>>,
    update_pending: bool,
    next_poll: f64,
    copied_until: f64,
    events: (mpsc::Sender<Reply>, mpsc::Receiver<Reply>),
}

impl About {
    pub(super) fn new(render: Option<&eframe::egui_wgpu::RenderState>) -> Self {
        let adapter = render.map(|render| render.adapter.get_info());
        let backend = adapter.as_ref().map(|info| format!("{:?}", info.backend));
        let backend = match backend.as_deref() {
            Some("Dx12") => "DX12",
            Some("BrowserWebGpu") => "WebGPU",
            Some("Gl") if cfg!(target_arch = "wasm32") => "WebGL2",
            Some("Gl") => "OpenGL",
            Some(name) => name,
            None => "",
        }
        .to_owned();
        Self {
            open: false,
            updates: false,
            identity: None,
            identity_requested: false,
            backend,
            adapter: adapter.map(|info| info.name).unwrap_or_default(),
            update: None,
            update_pending: false,
            next_poll: 0.0,
            copied_until: 0.0,
            events: mpsc::channel(),
        }
    }

    fn version(&self, native: bool) -> &str {
        if native {
            return STANDALONE_VERSION.trim();
        }
        self.identity
            .as_ref()
            .map_or(service_version(), |info| {
                &info.version
            })
    }

    fn docs(&self, native: bool) -> &str {
        if native {
            return STANDALONE_DOCS;
        }
        self.identity
            .as_ref()
            .map_or("https://ingetrazo-docs.pages.dev/", |info| &info.docs)
    }

    fn releases(&self, native: bool) -> String {
        if native {
            return STANDALONE_RELEASE.to_owned();
        }
        self.identity
            .as_ref()
            .map(|info| info.releases.clone())
            .unwrap_or_else(|| "https://github.com/ingelibre/ingetrazo/releases".to_owned())
    }

    fn request<T: serde::de::DeserializeOwned>(
        &self,
        ctx: &Context,
        request: api::Request,
        reply: impl FnOnce(Result<T, String>) -> Reply + Send + 'static,
    ) {
        let send = self.events.0.clone();
        let ctx = ctx.clone();
        api::fetch(request, move |result| {
            let _ = send.send(reply(result.and_then(super::delivery::decode)));
            ctx.request_repaint();
        });
    }
}

impl Workbench {
    pub(super) fn about_modal(&self) -> bool {
        self.about.open
    }

    pub(super) fn open_about(&mut self, ctx: &Context) {
        self.about.open = true;
        self.about.updates = false;
        self.about.copied_until = 0.0;
        self.read_about(ctx);
    }

    fn read_about(&mut self, ctx: &Context) {
        if self.is_native() {
            return;
        }
        if self.about.identity.is_none() && !self.about.identity_requested {
            self.about.identity_requested = true;
            self.about.request(
                ctx,
                api::Request::get(format!("{}/api/about", self.endpoint)),
                Reply::Identity,
            );
        }
    }

    pub(super) fn open_documentation(&self, ctx: &Context) {
        ctx.open_url(egui::OpenUrl::new_tab(self.about.docs(self.is_native())));
    }

    pub(super) fn open_release_notes(&self, ctx: &Context) {
        ctx.open_url(egui::OpenUrl::new_tab(self.about.releases(self.is_native())));
    }

    pub(super) fn about_dialog(&mut self, ctx: &Context) {
        let time = ctx.input(|input| input.time);
        while let Ok(reply) = self.about.events.1.try_recv() {
            match reply {
                Reply::Identity(result) => {
                    self.about.identity_requested = false;
                    self.about.identity = result.ok();
                }
                Reply::Update(result) => {
                    self.about.update_pending = false;
                    self.about.update = Some(result);
                    self.about.next_poll = time + 0.45;
                }
            }
        }
        if !self.about.open {
            return;
        }
        let checking = self.about.update.as_ref().is_some_and(|result| {
            result
                .as_ref()
                .is_ok_and(|update| update.state == "checking")
        });
        if checking && !self.about.update_pending {
            if time >= self.about.next_poll {
                self.about.update_pending = true;
                self.about.request(
                    ctx,
                    api::Request::get(format!("{}/api/about-update", self.endpoint)),
                    Reply::Update,
                );
            } else {
                ctx.request_repaint_after(Duration::from_secs_f64(self.about.next_poll - time));
            }
        }
        let mut close = false;
        let response = chrome::modal(ctx, "about formo", |ui| {
            ui.set_width(chrome::dialog_width(ctx, 540.0));
            ui.horizontal(|ui| {
                ui.heading(self.t("About FORMO", "关于 FORMO"));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close |= self
                        .icon_button(ui, "window_close", self.t("Close", "关闭"), true)
                        .clicked();
                });
            });
            ui.label(
                RichText::new(APP_NAME)
                    .font(FontId::new(31.0, chrome::brand_family())),
            );
            #[cfg(not(target_arch = "wasm32"))]
            ui.horizontal(|ui| {
                for (show_updates, title) in [
                    (false, self.t("Version", "版本")),
                    (true, self.t("Updates", "更新")),
                ] {
                    if show_updates && self.is_native() {
                        continue;
                    }
                    let (rect, response) =
                        ui.allocate_exact_size(egui::vec2(104.0, 36.0), egui::Sense::click());
                    let selected = self.about.updates == show_updates;
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, title)
                    });
                    ui.painter().add(chrome::horizontal_control_background(&response, rect, selected));
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        title,
                        FontId::proportional(14.0),
                        chrome::colors(ui).ink,
                    );
                    if response.clicked() {
                        self.about.updates = show_updates;
                    }
                }
            });
            ui.separator();
            if self.about.updates {
                self.about_update_page(ui, checking);
            } else {
                self.about_version_page(ui);
            }
            chrome::dialog_footer(ui, |ui| {
                close |= ui
                    .add(chrome::dialog_primary(self.t("Close", "关闭")))
                    .clicked();
                let copied = time < self.about.copied_until;
                let label = if copied {
                    self.t("Copied", "已复制")
                } else {
                    self.t("Copy diagnostics", "复制诊断信息")
                };
                if ui.add(chrome::dialog_secondary(label)).clicked() {
                    ctx.copy_text(self.about_diagnostics(ctx));
                    self.about.copied_until = time + 1.5;
                    ctx.request_repaint_after(Duration::from_millis(1500));
                }
            });
        });
        if close || response.should_close() {
            self.about.open = false;
        }
    }

    fn about_version_page(&self, ui: &mut Ui) {
        ui.label(RichText::new(self.t("Version", "版本")).strong());
        for (label, value) in [
            (self.t("Project version", "项目版本"), self.about.version(self.is_native())),
            (self.t("Client", "客户端"), self.about_client()),
            (
                self.t("Graphics backend", "图形后端"),
                self.about.backend.as_str(),
            ),
            (self.t("Graphics adapter", "图形适配器"), self.about.adapter.as_str()),
        ] {
            super::inspector::field_row(ui, label, |ui| {
                ui.label(value);
            });
        }
        ui.separator();
        ui.label(RichText::new(self.t("Resources", "资源")).strong());
        ui.horizontal_wrapped(|ui| {
            if ui.link(self.t("Documentation", "文档")).clicked() {
                self.open_documentation(ui.ctx());
            }
            if ui.link(self.t("Release Notes", "更新说明")).clicked() {
                self.open_release_notes(ui.ctx());
            }
        });
        ui.label(
            RichText::new("GPL-3.0-or-later")
                .color(chrome::colors(ui).muted)
                .size(14.0),
        );
        let copyright = self
            .about
            .identity
            .as_ref()
            .map_or(COPYRIGHT, |info| {
                &info.copyright
            });
        ui.label(RichText::new(copyright).color(chrome::colors(ui).muted).size(13.0));
    }

    fn about_update_page(&mut self, ui: &mut Ui, checking: bool) {
        let configured = self
            .about
            .identity
            .as_ref()
            .is_some_and(|about| about.update_available);
        if configured {
            if ui
                .add_enabled(
                    !checking && !self.about.update_pending,
                    egui::Button::new(self.t("Check for updates", "检查更新")),
                )
                .clicked()
            {
                self.about.update_pending = true;
                self.about.update = None;
                self.about.request(
                    ui.ctx(),
                    api::json_request(
                        format!("{}/api/about-update", self.endpoint),
                        serde_json::json!({}),
                    ),
                    Reply::Update,
                );
            }
        } else {
            ui.label(self.t(
                "This installation has no configured update check.",
                "此安装未配置更新检查。",
            ));
        }
        if checking || self.about.update_pending {
            ui.spinner();
        }
        match self.about.update.as_ref() {
            Some(Ok(update)) => match update.state.as_str() {
                "available" => {
                    let version = update.version.as_deref().unwrap_or_default();
                    ui.label(
                        RichText::new(format!(
                            "{} {version}",
                            self.t("Available version", "可用版本")
                        ))
                        .strong(),
                    );
                    if let Some(date) = &update.date {
                        ui.label(date);
                    }
                    if let Some(notes) = &update.notes {
                        egui::ScrollArea::vertical()
                            .max_height(166.0)
                            .show(ui, |ui| ui.label(notes));
                    }
                    if let Some(url) = &update.url {
                        ui.hyperlink_to(self.t("Open release", "打开发布页"), url);
                    }
                }
                "current" => {
                    ui.label(self.t("You have the latest version.", "已是最新版本。"));
                }
                "failed" => {
                    ui.colored_label(
                        chrome::colors(ui).marker,
                        update.error.as_deref().unwrap_or("Update check failed"),
                    );
                }
                _ => {}
            },
            Some(Err(error)) => {
                ui.colored_label(chrome::colors(ui).marker, error);
            }
            None => {}
        }
        if ui.link(self.t("Release Notes", "更新说明")).clicked() {
            self.open_release_notes(ui.ctx());
        }
    }

    fn about_client(&self) -> &'static str {
        if self.is_native() {
            self.t("Rust standalone", "Rust 独立桌面版")
        } else if cfg!(target_arch = "wasm32") {
            self.t("Rust Web", "Rust 网页端")
        } else {
            self.t("Rust desktop", "Rust 桌面端")
        }
    }

    fn about_diagnostics(&self, ctx: &Context) -> String {
        let mut lines = vec![
            format!(
                "FORMO {} (Workbench {})",
                self.about.version(self.is_native()),
                env!("CARGO_PKG_VERSION")
            ),
            format!(
                "Client: {} / {}",
                if cfg!(target_arch = "wasm32") {
                    "Web"
                } else {
                    std::env::consts::OS
                },
                std::env::consts::ARCH
            ),
            format!("Graphics backend: {}", self.about.backend),
            format!("Graphics adapter: {}", self.about.adapter),
            format!("Language: {}", if self.chinese { "zh-CN" } else { "en" }),
        ];
        if self.is_native() {
            lines.push("Modeling engine: formo_core (in-process)".into());
        } else if let Some(info) = &self.about.identity {
            let runtime = &info.runtime;
            lines.extend([
                format!("Modeling engine: {}", runtime.engine),
                format!(
                    "Modeling service: Python {}, Qt {}, PySide6 {}",
                    runtime.python, runtime.qt, runtime.pyside
                ),
            ]);
            if !runtime.os.is_empty() {
                lines.push(format!("OS: {} ({})", runtime.os, runtime.build));
            }
        }
        let screen = ctx.content_rect().size();
        lines.push(format!(
            "Viewport: {:.0}×{:.0} @ {}x",
            screen.x,
            screen.y,
            ctx.pixels_per_point()
        ));
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standalone_identity_is_independent_of_the_legacy_service() {
        let about = About::new(None);
        assert_eq!(about.version(true), concat!(env!("CARGO_PKG_VERSION"), " Alpha"));
        assert!(about.docs(true).ends_with("/formo/blob/main/docs/rust-standalone.md"));
        assert!(about.releases(true).ends_with("/formo/blob/main/docs/standalone-release.txt"));
        assert_eq!(about.version(false), service_version());
        assert_eq!(about.docs(false), "https://ingetrazo-docs.pages.dev/");
    }

    #[test]
    fn about_reads_shared_product_identity() {
        #[cfg(feature = "standalone")]
        assert_eq!(service_version(), "—");
        #[cfg(not(feature = "standalone"))]
        assert!(
            service_version()
                .split('.')
                .all(|part| part.parse::<u32>().is_ok())
        );
        assert!(About::new(None).docs(false).starts_with("https://"));
    }
}
