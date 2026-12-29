// SPDX-License-Identifier: GPL-3.0-or-later
//! Layer removal always reviews one named source, including an empty layer or a redo.
use super::{Dialog, Gesture, Key, Ui, Update, Workbench, chrome, egui};
use formo_api::DEFAULT_LAYER;

impl Workbench {
    // None means the user still needs to choose a destination.
    pub(super) fn can_remove_layer(&self, name: &str, into: Option<&str>) -> bool {
        self.is_native()
            && !self.busy
            && self.session.is_some()
            && self.modeling.document_id().is_some()
            && self.modeling.revision().is_some()
            && self.edit_path.is_empty()
            && self.python_console.edit_ids.is_empty()
            && self.edit_instances.is_none()
            && !self.layer_isolation.active
            && self.layer_isolation.pending.is_none()
            && !self.object_isolation.active()
            && self.object_isolation.pending.is_none()
            && name != DEFAULT_LAYER
            && self
                .layers
                .iter()
                .any(|l| l.name == name && l.visible && !l.locked)
            && self.layers.iter().any(|l| {
                l.name != name
                    && l.visible
                    && !l.locked
                    && into.is_none_or(|target| l.name == target)
            })
    }

    pub(in crate::app) fn layer_removal_menu(&mut self, ui: &mut Ui, name: &str) {
        ui.separator();
        for (merge, label) in [
            (true, self.t("Merge Into…", "合并至…")),
            (false, self.t("Delete Layer…", "删除图层…")),
        ] {
            let enabled = self.can_remove_layer(name, (!merge).then_some(DEFAULT_LAYER));
            let item = ui.add_enabled(enabled, egui::Button::new(label))
                .on_hover_text(self.t(
                    "Review this layer only, even when several rows are selected.",
                    "仅处理本行图层，即使选中了多行。",
                ))
                .on_disabled_hover_text(self.t(
                    "Exit editing and isolation. Both layers must be visible and unlocked. Layer 0 can only be a destination.",
                    "请退出组编辑和隔离模式。两层都需可见且未锁定，Layer 0 只能作为目标。",
                ));
            #[cfg(any(test, feature = "qa-benchmark"))]
            ui.ctx().data_mut(|d| {
                let action = if merge { "merge" } else { "delete" };
                d.insert_temp(
                    egui::Id::new(format!("qa-layer-{action}-{name}")),
                    item.rect.center(),
                );
                d.insert_temp(
                    egui::Id::new(format!("qa-layer-{action}-enabled-{name}")),
                    enabled,
                );
            });
            if item.clicked() {
                self.confirm_layer_removal(name.to_owned(), merge);
                ui.close();
            }
        }
    }

    pub(in crate::app) fn confirm_layer_removal(&mut self, name: String, merge: bool) {
        let into = (!merge).then(|| DEFAULT_LAYER.to_owned());
        self.review_layer_removal(name, into, merge, false);
    }

    pub(super) fn confirm_layer_removal_redo(&mut self) {
        if let Some((name, into)) = self.pending_layer_removal.clone() {
            let merge = into != DEFAULT_LAYER;
            self.review_layer_removal(name, Some(into), merge, true);
        }
    }

    fn review_layer_removal(
        &mut self,
        name: String,
        into: Option<String>,
        merge: bool,
        redo: bool,
    ) {
        if self.dialog.is_none()
            && self.confirm.is_none()
            && !self.document_modal()
            && self.can_remove_layer(&name, into.as_deref())
            && let (Some(session), Some(document), Some(base)) = (
                &self.session,
                self.modeling.document_id(),
                self.modeling.revision(),
            )
        {
            self.dialog = Some(Dialog::RemoveLayer {
                session: session.clone(),
                document: document.to_owned(),
                base: base.to_owned(),
                name,
                into,
                merge,
                redo,
                armed: false,
            });
        }
    }

    fn choose_layer_destination(&self, ui: &mut Ui, name: &str, into: &mut Option<String>) -> bool {
        let button = chrome::combo_box("layer-merge-target")
            .width(ui.available_width())
            .truncate()
            .selected_text(
                into.as_deref()
                    .unwrap_or(self.t("Choose destination…", "选择目标图层…")),
            )
            .show_ui(ui, |ui| {
                for layer in &self.layers {
                    if layer.name == name || !layer.visible || layer.locked {
                        continue;
                    }
                    let option = chrome::menu_row(
                        ui,
                        &layer.name,
                        "",
                        into.as_ref() == Some(&layer.name),
                        true,
                    )
                    .on_hover_text(&layer.name);
                    #[cfg(any(test, feature = "qa-benchmark"))]
                    if ui.is_rect_visible(option.rect) {
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(
                                egui::Id::new(format!("qa-layer-merge-into-{}", layer.name)),
                                option.rect.center(),
                            )
                        });
                    }
                    if option.clicked() {
                        *into = Some(layer.name.clone());
                        ui.close();
                    }
                }
            });
        #[cfg(any(test, feature = "qa-benchmark"))]
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                egui::Id::new("qa-layer-merge-target"),
                button.response.rect.center(),
            )
        });
        button.response.on_hover_text(self.t(
            "Only other visible, unlocked layers are listed.",
            "仅列出其他可见且未锁定的图层。",
        ));
        button.inner.is_some()
    }

    pub(super) fn layer_removal_form(&mut self, ui: &mut Ui, dialog: &mut Dialog) -> bool {
        let Dialog::RemoveLayer {
            session,
            document,
            base,
            name,
            into,
            merge,
            redo,
            armed,
        } = dialog
        else {
            return true;
        };
        if ui.input(|i| i.key_pressed(Key::Escape))
            || self.session.as_deref() != Some(session.as_str())
            || self.modeling.document_id() != Some(document.as_str())
            || self.modeling.revision() != Some(base.as_str())
            || self.confirm.is_some()
            || self.document_modal()
            || !self.can_remove_layer(name, into.as_deref())
            || (!*merge && into.as_deref() != Some(DEFAULT_LAYER))
            || (*redo
                && (!self.can_redo
                    || !self
                        .pending_layer_removal
                        .as_ref()
                        .is_some_and(|(source, target)| {
                            source == name.as_str() && Some(target) == into.as_ref()
                        })))
        {
            return true;
        }

        ui.set_width(chrome::dialog_width(ui.ctx(), 420.));
        let (title, action) = match (*redo, *merge) {
            (true, true) => (
                self.t("Redo layer merge?", "重做图层合并？"),
                self.t("Redo Merge", "重做合并"),
            ),
            (true, false) => (
                self.t("Redo layer deletion?", "重做删除图层？"),
                self.t("Redo Delete", "重做删除"),
            ),
            (false, true) => (
                self.t("Merge this layer?", "合并此图层？"),
                self.t("Merge Layers", "合并图层"),
            ),
            (false, false) => (
                self.t("Delete this layer?", "删除此图层？"),
                self.t("Delete Layer", "删除图层"),
            ),
        };
        chrome::dialog_title(ui, title);
        ui.label(format!("{}  {}", self.t("Source layer", "源图层"), name));
        let choosing = *merge && !*redo && self.choose_layer_destination(ui, name, into);
        if let Some(target) = into.as_deref() {
            ui.label(format!("{}  {}", self.t("Destination", "目标图层"), target));
        }
        ui.label(self.t(
            "All contents move to the destination. Only the source layer is deleted.",
            "全部内容将移入目标图层，仅删除源图层。",
        ));
        ui.label(self.t(
            "Saved scenes drop the source layer and keep the destination’s visibility.",
            "已有场景将移除源图层记录，保留目标图层原有的显隐设置。",
        ));
        if self.active_layer == *name {
            ui.label(self.t(
                "The destination becomes the drawing layer.",
                "目标图层将成为当前绘制图层。",
            ));
        }

        // A click that opens the dialog or picks a destination cannot also confirm it.
        let popup = egui::Popup::is_any_open(ui.ctx());
        if choosing || into.is_none() || popup {
            *armed = false;
        }
        let ready = *armed;
        if !ready && into.is_some() && !popup && !ui.input(|i| i.pointer.any_down()) {
            *armed = true;
            ui.ctx().request_repaint();
        }
        chrome::dialog_actions(ui, |ui| {
            let confirm = ui.add_enabled(ready, chrome::dialog_primary(action));
            let cancel = ui.add(chrome::dialog_secondary(self.t("Cancel", "取消")));
            #[cfg(any(test, feature = "qa-benchmark"))]
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    egui::Id::new("qa-layer-removal-confirm"),
                    confirm.rect.center(),
                );
                d.insert_temp(
                    egui::Id::new("qa-layer-removal-cancel"),
                    cancel.rect.center(),
                );
                d.insert_temp(egui::Id::new("qa-layer-removal-enabled"), ready);
            });
            if cancel.clicked() {
                return true;
            }
            if ready
                && confirm.clicked_by(egui::PointerButton::Primary)
                && ui.input(|i| {
                    i.pointer.button_released(egui::PointerButton::Primary)
                        && !i.key_pressed(Key::Enter)
                })
                && let Some(target) = into.as_deref()
                && self.can_remove_layer(name, Some(target))
            {
                self.pending_gesture = Some(Gesture::Idle);
                self.native_snapshot(
                    ui.ctx(),
                    crate::native::Job::ConfirmedLayerRemoval {
                        session: session.clone(),
                        document: document.clone(),
                        base: base.clone(),
                        name: name.clone(),
                        into: target.to_owned(),
                        redo: *redo,
                        chinese: self.chinese,
                    },
                    Update::Edited {
                        select_result: false,
                        line: false,
                    },
                );
                return true;
            }
            false
        })
    }
}
