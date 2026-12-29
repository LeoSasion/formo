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
    pub(super) selected: Option<SelectedReference>,
    request: Option<mpsc::Receiver<Reply>>,
    #[cfg(not(target_arch = "wasm32"))]
    native_base: Option<String>,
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
    pub(super) fn current_reference(&self) -> Option<&SelectedReference> {
        self.reference_image.selected.as_ref().filter(|pick| {
            matches!(self.tool, Tool::Select | Tool::Move | Tool::Rotate | Tool::Scale) && self.edit_path.is_empty()
                && self.session.as_ref() == Some(&pick.session)
                && self.modeling.revision() == Some(pick.revision.as_str())
                && self.viewport.visible_reference(&pick.material).is_some_and(|(key, row)| {
                    !row.locked && key == pick.texture && row.layer == pick.layer && row.opacity == pick.opacity && row.origin == pick.origin && [row.u, row.v] == pick.axes
                })
        })
    }

    pub(super) fn select_reference(&mut self, row: &formo_core::model::textures::Reference, modifiers: egui::Modifiers) {
        if row.locked || self.busy || !self.edit_path.is_empty() || !matches!(self.tool, Tool::Select | Tool::Move | Tool::Rotate | Tool::Scale) {
            return;
        }
        let same = self.current_reference().is_some_and(|p| p.material == row.material);
        if (modifiers.ctrl || modifiers.shift) && !same
            && (!self.selected.is_empty() || !self.selected_guides.is_empty() || self.current_reference().is_some())
        {
            return;
        }
        if modifiers.ctrl && modifiers.shift && !same {
            return;
        }
        // A direct M or Q grab is offered only to an empty selection. Starting a
        // selection change here would also discard the captured mouse press.
        if matches!(self.tool, Tool::Select | Tool::Scale) {
            self.select(None, egui::Modifiers::NONE);
        }
        self.group_click = None;
        if same && modifiers.shift {
            return;
        }
        self.reference_image.selected = self.bind_reference(row);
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

    pub(super) fn refresh_reference_selection(&mut self) {
        let Some(pick) = self.reference_image.selected.as_mut() else { return };
        if self.session.as_ref() == Some(&pick.session)
            && let Some(revision) = self.modeling.revision()
            && let Some((key, row)) = self.viewport.visible_reference(&pick.material)
            && !row.locked && key == pick.texture && row.layer == pick.layer && (row.opacity != pick.opacity || row.origin != pick.origin || [row.u, row.v] != pick.axes)
        {
            pick.origin = row.origin;
            pick.axes = [row.u, row.v];
            pick.size = row.size();
            pick.opacity = row.opacity;
            pick.revision = revision.to_owned();
        } else {
            self.reference_image.selected = None;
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
        if self.current_reference().is_none() {
            self.select_reference(image, egui::Modifiers::NONE);
        }
        let Some(pick) = self.current_reference().filter(|p| p.material == image.material) else { return true };
        if !self.can_edit_reference(pick) {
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
                selection: Some(super::modeling_tools::RotationTarget::Image(Box::new(pick.clone()))),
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

    pub(super) fn scale_reference(
        &mut self, ctx: &Context, grip: crate::viewport::ScaleGrip, [u, v, _]: [f64; 3],
    ) {
        let Some(pick) = self.current_reference().filter(|pick| {
            self.can_edit_reference(pick) && self.selected.is_empty()
                && self.hidden_selection.is_empty() && self.selected_guides.is_empty()
                && match &self.gesture {
                    super::Gesture::Idle => true,
                    super::Gesture::Scale { image: Some(bound), .. } => bound.as_ref() == *pick,
                    _ => false,
                }
        }) else {
            self.cancel_transform();
            self.error = Some(self.t("Pick the image again.", "请重新选取图片。").into());
            return;
        };
        let [x, y, _] = grip.fractions(self.alternate_mode);
        let mut request = formo_api::Request::new(formo_api::Action::Apply);
        request.base = Some(pick.revision.clone());
        request.unit = formo_api::Unit::M;
        request.steps.push(formo_api::Step::ScaleReferenceImage {
            material: pick.material.clone(), anchor: [x, y], factors: [u, v],
        });
        let spec = super::modeling_tools::ScaleInput {
            image: true, id: pick.material.clone(), grip,
            uniform: self.scale_uniform, spans: [pick.size[0], pick.size[1], 0.],
            original_scale: [1.; 3],
        };
        let profile = super::DrawnProfile::Scale(Box::new(spec));
        self.pending_gesture = Some(super::Gesture::ProfileCommitted(profile, None));
        self.submit_native(ctx, request, api::Update::Edited { select_result: false, line: false });
    }

    pub(super) fn rotate_reference(
        &mut self, ctx: &Context, image: Box<SelectedReference>, center: crate::viewport::PlaneAnchor, degrees: f64,
    ) {
        if self.alternate_mode {
            self.error = Some(self.t("Image copying is unavailable. Turn off copy mode.", "暂不支持复制图片，请关闭复制模式。").into());
            return;
        }
        if self.current_reference() != Some(image.as_ref()) || !self.can_edit_reference(&image)
            || !self.selected.is_empty() || !self.selected_guides.is_empty() || !self.hidden_selection.is_empty()
        {
            self.cancel_transform();
            self.error = Some(self.t("Pick the image again.", "请重新选取图片。").into());
            return;
        }
        let mut request = formo_api::Request::new(formo_api::Action::Apply);
        request.base = Some(image.revision);
        request.unit = formo_api::Unit::M;
        request.steps.push(formo_api::Step::RotateReferenceImage {
            material: image.material, pivot: center.position,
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
        let Some(pick) = self.current_reference().filter(|p| p.revision == revision && self.can_edit_reference(p)) else {
            self.cancel_transform();
            self.error = Some(self.t("Pick the image again.", "请重新选取图片。").into());
            return;
        };
        if DVec3::from(delta).length() <= 0.0001 { return; }
        let mut request = formo_api::Request::new(formo_api::Action::Apply);
        request.base = Some(pick.revision.clone());
        request.unit = formo_api::Unit::M;
        request.steps.push(formo_api::Step::MoveReferenceImage { material: pick.material.clone(), delta });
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

    pub(super) fn bind_locked_image_menu(&self, response: &egui::Response) {
        let pick = response.interact_pointer_pos()
            .filter(|_| self.tool == Tool::Select && self.is_native() && self.edit_path.is_empty()
                && !self.reference_image.active() && matches!(self.gesture, super::Gesture::Idle))
            .and_then(|p| self.viewport.locked_reference_at(p, |name| {
                self.layers.iter().any(|l| l.name == name && l.visible && !l.locked)
            }))
            .and_then(|row| self.bind_reference(row));
        response.ctx.data_mut(|d| d.insert_temp(response.id.with("unlock_image"), pick));
    }

    pub(super) fn unlock_image_menu(&mut self, ui: &mut Ui, id: egui::Id) -> bool {
        let Some(pick) = ui.data(|d| d.get_temp::<Option<SelectedReference>>(id.with("unlock_image"))).flatten()
        else { return false };
        if self.tool != Tool::Select || !self.edit_path.is_empty() || !self.can_edit_reference_property(&pick)
            || !self.viewport.visible_reference(&pick.material).is_some_and(|(_, row)| {
                row.locked && self.bind_reference(row).as_ref() == Some(&pick)
            })
        {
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
        let lock = crate::chrome::menu_row(ui, self.t("Lock image", "锁定图片"), "", false, allowed);
        #[cfg(feature = "qa-benchmark")]
        ui.data_mut(|d| d.insert_temp(egui::Id::new("qa-ref-lock"), lock.rect.center()));
        if allowed && lock.clicked() {
            ui.close();
            self.set_reference_lock(ui.ctx(), pick, true);
            return;
        }
        self.menu_item(ui, super::Action::SelectNone);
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
                    ui.colored_label(chrome::MARKER, self.t("Check the width and image precision.", "请检查宽度和图片精度。"));
                }
                value
            }
            Property::Opacity => {
                let value = percent_value(text);
                if value.is_none() {
                    ui.colored_label(chrome::MARKER, self.t("Enter 5 to 100%.", "请输入 5 至 100 之间的整数。"));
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
    fn native_image(bytes: &[u8], name: String) -> Reply {
        let tile = super::materials::load_tile(bytes)?;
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
        self.start_reference_image().send(Self::native_image(bytes, name.into())).unwrap();
        self.poll_reference_image();
    }

    pub(super) fn choose_reference_image(&mut self, ctx: &Context) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            if !self.edit_path.is_empty() || self.busy {
                return;
            }
            let tx = self.start_reference_image();
            let ctx = ctx.clone();
            api::pick_assets(
                self.t("Reference image", "参考图片"),
                &["png", "jpg", "jpeg"], false, Some(super::materials::MAX_TILE_BYTES),
                move |files| {
                    let result = files.and_then(|files| match files.into_iter().next() {
                        Some(file) => Self::native_image(&file.bytes, file.name),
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

    pub(super) fn paint_reference_image(&mut self, ui: &Ui, response: &ViewportResponse) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(selected) = self.current_reference() {
            self.viewport.draw_selected_reference(ui.painter(), &selected.material);
        }
        if !self.reference_image.active() || self.busy {
            return;
        }
        let Some(point) = response.point else { return };
        self.reference_image.hover = Some(point.position.into());
        if let Some(frame) = self
            .reference_image
            .frame(ui.input(|i| i.modifiers.shift), &[])
        {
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
            if self.reference_image.sizing() {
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
            return false;
        };
        let Some((image, name)) = self.reference_image.draft.take() else {
            return false;
        };
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            use base64::Engine;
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
            request.steps.push(formo_api::Step::PlaceReferenceImage {
                name, origin: origin.to_array(), u: u.to_array(), v: v.to_array(),
                image: formo_api::TextureImage {
                    pixels: tile.pixels,
                    metres: [u, v].map(DVec3::length),
                    rgba: base64::engine::general_purpose::STANDARD.encode(&tile.rgba),
                },
            });
            self.set_tool(Tool::Select);
            self.submit_native(ctx, request, api::Update::Edited { select_result: false, line: false });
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
