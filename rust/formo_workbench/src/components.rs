use std::{
    collections::{BTreeMap, HashMap},
    io::Cursor,
    sync::mpsc::{self, Receiver, Sender},
};

use eframe::egui::{
    self, Align, Align2, Color32, Context, FontId, Layout, Rect, RichText, Stroke, Ui, Vec2,
};
use serde::Deserialize;
use serde_json::json;

use super::{Action, Panel, Tool, Workbench};
use crate::{
    api,
    chrome::{self, INK, LINE, MUTED, PAPER},
    viewport::{RenderScene, ViewportResponse},
};

#[derive(Clone, Copy, Default, Eq, Hash, PartialEq)]
enum Source {
    Document,
    #[default]
    Builtin,
}

impl Source {
    fn api_name(self) -> &'static str {
        match self {
            Self::Document => "document",
            Self::Builtin => "builtin",
        }
    }
}

#[derive(Clone, Eq, Hash, PartialEq)]
struct ComponentKey {
    source: Source,
    id: String,
}

#[derive(Clone, Deserialize)]
struct Component {
    id: String,
    name: String,
    name_zh: Option<String>,
    #[serde(default)]
    category: String,
    category_zh: Option<String>,
    #[serde(default)]
    thumbnail: bool,
}

impl Component {
    fn name(&self, chinese: bool) -> &str {
        if chinese {
            self.name_zh.as_deref().unwrap_or(&self.name)
        } else {
            &self.name
        }
    }

    fn category(&self, chinese: bool) -> &str {
        if chinese {
            self.category_zh.as_deref().unwrap_or(&self.category)
        } else {
            &self.category
        }
    }

    fn matches(&self, normalized: &str) -> bool {
        [
            self.name.as_str(),
            self.name_zh.as_deref().unwrap_or_default(),
            self.category.as_str(),
            self.category_zh.as_deref().unwrap_or_default(),
        ]
        .iter()
        .any(|name| name.to_lowercase().contains(normalized))
    }
}

#[derive(Deserialize)]
struct Catalog {
    builtin: Vec<Component>,
    document: Vec<Component>,
}

impl Catalog {
    fn from_source(&self, source: Source) -> &[Component] {
        match source {
            Source::Document => &self.document,
            Source::Builtin => &self.builtin,
        }
    }
}

enum Thumbnail {
    Loading,
    Image(egui::TextureHandle),
    Missing,
}

struct Placement {
    component: ComponentKey,
    preview: Option<RenderScene>,
}

enum Response {
    Catalog(Result<Catalog, String>),
    Thumbnail(ComponentKey, Result<egui::ColorImage, String>),
    Preview(ComponentKey, Result<RenderScene, String>),
}

pub(super) struct Components {
    source: Source,
    search: String,
    category: String,
    selected: Option<String>,
    catalog: Option<Catalog>,
    loading: bool,
    needs_refresh: bool,
    error: Option<String>,
    thumbnails: HashMap<ComponentKey, Thumbnail>,
    placement: Option<Placement>,
    generation: u64,
    messages: (Sender<(u64, Response)>, Receiver<(u64, Response)>),
}

impl Default for Components {
    fn default() -> Self {
        Self {
            source: Source::default(),
            search: String::new(),
            category: String::new(),
            selected: None,
            catalog: None,
            loading: false,
            needs_refresh: true,
            error: None,
            thumbnails: HashMap::new(),
            placement: None,
            generation: 0,
            messages: mpsc::channel(),
        }
    }
}

impl Components {
    fn request(
        &self,
        ctx: &Context,
        url: String,
        response: impl FnOnce(Result<Vec<u8>, String>) -> Response + Send + 'static,
    ) {
        let sender = self.messages.0.clone();
        let generation = self.generation;
        let ctx = ctx.clone();
        api::fetch(api::Request::get(url), move |result| {
            if sender.send((generation, response(result))).is_ok() {
                ctx.request_repaint();
            }
        });
    }
}

impl Workbench {
    pub(super) fn invalidate_components(&mut self, replaced: bool) {
        let state = &mut self.components;
        state.generation += 1;
        state.needs_refresh = true;
        state.loading = false;
        state.error = None;
        state.thumbnails.retain(|key, thumbnail| {
            key.source == Source::Builtin && matches!(thumbnail, Thumbnail::Image(_))
        });
        if replaced {
            state.catalog = None;
            state.selected = None;
            state.placement = None;
        }
    }

    pub(super) fn poll_components(&mut self, ctx: &Context) {
        let state = &mut self.components;
        while let Ok((generation, response)) = state.messages.1.try_recv() {
            if generation != state.generation {
                continue;
            }
            match response {
                Response::Catalog(result) => {
                    state.loading = false;
                    match result {
                        Ok(catalog) => {
                            state.error = None;
                            state.catalog = Some(catalog);
                        }
                        Err(error) => state.error = Some(error),
                    }
                }
                Response::Thumbnail(key, result) => {
                    let thumbnail = match result {
                        Ok(image) => Thumbnail::Image(ctx.load_texture(
                            format!("component-{}-{}", key.source.api_name(), key.id),
                            image,
                            egui::TextureOptions::LINEAR,
                        )),
                        Err(_) => Thumbnail::Missing,
                    };
                    state.thumbnails.insert(key, thumbnail);
                }
                Response::Preview(key, result) => {
                    if let Some(placement) = &mut state.placement
                        && placement.component == key
                        && let Ok(preview) = result
                    {
                        placement.preview = Some(preview);
                    }
                }
            }
        }
    }

    fn refresh_component_library(&mut self, ctx: &Context) {
        let Some(url) = self.session_url("components") else {
            return;
        };
        let state = &mut self.components;
        if state.needs_refresh && !state.loading {
            state.needs_refresh = false;
            state.loading = true;
            state.request(ctx, url, |response| {
                Response::Catalog(response.and_then(super::delivery::decode))
            });
        }
    }

    fn component_url(&self, operation: &str, key: &ComponentKey) -> Option<String> {
        self.session_url(operation).map(|url| {
            format!(
                "{url}?source={}&id={}",
                key.source.api_name(),
                urlencoding::encode(&key.id),
            )
        })
    }

    fn component_thumbnail(&mut self, ctx: &Context, key: ComponentKey) {
        let Some(url) = self.component_url("component-thumbnail", &key) else {
            return;
        };
        let state = &mut self.components;
        if let std::collections::hash_map::Entry::Vacant(entry) =
            state.thumbnails.entry(key.clone())
        {
            entry.insert(Thumbnail::Loading);
            state.request(ctx, url, |response| {
                Response::Thumbnail(key, response.and_then(png_thumbnail))
            });
        }
    }

    fn start_component_placement(&mut self, ctx: &Context, component: ComponentKey) {
        let Some(url) = self.component_url("component-preview", &component) else {
            return;
        };
        self.set_tool(Tool::Select);
        self.components.placement = Some(Placement {
            component: component.clone(),
            preview: None,
        });
        self.components.request(ctx, url, |response| {
            Response::Preview(component, response.and_then(super::delivery::decode))
        });
    }

    pub(super) fn component_placement_active(&self) -> bool {
        self.components.placement.is_some()
    }

    pub(super) fn cancel_component_placement(&mut self) -> bool {
        self.components.placement.take().is_some()
    }

    pub(super) fn accept_component_placement(
        &mut self,
        ctx: &Context,
        response: &ViewportResponse,
    ) -> bool {
        let Some(placement) = &self.components.placement else {
            return false;
        };
        if response.clicked
            && let Some(point) = response.point
        {
            let key = placement.component.clone();
            self.components.placement = None;
            self.edit(
                ctx,
                json!({"op":"component_place", "source":key.source.api_name(),
                       "id":key.id, "point":point.position}),
            );
        }
        true
    }

    pub(super) fn paint_component_preview(&self, ui: &Ui, response: &ViewportResponse) {
        if let Some(point) = response.point
            && let Some(scene) = self
                .components
                .placement
                .as_ref()
                .and_then(|p| p.preview.as_ref())
        {
            self.viewport
                .draw_component_preview(ui.painter(), scene, point.position);
        }
    }

    pub(super) fn component_library(&mut self, ui: &mut Ui) {
        self.refresh_component_library(ui.ctx());
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let back = self.t("Back to Structure", "返回结构");
            if self.icon_button(ui, "chevron_left", back, true).clicked() {
                self.cancel_component_placement();
                self.run(ui.ctx(), Action::ShowPanel(Panel::Structure));
            }
            ui.label(
                RichText::new(self.t("Components", "组件"))
                    .font(FontId::new(22.0, chrome::heading_family())),
            );
        });
        ui.add_space(7.0);
        let placeholder = self.t("Search components…", "搜索组件…");
        egui::Frame::new()
            .fill(SEARCH_BACKGROUND)
            .stroke(Stroke::new(1.0_f32, LINE))
            .corner_radius(4)
            .inner_margin(egui::Margin::symmetric(8, 3))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if let Some(icon) = self.icons.image("search", 15.0) {
                        ui.add(icon);
                    }
                    ui.add(
                        egui::TextEdit::singleline(&mut self.components.search)
                            .desired_width(ui.available_width())
                            .hint_text(placeholder)
                            .frame(false),
                    );
                });
            });
        ui.add_space(12.0);
        let source_label = [self.t("In This File", "本文件"), self.t("Built-in", "内置")];
        let mut between = self.components.source;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let width = ui.available_width() / 2.0;
            for (choice, label) in [Source::Document, Source::Builtin]
                .into_iter()
                .zip(source_label)
            {
                if component_tab(ui, label, between == choice, width).clicked() {
                    between = choice;
                }
            }
        });
        if self.components.source != between {
            self.components.source = between;
            self.components.category.clear();
            self.components.selected = None;
            self.cancel_component_placement();
        }

        let entries = self
            .components
            .catalog
            .as_ref()
            .map_or(&[][..], |catalog| catalog.from_source(between));
        let categories: BTreeMap<_, _> = entries
            .iter()
            .filter(|component| !component.category.is_empty())
            .map(|component| {
                (
                    component.category.clone(),
                    component.category(self.chinese).to_owned(),
                )
            })
            .collect();
        if !categories.is_empty() {
            ui.add_space(16.0);
            let all = self.t("All", "全部");
            let category = self.t("Category", "类别");
            ui.horizontal(|ui| {
                ui.label(RichText::new(category).strong());
                ui.add_space(14.0);
                chrome::combo_box("component-category")
                    .selected_text(
                        categories
                            .get(&self.components.category)
                            .map_or(all, String::as_str),
                    )
                    .width(116.0)
                    .show_ui(ui, |ui| {
                        chrome::combo_option(ui, &mut self.components.category, String::new(), all);
                        for (key, label) in &categories {
                            chrome::combo_option(
                                ui,
                                &mut self.components.category,
                                key.clone(),
                                label,
                            );
                        }
                    });
            });
            ui.add_space(5.0);
        }
        ui.separator();
        ui.add_space(7.0);
        let query = self.components.search.trim().to_lowercase();
        let filtered = entries
            .iter()
            .filter(|entry| {
                (self.components.category.is_empty() || entry.category == self.components.category)
                    && entry.matches(&query)
            })
            .cloned()
            .collect::<Vec<_>>();
        if !filtered
            .iter()
            .any(|entry| self.components.selected.as_ref() == Some(&entry.id))
        {
            self.cancel_component_placement();
            self.components.selected = filtered.first().map(|entry| entry.id.clone());
        }

        let body_height = (ui.available_height() - 119.0).max(75.0);
        egui::ScrollArea::vertical()
            .id_salt((
                "component-cards",
                between.api_name(),
                &query,
                &self.components.category,
            ))
            .auto_shrink([false, false])
            .max_height(body_height)
            .show(ui, |ui| {
                ui.set_min_height(body_height);
                if filtered.is_empty() {
                    if self.components.loading {
                        ui.spinner();
                    } else if let Some(error) = &self.components.error {
                        ui.colored_label(Color32::DARK_RED, error);
                        if ui.button(self.t("Retry", "重试")).clicked() {
                            self.components.needs_refresh = true;
                            ui.ctx().request_repaint();
                        }
                    } else if self.session.is_some() {
                        let message = if between == Source::Document
                            && query.is_empty()
                            && categories.is_empty()
                        {
                            self.t("No components in this file.", "此文件还没有组件。")
                        } else {
                            self.t("No components match.", "没有匹配的组件。")
                        };
                        ui.label(RichText::new(message).color(MUTED));
                    }
                    return;
                }
                let gap = 11.0;
                let width = (ui.available_width() - gap) / 2.0;
                for row in filtered.chunks(2) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for entry in row {
                            self.component_card(ui, between, entry, width);
                        }
                    });
                    ui.add_space(8.0);
                }
            });
        ui.separator();
        let selected = filtered
            .iter()
            .find(|entry| Some(&entry.id) == self.components.selected.as_ref());
        self.component_footer(ui, between, selected);
    }

    fn component_card(&mut self, ui: &mut Ui, source: Source, entry: &Component, width: f32) {
        let key = ComponentKey {
            source,
            id: entry.id.clone(),
        };
        let name = entry.name(self.chinese);
        let height = (width * 0.74).clamp(74.0, 136.0);
        let active = self.components.selected.as_ref() == Some(&entry.id);
        let response = ui
            .push_id(&entry.id, |ui| {
                ui.add(
                    egui::Button::new("")
                        .frame(false)
                        .min_size(Vec2::new(width, height + 33.0)),
                )
            })
            .inner;
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, active, name)
        });
        if ui.is_rect_visible(response.rect) {
            let image = response.rect.with_max_y(response.rect.top() + height);
            let caption = response.rect.with_min_y(image.bottom());
            ui.painter().rect(
                image,
                4,
                SEARCH_BACKGROUND,
                Stroke::new(1.0_f32, LINE),
                egui::StrokeKind::Inside,
            );
            if let Some(Thumbnail::Image(texture)) = self.components.thumbnails.get(&key) {
                let area = image.shrink(5.0);
                let picture = texture.size_vec2();
                let scale = (area.width() / picture.x).min(area.height() / picture.y);
                ui.painter().image(
                    texture.id(),
                    Rect::from_center_size(area.center(), picture * scale),
                    Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else {
                if entry.thumbnail {
                    self.component_thumbnail(ui.ctx(), key);
                }
                if let Some(icon) = self.icons.image("tree_cube", 32.0) {
                    icon.tint(MUTED).paint_at(
                        ui,
                        Rect::from_center_size(image.center(), Vec2::splat(32.0)),
                    );
                }
            }
            if active {
                chrome::accent(ui.painter(), caption);
            } else if response.hovered() || response.has_focus() {
                ui.painter().rect_filled(caption, 0, LINE);
            }
            ui.painter()
                .with_clip_rect(caption.shrink2(Vec2::new(6.0, 0.0)))
                .text(
                    caption.center(),
                    Align2::CENTER_CENTER,
                    name,
                    FontId::proportional(15.0),
                    INK,
                );
        }
        if response.clicked() && !active {
            self.cancel_component_placement();
            self.components.selected = Some(entry.id.clone());
        }
        response.on_hover_text(name);
    }

    fn component_footer(&mut self, ui: &mut Ui, source: Source, selected: Option<&Component>) {
        ui.add_space(12.0);
        if let Some(entry) = selected {
            let placing = self.component_placement_active();
            let kind = if source == Source::Builtin {
                self.t("Built-in component", "内置组件")
            } else {
                self.t("Document component", "本文件组件")
            };
            ui.horizontal(|ui| {
                let name = RichText::new(entry.name(self.chinese)).strong().size(16.0);
                ui.add(egui::Label::new(name).truncate());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(kind).color(MUTED));
                });
            });
            ui.add_space(14.0);
            ui.separator();
            ui.add_space(8.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = if placing {
                    self.t("Cancel Placement", "取消放置")
                } else {
                    self.t("Insert into Model", "插入到模型")
                };
                let button = egui::Button::new(RichText::new(label).color(Color32::WHITE))
                    .fill(INK)
                    .min_size(Vec2::new(140.0, 40.0));
                if ui.add_enabled(!self.busy, button).clicked() {
                    if placing {
                        self.cancel_component_placement();
                    } else {
                        self.start_component_placement(
                            ui.ctx(),
                            ComponentKey {
                                source,
                                id: entry.id.clone(),
                            },
                        );
                    }
                }
            });
        }
    }
}

const SEARCH_BACKGROUND: Color32 = Color32::from_rgb(250, 249, 247);

fn component_tab(ui: &mut Ui, label: &str, selected: bool, width: f32) -> egui::Response {
    let tab = ui.add(
        egui::Button::new("")
            .frame(false)
            .min_size(Vec2::new(width, 34.0)),
    );
    tab.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, label)
    });
    ui.painter().rect(
        tab.rect,
        3,
        PAPER,
        Stroke::new(1.0_f32, LINE),
        egui::StrokeKind::Inside,
    );
    if selected {
        chrome::accent(ui.painter(), tab.rect);
    } else if tab.hovered() || tab.has_focus() {
        ui.painter().rect_filled(tab.rect.shrink(1.0), 3, LINE);
    }
    ui.painter().text(
        tab.rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(15.0),
        INK,
    );
    tab
}

fn png_thumbnail(bytes: Vec<u8>) -> Result<egui::ColorImage, String> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|error| error.to_string())?;
    let size = reader
        .output_buffer_size()
        .filter(|size| *size <= 4 * 1024 * 1024)
        .ok_or("Component thumbnail is too large.")?;
    let mut pixels = vec![0; size];
    let frame = reader
        .next_frame(&mut pixels)
        .map_err(|error| error.to_string())?;
    let size = [frame.width as usize, frame.height as usize];
    let pixels = &pixels[..frame.buffer_size()];
    let image = match frame.color_type {
        png::ColorType::Rgb => egui::ColorImage::from_rgb(size, pixels),
        png::ColorType::Rgba => egui::ColorImage::from_rgba_unmultiplied(size, pixels),
        png::ColorType::Grayscale => egui::ColorImage::from_gray(size, pixels),
        png::ColorType::GrayscaleAlpha => {
            let rgba: Vec<_> = pixels
                .chunks_exact(2)
                .flat_map(|p| [p[0], p[0], p[0], p[1]])
                .collect();
            egui::ColorImage::from_rgba_unmultiplied(size, &rgba)
        }
        png::ColorType::Indexed => return Err("Could not expand the component thumbnail.".into()),
    };
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_the_builtin_bench_thumbnail() {
        let bytes = include_bytes!("../../../resources/components/thumbs/banco.png");
        let image = png_thumbnail(bytes.to_vec()).unwrap();
        assert!(image.size[0] > 32 && image.size[1] > 32);
        assert!(image.pixels.iter().any(|pixel| *pixel != image.pixels[0]));
    }
}
