// SPDX-License-Identifier: GPL-3.0-or-later
//! Bind confirmation to the objects the operator actually saw.
use super::{Object, Update, Workbench, actions::Dialog};
use crate::{chrome, native::Job};
use eframe::egui::{self, Ui};
use std::{collections::HashMap, sync::Arc};
use crate::viewport::{BoundaryPick, PartSelection};

// A single loose wire can be a complete owner. Keep the exact click even when
// the ordinary review consequently records a whole-object operation.
enum HoverTarget {
    Group,
    Part(Arc<PartSelection>),
}

pub(super) struct Confirmation {
    session: String,
    revision: String,
    ids: Vec<String>,
    names: Vec<String>,
    instances: Vec<(String, String)>,
    guides: Vec<(usize, String)>,
    // Part of the original pick, never part of a cut's deletion list.
    retained: Option<crate::native::ReviewedRows>,
    labels: Vec<(usize, String)>,
    dimensions: Vec<(usize, String)>,
    path: Vec<String>,
    parts: Option<Arc<PartSelection>>,
    // Keep the actual pick for identity checks and undo. Project complete
    // loose members to edge/face rows only for the whole-group review.
    complete_members: std::collections::HashSet<String>,
    split_members: Option<Vec<(String, String)>>,
    remove_group: bool,
    hover: Option<(HoverTarget, egui::Pos2)>,
    cut: Option<Box<super::native_clipboard::Clip>>,
    // The original pick, including its vertices, must reach the checked cut
    // job. A normal erase would also remove unpicked incident geometry.
    cut_covered_corners: bool,
}

impl Confirmation {
    pub(super) fn hover_origin(&self) -> Option<egui::Pos2> {
        self.hover.as_ref().map(|(_, point)| *point)
    }

    #[cfg(test)]
    pub(super) fn reviewed_instances(&self) -> usize {
        self.instances.len()
    }

    fn capture(
        session: &str,
        revision: &str,
        ids: &[String],
        objects: &[Object],
        labels: Vec<(usize, String)>,
        dimensions: Vec<(usize, String)>,
    ) -> Option<Self> {
        if (ids.is_empty() && labels.is_empty() && dimensions.is_empty())
            || ids.len() + labels.len() + dimensions.len() > formo_api::MAX_REMOVALS
        {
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
            guides: Vec::new(),
            retained: None,
            labels,
            dimensions,
            path: vec![],
            instances: vec![],
            parts: None,
            complete_members: Default::default(),
            split_members: None,
            remove_group: false,
            hover: None,
            cut: None,
            cut_covered_corners: false,
            names: names.into_iter().collect::<Option<_>>()?,
        })
    }

    fn same_rows(&self, app: &Workbench) -> bool {
        let guides = app.selected_guides.keys();
        let labels = &app.annotations.selected_labels;
        let dimensions = &app.annotations.selected_dimensions;
        if let Some(rows) = &self.retained {
            self.cut.is_some()
                && guides.eq(&rows.guides)
                && labels == &rows.labels
                && dimensions == &rows.dimensions
                && app.can_cut_native()
        } else {
            guides.eq(self.guides.iter().map(|(i, _)| i))
                && labels.iter().eq(self.labels.iter().map(|(i, _)| i))
                && dimensions.iter().eq(self.dimensions.iter().map(|(i, _)| i))
        }
    }

    fn same_parts(&self, app: &Workbench) -> bool {
        if self.cut_covered_corners {
            return self.cut.is_some()
                && self
                    .parts
                    .as_ref()
                    .zip(app.part_selection.as_ref())
                    .is_some_and(|(before, now)| Arc::ptr_eq(before, now))
                && app.can_cut_native();
        }
        if !self.complete_members.is_empty()
            && (app.edit_instances.is_some() || app.edit_path.len() != self.path.len())
        {
            return false;
        }
        match (&self.parts, app.part_selection.as_ref().filter(|p| p.partial())) {
            (None, None) => true,
            (Some(before), Some(now)) => Arc::ptr_eq(before, now),
            _ => false,
        }
    }

    fn group_review_owners(
        &self,
    ) -> (
        Vec<String>,
        std::collections::BTreeMap<String, Vec<formo_api::Element>>,
    ) {
        let Some(pick) = &self.parts else {
            return (self.ids.clone(), Default::default());
        };
        let (whole, mut parts) = pick.split_owners();
        for (id, rows) in &mut parts {
            if self.complete_members.contains(id) {
                rows.retain(|e| e.kind != formo_api::ElementKind::Vertex);
            }
        }
        (whole, parts)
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

pub(super) struct ArrayConfirmation {
    session: String,
    path: Vec<String>,
    revision: String,
    seed: serde_json::Value,
    next: serde_json::Value,
    input: String,
}

impl Workbench {
    fn show_scope_warning(&self, ui: &mut Ui) {
        if let Some(n) = self.edit_instances {
            ui.colored_label(
                chrome::colors(ui).warning,
                if self.chinese {
                    format!("将同时修改此组件的全部 {n} 个实例。")
                } else {
                    format!("This changes all {n} instances of this component.")
                },
            );
        } else if !self.edit_path.is_empty() {
            ui.label(self.edit_path.join(" / "));
        }
    }

    fn list_other_instances(&self, ui: &mut Ui, id: Option<&String>) {
        if self.edit_instances.is_some()
            && let Some(def) = self
                .outliner_groups
                .iter()
                .find(|g| Some(&g.id) == id)
                .and_then(|g| g.definition)
        {
            for instance in self
                .outliner_groups
                .iter()
                .filter(|g| g.definition == Some(def) && Some(&g.id) != id)
            {
                ui.label(&instance.name);
                ui.weak(&instance.id);
            }
        }
    }

    pub(super) fn request_array_replacement(&mut self, next: serde_json::Value, input: &str) {
        let (Some(session), Some(revision), Some(seed)) = (
            &self.session,
            self.modeling.revision(),
            self.array_seed.as_ref().map(|s| &s.command),
        ) else {
            return;
        };
        if self.busy
            || self.dialog.is_some()
            || self.confirm.is_some()
            || !seed["first_copy_revision"].is_string()
        {
            return;
        }
        self.dialog = Some(Dialog::ReplaceArray(Box::new(ArrayConfirmation {
            session: session.clone(),
            revision: revision.to_owned(),
            seed: seed.clone(),
            path: self.python_console.edit_ids.clone(),
            next,
            input: input.to_owned(),
        })));
    }

    fn array_current(&self, state: &ArrayConfirmation) -> bool {
        !self.busy
            && self.python_console.edit_ids == state.path
            && self.session.as_ref() == Some(&state.session)
            && self.modeling.revision() == Some(state.revision.as_str())
            && self.array_seed.as_ref().map(|s| &s.command) == Some(&state.seed)
    }

    pub(super) fn submit_array_replacement(
        &mut self,
        ctx: &egui::Context,
        state: &ArrayConfirmation,
    ) {
        if !self.array_current(state) {
            return;
        }
        let Some(first) = state.seed["first_copy_revision"].as_str() else {
            return;
        };
        if self.array_seed.as_ref().is_some_and(|s| s.frozen.is_some()) {
            let count = state.seed["array"].as_i64().unwrap_or(1).unsigned_abs() as usize;
            self.continue_paste_array(ctx, state.next.clone(), Some((first.to_owned(), count)));
            return;
        }
        let mut request = match crate::native::command(&state.next, &self.objects) {
            Ok(request) => request,
            Err(error) => {
                self.error = Some(error);
                return;
            }
        };
        request.base = Some(state.revision.clone());
        self.pending_gesture = Some(super::Gesture::CopyCommitted(
            self.copy_seed(state.next.clone()),
        ));
        self.native_snapshot(
            ctx,
            Job::ConfirmedArray {
                session: state.session.clone(),
                path: state.path.clone(),
                first: first.to_owned(),
                count: state.seed["array"].as_i64().unwrap_or(1).unsigned_abs() as usize,
                request,
            },
            Update::Edited {
                select_result: state.next.get("indices").is_none(),
                line: false,
            },
        );
    }

    pub(super) fn array_replacement_form(
        &mut self,
        ui: &mut Ui,
        state: &ArrayConfirmation,
    ) -> bool {
        if !self.array_current(state) || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            return true;
        }
        ui.set_width(chrome::dialog_width(ui.ctx(), 416.));
        let single = state.seed.get("array").is_none() && state.next.get("array").is_none();
        chrome::dialog_title(
            ui,
            if single {
                self.t("Replace the last copy?", "替换刚放置的副本？")
            } else {
                self.t("Replace the last array?", "替换上一次阵列？")
            },
        );
        ui.label(&self.document_name);
        self.show_scope_warning(ui);
        let n = state.seed["array"].as_i64().unwrap_or(1).unsigned_abs();
        let paste = self.array_seed.as_ref().and_then(|s| s.frozen.as_deref());
        ui.label(if paste.is_some() {
            if self.chinese {
                format!("将移除刚粘贴的 {n} 组副本，按 {} 重新排列。可一步撤销。下方列出复制或剪切时的来源。",state.input)
            } else {
                format!("Remove the {n} pasted sets and rebuild using {}. Undo restores the previous array. Sources are shown as they were copied or cut.",state.input)
            }
        } else if self.chinese {
            format!("将移除下列来源生成的 {n} 组副本，按 {} 重新排列。原件保留，可一步撤销。",state.input)
        }else{
            format!("Remove all {n} sets of copies from the sources below and rebuild using {}. Originals stay in place. Undo restores the previous array.",state.input)
        });
        egui::ScrollArea::vertical()
            .max_height(180.)
            .show(ui, |ui| {
                self.list_other_instances(ui, state.path.last());
                if let Some(rows) = state.seed["indices"]
                    .as_array()
                    .or_else(|| state.seed["guide_indices"].as_array())
                {
                    for index in rows.iter().filter_map(|v| v.as_u64()) {
                        ui.label(format!("{} #{}", self.t("Guide", "辅助对象"), index + 1));
                    }
                }
                if let Some(clip) = paste {
                    for (name, id) in clip.source_labels() {
                        ui.label(format!("{name} · {id}"));
                    }
                } else if state.seed.get("indices").is_none() {
                    let ids = state.seed["ids"]
                        .as_array()
                        .map(Vec::as_slice)
                        .unwrap_or_else(|| std::slice::from_ref(&state.seed["id"]));
                    for id in ids.iter().filter_map(|v| v.as_str()) {
                        let name = self
                            .objects
                            .iter()
                            .find(|o| o.id == id)
                            .map(|o| o.name.as_str())
                            .unwrap_or("");
                        ui.label(format!("{name} · {id}"));
                    }
                }
            });
        let mut done = false;
        chrome::dialog_actions(ui, |ui| {
            let replace = ui.add(chrome::dialog_primary(
                self.t("Replace copies", "确认替换副本"),
            ));
            #[cfg(feature = "qa-benchmark")]
            ui.ctx().data_mut(|d| {
                d.insert_temp(egui::Id::new("qa-replace-copies"), replace.rect.center());
            });
            if replace.clicked() {
                self.submit_array_replacement(ui.ctx(), state);
                done = true;
            }
            done |= ui
                .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                .clicked();
        });
        done
    }
}

pub(super) struct GuideConfirmation {
    session: String,
    revision: String,
    indices: Vec<usize>,
    from_selection: bool,
    labels: Vec<String>,
}

impl Workbench {
    fn guide_confirmation_current(&self, state: &GuideConfirmation) -> bool {
        !self.busy
            && self.session.as_ref() == Some(&state.session)
            && self.modeling.revision() == Some(state.revision.as_str())
            && (!state.from_selection
                || (self.selected.is_empty()
                    && self.hidden_selection.is_empty()
                    && self.selected_guides.keys().eq(&state.indices)))
    }

    pub(super) fn request_guide_removal(&mut self, ids: &[String], from_selection: bool) {
        let (Some(session), Some(revision)) = (&self.session, self.modeling.revision()) else {
            return;
        };
        if self.busy || self.dialog.is_some() || self.confirm.is_some() || ids.is_empty() {
            return;
        }
        if ids.len() > formo_api::MAX_REMOVALS {
            self.error = Some(
                self.t(
                    "Select at most 255 guides.",
                    "一次最多可选 255 个辅助对象。",
                )
                .into(),
            );
            return;
        }
        let Some(rows) = ids
            .iter()
            .map(|id| self.guide_label(id))
            .collect::<Option<Vec<_>>>()
        else {
            return;
        };
        let (indices, labels) = rows.into_iter().unzip();
        self.dialog = Some(Dialog::RemoveGuides(GuideConfirmation {
            session: session.clone(),
            revision: revision.into(),
            indices,
            labels,
            from_selection,
        }));
    }

    fn guide_label(&self, id: &str) -> Option<(usize, String)> {
        let (i, position, line, radius) = self.viewport.guide_row(id)?;
        let kind = if let Some(r) = radius {
            format!(
                "{} R {}",
                self.t("Guide circle", "辅助圆"),
                self.units.length(r)
            )
        } else if line {
            self.t("Guide line", "辅助线").to_owned()
        } else {
            self.t("Guide point", "辅助点").to_owned()
        };
        let coordinates = position.map(|v| self.units.length(v)).join(", ");
        Some((i, format!("{kind} #{} · {coordinates}", i + 1)))
    }

    pub(super) fn submit_guide_removal(&mut self, ctx: &egui::Context, state: &GuideConfirmation) {
        if !self.guide_confirmation_current(state) {
            return;
        }
        self.native_snapshot(
            ctx,
            Job::ConfirmedGuides {
                session: state.session.clone(),
                base: state.revision.clone(),
                indices: state.indices.clone(),
            },
            Update::Edited {
                select_result: false,
                line: false,
            },
        );
    }

    pub(super) fn guide_removal_form(&mut self, ui: &mut Ui, state: &GuideConfirmation) -> bool {
        if !self.guide_confirmation_current(state)
            || ui.input(|input| input.key_pressed(egui::Key::Escape))
        {
            return true;
        }
        ui.set_width(chrome::dialog_width(ui.ctx(), 416.0));
        chrome::dialog_title(ui, self.t("Delete selected guides?", "删除所选辅助对象？"));
        ui.label(&self.document_name);
        egui::ScrollArea::vertical()
            .max_height(240.)
            .show(ui, |ui| {
                for label in &state.labels {
                    ui.label(label);
                }
            });
        let mut done = false;
        chrome::dialog_actions(ui, |ui| {
            if ui
                .add(chrome::dialog_primary(
                    self.t("Confirm deletion", "确认删除"),
                ))
                .clicked()
            {
                self.submit_guide_removal(ui.ctx(), state);
                done = true;
            }
            done |= ui
                .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                .clicked();
        });
        done
    }

    pub(super) fn request_cut(&mut self) {
        if self.dialog.is_some() || self.confirm.is_some() || self.busy || !self.can_cut_native() {
            return;
        }
        if self.edit_path.is_empty()
            && let Some(message) = self.selected.iter().find_map(|id| self.terrain_removal_error(id))
        {
            self.error = Some(message.into());
            return;
        }
        // Never erase from a live copy recipe. It would refer to obsolete
        // indices immediately after committing the confirmed removal.
        let Some(mut clip) = self.capture_clip().filter(|c| c.frozen.is_some()) else {
            self.error = Some(
                self.t(
                    "Cut requires independent, editable geometry.",
                    "只能剪切独立且可编辑的几何。",
                )
                .into(),
            );
            return;
        };
        if self.cuts_root_components()
            || !self.edit_path.is_empty()
                && clip
                    .frozen
                    .as_ref()
                    .is_some_and(|c| c.component_selection())
        {
            let (Some(host), Some(frozen)) = (&self.native, &clip.frozen) else {
                return;
            };
            // Rebind now, while all source handles can still be verified.
            // The staged clip becomes active only after confirmed removal.
            match host.transfer_clip(&clip.session, &clip.session, frozen) {
                Ok(copy) => clip.frozen = Some(copy),
                Err(error) => {
                    self.error = Some(error);
                    return;
                }
            }
        }
        self.review_removal(Some(Box::new(clip)));
    }

    fn hover_group_allowed(&self, id: &str) -> bool {
        if !self.can_enter_native(id)
            || self.viewport.copy_source(id).is_some()
            || self.viewport.contains_picture(id)
            || self.terrain_group(id)
        {
            return false;
        }
        let Some(index) = self
            .outliner_groups
            .iter()
            .position(|g| g.id == id && g.parent.as_ref() == self.python_console.edit_ids.last())
        else {
            return false;
        };
        let root = &self.outliner_groups[index];
        std::iter::once(root)
            .chain(
                self.outliner_groups[index + 1..]
                    .iter()
                    .take_while(|g| g.depth > root.depth),
            )
            .all(|g| {
                !g.hidden
                    && !g.locked
                    && !g.solid_text
                    && !g.protected_text
                    && !g.billboard
                    && (!g.component || g.definition.is_some())
            })
    }

    fn hover_scope_available(&self) -> bool {
        self.tool == super::Tool::Select
            && matches!(self.gesture, super::Gesture::Idle)
            && !self.sheets_active()
            && self.annotations.selected_plane.is_none()
            && self.annotation_viewport_tool().is_none()
            && self.reference_image.selected.is_empty()
            && !self.reference_image.active()
    }

    fn hover_part_allowed(&self, p: &PartSelection) -> bool {
        let kind = match p.grip.kind {
            "edge" => formo_api::ElementKind::Edge,
            "face" => formo_api::ElementKind::Face,
            _ => return false,
        };
        if p.clicks != 1
            || p.additive
            || p.grip.connected
            || !p.others.is_empty()
            || !p.vertices.is_empty()
            || !p.has_geometry()
            || !self
                .objects
                .iter()
                .any(|o| o.id == p.id && o.editable && !o.hidden && !o.locked)
        {
            return false;
        }
        let Some(source) = self.viewport.copy_source(&p.id) else {
            return false;
        };
        let element = formo_api::Element {
            kind,
            index: p.grip.index,
        };
        let Some(selected) = source.selection(element, 1) else {
            return false;
        };
        p.edges == selected.edges
            && p.faces == selected.faces
            && (!p.whole || selected.whole && self.edit_path.is_empty())
            && p.edges
                .iter()
                .all(|&i| source.visible_edge_softness(i).is_some())
            && p.faces
                .iter()
                .all(|&i| !source.face_attributes(i).is_some_and(|a| a.hidden))
    }

    pub(super) fn request_hover_removal(
        &mut self,
        ctx: &egui::Context,
        part: Option<BoundaryPick>,
        group: Option<String>,
    ) {
        if self.busy
            || !self.is_native()
            || self.dialog.is_some()
            || self.confirm.is_some()
            || !self.hover_scope_available()
            || !self.selected.is_empty()
            || self.part_selection.is_some()
            || !self.hidden_selection.is_empty()
            || !self.selected_guides.is_empty()
            || !self.annotations.selected_labels.is_empty()
            || !self.annotations.selected_dimensions.is_empty()
        {
            return;
        }
        let Some(origin) = ctx.pointer_hover_pos() else { return };
        let target = match (part, group) {
            (Some(BoundaryPick::Selected(p)), None) => {
                if !self.hover_part_allowed(&p)
                    || !self.replace_visible_parts(Some(Arc::clone(&p)), false)
                {
                    return;
                }
                HoverTarget::Part(p)
            }
            (None, Some(id)) if self.hover_group_allowed(&id) => {
                self.select([id], egui::Modifiers::NONE);
                HoverTarget::Group
            }
            _ => return,
        };
        if self.enabled(super::Action::Delete, ctx) {
            self.request_removal();
            if let Some(Dialog::Remove(state)) = &mut self.dialog {
                let local = matches!(&target, HoverTarget::Part(p) if !p.whole);
                if !state.remove_group && state.parts.is_some() == local {
                    state.hover = Some((target, origin));
                    return;
                }
                // Removing a parent needs an explicit selection.
                self.dialog = None;
            }
        }
        self.selected.clear();
        self.part_selection = None;
    }

    fn same_hover_target(&self, state: &Confirmation) -> bool {
        self.session.as_deref() == Some(state.session.as_str())
            && self.python_console.edit_ids == state.path
            && self.selected == state.ids
            && match (&state.hover, &self.part_selection) {
                (Some((HoverTarget::Group, _)), None) => true,
                (Some((HoverTarget::Part(before), _)), Some(now)) => Arc::ptr_eq(before, now),
                _ => false,
            }
    }

    pub(super) fn cancel_hover_removal(&mut self, state: &Confirmation) {
        if state.hover.is_some() && self.same_hover_target(state) {
            self.selected.clear();
            self.part_selection = None;
        }
    }

    pub(super) fn request_removal(&mut self) {
        self.review_removal(None);
    }

    fn review_complete_members(&self, review: &mut Confirmation, delete: bool) {
        let Some(pick) = &review.parts else { return };
        for p in pick.parts().filter(|p| !p.whole) {
            let Some(source) = self.viewport.copy_source(&p.id) else {
                continue;
            };
            if !source.selection_covers_mesh(p.edges.len(), p.faces.len()) {
                continue;
            }
            if !p.vertices.is_empty() {
                // Additive picks are ordered by original row index. Require
                // every row exactly once, not a count padded by stale hits.
                if !delete
                    || !p.edges.iter().copied().eq(0..p.edges.len())
                    || !p.faces.iter().copied().eq(0..p.faces.len())
                    || !self
                        .layer_owner(&p.id)
                        .is_some_and(|o| o.editable && !o.hidden && !o.locked)
                    || p.edges.iter().any(|&i| {
                        source.visible_edge_softness(i).is_none()
                            || source.edge_attributes(i).is_some_and(|a| a.protected)
                    })
                    || p.faces.iter().any(|&i| {
                        source.face_attributes(i).is_some_and(|a| a.hidden || a.protected)
                    })
                    || !self.viewport.can_copy_part(p)
                {
                    continue;
                }
            }
            review.complete_members.insert(p.id.clone());
        }
    }

    fn review_removal(&mut self, cut: Option<Box<super::native_clipboard::Clip>>) {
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
        // Keep the deletion budget and the actual removal list independent
        // from project rows retained solely for review and undo.
        let (dims, indices, removing_guides): (&[usize], &[usize], _) = if cut.is_some() {
            (&[], &[], 0)
        } else {
            (&self.annotations.selected_dimensions, &self.annotations.selected_labels, self.selected_guides.len())
        };
        if self.selected.len() + removing_guides + indices.len() + dims.len()
            > formo_api::MAX_REMOVALS
        {
            self.error = Some(
                self.t(
                    "Select up to 255 objects, guides, dimensions and labels in total.",
                    "构件、辅助对象、尺寸和引线文字合计最多选择 255 项。",
                )
                .into(),
            );
            return;
        }
        let Some(names) = self.label_names(indices) else {
            return;
        };
        let labels = indices.iter().copied().zip(names).collect();
        let Some(names) = self.dimension_names(dims) else {
            return;
        };
        let dimensions = dims.iter().copied().zip(names).collect();
        let Some(mut confirmation) = Confirmation::capture(
            session,
            revision,
            &self.selected,
            &self.objects,
            labels,
            dimensions,
        ) else {
            self.error = Some(
                self.t(
                    "Select 1 to 255 editable top-level objects.",
                    "请选择 1 到 255 个可编辑的顶层构件。",
                )
                .into(),
            );
            return;
        };
        if self.local_selection() && !self.selected.is_empty() {
            let Some(part) = self
                .part_selection
                .as_ref()
                .filter(|p| p.matches(&self.selected))
            else {
                self.error = Some(
                    self.t(
                        "The selection changed. Review it before deleting.",
                        "选区已变化，请重新核对删除范围。",
                    )
                    .into(),
                );
                return;
            };
            confirmation.parts = Some(Arc::clone(part));
        }
        confirmation.path = self.python_console.edit_ids.clone();
        if confirmation.path.is_empty() {
            for root in &confirmation.ids {
                if confirmation
                    .parts
                    .as_ref()
                    .is_some_and(|p| !p.parts().any(|part| &part.id == root && part.closed()))
                {
                    continue;
                }
                let Some(index) = self
                    .outliner_groups
                    .iter()
                    .position(|g| &g.id == root && g.depth == 0)
                else {
                    continue;
                };
                let row = &self.outliner_groups[index];
                if row.protected_text {
                    self.error = Some(self.t(
                        "Only original lettering can be removed as a whole. Check individual edits.",
                        "仅能整组移除原始立体字，请先检查单字改动。",
                    ).into());
                    return;
                }
                if let Some(message) = self.terrain_removal_error(root) {
                    self.error = Some(message.into());
                    return;
                }
                if (row.solid_text || self.terrain_group(root))
                    && (removing_guides > 0 || !dims.is_empty() || !indices.is_empty())
                {
                    self.error = Some(self.t(
                        "Review lettering and terrain separately from guides, dimensions and labels.",
                        "请将立体字或地形与辅助对象、尺寸和引线文字分开复核。",
                    ).into());
                    return;
                }
                confirmation.instances.extend(
                    self.outliner_groups[index + 1..]
                        .iter()
                        .take_while(|g| g.depth > 0)
                        .filter(|g| g.component)
                        .map(|g| (g.name.clone(), g.id.clone())),
                );
            }
        }
        if !confirmation.path.is_empty() && self.edit_instances.is_none() {
            let selected: std::collections::HashSet<_> = confirmation.ids.iter().collect();
            let mut inside = false;
            for row in &self.outliner_groups {
                if row.depth <= confirmation.path.len() {
                    inside = row.parent.as_ref() == confirmation.path.last()
                        && selected.contains(&row.id);
                }
                if inside && row.component {
                    confirmation
                        .instances
                        .push((row.name.clone(), row.id.clone()));
                }
            }
        }
        if !confirmation.path.is_empty()
            && (!self.selected_guides.is_empty()
                || !confirmation.labels.is_empty()
                || !confirmation.dimensions.is_empty()
                || confirmation.parts.as_ref().map_or_else(
                    || !self.editable_child_selection(formo_api::MAX_REMOVALS),
                    |p| {
                        p.parts().any(|part| {
                            part.whole && (!part.closed() || !self.editable_closed_child(&part.id))
                        })
                    },
                ))
        {
            self.error = Some(
                self.t(
                    "Select individual elements in the open group.",
                    "请在当前编辑范围内选择局部点、边或面。",
                )
                .into(),
            );
            return;
        }
        if !confirmation.path.is_empty() && self.edit_instances.is_none() {
            self.review_complete_members(
                &mut confirmation,
                cut.is_none() && self.tool != super::Tool::Erase,
            );
        }
        if !confirmation.path.is_empty()
            && self.edit_instances.is_none()
            && confirmation.parts.as_ref().is_none_or(|parts| {
                parts.parts().all(|p| {
                    p.closed() || confirmation.complete_members.contains(&p.id)
                })
            })
            && let Some(host) = &self.native
        {
            use formo_core::model::GroupRemovalReview::*;
            let (whole, parts) = confirmation.group_review_owners();
            let instances: Vec<_> = confirmation
                .instances
                .iter()
                .map(|(_, id)| id.clone())
                .collect();
            match host.group_removal_review(
                session,
                revision,
                &confirmation.path,
                &parts,
                &whole,
                &instances,
            ) {
                ElementsOnly => {}
                EntireGroup => confirmation.remove_group = true,
                WouldEmptyParent => {
                    self.error = Some(self.t(
                        "This is the only member of its parent group. To remove both, exit editing and select the parent for review.",
                        "这是父组的唯一成员。如需同时移除这两个组，请退出编辑，单独选中父组再确认。",
                    ).into());
                    return;
                }
            }
        }
        if let Some(clip) = cut {
            if self
                .part_selection
                .as_ref()
                .is_some_and(|p| p.parts().any(|part| !part.vertices.is_empty()))
            {
                if confirmation.parts.is_none()
                    || !self.can_cut_native()
                    || !clip
                        .frozen
                        .as_ref()
                        .is_some_and(|g| g.independent() && !g.includes_group())
                {
                    return;
                }
                confirmation.cut_covered_corners = true;
            }
            if self.geometry_with_project_rows() {
                if !self.can_retain_project_rows() {
                    return;
                }
                confirmation.retained = Some(self.selected_project_rows());
            }
            confirmation.cut = Some(clip);
        } else {
            for index in self.selected_guides.keys() {
                let Some(row) = self.guide_label(&format!("guide:{index}")) else {
                    return;
                };
                confirmation.guides.push(row);
            }
        }
        self.error = None;
        self.dialog = Some(Dialog::Remove(confirmation));
    }

    pub(super) fn request_split_parts(&mut self, ctx: &egui::Context) {
        let (Some(id), Some(host), Some(session), Some(base)) = (
            self.split_component_target(),
            &self.native,
            &self.session,
            self.modeling.revision(),
        ) else {
            return;
        };
        if !self
            .outliner_groups
            .iter()
            .any(|g| g.parent.as_deref() == Some(id))
        {
            self.submit_split_parts(ctx, Vec::new());
            return;
        }
        let members = match host.split_review(session, base, id, self.chinese) {
            Ok(ids) => ids,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        let Some(mut state) =
            Confirmation::capture(session, base, &self.selected, &self.objects, vec![], vec![])
        else {
            return;
        };
        let children: HashMap<_, _> = self
            .outliner_groups
            .iter()
            .filter(|g| g.parent.as_deref() == Some(id))
            .map(|g| (&g.id, &g.name))
            .collect();
        let Some(rows) = members
            .into_iter()
            .map(|key| {
                let name = (*children.get(&key)?).clone();
                Some((key, name))
            })
            .collect::<Option<Vec<_>>>()
        else {
            return;
        };
        if rows.is_empty() {
            return;
        }
        state.split_members = Some(rows);
        self.dialog = Some(Dialog::Remove(state));
    }

    fn submit_split_parts(&mut self, ctx: &egui::Context, reviewed: Vec<String>) {
        let (Some(id), Some(session), Some(base)) = (
            self.split_component_target(),
            &self.session,
            self.modeling.revision(),
        ) else {
            return;
        };
        let job = Job::SplitParts {
            id: id.to_owned(),
            session: session.clone(),
            base: base.to_owned(),
            chinese: self.chinese,
            reviewed,
        };
        self.run(ctx, super::Action::ShowPanel(super::Panel::Parts));
        self.native_snapshot(
            ctx,
            job,
            Update::Edited {
                select_result: true,
                line: false,
            },
        );
    }

    pub(super) fn submit_removal(&mut self, ctx: &egui::Context, state: &mut Confirmation) {
        if self.busy
            || !self.is_native()
            || !state.still_current(
                self.session.as_deref(),
                self.modeling.revision(),
                &self.selected,
                &self.hidden_selection,
            )
            || self.python_console.edit_ids != state.path
            || !state.same_parts(self)
            || !state.same_rows(self)
            || state.hover.is_some()
                && (!self.same_hover_target(state) || !self.hover_scope_available())
        {
            self.cancel_hover_removal(state);
            return;
        }
        // The reviewed job owns its input. Withdraw the temporary highlight
        // before dispatch so an asynchronous refusal also leaves no selection.
        self.cancel_hover_removal(state);
        state.hover = None;
        if let Some(rows) = &state.split_members {
            self.submit_split_parts(ctx, rows.iter().map(|(key, _)| key.clone()).collect());
            return;
        }
        let job = if state.remove_group {
            let (whole, parts) = state.group_review_owners();
            Job::ConfirmedEmptyGroup {
                whole,
                instances: state.instances.iter().map(|(_, id)| id.clone()).collect(),
                session: state.session.clone(),
                base: state.revision.clone(),
                path: state.path.clone(),
                parts,
            }
        } else if state.parts.is_some()
            || state.retained.is_some()
            || !state.path.is_empty()
            || !state.guides.is_empty()
            || !state.labels.is_empty()
            || !state.dimensions.is_empty()
        {
            use crate::native::ReviewedExtras;
            let complete: Vec<_> = state
                .parts
                .iter()
                .flat_map(|p| p.parts())
                .filter(|p| !p.vertices.is_empty() && state.complete_members.contains(&p.id))
                .map(|p| p.id.clone())
                .collect();
            let reviewed = (!complete.is_empty()
                || state.retained.is_some()
                || state.parts.as_ref().is_some_and(|p| p.parts().any(|part| part.closed()))
                || !state.path.is_empty() && state.parts.is_none())
                .then(|| state.instances.iter().map(|(_, id)| id.clone()).collect());
            let extras = if state.cut_covered_corners || !complete.is_empty() {
                let Some(pick) = &state.parts else { return };
                let hits = pick
                    .parts()
                    .map(|p| (p.id.clone(), (!p.closed()).then_some(p.grip.anchor)))
                    .collect();
                if state.cut_covered_corners {
                    ReviewedExtras::CutCoveredCorners { hits }
                } else {
                    if state.cut.is_some() || state.path.is_empty() || self.tool == super::Tool::Erase {
                        return;
                    }
                    ReviewedExtras::RemoveMemberCorners { complete, hits }
                }
            } else if let Some(rows) = state.retained.take() {
                ReviewedExtras::KeepForCut(rows)
            } else {
                ReviewedExtras::Remove(crate::native::ReviewedRows {
                    guides: state.guides.iter().map(|(i, _)| *i).collect(),
                    labels: state.labels.iter().map(|(i, _)| *i).collect(),
                    dimensions: state.dimensions.iter().map(|(i, _)| *i).collect(),
                })
            };
            // The checked jobs receive all original rows, including vertices.
            // Only the kernel may omit covered corners from their erase plan.
            let (whole, parts) = if let Some(pick) = state.parts.take() {
                pick.split_owners()
            } else {
                (std::mem::take(&mut state.ids), Default::default())
            };
            Job::ConfirmedErase {
                reviewed,
                path: state.path.clone(),
                extras,
                whole,
                session: state.session.clone(),
                base: state.revision.clone(),
                parts,
            }
        } else {
            Job::ConfirmedRemoval {
                instances: state.instances.iter().map(|(_, id)| id.clone()).collect(),
                session: state.session.clone(),
                base: state.revision.clone(),
                ids: std::mem::take(&mut state.ids),
            }
        };
        let sequence = self.native_snapshot(
            ctx,
            job,
            Update::Edited {
                select_result: false,
                line: false,
            },
        );
        self.pending_cut = state.cut.take().map(|clip| (sequence, clip));
    }

    pub(super) fn removal_form(&mut self, ui: &mut Ui, state: &mut Confirmation) -> bool {
        if self.busy
            || self.confirm.is_some()
            || !self.is_native()
            || self.python_console.edit_ids != state.path
            || !state.same_parts(self)
            || !state.same_rows(self)
            || state.hover.is_some()
                && (!self.same_hover_target(state) || !self.hover_scope_available())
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
        let title = if state.split_members.is_some() {
            self.t("Replace members with parts?", "用零件替换原成员？")
        } else if state.remove_group {
            self.t("Remove the entire group?", "移除整个组？")
        } else if state.retained.is_some() {
            self.t("Cut geometry only?", "仅剪切几何体？")
        } else if state.cut.is_some() {
            self.t("Cut selected geometry?", "剪切所选几何？")
        } else if state.parts.is_some() {
            self.t("Delete selected geometry?", "删除所选几何？")
        } else {
            self.t("Delete selection?", "删除所选内容？")
        };
        chrome::dialog_title(ui, title);
        // Keep both decisions visible even when a cut lists an entire family.
        egui::ScrollArea::vertical()
            .id_salt((
                "removal",
                &state.session,
                &state.revision,
                &state.ids,
                title,
            ))
            .max_height((ui.ctx().content_rect().height() - 220.).clamp(64., 540.))
            .show(ui, |ui| self.removal_details(ui, state));
        let mut done = false;
        chrome::dialog_actions(ui, |ui| {
            let confirm = ui.add(chrome::dialog_primary(
                if state.split_members.is_some() {
                    self.t("Replace members", "确认替换成员")
                } else if state.remove_group && state.cut.is_some() {
                    self.t("Cut and remove group", "剪切并移除整个组")
                } else if state.remove_group {
                    self.t("Delete entire group", "确认删除整个组")
                } else if state.cut.is_some() {
                    self.t("Cut and delete", "确认剪切并删除")
                } else {
                    self.t("Confirm deletion", "确认删除")
                },
            ));
            #[cfg(all(feature = "standalone", feature = "qa-benchmark"))]
            ui.data_mut(|d| {
                let id = if state.split_members.is_some() {
                    "qa-review-split"
                } else if state.remove_group && state.path.len() > 1 {
                    "qa-review-nested-group"
                } else if state.remove_group {
                    "qa-review-mixed-group"
                } else {
                    "qa-review-deletion"
                };
                d.insert_temp(egui::Id::new(id), confirm.rect.center())
            });
            if confirm.clicked() {
                self.submit_removal(ui.ctx(), state);
                done = true;
            }
            done |= ui
                .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                .clicked();
        });
        done
    }

    fn removal_details(&self, ui: &mut Ui, state: &Confirmation) {
        if let Some(rows) = &state.split_members {
            ui.strong(&state.names[0]);
            ui.label(self.t(
                "The group stays in place. These members will be removed and their geometry reassigned to new parts. Numbered part names may change.",
                "父组保持原位。下列成员将被移除，几何将重新分配给新零件。自动生成的零件编号可能改变。",
            ));
            for (key, name) in rows {
                ui.label(name);
                ui.weak(key);
            }
            return;
        }
        if let Some(rows) = &state.retained
            && (!rows.dimensions.is_empty() || !rows.labels.is_empty())
        {
            let (d, l) = (rows.dimensions.len(), rows.labels.len());
            ui.strong(if self.chinese {
                format!("保留 {d} 个尺寸、{l} 个引线文字，不复制也不删除。")
            } else {
                format!("Dimensions kept: {d}, labels kept: {l}. They will not be copied or deleted.")
            });
        }
        if let Some(rows) = &state.retained && !rows.guides.is_empty() {
            let n = rows.guides.len();
            ui.strong(if self.chinese {
                format!("{n} 个辅助对象将留在原位，不会被复制或删除。")
            } else if n == 1 {
                "One guide stays in place. It will not be copied or deleted.".into()
            } else {
                format!("{n} guides stay in place. They will not be copied or deleted.")
            });
        }
        let frozen = state.cut.as_ref().and_then(|clip| clip.frozen.as_deref());
        let definitions = frozen.filter(|g| g.creates_definitions());
        if state.remove_group {
            let message = if state.path.len() > 1 {
                self.t(
                    "All contents are selected. This removes the group below and returns to its parent. Other members stay in place.",
                    "已选中组内全部内容。确认后将移除下方的组，返回父组编辑。其他成员保持原位。",
                )
            } else {
                self.t(
                    "All contents are selected. Confirm to remove this group and exit editing.",
                    "已选中全部内容。确认后将移除当前组并退出编辑。",
                )
            };
            ui.colored_label(chrome::colors(ui).warning, message);
            if let Some(id) = state.path.last() {
                ui.label(format!(
                    "{} · {}",
                    self.t("Current group", "当前组"),
                    self.edit_path.join(" / ")
                ));
                ui.weak(id);
            }
            if state.cut.is_some() {
                ui.label(self.t(
                    "Cut keeps the selected contents, including subgroups, without the enclosing group.",
                    "剪贴板保留所选内容及其中的子组，不含当前外组。",
                ));
            }
        }
        if state.cut.is_some() {
            if definitions.is_some_and(|g| g.permits_embedding()) {
                ui.label(self.t("Paste in an ordinary group or at the root. Fully cut components are recreated. Other instances stay linked to their remaining peers.",
                    "可在普通组内或顶层粘贴。全部剪走的组件会重建，其他实例仍与保留的实例联动。"));
            } else if definitions.is_some() {
                ui.label(self.t("Paste at the project root. In this project, fully cut components are recreated and other instances keep their links.",
                    "请在项目顶层粘贴。粘回本项目时，全部剪走的组件会重建，其他实例仍与保留的实例联动。"));
            } else if self.edit_instances.is_some() {
                ui.label(self.t(
                    "Remove the selection from every instance. One copy at the picked instance’s position goes to the clipboard. Paste inside to update every instance, or exit to paste one independent copy.",
                    "所有共享实例都会移除所选几何。剪贴板仅保留当前实例位置的一份副本，在组件内粘贴会更新所有实例，退出后可粘贴独立副本。",
                ));
            } else if !state.remove_group {
                ui.label(self.t("Only the selected geometry goes to this document’s clipboard after deletion succeeds.", "删除成功后，仅将所选几何放入当前文档的剪贴板。"));
            }
        }
        if let Some(parts) = &state.parts {
            let [selected_points, edges, faces] = parts.counts();
            let points: usize = parts
                .parts()
                .filter(|p| !state.complete_members.contains(&p.id))
                .map(|p| p.vertices.len())
                .sum();
            let removed_points = if state.cut_covered_corners { 0 } else { points };
            ui.label(format!(
                "{} {} · {} {} · {} {}",
                removed_points,
                self.t(if removed_points == 1 { "point" } else { "points" }, "个点"),
                edges,
                self.t(if edges == 1 { "edge" } else { "edges" }, "条边"),
                faces,
                self.t(if faces == 1 { "face" } else { "faces" }, "个面")
            ));
            let included = selected_points - points;
            if included > 0 && state.cut.is_none() {
                ui.label(if self.chinese {
                    format!("另有 {included} 个附选顶点随组内成员整件删除，不计入上方单独删除的点数。")
                } else {
                    let noun = if included == 1 { "vertex" } else { "vertices" };
                    format!("The point count above excludes {included} selected {noun} removed with entire group members.")
                });
            }
            if state.cut_covered_corners {
                ui.label(if self.chinese {
                    format!("附选顶点 {points} 个。仅剪切所选边和面，不单独删除这些顶点。")
                } else {
                    let corners = if points == 1 { "vertex" } else { "vertices" };
                    format!("Selection includes {points} additional {corners}. Only the selected edges and faces will be cut. Corners will not be deleted separately.")
                });
                if edges > 0 {
                    ui.label(self.t(
                        "Removing an edge may also remove adjacent faces or join compatible coplanar faces.",
                        "删除边可能移除相邻的面，或合并相容的共面区域。",
                    ));
                }
            } else if points > 0 {
                ui.label(self.t(
                    "Deleting a vertex also removes its incident edges and faces.",
                    "删除顶点会连带删除相连的边和面。",
                ));
                if edges > 0 {
                    ui.label(self.t(
                        "Removing a shared planar seam joins compatible faces.",
                        "删除共面分界边会合并相容的面。",
                    ));
                }
            } else if !state.remove_group && (state.retained.is_none() || edges > 0) {
                ui.label(self.t("Removing points or edges can also remove incident edges and faces. A shared planar seam joins compatible faces.",
                "删除点或边也可能移除相连的边和面。删除共面分界边会合并相容的面。"));
            }
        }
        let total = state.ids.len() + state.labels.len() + state.dimensions.len() + state.guides.len();
        let summary = if state.retained.is_none() {
            format!("{total} {}", self.t("selected", "项已选内容"))
        } else if self.chinese {
            format!("涉及 {total} 个对象")
        } else if total == 1 {
            "1 object affected".to_owned()
        } else {
            format!("{total} objects affected")
        };
        ui.label(format!("{} · {summary}", self.document_name));
        if !state.remove_group {
            self.show_scope_warning(ui);
        }
        if !state.guides.is_empty() {
            ui.label(format!(
                "{} · {}",
                self.t("Guides", "辅助对象"),
                state.guides.len()
            ));
        }
        self.list_other_instances(ui, state.ids.first());
        if !state.dimensions.is_empty() {
            ui.label(format!(
                "{} · {}",
                self.t("Dimensions", "尺寸"),
                state.dimensions.len()
            ));
            for (_, label) in &state.dimensions {
                ui.label(label);
            }
        }
        if !state.labels.is_empty() {
            ui.label(format!(
                "{} · {}",
                self.t("Leader labels", "引线文字"),
                state.labels.len()
            ));
            for (_, label) in &state.labels {
                ui.label(label);
            }
        }
        for (_, label) in &state.guides {
            ui.label(label);
        }
        let retained: std::collections::HashSet<_> = definitions
            .into_iter()
            .flat_map(|clip| clip.linked_instances())
            .collect();
        let mut paste_scope = frozen;
        for (name, id) in state.names.iter().zip(&state.ids) {
            let whole = state
                .parts
                .as_ref()
                .is_none_or(|p| p.parts().any(|part| &part.id == id && part.closed()));
            let terrain = whole && state.path.is_empty() && self.terrain_group(id);
            if terrain || whole && state.path.is_empty()
                && self.outliner_groups.iter().any(|g| &g.id == id && g.solid_text)
            {
                let scope = if terrain {
                    self.t(
                        "Entire terrain, including the surface and contour settings",
                        "删除整组地形、曲面和等高线设置",
                    )
                } else {
                    self.t(
                        "Entire sign, including all glyphs and text settings",
                        "删除整组立体字、全部字形和文字设置",
                    )
                };
                ui.label(format!("{name} · {scope}"));
                if terrain && self.terrain_has_survey(id) {
                    ui.label(self.t(
                        "The imported survey points stay in this project.",
                        "原始测量点将保留在本项目中。",
                    ));
                }
                if let Some(clip) = paste_scope.take() {
                    ui.label(if clip.permits_transfer(&[]) {
                        self.t(
                            "Paste at the project root. Keep this project open to paste into another.",
                            "请在项目顶层粘贴。跨项目粘贴前，请保持源项目打开。",
                        )
                    } else {
                        self.t(
                            "Paste at the root of this project only.",
                            "仅可粘贴到本项目顶层。",
                        )
                    });
                }
            } else if whole
                && self.can_enter_native(id)
                && self
                    .outliner_groups
                    .iter()
                    .any(|g| g.parent.as_ref() == Some(id))
            {
                let count = self
                    .outliner_groups
                    .iter()
                    .filter(|g| g.parent.as_ref() == Some(id))
                    .count();
                ui.label(format!(
                    "{name} · {} ({count})",
                    if state.remove_group {
                        self.t(
                            "Selected subgroup and all members",
                            "所选子组及全部成员，直属成员数",
                        )
                    } else {
                        self.t(
                            "Entire group including all children",
                            "删除整个组及全部成员，直属成员数",
                        )
                    }
                ));
            } else if whole
                && (!state.path.is_empty()
                    && state.instances.iter().any(|(_, selected)| selected == id)
                    || state.cut.is_some()
                        && self
                            .outliner_groups
                            .iter()
                            .any(|g| &g.id == id && g.component))
            {
                let label = if state.cut.is_none() {
                    self.t("Delete this instance only", "仅删除此实例")
                } else if definitions.is_some() && !retained.contains(id.as_str()) {
                    self.t("Entire component family", "整套组件实例")
                } else {
                    self.t("Cut this instance only", "仅剪切此实例")
                };
                ui.label(format!("{name} · {label}"));
            } else if let Some(parts) = &state.parts {
                let part = parts.parts().find(|p| &p.id == id);
                let member = state.complete_members.contains(id);
                let scope = if member {
                    self.t("Entire group member", "删除整个组内成员")
                } else if part.is_some_and(|p| p.whole) {
                    self.t("Entire object", "删除整件")
                } else {
                    self.t("Selected elements", "仅删除所选局部")
                };
                ui.label(format!("{name} · {scope}"));
            } else {
                ui.label(name);
            }
            ui.weak(id);
        }
        if !state.instances.is_empty() {
            ui.separator();
            ui.label(if state.path.is_empty() {
                self.t(
                    "Instances inside the selected groups. Unselected instances stay in place.",
                    "以下实例将随所选组一起移除。未选实例保留。",
                )
            } else {
                self.t(
                    "Only the listed instances will be removed. Other instances stay in place.",
                    "只移除以下组件实例。其他同定义实例保留。",
                )
            });
            for (name, id) in &state.instances {
                ui.label(name);
                ui.weak(id);
            }
        }
        ui.label(self.t(
            "Undo restores the whole selection. Referenced objects prevent the entire operation.",
            "可一次撤销。若构件仍被尺寸、组件或插件引用，整批都将保留。",
        ));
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
        let pending = Confirmation::capture(
            "session",
            "rev",
            &ids,
            std::slice::from_ref(&item),
            vec![],
            vec![],
        )
        .unwrap();
        assert!(pending.still_current(Some("session"), Some("rev"), &ids, &[]));
        assert!(!pending.still_current(Some("session"), Some("rev"), &ids, &["post".into()]));
        assert!(!pending.still_current(Some("session"), Some("rev"), &["post".into()], &[]));
        assert!(!pending.still_current(Some("session"), Some("next"), &ids, &[]));
        assert!(!pending.still_current(Some("new"), Some("rev"), &ids, &[]));
        assert!(!pending.still_current(None, None, &ids, &[]));
        assert!(
            Confirmation::capture(
                "session",
                "rev",
                &[],
                std::slice::from_ref(&item),
                vec![],
                vec![]
            )
            .is_none()
        );
        assert!(
            Confirmation::capture(
                "session",
                "rev",
                &ids,
                &[Object {
                    editable: false,
                    ..item
                }],vec![],vec![]
            )
            .is_none()
        );
    }
}
