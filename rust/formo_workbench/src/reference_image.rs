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
#[derive(Clone, PartialEq)]
pub(super) struct SelectedReference {
    session: String,
    revision: String,
    texture: String,
    pub(super) material: String,
    pub(super) layer: String,
    pub(super) opacity: u8,
}

#[cfg(not(target_arch = "wasm32"))]
impl Workbench {
    pub(super) fn current_reference(&self) -> Option<&SelectedReference> {
        self.reference_image.selected.as_ref().filter(|pick| {
            self.tool == Tool::Select && self.edit_path.is_empty()
                && self.session.as_ref() == Some(&pick.session)
                && self.modeling.revision() == Some(pick.revision.as_str())
                && self.viewport.visible_reference(&pick.material).is_some_and(|(key, row)| {
                    key == pick.texture && row.layer == pick.layer && row.opacity == pick.opacity
                })
        })
    }

    pub(super) fn select_reference(&mut self, row: &formo_core::model::textures::Reference, modifiers: egui::Modifiers) {
        if self.busy || !self.edit_path.is_empty() || self.tool != Tool::Select {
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
        self.select(None, egui::Modifiers::NONE);
        self.group_click = None;
        if same && modifiers.shift {
            return;
        }
        if let (Some(session), Some(base)) = (&self.session, self.modeling.revision())
            && let Some((texture, _)) = self.viewport.visible_reference(&row.material)
        {
            self.reference_image.selected = Some(SelectedReference {
                texture: texture.to_owned(),
                session: session.clone(),
                revision: base.to_owned(),
                material: row.material.clone(),
                layer: row.layer.clone(),
                opacity: row.opacity,
            });
        }
    }

    pub(super) fn refresh_reference_selection(&mut self) {
        let Some(pick) = self.reference_image.selected.as_mut() else { return };
        if self.session.as_ref() == Some(&pick.session)
            && let Some(revision) = self.modeling.revision()
            && let Some((key, row)) = self.viewport.visible_reference(&pick.material)
            && key == pick.texture && row.layer == pick.layer && row.opacity != pick.opacity
        {
            pick.opacity = row.opacity;
            pick.revision = revision.to_owned();
        } else {
            self.reference_image.selected = None;
        }
    }

    pub(super) fn can_edit_reference(&self, pick: &SelectedReference) -> bool {
        !self.busy && self.layers.iter().any(|l| l.name == pick.layer && l.visible && !l.locked)
    }

    pub(super) fn edit_reference_opacity(&mut self, pick: SelectedReference) {
        if self.current_reference() == Some(&pick) && self.can_edit_reference(&pick) {
            self.dialog = Some(super::actions::Dialog::ReferenceOpacity {
                text: pick.opacity.to_string(), pick, focus: true,
            });
        }
    }

    pub(super) fn reference_menu(&mut self, ui: &mut Ui) {
        let Some(pick) = self.current_reference().cloned() else {
            ui.close();
            return;
        };
        let allowed = self.can_edit_reference(&pick);
        let edit = crate::chrome::menu_row(ui, self.t("Image opacity…", "图片不透明度…"), "", false, allowed);
        #[cfg(feature = "qa-benchmark")]
        ui.data_mut(|d| d.insert_temp(egui::Id::new("qa-ref-opacity"), edit.rect.center()));
        if allowed && edit.clicked() {
            ui.close();
            self.edit_reference_opacity(pick);
        }
        self.menu_item(ui, super::Action::SelectNone);
    }

    pub(super) fn reference_opacity_form(&mut self, ui: &mut Ui, pick: &SelectedReference, text: &mut String, focus: &mut bool) -> bool {
        use crate::chrome;
        if self.current_reference() != Some(pick)
            || !self.layers.iter().any(|l| l.name == pick.layer && !l.locked)
        {
            return true;
        }
        let ctx = ui.ctx().clone();
        ui.set_width(chrome::dialog_width(&ctx, 340.));
        chrome::dialog_title(ui, self.t("Image opacity", "图片不透明度"));
        ui.label(&pick.material);
        let mut percent = text.trim().trim_end_matches('%').parse::<u8>().ok()
            .filter(|n| (5..=100).contains(n)).unwrap_or(pick.opacity);
        ui.horizontal(|ui| {
            if ui.add(egui::Slider::new(&mut percent, 5..=100).step_by(5.).show_value(false)).changed() {
                *text = percent.to_string();
            }
            let edit = ui.add(chrome::dialog_input(egui::TextEdit::singleline(text).char_limit(4)).desired_width(60.));
            #[cfg(feature = "qa-benchmark")]
            ui.data_mut(|d| d.insert_temp(egui::Id::new("qa-ref-percent"), edit.rect.center()));
            if std::mem::take(focus) {
                edit.request_focus();
                if let Some(mut state) = egui::TextEdit::load_state(&ctx, edit.id) {
                    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0), egui::text::CCursor::new(text.len()),
                    )));
                    state.store(&ctx, edit.id);
                }
            }
            ui.label("%");
        });
        let value = text.trim().trim_end_matches('%').parse::<u8>().ok().filter(|v| (5..=100).contains(v));
        if value.is_none() {
            ui.colored_label(chrome::MARKER, self.t("Enter 5 to 100%.", "请输入 5 至 100 之间的整数。"));
        }
        let mut apply = false;
        let mut cancel = false;
        chrome::dialog_actions(ui, |ui| {
            let ok = ui.add_enabled(!self.busy && value.is_some(), chrome::dialog_primary(self.t("Confirm", "确认")));
            apply = ok.clicked() || ctx.input(|i| i.key_pressed(egui::Key::Enter));
            cancel = ui.add(chrome::dialog_secondary(self.t("Cancel", "取消"))).clicked();
        });
        if cancel || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            return true;
        }
        if apply && !self.busy && let Some(percent) = value {
            if percent != pick.opacity {
                let mut request = formo_api::Request::new(formo_api::Action::Apply);
                request.base = Some(pick.revision.clone());
                request.steps.push(formo_api::Step::SetReferenceOpacity { material: pick.material.clone(), percent });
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
