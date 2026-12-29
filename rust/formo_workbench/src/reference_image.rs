//! Place a native or session-uploaded picture as a reference, never as an editable face.
use super::{Tool, Workbench};
use crate::{
    api,
    viewport::{ConstructionPoint, ViewportResponse, ViewportTool},
};
use eframe::egui::{self, Context, Ui};
use glam::{DVec3, Vec3};
use serde::Deserialize;
use serde_json::json;
use std::sync::mpsc;

#[derive(Deserialize)]
struct Upload {
    texture: String,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    tile: Option<std::sync::Arc<formo_core::model::textures::Tile>>,
    width: u32,
    height: u32,
}

type Reply = Result<Option<(Upload, String)>, String>;

#[derive(Default)]
pub(super) struct ReferenceImage {
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) selected: Vec<SelectedReference>,
    request: Option<mpsc::Receiver<Reply>>,
    #[cfg(not(target_arch = "wasm32"))]
    native_base: Option<String>,
    pub(super) face_me: bool,
    #[cfg(not(target_arch = "wasm32"))]
    figure: Option<(f64, egui::TextureHandle)>,
    draft: Option<(Upload, String)>,
    corner: Option<ConstructionPoint>,
    hover: Option<Vec3>,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy)]
pub(super) enum Property {
    Size,
    Opacity,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy)]
pub(super) enum Decision {
    Explode,
    Delete,
    UnlockAndDelete,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, PartialEq)]
pub(super) struct SelectedReference {
    session: String,
    revision: String,
    texture: String,
    origin: [f64; 3],
    axes: [[f64; 3]; 2],
    pub(super) size: [f64; 2],
    pub(super) material: String,
    pub(super) layer: String,
    pub(super) opacity: u8,
}

#[cfg(not(target_arch = "wasm32"))]
impl Workbench {
    pub(super) fn reference_selection(&self) -> &[SelectedReference] {
        let rows = &self.reference_image.selected;
        if self.edit_path.is_empty()
            && matches!(self.tool, Tool::Select | Tool::Move | Tool::Rotate | Tool::Scale)
            && rows.iter().all(|pick| self.session.as_ref() == Some(&pick.session)
                && self.modeling.revision() == Some(pick.revision.as_str())
                && self.viewport.visible_reference(&pick.material).is_some_and(|(key, row)| {
                    !row.locked && key == pick.texture && row.layer == pick.layer && row.opacity == pick.opacity
                        && row.origin == pick.origin && [row.u, row.v] == pick.axes
                }))
        {
            rows
        } else {
            &[]
        }
    }

    // Property dialogs, deletion and other single-image commands never
    // implicitly narrow a selection to its first picture.
    pub(super) fn current_reference(&self) -> Option<&SelectedReference> {
        match self.reference_selection() {
            [one] => Some(one),
            _ => None,
        }
    }

    pub(super) fn select_reference(&mut self, row: &formo_core::model::textures::Reference, modifiers: egui::Modifiers) {
        self.select_references(std::slice::from_ref(row), modifiers);
    }

    pub(super) fn select_references(&mut self, rows: &[formo_core::model::textures::Reference], modifiers: egui::Modifiers) {
        if self.busy || !self.edit_path.is_empty() || !matches!(self.tool, Tool::Select | Tool::Move | Tool::Rotate | Tool::Scale) {
            return;
        }
        let combine = self.tool == Tool::Select && (modifiers.ctrl || modifiers.shift);
        if combine && (!self.selected.is_empty() || !self.hidden_selection.is_empty() || !self.selected_guides.is_empty()
            || !self.annotations.selected_labels.is_empty() || !self.annotations.selected_dimensions.is_empty()
            || self.annotations.selected_plane.is_some()) {
            return;
        }
        let mut next = if combine { self.reference_selection().to_vec() } else { Vec::new() };
        for row in rows {
            if row.locked { return; }
            if let Some(i) = next.iter().position(|p| p.material == row.material) {
                if modifiers.shift { next.remove(i); }
            } else if !(combine && modifiers.ctrl && modifiers.shift) {
                let Some(pick) = self.bind_reference(row) else { return };
                next.push(pick);
            }
        }
        // Direct M and Q grabs must keep the captured press.
        if matches!(self.tool, Tool::Select | Tool::Scale) {
            self.select(None, egui::Modifiers::NONE);
        }
        self.group_click = None;
        self.reference_image.selected = next;
    }

    fn bind_reference(&self, row: &formo_core::model::textures::Reference) -> Option<SelectedReference> {
        let (texture, _) = self.viewport.visible_reference(&row.material)?;
        Some(SelectedReference {
            texture: texture.to_owned(),
            session: self.session.clone()?,
            revision: self.modeling.revision()?.to_owned(),
            material: row.material.clone(),
            layer: row.layer.clone(),
            opacity: row.opacity,
            origin: row.origin,
            axes: [row.u, row.v],
            size: row.size(),
        })
    }

    pub(super) fn restore_reference_layer_pick(&mut self, materials: &[String]) {
        // Layer history preserves the original material keys. Rebind them all
        // to the new snapshot, including pictures already on the chosen layer.
        self.select([], egui::Modifiers::NONE);
        if !self.edit_path.is_empty() || !matches!(self.tool, Tool::Select | Tool::Move | Tool::Rotate | Tool::Scale) {
            return;
        }
        let mut picks = Vec::with_capacity(materials.len());
        for material in materials {
            let Some((_, row)) = self.viewport.visible_reference(material) else { return };
            if row.locked { return; }
            let Some(pick) = self.bind_reference(row) else { return };
            if !self.can_edit_reference(&pick) { return; }
            picks.push(pick);
        }
        self.reference_image.selected = picks;
    }

    pub(super) fn refresh_reference_selection(&mut self, layer_controls_only: bool) {
        let previous = std::mem::take(&mut self.reference_image.selected);
        let mut refreshed = Vec::with_capacity(previous.len());
        let mut changed = false;
        for pick in previous {
            let Some((key, row)) = self.viewport.visible_reference(&pick.material) else { return };
            if self.session.as_ref() != Some(&pick.session) || row.locked || key != pick.texture
                || (!layer_controls_only && row.layer != pick.layer)
            {
                return;
            }
            // A picture lying in the fixed plane of a shared grip can stay put.
            changed |= row.opacity != pick.opacity || row.origin != pick.origin || [row.u, row.v] != pick.axes;
            let Some(current) = self.bind_reference(row) else { return };
            refreshed.push(current);
        }
        // Recheck every member before restoring the click order. Hiding or
        // locking a selected layer cannot leave a partial transform target.
        if (changed || layer_controls_only) && refreshed.iter().all(|p| self.can_edit_reference(p)) {
            self.reference_image.selected = refreshed;
        }
    }

    pub(super) fn can_edit_reference(&self, pick: &SelectedReference) -> bool {
        !self.busy && self.layers.iter().any(|l| l.name == pick.layer && l.visible && !l.locked)
    }

    pub(super) fn grab_reference(&mut self, ctx: &Context, response: &ViewportResponse) -> bool {
        use super::Gesture;
        if !matches!(self.tool, Tool::Move | Tool::Rotate) || !matches!(self.gesture, Gesture::Idle) {
            return false;
        }
        let Some((_, image)) = &response.reference_pick else { return false };
        if self.reference_selection().is_empty() {
            self.select_reference(image, egui::Modifiers::NONE);
        }
        let images = self.reference_selection();
        let Some(pick) = images.first().filter(|p| p.material == image.material) else { return true };
        if images.iter().any(|p| !self.can_edit_reference(p)) {
            self.error = Some(self.t("Image on a locked layer.", "图片所在图层已锁定。").into());
            return true;
        }
        if self.alternate_mode {
            self.error = Some(self.t("Image copying is unavailable. Turn off copy mode.", "暂不支持复制图片，请关闭复制模式。").into());
            return true;
        }
        let target = response.anchor.or_else(|| response.point.map(Into::into));
        if self.tool == Tool::Rotate {
            let Some(center) = target.filter(|_| response.clicked) else { return true };
            self.gesture = Gesture::Rotate {
                ids: vec![],
                center,
                arm: None,
                preview_angle: None,
                outline: None,
                section: None,
                selection: Some(super::modeling_tools::RotationTarget::Image(images.to_vec())),
                rows: None,
            };
            self.array_seed = None;
            self.error = None;
            self.value_point = None;
            return true;
        }
        let Some(anchor) = response.drag_anchor.as_ref().map(|(_, p)| *p).or(target) else { return true };
        let grip = crate::viewport::LinkedGrip {
            kind: "image", ..crate::viewport::LinkedGrip::guide(0, anchor)
        };
        self.gesture = Gesture::MoveReference { grip, revision: pick.revision.clone() };
        self.array_seed = None;
        self.error = None;
        self.value_point = response.drag_anchor.as_ref().and(target);
        if response.transform_released && let Some(to) = target {
            self.move_linked(ctx, self.viewport.linked_delta(anchor, to).to_array());
        }
        true
    }

    pub(super) fn reference_spans(&self) -> Option<[f64; 3]> {
        match self.reference_selection() {
            [] => None,
            [one] => Some([one.size[0], one.size[1], 0.]),
            images => Some(self.viewport.picture_box(images.iter().map(|p| p.material.as_str()))?.spans()),
        }
    }

    pub(super) fn scale_reference(
        &mut self, ctx: &Context, grip: crate::viewport::ScaleGrip, factors: [f64; 3],
    ) {
        let images = self.reference_selection();
        let bound = match &self.gesture {
            super::Gesture::Idle => true,
            super::Gesture::Scale { image: Some(bound), .. } => bound == images,
            _ => false,
        };
        let Some(spans) = self.reference_spans().filter(|_| bound && self.selected.is_empty()
            && self.hidden_selection.is_empty() && self.selected_guides.is_empty()
            && images.iter().all(|pick| self.can_edit_reference(pick))) else {
            self.cancel_transform();
            self.error = Some(self.t("Pick the images again.", "请重新选取图片。").into());
            return;
        };
        let anchor = grip.fractions(self.alternate_mode);
        let pictures: Vec<_> = images.iter().map(|p| p.material.clone()).collect();
        let mut request = formo_api::Request::new(formo_api::Action::Apply);
        request.base = Some(images[0].revision.clone());
        request.unit = formo_api::Unit::M;
        request.steps.push(if let [material] = pictures.as_slice() {
            formo_api::Step::ScaleReferenceImage {
                material: material.clone(), anchor: [anchor[0],anchor[1]], factors: [factors[0],factors[1]],
            }
        } else {
            formo_api::Step::ScaleReferenceImages { materials: pictures.clone(), anchor, factors }
        });
        let spec = super::modeling_tools::ScaleInput {
            target: super::modeling_tools::ScaleTarget::Pictures(pictures), grip, uniform: self.scale_uniform, spans,
            original_scale: [1.; 3],
        };
        let profile = super::DrawnProfile::Scale(Box::new(spec));
        self.pending_gesture = Some(super::Gesture::ProfileCommitted(profile, None));
        self.submit_native(ctx, request, api::Update::Edited { select_result: false, line: false });
    }

    pub(super) fn rotate_reference(
        &mut self, ctx: &Context, images: Vec<SelectedReference>, center: crate::viewport::PlaneAnchor, degrees: f64,
    ) {
        if self.alternate_mode {
            self.error = Some(self.t("Image copying is unavailable. Turn off copy mode.", "暂不支持复制图片，请关闭复制模式。").into());
            return;
        }
        if images.is_empty() || self.reference_selection() != images || images.iter().any(|p| !self.can_edit_reference(p))
            || !self.selected.is_empty() || !self.selected_guides.is_empty() || !self.hidden_selection.is_empty()
        {
            self.cancel_transform();
            self.error = Some(self.t("Pick the image again.", "请重新选取图片。").into());
            return;
        }
        let mut request = formo_api::Request::new(formo_api::Action::Apply);
        request.base = Some(images[0].revision.clone());
        request.unit = formo_api::Unit::M;
        request.steps.push(formo_api::Step::RotateReferenceImages {
            materials: images.into_iter().map(|p| p.material).collect(), pivot: center.position,
            axis: formo_api::RotationAxis::Direction(center.normal), degrees,
        });
        self.pending_gesture = Some(super::Gesture::Idle);
        self.submit_native(ctx, request, api::Update::Edited { select_result: false, line: false });
    }

    pub(super) fn move_reference(&mut self, ctx: &Context, revision: &str, delta: [f64; 3]) {
        if self.alternate_mode {
            self.error = Some(self.t("Image copying is unavailable. Turn off copy mode.", "暂不支持复制图片，请关闭复制模式。").into());
            return;
        }
        let images = self.reference_selection();
        if images.is_empty() || images.iter().any(|p| p.revision != revision || !self.can_edit_reference(p)) {
            self.cancel_transform();
            self.error = Some(self.t("Pick the images again.", "请重新选取图片。").into());
            return;
        }
        if DVec3::from(delta).length() <= 0.0001 { return; }
        let mut request = formo_api::Request::new(formo_api::Action::Apply);
        request.base = Some(revision.to_owned());
        request.unit = formo_api::Unit::M;
        request.steps.push(formo_api::Step::MoveReferenceImages {
            materials: images.iter().map(|p| p.material.clone()).collect(), delta,
        });
        self.pending_gesture = Some(super::Gesture::Idle);
        self.submit_native(ctx, request, api::Update::Edited { select_result: false, line: false });
    }

    pub(super) fn can_edit_reference_property(&self, pick: &SelectedReference) -> bool {
        self.can_edit_reference(pick) && matches!(self.gesture, super::Gesture::Idle)
    }

    pub(super) fn reference_dimension(&self, metres: f64) -> String {
        let units = &self.units.document;
        // Prefer the document format, but keep a typed calibration visible
        // even when the drawing rounds dimensions to whole centimetres.
        for format in [&units.length, &units.length.for_cut_list()] {
            let label = format.format(metres);
            if units.parse_native("length", &label).is_some_and(|x| (x-metres).abs() < 1e-9) {
                return label;
            }
        }
        let mm = format!("{:.6}", metres * 1000.);
        let mm = format!("{} mm", mm.trim_end_matches('0').trim_end_matches('.'));
        if units.decimal_comma() { mm.replace('.', ",") } else { mm }
    }

    pub(super) fn edit_reference_property(&mut self, pick: SelectedReference, field: Property) {
        if self.current_reference() != Some(&pick) || !self.can_edit_reference_property(&pick) {
            return;
        }
        let text = match field {
            Property::Opacity => pick.opacity.to_string(),
            Property::Size => self.reference_dimension(pick.size[0]),
        };
        self.dialog = Some(super::actions::Dialog::ReferenceProperty { field, text, pick, focus: true });
    }

    pub(super) fn bind_locked_image_menu(&self, response: &egui::Response, note_hit: bool) {
        // Replace the previous menu's target even when a note takes precedence.
        let pick = response.interact_pointer_pos()
            .filter(|_| !note_hit && self.tool == Tool::Select && self.is_native() && self.edit_path.is_empty()
                && !self.reference_image.active() && matches!(self.gesture, super::Gesture::Idle))
            .and_then(|p| self.viewport.locked_reference_at(p, |name| {
                self.layers.iter().any(|l| l.name == name && l.visible && !l.locked)
            }))
            .and_then(|row| self.bind_reference(row));
        response.ctx.data_mut(|d| d.insert_temp(response.id.with("unlock_image"), pick));
    }

    fn locked_reference_matches(&self, pick: &SelectedReference) -> bool {
        self.tool == Tool::Select && self.edit_path.is_empty() && self.can_edit_reference_property(pick)
            && self.viewport.visible_reference(&pick.material).is_some_and(|(_, row)| {
                row.locked && self.bind_reference(row).as_ref() == Some(pick)
            })
    }

    pub(super) fn unlock_image_menu(&mut self, ui: &mut Ui, id: egui::Id) -> bool {
        let Some(pick) = ui.data(|d| d.get_temp::<Option<SelectedReference>>(id.with("unlock_image"))).flatten()
        else { return false };
        if !self.locked_reference_matches(&pick) {
            return false;
        }
        let label = format!("{} · {}", self.t("Unlock image", "解锁图片"), pick.material);
        let button = crate::chrome::menu_row(ui, &label, "", false, true);
        #[cfg(feature = "qa-benchmark")]
        ui.data_mut(|d| d.insert_temp(egui::Id::new("qa-ref-unlock"), button.rect.center()));
        if button.clicked() {
            ui.close();
            self.set_reference_lock(ui.ctx(), pick, false);
            return true;
        }
        let label = format!("{} · {}", self.t("Unlock and delete image…", "解锁并删除图片…"), pick.material);
        let remove = crate::chrome::menu_row(ui, &label, "", false, true);
        #[cfg(feature = "qa-benchmark")]
        ui.data_mut(|d| d.insert_temp(egui::Id::new("qa-ref-locked-remove"), remove.rect.center()));
        if remove.clicked() {
            ui.close();
            self.dialog = Some(super::actions::Dialog::ReviewReference(vec![pick], Decision::UnlockAndDelete));
            return true;
        }
        ui.separator();
        false
    }

    fn set_reference_lock(&mut self, ctx: &Context, pick: SelectedReference, locked: bool) {
        let mut request = formo_api::Request::new(formo_api::Action::Apply);
        request.base = Some(pick.revision);
        if !locked {
            self.pending_gesture = Some(super::Gesture::ReferenceUnlocked(pick.material.clone()));
        }
        request.steps.push(formo_api::Step::SetReferenceLock { material: pick.material, locked });
        self.submit_native(ctx, request, api::Update::Edited { select_result: false, line: false });
    }

    pub(super) fn request_reference_removal(&mut self) -> bool {
        let rows = self.reference_selection();
        if rows.is_empty() { return false; }
        if rows.iter().all(|p| self.can_edit_reference_property(p)) {
            self.dialog = Some(super::actions::Dialog::ReviewReference(rows.to_vec(), Decision::Delete));
        }
        true
    }

    pub(super) fn review_image_explosion(&mut self) {
        let rows = self.reference_selection();
        if !rows.is_empty() && rows.iter().all(|p| self.can_edit_reference_property(p)) {
            self.dialog = Some(super::actions::Dialog::ReviewReference(rows.to_vec(), Decision::Explode));
        }
    }

    pub(super) fn lock_reference_selection(&mut self, ctx: &Context) {
        let rows = self.reference_selection();
        if rows.is_empty() || !rows.iter().all(|p| self.can_edit_reference_property(p)) { return; }
        if let [one] = rows { return self.set_reference_lock(ctx, one.clone(), true); }
        let mut request = formo_api::Request::new(formo_api::Action::Apply);
        request.base = Some(rows[0].revision.clone());
        request.steps.push(formo_api::Step::LockReferenceImages {
            materials: rows.iter().map(|p| p.material.clone()).collect(),
        });
        self.submit_native(ctx, request, api::Update::Edited { select_result: false, line: false });
    }

    pub(super) fn multi_reference_menu(&mut self, ui: &mut Ui) {
        use super::Action;
        for (action, _id) in [
            (Action::Explode, "qa-ref-multi-explode"),
            (Action::Lock, "qa-ref-multi-lock"),
            (Action::Delete, "qa-ref-multi-remove"),
        ] {
            let label = if action == Action::Delete {
                self.t("Delete images…", "删除多张图片…")
            } else { action.label(self) };
            let shortcut = self.shortcuts.label(action, ui.ctx());
            let allowed = self.enabled(action, ui.ctx());
            let response = crate::chrome::menu_row(ui, label, &shortcut, false, allowed);
            #[cfg(feature = "qa-benchmark")]
            ui.data_mut(|d| d.insert_temp(egui::Id::new(_id), response.rect.center()));
            if allowed && response.clicked() {
                ui.close();
                self.run(ui.ctx(), action);
                break;
            }
        }
    }

    pub(super) fn group_reference(&mut self, ctx: &Context, component: Option<String>) {
        let images = self.reference_selection();
        if images.is_empty() || !images.iter().all(|p| self.can_edit_reference_property(p)) { return; }
        let mut request = formo_api::Request::new(formo_api::Action::Apply);
        request.base = Some(images[0].revision.clone());
        request.steps.push(formo_api::Step::GroupReferenceImages {
            materials: images.iter().map(|p| p.material.clone()).collect(), component,
        });
        self.submit_native(ctx, request, api::Update::Edited { select_result: true, line: false });
    }

    pub(super) fn picture_to_release(&self) -> Option<&str> {
        let [id] = self.selected.as_slice() else { return None };
        (self.edit_path.is_empty() && self.viewport.contains_picture(id)
            && !self.outliner_groups.iter().any(|g| g.id == *id && g.billboard)
            && !self.outliner_groups.iter().any(|g| g.parent.as_ref() == Some(id)))
            .then_some(id.as_str())
    }

    pub(super) fn release_picture(&mut self, ctx: &Context) {
        let (Some(id), Some(session), Some(base)) =
            (self.picture_to_release(), self.session.clone(), self.modeling.revision()) else { return };
        let job = crate::native::Job::ReleasePicture { session, base: base.to_owned(), id: id.to_owned() };
        let previous = self.viewport.loose_images().map(|row| row.material.clone()).collect();
        self.pending_gesture = Some(super::Gesture::PictureReleased(previous));
        self.native_snapshot(ctx, job, api::Update::Edited { select_result: false, line: false });
    }

    pub(super) fn reference_menu(&mut self, ui: &mut Ui) {
        let Some(pick) = self.current_reference().cloned() else {
            ui.close();
            return;
        };
        let allowed = self.can_edit_reference_property(&pick);
        for (field, label, _id) in [
            (Property::Size, self.t("Image size…", "图片尺寸…"), "qa-ref-size"),
            (Property::Opacity, self.t("Image opacity…", "图片不透明度…"), "qa-ref-opacity"),
        ] {
            let edit = crate::chrome::menu_row(ui, label, "", false, allowed);
            #[cfg(feature = "qa-benchmark")]
            ui.data_mut(|d| d.insert_temp(egui::Id::new(_id), edit.rect.center()));
            if allowed && edit.clicked() {
                ui.close();
                self.edit_reference_property(pick, field);
                return;
            }
        }
        self.menu_item(ui, super::Action::MakeGroup);
        self.menu_item(ui, super::Action::MakeComponent);
        self.menu_item(ui, super::Action::AssignLayer);
        let explode = crate::chrome::menu_row(ui, self.t("Explode Image", "炸开图片"), "", false, allowed);
        #[cfg(feature = "qa-benchmark")]
        ui.data_mut(|d| d.insert_temp(egui::Id::new("qa-ref-explode"), explode.rect.center()));
        if allowed && explode.clicked() {
            ui.close();
            self.review_image_explosion();
            return;
        }
        let lock = crate::chrome::menu_row(ui, self.t("Lock image", "锁定图片"), "", false, allowed);
        #[cfg(feature = "qa-benchmark")]
        ui.data_mut(|d| d.insert_temp(egui::Id::new("qa-ref-lock"), lock.rect.center()));
        if allowed && lock.clicked() {
            ui.close();
            self.set_reference_lock(ui.ctx(), pick, true);
            return;
        }
        let remove = crate::chrome::menu_row(ui, self.t("Delete image…", "删除图片…"), "Delete", false, allowed);
        #[cfg(feature = "qa-benchmark")]
        ui.data_mut(|d| d.insert_temp(egui::Id::new("qa-ref-remove"), remove.rect.center()));
        if allowed && remove.clicked() {
            ui.close();
            self.request_reference_removal();
            return;
        }
        self.menu_item(ui, super::Action::FitSelection);
        self.menu_item(ui, super::Action::SelectNone);
    }

    pub(super) fn review_reference_form(
        &mut self, ui: &mut Ui, rows: &[SelectedReference], decision: Decision,
    ) -> bool {
        use crate::chrome;
        let Some(pick) = rows.first() else { return true };
        let multiple = rows.len() > 1;
        let unlock = matches!(decision, Decision::UnlockAndDelete);
        if unlock {
            if multiple || !self.locked_reference_matches(pick) { return true; }
        } else if self.reference_selection() != rows || !rows.iter().all(|p| self.can_edit_reference_property(p)) {
            return true;
        }
        let ctx = ui.ctx().clone();
        ui.set_width(chrome::dialog_width(&ctx, 374.));
        let (title, confirm, _id) = match decision {
            Decision::Explode if multiple => (self.t("Explode selected images?", "炸开所选图片？"),
                self.t("Explode", "炸开"), "qa-ref-explode-confirm"),
            Decision::Delete if multiple => (self.t("Delete selected images?", "删除所选图片？"),
                self.t("Confirm deletion", "确认删除"), "qa-ref-remove-confirm"),
            Decision::Explode => (self.t("Explode Image", "炸开图片"),
                self.t("Explode", "炸开"), "qa-ref-explode-confirm"),
            Decision::Delete => (self.t("Delete image?", "删除图片？"),
                self.t("Confirm deletion", "确认删除"), "qa-ref-remove-confirm"),
            Decision::UnlockAndDelete => (self.t("Unlock and delete this image?", "解锁并删除这张图片？"),
                self.t("Unlock and delete", "解锁并删除"), "qa-ref-locked-remove-confirm"),
        };
        chrome::dialog_title(ui, title);
        if multiple {
            ui.strong(format!("{} {}", rows.len(), self.t("images", "张图片")));
            egui::ScrollArea::vertical().max_height(178.).show(ui, |ui| {
                for (i, row) in rows.iter().enumerate() {
                    ui.add(egui::Label::new(format!("{}. {}", i+1, row.material)).wrap());
                    ui.weak(format!("{} · {}", self.t("Layer", "图层"), row.layer));
                }
            });
        } else {
            ui.strong(&pick.material);
            ui.weak(format!("{} · {}", self.t("Layer", "图层"), pick.layer));
        }
        let explode = matches!(decision, Decision::Explode);
        ui.label(if multiple && explode {
            self.t(
                "Replace each listed picture with a separate group containing one face textured on both sides? Traced geometry stays separate.",
                "将以上每张底图各自替换为一个独立组？每组包含一张双面贴图的面，已描绘的几何保持独立。",
            )
        } else if multiple {
            self.t(
                "Remove only the listed placements. Source files, materials, painted faces and traced geometry will stay intact.",
                "只移除以上底图。保留源文件、材质、已有涂装和描绘的几何。",
            )
        } else if explode {
            self.t(
                "Replace this reference with a group containing one face textured on both sides? Traced geometry will stay separate.",
                "将这张底图替换为一个独立组？组内包含一张双面贴图的面，已描绘的几何保持独立。",
            )
        } else {
            self.t(
                "Only this image placement will be removed. The source file, materials, painted faces and traced geometry will stay intact.",
                "只移除这张底图。保留源文件、材质、已有涂装和描绘的几何。",
            )
        });
        let mut apply = false;
        let mut cancel = false;
        chrome::dialog_actions(ui, |ui| {
            let ok = ui.add(chrome::dialog_primary(confirm));
            #[cfg(feature = "qa-benchmark")]
            ui.data_mut(|d| d.insert_temp(egui::Id::new(_id), ok.rect.center()));
            apply = ok.clicked();
            cancel = ui.add(chrome::dialog_secondary(self.t("Cancel", "取消"))).clicked();
        });
        if cancel || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            return true;
        }
        if apply {
            let session = pick.session.clone();
            let base = pick.revision.clone();
            let materials = rows.iter().map(|row| row.material.clone()).collect();
            let job = if explode {
                crate::native::Job::ConfirmedImageExplosion { session, base, materials }
            } else {
                crate::native::Job::ConfirmedImageRemoval { session, base, materials, unlock }
            };
            self.native_snapshot(&ctx, job, api::Update::Edited { select_result: explode, line: false });
        }
        apply
    }

    pub(super) fn reference_property_form(
        &mut self, ui: &mut Ui, field: Property, pick: &SelectedReference, text: &mut String, focus: &mut bool,
    ) -> bool {
        use crate::chrome;
        if self.current_reference() != Some(pick) || !self.can_edit_reference_property(pick) {
            return true;
        }
        let ctx = ui.ctx().clone();
        ui.set_width(chrome::dialog_width(&ctx, 340.));
        let (title, _id) = match field {
            Property::Size => (self.t("Image size", "图片尺寸"), "qa-ref-width"),
            Property::Opacity => (self.t("Image opacity", "图片不透明度"), "qa-ref-percent"),
        };
        chrome::dialog_title(ui, title);
        ui.label(&pick.material);
        let percent_value = |s: &str| s.trim().trim_end_matches('%').parse::<u8>().ok().filter(|v| (5..=100).contains(v));
        let edit = ui.horizontal(|ui| match field {
            Property::Size => {
                ui.label(self.t("Width", "宽度"));
                ui.add(chrome::dialog_input(egui::TextEdit::singleline(text).char_limit(96)).desired_width(205.))
            }
            Property::Opacity => {
                let mut percent = percent_value(text).unwrap_or(pick.opacity);
                if ui.add(egui::Slider::new(&mut percent, 5..=100).step_by(5.).show_value(false)).changed() {
                    *text = percent.to_string();
                }
                let edit = ui.add(chrome::dialog_input(egui::TextEdit::singleline(text).char_limit(4)).desired_width(60.));
                ui.label("%");
                edit
            }
        }).inner;
        #[cfg(feature = "qa-benchmark")]
        ui.data_mut(|d| d.insert_temp(egui::Id::new(_id), edit.rect.center()));
        if std::mem::take(focus) {
            edit.request_focus();
            if let Some(mut state) = egui::TextEdit::load_state(&ctx, edit.id) {
                state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()),
                )));
                state.store(&ctx, edit.id);
            }
        }
        let material = pick.material.clone();
        let proposal = match field {
            Property::Size => {
                let units = &self.units.document;
                let width = if *text == self.reference_dimension(pick.size[0]) {
                    // The editable label may have a sub-nanometre rounding tail.
                    Some(pick.size[0])
                } else {
                    units.parse_native("length", text)
                };
                let value = width.and_then(|width| {
                    let (height, changed) = self.viewport.resized_reference(&material, width)?;
                    ui.label(format!("{}  {}", self.t("Height", "高度"), self.reference_dimension(height)));
                    ui.weak(self.t("Keep the first corner and the original image ratio.", "固定第一个角点，保持原图比例。"));
                    Some(changed.then_some(formo_api::Step::ResizeReferenceImage { material, width }))
                });
                if value.is_none() {
                    ui.colored_label(chrome::colors(ui).marker, self.t("Check the width and image precision.", "请检查宽度和图片精度。"));
                }
                value
            }
            Property::Opacity => {
                let value = percent_value(text);
                if value.is_none() {
                    ui.colored_label(chrome::colors(ui).marker, self.t("Enter 5 to 100%.", "请输入 5 至 100 之间的整数。"));
                }
                value.map(|percent| (percent != pick.opacity).then_some(formo_api::Step::SetReferenceOpacity { material, percent }))
            }
        };
        let mut apply = false;
        let mut cancel = false;
        chrome::dialog_actions(ui, |ui| {
            let ok = ui.add_enabled(proposal.is_some(), chrome::dialog_primary(self.t("Confirm", "确认")));
            apply = ok.clicked() || ctx.input(|i| i.key_pressed(egui::Key::Enter));
            cancel = ui.add(chrome::dialog_secondary(self.t("Cancel", "取消"))).clicked();
        });
        if cancel || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            return true;
        }
        if apply && let Some(step) = proposal {
            if let Some(step) = step {
                let mut request = formo_api::Request::new(formo_api::Action::Apply);
                request.unit = formo_api::Unit::M;
                request.base = Some(pick.revision.clone());
                request.steps.push(step);
                self.submit_native(&ctx, request, api::Update::Edited { select_result: false, line: false });
            }
            return true;
        }
        false
    }
}

impl ReferenceImage {
    pub(super) fn active(&self) -> bool {
        self.draft.is_some()
    }

    pub(super) fn figure_height(&self) -> Option<f64> {
        #[cfg(not(target_arch = "wasm32"))]
        return self.figure.as_ref().map(|(h,_)| *h);
        #[cfg(target_arch = "wasm32")]
        None
    }

    pub(super) fn sizing(&self) -> bool {
        self.corner.is_some()
    }

    pub(super) fn viewport_tool(&self) -> Option<ViewportTool<'static>> {
        self.active()
            .then_some(ViewportTool::ReferenceImage(self.corner))
    }

    fn frame(&self, free: bool, size: &[f64]) -> Option<[DVec3; 3]> {
        let (image, _) = self.draft.as_ref()?;
        let start = self.corner?;
        let origin = Vec3::from(start.position).as_dvec3();
        if self.face_me {
            let height = match size {
                [] => self.hover?.as_dvec3().distance(origin),
                [height] => *height,
                _ => return None,
            };
            let width = height * f64::from(image.width) / f64::from(image.height);
            return ((0.05..=500.).contains(&height) && (0.0001..=1e5).contains(&width))
                .then_some([origin, DVec3::X * width, DVec3::Z * height]);
        }
        let n = Vec3::from(start.normal).as_dvec3().try_normalize()?;
        let x = DVec3::X - n * n.x;
        let u = if x.length_squared() < 0.01 {
            DVec3::Y - n * n.y
        } else {
            x
        }
        .try_normalize()?;
        let v = n.cross(u);
        let delta = self.hover.map(|p| p.as_dvec3()).unwrap_or(origin) - origin;
        let (dx, dy) = (delta.dot(u), delta.dot(v));
        let aspect = image.height as f64 / image.width as f64;
        let signed = |length: f64, component: f64| if component < 0.0 { -length } else { length };
        let (width, height) = match size {
            [] if free => (dx, dy),
            [] => (dx, signed(dx.abs() * aspect, dy)),
            [w] if *w > 0.0 => (signed(*w, dx), signed(*w * aspect, dy)),
            [w, h] if *w > 0.0 && *h > 0.0 => (signed(*w, dx), signed(*h, dy)),
            _ => return None,
        };
        (width.is_finite() && height.is_finite() && width.abs().min(height.abs()) >= 1e-4)
            .then_some([origin, u * width, v * height])
    }
}

impl Workbench {
    #[cfg(not(target_arch = "wasm32"))]
    fn native_image(bytes: &[u8], name: String, face_me: bool) -> Reply {
        let tile = super::materials::load_image_tile(bytes, face_me)?;
        Ok(Some((Upload {
            width: tile.pixels[0],
            height: tile.pixels[1],
            texture: tile.id.clone(),
            tile: Some(tile),
        }, name)))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn start_reference_image(&mut self) -> mpsc::Sender<Reply> {
        self.set_tool(Tool::Select);
        let (tx, rx) = mpsc::channel();
        self.reference_image.request = Some(rx);
        self.reference_image.native_base = self.modeling.revision().map(str::to_owned);
        tx
    }

    #[cfg(all(not(target_arch = "wasm32"), any(test, feature = "qa-benchmark")))]
    pub(super) fn test_reference_image(&mut self, bytes: &[u8], name: &str) {
        self.start_reference_image().send(Self::native_image(bytes, name.into(), false)).unwrap();
        self.poll_reference_image();
    }

    #[cfg(all(not(target_arch = "wasm32"), any(test, feature = "qa-benchmark")))]
    pub(super) fn test_face_me_image(&mut self, bytes: &[u8], name: &str) {
        let tx = self.start_reference_image();
        self.reference_image.face_me = true;
        tx.send(Self::native_image(bytes, name.into(), true)).unwrap();
        self.poll_reference_image();
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn place_figure(&mut self, name: &str, height: f64,
        tile: std::sync::Arc<formo_core::model::textures::Tile>, handle: egui::TextureHandle)
    {
        self.set_tool(Tool::Select);
        self.reference_image = ReferenceImage {
            face_me: true,
            figure: Some((height,handle)),
            native_base: self.modeling.revision().map(str::to_owned),
            draft: Some((Upload {width: tile.pixels[0], height: tile.pixels[1],
                texture: tile.id.clone(), tile: Some(tile)}, name.to_owned())),
            ..Default::default()
        };
    }

    pub(super) fn choose_reference_image(&mut self, ctx: &Context, _face_me: bool) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            if !self.edit_path.is_empty() || self.busy {
                return;
            }
            let tx = self.start_reference_image();
            self.reference_image.face_me = _face_me;
            let ctx = ctx.clone();
            api::pick_assets(
                if _face_me { self.t("Face-me image", "始终朝向相机的图片") }
                else { self.t("Reference image", "参考图片") },
                if _face_me { &["png", "jpg", "jpeg", "webp"] } else { &["png", "jpg", "jpeg"] },
                false, Some(super::materials::MAX_TILE_BYTES),
                move |files| {
                    let result = files.and_then(|files| match files.into_iter().next() {
                        Some(file) => Self::native_image(&file.bytes, file.name, _face_me),
                        None => Ok(None),
                    });
                    let _ = tx.send(result);
                    ctx.request_repaint();
                },
            );
            return;
        }
        let Some(url) = self.session_url("material-texture") else {
            return;
        };
        self.set_tool(Tool::Select);
        let (tx, rx) = mpsc::channel();
        self.reference_image.request = Some(rx);
        let ctx = ctx.clone();
        let label = self.t("Reference image", "参考图片");
        api::pick_bytes(label, &["png", "jpg", "jpeg"], move |file| {
            let receive = move |result| {
                let _ = tx.send(result);
                ctx.request_repaint();
            };
            match file {
                Ok(Some(file)) => {
                    let url = format!("{url}?name={}", urlencoding::encode(&file.name));
                    api::fetch(api::Request::upload(url, file.bytes), move |result| {
                        receive(
                            result
                                .and_then(super::delivery::decode)
                                .map(|upload| Some((upload, file.name))),
                        );
                    });
                }
                Ok(None) => receive(Ok(None)),
                Err(error) => receive(Err(error)),
            }
        });
    }

    pub(super) fn poll_reference_image(&mut self) {
        if let Some(rx) = &self.reference_image.request
            && let Ok(result) = rx.try_recv()
        {
            self.reference_image.request = None;
            match result {
                Ok(draft) => self.reference_image.draft = draft,
                Err(error) => self.error = Some(error),
            }
        }
    }

    pub(super) fn paint_reference_placement(&mut self, ui: &Ui, response: &ViewportResponse) {
        if !self.reference_image.active() || self.busy {
            return;
        }
        let Some(point) = response.point else { return };
        self.reference_image.hover = Some(point.position.into());
        #[cfg(not(target_arch = "wasm32"))]
        if let Some((height,handle)) = &self.reference_image.figure
            && let Some(tile) = self.reference_image.draft.as_ref().and_then(|(image,_)| image.tile.as_ref())
        {
            self.viewport.draw_figure_frame(ui.painter(), point.position.into(),
                super::scale_figure::size(tile.pixels,*height).map(|s|s as f32),
                tile.foot_fraction(),Some(handle.id()));
            return;
        }
        if let Some(frame) = self
            .reference_image
            .frame(ui.input(|i| i.modifiers.shift), &[])
        {
            #[cfg(not(target_arch = "wasm32"))]
            if self.reference_image.face_me
                && let Some(tile) = self.reference_image.draft.as_ref().and_then(|(image, _)| image.tile.as_ref())
            {
                self.viewport.draw_figure_frame(ui.painter(), frame[0].as_vec3(),
                    [frame[1].x as f32, frame[2].z as f32], tile.foot_fraction(),None);
                return;
            }
            self.viewport
                .draw_reference_image_frame(ui.painter(), frame.map(|p| p.as_vec3()));
        }
    }

    pub(super) fn accept_reference_image(&mut self, ctx: &Context, response: &ViewportResponse) {
        if !response.clicked {
            return;
        }
        if let Some(point) = response.point {
            self.reference_image.hover = Some(point.position.into());
            if let Some(height) = self.reference_image.figure_height() {
                self.reference_image.corner = Some(point);
                self.finish_reference_image(ctx, &[height]);
            } else if self.reference_image.sizing() {
                self.finish_reference_image(ctx, &[]);
            } else {
                self.reference_image.corner = Some(point);
            }
        }
    }

    pub(in crate::app) fn finish_reference_image(&mut self, ctx: &Context, sizes: &[f64]) -> bool {
        let free = ctx.input(|input| input.events.iter().rev().find_map(|e| match e {
            egui::Event::PointerButton {
                button: egui::PointerButton::Primary, pressed: false, modifiers, ..
            } => Some(modifiers.shift),
            _ => None,
        }).unwrap_or(input.modifiers.shift));
        let Some([origin, u, v]) = self
            .reference_image
            .frame(free, sizes)
        else {
            if self.reference_image.face_me {
                self.error = Some(self.t("Enter one height between 50 mm and 500 m.",
                    "请输入一个高度，范围为 50 毫米至 500 米。").into());
            }
            return false;
        };
        let Some((image, name)) = self.reference_image.draft.take() else {
            return false;
        };
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            let Some(tile) = image.tile else { return false };
            let base = self.reference_image.native_base.take();
            if base.is_none() || base.as_deref() != self.modeling.revision() || !self.edit_path.is_empty() {
                self.set_tool(Tool::Select);
                self.error = Some(self.t("The document changed. Choose the image again.",
                    "文档已更改，请重新选择图片。").into());
                return false;
            }
            let stem: String = std::path::Path::new(&name).file_stem().and_then(|s| s.to_str())
                .unwrap_or("").trim().chars().filter(|c| !c.is_control()).take(100).collect();
            let stem = if stem.is_empty() { self.t("Image", "图片") } else { &stem };
            let mut name = stem.to_owned();
            let mut suffix = 2;
            while self.materials.iter().any(|m| m.name == name) {
                name = format!("{stem} {suffix}");
                suffix += 1;
            }
            let mut request = formo_api::Request::new(formo_api::Action::Apply);
            request.unit = formo_api::Unit::M;
            request.base = base;
            let image = super::scale_figure::texture(&tile, [u, v].map(DVec3::length));
            let select_result = self.reference_image.face_me;
            request.steps.push(if select_result {
                formo_api::Step::PlaceFaceMeImage { name, image, origin: origin.to_array() }
            } else {
                formo_api::Step::PlaceReferenceImage {
                    name, image, origin: origin.to_array(), u: u.to_array(), v: v.to_array(),
                }
            });
            self.set_tool(Tool::Select);
            self.submit_native(ctx, request, api::Update::Edited { select_result, line: false });
            return true;
        }
        self.set_tool(Tool::Select);
        self.edit(
            ctx,
            json!({"op":"place_image", "texture":image.texture, "name":name,
            "origin":origin.to_array(), "u":u.to_array(), "v":v.to_array()}),
        );
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aspect_free_size_and_typed_width_stay_on_the_clicked_plane() {
        let image = ReferenceImage {
            draft: Some((
                Upload {
                    texture: "t".into(),
                    #[cfg(not(target_arch = "wasm32"))]
                    tile: None,
                    width: 200,
                    height: 100,
                },
                "photo".into(),
            )),
            corner: Some(ConstructionPoint {
                position: [1., 2., 3.],
                normal: Vec3::NEG_Y.into(),
            }),
            hover: Some(Vec3::new(-3., 2., 4.)),
            ..ReferenceImage::default()
        };
        let [o, u, v] = image.frame(false, &[]).unwrap();
        assert_eq!(o, DVec3::new(1., 2., 3.));
        assert_eq!(u, DVec3::NEG_X * 4.);
        assert_eq!(v, DVec3::Z * 2.);
        assert_eq!(image.frame(true, &[]).unwrap()[2], DVec3::Z);
        assert_eq!(
            image.frame(false, &[10.]).unwrap()[1..],
            [DVec3::NEG_X * 10., DVec3::Z * 5.]
        );
        assert_eq!(image.frame(false, &[10., 7.]).unwrap()[2], DVec3::Z * 7.);
        assert!(image.frame(false, &[0.]).is_none());
    }
}
