use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use eframe::egui::{self, Context};
use serde::Deserialize;
use serde_json::json;

use super::Workbench;
use crate::{api, chrome};

#[derive(Deserialize)]
struct Status {
    active: bool,
    token: Option<String>,
    #[serde(default)]
    command: Vec<String>,
    request: Option<String>,
    refresh: Option<String>,
}

type Reply = (String, Result<Status, String>);

fn companion_path(desktop: &std::path::Path) -> std::path::PathBuf {
    // On Windows a sibling named formo.exe would resolve to FORMO.exe itself.
    if desktop
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("FORMO.exe"))
    {
        desktop.with_file_name("tools").join("formo-cli.exe")
    } else {
        desktop.with_file_name(format!("formo{}", std::env::consts::EXE_SUFFIX))
    }
}

/// Use the companion built with this desktop. The separate service command
/// remains available to development builds without the native CLI.
fn connection_command(
    cli: Option<&std::path::Path>,
    service: &[String],
    modeling: bool,
    save: bool,
) -> Vec<String> {
    let Some(path) = cli.and_then(|p| p.to_str()) else {
        return service.to_vec();
    };
    let mut args = vec![path.to_owned(), "mcp".to_owned(), "--workbench".to_owned()];
    if modeling {
        args.push("--allow-modeling".to_owned());
    }
    if save {
        args.push("--allow-save".to_owned());
    }
    args
}

pub(super) struct LocalMcp {
    open: bool,
    owner: Option<String>,
    status: Option<Status>,
    save_path: Option<std::path::PathBuf>,
    allow_modeling: bool,
    waiting: bool,
    poll_at: f64,
    saving: Option<String>,
    error: Option<String>,
    tx: Sender<Reply>,
    rx: Receiver<Reply>,
}

impl Default for LocalMcp {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            open: false,
            owner: None,
            status: None,
            save_path: None,
            allow_modeling: false,
            waiting: false,
            poll_at: 0.0,
            saving: None,
            error: None,
            tx,
            rx,
        }
    }
}

impl LocalMcp {
    fn revoke(&mut self) {
        self.allow_modeling = false;
        self.save_path = None;
        self.saving = None;
        self.status = None;
        self.owner = None;
    }

    fn allows_save(&self, path: Option<&std::path::Path>) -> bool {
        path.is_some() && self.save_path.as_deref() == path
    }
}

impl Workbench {
    pub(super) fn local_mcp_modal(&self) -> bool {
        self.local_mcp.open
    }

    pub(super) fn open_local_mcp(&mut self) {
        self.local_mcp.open = true;
    }

    fn local_mcp_send(&mut self, ctx: &Context, session: &str, action: &str, result: Option<bool>) {
        let ctx = ctx.clone();
        let url = format!("{}/api/session/{session}/workbench-bridge", self.endpoint);
        let can_model = !self.busy
            && self.confirm.is_none()
            && self.edit_path.is_empty()
            && self.pending_gesture.is_none()
            && self.transform_preview.is_none()
            && (self.local_mcp.open || !self.document_modal())
            && self.session.as_deref() == Some(session);
        let can_save = !self.busy
            && self.confirm.is_none()
            && self.edit_path.is_empty()
            && (self.local_mcp.open || !self.document_modal())
            && self.document_path.is_some()
            && self.session.as_deref() == Some(session);
        let request = api::json_request(
            url,
            json!({
                "action":action, "allow_save":self.local_mcp.allows_save(self.document_path.as_deref()),
                "allow_modeling":self.local_mcp.allow_modeling, "can_model":can_model,
                "revision":self.modeling.revision(),
                "has_path":self.document_path.is_some(), "dirty":self.dirty && result != Some(true),
                "can_save":can_save, "request":self.local_mcp.saving, "ok":result,
            }),
        );
        let tx = self.local_mcp.tx.clone();
        let session = session.to_owned();
        self.local_mcp.waiting = true;
        api::fetch(request, move |result| {
            if tx
                .send((session, result.and_then(super::delivery::decode)))
                .is_ok()
            {
                ctx.request_repaint();
            }
        });
    }

    pub(super) fn local_mcp_saved(&mut self, ctx: &Context, saved: bool) {
        if self.local_mcp.saving.is_some()
            && let Some(session) = self.local_mcp.owner.clone()
        {
            self.local_mcp_send(ctx, &session, "saved", Some(saved));
            self.local_mcp.saving = None;
        }
    }

    pub(super) fn poll_local_mcp(&mut self, ctx: &Context) {
        // Save As changes the destination without changing the session ID.
        if self.local_mcp.save_path != self.document_path {
            self.local_mcp.save_path = None;
        }
        while let Ok((session, result)) = self.local_mcp.rx.try_recv() {
            self.local_mcp.waiting = false;
            if self.local_mcp.owner.as_ref() != Some(&session) {
                continue;
            }
            match result {
                Ok(mut status) if status.active => {
                    let request = status.request.take();
                    if let Some(revision) = status.refresh.as_deref()
                        && self.session.as_ref() == Some(&session)
                        && !self.busy
                        && self.modeling.revision() != Some(revision)
                    {
                        self.cancel_native_line();
                        self.cancel_transform();
                        self.pending_gesture = None;
                        self.resync_model(ctx);
                    }
                    self.local_mcp.status = Some(status);
                    if let Some(request) = request {
                        self.local_mcp.saving = Some(request);
                        if self.session.as_ref() == Some(&session)
                            && !self.busy
                            && (self.local_mcp.open || !self.document_modal())
                            && self.edit_path.is_empty()
                            && self.local_mcp.allows_save(self.document_path.as_deref())
                            && self.confirm.is_none()
                        {
                            self.save(ctx, api::SaveMode::Current);
                        } else {
                            self.local_mcp_saved(ctx, false);
                        }
                    }
                }
                Ok(_) => self.local_mcp.revoke(),
                Err(error) => {
                    self.local_mcp.revoke();
                    self.local_mcp.error = Some(error);
                }
            }
        }
        if let Some(owner) = self.local_mcp.owner.clone() {
            if self.session.as_ref() != Some(&owner) {
                self.local_mcp.revoke();
                self.local_mcp_send(ctx, &owner, "stop", None);
                return;
            }
            let time = ctx.input(|input| input.time);
            if !self.local_mcp.waiting && time >= self.local_mcp.poll_at {
                self.local_mcp_send(ctx, &owner, "poll", None);
                self.local_mcp.poll_at = time + 0.8;
            }
            ctx.request_repaint_after(Duration::from_millis(800));
        }
    }

    pub(super) fn local_mcp_dialog(&mut self, ctx: &Context) {
        if !self.local_mcp.open {
            return;
        }
        let active = self
            .local_mcp
            .status
            .as_ref()
            .is_some_and(|status| status.active);
        let mut toggle = false;
        let mut copy = false;
        let mut close = false;
        let label = self.t(
            "Allow agents to save the current project",
            "允许代理保存当前工程",
        );
        let edit_label = self.t(
            "Allow agents to model and undo their own batches",
            "允许代理建模和撤销自己的批次",
        );
        let response = chrome::modal(ctx, "local-mcp", |ui| {
            ui.set_width(chrome::dialog_width(ctx, 530.0));
            chrome::dialog_title(ui, self.t("Local MCP Connection", "MCP 本机连接"));
            ui.label(&self.document_name);
            ui.label(if active {
                self.t(
                    "Connected to this workbench document",
                    "已连接到当前工作台文档",
                )
            } else {
                self.t("Stopped", "已停止")
            });
            if active {
                ui.monospace(&self.endpoint);
            }
            let mut allow_save = self.local_mcp.allows_save(self.document_path.as_deref());
            if ui
                .add_enabled(
                    self.document_path.is_some(),
                    egui::Checkbox::new(&mut allow_save, label),
                )
                .changed()
            {
                self.local_mcp.save_path = if allow_save {
                    self.document_path.clone()
                } else {
                    None
                };
                self.local_mcp.poll_at = 0.0;
                ctx.request_repaint();
            }
            if ui
                .checkbox(&mut self.local_mcp.allow_modeling, edit_label)
                .changed()
            {
                self.local_mcp.poll_at = 0.0;
                ctx.request_repaint();
            }
            ui.label(self.t(
                "Queries and previews are read-only. Saving requires separate permission.",
                "查询和预览不会修改文档。保存需单独授权。",
            ));
            if let Some(error) = &self.local_mcp.error {
                ui.label(error);
            }
            chrome::dialog_actions(ui, |ui| {
                toggle = ui
                    .add_enabled(
                        !self.local_mcp.waiting && self.session.is_some(),
                        chrome::dialog_primary(if active {
                            self.t("Stop", "停止")
                        } else {
                            self.t("Start", "启动")
                        }),
                    )
                    .clicked();
                copy = ui
                    .add_enabled(
                        active,
                        egui::Button::new(self.t("Copy connection", "复制连接配置")),
                    )
                    .clicked();
                close = ui
                    .add(chrome::dialog_secondary(self.t("Close", "关闭")))
                    .clicked();
            });
        });
        if toggle && let Some(session) = self.session.clone() {
            self.local_mcp.error = None;
            self.local_mcp.owner = Some(session.clone());
            self.local_mcp_send(ctx, &session, if active { "stop" } else { "start" }, None);
        }
        if copy
            && let Some(status) = &self.local_mcp.status
            && let Some(token) = status.token.as_ref()
        {
            let cli = std::env::current_exe()
                .ok()
                .map(|p| companion_path(&p))
                .filter(|p| p.is_file());
            let invocation = connection_command(
                cli.as_deref(),
                &status.command,
                self.local_mcp.allow_modeling,
                self.local_mcp.allows_save(self.document_path.as_deref()),
            );
            let Some((command, arguments)) = invocation.split_first() else {
                return;
            };
            let config = json!({"mcpServers":{"formo-workbench":{
                "command":command, "args":arguments, "env":{
                    "FORMO_WORKBENCH_MCP_URL": format!("{}/api/workbench-mcp", self.endpoint),
                    "FORMO_WORKBENCH_MCP_TOKEN":token}}}});
            ctx.copy_text(serde_json::to_string_pretty(&config).expect("valid MCP configuration"));
        }
        if close || response.should_close() {
            self.local_mcp.open = false;
            if self.local_mcp.owner.is_none() {
                self.local_mcp.revoke();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{companion_path, connection_command};
    use std::path::Path;

    #[test]
    fn save_grants_end_on_file_change_or_disconnect() {
        let mut bridge = super::LocalMcp::default();
        let file = Path::new("one.fm");
        assert!(!bridge.allows_save(None));
        bridge.owner = Some("first".into());
        bridge.allow_modeling = true;
        bridge.save_path = Some(file.to_owned());
        bridge.saving = Some("pending".into());
        assert!(bridge.allows_save(Some(file)));
        assert!(!bridge.allows_save(Some(Path::new("two.fm"))));
        bridge.revoke();
        assert!(!bridge.allows_save(Some(file)));
        assert!(!bridge.allow_modeling);
        assert!(bridge.owner.is_none() && bridge.saving.is_none());
    }

    #[test]
    fn packaged_cli_cannot_resolve_to_the_desktop() {
        for name in ["FORMO.exe", "formo.exe", "Formo.EXE"] {
            let root = Path::new("test folder");
            assert_eq!(
                companion_path(&root.join(name)),
                root.join("tools").join("formo-cli.exe")
            );
        }
        assert_eq!(
            companion_path(Path::new("formo_workbench")),
            Path::new(&format!("formo{}", std::env::consts::EXE_SUFFIX))
        );
    }

    #[test]
    fn copied_config_is_limited_to_explicit_grants() {
        let fallback = vec!["service".to_owned()];
        for modeling in [false, true] {
            for save in [false, true] {
                let cmd = connection_command(Some(Path::new("host")), &fallback, modeling, save);
                assert_eq!(&cmd[..3], &["host", "mcp", "--workbench"]);
                assert_eq!(cmd.iter().any(|s| s == "--allow-modeling"), modeling);
                assert_eq!(cmd.iter().any(|s| s == "--allow-save"), save);
                assert_eq!(
                    connection_command(None, &fallback, modeling, save),
                    fallback
                );
            }
        }
    }
}
