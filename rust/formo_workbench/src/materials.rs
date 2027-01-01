use std::{
    collections::{HashMap, HashSet},
    sync::mpsc::{self, Receiver, Sender},
};

use eframe::egui::{
    self, Align, Align2, Color32, Context, Key, Layout, Rect, RichText, TextureHandle, Ui, Vec2,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Workbench;
use crate::{
    api::{self, Material, Request},
    chrome,
    viewport::decode_surface_png,
};

#[derive(Clone, Deserialize)]
struct LibraryMaterial {
    id: String,
    category: String,
    #[serde(flatten)]
    material: Material,
}

#[derive(Deserialize)]
struct MaterialCatalog {
    library: Vec<LibraryMaterial>,
}

#[derive(Deserialize)]
struct UploadedTexture {
    texture: String,
}

#[derive(Clone)]
struct MaterialChoice {
    library: Option<String>,
    base: Material,
}

#[derive(Clone, PartialEq)]
struct MaterialFields {
    name: String,
    color: [u8; 3],
    opacity: u8,
    texture: Option<String>,
}

impl From<&Material> for MaterialFields {
    fn from(material: &Material) -> Self {
        let [r, g, b, a] = material.color;
        Self {
            name: material.name.clone(),
            color: [r, g, b],
            opacity: ((u16::from(a) * 100 + 127) / 255) as u8,
            texture: material.texture.clone(),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
use formo_core::model::textures::Tile;

#[cfg(not(target_arch = "wasm32"))]
pub(super) const MAX_TILE_BYTES: u32 = 16 * 1024 * 1024;

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn load_tile(bytes: &[u8]) -> Result<std::sync::Arc<Tile>, String> {
    load_image_tile(bytes, false)
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn load_image_tile(bytes: &[u8], face_me: bool) -> Result<std::sync::Arc<Tile>, String> {
    if bytes.len() > MAX_TILE_BYTES as usize {
        return Err("Choose an image up to 16 MiB.".into());
    }
    let format = image::guess_format(bytes).map_err(|e| e.to_string())?;
    if !matches!(format, image::ImageFormat::Png | image::ImageFormat::Jpeg)
        && !(face_me && format == image::ImageFormat::WebP)
    {
        return Err(if face_me { "Choose PNG, JPEG or WebP." } else { "Choose PNG or JPEG." }.into());
    }
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    let side = formo_core::model::textures::MAX_SIDE;
    limits.max_image_width = Some(side);
    limits.max_image_height = Some(side);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().map_err(|e| e.to_string())?.into_rgba8();
    let (w, h) = image.dimensions();
    Tile::from_pixels([w, h], [1., h as f64 / w as f64], image.into_raw())
        .map(std::sync::Arc::new)
        .map_err(|e| e.message)
}

#[derive(Default)]
struct MaterialDialog {
    #[cfg(not(target_arch = "wasm32"))]
    tile: Option<std::sync::Arc<Tile>>,
    metres: [f64; 2],
    preview: Option<TextureHandle>,
    confirm_remove: bool,
    #[cfg(not(target_arch = "wasm32"))]
    base: Option<String>,
    ticket: u64,
    library: bool,
    query: String,
    choice: Option<MaterialChoice>,
    fields: Option<MaterialFields>,
    focus_name: bool,
    uploading: bool,
    error: Option<String>,
}

impl MaterialDialog {
    fn renaming(&self) -> bool {
        self.choice.as_ref().zip(self.fields.as_ref()).is_some_and(|(c, f)| {
            c.library.is_none() && c.base.name != f.name
        })
    }

    fn new_solid(&mut self) {
        self.select(None);
        self.library = false;
        self.fields = Some(MaterialFields {
            name: String::new(),
            color: [200, 200, 200],
            opacity: 100,
            texture: None,
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn native_request(&self, selected: &[String]) -> Result<formo_api::Request, String> {
        use formo_api::{Action, EditTargets, ObjectEdit, Request, Step, Target};

        let fields = self.fields.as_ref().ok_or("请选择或新建材质。")?;
        let mut request = Request::new(Action::Apply);
        // Bind to the version that supplied the swatch. Never refresh the
        // base from a later snapshot just before submitting a stale draft.
        request.base = Some(self.base.clone().ok_or("请重新打开材质库。")?);
        let name = if self.choice.is_some() {
            fields.name.as_str()
        } else {
            fields.name.trim()
        };
        if fields.opacity != 100 || self.library {
            return Err("请选择文档内的材质。".into());
        }
        if let Some(choice) = &self.choice {
            if choice.library.is_some() {
                return Err("请选择文档内的材质。".into());
            }
            if self.renaming() {
                if fields.color != choice.base.color[..3]
                    || fields.texture != choice.base.texture
                    || self.tile.as_ref().is_some_and(|t| self.metres != t.metres)
                {
                    return Err("请先单独改名，再修改材质属性。".into());
                }
                request.steps.push(Step::RenameMaterial {
                    name: choice.base.name.clone(),
                    new_name: fields.name.trim().to_owned(),
                });
                return Ok(request);
            }
            if fields.color != choice.base.color[..3] {
                request.steps.push(Step::SetMaterialColor {
                    name: name.to_owned(),
                    rgb: fields.color,
                });
            }
        } else {
            request.steps.push(Step::DefineMaterial {
                name: name.to_owned(),
                rgb: fields.color,
            });
        }
        let original = self.choice.as_ref().and_then(|c| c.base.texture.as_deref());
        if let Some(id) = fields.texture.as_deref() {
            if let Some(tile) = self.tile.as_ref().filter(|t| t.id == id) {
                if Some(id) != original || self.metres != tile.metres {
                    use base64::Engine;
                    request.steps.push(Step::SetMaterialTexture {
                        name: name.into(),
                        image: Some(formo_api::TextureImage {
                            pixels: tile.pixels,
                            metres: self.metres,
                            rgba: base64::engine::general_purpose::STANDARD.encode(&tile.rgba),
                        }),
                    });
                }
            } else if Some(id) != original {
                return Err("请选择本地 PNG 或 JPEG 图片。".into());
            }
        } else if original.is_some() {
            return Err("请单独确认移除贴图。".into());
        }
        if !selected.is_empty() {
            let targets = selected
                .iter()
                .cloned()
                .map(|id| Target::Id { id })
                .collect();
            request.steps.push(Step::EditObjects {
                targets: EditTargets::Items(targets),
                edit: ObjectEdit::Paint {
                    material: name.to_owned(),
                },
            });
        }
        Ok(request)
    }

    fn select(&mut self, choice: Option<MaterialChoice>) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.tile = None;
        }
        self.preview = None;
        self.confirm_remove = false;
        self.fields = choice
            .as_ref()
            .map(|choice| MaterialFields::from(&choice.base));
        self.choice = choice;
        self.error = None;
    }
}

enum ResultEvent {
    Catalog(String, Result<MaterialCatalog, String>),
    Image(String, String, Result<Vec<u8>, String>),
    #[cfg(not(target_arch = "wasm32"))]
    NativeImage(u64, Result<Option<std::sync::Arc<Tile>>, String>),
    Upload(u64, Result<Option<UploadedTexture>, String>),
}

pub(super) struct Materials {
    session: Option<String>,
    catalog: Result<Option<MaterialCatalog>, String>,
    pending_images: HashSet<String>,
    textures: HashMap<String, Option<TextureHandle>>,
    dialog: Option<MaterialDialog>,
    serial: u64,
    events: (Sender<ResultEvent>, Receiver<ResultEvent>),
}

impl Default for Materials {
    fn default() -> Self {
        Self {
            session: None,
            catalog: Ok(None),
            pending_images: HashSet::new(),
            textures: HashMap::new(),
            dialog: None,
            serial: 0,
            events: mpsc::channel(),
        }
    }
}

impl Workbench {
    pub(super) fn materials_modal(&self) -> bool {
        self.material_library.dialog.is_some()
    }

    pub(super) fn retain_material_images(&mut self) {
        if self.is_native() {
            let active = self
                .materials
                .iter()
                .filter_map(|m| m.texture.as_deref())
                .collect::<HashSet<_>>();
            self.material_library
                .textures
                .retain(|k, _| active.contains(k.as_str()));
        }
    }

    pub(super) fn reset_materials(&mut self) {
        self.material_library.session = None;
        self.material_library.catalog = Ok(None);
        self.material_library.pending_images.clear();
        self.material_library.textures.clear();
        self.material_library.dialog = None;
    }

    pub(super) fn open_materials(&mut self, ctx: &Context) {
        let native = self.is_native();
        let Some(session) = self.session.clone().filter(|_| !self.busy) else {
            return;
        };
        let mut found = None;
        let current = self
            .selected
            .last()
            .or(self.focused_object.as_ref())
            .and_then(|id| self.objects.iter().find(|item| &item.id == id))
            .and_then(|item| item.material.as_ref())
            .or(self.paint_material.as_ref());
        if let Some(current) = current {
            found = self
                .materials
                .iter()
                .find(|material| &material.name == current);
        }
        let found = found.or_else(|| self.materials.first()).cloned();
        let state = &mut self.material_library;
        state.serial += 1;
        let mut dialog = MaterialDialog {
            #[cfg(not(target_arch = "wasm32"))]
            base: self.modeling.revision().map(str::to_owned),
            ticket: state.serial,
            library: found.is_none(),
            ..Default::default()
        };
        dialog.select(found.map(|base| MaterialChoice {
            library: None,
            base,
        }));
        if native && dialog.choice.is_none() {
            dialog.new_solid();
        }
        state.dialog = Some(dialog);
        let Some(url) = self.session_url("materials") else {
            return;
        };
        let state = &mut self.material_library;
        if state.session.as_ref() == Some(&session)
            && state.catalog.as_ref().is_ok_and(Option::is_some)
        {
            return;
        }
        state.session = Some(session.clone());
        state.catalog = Ok(None);
        let tx = state.events.0.clone();
        let ctx = ctx.clone();
        api::fetch(Request::get(url), move |result| {
            let result = result
                .and_then(|body| serde_json::from_slice(&body).map_err(|err| err.to_string()));
            if tx.send(ResultEvent::Catalog(session, result)).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    pub(super) fn material_image(&mut self, ctx: &Context, id: &str) -> Option<TextureHandle> {
        if let Some(texture) = self.material_library.textures.get(id) {
            return texture.clone();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(projects) = self.native.as_ref() {
            let tile = projects.material_image(self.session.as_ref()?, id)?;
            let image = tile_handle(ctx, &tile);
            self.material_library
                .textures
                .insert(id.into(), Some(image.clone()));
            return Some(image);
        }
        let url = self.session_url(&format!("material-texture?id={}", urlencoding::encode(id)))?;
        let session = self.session.clone()?;
        if self.material_library.pending_images.len() >= 12
            || !self.material_library.pending_images.insert(id.to_owned())
        {
            return None;
        }
        let tx = self.material_library.events.0.clone();
        let id = id.to_owned();
        let ctx = ctx.clone();
        api::fetch(Request::get(url), move |result| {
            if tx.send(ResultEvent::Image(session, id, result)).is_ok() {
                ctx.request_repaint();
            }
        });
        None
    }

    pub(super) fn poll_materials(&mut self, ctx: &Context) {
        while let Ok(event) = self.material_library.events.1.try_recv() {
            match event {
                ResultEvent::Catalog(session, result)
                    if self.session.as_ref() == Some(&session) =>
                {
                    self.material_library.catalog = result.map(Some);
                }
                ResultEvent::Image(session, id, result)
                    if self.session.as_ref() == Some(&session) =>
                {
                    self.material_library.pending_images.remove(&id);
                    let image = result
                        .and_then(|bytes| decode_surface_png(&bytes))
                        .ok()
                        .map(|(size, rgba)| {
                            ctx.load_texture(
                                format!("material-{id}"),
                                egui::ColorImage::from_rgba_unmultiplied(
                                    size.map(|n| n as usize),
                                    &rgba,
                                ),
                                egui::TextureOptions::LINEAR,
                            )
                        });
                    self.material_library.textures.insert(id, image);
                }
                #[cfg(not(target_arch = "wasm32"))]
                ResultEvent::NativeImage(ticket, result) => {
                    if let Some(d) = self
                        .material_library
                        .dialog
                        .as_mut()
                        .filter(|d| d.ticket == ticket && d.uploading)
                    {
                        d.uploading = false;
                        match result {
                            Ok(Some(tile)) => {
                                if let Some(fields) = &mut d.fields {
                                    fields.texture = Some(tile.id.clone());
                                    d.metres = tile.metres;
                                    d.preview = Some(tile_handle(ctx, &tile));
                                    d.tile = Some(tile);
                                    d.error = None;
                                }
                            }
                            Ok(None) => {}
                            Err(error) => d.error = Some(error),
                        }
                    }
                }
                ResultEvent::Upload(ticket, result) => {
                    if let Some(dialog) = self
                        .material_library
                        .dialog
                        .as_mut()
                        .filter(|d| d.ticket == ticket)
                    {
                        dialog.uploading = false;
                        match result {
                            Ok(Some(texture)) => {
                                if let Some(fields) = &mut dialog.fields {
                                    fields.texture = Some(texture.texture);
                                }
                            }
                            Ok(None) => {}
                            Err(error) => dialog.error = Some(error),
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn choose_material_image(&self, ctx: &Context, ticket: u64) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            let tx = self.material_library.events.0.clone();
            let ctx = ctx.clone();
            api::pick_assets(
                "Texture image",
                &["png", "jpg", "jpeg"],
                false,
                Some(MAX_TILE_BYTES),
                move |picked| {
                    let result = picked.and_then(|files| {
                        files.first().map(|f| load_tile(&f.bytes)).transpose()
                    });
                    let _ = tx.send(ResultEvent::NativeImage(ticket, result));
                    ctx.request_repaint();
                },
            );
            return;
        }
        let Some(url) = self.session_url("material-texture") else {
            return;
        };
        let tx = self.material_library.events.0.clone();
        let ctx = ctx.clone();
        api::pick_bytes("Texture image", &["png", "jpg", "jpeg"], move |picked| {
            let receive = move |result| {
                if tx.send(ResultEvent::Upload(ticket, result)).is_ok() {
                    ctx.request_repaint();
                }
            };
            match picked {
                Ok(Some(file)) => {
                    let url = format!("{url}?name={}", urlencoding::encode(&file.name));
                    api::fetch(Request::upload(url, file.bytes), move |result| {
                        receive(
                            result
                                .and_then(|bytes| {
                                    serde_json::from_slice(&bytes).map_err(|err| err.to_string())
                                })
                                .map(Some),
                        );
                    });
                }
                Ok(None) => receive(Ok(None)),
                Err(error) => receive(Err(error)),
            }
        });
    }

    #[cfg(all(any(test, feature = "qa-benchmark"), not(target_arch = "wasm32")))]
    pub(super) fn test_stripe_png() -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, 2, 1);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&[255, 0, 0, 255, 0, 0, 255, 255])
            .unwrap();
        bytes
    }

    #[cfg(all(any(test, feature = "qa-benchmark"), not(target_arch = "wasm32")))]
    pub(super) fn test_material_image(&mut self, ctx: &Context, name: &str, metres: [f64; 2]) {
        let bytes = Self::test_stripe_png();
        self.open_materials(ctx);
        let d = self.material_library.dialog.as_mut().unwrap();
        d.new_solid();
        d.fields.as_mut().unwrap().name = name.into();
        d.uploading = true;
        self.material_library
            .events
            .0
            .send(ResultEvent::NativeImage(
                d.ticket,
                load_tile(&bytes).map(Some),
            ))
            .unwrap();
        self.poll_materials(ctx);
        let mut d = self.material_library.dialog.take().unwrap();
        assert!(d.preview.is_some());
        d.metres = metres;
        self.submit_material(ctx, d);
        assert!(
            self.material_library.dialog.is_none(),
            "{:?}",
            self.material_library
                .dialog
                .as_ref()
                .and_then(|d| d.error.as_ref())
        );
    }

    pub(super) fn material_dialog(&mut self, ctx: &Context) {
        let Some(mut dialog) = self.material_library.dialog.take() else {
            return;
        };
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() && dialog.confirm_remove {
            if let Some(name) = dialog.choice.as_ref().map(|c| c.base.name.clone()) {
                let (mut remove, mut cancel) = (false, false);
                let modal = chrome::modal(ctx, "remove-material-texture", |ui| {
                    ui.set_width(chrome::dialog_width(ctx, 380.));
                    chrome::dialog_title(ui, self.t("Remove texture?", "确认移除贴图？"));
                    ui.label(name.clone());
                    ui.label(self.t(
                        "This restores solid color everywhere this material is used.",
                        "使用该材质的所有面将恢复为纯色。",
                    ));
                    chrome::dialog_actions(ui, |ui| {
                        remove = ui
                            .add(chrome::dialog_primary(self.t("Remove Texture", "移除贴图")))
                            .clicked();
                        cancel = ui
                            .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                            .clicked();
                    });
                });
                if remove
                    && let (Some(session), Some(base)) = (self.session.clone(), dialog.base.clone())
                {
                    self.native_snapshot(
                        ctx,
                        crate::native::Job::ConfirmedTextureRemoval {
                            session,
                            base,
                            name,
                        },
                        api::Update::Edited {
                            select_result: false,
                            line: false,
                        },
                    );
                    return;
                }
                dialog.confirm_remove = !(cancel || modal.should_close());
                self.material_library.dialog = Some(dialog);
                return;
            }
        }
        let escape = ctx.input(|input| input.key_pressed(Key::Escape));
        let mut close = false;
        let mut apply = false;
        let shown = chrome::modal(ctx, "material-library", |ui| {
            ui.set_width(chrome::dialog_width(ctx, 712.0));
            // Let stacked fields and texture controls use the available height on
            // the first frame, independent of the area size of the previous draft.
            ui.set_max_height(ctx.content_rect().height());
            ui.horizontal(|ui| {
                chrome::dialog_title(ui, self.t("Material Library", "材质库"));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close |= self
                        .icon_button(ui, "window_close", self.t("Close", "关闭"), true)
                        .clicked();
                });
            });
            ui.add_space(14.0);
            let error_space = if dialog.error.is_some() {
                64.0 + ui.spacing().item_spacing.y
            } else {
                0.0
            };
            egui::ScrollArea::vertical()
                .max_height((chrome::dialog_body_height(ctx) - error_space).max(80.0))
                .min_scrolled_height(80.0)
                .animated(false)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 16.0;
                    if ui.available_width() < 640.0 {
                        self.material_grid(ui, &mut dialog, 160.0);
                        ui.add_space(14.0);
                        ui.vertical(|ui| self.material_details(ui, &mut dialog));
                    } else {
                        ui.horizontal_top(|ui| {
                            let gap = 40.0;
                            let width = ui.available_width() - gap;
                            let details = (width * 0.49).max(304.0);
                            ui.vertical(|ui| {
                                ui.set_width(width - details);
                                self.material_grid(ui, &mut dialog, 264.0);
                            });
                            ui.add_space(gap - ui.spacing().item_spacing.x);
                            ui.vertical(|ui| {
                                ui.set_width(details);
                                self.material_details(ui, &mut dialog);
                            });
                        });
                    }
                });
            if let Some(error) = &dialog.error {
                egui::ScrollArea::vertical()
                    .id_salt("material-error")
                    .max_height(64.0)
                    .min_scrolled_height(0.0)
                    .show(ui, |ui| {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    });
            }
            let changed = dialog
                .choice
                .as_ref()
                .zip(dialog.fields.as_ref())
                .is_some_and(|(choice, fields)| {
                    fields != &MaterialFields::from(&choice.base) || choice.library.is_some()
                });
            #[cfg(not(target_arch = "wasm32"))]
            let changed = changed
                || dialog
                    .tile
                    .as_ref()
                    .is_some_and(|t| dialog.metres != t.metres);
            let creating = self.is_native() && dialog.choice.is_none();
            let apply_to_selection = !self.selected.is_empty();
            chrome::dialog_footer(ui, |ui| {
                let label = if self.is_native() && dialog.renaming() {
                    self.t("Rename Material", "仅重命名材质")
                } else if self.is_native() && self.local_selection() {
                    self.t("Paint selected fronts", "涂装所选面正面")
                } else if self.is_native() && changed && apply_to_selection {
                    self.t("Update and Apply", "更新材质并涂装")
                } else if apply_to_selection {
                    self.t("Apply to Selection", "应用到选区")
                } else {
                    self.t("Save Material", "保存材质")
                };
                let enabled = !self.busy
                    && !dialog.uploading
                    && (changed || creating || apply_to_selection)
                    && dialog
                        .fields
                        .as_ref()
                        .is_some_and(|fields| !fields.name.trim().is_empty());
                apply = ui
                    .add_enabled(
                        enabled,
                        chrome::dialog_primary(label).min_size(Vec2::new(147.0, 40.0)),
                    )
                    .clicked();
                close |= ui
                    .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                    .clicked();
            });
        });
        // Escape in the native color editor cancels just that edit. The
        // enclosing material draft still owns its name and last applied RGB.
        close |= escape && (!self.is_native() || (shown.is_top_modal && !shown.any_popup_open));
        if apply {
            #[cfg(not(target_arch = "wasm32"))]
            if self.is_native() {
                self.submit_material(ctx, dialog);
                return;
            }
            if let Some((choice, fields)) = dialog.choice.zip(dialog.fields) {
                let original = MaterialFields::from(&choice.base);
                let mut command = json!({"op":"material_edit", "ids":self.selected});
                if let Some(id) = choice.library {
                    command["library"] = json!(id);
                } else {
                    command["material"] = json!(choice.base.name);
                }
                if original.name != fields.name {
                    command["name"] = json!(fields.name.trim());
                }
                if original.color != fields.color {
                    command["color"] = json!(fields.color);
                }
                if original.opacity != fields.opacity {
                    command["opacity"] = json!(f64::from(fields.opacity) / 100.0);
                }
                if original.texture != fields.texture {
                    command["texture"] = fields.texture.map_or(Value::Null, Value::String);
                }
                self.edit(ctx, command);
            }
        } else if !close {
            self.material_library.dialog = Some(dialog);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn native_material_request(
        &self,
        dialog: &MaterialDialog,
    ) -> Result<formo_api::Request, String> {
        if dialog.renaming() || !self.local_selection() {
            return dialog.native_request(&self.selected);
        }
        let message = self.t(
            "Select faces, or clear the selection to save the material.",
            "请选择面，或清空选区后保存材质。",
        );
        let selection = self
            .part_selection
            .as_ref()
            .filter(|p| {
                p.matches(&self.selected) && p.parts().all(|p| !p.whole && !p.faces.is_empty())
            })
            .ok_or(message)?;
        let mut req = dialog.native_request(&[])?;
        let fields = dialog.fields.as_ref().ok_or(message)?;
        let name = if dialog.choice.is_some() {
            fields.name.as_str()
        } else {
            fields.name.trim()
        };
        for part in selection.parts() {
            let owner = self
                .objects
                .iter()
                .find(|o| o.id == part.id && o.editable)
                .ok_or(message)?;
            let mut faces = Vec::new();
            for &face in &part.faces {
                let mut row = self.viewport.painted_face(&part.id, face).ok_or(message)?;
                if paint_side(&mut row, owner.material.as_ref(), false, name) {
                    faces.push(row)
                }
            }
            if !faces.is_empty() {
                req.steps.push(formo_api::Step::EditTopology {
                    target: formo_api::Target::Id {
                        id: part.id.clone(),
                    },
                    scope: None,
                    expected: None,
                    edit: formo_api::TopologyEdit::SetAttributes {
                        attributes: formo_api::MeshAttributes {
                            edges: vec![],
                            faces,
                        },
                    },
                });
            }
        }
        Ok(req)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn submit_material(&mut self, ctx: &Context, mut dialog: MaterialDialog) {
        match self.native_material_request(&dialog) {
            Ok(request) if request.steps.is_empty() => {}
            Ok(request) => self.submit_native(
                ctx,
                request,
                api::Update::Edited {
                    select_result: false,
                    line: false,
                },
            ),
            Err(error) => {
                dialog.error = Some(error);
                self.material_library.dialog = Some(dialog);
            }
        }
    }

    #[cfg(all(
        feature = "standalone",
        feature = "qa-benchmark",
        not(target_arch = "wasm32")
    ))]
    pub(super) fn replay_new_color(&mut self, ctx: &Context, name: &str, stale: bool) {
        self.open_materials(ctx);
        let mut dialog = self
            .material_library
            .dialog
            .take()
            .expect("material dialog");
        dialog.new_solid();
        dialog.fields.as_mut().unwrap().name = name.to_owned();
        if stale {
            dialog.base = Some("old-revision".into());
        }
        self.submit_material(ctx, dialog);
    }

    fn material_tabs(&self, ui: &mut Ui, dialog: &mut MaterialDialog) {
        if self.is_native() {
            ui.label(RichText::new(self.t("In Model", "本文件")).font(chrome::medium(19.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let new =
                    egui::Button::new(self.t("New Color", "新建纯色")).frame_when_inactive(false);
                if ui.add_enabled(!dialog.uploading, new).clicked() {
                    dialog.new_solid();
                    dialog.focus_name = true;
                }
            });
            return;
        }
        ui.spacing_mut().item_spacing.x = 0.0;
        let width = (ui.available_width() * 0.5).min(114.0);
        for (library, label) in [
            (false, self.t("In Model", "本文件")),
            (true, self.t("Library", "材质库")),
        ] {
            let selected = dialog.library == library;
            let response = ui.add_enabled(
                !dialog.uploading,
                egui::Button::new("")
                    .frame(false)
                    .min_size(Vec2::new(width, 36.0)),
            );
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::SelectableLabel,
                    response.enabled(),
                    selected,
                    label,
                )
            });
            ui.painter().add(chrome::horizontal_control_background(
                &response,
                response.rect,
                selected,
            ));
            ui.painter().text(
                response.rect.center(),
                Align2::CENTER_CENTER,
                label,
                chrome::medium(16.0),
                chrome::colors(ui).ink,
            );
            if response.clicked() && !selected {
                dialog.library = library;
                dialog.query.clear();
                dialog.select(None);
            }
        }
    }

    fn material_grid(&mut self, ui: &mut Ui, dialog: &mut MaterialDialog, height: f32) {
        let width = ui.available_width();
        ui.horizontal(|ui| self.material_tabs(ui, dialog));
        let empty_model = !dialog.library && self.materials.is_empty();
        ui.add_enabled(
            !empty_model,
            chrome::dialog_input(
                egui::TextEdit::singleline(&mut dialog.query)
                    .hint_text(self.t("Search materials…", "搜索材质…")),
            ),
        );
        let query = dialog.query.trim().to_lowercase();
        let choices = if dialog.library {
            match &self.material_library.catalog {
                Ok(Some(catalog)) => catalog
                    .library
                    .iter()
                    .filter(|item| {
                        item.material.name.to_lowercase().contains(&query)
                            || item.category.to_lowercase().contains(&query)
                    })
                    .map(|item| MaterialChoice {
                        library: Some(item.id.clone()),
                        base: item.material.clone(),
                    })
                    .collect::<Vec<_>>(),
                Ok(None) => {
                    ui.spinner();
                    return;
                }
                Err(error) => {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                    return;
                }
            }
        } else {
            self.materials
                .iter()
                .filter(|mat| mat.name.to_lowercase().contains(&query))
                .map(|base| MaterialChoice {
                    library: None,
                    base: base.clone(),
                })
                .collect()
        };
        let gap = ui.spacing().item_spacing.x;
        let columns = ((width + gap) / 102.0).floor().clamp(1.0, 6.0) as usize;
        let cell = ((width - 16.0 + gap) / columns as f32 - gap).clamp(1.0, 102.0);
        let row_height = cell + 25.0;
        let reserve = if !dialog.library && self.materials.len() <= columns {
            row_height
        } else {
            height
        };
        if choices.is_empty() {
            let hint = if empty_model {
                self.t("No materials in this model.", "本文件暂无材质。")
            } else {
                self.t("No matching materials.", "没有匹配的材质。")
            };
            ui.allocate_ui_with_layout(
                Vec2::new(width, reserve),
                Layout::centered_and_justified(egui::Direction::TopDown),
                |ui| ui.colored_label(chrome::colors(ui).muted, hint),
            );
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt(("material-grid", dialog.library))
            .max_height(reserve)
            .auto_shrink([false, false])
            .show_rows(
                ui,
                row_height,
                choices.len().div_ceil(columns),
                |ui, rows| {
                    for row in rows {
                        ui.horizontal(|ui| {
                            for choice in choices.iter().skip(row * columns).take(columns) {
                                let active = dialog.choice.as_ref().is_some_and(|picked| {
                                    picked.library == choice.library
                                        && picked.base.name == choice.base.name
                                });
                                let (rect, response) = ui.allocate_exact_size(
                                    Vec2::new(cell, row_height),
                                    egui::Sense::click(),
                                );
                                response.widget_info(|| {
                                    egui::WidgetInfo::selected(
                                        egui::WidgetType::SelectableLabel,
                                        !dialog.uploading,
                                        active,
                                        &choice.base.name,
                                    )
                                });
                                let image = choice
                                    .base
                                    .texture
                                    .as_deref()
                                    .and_then(|id| self.material_image(ui.ctx(), id));
                                let swatch = Rect::from_min_size(rect.min, Vec2::splat(cell));
                                draw_texture_swatch(ui, swatch, choice.base.color, image.as_ref());
                                let band = rect.with_min_y(swatch.bottom() + 1.0);
                                let caption = egui::WidgetText::from(
                                    RichText::new(&choice.base.name).size(15.0),
                                )
                                .into_galley(
                                    ui,
                                    Some(egui::TextWrapMode::Truncate),
                                    band.width() - 6.0,
                                    egui::TextStyle::Body,
                                );
                                ui.painter().add(chrome::horizontal_control_background(
                                    &response, band, active,
                                ));
                                ui.painter().galley(
                                    band.center() - caption.size() * 0.5,
                                    caption,
                                    chrome::colors(ui).ink,
                                );
                                if response.on_hover_text(&choice.base.name).clicked()
                                    && !active
                                    && !dialog.uploading
                                {
                                    dialog.select(Some(choice.clone()));
                                }
                            }
                        });
                    }
                },
            );
    }

    fn material_details(&mut self, ui: &mut Ui, dialog: &mut MaterialDialog) {
        // Reserve the shared-material notice and texture controls when switching
        // to a new draft, so the dialog stays put under the pointer.
        ui.set_min_height(if self.materials.iter().any(|m| m.texture.is_some()) {
            416.0
        } else {
            272.0
        });
        let Some(fields) = &mut dialog.fields else {
            ui.add_space(10.0);
            ui.label(
                RichText::new(self.t("Select a material to edit.", "选择要编辑的材质。"))
                    .color(chrome::colors(ui).muted),
            );
            return;
        };
        let title = if dialog.choice.is_none() {
            self.t("New material", "新建材质")
        } else {
            self.t("Properties", "属性")
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).font(chrome::medium(19.0)));
        });
        let label = if fields.name.is_empty() {
            self.t("Material", "材质").to_owned()
        } else {
            fields.name.clone()
        };
        let mut replace = false;
        material_field(ui, self.t("Name", "名称"), |ui| {
            let name = ui.add(chrome::dialog_input(
                egui::TextEdit::singleline(&mut fields.name)
                    .hint_text(self.t("Material name", "输入材质名称")),
            ));
            if std::mem::take(&mut dialog.focus_name) {
                name.request_focus();
                if !ui.clip_rect().contains_rect(name.rect) {
                    name.scroll_to_me(Some(Align::Min));
                }
            }
            name.on_hover_text(&label);
        });
        material_field(ui, self.t("Color", "颜色"), |ui| {
            let title = if self.chinese {
                format!("{label}的颜色")
            } else {
                format!("{label} colour")
            };
            chrome::color_edit(
                ui,
                &mut fields.color,
                (!self.is_native()).then_some(&mut fields.opacity),
                &title,
                self.chinese,
            );
        });
        if !self.is_native() {
            material_field(ui, self.t("Opacity", "不透明度"), |ui| {
                ui.add(
                    egui::DragValue::new(&mut fields.opacity)
                        .range(0..=100)
                        .suffix("%"),
                );
            });
        }
        material_field(ui, self.t("Texture", "贴图"), |ui| {
            ui.horizontal(|ui| {
                if let Some(texture) = &fields.texture {
                    let image = dialog
                        .preview
                        .clone()
                        .or_else(|| self.material_image(ui.ctx(), texture));
                    #[cfg(not(target_arch = "wasm32"))]
                    if self.is_native()
                        && dialog.tile.is_none()
                        && let (Some(projects), Some(session)) = (&self.native, &self.session)
                        && let Some(tile) = projects.material_image(session, texture)
                    {
                        dialog.metres = tile.metres;
                        dialog.tile = Some(tile);
                    }
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(47.0), egui::Sense::hover());
                    let [r, g, b] = fields.color;
                    let alpha = ((u16::from(fields.opacity) * 255 + 50) / 100) as u8;
                    draw_texture_swatch(ui, rect, [r, g, b, alpha], image.as_ref());
                }
                let action = if fields.texture.is_some() {
                    self.t("Replace…", "更换…")
                } else {
                    self.t("Choose…", "选择…")
                };
                replace = ui
                    .add_enabled(
                        !dialog.uploading,
                        egui::Button::new(action).min_size(Vec2::new(ui.available_width(), 36.0)),
                    )
                    .clicked();
            });
        });
        if fields.texture.is_some() {
            if self.is_native() {
                for (i, label) in [
                    self.t("Tile width", "铺贴宽度"),
                    self.t("Tile height", "铺贴高度"),
                ]
                .into_iter()
                .enumerate()
                {
                    material_field(ui, label, |ui| {
                        ui.add(
                            egui::DragValue::new(&mut dialog.metres[i])
                                .range(0.0001..=1e5)
                                .speed(0.01)
                                .suffix(" m"),
                        );
                    });
                }
            }
            material_field(ui, "", |ui| {
                if ui
                    .add_enabled(
                        !dialog.uploading,
                        egui::Button::new(self.t("Remove Texture", "移除贴图")).frame(false),
                    )
                    .clicked()
                {
                    if self.is_native()
                        && dialog.choice.as_ref().is_some_and(|c| {
                            c.base.texture.is_some() && c.base.texture == fields.texture
                        })
                    {
                        dialog.confirm_remove = true;
                    } else {
                        fields.texture = dialog
                            .choice
                            .as_ref()
                            .filter(|_| self.is_native())
                            .and_then(|c| c.base.texture.clone());
                        dialog.preview = None;
                        #[cfg(not(target_arch = "wasm32"))]
                        {
                            dialog.tile = None;
                        }
                    }
                }
            });
        }
        if self.is_native() && dialog.choice.is_some() {
            ui.label(
                RichText::new(self.t(
                    "Changes update all uses of this material.",
                    "修改会更新整个工程中使用此材质的对象。",
                ))
                .color(chrome::colors(ui).muted),
            );
        }
        if replace {
            dialog.uploading = true;
            self.choose_material_image(ui.ctx(), dialog.ticket);
        }
        if dialog.uploading {
            ui.spinner();
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn paint_side(
    row: &mut formo_api::FaceAttributes,
    owner: Option<&String>,
    back: bool,
    paint: &str,
) -> bool {
    let [front, rear] = row.paints(owner);
    if (if back { rear } else { front }).map(String::as_str) == Some(paint) {
        return false;
    }
    if back {
        row.back_texture = None;
        row.back_material = Some(paint.into())
    } else {
        row.back_material = rear.cloned();
        row.texture = None;
        row.material = Some(paint.into());
    }
    row.double_sided = false;
    true
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn tile_handle(ctx: &Context, tile: &Tile) -> TextureHandle {
    ctx.load_texture(
        format!("material-{}", tile.id),
        egui::ColorImage::from_rgba_unmultiplied(tile.pixels.map(|v| v as usize), &tile.rgba),
        egui::TextureOptions::LINEAR,
    )
}

fn material_field(ui: &mut Ui, label: &str, edit: impl FnOnce(&mut Ui)) {
    if ui.available_width() < 272.0 {
        if !label.is_empty() {
            ui.label(label);
        }
        ui.vertical_centered_justified(edit);
        return;
    }
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(92.0, 36.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_min_width(92.0);
                ui.label(label);
            },
        );
        ui.vertical_centered_justified(edit);
    });
}

pub(super) fn draw_texture_swatch(
    ui: &Ui,
    rect: Rect,
    rgba: [u8; 4],
    image: Option<&TextureHandle>,
) {
    let painter = ui.painter();
    let [r, g, b, a] = rgba;
    let border = egui::Stroke::new(1.0_f32, chrome::colors(ui).line);
    if a < 255 || image.is_some() {
        let cell = (rect.width().min(rect.height()) / 7.0).max(4.0);
        let cols = (rect.width() / cell).ceil() as i32;
        let rows = (rect.height() / cell).ceil() as i32;
        for row in 0..rows {
            for col in 0..cols {
                let square = Rect::from_min_size(
                    rect.min + Vec2::new(col as f32 * cell, row as f32 * cell),
                    Vec2::splat(cell),
                );
                painter.rect_filled(
                    square.intersect(rect),
                    0,
                    Color32::from_gray(if (col + row) % 2 == 0 { 232 } else { 208 }),
                );
            }
        }
    }
    if let Some(image) = image {
        painter.image(
            image.id(),
            rect,
            Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            Color32::from_white_alpha(a),
        );
    } else {
        painter.rect_filled(rect, 1, Color32::from_rgba_unmultiplied(r, g, b, a));
    }
    painter.rect_stroke(rect, 1, border, egui::StrokeKind::Inside);
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::{
        api::Snapshot,
        native::{Job, Projects},
    };
    use formo_api::{Action, Request as Recipe, Step};

    fn commit(snapshot: &Snapshot, mut request: Recipe) -> Job {
        if request.base.is_none() {
            request.base.clone_from(&snapshot.revision);
        }
        Job::Command {
            session: snapshot.session.clone(),
            request,
        }
    }

    fn save(projects: &Projects, view: &Snapshot) -> Vec<u8> {
        projects
            .save(&view.session, view.revision.as_deref().unwrap(), None)
            .unwrap()
    }

    fn building(projects: &Projects) -> Snapshot {
        let blank = projects.run(Job::New).unwrap();
        let recipe = serde_json::from_str(include_str!(
            "../../../examples/model/standalone-building.json"
        ))
        .unwrap();
        projects.run(commit(&blank, recipe)).unwrap()
    }

    fn pick(view: &Snapshot, name: &str, color: [u8; 3]) -> MaterialDialog {
        let mut dialog = MaterialDialog {
            base: view.revision.clone(),
            ..Default::default()
        };
        if let Some(found) = view.materials.iter().find(|m| m.name == name) {
            dialog.select(Some(MaterialChoice {
                base: found.clone(),
                library: None,
            }));
        } else {
            dialog.new_solid();
            dialog.fields.as_mut().unwrap().name = name.into();
        }
        dialog.fields.as_mut().unwrap().color = color;
        dialog
    }

    fn visible_material_label(frame: &egui::FullOutput, bounds: Rect, label: &str) -> Rect {
        frame
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(text) if text.galley.text() == label => {
                    let rect = Rect::from_min_size(text.pos, text.galley.size());
                    let visible = s.clip_rect.intersect(bounds).expand(1.0);
                    assert!(
                        visible.contains_rect(rect),
                        "{label} {rect:?} outside {visible:?}"
                    );
                    Some(rect)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing material control {label} in {bounds:?}"))
    }

    #[test]
    fn material_library_reselect_keeps_drafts_and_another_card_still_switches() {
        fn fields(app: &Workbench) -> &MaterialFields {
            let dialog = app.material_library.dialog.as_ref().unwrap();
            dialog.fields.as_ref().unwrap()
        }

        let ctx = Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = Workbench::build(&cc, "native:".into()).unwrap();
        app.native = Some(Projects::default());
        app.chinese = false;
        for name in ["Pine", "Ash"] {
            app.materials.push(Material {
                name: name.into(),
                color: [90, 80, 70, 255],
                texture: None,
            });
        }
        let mut draft = MaterialDialog::default();
        draft.select(Some(MaterialChoice {
            library: None,
            base: app.materials[0].clone(),
        }));
        app.material_library.dialog = Some(draft);
        let screen = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1280., 720.));
        let draw = |app: &mut Workbench, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| app.material_dialog(ctx),
            )
        };
        let click = |app: &mut Workbench, pos| {
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            draw(app, vec![egui::Event::PointerMoved(pos), button(true)]);
            draw(app, vec![button(false)]);
        };
        for _ in 0..3 {
            draw(&mut app, vec![]);
        }
        let frame = draw(&mut app, vec![]);
        let label = visible_material_label(&frame, screen, "Name");
        click(&mut app, label.center() + Vec2::X * 120.);
        draw(&mut app, vec![egui::Event::Text("Summer".into())]);
        let name = fields(&app).name.clone();
        assert!(name.contains("Summer"));
        let frame = draw(&mut app, vec![]);
        let pine = visible_material_label(&frame, screen, "Pine").center();
        let ash = visible_material_label(&frame, screen, "Ash").center();
        click(&mut app, pine);
        assert_eq!(fields(&app).name, name);
        click(&mut app, ash);
        assert_eq!(fields(&app).name, "Ash");

        // An RGB edit accepted in the color picker is still a library draft.
        let dialog = app.material_library.dialog.as_mut().unwrap();
        dialog.fields.as_mut().unwrap().color = [12, 34, 56];
        click(&mut app, ash);
        assert_eq!(fields(&app).color, [12, 34, 56]);
        click(&mut app, pine);
        assert_eq!(fields(&app).name, "Pine");
        assert_eq!(fields(&app).color, [90, 80, 70]);
        assert_eq!(app.materials[0].name, "Pine");
        assert_eq!(app.materials[1].color, [90, 80, 70, 255]);
    }

    #[test]
    fn material_library_new_color_in_wide_and_stacked_layouts_keeps_model_untouched() {
        for (width, height, chinese, count, texture) in [
            (1080.0, 900.0, false, 1, false),
            (520.0, 900.0, true, 1, false),
            (1080.0, 900.0, true, 32, false),
            (520.0, 900.0, false, 0, false),
            (1080.0, 900.0, true, 0, false),
            (1080.0, 900.0, false, 1, true),
            (420.0, 960.0, true, 1, true),
            (420.0, 500.0, false, 1, false),
        ] {
            let ctx = Context::default();
            let cc = eframe::CreationContext::_new_kittest(ctx.clone());
            let mut app = Workbench::build(&cc, "native:".into()).unwrap();
            app.native = Some(Projects::default());
            app.chinese = chinese;
            let material = Material {
                name: "Architectural concrete · 清水混凝土".into(),
                color: [21, 52, 133, 255],
                texture: texture.then(|| "tile".to_owned()),
            };
            let mut draft = MaterialDialog::default();
            if count == 0 {
                draft.new_solid();
            } else {
                app.materials.push(material.clone());
                for i in 1..count {
                    app.materials.push(Material {
                        name: format!("Concrete {i}"),
                        ..material.clone()
                    });
                }
                draft.select(Some(MaterialChoice {
                    library: None,
                    base: material.clone(),
                }));
            }
            app.material_library.dialog = Some(draft);
            let screen = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(width, height));
            let mut draw = |events| {
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        events,
                        ..Default::default()
                    },
                    |ctx| app.material_dialog(ctx),
                )
            };
            for _ in 0..3 {
                draw(vec![]);
            }
            let bounds = || {
                let rect = ctx.memory(|m| m.area_rect(egui::Id::new("material-library")).unwrap());
                assert!(screen.contains_rect(rect), "{rect:?} outside {screen:?}");
                assert!(
                    rect.width() <= width - 28.0 && rect.width() <= 780.0,
                    "{rect:?}"
                );
                if width >= 900.0 && !texture && count <= 1 {
                    let ratio = rect.width() / rect.height();
                    assert!((1.56..=1.80).contains(&ratio), "{rect:?}, aspect {ratio}");
                }
                rect
            };
            let before = draw(vec![]);
            let rect = bounds();
            let label = if chinese { "新建纯色" } else { "New Color" };
            let pos = visible_material_label(&before, rect, label).center();
            if texture {
                for control in if chinese {
                    ["更换…", "铺贴宽度", "铺贴高度", "移除贴图"]
                } else {
                    ["Replace…", "Tile width", "Tile height", "Remove Texture"]
                } {
                    visible_material_label(&before, rect, control);
                }
            }
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            draw(vec![egui::Event::PointerMoved(pos), button(true)]);
            draw(vec![button(false)]);
            draw(vec![]);
            let after = draw(vec![]);
            let rect = bounds();
            if height >= 900.0 {
                let new_pos = visible_material_label(&after, rect, label).center();
                assert!(new_pos.distance(pos) < 2.0);
            }
            let name = if chinese {
                "浅色石材"
            } else {
                "Pale stone"
            };
            let output = draw(vec![egui::Event::Text(name.into())]);
            let rect = bounds();
            visible_material_label(&output, rect, name);
            for (english, zh) in [
                ("New material", "新建材质"),
                ("Name", "名称"),
                ("Color", "颜色"),
                ("Choose…", "选择…"),
                ("Cancel", "取消"),
                ("Save Material", "保存材质"),
            ] {
                visible_material_label(&output, rect, if chinese { zh } else { english });
            }
            let dialog = app.material_library.dialog.as_ref().unwrap();
            assert!(dialog.choice.is_none());
            assert_eq!(dialog.fields.as_ref().unwrap().name, name);
            assert_eq!(app.materials.len(), count);
            if count > 0 {
                assert_eq!(app.materials[0].name, material.name);
                assert_eq!(app.materials[0].color, material.color);
            }
        }
    }

    #[test]
    fn native_texture_read_rejects_oversized_files_before_decode() {
        let file = tempfile::NamedTempFile::new().unwrap();
        file.as_file().set_len(u64::from(MAX_TILE_BYTES) + 1).unwrap();
        let dropped = egui::DroppedFile {
            path: Some(file.path().to_owned()),
            ..Default::default()
        };
        let (tx, rx) = mpsc::channel();
        api::read_dropped_assets(vec![dropped], Some(MAX_TILE_BYTES), move |result| {
            tx.send(result.is_err()).unwrap();
        });
        assert!(rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap());
    }

    #[test]
    fn native_image_webp_is_limited_to_face_me_and_keeps_alpha() {
        use image::ImageEncoder;
        let mut bytes = Vec::new();
        let pixels = [180, 10, 40, 128, 0, 0, 0, 255];
        image::codecs::webp::WebPEncoder::new_lossless(&mut bytes)
            .write_image(&pixels, 2, 1, image::ExtendedColorType::Rgba8).unwrap();
        assert!(load_tile(&bytes).is_err());
        assert!(load_image_tile(&bytes[..12], true).is_err());
        let tile = load_image_tile(&bytes, true).unwrap();
        assert_eq!(tile.pixels, [2, 1]);
        assert_eq!(&tile.rgba[..], &pixels);
        assert!(tile.alpha);
    }

    #[test]
    fn native_image_jpeg_round_trip_and_invalid_bytes() {
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 90)
            .encode(
                &[180, 20, 0, 180, 20, 0],
                2,
                1,
                image::ExtendedColorType::Rgb8,
            )
            .unwrap();
        let t = load_tile(&bytes).unwrap();
        assert_eq!(t.pixels, [2, 1]);
        assert_eq!(t.metres, [1., 0.5]);
        assert!(!t.alpha && t.rgba[0] > 150);
        assert!(load_tile(&[0, 1, 2, 3]).is_err());
        assert!(load_tile(&bytes[..10]).is_err());
    }

    #[test]
    fn new_color_and_selected_instances_share_one_revision_and_survive_reopen() {
        let projects = Projects::default();
        let scene = building(&projects);
        let before = save(&projects, &scene);
        let posts: Vec<_> = scene
            .objects
            .as_ref()
            .unwrap()
            .iter()
            .filter(|o| o.name.starts_with('柱'))
            .map(|o| o.id.clone())
            .collect();
        assert_eq!(posts.len(), 3);
        let draft = pick(&scene, "釉蓝", [22, 62, 97]);
        let paint = draft.native_request(&posts[..2]).unwrap();
        assert_eq!(paint.steps.len(), 2);
        let painted = projects.run(commit(&scene, paint.clone())).unwrap();
        let after = save(&projects, &painted);
        assert_ne!(before, after);
        assert!(
            projects
                .run(commit(&painted, paint))
                .err()
                .unwrap()
                .contains("conflict")
        );
        let back = projects
            .run(commit(&painted, Recipe::new(Action::Undo)))
            .unwrap();
        assert_eq!(save(&projects, &back), before);
        let again = projects
            .run(commit(&back, Recipe::new(Action::Redo)))
            .unwrap();
        assert_eq!(save(&projects, &again), after);
        projects.close(&again.session);
        let opened = projects
            .run(Job::Open {
                name: "改色.fm".into(),
                bytes: after.clone(),
            })
            .unwrap();
        assert_eq!(save(&projects, &opened), after);
        assert!(!opened.can_undo);
        let recolor = pick(&opened, "釉蓝", [19, 84, 150])
            .native_request(&[])
            .unwrap();
        assert!(matches!(
            recolor.steps.as_slice(),
            [Step::SetMaterialColor { .. }]
        ));
        let tinted = projects.run(commit(&opened, recolor)).unwrap();
        for (i, id) in posts.iter().enumerate() {
            let colors: Vec<_> = tinted
                .mesh
                .as_ref()
                .unwrap()
                .triangles
                .iter()
                .filter(|t| t.object.as_ref() == Some(id))
                .map(|t| t.color)
                .collect();
            let expected = if i == 2 {
                [174, 182, 191, 255]
            } else {
                [19, 84, 150, 255]
            };
            assert_eq!(colors, vec![expected; 12]);
        }
        let restored = projects
            .run(commit(&tinted, Recipe::new(Action::Undo)))
            .unwrap();
        assert_eq!(save(&projects, &restored), after);
    }

    #[test]
    fn same_name_textures_remain_distinct_after_rename_history_and_reopen() {
        use image::ImageEncoder;
        let dir = tempfile::tempdir().unwrap();
        let pixels = [[255, 0, 0, 255], [0, 255, 0, 255]];
        let paths = ["a", "b"].map(|leaf| dir.path().join(leaf).join("tile.png"));
        for (path, pixel) in paths.iter().zip(pixels) {
            std::fs::create_dir(path.parent().unwrap()).unwrap();
            let mut image = Vec::new();
            image::codecs::png::PngEncoder::new(&mut image)
                .write_image(&pixel, 1, 1, image::ExtendedColorType::Rgba8)
                .unwrap();
            std::fs::write(path, image).unwrap();
        }
        let originals = paths.each_ref().map(|p| std::fs::read(p).unwrap());
        assert_eq!(originals[0].len(), originals[1].len());
        let projects = Projects::default();
        let mut scene = building(&projects);
        let ids = [0, 1].map(|i| scene.objects.as_ref().unwrap()[i].id.clone());
        for (i, name) in ["Red", "Green"].into_iter().enumerate() {
            let file = egui::DroppedFile { path: Some(paths[i].clone()), ..Default::default() };
            let (tx, rx) = mpsc::channel();
            api::read_dropped_assets(vec![file], Some(MAX_TILE_BYTES), move |result| {
                tx.send(result).unwrap();
            });
            let files = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap().unwrap();
            assert_eq!(files[0].name, "tile.png");
            let tile = load_tile(&files[0].bytes).unwrap();
            let mut draft = pick(&scene, name, [255; 3]);
            draft.fields.as_mut().unwrap().texture = Some(tile.id.clone());
            draft.tile = Some(tile);
            draft.metres = [1.25, 0.35];
            let request = draft.native_request(&ids[i..=i]).unwrap();
            scene = projects.run(commit(&scene, request)).unwrap();
        }
        let before = save(&projects, &scene);
        let mut change = pick(&scene, "Red", [255; 3]);
        change.fields.as_mut().unwrap().name = "Scarlet".into();
        let request = change.native_request(&ids).unwrap();
        assert!(matches!(request.steps.as_slice(), [Step::RenameMaterial { .. }]));
        let renamed = projects.run(commit(&scene, request)).unwrap();
        let saved = save(&projects, &renamed);
        let undo = projects.run(commit(&renamed, Recipe::new(Action::Undo))).unwrap();
        assert_eq!(save(&projects, &undo), before);
        let redo = projects.run(commit(&undo, Recipe::new(Action::Redo))).unwrap();
        assert_eq!(save(&projects, &redo), saved);
        projects.close(&redo.session);
        let opened = projects.run(Job::Open { name: "tiles.fm".into(), bytes: saved }).unwrap();
        let mut seen = HashSet::new();
        for (i, name) in ["Scarlet", "Green"].into_iter().enumerate() {
            let owner = opened.objects.as_ref().unwrap().iter().find(|o| o.id == ids[i]).unwrap();
            assert_eq!(owner.material.as_deref(), Some(name));
            let paint = opened.materials.iter().find(|m| m.name == name).unwrap();
            let key = paint.texture.as_deref().unwrap();
            assert!(seen.insert(key));
            let tile = projects.material_image(&opened.session, key).unwrap();
            assert_eq!(tile.metres, [1.25, 0.35]);
            assert_eq!(&*tile.rgba, &pixels[i]);
            assert_eq!(std::fs::read(&paths[i]).unwrap(), originals[i]);
        }
    }

    #[test]
    fn locked_second_target_rolls_back_palette_and_first_assignment() {
        let projects = Projects::default();
        let scene = building(&projects);
        let items = scene.objects.as_ref().unwrap();
        let selected = [items[0].id.clone(), items[1].id.clone()];
        let lock = crate::native::command(&json!({"op":"object_lock","ids":[selected[1]]}), items)
            .unwrap();
        let locked = projects.run(commit(&scene, lock)).unwrap();
        let before = save(&projects, &locked);
        for name in ["新釉", "陶土"] {
            let paint = pick(&locked, name, [22, 62, 97])
                .native_request(&selected)
                .unwrap();
            assert!(
                projects
                    .run(commit(&locked, paint))
                    .err()
                    .unwrap()
                    .contains("locked")
            );
            assert_eq!(save(&projects, &locked), before);
        }
        let reopened = projects
            .run(commit(&locked, Recipe::new(Action::Undo)))
            .unwrap();
        assert_eq!(reopened.history_state, scene.history_state);
    }

    #[test]
    fn no_draft_can_silently_change_an_unsupported_property() {
        let projects = Projects::default();
        let scene = building(&projects);
        let mut edit = pick(&scene, "陶土", [22, 62, 97]);
        edit.fields.as_mut().unwrap().opacity = 95;
        assert!(edit.native_request(&[]).is_err());
        edit.fields.as_mut().unwrap().opacity = 100;
        edit.fields.as_mut().unwrap().texture = Some("unsupported".into());
        assert!(edit.native_request(&[]).is_err());
        edit.fields.as_mut().unwrap().texture = None;
        edit.fields.as_mut().unwrap().name = "混凝土".into();
        edit.fields.as_mut().unwrap().color[0] = edit.choice.as_ref().unwrap().base.color[0] ^ 1;
        assert!(edit.native_request(&[]).is_err());
    }
}
