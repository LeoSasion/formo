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

struct MaterialDialog {
    ticket: u64,
    library: bool,
    query: String,
    choice: Option<MaterialChoice>,
    fields: Option<MaterialFields>,
    uploading: bool,
    error: Option<String>,
}

impl MaterialDialog {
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
        let Some(url) = self.session_url("materials") else {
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
            ticket: state.serial,
            library: found.is_none(),
            query: String::new(),
            choice: None,
            fields: None,
            uploading: false,
            error: None,
        };
        dialog.select(found.map(|base| MaterialChoice {
            library: None,
            base,
        }));
        state.dialog = Some(dialog);
        let session = self.session.clone().unwrap();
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
        let mut close = ctx.input(|input| input.key_pressed(Key::Escape));
        let mut apply = false;
        chrome::modal(ctx, "material-library", |ui| {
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
            let apply_to_selection = !self.selected.is_empty();
            chrome::dialog_footer(ui, |ui| {
                let label = if apply_to_selection {
                    self.t("Apply to Selection", "应用到选区")
                } else {
                    self.t("Save Material", "保存材质")
                };
                let enabled = !self.busy
                    && !dialog.uploading
                    && (changed || apply_to_selection)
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
        if apply {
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

    fn material_tabs(&self, ui: &mut Ui, dialog: &mut MaterialDialog, inline: bool) {
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.add_space(8.0);
        for (library, label) in [
            (false, self.t("In Model", "本文件")),
            (true, self.t("Library", "材质库")),
        ] {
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
                    chrome::dialog_input(egui::TextEdit::singleline(&mut fields.name))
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
                    Some(&mut fields.opacity),
                    &title,
                    self.chinese,
                );
                ui.end_row();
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
