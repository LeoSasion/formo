// SPDX-License-Identifier: GPL-3.0-or-later
//! Bind confirmation to the objects the operator actually saw.
use super::{Object, Update, Workbench, actions::Dialog};
use crate::{chrome, native::Job};
use eframe::egui::{self, Ui};
use std::collections::HashMap;

pub(super) struct Confirmation {
    session: String,
    revision: String,
    ids: Vec<String>,
    names: Vec<String>,
}

impl Confirmation {
    fn capture(session: &str, revision: &str, ids: &[String], objects: &[Object]) -> Option<Self> {
        if ids.is_empty() || ids.len() > formo_api::MAX_REMOVALS {
            return None;
        }
        let order: HashMap<_, _> = ids.iter().enumerate().map(|(i, id)| (id, i)).collect();
        if order.len() != ids.len() {
            return None;
        }
        let mut names = vec![None; ids.len()];
        for item in objects.iter().filter(|o| o.editable) {
            if let Some(&i) = order.get(&item.id) {
                names[i] = Some(item.name.clone());
            }
        }
        Some(Self {
            session: session.into(),
            revision: revision.into(),
            ids: ids.to_vec(),
            names: names.into_iter().collect::<Option<_>>()?,
        })
    }

    fn still_current(
        &self,
        session: Option<&str>,
        revision: Option<&str>,
        ids: &[String],
        hidden: &[String],
    ) -> bool {
        hidden.is_empty()
            && session == Some(&self.session)
            && revision == Some(&self.revision)
            && self.ids == ids
    }
}

impl Workbench {
    pub(super) fn request_removal(&mut self) {
        if self.dialog.is_some() || self.confirm.is_some() || self.busy || !self.is_native() {
            return;
        }
        if !self.hidden_selection.is_empty() {
            self.error = Some(
                self.t(
                    "Clear hidden objects from the selection before deleting.",
                    "选区含隐藏构件，请重新选择要删除的可见构件。",
                )
                .into(),
            );
            return;
        }
        let (Some(session), Some(revision)) = (self.session.as_deref(), self.modeling.revision())
        else {
            return;
        };
        let Some(confirmation) =
            Confirmation::capture(session, revision, &self.selected, &self.objects)
        else {
            self.error = Some(
                self.t(
                    "Select 1 to 255 editable top-level objects.",
                    "请选择 1 到 255 个可编辑的顶层构件。",
                )
                .into(),
            );
            return;
        };
        self.error = None;
        self.dialog = Some(Dialog::Remove(confirmation));
    }

    pub(super) fn removal_form(&mut self, ui: &mut Ui, state: &mut Confirmation) -> bool {
        if self.busy
            || self.confirm.is_some()
            || !self.is_native()
            || !state.still_current(
                self.session.as_deref(),
                self.modeling.revision(),
                &self.selected,
                &self.hidden_selection,
            )
            || ui.input(|input| input.key_pressed(egui::Key::Escape))
        {
            return true;
        }
        ui.set_width(chrome::dialog_width(ui.ctx(), 416.0));
        chrome::dialog_title(ui, self.t("Delete selection?", "删除所选构件？"));
        ui.label(format!(
            "{} · {} {}",
            self.document_name,
            state.ids.len(),
            self.t("selected", "个构件")
        ));
        egui::ScrollArea::vertical()
            .max_height(240.)
            .show(ui, |ui| {
                for (name, id) in state.names.iter().zip(&state.ids) {
                    ui.label(name);
                    ui.weak(id);
                }
            });
        ui.label(self.t(
            "Undo restores the whole selection. Referenced objects prevent the entire operation.",
            "可一次撤销。若构件仍被尺寸、组件或插件引用，整批都将保留。",
        ));
        let mut done = false;
        chrome::dialog_actions(ui, |ui| {
            if ui
                .add(chrome::dialog_primary(
                    self.t("Confirm deletion", "确认删除"),
                ))
                .clicked()
            {
                let job = Job::ConfirmedRemoval {
                    session: state.session.clone(),
                    base: state.revision.clone(),
                    ids: std::mem::take(&mut state.ids),
                };
                self.native_snapshot(
                    ui.ctx(),
                    job,
                    Update::Edited {
                        select_result: false,
                        line: false,
                    },
                );
                done = true;
            }
            done |= ui
                .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                .clicked();
        });
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_confirmation_does_not_follow_another_document_revision_or_selection() {
        let item: Object = serde_json::from_value(serde_json::json!({
            "id":"beam","name":"梁","editable":true,"kind":"group",
            "layer":"Default","hidden":false,"locked":false
        }))
        .unwrap();
        let ids = vec![item.id.clone()];
        let pending =
            Confirmation::capture("session", "rev", &ids, std::slice::from_ref(&item)).unwrap();
        assert!(pending.still_current(Some("session"), Some("rev"), &ids, &[]));
        assert!(!pending.still_current(Some("session"), Some("rev"), &ids, &["post".into()]));
        assert!(!pending.still_current(Some("session"), Some("rev"), &["post".into()], &[]));
        assert!(!pending.still_current(Some("session"), Some("next"), &ids, &[]));
        assert!(!pending.still_current(Some("new"), Some("rev"), &ids, &[]));
        assert!(!pending.still_current(None, None, &ids, &[]));
        assert!(
            Confirmation::capture("session", "rev", &[], std::slice::from_ref(&item)).is_none()
        );
        assert!(
            Confirmation::capture(
                "session",
                "rev",
                &ids,
                &[Object {
                    editable: false,
                    ..item
                }]
            )
            .is_none()
        );
    }
}
