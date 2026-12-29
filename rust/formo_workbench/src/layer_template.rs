// SPDX-License-Identifier: GPL-3.0-or-later
//! Native layer template picker. Only the project worker may apply a template.
use super::Workbench;
use crate::api::{self, Update};
use eframe::egui::{Context, Ui};
#[cfg(any(test, feature = "qa-benchmark"))]
use std::path::PathBuf;
use std::{sync::mpsc, time::Duration};

enum Transfer {
    Import(String),
    Export(api::LayerTemplateExport),
}

pub(super) struct Pending {
    request: u64,
    session: String,
    document: String,
    base: String,
    result: mpsc::Receiver<Result<Option<Transfer>, String>>,
}

fn import_text(bytes: Vec<u8>, chinese: bool) -> Result<String, String> {
    if bytes.is_empty() || bytes.len() > formo_api::MAX_LAYER_TEMPLATE_BYTES {
        return Err(if chinese {
            "请选择非空且不超过 4 MiB 的图层模板。"
        } else {
            "Choose a nonempty layer template of at most 4 MiB."
        }
        .into());
    }
    // The native command validates the JSON and the exact template schema.
    String::from_utf8(bytes).map_err(|_| {
        if chinese {
            "图层模板需要使用 UTF-8 编码。"
        } else {
            "Layer templates require UTF-8."
        }
        .into()
    })
}

fn export_error(error: std::io::Error, chinese: bool) -> String {
    use std::io::ErrorKind::*;
    match (error.kind(), chinese) {
        (AlreadyExists, true) => "目标文件已存在，请使用新文件名。".into(),
        (AlreadyExists, false) => "That file already exists. Choose a new name.".into(),
        (PermissionDenied, true) => "请选择可写且未被项目占用的新文件名。".into(),
        (PermissionDenied, false) => {
            "Choose a writable destination outside open project paths.".into()
        }
        (InvalidInput, true) => "请选择扩展名为 .json 的新文件。".into(),
        (InvalidInput, false) => "Choose a new file with the .json extension.".into(),
        (InvalidData, true) => "模板不能为空或超过 4 MiB。".into(),
        (InvalidData, false) => "The template must be nonempty and at most 4 MiB.".into(),
        _ => error.to_string(),
    }
}

fn export_failure(error: String, chinese: bool) -> String {
    if chinese {
        format!("无法导出图层模板。{error}")
    } else {
        format!("Could not export layer template. {error}")
    }
}

// Desktop replay validates its private working directory before the first
// frame. Accept only a single name there and never follow a supplied directory.
#[cfg(any(test, feature = "qa-benchmark"))]
fn replay_path(path: PathBuf) -> Result<PathBuf, String> {
    let invalid = || "Use a new JSON file in the isolated replay directory.".to_owned();
    let root = std::env::var_os("FORMO_QA_SCREENSHOTS")
        .map(PathBuf::from)
        .ok_or_else(invalid)?;
    if root.canonicalize().map_err(|_| invalid())?
        != std::env::current_dir()
            .and_then(|p| p.canonicalize())
            .map_err(|_| invalid())?
    {
        return Err(invalid());
    }
    let name = path.file_name().ok_or_else(invalid)?;
    if name.to_string_lossy().contains(':') || path != root.join(name) && path.as_os_str() != name {
        return Err(invalid());
    }
    Ok(root.join(name))
}

impl Workbench {
    pub(super) fn layer_template_menu(&mut self, ui: &mut Ui) {
        if !self.is_native() || !self.edit_path.is_empty() {
            return;
        }
        ui.separator();
        for (export, title) in [
            (true, self.t("Export layer template…", "导出图层模板…")),
            (false, self.t("Import layer template…", "导入图层模板…")),
        ] {
            let button = ui.add_enabled(!self.busy, eframe::egui::Button::new(title));
            #[cfg(any(test, feature = "qa-benchmark"))]
            ui.ctx().data_mut(|d| {
                let key = if export {
                    "qa-export-layer-template"
                } else {
                    "qa-import-layer-template"
                };
                d.insert_temp(eframe::egui::Id::new(key), button.rect.center());
            });
            if button.clicked() {
                self.start_layer_template(ui.ctx(), export);
                ui.close();
            }
            button.on_hover_text(if export {
                self.t(
                    "Save layer settings and project brick sizes to a new JSON file.",
                    "将图层设置和项目砖块尺寸保存到新的 JSON 文件。",
                )
            } else {
                self.t(
                    "Import layers and styles in one undo step. Project brick sizes also affect layers that follow them.",
                    "导入图层和样式，可一次撤销。项目砖块尺寸也会影响跟随它的图层。",
                )
            });
        }
    }

    fn start_layer_template(&mut self, ctx: &Context, export: bool) {
        if !self.is_native() || self.busy || !self.edit_path.is_empty() {
            return;
        }
        let (Some(session), Some(document), Some(base)) = (
            self.session.clone(),
            self.modeling.document_id().map(str::to_owned),
            self.modeling.revision().map(str::to_owned),
        ) else {
            return;
        };
        self.begin();
        let (tx, result) = mpsc::channel();
        let repaint = ctx.clone();
        let receive = move |value| {
            if tx.send(value).is_ok() {
                repaint.request_repaint();
            }
        };
        self.layer_template = Some(Pending {
            request: self.modeling.next_request(),
            session: session.clone(),
            document,
            base: base.clone(),
            result,
        });
        let chinese = self.chinese;
        #[cfg(not(any(test, feature = "qa-benchmark")))]
        if std::env::var_os("FORMO_QA_BACKGROUND").is_some() {
            return receive(Ok(None));
        }
        #[cfg(any(test, feature = "qa-benchmark"))]
        ctx.data_mut(|d| {
            d.remove::<(usize, usize)>(eframe::egui::Id::new("qa-layer-template-counts"));
            d.remove::<bool>(eframe::egui::Id::new("qa-layer-template-bricks-changed"));
        });
        if !export {
            // QA import accepts bytes only, never host paths or a system dialog.
            #[cfg(any(test, feature = "qa-benchmark"))]
            {
                let bytes = ctx.data_mut(|d| {
                    d.remove_temp::<Vec<u8>>(eframe::egui::Id::new("qa-layer-template-file"))
                });
                receive(
                    bytes
                        .map(|b| import_text(b, chinese).map(Transfer::Import))
                        .transpose(),
                );
            }
            #[cfg(not(any(test, feature = "qa-benchmark")))]
            api::pick_assets(
                self.t("Layer template", "图层模板"),
                &["json"],
                false,
                Some(formo_api::MAX_LAYER_TEMPLATE_BYTES as u32),
                move |files| {
                    receive(files.map_err(|err| if chinese {
                        format!("无法读取图层模板，请检查文件和 4 MiB 大小限制。{err}")
                    } else {
                        format!("Cannot read layer template. Check the file and 4 MiB limit. {err}")
                    }).and_then(|mut files| {
                        files.pop().map(|file| {
                            if !std::path::Path::new(&file.name).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("json")) {
                                return Err(if chinese { "请选择 .json 图层模板。" } else { "Choose a .json layer template." }.into());
                            }
                            import_text(file.bytes, chinese).map(Transfer::Import)
                        }).transpose()
                    }));
                },
            );
            return;
        }
        #[cfg(any(test, feature = "qa-benchmark"))]
        let path = match ctx.data_mut(|d| {
            d.remove_temp::<PathBuf>(eframe::egui::Id::new("qa-layer-template-destination"))
        }) {
            Some(path) => match replay_path(path) {
                Ok(path) => Some(path),
                Err(error) => return receive(Err(error)),
            },
            None => return receive(Ok(None)),
        };
        #[cfg(not(any(test, feature = "qa-benchmark")))]
        let path = None;
        let text = match self
            .native
            .as_ref()
            .expect("native owner")
            .export_layer_template(&session, &base)
        {
            Ok(text) => text,
            Err(error) => return receive(Err(export_failure(error, chinese))),
        };
        api::stage_layer_template(
            self.t("Export layer template", "导出图层模板"),
            path,
            text,
            self.export_protected_paths(),
            move |reply| {
                receive(
                    reply
                        .map(|v| v.map(Transfer::Export))
                        .map_err(|e| export_failure(export_error(e, chinese), chinese)),
                )
            },
        );
    }

    pub(super) fn poll_layer_template(&mut self, ctx: &Context) {
        let Some(pending) = self.layer_template.as_ref() else {
            return;
        };
        let reply = match pending.result.try_recv() {
            Ok(reply) => reply,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err(self
                .t(
                    "Layer template operation interrupted.",
                    "图层模板操作已中断。",
                )
                .into()),
        };
        let pending = self.layer_template.take().unwrap();
        if !self.modeling.accepts(pending.request) || !self.busy {
            return;
        }
        self.busy = false;
        if self.session.as_ref() != Some(&pending.session)
            || self.modeling.document_id() != Some(pending.document.as_str())
            || self.modeling.revision() != Some(pending.base.as_str())
            || !self.is_native()
            || !self.edit_path.is_empty()
        {
            self.error = Some(
                self.t(
                    "Project changed. Choose the template again.",
                    "项目已变化，请重新选择图层模板。",
                )
                .into(),
            );
            return;
        }
        match reply {
            Err(error) => self.error = Some(error),
            Ok(None) => {}
            Ok(Some(Transfer::Import(text))) => {
                self.native_snapshot(
                    ctx,
                    crate::native::Job::ImportLayerTemplate {
                        session: pending.session,
                        base: pending.base,
                        text,
                        chinese: self.chinese,
                    },
                    Update::Edited {
                        select_result: false,
                        line: false,
                    },
                );
            }
            Ok(Some(Transfer::Export(export))) => {
                // The UI may not yet have seen a plugin edit. Recheck the
                // native revision under the same lock as final publication.
                let protected = self.export_protected_paths();
                let chinese = self.chinese;
                let result = self
                    .native
                    .as_ref()
                    .expect("native owner")
                    .with_current_layer_template(&pending.session, &pending.base, move || {
                        export
                            .publish(&protected)
                            .map_err(|e| export_error(e, chinese))
                    });
                match result {
                    Ok(()) => self.template_notice(
                        ctx,
                        self.t("Layer template exported.", "已导出图层模板。")
                            .into(),
                    ),
                    Err(error) => self.error = Some(export_failure(error, chinese)),
                }
            }
        }
    }

    pub(super) fn layer_template_imported(
        &mut self,
        ctx: &Context,
        added: usize,
        updated: usize,
        bricks_changed: bool,
    ) {
        #[cfg(any(test, feature = "qa-benchmark"))]
        ctx.data_mut(|d| {
            d.insert_temp(
                eframe::egui::Id::new("qa-layer-template-counts"),
                (added, updated),
            );
            d.insert_temp(
                eframe::egui::Id::new("qa-layer-template-bricks-changed"),
                bricks_changed,
            );
        });
        let message = match (self.chinese, bricks_changed) {
            (true, true) => format!("已更新项目砖块尺寸。新增图层 {added} 个，更新 {updated} 个。"),
            (false, true) => format!("Project brick sizes updated · Layers added {added} · Updated {updated}"),
            (true, false) => format!("已新增 {added} 个图层，更新 {updated} 个图层。"),
            (false, false) => format!("Layers added {added} · Updated {updated}"),
        };
        self.template_notice(ctx, message);
    }

    fn template_notice(&mut self, ctx: &Context, message: String) {
        self.command_notice = Some((ctx.input(|i| i.time) + 4., message));
        ctx.request_repaint_after(Duration::from_secs(4));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layer_template_reader_bounds_utf8_before_native_import() {
        assert!(import_text(Vec::new(), true).is_err());
        assert!(import_text(vec![0xff], false).is_err());
        assert!(import_text(vec![b'x'; formo_api::MAX_LAYER_TEMPLATE_BYTES + 1], false).is_err());
        let text = r#"{"ingetrazo_layers":1,"layers":[{"name":"门"}]}"#;
        assert_eq!(import_text(text.as_bytes().to_vec(), true).unwrap(), text);
    }
}
