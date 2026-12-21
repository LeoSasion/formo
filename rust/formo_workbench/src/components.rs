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

use super::{Action, Panel, Tool, Workbench, actions::NameTarget};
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
    #[serde(default)]
    instances: Vec<String>,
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

#[derive(Deserialize)]
struct PastePreview {
    reference: [f32; 3],
    mesh: RenderScene,
}

enum Response {
    Catalog(Result<Catalog, String>),
    Thumbnail(ComponentKey, Result<egui::ColorImage, String>),
    Preview(ComponentKey, Result<RenderScene, String>),
    Paste(u64, Result<PastePreview, String>),
    Parts(String, Result<PartsReport, String>),
}

#[derive(Deserialize)]
struct Part {
    id: String,
    name: String,
    material: String,
    size: [f64; 3],
    hidden: bool,
}

#[derive(Deserialize)]
struct Cut {
    qty: usize,
    size: [f64; 3],
    material: String,
}

#[derive(Deserialize)]
struct PartsReport {
    name: String,
    rows: Vec<Part>,
    cut: Vec<Cut>,
    text_en: String,
    text_zh: String,
}

struct Replacement {
    ids: Vec<String>,
    keep: bool,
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
    paste_request: u64,
    paste: Option<PastePreview>,
    replacement: Option<Replacement>,
    parts_id: Option<String>,
    parts_result: Option<Result<PartsReport, String>>,
    parts_loading: bool,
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
            paste_request: 0,
            paste: None,
            replacement: None,
            parts_id: None,
            parts_result: None,
            parts_loading: false,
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
    pub(super) fn component_targets(&self) -> Vec<String> {
        self.outliner_groups
            .iter()
            .filter(|group| {
                group.component && !group.billboard && self.selected.contains(&group.id)
            })
            .map(|group| group.id.clone())
            .collect()
    }

    pub(super) fn can_make_component(&self) -> bool {
        (self.can_group || self.is_native() && self.selected.len() == 1)
            && !self.selected.is_empty()
            && !self.outliner_groups.iter().any(|group| {
                self.selected.contains(&group.id)
                    && (group.billboard || self.selected.len() == 1 && group.component)
            })
    }

    pub(super) fn open_make_component(&mut self) {
        let group = self
            .outliner_groups
            .iter()
            .find(|group| self.selected.len() == 1 && self.selected[0] == group.id);
        let name = group.map(|group| group.name.clone()).unwrap_or_else(|| {
            let base = self.t("Component", "组件");
            (1..)
                .map(|number| format!("{base} #{number}"))
                .find(|name| !self.outliner_groups.iter().any(|group| group.name == *name))
                .unwrap()
        });
        self.name_dialog(NameTarget::Component(self.selected.clone()), name);
    }

    pub(super) fn open_component_replacement(&mut self, ctx: &Context) {
        self.cancel_component_placement();
        self.components.replacement = Some(Replacement {
            ids: self.component_targets(),
            keep: true,
        });
        self.components.source = Source::Document;
        self.components.category.clear();
        self.components.search.clear();
        self.components.selected = None;
        self.run(ctx, Action::ShowPanel(Panel::Components));
    }

    pub(super) fn cancel_component_replacement(&mut self) {
        self.components.replacement = None;
    }

    pub(super) fn split_component_target(&self) -> Option<&str> {
        if !self.edit_path.is_empty() {
            return None;
        }
        let id = self.single_part_group()?;
        self.objects
            .iter()
            .any(|obj| obj.id == id && obj.editable)
            .then_some(id)
    }

    fn single_part_group(&self) -> Option<&str> {
        let [id] = self.selected.as_slice() else {
            return None;
        };
        self.outliner_groups
            .iter()
            .find(|group| group.id == *id && !group.billboard)
            .map(|group| group.id.as_str())
    }

    fn parts_container(&self) -> Option<String> {
        if let Some(id) = self.single_part_group() {
            let group = self.outliner_groups.iter().find(|group| group.id == id)?;
            let children = self
                .outliner_groups
                .iter()
                .any(|node| node.parent.as_deref() == Some(id));
            return if !children && !self.edit_path.is_empty() {
                group.parent.clone().or_else(|| Some(id.to_owned()))
            } else {
                Some(id.to_owned())
            };
        }
        self.components
            .parts_id
            .as_ref()
            .filter(|id| {
                !self.edit_path.is_empty()
                    && self.outliner_groups.iter().any(|group| &group.id == *id)
            })
            .cloned()
    }

    pub(super) fn component_parts_panel(&mut self, ui: &mut Ui) {
        use crate::api::Update;
        self.panel_heading(ui, self.t("Parts", "零件"));
        let Some(id) = self.parts_container() else {
            ui.label(
                RichText::new(self.t("Select a group or component.", "请选择组或组件。"))
                    .color(MUTED),
            );
            return;
        };
        if self.components.parts_id.as_ref() != Some(&id) {
            self.components.parts_id = Some(id.clone());
            self.components.parts_result = None;
            self.components.parts_loading = false;
        }
        if self.components.parts_result.is_none() {
            if !self.components.parts_loading
                && let Some(url) = self.session_url("component-parts")
            {
                self.components.parts_loading = true;
                let url = format!("{url}?id={id}");
                self.components.request(ui.ctx(), url, move |response| {
                    Response::Parts(id, response.and_then(super::delivery::decode))
                });
            }
            ui.spinner();
            return;
        }
        let report = match self.components.parts_result.as_ref().unwrap() {
            Ok(report) => report,
            Err(error) => {
                ui.colored_label(chrome::MARKER, error);
                return;
            }
        };
        let count = report.rows.len();
        let subtitle = if self.chinese {
            format!("{} · {} 个零件", report.name, count)
        } else {
            format!("{} · {} parts", report.name, count)
        };
        ui.label(RichText::new(subtitle).color(MUTED));
        let mut pick = None;
        let mut visibility = None;
        if report.rows.is_empty() {
            ui.label(self.t(
                "Split the group to list its parts.",
                "拆分组后即可查看零件。",
            ));
        }
        for part in &report.rows {
            ui.push_id(&part.id, |ui| {
                let active = self.selected.contains(&part.id);
                let (row, rect) =
                    super::inspector::collection_row(ui, &part.name, active, 66.0, false);
                super::inspector::row_text(ui, rect, &part.name, 10.0, INK);
                let state_label = if part.hidden {
                    self.t("Hidden", "隐藏")
                } else {
                    self.t("Visible", "显示")
                };
                let state_area =
                    Rect::from_min_max(egui::pos2(rect.right() - 62.0, rect.top()), rect.max);
                let state = ui.interact(state_area, ui.id().with("visible"), egui::Sense::click());
                state.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::Checkbox,
                        !self.busy,
                        !part.hidden,
                        state_label,
                    )
                });
                chrome::paint_control(ui, &state, state_area, false);
                ui.painter().text(
                    state_area.center(),
                    Align2::CENTER_CENTER,
                    state_label,
                    FontId::proportional(14.0),
                    MUTED,
                );
                if !self.busy && state.clicked() {
                    visibility = Some((Some(part.id.clone()), part.hidden));
                }
                if !self.busy && !part.hidden && row.clicked() {
                    pick = Some(part.id.clone());
                }
                if active {
                    super::inspector::field_row(
                        ui,
                        self.t("L × W × T", "长 × 宽 × 厚"),
                        |ui| {
                            ui.label(format!("{} mm", part_size(part.size)));
                        },
                    );
                    super::inspector::field_row(ui, self.t("Material", "材质"), |ui| {
                        let material = if part.material.is_empty() {
                            self.t("Default", "默认")
                        } else {
                            &part.material
                        };
                        ui.add(egui::Label::new(material).truncate())
                            .on_hover_text(material);
                    });
                }
            });
        }
        if count > 0 {
            ui.separator();
            ui.label(RichText::new(self.t("Cut list", "下料清单")).size(17.0));
            egui::Grid::new("parts-cut-list")
                .num_columns(2)
                .show(ui, |ui| {
                    ui.label(self.t("Size / mm", "尺寸 / mm"));
                    ui.label(self.t("Quantity", "数量"));
                    ui.end_row();
                    for line in &report.cut {
                        ui.label(part_size(line.size)).on_hover_text(&line.material);
                        ui.label(line.qty.to_string());
                        ui.end_row();
                    }
                });
            let mut all_visible = report.rows.iter().all(|part| !part.hidden);
            if ui
                .add_enabled(
                    !self.busy,
                    egui::Checkbox::new(&mut all_visible, self.t("Show all parts", "显示所有零件")),
                )
                .changed()
            {
                visibility = Some((None, all_visible));
            }
        }
        ui.separator();
        let mut split = false;
        ui.horizontal(|ui| {
            split = ui
                .add_enabled(
                    !self.busy && self.split_component_target() == Some(id.as_str()),
                    chrome::dialog_secondary(self.t("Split into Parts", "拆为零件")),
                )
                .clicked();
            if ui
                .add_enabled(
                    count > 0,
                    chrome::dialog_primary(self.t("Copy Cut List", "复制下料清单")),
                )
                .clicked()
            {
                ui.ctx().copy_text(if self.chinese {
                    report.text_zh.clone()
                } else {
                    report.text_en.clone()
                });
            }
        });
        if let Some(part) = pick {
            self.command(
                ui.ctx(),
                json!({"op":"outliner_pick_group", "id":part}),
                Update::OutlinerPicked,
            );
        } else if let Some((part, visible)) = visibility {
            self.edit(
                ui.ctx(),
                json!({"op":"component_parts_visible", "id":id, "part":part, "visible":visible}),
            );
        } else if split {
            self.edit(ui.ctx(), json!({"op":"component_split", "ids":[id]}));
        }
    }

    pub(super) fn invalidate_components(&mut self, replaced: bool) {
        let state = &mut self.components;
        state.generation += 1;
        state.needs_refresh = true;
        state.loading = false;
        state.paste = None;
        self.paste_pending = false;
        state.error = None;
        state.parts_result = None;
        state.parts_loading = false;
        state.thumbnails.retain(|key, thumbnail| {
            key.source == Source::Builtin && matches!(thumbnail, Thumbnail::Image(_))
        });
        if replaced {
            state.catalog = None;
            state.selected = None;
            state.placement = None;
            state.replacement = None;
            state.parts_id = None;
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
                Response::Paste(request, result) => {
                    if self.paste_pending && request == state.paste_request {
                        match result {
                            Ok(preview) => state.paste = Some(preview),
                            Err(error) => {
                                self.paste_pending = false;
                                self.error = Some(error);
                            }
                        }
                    }
                }
                Response::Parts(id, result) => {
                    if state.parts_id.as_ref() == Some(&id) {
                        state.parts_loading = false;
                        state.parts_result = Some(result);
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

    pub(super) fn start_paste(&mut self, ctx: &Context) {
        let Some(url) = self.session_url("paste-preview") else {
            return;
        };
        self.set_tool(Tool::Select);
        self.paste_pending = true;
        self.components.paste = None;
        self.components.paste_request += 1;
        let request = self.components.paste_request;
        self.components.request(ctx, url, move |reply| {
            Response::Paste(request, reply.and_then(super::delivery::decode))
        });
    }

    pub(super) fn paste_reference(&self) -> Option<[f32; 3]> {
        self.components.paste.as_ref().map(|p| p.reference)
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
        if self.paste_pending {
            if let (Some(preview), Some(point)) = (&self.components.paste, response.point) {
                self.viewport.draw_component_preview(ui.painter(), &preview.mesh, point.position);
            }
            return;
        }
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
            let title = if self.components.replacement.is_some() {
                self.t("Replace Component", "替换组件")
            } else {
                self.t("Components", "组件")
            };
            ui.label(RichText::new(title).font(FontId::new(22.0, chrome::heading_family())));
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
        if self.components.replacement.is_none() {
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
        }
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
                    && self.components.replacement.as_ref().is_none_or(|draft| {
                        draft.ids.iter().any(|id| !entry.instances.contains(id))
                    })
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
        if self.components.replacement.is_some() {
            let keep_label = self.t(
                "Keep previous definitions in file",
                "在文件中保留原组件定义",
            );
            let apply_label = self.t("Replace Selected", "替换所选组件");
            let draft = self.components.replacement.as_mut().unwrap();
            ui.checkbox(&mut draft.keep, keep_label);
            if ui
                .add_enabled(
                    !self.busy && selected.is_some(),
                    chrome::dialog_primary(apply_label),
                )
                .clicked()
                && let Some(entry) = selected
            {
                let draft = self.components.replacement.take().unwrap();
                self.edit(ui.ctx(), json!({"op":"component_replace", "ids":draft.ids, "definition":entry.id, "keep":draft.keep}));
                self.run(ui.ctx(), Action::ShowPanel(Panel::Structure));
            }
            return;
        }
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

fn part_size(size: [f64; 3]) -> String {
    size.map(|value| {
        let mm = value * 1000.0;
        let text = format!("{mm:.1}");
        text.strip_suffix(".0").unwrap_or(&text).to_owned()
    })
    .join(" × ")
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
    ui.painter().add(chrome::horizontal_control_background(&tab, tab.rect, selected));
    ui.painter().text(
        tab.rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(15.0),
        INK,
    );
    tab
}

pub(super) fn png_thumbnail(bytes: Vec<u8>) -> Result<egui::ColorImage, String> {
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
