use std::{
    collections::{HashMap, HashSet},
    sync::mpsc::{self, Receiver, Sender},
};

use eframe::egui::{
    self, Align, Align2, Color32, Context, FontId, Key, Layout, Rect, RichText, TextureHandle, Ui,
    Vec2,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Workbench;
use crate::{
    api::{self, Material, Request},
    chrome::{self, INK, LINE, MUTED},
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

#[derive(Default)]
struct MaterialDialog {
    #[cfg(not(target_arch = "wasm32"))]
    base: Option<String>,
    ticket: u64,
    library: bool,
    query: String,
    choice: Option<MaterialChoice>,
    fields: Option<MaterialFields>,
    uploading: bool,
    error: Option<String>,
}

impl MaterialDialog {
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
        if fields.opacity != 100 || fields.texture.is_some() || self.library {
            return Err("独立版目前只能编辑不透明纯色材质。".into());
        }
        if let Some(choice) = &self.choice {
            if choice.library.is_some() || fields.name != choice.base.name {
                return Err("独立版暂不支持外部材质和改名。".into());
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

    pub(super) fn material_dialog(&mut self, ctx: &Context) {
        let Some(mut dialog) = self.material_library.dialog.take() else {
            return;
        };
        let escape = ctx.input(|input| input.key_pressed(Key::Escape));
        let mut close = false;
        let mut apply = false;
        let shown = chrome::modal(ctx, "material-library", |ui| {
            let width = chrome::dialog_width(ctx, 868.0);
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.heading(self.t("Material Library", "材质库"));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close |= self
                        .icon_button(ui, "window_close", self.t("Close", "关闭"), true)
                        .clicked();
                });
            });
            ui.add_space(10.0);
            ui.separator();
            let stacked = width < 690.0;
            egui::ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 167.0).max(125.0))
                .show(ui, |ui| {
                    if stacked {
                        ui.horizontal(|ui| self.material_tabs(ui, &mut dialog, true));
                        self.material_grid(ui, &mut dialog, width - 16.0, 207.0);
                        ui.separator();
                        self.material_details(ui, &mut dialog);
                    } else {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.allocate_ui_with_layout(
                                Vec2::new(111.0, 340.0),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    self.material_tabs(ui, &mut dialog, false);
                                },
                            );
                            material_divider(ui, 340.0);
                            ui.allocate_ui_with_layout(
                                Vec2::new(width - 400.0, 340.0),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    self.material_grid(ui, &mut dialog, width - 400.0, 287.0);
                                },
                            );
                            material_divider(ui, 340.0);
                            ui.allocate_ui_with_layout(
                                Vec2::new(245.0, 340.0),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    self.material_details(ui, &mut dialog);
                                },
                            );
                        });
                    }
                });
            if let Some(error) = &dialog.error {
                ui.label(RichText::new(error).color(chrome::MARKER));
            }
            let changed = dialog
                .choice
                .as_ref()
                .zip(dialog.fields.as_ref())
                .is_some_and(|(choice, fields)| {
                    fields != &MaterialFields::from(&choice.base) || choice.library.is_some()
                });
            let creating = self.is_native() && dialog.choice.is_none();
            let apply_to_selection = !self.selected.is_empty();
            chrome::dialog_footer(ui, |ui| {
                let label = if self.is_native() && changed && apply_to_selection {
                    self.t("Recolor and Apply", "全局改色并涂装")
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
    fn submit_material(&mut self, ctx: &Context, mut dialog: MaterialDialog) {
        match dialog.native_request(&self.selected) {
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

    fn material_tabs(&self, ui: &mut Ui, dialog: &mut MaterialDialog, inline: bool) {
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.add_space(8.0);
        for (library, label) in [
            (false, self.t("In Model", "本文件")),
            (true, self.t("Library", "材质库")),
        ] {
            if self.is_native() && library {
                if ui.button(self.t("New Color", "新建纯色")).clicked() {
                    dialog.new_solid();
                }
                break;
            }
            let selected = dialog.library == library;
            let response = ui.add_enabled(
                !dialog.uploading,
                egui::Button::new("").frame(false).min_size(Vec2::new(
                    if inline { 114.0 } else { ui.available_width() },
                    40.0,
                )),
            );
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::SelectableLabel,
                    response.enabled(),
                    selected,
                    label,
                )
            });
            if inline {
                ui.painter().add(chrome::horizontal_control_background(
                    &response,
                    response.rect,
                    selected,
                ));
            } else {
                chrome::paint_control(ui, &response, response.rect, selected);
            }
            ui.painter().text(
                response.rect.left_center() + Vec2::new(13.0, 0.0),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(17.0),
                INK,
            );
            if response.clicked() && !selected {
                dialog.library = library;
                dialog.query.clear();
                dialog.select(None);
            }
        }
    }

    fn material_grid(&mut self, ui: &mut Ui, dialog: &mut MaterialDialog, width: f32, height: f32) {
        ui.add_space(8.0);
        ui.add(
            egui::TextEdit::singleline(&mut dialog.query)
                .hint_text(self.t("Search materials…", "搜索材质…"))
                .desired_width(width - 4.0),
        );
        ui.add_space(9.0);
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
                    ui.label(error);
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
        if choices.is_empty() {
            ui.label(
                RichText::new(self.t("No matching materials.", "没有匹配的材质。")).color(MUTED),
            );
            return;
        }
        let columns = ((width + 10.0) / 103.0).floor().clamp(2.0, 6.0) as usize;
        let cell = ((width - 16.0) / columns as f32 - 8.0).clamp(65.0, 102.0);
        egui::ScrollArea::vertical()
            .id_salt(("material-grid", dialog.library))
            .max_height(height)
            .show_rows(
                ui,
                cell + 29.0,
                choices.len().div_ceil(columns),
                |ui, rows| {
                    for row in rows {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            for choice in choices.iter().skip(row * columns).take(columns) {
                                let active = dialog.choice.as_ref().is_some_and(|picked| {
                                    picked.library == choice.library
                                        && picked.base.name == choice.base.name
                                });
                                let (rect, response) = ui.allocate_exact_size(
                                    Vec2::new(cell, cell + 25.0),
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
                                let caption = ui.painter().layout_no_wrap(
                                    choice.base.name.clone(),
                                    FontId::proportional(15.0),
                                    INK,
                                );
                                let label = Rect::from_center_size(
                                    band.center(),
                                    Vec2::new(
                                        (caption.size().x + 14.0).min(band.width()),
                                        band.height(),
                                    ),
                                );
                                ui.painter().add(chrome::horizontal_control_background(
                                    &response, label, active,
                                ));
                                ui.painter()
                                    .with_clip_rect(label.shrink2(Vec2::new(3.0, 0.0)))
                                    .galley(label.center() - caption.size() * 0.5, caption, INK);
                                if response.on_hover_text(&choice.base.name).clicked()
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
        let Some(fields) = &mut dialog.fields else {
            ui.add_space(10.0);
            ui.label(
                RichText::new(self.t("Select a material to edit.", "选择要编辑的材质。"))
                    .color(MUTED),
            );
            return;
        };
        ui.add_space(8.0);
        let label = if fields.name.is_empty() {
            self.t("Material", "材质").to_owned()
        } else {
            fields.name.clone()
        };
        ui.add(egui::Label::new(RichText::new(&label).size(20.0).strong()).truncate());
        ui.add_space(13.0);
        let mut replace = false;
        egui::Grid::new("material-details")
            .min_col_width(78.0)
            .spacing([10.0, 12.0])
            .show(ui, |ui| {
                ui.label(self.t("Name", "名称"));
                ui.add(
                    chrome::dialog_input(
                        egui::TextEdit::singleline(&mut fields.name)
                            .interactive(!self.is_native() || dialog.choice.is_none()),
                    )
                    .desired_width(140.0),
                );
                ui.end_row();
                ui.label(self.t("Color", "颜色"));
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
                ui.end_row();
                if self.is_native() {
                    return;
                }
                ui.label(self.t("Opacity", "不透明度"));
                ui.add(
                    egui::DragValue::new(&mut fields.opacity)
                        .range(0..=100)
                        .suffix("%"),
                );
                ui.end_row();
                ui.label(self.t("Texture", "贴图"));
                ui.horizontal(|ui| {
                    if let Some(texture) = &fields.texture {
                        let image = self.material_image(ui.ctx(), texture);
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::splat(47.0), egui::Sense::hover());
                        let [r, g, b] = fields.color;
                        let alpha = ((u16::from(fields.opacity) * 255 + 50) / 100) as u8;
                        draw_texture_swatch(ui, rect, [r, g, b, alpha], image.as_ref());
                    }
                    replace = ui
                        .add_enabled(
                            !dialog.uploading,
                            egui::Button::new(self.t("Choose…", "更换…")),
                        )
                        .clicked();
                });
                ui.end_row();
                if fields.texture.is_some() {
                    ui.label("");
                    if ui
                        .add_enabled(
                            !dialog.uploading,
                            egui::Button::new(self.t("Remove Texture", "移除贴图")).frame(false),
                        )
                        .clicked()
                    {
                        fields.texture = None;
                    }
                    ui.end_row();
                }
            });
        if self.is_native() && dialog.choice.is_some() {
            ui.label(
                RichText::new(self.t(
                    "Changing this color updates all uses in the model.",
                    "改色会更新整个工程中使用此材质的对象。",
                ))
                .color(MUTED),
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

fn material_divider(ui: &mut Ui, height: f32) {
    let (_, rect) = ui.allocate_space(Vec2::new(1.0, height));
    ui.painter().rect_filled(rect, 0, LINE);
}

pub(super) fn draw_texture_swatch(
    ui: &Ui,
    rect: Rect,
    rgba: [u8; 4],
    image: Option<&TextureHandle>,
) {
    let painter = ui.painter();
    let [r, g, b, a] = rgba;
    let border = egui::Stroke::new(1.0_f32, LINE);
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
        assert!(edit.native_request(&[]).is_err());
    }
}
