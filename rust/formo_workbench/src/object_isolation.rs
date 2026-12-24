// SPDX-License-Identifier: GPL-3.0-or-later
//! Only restore explicit hides made by this editing session. A file, a scene
//! or a later manual hide with the same visual result is not an isolation.
use super::{Update, Workbench};
use crate::{api::OutlinerGroup, chrome};
use eframe::egui;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

type Hidden = BTreeSet<String>;

#[derive(Default)]
pub(super) struct Isolation {
    hidden: Arc<Hidden>,
    pub(super) pending: Option<Hidden>,
    // Track UI provenance only. The document owns all visibility and undo.
    history: BTreeMap<u64, Arc<Hidden>>,
}

impl Isolation {
    pub(super) fn active(&self) -> bool {
        !self.hidden.is_empty()
    }

    pub(super) fn refresh(
        &mut self,
        groups: &[OutlinerGroup],
        before: u64,
        state: u64,
        update: Update,
        replaced: bool,
    ) {
        if replaced || matches!(update, Update::SceneShown | Update::Resynced) {
            *self = Self::default();
            return;
        }
        if before == state {
            self.pending = None;
            return;
        }
        let mut next = if let Some(requested) = self.pending.take() {
            Arc::new(requested)
        } else if matches!(update, Update::OutlinerHistory) {
            self.history.get(&state).cloned().unwrap_or_default()
        } else {
            self.hidden.clone()
        };
        if !self.active() && next.is_empty() {
            return;
        }
        if !next.is_empty() {
            let remaining: HashSet<_> = groups
                .iter()
                .filter(|g| g.hidden && g.parent.is_none() && next.contains(&g.id))
                .map(|g| g.id.as_str())
                .collect();
            if remaining.len() != next.len() {
                Arc::make_mut(&mut next).retain(|id| remaining.contains(id.as_str()));
            }
        }
        if self.active() {
            self.history.insert(before, self.hidden.clone());
        }
        if !next.is_empty() {
            self.history.insert(state, next.clone());
        }
        self.hidden = next;
        // Eviction may forget an old shortcut, never grant a new restore.
        while self.history.len() > 512
            || (self.history.len() > 2
                && self.history.values().map(|v| v.len()).sum::<usize>() > 65536)
        {
            self.history.pop_first();
        }
    }
}

impl Workbench {
    // Compute once per panel frame, independent of search, order and folding.
    pub(super) fn isolation_count(&self) -> Option<usize> {
        if !self.is_native()
            || self.busy
            || self.session.is_none()
            || !self.edit_path.is_empty()
            || self.local_selection()
            || !self.hidden_selection.is_empty()
            || !self.selected_guides.is_empty()
            || !self.annotations.selected_dimensions.is_empty()
            || !self.annotations.selected_labels.is_empty()
        {
            return None;
        }
        let mut count = 0;
        for o in self.objects.iter().filter(|o| !o.hidden) {
            if !o.editable || o.kind != "group" || o.locked {
                return None;
            }
            count += 1;
        }
        Some(count)
    }

    pub(super) fn isolate_rows(&mut self, ctx: &egui::Context, id: Option<&str>) {
        let mut next = Hidden::new();
        let targets = if let Some(id) = id {
            if self.isolation_count().is_none() {
                return;
            }
            let keep: HashSet<_> = if self.selected.iter().any(|s| s == id) {
                self.selected.iter().map(String::as_str).collect()
            } else {
                HashSet::from([id])
            };
            let mut found = 0;
            let mut hide = Vec::new();
            for obj in self.objects.iter().filter(|o| !o.hidden) {
                if keep.contains(obj.id.as_str()) {
                    found += 1;
                } else {
                    hide.push(obj.id.clone());
                }
            }
            if found != keep.len() || hide.is_empty() {
                return;
            }
            next.extend(self.object_isolation.hidden.iter().cloned());
            next.extend(hide.iter().cloned());
            hide
        } else {
            if !self.can_exit_isolation() {
                return;
            }
            self.object_isolation.hidden.iter().cloned().collect()
        };
        self.object_isolation.pending = Some(next);
        self.set_outliner_visibility(ctx, &targets, id.is_none());
        if !self.busy {
            self.object_isolation.pending = None;
        }
    }

    pub(super) fn can_exit_isolation(&self) -> bool {
        self.object_isolation.active()
            && self.is_native()
            && self.session.is_some()
            && !self.busy
            && self.edit_path.is_empty()
    }

    pub(super) fn root_flags_menu(&mut self, ui: &mut egui::Ui) {
        if !self.is_native() || !self.edit_path.is_empty() || self.outliner_groups.is_empty() {
            return;
        }
        // The header operates on root flags. An inherited mark in a child
        // or an invisible layer is never treated as an explicit object hide.
        let roots = || self.outliner_groups.iter().filter(|g| g.parent.is_none());
        let show = roots().any(|g| g.hidden);
        let unlock = roots().any(|g| g.locked);
        let idle = !self.busy && !self.local_selection();
        let writable = self
            .objects
            .iter()
            .all(|o| o.editable && !o.locked && !o.hidden);
        let visibility = if show {
            self.t("Show all top-level objects", "显示全部顶层对象")
        } else {
            self.t("Hide all top-level objects", "隐藏全部顶层对象")
        };
        let locking = if unlock {
            self.t("Unlock all top-level objects", "解锁全部顶层对象")
        } else {
            self.t("Lock all top-level objects", "锁定全部顶层对象")
        };
        ui.separator();
        let eye = chrome::menu_row(ui, visibility, "", false, idle && (show || writable));
        let lock = chrome::menu_row(ui, locking, "", false, idle && (unlock || writable));
        #[cfg(any(test, feature = "qa-benchmark"))]
        ui.ctx().data_mut(|d| {
            d.insert_temp(egui::Id::new("qa-tree-all-eye"), eye.rect.center());
            d.insert_temp(egui::Id::new("qa-tree-all-lock"), lock.rect.center());
        });
        if eye.clicked() {
            let ids: Vec<_> = roots()
                .filter(|g| g.hidden == show)
                .map(|g| g.id.clone())
                .collect();
            self.set_outliner_visibility(ui.ctx(), &ids, show);
            ui.close();
        } else if lock.clicked() {
            let ids: Vec<_> = roots()
                .filter(|g| g.locked == unlock)
                .map(|g| &g.id)
                .collect();
            let op = if unlock {
                "object_unlock"
            } else {
                "object_lock"
            };
            self.edit(ui.ctx(), serde_json::json!({"op":op,"ids":ids}));
            ui.close();
        }
    }

    pub(super) fn restore_objects_menu(&mut self, ui: &mut egui::Ui) {
        if self.object_isolation.active() {
            ui.separator();
            let enabled = self.can_exit_isolation();
            let restore = chrome::menu_row(
                ui,
                self.t("Exit object isolation", "退出对象隔离"),
                "",
                false,
                enabled,
            );
            #[cfg(any(test, feature = "qa-benchmark"))]
            ui.ctx().data_mut(|d| {
                d.insert_temp(egui::Id::new("qa-tree-restore"), restore.rect.center())
            });
            if enabled && restore.clicked() {
                self.isolate_rows(ui.ctx(), None);
                ui.close();
            }
        }
    }
}
